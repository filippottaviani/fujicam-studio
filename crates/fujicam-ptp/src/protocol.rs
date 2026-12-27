use byteorder::{LittleEndian, ReadBytesExt, WriteBytesExt};
use serde::{Deserialize, Serialize};
use std::io::{Cursor, Read};

/// Fujifilm USB Vendor ID
pub const FUJIFILM_VID: u16 = 0x04CB;

/// Known Fujifilm X-Series / GFX USB Product IDs
pub const FUJIFILM_PID_XT30: u16 = 0x02E3;
pub const FUJIFILM_PID_XT3: u16 = 0x02D9;
pub const FUJIFILM_PID_XPRO3: u16 = 0x02E5;
pub const FUJIFILM_PID_XT4: u16 = 0x02E7;
pub const FUJIFILM_PID_X100V: u16 = 0x02EA;
pub const FUJIFILM_PID_XT30_II: u16 = 0x02ED;
pub const FUJIFILM_PID_XS10: u16 = 0x02EE;
pub const FUJIFILM_PID_XT5: u16 = 0x02F5;

// Standard ISO 15740 PTP Operation Codes
pub const PTP_OC_GET_DEVICE_INFO: u16 = 0x1001;
pub const PTP_OC_OPEN_SESSION: u16 = 0x1002;
pub const PTP_OC_CLOSE_SESSION: u16 = 0x1003;
pub const PTP_OC_GET_STORAGE_IDS: u16 = 0x1004;
pub const PTP_OC_GET_NUM_OBJECTS: u16 = 0x1006;
pub const PTP_OC_GET_OBJECT_HANDLES: u16 = 0x1007;
pub const PTP_OC_GET_OBJECT_INFO: u16 = 0x1008;
pub const PTP_OC_GET_OBJECT: u16 = 0x1009;
pub const PTP_OC_GET_THUMB: u16 = 0x100A;
pub const PTP_OC_DELETE_OBJECT: u16 = 0x100B;
pub const PTP_OC_INITIATE_CAPTURE: u16 = 0x100E;
pub const PTP_OC_GET_DEVICE_PROP_DESC: u16 = 0x1014;
pub const PTP_OC_GET_DEVICE_PROP_VALUE: u16 = 0x1015;
pub const PTP_OC_SET_DEVICE_PROP_VALUE: u16 = 0x1016;
pub const PTP_OC_RESET_DEVICE_PROP_VALUE: u16 = 0x1017;
pub const PTP_OC_INITIATE_OPEN_CAPTURE: u16 = 0x101C;

// Fujifilm Vendor-Extended Operation Codes (discovered in libgphoto2 / FujiKit / libfuji)
pub const PTP_OC_FUJI_INITIATE_MOVIE_CAPTURE: u16 = 0x900C;
pub const PTP_OC_FUJI_TERMINATE_MOVIE_CAPTURE: u16 = 0x900D;
pub const PTP_OC_FUJI_GET_EVENTS: u16 = 0x9015;
pub const PTP_OC_FUJI_GET_LIVEVIEW_IMAGE: u16 = 0x902C;

// Fujifilm Live View pseudo-object handle used by GetObject (0x1009) in Preview/Webcam mode
pub const FUJI_LIVEVIEW_OBJECT_HANDLE: u32 = 0x8000_0001;
pub const FUJI_LIVEVIEW_FALLBACK_HANDLE: u32 = 0x0000_0000;

// PTP Response Codes
pub const PTP_RC_OK: u16 = 0x2001;
pub const PTP_RC_GENERAL_ERROR: u16 = 0x2002;
pub const PTP_RC_SESSION_NOT_OPEN: u16 = 0x2003;
pub const PTP_RC_OPERATION_NOT_SUPPORTED: u16 = 0x2005;
pub const PTP_RC_DEVICE_PROP_NOT_SUPPORTED: u16 = 0x200A;
pub const PTP_RC_DEVICE_BUSY: u16 = 0x2019;
pub const PTP_RC_SESSION_ALREADY_OPEN: u16 = 0x201E;
pub const PTP_RC_ACCESS_DENIED: u16 = 0x200F;

// Standard & Fujifilm Device Property Codes
pub const PTP_DPC_BATTERY_LEVEL: u16 = 0x5001;
pub const PTP_DPC_WHITE_BALANCE: u16 = 0x5005;
pub const PTP_DPC_FNUMBER: u16 = 0x5007;
pub const PTP_DPC_FOCUS_MODE: u16 = 0x500A;
pub const PTP_DPC_EXPOSURE_TIME: u16 = 0x500D;
pub const PTP_DPC_EXPOSURE_PROGRAM_MODE: u16 = 0x500E;
pub const PTP_DPC_EXPOSURE_INDEX_ISO: u16 = 0x500F;
pub const PTP_DPC_EXPOSURE_BIAS_COMPENSATION: u16 = 0x5010;

pub const PTP_DPC_FUJI_FILM_SIMULATION: u16 = 0xD001;
pub const PTP_DPC_FUJI_DYNAMIC_RANGE: u16 = 0xD007;
pub const PTP_DPC_FUJI_COLOR_TEMP: u16 = 0xD017;
pub const PTP_DPC_FUJI_USB_MODE: u16 = 0xD16E;
pub const PTP_DPC_FUJI_LIVEVIEW_QUALITY: u16 = 0xD173;
pub const PTP_DPC_FUJI_LIVEVIEW_SIZE: u16 = 0xD174;
pub const PTP_DPC_FUJI_RELEASE_MODE: u16 = 0xD201;
pub const PTP_DPC_FUJI_PRIORITY_MODE: u16 = 0xD207;
pub const PTP_DPC_FUJI_DEVICE_NAME: u16 = 0xD20B;
pub const PTP_DPC_FUJI_MEDIA_STATUS: u16 = 0xD20E;
pub const PTP_DPC_FUJI_CURRENT_STATE: u16 = 0xD212;
pub const PTP_DPC_FUJI_LIVEVIEW_STATUS: u16 = 0xD21C;
pub const PTP_DPC_FUJI_BATTERY_EXT: u16 = 0xD36B;

// PTP Data Type Codes
pub const PTP_DTC_INT8: u16 = 0x0001;
pub const PTP_DTC_UINT8: u16 = 0x0002;
pub const PTP_DTC_INT16: u16 = 0x0003;
pub const PTP_DTC_UINT16: u16 = 0x0004;
pub const PTP_DTC_INT32: u16 = 0x0005;
pub const PTP_DTC_UINT32: u16 = 0x0006;
pub const PTP_DTC_STR: u16 = 0xFFFF;

/// Maps known Fujifilm USB Product IDs to marketing model names.
pub fn lookup_fujifilm_model(pid: u16) -> &'static str {
    match pid {
        FUJIFILM_PID_XT30 => "FUJIFILM X-T30",
        FUJIFILM_PID_XT30_II => "FUJIFILM X-T30 II",
        FUJIFILM_PID_XT3 => "FUJIFILM X-T3",
        FUJIFILM_PID_XT4 => "FUJIFILM X-T4",
        FUJIFILM_PID_XS10 => "FUJIFILM X-S10",
        FUJIFILM_PID_XPRO3 => "FUJIFILM X-Pro3",
        FUJIFILM_PID_X100V => "FUJIFILM X100V",
        FUJIFILM_PID_XT5 => "FUJIFILM X-T5",
        _ => "FUJIFILM X/GFX Series Camera",
    }
}

/// Human-readable label for standard and Fujifilm vendor PTP property codes.
pub fn human_prop_name(code: u16) -> &'static str {
    match code {
        PTP_DPC_BATTERY_LEVEL => "BatteryLevel",
        PTP_DPC_WHITE_BALANCE => "WhiteBalance",
        PTP_DPC_FNUMBER => "ApertureFNumber",
        PTP_DPC_FOCUS_MODE => "FocusMode",
        PTP_DPC_EXPOSURE_TIME => "ShutterExposureTime",
        PTP_DPC_EXPOSURE_PROGRAM_MODE => "ExposureProgramMode",
        PTP_DPC_EXPOSURE_INDEX_ISO => "ISO",
        PTP_DPC_EXPOSURE_BIAS_COMPENSATION => "ExposureCompensationEV",
        PTP_DPC_FUJI_FILM_SIMULATION => "FujiFilmSimulation",
        PTP_DPC_FUJI_DYNAMIC_RANGE => "FujiDynamicRange",
        PTP_DPC_FUJI_COLOR_TEMP => "FujiColorTemperature",
        PTP_DPC_FUJI_USB_MODE => "FujiUsbConnectionMode",
        PTP_DPC_FUJI_RELEASE_MODE => "FujiReleaseMode",
        PTP_DPC_FUJI_PRIORITY_MODE => "FujiPriorityMode",
        PTP_DPC_FUJI_DEVICE_NAME => "FujiDeviceName",
        PTP_DPC_FUJI_MEDIA_STATUS => "FujiMediaStatus",
        PTP_DPC_FUJI_CURRENT_STATE => "FujiCurrentState",
        PTP_DPC_FUJI_LIVEVIEW_QUALITY => "FujiLiveViewQuality",
        PTP_DPC_FUJI_LIVEVIEW_STATUS => "FujiLiveViewStatus",
        PTP_DPC_FUJI_LIVEVIEW_SIZE => "FujiLiveViewSize",
        PTP_DPC_FUJI_BATTERY_EXT => "FujiBatteryInfo",
        0xD18E..=0xD1A5 => "FujiCustomRecipeRegister",
        _ => "VendorProperty",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraConnectionMode {
    /// Camera is in `X WEBCAM` or `USB TETHER SHOOTING` mode and ready to stream MJPEG frames
    WebcamOrTether,
    /// Camera is in `USB RAW CONV. / BACKUP RESTORE` mode (ideal for reading/writing C1-C7 recipes)
    RawConvBackup,
    /// Camera is in Mass Storage / MTP Card Reader mode (cannot stream Live View until changed in menu)
    CardReaderOnly,
    /// Connected wirelessly via Fujifilm PTP/IP Wi-Fi
    WirelessPtpIp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PtpDeviceInfo {
    pub standard_version: u16,
    pub vendor_extension_id: u32,
    pub vendor_extension_version: u16,
    pub vendor_extension_desc: String,
    pub functional_mode: u16,
    pub operations_supported: Vec<u16>,
    pub events_supported: Vec<u16>,
    pub device_properties_supported: Vec<u16>,
    pub capture_formats: Vec<u16>,
    pub image_formats: Vec<u16>,
    pub manufacturer: String,
    pub model: String,
    pub device_version: String,
    pub serial_number: String,
}

impl PtpDeviceInfo {
    pub fn parse(bytes: &[u8]) -> std::io::Result<Self> {
        let mut cur = Cursor::new(bytes);
        let standard_version = cur.read_u16::<LittleEndian>()?;
        let vendor_extension_id = cur.read_u32::<LittleEndian>()?;
        let vendor_extension_version = cur.read_u16::<LittleEndian>()?;
        let vendor_extension_desc = read_ptp_string(&mut cur)?;
        let functional_mode = cur.read_u16::<LittleEndian>()?;
        let operations_supported = read_u16_array(&mut cur)?;
        let events_supported = read_u16_array(&mut cur)?;
        let device_properties_supported = read_u16_array(&mut cur)?;
        let capture_formats = read_u16_array(&mut cur)?;
        let image_formats = read_u16_array(&mut cur)?;
        let manufacturer = read_ptp_string(&mut cur)?;
        let model = read_ptp_string(&mut cur)?;
        let device_version = read_ptp_string(&mut cur)?;
        let serial_number = read_ptp_string(&mut cur).unwrap_or_default();

        Ok(Self {
            standard_version,
            vendor_extension_id,
            vendor_extension_version,
            vendor_extension_desc,
            functional_mode,
            operations_supported,
            events_supported,
            device_properties_supported,
            capture_formats,
            image_formats,
            manufacturer,
            model,
            device_version,
            serial_number,
        })
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(256);
        let _ = out.write_u16::<LittleEndian>(self.standard_version);
        let _ = out.write_u32::<LittleEndian>(self.vendor_extension_id);
        let _ = out.write_u16::<LittleEndian>(self.vendor_extension_version);
        write_ptp_string(&mut out, &self.vendor_extension_desc);
        let _ = out.write_u16::<LittleEndian>(self.functional_mode);
        write_u16_array(&mut out, &self.operations_supported);
        write_u16_array(&mut out, &self.events_supported);
        write_u16_array(&mut out, &self.device_properties_supported);
        write_u16_array(&mut out, &self.capture_formats);
        write_u16_array(&mut out, &self.image_formats);
        write_ptp_string(&mut out, &self.manufacturer);
        write_ptp_string(&mut out, &self.model);
        write_ptp_string(&mut out, &self.device_version);
        write_ptp_string(&mut out, &self.serial_number);
        out
    }

    /// Infers the active Fujifilm USB connection mode from supported opcodes and properties.
    pub fn infer_connection_mode(&self) -> CameraConnectionMode {
        if self.device_properties_supported.iter().any(|&p| (0xD18E..=0xD1A5).contains(&p))
            && !self.device_properties_supported.contains(&PTP_DPC_FUJI_LIVEVIEW_STATUS)
            && !self.operations_supported.contains(&PTP_OC_FUJI_GET_LIVEVIEW_IMAGE)
        {
            return CameraConnectionMode::RawConvBackup;
        }

        if self.operations_supported.contains(&PTP_OC_FUJI_GET_LIVEVIEW_IMAGE)
            || self.device_properties_supported.contains(&PTP_DPC_FUJI_PRIORITY_MODE)
            || self.device_properties_supported.contains(&PTP_DPC_FUJI_LIVEVIEW_STATUS)
        {
            return CameraConnectionMode::WebcamOrTether;
        }

        CameraConnectionMode::CardReaderOnly
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum PtpPropertyValue {
    Int8(i8),
    UInt8(u8),
    Int16(i16),
    UInt16(u16),
    Int32(i32),
    UInt32(u32),
    String(String),
    Raw(Vec<u8>),
}

impl PtpPropertyValue {
    pub fn decode(data_type: u16, cur: &mut Cursor<&[u8]>) -> std::io::Result<Self> {
        match data_type {
            PTP_DTC_INT8 => Ok(Self::Int8(cur.read_i8()?)),
            PTP_DTC_UINT8 => Ok(Self::UInt8(cur.read_u8()?)),
            PTP_DTC_INT16 => Ok(Self::Int16(cur.read_i16::<LittleEndian>()?)),
            PTP_DTC_UINT16 => Ok(Self::UInt16(cur.read_u16::<LittleEndian>()?)),
            PTP_DTC_INT32 => Ok(Self::Int32(cur.read_i32::<LittleEndian>()?)),
            PTP_DTC_UINT32 => Ok(Self::UInt32(cur.read_u32::<LittleEndian>()?)),
            PTP_DTC_STR => Ok(Self::String(read_ptp_string(cur)?)),
            _ => {
                let mut rest = Vec::new();
                cur.read_to_end(&mut rest)?;
                Ok(Self::Raw(rest))
            }
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        match self {
            Self::Int8(v) => {
                let _ = buf.write_i8(*v);
            }
            Self::UInt8(v) => {
                let _ = buf.write_u8(*v);
            }
            Self::Int16(v) => {
                let _ = buf.write_i16::<LittleEndian>(*v);
            }
            Self::UInt16(v) => {
                let _ = buf.write_u16::<LittleEndian>(*v);
            }
            Self::Int32(v) => {
                let _ = buf.write_i32::<LittleEndian>(*v);
            }
            Self::UInt32(v) => {
                let _ = buf.write_u32::<LittleEndian>(*v);
            }
            Self::String(s) => write_ptp_string(&mut buf, s),
            Self::Raw(bytes) => buf.extend_from_slice(bytes),
        }
        buf
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int8(v) => Some(*v as i64),
            Self::UInt8(v) => Some(*v as i64),
            Self::Int16(v) => Some(*v as i64),
            Self::UInt16(v) => Some(*v as i64),
            Self::Int32(v) => Some(*v as i64),
            Self::UInt32(v) => Some(*v as i64),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PtpDevicePropDesc {
    pub property_code: u16,
    pub property_name: String,
    pub data_type: u16,
    pub writable: bool,
    pub factory_default: PtpPropertyValue,
    pub current_value: PtpPropertyValue,
    pub allowed_values: Vec<PtpPropertyValue>,
}

impl PtpDevicePropDesc {
    pub fn parse(bytes: &[u8]) -> std::io::Result<Self> {
        let mut cur = Cursor::new(bytes);
        let property_code = cur.read_u16::<LittleEndian>()?;
        let data_type = cur.read_u16::<LittleEndian>()?;
        let get_set = cur.read_u8()?;
        let factory_default = PtpPropertyValue::decode(data_type, &mut cur)?;
        let current_value = PtpPropertyValue::decode(data_type, &mut cur)?;
        let form_flag = cur.read_u8().unwrap_or(0);

        let mut allowed_values = Vec::new();
        if form_flag == 0x02 {
            // EnumForm
            if let Ok(count) = cur.read_u16::<LittleEndian>() {
                for _ in 0..count {
                    if let Ok(v) = PtpPropertyValue::decode(data_type, &mut cur) {
                        allowed_values.push(v);
                    } else {
                        break;
                    }
                }
            }
        } else if form_flag == 0x01 {
            // RangeForm: min, max, step
            for _ in 0..3 {
                if let Ok(v) = PtpPropertyValue::decode(data_type, &mut cur) {
                    allowed_values.push(v);
                }
            }
        }

        Ok(Self {
            property_code,
            property_name: human_prop_name(property_code).to_string(),
            data_type,
            writable: get_set == 0x01,
            factory_default,
            current_value,
            allowed_values,
        })
    }
}

pub fn read_ptp_string(cur: &mut Cursor<&[u8]>) -> std::io::Result<String> {
    let num_chars = cur.read_u8()? as usize;
    if num_chars == 0 {
        return Ok(String::new());
    }
    let mut utf16 = Vec::with_capacity(num_chars);
    for _ in 0..num_chars {
        utf16.push(cur.read_u16::<LittleEndian>()?);
    }
    if utf16.last() == Some(&0) {
        utf16.pop();
    }
    Ok(String::from_utf16_lossy(&utf16))
}

pub fn write_ptp_string(out: &mut Vec<u8>, s: &str) {
    if s.is_empty() {
        out.push(0);
        return;
    }
    let mut utf16: Vec<u16> = s.encode_utf16().collect();
    utf16.push(0);
    let len = utf16.len().min(255);
    out.push(len as u8);
    for &ch in &utf16[..len] {
        let _ = out.write_u16::<LittleEndian>(ch);
    }
}

pub fn read_u32_array(cur: &mut Cursor<&[u8]>) -> std::io::Result<Vec<u32>> {
    let len = cur.read_u32::<LittleEndian>()? as usize;
    let safe_len = len.min(65_536);
    let mut items = Vec::with_capacity(safe_len);
    for _ in 0..safe_len {
        items.push(cur.read_u32::<LittleEndian>()?);
    }
    Ok(items)
}

/// ISO 15740 PTP ObjectInfo metadata entry for a file/photo/video on the camera's SD card.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PtpObjectInfo {
    pub handle: u32,
    pub storage_id: u32,
    pub object_format: u16,
    pub size_bytes: u64,
    pub filename: String,
    pub capture_date: String,
    pub image_width: u32,
    pub image_height: u32,
    pub is_directory: bool,
    pub format_label: String,
}

impl PtpObjectInfo {
    pub fn parse(handle: u32, bytes: &[u8]) -> std::io::Result<Self> {
        let mut cur = Cursor::new(bytes);
        let storage_id = cur.read_u32::<LittleEndian>()?;
        let object_format = cur.read_u16::<LittleEndian>()?;
        let _protection_status = cur.read_u16::<LittleEndian>()?;
        let compressed_size = cur.read_u32::<LittleEndian>()? as u64;
        let _thumb_format = cur.read_u16::<LittleEndian>()?;
        let _thumb_compressed_size = cur.read_u32::<LittleEndian>()?;
        let _thumb_pix_width = cur.read_u32::<LittleEndian>()?;
        let _thumb_pix_height = cur.read_u32::<LittleEndian>()?;
        let image_width = cur.read_u32::<LittleEndian>()?;
        let image_height = cur.read_u32::<LittleEndian>()?;
        let _image_bit_depth = cur.read_u32::<LittleEndian>()?;
        let _parent_object = cur.read_u32::<LittleEndian>()?;
        let _association_type = cur.read_u16::<LittleEndian>()?;
        let _association_desc = cur.read_u32::<LittleEndian>()?;
        let _seq_num = cur.read_u32::<LittleEndian>()?;
        let filename = read_ptp_string(&mut cur).unwrap_or_default();
        let capture_date = read_ptp_string(&mut cur).unwrap_or_default();

        let is_directory = object_format == 0x3001;
        let ext = filename
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        let format_label = match (object_format, ext.as_str()) {
            (0x3001, _) => "DIR".into(),
            (0x3801, _) | (_, "JPG" | "JPEG") => "JPG".into(),
            (_, "RAF") => "RAF".into(),
            (0x300D, _) | (_, "MOV") => "MOV".into(),
            (_, "MP4") => "MP4".into(),
            (_, e) if !e.is_empty() && e.len() <= 4 => e.to_string(),
            _ => format!("0x{object_format:04X}"),
        };

        Ok(Self {
            handle,
            storage_id,
            object_format,
            size_bytes: compressed_size,
            filename,
            capture_date,
            image_width,
            image_height,
            is_directory,
            format_label,
        })
    }
}

fn read_u16_array(cur: &mut Cursor<&[u8]>) -> std::io::Result<Vec<u16>> {
    let len = cur.read_u32::<LittleEndian>()? as usize;
    let safe_len = len.min(4096);
    let mut items = Vec::with_capacity(safe_len);
    for _ in 0..safe_len {
        items.push(cur.read_u16::<LittleEndian>()?);
    }
    Ok(items)
}

fn write_u16_array(out: &mut Vec<u8>, items: &[u16]) {
    let _ = out.write_u32::<LittleEndian>(items.len() as u32);
    for &item in items {
        let _ = out.write_u16::<LittleEndian>(item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_ptp_device_info_xt30() {
        let info = PtpDeviceInfo {
            standard_version: 100,
            vendor_extension_id: 0x0000_0006,
            vendor_extension_version: 100,
            vendor_extension_desc: "fujifilm.co.jp: 1.0;".into(),
            functional_mode: 0,
            operations_supported: vec![
                PTP_OC_GET_DEVICE_INFO,
                PTP_OC_OPEN_SESSION,
                PTP_OC_GET_OBJECT,
                PTP_OC_FUJI_GET_LIVEVIEW_IMAGE,
            ],
            events_supported: vec![0x4002],
            device_properties_supported: vec![
                PTP_DPC_BATTERY_LEVEL,
                PTP_DPC_FUJI_PRIORITY_MODE,
                PTP_DPC_FUJI_LIVEVIEW_STATUS,
            ],
            capture_formats: vec![0x3801],
            image_formats: vec![0x3801],
            manufacturer: "FUJIFILM".into(),
            model: "X-T30".into(),
            device_version: "1.41".into(),
            serial_number: "9AQ12345".into(),
        };

        let bytes = info.encode();
        let parsed = PtpDeviceInfo::parse(&bytes).expect("parse DeviceInfo");
        assert_eq!(parsed, info);
        assert_eq!(
            parsed.infer_connection_mode(),
            CameraConnectionMode::WebcamOrTether
        );
    }
}
