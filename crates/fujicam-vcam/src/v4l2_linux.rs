#![cfg(target_os = "linux")]

use crate::VcamError;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};

// Linux V4L2 constants for `VIDIOC_S_FMT` with `V4L2_PIX_FMT_YUYV` (no external crates required)
const VIDIOC_S_FMT: u64 = 0xC0D0_5605;
const V4L2_BUF_TYPE_VIDEO_OUTPUT: u32 = 2;
const V4L2_FIELD_NONE: u32 = 1;
const V4L2_PIX_FMT_YUYV: u32 = 0x5659_5559; // 'YUYV'

#[repr(C)]
#[derive(Copy, Clone)]
struct V4l2PixFormat {
    width: u32,
    height: u32,
    pixelformat: u32,
    field: u32,
    bytesperline: u32,
    sizeimage: u32,
    colorspace: u32,
    priv_: u32,
    flags: u32,
    ycbcr_enc: u32,
    quantization: u32,
    xfer_func: u32,
}

#[repr(C)]
union V4l2FormatUnion {
    pix: V4l2PixFormat,
    raw_data: [u8; 200],
}

#[repr(C)]
struct V4l2Format {
    buf_type: u32,
    _pad: u32,
    fmt: V4l2FormatUnion,
}

extern "C" {
    fn ioctl(fd: i32, request: u64, ...) -> i32;
}

/// Searches `/sys/devices/virtual/video4linux` for a `v4l2loopback` device
/// (preferring one labeled `FujiCam Virtual Camera`).
pub fn find_v4l2loopback_device() -> Option<PathBuf> {
    let virtual_dir = Path::new("/sys/devices/virtual/video4linux");
    let entries = fs::read_dir(virtual_dir).ok()?;

    let mut fallback: Option<PathBuf> = None;
    for entry in entries.flatten() {
        let dev_node = Path::new("/dev").join(entry.file_name());
        if !dev_node.exists() {
            continue;
        }
        let label = fs::read_to_string(entry.path().join("name"))
            .unwrap_or_default()
            .trim()
            .to_string();
        if label.contains("FujiCam") {
            return Some(dev_node);
        }
        if fallback.is_none() {
            fallback = Some(dev_node);
        }
    }
    fallback
}

pub fn check_v4l2loopback_available() -> bool {
    find_v4l2loopback_device().is_some()
}

pub struct LinuxV4l2Writer {
    file: Option<File>,
    device_path: Option<PathBuf>,
    configured_dims: (u32, u32),
    frames_published: u64,
}

impl LinuxV4l2Writer {
    pub fn open_or_idle() -> Self {
        let device_path = find_v4l2loopback_device();
        let file = device_path
            .as_ref()
            .and_then(|p| OpenOptions::new().write(true).open(p).ok());
        Self {
            file,
            device_path,
            configured_dims: (0, 0),
            frames_published: 0,
        }
    }

    fn ensure_format(&mut self, width: u32, height: u32) -> Result<(), VcamError> {
        if self.file.is_none() {
            self.device_path = find_v4l2loopback_device();
            if let Some(ref p) = self.device_path {
                self.file = OpenOptions::new().write(true).open(p).ok();
            }
        }
        let Some(ref file) = self.file else {
            return Err(VcamError::Registration(
                "Nessun dispositivo v4l2loopback trovato. Esegui scripts/setup-linux-vcam.sh"
                    .into(),
            ));
        };

        if self.configured_dims == (width, height) {
            return Ok(());
        }

        let bpl = width * 2;
        let mut fmt = V4l2Format {
            buf_type: V4L2_BUF_TYPE_VIDEO_OUTPUT,
            _pad: 0,
            fmt: V4l2FormatUnion {
                raw_data: [0u8; 200],
            },
        };
        fmt.fmt.pix = V4l2PixFormat {
            width,
            height,
            pixelformat: V4L2_PIX_FMT_YUYV,
            field: V4L2_FIELD_NONE,
            bytesperline: bpl,
            sizeimage: bpl * height,
            colorspace: 0,
            priv_: 0,
            flags: 0,
            ycbcr_enc: 0,
            quantization: 0,
            xfer_func: 0,
        };

        let rc = unsafe { ioctl(file.as_raw_fd(), VIDIOC_S_FMT, &mut fmt) };
        if rc < 0 {
            return Err(VcamError::SharedMemory(
                "VIDIOC_S_FMT (YUYV) rifiutato dal kernel v4l2loopback".into(),
            ));
        }
        self.configured_dims = (width, height);
        Ok(())
    }

    pub fn publish_yuy2(
        &mut self,
        width: u32,
        height: u32,
        yuy2: &[u8],
    ) -> Result<u64, VcamError> {
        let expected = (width as usize) * (height as usize) * 2;
        if yuy2.len() != expected {
            return Err(VcamError::InvalidFrameSize {
                width,
                height,
                got: yuy2.len(),
            });
        }
        self.ensure_format(width, height)?;
        if let Some(ref mut file) = self.file {
            file.write_all(yuy2).map_err(|e| {
                self.file = None;
                self.configured_dims = (0, 0);
                VcamError::SharedMemory(format!("Errore scrittura frame v4l2loopback: {e}"))
            })?;
            self.frames_published += 1;
        }
        Ok(self.frames_published)
    }

    pub fn frames_published(&self) -> u64 {
        self.frames_published
    }
}
