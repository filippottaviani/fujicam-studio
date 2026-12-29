# FujiCam Studio developer task runner.
# Install `just`: https://just.systems/man/en/ (or `cargo install just`).
# Run `just` / `just --list` to see every recipe.

set windows-shell := ["powershell.exe", "-NoLogo", "-NoProfile", "-Command"]

desktop_dir := "apps/desktop"
usb_feature := if os() == "windows" { "fujicam-ptp/libusb-vendored" } else { "fujicam-ptp/libusb" }

# List available recipes
default:
    @just --list

# Install frontend dependencies (npm ci)
frontend-install:
    npm --prefix {{desktop_dir}} ci

# Run the Vite dev server for UI-only work (browser fallback data)
frontend-dev:
    npm --prefix {{desktop_dir}} dev

# Type-check the TypeScript frontend
frontend-typecheck:
    npm --prefix {{desktop_dir}} run typecheck

# Build the production frontend bundle (tsc --noEmit + vite build)
frontend-build:
    npm --prefix {{desktop_dir}} run build

# Cargo check the workspace except the Windows-only DirectShow driver (builds the frontend bundle first)
check: frontend-build
    cargo check --workspace --exclude fujicam-dshow

# Run clippy with warnings as errors on the core crates
clippy:
    cargo clippy -p fujicam-ptp -p fujicam-sources -p fujicam-render -p fujicam-vcam -p fujicam-cli -- -D warnings

# Run hardware-free Rust tests (core crates + desktop startup parser)
test: test-core test-desktop

# Run core crate tests (matches CI)
test-core:
    cargo test -p fujicam-ptp -p fujicam-sources -p fujicam-vcam

# Run GPU render tests (needs a working wgpu adapter / software renderer)
test-render:
    cargo test -p fujicam-render

# Run desktop backend unit tests (startup source flags, etc.)
test-desktop: frontend-build
    cargo test -p fujicam-studio --bin fujicam-studio

# Run all core tests plus the GPU render tests
test-all: test test-render

# Run frontend build, workspace check, clippy, and hardware-free tests (CI-style)
ci: check clippy test

# Build release desktop app + CLI (includes DirectShow DLL on Windows)
[windows]
build: frontend-build
    cargo build --release -p fujicam-studio -p fujicam-cli -p fujicam-dshow --features {{usb_feature}}

# Build release desktop app + CLI
[unix]
build: frontend-build
    cargo build --release -p fujicam-studio -p fujicam-cli --features {{usb_feature}}

# Build release desktop app + CLI
build-no-dshow: frontend-build
    cargo build --release -p fujicam-studio -p fujicam-cli --features {{usb_feature}}

# Build the Windows DirectShow virtual camera DLL
[windows]
build-dshow:
    cargo build --release -p fujicam-dshow

# Build the CLI diagnostic tool in release mode
build-cli:
    cargo build --release -p fujicam-cli --features {{usb_feature}}

# Launch the desktop app (auto-detects USB camera, falls back to chart)
run-desktop: frontend-build
    cargo run -p fujicam-studio --features {{usb_feature}}

# Launch the desktop app with the simulated X-T30 PTP source (no camera needed)
run-mock: frontend-build
    cargo run -p fujicam-studio --features {{usb_feature}} -- --mock

# Launch the desktop app with the built-in 4:3 calibration chart (no camera needed)
run-chart: frontend-build
    cargo run -p fujicam-studio --features {{usb_feature}} -- --test-pattern

# Run a hardware-free CLI probe with the mock X-T30 (JSON output)
probe-mock:
    cargo run -p fujicam-cli --features {{usb_feature}} -- probe --mock --json

# Print the built-in X-Trans IV C1-C7 recipes
recipes:
    cargo run -p fujicam-cli --features {{usb_feature}} -- recipes

# Configure the virtual camera for the current OS (DirectShow / v4l2loopback / macOS hints)
[windows]
vcam-setup:
    powershell -ExecutionPolicy Bypass -File scripts/register-vcam.ps1

# Configure the virtual camera for the current OS (DirectShow / v4l2loopback / macOS hints)
[linux]
vcam-setup:
    sudo ./scripts/setup-linux-vcam.sh

# Configure the virtual camera for the current OS (DirectShow / v4l2loopback / macOS hints)
[macos]
vcam-setup:
    bash scripts/setup-macos.sh

# Build the macOS host app + CoreMediaIO Camera Extension + offline self-test (no install)
[macos]
vcam-macos-build:
    bash scripts/build-macos-vcam.sh

# Run the hardware-free macOS SHM / scaling / slate self-test (no extension install)
[macos]
vcam-macos-test:
    bash scripts/test-macos-vcam.sh

# Install the macOS virtual camera into /Applications and request extension activation
[macos]
vcam-macos-install:
    bash scripts/install-macos-vcam.sh

# Deactivate and uninstall the macOS virtual camera and host app
[macos]
vcam-macos-uninstall:
    bash scripts/uninstall-macos-vcam.sh

# Unregister the Windows DirectShow virtual camera (UAC prompt)
[windows]
vcam-unregister:
    powershell -ExecutionPolicy Bypass -File scripts/unregister-vcam.ps1
