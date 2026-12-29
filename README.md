# FujiCam Studio

[![CI](https://github.com/filippottaviani/fujicam-studio/actions/workflows/ci.yml/badge.svg)](https://github.com/filippottaviani/fujicam-studio/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)

**FujiCam Studio** is an open-source, cross-platform desktop client for using the **Fujifilm X-T30** (and other X-Series cameras) as a high-quality webcam, live color-grading monitor, and local capture studio — going far beyond the official *FUJIFILM X Webcam 2* app.

Built with **Rust**, **Tauri v2**, **React 19 / TypeScript**, and **`wgpu`**, it combines native USB-C PTP Live View streaming, a real-time **1080p 16:9 GPU pipeline** (Catmull-Rom + **AMD CAS** sharpening), **17 built-in Fujifilm-inspired 3D LUTs** (plus custom `.cube` files), **Focus Assist**, local **Photo/Video capture with timer**, optional **Wi-Fi PTP/IP** and **Micro-HDMI / UVC** support, and a virtual camera output for OBS, Discord, Zoom, Meet, and Teams.

![FujiCam Studio — Bento UI, GPU Pipeline & 17 Fujifilm 3D LUTs](docs/assets/screenshot.png)

## Key Features

- **Native USB-C PTP Live View (`libusb` / `WinUSB`)**
  - Verified on real **FUJIFILM X-T30 (Gen 1, FW 2.01)** at **`1024×768 @ 11.7 FPS`** unique frames (full native USB Live View resolution — far cleaner than cropped defaults).
  - Automatic frame refresh loop (`0x1018` / `0x101C` → `0x1009`), live battery readout (`0xD36B`), and clean `Drop` shutdown so the camera never hangs.
  - Native `libusb` support on **Linux** and **macOS**; **WinUSB** via Zadig on **Windows** (with Windows WPD fallback for read-only inspection).
- **Real-Time GPU Pipeline (`wgpu` / WGSL)**
  - **Smart 4:3 → 16:9 Framing** with zero black bars, interactive drag-to-pan, scroll-to-zoom, mirror/flip, **Catmull-Rom bicubic upscaling**, and **AMD FidelityFX CAS** sharpening.
  - **17 Built-in 3D LUTs (`33×33×33`)** inspired by modern & classic Fujifilm film simulations:
    - *X-Trans V / New:* **REALA ACE**, **Nostalgic Neg Amber**
    - *Fujifilm Heritage:* **Classic Neg (Superia)**, **Classic Chrome**
    - *Cinema:* **Eterna**, **Eterna Bleach Bypass**, **F-Log2 → Rec.709 Base**
    - *Classic & Portrait:* **PROVIA**, **Velvia**, **ASTIA**, **PRO Neg. Hi**, **PRO Neg. Std**
    - *Monochrome:* **Acros + Red / Yellow / Green Filter**, **Sepia Heritage**
    - Plus **custom `.cube` LUT loader** from disk and parametric grading (EV, WB Temp/Tint, Contrast, Highlights, Shadows, Saturation, Vignette).
- **Focus Assist (Preview-Only)**
  - GPU-accelerated **Focus Peaking** (`P`) and interactive **2.5× Focus Check Loupe** (`F`) — click/drag inside the viewfinder to inspect sharpness without affecting the Virtual Camera output.
- **Local Capture with Countdown Timer**
  - **Take Photo** (lossless 1080p graded **PNG**) and **Record Video** (graded **AVI MJPEG** with `idx1` index) directly to `Pictures/FujiCam Studio/` (with automatic fallback to `OneDrive/Pictures` or `Downloads` on protected Windows setups), with **`0s` / `3s` / `10s`** countdown timer, shutter flash, persistent save status, and one-click folder open.
- **Built-in SD Card Downloader (No Driver Switching!)**
  - Browse and download **JPG**, **RAF**, **MOV**, and **MP4** directly from the camera's SD card in `USB CARD READER` mode over **`WinUSB` / `libusb`** — never uninstall WinUSB to copy photos again.
  - Includes **cached JPEG thumbnail previews (`0x100A`)**, **async USB I/O** (`spawn_blocking` + reused 256 KB bulk buffer), a **real-time progress bar** (filename, file count, MB, %), and a **Cancel** button.
- **Multiple Video Sources**
  - **USB-C PTP** (X-T30 native `X WEBCAM` mode)
  - **Micro-HDMI / UVC Capture Cards** (Windows Media Foundation reader — unlocks **1080p @ 30/60 FPS**!)
  - **Wi-Fi PTP/IP** (`:55740` command / `:55742` MJPEG live view + experimental `0xD208` AF-S trigger)
  - **Built-in 4:3 Calibration Chart** & **Mock X-T30** mode for developing and testing without hardware — launch directly with `--mock`/`--test-pattern` or `FUJICAM_SOURCE` (see [Run Without Hardware](#run-without-hardware)).
- **Virtual Camera**
  - **Windows:** 64-bit DirectShow COM filter (`fujicam_dshow.dll`) with lock-free Triple-Buffer shared memory & Standby/Reconnecting slate.
  - **Linux:** `v4l2loopback` YUYV writer (`/dev/video10`).
  - **macOS:** Swift CoreMediaIO Camera Extension (`FujiCam Virtual Camera`, 1080p/720p YUY2 @ 30 fps) embedded in a minimal host app, reading the POSIX shared-memory triple-buffer (`/tmp/fujicam_studio_video.shm`) and serving Standby/Reconnecting slates.
  - **Local macOS contributor workflow:** CLI build + offline SHM/scaling/slate self-test without a physical camera or Apple Developer account; real activation/distribution requires Developer ID signing and notarization (see [`driver/macos-camera-extension/README.md`](driver/macos-camera-extension/README.md)).

## Camera Setup (Fujifilm X-T30)

1. Turn on the camera and go to **`MENU → SET UP → CONNECTION SETTING → CONNECTION MODE`**.
2. Select **`X WEBCAM`** for USB-C Live View (or **`USB RAW CONV. / BACKUP RESTORE`** for recipe backup experiments).
3. For automatic continuous autofocus over USB, set the front focus selector to **`C` (AF-C)** and enable **`FACE/EYE DETECTION ON`**.
4. **Windows only:** Bind the **`WinUSB`** driver to the `X-T30` interface (`04CB:02E3`) using [Zadig](https://zadig.akeo.ie/) so `libusb` can communicate directly with the camera. *(Linux/macOS do not need Zadig.)*

## Known Limitations (X-T30 Gen 1, FW 2.01)

- **~11.7 FPS ceiling over USB-C:** The X-T30 firmware physically takes ~85 ms per `1024×768` JPEG frame in `X WEBCAM` mode. For `1080p @ 60 FPS`, use a **Micro-HDMI → USB (UVC) capture card**.
- **No remote AF over USB `X WEBCAM`:** Hardware probing confirmed `0x500A`, `0xD1B8`, `0xD208`, `0xD209`, and `0xD21B` return `0x200A (DevicePropNotSupported)`. Use `AF-C` + Eye Detect on-body, or the **Focus Peaking / 2.5× Loupe** tools for manual focus.
- **Windows 11 built-in Camera app:** Classic DirectShow filters work with **OBS Studio, Discord, Zoom, Chrome/Edge (Google Meet), Microsoft Teams, and Slack**. The UWP Windows 11 Camera app ignores DirectShow and requires Media Foundation (`MFCreateVirtualCamera`).
- **Wi-Fi PTP/IP:** Connecting to the camera's 2.4 GHz hotspot disables internet unless your PC uses Ethernet.

See [`docs/COMPATIBILITY.md`](docs/COMPATIBILITY.md) for verified hardware details and other Fujifilm bodies.

## Build from Source

### Prerequisites
- **Rust** (stable toolchain) & **Cargo**
- **Node.js 22+** & **npm**
- **Windows:** MinGW-w64 (UCRT) or MSVC build tools + WebView2 runtime
- **Linux:** `libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf libusb-1.0-0-dev pkg-config libgtk-3-dev`
- **macOS:** Xcode Command Line Tools (`xcode-select --install`) for the Swift Camera Extension, plus `brew install libusb pkg-config`

### Build & Run

The repository ships a root [`justfile`](justfile) that groups frontend, Rust, test, mock-mode, and virtual-camera tasks. Install [`just`](https://just.systems/man/en/) (for example `cargo install just`), then:

```bash
just frontend-install   # npm ci in apps/desktop
just build              # release desktop app + CLI (+ DirectShow DLL on Windows)
just build-cli          # release CLI diagnostic tool
just check              # cargo check workspace (excluding Windows-only dshow crate)
just clippy             # clippy -D warnings on core crates
just test               # core crate tests + desktop startup parser tests
just test-all           # additionally runs GPU render tests
just probe-mock         # quick hardware-free CLI probe (mock X-T30, JSON)
just vcam-setup         # run the virtual-camera setup script for your OS
just vcam-macos-build   # (macOS) build host app + Camera Extension + offline test
just vcam-macos-test    # (macOS) offline SHM/scaling/slate self-test, no install
just vcam-macos-install # (macOS) copy app to /Applications and request activation
just vcam-macos-uninstall # (macOS) deactivate extension and remove the app
```

Equivalent manual commands:

```bash
# 1. Build the React frontend
cd apps/desktop
npm ci
npm run build
cd ../..

# 2. Build the desktop app (with bundled libusb on Windows;
#    on Linux/macOS replace with --features fujicam-ptp/libusb)
cargo build --release -p fujicam-studio --features fujicam-ptp/libusb-vendored

# 3. Build the Windows DirectShow Virtual Camera DLL (Windows only)
cargo build --release -p fujicam-dshow

# 4. Build the CLI diagnostic & probe tool
cargo build --release -p fujicam-cli --features fujicam-ptp/libusb-vendored
```

Register the Virtual Camera on Windows (requires Administrator / UAC):

```powershell
powershell -ExecutionPolicy Bypass -File scripts/register-vcam.ps1
# or: just vcam-setup
```

On Linux, configure `v4l2loopback` and udev rules:

```bash
sudo ./scripts/setup-linux-vcam.sh
# or: just vcam-setup
```

### macOS Virtual Camera (CoreMediaIO Camera Extension)

The macOS virtual camera lives in [`driver/macos-camera-extension`](driver/macos-camera-extension/README.md). It builds with the Command Line Tools (no Xcode project required), publishes `1920x1080` and `1280x720` packed YUY2 at 30 fps, reads `/tmp/fujicam_studio_video.shm` using the unchanged `SHM_VERSION=1` contract, and renders the Standby/Reconnecting slate when the writer is absent or invalid.

```bash
# Build the host app + embedded extension + offline tool (no Apple account needed)
./scripts/build-macos-vcam.sh
# or: just vcam-macos-build

# Hardware-free self-test of SHM validation, YUY2 scaling, and slate rendering
./scripts/test-macos-vcam.sh
# or: just vcam-macos-test

# Build (unless SKIP_BUILD=1), copy to /Applications, request activation
./scripts/install-macos-vcam.sh
# or: just vcam-macos-install
# Approve in System Settings > General > Login Items & Extensions > Camera Extensions.

# Deactivate and remove
./scripts/uninstall-macos-vcam.sh
# or: just vcam-macos-uninstall
```

The host app (`/Applications/FujiCamStudioVcam.app`) also has **Activate / Deactivate / Status / Open Login Items & Extensions** buttons and CLI flags `--activate`, `--deactivate`, `--status` (plus `--help`).

**Signing and activation limits:** The default build is ad-hoc signed (`SIGN_IDENTITY=-`, placeholder empty `TEAM_ID`). It builds and runs the offline self-test locally, but stock macOS 13+ with full SIP normally refuses to activate third-party system extensions unless they are signed with a Developer ID Application certificate and notarized. Local experiments may use `DEV_MODE=1 ./scripts/install-macos-vcam.sh` (`systemextensionsctl developer on`) and/or reduced SIP, which weaken system security and are not a supported user install path. For distribution, set e.g. `SIGN_IDENTITY="Developer ID Application: Your Name (ABCDE12345)" TEAM_ID="ABCDE12345"` with your own values (placeholders shown), then notarize and staple as described in the driver README. The extension is intentionally not App Sandboxed because the sandbox blocks `/tmp` SHM; a sandbox-compatible app-group/container SHM path is a future hardening follow-up.

### Run Without Hardware

The desktop app can start directly on a synthetic source, without a Fujifilm camera attached:

```bash
# Simulated X-T30 PTP session (probe report, battery, live-view frame cycle)
cargo run -p fujicam-studio -- --mock
# or: just run-mock
# or: FUJICAM_MOCK=1 cargo run -p fujicam-studio
# or: FUJICAM_SOURCE=mock-xt30 cargo run -p fujicam-studio

# Built-in 1024x768 4:3 ColorChecker / luma / focus calibration chart
cargo run -p fujicam-studio -- --test-pattern
# or: just run-chart
# or: FUJICAM_SOURCE=chart cargo run -p fujicam-studio

# Explicit source aliases (CLI takes priority over FUJICAM_SOURCE / FUJICAM_MOCK)
cargo run -p fujicam-studio -- --source "uvc:Elgato Cam Link 4K"
cargo run -p fujicam-studio -- --source wifi:192.168.0.1
```

Supported `--source` / `FUJICAM_SOURCE` aliases: `auto-usb`, `test-pattern` (`chart`, `pattern`), `mock-xt30` (`mock`), `uvc:<device_name>`, `wifi:<ip>`, and `usb:<device_id>`. The source can still be changed at any time from the desktop UI.

Quick CLI diagnostic without hardware:

```bash
./target/release/fujicam-cli probe --mock
# or: just probe-mock
```

## Architecture

See [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) for the end-to-end pipeline diagram (source → decoding → wgpu/WGSL GPU passes → virtual camera and preview IPC), crate responsibilities, shared-memory layout, and extension points.

| Path | Description |
|---|---|
| `crates/fujicam-ptp` | ISO 15740 PTP + Fujifilm vendor protocol (`0x04CB`), `libusb`/WinUSB, Windows WPD, Wi-Fi PTP/IP, C1–C7 recipe models, Mock X-T30 |
| `crates/fujicam-sources` | Unified frame sources (`zune-jpeg` SIMD MJPEG decoder, Windows Media Foundation UVC/HDMI reader, calibration pattern) |
| `crates/fujicam-render` | Headless `wgpu` compute pipeline (Catmull-Rom 16:9, AMD CAS, 3D LUT `.cube`, histogram, Focus Peaking, Zebras) |
| `crates/fujicam-vcam` | Cross-platform virtual camera IPC (Win32 triple-buffer SHM, Linux `v4l2loopback`, macOS POSIX SHM) |
| `driver/windows-dshow` | 64-bit Windows DirectShow COM filter (`fujicam_dshow.dll`) |
| `driver/macos-camera-extension` | Swift CoreMediaIO Camera Extension + minimal host app, CLI build/test/install/uninstall scripts, offline self-test |
| `crates/fujicam-cli` | CLI hardware probe, FPS benchmark, and recipe export |
| `apps/desktop` | Tauri v2 + React 19 / TypeScript Bento desktop UI & local PNG/AVI recorder |

## Community & Contributing

Join **[GitHub Discussions](https://github.com/filippottaviani/fujicam-studio/discussions)** for OS troubleshooting, LUT/recipe sharing, and camera compatibility chat — see [`docs/COMMUNITY.md`](docs/COMMUNITY.md) for the categories and form conventions.

Contributions are welcome — especially **camera compatibility reports** from other Fujifilm X-Series and GFX owners, and contributors picking up [`good first issue`](https://github.com/filippottaviani/fujicam-studio/labels/good%20first%20issue) or [`help wanted`](https://github.com/filippottaviani/fujicam-studio/labels/help%20wanted) tasks. Please read [`CONTRIBUTING.md`](CONTRIBUTING.md) before opening a pull request.

## License

Dual-licensed under **[MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE)**.
