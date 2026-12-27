pub mod protocol;
pub mod recipes;
pub mod transport;
pub mod wifi_ptpip;
#[cfg(any(unix, feature = "libusb"))]
pub mod libusb_unix;
#[cfg(windows)]
pub mod wpd_windows;

pub use protocol::*;
pub use recipes::*;
pub use transport::*;
pub use wifi_ptpip::{FujiWifiLiveViewStream, FujiWifiPtpipTransport};

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredCamera {
    pub device_id: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub model_hint: String,
    pub transport_kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CameraProbeReport {
    pub transport_name: String,
    pub connection_mode: CameraConnectionMode,
    pub device_info: PtpDeviceInfo,
    pub properties: Vec<PtpDevicePropDesc>,
    pub battery_percent: Option<u8>,
    pub liveview_capable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LiveViewMethod {
    FujiVendorOpcode,
    GetObjectPrimaryHandle,
}

/// High-level stateful session with a Fujifilm X-Series camera over USB WPD, Wi-Fi PTP/IP, or Mock.
pub struct CameraSession {
    transport: Arc<dyn PtpTransport>,
    tx_id: AtomicU32,
    session_id: u32,
    device_info: PtpDeviceInfo,
    connection_mode: CameraConnectionMode,
    liveview_method: Option<LiveViewMethod>,
}

impl CameraSession {
    pub fn open(transport: Arc<dyn PtpTransport>) -> Result<Self, PtpError> {
        let tx_id = AtomicU32::new(1);
        let session_id = 1;

        // Open PTP session ONLY on non-WPD transports (Windows wpdmtp.dll already maintains an active PTP session;
        // sending raw OpenSession 0x1002 through WPD can stall/fault some Fujifilm firmware with 0x8007001F).
        if !transport.transport_name().contains("Windows WPD") {
            let open_resp = transport.send_command(
                PTP_OC_OPEN_SESSION,
                &[session_id],
                tx_id.fetch_add(1, Ordering::Relaxed),
            );
            if let Ok(resp) = open_resp {
                if !resp.is_ok() && resp.code != PTP_RC_OPERATION_NOT_SUPPORTED {
                    tracing::debug!("OpenSession returned 0x{:04X}, continuing", resp.code);
                }
            }
        }

        let mut info_buf = Vec::with_capacity(512);
        let info_resp = transport.send_command_with_read(
            PTP_OC_GET_DEVICE_INFO,
            &[],
            tx_id.fetch_add(1, Ordering::Relaxed),
            &mut info_buf,
        )?;
        if !info_resp.is_ok() {
            return Err(PtpError::PtpResponseError {
                opcode: PTP_OC_GET_DEVICE_INFO,
                response_code: info_resp.code,
            });
        }

        let device_info = PtpDeviceInfo::parse(&info_buf)
            .map_err(|e| PtpError::Transport(format!("Parsing GetDeviceInfo fallito: {e}")))?;

        let connection_mode = if transport.transport_name().contains("Wi-Fi") {
            CameraConnectionMode::WirelessPtpIp
        } else {
            device_info.infer_connection_mode()
        };

        let liveview_method = if device_info
            .operations_supported
            .contains(&PTP_OC_FUJI_GET_LIVEVIEW_IMAGE)
        {
            Some(LiveViewMethod::FujiVendorOpcode)
        } else if device_info.operations_supported.contains(&PTP_OC_GET_OBJECT) {
            Some(LiveViewMethod::GetObjectPrimaryHandle)
        } else {
            None
        };

        let session = Self {
            transport,
            tx_id,
            session_id,
            device_info,
            connection_mode,
            liveview_method,
        };

        // Attempt gentle Fujifilm Host Priority activation if supported in webcam/tether mode
        if session.connection_mode == CameraConnectionMode::WebcamOrTether
            && session
                .device_info
                .device_properties_supported
                .contains(&PTP_DPC_FUJI_PRIORITY_MODE)
        {
            let _ = session.set_property_value(
                PTP_DPC_FUJI_PRIORITY_MODE,
                &PtpPropertyValue::UInt16(0x0002),
            );
        }

        Ok(session)
    }

    pub fn device_info(&self) -> &PtpDeviceInfo {
        &self.device_info
    }

    pub fn connection_mode(&self) -> CameraConnectionMode {
        self.connection_mode
    }

    pub fn transport_name(&self) -> &'static str {
        self.transport.transport_name()
    }

    fn next_tx(&self) -> u32 {
        self.tx_id.fetch_add(1, Ordering::Relaxed)
    }

    /// Reads all advertised PTP DevicePropDesc entries safely without mutating camera state.
    pub fn inspect_all_properties(&self) -> Vec<PtpDevicePropDesc> {
        let mut out = Vec::new();
        let mut buf = Vec::with_capacity(256);
        for &prop_code in &self.device_info.device_properties_supported {
            if let Ok(resp) = self.transport.send_command_with_read(
                PTP_OC_GET_DEVICE_PROP_DESC,
                &[prop_code as u32],
                self.next_tx(),
                &mut buf,
            ) {
                if resp.is_ok() {
                    if let Ok(desc) = PtpDevicePropDesc::parse(&buf) {
                        out.push(desc);
                    }
                }
            }
        }
        out
    }

    pub fn read_battery_percent(&self) -> Option<u8> {
        let mut buf = Vec::with_capacity(32);
        // Prefer standard BatteryLevel (0x5001, UInt8)
        if self
            .device_info
            .device_properties_supported
            .contains(&PTP_DPC_BATTERY_LEVEL)
        {
            if let Ok(resp) = self.transport.send_command_with_read(
                PTP_OC_GET_DEVICE_PROP_VALUE,
                &[PTP_DPC_BATTERY_LEVEL as u32],
                self.next_tx(),
                &mut buf,
            ) {
                if resp.is_ok() && !buf.is_empty() {
                    return Some(buf[0].min(100));
                }
            }
        }
        // Fallback: Fujifilm X-Trans IV FujiBatteryInfo (0xD36B) returns PTP string e.g. "86,0,0"
        if self
            .device_info
            .device_properties_supported
            .contains(&PTP_DPC_FUJI_BATTERY_EXT)
        {
            if let Ok(resp) = self.transport.send_command_with_read(
                PTP_OC_GET_DEVICE_PROP_VALUE,
                &[PTP_DPC_FUJI_BATTERY_EXT as u32],
                self.next_tx(),
                &mut buf,
            ) {
                if resp.is_ok() && !buf.is_empty() {
                    let mut cur = std::io::Cursor::new(buf.as_slice());
                    if let Ok(s) = read_ptp_string(&mut cur) {
                        if let Some(first) = s.split(',').next() {
                            if let Ok(pct) = first.trim().parse::<u8>() {
                                return Some(pct.min(100));
                            }
                        }
                    }
                }
            }
        }
        None
    }

    pub fn set_property_value(
        &self,
        prop_code: u16,
        value: &PtpPropertyValue,
    ) -> Result<(), PtpError> {
        let payload = value.encode();
        let resp = self.transport.send_command_with_write(
            PTP_OC_SET_DEVICE_PROP_VALUE,
            &[prop_code as u32],
            self.next_tx(),
            &payload,
        )?;
        if !resp.is_ok() {
            return Err(PtpError::PtpResponseError {
                opcode: PTP_OC_SET_DEVICE_PROP_VALUE,
                response_code: resp.code,
            });
        }
        Ok(())
    }

    /// Low-level read-data helper for hardware protocol discovery.
    pub fn raw_read(&self, opcode: u16, params: &[u32]) -> Result<(u16, Vec<u8>), PtpError> {
        let mut buf = Vec::with_capacity(64 * 1024);
        let resp = self
            .transport
            .send_command_with_read(opcode, params, self.next_tx(), &mut buf)?;
        Ok((resp.code, buf))
    }

    /// Low-level no-data command helper for hardware protocol discovery.
    pub fn raw_cmd(&self, opcode: u16, params: &[u32]) -> Result<u16, PtpError> {
        let resp = self
            .transport
            .send_command(opcode, params, self.next_tx())?;
        Ok(resp.code)
    }

    /// Starts Fujifilm X-Series native USB Live View streaming (verified on X-T30 FW 2.01:
    /// `InitiateOpenCapture (0x101C, [0, 0])` followed by `GetObject (0x1009, [0x80000001])`).
    pub fn start_liveview_stream(&self) -> Result<(), PtpError> {
        if self.connection_mode == CameraConnectionMode::CardReaderOnly {
            return Err(PtpError::WrongCameraMode(self.connection_mode));
        }

        // Maximize live view frame size: on X-T30 FW 2.01 enum [1, 2, 3] is inverted:
        // 3 = 320x240, 2 = 640x480, 1 = 1024x768 (full native USB Live View resolution!)
        if self
            .device_info
            .device_properties_supported
            .contains(&PTP_DPC_FUJI_LIVEVIEW_SIZE)
        {
            let _ = self.set_property_value(
                PTP_DPC_FUJI_LIVEVIEW_SIZE,
                &PtpPropertyValue::UInt16(1),
            );
        }
        // Quality 3 gave the highest unique frame throughput in X-T30 FW 2.01 benchmark (11.1 vs 10.9 FPS)
        if self
            .device_info
            .device_properties_supported
            .contains(&PTP_DPC_FUJI_LIVEVIEW_QUALITY)
        {
            let _ = self.set_property_value(
                PTP_DPC_FUJI_LIVEVIEW_QUALITY,
                &PtpPropertyValue::UInt16(3),
            );
        }

        // Clean any stale open capture left from a previous session
        if self.device_info.operations_supported.contains(&0x1018) {
            let _ = self.transport.send_command(0x1018, &[0], self.next_tx());
            let _ = self
                .transport
                .send_command(0x1018, &[0xFFFF_FFFF], self.next_tx());
            std::thread::sleep(std::time::Duration::from_millis(150));
        }

        if self
            .device_info
            .operations_supported
            .contains(&PTP_OC_INITIATE_OPEN_CAPTURE)
        {
            let resp = self.transport.send_command(
                PTP_OC_INITIATE_OPEN_CAPTURE,
                &[0, 0],
                self.next_tx(),
            )?;
            // 0x2001 (OK) or 0x2019 (DeviceBusy if already open)
            if !resp.is_ok() && resp.code != PTP_RC_DEVICE_BUSY {
                return Err(PtpError::PtpResponseError {
                    opcode: PTP_OC_INITIATE_OPEN_CAPTURE,
                    response_code: resp.code,
                });
            }
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
        Ok(())
    }

    /// Pulls a FRESH MJPEG Live View frame into `jpeg_buf` (reusing buffer capacity).
    /// On FUJIFILM X-T30 FW 2.01, cycling `TerminateOpenCapture (0x1018, [0])` +
    /// `InitiateOpenCapture (0x101C, [0, 0])` before `GetObject (0x1009, [0x80000001])`
    /// is required to refresh the sensor frame (otherwise the camera returns the cached JPEG).
    pub fn capture_liveview_jpeg(&self, jpeg_buf: &mut Vec<u8>) -> Result<(), PtpError> {
        jpeg_buf.clear();

        if self.liveview_method == Some(LiveViewMethod::GetObjectPrimaryHandle)
            && self
                .device_info
                .operations_supported
                .contains(&PTP_OC_INITIATE_OPEN_CAPTURE)
            && self.device_info.operations_supported.contains(&0x1018)
        {
            let _ = self.transport.send_command(0x1018, &[0], self.next_tx());
            for _ in 0..24 {
                if let Ok(r) = self.transport.send_command(
                    PTP_OC_INITIATE_OPEN_CAPTURE,
                    &[0, 0],
                    self.next_tx(),
                ) {
                    if r.is_ok() {
                        break;
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }

        let method = self
            .liveview_method
            .unwrap_or(LiveViewMethod::GetObjectPrimaryHandle);

        let attempts: &[(u16, &[u32])] = match method {
            LiveViewMethod::FujiVendorOpcode => &[
                (PTP_OC_FUJI_GET_LIVEVIEW_IMAGE, &[]),
                (PTP_OC_GET_OBJECT, &[FUJI_LIVEVIEW_OBJECT_HANDLE]),
            ],
            LiveViewMethod::GetObjectPrimaryHandle => &[
                (PTP_OC_GET_OBJECT, &[FUJI_LIVEVIEW_OBJECT_HANDLE]),
            ],
        };

        let mut last_code = PTP_RC_GENERAL_ERROR;
        for retry in 0..16 {
            for &(opcode, params) in attempts {
                let resp = self.transport.send_command_with_read(
                    opcode,
                    params,
                    self.next_tx(),
                    jpeg_buf,
                )?;
                last_code = resp.code;
                if resp.is_ok() && jpeg_buf.len() >= 2 {
                    // Strip optional Fujifilm PTP preview header if SOI (0xFF 0xD8) starts at a small offset
                    if !(jpeg_buf[0] == 0xFF && jpeg_buf[1] == 0xD8) {
                        if let Some(soi_pos) = jpeg_buf
                            .windows(2)
                            .take(512)
                            .position(|w| w[0] == 0xFF && w[1] == 0xD8)
                        {
                            jpeg_buf.drain(0..soi_pos);
                        }
                    }
                    if jpeg_buf.len() >= 2 && jpeg_buf[0] == 0xFF && jpeg_buf[1] == 0xD8 {
                        return Ok(());
                    }
                }
            }
            // Short adaptive backoff for camera sensor to publish fresh frame after InitiateOpenCapture (0x101C)
            if last_code == 0x2009 || last_code == PTP_RC_DEVICE_BUSY {
                std::thread::sleep(std::time::Duration::from_millis(if retry < 6 { 1 } else { 2 }));
            } else {
                break;
            }
        }

        Err(PtpError::PtpResponseError {
            opcode: PTP_OC_GET_OBJECT,
            response_code: last_code,
        })
    }

    /// Triggers a single AF-S / half-press focus gesture (Fujifilm `PropReleaseGesture 0xD208`)
    /// without firing the shutter. Supported over Wi-Fi PTP/IP or USB Tether cameras;
    /// returns `PtpResponseError(0x200A)` on X-T30 Gen 1 in USB `X WEBCAM` mode.
    pub fn trigger_autofocus(&self) -> Result<(), PtpError> {
        const PROP_RELEASE_GESTURE: u16 = 0xD208;
        const S1_HALF_PRESS_ON: u16 = 0x0200;
        const S1_RELEASE: u16 = 0x0000;

        self.set_property_value(
            PROP_RELEASE_GESTURE,
            &PtpPropertyValue::UInt16(S1_HALF_PRESS_ON),
        )?;
        std::thread::sleep(std::time::Duration::from_millis(320));
        let _ = self.set_property_value(
            PROP_RELEASE_GESTURE,
            &PtpPropertyValue::UInt16(S1_RELEASE),
        );
        Ok(())
    }

    pub fn probe_report(&self) -> CameraProbeReport {
        let properties = self.inspect_all_properties();
        let battery_percent = self.read_battery_percent();
        let liveview_capable = matches!(
            self.connection_mode,
            CameraConnectionMode::WebcamOrTether | CameraConnectionMode::WirelessPtpIp
        );
        CameraProbeReport {
            transport_name: self.transport_name().to_string(),
            connection_mode: self.connection_mode,
            device_info: self.device_info.clone(),
            properties,
            battery_percent,
            liveview_capable,
        }
    }

    /// Lists PTP storage IDs exposed by the camera (SD card slots in `USB CARD READER` mode).
    pub fn list_storage_ids(&self) -> Result<Vec<u32>, PtpError> {
        let mut buf = Vec::with_capacity(64);
        let resp = self.transport.send_command_with_read(
            PTP_OC_GET_STORAGE_IDS,
            &[],
            self.next_tx(),
            &mut buf,
        )?;
        if !resp.is_ok() {
            return Err(PtpError::PtpResponseError {
                opcode: PTP_OC_GET_STORAGE_IDS,
                response_code: resp.code,
            });
        }
        let mut cur = std::io::Cursor::new(buf.as_slice());
        read_u32_array(&mut cur)
            .map_err(|e| PtpError::Transport(format!("Parsing GetStorageIDs fallito: {e}")))
    }

    /// Lists photo/RAW/video files on the camera's SD card (excludes directories).
    pub fn list_storage_objects(&self) -> Result<Vec<PtpObjectInfo>, PtpError> {
        let mut buf = Vec::with_capacity(16 * 1024);
        let resp = self.transport.send_command_with_read(
            PTP_OC_GET_OBJECT_HANDLES,
            &[0xFFFF_FFFF, 0, 0],
            self.next_tx(),
            &mut buf,
        )?;
        if !resp.is_ok() {
            return Err(PtpError::PtpResponseError {
                opcode: PTP_OC_GET_OBJECT_HANDLES,
                response_code: resp.code,
            });
        }
        let mut cur = std::io::Cursor::new(buf.as_slice());
        let handles = read_u32_array(&mut cur)
            .map_err(|e| PtpError::Transport(format!("Parsing GetObjectHandles fallito: {e}")))?;

        let mut items = Vec::new();
        let mut info_buf = Vec::with_capacity(256);
        for handle in handles {
            if handle == 0 || handle == FUJI_LIVEVIEW_OBJECT_HANDLE {
                continue;
            }
            if let Ok(ir) = self.transport.send_command_with_read(
                PTP_OC_GET_OBJECT_INFO,
                &[handle],
                self.next_tx(),
                &mut info_buf,
            ) {
                if ir.is_ok() {
                    if let Ok(info) = PtpObjectInfo::parse(handle, &info_buf) {
                        if !info.is_directory && !info.filename.is_empty() {
                            items.push(info);
                        }
                    }
                }
            }
        }
        // Show most recent captures first
        items.reverse();
        Ok(items)
    }

    /// Downloads a full-resolution object (JPG, RAF, MOV/MP4) from the camera's SD card.
    pub fn download_object(&self, handle: u32) -> Result<Vec<u8>, PtpError> {
        let mut data = Vec::with_capacity(4 * 1024 * 1024);
        let resp = self.transport.send_command_with_read(
            PTP_OC_GET_OBJECT,
            &[handle],
            self.next_tx(),
            &mut data,
        )?;
        if !resp.is_ok() {
            return Err(PtpError::PtpResponseError {
                opcode: PTP_OC_GET_OBJECT,
                response_code: resp.code,
            });
        }
        Ok(data)
    }

    /// Downloads an object's embedded JPEG thumbnail (if provided by the camera firmware).
    pub fn download_object_thumb(&self, handle: u32) -> Result<Vec<u8>, PtpError> {
        let mut data = Vec::with_capacity(32 * 1024);
        let resp = self.transport.send_command_with_read(
            PTP_OC_GET_THUMB,
            &[handle],
            self.next_tx(),
            &mut data,
        )?;
        if !resp.is_ok() {
            return Err(PtpError::PtpResponseError {
                opcode: PTP_OC_GET_THUMB,
                response_code: resp.code,
            });
        }
        Ok(data)
    }
}

impl Drop for CameraSession {
    fn drop(&mut self) {
        // Cleanly terminate open capture session (0x1018 TerminateOpenCapture) so camera never stays hung!
        if self.connection_mode == CameraConnectionMode::WebcamOrTether
            && self.device_info.operations_supported.contains(&0x1018)
        {
            let _ = self
                .transport
                .send_command(0x1018, &[0], self.next_tx());
        }
        if self.connection_mode == CameraConnectionMode::WebcamOrTether
            && self
                .device_info
                .device_properties_supported
                .contains(&PTP_DPC_FUJI_PRIORITY_MODE)
        {
            let _ = self.set_property_value(
                PTP_DPC_FUJI_PRIORITY_MODE,
                &PtpPropertyValue::UInt16(0x0001),
            );
        }
        if !self.transport.transport_name().contains("Windows WPD") {
            let _ = self.transport.send_command(
                PTP_OC_CLOSE_SESSION,
                &[self.session_id],
                self.next_tx(),
            );
        }
    }
}

/// Discovers connected Fujifilm cameras via native OS drivers (`libusb` bulk when enabled + Windows WPD).
pub fn discover_usb_cameras() -> Result<Vec<DiscoveredCamera>, PtpError> {
    #[cfg(all(windows, feature = "libusb"))]
    {
        if let Ok(cams) = libusb_unix::enumerate_fujifilm_unix_devices() {
            if !cams.is_empty() {
                return Ok(cams);
            }
        }
        wpd_windows::enumerate_fujifilm_wpd_devices()
    }
    #[cfg(all(windows, not(feature = "libusb")))]
    {
        wpd_windows::enumerate_fujifilm_wpd_devices()
    }
    #[cfg(unix)]
    {
        libusb_unix::enumerate_fujifilm_unix_devices()
    }
    #[cfg(not(any(windows, unix)))]
    {
        Ok(Vec::new())
    }
}

/// Opens the first discovered USB Fujifilm camera via direct `libusb` bulk (preferred) or OS WPD transport.
pub fn open_first_usb_camera() -> Result<CameraSession, PtpError> {
    let devices = discover_usb_cameras()?;
    let first = devices.into_iter().next().ok_or(PtpError::DeviceNotFound)?;
    open_usb_camera(&first.device_id)
}

pub fn open_usb_camera(device_id: &str) -> Result<CameraSession, PtpError> {
    #[cfg(feature = "libusb")]
    {
        if device_id.starts_with("usb:") {
            let transport = libusb_unix::open_unix_usb_transport(device_id)?;
            return CameraSession::open(transport);
        }
    }
    #[cfg(windows)]
    {
        let transport = Arc::new(wpd_windows::WindowsWpdTransport::open(device_id)?);
        CameraSession::open(transport)
    }
    #[cfg(all(unix, not(windows)))]
    {
        let transport = libusb_unix::open_unix_usb_transport(device_id)?;
        CameraSession::open(transport)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = device_id;
        Err(PtpError::DeviceNotFound)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_session_probes_and_streams_jpeg() {
        let transport = Arc::new(MockXt30Transport::new(CameraConnectionMode::WebcamOrTether));
        let session = CameraSession::open(transport).expect("open mock X-T30");
        let report = session.probe_report();
        assert_eq!(report.device_info.model, "X-T30");
        assert_eq!(report.battery_percent, Some(84));
        assert!(report.liveview_capable);

        session.start_liveview_stream().expect("start stream");
        let mut frame = Vec::new();
        session
            .capture_liveview_jpeg(&mut frame)
            .expect("capture liveview jpeg");
        assert_eq!(&frame[..2], &[0xFF, 0xD8]);
    }
}
