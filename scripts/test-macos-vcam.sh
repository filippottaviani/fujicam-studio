#!/usr/bin/env bash
# Build and run the hardware-free macOS virtual camera self-test.
#
# This exercises the shared-memory reader (missing/truncated/invalid headers,
# Standby/Reconnecting states, byte-exact 1080p copy, YUY2 nearest-macropixel
# scaling in both directions) and the YUY2 slate renderer at 720p/1080p.
# It never installs or activates the system extension and needs no Developer
# account or physical camera.
#
# Environment: SKIP_BUILD=1 uses an existing target/macos-vcam/fujicam-vcam-offline.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${OUT_DIR:-$ROOT_DIR/target/macos-vcam}"
OFFLINE_BIN="$OUT_DIR/fujicam-vcam-offline"

if [ "$(uname -s)" != "Darwin" ]; then
    echo "error: test-macos-vcam.sh must be run on macOS." >&2
    exit 1
fi

if [ "${SKIP_BUILD:-0}" != "1" ]; then
    echo "== Building macOS virtual camera artefacts"
    OUT_DIR="$OUT_DIR" bash "$ROOT_DIR/scripts/build-macos-vcam.sh"
fi

if [ ! -x "$OFFLINE_BIN" ]; then
    echo "error: $OFFLINE_BIN not found or not executable. Run scripts/build-macos-vcam.sh first." >&2
    exit 1
fi

echo ""
echo "== Running offline SHM / slate self-test (no extension installed)"
"$OFFLINE_BIN"
