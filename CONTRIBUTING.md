# Contributing to FujiCam Studio

Thank you for your interest in contributing to **FujiCam Studio**! Every bug report, camera probe dump, LUT improvement, and pull request helps make this open-source client better for the entire Fujifilm community.

## How You Can Help

- **Report compatibility for another Fujifilm body** (X-T3, X-T4, X-T5, X-T30 II, X-S10, X100V/VI, GFX, etc.) by opening a *Camera Compatibility Report* issue with your `fujicam-cli probe --json` output.
- **Linux & macOS testing:** Verify `libusb`, `v4l2loopback`, and POSIX shared memory on real hardware.
- **New 3D LUTs & recipes:** Improve Fujifilm film simulation approximations in `crates/fujicam-render/src/cube_loader.rs`.
- **UI & accessibility:** Refine keyboard navigation, layout polish, and low-overhead rendering in `apps/desktop/src/`.
- **Media Foundation Virtual Camera (Windows 11):** Help add an `MFCreateVirtualCamera` backend so FujiCam Studio also appears in the built-in Windows 11 Camera app.

## Developing Without a Physical Camera

You can run and test almost the entire codebase without owning a Fujifilm camera. The easiest path is the root [`justfile`](justfile) (install [`just`](https://just.systems/man/en/), e.g. `cargo install just`):

```bash
just frontend-install   # npm ci
just probe-mock         # fujicam-cli probe --mock --json
just run-mock           # desktop app with simulated X-T30 PTP source
just run-chart          # desktop app with 4:3 calibration chart
just test               # core crate tests + desktop startup parser tests
just test-all           # also run GPU render tests
just ci                 # frontend build + check + clippy + tests
```

Manual equivalents:

```bash
# Test the PTP layer and probe report with the built-in mock X-T30
cargo run -p fujicam-cli -- probe --mock

# Launch the desktop app without camera hardware
cargo run -p fujicam-studio -- --mock           # simulated X-T30
cargo run -p fujicam-studio -- --test-pattern   # calibration chart
# Also supported: --source <alias>, FUJICAM_SOURCE=<alias>, FUJICAM_MOCK=1

# Run core crate tests (requires a working wgpu adapter for fujicam-render)
cargo test -p fujicam-ptp -p fujicam-sources -p fujicam-vcam -p fujicam-render
cargo test -p fujicam-studio --bin fujicam-studio

# Run the frontend typecheck & production build
cd apps/desktop
npm ci
npm run build
```

`fujicam-studio` requires the frontend bundle (`just frontend-build` / `npm --prefix apps/desktop run build`) before `cargo run` works. Inside the desktop app you can also switch at runtime by selecting **`Chart 4:3`** or **`Mock X-T30`** under the **`X-T30 & C1-C7`** tab to test LUTs, framing, focus peaking, loupe, snapshots, and recording.

For architecture details and extension points, see [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

## Pull Request Guidelines

1. Keep changes focused and atomic.
2. Run formatting and checks before opening a PR:
   ```bash
   just check
   just clippy
   just test
   just frontend-build
   ```
   Or directly:
   ```bash
   cargo check --workspace --exclude fujicam-dshow
   cargo clippy -p fujicam-ptp -p fujicam-sources -p fujicam-render -p fujicam-vcam -p fujicam-cli -- -D warnings
   cargo test -p fujicam-ptp -p fujicam-sources -p fujicam-vcam
   cargo test -p fujicam-studio --bin fujicam-studio
   npm --prefix apps/desktop run build
   ```
   On macOS, changes touching `driver/macos-camera-extension` or `crates/fujicam-vcam/src/shm_macos.rs` should also run `bash scripts/test-macos-vcam.sh` (ad-hoc Swift build plus the hardware-free SHM/scaling/slate self-test; no Apple Developer account or physical camera required).
3. **Hardware safety:** Never send undocumented Fujifilm vendor opcodes without a data phase (for example, `0x900C` / `0x900D` without data phase can stall the X-T30 USB bulk pipe until a battery pull). Always start discovery with read-only `GetDevicePropDesc (0x1014)` / `GetDevicePropValue (0x1015)`.
4. Clearly note in your PR description whether changes were verified on **real hardware**, **mock/test pattern**, or **compile-only**.
5. For questions, OS troubleshooting, LUT/recipe sharing, and broader camera compatibility discussion, use [GitHub Discussions](https://github.com/filippottaviani/fujicam-studio/discussions) (see [`docs/COMMUNITY.md`](docs/COMMUNITY.md)). Look for [`good first issue`](https://github.com/filippottaviani/fujicam-studio/labels/good%20first%20issue) and [`help wanted`](https://github.com/filippottaviani/fujicam-studio/labels/help%20wanted) labels if you are looking for a starting point.

## Code of Conduct

Please follow our [Code of Conduct](CODE_OF_CONDUCT.md) in all interactions.
