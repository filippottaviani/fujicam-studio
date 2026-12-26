use fujicam_ptp::{
    open_first_usb_camera, open_usb_camera, CameraConnectionMode, CameraSession,
    FujiWifiLiveViewStream, FujiWifiPtpipTransport, MockXt30Transport,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use thiserror::Error;
use zune_jpeg::JpegDecoder;

#[derive(Debug, Error)]
pub enum SourceError {
    #[error("Errore PTP fotocamera: {0}")]
    Ptp(#[from] fujicam_ptp::PtpError),

    #[error("Decodifica frame MJPEG fallita: {0}")]
    JpegDecode(String),

    #[error("Sorgente video UVC non disponibile: {0}")]
    Uvc(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceSelection {
    /// Auto-detects first Fujifilm USB camera via Zero-Zadig Windows WPD
    AutoUsb,
    /// Specific Fujifilm USB WPD device ID
    UsbDevice { device_id: String },
    /// Built-in 1024x768 4:3 Fujifilm Calibration & Color Chart Test Pattern (works without camera)
    TestPattern,
    /// Simulated X-T30 PTP session
    MockXt30,
    /// External UVC Capture Card (e.g. Micro-HDMI to USB3 capture card)
    UvcCapture { device_name: String },
    /// Wireless Fujifilm Wi-Fi PTP/IP camera stream (default 192.168.0.1:55740/55742)
    WifiPtpip { ip: String },
}

/// Decoded RGBA8 video frame ready for GPU upload.
#[derive(Debug, Clone)]
pub struct RawVideoFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub seq: u64,
    pub timestamp_us: u64,
    pub decode_time_us: u64,
    pub source_label: String,
}

fn now_micros() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_micros() as u64)
        .unwrap_or(0)
}

/// Fast SIMD MJPEG -> RGBA8 decoder using `zune-jpeg` (handles RGB24, RGBA32, and Grayscale8).
pub fn decode_mjpeg_to_rgba(jpeg_bytes: &[u8], out_rgba: &mut Vec<u8>) -> Result<(u32, u32), SourceError> {
    let mut decoder = JpegDecoder::new(jpeg_bytes);
    let decoded = decoder
        .decode()
        .map_err(|e| SourceError::JpegDecode(e.to_string()))?;
    let info = decoder
        .info()
        .ok_or_else(|| SourceError::JpegDecode("Header JPEG mancante dopo decode".into()))?;

    let width = info.width as u32;
    let height = info.height as u32;
    let pixel_count = (width as usize) * (height as usize);
    out_rgba.clear();
    out_rgba.reserve(pixel_count * 4);

    if decoded.len() == pixel_count * 4 {
        out_rgba.extend_from_slice(&decoded);
    } else if decoded.len() == pixel_count * 3 {
        // Auto-vectorizable RGB24 -> RGBA32 expansion
        out_rgba.resize(pixel_count * 4, 255);
        for (src, dst) in decoded
            .as_chunks::<3>()
            .0
            .iter()
            .zip(out_rgba.as_chunks_mut::<4>().0.iter_mut())
        {
            dst[0] = src[0];
            dst[1] = src[1];
            dst[2] = src[2];
            dst[3] = 255;
        }
    } else if decoded.len() == pixel_count {
        // Grayscale -> RGBA32
        out_rgba.resize(pixel_count * 4, 255);
        for (&lum, dst) in decoded
            .iter()
            .zip(out_rgba.as_chunks_mut::<4>().0.iter_mut())
        {
            dst[0] = lum;
            dst[1] = lum;
            dst[2] = lum;
            dst[3] = 255;
        }
    } else {
        return Err(SourceError::JpegDecode(format!(
            "Dimensione buffer JPEG inattesa: {} byte per {}x{}",
            decoded.len(),
            width,
            height
        )));
    }

    Ok((width, height))
}

/// Generates a rich 1024x768 (4:3, matching X-T30 USB Live View native geometry)
/// interactive ColorChecker + Luma Ramp + Focus Reticle test pattern.
pub struct TestPatternGenerator {
    width: u32,
    height: u32,
    seq: u64,
}

impl TestPatternGenerator {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            seq: 0,
        }
    }

    pub fn next_frame(&mut self) -> RawVideoFrame {
        let t0 = Instant::now();
        self.seq += 1;
        let w = self.width as usize;
        let h = self.height as usize;
        let mut rgba = vec![0u8; w * h * 4];

        // Fujifilm-inspired ColorChecker swatches (Classic Chrome & skin tone calibration)
        let swatches: [[u8; 3]; 8] = [
            [194, 150, 130], // Light Skin
            [115, 82, 68],   // Warm Deep Skin
            [94, 122, 156],  // Fuji Sky Blue
            [87, 108, 67],   // Foliage Green
            [193, 90, 99],   // Classic Red
            [231, 199, 31],  // Warm Yellow
            [56, 61, 150],   // Cobalt Blue
            [240, 240, 236], // Neutral Daylight White
        ];

        let phase = (self.seq as usize * 4) % w;

        for y in 0..h {
            let yf = y as f32 / h as f32;
            for x in 0..w {
                let idx = (y * w + x) * 4;
                let (mut r, mut g, mut b) = if yf < 0.52 {
                    let s = (x * swatches.len()) / w;
                    let c = swatches[s.min(swatches.len() - 1)];
                    (c[0], c[1], c[2])
                } else if yf < 0.72 {
                    // Smooth 0..255 luma ramp for testing contrast, highlights/shadows, zebras & histogram
                    let lum = ((x * 255) / w.max(1)) as u8;
                    (lum, lum, lum)
                } else {
                    // Fine checkerboard + diagonal frequency bars to showcase Lanczos3 + AMD CAS sharpening
                    let fine = (((x / 3) + (y / 3)) & 1) == 0;
                    let base = if fine { 54u8 } else { 28u8 };
                    (base, base + 4, base + 10)
                };

                // Animated smooth motion bar at bottom
                if (0.74..=0.80).contains(&yf) && x >= phase && x < (phase + 48).min(w) {
                    r = 235;
                    g = 98;
                    b = 52;
                }

                // Center crosshair & 16:9 safe crop guide marks on 4:3 sensor frame
                let cx = (x as i32 - (w as i32 / 2)).abs();
                let cy = (y as i32 - (h as i32 / 2)).abs();
                if (cx < 2 && cy < 36) || (cy < 2 && cx < 36) || ((cx * cx + cy * cy - 9000).abs() < 190) {
                    r = 250;
                    g = 250;
                    b = 250;
                }

                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = 255;
            }
        }

        RawVideoFrame {
            width: self.width,
            height: self.height,
            rgba,
            seq: self.seq,
            timestamp_us: now_micros(),
            decode_time_us: t0.elapsed().as_micros() as u64,
            source_label: "FujiCam 4:3 Calibration Chart".into(),
        }
    }
}

/// Live USB PTP / Wi-Fi PTP/IP / Mock X-T30 streaming wrapper reusing preallocated buffers.
pub struct PtpLiveViewReader {
    session: Arc<CameraSession>,
    wifi_stream: Option<FujiWifiLiveViewStream>,
    jpeg_buf: Vec<u8>,
    seq: u64,
}

impl PtpLiveViewReader {
    pub fn open_auto_usb() -> Result<Self, SourceError> {
        let session = Arc::new(open_first_usb_camera()?);
        session.start_liveview_stream()?;
        Ok(Self {
            session,
            wifi_stream: None,
            jpeg_buf: Vec::with_capacity(256 * 1024),
            seq: 0,
        })
    }

    pub fn open_usb_device(device_id: &str) -> Result<Self, SourceError> {
        let session = Arc::new(open_usb_camera(device_id)?);
        session.start_liveview_stream()?;
        Ok(Self {
            session,
            wifi_stream: None,
            jpeg_buf: Vec::with_capacity(256 * 1024),
            seq: 0,
        })
    }

    pub fn open_wifi_ptpip(ip: &str) -> Result<Self, SourceError> {
        let transport = FujiWifiPtpipTransport::connect_ip(ip, "FujiCam Studio")?;
        let session = Arc::new(CameraSession::open(Arc::new(transport))?);
        let _ = session.start_liveview_stream();
        // Port 55742 carries continuous Live View JPEG frames on Fujifilm Wi-Fi cameras;
        // if unavailable right away, gracefully fall back to PTP/IP command polling.
        let wifi_stream = FujiWifiLiveViewStream::connect_ip(ip).ok();
        Ok(Self {
            session,
            wifi_stream,
            jpeg_buf: Vec::with_capacity(256 * 1024),
            seq: 0,
        })
    }

    pub fn open_mock_xt30() -> Result<Self, SourceError> {
        let session = Arc::new(CameraSession::open(Arc::new(MockXt30Transport::new(
            CameraConnectionMode::WebcamOrTether,
        )))?);
        session.start_liveview_stream()?;
        Ok(Self {
            session,
            wifi_stream: None,
            jpeg_buf: Vec::with_capacity(32 * 1024),
            seq: 0,
        })
    }

    pub fn session(&self) -> &Arc<CameraSession> {
        &self.session
    }

    pub fn next_frame(&mut self) -> Result<RawVideoFrame, SourceError> {
        let t0 = Instant::now();
        if let Some(ref mut ws) = self.wifi_stream {
            ws.read_jpeg_frame(&mut self.jpeg_buf)?;
        } else {
            self.session.capture_liveview_jpeg(&mut self.jpeg_buf)?;
        }
        let mut rgba = Vec::new();
        let (width, height) = decode_mjpeg_to_rgba(&self.jpeg_buf, &mut rgba)?;
        self.seq += 1;

        Ok(RawVideoFrame {
            width,
            height,
            rgba,
            seq: self.seq,
            timestamp_us: now_micros(),
            decode_time_us: t0.elapsed().as_micros() as u64,
            source_label: format!(
                "{} ({})",
                self.session.device_info().model,
                self.session.transport_name()
            ),
        })
    }
}

#[cfg(windows)]
pub mod uvc_windows;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UvcDeviceInfo {
    pub name: String,
    pub symbolic_link: String,
}

/// Cross-platform live UVC / Micro-HDMI capture card frame reader.
pub struct UvcLiveReader {
    #[cfg(windows)]
    inner: uvc_windows::WindowsUvcReader,
    #[cfg(not(windows))]
    device_name: String,
}

impl UvcLiveReader {
    pub fn open(device_name: &str) -> Result<Self, SourceError> {
        #[cfg(windows)]
        {
            Ok(Self {
                inner: uvc_windows::WindowsUvcReader::open_by_name(device_name)?,
            })
        }
        #[cfg(not(windows))]
        {
            Err(SourceError::Uvc(format!(
                "Cattura UVC live non ancora collegata su questo OS ({device_name})"
            )))
        }
    }

    pub fn device_name(&self) -> &str {
        #[cfg(windows)]
        {
            self.inner.device_name()
        }
        #[cfg(not(windows))]
        {
            &self.device_name
        }
    }

    pub fn next_frame(&mut self) -> Result<RawVideoFrame, SourceError> {
        #[cfg(windows)]
        {
            self.inner.next_frame()
        }
        #[cfg(not(windows))]
        {
            Err(SourceError::Uvc("Non supportato su questo OS".into()))
        }
    }
}

/// Enumerates UVC video capture devices (e.g., Micro-HDMI capture cards) via native OS APIs
/// (Windows Media Foundation, Linux V4L2 sysfs, macOS AVFoundation fallback).
pub fn enumerate_uvc_capture_devices() -> Vec<UvcDeviceInfo> {
    #[cfg(windows)]
    {
        uvc_windows::list_mf_video_devices().unwrap_or_default()
    }
    #[cfg(target_os = "linux")]
    {
        linux_v4l2::list_v4l2_devices()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Vec::new()
    }
}

#[cfg(target_os = "linux")]
mod linux_v4l2 {
    use super::UvcDeviceInfo;
    use std::fs;
    use std::path::Path;

    pub fn list_v4l2_devices() -> Vec<UvcDeviceInfo> {
        let root = Path::new("/sys/class/video4linux");
        let Ok(entries) = fs::read_dir(root) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let dev_name = entry.file_name().to_string_lossy().to_string();
            let friendly = fs::read_to_string(entry.path().join("name"))
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|_| dev_name.clone());
            // Skip our own virtual camera loopback device to prevent feedback loops
            if friendly.contains("FujiCam Virtual Camera") {
                continue;
            }
            out.push(UvcDeviceInfo {
                name: friendly,
                symbolic_link: format!("/dev/{dev_name}"),
            });
        }
        out.sort_by(|a, b| a.symbolic_link.cmp(&b.symbolic_link));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pattern_generates_expected_4x3_frame() {
        let mut gen = TestPatternGenerator::new(1024, 768);
        let frame = gen.next_frame();
        assert_eq!(frame.width, 1024);
        assert_eq!(frame.height, 768);
        assert_eq!(frame.rgba.len(), 1024 * 768 * 4);
    }

    #[test]
    fn mock_ptp_reader_streams_decoded_rgba() {
        let mut reader = PtpLiveViewReader::open_mock_xt30().expect("open mock reader");
        let frame = reader.next_frame().expect("decode frame");
        assert_eq!(frame.width, 8);
        assert_eq!(frame.height, 8);
        assert_eq!(frame.rgba.len(), 8 * 8 * 4);
    }
}
