#!/usr/bin/env bash
set -euo pipefail

echo "=== FujiCam Studio — Setup macOS ==="

if ! command -v xcode-select >/dev/null 2>&1 || ! xcode-select -p >/dev/null 2>&1; then
  echo "[!] Installa Xcode Command Line Tools con: xcode-select --install"
  exit 1
fi

if command -v brew >/dev/null 2>&1; then
  if ! brew list libusb >/dev/null 2>&1; then
    echo "Installazione libusb tramite Homebrew..."
    brew install libusb pkg-config
  fi
  echo "[OK] libusb e pkg-config pronti."
else
  echo "[!] Homebrew non trovato (opzionale): per USB PTP diretto installa libusb."
fi

echo ""
echo "Compila FujiCam Studio con backend GPU Metal nativo:"
echo "  npm --prefix apps/desktop install && npm --prefix apps/desktop run build"
echo "  cargo build --release -p fujicam-studio -p fujicam-cli --features fujicam-ptp/libusb"
echo ""
echo "Virtual Camera macOS (CoreMediaIO Camera Extension + host helper):"
echo "  FujiCam Studio pubblica frame YUY2 nel triple-buffer POSIX:"
echo "    /tmp/fujicam_studio_video.shm"
echo ""
echo "  Build (nessuna installazione, nessun account Apple richiesto):"
echo "    bash scripts/build-macos-vcam.sh"
echo "  Self-test offline di SHM, scaling e slate (nessuna estensione installata):"
echo "    bash scripts/test-macos-vcam.sh"
echo "  Installa in /Applications e richiedi l'attivazione dell'estensione:"
echo "    bash scripts/install-macos-vcam.sh"
echo "  Disinstalla:"
echo "    bash scripts/uninstall-macos-vcam.sh"
echo ""
echo "  Nota: la build ad-hoc predefinita va bene per sviluppo/self-test, ma su macOS"
echo "  con SIP completo l'attivazione di una system extension richiede firma"
echo "  Developer ID + notarizzazione (oppure riduzione delle protezioni SIP per"
echo "  esperimenti locali). Dettagli: driver/macos-camera-extension/README.md"
