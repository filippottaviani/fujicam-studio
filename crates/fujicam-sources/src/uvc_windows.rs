#![cfg(windows)]

use crate::{now_micros, RawVideoFrame, SourceError, UvcDeviceInfo};
use std::time::Instant;
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFMediaSource, IMFMediaType, IMFSourceReader, MFCreateAttributes,
    MFCreateMediaType, MFCreateSourceReaderFromMediaSource, MFEnumDeviceSources, MFMediaType_Video,
    MFStartup, MFVideoFormat_RGB32, MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE,
    MF_MT_SUBTYPE, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM,
    MF_VERSION,
};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};

pub fn list_mf_video_devices() -> windows::core::Result<Vec<UvcDeviceInfo>> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = MFStartup(MF_VERSION, 0);

        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.unwrap();
        attrs.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )?;

        let mut pp_devices: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count: u32 = 0;
        MFEnumDeviceSources(&attrs, &mut pp_devices, &mut count)?;

        let mut list = Vec::new();
        if !pp_devices.is_null() && count > 0 {
            let slice = std::slice::from_raw_parts(pp_devices, count as usize);
            for act in slice.iter().flatten() {
                let mut name_pw = windows::core::PWSTR::null();
                let mut name_len = 0u32;
                let name = if act
                    .GetAllocatedString(
                        &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME,
                        &mut name_pw,
                        &mut name_len,
                    )
                    .is_ok()
                    && !name_pw.is_null()
                {
                    let s = name_pw.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(name_pw.0 as *const _));
                    s
                } else {
                    continue;
                };

                if name.contains("FujiCam Virtual Camera") {
                    continue;
                }

                let mut link_pw = windows::core::PWSTR::null();
                let mut link_len = 0u32;
                let symbolic_link = if act
                    .GetAllocatedString(
                        &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
                        &mut link_pw,
                        &mut link_len,
                    )
                    .is_ok()
                    && !link_pw.is_null()
                {
                    let s = link_pw.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(link_pw.0 as *const _));
                    s
                } else {
                    String::new()
                };

                list.push(UvcDeviceInfo {
                    name,
                    symbolic_link,
                });
            }
            CoTaskMemFree(Some(pp_devices as *const _));
        }
        Ok(list)
    }
}

/// Live Windows Media Foundation `IMFSourceReader` for UVC / Micro-HDMI capture cards.
pub struct WindowsUvcReader {
    reader: IMFSourceReader,
    device_name: String,
    width: u32,
    height: u32,
    seq: u64,
}

// SAFETY: Access is serialized on the single studio pipeline worker thread.
unsafe impl Send for WindowsUvcReader {}

impl WindowsUvcReader {
    pub fn open_by_name(target_name: &str) -> Result<Self, SourceError> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, 0)
                .map_err(|e| SourceError::Uvc(format!("MFStartup fallita: {e}")))?;

            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 1)
                .map_err(|e| SourceError::Uvc(format!("MFCreateAttributes: {e}")))?;
            let attrs = attrs.unwrap();
            attrs
                .SetGUID(
                    &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                    &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
                )
                .map_err(|e| SourceError::Uvc(format!("SetGUID: {e}")))?;

            let mut pp_devices: *mut Option<IMFActivate> = std::ptr::null_mut();
            let mut count: u32 = 0;
            MFEnumDeviceSources(&attrs, &mut pp_devices, &mut count)
                .map_err(|e| SourceError::Uvc(format!("MFEnumDeviceSources: {e}")))?;

            let mut matched: Option<(IMFActivate, String)> = None;
            if !pp_devices.is_null() && count > 0 {
                let slice = std::slice::from_raw_parts(pp_devices, count as usize);
                for act in slice.iter().flatten() {
                    let mut name_pw = windows::core::PWSTR::null();
                    let mut name_len = 0u32;
                    if act
                        .GetAllocatedString(
                            &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME,
                            &mut name_pw,
                            &mut name_len,
                        )
                        .is_ok()
                        && !name_pw.is_null()
                    {
                        let name = name_pw.to_string().unwrap_or_default();
                        CoTaskMemFree(Some(name_pw.0 as *const _));
                        if name == target_name
                            || (target_name.is_empty() && !name.contains("FujiCam Virtual Camera"))
                        {
                            matched = Some((act.clone(), name));
                            break;
                        }
                    }
                }
                CoTaskMemFree(Some(pp_devices as *const _));
            }

            let Some((activate, device_name)) = matched else {
                return Err(SourceError::Uvc(format!(
                    "Dispositivo UVC/HDMI '{target_name}' non trovato"
                )));
            };

            let source: IMFMediaSource = activate
                .ActivateObject()
                .map_err(|e| SourceError::Uvc(format!("ActivateObject('{device_name}'): {e}")))?;

            let mut reader_attrs = None;
            MFCreateAttributes(&mut reader_attrs, 1)
                .map_err(|e| SourceError::Uvc(format!("MFCreateAttributes(reader): {e}")))?;
            let reader_attrs = reader_attrs.unwrap();
            let _ = reader_attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);

            let reader: IMFSourceReader =
                MFCreateSourceReaderFromMediaSource(&source, &reader_attrs)
                    .map_err(|e| SourceError::Uvc(format!("MFCreateSourceReader: {e}")))?;

            // Request decoded RGB32 (BGRA8) output from Media Foundation video processor
            let out_type: IMFMediaType = MFCreateMediaType()
                .map_err(|e| SourceError::Uvc(format!("MFCreateMediaType: {e}")))?;
            let _ = out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video);
            let _ = out_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32);
            reader
                .SetCurrentMediaType(
                    MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                    None,
                    &out_type,
                )
                .map_err(|e| SourceError::Uvc(format!("SetCurrentMediaType(RGB32): {e}")))?;

            let cur_type = reader
                .GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)
                .map_err(|e| SourceError::Uvc(format!("GetCurrentMediaType: {e}")))?;

            let size_u64 = cur_type.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or((1280u64 << 32) | 720);
            let width = ((size_u64 >> 32) as u32).max(16);
            let height = ((size_u64 & 0xFFFF_FFFF) as u32).max(16);

            tracing::info!("Sorgente UVC/HDMI aperta: '{device_name}' ({width}x{height})");

            Ok(Self {
                reader,
                device_name,
                width,
                height,
                seq: 0,
            })
        }
    }

    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    pub fn next_frame(&mut self) -> Result<RawVideoFrame, SourceError> {
        let t0 = Instant::now();
        unsafe {
            let mut stream_idx = 0u32;
            let mut flags = 0u32;
            let mut ts = 0i64;
            let mut sample = None;

            self.reader
                .ReadSample(
                    MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                    0,
                    Some(&mut stream_idx),
                    Some(&mut flags),
                    Some(&mut ts),
                    Some(&mut sample),
                )
                .map_err(|e| SourceError::Uvc(format!("ReadSample: {e}")))?;

            let Some(sample) = sample else {
                return Err(SourceError::Uvc("Frame vuoto da ReadSample".into()));
            };

            let media_buf = sample
                .ConvertToContiguousBuffer()
                .map_err(|e| SourceError::Uvc(format!("ConvertToContiguousBuffer: {e}")))?;

            let mut ptr: *mut u8 = std::ptr::null_mut();
            let mut max_len = 0u32;
            let mut cur_len = 0u32;
            media_buf
                .Lock(&mut ptr, Some(&mut max_len), Some(&mut cur_len))
                .map_err(|e| SourceError::Uvc(format!("Buffer::Lock: {e}")))?;

            let w = self.width as usize;
            let h = self.height as usize;
            let expected = w * h * 4;
            let mut rgba = vec![255u8; expected];

            if !ptr.is_null() && (cur_len as usize) >= expected {
                let src = std::slice::from_raw_parts(ptr, expected);
                // Convert BGRA (MF RGB32) -> RGBA (wgpu Rgba8Unorm)
                for (s, d) in src.as_chunks::<4>().0.iter().zip(rgba.as_chunks_mut::<4>().0.iter_mut()) {
                    d[0] = s[2]; // R
                    d[1] = s[1]; // G
                    d[2] = s[0]; // B
                    d[3] = 255;  // A
                }
            }

            let _ = media_buf.Unlock();
            self.seq += 1;

            Ok(RawVideoFrame {
                width: self.width,
                height: self.height,
                rgba,
                seq: self.seq,
                timestamp_us: now_micros(),
                decode_time_us: t0.elapsed().as_micros() as u64,
                source_label: format!("UVC/HDMI: {}", self.device_name),
            })
        }
    }
}
