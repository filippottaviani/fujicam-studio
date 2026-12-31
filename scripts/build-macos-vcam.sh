#!/usr/bin/env bash
# Build the FujiCam Studio macOS host app + embedded CoreMediaIO Camera Extension
# and the offline self-test tool using only the Xcode Command Line Tools (no
# Xcode project required). Nothing is installed by this script.
#
# Environment:
#   VERSION=0.1.0        CFBundleShortVersionString
#   BUILD=1              CFBundleVersion
#   ARCHS="arm64"        One or more of: arm64 x86_64 (default: host arch)
#   UNIVERSAL=1          Shorthand for ARCHS="arm64 x86_64"
#   SIGN_IDENTITY=-      codesign identity; "-" means ad-hoc
#   TEAM_ID=             Apple Developer Team ID (placeholder left empty for ad-hoc)
#   SANDBOX=0            1 selects the experimental sandbox entitlements template
#   OUT_DIR=...          Default: <repo>/target/macos-vcam
#   MIN_MACOS=13.0       Deployment target
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SRC_DIR="$ROOT_DIR/driver/macos-camera-extension"
RES_DIR="$SRC_DIR/Resources"

HOST_ID="org.fujicam.studio.vcam"
EXT_ID="org.fujicam.studio.vcam.camera"
HOST_EXECUTABLE="FujiCamStudioVcam"
EXT_EXECUTABLE="FujiCamCameraExtension"
OFFLINE_EXECUTABLE="fujicam-vcam-offline"
OFFLINE_ID="org.fujicam.studio.vcam.offline"
APP_NAME="$HOST_EXECUTABLE.app"

VERSION="${VERSION:-0.1.0}"
BUILD="${BUILD:-1}"
SIGN_IDENTITY="${SIGN_IDENTITY:--}"
TEAM_ID="${TEAM_ID:-}"
SANDBOX="${SANDBOX:-0}"
MIN_MACOS="${MIN_MACOS:-13.0}"
OUT_DIR="${OUT_DIR:-$ROOT_DIR/target/macos-vcam}"

if [ "$(uname -s)" != "Darwin" ]; then
    echo "error: build-macos-vcam.sh must be run on macOS." >&2
    exit 1
fi

case "$VERSION$BUILD" in
    *[!0-9A-Za-z._-]*)
        echo "error: VERSION and BUILD may only contain letters, digits, '.', '_' and '-'." >&2
        exit 1
        ;;
esac

if [ "${UNIVERSAL:-0}" = "1" ]; then
    ARCHS="arm64 x86_64"
else
    ARCHS="${ARCHS:-$(uname -m)}"
fi
for arch in $ARCHS; do
    case "$arch" in
        arm64|x86_64) ;;
        *)
            echo "error: unsupported arch '$arch' (expected arm64 or x86_64)." >&2
            exit 1
            ;;
    esac
done

if [ -n "$TEAM_ID" ]; then
    case "$TEAM_ID" in
        *[!0-9A-Za-z]*)
            echo "error: TEAM_ID may only contain letters and digits (e.g. ABCDE12345)." >&2
            exit 1
            ;;
    esac
    MACH_SERVICE="$TEAM_ID.$EXT_ID"
    EXT_GROUP="$TEAM_ID.$EXT_ID"
else
    # HP-style group identifier for ad-hoc / local-toolchain experiments.
    MACH_SERVICE="group.$EXT_ID"
    EXT_GROUP="group.$EXT_ID"
fi

# Normalize OUT_DIR so the later rm -rf can never target a relative surprise or "/".
case "$OUT_DIR" in
    /|//) echo "error: OUT_DIR must not be /." >&2; exit 1 ;;
    /*) ;;
    *) OUT_DIR="$PWD/$OUT_DIR" ;;
esac

if [ "$SANDBOX" = "1" ]; then
    EXT_ENT_TEMPLATE="$RES_DIR/Extension-sandbox.entitlements.in"
else
    EXT_ENT_TEMPLATE="$RES_DIR/Extension.entitlements.in"
fi

for tool in xcrun swiftc codesign lipo plutil; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "error: required tool '$tool' not found. Install Xcode Command Line Tools: xcode-select --install" >&2
        exit 1
    fi
done

SDK="$(xcrun --sdk macosx --show-sdk-path)"
if [ -z "$SDK" ] || [ ! -d "$SDK" ]; then
    echo "error: could not locate the macOS SDK with 'xcrun --sdk macosx --show-sdk-path'." >&2
    exit 1
fi

APP="$OUT_DIR/$APP_NAME"
EXT_BUNDLE="$APP/Contents/Library/SystemExtensions/$EXT_ID.systemextension"
OBJ_DIR="$OUT_DIR/.obj"
OFFLINE_BIN="$OUT_DIR/$OFFLINE_EXECUTABLE"

rm -rf "$OUT_DIR"
mkdir -p "$APP/Contents/MacOS" "$EXT_BUNDLE/Contents/MacOS" "$OBJ_DIR"

render_template() {
    local src="$1"
    local dst="$2"
    sed \
        -e "s|@VERSION@|$VERSION|g" \
        -e "s|@BUILD@|$BUILD|g" \
        -e "s|@MIN_MACOS@|$MIN_MACOS|g" \
        -e "s|@HOST_BUNDLE_ID@|$HOST_ID|g" \
        -e "s|@EXT_BUNDLE_ID@|$EXT_ID|g" \
        -e "s|@HOST_EXECUTABLE@|$HOST_EXECUTABLE|g" \
        -e "s|@EXT_EXECUTABLE@|$EXT_EXECUTABLE|g" \
        -e "s|@MACH_SERVICE@|$MACH_SERVICE|g" \
        -e "s|@EXT_GROUP@|$EXT_GROUP|g" \
        "$src" > "$dst"
}

render_template "$RES_DIR/Extension-Info.plist.in" "$EXT_BUNDLE/Contents/Info.plist"
render_template "$RES_DIR/Host-Info.plist.in" "$APP/Contents/Info.plist"
render_template "$EXT_ENT_TEMPLATE" "$OUT_DIR/Extension.entitlements"
render_template "$RES_DIR/Host.entitlements.in" "$OUT_DIR/Host.entitlements"
printf 'APPL????' > "$APP/Contents/PkgInfo"

HOST_SOURCES=(
    "$SRC_DIR/Sources/Shared/FujiCamConfig.swift"
    "$SRC_DIR/Sources/Host/ExtensionInstaller.swift"
    "$SRC_DIR/Sources/Host/AppDelegate.swift"
    "$SRC_DIR/Sources/Host/main.swift"
)
EXT_SOURCES=(
    "$SRC_DIR/Sources/Shared/FujiCamConfig.swift"
    "$SRC_DIR/Sources/Extension/SHMReader.swift"
    "$SRC_DIR/Sources/Extension/SlateRenderer.swift"
    "$SRC_DIR/Sources/Extension/FramePump.swift"
    "$SRC_DIR/Sources/Extension/CameraExtension.swift"
    "$SRC_DIR/Sources/Extension/main.swift"
)
OFFLINE_SOURCES=(
    "$SRC_DIR/Sources/Shared/FujiCamConfig.swift"
    "$SRC_DIR/Sources/Extension/SHMReader.swift"
    "$SRC_DIR/Sources/Extension/SlateRenderer.swift"
    "$SRC_DIR/Sources/Offline/main.swift"
)

EXT_BINS=()
HOST_BINS=()
OFFLINE_BINS=()

for arch in $ARCHS; do
    TARGET="${arch}-apple-macos${MIN_MACOS}"
    SWIFTC=(xcrun --sdk macosx swiftc -swift-version 5 -O -target "$TARGET" -sdk "$SDK")

    echo "== Compiling $arch (target $TARGET)"
    "${SWIFTC[@]}" -module-name FujiCamCameraExtension \
        -o "$OBJ_DIR/ext-$arch" "${EXT_SOURCES[@]}"
    "${SWIFTC[@]}" -module-name FujiCamStudioVcam \
        -o "$OBJ_DIR/host-$arch" "${HOST_SOURCES[@]}"
    "${SWIFTC[@]}" -module-name fujicam_vcam_offline \
        -o "$OBJ_DIR/offline-$arch" "${OFFLINE_SOURCES[@]}"

    EXT_BINS+=("$OBJ_DIR/ext-$arch")
    HOST_BINS+=("$OBJ_DIR/host-$arch")
    OFFLINE_BINS+=("$OBJ_DIR/offline-$arch")
done

if [ "${#EXT_BINS[@]}" -eq 1 ]; then
    cp "${EXT_BINS[0]}" "$EXT_BUNDLE/Contents/MacOS/$EXT_EXECUTABLE"
    cp "${HOST_BINS[0]}" "$APP/Contents/MacOS/$HOST_EXECUTABLE"
    cp "${OFFLINE_BINS[0]}" "$OFFLINE_BIN"
else
    lipo -create "${EXT_BINS[@]}" -output "$EXT_BUNDLE/Contents/MacOS/$EXT_EXECUTABLE"
    lipo -create "${HOST_BINS[@]}" -output "$APP/Contents/MacOS/$HOST_EXECUTABLE"
    lipo -create "${OFFLINE_BINS[@]}" -output "$OFFLINE_BIN"
fi
chmod 755 "$EXT_BUNDLE/Contents/MacOS/$EXT_EXECUTABLE" "$APP/Contents/MacOS/$HOST_EXECUTABLE" "$OFFLINE_BIN"

echo "== Validating property lists"
for plist in "$EXT_BUNDLE/Contents/Info.plist" "$APP/Contents/Info.plist" \
    "$OUT_DIR/Extension.entitlements" "$OUT_DIR/Host.entitlements"; do
    plutil -lint "$plist"
done

echo "== Signing with identity: $SIGN_IDENTITY"
if [ "$SIGN_IDENTITY" = "-" ]; then
    TS_FLAGS=(--timestamp=none)
else
    TS_FLAGS=(--timestamp --options runtime)
fi

codesign --force --sign "$SIGN_IDENTITY" "${TS_FLAGS[@]}" \
    --identifier "$EXT_ID" --entitlements "$OUT_DIR/Extension.entitlements" "$EXT_BUNDLE"

if [ "$SIGN_IDENTITY" = "-" ]; then
    # An identifier-based designated requirement keeps the ad-hoc app's identity
    # stable across rebuilds for TCC/System Settings.
    codesign --force --sign "$SIGN_IDENTITY" "${TS_FLAGS[@]}" \
        --identifier "$HOST_ID" \
        "-r=designated => identifier \"$HOST_ID\"" \
        --entitlements "$OUT_DIR/Host.entitlements" "$APP"
else
    codesign --force --sign "$SIGN_IDENTITY" "${TS_FLAGS[@]}" \
        --identifier "$HOST_ID" --entitlements "$OUT_DIR/Host.entitlements" "$APP"
fi

codesign --force --sign "$SIGN_IDENTITY" "${TS_FLAGS[@]}" --identifier "$OFFLINE_ID" "$OFFLINE_BIN"

echo "== Verifying signatures"
codesign --verify --deep --strict --verbose=2 "$APP"
codesign --verify --strict "$OFFLINE_BIN"

rm -rf "$OBJ_DIR"

cat > "$OUT_DIR/build-info.txt" <<EOF
HOST_BUNDLE_ID=$HOST_ID
EXTENSION_BUNDLE_ID=$EXT_ID
MACH_SERVICE=$MACH_SERVICE
EXTENSION_APP_GROUP=$EXT_GROUP
SIGN_IDENTITY=$SIGN_IDENTITY
TEAM_ID=$TEAM_ID
ARCHS=$ARCHS
VERSION=$VERSION
BUILD=$BUILD
SANDBOX=$SANDBOX
EOF

echo ""
echo "Built:   $APP"
echo "Offline: $OFFLINE_BIN"
echo "Archs:   $ARCHS"
echo "Mach service: $MACH_SERVICE"
echo "Extension group: $EXT_GROUP"
if [ "$SIGN_IDENTITY" = "-" ]; then
    echo ""
    echo "[!] Ad-hoc signed (SIGN_IDENTITY=-). Stock macOS with full SIP normally refuses to"
    echo "    activate third-party system extensions unless they are Developer ID signed and"
    echo "    notarized. For a real install set SIGN_IDENTITY and TEAM_ID (see README.md)."
fi
if [ "$SANDBOX" = "1" ]; then
    echo ""
    echo "[!] SANDBOX=1: the App Sandbox blocks reads from /tmp/fujicam_studio_video.shm;"
    echo "    the extension will show the Standby slate until a container SHM transport exists."
fi
