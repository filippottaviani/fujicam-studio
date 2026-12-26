# Changelog

All notable changes to **FujiCam Studio** will be documented in this file.

## [0.1.1] - 2026-12-26

### Added
- Native Windows installer bundling (`tauri.windows.conf.json`) including `fujicam_dshow.dll` and Virtual Camera registration scripts.
- Windows 11 Media Foundation Virtual Camera (`MFCreateVirtualCamera`) runtime capability probe in `fujicam-vcam`.
- High-resolution app icons (`128x128.png`, `128x128@2x.png`) for cross-platform installers.
- Screenshot and badges in `README.md`.

### Fixed
- **Black screen on startup:** moved `useCallback` hooks before the early `if (!data) return` in `App.tsx` to satisfy React Rules of Hooks.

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
