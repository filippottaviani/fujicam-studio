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
echo "Nota Virtual Camera macOS:"
echo "  FujiCam Studio pubblica frame YUY2 in triple-buffer POSIX:"
echo "    /tmp/fujicam_studio_video.shm"
echo "  pronto per una CoreMediaIO Camera Extension."
