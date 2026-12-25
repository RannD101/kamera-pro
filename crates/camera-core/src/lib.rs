//! Logika inti aplikasi: mode, setting, dan validasi terhadap
//! kemampuan perangkat. Murni Rust, tanpa dependensi platform.

pub mod credit;

use camera_hal::{Capabilities, PhotoFormat};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Auto,
    Manual,
    Night,
    Portrait,
    Video,
    SlowMotion,
    Timelapse,
}

/// Setting yang dipilih pengguna. `None` = otomatis (kamera yang menentukan).
#[derive(Debug, Clone)]
pub struct Settings {
    pub mode: Mode,
    pub iso: Option<u32>,
    pub shutter_secs: Option<f32>,
    pub white_balance_kelvin: Option<u32>,
    pub focus_distance: Option<f32>,
    pub exposure_comp_ev: f32,
    pub photo_format: PhotoFormat,
    pub grid: GridKind,
    pub zebra: bool,
    pub focus_peaking: bool,
    pub histogram: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Auto,
            iso: None,
            shutter_secs: None,
            white_balance_kelvin: None,
            focus_distance: None,
            exposure_comp_ev: 0.0,
            photo_format: PhotoFormat::Jpeg,
            grid: GridKind::RuleOfThirds,
            zebra: false,
            focus_peaking: false,
            histogram: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridKind {
    Off,
    RuleOfThirds,
    GoldenRatio,
    Square,
}

/// Hasil penyesuaian setting ke kemampuan perangkat:
/// setting yang tidak didukung dimatikan, yang di luar rentang dijepit (clamp).
/// Inilah yang membuat satu aplikasi terasa benar di flagship maupun webcam lama.
pub fn adapt_to_capabilities(mut s: Settings, caps: &Capabilities) -> Settings {
    s.iso = match (&caps.manual_iso, s.iso) {
        (Some(range), Some(iso)) => Some(iso.clamp(*range.start(), *range.end())),
        _ => None,
    };
    s.shutter_secs = match (&caps.manual_shutter_secs, s.shutter_secs) {
        (Some(range), Some(secs)) => Some(secs.clamp(*range.start(), *range.end())),
        _ => None,
    };
    if !caps.manual_white_balance {
        s.white_balance_kelvin = None;
    }
    if !caps.manual_focus {
        s.focus_distance = None;
        s.focus_peaking = false;
    }
    if !caps.raw_capture
        && matches!(s.photo_format, PhotoFormat::RawDng | PhotoFormat::JpegPlusRaw)
    {
        s.photo_format = PhotoFormat::Jpeg;
    }
    // Mode Manual tanpa satu pun kontrol manual = kembali ke Auto.
    if s.mode == Mode::Manual
        && s.iso.is_none()
        && s.shutter_secs.is_none()
        && s.white_balance_kelvin.is_none()
        && s.focus_distance.is_none()
    {
        s.mode = Mode::Auto;
    }
    s
}

/// Preset pengguna: kombinasi setting bernama, mis. "Malam", "Produk", "Vlog".
/// Tahap 2: disimpan ke disk dengan serde.
#[derive(Debug, Clone)]
pub struct Preset {
    pub name: String,
    pub settings: Settings,
}

#[cfg(test)]
mod tests {
    use super::*;
    use camera_hal::MockCamera;
    use camera_hal::CameraDevice;

    #[test]
    fn flagship_keeps_manual_settings() {
        let cam = MockCamera::flagship();
        let s = Settings {
            mode: Mode::Manual,
            iso: Some(99_999), // di atas batas, harus dijepit ke 6400
            photo_format: PhotoFormat::RawDng,
            ..Default::default()
        };
        let adapted = adapt_to_capabilities(s, cam.capabilities());
        assert_eq!(adapted.iso, Some(6400));
        assert_eq!(adapted.photo_format, PhotoFormat::RawDng);
        assert_eq!(adapted.mode, Mode::Manual);
    }

    #[test]
    fn basic_device_drops_unsupported() {
        let caps = Capabilities::basic();
        let s = Settings {
            mode: Mode::Manual,
            iso: Some(800),
            photo_format: PhotoFormat::RawDng,
            focus_peaking: true,
            ..Default::default()
        };
        let adapted = adapt_to_capabilities(s, &caps);
        assert_eq!(adapted.iso, None);
        assert_eq!(adapted.photo_format, PhotoFormat::Jpeg);
        assert!(!adapted.focus_peaking);
        assert_eq!(adapted.mode, Mode::Auto);
    }
}
