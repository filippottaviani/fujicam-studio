#!/usr/bin/env bash
# Build (unless SKIP_BUILD=1) and install the FujiCam Virtual Camera host app
# into /Applications, then submit the Camera Extension activation request.
# Run as your normal user; sudo is used only to copy the app to /Applications
# and for the optional DEV_MODE=1 systemextensionsctl call.
#
# Environment:
#   SKIP_BUILD=1   Use an existing target/macos-vcam/FujiCamStudioVcam.app
#   DEV_MODE=1    Run `sudo systemextensionsctl developer on` before activation
#                 (local experiments only; lowers system security)
#   SIGN_IDENTITY, TEAM_ID, OUT_DIR, VERSION, BUILD are forwarded to the build.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${OUT_DIR:-$ROOT_DIR/target/macos-vcam}"
APP_NAME="FujiCamStudioVcam.app"
HOST_EXECUTABLE="FujiCamStudioVcam"
HOST_ID="org.fujicam.studio.vcam"
EXT_ID="org.fujicam.studio.vcam.camera"
SRC_APP="$OUT_DIR/$APP_NAME"
DEST_APP="/Applications/$APP_NAME"

if [ "$(uname -s)" != "Darwin" ]; then
    echo "error: install-macos-vcam.sh must be run on macOS." >&2
    exit 1
fi
if [ "$(id -u)" -eq 0 ]; then
    echo "error: run this script as your normal user, not with sudo." >&2
    exit 1
fi

if [ "${SKIP_BUILD:-0}" = "1" ]; then
    echo "== Skipping build (SKIP_BUILD=1)"
else
    echo "== Building host app + Camera Extension"
    OUT_DIR="$OUT_DIR" "$ROOT_DIR/scripts/build-macos-vcam.sh"
fi

if [ ! -d "$SRC_APP" ]; then
    echo "error: $SRC_APP not found. Run scripts/build-macos-vcam.sh first." >&2
    exit 1
fi

echo "== Verifying app signature"
codesign --verify --deep --strict --verbose=2 "$SRC_APP"

echo "== Copying to /Applications (sudo required for system extension activation)"
pkill -x "$HOST_EXECUTABLE" 2>/dev/null || true
sudo rm -rf "$DEST_APP"
sudo ditto "$SRC_APP" "$DEST_APP"
sudo chown -R root:wheel "$DEST_APP"

if [ "${DEV_MODE:-0}" = "1" ]; then
    echo "== Enabling system-extension developer mode (local experiments only)"
    echo "   This reduces system security. Turn it off later with:"
    echo "     sudo systemextensionsctl developer off"
    sudo systemextensionsctl developer on
fi

echo ""
echo "== Activating Camera Extension"
echo "   macOS may ask you to approve it in:"
echo "     System Settings > General > Login Items & Extensions > Camera Extensions"
echo "   (or Privacy & Security). Turn on FujiCam Studio / FujiCam Virtual Camera."
echo "   This can wait up to 10 minutes for approval."
if ! "$DEST_APP/Contents/MacOS/$HOST_EXECUTABLE" --activate; then
    echo ""
    echo "Activation did not complete." >&2
    echo "Common causes:" >&2
    echo "  - Ad-hoc signed build on stock macOS with full SIP: third-party" >&2
    echo "    system extensions normally require Developer ID signing + notarization." >&2
    echo "    Rebuild with SIGN_IDENTITY='Developer ID Application: ...' TEAM_ID=... and notarize." >&2
    echo "  - Approval is still pending: open System Settings > General >" >&2
    echo "    Login Items & Extensions > Camera Extensions and enable FujiCam." >&2
    echo "  - Local experiment only: DEV_MODE=1 ./scripts/install-macos-vcam.sh" >&2
    echo "    runs 'systemextensionsctl developer on'; it may still be refused under" >&2
    echo "    full SIP. See driver/macos-camera-extension/README.md." >&2
    exit 1
fi

echo ""
echo "== Extension status"
"$DEST_APP/Contents/MacOS/$HOST_EXECUTABLE" --status || true
systemextensionsctl list 2>/dev/null | grep -i "fujicam" || true

echo ""
echo "Installed: $DEST_APP"
echo "Open the app for Activate / Deactivate / Status buttons, or pick \"FujiCam Virtual Camera\""
echo "in Zoom, Meet, OBS, QuickTime, or Photo Booth. Start FujiCam Studio to publish frames to"
echo "/tmp/fujicam_studio_video.shm."
echo "Logs: log stream --predicate 'process == \"FujiCamCameraExtension\" OR process == \"$HOST_EXECUTABLE\" OR subsystem == \"$EXT_ID\"'"
