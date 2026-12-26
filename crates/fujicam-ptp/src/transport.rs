use crate::protocol::*;
use byteorder::{LittleEndian, WriteBytesExt};
use parking_lot::Mutex;
use std::collections::HashMap;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PtpError {
    #[error("Nessuna fotocamera Fujifilm rilevata sul bus USB/WPD o Wi-Fi")]
    DeviceNotFound,

    #[error("Fotocamera occupata da un altro programma (chiudi FUJIFILM X Webcam o X Acquire): {0}")]
    DeviceBusy(String),

    #[error("Operazione PTP 0x{opcode:04X} rifiutata dalla fotocamera (ResponseCode 0x{response_code:04X})")]
    PtpResponseError { opcode: u16, response_code: u16 },

    #[error("La fotocamera non è in modalità X WEBCAM (modalità rilevata: {0:?})")]
    WrongCameraMode(CameraConnectionMode),

    #[error("Connessione con la fotocamera interrotta: {0}")]
    Disconnected(String),

    #[error("Errore di trasporto PTP: {0}")]
    Transport(String),
}

#[derive(Debug, Clone)]
pub struct PtpResponse {
    pub code: u16,
    pub params: Vec<u32>,
}

impl PtpResponse {
    pub fn is_ok(&self) -> bool {
        self.code == PTP_RC_OK || self.code == PTP_RC_SESSION_ALREADY_OPEN
    }
}

/// Abstract transport layer decoupling Fujifilm PTP logic from Windows WPD, USB libusb, Wi-Fi PTP/IP, or Mock.
pub trait PtpTransport: Send + Sync {
    fn transport_name(&self) -> &'static str;

    fn send_command(
        &self,
        opcode: u16,
        params: &[u32],
        transaction_id: u32,
    ) -> Result<PtpResponse, PtpError>;

    fn send_command_with_read(
        &self,
        opcode: u16,
        params: &[u32],
        transaction_id: u32,
        buf: &mut Vec<u8>,
    ) -> Result<PtpResponse, PtpError>;

    fn send_command_with_write(
        &self,
        opcode: u16,
        params: &[u32],
        transaction_id: u32,
        payload: &[u8],
    ) -> Result<PtpResponse, PtpError>;
}

/// Deterministic simulator of a physical Fujifilm X-T30 (VID 04CB, PID 02E3, Firmware 1.41)
/// for automated CI verification and dry-run diagnostics without physical hardware attached.
pub struct MockXt30Transport {
    mode: CameraConnectionMode,
    props: Mutex<HashMap<u16, (bool, u16, PtpPropertyValue)>>,
    frame_counter: Mutex<u64>,
}

impl MockXt30Transport {
    pub fn new(mode: CameraConnectionMode) -> Self {
        let mut map = HashMap::new();
        let exposure_writable = matches!(mode, CameraConnectionMode::WirelessPtpIp);
        map.insert(
            PTP_DPC_BATTERY_LEVEL,
            (false, PTP_DTC_UINT8, PtpPropertyValue::UInt8(84)),
        );
        map.insert(
            PTP_DPC_FUJI_PRIORITY_MODE,
            (true, PTP_DTC_UINT16, PtpPropertyValue::UInt16(0x0002)),
        );
        map.insert(
            PTP_DPC_FUJI_FILM_SIMULATION,
            (
                exposure_writable,
                PTP_DTC_UINT16,
                PtpPropertyValue::UInt16(0x000A), // Classic Chrome
            ),
        );
        map.insert(
            PTP_DPC_EXPOSURE_INDEX_ISO,
            (
                exposure_writable,
                PTP_DTC_UINT16,
                PtpPropertyValue::UInt16(640),
            ),
        );
        map.insert(
            PTP_DPC_EXPOSURE_BIAS_COMPENSATION,
            (exposure_writable, PTP_DTC_INT16, PtpPropertyValue::Int16(333)),
        );

        Self {
            mode,
            props: Mutex::new(map),
            frame_counter: Mutex::new(0),
        }
    }

    /// Generates a valid minimal 8x8 baseline JPEG frame for fast deterministic decoding tests.
    fn synthetic_jpeg_bytes(seq: u64) -> Vec<u8> {
        vec![
            0xFF, 0xD8, // SOI
            0xFF, 0xFE, 0x00, 0x06, b'F', b'J', (seq & 0xFF) as u8, 0x00, // COM marker
            0xFF, 0xDB, 0x00, 0x43, 0x00, // DQT
            0x08, 0x06, 0x06, 0x07, 0x06, 0x05, 0x08, 0x07,
            0x07, 0x07, 0x09, 0x09, 0x08, 0x0A, 0x0C, 0x14,
            0x0D, 0x0C, 0x0B, 0x0B, 0x0C, 0x19, 0x12, 0x13,
            0x0F, 0x14, 0x1D, 0x1A, 0x1F, 0x1E, 0x1D, 0x1A,
            0x1C, 0x1C, 0x20, 0x24, 0x2E, 0x27, 0x20, 0x22,
            0x2C, 0x23, 0x1C, 0x1C, 0x28, 0x37, 0x29, 0x2C,
            0x30, 0x31, 0x34, 0x34, 0x34, 0x1F, 0x27, 0x39,
            0x3D, 0x38, 0x32, 0x3C, 0x2E, 0x33, 0x34, 0x32,
            0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x08, 0x00, 0x08, 0x01, 0x01, 0x11, 0x00, // SOF0 8x8 Grayscale
            0xFF, 0xC4, 0x00, 0x1F, 0x00, // DHT DC
            0x00, 0x01, 0x05, 0x01, 0x01, 0x01, 0x01, 0x01,
            0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B,
            0xFF, 0xC4, 0x00, 0x14, 0x10, // DHT AC (minimal EOB only)
            0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00,
            0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, // SOS
            0x1F, // DC=0 (00), AC=EOB (0), 1-bit pad (11111)
            0xFF, 0xD9, // EOI
        ]
    }
}

impl PtpTransport for MockXt30Transport {
    fn transport_name(&self) -> &'static str {
        "MockXt30(04cb:02e3)"
    }

    fn send_command(
        &self,
        opcode: u16,
        _params: &[u32],
        _transaction_id: u32,
    ) -> Result<PtpResponse, PtpError> {
        match opcode {
            PTP_OC_OPEN_SESSION | PTP_OC_CLOSE_SESSION | PTP_OC_FUJI_INITIATE_MOVIE_CAPTURE | PTP_OC_FUJI_TERMINATE_MOVIE_CAPTURE => {
                Ok(PtpResponse {
                    code: PTP_RC_OK,
                    params: vec![],
                })
            }
            _ => Ok(PtpResponse {
                code: PTP_RC_OPERATION_NOT_SUPPORTED,
                params: vec![],
            }),
        }
    }

    fn send_command_with_read(
        &self,
        opcode: u16,
        params: &[u32],
        _transaction_id: u32,
        buf: &mut Vec<u8>,
    ) -> Result<PtpResponse, PtpError> {
        buf.clear();
        match opcode {
            PTP_OC_GET_DEVICE_INFO => {
                let mut ops = vec![
                    PTP_OC_GET_DEVICE_INFO,
                    PTP_OC_OPEN_SESSION,
                    PTP_OC_CLOSE_SESSION,
                    PTP_OC_GET_OBJECT,
                    PTP_OC_GET_DEVICE_PROP_DESC,
                    PTP_OC_GET_DEVICE_PROP_VALUE,
                    PTP_OC_SET_DEVICE_PROP_VALUE,
                ];
                let mut dprops: Vec<u16> = self.props.lock().keys().copied().collect();
                dprops.sort_unstable();

                if self.mode == CameraConnectionMode::WebcamOrTether
                    || self.mode == CameraConnectionMode::WirelessPtpIp
                {
                    ops.push(PTP_OC_FUJI_GET_LIVEVIEW_IMAGE);
                    dprops.push(PTP_DPC_FUJI_LIVEVIEW_STATUS);
                } else if self.mode == CameraConnectionMode::RawConvBackup {
                    dprops.push(0xD18E);
                }

                let info = PtpDeviceInfo {
                    standard_version: 100,
                    vendor_extension_id: 6,
                    vendor_extension_version: 100,
                    vendor_extension_desc: "fujifilm.co.jp: 1.0;".into(),
                    functional_mode: 0,
                    operations_supported: ops,
                    events_supported: vec![0x4002, 0x4006],
                    device_properties_supported: dprops,
                    capture_formats: vec![0x3801],
                    image_formats: vec![0x3801],
                    manufacturer: "FUJIFILM".into(),
                    model: "X-T30".into(),
                    device_version: "1.41".into(),
                    serial_number: "MOCK-XT30-001".into(),
                };
                buf.extend_from_slice(&info.encode());
                Ok(PtpResponse {
                    code: PTP_RC_OK,
                    params: vec![],
                })
            }
            PTP_OC_GET_DEVICE_PROP_DESC => {
                let code = params.first().copied().unwrap_or(0) as u16;
                let props = self.props.lock();
                if let Some((writable, dtype, val)) = props.get(&code) {
                    let _ = buf.write_u16::<LittleEndian>(code);
                    let _ = buf.write_u16::<LittleEndian>(*dtype);
                    buf.push(if *writable { 1 } else { 0 });
                    buf.extend_from_slice(&val.encode()); // factory default
                    buf.extend_from_slice(&val.encode()); // current
                    buf.push(0); // FormFlag = None
                    Ok(PtpResponse {
                        code: PTP_RC_OK,
                        params: vec![],
                    })
                } else {
                    Ok(PtpResponse {
                        code: PTP_RC_DEVICE_PROP_NOT_SUPPORTED,
                        params: vec![],
                    })
                }
            }
            PTP_OC_GET_DEVICE_PROP_VALUE => {
                let code = params.first().copied().unwrap_or(0) as u16;
                let props = self.props.lock();
                if let Some((_, _, val)) = props.get(&code) {
                    buf.extend_from_slice(&val.encode());
                    Ok(PtpResponse {
                        code: PTP_RC_OK,
                        params: vec![],
                    })
                } else {
                    Ok(PtpResponse {
                        code: PTP_RC_DEVICE_PROP_NOT_SUPPORTED,
                        params: vec![],
                    })
                }
            }
            PTP_OC_FUJI_GET_LIVEVIEW_IMAGE | PTP_OC_GET_OBJECT => {
                let mut seq = self.frame_counter.lock();
                *seq += 1;
                buf.extend_from_slice(&Self::synthetic_jpeg_bytes(*seq));
                Ok(PtpResponse {
                    code: PTP_RC_OK,
                    params: vec![],
                })
            }
            _ => Ok(PtpResponse {
                code: PTP_RC_OPERATION_NOT_SUPPORTED,
                params: vec![],
            }),
        }
    }

    fn send_command_with_write(
        &self,
        opcode: u16,
        params: &[u32],
        _transaction_id: u32,
        payload: &[u8],
    ) -> Result<PtpResponse, PtpError> {
        if opcode == PTP_OC_SET_DEVICE_PROP_VALUE {
            let code = params.first().copied().unwrap_or(0) as u16;
            let mut props = self.props.lock();
            if let Some((writable, dtype, slot)) = props.get_mut(&code) {
                if !*writable {
                    return Ok(PtpResponse {
                        code: PTP_RC_ACCESS_DENIED,
                        params: vec![],
                    });
                }
                let mut cur = std::io::Cursor::new(payload);
                if let Ok(decoded) = PtpPropertyValue::decode(*dtype, &mut cur) {
                    *slot = decoded;
                    return Ok(PtpResponse {
                        code: PTP_RC_OK,
                        params: vec![],
                    });
                }
            }
        }
        Ok(PtpResponse {
            code: PTP_RC_OPERATION_NOT_SUPPORTED,
            params: vec![],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zune_jpeg::JpegDecoder;

    #[test]
    fn mock_xt30_synthetic_jpeg_decodes_cleanly() {
        let mock = MockXt30Transport::new(CameraConnectionMode::WebcamOrTether);
        let mut buf = Vec::new();
        let resp = mock
            .send_command_with_read(PTP_OC_FUJI_GET_LIVEVIEW_IMAGE, &[], 1, &mut buf)
            .expect("liveview read");
        assert!(resp.is_ok());
        let mut decoder = JpegDecoder::new(&buf);
        let pixels = decoder.decode().expect("valid JPEG frame");
        assert!(!pixels.is_empty());
    }
}
