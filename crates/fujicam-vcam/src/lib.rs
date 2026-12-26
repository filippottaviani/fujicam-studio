use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicU32, AtomicU64};
#[cfg(windows)]
use std::sync::atomic::Ordering;
use thiserror::Error;

#[cfg(windows)]
pub mod mf_vcam_windows;
#[cfg(target_os = "macos")]
pub mod shm_macos;
#[cfg(target_os = "linux")]
pub mod v4l2_linux;

pub const SHM_MAGIC: u32 = 0x4655_4A49; // "FUJI"
pub const SHM_VERSION: u32 = 1;
pub const SHM_MAX_WIDTH: u32 = 1920;
pub const SHM_MAX_HEIGHT: u32 = 1080;
/// YUY2 uses 2 bytes per pixel (1920 * 1080 * 2 = 4,147,200 bytes per slot)
pub const SHM_SLOT_BYTES: usize = (SHM_MAX_WIDTH as usize) * (SHM_MAX_HEIGHT as usize) * 2;
pub const SHM_NUM_SLOTS: usize = 3;

pub const VCAM_STATE_STANDBY: u32 = 0;
pub const VCAM_STATE_STREAMING: u32 = 1;
pub const VCAM_STATE_RECONNECTING: u32 = 2;

pub const PIXFMT_YUY2: u32 = 1;

pub const SHM_MAPPING_NAME: &str = "Local\\FujiCamStudio_VideoShm_v1";
pub const SHM_EVENT_NAME: &str = "Local\\FujiCamStudio_FrameEvt_v1";
pub const VCAM_CLSID_REG_KEY: &str =
    "CLSID\\{8F4C7F92-4E3B-4A91-9D6B-2F1E8A30C5D1}\\InprocServer32";

#[repr(C)]
pub struct SharedVideoHeader {
    pub magic: u32,
    pub version: u32,
    pub state: AtomicU32,
    pub write_index: AtomicU32,
    pub frame_seq: AtomicU64,
    pub timestamp_100ns: AtomicU64,
    pub width: AtomicU32,
    pub height: AtomicU32,
    pub fps_num: AtomicU32,
    pub fps_den: AtomicU32,
    pub pixel_format: AtomicU32,
    pub reserved: [u32; 5],
}

pub const SHM_HEADER_BYTES: usize = std::mem::size_of::<SharedVideoHeader>();
pub const SHM_TOTAL_BYTES: usize = SHM_HEADER_BYTES + SHM_SLOT_BYTES * SHM_NUM_SLOTS;

#[derive(Debug, Error)]
pub enum VcamError {
    #[error("Impossibile inizializzare la Shared Memory Win32 per la Virtual Camera: {0}")]
    SharedMemory(String),

    #[error("Dimensione frame YUY2 ({got} byte) incoerente con {width}x{height}")]
    InvalidFrameSize { width: u32, height: u32, got: usize },

    #[error("Registrazione filtro DirectShow fallita: {0}")]
    Registration(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VirtualCamStatus {
    pub registered_in_os: bool,
    pub active_streaming: bool,
    pub device_name: String,
    pub frames_published: u64,
}

#[cfg(windows)]
mod win_impl {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, INVALID_HANDLE_VALUE};
    use windows::Win32::System::Memory::{
        CreateFileMappingW, MapViewOfFile, UnmapViewOfFile, FILE_MAP_ALL_ACCESS,
        MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
    };
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CLASSES_ROOT, KEY_READ,
    };
    use windows::Win32::System::Threading::{CreateEventW, SetEvent};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    pub struct WinSharedMemoryWriter {
        mapping_handle: HANDLE,
        event_handle: HANDLE,
        view: MEMORY_MAPPED_VIEW_ADDRESS,
        next_slot: usize,
    }

    // SAFETY: Win32 memory-mapped view + atomic header fields allow safe cross-thread/process access
    // when writes are serialized through `&mut self`.
    unsafe impl Send for WinSharedMemoryWriter {}
    unsafe impl Sync for WinSharedMemoryWriter {}

    impl WinSharedMemoryWriter {
        pub fn open_or_create() -> Result<Self, VcamError> {
            unsafe {
                let map_name: Vec<u16> = SHM_MAPPING_NAME
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                let evt_name: Vec<u16> = SHM_EVENT_NAME
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();

                let size_high = ((SHM_TOTAL_BYTES as u64) >> 32) as u32;
                let size_low = (SHM_TOTAL_BYTES as u64 & 0xFFFF_FFFF) as u32;

                let mapping_handle = CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    None,
                    PAGE_READWRITE,
                    size_high,
                    size_low,
                    PCWSTR(map_name.as_ptr()),
                )
                .map_err(|e| VcamError::SharedMemory(format!("CreateFileMappingW: {e}")))?;

                let view = MapViewOfFile(
                    mapping_handle,
                    FILE_MAP_ALL_ACCESS,
                    0,
                    0,
                    SHM_TOTAL_BYTES,
                );
                if view.Value.is_null() {
                    let _ = CloseHandle(mapping_handle);
                    return Err(VcamError::SharedMemory("MapViewOfFile returned NULL".into()));
                }

                let event_handle = CreateEventW(None, false, false, PCWSTR(evt_name.as_ptr()))
                    .map_err(|e| {
                        let _ = UnmapViewOfFile(view);
                        let _ = CloseHandle(mapping_handle);
                        VcamError::SharedMemory(format!("CreateEventW: {e}"))
                    })?;

                let hdr = &mut *(view.Value as *mut SharedVideoHeader);
                if hdr.magic != SHM_MAGIC || hdr.version != SHM_VERSION {
                    hdr.magic = SHM_MAGIC;
                    hdr.version = SHM_VERSION;
                    hdr.state.store(VCAM_STATE_STANDBY, Ordering::Release);
                    hdr.write_index.store(0, Ordering::Release);
                    hdr.frame_seq.store(0, Ordering::Release);
                    hdr.timestamp_100ns.store(0, Ordering::Release);
                    hdr.width.store(1920, Ordering::Release);
                    hdr.height.store(1080, Ordering::Release);
                    hdr.fps_num.store(30, Ordering::Release);
                    hdr.fps_den.store(1, Ordering::Release);
                    hdr.pixel_format.store(PIXFMT_YUY2, Ordering::Release);
                    hdr.reserved = [0; 5];
                }

                Ok(Self {
                    mapping_handle,
                    event_handle,
                    view,
                    next_slot: 1,
                })
            }
        }

        fn header(&self) -> &SharedVideoHeader {
            unsafe { &*(self.view.Value as *const SharedVideoHeader) }
        }

        pub fn publish_yuy2(
            &mut self,
            width: u32,
            height: u32,
            fps: u32,
            yuy2: &[u8],
        ) -> Result<u64, VcamError> {
            let expected = (width as usize) * (height as usize) * 2;
            if yuy2.len() != expected || expected > SHM_SLOT_BYTES {
                return Err(VcamError::InvalidFrameSize {
                    width,
                    height,
                    got: yuy2.len(),
                });
            }

            let slot = self.next_slot % SHM_NUM_SLOTS;
            self.next_slot = (slot + 1) % SHM_NUM_SLOTS;

            unsafe {
                let base = self.view.Value as *mut u8;
                let dst_ptr = base.add(SHM_HEADER_BYTES + slot * SHM_SLOT_BYTES);
                std::ptr::copy_nonoverlapping(yuy2.as_ptr(), dst_ptr, expected);

                let ts_100ns = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| (d.as_nanos() / 100) as u64)
                    .unwrap_or(0);

                let hdr = self.header();
                hdr.width.store(width, Ordering::Relaxed);
                hdr.height.store(height, Ordering::Relaxed);
                hdr.fps_num.store(fps.max(1), Ordering::Relaxed);
                hdr.fps_den.store(1, Ordering::Relaxed);
                hdr.pixel_format.store(PIXFMT_YUY2, Ordering::Relaxed);
                hdr.timestamp_100ns.store(ts_100ns, Ordering::Relaxed);
                hdr.write_index.store(slot as u32, Ordering::Release);
                let seq = hdr.frame_seq.fetch_add(1, Ordering::AcqRel) + 1;
                hdr.state.store(VCAM_STATE_STREAMING, Ordering::Release);
                let _ = SetEvent(self.event_handle);
                Ok(seq)
            }
        }

        pub fn set_state(&self, state: u32) {
            self.header().state.store(state, Ordering::Release);
            unsafe {
                let _ = SetEvent(self.event_handle);
            }
        }

        pub fn frames_published(&self) -> u64 {
            self.header().frame_seq.load(Ordering::Acquire)
        }

        /// Used by automated tests to verify zero-copy triple-buffer readback.
        #[cfg(test)]
        pub fn read_latest_slot_for_test(&self) -> (u32, u32, u64, Vec<u8>) {
            let hdr = self.header();
            let slot = (hdr.write_index.load(Ordering::Acquire) as usize) % SHM_NUM_SLOTS;
            let w = hdr.width.load(Ordering::Acquire);
            let h = hdr.height.load(Ordering::Acquire);
            let seq = hdr.frame_seq.load(Ordering::Acquire);
            let len = ((w as usize) * (h as usize) * 2).min(SHM_SLOT_BYTES);
            let bytes = unsafe {
                let base = self.view.Value as *const u8;
                std::slice::from_raw_parts(base.add(SHM_HEADER_BYTES + slot * SHM_SLOT_BYTES), len)
                    .to_vec()
            };
            (w, h, seq, bytes)
        }
    }

    impl Drop for WinSharedMemoryWriter {
        fn drop(&mut self) {
            self.header()
                .state
                .store(VCAM_STATE_STANDBY, Ordering::Release);
            unsafe {
                let _ = UnmapViewOfFile(self.view);
                let _ = CloseHandle(self.event_handle);
                let _ = CloseHandle(self.mapping_handle);
            }
        }
    }

    pub fn check_dshow_registered() -> bool {
        unsafe {
            let subkey: Vec<u16> = VCAM_CLSID_REG_KEY
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let mut hkey = HKEY::default();
            let status = RegOpenKeyExW(
                HKEY_CLASSES_ROOT,
                PCWSTR(subkey.as_ptr()),
                0,
                KEY_READ,
                &mut hkey,
            );
            if status.is_ok() {
                let _ = RegCloseKey(hkey);
                true
            } else {
                false
            }
        }
    }

    pub fn run_regsvr32_elevated(dll_path: &Path, unregister: bool) -> Result<(), VcamError> {
        let canonical = dll_path
            .canonicalize()
            .unwrap_or_else(|_| dll_path.to_path_buf());
        if !canonical.exists() {
            return Err(VcamError::Registration(format!(
                "File DLL non trovato: {}",
                canonical.display()
            )));
        }
        let args = if unregister {
            format!("/u \"{}\"", canonical.display())
        } else {
            format!("\"{}\"", canonical.display())
        };

        unsafe {
            let verb: Vec<u16> = "runas\0".encode_utf16().collect();
            let file: Vec<u16> = "regsvr32.exe\0".encode_utf16().collect();
            let params: Vec<u16> = args.encode_utf16().chain(std::iter::once(0)).collect();
            let res = ShellExecuteW(
                HWND::default(),
                PCWSTR(verb.as_ptr()),
                PCWSTR(file.as_ptr()),
                PCWSTR(params.as_ptr()),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
            if (res.0 as isize) <= 32 {
                return Err(VcamError::Registration(format!(
                    "ShellExecuteW(regsvr32) fallita o annullata dall'utente (codice {})",
                    res.0 as isize
                )));
            }
        }
        Ok(())
    }
}

pub struct VirtualCamWriter {
    #[cfg(windows)]
    inner: win_impl::WinSharedMemoryWriter,
    #[cfg(target_os = "linux")]
    inner: v4l2_linux::LinuxV4l2Writer,
    #[cfg(target_os = "macos")]
    inner: shm_macos::MacSharedMemoryWriter,
    active: bool,
}

impl VirtualCamWriter {
    pub fn new() -> Result<Self, VcamError> {
        Ok(Self {
            #[cfg(windows)]
            inner: win_impl::WinSharedMemoryWriter::open_or_create()?,
            #[cfg(target_os = "linux")]
            inner: v4l2_linux::LinuxV4l2Writer::open_or_idle(),
            #[cfg(target_os = "macos")]
            inner: shm_macos::MacSharedMemoryWriter::open_or_create()?,
            active: false,
        })
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.active = enabled;
        #[cfg(windows)]
        if !enabled {
            self.inner.set_state(VCAM_STATE_STANDBY);
        }
        #[cfg(target_os = "macos")]
        if !enabled {
            self.inner.set_state(VCAM_STATE_STANDBY);
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.active
    }

    pub fn set_reconnecting(&self) {
        #[cfg(windows)]
        if self.active {
            self.inner.set_state(VCAM_STATE_RECONNECTING);
        }
        #[cfg(target_os = "macos")]
        if self.active {
            self.inner.set_state(VCAM_STATE_RECONNECTING);
        }
    }

    pub fn publish_yuy2_frame(
        &mut self,
        width: u32,
        height: u32,
        fps: u32,
        yuy2: &[u8],
    ) -> Result<u64, VcamError> {
        if !self.active {
            return Ok(self.frames_published());
        }
        #[cfg(windows)]
        {
            self.inner.publish_yuy2(width, height, fps, yuy2)
        }
        #[cfg(target_os = "linux")]
        {
            let _ = fps;
            self.inner.publish_yuy2(width, height, yuy2)
        }
        #[cfg(target_os = "macos")]
        {
            self.inner.publish_yuy2(width, height, fps, yuy2)
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            let _ = (width, height, fps, yuy2);
            Ok(0)
        }
    }

    pub fn frames_published(&self) -> u64 {
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        {
            self.inner.frames_published()
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            0
        }
    }

    pub fn status(&self) -> VirtualCamStatus {
        VirtualCamStatus {
            registered_in_os: is_virtual_cam_registered(),
            active_streaming: self.active,
            device_name: "FujiCam Virtual Camera".into(),
            frames_published: self.frames_published(),
        }
    }
}

pub fn is_virtual_cam_registered() -> bool {
    #[cfg(windows)]
    {
        win_impl::check_dshow_registered()
    }
    #[cfg(target_os = "linux")]
    {
        v4l2_linux::check_v4l2loopback_available()
    }
    #[cfg(target_os = "macos")]
    {
        shm_macos::check_cmio_registered()
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        false
    }
}

pub fn register_virtual_cam_elevated(dll_path: &Path) -> Result<(), VcamError> {
    #[cfg(windows)]
    {
        win_impl::run_regsvr32_elevated(dll_path, false)
    }
    #[cfg(not(windows))]
    {
        let _ = dll_path;
        Ok(())
    }
}

pub fn unregister_virtual_cam_elevated(dll_path: &Path) -> Result<(), VcamError> {
    #[cfg(windows)]
    {
        win_impl::run_regsvr32_elevated(dll_path, true)
    }
    #[cfg(not(windows))]
    {
        let _ = dll_path;
        Ok(())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn win32_shared_memory_triple_buffer_roundtrip() {
        let mut writer = win_impl::WinSharedMemoryWriter::open_or_create().expect("create shm");
        let w = 64u32;
        let h = 36u32;
        let payload: Vec<u8> = (0..(w * h * 2) as usize)
            .map(|i| ((i * 7 + 13) & 0xFF) as u8)
            .collect();

        let seq = writer
            .publish_yuy2(w, h, 30, &payload)
            .expect("publish yuy2");
        assert!(seq >= 1);

        let (rw, rh, rseq, readback) = writer.read_latest_slot_for_test();
        assert_eq!((rw, rh, rseq), (w, h, seq));
        assert_eq!(readback, payload);
    }
}
