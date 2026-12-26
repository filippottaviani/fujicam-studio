#![cfg(windows)]

use crate::protocol::{lookup_fujifilm_model, FUJIFILM_VID};
use crate::transport::{PtpError, PtpResponse, PtpTransport};
use crate::DiscoveredCamera;
use parking_lot::Mutex;
use windows::core::{GUID, PCWSTR, PROPVARIANT, PWSTR};
use windows::Win32::Devices::PortableDevices::{
    IPortableDevice, IPortableDeviceManager, IPortableDevicePropVariantCollection,
    IPortableDeviceValues, PortableDeviceFTM, PortableDeviceManager,
    PortableDevicePropVariantCollection, PortableDeviceValues,
    WPD_CATEGORY_MTP_EXT_VENDOR_OPERATIONS, WPD_CLIENT_MAJOR_VERSION, WPD_CLIENT_MINOR_VERSION,
    WPD_CLIENT_NAME, WPD_CLIENT_REVISION, WPD_PROPERTY_COMMON_COMMAND_CATEGORY,
    WPD_PROPERTY_COMMON_COMMAND_ID, WPD_PROPERTY_COMMON_HRESULT,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

const fn mtp_ext_key(fmtid: GUID, pid: u32) -> PROPERTYKEY {
    PROPERTYKEY { fmtid, pid }
}

const PID_CMD_EXEC_WITHOUT_DATA: u32 = 12;
const PID_CMD_EXEC_WITH_DATA_TO_READ: u32 = 13;
const PID_CMD_EXEC_WITH_DATA_TO_WRITE: u32 = 14;
const PID_CMD_READ_DATA: u32 = 15;
const PID_CMD_WRITE_DATA: u32 = 16;
const PID_CMD_END_DATA_TRANSFER: u32 = 17;

const WPD_PROP_MTP_EXT_OPERATION_CODE: PROPERTYKEY =
    mtp_ext_key(WPD_CATEGORY_MTP_EXT_VENDOR_OPERATIONS, 1001);
const WPD_PROP_MTP_EXT_OPERATION_PARAMS: PROPERTYKEY =
    mtp_ext_key(WPD_CATEGORY_MTP_EXT_VENDOR_OPERATIONS, 1002);
const WPD_PROP_MTP_EXT_RESPONSE_CODE: PROPERTYKEY =
    mtp_ext_key(WPD_CATEGORY_MTP_EXT_VENDOR_OPERATIONS, 1003);
const WPD_PROP_MTP_EXT_RESPONSE_PARAMS: PROPERTYKEY =
    mtp_ext_key(WPD_CATEGORY_MTP_EXT_VENDOR_OPERATIONS, 1004);
const WPD_PROP_MTP_EXT_TRANSFER_CONTEXT: PROPERTYKEY =
    mtp_ext_key(WPD_CATEGORY_MTP_EXT_VENDOR_OPERATIONS, 1006);
const WPD_PROP_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE: PROPERTYKEY =
    mtp_ext_key(WPD_CATEGORY_MTP_EXT_VENDOR_OPERATIONS, 1007);
const WPD_PROP_MTP_EXT_TRANSFER_NUM_BYTES_TO_READ: PROPERTYKEY =
    mtp_ext_key(WPD_CATEGORY_MTP_EXT_VENDOR_OPERATIONS, 1008);
const WPD_PROP_MTP_EXT_TRANSFER_NUM_BYTES_READ: PROPERTYKEY =
    mtp_ext_key(WPD_CATEGORY_MTP_EXT_VENDOR_OPERATIONS, 1009);
const WPD_PROP_MTP_EXT_TRANSFER_NUM_BYTES_TO_WRITE: PROPERTYKEY =
    mtp_ext_key(WPD_CATEGORY_MTP_EXT_VENDOR_OPERATIONS, 1010);
const WPD_PROP_MTP_EXT_TRANSFER_DATA: PROPERTYKEY =
    mtp_ext_key(WPD_CATEGORY_MTP_EXT_VENDOR_OPERATIONS, 1012);
const WPD_PROP_MTP_EXT_OPTIMAL_TRANSFER_BUFFER_SIZE: PROPERTYKEY =
    mtp_ext_key(WPD_CATEGORY_MTP_EXT_VENDOR_OPERATIONS, 1013);

fn ensure_com_initialized() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

fn parse_vid_pid_from_pnp_id(pnp_id: &str) -> Option<(u16, u16)> {
    let lower = pnp_id.to_ascii_lowercase();
    let vid_idx = lower.find("vid_")?;
    let pid_idx = lower.find("pid_")?;
    let vid_hex = lower.get(vid_idx + 4..vid_idx + 8)?;
    let pid_hex = lower.get(pid_idx + 4..pid_idx + 8)?;
    let vid = u16::from_str_radix(vid_hex, 16).ok()?;
    let pid = u16::from_str_radix(pid_hex, 16).ok()?;
    Some((vid, pid))
}

/// Enumerates all Fujifilm cameras currently recognized by the native Windows WPD/MTP stack (Zero-Zadig).
pub fn enumerate_fujifilm_wpd_devices() -> Result<Vec<DiscoveredCamera>, PtpError> {
    ensure_com_initialized();
    unsafe {
        let manager: IPortableDeviceManager =
            CoCreateInstance(&PortableDeviceManager, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| PtpError::Transport(format!("CoCreateInstance WPD Manager: {e}")))?;

        let _ = manager.RefreshDeviceList();

        let mut count: u32 = 0;
        manager
            .GetDevices(std::ptr::null_mut(), &mut count)
            .map_err(|e| PtpError::Transport(format!("WPD GetDevices(count): {e}")))?;

        if count == 0 {
            return Ok(Vec::new());
        }

        let mut raw_ids = vec![PWSTR::null(); count as usize];
        manager
            .GetDevices(raw_ids.as_mut_ptr(), &mut count)
            .map_err(|e| PtpError::Transport(format!("WPD GetDevices(list): {e}")))?;

        let mut discovered = Vec::new();
        for pwstr in raw_ids.into_iter().take(count as usize) {
            if pwstr.is_null() {
                continue;
            }
            let device_id = pwstr.to_string().unwrap_or_default();
            CoTaskMemFree(Some(pwstr.0 as *const _));

            if let Some((vid, pid)) = parse_vid_pid_from_pnp_id(&device_id) {
                if vid == FUJIFILM_VID {
                    discovered.push(DiscoveredCamera {
                        device_id,
                        vendor_id: vid,
                        product_id: pid,
                        model_hint: lookup_fujifilm_model(pid).to_string(),
                        transport_kind: "windows_wpd".into(),
                    });
                }
            }
        }

        Ok(discovered)
    }
}

struct SendableDevice(IPortableDevice);
// SAFETY: We instantiate PortableDeviceFTM (Free-Threaded Marshaler) and serialize access with Mutex.
unsafe impl Send for SendableDevice {}
unsafe impl Sync for SendableDevice {}

/// Zero-Zadig Windows Portable Devices (WPD) raw PTP/MTP passthrough transport.
pub struct WindowsWpdTransport {
    device: Mutex<SendableDevice>,
    device_id: String,
}

impl WindowsWpdTransport {
    pub fn open(device_id: &str) -> Result<Self, PtpError> {
        ensure_com_initialized();
        unsafe {
            let device: IPortableDevice =
                CoCreateInstance(&PortableDeviceFTM, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| PtpError::Transport(format!("CoCreateInstance PortableDeviceFTM: {e}")))?;

            let client_info: IPortableDeviceValues =
                CoCreateInstance(&PortableDeviceValues, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| PtpError::Transport(format!("CoCreateInstance Values: {e}")))?;

            let app_name: Vec<u16> = "FujiCam Studio\0".encode_utf16().collect();
            let _ = client_info.SetStringValue(&WPD_CLIENT_NAME, PCWSTR(app_name.as_ptr()));
            let _ = client_info.SetUnsignedIntegerValue(&WPD_CLIENT_MAJOR_VERSION, 0);
            let _ = client_info.SetUnsignedIntegerValue(&WPD_CLIENT_MINOR_VERSION, 1);
            let _ = client_info.SetUnsignedIntegerValue(&WPD_CLIENT_REVISION, 0);

            let wide_id: Vec<u16> = device_id.encode_utf16().chain(std::iter::once(0)).collect();
            device
                .Open(PCWSTR(wide_id.as_ptr()), &client_info)
                .map_err(|e| {
                    let code = e.code().0 as u32;
                    if code == 0x8007_00AA || code == 0x802A_0006 {
                        PtpError::DeviceBusy(e.to_string())
                    } else {
                        PtpError::Transport(format!("IPortableDevice::Open fallita: {e}"))
                    }
                })?;

            Ok(Self {
                device: Mutex::new(SendableDevice(device)),
                device_id: device_id.to_string(),
            })
        }
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    unsafe fn new_cmd_values(cmd_pid: u32) -> Result<IPortableDeviceValues, PtpError> {
        let vals: IPortableDeviceValues =
            CoCreateInstance(&PortableDeviceValues, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| PtpError::Transport(format!("PortableDeviceValues: {e}")))?;
        vals.SetGuidValue(
            &WPD_PROPERTY_COMMON_COMMAND_CATEGORY,
            &WPD_CATEGORY_MTP_EXT_VENDOR_OPERATIONS,
        )
        .map_err(|e| PtpError::Transport(format!("SetGuidValue: {e}")))?;
        vals.SetUnsignedIntegerValue(&WPD_PROPERTY_COMMON_COMMAND_ID, cmd_pid)
            .map_err(|e| PtpError::Transport(format!("SetCommandId: {e}")))?;
        Ok(vals)
    }

    unsafe fn attach_opcode_and_params(
        vals: &IPortableDeviceValues,
        opcode: u16,
        params: &[u32],
    ) -> Result<(), PtpError> {
        vals.SetUnsignedIntegerValue(&WPD_PROP_MTP_EXT_OPERATION_CODE, opcode as u32)
            .map_err(|e| PtpError::Transport(format!("SetOperationCode: {e}")))?;

        let param_col: IPortableDevicePropVariantCollection = CoCreateInstance(
            &PortableDevicePropVariantCollection,
            None,
            CLSCTX_INPROC_SERVER,
        )
        .map_err(|e| PtpError::Transport(format!("PropVariantCollection: {e}")))?;

        for &p in params {
            let pv = PROPVARIANT::from(p);
            param_col
                .Add(&pv)
                .map_err(|e| PtpError::Transport(format!("PropVariantCollection::Add: {e}")))?;
        }

        vals.SetIPortableDevicePropVariantCollectionValue(
            &WPD_PROP_MTP_EXT_OPERATION_PARAMS,
            &param_col,
        )
        .map_err(|e| PtpError::Transport(format!("SetOperationParams: {e}")))?;
        Ok(())
    }

    unsafe fn check_common_hresult(res: &IPortableDeviceValues, context: &str) -> Result<(), PtpError> {
        if let Ok(hr) = res.GetErrorValue(&WPD_PROPERTY_COMMON_HRESULT) {
            if hr.is_err() {
                let code = hr.0 as u32;
                if code == 0x8007_00AA || code == 0x802A_0006 {
                    return Err(PtpError::DeviceBusy(format!("WPD HRESULT 0x{code:08X} ({context})")));
                }
                return Err(PtpError::Transport(format!(
                    "Comando MTP_EXT [{context}] fallito con HRESULT 0x{code:08X}"
                )));
            }
        }
        Ok(())
    }

    unsafe fn extract_ptp_response(res: &IPortableDeviceValues) -> PtpResponse {
        let code = res
            .GetUnsignedIntegerValue(&WPD_PROP_MTP_EXT_RESPONSE_CODE)
            .unwrap_or(0x2002) as u16;
        let mut params = Vec::new();
        if let Ok(col) =
            res.GetIPortableDevicePropVariantCollectionValue(&WPD_PROP_MTP_EXT_RESPONSE_PARAMS)
        {
            let mut cnt: u32 = 0;
            if col.GetCount(std::ptr::addr_of_mut!(cnt)).is_ok() {
                for i in 0..cnt {
                    let mut pv = PROPVARIANT::default();
                    if col.GetAt(i, std::ptr::addr_of_mut!(pv)).is_ok() {
                        if let Ok(v) = u32::try_from(&pv) {
                            params.push(v);
                        }
                    }
                }
            }
        }
        PtpResponse { code, params }
    }
}

impl PtpTransport for WindowsWpdTransport {
    fn transport_name(&self) -> &'static str {
        "Windows WPD Native (Zero-Zadig)"
    }

    fn send_command(
        &self,
        opcode: u16,
        params: &[u32],
        _transaction_id: u32,
    ) -> Result<PtpResponse, PtpError> {
        ensure_com_initialized();
        let guard = self.device.lock();
        unsafe {
            let cmd = Self::new_cmd_values(PID_CMD_EXEC_WITHOUT_DATA)?;
            Self::attach_opcode_and_params(&cmd, opcode, params)?;
            let res = guard
                .0
                .SendCommand(0, &cmd)
                .map_err(|e| PtpError::Disconnected(format!("SendCommand(0x{opcode:04X}): {e}")))?;
            Self::check_common_hresult(&res, &format!("NoData opcode=0x{opcode:04X}"))?;
            Ok(Self::extract_ptp_response(&res))
        }
    }

    fn send_command_with_read(
        &self,
        opcode: u16,
        params: &[u32],
        _transaction_id: u32,
        buf: &mut Vec<u8>,
    ) -> Result<PtpResponse, PtpError> {
        ensure_com_initialized();
        buf.clear();
        let guard = self.device.lock();
        unsafe {
            let init_cmd = Self::new_cmd_values(PID_CMD_EXEC_WITH_DATA_TO_READ)?;
            Self::attach_opcode_and_params(&init_cmd, opcode, params)?;
            let init_res = guard
                .0
                .SendCommand(0, &init_cmd)
                .map_err(|e| PtpError::Disconnected(format!("SendCommandReadInit(0x{opcode:04X}): {e}")))?;
            Self::check_common_hresult(&init_res, &format!("ReadInit opcode=0x{opcode:04X}"))?;

            let ctx_pwstr = init_res
                .GetStringValue(&WPD_PROP_MTP_EXT_TRANSFER_CONTEXT)
                .map_err(|e| PtpError::Transport(format!("GetStringValue(Context): {e}")))?;

            let total_bytes = init_res
                .GetUnsignedLargeIntegerValue(&WPD_PROP_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE)
                .unwrap_or(0) as usize;
            let optimal_chunk = init_res
                .GetUnsignedIntegerValue(&WPD_PROP_MTP_EXT_OPTIMAL_TRANSFER_BUFFER_SIZE)
                .unwrap_or(262_144)
                .clamp(4096, 4 * 1024 * 1024) as usize;

            if total_bytes > 0 {
                buf.reserve(total_bytes.min(32 * 1024 * 1024));
            }

            let mut remaining = total_bytes;
            while remaining > 0 {
                let to_read = remaining.min(optimal_chunk) as u32;
                let read_cmd = Self::new_cmd_values(PID_CMD_READ_DATA)?;
                let _ = read_cmd.SetStringValue(
                    &WPD_PROP_MTP_EXT_TRANSFER_CONTEXT,
                    PCWSTR(ctx_pwstr.0),
                );
                let _ = read_cmd
                    .SetUnsignedIntegerValue(&WPD_PROP_MTP_EXT_TRANSFER_NUM_BYTES_TO_READ, to_read);
                let dummy = vec![0u8; to_read as usize];
                let _ = read_cmd.SetBufferValue(&WPD_PROP_MTP_EXT_TRANSFER_DATA, &dummy);

                let read_res = guard.0.SendCommand(0, &read_cmd).map_err(|e| {
                    CoTaskMemFree(Some(ctx_pwstr.0 as *const _));
                    PtpError::Disconnected(format!("WPD ReadData: {e}"))
                })?;
                if let Err(err) = Self::check_common_hresult(&read_res, &format!("ReadData opcode=0x{opcode:04X}")) {
                    CoTaskMemFree(Some(ctx_pwstr.0 as *const _));
                    return Err(err);
                }

                let mut data_ptr: *mut u8 = std::ptr::null_mut();
                let mut data_len: u32 = 0;
                read_res
                    .GetBufferValue(&WPD_PROP_MTP_EXT_TRANSFER_DATA, &mut data_ptr, &mut data_len)
                    .map_err(|e| {
                        CoTaskMemFree(Some(ctx_pwstr.0 as *const _));
                        PtpError::Transport(format!("GetBufferValue: {e}"))
                    })?;

                let actual_read = read_res
                    .GetUnsignedIntegerValue(&WPD_PROP_MTP_EXT_TRANSFER_NUM_BYTES_READ)
                    .unwrap_or(data_len)
                    .min(data_len) as usize;

                if !data_ptr.is_null() && actual_read > 0 {
                    let slice = std::slice::from_raw_parts(data_ptr, actual_read);
                    buf.extend_from_slice(slice);
                }
                if !data_ptr.is_null() {
                    CoTaskMemFree(Some(data_ptr as *const _));
                }

                if actual_read == 0 {
                    break;
                }
                remaining = remaining.saturating_sub(actual_read);
            }

            let end_cmd = Self::new_cmd_values(PID_CMD_END_DATA_TRANSFER)?;
            let _ = end_cmd.SetStringValue(
                &WPD_PROP_MTP_EXT_TRANSFER_CONTEXT,
                PCWSTR(ctx_pwstr.0),
            );
            let end_res = guard.0.SendCommand(0, &end_cmd);
            CoTaskMemFree(Some(ctx_pwstr.0 as *const _));

            let end_res =
                end_res.map_err(|e| PtpError::Disconnected(format!("WPD EndDataTransfer: {e}")))?;
            Self::check_common_hresult(&end_res, &format!("ReadEnd opcode=0x{opcode:04X}"))?;
            Ok(Self::extract_ptp_response(&end_res))
        }
    }

    fn send_command_with_write(
        &self,
        opcode: u16,
        params: &[u32],
        _transaction_id: u32,
        payload: &[u8],
    ) -> Result<PtpResponse, PtpError> {
        ensure_com_initialized();
        let guard = self.device.lock();
        unsafe {
            let init_cmd = Self::new_cmd_values(PID_CMD_EXEC_WITH_DATA_TO_WRITE)?;
            Self::attach_opcode_and_params(&init_cmd, opcode, params)?;
            let _ = init_cmd.SetUnsignedLargeIntegerValue(
                &WPD_PROP_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE,
                payload.len() as u64,
            );

            let init_res = guard
                .0
                .SendCommand(0, &init_cmd)
                .map_err(|e| PtpError::Disconnected(format!("WPD WriteInit: {e}")))?;
            Self::check_common_hresult(&init_res, &format!("WriteInit opcode=0x{opcode:04X}"))?;

            let ctx_pwstr = init_res
                .GetStringValue(&WPD_PROP_MTP_EXT_TRANSFER_CONTEXT)
                .map_err(|e| PtpError::Transport(format!("GetStringValue(Context): {e}")))?;

            let write_cmd = Self::new_cmd_values(PID_CMD_WRITE_DATA)?;
            let _ = write_cmd.SetStringValue(
                &WPD_PROP_MTP_EXT_TRANSFER_CONTEXT,
                PCWSTR(ctx_pwstr.0),
            );
            let _ = write_cmd.SetUnsignedIntegerValue(
                &WPD_PROP_MTP_EXT_TRANSFER_NUM_BYTES_TO_WRITE,
                payload.len() as u32,
            );
            let _ = write_cmd.SetBufferValue(&WPD_PROP_MTP_EXT_TRANSFER_DATA, payload);

            let write_res = guard.0.SendCommand(0, &write_cmd);
            if let Ok(ref wr) = write_res {
                if let Err(err) = Self::check_common_hresult(wr, &format!("WriteData opcode=0x{opcode:04X}")) {
                    CoTaskMemFree(Some(ctx_pwstr.0 as *const _));
                    return Err(err);
                }
            } else if let Err(e) = write_res {
                CoTaskMemFree(Some(ctx_pwstr.0 as *const _));
                return Err(PtpError::Disconnected(format!("WPD WriteData: {e}")));
            }

            let end_cmd = Self::new_cmd_values(PID_CMD_END_DATA_TRANSFER)?;
            let _ = end_cmd.SetStringValue(
                &WPD_PROP_MTP_EXT_TRANSFER_CONTEXT,
                PCWSTR(ctx_pwstr.0),
            );
            let end_res = guard.0.SendCommand(0, &end_cmd);
            CoTaskMemFree(Some(ctx_pwstr.0 as *const _));

            let end_res =
                end_res.map_err(|e| PtpError::Disconnected(format!("WPD EndWrite: {e}")))?;
            Self::check_common_hresult(&end_res, &format!("WriteEnd opcode=0x{opcode:04X}"))?;
            Ok(Self::extract_ptp_response(&end_res))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_wpd_pnp_id_for_xt30() {
        let sample = r"\\?\usb#vid_04cb&pid_02e3#5932303930331908149283#{6ac27878-a6fa-4155-ba85-f98f491d4f33}";
        assert_eq!(parse_vid_pid_from_pnp_id(sample), Some((0x04CB, 0x02E3)));
    }
}
