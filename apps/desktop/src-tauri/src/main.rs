#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod engine;
mod recorder;
mod startup;

use engine::{
    catalog_data, list_hardware_sources, register_vcam, StudioEngine, StudioPreset, StudioTelemetry,
};
use fujicam_ptp::{CameraProbeReport, DiscoveredCamera, FujiCustomRecipe, PtpObjectInfo};
use fujicam_render::{LutPresetInfo, RenderSettings};
use fujicam_sources::{SourceSelection, UvcDeviceInfo};
use serde::Serialize;
use std::sync::Arc;
use tauri::ipc::Response;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, State, WindowEvent};

#[derive(Serialize)]
struct BootstrapPayload {
    settings: RenderSettings,
    telemetry: StudioTelemetry,
    luts: Vec<LutPresetInfo>,
    recipes: Vec<FujiCustomRecipe>,
    presets: Vec<StudioPreset>,
    usb_cameras: Vec<DiscoveredCamera>,
    uvc_devices: Vec<UvcDeviceInfo>,
}

#[tauri::command]
fn get_bootstrap(engine: State<'_, Arc<StudioEngine>>) -> BootstrapPayload {
    let (luts, recipes, presets) = catalog_data();
    let (usb_cameras, uvc_devices) = list_hardware_sources();
    BootstrapPayload {
        settings: engine.get_settings(),
        telemetry: engine.telemetry(),
        luts,
        recipes,
        presets,
        usb_cameras,
        uvc_devices,
    }
}

#[tauri::command]
fn get_telemetry(engine: State<'_, Arc<StudioEngine>>) -> StudioTelemetry {
    engine.telemetry()
}

#[tauri::command]
fn get_latest_preview_frame(engine: State<'_, Arc<StudioEngine>>) -> Response {
    Response::new(engine.pack_latest_preview_binary())
}

#[tauri::command]
fn update_render_settings(settings: RenderSettings, engine: State<'_, Arc<StudioEngine>>) {
    engine.update_settings(settings);
}

#[tauri::command]
fn select_video_source(source: SourceSelection, engine: State<'_, Arc<StudioEngine>>) {
    engine.set_source(source);
}

#[tauri::command]
fn toggle_virtual_camera(enabled: bool, engine: State<'_, Arc<StudioEngine>>) {
    engine.set_vcam_enabled(enabled);
}

#[tauri::command]
fn install_or_remove_vcam(unregister: bool) -> Result<bool, String> {
    register_vcam(unregister)
}

#[tauri::command]
fn refresh_hardware_devices() -> (Vec<DiscoveredCamera>, Vec<UvcDeviceInfo>) {
    list_hardware_sources()
}

#[tauri::command]
fn get_camera_probe_report(engine: State<'_, Arc<StudioEngine>>) -> Option<CameraProbeReport> {
    engine.probe_report()
}

#[tauri::command]
fn connect_hybrid_wifi(
    ip: Option<String>,
    engine: State<'_, Arc<StudioEngine>>,
) -> Result<CameraProbeReport, String> {
    engine.connect_wifi_hybrid(ip)
}

#[tauri::command]
fn trigger_remote_autofocus(engine: State<'_, Arc<StudioEngine>>) -> Result<(), String> {
    engine.trigger_autofocus()
}

#[tauri::command]
fn take_photo_snapshot(engine: State<'_, Arc<StudioEngine>>) -> Result<String, String> {
    engine.take_photo_snapshot()
}

#[tauri::command]
fn set_video_recording(start: bool, engine: State<'_, Arc<StudioEngine>>) -> Result<String, String> {
    engine.set_recording(start)
}

#[tauri::command]
fn get_media_output_dir() -> String {
    recorder::media_output_dir().to_string_lossy().to_string()
}

#[tauri::command]
fn open_media_output_dir() -> Result<(), String> {
    let dir = recorder::media_output_dir();
    open_folder_in_os(&dir)
}

#[tauri::command]
fn get_sd_import_dir() -> String {
    recorder::sd_import_dir().to_string_lossy().to_string()
}

#[tauri::command]
fn open_sd_import_dir() -> Result<(), String> {
    let dir = recorder::sd_import_dir();
    open_folder_in_os(&dir)
}

#[tauri::command]
async fn list_sd_objects(engine: State<'_, Arc<StudioEngine>>) -> Result<Vec<PtpObjectInfo>, String> {
    let eng = Arc::clone(&engine);
    tauri::async_runtime::spawn_blocking(move || eng.list_sd_objects())
        .await
        .map_err(|e| format!("Task SD fallito: {e}"))?
}

#[tauri::command]
async fn download_sd_objects(
    handles: Vec<u32>,
    engine: State<'_, Arc<StudioEngine>>,
) -> Result<String, String> {
    let eng = Arc::clone(&engine);
    tauri::async_runtime::spawn_blocking(move || eng.download_sd_objects(handles))
        .await
        .map_err(|e| format!("Task download fallito: {e}"))?
}

#[tauri::command]
async fn download_sd_file(
    handle: u32,
    filename: String,
    engine: State<'_, Arc<StudioEngine>>,
) -> Result<String, String> {
    let eng = Arc::clone(&engine);
    tauri::async_runtime::spawn_blocking(move || eng.download_sd_file(handle, filename))
        .await
        .map_err(|e| format!("Task download fallito: {e}"))?
}

#[tauri::command]
async fn get_sd_thumbnail(handle: u32, engine: State<'_, Arc<StudioEngine>>) -> Result<Response, String> {
    let eng = Arc::clone(&engine);
    let bytes = tauri::async_runtime::spawn_blocking(move || eng.get_sd_thumbnail(handle))
        .await
        .map_err(|e| format!("Task miniatura fallito: {e}"))?;
    match bytes {
        Ok(b) => Ok(Response::new(b)),
        Err(_) => Ok(Response::new(Vec::new())),
    }
}

fn open_folder_in_os(dir: &std::path::Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg(dir)
            .spawn()
            .map_err(|e| format!("Impossibile aprire la cartella: {e}"))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(dir)
            .spawn()
            .map_err(|e| format!("Impossibile aprire la cartella: {e}"))?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map_err(|e| format!("Impossibile aprire la cartella: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
fn set_remote_camera_prop(
    prop_code: u16,
    value: i32,
    engine: State<'_, Arc<StudioEngine>>,
) -> Result<(), String> {
    engine.set_camera_property(prop_code, value)
}

fn setup_system_tray(app: &tauri::App) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, "show", "Apri FujiCam Studio", true, None::<&str>)?;
    let preset_neutral = MenuItem::with_id(app, "lut_none", "Look: Sensore Puro", true, None::<&str>)?;
    let preset_cneg = MenuItem::with_id(app, "lut_cneg", "Look: Classic Neg", true, None::<&str>)?;
    let preset_eterna = MenuItem::with_id(app, "lut_eterna", "Look: Eterna Cinema", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "Esci completamente", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &show_item,
            &preset_neutral,
            &preset_cneg,
            &preset_eterna,
            &quit_item,
        ],
    )?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("FujiCam Studio — Virtual Camera Engine")
        .on_menu_event(|app, event| {
            let engine = app.state::<Arc<StudioEngine>>();
            match event.id.as_ref() {
                "show" => {
                    if let Some(w) = app.get_webview_window("main") {
                        let _ = w.show();
                        let _ = w.set_focus();
                    }
                }
                "lut_none" => {
                    let mut s = engine.get_settings();
                    s.lut_id = "none".into();
                    engine.update_settings(s);
                }
                "lut_cneg" => {
                    let mut s = engine.get_settings();
                    s.lut_id = "classic_neg".into();
                    engine.update_settings(s);
                }
                "lut_eterna" => {
                    let mut s = engine.get_settings();
                    s.lut_id = "eterna_cinema".into();
                    engine.update_settings(s);
                }
                "quit" => {
                    app.exit(0);
                }
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                if let Some(w) = tray.app_handle().get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.set_focus();
                }
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }
    let _ = builder.build(app)?;
    Ok(())
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();

    let initial_source = match startup::startup_source_from_process() {
        Ok(source) => source,
        Err(message) => {
            tracing::error!("{message}");
            eprintln!("FujiCam Studio: {message}");
            std::process::exit(2);
        }
    };
    tracing::info!("Sorgente iniziale desktop: {initial_source:?}");
    let engine = StudioEngine::start_with_source(initial_source);

    tauri::Builder::default()
        .manage(engine)
        .setup(|app| {
            let _ = setup_system_tray(app);
            Ok(())
        })
        .on_window_event(|window, event| {
            // Keep Virtual Camera streaming smoothly in Windows System Tray when main window is closed
            if let WindowEvent::CloseRequested { api, .. } = event {
                let _ = window.hide();
                api.prevent_close();
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap,
            get_telemetry,
            get_latest_preview_frame,
            update_render_settings,
            select_video_source,
            toggle_virtual_camera,
            install_or_remove_vcam,
            refresh_hardware_devices,
            get_camera_probe_report,
            connect_hybrid_wifi,
            trigger_remote_autofocus,
            take_photo_snapshot,
            set_video_recording,
            get_media_output_dir,
            open_media_output_dir,
            get_sd_import_dir,
            open_sd_import_dir,
            list_sd_objects,
            download_sd_objects,
            download_sd_file,
            get_sd_thumbnail,
            set_remote_camera_prop,
        ])
        .run(tauri::generate_context!())
        .expect("error while running FujiCam Studio");
}
