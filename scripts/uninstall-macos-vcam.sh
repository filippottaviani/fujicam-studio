#!/usr/bin/env bash
# Remove the FujiCam Virtual Camera host app and deactivate its Camera Extension.
# Run as your normal user; sudo is used for the fallback systemextensionsctl call
# and to remove /Applications/FujiCamStudioVcam.app.
set -uo pipefail

APP_NAME="FujiCamStudioVcam.app"
HOST_EXECUTABLE="FujiCamStudioVcam"
HOST_ID="org.fujicam.studio.vcam"
EXT_ID="org.fujicam.studio.vcam.camera"
APP="/Applications/$APP_NAME"

if [ "$(uname -s)" != "Darwin" ]; then
    echo "error: uninstall-macos-vcam.sh must be run on macOS." >&2
    exit 1
fi
if [ "$(id -u)" -eq 0 ]; then
    echo "error: run this script as your normal user, not with sudo." >&2
    exit 1
fi

echo "== Stopping the host app"
pkill -x "$HOST_EXECUTABLE" 2>/dev/null || true

echo "== Deactivating the Camera Extension"
if [ -x "$APP/Contents/MacOS/$HOST_EXECUTABLE" ]; then
    "$APP/Contents/MacOS/$HOST_EXECUTABLE" --deactivate || \
        echo "  deactivation request failed or extension was not installed; trying fallback..."
fi

if systemextensionsctl list 2>/dev/null | grep -q "$EXT_ID"; then
    TEAM_ID=""
    if [ -d "$APP" ]; then
        TEAM_ID="$(codesign -dvv "$APP" 2>&1 | sed -n 's/^TeamIdentifier=//p' | head -n 1)"
    fi
    case "$TEAM_ID" in
        ""|"not set") TEAM_ID="-" ;;
    esac
    echo "  extension still listed; trying: sudo systemextensionsctl uninstall $TEAM_ID $EXT_ID"
    sudo systemextensionsctl uninstall "$TEAM_ID" "$EXT_ID" || \
        echo "  fallback failed (it may require reduced SIP); a reboot after removing the app usually finishes removal."
fi

echo "== Removing $APP"
sudo rm -rf "$APP"

echo "== Resetting camera permission and saved state"
tccutil reset Camera "$HOST_ID" >/dev/null 2>&1 || true
tccutil reset Camera "$EXT_ID" >/dev/null 2>&1 || true
rm -f "$HOME/Library/Preferences/$HOST_ID.plist" 2>/dev/null || true
rm -rf "$HOME/Library/Saved Application State/$HOST_ID.savedState" 2>/dev/null || true

if systemextensionsctl list 2>/dev/null | grep -qi "fujicam"; then
    echo "FujiCam still appears in systemextensionsctl list; quit camera apps and reboot if needed."
else
    echo "No FujiCam Camera Extension is listed anymore."
fi
