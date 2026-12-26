# FujiCam Studio

**FujiCam Studio** è un client desktop open-source ad alte prestazioni per utilizzare la **Fujifilm X-T30** (e le altre fotocamere Fujifilm Serie X) come webcam professionale e studio di color grading in tempo reale su PC.

Progettato per superare le pesanti limitazioni dell'applicazione ufficiale *FUJIFILM X Webcam 2*, FujiCam Studio combina acquisizione **USB-C PTP Zero-Zadig** (tramite API native Windows Portable Devices), una **pipeline GPU `wgpu` a 1080p 16:9** con upscaling **Lanczos3 + AMD CAS**, motore **3D LUT `.cube`** in tempo reale, gestione **Film Recipes (`C1`–`C7`)**, controllo ibrido **Wi-Fi PTP/IP + HDMI UVC** e una **Virtual Camera DirectShow a 64-bit** resiliente con frame di Standby automatico.

## Caratteristiche Principali

- **Zero-Zadig USB-C Plug & Play**: comunica direttamente tramite lo stack nativo Windows WPD (`IPortableDevice` + `WPD_COMMAND_MTP_EXT`), senza sostituire i driver di sistema della fotocamera.
- **Smart Framing 16:9 & GPU Upscaling**: elimina le bande nere 4:3 del live-view nativo X-T30 con crop 16:9 fluido, zoom digitale (`1.0x–2.5x`), pan interattivo nel mirino, filtro **Lanczos3** e **AMD Contrast Adaptive Sharpening (CAS)** a 1080p (`< 1 ms` su GPU).
- **Color Grading & 3D LUT `.cube` Real-Time**: applica LUT 3D hardware (inclusi profili ispirati a *Classic Neg*, *Eterna Cinema*, *Classic Chrome* e *Acros*) oltre a controlli parametrici di Temperatura/Tinta WB, Esposizione (EV), Contrasto, Alte Luci, Ombre e Saturazione.
- **Virtual Camera Moderna (`FujiCam Virtual Camera`)**: compatibile con OBS Studio, Discord, Zoom, Microsoft Teams, Chrome e Google Meet; in caso di spegnimento camera o cambio batteria mantiene attiva la chiamata mostrando una schermata *Standby / Reconnecting*.
- **Controllo Ibrido & Recipe Studio**: ispezione dinamica di tutte le proprietà PTP sbloccabili via USB, modulo opzionale **Wi-Fi PTP/IP** (`55740`/`55742`) per regolare parametri bloccati via USB dal firmware X-T30, supporto a capture card **Micro-HDMI UVC** e backup/editor degli slot **`C1`–`C7`**.

## Architettura del Repository

- `crates/fujicam-ptp`: implementazione ISO 15740 PTP + estensioni vendor Fujifilm (`0x04CB`), trasporti Windows WPD, Wi-Fi PTP/IP, Mock X-T30 e gestore ricette `C1`–`C7`.
- `crates/fujicam-sources`: sorgenti video unificate (USB PTP Live View con decodifica SIMD `zune-jpeg`, UVC/HDMI capture e generatore `TestPattern` SMPTE).
- `crates/fujicam-render`: motore GPU headless `wgpu` (shader WGSL per framing, Lanczos3, AMD CAS, color grading, 3D LUT `.cube`, istogramma e focus peaking).
- `crates/fujicam-vcam`: protocollo IPC Shared Memory Triple-Buffer Win32 e gestione Virtual Camera.
- `driver/windows-dshow`: filtro User-Mode DirectShow 64-bit (`fujicam_dshow.dll`).
- `crates/fujicam-cli`: utility a riga di comando per hardware probe (`fujicam-cli probe`), benchmark stream e backup ricette.
- `apps/desktop`: interfaccia grafica desktop **Tauri v2 + React + TypeScript** con System Tray e Viewfinder a bassa latenza.

## Configurazione Fotocamera (Fujifilm X-T30)

1. Verifica che il firmware della X-T30 sia **>= 1.40** (accendi tenendo premuto `DISP/BACK`).
2. Nel menu della fotocamera vai su `IMPOSTAZIONI (chiave inglese) -> IMPOSTAZ. CONNESSIONE -> MODALITÀ CONNESSIONE` e seleziona **`X WEBCAM`** (oppure `CONV. USB RAW / RIPR. BACKUP` per gestire le ricette `C1`–`C7`).
3. Imposta la ghiera Drive su **`S`** (Scatto Singolo) e collega la camera al PC con un cavo **USB-C dati**.

## Licenza

Distribuito sotto doppia licenza open-source **[MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE)**.
