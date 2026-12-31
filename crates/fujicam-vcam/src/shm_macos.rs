#![cfg(target_os = "macos")]

use crate::{
    SharedVideoHeader, VcamError, PIXFMT_YUY2, SHM_HEADER_BYTES, SHM_MAGIC, SHM_NUM_SLOTS,
    SHM_SLOT_BYTES, SHM_TOTAL_BYTES, SHM_VERSION, VCAM_STATE_STANDBY, VCAM_STATE_STREAMING,
};
use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::os::unix::io::AsRawFd;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MACOS_SHM_PATH: &str = "/tmp/fujicam_studio_video.shm";
pub const MACOS_VCAM_APP_PATH: &str = "/Applications/FujiCamStudioVcam.app";
pub const MACOS_VCAM_EXTENSION_ID: &str = "org.fujicam.studio.vcam.camera";

const PROT_READ: i32 = 0x1;
const PROT_WRITE: i32 = 0x2;
const MAP_SHARED: i32 = 0x1;

extern "C" {
    fn mmap(
        addr: *mut std::ffi::c_void,
        len: usize,
        prot: i32,
        flags: i32,
        fd: i32,
        offset: i64,
    ) -> *mut std::ffi::c_void;
    fn munmap(addr: *mut std::ffi::c_void, len: usize) -> i32;
}

/// Checks if a CoreMediaIO FujiCam extension / DAL plugin is installed on macOS.
///
/// This is a best-effort filesystem check: the host app is installed by
/// `scripts/install-macos-vcam.sh` into `/Applications` and embeds the Camera
/// Extension. Actual activation/approval is managed by macOS
/// (`systemextensionsctl list` or the host app's `--status` flag).
pub fn check_cmio_registered() -> bool {
    let embedded_extension = Path::new(MACOS_VCAM_APP_PATH)
        .join("Contents/Library/SystemExtensions")
        .join(format!("{MACOS_VCAM_EXTENSION_ID}.systemextension"));
    if embedded_extension.exists()
        || Path::new("/Library/CoreMediaIO/Plug-Ins/DAL/FujiCamVirtualCam.plugin").exists()
    {
        return true;
    }
    Path::new("/Library/SystemExtensions").exists()
        && fs::read_dir("/Library/SystemExtensions")
            .map(|rd| {
                rd.flatten()
                    .any(|e| e.file_name().to_string_lossy().contains("fujicam"))
            })
            .unwrap_or(false)
}

/// POSIX file-backed triple-buffer shared memory writer for macOS CoreMediaIO Camera Extension.
pub struct MacSharedMemoryWriter {
    _file: File,
    ptr: *mut u8,
    next_slot: usize,
}

unsafe impl Send for MacSharedMemoryWriter {}
unsafe impl Sync for MacSharedMemoryWriter {}

impl MacSharedMemoryWriter {
    pub fn open_or_create() -> Result<Self, VcamError> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(MACOS_SHM_PATH)
            .map_err(|e| VcamError::SharedMemory(format!("open({MACOS_SHM_PATH}): {e}")))?;

        file.set_len(SHM_TOTAL_BYTES as u64)
            .map_err(|e| VcamError::SharedMemory(format!("ftruncate shm: {e}")))?;
        let _ = file.seek(SeekFrom::Start(0));
        let _ = file.flush();

        let mapped = unsafe {
            mmap(
                std::ptr::null_mut(),
                SHM_TOTAL_BYTES,
                PROT_READ | PROT_WRITE,
                MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if mapped.is_null() || mapped == (-1isize as *mut std::ffi::c_void) {
            return Err(VcamError::SharedMemory("POSIX mmap fallito".into()));
        }

        let ptr = mapped as *mut u8;
        unsafe {
            let hdr = &mut *(ptr as *mut SharedVideoHeader);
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
        }

        Ok(Self {
            _file: file,
            ptr,
            next_slot: 1,
        })
    }

    fn header(&self) -> &SharedVideoHeader {
        unsafe { &*(self.ptr as *const SharedVideoHeader) }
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
            let dst = self.ptr.add(SHM_HEADER_BYTES + slot * SHM_SLOT_BYTES);
            std::ptr::copy_nonoverlapping(yuy2.as_ptr(), dst, expected);
        }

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
        Ok(seq)
    }

    pub fn set_state(&self, state: u32) {
        self.header().state.store(state, Ordering::Release);
    }

    pub fn frames_published(&self) -> u64 {
        self.header().frame_seq.load(Ordering::Acquire)
    }
}

impl Drop for MacSharedMemoryWriter {
    fn drop(&mut self) {
        self.header()
            .state
            .store(VCAM_STATE_STANDBY, Ordering::Release);
        unsafe {
            let _ = munmap(self.ptr as *mut std::ffi::c_void, SHM_TOTAL_BYTES);
        }
    }
}
