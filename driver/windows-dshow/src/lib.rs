#![allow(non_snake_case, clippy::missing_safety_doc)]

#[cfg(windows)]
use std::ffi::c_void;

#[cfg(windows)]
#[repr(C)]
pub struct Guid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

#[cfg(windows)]
extern "system" {
    fn fujicam_dll_get_class_object(
        rclsid: *const Guid,
        riid: *const Guid,
        ppv: *mut *mut c_void,
    ) -> i32;
    fn fujicam_dll_can_unload_now() -> i32;
    fn fujicam_dll_register_server() -> i32;
    fn fujicam_dll_unregister_server() -> i32;
}

#[cfg(windows)]
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const Guid,
    riid: *const Guid,
    ppv: *mut *mut c_void,
) -> i32 {
    fujicam_dll_get_class_object(rclsid, riid, ppv)
}

#[cfg(windows)]
#[no_mangle]
pub unsafe extern "system" fn DllCanUnloadNow() -> i32 {
    fujicam_dll_can_unload_now()
}

#[cfg(windows)]
#[no_mangle]
pub unsafe extern "system" fn DllRegisterServer() -> i32 {
    fujicam_dll_register_server()
}

#[cfg(windows)]
#[no_mangle]
pub unsafe extern "system" fn DllUnregisterServer() -> i32 {
    fujicam_dll_unregister_server()
}
