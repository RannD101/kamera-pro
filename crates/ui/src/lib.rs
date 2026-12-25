//! Logika UI lintas perangkat.
//!
//! Keputusan "kontrol apa yang tampil" ada di sini sebagai Rust murni yang
//! teruji: UI (CLI sekarang, Slint nanti) hanya menggambar apa kata
//! [`VisibleControls`].
//!
//! Setiap kontrol yang tidak didukung hardware perangkat otomatis
//! disembunyikan, jadi UI terasa benar di flagship maupun webcam lama.

use camera_core::Mode;
use camera_hal::Capabilities;

/// Kontrol yang ditampilkan untuk perangkat tertentu.
/// Dibangun dari `Capabilities`: yang tidak didukung hardware tidak tampil.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibleControls {
    pub iso_dial: bool,
    pub shutter_dial: bool,
    pub white_balance_dial: bool,
    pub focus_slider: bool,
    pub raw_toggle: bool,
    pub lens_switcher: bool,
    pub flash_toggle: bool,
    pub manual_mode: bool,
    pub slow_motion_mode: bool,
}

impl VisibleControls {
    pub fn from_capabilities(caps: &Capabilities) -> Self {
        let any_manual = caps.manual_iso.is_some()
            || caps.manual_shutter_secs.is_some()
            || caps.manual_white_balance
            || caps.manual_focus;
        Self {
            iso_dial: caps.manual_iso.is_some(),
            shutter_dial: caps.manual_shutter_secs.is_some(),
            white_balance_dial: caps.manual_white_balance,
            focus_slider: caps.manual_focus,
            raw_toggle: caps.raw_capture,
            lens_switcher: caps.lenses.len() > 1,
            flash_toggle: caps.flash,
            manual_mode: any_manual,
            slow_motion_mode: caps.video_modes.iter().any(|m| m.fps >= 120),
        }
    }

    /// Daftar mode yang ditawarkan ke pengguna di perangkat ini.
    pub fn available_modes(&self) -> Vec<Mode> {
        let mut modes = vec![
            Mode::Auto,
            Mode::Night,
            Mode::Portrait,
            Mode::Video,
            Mode::Timelapse,
        ];
        if self.manual_mode {
            modes.insert(1, Mode::Manual);
        }
        if self.slow_motion_mode {
            modes.push(Mode::SlowMotion);
        }
        modes
    }
}

/// Ringkasan kemampuan perangkat dalam baris teks untuk ditampilkan
/// di layar "Info Perangkat" / CLI.
pub fn describe_capabilities(caps: &Capabilities) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(format!(
        "ISO manual      : {}",
        match &caps.manual_iso {
            Some(r) => format!("{} .. {}", r.start(), r.end()),
            None => "tidak didukung (otomatis)".into(),
        }
    ));
    lines.push(format!(
        "Shutter manual : {}",
        match &caps.manual_shutter_secs {
            Some(r) => format!("1/{:.0}s .. {:.1}s", 1.0 / r.start(), r.end()),
            None => "tidak didukung (otomatis)".into(),
        }
    ));
    lines.push(format!(
        "White balance   : {}",
        if caps.manual_white_balance {
            "manual (Kelvin)"
        } else {
            "otomatis"
        }
    ));
    lines.push(format!(
        "Fokus manual   : {}",
        if caps.manual_focus {
            "didukung"
        } else {
            "otomatis"
        }
    ));
    lines.push(format!(
        "RAW            : {}",
        if caps.raw_capture {
            "didukung"
        } else {
            "tidak didukung".into()
        }
    ));
    lines.push(format!("Resolusi foto  : {:.1} MP", caps.max_photo_mp));
    lines.push(format!(
        "Stabilisasi    : {}",
        if caps.stabilization {
            "didukung"
        } else {
            "tidak didukung"
        }
    ));
    lines.push(format!(
        "Flash           : {}",
        if caps.flash {
            "didukung"
        } else {
            "tidak didukung".into()
        }
    ));
    lines.push(format!("Lensa           : {} buah", caps.lenses.len()));
    for lens in &caps.lenses {
        lines.push(format!(
            "  - {} ({:?}, {:.0}mm, f/{:.1})",
            lens.id, lens.kind, lens.focal_mm, lens.max_aperture
        ));
    }
    lines.push(format!("Mode video      : {} buah", caps.video_modes.len()));
    for m in &caps.video_modes {
        lines.push(format!(
            "  - {}x{} @ {} fps, {:?}, maks {} Mbps",
            m.width, m.height, m.fps, m.codec, m.max_bitrate_mbps
        ));
    }
    lines
}

/// Ringkasan kontrol yang tampil di UI untuk perangkat ini.
pub fn describe_controls(controls: &VisibleControls) -> Vec<String> {
    let check = |b: bool| if b { "tampil" } else { "disembunyikan" };
    vec![
        format!("Dial ISO          : {}", check(controls.iso_dial)),
        format!("Dial shutter      : {}", check(controls.shutter_dial)),
        format!("Dial white balance: {}", check(controls.white_balance_dial)),
        format!("Slider fokus      : {}", check(controls.focus_slider)),
        format!("Toggle RAW        : {}", check(controls.raw_toggle)),
        format!("Pemilih lensa     : {}", check(controls.lens_switcher)),
        format!("Toggle flash      : {}", check(controls.flash_toggle)),
        format!("Mode manual       : {}", check(controls.manual_mode)),
        format!("Mode slow motion  : {}", check(controls.slow_motion_mode)),
        format!(
            "Mode tersedia      : {}",
            controls
                .available_modes()
                .iter()
                .map(|m| m.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use camera_hal::{CameraDevice, MockCamera};

    #[test]
    fn flagship_shows_everything() {
        let cam = MockCamera::flagship();
        let ui = VisibleControls::from_capabilities(cam.capabilities());
        assert!(ui.iso_dial && ui.raw_toggle && ui.lens_switcher && ui.slow_motion_mode);
        assert!(ui.available_modes().contains(&Mode::Manual));
    }

    #[test]
    fn basic_device_hides_pro_controls() {
        let ui = VisibleControls::from_capabilities(&Capabilities::basic());
        assert!(!ui.iso_dial && !ui.raw_toggle && !ui.lens_switcher);
        assert!(!ui.available_modes().contains(&Mode::Manual));
        // Mode dasar tetap selalu ada.
        assert!(ui.available_modes().contains(&Mode::Auto));
        assert!(ui.available_modes().contains(&Mode::Video));
    }

    #[test]
    fn descriptions_mention_unsupported_features() {
        let basic = VisibleControls::from_capabilities(&Capabilities::basic());
        let lines = describe_controls(&basic);
        assert!(lines
            .iter()
            .any(|l| l.contains("Dial ISO") && l.contains("disembunyikan")));
        assert!(lines.iter().any(|l| l.contains("Mode tersedia")));

        let caps_lines = describe_capabilities(&Capabilities::flagship());
        assert!(caps_lines
            .iter()
            .any(|l| l.contains("ISO manual") && l.contains("50 .. 6400")));
        assert!(caps_lines.iter().any(|l| l.contains("3840x2160")));
        assert!(caps_lines
            .iter()
            .any(|l| l.contains("Lensa") && l.contains("4 buah")));

        let basic_lines = describe_capabilities(&Capabilities::basic());
        assert!(basic_lines
            .iter()
            .any(|l| l.contains("tidak didukung (otomatis)")));
        assert!(basic_lines
            .iter()
            .any(|l| l.contains("RAW") && l.contains("tidak didukung")));
    }
}
