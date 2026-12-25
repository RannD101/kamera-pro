//! Logika UI Android.
//!
//! Tahap 1 MVP: tampilan digambar Slint (file `.slint`), tetapi keputusan
//! "kontrol apa yang tampil" tetap di sini sebagai Rust murni yang teruji —
//! UI hanya menggambar apa kata [`VisibleControls`].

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
        let mut modes = vec![Mode::Auto, Mode::Night, Mode::Portrait, Mode::Video, Mode::Timelapse];
        if self.manual_mode {
            modes.insert(1, Mode::Manual);
        }
        if self.slow_motion_mode {
            modes.push(Mode::SlowMotion);
        }
        modes
    }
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
}
