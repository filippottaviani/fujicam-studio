# Changelog

All notable changes to **FujiCam Studio** will be documented in this file.

## [Unreleased]

### Added
- **Hardware-free desktop startup flags & env vars:** `--mock` / `FUJICAM_MOCK=1` (simulated X-T30), `--test-pattern` / `--chart`, and `--source <alias>` / `FUJICAM_SOURCE` (`auto-usb`, `mock-xt30`, `test-pattern`, `uvc:<name>`, `wifi:<ip>`, `usb:<id>`) to launch FujiCam Studio without a physical camera.
- **Root `justfile`:** grouped recipes for frontend install/build/dev, Rust workspace check/clippy/test, release builds (including DirectShow DLL on Windows), hardware-free desktop launches, CLI mock probes, and virtual-camera setup scripts.
- **Architecture documentation:** `docs/ARCHITECTURE.md` with end-to-end source → GPU/WGSL → virtual-camera pipeline diagrams, crate map, shared-memory layout, IPC contract, and extension points.
- **Community infrastructure:** GitHub Discussions enabled with category form templates for OS troubleshooting, LUTs/recipes, and camera compatibility reports, plus `docs/COMMUNITY.md`, issue-template contact links, and starter `good first issue` / `help wanted` tasks.

## [0.2.0] - 2026-12-27

### Added
- **SD Card Photo / RAW / Video Downloader over PTP / `WinUSB`:** browse and download `JPG`, `RAF`, `MOV`, and `MP4` directly from the camera in `USB CARD READER` mode without switching Windows drivers back to MTP.
- **Cached JPEG Thumbnail Previews (`GetThumb 0x100A`):** fast in-memory cached previews in the `SD Card` tab.
- **Live Download Progress Bar & Cancel:** shows current file name, file count, percentage, and MB transferred with clean cancellation support.
- **Cross-Platform Media Folder Fallback:** automatically falls back from `Pictures/FujiCam Studio` → `OneDrive/Pictures/FujiCam Studio` → `Downloads/FujiCam Studio` when Windows Controlled Folder Access or OneDrive blocks `Pictures`.
- **Native Windows Installer Bundling:** `tauri.windows.conf.json` bundles `fujicam_dshow.dll` and Virtual Camera registration scripts inside MSI/NSIS installers.
- **Windows 11 Media Foundation Probe:** runtime `MFCreateVirtualCamera` detection module (`mf_vcam_windows.rs`).

### Fixed
- **SD Download Stall & UI Freeze:** eliminated full SD card rescans per file (`download_sd_file`), stopped background thumbnail polling when downloading starts, moved USB SD transfers to `spawn_blocking`, and reused a 256 KB bulk read buffer with a 5000 ms data timeout.
- **Black Screen on Startup:** moved `useCallback` hooks before the early `if (!data) return` in `App.tsx`.
- **Linux / macOS CI:** resolved Unix-only unused imports and `clippy::needless_return` warnings.

## [0.1.0] - 2026-12-26

### Added
- Native USB-C PTP Live View (`libusb` / `WinUSB`) verified on **FUJIFILM X-T30 (FW 2.01)** at `1024×768 @ 11.7 FPS`.
- Real-time `wgpu` 16:9 GPU pipeline with Catmull-Rom upscaling and **AMD FidelityFX CAS** sharpening.
- **17 built-in 3D LUTs** inspired by modern & classic Fujifilm film simulations (`REALA ACE`, `Nostalgic Neg`, `Classic Neg`, `Classic Chrome`, `Eterna`, `Eterna Bleach Bypass`, `F-Log2 Base`, `PROVIA`, `Velvia`, `ASTIA`, `PRO Neg. Hi/Std`, `Acros + R/Y/G`, `Sepia`) plus custom `.cube` loader.
- Preview-only **Focus Peaking (`P`)** and **2.5× Focus Check Loupe (`F`)**.
- Local **Photo Snapshot (PNG)** and **Video Recording (AVI MJPEG)** with **`0s` / `3s` / `10s`** countdown timer and persistent folder feedback.
- Optional **Wi-Fi PTP/IP** (`:55740` / `:55742`) and **Micro-HDMI / UVC** capture card sources.
- Cross-platform Virtual Camera layer (Windows DirectShow COM DLL, Linux `v4l2loopback`, macOS POSIX SHM).
- Essential flat **Bento UI** with `React.memo`, `useCallback`, `useMemo`, and CSS containment optimizations.
- English open-source docs, contributor guide, compatibility matrix, issue/PR templates, CI, and release workflows.
