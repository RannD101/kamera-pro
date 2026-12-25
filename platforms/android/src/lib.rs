//! Android — Camera2 API via JNI/NDK.
//!
//! Tahap 1 MVP: implementasikan `CameraDevice` di sini memakai
//! crate `jni` + `ndk`, dibungkus Gradle wrapper (Kotlin tipis hanya
//! untuk Activity & izin kamera). Preview zero-copy lewat
//! AHardwareBuffer langsung ke texture wgpu.
//!
//! Catatan fragmentasi: kualitas Camera2 beda antar merek
//! (Samsung/Xiaomi/Pixel/Oppo/Vivo) — `Capabilities` wajib dibaca
//! dari `CameraCharacteristics` nyata, jangan diasumsikan.

use camera_hal::{Capabilities, CameraDevice, CameraError, Photo, PhotoConfig,
                 PreviewConfig, Result, VideoConfig};

pub struct AndroidCamera {
    caps: Capabilities,
}

impl AndroidCamera {
    /// TODO tahap 1: buka CameraManager via JNI, baca karakteristik,
    /// isi `caps` dari hardware nyata.
    pub fn open() -> Result<Self> {
        Err(CameraError::Platform("Android Camera2 belum diimplementasikan (tahap 1)".into()))
    }
}

impl CameraDevice for AndroidCamera {
    fn capabilities(&self) -> &Capabilities { &self.caps }
    fn start_preview(&mut self, _cfg: PreviewConfig) -> Result<()> { Err(CameraError::Unsupported("preview")) }
    fn stop_preview(&mut self) {}
    fn set_iso(&mut self, _iso: u32) -> Result<()> { Err(CameraError::Unsupported("iso")) }
    fn set_shutter_secs(&mut self, _secs: f32) -> Result<()> { Err(CameraError::Unsupported("shutter")) }
    fn set_white_balance_kelvin(&mut self, _k: u32) -> Result<()> { Err(CameraError::Unsupported("wb")) }
    fn set_focus(&mut self, _d: f32) -> Result<()> { Err(CameraError::Unsupported("focus")) }
    fn capture_photo(&mut self, _cfg: PhotoConfig) -> Result<Photo> { Err(CameraError::Unsupported("photo")) }
    fn start_recording(&mut self, _cfg: VideoConfig) -> Result<()> { Err(CameraError::Unsupported("video")) }
    fn stop_recording(&mut self) -> Result<String> { Err(CameraError::Unsupported("video")) }
}

/// Teks layar "Tentang" untuk UI Android (dipanggil lewat JNI).
/// Kredit tertanam terenkripsi di camera-core; bila dirusak,
/// tampilkan peringatan pelanggaran lisensi, bukan layar kosong.
pub fn about_text() -> String {
    camera_core::credit::credit_text().unwrap_or_else(|| {
        "PERINGATAN: kredit pembuat telah diubah — ini melanggar lisensi Apache-2.0 (lihat NOTICE)."
            .to_string()
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn about_shows_credit() {
        assert!(super::about_text().contains("RannD101"));
    }
}
