pub mod cube_loader;

pub use cube_loader::{builtin_lut_catalog, resolve_lut_by_id_or_path, Lut3D, LutError, LutPresetInfo};

use bytemuck::{Pod, Zeroable};
use serde::{Deserialize, Serialize};
use std::time::Instant;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RenderError {
    #[error("Nessun adattatore GPU compatibile con wgpu (DX12/Vulkan) disponibile")]
    NoGpuAdapter,

    #[error("Inizializzazione device GPU fallita: {0}")]
    DeviceInit(String),

    #[error("Errore caricamento LUT 3D: {0}")]
    Lut(#[from] LutError),

    #[error("Readback buffer GPU fallito: {0}")]
    Readback(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AspectMode {
    /// Crops 4:3 -> 16:9 cleanly with zero black bars (supports interactive pan & zoom)
    Fill16x9,
    /// Preserves full 4:3 sensor frame inside 16:9 canvas with dark studio pillarbox
    FitOriginal,
    /// Anamorphic stretch
    Stretch,
}

impl AspectMode {
    fn to_u32(self) -> u32 {
        match self {
            Self::Fill16x9 => 0,
            Self::FitOriginal => 1,
            Self::Stretch => 2,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderSettings {
    pub output_width: u32,
    pub output_height: u32,
    pub aspect_mode: AspectMode,
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub mirror_horizontal: bool,
    pub flip_vertical: bool,
    pub cas_sharpness: f32,
    pub exposure_ev: f32,
    pub wb_temp: f32,
    pub wb_tint: f32,
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub saturation: f32,
    pub vignette: f32,
    pub lut_id: String,
    pub lut_strength: f32,
    pub show_focus_peaking: bool,
    pub show_zebras: bool,
    pub zebra_threshold: f32,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            output_width: 1920,
            output_height: 1080,
            aspect_mode: AspectMode::Fill16x9,
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            mirror_horizontal: false,
            flip_vertical: false,
            cas_sharpness: 0.45,
            exposure_ev: 0.0,
            wb_temp: 0.0,
            wb_tint: 0.0,
            contrast: 1.0,
            highlights: 0.0,
            shadows: 0.0,
            saturation: 1.0,
            vignette: 0.0,
            lut_id: "none".into(),
            lut_strength: 0.85,
            show_focus_peaking: false,
            show_zebras: false,
            zebra_threshold: 0.95,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RgbHistogram {
    pub luma: Vec<u32>,
    pub red: Vec<u32>,
    pub green: Vec<u32>,
    pub blue: Vec<u32>,
}

/// Output produced by a single GPU frame execution.
pub struct RenderedFrame {
    pub vcam_width: u32,
    pub vcam_height: u32,
    /// Clean 1080p/720p RGBA8 frame (ready for YUY2/BGRA conversion to Virtual Camera)
    pub vcam_rgba: Vec<u8>,
    pub preview_width: u32,
    pub preview_height: u32,
    /// Half-resolution Studio Viewfinder RGBA8 frame (includes optional Focus Peaking / Zebras)
    pub preview_rgba: Vec<u8>,
    pub histogram: RgbHistogram,
    pub gpu_time_us: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct GradeUniformsRaw {
    src_width: f32,
    src_height: f32,
    dst_width: f32,
    dst_height: f32,

    zoom: f32,
    pan_x: f32,
    pan_y: f32,
    aspect_mode: u32,

    mirror_h: u32,
    flip_v: u32,
    cas_sharpness: f32,
    lut_size: f32,

    exposure_ev: f32,
    wb_temp: f32,
    wb_tint: f32,
    contrast: f32,

    highlights: f32,
    shadows: f32,
    saturation: f32,
    vignette: f32,

    lut_strength: f32,
    show_peaking: u32,
    show_zebras: u32,
    zebra_threshold: f32,

    prev_width: f32,
    prev_height: f32,
    frame_index: u32,
    _pad0: u32,
}

struct OutputTargets {
    width: u32,
    height: u32,
    prev_width: u32,
    prev_height: u32,
    _graded_tex: wgpu::Texture,
    graded_view: wgpu::TextureView,
    vcam_tex: wgpu::Texture,
    vcam_view: wgpu::TextureView,
    preview_tex: wgpu::Texture,
    preview_view: wgpu::TextureView,
    vcam_readback: wgpu::Buffer,
    vcam_padded_bpr: u32,
    preview_readback: wgpu::Buffer,
    preview_padded_bpr: u32,
}

struct SourceTextureCache {
    width: u32,
    height: u32,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

struct LutTextureCache {
    id: String,
    size: u32,
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
}

/// Headless `wgpu` DX12/Vulkan real-time color grading, 3D LUT, Catmull-Rom upscaling, and AMD CAS engine.
pub struct GpuRenderEngine {
    device: wgpu::Device,
    queue: wgpu::Queue,
    adapter_name: String,
    uniform_buf: wgpu::Buffer,
    sampler: wgpu::Sampler,
    pass1_bgl: wgpu::BindGroupLayout,
    pass1_pipeline: wgpu::ComputePipeline,
    pass2_bgl: wgpu::BindGroupLayout,
    pass2_pipeline: wgpu::ComputePipeline,
    src_cache: Option<SourceTextureCache>,
    lut_cache: LutTextureCache,
    targets: OutputTargets,
    frame_index: u32,
}

fn align_bytes_per_row(width: u32) -> u32 {
    let raw = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    raw.div_ceil(align) * align
}

impl GpuRenderEngine {
    pub fn new(initial_width: u32, initial_height: u32) -> Result<Self, RenderError> {
        pollster::block_on(Self::new_async(initial_width, initial_height))
    }

    async fn new_async(initial_width: u32, initial_height: u32) -> Result<Self, RenderError> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12
                | wgpu::Backends::METAL
                | wgpu::Backends::VULKAN
                | wgpu::Backends::PRIMARY,
            ..Default::default()
        });

        let adapter = match instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
        {
            Some(a) => a,
            None => instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    compatible_surface: None,
                    force_fallback_adapter: true,
                })
                .await
                .ok_or(RenderError::NoGpuAdapter)?,
        };

        let adapter_name = adapter.get_info().name;
        tracing::info!("FujiCam GPU Engine inizializzato su adattatore: {adapter_name}");

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default(), None)
            .await
            .map_err(|e| RenderError::DeviceInit(e.to_string()))?;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fujicam_grade_cas_wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });

        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("grade_uniforms"),
            size: std::mem::size_of::<GradeUniformsRaw>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear_clamp_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let pass1_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pass1_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        });

        let pass1_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pass1_pl"),
            bind_group_layouts: &[&pass1_bgl],
            push_constant_ranges: &[],
        });

        let pass1_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("pass1_grade_and_scale"),
            layout: Some(&pass1_pl),
            module: &shader,
            entry_point: Some("pass1_grade_and_scale"),
            compilation_options: Default::default(),
            cache: None,
        });

        let pass2_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pass2_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        });

        let pass2_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pass2_pl"),
            bind_group_layouts: &[&pass2_bgl],
            push_constant_ranges: &[],
        });

        let pass2_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("pass2_cas_and_outputs"),
            layout: Some(&pass2_pl),
            module: &shader,
            entry_point: Some("pass2_cas_and_outputs"),
            compilation_options: Default::default(),
            cache: None,
        });

        let default_lut = Lut3D::identity(17);
        let lut_cache = Self::upload_lut_3d(&device, &queue, "none", &default_lut);
        let targets = Self::allocate_targets(&device, initial_width.max(16), initial_height.max(16));

        Ok(Self {
            device,
            queue,
            adapter_name,
            uniform_buf,
            sampler,
            pass1_bgl,
            pass1_pipeline,
            pass2_bgl,
            pass2_pipeline,
            src_cache: None,
            lut_cache,
            targets,
            frame_index: 0,
        })
    }

    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
    }

    fn upload_lut_3d(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        id: &str,
        lut: &Lut3D,
    ) -> LutTextureCache {
        let extent = wgpu::Extent3d {
            width: lut.size,
            height: lut.size,
            depth_or_array_layers: lut.size,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("lut_3d_tex"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &lut.rgba_data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(lut.size * 4),
                rows_per_image: Some(lut.size),
            },
            extent,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        LutTextureCache {
            id: id.to_string(),
            size: lut.size,
            _texture: texture,
            view,
        }
    }

    fn allocate_targets(device: &wgpu::Device, width: u32, height: u32) -> OutputTargets {
        let prev_width = (width / 2).max(8);
        let prev_height = (height / 2).max(8);

        let make_tex = |label: &str, w: u32, h: u32, extra_usage: wgpu::TextureUsages| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::STORAGE_BINDING | extra_usage,
                view_formats: &[],
            })
        };

        let graded_tex = make_tex("graded_1080p", width, height, wgpu::TextureUsages::TEXTURE_BINDING);
        let graded_view = graded_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let vcam_tex = make_tex("vcam_out_1080p", width, height, wgpu::TextureUsages::COPY_SRC);
        let vcam_view = vcam_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let preview_tex = make_tex("preview_out", prev_width, prev_height, wgpu::TextureUsages::COPY_SRC);
        let preview_view = preview_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let vcam_padded_bpr = align_bytes_per_row(width);
        let vcam_readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vcam_readback_buf"),
            size: (vcam_padded_bpr as u64) * (height as u64),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let preview_padded_bpr = align_bytes_per_row(prev_width);
        let preview_readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("preview_readback_buf"),
            size: (preview_padded_bpr as u64) * (prev_height as u64),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        OutputTargets {
            width,
            height,
            prev_width,
            prev_height,
            _graded_tex: graded_tex,
            graded_view,
            vcam_tex,
            vcam_view,
            preview_tex,
            preview_view,
            vcam_readback,
            vcam_padded_bpr,
            preview_readback,
            preview_padded_bpr,
        }
    }

    pub fn render_frame(
        &mut self,
        src_width: u32,
        src_height: u32,
        src_rgba: &[u8],
        settings: &RenderSettings,
    ) -> Result<RenderedFrame, RenderError> {
        let t0 = Instant::now();
        self.frame_index = self.frame_index.wrapping_add(1);

        let dst_w = settings.output_width.clamp(64, 3840);
        let dst_h = settings.output_height.clamp(64, 2160);
        if self.targets.width != dst_w || self.targets.height != dst_h {
            self.targets = Self::allocate_targets(&self.device, dst_w, dst_h);
        }

        // Refresh 3D LUT texture only when selection changes
        if self.lut_cache.id != settings.lut_id {
            let lut = resolve_lut_by_id_or_path(&settings.lut_id)?;
            self.lut_cache = Self::upload_lut_3d(&self.device, &self.queue, &settings.lut_id, &lut);
        }

        // Ensure source texture matches input frame resolution
        let recreate_src = self
            .src_cache
            .as_ref()
            .map(|c| c.width != src_width || c.height != src_height)
            .unwrap_or(true);
        if recreate_src {
            let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("camera_src_rgba"),
                size: wgpu::Extent3d {
                    width: src_width,
                    height: src_height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            self.src_cache = Some(SourceTextureCache {
                width: src_width,
                height: src_height,
                texture: tex,
                view,
            });
        }
        let src_cache = self.src_cache.as_ref().unwrap();

        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &src_cache.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            src_rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(src_width * 4),
                rows_per_image: Some(src_height),
            },
            wgpu::Extent3d {
                width: src_width,
                height: src_height,
                depth_or_array_layers: 1,
            },
        );

        let uniforms = GradeUniformsRaw {
            src_width: src_width as f32,
            src_height: src_height as f32,
            dst_width: dst_w as f32,
            dst_height: dst_h as f32,
            zoom: settings.zoom.clamp(1.0, 3.0),
            pan_x: settings.pan_x.clamp(-1.0, 1.0),
            pan_y: settings.pan_y.clamp(-1.0, 1.0),
            aspect_mode: settings.aspect_mode.to_u32(),
            mirror_h: u32::from(settings.mirror_horizontal),
            flip_v: u32::from(settings.flip_vertical),
            cas_sharpness: settings.cas_sharpness.clamp(0.0, 1.0),
            lut_size: self.lut_cache.size as f32,
            exposure_ev: settings.exposure_ev.clamp(-3.0, 3.0),
            wb_temp: settings.wb_temp.clamp(-1.0, 1.0),
            wb_tint: settings.wb_tint.clamp(-1.0, 1.0),
            contrast: settings.contrast.clamp(0.4, 2.0),
            highlights: settings.highlights.clamp(-1.0, 1.0),
            shadows: settings.shadows.clamp(-1.0, 1.0),
            saturation: settings.saturation.clamp(0.0, 2.5),
            vignette: settings.vignette.clamp(0.0, 1.0),
            lut_strength: if settings.lut_id == "none" {
                0.0
            } else {
                settings.lut_strength.clamp(0.0, 1.0)
            },
            show_peaking: u32::from(settings.show_focus_peaking),
            show_zebras: u32::from(settings.show_zebras),
            zebra_threshold: settings.zebra_threshold.clamp(0.7, 1.0),
            prev_width: self.targets.prev_width as f32,
            prev_height: self.targets.prev_height as f32,
            frame_index: self.frame_index,
            _pad0: 0,
        };
        self.queue
            .write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&uniforms));

        let pass1_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pass1_bg"),
            layout: &self.pass1_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&src_cache.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&self.lut_cache.view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&self.targets.graded_view),
                },
            ],
        });

        let pass2_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pass2_bg"),
            layout: &self.pass2_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&self.targets.graded_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&self.targets.vcam_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&self.targets.preview_view),
                },
            ],
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("fujicam_frame_encoder"),
            });

        let wg_x = dst_w.div_ceil(16);
        let wg_y = dst_h.div_ceil(16);

        {
            let mut cpass1 = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("pass1"),
                timestamp_writes: None,
            });
            cpass1.set_pipeline(&self.pass1_pipeline);
            cpass1.set_bind_group(0, &pass1_bg, &[]);
            cpass1.dispatch_workgroups(wg_x, wg_y, 1);
        }

        {
            let mut cpass2 = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("pass2"),
                timestamp_writes: None,
            });
            cpass2.set_pipeline(&self.pass2_pipeline);
            cpass2.set_bind_group(0, &pass2_bg, &[]);
            cpass2.dispatch_workgroups(wg_x, wg_y, 1);
        }

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.targets.vcam_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.targets.vcam_readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.targets.vcam_padded_bpr),
                    rows_per_image: Some(dst_h),
                },
            },
            wgpu::Extent3d {
                width: dst_w,
                height: dst_h,
                depth_or_array_layers: 1,
            },
        );

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.targets.preview_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.targets.preview_readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.targets.preview_padded_bpr),
                    rows_per_image: Some(self.targets.prev_height),
                },
            },
            wgpu::Extent3d {
                width: self.targets.prev_width,
                height: self.targets.prev_height,
                depth_or_array_layers: 1,
            },
        );

        self.queue.submit(std::iter::once(encoder.finish()));

        let vcam_slice = self.targets.vcam_readback.slice(..);
        let prev_slice = self.targets.preview_readback.slice(..);
        let (tx1, rx1) = std::sync::mpsc::channel();
        let (tx2, rx2) = std::sync::mpsc::channel();
        vcam_slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx1.send(r);
        });
        prev_slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx2.send(r);
        });

        self.device.poll(wgpu::Maintain::Wait);
        rx1.recv()
            .map_err(|e| RenderError::Readback(e.to_string()))?
            .map_err(|e| RenderError::Readback(e.to_string()))?;
        rx2.recv()
            .map_err(|e| RenderError::Readback(e.to_string()))?
            .map_err(|e| RenderError::Readback(e.to_string()))?;

        let vcam_rgba = unpack_padded_rows(
            &vcam_slice.get_mapped_range(),
            dst_w,
            dst_h,
            self.targets.vcam_padded_bpr,
        );
        let preview_rgba = unpack_padded_rows(
            &prev_slice.get_mapped_range(),
            self.targets.prev_width,
            self.targets.prev_height,
            self.targets.preview_padded_bpr,
        );

        self.targets.vcam_readback.unmap();
        self.targets.preview_readback.unmap();

        let histogram = compute_histogram_64(&preview_rgba);

        Ok(RenderedFrame {
            vcam_width: dst_w,
            vcam_height: dst_h,
            vcam_rgba,
            preview_width: self.targets.prev_width,
            preview_height: self.targets.prev_height,
            preview_rgba,
            histogram,
            gpu_time_us: t0.elapsed().as_micros() as u64,
        })
    }
}

fn unpack_padded_rows(mapped: &[u8], width: u32, height: u32, padded_bpr: u32) -> Vec<u8> {
    let row_bytes = (width * 4) as usize;
    let stride = padded_bpr as usize;
    if row_bytes == stride {
        return mapped[..row_bytes * (height as usize)].to_vec();
    }
    let mut out = Vec::with_capacity(row_bytes * (height as usize));
    for y in 0..(height as usize) {
        let start = y * stride;
        out.extend_from_slice(&mapped[start..start + row_bytes]);
    }
    out
}

fn compute_histogram_64(rgba: &[u8]) -> RgbHistogram {
    let mut luma = vec![0u32; 64];
    let mut red = vec![0u32; 64];
    let mut green = vec![0u32; 64];
    let mut blue = vec![0u32; 64];

    // Subsample every 4th pixel for sub-0.1ms execution
    for px in rgba.as_chunks::<4>().0.iter().step_by(4) {
        let r = px[0] as u32;
        let g = px[1] as u32;
        let b = px[2] as u32;
        let y = ((77 * r + 150 * g + 29 * b) >> 8).min(255);
        red[(r >> 2) as usize] += 1;
        green[(g >> 2) as usize] += 1;
        blue[(b >> 2) as usize] += 1;
        luma[(y >> 2) as usize] += 1;
    }

    RgbHistogram {
        luma,
        red,
        green,
        blue,
    }
}

/// Fast BT.709 RGBA8 -> YUY2 (`Y0 U0 Y1 V0`, 2 bytes/pixel) converter for Windows DirectShow Virtual Camera.
///
/// Supply even-width rows. Each pair shares one U and one V sample, so an
/// incomplete pair at the end of the buffer is ignored.
pub fn rgba_to_yuy2(rgba: &[u8], yuy2_out: &mut Vec<u8>) {
    let pairs = rgba.as_chunks::<8>().0;
    yuy2_out.clear();
    yuy2_out.resize(pairs.len() * 4, 0);

    for (pair_rgba, dst) in pairs.iter().zip(yuy2_out.as_chunks_mut::<4>().0.iter_mut()) {
        let r0 = pair_rgba[0] as i32;
        let g0 = pair_rgba[1] as i32;
        let b0 = pair_rgba[2] as i32;

        let r1 = pair_rgba[4] as i32;
        let g1 = pair_rgba[5] as i32;
        let b1 = pair_rgba[6] as i32;

        let y0 = (((47 * r0 + 157 * g0 + 16 * b0 + 128) >> 8) + 16).clamp(16, 235) as u8;
        let y1 = (((47 * r1 + 157 * g1 + 16 * b1 + 128) >> 8) + 16).clamp(16, 235) as u8;

        let rm = (r0 + r1) >> 1;
        let gm = (g0 + g1) >> 1;
        let bm = (b0 + b1) >> 1;

        // Keep the rounded chroma weights zero-sum so every gray stays neutral.
        let u = (((-26 * rm - 86 * gm + 112 * bm + 128) >> 8) + 128).clamp(16, 240) as u8;
        let v = (((112 * rm - 102 * gm - 10 * bm + 128) >> 8) + 128).clamp(16, 240) as u8;

        dst[0] = y0;
        dst[1] = u;
        dst[2] = y1;
        dst[3] = v;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yuy2_keeps_grays_neutral_and_clamps_black_and_white() {
        let mut out = Vec::new();
        for level in 0..=255 {
            rgba_to_yuy2(
                &[level, level, level, 0, level, level, level, 255],
                &mut out,
            );
            assert_eq!(out.len(), 4);
            assert_eq!((out[1], out[3]), (128, 128), "gray {level}");
            assert_eq!(out[0], out[2]);
            assert!((16..=235).contains(&out[0]));
            if level == 0 || level == 255 {
                assert_eq!(out[0], if level == 0 { 16 } else { 235 });
            }
        }
    }

    #[test]
    fn yuy2_swapping_red_and_blue_swaps_only_the_luma_samples() {
        let mut out = Vec::new();
        // Red and blue share the chroma of their mean RGB (127, 0, 127).
        rgba_to_yuy2(&[255, 0, 0, 255, 0, 0, 255, 255], &mut out);
        assert_eq!(out, [63, 171, 32, 179]);
        rgba_to_yuy2(&[0, 0, 255, 255, 255, 0, 0, 255], &mut out);
        assert_eq!(out, [32, 171, 63, 179]);
    }

    #[test]
    fn yuy2_keeps_saturated_colors_in_studio_range() {
        let mut out = Vec::new();
        for red in [0, 255] {
            for green in [0, 255] {
                for blue in [0, 255] {
                    rgba_to_yuy2(&[red, green, blue, 255].repeat(2), &mut out);
                    assert!((16..=235).contains(&out[0]));
                    assert!((16..=240).contains(&out[1]));
                    assert!((16..=240).contains(&out[3]));
                }
            }
        }
    }

    #[test]
    fn yuy2_reuses_the_buffer_and_writes_only_complete_pairs() {
        let mut out = Vec::with_capacity(128);
        let capacity = out.capacity();
        for pixels in [64, 2, 6, 3, 1, 0] {
            rgba_to_yuy2(&[0, 0, 0, 255].repeat(pixels), &mut out);
            assert_eq!(out.len(), (pixels / 2) * 4);
            assert_eq!(out, [16, 128, 16, 128].repeat(pixels / 2));
            assert_eq!(out.capacity(), capacity);
        }
    }

    #[test]
    fn gpu_renders_4x3_into_16x9_without_black_bars_and_applies_lut() {
        let mut engine = GpuRenderEngine::new(320, 180).expect("init GPU engine");
        // Solid bright mid-orange 4:3 frame (160x120)
        let src_w = 160u32;
        let src_h = 120u32;
        let mut src = Vec::with_capacity((src_w * src_h * 4) as usize);
        for _ in 0..(src_w * src_h) {
            src.extend_from_slice(&[200, 120, 80, 255]);
        }

        let mut settings = RenderSettings {
            output_width: 320,
            output_height: 180,
            aspect_mode: AspectMode::Fill16x9,
            lut_id: "classic_neg".into(),
            lut_strength: 1.0,
            ..Default::default()
        };

        let out = engine
            .render_frame(src_w, src_h, &src, &settings)
            .expect("render 16:9 frame");

        assert_eq!(out.vcam_width, 320);
        assert_eq!(out.vcam_height, 180);
        assert_eq!(out.vcam_rgba.len(), 320 * 180 * 4);
        // Check left edge & right edge pixels have zero black pillarbox bars in Fill16x9 mode
        assert!(out.vcam_rgba[0] > 80, "Left edge should not be black bar");
        let last_row_last_px = (180 * 320 - 1) * 4;
        assert!(
            out.vcam_rgba[last_row_last_px] > 80,
            "Bottom-right corner should not be black bar"
        );

        // Verify Acros B&W LUT produces monochrome pixels
        settings.lut_id = "acros_punch".into();
        let bw = engine
            .render_frame(src_w, src_h, &src, &settings)
            .expect("render Acros B&W");
        let r = bw.vcam_rgba[0] as i32;
        let g = bw.vcam_rgba[1] as i32;
        let b = bw.vcam_rgba[2] as i32;
        assert!((r - g).abs() <= 4 && (g - b).abs() <= 4);
    }
}
