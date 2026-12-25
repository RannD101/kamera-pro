//! HAL (Hardware Abstraction Layer) kamera.
//!
//! Setiap platform (Android Camera2, iOS AVFoundation, Windows Media
//! Foundation, Linux V4L2/PipeWire, Web getUserMedia) mengimplementasikan
//! trait [`CameraDevice`] yang sama. Core dan UI tidak pernah tahu
//! platform apa yang sedang berjalan — mereka hanya membaca
//! [`Capabilities`] lalu menampilkan kontrol yang benar-benar didukung.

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
    /// Kegagalan dari API platform; pesan asli diteruskan apa adanya.
    Platform(String),
}

impl fmt::Display for CameraError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(what) => write!(f, "tidak didukung perangkat ini: {what}"),
            Self::OutOfRange(what) => write!(f, "nilai di luar rentang: {what}"),
            Self::PermissionDenied => write!(f, "izin kamera ditolak"),
            Self::Platform(msg) => write!(f, "error platform: {msg}"),
        }
    }
}

impl std::error::Error for CameraError {}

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
}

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

/// Kontrak yang wajib diimplementasikan setiap platform.
/// Implementasi nyata ada di `platforms/*`; di sini juga ada
/// [`MockCamera`] untuk demo desktop dan unit test.
pub trait CameraDevice: Send {
    fn capabilities(&self) -> &Capabilities;
    fn start_preview(&mut self, cfg: PreviewConfig) -> Result<()>;
    fn stop_preview(&mut self);
    fn set_iso(&mut self, iso: u32) -> Result<()>;
    fn set_shutter_secs(&mut self, secs: f32) -> Result<()>;
    fn set_white_balance_kelvin(&mut self, kelvin: u32) -> Result<()>;
    /// Jarak fokus ternormalisasi 0.0 (makro) ..= 1.0 (tak hingga).
    fn set_focus(&mut self, distance: f32) -> Result<()>;
    fn capture_photo(&mut self, cfg: PhotoConfig) -> Result<Photo>;
    fn start_recording(&mut self, cfg: VideoConfig) -> Result<()>;
    /// Mengembalikan path file video hasil rekaman.
    fn stop_recording(&mut self) -> Result<String>;
}

/// Kamera palsu berkemampuan flagship, untuk demo & test tanpa hardware.
pub struct MockCamera {
    caps: Capabilities,
    previewing: bool,
    recording: bool,
}

impl MockCamera {
    pub fn flagship() -> Self {
        Self {
            caps: Capabilities {
                manual_iso: Some(50..=6400),
                manual_shutter_secs: Some(1.0 / 8000.0..=30.0),
                manual_white_balance: true,
                manual_focus: true,
                raw_capture: true,
                max_photo_mp: 50.0,
                video_modes: vec![
                    VideoMode { width: 3840, height: 2160, fps: 60, codec: VideoCodec::H265, max_bitrate_mbps: 100 },
                    VideoMode { width: 1920, height: 1080, fps: 240, codec: VideoCodec::H264, max_bitrate_mbps: 80 },
                ],
                lenses: vec![
                    LensInfo { id: "uw".into(), kind: LensKind::Ultrawide, focal_mm: 13.0, max_aperture: 2.2 },
                    LensInfo { id: "wide".into(), kind: LensKind::Wide, focal_mm: 24.0, max_aperture: 1.8 },
                    LensInfo { id: "tele".into(), kind: LensKind::Tele, focal_mm: 72.0, max_aperture: 2.8 },
                    LensInfo { id: "front".into(), kind: LensKind::Front, focal_mm: 26.0, max_aperture: 2.0 },
                ],
                stabilization: true,
                flash: true,
            },
            previewing: false,
            recording: false,
        }
    }
}

impl CameraDevice for MockCamera {
    fn capabilities(&self) -> &Capabilities {
        &self.caps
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

    fn capture_photo(&mut self, cfg: PhotoConfig) -> Result<Photo> {
        if matches!(cfg.format, PhotoFormat::RawDng | PhotoFormat::JpegPlusRaw)
            && !self.caps.raw_capture
        {
            return Err(CameraError::Unsupported("raw"));
        }
        Ok(Photo { bytes: Vec::new(), format: cfg.format, width: 8064, height: 6048 })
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
