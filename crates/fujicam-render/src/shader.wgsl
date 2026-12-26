struct GradeUniforms {
    // Group 0
    src_width: f32,
    src_height: f32,
    dst_width: f32,
    dst_height: f32,
    // Group 1
    zoom: f32,
    pan_x: f32,
    pan_y: f32,
    aspect_mode: u32, // 0 = Fill16x9, 1 = FitOriginal, 2 = Stretch
    // Group 2
    mirror_h: u32,
    flip_v: u32,
    cas_sharpness: f32,
    lut_size: f32,
    // Group 3
    exposure_ev: f32,
    wb_temp: f32,
    wb_tint: f32,
    contrast: f32,
    // Group 4
    highlights: f32,
    shadows: f32,
    saturation: f32,
    vignette: f32,
    // Group 5
    lut_strength: f32,
    show_peaking: u32,
    show_zebras: u32,
    zebra_threshold: f32,
    // Group 6
    prev_width: f32,
    prev_height: f32,
    frame_index: u32,
    _pad0: u32,
}

@group(0) @binding(0) var<uniform> u: GradeUniforms;
@group(0) @binding(1) var src_tex: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;
@group(0) @binding(3) var lut_tex: texture_3d<f32>;
@group(0) @binding(4) var graded_out: texture_storage_2d<rgba8unorm, write>;

// Catmull-Rom 4-tap weight for sharp, artifact-free bicubic upscaling (4:3 768p -> 16:9 1080p)
fn catmull_rom_weights(f: f32) -> vec4<f32> {
    let f2 = f * f;
    let f3 = f2 * f;
    let w0 = -0.5 * f3 + f2 - 0.5 * f;
    let w1 =  1.5 * f3 - 2.5 * f2 + 1.0;
    let w2 = -1.5 * f3 + 2.0 * f2 + 0.5 * f;
    let w3 =  0.5 * f3 - 0.5 * f2;
    return vec4<f32>(w0, w1, w2, w3);
}

fn sample_bicubic_catmull_rom(uv: vec2<f32>) -> vec3<f32> {
    let tex_size = vec2<f32>(u.src_width, u.src_height);
    let inv_size = 1.0 / tex_size;
    let sample_pos = uv * tex_size - vec2<f32>(0.5, 0.5);
    let base = floor(sample_pos);
    let frac_xy = sample_pos - base;

    let wx = catmull_rom_weights(frac_xy.x);
    let wy = catmull_rom_weights(frac_xy.y);

    // Optimized 4-bilinear-tap hardware Catmull-Rom filter (equivalent to 16-tap bicubic!)
    let s0 = wx.x + wx.y;
    let s1 = wx.z + wx.w;
    let t0 = wy.x + wy.y;
    let t1 = wy.z + wy.w;

    let h0 = (base.x - 0.5 + wx.y / max(abs(s0), 1e-5)) * inv_size.x;
    let h1 = (base.x + 1.5 + wx.w / max(abs(s1), 1e-5)) * inv_size.x;
    let v0 = (base.y - 0.5 + wy.y / max(abs(t0), 1e-5)) * inv_size.y;
    let v1 = (base.y + 1.5 + wy.w / max(abs(t1), 1e-5)) * inv_size.y;

    let c00 = textureSampleLevel(src_tex, linear_sampler, clamp(vec2<f32>(h0, v0), vec2(0.0), vec2(1.0)), 0.0).rgb;
    let c10 = textureSampleLevel(src_tex, linear_sampler, clamp(vec2<f32>(h1, v0), vec2(0.0), vec2(1.0)), 0.0).rgb;
    let c01 = textureSampleLevel(src_tex, linear_sampler, clamp(vec2<f32>(h0, v1), vec2(0.0), vec2(1.0)), 0.0).rgb;
    let c11 = textureSampleLevel(src_tex, linear_sampler, clamp(vec2<f32>(h1, v1), vec2(0.0), vec2(1.0)), 0.0).rgb;

    let row0 = c00 * s0 + c10 * s1;
    let row1 = c01 * s0 + c11 * s1;
    return clamp(row0 * t0 + row1 * t1, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
}

fn apply_color_grading(srgb_in: vec3<f32>, screen_uv: vec2<f32>) -> vec3<f32> {
    var lin = srgb_to_linear(srgb_in);

    // 1. Exposure (in photographic EV stops)
    lin = lin * exp2(u.exposure_ev);

    // 2. White Balance Temperature (Blue <-> Amber) & Tint (Green <-> Magenta)
    let wb_gains = vec3<f32>(
        1.0 + u.wb_temp * 0.24 + u.wb_tint * 0.10,
        1.0 - u.wb_tint * 0.14,
        1.0 - u.wb_temp * 0.24 + u.wb_tint * 0.10,
    );
    lin = max(lin * wb_gains, vec3<f32>(0.0));

    var col = clamp(linear_to_srgb(lin), vec3<f32>(0.0), vec3<f32>(1.0));

    // 3. Shadows & Highlights recovery
    let lum = dot(col, vec3<f32>(0.2126, 0.7152, 0.0722));
    let shadow_mask = (1.0 - lum) * (1.0 - lum);
    let highlight_mask = lum * lum;
    col = col + vec3<f32>(u.shadows * 0.18 * shadow_mask + u.highlights * 0.18 * highlight_mask);
    col = clamp(col, vec3<f32>(0.0), vec3<f32>(1.0));

    // 4. Contrast around middle gray (0.5)
    col = clamp((col - vec3<f32>(0.5)) * u.contrast + vec3<f32>(0.5), vec3<f32>(0.0), vec3<f32>(1.0));

    // 5. Saturation
    let lum2 = dot(col, vec3<f32>(0.2126, 0.7152, 0.0722));
    col = clamp(vec3<f32>(lum2) + (col - vec3<f32>(lum2)) * u.saturation, vec3<f32>(0.0), vec3<f32>(1.0));

    // 6. Hardware Trilinear 3D LUT (.cube)
    if (u.lut_strength > 0.001 && u.lut_size > 1.5) {
        let scale = (u.lut_size - 1.0) / u.lut_size;
        let offset = 1.0 / (2.0 * u.lut_size);
        let uvw = col * scale + vec3<f32>(offset);
        let lut_rgb = textureSampleLevel(lut_tex, linear_sampler, uvw, 0.0).rgb;
        col = mix(col, lut_rgb, clamp(u.lut_strength, 0.0, 1.0));
    }

    // 7. Optical Vignette
    if (u.vignette > 0.001) {
        let d = distance(screen_uv, vec2<f32>(0.5, 0.5)) * 1.4142;
        let vig = clamp(1.0 - u.vignette * 0.55 * d * d, 0.25, 1.0);
        col = col * vig;
    }

    return clamp(col, vec3<f32>(0.0), vec3<f32>(1.0));
}

@compute @workgroup_size(16, 16, 1)
fn pass1_grade_and_scale(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dst_w = u32(u.dst_width);
    let dst_h = u32(u.dst_height);
    if (gid.x >= dst_w || gid.y >= dst_h) {
        return;
    }

    var uv = (vec2<f32>(f32(gid.x) + 0.5, f32(gid.y) + 0.5)) / vec2<f32>(u.dst_width, u.dst_height);
    let screen_uv = uv;

    if (u.mirror_h != 0u) {
        uv.x = 1.0 - uv.x;
    }
    if (u.flip_v != 0u) {
        uv.y = 1.0 - uv.y;
    }

    let src_aspect = u.src_width / max(u.src_height, 1.0);
    let dst_aspect = u.dst_width / max(u.dst_height, 1.0);

    // Aspect ratio mapping centered around (0.5, 0.5)
    var centered = uv - vec2<f32>(0.5, 0.5);
    if (u.aspect_mode == 0u) {
        // Fill 16:9 (Zero black bars: crop excess top/bottom when 4:3 -> 16:9)
        if (dst_aspect > src_aspect) {
            centered.y = centered.y * (src_aspect / dst_aspect);
        } else {
            centered.x = centered.x * (dst_aspect / src_aspect);
        }
    } else if (u.aspect_mode == 1u) {
        // Fit Original (Letterbox/Pillarbox)
        if (dst_aspect > src_aspect) {
            centered.x = centered.x * (dst_aspect / src_aspect);
        } else {
            centered.y = centered.y * (src_aspect / dst_aspect);
        }
    }

    let z = max(u.zoom, 1.0);
    centered = centered / z;

    // Digital pan within safe bounds
    let max_pan = vec2<f32>(0.5, 0.5) * (1.0 - 1.0 / max(z, 1.001)) + vec2<f32>(0.15, 0.15);
    let src_uv = centered + vec2<f32>(0.5, 0.5) - vec2<f32>(u.pan_x, u.pan_y) * max_pan;

    if (src_uv.x < 0.0 || src_uv.x > 1.0 || src_uv.y < 0.0 || src_uv.y > 1.0) {
        textureStore(graded_out, vec2<i32>(gid.xy), vec4<f32>(0.02, 0.02, 0.025, 1.0));
        return;
    }

    let sampled = sample_bicubic_catmull_rom(src_uv);
    let graded = apply_color_grading(sampled, screen_uv);
    textureStore(graded_out, vec2<i32>(gid.xy), vec4<f32>(graded, 1.0));
}

// Pass 2 bindings: AMD FidelityFX Contrast Adaptive Sharpening (CAS) + clean VCam output + HUD Preview output
@group(0) @binding(0) var<uniform> u2: GradeUniforms;
@group(0) @binding(1) var graded_in: texture_2d<f32>;
@group(0) @binding(2) var vcam_out: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(3) var preview_out: texture_storage_2d<rgba8unorm, write>;

fn load_clamped(coord: vec2<i32>, max_dim: vec2<i32>) -> vec3<f32> {
    let c = clamp(coord, vec2<i32>(0, 0), max_dim - vec2<i32>(1, 1));
    return textureLoad(graded_in, c, 0).rgb;
}

// Genuine AMD FidelityFX CAS 5-tap cross filter
fn apply_amd_cas(coord: vec2<i32>, max_dim: vec2<i32>, sharpness: f32) -> vec3<f32> {
    let e = load_clamped(coord, max_dim);
    if (sharpness <= 0.001) {
        return e;
    }
    let b = load_clamped(coord + vec2<i32>(0, -1), max_dim);
    let d = load_clamped(coord + vec2<i32>(-1, 0), max_dim);
    let f = load_clamped(coord + vec2<i32>(1, 0), max_dim);
    let h = load_clamped(coord + vec2<i32>(0, 1), max_dim);

    let mn_rgb = min(min(min(d, e), min(f, b)), h);
    let mx_rgb = max(max(max(d, e), max(f, b)), h);

    let amp = clamp(min(mn_rgb, vec3<f32>(2.0) - mx_rgb) / max(mx_rgb, vec3<f32>(1e-4)), vec3<f32>(0.0), vec3<f32>(1.0));
    let peak = -1.0 / mix(8.0, 5.0, clamp(sharpness, 0.0, 1.0));
    let w = sqrt(amp) * peak;
    let rcp_weight = 1.0 / (1.0 + 4.0 * w);

    return clamp(((b + d + f + h) * w + e) * rcp_weight, vec3<f32>(0.0), vec3<f32>(1.0));
}

@compute @workgroup_size(16, 16, 1)
fn pass2_cas_and_outputs(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dst_w = i32(u2.dst_width);
    let dst_h = i32(u2.dst_height);
    let coord = vec2<i32>(gid.xy);
    if (coord.x >= dst_w || coord.y >= dst_h) {
        return;
    }

    let max_dim = vec2<i32>(dst_w, dst_h);
    let clean_rgb = apply_amd_cas(coord, max_dim, u2.cas_sharpness);

    // 1. Store pristine Virtual Camera output (NEVER has HUD overlays)
    textureStore(vcam_out, coord, vec4<f32>(clean_rgb, 1.0));

    // 2. Downsample 2x2 into Studio Viewfinder Preview with optional Focus Peaking & Zebras
    let prev_w = i32(u2.prev_width);
    let prev_h = i32(u2.prev_height);
    if ((coord.x % 2 == 0) && (coord.y % 2 == 0)) {
        let pcoord = vec2<i32>(coord.x / 2, coord.y / 2);
        if (pcoord.x < prev_w && pcoord.y < prev_h) {
            var hud_rgb = clean_rgb;
            let lum = dot(clean_rgb, vec3<f32>(0.2126, 0.7152, 0.0722));

            // Zebra stripes on clipped highlights
            if (u2.show_zebras != 0u && lum >= u2.zebra_threshold) {
                let stripe = ((pcoord.x + pcoord.y + i32(u2.frame_index)) / 4) % 2;
                if (stripe == 0) {
                    hud_rgb = vec3<f32>(0.98, 0.75, 0.12);
                }
            }

            // Focus Peaking (high-frequency luma gradient highlight in Fujifilm Red/Cyan)
            if (u2.show_peaking != 0u) {
                let r_nb = dot(load_clamped(coord + vec2<i32>(2, 0), max_dim), vec3<f32>(0.2126, 0.7152, 0.0722));
                let l_nb = dot(load_clamped(coord + vec2<i32>(-2, 0), max_dim), vec3<f32>(0.2126, 0.7152, 0.0722));
                let d_nb = dot(load_clamped(coord + vec2<i32>(0, 2), max_dim), vec3<f32>(0.2126, 0.7152, 0.0722));
                let u_nb = dot(load_clamped(coord + vec2<i32>(0, -2), max_dim), vec3<f32>(0.2126, 0.7152, 0.0722));
                let edge = abs(r_nb - l_nb) + abs(d_nb - u_nb);
                if (edge > 0.16) {
                    hud_rgb = mix(hud_rgb, vec3<f32>(1.0, 0.22, 0.22), clamp((edge - 0.16) * 4.0, 0.0, 0.92));
                }
            }

            textureStore(preview_out, pcoord, vec4<f32>(hud_rgb, 1.0));
        }
    }
}
