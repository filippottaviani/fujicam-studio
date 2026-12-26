# Contributing to FujiCam Studio

Thank you for your interest in contributing to **FujiCam Studio**! Every bug report, camera probe dump, LUT improvement, and pull request helps make this open-source client better for the entire Fujifilm community.

## How You Can Help

- **Report compatibility for another Fujifilm body** (X-T3, X-T4, X-T5, X-T30 II, X-S10, X100V/VI, GFX, etc.) by opening a *Camera Compatibility Report* issue with your `fujicam-cli probe --json` output.
- **Linux & macOS testing:** Verify `libusb`, `v4l2loopback`, and POSIX shared memory on real hardware.
- **New 3D LUTs & recipes:** Improve Fujifilm film simulation approximations in `crates/fujicam-render/src/cube_loader.rs`.
- **UI & accessibility:** Refine keyboard navigation, layout polish, and low-overhead rendering in `apps/desktop/src/`.
- **Media Foundation Virtual Camera (Windows 11):** Help add an `MFCreateVirtualCamera` backend so FujiCam Studio also appears in the built-in Windows 11 Camera app.

## Developing Without a Physical Camera

You can run and test almost the entire codebase without owning a Fujifilm camera:

```bash
# Test the PTP layer and probe report with the built-in mock X-T30
cargo run -p fujicam-cli -- probe --mock

# Run core crate tests
cargo test -p fujicam-ptp -p fujicam-sources -p fujicam-vcam -p fujicam-render

# Run the frontend typecheck & production build
cd apps/desktop
npm ci
npm run build
```

Inside the desktop app, select **`Chart 4:3`** or **`Mock X-T30`** under the **`X-T30 & C1-C7`** tab to test LUTs, framing, focus peaking, loupe, snapshots, and recording.

## Pull Request Guidelines

1. Keep changes focused and atomic.
2. Run formatting and checks before opening a PR:
   ```bash
   cargo clippy -p fujicam-ptp -p fujicam-sources -p fujicam-render -p fujicam-vcam -p fujicam-cli -- -D warnings
   npm --prefix apps/desktop run build
   ```
3. **Hardware safety:** Never send undocumented Fujifilm vendor opcodes without a data phase (for example, `0x900C` / `0x900D` without data phase can stall the X-T30 USB bulk pipe until a battery pull). Always start discovery with read-only `GetDevicePropDesc (0x1014)` / `GetDevicePropValue (0x1015)`.
4. Clearly note in your PR description whether changes were verified on **real hardware**, **mock/test pattern**, or **compile-only**.

## Code of Conduct

Please follow our [Code of Conduct](CODE_OF_CONDUCT.md) in all interactions.
