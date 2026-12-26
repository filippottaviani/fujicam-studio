# Hardware Compatibility Matrix

This document tracks real-world compatibility for Fujifilm X-Series and GFX bodies.

If you own a camera listed as *Untested*, please run:

```bash
fujicam-cli probe --json
```

and submit the output using the **Camera Compatibility Report** issue template!

## Verified & Planned Models

| Camera Model | USB PID | Firmware | Transport | Live View Resolution | Measured FPS | Remote AF (USB) | Notes |
|---|---|---|---|---|---|---|---|
| **FUJIFILM X-T30 (Gen 1)** | `0x02E3` | `2.01` | `libusb` / WinUSB (Windows) | `1024×768` | **`11.7 FPS`** | Not supported (`0x200A`) | Verified on real hardware. Requires `0xD174=1` (inverted scale), `0xD173=3`, and `0x1018→0x101C→0x1009` frame cycle. Battery readout via `0xD36B` UTF-16 string. |
| FUJIFILM X-T30 II | `0x02ED` | — | Untested | — | — | — | Community report needed |
| FUJIFILM X-T3 | `0x02D9` | — | Untested | — | — | — | Supports USB Tether Shooting (likely exposes `0xD208`) |
| FUJIFILM X-T4 | `0x02E7` | — | Untested | — | — | — | Community report needed |
| FUJIFILM X-T5 | `0x02F5` | — | Untested | — | — | — | Community report needed |
| FUJIFILM X-S10 | `0x02EE` | — | Untested | — | — | — | Community report needed |
| FUJIFILM X-Pro3 | `0x02E5` | — | Untested | — | — | — | Community report needed |
| FUJIFILM X100V | `0x02EA` | — | Untested | — | — | — | Community report needed |

## X-T30 (Gen 1, FW 2.01) Protocol Notes

- **Supported PTP properties in `X WEBCAM` mode (11 readable):** `0xD16E`, `0xD173` (quality), `0xD174` (size — inverted: `1=1024×768`, `2=640×480`, `3=320×240`), `0xD201` (release mode), `0xD207` (priority mode: `1=Camera`, `2=Host`), `0xD20B`, `0xD20E`, `0xD212`, `0xD21C` (LiveView status), `0xD230`, `0xD36A`, `0xD36B` (battery string, e.g. `"64,0,0"`).
- **Focus properties tested read-only:** `0x500A`, `0xD1B8`, `0xD208`, `0xD209`, and `0xD21B` all return `0x200A (DevicePropNotSupported)` in USB `X WEBCAM` mode.
- **Safety warning:** Do **not** send `0x900C` or `0x900D` without their data phase — doing so stalls the X-T30 USB bulk OUT pipe until a battery pull.
- **Higher FPS option:** Use a **Micro-HDMI → USB (UVC)** capture card for `1080p @ 30/60 FPS` and unrestricted Wi-Fi/BLE camera control.
