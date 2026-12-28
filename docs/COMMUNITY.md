# Community & Discussions

GitHub Discussions is enabled for FujiCam Studio:

**https://github.com/filippottaviani/fujicam-studio/discussions**

Use Discussions for open-ended community help and sharing, and Issues for reproducible bugs, feature requests, and formal camera probe reports.

## Discussion Categories

| Category | Suggested slug | Format | Use it for |
|---|---|---|---|
| **OS Troubleshooting** | `os-troubleshooting` | Question & answer / Open-ended | Setup problems on Windows, Linux, or macOS: WinUSB/Zadig binding, WPD, `v4l2loopback`, shared memory, virtual camera visibility, OBS/Discord/Zoom/Meet detection. |
| **LUTs and Recipes** | `luts-and-recipes` | Open-ended / Show and tell | Sharing `.cube` LUTs, X-Trans IV C1–C7 film recipes, grading parameters, preset screenshots, and compatibility notes. |
| **Camera Compatibility** | `camera-compatibility` | Question & answer / Open-ended | Community discussion for untested Fujifilm X-Series and GFX bodies. Formal reports still use the **Camera Compatibility Report** issue template so `fujicam-cli probe --json` dumps are preserved. |

The repository already ships ready-to-use discussion forms in `.github/DISCUSSION_TEMPLATE/` for these three slugs:

- `.github/DISCUSSION_TEMPLATE/os-troubleshooting.yml`
- `.github/DISCUSSION_TEMPLATE/luts-and-recipes.yml`
- `.github/DISCUSSION_TEMPLATE/camera-compatibility.yml`

> **Maintainer setup note:** GitHub does not expose an API for creating discussion categories. If the three categories above are not yet listed, open **Repository → Settings → Discussions → Categories** and create them with the exact names/slugs shown in the table (plus any emoji/description you like). Each form will automatically appear when its category slug matches the filename.

## Reporting a Camera Compatibility Result

1. Run the probe tool:
   ```bash
   fujicam-cli probe --mock --json   # sanity check without hardware
   fujicam-cli probe --json          # real camera connected via USB
   ```
2. Remove your camera serial number if you prefer not to share it.
3. Start a discussion in **Camera Compatibility**, or open an issue with the **Camera Compatibility Report** template. Include the camera model, firmware version, USB PID, connection mode (`X WEBCAM` / `USB RAW CONV. / BACKUP RESTORE` / `USB CARD READER`), transport (WinUSB/libusb, Windows WPD, Wi-Fi PTP/IP, UVC), measured resolution/FPS, and any quirks.
4. Once verified, the result can be added to [`docs/COMPATIBILITY.md`](COMPATIBILITY.md).

## Sharing LUTs and Recipes

When posting in **LUTs and Recipes**, please include:

- The look/recipe name and which film simulation or LUT it approximates.
- Camera body and firmware used for testing (or "test pattern only" if no camera).
- For C1–C7 recipes: export JSON with `fujicam-cli recipes --export my-recipe.json` and paste it in the discussion.
- For custom `.cube` LUTs: LUT size (for example `33`), license/attribution, and a link or attachment.
- A short note on exposure/WB settings and whether it was tested with the calibration chart or real footage.

## Good Places for New Contributors

- [`good first issue`](https://github.com/filippottaviani/fujicam-studio/labels/good%20first%20issue) — small, well-scoped tasks that do not require camera hardware.
- [`help wanted`](https://github.com/filippottaviani/fujicam-studio/labels/help%20wanted) — hardware verification, platform backends (Media Foundation, V4L2, CoreMediaIO), and larger features.
- [`CONTRIBUTING.md`](../CONTRIBUTING.md) — development environment, mock-mode commands, PR checks, and hardware safety rules.
