//! HAL (Hardware Abstraction Layer) kamera.
//!
//! Setiap platform mengimplementasikan trait [`CameraDevice`] yang sama:
//! Linux V4L2, macOS/iOS AVFoundation, dan Windows Media Foundation lewat
//! crate `camera-native` (nokhwa); Android Camera2 lewat `platforms/android`
//! (kerangka). Core dan UI tidak pernah tahu platform apa yang sedang
//! berjalan, mereka hanya membaca [`Capabilities`] lalu menampilkan kontrol
//! yang benar-benar didukung.
//!
//! Selain kamera fisik, HAL ini menyediakan [`TestPatternCamera`]:
//! sumber frame sintetis yang jalan di **semua** perangkat (termasuk
//! server tanpa kamera), sehingga setiap fitur pro tetap bisa dipakai,
//! diuji, dan didemokan di mana saja.

use std::fmt;
use std::ops::RangeInclusive;

pub type Result<T> = std::result::Result<T, CameraError>;

#[derive(Debug)]
pub enum CameraError {
    /// Fitur tidak didukung perangkat ini (mis. RAW di webcam lama).
    Unsupported(&'static str),
    /// Nilai di luar rentang kemampuan perangkat.
    OutOfRange(&'static str),
    /// Izin kamera ditolak pengguna.
    PermissionDenied,
    /// Tidak ada kamera fisik yang terdeteksi.
    NoCamera,
    /// Kegagalan dari API platform; pesan asli diteruskan apa adanya.
    Platform(String),
    /// Kegagalan baca/tulis file.
    Io(String),
}

impl fmt::Display for CameraError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(what) => write!(f, "tidak didukung perangkat ini: {what}"),
            Self::OutOfRange(what) => write!(f, "nilai di luar rentang: {what}"),
            Self::PermissionDenied => write!(f, "izin kamera ditolak"),
            Self::NoCamera => write!(f, "tidak ada kamera fisik yang terdeteksi"),
            Self::Platform(msg) => write!(f, "error platform: {msg}"),
            Self::Io(msg) => write!(f, "error file: {msg}"),
        }
    }
}

impl std::error::Error for CameraError {}

impl From<std::io::Error> for CameraError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}

// ---------------------------------------------------------------------------
// Frame
// ---------------------------------------------------------------------------

/// Satu frame gambar RGBA8 (4 byte per piksel, baris pertama = atas).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// RGBA8, panjang = `width * height * 4`.
    pub pixels: Vec<u8>,
}

impl Frame {
    /// Membuat frame dari piksel RGBA8 mentah. Piksel yang tidak sesuai
    /// ukuran dipotong/dipad supaya `pixels.len()` selalu tepat.
    pub fn new(width: u32, height: u32, mut pixels: Vec<u8>) -> Self {
        let expected = width as usize * height as usize * 4;
        pixels.resize(expected, 0);
        Self {
            width,
            height,
            pixels,
        }
    }

    pub fn filled(width: u32, height: u32, rgba: [u8; 4]) -> Self {
        let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
        for _ in 0..(width as usize * height as usize) {
            pixels.extend_from_slice(&rgba);
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    pub fn is_valid(&self) -> bool {
        self.width > 0
            && self.height > 0
            && self.pixels.len() == self.width as usize * self.height as usize * 4
    }

    #[inline]
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [0, 0, 0, 0];
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        [
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        ]
    }

    #[inline]
    pub fn set_pixel(&mut self, x: u32, y: u32, rgba: [u8; 4]) {
        if x >= self.width || y >= self.height {
            return;
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        self.pixels[i..i + 4].copy_from_slice(&rgba);
    }

    /// Salinan RGB8 (tanpa alpha) untuk encoder JPEG/PNG.
    pub fn to_rgb(&self) -> Vec<u8> {
        let mut rgb = Vec::with_capacity(self.width as usize * self.height as usize * 3);
        for chunk in self.pixels.chunks_exact(4) {
            rgb.extend_from_slice(&chunk[..3]);
        }
        rgb
    }

    /// Kecerahan (Rec.601) tiap piksel, 0..=255.
    pub fn luma(&self) -> Vec<u8> {
        self.pixels
            .chunks_exact(4)
            .map(|p| ((p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000) as u8)
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Deskripsi kamera
// ---------------------------------------------------------------------------

/// Identitas satu kamera yang ditemukan di perangkat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraDescriptor {
    pub id: String,
    pub name: String,
    /// Nama backend/lapisan platform, mis. `linux-v4l2` atau `synthetic`.
    pub backend: String,
    /// Indeks perangkat saat dibuka (urutan dari `enumerate`).
    pub index: usize,
}

impl CameraDescriptor {
    pub fn synthetic() -> Self {
        Self {
            id: "synthetic".into(),
            name: "Kamera Uji (tanpa hardware)".into(),
            backend: "synthetic".into(),
            index: 0,
        }
    }
}

// ---------------------------------------------------------------------------
// Kemampuan perangkat
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LensKind {
    Ultrawide,
    Wide,
    Tele,
    Front,
}

#[derive(Debug, Clone)]
pub struct LensInfo {
    pub id: String,
    pub kind: LensKind,
    /// Focal length ekuivalen 35mm, mis. 24.0 untuk wide umum.
    pub focal_mm: f32,
    pub max_aperture: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoCodec {
    H264,
    H265,
    Av1,
}

#[derive(Debug, Clone)]
pub struct VideoMode {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub codec: VideoCodec,
    pub max_bitrate_mbps: u32,
}

/// Kemampuan nyata satu perangkat. UI dibangun dari data ini:
/// kontrol yang `None`/`false` tidak ditampilkan sama sekali.
#[derive(Debug, Clone)]
pub struct Capabilities {
    pub manual_iso: Option<RangeInclusive<u32>>,
    /// Shutter speed dalam detik, mis. 1/8000 ..= 30.0
    pub manual_shutter_secs: Option<RangeInclusive<f32>>,
    pub manual_white_balance: bool,
    pub manual_focus: bool,
    pub raw_capture: bool,
    pub max_photo_mp: f32,
    pub video_modes: Vec<VideoMode>,
    pub lenses: Vec<LensInfo>,
    pub stabilization: bool,
    pub flash: bool,
}

impl Capabilities {
    /// Perangkat paling dasar (webcam lama / browser): semua manual mati.
    pub fn basic() -> Self {
        Self {
            manual_iso: None,
            manual_shutter_secs: None,
            manual_white_balance: false,
            manual_focus: false,
            raw_capture: false,
            max_photo_mp: 2.0,
            video_modes: vec![VideoMode {
                width: 1280,
                height: 720,
                fps: 30,
                codec: VideoCodec::H264,
                max_bitrate_mbps: 10,
            }],
            lenses: vec![LensInfo {
                id: "0".into(),
                kind: LensKind::Wide,
                focal_mm: 28.0,
                max_aperture: 2.8,
            }],
            stabilization: false,
            flash: false,
        }
    }

    /// Kemampuan kamera flagship tiruan (untuk demo & unit test).
    pub fn flagship() -> Self {
        Self {
            manual_iso: Some(50..=6400),
            manual_shutter_secs: Some(1.0 / 8000.0..=30.0),
            manual_white_balance: true,
            manual_focus: true,
            raw_capture: true,
            max_photo_mp: 50.0,
            video_modes: vec![
                VideoMode {
                    width: 3840,
                    height: 2160,
                    fps: 60,
                    codec: VideoCodec::H265,
                    max_bitrate_mbps: 100,
                },
                VideoMode {
                    width: 1920,
                    height: 1080,
                    fps: 240,
                    codec: VideoCodec::H264,
                    max_bitrate_mbps: 80,
                },
            ],
            lenses: vec![
                LensInfo {
                    id: "uw".into(),
                    kind: LensKind::Ultrawide,
                    focal_mm: 13.0,
                    max_aperture: 2.2,
                },
                LensInfo {
                    id: "wide".into(),
                    kind: LensKind::Wide,
                    focal_mm: 24.0,
                    max_aperture: 1.8,
                },
                LensInfo {
                    id: "tele".into(),
                    kind: LensKind::Tele,
                    focal_mm: 72.0,
                    max_aperture: 2.8,
                },
                LensInfo {
                    id: "front".into(),
                    kind: LensKind::Front,
                    focal_mm: 26.0,
                    max_aperture: 2.0,
                },
            ],
            stabilization: true,
            flash: true,
        }
    }

    /// Kemampuan sumber uji sintetis: menengah, supaya semua fitur pro
    /// (manual ISO/shutter/WB/fokus, RAW, burst, timelapse, video) bisa
    /// digunakan di perangkat apa pun, bahkan tanpa kamera fisik.
    pub fn synthetic() -> Self {
        Self {
            manual_iso: Some(100..=3200),
            manual_shutter_secs: Some(1.0 / 4000.0..=1.0),
            manual_white_balance: true,
            manual_focus: true,
            raw_capture: true,
            max_photo_mp: 12.0,
            video_modes: vec![
                VideoMode {
                    width: 1920,
                    height: 1080,
                    fps: 30,
                    codec: VideoCodec::H264,
                    max_bitrate_mbps: 20,
                },
                VideoMode {
                    width: 1280,
                    height: 720,
                    fps: 30,
                    codec: VideoCodec::H264,
                    max_bitrate_mbps: 10,
                },
            ],
            lenses: vec![LensInfo {
                id: "synthetic".into(),
                kind: LensKind::Wide,
                focal_mm: 28.0,
                max_aperture: 2.8,
            }],
            stabilization: false,
            flash: false,
        }
    }
}

// ---------------------------------------------------------------------------
// Konfigurasi capture
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct PreviewConfig {
    pub width: u32,
    pub height: u32,
    pub lens_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhotoFormat {
    Jpeg,
    Heif,
    RawDng,
    JpegPlusRaw,
}

#[derive(Debug, Clone)]
pub struct PhotoConfig {
    pub format: PhotoFormat,
    /// Kualitas JPEG/HEIF 1..=100 (diabaikan untuk RAW murni).
    pub quality: u8,
}

#[derive(Debug, Clone)]
pub struct Photo {
    pub bytes: Vec<u8>,
    pub format: PhotoFormat,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone)]
pub struct VideoConfig {
    pub mode: VideoMode,
    pub bitrate_mbps: u32,
    pub audio_gain_db: f32,
}

// ---------------------------------------------------------------------------
// Trait utama
// ---------------------------------------------------------------------------

/// Kontrak yang wajib diimplementasikan setiap platform.
/// Implementasi nyata ada di `platforms/*` dan `camera-native`;
/// [`MockCamera`] dan [`TestPatternCamera`] tersedia untuk test/demo.
///
/// Catatan: trait ini sengaja tidak mewajibkan `Send`, karena backend kamera
/// asli (mis. `nokhwa` di atas V4L2) memegang handle platform yang terikat
/// ke thread pembuatnya. Pipeline berjalan di satu thread per kamera.
pub trait CameraDevice {
    fn capabilities(&self) -> &Capabilities;
    fn descriptor(&self) -> &CameraDescriptor;

    fn start_preview(&mut self, cfg: PreviewConfig) -> Result<()>;
    fn stop_preview(&mut self);

    fn set_iso(&mut self, _iso: u32) -> Result<()> {
        Err(CameraError::Unsupported("manual iso"))
    }

    fn set_shutter_secs(&mut self, _secs: f32) -> Result<()> {
        Err(CameraError::Unsupported("manual shutter"))
    }

    fn set_white_balance_kelvin(&mut self, _kelvin: u32) -> Result<()> {
        Err(CameraError::Unsupported("manual white balance"))
    }

    /// Jarak fokus ternormalisasi 0.0 (makro) ..= 1.0 (tak hingga).
    fn set_focus(&mut self, _distance: f32) -> Result<()> {
        Err(CameraError::Unsupported("manual focus"))
    }

    /// Exposure compensation dalam EV, -4.0 ..= 4.0.
    fn set_exposure_comp(&mut self, _ev: f32) -> Result<()> {
        Err(CameraError::Unsupported("exposure compensation"))
    }

    /// Ambil satu frame RGBA8 dari kamera (atau dari sumber sintetis).
    fn capture_frame(&mut self) -> Result<Frame>;

    /// Ambil foto siap pakai; implementasi default membungkus
    /// [`CameraDevice::capture_frame`] sebagai data mentah RGBA.
    fn capture_photo(&mut self, cfg: PhotoConfig) -> Result<Photo> {
        let frame = self.capture_frame()?;
        Ok(Photo {
            width: frame.width,
            height: frame.height,
            bytes: frame.pixels,
            format: cfg.format,
        })
    }

    fn start_recording(&mut self, _cfg: VideoConfig) -> Result<()> {
        Err(CameraError::Unsupported("video"))
    }

    /// Mengembalikan path file video hasil rekaman.
    fn stop_recording(&mut self) -> Result<String> {
        Err(CameraError::Unsupported("video"))
    }
}

// ---------------------------------------------------------------------------
// MockCamera: kamera flagship tiruan, untuk unit test cepat
// ---------------------------------------------------------------------------

/// Kamera palsu berkemampuan flagship, untuk demo & test tanpa hardware.
pub struct MockCamera {
    caps: Capabilities,
    desc: CameraDescriptor,
    previewing: bool,
    recording: bool,
    frame_counter: u32,
}

impl MockCamera {
    pub fn flagship() -> Self {
        Self {
            caps: Capabilities::flagship(),
            desc: CameraDescriptor {
                id: "mock-flagship".into(),
                name: "Mock Flagship".into(),
                backend: "mock".into(),
                index: 0,
            },
            previewing: false,
            recording: false,
            frame_counter: 0,
        }
    }
}

impl CameraDevice for MockCamera {
    fn capabilities(&self) -> &Capabilities {
        &self.caps
    }

    fn descriptor(&self) -> &CameraDescriptor {
        &self.desc
    }

    fn start_preview(&mut self, _cfg: PreviewConfig) -> Result<()> {
        self.previewing = true;
        Ok(())
    }

    fn stop_preview(&mut self) {
        self.previewing = false;
    }

    fn set_iso(&mut self, iso: u32) -> Result<()> {
        match &self.caps.manual_iso {
            Some(range) if range.contains(&iso) => Ok(()),
            Some(_) => Err(CameraError::OutOfRange("iso")),
            None => Err(CameraError::Unsupported("manual iso")),
        }
    }

    fn set_shutter_secs(&mut self, secs: f32) -> Result<()> {
        match &self.caps.manual_shutter_secs {
            Some(range) if range.contains(&secs) => Ok(()),
            Some(_) => Err(CameraError::OutOfRange("shutter")),
            None => Err(CameraError::Unsupported("manual shutter")),
        }
    }

    fn set_white_balance_kelvin(&mut self, _kelvin: u32) -> Result<()> {
        if self.caps.manual_white_balance {
            Ok(())
        } else {
            Err(CameraError::Unsupported("manual white balance"))
        }
    }

    fn set_focus(&mut self, _distance: f32) -> Result<()> {
        if self.caps.manual_focus {
            Ok(())
        } else {
            Err(CameraError::Unsupported("manual focus"))
        }
    }

    fn set_exposure_comp(&mut self, ev: f32) -> Result<()> {
        if (-4.0..=4.0).contains(&ev) {
            Ok(())
        } else {
            Err(CameraError::OutOfRange("exposure compensation"))
        }
    }

    fn capture_frame(&mut self) -> Result<Frame> {
        self.frame_counter = self.frame_counter.wrapping_add(1);
        Ok(Frame::filled(
            64,
            48,
            [self.frame_counter as u8, 128, 255, 255],
        ))
    }

    fn start_recording(&mut self, _cfg: VideoConfig) -> Result<()> {
        self.recording = true;
        Ok(())
    }

    fn stop_recording(&mut self) -> Result<String> {
        self.recording = false;
        Ok("mock-video.mp4".into())
    }
}

// ---------------------------------------------------------------------------
// TestPatternCamera: sumber frame sintetis untuk semua perangkat
// ---------------------------------------------------------------------------

/// Kamera sintetis yang menghasilkan pola uji (color bar + gradien +
/// penanda frame bergerak). Dipakai bila perangkat tidak punya kamera,
/// izin ditolak, atau untuk pengujian otomatis di server/CI.
///
/// Setting manual (ISO, shutter, EV, WB, fokus) benar-benar memengaruhi
/// gambar yang dihasilkan, sehingga setiap fitur pro bisa dibuktikan
/// tanpa hardware.
pub struct TestPatternCamera {
    caps: Capabilities,
    desc: CameraDescriptor,
    width: u32,
    height: u32,
    iso: u32,
    shutter_secs: f32,
    wb_kelvin: u32,
    focus: f32,
    ev: f32,
    frames_taken: u32,
    previewing: bool,
    recording: bool,
}

impl TestPatternCamera {
    /// Ukuran default 1280x720; semua kontrol manual tersedia.
    pub fn new() -> Self {
        Self {
            caps: Capabilities::synthetic(),
            desc: CameraDescriptor::synthetic(),
            width: 1280,
            height: 720,
            iso: 100,
            shutter_secs: 1.0 / 60.0,
            wb_kelvin: 5500,
            focus: 0.5,
            ev: 0.0,
            frames_taken: 0,
            previewing: false,
            recording: false,
        }
    }

    pub fn with_size(mut self, width: u32, height: u32) -> Self {
        self.width = width.max(16);
        self.height = height.max(16);
        self
    }

    pub fn frames_taken(&self) -> u32 {
        self.frames_taken
    }

    /// Faktor kecerahan dari kombinasi ISO/shutter/EV.
    fn exposure_factor(&self) -> f32 {
        let base = (self.iso as f32 / 100.0).clamp(0.25, 32.0)
            * (self.shutter_secs * 60.0).clamp(0.05, 8.0)
            * 2f32.powf(self.ev);
        base.clamp(0.15, 4.0)
    }

    /// Pergeseran warna dari suhu white balance (Kelvin):
    /// hangat (< 5500K) menambah merah, dingin (> 5500K) menambah biru.
    fn wb_shift(&self) -> (f32, f32) {
        let t = ((self.wb_kelvin as f32 - 5500.0) / 1500.0).clamp(-1.0, 1.0);
        (1.0 - t * 0.20, 1.0 + t * 0.20)
    }

    fn render(&self) -> Frame {
        let (w, h) = (self.width, self.height);
        let mut frame = Frame::filled(w, h, [0, 0, 0, 255]);
        let exposure = self.exposure_factor();
        let (r_mul, b_mul) = self.wb_shift();

        // 8 color bar di bagian atas (75% tinggi), gradien abu-abu di bawah.
        let bars: [[u8; 3]; 8] = [
            [255, 255, 255],
            [255, 255, 0],
            [0, 255, 255],
            [0, 255, 0],
            [255, 0, 255],
            [255, 0, 0],
            [0, 0, 255],
            [0, 0, 0],
        ];
        let bar_height = (h as f32 * 0.75) as u32;
        let bar_width = (w as f32 / 8.0).ceil() as u32;

        // Kotak fokus bergerak: makin tinggi `focus` makin kecil kotaknya
        // (0.0 = makro besar, 1.0 = tak hingga kecil).
        let box_size = ((1.0 - self.focus.clamp(0.0, 1.0)) * (h as f32 * 0.35) + 8.0) as u32;
        let step = self.frames_taken % 8;
        let box_x = (w / 10) + step * (w / 16).max(1);
        let box_y = h / 2;

        for y in 0..h {
            for x in 0..w {
                let rgb = if y < bar_height {
                    bars[((x / bar_width.max(1)) as usize).min(7)]
                } else {
                    let t = ((x * 255) / w.max(1)) as u8;
                    [t, t, t]
                };

                // Penanda kotak fokus (putih penuh, tidak ikut exposure).
                let in_box =
                    x >= box_x && x < box_x + box_size && y >= box_y && y < box_y + box_size;
                let in_border = in_box
                    && (x < box_x + 3
                        || x >= box_x + box_size.saturating_sub(3)
                        || y < box_y + 3
                        || y >= box_y + box_size.saturating_sub(3));

                if in_border {
                    frame.set_pixel(x, y, [255, 255, 255, 255]);
                } else {
                    frame.set_pixel(
                        x,
                        y,
                        [
                            (rgb[0] as f32 * exposure * r_mul).clamp(0.0, 255.0) as u8,
                            (rgb[1] as f32 * exposure).clamp(0.0, 255.0) as u8,
                            (rgb[2] as f32 * exposure * b_mul).clamp(0.0, 255.0) as u8,
                            255,
                        ],
                    );
                }
            }
        }
        frame
    }
}

impl Default for TestPatternCamera {
    fn default() -> Self {
        Self::new()
    }
}

impl CameraDevice for TestPatternCamera {
    fn capabilities(&self) -> &Capabilities {
        &self.caps
    }

    fn descriptor(&self) -> &CameraDescriptor {
        &self.desc
    }

    fn start_preview(&mut self, cfg: PreviewConfig) -> Result<()> {
        if cfg.width > 0 && cfg.height > 0 {
            self.width = cfg.width;
            self.height = cfg.height;
        }
        self.previewing = true;
        Ok(())
    }

    fn stop_preview(&mut self) {
        self.previewing = false;
    }

    fn set_iso(&mut self, iso: u32) -> Result<()> {
        match &self.caps.manual_iso {
            Some(range) if range.contains(&iso) => {
                self.iso = iso;
                Ok(())
            }
            Some(_) => Err(CameraError::OutOfRange("iso")),
            None => Err(CameraError::Unsupported("manual iso")),
        }
    }

    fn set_shutter_secs(&mut self, secs: f32) -> Result<()> {
        match &self.caps.manual_shutter_secs {
            Some(range) if range.contains(&secs) => {
                self.shutter_secs = secs;
                Ok(())
            }
            Some(_) => Err(CameraError::OutOfRange("shutter")),
            None => Err(CameraError::Unsupported("manual shutter")),
        }
    }

    fn set_white_balance_kelvin(&mut self, kelvin: u32) -> Result<()> {
        if !self.caps.manual_white_balance {
            return Err(CameraError::Unsupported("manual white balance"));
        }
        if !(2000..=10000).contains(&kelvin) {
            return Err(CameraError::OutOfRange("white balance"));
        }
        self.wb_kelvin = kelvin;
        Ok(())
    }

    fn set_focus(&mut self, distance: f32) -> Result<()> {
        if !self.caps.manual_focus {
            return Err(CameraError::Unsupported("manual focus"));
        }
        if !(0.0..=1.0).contains(&distance) {
            return Err(CameraError::OutOfRange("focus"));
        }
        self.focus = distance;
        Ok(())
    }

    fn set_exposure_comp(&mut self, ev: f32) -> Result<()> {
        if !(-4.0..=4.0).contains(&ev) {
            return Err(CameraError::OutOfRange("exposure compensation"));
        }
        self.ev = ev;
        Ok(())
    }

    fn capture_frame(&mut self) -> Result<Frame> {
        let frame = self.render();
        self.frames_taken = self.frames_taken.wrapping_add(1);
        Ok(frame)
    }

    fn start_recording(&mut self, _cfg: VideoConfig) -> Result<()> {
        self.recording = true;
        Ok(())
    }

    fn stop_recording(&mut self) -> Result<String> {
        self.recording = false;
        Ok("test-pattern.mp4".into())
    }
}

// ---------------------------------------------------------------------------
// Test
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_pixel_roundtrip() {
        let mut f = Frame::filled(4, 3, [1, 2, 3, 255]);
        assert!(f.is_valid());
        f.set_pixel(2, 1, [9, 8, 7, 255]);
        assert_eq!(f.pixel(2, 1), [9, 8, 7, 255]);
        assert_eq!(f.pixel(0, 0), [1, 2, 3, 255]);
        assert_eq!(f.pixel(99, 99), [0, 0, 0, 0]);
        assert_eq!(f.to_rgb().len(), 4 * 3 * 3);
    }

    #[test]
    fn frame_luma_is_rec601() {
        let f = Frame::new(2, 1, vec![255, 255, 255, 255, 0, 0, 0, 255]);
        assert_eq!(f.luma(), vec![255, 0]);
    }

    #[test]
    fn frame_new_pads_mismatched_pixels() {
        let f = Frame::new(2, 2, vec![1, 2, 3, 4]);
        assert_eq!(f.pixels.len(), 16);
    }

    #[test]
    fn test_pattern_frames_change_each_capture() {
        let mut cam = TestPatternCamera::new().with_size(160, 90);
        let a = cam.capture_frame().unwrap();
        let b = cam.capture_frame().unwrap();
        assert_eq!(a.width, 160);
        assert_eq!(a.height, 90);
        assert!(a.is_valid());
        assert_ne!(a, b, "penanda frame bergerak tiap capture");
        assert_eq!(cam.frames_taken(), 2);
    }

    #[test]
    fn test_pattern_manual_settings_change_pixels() {
        let mut cam = TestPatternCamera::new().with_size(160, 90);
        let base = cam.capture_frame().unwrap();

        let mut bright = TestPatternCamera::new().with_size(160, 90);
        bright.set_iso(3200).unwrap();
        bright.set_exposure_comp(2.0).unwrap();
        let bright_frame = bright.capture_frame().unwrap();
        assert_ne!(base, bright_frame);

        let mut close = TestPatternCamera::new().with_size(160, 90);
        close.set_focus(0.0).unwrap();
        let close_frame = close.capture_frame().unwrap();
        assert_ne!(base, close_frame);
    }

    #[test]
    fn test_pattern_rejects_out_of_range() {
        let mut cam = TestPatternCamera::new();
        assert!(matches!(cam.set_iso(10), Err(CameraError::OutOfRange(_))));
        assert!(matches!(cam.set_iso(6400), Err(CameraError::OutOfRange(_))));
        assert!(matches!(
            cam.set_focus(2.0),
            Err(CameraError::OutOfRange(_))
        ));
        assert!(matches!(
            cam.set_white_balance_kelvin(100),
            Err(CameraError::OutOfRange(_))
        ));
        assert!(matches!(
            cam.set_exposure_comp(9.0),
            Err(CameraError::OutOfRange(_))
        ));
        assert!(cam.set_iso(800).is_ok());
        assert!(cam.set_focus(1.0).is_ok());
    }

    #[test]
    fn mock_camera_still_validates() {
        let mut cam = MockCamera::flagship();
        assert!(cam.set_iso(100).is_ok());
        assert!(cam.set_iso(99_999).is_err());
        let f = cam.capture_frame().unwrap();
        assert!(f.is_valid());
        assert_eq!(cam.descriptor().backend, "mock");
    }
}
