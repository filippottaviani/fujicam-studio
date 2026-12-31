#![cfg(any(unix, feature = "libusb"))]

#[cfg(any(target_os = "linux", feature = "libusb"))]
use crate::protocol::{lookup_fujifilm_model, FUJIFILM_VID};
use crate::transport::PtpError;
use crate::DiscoveredCamera;

/// Parses a 4-hex-digit USB ID file (e.g. from Linux sysfs `idVendor` / `idProduct`).
#[cfg(any(target_os = "linux", test))]
fn parse_hex_id(raw: &str) -> Option<u16> {
    let trimmed = raw.trim().trim_start_matches("0x");
    u16::from_str_radix(trimmed, 16).ok()
}

/// Zero-dependency Linux sysfs USB enumeration for Fujifilm cameras (`VID 0x04CB`).
#[cfg(target_os = "linux")]
pub fn enumerate_fujifilm_unix_devices() -> Result<Vec<DiscoveredCamera>, PtpError> {
    use std::fs;
    use std::path::Path;

    let usb_root = Path::new("/sys/bus/usb/devices");
    let Ok(entries) = fs::read_dir(usb_root) else {
        return Ok(Vec::new());
    };

    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(vid_raw) = fs::read_to_string(path.join("idVendor")) else {
            continue;
        };
        let Ok(pid_raw) = fs::read_to_string(path.join("idProduct")) else {
            continue;
        };
        let (Some(vid), Some(pid)) = (parse_hex_id(&vid_raw), parse_hex_id(&pid_raw)) else {
            continue;
        };
        if vid != FUJIFILM_VID {
            continue;
        }

        let bus = fs::read_to_string(path.join("busnum"))
            .ok()
            .and_then(|s| s.trim().parse::<u16>().ok())
            .unwrap_or(0);
        let dev = fs::read_to_string(path.join("devnum"))
            .ok()
            .and_then(|s| s.trim().parse::<u16>().ok())
            .unwrap_or(0);
        let name = entry.file_name().to_string_lossy().to_string();

        found.push(DiscoveredCamera {
            device_id: format!("usb:{bus:03}:{dev:03}:{name}"),
            vendor_id: vid,
            product_id: pid,
            model_hint: lookup_fujifilm_model(pid).to_string(),
            transport_kind: "linux_usb_sysfs".into(),
        });
    }

    Ok(found)
}

/// Zero-dependency fallback for non-Linux targets when `libusb` feature is disabled.
#[cfg(not(target_os = "linux"))]
pub fn enumerate_fujifilm_unix_devices() -> Result<Vec<DiscoveredCamera>, PtpError> {
    #[cfg(feature = "libusb")]
    {
        libusb_impl::enumerate_libusb_devices()
    }
    #[cfg(not(feature = "libusb"))]
    {
        Ok(Vec::new())
    }
}

/// Opens a direct USB Bulk PTP transport (`libusb` / `WinUSB` when built with `--features libusb`).
pub fn open_unix_usb_transport(
    device_id: &str,
) -> Result<std::sync::Arc<dyn crate::transport::PtpTransport>, PtpError> {
    #[cfg(feature = "libusb")]
    {
        let transport = libusb_impl::LibusbPtpTransport::open(device_id)?;
        Ok(std::sync::Arc::new(transport))
    }
    #[cfg(not(feature = "libusb"))]
    {
        let _ = device_id;
        Err(PtpError::Transport(
            "Per lo streaming USB bulk diretto compila con `--features fujicam-ptp/libusb` (Linux/macOS) o `--features fujicam-ptp/libusb-vendored` (Windows + WinUSB/Zadig), oppure usa Wi-Fi PTP/IP."
                .into(),
        ))
    }
}

#[cfg(feature = "libusb")]
mod libusb_impl {
    use super::*;
    use crate::transport::{PtpResponse, PtpTransport};
    use byteorder::{LittleEndian, ReadBytesExt, WriteBytesExt};
    use parking_lot::Mutex;
    use std::io::Cursor;
    use std::time::Duration;

    const PTP_CONTAINER_COMMAND: u16 = 1;
    const PTP_CONTAINER_DATA: u16 = 2;
    const PTP_CONTAINER_RESPONSE: u16 = 3;
    const TIMEOUT: Duration = Duration::from_millis(2500);

    pub fn enumerate_libusb_devices() -> Result<Vec<DiscoveredCamera>, PtpError> {
        let devices = rusb::devices()
            .map_err(|e| PtpError::Transport(format!("libusb devices(): {e}")))?;
        let mut found = Vec::new();
        for dev in devices.iter() {
            let Ok(desc) = dev.device_descriptor() else {
                continue;
            };
            if desc.vendor_id() == FUJIFILM_VID {
                found.push(DiscoveredCamera {
                    device_id: format!("usb:{:03}:{:03}", dev.bus_number(), dev.address()),
                    vendor_id: desc.vendor_id(),
                    product_id: desc.product_id(),
                    model_hint: lookup_fujifilm_model(desc.product_id()).to_string(),
                    transport_kind: "libusb_ptp".into(),
                });
            }
        }
        Ok(found)
    }

    pub struct LibusbPtpTransport {
        handle: Mutex<rusb::DeviceHandle<rusb::GlobalContext>>,
        ep_in: u8,
        ep_out: u8,
        _iface: u8,
    }

    impl LibusbPtpTransport {
        pub fn open(device_id: &str) -> Result<Self, PtpError> {
            let parts: Vec<&str> = device_id.split(':').collect();
            let target_bus = parts.get(1).and_then(|s| s.parse::<u8>().ok());
            let target_addr = parts.get(2).and_then(|s| s.parse::<u8>().ok());

            let devices = rusb::devices()
                .map_err(|e| PtpError::Transport(format!("libusb devices(): {e}")))?;

            for dev in devices.iter() {
                let Ok(desc) = dev.device_descriptor() else {
                    continue;
                };
                if desc.vendor_id() != FUJIFILM_VID {
                    continue;
                }
                if let (Some(b), Some(a)) = (target_bus, target_addr) {
                    if dev.bus_number() != b || dev.address() != a {
                        continue;
                    }
                }
                let config = dev
                    .active_config_descriptor()
                    .map_err(|e| PtpError::Transport(format!("active_config_descriptor: {e}")))?;

                for iface in config.interfaces() {
                    for iface_desc in iface.descriptors() {
                        // USB Still Image / PTP interface class = 0x06
                        if iface_desc.class_code() != 0x06 {
                            continue;
                        }
                        let mut ep_in = None;
                        let mut ep_out = None;
                        for ep in iface_desc.endpoint_descriptors() {
                            if ep.transfer_type() == rusb::TransferType::Bulk {
                                match ep.direction() {
                                    rusb::Direction::In => ep_in = Some(ep.address()),
                                    rusb::Direction::Out => ep_out = Some(ep.address()),
                                }
                            }
                        }
                        if let (Some(in_addr), Some(out_addr)) = (ep_in, ep_out) {
                            let handle = dev.open().map_err(|e| {
                                PtpError::Transport(format!(
                                    "Impossibile aprire il dispositivo USB (verifica udev rules su Linux): {e}"
                                ))
                            })?;
                            #[cfg(target_os = "linux")]
                            {
                                let _ = handle.detach_kernel_driver(iface_desc.interface_number());
                            }
                            handle
                                .claim_interface(iface_desc.interface_number())
                                .map_err(|e| PtpError::DeviceBusy(e.to_string()))?;

                            return Ok(Self {
                                handle: Mutex::new(handle),
                                ep_in: in_addr,
                                ep_out: out_addr,
                                _iface: iface_desc.interface_number(),
                            });
                        }
                    }
                }
            }
            Err(PtpError::DeviceNotFound)
        }

        fn build_container(container_type: u16, code: u16, tx_id: u32, payload: &[u8]) -> Vec<u8> {
            let total_len = (12 + payload.len()) as u32;
            let mut out = Vec::with_capacity(total_len as usize);
            let _ = out.write_u32::<LittleEndian>(total_len);
            let _ = out.write_u16::<LittleEndian>(container_type);
            let _ = out.write_u16::<LittleEndian>(code);
            let _ = out.write_u32::<LittleEndian>(tx_id);
            out.extend_from_slice(payload);
            out
        }

        fn read_container(
            handle: &rusb::DeviceHandle<rusb::GlobalContext>,
            ep_in: u8,
            out: &mut Vec<u8>,
        ) -> Result<(u16, u16, Vec<u8>), PtpError> {
            let mut header_buf = vec![0u8; 64 * 1024];
            let n = handle
                .read_bulk(ep_in, &mut header_buf, TIMEOUT)
                .map_err(|e| PtpError::Disconnected(format!("libusb read_bulk: {e}")))?;
            if n < 12 {
                return Err(PtpError::Transport("Container PTP troncato (<12 byte)".into()));
            }
            let mut cur = Cursor::new(&header_buf[..12]);
            let total_len = cur.read_u32::<LittleEndian>().unwrap_or(12) as usize;
            let ctype = cur.read_u16::<LittleEndian>().unwrap_or(0);
            let code = cur.read_u16::<LittleEndian>().unwrap_or(0);

            out.clear();
            if total_len > 12 && total_len < 512 * 1024 * 1024 {
                out.reserve(total_len.saturating_sub(12));
            }
            out.extend_from_slice(&header_buf[12..n]);
            let mut chunk = vec![0u8; 256 * 1024];
            let data_timeout = Duration::from_millis(5000);
            while out.len() + 12 < total_len {
                let m = handle
                    .read_bulk(ep_in, &mut chunk, data_timeout)
                    .map_err(|e| PtpError::Disconnected(format!("libusb read_bulk cont: {e}")))?;
                if m == 0 {
                    break;
                }
                out.extend_from_slice(&chunk[..m]);
            }
            let mut rest = Vec::new();
            std::mem::swap(&mut rest, out);
            Ok((ctype, code, rest))
        }

        fn parse_response_params(data: &[u8]) -> Vec<u32> {
            let mut cur = Cursor::new(data);
            let mut params = Vec::new();
            while let Ok(p) = cur.read_u32::<LittleEndian>() {
                params.push(p);
            }
            params
        }
    }

    impl PtpTransport for LibusbPtpTransport {
        fn transport_name(&self) -> &'static str {
            "libusb PTP Bulk (Linux/macOS)"
        }

        fn send_command(
            &self,
            opcode: u16,
            params: &[u32],
            tx_id: u32,
        ) -> Result<PtpResponse, PtpError> {
            let mut pbuf = Vec::with_capacity(params.len() * 4);
            for &p in params {
                let _ = pbuf.write_u32::<LittleEndian>(p);
            }
            let pkt = Self::build_container(PTP_CONTAINER_COMMAND, opcode, tx_id, &pbuf);
            let handle = self.handle.lock();
            handle
                .write_bulk(self.ep_out, &pkt, TIMEOUT)
                .map_err(|e| PtpError::Disconnected(format!("libusb write_bulk: {e}")))?;
            let mut tmp = Vec::new();
            let (_ctype, code, body) = Self::read_container(&handle, self.ep_in, &mut tmp)?;
            Ok(PtpResponse {
                code,
                params: Self::parse_response_params(&body),
            })
        }

        fn send_command_with_read(
            &self,
            opcode: u16,
            params: &[u32],
            tx_id: u32,
            buf: &mut Vec<u8>,
        ) -> Result<PtpResponse, PtpError> {
            let mut pbuf = Vec::with_capacity(params.len() * 4);
            for &p in params {
                let _ = pbuf.write_u32::<LittleEndian>(p);
            }
            let pkt = Self::build_container(PTP_CONTAINER_COMMAND, opcode, tx_id, &pbuf);
            let handle = self.handle.lock();
            handle
                .write_bulk(self.ep_out, &pkt, TIMEOUT)
                .map_err(|e| PtpError::Disconnected(format!("libusb write_bulk: {e}")))?;

            buf.clear();
            let mut tmp = Vec::new();
            loop {
                let (ctype, code, body) = Self::read_container(&handle, self.ep_in, &mut tmp)?;
                match ctype {
                    PTP_CONTAINER_DATA => {
                        buf.extend_from_slice(&body);
                    }
                    PTP_CONTAINER_RESPONSE => {
                        return Ok(PtpResponse {
                            code,
                            params: Self::parse_response_params(&body),
                        });
                    }
                    other => {
                        return Err(PtpError::Transport(format!(
                            "Container PTP inatteso: {other}"
                        )));
                    }
                }
            }
        }

        fn send_command_with_write(
            &self,
            opcode: u16,
            params: &[u32],
            tx_id: u32,
            payload: &[u8],
        ) -> Result<PtpResponse, PtpError> {
            let mut pbuf = Vec::with_capacity(params.len() * 4);
            for &p in params {
                let _ = pbuf.write_u32::<LittleEndian>(p);
            }
            let cmd = Self::build_container(PTP_CONTAINER_COMMAND, opcode, tx_id, &pbuf);
            let data = Self::build_container(PTP_CONTAINER_DATA, opcode, tx_id, payload);
            let handle = self.handle.lock();
            handle
                .write_bulk(self.ep_out, &cmd, TIMEOUT)
                .map_err(|e| PtpError::Disconnected(format!("libusb write cmd: {e}")))?;
            handle
                .write_bulk(self.ep_out, &data, TIMEOUT)
                .map_err(|e| PtpError::Disconnected(format!("libusb write data: {e}")))?;
            let mut tmp = Vec::new();
            let (_ctype, code, body) = Self::read_container(&handle, self.ep_in, &mut tmp)?;
            Ok(PtpResponse {
                code,
                params: Self::parse_response_params(&body),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_linux_sysfs_hex_ids() {
        assert_eq!(parse_hex_id("04cb\n"), Some(0x04CB));
        assert_eq!(parse_hex_id("0x02e3"), Some(0x02E3));
    }
}
