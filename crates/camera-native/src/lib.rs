//! Backend kamera fisik lintas platform di atas crate `nokhwa`.
//!
//! Satu kode ini melayani semua platform yang didukung `nokhwa`:
//! - Linux: V4L2 (`/dev/video*`, webcam USB maupun kamera laptop)
//! - macOS / iOS: AVFoundation
//! - Windows: Media Foundation
//!
//! Semua kamera fisik yang ditemukan diimplementasikan lewat trait
//! [`CameraDevice`] yang sama dengan sumber sintetis (`TestPatternCamera`),
//! sehingga lapisan atas (core, render, pipeline, UI, CLI) tidak tahu dan
//! tidak peduli kamera apa yang dipakai.
//!
//! Catatan kejujuran: kontrol manual (ISO/shutter/WB/fokus) hanya dilaporkan
//! sebagai "didukung" bila driver kamera benar-benar menyediakan kontrol
//! tersebut (dicek lewat `supported_camera_controls`). Kalau tidak ada
//! kamera fisik sama sekali, aplikasi memakai `TestPatternCamera` sehingga
//! semua fitur pro tetap bisa dipakai (lihat crate `kamera-pro`).

use camera_hal::{
    CameraDescriptor, CameraDevice, CameraError, Capabilities, Frame, LensInfo, LensKind,
    PreviewConfig, Result, VideoCodec, VideoMode,
};
use nokhwa::pixel_format::RgbAFormat;
use nokhwa::utils::{
    ApiBackend, CameraIndex, ControlValueDescription, ControlValueSetter, KnownCameraControl,
    RequestedFormat, RequestedFormatType,
};
use nokhwa::Camera;

/// Nama backend sesuai sistem operasi yang sedang berjalan.
pub fn backend_name() -> &'static str {
    match std::env::consts::OS {
        "linux" => "linux-v4l2",
        "macos" => "macos-avfoundation",
        "ios" => "ios-avfoundation",
        "windows" => "windows-mediafoundation",
        _ => "unsupported",
    }
}

/// True bila build ini bisa membuka kamera fisik di platform sekarang.
pub fn is_supported() -> bool {
    matches!(std::env::consts::OS, "linux" | "macos" | "ios" | "windows")
}

/// Daftar kamera fisik yang terdeteksi di perangkat.
/// Mengembalikan daftar kosong bila platform tidak didukung.
pub fn enumerate() -> Result<Vec<CameraDescriptor>> {
    if !is_supported() {
        return Ok(Vec::new());
    }
    let infos = nokhwa::query(ApiBackend::Auto)
        .map_err(|e| CameraError::Platform(format!("gagal mendeteksi kamera: {e}")))?;
    Ok(infos
        .iter()
        .enumerate()
        .map(|(i, info)| CameraDescriptor {
            id: format!("{}:{}", backend_name(), i),
            name: info.human_name(),
            backend: backend_name().to_string(),
            index: i,
        })
        .collect())
}

/// Kamera fisik pertama yang berhasil dibuka, beserta deskriptornya.
pub struct NativeCamera {
    cam: Camera,
    caps: Capabilities,
    desc: CameraDescriptor,
    width: u32,
    height: u32,
    opened: bool,
}

impl NativeCamera {
    /// Buka kamera fisik ke-`index`.
    pub fn open(index: usize) -> Result<Self> {
        if !is_supported() {
            return Err(CameraError::Unsupported("kamera fisik di platform ini"));
        }
        let requested =
            RequestedFormat::new::<RgbAFormat>(RequestedFormatType::AbsoluteHighestResolution);
        let cam = Camera::new(CameraIndex::Index(index as u32), requested)
            .map_err(|e| CameraError::Platform(format!("buka kamera {index}: {e}")))?;
        let info = cam.info();
        let fmt = cam.camera_format();
        let width = fmt.resolution().width_x.max(1);
        let height = fmt.resolution().height_y.max(1);
        let fps = fmt.frame_rate().max(1);

        let mut caps = Capabilities::basic();
        caps.max_photo_mp = (width as f32 * height as f32) / 1_000_000.0;
        caps.video_modes = vec![VideoMode {
            width,
            height,
            fps,
            codec: VideoCodec::H264,
            max_bitrate_mbps: 20,
        }];
        caps.lenses = vec![LensInfo {
            id: "0".into(),
            kind: LensKind::Wide,
            focal_mm: 28.0,
            max_aperture: 2.8,
        }];

        // Laporkan kontrol manual hanya bila driver benar-benar menyediakannya.
        if let Ok(controls) = cam.supported_camera_controls() {
            if controls.contains(&KnownCameraControl::Exposure) {
                caps.manual_shutter_secs = Some(1.0 / 8000.0..=1.0);
            }
            if controls.contains(&KnownCameraControl::WhiteBalance) {
                caps.manual_white_balance = true;
            }
            if controls.contains(&KnownCameraControl::Focus) {
                caps.manual_focus = true;
            }
            if controls.contains(&KnownCameraControl::Gain) {
                caps.manual_iso = Some(100..=3200);
            }
        }

        let desc = CameraDescriptor {
            id: format!("{}:{}", backend_name(), index),
            name: info.human_name(),
            backend: backend_name().to_string(),
            index,
        };
        Ok(Self {
            cam,
            caps,
            desc,
            width,
            height,
            opened: false,
        })
    }

    /// Resolusi frame yang benar-benar diberikan kamera.
    pub fn resolution(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

/// Setel kontrol kamera fisik ke nilai proporsional `fraction` 0.0..=1.0
/// dari rentang yang didukung driver.
fn set_control_fraction(
    cam: &mut Camera,
    control: KnownCameraControl,
    fraction: f32,
) -> Result<()> {
    let current = cam
        .camera_control(control)
        .map_err(|e| CameraError::Platform(format!("kontrol {control} tidak tersedia: {e}")))?;
    let f = fraction.clamp(0.0, 1.0) as f64;
    let setter = match current.description() {
        ControlValueDescription::IntegerRange { min, max, step, .. } => {
            let raw = *min as f64 + f * (*max - *min) as f64;
            let step = (*step).max(1) as f64;
            let snapped = ((raw / step).round() * step) as i64;
            ControlValueSetter::Integer(snapped.clamp(*min, *max))
        }
        ControlValueDescription::FloatRange { min, max, .. } => {
            ControlValueSetter::Float(*min + f * (*max - *min))
        }
        ControlValueDescription::Integer { value, .. } => ControlValueSetter::Integer(*value),
        ControlValueDescription::Float { value, .. } => ControlValueSetter::Float(*value),
        _ => {
            return Err(CameraError::Platform(format!(
                "kontrol {control} tidak mendukung nilai manual"
            )))
        }
    };
    cam.set_camera_control(control, setter)
        .map_err(|e| CameraError::Platform(format!("set {control}: {e}")))
}

// CameraError::Unsupported memakai &'static str; pesan dinamis dari driver
// dilewatkan lewat CameraError::Platform.

impl CameraDevice for NativeCamera {
    fn capabilities(&self) -> &Capabilities {
        &self.caps
    }

    fn descriptor(&self) -> &CameraDescriptor {
        &self.desc
    }

    fn start_preview(&mut self, _cfg: PreviewConfig) -> Result<()> {
        if !self.opened {
            self.cam
                .open_stream()
                .map_err(|e| CameraError::Platform(format!("buka stream kamera: {e}")))?;
            self.opened = true;
        }
        Ok(())
    }

    fn stop_preview(&mut self) {
        if self.opened {
            let _ = self.cam.stop_stream();
            self.opened = false;
        }
    }

    fn set_iso(&mut self, iso: u32) -> Result<()> {
        let range = self
            .caps
            .manual_iso
            .clone()
            .ok_or(CameraError::Unsupported("manual iso"))?;
        if !range.contains(&iso) {
            return Err(CameraError::OutOfRange("iso"));
        }
        // Petakan ISO 100..6400 secara logaritmik ke rentang gain driver.
        let lo = 100f32.log2();
        let hi = 6400f32.log2();
        let frac = ((iso.max(100) as f32).log2() - lo) / (hi - lo);
        set_control_fraction(&mut self.cam, KnownCameraControl::Gain, frac)
    }

    fn set_shutter_secs(&mut self, secs: f32) -> Result<()> {
        let range = self
            .caps
            .manual_shutter_secs
            .clone()
            .ok_or(CameraError::Unsupported("manual shutter"))?;
        if !range.contains(&secs) {
            return Err(CameraError::OutOfRange("shutter"));
        }
        // Skala logaritmik 1/10000 s .. 1 s -> 0.0 .. 1.0
        let frac = ((secs.clamp(1.0 / 10_000.0, 1.0)).log10() + 4.0) / 4.0;
        set_control_fraction(&mut self.cam, KnownCameraControl::Exposure, frac)
    }

    fn set_white_balance_kelvin(&mut self, kelvin: u32) -> Result<()> {
        if !self.caps.manual_white_balance {
            return Err(CameraError::Unsupported("manual white balance"));
        }
        if !(2000..=10_000).contains(&kelvin) {
            return Err(CameraError::OutOfRange("white balance"));
        }
        let frac = (kelvin - 2000) as f32 / 8000.0;
        set_control_fraction(&mut self.cam, KnownCameraControl::WhiteBalance, frac)
    }

    fn set_focus(&mut self, distance: f32) -> Result<()> {
        if !self.caps.manual_focus {
            return Err(CameraError::Unsupported("manual focus"));
        }
        if !(0.0..=1.0).contains(&distance) {
            return Err(CameraError::OutOfRange("focus"));
        }
        set_control_fraction(&mut self.cam, KnownCameraControl::Focus, distance)
    }

    fn capture_frame(&mut self) -> Result<Frame> {
        if !self.opened {
            self.cam
                .open_stream()
                .map_err(|e| CameraError::Platform(format!("buka stream kamera: {e}")))?;
            self.opened = true;
        }
        let buf = self
            .cam
            .frame()
            .map_err(|e| CameraError::Platform(format!("ambil frame kamera: {e}")))?;
        let img = buf
            .decode_image::<RgbAFormat>()
            .map_err(|e| CameraError::Platform(format!("dekode frame kamera: {e}")))?;
        Ok(Frame::new(self.width, self.height, img.into_raw()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_name_matches_platform() {
        let name = backend_name();
        match std::env::consts::OS {
            "linux" => assert_eq!(name, "linux-v4l2"),
            "macos" => assert_eq!(name, "macos-avfoundation"),
            "windows" => assert_eq!(name, "windows-mediafoundation"),
            _ => {}
        }
        assert!(!name.is_empty());
    }

    #[test]
    fn enumerate_never_panics() {
        // Di server tanpa kamera hasilnya kosong atau error yang jelas,
        // tidak pernah panic.
        match enumerate() {
            Ok(list) => {
                for (i, d) in list.iter().enumerate() {
                    assert_eq!(d.index, i);
                    assert!(!d.name.is_empty());
                    assert_eq!(d.backend, backend_name());
                }
            }
            Err(e) => {
                let msg = e.to_string();
                assert!(!msg.is_empty(), "pesan error harus jelas");
            }
        }
    }
}
