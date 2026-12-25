//! Android, Camera2 API via JNI/NDK.
//!
//! Tahap 1 MVP: implementasikan `CameraDevice` di sini memakai
//! crate `jni` + `ndk`, dibungkus Gradle wrapper (Kotlin tipis hanya
//! untuk Activity & izin kamera). Preview zero-copy lewat
//! AHardwareBuffer langsung ke texture wgpu.
//!
//! Catatan fragmentasi: kualitas Camera2 beda antar merek
//! (Samsung/Xiaomi/Pixel/Oppo/Vivo), jadi `Capabilities` wajib dibaca
//! dari `CameraCharacteristics` nyata, jangan diasumsikan.
//!
//! Di desktop/server (build non-Android) kode ini tetap dikompilasi sebagai
//! contoh kontrak HAL: setiap method mengembalikan error platform yang jelas
//! dan `about_text()` tetap menampilkan kredit terenkripsi.

use camera_hal::{
    CameraDescriptor, CameraDevice, CameraError, Capabilities, Frame, Photo, PhotoConfig,
    PreviewConfig, Result, VideoConfig,
};

pub struct AndroidCamera {
    caps: Capabilities,
    desc: CameraDescriptor,
}

impl AndroidCamera {
    /// TODO tahap 1: buka CameraManager via JNI, baca karakteristik,
    /// isi `caps` dari hardware nyata.
    pub fn open() -> Result<Self> {
        Err(CameraError::Platform(
            "Android Camera2 belum diimplementasikan (tahap 1)".into(),
        ))
    }

    /// Kontrak lengkap HAL untuk implementasi kosong (dipakai saat build
    /// non-Android untuk membuktikan trait bisa dipenuhi).
    pub fn placeholder() -> Self {
        Self {
            caps: Capabilities::basic(),
            desc: CameraDescriptor {
                id: "android:0".into(),
                name: "Android Camera2 (placeholder)".into(),
                backend: "android-camera2".into(),
                index: 0,
            },
        }
    }
}

impl CameraDevice for AndroidCamera {
    fn capabilities(&self) -> &Capabilities {
        &self.caps
    }

    fn descriptor(&self) -> &CameraDescriptor {
        &self.desc
    }

    fn start_preview(&mut self, _cfg: PreviewConfig) -> Result<()> {
        Err(CameraError::Unsupported("preview"))
    }

    fn stop_preview(&mut self) {}

    fn set_iso(&mut self, _iso: u32) -> Result<()> {
        Err(CameraError::Unsupported("iso"))
    }

    fn set_shutter_secs(&mut self, _secs: f32) -> Result<()> {
        Err(CameraError::Unsupported("shutter"))
    }

    fn set_white_balance_kelvin(&mut self, _k: u32) -> Result<()> {
        Err(CameraError::Unsupported("wb"))
    }

    fn set_focus(&mut self, _d: f32) -> Result<()> {
        Err(CameraError::Unsupported("focus"))
    }

    fn capture_photo(&mut self, _cfg: PhotoConfig) -> Result<Photo> {
        Err(CameraError::Unsupported("photo"))
    }

    fn capture_frame(&mut self) -> Result<Frame> {
        Err(CameraError::Unsupported("frame"))
    }

    fn start_recording(&mut self, _cfg: VideoConfig) -> Result<()> {
        Err(CameraError::Unsupported("video"))
    }

    fn stop_recording(&mut self) -> Result<String> {
        Err(CameraError::Unsupported("video"))
    }
}

/// Teks layar "Tentang" untuk UI Android (dipanggil lewat JNI).
/// Kredit tertanam terenkripsi di camera-core; bila dirusak,
/// tampilkan peringatan pelanggaran lisensi, bukan layar kosong.
pub fn about_text() -> String {
    camera_core::credit::credit_text().unwrap_or_else(|| {
        "PERINGATAN: kredit pembuat telah diubah, ini melanggar lisensi Apache-2.0 (lihat NOTICE)."
            .to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use camera_hal::CameraDevice;

    #[test]
    fn about_shows_credit() {
        assert!(about_text().contains("RannD101"));
    }

    #[test]
    fn placeholder_satisfies_hal_contract() {
        let mut cam = AndroidCamera::placeholder();
        assert_eq!(cam.descriptor().backend, "android-camera2");
        assert!(cam.capture_frame().is_err());
        assert!(cam
            .start_preview(PreviewConfig {
                width: 640,
                height: 480,
                lens_id: "0".into(),
            })
            .is_err());
        // Tanpa hardware, open() harus error yang jelas, bukan panic.
        assert!(AndroidCamera::open().is_err());
        assert!(!cam.capabilities().lenses.is_empty());
    }
}
