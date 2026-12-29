# Architecture

FujiCam Studio turns a Fujifilm camera feed into a color-graded 16:9 virtual webcam while showing a low-latency preview and local capture controls in a Tauri/React desktop UI. The pipeline is split into small Rust crates so that protocol work, frame sources, GPU rendering, and virtual-camera transports can be tested and extended independently.

## End-to-End Pipeline

```mermaid
flowchart LR
    subgraph INPUT["Video Sources"]
        USB["Fujifilm X-Series USB-C<br/>PTP X WEBCAM (WinUSB / libusb / WPD)"]
        WIFI["Wi-Fi PTP/IP<br/>:55740 control + :55742 MJPEG"]
        UVC["Micro-HDMI / UVC capture card<br/>Windows Media Foundation"]
        CHART["TestPatternGenerator<br/>1024x768 4:3 calibration chart"]
        MOCK["MockXt30Transport<br/>simulated X-T30 PTP session"]
    end

    PTP["crates/fujicam-ptp<br/>CameraSession + PtpTransport<br/>PTP/vendor opcodes, probe, SD card, recipes"]
    SRC["crates/fujicam-sources<br/>PtpLiveViewReader / UvcLiveReader<br/>zune-jpeg MJPEG decode"]
    RAW["RawVideoFrame<br/>RGBA8 + seq + timestamps + decode_ms"]

    subgraph DESKTOP["apps/desktop/src-tauri (fujicam-studio)"]
        ENGINE["StudioEngine pipeline thread<br/>source hotplug + fallback + telemetry"]
        SET["RenderSettings<br/>Arc&lt;RwLock&gt;"]
        RENDER["crates/fujicam-render<br/>GpuRenderEngine (wgpu)<br/>Pass 1: scale/framing + grade + 3D LUT<br/>Pass 2: AMD CAS + clean VCam + HUD preview"]
        SNAP["Recorder<br/>PNG snapshot / MJPEG AVI"]
        PREVIEW["Half-res preview packet<br/>binary IPC"]
    end

    VCAM["crates/fujicam-vcam<br/>RGBA to YUY2 + VirtualCamWriter"]
    SHM["Windows Win32 SHM<br/>Local\FujiCamStudio_VideoShm_v1<br/>3x 1080p YUY2 slots + event"]
    DS["driver/windows-dshow<br/>fujicam_dshow.dll<br/>C++ DirectShow COM filter"]
    APPS["OBS / Discord / Zoom<br/>Meet / Teams"]
    V4L2["Linux v4l2loopback<br/>/dev/video10 YUYV"]
    MAC["macOS POSIX SHM<br/>/tmp/fujicam_studio_video.shm<br/>SHM_VERSION=1, 3x 1080p YUY2 slots"]
    MCAM["driver/macos-camera-extension<br/>Swift CoreMediaIO Camera Extension<br/>+ FujiCamStudioVcam host app<br/>1920x1080 / 1280x720 yuvs @ 30 fps<br/>Standby / Reconnecting slate"]
    UI["apps/desktop<br/>Tauri v2 + React 19 + TypeScript<br/>Viewfinder, color/framing/camera/SD panels"]

    USB --> PTP
    WIFI --> PTP
    MOCK --> PTP
    PTP --> SRC
    UVC --> SRC
    CHART --> SRC
    SRC --> RAW --> ENGINE
    SET --> ENGINE
    ENGINE --> RENDER
    RENDER --> SNAP
    RENDER --> PREVIEW --> UI
    RENDER --> VCAM
    VCAM --> SHM --> DS --> APPS
    VCAM --> V4L2
    VCAM --> MAC --> MCAM --> APPS
    UI <-->|"Tauri commands + binary preview fetch"| ENGINE
```

### Frame Path In One Sentence

A `CameraSession` (or `TestPatternGenerator`) produces a `RawVideoFrame`; `StudioEngine` uploads it to `GpuRenderEngine`, whose WGSL compute passes output a clean `vcam_rgba` frame and a half-resolution preview `preview_rgba`; the clean frame is converted to YUY2 for the OS virtual camera and recorder, while the preview is fetched by the React viewfinder over binary Tauri IPC.

## Crate Map

| Crate / App | Responsibility | Key Entry Points |
|---|---|---|
| `crates/fujicam-ptp` | PTP/ISO 15740 protocol, Fujifilm vendor opcodes, camera probing, SD card objects, X-Trans IV C1–C7 recipe models, Wi-Fi PTP/IP, mock camera | `CameraSession`, `PtpTransport`, `discover_usb_cameras`, `FujiWifiPtpipTransport`, `MockXt30Transport`, `builtin_xt30_recipes` |
| `crates/fujicam-sources` | Unified source abstraction and frame readers; MJPEG decode; calibration chart; UVC enumeration | `SourceSelection`, `RawVideoFrame`, `PtpLiveViewReader`, `UvcLiveReader`, `TestPatternGenerator`, `decode_mjpeg_to_rgba` |
| `crates/fujicam-render` | Headless wgpu render engine: framing, color grading, 3D LUT, CAS, preview overlays, histogram, YUY2 conversion | `GpuRenderEngine`, `RenderSettings`, `RenderedFrame`, `Lut3D`, `builtin_lut_catalog`, `rgba_to_yuy2` |
| `crates/fujicam-vcam` | Cross-platform virtual camera writer and registration helpers | `VirtualCamWriter`, `SharedVideoHeader`, `VirtualCamStatus`, `is_virtual_cam_registered` |
| `driver/windows-dshow` | 64-bit Windows DirectShow COM source filter reading the shared-memory ring buffer | `DllGetClassObject`, `DllRegisterServer`, `src/dshow_filter.cpp` |
| `driver/macos-camera-extension` | Swift CoreMediaIO Camera Extension (`.systemextension`) + minimal host helper app, CLI build/install/uninstall/test scripts, offline YUY2/SHM/slate self-test | `Sources/Extension/CameraExtension.swift`, `FramePump.swift`, `SHMReader.swift`, `SlateRenderer.swift`, `Sources/Host/main.swift` |
| `crates/fujicam-cli` | Hardware-free/real diagnostic CLI: device list, probe (text/JSON), live-view benchmarks, protocol probes, recipe export | `fujicam-cli probe --mock --json`, `fujicam-cli devices`, `fujicam-cli recipes --export` |
| `apps/desktop/src-tauri` | Desktop backend: engine thread, Tauri commands, system tray, recorder, startup flags | `StudioEngine`, `main.rs`, `engine.rs`, `recorder.rs`, `startup.rs` |
| `apps/desktop` | React 19 + TypeScript UI, Vite build, binary preview rendering | `src/App.tsx`, `src/lib/bridge.ts`, `src/components/` |

Dependency direction for the core pipeline:

```text
fujicam-cli ──────────────► fujicam-ptp
fujicam-sources ──────────► fujicam-ptp
fujicam-render            (independent; wgpu + WGSL)
fujicam-vcam              (independent; OS shared memory / V4L2)
fujicam-studio (Tauri) ───► fujicam-ptp, fujicam-sources, fujicam-render, fujicam-vcam
driver/windows-dshow ─────► C++ filter compiled into fujicam_dshow.dll (shares SHM layout with fujicam-vcam)
driver/macos-camera-extension ─► Swift Camera Extension + host app (shares SHM layout with fujicam-vcam)
```

## 1. Source Ingestion (`fujicam-ptp` + `fujicam-sources`)

`SourceSelection` is the user-facing source enum shared with the frontend:

| Variant | Reader / Transport | Notes |
|---|---|---|
| `AutoUsb` | `PtpLiveViewReader::open_auto_usb()` → `open_first_usb_camera()` | Preferred hardware path. On Windows with `fujicam-ptp/libusb` (or `libusb-vendored`), enumerates WinUSB-bound Fujifilm devices first, then falls back to Windows WPD. |
| `UsbDevice { device_id }` | `open_usb_camera(device_id)` | Explicit device selection from the UI/combo box. |
| `UvcCapture { device_name }` | `UvcLiveReader` → Windows Media Foundation `IMFSourceReader` (`uvc_windows.rs`) | Micro-HDMI capture cards; Linux/macOS UVC live capture is not wired yet (enumeration only on Linux). |
| `WifiPtpip { ip }` | `FujiWifiPtpipTransport` (`:55740`) + optional `FujiWifiLiveViewStream` (`:55742` MJPEG) | Falls back to PTP/IP command polling if the MJPEG port is unavailable. |
| `TestPattern` | `TestPatternGenerator::new(1024, 768)` | Built-in ColorChecker swatches, luma ramp, checkerboard/frequency bars, focus reticle, animated motion bar. Works with zero hardware. |
| `MockXt30` | `PtpLiveViewReader::open_mock_xt30()` → `MockXt30Transport` | Exercises the full `CameraSession` protocol path (probe report, live-view JPEG cycle, battery) with a tiny simulated JPEG. |

USB transport details (`crates/fujicam-ptp`):

- `protocol.rs` — PTP container encoding/decoding, operation codes, device property descriptors, Fujifilm-specific constants and model lookup (`0x04CB` vendor ID).
- `transport.rs` — `PtpTransport` trait plus `MockXt30Transport`.
- `libusb_unix.rs` — Linux sysfs enumeration (`usb:BBB:DDD:...`) and `rusb` bulk PTP transport on Linux/macOS (and Windows with WinUSB via the `libusb`/`libusb-vendored` feature).
- `wpd_windows.rs` — Windows Portable Devices fallback for read-only inspection and zero-Zadig discovery; avoids raw `OpenSession` because WPD already manages a PTP session.
- `wifi_ptpip.rs` — Fujifilm Wi-Fi PTP/IP handshake and MJPEG live-view stream.
- `recipes.rs` — serializable C1–C7 custom film recipe models and defaults.

`PtpLiveViewReader::next_frame()` obtains an MJPEG frame (`0x1018` / `0x101C` / `0x1009` cycle or Wi-Fi stream), decodes it with `zune-jpeg` into RGBA8 (handling RGB24, RGBA32, and grayscale), and returns a `RawVideoFrame` with timing metadata. `UvcLiveReader` returns RGBA frames directly from Media Foundation.

### Hardware-Free Startup

The desktop app parses startup options in `apps/desktop/src-tauri/src/startup.rs`:

```bash
# Simulated X-T30 PTP session
cargo run -p fujicam-studio -- --mock
# or: FUJICAM_MOCK=1 cargo run -p fujicam-studio
# or: FUJICAM_SOURCE=mock-xt30 cargo run -p fujicam-studio

# Built-in 4:3 calibration chart
cargo run -p fujicam-studio -- --test-pattern
# or: cargo run -p fujicam-studio -- --chart
# or: FUJICAM_SOURCE=chart cargo run -p fujicam-studio

# Explicit source alias (also available from the UI)
cargo run -p fujicam-studio -- --source "uvc:Elgato Cam Link 4K"
cargo run -p fujicam-studio -- --source wifi:192.168.0.1
```

Priority is CLI flag/argument → `FUJICAM_SOURCE` → `FUJICAM_MOCK=1` → `AutoUsb`. The selected source is passed to `StudioEngine::start_with_source()` and remains switchable at runtime from the UI (`select_video_source`).

## 2. Desktop Engine Thread (`apps/desktop/src-tauri`)

`StudioEngine` is created in `main.rs` and managed as Tauri state (`Arc<StudioEngine>`). Its `pipeline_loop` runs on a dedicated thread named `fujicam-studio-pipeline`:

1. **Read shared state** — current `RenderSettings` (`RwLock`), desired `SourceSelection` (`RwLock`), virtual-camera enabled flag (`AtomicBool`), and stop flag.
2. **Source switch / hotplug** — if the requested source changed, existing readers/sessions are dropped. Hardware sources retry every 2 seconds; `MockXt30` opens immediately. While waiting (or if a stream fails), the loop seamlessly falls back to the calibration chart so the virtual camera never shows a blank frame.
3. **Acquire `RawVideoFrame`** — from UVC, PTP, Wi-Fi, mock, or test pattern. Camera connection modes are checked: `CardReaderOnly` and `RawConvBackup` show guidance banners and use the fallback chart, while `WebcamOrTether` streams live view. Battery is polled periodically.
4. **GPU render** — `GpuRenderEngine::render_frame(width, height, &rgba, &settings)` returns a `RenderedFrame`.
5. **Fan out results**:
   - **Virtual camera** — if enabled, `rgba_to_yuy2(&vcam_rgba)` is published via `VirtualCamWriter`.
   - **Snapshot buffer** — latest clean `vcam_rgba` is retained for lossless PNG snapshots.
   - **Recorder** — active `AviMjpegRecorder` receives the clean RGBA frame (MJPEG AVI with `idx1`).
   - **Preview IPC** — half-resolution `preview_rgba` is stored in `latest_preview` for `get_latest_preview_frame`.
   - **Telemetry** — source, camera model/firmware, mode, battery, input/output resolution, FPS, decode/GPU milliseconds, adapter name, virtual-camera status, histogram, recording state, and guidance banner are written to `StudioTelemetry`.
6. **Pacing** — synthetic sources are paced to ~30 FPS (`33 ms` frame budget); USB PTP naturally paces to the camera clock (about 11.7 FPS on X-T30 Gen 1).

Other engine entry points used by Tauri commands:

- `connect_wifi_hybrid`, `trigger_autofocus`, `set_camera_property` — Wi-Fi PTP/IP control.
- `list_sd_objects`, `get_sd_thumbnail`, `download_sd_file`, `download_sd_objects` — SD card browser/downloader via the active USB session, run through `spawn_blocking` in `main.rs`; thumbnails are cached in memory.
- `take_photo_snapshot`, `set_recording` — local PNG / MJPEG AVI capture under `~/Pictures/FujiCam Studio` with OneDrive/Downloads fallback.
- `register_vcam` — platform-specific elevation/registration helper (Windows UAC `regsvr32`, Linux status check, macOS Camera Extension status check + `scripts/install-macos-vcam.sh` guidance).

The main window hides to the system tray on close so the virtual camera keeps streaming.

## 3. GPU Render Pipeline (`fujicam-render` + `shader.wgsl`)

`GpuRenderEngine` owns a headless `wgpu` device/queue, a uniform buffer, cached source and target textures, and two compute pipelines compiled from `crates/fujicam-render/src/shader.wgsl`. Rendering is fully headless (no surface swapchain), which also allows the GPU test in `fujicam-render`.

### Pass 1 — `pass1_grade_and_scale`

Dispatched at `16×16` workgroups over the output resolution:

1. Compute normalized output UV; apply horizontal mirror and vertical flip.
2. Apply aspect mapping: `Fill16x9` (crop excess top/bottom for zero black bars), `FitOriginal` (letterbox/pillarbox), or `Stretch`.
3. Apply zoom and clamped pan, then sample the source with **Catmull-Rom bicubic** weights implemented as four hardware-filtered bilinear taps.
4. Color grade chain:
   - sRGB → linear, photographic **Exposure** (`exp2(exposure_ev)`)
   - **White balance** temperature + tint gain matrix
   - Highlights / shadows masks
   - Contrast around middle gray
   - Saturation around Rec.709 luminance
   - **3D LUT** sampled from a `texture_3d<f32>` (`.cube` loaded via `cube_loader.rs` or one of the 17 built-ins; mixed by `lut_strength`)
   - Optical vignette
5. Write the graded output to the `graded_out` `rgba8unorm` storage texture. Out-of-bounds UVs get a dark studio fill.

### Pass 2 — `pass2_cas_and_outputs`

Dispatched over the same output resolution:

1. Apply a 5-tap cross **AMD FidelityFX CAS** filter to `graded_in` (strength mapped from `cas_sharpness`).
2. Write the pristine result to `vcam_out` (the virtual camera output never contains preview HUD overlays).
3. For even coordinates, downsample 2×2 into `preview_out` and optionally draw preview-only **Focus Peaking** and **Zebras** overlays.

The CPU then copies both textures into padded buffers, strips row padding, and returns `RenderedFrame { vcam_rgba, preview_rgba, histogram, gpu_time_us }`. The histogram is computed on the half-resolution preview (`64` bins each for luma/R/G/B). `rgba_to_yuy2` performs integer BT.709 studio-range RGBA → YUY2 conversion for the virtual camera and recorder path.

LUT files are resolved by `resolve_lut_by_id_or_path` (built-in id or `.cube` path) and cached/uploaded as a 3D texture when the active LUT changes.

## 4. Virtual Camera Output (`fujicam-vcam` + platform drivers)

The virtual camera contract is a **1920×1080 max, 3-slot, lock-free triple buffer** of YUY2 frames, always converted from the clean post-CAS frame:

| Platform | Writer | Consumer |
|---|---|---|
| **Windows** | `WinSharedMemoryWriter`: Win32 file mapping `Local\FujiCamStudio_VideoShm_v1`, event `Local\FujiCamStudio_FrameEvt_v1`, atomic header (`magic=0x46554A49` `"FUJI"`, `version=1`, `state` 0 Standby / 1 Streaming / 2 Reconnecting, `write_index`, `frame_seq`, `timestamp_100ns`, width/height/FPS, `PIXFMT_YUY2`), followed by 3 × `1920×1080×2` byte slots. | `fujicam_dshow.dll` (built from `driver/windows-dshow`), a 64-bit DirectShow COM filter (`CLSID {8F4C7F92-4E3B-4A91-9D6B-2F1E8A30C5D1}`) registered via `regsvr32` (`scripts/register-vcam.ps1`). Apps enumerate it as **FujiCam Virtual Camera**. When the stream is not live it serves a Standby/Reconnecting slate. |
| **Linux** | `v4l2_linux.rs`: finds a `v4l2loopback` device (preferring label `FujiCam Virtual Camera`) and writes YUYV frames via V4L2 output format negotiation. | Any V4L2 app reading `/dev/video10` (created by `scripts/setup-linux-vcam.sh`). |
| **macOS** | `shm_macos.rs`: POSIX file-backed SHM at `/tmp/fujicam_studio_video.shm` using the same 72-byte header + 3 × `1920×1080×2` slot layout (`SHM_VERSION=1`). | `driver/macos-camera-extension`: Swift `CMIOExtensionProvider`-based `.systemextension` embedded in the minimal `FujiCamStudioVcam.app` host. It advertises `1920x1080` and `1280x720` packed YUY2 (`kCVPixelFormatType_422YpCbCr8_yuvs`, FourCC `yuvs`) at 30 fps, validates/maps the SHM file read-only, scales in YUY2 macropixels when needed, and serves the Standby/Reconnecting slate when SHM is missing/invalid/not streaming. A 30 fps `DispatchSourceTimer` on a serial queue sends host-clock-timed `CMSampleBuffer`s; `stopStream()` cancels the timer and releases pools. The host helper activates/deactivates/statuses the extension through `OSSystemExtensionManager` (`--activate` / `--deactivate` / `--status` + AppKit window) and is built/signed with `scripts/build-macos-vcam.sh` (`VERSION`, `BUILD`, `ARCHS`, `SIGN_IDENTITY`, `TEAM_ID`, `SANDBOX`). The extension is intentionally non-sandboxed because App Sandbox blocks `/tmp`; ad-hoc builds are for local development/offline self-test, while stock macOS activation requires Developer ID signing + notarization (or reduced SIP for experiments). |

Windows 11 probes (`mf_vcam_windows.rs`) check whether `MFCreateVirtualCamera` is available in `mfsensorgroup.dll` at runtime. Classic DirectShow filters do not appear in the UWP Windows 11 Camera app; a Media Foundation backend is an open contribution area.

The shared header layout is mirrored in Rust (`SharedVideoHeader` in `fujicam-vcam`), C++ (`SharedVideoHeader` in `dshow_filter.cpp`), and Swift (`FujiCamConfig` constants + explicit byte offsets in `SHMReader.swift`). Any change to that contract requires updating all three sides and bumping `SHM_VERSION` (kept at `1`; the macOS extension did not require a header bump). The Linux and macOS writers are unchanged by the Camera Extension addition.

## 5. Frontend and IPC (`apps/desktop`)

The UI is a Vite + React 19 + TypeScript Bento layout built into static assets embedded by Tauri. `apps/desktop/src-tauri` exposes commands consumed by `apps/desktop/src/lib/bridge.ts`:

| UI need | Command(s) |
|---|---|
| Initial state/catalogs | `get_bootstrap` (settings, telemetry, 17 LUTs, C1–C7 recipes, studio presets, hardware lists) |
| Live telemetry (500 ms poll) | `get_telemetry` |
| Viewfinder frames (~canvas draw loop) | `get_latest_preview_frame` → binary response: `16-byte header` (`width:u32 LE`, `height:u32 LE`, `seq:u32 LE`, reserved) followed by half-res RGBA8 bytes (no base64) |
| Render settings | `update_render_settings` (called on every slider/preset change) |
| Source/vcam controls | `select_video_source`, `toggle_virtual_camera`, `install_or_remove_vcam`, `refresh_hardware_devices` |
| Camera probe / recipes | `get_camera_probe_report`, `connect_hybrid_wifi`, `trigger_remote_autofocus`, `set_remote_camera_prop` |
| Capture | `take_photo_snapshot`, `set_video_recording`, `get_media_output_dir`, `open_media_output_dir` |
| SD card | `list_sd_objects`, `get_sd_thumbnail`, `download_sd_file`, `download_sd_objects`, `get_sd_import_dir`, `open_sd_import_dir` |

In a plain browser (without Tauri runtime), `bridge.ts` falls back to in-memory defaults so the UI still builds/previews; preview and hardware features require the Tauri shell.

## 6. CLI Diagnostics (`fujicam-cli`)

`fujicam-cli` is a separate binary over `fujicam-ptp`:

- `devices` — list discovered Fujifilm USB cameras (libusb/WinUSB and WPD).
- `probe [--mock] [--wifi] [--json] [--bench-secs N]` — device info, supported operations/properties, battery, live-view capability, optional FPS/MJPEG benchmark. `--mock` exercises the full report path without hardware.
- `recipes [--export file.json]` — inspect/export built-in X-Trans IV C1–C7 recipes.
- `test-lv`, `test-stream`, `test-focus`, `bench-modes` — hardware protocol diagnostics; these are intended for real cameras and must respect the safety notes in `CONTRIBUTING.md` (no undocumented vendor opcodes without a data phase).

## 7. Extension Points

- **New camera body:** implement/verify discovery and Live View handling in `fujicam-ptp`, add PID/model hints in `protocol.rs`, then record results in `docs/COMPATIBILITY.md`.
- **New video source:** add a `SourceSelection` variant and reader in `fujicam-sources`, wire the match arm in `StudioEngine::pipeline_loop`, and mirror the enum in `apps/desktop/src/types/studio.ts`.
- **New LUT / grading control:** add procedural LUT in `cube_loader.rs` (or improve `.cube` parsing), extend `RenderSettings` and `GradeUniforms`, and update `shader.wgsl` plus the React controls.
- **New virtual-camera backend:** implement a writer in `fujicam-vcam` and plug it into `VirtualCamWriter`; for Windows 11 Media Foundation use `mf_vcam_windows.rs` as the capability probe starting point. For macOS Camera Extension work, see `driver/macos-camera-extension/README.md` (self-test: `scripts/test-macos-vcam.sh`; sandbox/container SHM and Developer ID notarization are open follow-ups).
- **New UI panel:** add a component under `apps/desktop/src/components/`, expose data through a Tauri command in `main.rs`, and keep `bridge.ts` typed with `src/types/studio.ts`.

## Related Documents

- [`README.md`](../README.md) — features, build/run quickstart, platform setup.
- [`driver/macos-camera-extension/README.md`](../driver/macos-camera-extension/README.md) — macOS Camera Extension build, self-test, signing/notarization, and install/uninstall notes.
- [`CONTRIBUTING.md`](../CONTRIBUTING.md) — hardware-free development, PR checks, hardware safety rules.
- [`docs/COMPATIBILITY.md`](COMPATIBILITY.md) — verified and untested camera bodies.
- [`docs/COMMUNITY.md`](COMMUNITY.md) — GitHub Discussions categories and templates.
