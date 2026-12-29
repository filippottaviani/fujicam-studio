use crate::recorder::{save_rgba_as_png, sd_import_dir, AviMjpegRecorder};
use fujicam_ptp::{
    builtin_xt30_recipes, discover_usb_cameras, open_first_usb_camera, CameraConnectionMode,
    CameraProbeReport, CameraSession, DiscoveredCamera, FujiCustomRecipe, FujiWifiPtpipTransport,
    PtpObjectInfo, PtpPropertyValue,
};
use fujicam_render::{
    builtin_lut_catalog, rgba_to_yuy2, GpuRenderEngine, LutPresetInfo, RenderSettings, RgbHistogram,
};
use fujicam_sources::{
    enumerate_uvc_capture_devices, PtpLiveViewReader, RawVideoFrame, SourceSelection,
    TestPatternGenerator, UvcDeviceInfo, UvcLiveReader,
};
#[cfg(windows)]
use fujicam_vcam::{register_virtual_cam_elevated, unregister_virtual_cam_elevated};
use fujicam_vcam::{is_virtual_cam_registered, VirtualCamStatus, VirtualCamWriter};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StudioTelemetry {
    pub active_source: SourceSelection,
    pub connection_state: String,
    pub camera_model: String,
    pub firmware_version: String,
    pub connection_mode: Option<CameraConnectionMode>,
    pub battery_percent: Option<u8>,
    pub wifi_hybrid_connected: bool,
    pub input_resolution: String,
    pub output_resolution: String,
    pub fps: f32,
    pub decode_ms: f32,
    pub gpu_ms: f32,
    pub gpu_adapter: String,
    pub vcam: VirtualCamStatus,
    pub histogram: RgbHistogram,
    pub guidance_banner: Option<String>,
    pub recording: bool,
    pub recording_elapsed_secs: f32,
    pub last_media_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StudioPreset {
    pub id: String,
    pub name: String,
    pub settings: RenderSettings,
}

pub struct PreviewFramePacket {
    pub seq: u32,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub struct StudioEngine {
    settings: Arc<RwLock<RenderSettings>>,
    desired_source: Arc<RwLock<SourceSelection>>,
    vcam_enabled: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    latest_preview: Arc<Mutex<Option<PreviewFramePacket>>>,
    latest_vcam_frame: Arc<Mutex<Option<(u32, u32, Vec<u8>)>>>,
    recorder: Arc<Mutex<Option<AviMjpegRecorder>>>,
    last_media_path: Arc<RwLock<Option<String>>>,
    telemetry: Arc<RwLock<StudioTelemetry>>,
    active_usb_session: Arc<Mutex<Option<Arc<CameraSession>>>>,
    sd_thumb_cache: Arc<Mutex<std::collections::HashMap<u32, Vec<u8>>>>,
    wifi_session: Arc<Mutex<Option<Arc<CameraSession>>>>,
    last_probe: Arc<RwLock<Option<CameraProbeReport>>>,
}

impl StudioEngine {
    /// Starts the engine with a caller-selected initial source.
    ///
    /// Used by the desktop startup flags (`--mock`, `--test-pattern`,
    /// `--source ...`) so the app can run without camera hardware.
    pub fn start_with_source(initial_source: SourceSelection) -> Arc<Self> {
        let settings = Arc::new(RwLock::new(RenderSettings::default()));
        let desired_source = Arc::new(RwLock::new(initial_source.clone()));
        let vcam_enabled = Arc::new(AtomicBool::new(true));
        let running = Arc::new(AtomicBool::new(true));
        let latest_preview = Arc::new(Mutex::new(None));
        let latest_vcam_frame = Arc::new(Mutex::new(None));
        let recorder = Arc::new(Mutex::new(None));
        let last_media_path = Arc::new(RwLock::new(None));
        let active_usb_session: Arc<Mutex<Option<Arc<CameraSession>>>> = Arc::new(Mutex::new(None));
        let sd_thumb_cache = Arc::new(Mutex::new(std::collections::HashMap::new()));
        let wifi_session: Arc<Mutex<Option<Arc<CameraSession>>>> = Arc::new(Mutex::new(None));
        let last_probe = Arc::new(RwLock::new(None));

        let (initial_connection_state, initial_camera_model) = match &initial_source {
            SourceSelection::AutoUsb | SourceSelection::UsbDevice { .. } => {
                ("Ricerca Fujifilm X-T30 via USB-C...", "In attesa di X-T30")
            }
            SourceSelection::TestPattern => {
                ("Pattern di Calibrazione 4:3 Attivo", "Calibration Chart")
            }
            SourceSelection::MockXt30 => ("Connessione Mock X-T30 in corso...", "Mock X-T30"),
            SourceSelection::UvcCapture { .. } => ("Ricerca sorgente UVC / HDMI...", "UVC / HDMI"),
            SourceSelection::WifiPtpip { .. } => {
                ("Ricerca X-T30 Wi-Fi (PTP/IP)...", "Wi-Fi PTP/IP (Ricerca)")
            }
        };

        let initial_telemetry = StudioTelemetry {
            active_source: initial_source,
            connection_state: initial_connection_state.into(),
            camera_model: initial_camera_model.into(),
            firmware_version: "-".into(),
            connection_mode: None,
            battery_percent: None,
            wifi_hybrid_connected: false,
            input_resolution: "1024x768".into(),
            output_resolution: "1920x1080".into(),
            fps: 0.0,
            decode_ms: 0.0,
            gpu_ms: 0.0,
            gpu_adapter: "Inizializzazione wgpu...".into(),
            vcam: VirtualCamStatus {
                registered_in_os: is_virtual_cam_registered(),
                active_streaming: true,
                device_name: "FujiCam Virtual Camera".into(),
                frames_published: 0,
            },
            histogram: RgbHistogram {
                luma: vec![0; 64],
                red: vec![0; 64],
                green: vec![0; 64],
                blue: vec![0; 64],
            },
            guidance_banner: None,
            recording: false,
            recording_elapsed_secs: 0.0,
            last_media_path: None,
        };
        let telemetry = Arc::new(RwLock::new(initial_telemetry));

        let engine = Arc::new(Self {
            settings: Arc::clone(&settings),
            desired_source: Arc::clone(&desired_source),
            vcam_enabled: Arc::clone(&vcam_enabled),
            running: Arc::clone(&running),
            latest_preview: Arc::clone(&latest_preview),
            latest_vcam_frame: Arc::clone(&latest_vcam_frame),
            recorder: Arc::clone(&recorder),
            last_media_path: Arc::clone(&last_media_path),
            telemetry: Arc::clone(&telemetry),
            active_usb_session: Arc::clone(&active_usb_session),
            sd_thumb_cache: Arc::clone(&sd_thumb_cache),
            wifi_session: Arc::clone(&wifi_session),
            last_probe: Arc::clone(&last_probe),
        });

        let worker_engine = Arc::clone(&engine);
        thread::Builder::new()
            .name("fujicam-studio-pipeline".into())
            .spawn(move || worker_engine.pipeline_loop())
            .expect("spawn fujicam pipeline thread");

        engine
    }

    fn pipeline_loop(&self) {
        let mut gpu = match GpuRenderEngine::new(1920, 1080) {
            Ok(g) => Some(g),
            Err(e) => {
                tracing::error!("Errore avvio GPU wgpu: {e}");
                self.telemetry.write().guidance_banner =
                    Some(format!("Errore inizializzazione GPU wgpu: {e}"));
                None
            }
        };

        let mut vcam_writer = match VirtualCamWriter::new() {
            Ok(mut w) => {
                w.set_enabled(true);
                Some(w)
            }
            Err(e) => {
                tracing::warn!("Shared Memory Virtual Camera non inizializzata: {e}");
                None
            }
        };

        let mut test_gen = TestPatternGenerator::new(1024, 768);
        let mut usb_reader: Option<PtpLiveViewReader> = None;
        let mut uvc_reader: Option<UvcLiveReader> = None;
        let mut active_kind = SourceSelection::TestPattern;
        let mut last_usb_retry = Instant::now() - Duration::from_secs(10);
        let mut last_battery_poll = Instant::now() - Duration::from_secs(30);
        let mut cached_battery: Option<u8> = None;

        let mut yuy2_scratch = Vec::with_capacity(1920 * 1080 * 2);
        let mut fps_counter = 0u32;
        let mut fps_window = Instant::now();
        let mut measured_fps = 30.0f32;

        while self.running.load(Ordering::Relaxed) {
            let loop_start = Instant::now();
            let target_src = self.desired_source.read().clone();
            let vcam_on = self.vcam_enabled.load(Ordering::Relaxed);
            if let Some(ref mut w) = vcam_writer {
                if w.is_enabled() != vcam_on {
                    w.set_enabled(vcam_on);
                }
            }

            // Drop reader if user explicitly changed source mode
            if target_src != active_kind {
                usb_reader = None;
                uvc_reader = None;
                *self.active_usb_session.lock() = None;
                active_kind = target_src.clone();
                last_usb_retry = Instant::now() - Duration::from_secs(10);
            }

            // Attempt USB/UVC hotplug connection every 2.0s
            if usb_reader.is_none() && uvc_reader.is_none() {
                match &target_src {
                    SourceSelection::UvcCapture { device_name }
                        if last_usb_retry.elapsed() >= Duration::from_secs(2) =>
                    {
                        last_usb_retry = Instant::now();
                        match UvcLiveReader::open(device_name) {
                            Ok(r) => uvc_reader = Some(r),
                            Err(e) => {
                                tracing::warn!("Apertura UVC/HDMI '{device_name}' fallita: {e}");
                                if let Some(ref w) = vcam_writer {
                                    w.set_reconnecting();
                                }
                            }
                        }
                    }
                    SourceSelection::AutoUsb if last_usb_retry.elapsed() >= Duration::from_secs(2) => {
                        last_usb_retry = Instant::now();
                        match PtpLiveViewReader::open_auto_usb() {
                            Ok(r) => {
                                let probe = r.session().probe_report();
                                cached_battery = probe.battery_percent;
                                *self.last_probe.write() = Some(probe);
                                *self.active_usb_session.lock() = Some(Arc::clone(r.session()));
                                usb_reader = Some(r);
                            }
                            Err(_) => {
                                *self.active_usb_session.lock() = None;
                                if let Some(ref w) = vcam_writer {
                                    w.set_reconnecting();
                                }
                            }
                        }
                    }
                    SourceSelection::UsbDevice { device_id }
                        if last_usb_retry.elapsed() >= Duration::from_secs(2) =>
                    {
                        last_usb_retry = Instant::now();
                        if let Ok(r) = PtpLiveViewReader::open_usb_device(device_id) {
                            let probe = r.session().probe_report();
                            cached_battery = probe.battery_percent;
                            *self.last_probe.write() = Some(probe);
                            usb_reader = Some(r);
                        }
                    }
                    SourceSelection::WifiPtpip { ip }
                        if last_usb_retry.elapsed() >= Duration::from_secs(2) =>
                    {
                        last_usb_retry = Instant::now();
                        match PtpLiveViewReader::open_wifi_ptpip(ip) {
                            Ok(r) => {
                                let probe = r.session().probe_report();
                                cached_battery = probe.battery_percent;
                                *self.last_probe.write() = Some(probe);
                                *self.wifi_session.lock() = Some(Arc::clone(r.session()));
                                usb_reader = Some(r);
                            }
                            Err(e) => {
                                tracing::warn!("Connessione Wi-Fi PTP/IP ({ip}) fallita: {e}");
                                if let Some(ref w) = vcam_writer {
                                    w.set_reconnecting();
                                }
                            }
                        }
                    }
                    SourceSelection::MockXt30 => {
                        if let Ok(r) = PtpLiveViewReader::open_mock_xt30() {
                            let probe = r.session().probe_report();
                            cached_battery = probe.battery_percent;
                            *self.last_probe.write() = Some(probe);
                            usb_reader = Some(r);
                        }
                    }
                    _ => {}
                }
            }

            // Acquire next raw frame (or seamless fallback calibration chart while waiting for X-T30 USB hotplug)
            let mut banner: Option<String> = None;
            let mut conn_state = String::from("Streaming Live");
            let mut cam_model = String::from("Calibration Chart");
            let mut cam_fw = String::from("-");
            let mut conn_mode: Option<CameraConnectionMode> = None;

            let raw_frame: RawVideoFrame = if let Some(ref mut uvc) = uvc_reader {
                cam_model = uvc.device_name().to_string();
                cam_fw = "UVC/HDMI".into();
                conn_state = "Live HDMI / UVC".into();
                match uvc.next_frame() {
                    Ok(f) => f,
                    Err(e) => {
                        tracing::warn!("Stream UVC/HDMI interrotto ({e}), riconnessione...");
                        uvc_reader = None;
                        if let Some(ref w) = vcam_writer {
                            w.set_reconnecting();
                        }
                        conn_state = "Riconnessione HDMI / UVC...".into();
                        test_gen.next_frame()
                    }
                }
            } else if let Some(ref mut reader) = usb_reader {
                conn_mode = Some(reader.session().connection_mode());
                cam_model = format!(
                    "{} {}",
                    reader.session().device_info().manufacturer,
                    reader.session().device_info().model
                );
                cam_fw = reader.session().device_info().device_version.clone();

                if last_battery_poll.elapsed() >= Duration::from_secs(12) {
                    last_battery_poll = Instant::now();
                    if let Some(b) = reader.session().read_battery_percent() {
                        cached_battery = Some(b);
                    }
                }

                if conn_mode == Some(CameraConnectionMode::CardReaderOnly) {
                    banner = Some(
                        "X-T30 rilevata in modalità Card Reader. Nella fotocamera vai su IMPOSTAZ. CONNESSIONE -> MODALITÀ CONNESSIONE -> X WEBCAM."
                            .into(),
                    );
                    conn_state = "Modalità USB errata sulla camera".into();
                    test_gen.next_frame()
                } else if conn_mode == Some(CameraConnectionMode::RawConvBackup) {
                    banner = Some(
                        "X-T30 collegata in modalità USB RAW / BACKUP: ideale per sincronizzare le Ricette C1-C7. Imposta X WEBCAM per il video live."
                            .into(),
                    );
                    conn_state = "Modalità Gestione Ricette (C1-C7)".into();
                    test_gen.next_frame()
                } else {
                    match reader.next_frame() {
                        Ok(f) => f,
                        Err(e) => {
                            tracing::warn!("Stream USB X-T30 interrotto ({e}), attivazione auto-reconnect...");
                            usb_reader = None;
                            if let Some(ref w) = vcam_writer {
                                w.set_reconnecting();
                            }
                            conn_state = "Riconnessione USB automatica...".into();
                            test_gen.next_frame()
                        }
                    }
                }
            } else {
                match target_src {
                    SourceSelection::AutoUsb | SourceSelection::UsbDevice { .. } => {
                        conn_state = "In attesa di X-T30 USB (Pattern Calibrazione attivo)".into();
                        cam_model = "In attesa di FUJIFILM X-T30".into();
                        banner = Some(
                            "Collega e accendi la Fujifilm X-T30 in modalità USB 'X WEBCAM': FujiCam Studio passerà automaticamente al sensore live. Nel frattempo puoi già calibrare LUT e Virtual Camera."
                                .into(),
                        );
                    }
                    SourceSelection::WifiPtpip { ref ip } => {
                        conn_state = format!("In attesa di X-T30 Wi-Fi ({ip}:55740)");
                        cam_model = "Wi-Fi PTP/IP (Ricerca)".into();
                        banner = Some(
                            format!(
                                "Collega il PC all'hotspot Wi-Fi della X-T30 (modalità Wireless Communication) su {ip}:55740. Attenzione: senza Ethernet perderai Internet durante la call."
                            ),
                        );
                    }
                    _ => {
                        conn_state = "Pattern di Calibrazione 4:3 Attivo".into();
                    }
                }
                test_gen.next_frame()
            };

            let current_settings = self.settings.read().clone();
            if let Some(ref mut gpu_engine) = gpu {
                if let Ok(rendered) = gpu_engine.render_frame(
                    raw_frame.width,
                    raw_frame.height,
                    &raw_frame.rgba,
                    &current_settings,
                ) {
                    // Publish YUY2 1080p/720p frame to Windows DirectShow Virtual Camera
                    if vcam_on {
                        if let Some(ref mut writer) = vcam_writer {
                            rgba_to_yuy2(&rendered.vcam_rgba, &mut yuy2_scratch);
                            let _ = writer.publish_yuy2_frame(
                                rendered.vcam_width,
                                rendered.vcam_height,
                                30,
                                &yuy2_scratch,
                            );
                        }
                    }

                    // Keep latest clean 1080p graded frame for lossless PNG snapshots
                    *self.latest_vcam_frame.lock() = Some((
                        rendered.vcam_width,
                        rendered.vcam_height,
                        rendered.vcam_rgba.clone(),
                    ));

                    // Feed active MJPEG AVI recorder if recording
                    let (is_rec, rec_elapsed) = {
                        let mut rec_guard = self.recorder.lock();
                        if let Some(ref mut rec) = *rec_guard {
                            let _ = rec.push_rgba_frame(&rendered.vcam_rgba);
                            (true, rec.elapsed_secs())
                        } else {
                            (false, 0.0)
                        }
                    };

                    // Store latest half-res preview packet for zero-base64 binary IPC fetch
                    *self.latest_preview.lock() = Some(PreviewFramePacket {
                        seq: raw_frame.seq as u32,
                        width: rendered.preview_width,
                        height: rendered.preview_height,
                        rgba: rendered.preview_rgba,
                    });

                    fps_counter += 1;
                    let win_elapsed = fps_window.elapsed().as_secs_f32();
                    if win_elapsed >= 0.5 {
                        measured_fps = fps_counter as f32 / win_elapsed;
                        fps_counter = 0;
                        fps_window = Instant::now();
                    }

                    let vcam_status = vcam_writer
                        .as_ref()
                        .map(|w| w.status())
                        .unwrap_or(VirtualCamStatus {
                            registered_in_os: is_virtual_cam_registered(),
                            active_streaming: false,
                            device_name: "FujiCam Virtual Camera".into(),
                            frames_published: 0,
                        });

                    let mut tel = self.telemetry.write();
                    tel.active_source = target_src;
                    tel.connection_state = conn_state;
                    tel.camera_model = cam_model;
                    tel.firmware_version = cam_fw;
                    tel.connection_mode = conn_mode;
                    tel.battery_percent = cached_battery;
                    tel.wifi_hybrid_connected = self.wifi_session.lock().is_some();
                    tel.input_resolution = format!("{}x{}", raw_frame.width, raw_frame.height);
                    tel.output_resolution =
                        format!("{}x{}", rendered.vcam_width, rendered.vcam_height);
                    tel.fps = measured_fps;
                    tel.decode_ms = raw_frame.decode_time_us as f32 / 1000.0;
                    tel.gpu_ms = rendered.gpu_time_us as f32 / 1000.0;
                    tel.gpu_adapter = gpu_engine.adapter_name().to_string();
                    tel.vcam = vcam_status;
                    tel.histogram = rendered.histogram;
                    tel.guidance_banner = banner;
                    tel.recording = is_rec;
                    tel.recording_elapsed_secs = rec_elapsed;
                    tel.last_media_path = self.last_media_path.read().clone();
                }
            }

            // Pace loop to ~30 FPS when generating synthetic pattern (USB PTP naturally paces to camera clock)
            let frame_budget = Duration::from_millis(33);
            let elapsed = loop_start.elapsed();
            if usb_reader.is_none() && uvc_reader.is_none() && elapsed < frame_budget {
                thread::sleep(frame_budget - elapsed);
            }
        }
    }

    pub fn get_settings(&self) -> RenderSettings {
        self.settings.read().clone()
    }

    pub fn update_settings(&self, next: RenderSettings) {
        *self.settings.write() = next;
    }

    pub fn set_source(&self, src: SourceSelection) {
        *self.desired_source.write() = src;
    }

    pub fn set_vcam_enabled(&self, enabled: bool) {
        self.vcam_enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn telemetry(&self) -> StudioTelemetry {
        self.telemetry.read().clone()
    }

    pub fn probe_report(&self) -> Option<CameraProbeReport> {
        self.last_probe.read().clone()
    }

    /// Packs `[width:u32 LE][height:u32 LE][seq:u32 LE][reserved:u32 LE][RGBA bytes...]` for binary IPC.
    pub fn pack_latest_preview_binary(&self) -> Vec<u8> {
        let guard = self.latest_preview.lock();
        let Some(ref pkt) = *guard else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(16 + pkt.rgba.len());
        out.extend_from_slice(&pkt.width.to_le_bytes());
        out.extend_from_slice(&pkt.height.to_le_bytes());
        out.extend_from_slice(&pkt.seq.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&pkt.rgba);
        out
    }

    pub fn connect_wifi_hybrid(&self, ip: Option<String>) -> Result<CameraProbeReport, String> {
        let target_ip = ip.unwrap_or_else(|| "192.168.0.1".into());
        let transport = FujiWifiPtpipTransport::connect_ip(&target_ip, "FujiCam Studio")
            .map_err(|e| e.to_string())?;
        let session = Arc::new(CameraSession::open(Arc::new(transport)).map_err(|e| e.to_string())?);
        let report = session.probe_report();
        *self.last_probe.write() = Some(report.clone());
        *self.wifi_session.lock() = Some(session);
        Ok(report)
    }

    pub fn trigger_autofocus(&self) -> Result<(), String> {
        if let Some(ref wifi) = *self.wifi_session.lock() {
            return wifi.trigger_autofocus().map_err(|e| e.to_string());
        }
        Err("Collega prima la fotocamera via Wi-Fi PTP/IP: in USB X WEBCAM la X-T30 FW 2.01 non supporta 0xD208.".into())
    }

    pub fn take_photo_snapshot(&self) -> Result<String, String> {
        let (w, h, rgba) = {
            let guard = self.latest_vcam_frame.lock();
            guard
                .as_ref()
                .cloned()
                .ok_or_else(|| "Nessun frame disponibile per lo scatto.".to_string())?
        };
        let path = save_rgba_as_png(w, h, &rgba)?;
        let path_str = path.to_string_lossy().to_string();
        *self.last_media_path.write() = Some(path_str.clone());
        Ok(path_str)
    }

    pub fn set_recording(&self, start: bool) -> Result<String, String> {
        if start {
            let mut rec_guard = self.recorder.lock();
            if let Some(ref r) = *rec_guard {
                return Ok(r.path().to_string_lossy().to_string());
            }
            let (w, h) = {
                let f = self.latest_vcam_frame.lock();
                f.as_ref().map(|(w, h, _)| (*w, *h)).unwrap_or((1920, 1080))
            };
            let rec = AviMjpegRecorder::start(w, h)?;
            let path_str = rec.path().to_string_lossy().to_string();
            *rec_guard = Some(rec);
            *self.last_media_path.write() = Some(path_str.clone());
            Ok(path_str)
        } else {
            let rec_opt = self.recorder.lock().take();
            if let Some(rec) = rec_opt {
                let (path, frames, secs) = rec.finish()?;
                let msg = format!("{} ({} frame, {:.1}s)", path.to_string_lossy(), frames, secs);
                *self.last_media_path.write() = Some(path.to_string_lossy().to_string());
                Ok(msg)
            } else {
                Ok("Nessuna registrazione attiva.".into())
            }
        }
    }

    pub fn list_sd_objects(&self) -> Result<Vec<PtpObjectInfo>, String> {
        let session = {
            let existing = self.active_usb_session.lock().clone();
            if let Some(s) = existing {
                s
            } else {
                let s = Arc::new(open_first_usb_camera().map_err(|e| e.to_string())?);
                *self.active_usb_session.lock() = Some(Arc::clone(&s));
                s
            }
        };
        if session.connection_mode() != CameraConnectionMode::CardReaderOnly {
            // Still try list_storage_objects in case firmware allows browsing; otherwise give clear mode hint
            match session.list_storage_objects() {
                Ok(items) => return Ok(items),
                Err(_) => {
                    return Err(
                        "La fotocamera è in modalità X WEBCAM. Per sfogliare/scaricare la SD imposta sulla X-T30: MENU → IMPOSTAZ. CONNESSIONE → MODALITÀ CONNESSIONE → LETTORE DI SCHEDE USB."
                            .into(),
                    );
                }
            }
        }
        session.list_storage_objects().map_err(|e| e.to_string())
    }

    pub fn download_sd_file(&self, handle: u32, filename: String) -> Result<String, String> {
        let session = {
            let existing = self.active_usb_session.lock().clone();
            if let Some(s) = existing {
                s
            } else {
                let s = Arc::new(open_first_usb_camera().map_err(|e| e.to_string())?);
                *self.active_usb_session.lock() = Some(Arc::clone(&s));
                s
            }
        };

        let dest_dir = sd_import_dir();
        std::fs::create_dir_all(&dest_dir)
            .map_err(|e| format!("Impossibile creare {}: {e}", dest_dir.display()))?;

        let bytes = session.download_object(handle).map_err(|e| e.to_string())?;
        let safe_name = sanitize_sd_filename(&filename, handle);
        let target = dest_dir.join(safe_name);
        std::fs::write(&target, &bytes)
            .map_err(|e| format!("Scrittura {} fallita: {e}", target.display()))?;

        let path_str = target.to_string_lossy().to_string();
        *self.last_media_path.write() = Some(dest_dir.to_string_lossy().to_string());
        Ok(path_str)
    }

    pub fn download_sd_objects(&self, handles: Vec<u32>) -> Result<String, String> {
        if handles.is_empty() {
            return Err("Nessun file selezionato.".into());
        }
        let session = {
            let existing = self.active_usb_session.lock().clone();
            if let Some(s) = existing {
                s
            } else {
                let s = Arc::new(open_first_usb_camera().map_err(|e| e.to_string())?);
                *self.active_usb_session.lock() = Some(Arc::clone(&s));
                s
            }
        };

        let objects = session.list_storage_objects().map_err(|e| e.to_string())?;
        let dest_dir = sd_import_dir();
        std::fs::create_dir_all(&dest_dir)
            .map_err(|e| format!("Impossibile creare {}: {e}", dest_dir.display()))?;
        let mut saved = 0usize;
        for h in handles {
            let Some(meta) = objects.iter().find(|o| o.handle == h) else {
                continue;
            };
            let bytes = session.download_object(h).map_err(|e| e.to_string())?;
            let safe_name = sanitize_sd_filename(&meta.filename, h);
            let target = dest_dir.join(safe_name);
            std::fs::write(&target, &bytes)
                .map_err(|e| format!("Scrittura {} fallita: {e}", target.display()))?;
            saved += 1;
        }
        let msg = format!("{saved} file salvati in {}", dest_dir.to_string_lossy());
        *self.last_media_path.write() = Some(dest_dir.to_string_lossy().to_string());
        Ok(msg)
    }

    pub fn get_sd_thumbnail(&self, handle: u32) -> Result<Vec<u8>, String> {
        if let Some(cached) = self.sd_thumb_cache.lock().get(&handle) {
            return Ok(cached.clone());
        }
        let session = {
            let existing = self.active_usb_session.lock().clone();
            if let Some(s) = existing {
                s
            } else {
                let s = Arc::new(open_first_usb_camera().map_err(|e| e.to_string())?);
                *self.active_usb_session.lock() = Some(Arc::clone(&s));
                s
            }
        };
        let mut bytes = session.download_object_thumb(handle).map_err(|e| e.to_string())?;
        if bytes.len() >= 2 && !(bytes[0] == 0xFF && bytes[1] == 0xD8) {
            if let Some(soi) = bytes
                .windows(2)
                .take(512)
                .position(|w| w[0] == 0xFF && w[1] == 0xD8)
            {
                bytes.drain(0..soi);
            }
        }
        if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
            self.sd_thumb_cache.lock().insert(handle, bytes.clone());
            Ok(bytes)
        } else {
            Err("Miniatura JPEG non disponibile".into())
        }
    }

    pub fn set_camera_property(&self, prop_code: u16, value: i32) -> Result<(), String> {
        if let Some(ref wifi) = *self.wifi_session.lock() {
            let pv = if value < 0 {
                PtpPropertyValue::Int16(value as i16)
            } else {
                PtpPropertyValue::UInt16(value as u16)
            };
            return wifi
                .set_property_value(prop_code, &pv)
                .map_err(|e| e.to_string());
        }
        Err("Collega il bridge Wi-Fi PTP/IP o una camera con proprietà RW sbloccate.".into())
    }
}

#[cfg(windows)]
pub fn locate_dshow_dll() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("fujicam_dshow.dll");
            if sibling.exists() {
                return sibling;
            }
        }
    }
    PathBuf::from("target/release/fujicam_dshow.dll")
}

pub fn register_vcam(unregister: bool) -> Result<bool, String> {
    #[cfg(windows)]
    {
        let dll = locate_dshow_dll();
        if unregister {
            unregister_virtual_cam_elevated(&dll).map_err(|e| e.to_string())?;
        } else {
            register_virtual_cam_elevated(&dll).map_err(|e| e.to_string())?;
        }
        thread::sleep(Duration::from_millis(600));
        Ok(is_virtual_cam_registered())
    }
    #[cfg(target_os = "linux")]
    {
        let _ = unregister;
        if is_virtual_cam_registered() {
            Ok(true)
        } else {
            Err("Su Linux esegui `sudo ./scripts/setup-linux-vcam.sh` per attivare v4l2loopback e le regole udev Fujifilm.".into())
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = unregister;
        if is_virtual_cam_registered() {
            Ok(true)
        } else {
            Err("Su macOS il buffer POSIX /tmp/fujicam_studio_video.shm è attivo, ma la CoreMediaIO Camera Extension non risulta installata. Esegui `bash scripts/install-macos-vcam.sh` e approva l'estensione in Impostazioni di Sistema > Generali > Elementi di apertura ed estensioni > Estensioni fotocamera. Su macOS con SIP completo l'attivazione richiede firma Developer ID e notarizzazione: vedi driver/macos-camera-extension/README.md.".into())
        }
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = unregister;
        Ok(false)
    }
}

fn sanitize_sd_filename(raw: &str, handle: u32) -> String {
    let cleaned: String = raw
        .trim()
        .replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|', '\0'], "_")
        .trim_end_matches(['.', ' '])
        .to_string();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        format!("file_{handle}.bin")
    } else {
        cleaned
    }
}

pub fn list_hardware_sources() -> (Vec<DiscoveredCamera>, Vec<UvcDeviceInfo>) {
    let usb = discover_usb_cameras().unwrap_or_default();
    let uvc = enumerate_uvc_capture_devices();
    (usb, uvc)
}

pub fn default_studio_presets() -> Vec<StudioPreset> {
    vec![
        StudioPreset {
            id: "clean_daylight".into(),
            name: "Daylight Nitido 1080p".into(),
            settings: RenderSettings {
                cas_sharpness: 0.50,
                lut_id: "none".into(),
                contrast: 1.04,
                ..RenderSettings::default()
            },
        },
        StudioPreset {
            id: "reala_ace_clean".into(),
            name: "REALA ACE Clean".into(),
            settings: RenderSettings {
                cas_sharpness: 0.48,
                lut_id: "reala_ace".into(),
                lut_strength: 0.90,
                contrast: 1.02,
                ..RenderSettings::default()
            },
        },
        StudioPreset {
            id: "classic_neg_editorial".into(),
            name: "Classic Neg Studio".into(),
            settings: RenderSettings {
                cas_sharpness: 0.45,
                lut_id: "classic_neg".into(),
                lut_strength: 0.82,
                wb_temp: 0.06,
                shadows: 0.10,
                vignette: 0.18,
                ..RenderSettings::default()
            },
        },
        StudioPreset {
            id: "bleach_bypass_drama".into(),
            name: "Bleach Bypass Cinema".into(),
            settings: RenderSettings {
                cas_sharpness: 0.52,
                lut_id: "eterna_bleach_bypass".into(),
                lut_strength: 0.88,
                vignette: 0.22,
                ..RenderSettings::default()
            },
        },
        StudioPreset {
            id: "eterna_call".into(),
            name: "Eterna Soft Cinema".into(),
            settings: RenderSettings {
                cas_sharpness: 0.35,
                lut_id: "eterna_cinema".into(),
                lut_strength: 0.90,
                highlights: -0.15,
                shadows: 0.12,
                ..RenderSettings::default()
            },
        },
        StudioPreset {
            id: "acros_mono".into(),
            name: "Acros Silver B&W".into(),
            settings: RenderSettings {
                cas_sharpness: 0.58,
                lut_id: "acros_punch".into(),
                lut_strength: 1.0,
                contrast: 1.08,
                vignette: 0.25,
                ..RenderSettings::default()
            },
        },
    ]
}

pub fn catalog_data() -> (Vec<LutPresetInfo>, Vec<FujiCustomRecipe>, Vec<StudioPreset>) {
    (
        builtin_lut_catalog(),
        builtin_xt30_recipes(),
        default_studio_presets(),
    )
}
