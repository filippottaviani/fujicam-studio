export type AspectMode = "fill16x9" | "fit_original" | "stretch";

export interface RenderSettings {
  output_width: number;
  output_height: number;
  aspect_mode: AspectMode;
  zoom: number;
  pan_x: number;
  pan_y: number;
  mirror_horizontal: boolean;
  flip_vertical: boolean;
  cas_sharpness: number;
  exposure_ev: number;
  wb_temp: number;
  wb_tint: number;
  contrast: number;
  highlights: number;
  shadows: number;
  saturation: number;
  vignette: number;
  lut_id: string;
  lut_strength: number;
  show_focus_peaking: boolean;
  show_zebras: boolean;
  zebra_threshold: number;
}

export type SourceSelection =
  | { kind: "auto_usb" }
  | { kind: "usb_device"; device_id: string }
  | { kind: "test_pattern" }
  | { kind: "mock_xt30" }
  | { kind: "uvc_capture"; device_name: string }
  | { kind: "wifi_ptpip"; ip: string };

export interface RgbHistogram {
  luma: number[];
  red: number[];
  green: number[];
  blue: number[];
}

export interface VirtualCamStatus {
  registered_in_os: boolean;
  active_streaming: boolean;
  device_name: string;
  frames_published: number;
}

export type CameraConnectionMode =
  | "webcam_or_tether"
  | "raw_conv_backup"
  | "card_reader_only"
  | "wireless_ptp_ip";

export interface StudioTelemetry {
  active_source: SourceSelection;
  connection_state: string;
  camera_model: string;
  firmware_version: string;
  connection_mode: CameraConnectionMode | null;
  battery_percent: number | null;
  wifi_hybrid_connected: boolean;
  input_resolution: string;
  output_resolution: string;
  fps: number;
  decode_ms: number;
  gpu_ms: number;
  gpu_adapter: string;
  vcam: VirtualCamStatus;
  histogram: RgbHistogram;
  guidance_banner: string | null;
  recording: boolean;
  recording_elapsed_secs: number;
  last_media_path: string | null;
}

export interface LutPresetInfo {
  id: string;
  name: string;
  category: string;
  description: string;
}

export interface FujiCustomRecipe {
  slot: number;
  name: string;
  film_simulation: string;
  grain_effect: string;
  color_chrome_effect: string;
  dynamic_range: string;
  white_balance: {
    mode: string;
    kelvin: number;
    shift_red: number;
    shift_blue: number;
  };
  highlight_tone: number;
  shadow_tone: number;
  color: number;
  sharpness: number;
  noise_reduction: number;
}

export interface StudioPreset {
  id: string;
  name: string;
  settings: RenderSettings;
}

export interface DiscoveredCamera {
  device_id: string;
  vendor_id: number;
  product_id: number;
  model_hint: string;
  transport_kind: string;
}

export interface UvcDeviceInfo {
  name: string;
  symbolic_link: string;
}

export interface PtpDevicePropDesc {
  property_code: number;
  property_name: string;
  data_type: number;
  writable: boolean;
  current_value: { type: string; value: unknown };
}

export interface CameraProbeReport {
  transport_name: string;
  connection_mode: CameraConnectionMode;
  device_info: {
    manufacturer: string;
    model: string;
    device_version: string;
    serial_number: string;
    operations_supported: number[];
  };
  properties: PtpDevicePropDesc[];
  battery_percent: number | null;
  liveview_capable: boolean;
}

export interface BootstrapPayload {
  settings: RenderSettings;
  telemetry: StudioTelemetry;
  luts: LutPresetInfo[];
  recipes: FujiCustomRecipe[];
  presets: StudioPreset[];
  usb_cameras: DiscoveredCamera[];
  uvc_devices: UvcDeviceInfo[];
}

export interface PtpObjectInfo {
  handle: number;
  storage_id: number;
  object_format: number;
  size_bytes: number;
  filename: string;
  capture_date: string;
  image_width: number;
  image_height: number;
  is_directory: boolean;
  format_label: string;
}
