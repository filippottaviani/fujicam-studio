use jpeg_encoder::{ColorType, Encoder};
use std::fs::{self, File};
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Returns (and creates) the first writable FujiCam Studio media directory:
/// 1. `~/Pictures/FujiCam Studio`
/// 2. `~/OneDrive/Pictures/FujiCam Studio` (Windows OneDrive-redirected Pictures)
/// 3. `~/Downloads/FujiCam Studio` (fallback when Windows Controlled Folder Access blocks Pictures)
pub fn media_output_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));

    let candidates = [
        home.join("Pictures").join("FujiCam Studio"),
        home.join("OneDrive").join("Pictures").join("FujiCam Studio"),
        home.join("Downloads").join("FujiCam Studio"),
    ];

    for dir in &candidates {
        if fs::create_dir_all(dir).is_ok() && dir.exists() {
            return dir.clone();
        }
    }
    PathBuf::from(".")
}

/// Returns (and creates) `~/Pictures/FujiCam Studio/SD Import` for camera SD card downloads.
pub fn sd_import_dir() -> PathBuf {
    let dir = media_output_dir().join("SD Import");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Generates a compact unique timestamp string (zero extra date crate needed).
fn timestamp_tag() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

/// Saves a graded RGBA8 frame as a lossless standard PNG file (pure Rust, zero image crate).
pub fn save_rgba_as_png(width: u32, height: u32, rgba: &[u8]) -> Result<PathBuf, String> {
    let expected = (width as usize) * (height as usize) * 4;
    if rgba.len() < expected {
        return Err("Buffer RGBA incompleto per il salvataggio PNG".into());
    }

    let path = media_output_dir().join(format!("FujiCam_{}.png", timestamp_tag()));
    let mut file = BufWriter::new(File::create(&path).map_err(|e| format!("Creazione PNG fallita: {e}"))?);

    // PNG signature
    file.write_all(&[137, 80, 78, 71, 13, 10, 26, 10])
        .map_err(|e| e.to_string())?;

    // IHDR chunk
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(6); // color type RGBA
    ihdr.push(0); // compression
    ihdr.push(0); // filter
    ihdr.push(0); // interlace
    write_png_chunk(&mut file, b"IHDR", &ihdr).map_err(|e| e.to_string())?;

    // Build filtered scanlines (filter type 0 = None per row)
    let row_bytes = (width as usize) * 4;
    let raw_len = (height as usize) * (1 + row_bytes);
    let mut raw = Vec::with_capacity(raw_len);
    for y in 0..(height as usize) {
        raw.push(0);
        let start = y * row_bytes;
        raw.extend_from_slice(&rgba[start..start + row_bytes]);
    }

    // Wrap raw scanlines in zlib stream with uncompressed DEFLATE blocks (<= 65535 bytes each)
    let mut zlib = Vec::with_capacity(raw.len() + (raw.len() / 65535 + 1) * 5 + 6);
    zlib.push(0x78); // CMF: deflate, 32K window
    zlib.push(0x01); // FLG: no dict, check bits valid

    let chunks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, chunk) in chunks.iter().enumerate() {
        let is_last = i + 1 == chunks.len();
        zlib.push(if is_last { 0x01 } else { 0x00 });
        let len = chunk.len() as u16;
        let nlen = !len;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&nlen.to_le_bytes());
        zlib.extend_from_slice(chunk);
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    write_png_chunk(&mut file, b"IDAT", &zlib).map_err(|e| e.to_string())?;

    // IEND chunk
    write_png_chunk(&mut file, b"IEND", &[]).map_err(|e| e.to_string())?;
    file.flush().map_err(|e| e.to_string())?;

    Ok(path)
}

fn write_png_chunk<W: Write>(w: &mut W, chunk_type: &[u8; 4], data: &[u8]) -> std::io::Result<()> {
    w.write_all(&(data.len() as u32).to_be_bytes())?;
    w.write_all(chunk_type)?;
    w.write_all(data)?;
    let crc = crc32_png(chunk_type, data);
    w.write_all(&crc.to_be_bytes())?;
    Ok(())
}

fn crc32_png(chunk_type: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in chunk_type.iter().chain(data.iter()) {
        crc ^= b as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

/// Zero-dependency RIFF AVI MJPEG recorder for graded GPU video frames.
/// Writes standard `MJPG` chunks plus an `idx1` index on `finish()` so recordings
/// open cleanly in VLC, Windows Media Player, DaVinci Resolve, and QuickTime/IINA.
pub struct AviMjpegRecorder {
    file: BufWriter<File>,
    path: PathBuf,
    width: u32,
    height: u32,
    started_at: Instant,
    frame_count: u32,
    max_frame_size: u32,
    movi_start_offset: u64,
    movi_data_pos: u64,
    index: Vec<(u32, u32)>, // (relative_offset_from_movi_tag, chunk_size)
    rgb_scratch: Vec<u8>,
    jpeg_scratch: Vec<u8>,
    // Header patch offsets
    riff_size_pos: u64,
    avih_total_frames_pos: u64,
    avih_max_bytes_pos: u64,
    strh_length_pos: u64,
    strh_rate_pos: u64,
    movi_size_pos: u64,
}

impl AviMjpegRecorder {
    pub fn start(width: u32, height: u32) -> Result<Self, String> {
        let path = media_output_dir().join(format!("FujiCam_{}.avi", timestamp_tag()));
        let mut file =
            BufWriter::new(File::create(&path).map_err(|e| format!("Creazione AVI fallita: {e}"))?);

        // RIFF AVI header
        file.write_all(b"RIFF").map_err(|e| e.to_string())?;
        let riff_size_pos = file.stream_position().map_err(|e| e.to_string())?;
        file.write_all(&0u32.to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(b"AVI ").map_err(|e| e.to_string())?;

        // LIST hdrl
        file.write_all(b"LIST").map_err(|e| e.to_string())?;
        let hdrl_size = 4 + (8 + 56) + (8 + 4 + 8 + 56 + 8 + 40);
        file.write_all(&(hdrl_size as u32).to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(b"hdrl").map_err(|e| e.to_string())?;

        // avih (56 bytes)
        file.write_all(b"avih").map_err(|e| e.to_string())?;
        file.write_all(&56u32.to_le_bytes()).map_err(|e| e.to_string())?;
        let us_per_frame = 33_333u32; // patched with real measured FPS on finish()
        file.write_all(&us_per_frame.to_le_bytes()).map_err(|e| e.to_string())?;
        let avih_max_bytes_pos = file.stream_position().map_err(|e| e.to_string())?;
        file.write_all(&0u32.to_le_bytes()).map_err(|e| e.to_string())?; // dwMaxBytesPerSec
        file.write_all(&0u32.to_le_bytes()).map_err(|e| e.to_string())?; // dwPaddingGranularity
        file.write_all(&0x10u32.to_le_bytes()).map_err(|e| e.to_string())?; // AVIF_HASINDEX
        let avih_total_frames_pos = file.stream_position().map_err(|e| e.to_string())?;
        file.write_all(&0u32.to_le_bytes()).map_err(|e| e.to_string())?; // dwTotalFrames
        file.write_all(&0u32.to_le_bytes()).map_err(|e| e.to_string())?; // dwInitialFrames
        file.write_all(&1u32.to_le_bytes()).map_err(|e| e.to_string())?; // dwStreams
        file.write_all(&(width * height).to_le_bytes()).map_err(|e| e.to_string())?; // dwSuggestedBufferSize
        file.write_all(&width.to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(&height.to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(&[0u8; 16]).map_err(|e| e.to_string())?;

        // LIST strl
        file.write_all(b"LIST").map_err(|e| e.to_string())?;
        let strl_size = 4 + (8 + 56) + (8 + 40);
        file.write_all(&(strl_size as u32).to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(b"strl").map_err(|e| e.to_string())?;

        // strh (56 bytes)
        file.write_all(b"strh").map_err(|e| e.to_string())?;
        file.write_all(&56u32.to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(b"vids").map_err(|e| e.to_string())?;
        file.write_all(b"MJPG").map_err(|e| e.to_string())?;
        file.write_all(&0u32.to_le_bytes()).map_err(|e| e.to_string())?; // flags
        file.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?; // priority
        file.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?; // language
        file.write_all(&0u32.to_le_bytes()).map_err(|e| e.to_string())?; // initial frames
        file.write_all(&1u32.to_le_bytes()).map_err(|e| e.to_string())?; // scale
        let strh_rate_pos = file.stream_position().map_err(|e| e.to_string())?;
        file.write_all(&30u32.to_le_bytes()).map_err(|e| e.to_string())?; // rate (FPS, patched on finish)
        file.write_all(&0u32.to_le_bytes()).map_err(|e| e.to_string())?; // start
        let strh_length_pos = file.stream_position().map_err(|e| e.to_string())?;
        file.write_all(&0u32.to_le_bytes()).map_err(|e| e.to_string())?; // length (frames)
        file.write_all(&(width * height).to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(&10_000u32.to_le_bytes()).map_err(|e| e.to_string())?; // quality
        file.write_all(&0u32.to_le_bytes()).map_err(|e| e.to_string())?; // sample size
        file.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?; // rcFrame left
        file.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?; // top
        file.write_all(&(width as u16).to_le_bytes()).map_err(|e| e.to_string())?; // right
        file.write_all(&(height as u16).to_le_bytes()).map_err(|e| e.to_string())?; // bottom

        // strf BITMAPINFOHEADER (40 bytes)
        file.write_all(b"strf").map_err(|e| e.to_string())?;
        file.write_all(&40u32.to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(&40u32.to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(&(width as i32).to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(&(height as i32).to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(&1u16.to_le_bytes()).map_err(|e| e.to_string())?; // planes
        file.write_all(&24u16.to_le_bytes()).map_err(|e| e.to_string())?; // bit count
        file.write_all(b"MJPG").map_err(|e| e.to_string())?;
        file.write_all(&(width * height * 3).to_le_bytes()).map_err(|e| e.to_string())?;
        file.write_all(&[0u8; 16]).map_err(|e| e.to_string())?;

        // LIST movi
        file.write_all(b"LIST").map_err(|e| e.to_string())?;
        let movi_size_pos = file.stream_position().map_err(|e| e.to_string())?;
        file.write_all(&0u32.to_le_bytes()).map_err(|e| e.to_string())?;
        let movi_start_offset = file.stream_position().map_err(|e| e.to_string())?;
        file.write_all(b"movi").map_err(|e| e.to_string())?;

        Ok(Self {
            file,
            path,
            width,
            height,
            started_at: Instant::now(),
            frame_count: 0,
            max_frame_size: 0,
            movi_start_offset,
            movi_data_pos: 4, // relative to 'movi' tag start
            index: Vec::with_capacity(1024),
            rgb_scratch: Vec::with_capacity((width as usize) * (height as usize) * 3),
            jpeg_scratch: Vec::with_capacity(256 * 1024),
            riff_size_pos,
            avih_total_frames_pos,
            avih_max_bytes_pos,
            strh_length_pos,
            strh_rate_pos,
            movi_size_pos,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn elapsed_secs(&self) -> f32 {
        self.started_at.elapsed().as_secs_f32()
    }

    pub fn push_rgba_frame(&mut self, rgba: &[u8]) -> Result<(), String> {
        let px_count = (self.width as usize) * (self.height as usize);
        if rgba.len() < px_count * 4 {
            return Ok(());
        }

        // RGBA -> RGB24
        self.rgb_scratch.clear();
        self.rgb_scratch.reserve(px_count * 3);
        for px in rgba[..px_count * 4].chunks_exact(4) {
            self.rgb_scratch.push(px[0]);
            self.rgb_scratch.push(px[1]);
            self.rgb_scratch.push(px[2]);
        }

        // Encode crisp high-quality JPEG
        self.jpeg_scratch.clear();
        let encoder = Encoder::new(&mut self.jpeg_scratch, 90);
        encoder
            .encode(
                &self.rgb_scratch,
                self.width as u16,
                self.height as u16,
                ColorType::Rgb,
            )
            .map_err(|e| format!("Encode MJPEG fallito: {e}"))?;

        let size = self.jpeg_scratch.len() as u32;
        self.file.write_all(b"00dc").map_err(|e| e.to_string())?;
        self.file.write_all(&size.to_le_bytes()).map_err(|e| e.to_string())?;
        self.file.write_all(&self.jpeg_scratch).map_err(|e| e.to_string())?;
        let pad = size & 1;
        if pad == 1 {
            self.file.write_all(&[0u8]).map_err(|e| e.to_string())?;
        }

        self.index.push((self.movi_data_pos as u32, size));
        self.movi_data_pos += 8 + size as u64 + pad as u64;
        self.max_frame_size = self.max_frame_size.max(size);
        self.frame_count += 1;
        Ok(())
    }

    pub fn finish(mut self) -> Result<(PathBuf, u32, f32), String> {
        let elapsed = self.started_at.elapsed().as_secs_f32().max(0.1);
        let actual_fps = ((self.frame_count as f32 / elapsed).round() as u32).clamp(1, 120);
        let us_per_frame = 1_000_000u32 / actual_fps;

        // Write idx1 chunk
        let idx_bytes = (self.index.len() * 16) as u32;
        self.file.write_all(b"idx1").map_err(|e| e.to_string())?;
        self.file.write_all(&idx_bytes.to_le_bytes()).map_err(|e| e.to_string())?;
        for (offset, size) in &self.index {
            self.file.write_all(b"00dc").map_err(|e| e.to_string())?;
            self.file.write_all(&0x10u32.to_le_bytes()).map_err(|e| e.to_string())?; // AVIIF_KEYFRAME
            self.file.write_all(&offset.to_le_bytes()).map_err(|e| e.to_string())?;
            self.file.write_all(&size.to_le_bytes()).map_err(|e| e.to_string())?;
        }

        let end_pos = self.file.stream_position().map_err(|e| e.to_string())?;
        let movi_size = (self.movi_data_pos) as u32;
        let riff_size = (end_pos - 8) as u32;

        // Patch headers
        self.file.seek(SeekFrom::Start(self.riff_size_pos)).map_err(|e| e.to_string())?;
        self.file.write_all(&riff_size.to_le_bytes()).map_err(|e| e.to_string())?;

        self.file.seek(SeekFrom::Start(self.avih_total_frames_pos)).map_err(|e| e.to_string())?;
        self.file.write_all(&self.frame_count.to_le_bytes()).map_err(|e| e.to_string())?;

        let max_bps = self.max_frame_size.saturating_mul(actual_fps);
        self.file.seek(SeekFrom::Start(self.avih_max_bytes_pos)).map_err(|e| e.to_string())?;
        self.file.write_all(&max_bps.to_le_bytes()).map_err(|e| e.to_string())?;

        // Also update us_per_frame right at avih + 0
        self.file.seek(SeekFrom::Start(self.avih_max_bytes_pos - 4)).map_err(|e| e.to_string())?;
        self.file.write_all(&us_per_frame.to_le_bytes()).map_err(|e| e.to_string())?;

        self.file.seek(SeekFrom::Start(self.strh_rate_pos)).map_err(|e| e.to_string())?;
        self.file.write_all(&actual_fps.to_le_bytes()).map_err(|e| e.to_string())?;

        self.file.seek(SeekFrom::Start(self.strh_length_pos)).map_err(|e| e.to_string())?;
        self.file.write_all(&self.frame_count.to_le_bytes()).map_err(|e| e.to_string())?;

        self.file.seek(SeekFrom::Start(self.movi_size_pos)).map_err(|e| e.to_string())?;
        self.file.write_all(&movi_size.to_le_bytes()).map_err(|e| e.to_string())?;

        self.file.flush().map_err(|e| e.to_string())?;
        let _ = self.movi_start_offset;
        Ok((self.path, self.frame_count, elapsed))
    }
}
