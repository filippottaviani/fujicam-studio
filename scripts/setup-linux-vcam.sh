#!/usr/bin/env bash
set -euo pipefail

echo "=== FujiCam Studio — Setup Linux (v4l2loopback + udev Fujifilm) ==="

# 1. Regole udev per accesso USB non-root alle fotocamere Fujifilm (VID 0x04CB, inclusa X-T30 0x02E3)
UDEV_RULE="/etc/udev/rules.d/50-fujifilm-fujicam.rules"
echo 'SUBSYSTEM=="usb", ATTR{idVendor}=="04cb", MODE="0660", GROUP="plugdev", TAG+="uaccess"' | sudo tee "$UDEV_RULE" >/dev/null
sudo udevadm control --reload-rules
sudo udevadm trigger
echo "[OK] Regole udev installate in $UDEV_RULE"

# 2. Verifica e carica il modulo kernel v4l2loopback
if ! modinfo v4l2loopback >/dev/null 2>&1; then
  echo "[!] Modulo v4l2loopback non trovato."
  echo "    Installa con:"
  echo "      Ubuntu/Debian: sudo apt install v4l2loopback-dkms libusb-1.0-0-dev"
  echo "      Fedora:        sudo dnf install v4l2loopback libusb1-devel"
  echo "      Arch:          sudo pacman -S v4l2loopback-dkms libusb"
  exit 1
fi

sudo modprobe -r v4l2loopback 2>/dev/null || true
sudo modprobe v4l2loopback \
  devices=1 \
  video_nr=10 \
  card_label="FujiCam Virtual Camera" \
  exclusive_caps=1

echo "[OK] FujiCam Virtual Camera pronta su /dev/video10"
echo "     Avvia FujiCam Studio con:"
echo "       cargo run --release -p fujicam-studio --features fujicam-ptp/libusb"
