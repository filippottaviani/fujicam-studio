import { invoke } from "@tauri-apps/api/core";
import type {
  BootstrapPayload,
  CameraProbeReport,
  DiscoveredCamera,
  PtpObjectInfo,
  RenderSettings,
  SourceSelection,
  StudioTelemetry,
  UvcDeviceInfo,
} from "../types/studio";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

const FALLBACK_SETTINGS: RenderSettings = {
  output_width: 1920,
  output_height: 1080,
  aspect_mode: "fill16x9",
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
  lut_id: "none",
  lut_strength: 0.85,
  show_focus_peaking: false,
  show_zebras: false,
  zebra_threshold: 0.95,
};

export async function fetchBootstrap(): Promise<BootstrapPayload> {
  if (isTauriRuntime()) {
    return invoke<BootstrapPayload>("get_bootstrap");
  }
  const hist = Array.from({ length: 64 }, (_, i) =>
    Math.round(40 + 35 * Math.sin(i * 0.14) + (i > 12 && i < 52 ? 25 : 5))
  );
  return {
    settings: FALLBACK_SETTINGS,
    telemetry: {
      active_source: { kind: "auto_usb" },
      connection_state: "Preview Web (Avvia binario Tauri per USB WPD)",
      camera_model: "FUJIFILM X-T30 (Simulata)",
      firmware_version: "1.41",
      connection_mode: "webcam_or_tether",
      battery_percent: 86,
      wifi_hybrid_connected: false,
      input_resolution: "1024x768",
      output_resolution: "1920x1080",
      fps: 30.0,
      decode_ms: 0.9,
      gpu_ms: 0.7,
      gpu_adapter: "Web Canvas Preview",
      vcam: {
        registered_in_os: false,
        active_streaming: true,
        device_name: "FujiCam Virtual Camera",
        frames_published: 420,
      },
      histogram: { luma: hist, red: hist, green: hist, blue: hist },
      guidance_banner:
        "Collega la Fujifilm X-T30 in modalità USB 'X WEBCAM': FujiCam Studio passerà automaticamente al flusso del sensore X-Trans IV.",
      recording: false,
      recording_elapsed_secs: 0,
      last_media_path: null,
    },
    luts: [
      {
        id: "none",
        name: "Neutral (Sensore Puro)",
        category: "Standard",
        description: "Nessuna LUT applicata.",
      },
      {
        id: "classic_neg",
        name: "Classic Neg (Superia Look)",
        category: "Fujifilm Heritage",
        description: "Ombre verde-ciano fredde e mezzitoni ambrati.",
      },
      {
        id: "classic_chrome",
        name: "Classic Chrome Reportage",
        category: "Fujifilm Heritage",
        description: "Cieli profondi e incarnati editoriali.",
      },
      {
        id: "eterna_cinema",
        name: "Eterna Cinema Studio",
        category: "Cinema",
        description: "Roll-off morbido sulle alte luci per call lunghe.",
      },
      {
        id: "nostalgic_neg",
        name: "Nostalgic Neg Amber",
        category: "Fujifilm Heritage",
        description: "Alte luci dorate e ombre morbide.",
      },
      {
        id: "acros_punch",
        name: "Acros Silver B&W",
        category: "Monochrome",
        description: "Bianco e nero ad alto micro-contrasto.",
      },
    ],
    recipes: [
      {
        slot: 1,
        name: "Kodachrome 64",
        film_simulation: "classic_chrome",
        grain_effect: "weak",
        color_chrome_effect: "strong",
        dynamic_range: "dr200",
        white_balance: { mode: "Daylight", kelvin: 5200, shift_red: 2, shift_blue: -5 },
        highlight_tone: 1,
        shadow_tone: 2,
        color: 2,
        sharpness: 1,
        noise_reduction: -4,
      },
      {
        slot: 2,
        name: "Eterna Studio",
        film_simulation: "eterna_cinema",
        grain_effect: "off",
        color_chrome_effect: "weak",
        dynamic_range: "dr400",
        white_balance: { mode: "Kelvin", kelvin: 5400, shift_red: 1, shift_blue: -2 },
        highlight_tone: -1,
        shadow_tone: 1,
        color: 2,
        sharpness: 0,
        noise_reduction: -2,
      },
    ],
    presets: [
      { id: "clean_daylight", name: "Daylight Nitido 1080p", settings: FALLBACK_SETTINGS },
      {
        id: "classic_neg_editorial",
        name: "Classic Neg Studio",
        settings: { ...FALLBACK_SETTINGS, lut_id: "classic_neg", vignette: 0.18 },
      },
    ],
    usb_cameras: [],
    uvc_devices: [],
  };
}

export async function fetchTelemetry(): Promise<StudioTelemetry | null> {
  if (!isTauriRuntime()) return null;
  return invoke<StudioTelemetry>("get_telemetry");
}

export async function fetchLatestPreviewFrame(): Promise<ArrayBuffer | null> {
  if (!isTauriRuntime()) return null;
  return invoke<ArrayBuffer>("get_latest_preview_frame");
}

export async function pushRenderSettings(settings: RenderSettings): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("update_render_settings", { settings });
}

export async function selectSource(source: SourceSelection): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("select_video_source", { source });
}

export async function setVirtualCamEnabled(enabled: boolean): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("toggle_virtual_camera", { enabled });
}

export async function installOrRemoveVirtualCam(unregister: boolean): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>("install_or_remove_vcam", { unregister });
}

export async function refreshHardwareDevices(): Promise<[DiscoveredCamera[], UvcDeviceInfo[]]> {
  if (!isTauriRuntime()) return [[], []];
  return invoke<[DiscoveredCamera[], UvcDeviceInfo[]]>("refresh_hardware_devices");
}

export async function fetchCameraProbeReport(): Promise<CameraProbeReport | null> {
  if (!isTauriRuntime()) return null;
  return invoke<CameraProbeReport | null>("get_camera_probe_report");
}

export async function connectHybridWifi(ip?: string): Promise<CameraProbeReport> {
  return invoke<CameraProbeReport>("connect_hybrid_wifi", { ip: ip ?? null });
}

export async function triggerRemoteAutofocus(): Promise<void> {
  return invoke<void>("trigger_remote_autofocus");
}

export async function takePhotoSnapshot(): Promise<string> {
  if (!isTauriRuntime()) return "Preview Web (nessun file salvato)";
  return invoke<string>("take_photo_snapshot");
}

export async function setVideoRecording(start: boolean): Promise<string> {
  if (!isTauriRuntime()) return "Preview Web";
  return invoke<string>("set_video_recording", { start });
}

export async function getMediaOutputDir(): Promise<string> {
  if (!isTauriRuntime()) return "Immagini/FujiCam Studio";
  return invoke<string>("get_media_output_dir");
}

export async function openMediaOutputDir(): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("open_media_output_dir");
}

export async function getSdImportDir(): Promise<string> {
  if (!isTauriRuntime()) return "Immagini/FujiCam Studio/SD Import";
  return invoke<string>("get_sd_import_dir");
}

export async function openSdImportDir(): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("open_sd_import_dir");
}

export async function listSdObjects(): Promise<PtpObjectInfo[]> {
  if (!isTauriRuntime()) return [];
  return invoke<PtpObjectInfo[]>("list_sd_objects");
}

export async function downloadSdObjects(handles: number[]): Promise<string> {
  if (!isTauriRuntime()) return "Preview Web";
  return invoke<string>("download_sd_objects", { handles });
}

export async function downloadSdFile(handle: number, filename: string): Promise<string> {
  if (!isTauriRuntime()) return "Preview Web";
  return invoke<string>("download_sd_file", { handle, filename });
}

export async function fetchSdThumbnailUrl(handle: number): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  try {
    const buf = await invoke<ArrayBuffer>("get_sd_thumbnail", { handle });
    if (!buf || buf.byteLength < 64) return null;
    return URL.createObjectURL(new Blob([buf], { type: "image/jpeg" }));
  } catch {
    return null;
  }
}

export async function setRemoteCameraProp(propCode: number, value: number): Promise<void> {
  await invoke("set_remote_camera_prop", { propCode, value });
}
