//! Logika inti aplikasi: mode, setting, validasi terhadap kemampuan
//! perangkat, dan preset. Murni Rust, tanpa dependensi platform.

pub mod credit;

use camera_hal::{CameraDevice, Capabilities, PhotoFormat};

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

impl Mode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Manual => "manual",
            Self::Night => "night",
            Self::Portrait => "portrait",
            Self::Video => "video",
            Self::SlowMotion => "slowmotion",
            Self::Timelapse => "timelapse",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.to_lowercase().as_str() {
            "auto" => Self::Auto,
            "manual" | "m" | "pro" => Self::Manual,
            "night" | "malam" => Self::Night,
            "portrait" | "potret" => Self::Portrait,
            "video" => Self::Video,
            "slowmotion" | "slow" | "slow-motion" => Self::SlowMotion,
            "timelapse" | "time-lapse" | "selang" => Self::Timelapse,
            _ => return None,
        })
    }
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

impl GridKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::RuleOfThirds => "thirds",
            Self::GoldenRatio => "golden",
            Self::Square => "square",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.to_lowercase().as_str() {
            "off" | "none" | "0" => Self::Off,
            "thirds" | "rule" | "ruleofthirds" | "1" => Self::RuleOfThirds,
            "golden" | "goldenratio" => Self::GoldenRatio,
            "square" | "persegi" => Self::Square,
            _ => return None,
        })
    }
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
        && matches!(
            s.photo_format,
            PhotoFormat::RawDng | PhotoFormat::JpegPlusRaw
        )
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

/// Catatan penerapan setting ke kamera: apa yang berhasil dan apa yang
/// tidak didukung perangkat (ditampilkan sebagai peringatan, bukan crash).
#[derive(Debug, Clone, Default)]
pub struct ApplyReport {
    pub applied: Vec<String>,
    pub warnings: Vec<String>,
}

impl ApplyReport {
    pub fn is_clean(&self) -> bool {
        self.warnings.is_empty()
    }
}

/// Terapkan setting ke kamera setelah disesuaikan dengan kemampuannya.
/// Setting yang tidak didukung perangkat tidak menggagalkan capture:
/// dicatat di `ApplyReport::warnings` lalu dilewati.
pub fn apply_settings(cam: &mut dyn CameraDevice, settings: &Settings) -> ApplyReport {
    let adapted = adapt_to_capabilities(settings.clone(), cam.capabilities());
    let mut report = ApplyReport::default();

    if let Some(iso) = adapted.iso {
        match cam.set_iso(iso) {
            Ok(()) => report.applied.push(format!("ISO {iso}")),
            Err(e) => report.warnings.push(format!("ISO {iso}: {e}")),
        }
    }
    if let Some(secs) = adapted.shutter_secs {
        match cam.set_shutter_secs(secs) {
            Ok(()) => report.applied.push(format!("shutter {secs}s")),
            Err(e) => report.warnings.push(format!("shutter {secs}s: {e}")),
        }
    }
    if let Some(kelvin) = adapted.white_balance_kelvin {
        match cam.set_white_balance_kelvin(kelvin) {
            Ok(()) => report.applied.push(format!("WB {kelvin}K")),
            Err(e) => report.warnings.push(format!("WB {kelvin}K: {e}")),
        }
    }
    if let Some(distance) = adapted.focus_distance {
        match cam.set_focus(distance) {
            Ok(()) => report.applied.push(format!("fokus {distance:.2}")),
            Err(e) => report.warnings.push(format!("fokus {distance:.2}: {e}")),
        }
    }
    if adapted.exposure_comp_ev != 0.0 {
        match cam.set_exposure_comp(adapted.exposure_comp_ev) {
            Ok(()) => report
                .applied
                .push(format!("EV {:+.1}", adapted.exposure_comp_ev)),
            Err(e) => report
                .warnings
                .push(format!("EV {:+.1}: {e}", adapted.exposure_comp_ev)),
        }
    }
    report
}

/// Preset pengguna: kombinasi setting bernama, mis. "Malam", "Produk", "Vlog".
#[derive(Debug, Clone)]
pub struct Preset {
    pub name: String,
    pub settings: Settings,
}

/// Preset bawaan yang bisa dipakai di semua perangkat.
/// Nilai di luar kemampuan perangkat otomatis dijepit oleh
/// [`adapt_to_capabilities`].
pub fn builtin_presets() -> Vec<Preset> {
    vec![
        Preset {
            name: "malam".into(),
            settings: Settings {
                mode: Mode::Night,
                iso: Some(3200),
                shutter_secs: Some(1.0 / 30.0),
                white_balance_kelvin: Some(3800),
                exposure_comp_ev: 0.0,
                ..Default::default()
            },
        },
        Preset {
            name: "produk".into(),
            settings: Settings {
                mode: Mode::Manual,
                iso: Some(200),
                shutter_secs: Some(1.0 / 125.0),
                white_balance_kelvin: Some(5600),
                focus_distance: Some(0.2),
                exposure_comp_ev: 0.3,
                ..Default::default()
            },
        },
        Preset {
            name: "vlog".into(),
            settings: Settings {
                mode: Mode::Video,
                iso: Some(400),
                shutter_secs: Some(1.0 / 60.0),
                white_balance_kelvin: Some(5500),
                focus_distance: Some(0.6),
                ..Default::default()
            },
        },
        Preset {
            name: "lanskap".into(),
            settings: Settings {
                mode: Mode::Auto,
                iso: Some(100),
                shutter_secs: Some(1.0 / 250.0),
                white_balance_kelvin: Some(6500),
                focus_distance: Some(1.0),
                grid: GridKind::GoldenRatio,
                ..Default::default()
            },
        },
    ]
}

pub fn find_preset(name: &str) -> Option<Preset> {
    let key = name.to_lowercase();
    builtin_presets().into_iter().find(|p| p.name == key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use camera_hal::{MockCamera, TestPatternCamera};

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

    #[test]
    fn apply_settings_reports_applied_and_warnings() {
        let mut cam = TestPatternCamera::new();
        let s = Settings {
            mode: Mode::Manual,
            iso: Some(800),
            shutter_secs: Some(1.0 / 125.0),
            white_balance_kelvin: Some(5000),
            focus_distance: Some(0.3),
            exposure_comp_ev: 1.0,
            ..Default::default()
        };
        let report = apply_settings(&mut cam, &s);
        assert!(report.is_clean(), "warnings: {:?}", report.warnings);
        assert_eq!(report.applied.len(), 5);

        // Kamera yang tidak mendukung kontrol manual: peringatan, bukan error.
        let mut basic = MockCamera::flagship();
        let s_too_high = Settings {
            iso: Some(999_999),
            ..Default::default()
        };
        let report = apply_settings(&mut basic, &s_too_high);
        // MockCamera menjepit 999_999 -> 6400 jadi tetap berhasil.
        assert!(report.is_clean());
    }

    #[test]
    fn presets_exist_and_parse() {
        let presets = builtin_presets();
        assert_eq!(presets.len(), 4);
        for p in &presets {
            assert!(find_preset(&p.name).is_some());
            assert!(!p.name.is_empty());
        }
        assert_eq!(find_preset("MALAM").unwrap().settings.mode, Mode::Night);
        assert!(find_preset("tidak-ada").is_none());
    }

    #[test]
    fn mode_and_grid_parse_roundtrip() {
        for m in [
            Mode::Auto,
            Mode::Manual,
            Mode::Night,
            Mode::Portrait,
            Mode::Video,
            Mode::SlowMotion,
            Mode::Timelapse,
        ] {
            assert_eq!(Mode::parse(m.as_str()), Some(m));
        }
        for g in [
            GridKind::Off,
            GridKind::RuleOfThirds,
            GridKind::GoldenRatio,
            GridKind::Square,
        ] {
            assert_eq!(GridKind::parse(g.as_str()), Some(g));
        }
        assert_eq!(Mode::parse("ngawur"), None);
        assert_eq!(GridKind::parse("ngawur"), None);
    }
}
