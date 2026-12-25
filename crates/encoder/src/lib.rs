//! Encoder gambar & video + penyematan kredit pembuat.
//!
//! Foto di-encode murni Rust (`image`: JPEG, PNG, BMP + PPM manual),
//! video memakai encoder OS lewat `ffmpeg` bila tersedia, dan bila tidak
//! ada `ffmpeg` (perangkat minimal) jatuh ke penulis **MJPEG AVI** murni
//! Rust. Jadi fitur rekam video tetap berguna di perangkat mana pun.
//!
//! Setiap file yang dihasilkan membawa metadata kredit pembuat
//! (`KameraPro-Credit`) sesuai lisensi Apache-2.0 pasal 4d:
//! JPEG COM segment, PNG `tEXt`, PPM komentar, AVI `LIST INFO`,
//! MP4 metadata `comment`.

use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

use camera_core::credit::{ARTIST, COPYRIGHT, METADATA_KEY};
use camera_hal::{CameraError, Frame, Result, VideoConfig};

// ---------------------------------------------------------------------------
// Validasi konfigurasi video (dipakai sebelum start_video / recording)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorProfile {
    Standard,
    /// Flat/Log untuk color grading.
    Log,
    Vivid,
}

/// Pastikan bitrate yang diminta tidak melebihi kemampuan mode video
/// perangkat; jepit ke batas maksimum bila perlu.
pub fn clamp_bitrate(cfg: &VideoConfig) -> VideoConfig {
    let mut cfg = cfg.clone();
    cfg.bitrate_mbps = cfg.bitrate_mbps.clamp(1, cfg.mode.max_bitrate_mbps);
    cfg.audio_gain_db = cfg.audio_gain_db.clamp(-24.0, 24.0);
    cfg
}

/// Perkiraan ukuran file hasil rekaman (MB) untuk durasi tertentu,
/// ditampilkan ke pengguna sebelum merekam.
pub fn estimated_size_mb(cfg: &VideoConfig, duration_secs: f32) -> f32 {
    // bitrate video (Mbps) + audio AAC 0.256 Mbps, dibagi 8 -> MB/detik
    (cfg.bitrate_mbps as f32 + 0.256) / 8.0 * duration_secs
}

/// Validasi akhir sebelum start_recording diteruskan ke platform.
pub fn validate(cfg: &VideoConfig) -> Result<()> {
    if cfg.mode.fps == 0 || cfg.mode.width == 0 || cfg.mode.height == 0 {
        return Err(CameraError::OutOfRange("video mode"));
    }
    if cfg.bitrate_mbps == 0 {
        return Err(CameraError::OutOfRange("bitrate"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Format gambar
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Jpeg,
    Png,
    Ppm,
    Bmp,
}

impl ImageFormat {
    pub fn all() -> &'static [ImageFormat] {
        &[
            ImageFormat::Jpeg,
            ImageFormat::Png,
            ImageFormat::Ppm,
            ImageFormat::Bmp,
        ]
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Jpeg => "jpeg",
            Self::Png => "png",
            Self::Ppm => "ppm",
            Self::Bmp => "bmp",
        }
    }

    pub fn extension(&self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Ppm => "ppm",
            Self::Bmp => "bmp",
        }
    }

    pub fn mime(&self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Ppm => "image/x-portable-pixmap",
            Self::Bmp => "image/bmp",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.to_lowercase().as_str() {
            "jpeg" | "jpg" => Self::Jpeg,
            "png" => Self::Png,
            "ppm" | "raw" | "pnm" => Self::Ppm,
            "bmp" => Self::Bmp,
            _ => return None,
        })
    }
}

/// Decode bytes gambar (JPEG/PNG/BMP/PPM) menjadi [`Frame`] RGBA8.
///
/// Dipakai platform Android untuk menerima JPEG hasil Camera2 lalu
/// memprosesnya lewat pipeline yang sama dengan kamera lain.
pub fn decode_image(bytes: &[u8]) -> Result<Frame> {
    if bytes.is_empty() {
        return Err(CameraError::OutOfRange("data gambar"));
    }
    let img = image::load_from_memory(bytes)
        .map_err(|e| CameraError::Platform(format!("gagal membaca gambar: {e}")))?;
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    if w == 0 || h == 0 {
        return Err(CameraError::OutOfRange("ukuran gambar"));
    }
    Ok(Frame::new(w, h, rgba.into_raw()))
}

/// Encode satu frame ke bytes gambar (tanpa metadata kredit).
pub fn encode_image(frame: &Frame, format: ImageFormat, quality: u8) -> Result<Vec<u8>> {
    if !frame.is_valid() {
        return Err(CameraError::OutOfRange("ukuran frame"));
    }
    let quality = quality.clamp(1, 100);
    let rgb = frame.to_rgb();
    let (w, h) = (frame.width, frame.height);

    match format {
        ImageFormat::Jpeg => {
            let mut buf = Vec::new();
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality);
            enc.encode(&rgb, w, h, image::ExtendedColorType::Rgb8)
                .map_err(|e| CameraError::Platform(format!("jpeg: {e}")))?;
            Ok(buf)
        }
        ImageFormat::Png => {
            use image::ImageEncoder;
            let mut buf = Vec::new();
            let enc = image::codecs::png::PngEncoder::new_with_quality(
                &mut buf,
                image::codecs::png::CompressionType::Default,
                image::codecs::png::FilterType::Adaptive,
            );
            enc.write_image(&rgb, w, h, image::ExtendedColorType::Rgb8)
                .map_err(|e| CameraError::Platform(format!("png: {e}")))?;
            Ok(buf)
        }
        ImageFormat::Bmp => {
            let mut buf = Vec::new();
            let mut enc = image::codecs::bmp::BmpEncoder::new(&mut buf);
            enc.encode(&rgb, w, h, image::ExtendedColorType::Rgb8)
                .map_err(|e| CameraError::Platform(format!("bmp: {e}")))?;
            Ok(buf)
        }
        ImageFormat::Ppm => {
            // P6 binary, 8 bit per channel.
            let mut buf = format!("P6\n{w} {h}\n255\n").into_bytes();
            buf.extend_from_slice(&rgb);
            Ok(buf)
        }
    }
}

// ---------------------------------------------------------------------------
// Metadata kredit
// ---------------------------------------------------------------------------

/// Baris metadata yang ditanam: `KameraPro-Credit: <teks kredit>`.
pub fn metadata_line(credit: &str) -> String {
    format!("{METADATA_KEY}: {credit}")
}

/// Tambahkan kotak MP4 `KMPR` berisi metadata kredit di akhir file video.
/// Pemutar MP4 mengabaikan kotak tak dikenal, sedangkan [`read_credit`]
/// menemukannya karena memindai bagian akhir file. Mengembalikan jumlah
/// byte yang ditambahkan.
pub fn append_credit_box(path: &Path, credit: &str) -> Result<u64> {
    let line = metadata_line(credit);
    let payload = line.as_bytes();
    let box_len = payload.len() + 9;
    if box_len > u32::MAX as usize {
        return Err(CameraError::OutOfRange("teks kredit"));
    }
    let mut box_bytes = Vec::with_capacity(box_len);
    box_bytes.extend_from_slice(&(box_len as u32).to_be_bytes());
    box_bytes.extend_from_slice(b"KMPR");
    box_bytes.extend_from_slice(payload);
    box_bytes.push(b'\n');
    let mut f = fs::OpenOptions::new().append(true).open(path)?;
    f.write_all(&box_bytes)?;
    f.flush()?;
    Ok(box_bytes.len() as u64)
}

/// Taman metadata kredit ke bytes gambar.
/// - JPEG: COM segment (0xFFFE) tepat setelah SOI
/// - PNG: chunk `tEXt` setelah IHDR
/// - PPM: baris komentar setelah magic P6
/// - BMP: blok teks di akhir file (diabaikan viewer, terbaca oleh [`read_credit`])
pub fn embed_credit(bytes: &[u8], format: ImageFormat, credit: &str) -> Result<Vec<u8>> {
    let line = metadata_line(credit);
    match format {
        ImageFormat::Jpeg => {
            if bytes.len() < 2 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
                return Err(CameraError::Platform("bukan JPEG valid".into()));
            }
            let payload = line.as_bytes();
            if payload.len() > 65_533 {
                return Err(CameraError::OutOfRange("teks kredit"));
            }
            let mut out = Vec::with_capacity(bytes.len() + payload.len() + 4);
            out.extend_from_slice(&bytes[..2]);
            out.extend_from_slice(&[0xFF, 0xFE]);
            out.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
            out.extend_from_slice(payload);
            out.extend_from_slice(&bytes[2..]);
            Ok(out)
        }
        ImageFormat::Png => {
            const SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
            if bytes.len() < 33 || bytes[..8] != SIG {
                return Err(CameraError::Platform("bukan PNG valid".into()));
            }
            // Chunk tEXt: key \0 value
            let mut data = Vec::with_capacity(METADATA_KEY.len() + 1 + line.len());
            data.extend_from_slice(METADATA_KEY.as_bytes());
            data.push(0);
            data.extend_from_slice(line.as_bytes());
            let mut chunk = Vec::with_capacity(data.len() + 12);
            chunk.extend_from_slice(&(data.len() as u32).to_be_bytes());
            chunk.extend_from_slice(b"tEXt");
            chunk.extend_from_slice(&data);
            let mut crc_input = Vec::with_capacity(4 + data.len());
            crc_input.extend_from_slice(b"tEXt");
            crc_input.extend_from_slice(&data);
            chunk.extend_from_slice(&crc32(&crc_input).to_be_bytes());

            // IHDR selalu chunk pertama, panjang tetap 25 byte setelah signature.
            let ihdr_end = 8 + 25;
            let mut out = Vec::with_capacity(bytes.len() + chunk.len());
            out.extend_from_slice(&bytes[..ihdr_end]);
            out.extend_from_slice(&chunk);
            out.extend_from_slice(&bytes[ihdr_end..]);
            Ok(out)
        }
        ImageFormat::Ppm => {
            if bytes.len() < 2 || &bytes[..2] != b"P6" {
                return Err(CameraError::Platform("bukan PPM P6 valid".into()));
            }
            // Sisipkan komentar tepat setelah baris magic "P6\n" (atau "P6\r\n").
            let mut nl = 2;
            while nl < bytes.len() && bytes[nl] != b'\n' {
                nl += 1;
            }
            let split = (nl + 1).min(bytes.len());
            let mut out = Vec::with_capacity(bytes.len() + line.len() + 3);
            out.extend_from_slice(&bytes[..split]);
            out.extend_from_slice(format!("# {line}\n").as_bytes());
            out.extend_from_slice(&bytes[split..]);
            Ok(out)
        }
        ImageFormat::Bmp => {
            let mut out = Vec::with_capacity(bytes.len() + line.len() + 4);
            out.extend_from_slice(bytes);
            out.extend_from_slice(b"\n# ");
            out.extend_from_slice(line.as_bytes());
            out.push(b'\n');
            Ok(out)
        }
    }
}

/// Encode frame ke gambar final lengkap dengan metadata kredit.
pub fn encode_image_with_credit(
    frame: &Frame,
    format: ImageFormat,
    quality: u8,
    credit: &str,
) -> Result<Vec<u8>> {
    let raw = encode_image(frame, format, quality)?;
    embed_credit(&raw, format, credit)
}

/// Baca kembali metadata kredit dari bytes gambar/video.
/// `None` bila metadata kredit tidak ditemukan (mis. file sudah dimodifikasi
/// atau bukan hasil Kamera Pro).
pub fn read_credit(bytes: &[u8]) -> Option<String> {
    let needle = format!("{METADATA_KEY}: ");
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        // JPEG: telusuri segmen sampai SOS/EOI.
        let mut i = 2usize;
        while i + 4 <= bytes.len() {
            if bytes[i] != 0xFF {
                break;
            }
            let marker = bytes[i + 1];
            if marker == 0xDA || marker == 0xD9 {
                break;
            }
            // marker tanpa panjang: RST0..RST7, SOI, TEM
            if (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
                i += 2;
                continue;
            }
            let len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
            if len < 2 || i + 2 + len > bytes.len() {
                break;
            }
            let data = &bytes[i + 4..i + 2 + len];
            if marker == 0xFE {
                if let Some(v) = find_after(data, needle.as_bytes()) {
                    return Some(v);
                }
            }
            i += 2 + len;
        }
    } else if bytes.len() > 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
        // PNG: telusuri chunk tEXt.
        let mut i = 8usize;
        while i + 8 <= bytes.len() {
            let len =
                u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]) as usize;
            if i + 12 + len > bytes.len() {
                break;
            }
            let kind = &bytes[i + 4..i + 8];
            let data = &bytes[i + 8..i + 8 + len];
            if kind == b"tEXt" {
                if let Some(nul) = data.iter().position(|&b| b == 0) {
                    if &data[..nul] == METADATA_KEY.as_bytes() {
                        let value = String::from_utf8(data[nul + 1..].to_vec()).ok()?;
                        return Some(strip_key_prefix(value));
                    }
                }
            }
            if kind == b"IEND" {
                break;
            }
            i += 12 + len;
        }
    } else if bytes.len() >= 2 && &bytes[..2] == b"P6" {
        // PPM: cari baris komentar berisi metadata.
        for line in bytes.split(|&b| b == b'\n').take(8) {
            let line = line.strip_prefix(b"# ").unwrap_or(line);
            if let Some(v) = find_after(line, needle.as_bytes()) {
                return Some(v);
            }
        }
    }
    // Fallback universal: AVI INFO chunk, BMP trailer, MP4 metadata, dll.
    // Pindai seluruh buffer (untuk file besar dibatasi 8 MB terakhir).
    let start = bytes.len().saturating_sub(8 * 1024 * 1024);
    find_after(&bytes[start..], needle.as_bytes())
}

fn strip_key_prefix(value: String) -> String {
    let prefix = format!("{METADATA_KEY}: ");
    value.strip_prefix(&prefix).unwrap_or(&value).to_string()
}

fn find_after(haystack: &[u8], needle: &[u8]) -> Option<String> {
    let pos = haystack.windows(needle.len()).position(|w| w == needle)?;
    let rest = &haystack[pos + needle.len()..];
    let end = rest
        .iter()
        .position(|&b| b == 0 || b == b'\n')
        .unwrap_or(rest.len());
    let text = String::from_utf8_lossy(&rest[..end]).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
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

// ---------------------------------------------------------------------------
// Video
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoEngine {
    /// Pilih otomatis: ffmpeg bila ada, kalau tidak MJPEG AVI.
    Auto,
    /// `ffmpeg` (H.264/MP4).
    Ffmpeg,
    /// MJPEG AVI murni Rust (tanpa dependensi eksternal).
    Avi,
}

impl VideoEngine {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.to_lowercase().as_str() {
            "auto" => Self::Auto,
            "ffmpeg" | "mp4" => Self::Ffmpeg,
            "avi" | "mjpeg" => Self::Avi,
            _ => return None,
        })
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Ffmpeg => "ffmpeg",
            Self::Avi => "avi",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoOutput {
    pub path: PathBuf,
    pub engine: &'static str,
    pub frames: u32,
    pub bytes: u64,
}

/// Penulis video: terima frame RGBA satu per satu lalu `finish`.
pub trait VideoWriter {
    fn write_frame(&mut self, frame: &Frame) -> Result<()>;
    fn finish(&mut self) -> Result<VideoOutput>;
    fn engine(&self) -> &'static str;
}

/// True bila `ffmpeg` bisa dijalankan di perangkat ini.
pub fn ffmpeg_available() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// True bila `ffmpeg` mendukung encoder tertentu (mis. `libx264`).
pub fn ffmpeg_has_encoder(name: &str) -> bool {
    Command::new("ffmpeg")
        .args(["-hide_banner", "-h", &format!("encoder={name}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Engine nyata yang akan dipakai untuk pilihan `preferred`.
pub fn resolve_engine(preferred: VideoEngine) -> VideoEngine {
    match preferred {
        VideoEngine::Auto => {
            if ffmpeg_available() {
                VideoEngine::Ffmpeg
            } else {
                VideoEngine::Avi
            }
        }
        other => other,
    }
}

/// Mulai penulisan video ke `path`.
/// `preferred = Auto` memakai ffmpeg bila tersedia, kalau tidak MJPEG AVI.
pub fn start_video(
    path: &Path,
    width: u32,
    height: u32,
    fps: u32,
    bitrate_mbps: u32,
    credit: &str,
    preferred: VideoEngine,
) -> Result<Box<dyn VideoWriter>> {
    if width == 0 || height == 0 || fps == 0 {
        return Err(CameraError::OutOfRange("video mode"));
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let engine = resolve_engine(preferred);
    match engine {
        VideoEngine::Ffmpeg => {
            if !ffmpeg_available() {
                return Err(CameraError::Platform(
                    "ffmpeg tidak ditemukan; pakai engine avi".into(),
                ));
            }
            let writer = FfmpegWriter::start(path, width, height, fps, bitrate_mbps, credit)?;
            Ok(Box::new(writer))
        }
        VideoEngine::Avi | VideoEngine::Auto => {
            let writer = MjpegAviWriter::start(path, width, height, fps, credit)?;
            Ok(Box::new(writer))
        }
    }
}

// --- ffmpeg (MP4/H.264) --------------------------------------------------

struct FfmpegWriter {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    path: PathBuf,
    width: u32,
    height: u32,
    frames: u32,
    finished: bool,
}

impl FfmpegWriter {
    fn start(
        path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        bitrate_mbps: u32,
        credit: &str,
    ) -> Result<Self> {
        let codec = if ffmpeg_has_encoder("libx264") {
            "libx264"
        } else {
            "mpeg4"
        };
        let pix_fmt = if width % 2 == 0 && height % 2 == 0 {
            "yuv420p"
        } else {
            "yuv444p"
        };
        let size = format!("{width}x{height}");
        let rate = fps.to_string();
        let bitrate = format!("{}k", bitrate_mbps.max(1) * 1000);
        let comment = metadata_line(credit);
        let path_str = path.to_string_lossy().to_string();

        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-hide_banner", "-loglevel", "error", "-y"])
            .args([
                "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size, "-r", &rate, "-i", "-",
            ])
            .args([
                "-an",
                "-c:v",
                codec,
                "-preset",
                "veryfast",
                "-b:v",
                &bitrate,
                "-pix_fmt",
                pix_fmt,
                "-movflags",
                "+faststart",
            ])
            .args(["-metadata", &format!("comment={comment}")])
            .args(["-metadata", &format!("artist={ARTIST}")])
            .args(["-metadata", &format!("copyright={COPYRIGHT}")])
            .arg(&path_str)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

        let mut child = cmd
            .spawn()
            .map_err(|e| CameraError::Platform(format!("gagal menjalankan ffmpeg: {e}")))?;
        let stdin = child.stdin.take();
        Ok(Self {
            child: Some(child),
            stdin,
            path: path.to_path_buf(),
            width,
            height,
            frames: 0,
            finished: false,
        })
    }
}

impl VideoWriter for FfmpegWriter {
    fn engine(&self) -> &'static str {
        "ffmpeg"
    }

    fn write_frame(&mut self, frame: &Frame) -> Result<()> {
        if frame.width != self.width || frame.height != self.height {
            return Err(CameraError::OutOfRange("ukuran frame video"));
        }
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| CameraError::Platform("ffmpeg sudah ditutup".into()))?;
        stdin
            .write_all(&frame.pixels)
            .map_err(|e| CameraError::Platform(format!("tulis frame ke ffmpeg: {e}")))?;
        self.frames += 1;
        Ok(())
    }

    fn finish(&mut self) -> Result<VideoOutput> {
        if self.finished {
            return Err(CameraError::Platform("video sudah di-finalisasi".into()));
        }
        self.finished = true;
        drop(self.stdin.take());
        let child = self
            .child
            .take()
            .ok_or_else(|| CameraError::Platform("ffmpeg tidak berjalan".into()))?;
        let output = child
            .wait_with_output()
            .map_err(|e| CameraError::Platform(format!("ffmpeg: {e}")))?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr).to_string();
            return Err(CameraError::Platform(format!(
                "ffmpeg gagal ({}): {}",
                output.status,
                err.trim()
            )));
        }
        let bytes = fs::metadata(&self.path)?.len();
        Ok(VideoOutput {
            path: self.path.clone(),
            engine: "ffmpeg",
            frames: self.frames,
            bytes,
        })
    }
}

// --- MJPEG AVI murni Rust -------------------------------------------------

struct AviHeader {
    bytes: Vec<u8>,
    riff_size_pos: usize,
    avih_max_bps_pos: usize,
    avih_total_frames_pos: usize,
    avih_buffer_pos: usize,
    strh_length_pos: usize,
    strh_buffer_pos: usize,
    movi_size_pos: usize,
}

fn build_avi_header(width: u32, height: u32, fps: u32, credit: &str) -> AviHeader {
    let fps = fps.max(1);
    let mut b: Vec<u8> = Vec::new();

    b.extend_from_slice(b"RIFF");
    let riff_size_pos = b.len();
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(b"AVI ");

    // LIST hdrl
    b.extend_from_slice(b"LIST");
    let hdrl_size_pos = b.len();
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(b"hdrl");
    let hdrl_start = hdrl_size_pos + 4;

    // avih (56 byte)
    b.extend_from_slice(b"avih");
    b.extend_from_slice(&56u32.to_le_bytes());
    b.extend_from_slice(&(1_000_000u32 / fps).to_le_bytes()); // dwMicroSecPerFrame
    let avih_max_bps_pos = b.len();
    b.extend_from_slice(&0u32.to_le_bytes()); // dwMaxBytesPerSec
    b.extend_from_slice(&0u32.to_le_bytes()); // dwPaddingGranularity
    b.extend_from_slice(&0x10u32.to_le_bytes()); // dwFlags = AVIF_HASINDEX
    let avih_total_frames_pos = b.len();
    b.extend_from_slice(&0u32.to_le_bytes()); // dwTotalFrames
    b.extend_from_slice(&0u32.to_le_bytes()); // dwInitialFrames
    b.extend_from_slice(&1u32.to_le_bytes()); // dwStreams
    let avih_buffer_pos = b.len();
    b.extend_from_slice(&0u32.to_le_bytes()); // dwSuggestedBufferSize
    b.extend_from_slice(&width.to_le_bytes()); // dwWidth
    b.extend_from_slice(&height.to_le_bytes()); // dwHeight
    for _ in 0..4 {
        b.extend_from_slice(&0u32.to_le_bytes()); // dwReserved[4]
    }

    // LIST strl
    b.extend_from_slice(b"LIST");
    let strl_size_pos = b.len();
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(b"strl");
    let strl_start = strl_size_pos + 4;

    // strh (56 byte)
    b.extend_from_slice(b"strh");
    b.extend_from_slice(&56u32.to_le_bytes());
    b.extend_from_slice(b"vids");
    b.extend_from_slice(b"MJPG");
    b.extend_from_slice(&0u32.to_le_bytes()); // dwFlags
    b.extend_from_slice(&0u16.to_le_bytes()); // wPriority
    b.extend_from_slice(&0u16.to_le_bytes()); // wLanguage
    b.extend_from_slice(&0u32.to_le_bytes()); // dwInitialFrames
    b.extend_from_slice(&1u32.to_le_bytes()); // dwScale
    b.extend_from_slice(&fps.to_le_bytes()); // dwRate
    b.extend_from_slice(&0u32.to_le_bytes()); // dwStart
    let strh_length_pos = b.len();
    b.extend_from_slice(&0u32.to_le_bytes()); // dwLength
    let strh_buffer_pos = b.len();
    b.extend_from_slice(&0u32.to_le_bytes()); // dwSuggestedBufferSize
    b.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes()); // dwQuality
    b.extend_from_slice(&0u32.to_le_bytes()); // dwSampleSize
    b.extend_from_slice(&0i16.to_le_bytes()); // rcFrame.left
    b.extend_from_slice(&0i16.to_le_bytes()); // rcFrame.top
    b.extend_from_slice(&(width.min(i16::MAX as u32) as i16).to_le_bytes());
    b.extend_from_slice(&(height.min(i16::MAX as u32) as i16).to_le_bytes());

    // strf: BITMAPINFOHEADER (40 byte)
    b.extend_from_slice(b"strf");
    b.extend_from_slice(&40u32.to_le_bytes());
    b.extend_from_slice(&40u32.to_le_bytes()); // biSize
    b.extend_from_slice(&(width as i32).to_le_bytes()); // biWidth
    b.extend_from_slice(&(height as i32).to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    b.extend_from_slice(&24u16.to_le_bytes()); // biBitCount
    b.extend_from_slice(b"MJPG"); // biCompression
    b.extend_from_slice(&(width.saturating_mul(height).saturating_mul(3)).to_le_bytes());
    b.extend_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
    b.extend_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
    b.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
    b.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant

    let strl_size = (b.len() - strl_start) as u32;
    b[strl_size_pos..strl_size_pos + 4].copy_from_slice(&strl_size.to_le_bytes());

    // LIST INFO: ICMT (kredit) + ISFT (software)
    let mut info = Vec::new();
    info.extend_from_slice(b"INFO");
    for (id, text) in [
        (*b"ICMT", metadata_line(credit)),
        (
            *b"ISFT",
            "Kamera Pro by Rann (github.com/RannD101)".to_string(),
        ),
    ] {
        let mut data = text.into_bytes();
        data.push(0);
        if data.len() % 2 == 1 {
            data.push(0);
        }
        info.extend_from_slice(&id);
        info.extend_from_slice(&(data.len() as u32).to_le_bytes());
        info.extend_from_slice(&data);
    }
    b.extend_from_slice(b"LIST");
    b.extend_from_slice(&(info.len() as u32).to_le_bytes());
    b.extend_from_slice(&info);

    let hdrl_size = (b.len() - hdrl_start) as u32;
    b[hdrl_size_pos..hdrl_size_pos + 4].copy_from_slice(&hdrl_size.to_le_bytes());

    // LIST movi (disusul chunk frame)
    b.extend_from_slice(b"LIST");
    let movi_size_pos = b.len();
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(b"movi");

    AviHeader {
        bytes: b,
        riff_size_pos,
        avih_max_bps_pos,
        avih_total_frames_pos: avih_total_frames_pos,
        avih_buffer_pos,
        strh_length_pos,
        strh_buffer_pos,
        movi_size_pos,
    }
}

struct MjpegAviWriter {
    file: fs::File,
    path: PathBuf,
    width: u32,
    height: u32,
    fps: u32,
    quality: u8,
    header: AviHeader,
    movi_fourcc_pos: u64,
    movi_data_bytes: u64,
    frames: u32,
    max_frame: u32,
    idx: Vec<(u32, u32)>,
    finished: bool,
}

impl MjpegAviWriter {
    fn start(path: &Path, width: u32, height: u32, fps: u32, credit: &str) -> Result<Self> {
        let header = build_avi_header(width, height, fps, credit);
        let movi_fourcc_pos = (header.bytes.len() - 4) as u64;
        let mut file = fs::File::create(path)?;
        file.write_all(&header.bytes)?;
        Ok(Self {
            file,
            path: path.to_path_buf(),
            width,
            height,
            fps: fps.max(1),
            quality: 90,
            header,
            movi_fourcc_pos,
            movi_data_bytes: 0,
            frames: 0,
            max_frame: 0,
            idx: Vec::new(),
            finished: false,
        })
    }
}

impl VideoWriter for MjpegAviWriter {
    fn engine(&self) -> &'static str {
        "avi-mjpeg"
    }

    fn write_frame(&mut self, frame: &Frame) -> Result<()> {
        if frame.width != self.width || frame.height != self.height {
            return Err(CameraError::OutOfRange("ukuran frame video"));
        }
        let jpeg = encode_image(frame, ImageFormat::Jpeg, self.quality)?;
        let pos = self.file.stream_position()?;
        let offset = pos
            .checked_sub(self.movi_fourcc_pos)
            .ok_or_else(|| CameraError::Platform("posisi AVI tidak valid".into()))?;
        if offset > u32::MAX as u64 || jpeg.len() > u32::MAX as usize {
            return Err(CameraError::Platform("video AVI terlalu besar".into()));
        }

        self.file.write_all(b"00dc")?;
        self.file.write_all(&(jpeg.len() as u32).to_le_bytes())?;
        self.file.write_all(&jpeg)?;
        if jpeg.len() % 2 == 1 {
            self.file.write_all(&[0u8])?;
        }

        self.idx.push((offset as u32, jpeg.len() as u32));
        self.movi_data_bytes += 8 + jpeg.len() as u64 + (jpeg.len() as u64 % 2);
        self.frames += 1;
        self.max_frame = self.max_frame.max(jpeg.len() as u32);
        Ok(())
    }

    fn finish(&mut self) -> Result<VideoOutput> {
        if self.finished {
            return Err(CameraError::Platform("video sudah di-finalisasi".into()));
        }
        self.finished = true;

        // idx1
        let idx_size = (self.idx.len() * 16) as u32;
        self.file.write_all(b"idx1")?;
        self.file.write_all(&idx_size.to_le_bytes())?;
        for (offset, len) in &self.idx {
            self.file.write_all(b"00dc")?;
            self.file.write_all(&0x10u32.to_le_bytes())?; // AVIIF_KEYFRAME
            self.file.write_all(&offset.to_le_bytes())?;
            self.file.write_all(&len.to_le_bytes())?;
        }

        let file_len = self.file.stream_position()?;
        let riff_size = (file_len.saturating_sub(8)) as u32;
        let movi_size = (4 + self.movi_data_bytes) as u32;
        let bps = (self.movi_data_bytes as f64 * self.fps as f64 / (self.frames.max(1) as f64))
            .min(u32::MAX as f64) as u32;

        let mut h = self.header.bytes.clone();
        h[self.header.riff_size_pos..self.header.riff_size_pos + 4]
            .copy_from_slice(&riff_size.to_le_bytes());
        h[self.header.avih_max_bps_pos..self.header.avih_max_bps_pos + 4]
            .copy_from_slice(&bps.to_le_bytes());
        h[self.header.avih_total_frames_pos..self.header.avih_total_frames_pos + 4]
            .copy_from_slice(&self.frames.to_le_bytes());
        h[self.header.avih_buffer_pos..self.header.avih_buffer_pos + 4]
            .copy_from_slice(&self.max_frame.to_le_bytes());
        h[self.header.strh_length_pos..self.header.strh_length_pos + 4]
            .copy_from_slice(&self.frames.to_le_bytes());
        h[self.header.strh_buffer_pos..self.header.strh_buffer_pos + 4]
            .copy_from_slice(&self.max_frame.to_le_bytes());
        h[self.header.movi_size_pos..self.header.movi_size_pos + 4]
            .copy_from_slice(&movi_size.to_le_bytes());

        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&h)?;
        self.file.flush()?;

        Ok(VideoOutput {
            path: self.path.clone(),
            engine: "avi-mjpeg",
            frames: self.frames,
            bytes: file_len,
        })
    }
}

// ---------------------------------------------------------------------------
// Test
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use camera_hal::{CameraDevice, TestPatternCamera, VideoCodec, VideoMode};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn cfg(bitrate: u32) -> VideoConfig {
        VideoConfig {
            mode: VideoMode {
                width: 3840,
                height: 2160,
                fps: 60,
                codec: VideoCodec::H265,
                max_bitrate_mbps: 100,
            },
            bitrate_mbps: bitrate,
            audio_gain_db: 99.0,
        }
    }

    fn tmp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("kamera-pro-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn test_frame(w: u32, h: u32, n: u32) -> Frame {
        let mut cam = TestPatternCamera::new().with_size(w, h);
        for _ in 0..n {
            cam.capture_frame().unwrap();
        }
        cam.capture_frame().unwrap()
    }

    #[test]
    fn bitrate_and_gain_are_clamped() {
        let c = clamp_bitrate(&cfg(500));
        assert_eq!(c.bitrate_mbps, 100);
        assert_eq!(c.audio_gain_db, 24.0);
    }

    #[test]
    fn size_estimate_is_sane() {
        // 100 Mbps selama 60 detik ≈ 752 MB
        let mb = estimated_size_mb(&cfg(100), 60.0);
        assert!((740.0..765.0).contains(&mb), "dapat {mb}");
    }

    #[test]
    fn validate_rejects_zero() {
        let bad = VideoConfig {
            mode: VideoMode {
                width: 0,
                height: 720,
                fps: 30,
                codec: VideoCodec::H264,
                max_bitrate_mbps: 10,
            },
            bitrate_mbps: 8,
            audio_gain_db: 0.0,
        };
        assert!(matches!(validate(&bad), Err(CameraError::OutOfRange(_))));
        assert!(validate(&cfg(10)).is_ok());
    }

    #[test]
    fn image_format_roundtrip() {
        for f in ImageFormat::all() {
            assert_eq!(ImageFormat::parse(f.name()), Some(*f));
            assert_eq!(ImageFormat::parse(f.extension()), Some(*f));
            assert!(!f.mime().is_empty());
        }
        assert_eq!(ImageFormat::parse("ngawur"), None);
    }

    #[test]
    fn encode_jpeg_png_bmp_ppm_all_valid() {
        let frame = test_frame(64, 48, 0);
        let jpeg = encode_image(&frame, ImageFormat::Jpeg, 85).unwrap();
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8]);
        assert_eq!(&jpeg[jpeg.len() - 2..], &[0xFF, 0xD9]);

        let png = encode_image(&frame, ImageFormat::Png, 85).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");

        let bmp = encode_image(&frame, ImageFormat::Bmp, 85).unwrap();
        assert_eq!(&bmp[..2], b"BM");

        let ppm = encode_image(&frame, ImageFormat::Ppm, 85).unwrap();
        assert!(ppm.starts_with(b"P6\n64 48\n255\n"));
        assert_eq!(ppm.len(), "P6\n64 48\n255\n".len() + 64 * 48 * 3);

        // Decode balik lewat image crate: dimensi harus sama.
        for (bytes, fmt) in [
            (&jpeg, image::ImageFormat::Jpeg),
            (&png, image::ImageFormat::Png),
            (&bmp, image::ImageFormat::Bmp),
        ] {
            let decoded = image::load_from_memory_with_format(bytes, fmt).unwrap();
            assert_eq!((decoded.width(), decoded.height()), (64, 48));
        }
    }

    #[test]
    fn encode_rejects_invalid_frame() {
        let bad = Frame {
            width: 2,
            height: 2,
            pixels: vec![0; 3],
        };
        assert!(matches!(
            encode_image(&bad, ImageFormat::Png, 80),
            Err(CameraError::OutOfRange(_))
        ));
    }

    #[test]
    fn credit_metadata_roundtrip_all_image_formats() {
        let frame = test_frame(48, 32, 0);
        let credit = "Kredit Uji - bukan kredit aplikasi";
        for fmt in ImageFormat::all() {
            let bytes = encode_image_with_credit(&frame, *fmt, 80, credit).unwrap();
            assert_eq!(
                read_credit(&bytes).as_deref(),
                Some(credit),
                "format {:?} harus menyimpan kredit",
                fmt
            );
            // Gambar tetap bisa didekode setelah metadata ditanam.
            if *fmt != ImageFormat::Ppm {
                let decoded = image::load_from_memory(&bytes).expect("decode setelah embed");
                assert_eq!((decoded.width(), decoded.height()), (48, 32));
            }
        }
    }

    #[test]
    fn read_credit_none_when_absent() {
        let frame = test_frame(32, 32, 0);
        let bytes = encode_image(&frame, ImageFormat::Png, 80).unwrap();
        assert_eq!(read_credit(&bytes), None);
        assert_eq!(read_credit(b""), None);
        assert_eq!(read_credit(b"bukan gambar"), None);
    }

    #[test]
    fn crc32_known_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn avi_writer_produces_readable_mjpeg_video() {
        let dir = tmp_dir("avi");
        let path = dir.join("uji.avi");
        let credit = "Kredit Uji - bukan kredit aplikasi";
        let mut cam = TestPatternCamera::new().with_size(64, 48);
        let mut writer = start_video(&path, 64, 48, 10, 4, credit, VideoEngine::Avi).unwrap();
        assert_eq!(writer.engine(), "avi-mjpeg");
        for _ in 0..6 {
            writer.write_frame(&cam.capture_frame().unwrap()).unwrap();
        }
        let out = writer.finish().unwrap();
        assert_eq!(out.frames, 6);
        assert_eq!(out.path, path);
        assert!(out.bytes > 1000);
        let bytes = fs::read(&path).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"AVI ");
        assert!(bytes.windows(4).any(|w| w == b"MJPG"));
        assert!(bytes.windows(4).any(|w| w == b"idx1"));
        assert_eq!(read_credit(&bytes).as_deref(), Some(credit));

        // Bila ffprobe tersedia, buktikan jumlah frame & dimensi terbaca.
        if Command::new("ffprobe")
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            let out = Command::new("ffprobe")
                .args([
                    "-v",
                    "error",
                    "-count_frames",
                    "-select_streams",
                    "v:0",
                    "-show_entries",
                    "stream=codec_name,width,height,nb_read_frames",
                    "-of",
                    "csv=p=0",
                ])
                .arg(&path)
                .output()
                .unwrap();
            let info = String::from_utf8_lossy(&out.stdout);
            assert!(info.contains("mjpeg"), "ffprobe: {info}");
            assert!(info.contains("64,48,6"), "ffprobe: {info}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn avi_rejects_wrong_frame_size() {
        let dir = tmp_dir("avi-bad");
        let path = dir.join("uji.avi");
        let mut writer = start_video(&path, 64, 48, 10, 4, "kredit", VideoEngine::Avi).unwrap();
        let wrong = test_frame(32, 32, 0);
        assert!(matches!(
            writer.write_frame(&wrong),
            Err(CameraError::OutOfRange(_))
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ffmpeg_writer_produces_mp4_with_credit_when_available() {
        if !ffmpeg_available() {
            eprintln!("ffmpeg tidak tersedia, test dilewati");
            return;
        }
        let dir = tmp_dir("mp4");
        let path = dir.join("uji.mp4");
        let credit = "Kredit Uji - bukan kredit aplikasi";
        let mut cam = TestPatternCamera::new().with_size(64, 48);
        let mut writer = start_video(&path, 64, 48, 10, 4, credit, VideoEngine::Ffmpeg).unwrap();
        for _ in 0..8 {
            writer.write_frame(&cam.capture_frame().unwrap()).unwrap();
        }
        let out = writer.finish().unwrap();
        assert_eq!(out.engine, "ffmpeg");
        assert_eq!(out.frames, 8);
        let bytes = fs::read(&path).unwrap();
        assert!(bytes.len() > 500);
        assert!(
            bytes.windows(4).any(|w| w == b"ftyp"),
            "MP4 harus punya ftyp"
        );
        assert_eq!(read_credit(&bytes).as_deref(), Some(credit));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_engine_auto_matches_ffmpeg_availability() {
        let e = resolve_engine(VideoEngine::Auto);
        if ffmpeg_available() {
            assert_eq!(e, VideoEngine::Ffmpeg);
        } else {
            assert_eq!(e, VideoEngine::Avi);
        }
        assert_eq!(resolve_engine(VideoEngine::Avi), VideoEngine::Avi);
        assert_eq!(VideoEngine::parse("avi"), Some(VideoEngine::Avi));
        assert_eq!(VideoEngine::parse("auto"), Some(VideoEngine::Auto));
        assert_eq!(VideoEngine::parse("ngawur"), None);
    }

    #[test]
    fn decode_image_roundtrip_all_formats() {
        let frame = test_frame(32, 24, 7);
        for format in ImageFormat::all() {
            let bytes = encode_image(&frame, *format, 90).unwrap();
            let back = decode_image(&bytes).unwrap();
            assert_eq!(back.width, 32, "format {}", format.name());
            assert_eq!(back.height, 24, "format {}", format.name());
            assert_eq!(back.pixels.len(), 32 * 24 * 4);
        }
        assert!(decode_image(&[]).is_err());
        assert!(decode_image(b"bukan gambar").is_err());
    }

    #[test]
    fn append_credit_box_is_readable_and_ignored_by_mp4_length() {
        let dir = tmp_dir("kredit-box");
        let path = dir.join("klip.mp4");
        // Simulasi file video: kotak ftyp + mdat.
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&16u32.to_be_bytes());
        bytes.extend_from_slice(b"ftypisom\x00\x00\x00\x00");
        bytes.extend_from_slice(&12u32.to_be_bytes());
        bytes.extend_from_slice(b"mdatdata");
        let before_len = bytes.len();
        fs::write(&path, &bytes).unwrap();

        let credit = "Kamera Pro - dibuat oleh Rann (github.com/RannD101)";
        let added = append_credit_box(&path, credit).unwrap();
        assert!(added > 20);

        let after = fs::read(&path).unwrap();
        assert_eq!(after.len(), before_len + added as usize);
        assert_eq!(&after[..before_len], &bytes[..]);
        // Kotak diawali ukuran big-endian lalu jenis "KMPR".
        let box_len = u32::from_be_bytes([
            after[before_len],
            after[before_len + 1],
            after[before_len + 2],
            after[before_len + 3],
        ]) as usize;
        assert_eq!(box_len, added as usize);
        assert_eq!(&after[before_len + 4..before_len + 8], b"KMPR");
        // read_credit menemukan kredit di akhir file.
        assert_eq!(read_credit(&after).as_deref(), Some(credit));
        // Kredit lama tetap terbaca bila ada dua kotak (kredit pertama diambil).
        append_credit_box(&path, credit).unwrap();
        let twice = fs::read(&path).unwrap();
        assert_eq!(read_credit(&twice).as_deref(), Some(credit));
        let _ = fs::remove_dir_all(&dir);
    }
}
