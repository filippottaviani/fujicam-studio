use crate::transport::{PtpError, PtpResponse, PtpTransport};
use byteorder::{LittleEndian, ReadBytesExt, WriteBytesExt};
use parking_lot::Mutex;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

/// Default Fujifilm Wi-Fi Access Point IP & Custom PTP/IP Ports
pub const FUJI_WIFI_DEFAULT_IP: &str = "192.168.0.1";
pub const FUJI_WIFI_COMMAND_PORT: u16 = 55740;
pub const FUJI_WIFI_EVENT_STREAM_PORT: u16 = 55742;

// PTP/IP Packet Types
const PTPIP_INIT_COMMAND_REQ: u32 = 0x0001;
const PTPIP_INIT_COMMAND_ACK: u32 = 0x0002;
const PTPIP_CMD_REQUEST: u32 = 0x0006;
const PTPIP_CMD_RESPONSE: u32 = 0x0007;
const PTPIP_START_DATA: u32 = 0x0009;
const PTPIP_DATA: u32 = 0x000A;
const PTPIP_END_DATA: u32 = 0x000C;

/// Wireless Fujifilm PTP/IP Transport used in Hybrid Mode to unlock camera settings
/// (ISO, Shutter, WB, Film Simulation, AF) that X-T30 firmware restricts over USB `X WEBCAM`.
pub struct FujiWifiPtpipTransport {
    cmd_stream: Mutex<TcpStream>,
    host_label: String,
}

impl FujiWifiPtpipTransport {
    pub fn connect_default(client_name: &str) -> Result<Self, PtpError> {
        Self::connect_ip(FUJI_WIFI_DEFAULT_IP, client_name)
    }

    pub fn connect_ip(ip: &str, client_name: &str) -> Result<Self, PtpError> {
        let addr: SocketAddr = format!("{ip}:{FUJI_WIFI_COMMAND_PORT}")
            .parse()
            .map_err(|e| PtpError::Transport(format!("Indirizzo Wi-Fi non valido ({ip}): {e}")))?;
        Self::connect(addr, client_name)
    }

    pub fn connect(addr: SocketAddr, client_name: &str) -> Result<Self, PtpError> {
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(1800))
            .map_err(|e| PtpError::Transport(format!("Connessione Wi-Fi Fujifilm ({addr}) fallita: {e}")))?;
        let _ = stream.set_read_timeout(Some(Duration::from_millis(2500)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(2500)));
        let _ = stream.set_nodelay(true);

        // Build Fujifilm InitCommandRequest packet:
        // [len:u32][type=1:u32][16-byte client GUID][UTF-16LE null-terminated client name][protocol_ver:u32]
        let guid: [u8; 16] = [
            0x46, 0x55, 0x4A, 0x49, 0x43, 0x41, 0x4D, 0x53,
            0x54, 0x55, 0x44, 0x49, 0x4F, 0x00, 0x01, 0x30,
        ];
        let mut payload = Vec::with_capacity(64);
        payload.extend_from_slice(&guid);
        for u in client_name.encode_utf16() {
            let _ = payload.write_u16::<LittleEndian>(u);
        }
        let _ = payload.write_u16::<LittleEndian>(0);
        let _ = payload.write_u32::<LittleEndian>(0x0001_0000);

        Self::write_packet(&mut stream, PTPIP_INIT_COMMAND_REQ, &payload)?;
        let (pkt_type, _ack) = Self::read_packet(&mut stream)?;
        if pkt_type != PTPIP_INIT_COMMAND_ACK {
            return Err(PtpError::Transport(format!(
                "Handshake Wi-Fi Fujifilm rifiutato (packet_type=0x{pkt_type:04X})"
            )));
        }

        Ok(Self {
            cmd_stream: Mutex::new(stream),
            host_label: addr.to_string(),
        })
    }

    pub fn endpoint(&self) -> &str {
        &self.host_label
    }

    fn write_packet(stream: &mut TcpStream, pkt_type: u32, payload: &[u8]) -> Result<(), PtpError> {
        let total_len = (8 + payload.len()) as u32;
        let mut header = Vec::with_capacity(8 + payload.len());
        let _ = header.write_u32::<LittleEndian>(total_len);
        let _ = header.write_u32::<LittleEndian>(pkt_type);
        header.extend_from_slice(payload);
        stream
            .write_all(&header)
            .map_err(|e| PtpError::Disconnected(format!("Errore scrittura Wi-Fi PTP/IP: {e}")))
    }

    fn read_packet(stream: &mut TcpStream) -> Result<(u32, Vec<u8>), PtpError> {
        let mut hdr = [0u8; 8];
        stream
            .read_exact(&mut hdr)
            .map_err(|e| PtpError::Disconnected(format!("Errore lettura header Wi-Fi PTP/IP: {e}")))?;
        let mut cur = std::io::Cursor::new(&hdr[..]);
        let total_len = cur.read_u32::<LittleEndian>().unwrap_or(0) as usize;
        let pkt_type = cur.read_u32::<LittleEndian>().unwrap_or(0);
        if !(8..=16 * 1024 * 1024).contains(&total_len) {
            return Err(PtpError::Transport(format!(
                "Lunghezza pacchetto PTP/IP non valida: {total_len}"
            )));
        }
        let mut body = vec![0u8; total_len - 8];
        stream
            .read_exact(&mut body)
            .map_err(|e| PtpError::Disconnected(format!("Errore lettura body Wi-Fi PTP/IP: {e}")))?;
        Ok((pkt_type, body))
    }

    fn build_cmd_request(data_phase: u32, opcode: u16, tx_id: u32, params: &[u32]) -> Vec<u8> {
        let mut req = Vec::with_capacity(10 + params.len() * 4);
        let _ = req.write_u32::<LittleEndian>(data_phase);
        let _ = req.write_u16::<LittleEndian>(opcode);
        let _ = req.write_u32::<LittleEndian>(tx_id);
        for &p in params {
            let _ = req.write_u32::<LittleEndian>(p);
        }
        req
    }

    fn parse_cmd_response(body: &[u8]) -> Result<PtpResponse, PtpError> {
        let mut cur = std::io::Cursor::new(body);
        let code = cur
            .read_u16::<LittleEndian>()
            .map_err(|e| PtpError::Transport(format!("Risposta PTP/IP malformata: {e}")))?;
        let _tx_id = cur.read_u32::<LittleEndian>().unwrap_or(0);
        let mut params = Vec::new();
        while let Ok(p) = cur.read_u32::<LittleEndian>() {
            params.push(p);
        }
        Ok(PtpResponse { code, params })
    }
}

/// Fujifilm Wi-Fi Live View MJPEG stream client on TCP port `55742`.
/// Scans the rolling TCP stream dynamically for JPEG SOI (`FF D8 FF`) .. EOI (`FF D9`)
/// markers so it stays resilient across firmware header offsets.
pub struct FujiWifiLiveViewStream {
    stream: TcpStream,
    ring: Vec<u8>,
    scratch: Vec<u8>,
}

impl FujiWifiLiveViewStream {
    pub fn connect_ip(ip: &str) -> Result<Self, PtpError> {
        let addr: SocketAddr = format!("{ip}:{FUJI_WIFI_EVENT_STREAM_PORT}")
            .parse()
            .map_err(|e| PtpError::Transport(format!("Indirizzo stream Wi-Fi non valido ({ip}): {e}")))?;
        let stream = TcpStream::connect_timeout(&addr, Duration::from_millis(2000))
            .map_err(|e| PtpError::Transport(format!("Connessione Live View Wi-Fi ({addr}) fallita: {e}")))?;
        let _ = stream.set_read_timeout(Some(Duration::from_millis(1500)));
        let _ = stream.set_nodelay(true);
        Ok(Self {
            stream,
            ring: Vec::with_capacity(256 * 1024),
            scratch: vec![0u8; 32 * 1024],
        })
    }

    /// Reads the next complete JPEG frame into `out_jpeg` (up to ~2.5s timeout).
    pub fn read_jpeg_frame(&mut self, out_jpeg: &mut Vec<u8>) -> Result<(), PtpError> {
        out_jpeg.clear();
        let deadline = std::time::Instant::now() + Duration::from_millis(2500);

        while std::time::Instant::now() < deadline {
            if let Some(soi) = self.ring.windows(3).position(|w| w[0] == 0xFF && w[1] == 0xD8 && w[2] == 0xFF) {
                if soi > 0 {
                    self.ring.drain(0..soi);
                }
                if let Some(eoi_rel) = self.ring[2..].windows(2).position(|w| w[0] == 0xFF && w[1] == 0xD9) {
                    let end = 2 + eoi_rel + 2;
                    out_jpeg.extend_from_slice(&self.ring[..end]);
                    self.ring.drain(0..end);
                    return Ok(());
                }
            } else if self.ring.len() > 2 * 1024 * 1024 {
                // Prevent unbounded growth if stream sends non-JPEG keepalives
                let keep = self.ring.len().saturating_sub(1024);
                self.ring.drain(0..keep);
            }

            match self.stream.read(&mut self.scratch) {
                Ok(0) => {
                    return Err(PtpError::Disconnected(
                        "Stream Live View Wi-Fi chiuso dalla fotocamera".into(),
                    ));
                }
                Ok(n) => self.ring.extend_from_slice(&self.scratch[..n]),
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.kind() == std::io::ErrorKind::TimedOut =>
                {
                    continue;
                }
                Err(e) => {
                    return Err(PtpError::Disconnected(format!(
                        "Errore lettura Live View Wi-Fi: {e}"
                    )));
                }
            }
        }

        Err(PtpError::Transport(
            "Timeout attesa frame JPEG sullo stream Wi-Fi (porta 55742)".into(),
        ))
    }
}

impl PtpTransport for FujiWifiPtpipTransport {
    fn transport_name(&self) -> &'static str {
        "Fujifilm Wi-Fi PTP/IP"
    }

    fn send_command(
        &self,
        opcode: u16,
        params: &[u32],
        transaction_id: u32,
    ) -> Result<PtpResponse, PtpError> {
        let mut stream = self.cmd_stream.lock();
        let req = Self::build_cmd_request(1, opcode, transaction_id, params);
        Self::write_packet(&mut stream, PTPIP_CMD_REQUEST, &req)?;
        let (pkt_type, body) = Self::read_packet(&mut stream)?;
        if pkt_type != PTPIP_CMD_RESPONSE {
            return Err(PtpError::Transport(format!(
                "Atteso CMD_RESPONSE, ricevuto 0x{pkt_type:04X}"
            )));
        }
        Self::parse_cmd_response(&body)
    }

    fn send_command_with_read(
        &self,
        opcode: u16,
        params: &[u32],
        transaction_id: u32,
        buf: &mut Vec<u8>,
    ) -> Result<PtpResponse, PtpError> {
        buf.clear();
        let mut stream = self.cmd_stream.lock();
        let req = Self::build_cmd_request(1, opcode, transaction_id, params);
        Self::write_packet(&mut stream, PTPIP_CMD_REQUEST, &req)?;

        loop {
            let (pkt_type, body) = Self::read_packet(&mut stream)?;
            match pkt_type {
                PTPIP_START_DATA => {}
                PTPIP_DATA | PTPIP_END_DATA => {
                    if body.len() > 4 {
                        buf.extend_from_slice(&body[4..]);
                    }
                }
                PTPIP_CMD_RESPONSE => return Self::parse_cmd_response(&body),
                other => {
                    return Err(PtpError::Transport(format!(
                        "Pacchetto PTP/IP inatteso durante lettura: 0x{other:04X}"
                    )));
                }
            }
        }
    }

    fn send_command_with_write(
        &self,
        opcode: u16,
        params: &[u32],
        transaction_id: u32,
        payload: &[u8],
    ) -> Result<PtpResponse, PtpError> {
        let mut stream = self.cmd_stream.lock();
        let req = Self::build_cmd_request(2, opcode, transaction_id, params);
        Self::write_packet(&mut stream, PTPIP_CMD_REQUEST, &req)?;

        let mut start = Vec::with_capacity(12);
        let _ = start.write_u32::<LittleEndian>(transaction_id);
        let _ = start.write_u64::<LittleEndian>(payload.len() as u64);
        Self::write_packet(&mut stream, PTPIP_START_DATA, &start)?;

        let mut end_pkt = Vec::with_capacity(4 + payload.len());
        let _ = end_pkt.write_u32::<LittleEndian>(transaction_id);
        end_pkt.extend_from_slice(payload);
        Self::write_packet(&mut stream, PTPIP_END_DATA, &end_pkt)?;

        let (pkt_type, body) = Self::read_packet(&mut stream)?;
        if pkt_type != PTPIP_CMD_RESPONSE {
            return Err(PtpError::Transport(format!(
                "Atteso CMD_RESPONSE dopo scrittura, ricevuto 0x{pkt_type:04X}"
            )));
        }
        Self::parse_cmd_response(&body)
    }
}
