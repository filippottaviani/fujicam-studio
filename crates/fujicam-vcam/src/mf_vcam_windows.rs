//! Runtime detection for Windows 11 Media Foundation Virtual Camera (`MFCreateVirtualCamera`).
//!
//! Modern UWP / WinUI apps such as the built-in Windows 11 Camera app (`Microsoft.WindowsCamera`)
//! enumerate cameras through Windows Frame Server / Media Foundation and ignore classic DirectShow
//! filters (`fujicam_dshow.dll`).
//!
//! This module safely probes `mfsensorgroup.dll` for `MFCreateVirtualCamera` at runtime without
//! hard-linking Windows 11-only import libraries (keeping Windows 10 & MinGW builds clean).

use serde::{Deserialize, Serialize};
use std::ffi::CString;
use std::os::windows::ffi::OsStrExt;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaFoundationVcamCapability {
    pub api_available: bool,
    pub notes: String,
}

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut core::ffi::c_void;
    fn GetProcAddress(
        h_module: *mut core::ffi::c_void,
        lp_proc_name: *const core::ffi::c_char,
    ) -> *mut core::ffi::c_void;
    fn FreeLibrary(h_lib_module: *mut core::ffi::c_void) -> i32;
}

/// Safely checks whether Windows 11's `MFCreateVirtualCamera` API is present on this host.
pub fn probe_mf_virtual_camera() -> MediaFoundationVcamCapability {
    let dll_name: Vec<u16> = std::ffi::OsStr::new("mfsensorgroup.dll")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let proc_name = match CString::new("MFCreateVirtualCamera") {
        Ok(c) => c,
        Err(_) => {
            return MediaFoundationVcamCapability {
                api_available: false,
                notes: "Nome simbolo non valido".into(),
            };
        }
    };

    unsafe {
        let module = LoadLibraryW(dll_name.as_ptr());
        if module.is_null() {
            return MediaFoundationVcamCapability {
                api_available: false,
                notes: "mfsensorgroup.dll non disponibile (richiede Windows 11 / Server 2022+)."
                    .into(),
            };
        }
        let proc = GetProcAddress(module, proc_name.as_ptr());
        let available = !proc.is_null();
        let _ = FreeLibrary(module);

        if available {
            MediaFoundationVcamCapability {
                api_available: true,
                notes: "MFCreateVirtualCamera disponibile: pronto per un backend IMFMediaSourceEx firmato per l'app Fotocamera di Windows 11.".into(),
            }
        } else {
            MediaFoundationVcamCapability {
                api_available: false,
                notes: "MFCreateVirtualCamera assente in questa build di Windows.".into(),
            }
        }
    }
}
