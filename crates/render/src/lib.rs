//! Preview GPU + overlay profesional.
//!
//! Tahap 1 MVP: crate ini memakai `wgpu` — frame kamera masuk sebagai
//! texture (zero-copy lewat AHardwareBuffer dari Camera2),
//! lalu zebra, focus peaking, dan histogram dihitung di shader WGSL
//! supaya CPU bebas dan preview tetap 60 fps.
//!
//! Untuk sekarang isinya konfigurasi overlay + perhitungan histogram
//! murni yang bisa di-unit-test tanpa GPU.

#[derive(Debug, Clone)]
pub struct OverlayConfig {
    pub zebra: bool,
    /// Ambang zebra 0.0..=1.0 — area lebih terang dari ini ditandai bergaris.
    pub zebra_threshold: f32,
    pub focus_peaking: bool,
    /// Warna peaking RGBA, default merah terang.
    pub peaking_color: [f32; 4],
    pub histogram: bool,
    pub grid: bool,
    pub level_horizon: bool,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            zebra: false,
            zebra_threshold: 0.95,
            focus_peaking: false,
            peaking_color: [1.0, 0.15, 0.15, 1.0],
            histogram: true,
            grid: true,
            level_horizon: true,
        }
    }
}

/// Histogram luminance 256 bin dari frame grayscale.
/// Di versi GPU ini dihitung compute shader; versi CPU ini untuk
/// fallback perangkat tanpa compute shader dan untuk unit test.
pub fn histogram_luma(gray: &[u8]) -> [u32; 256] {
    let mut hist = [0u32; 256];
    for &px in gray {
        hist[px as usize] += 1;
    }
    hist
}

/// Persentase piksel yang clipping (putih total) — indikator zebra ringkas.
pub fn clipped_percent(gray: &[u8], threshold: u8) -> f32 {
    if gray.is_empty() {
        return 0.0;
    }
    let clipped = gray.iter().filter(|&&px| px >= threshold).count();
    clipped as f32 / gray.len() as f32 * 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn histogram_counts_pixels() {
        let hist = histogram_luma(&[0, 0, 128, 255]);
        assert_eq!(hist[0], 2);
        assert_eq!(hist[128], 1);
        assert_eq!(hist[255], 1);
    }

    #[test]
    fn clipped_percent_works() {
        assert_eq!(clipped_percent(&[255, 255, 0, 0], 250), 50.0);
        assert_eq!(clipped_percent(&[], 250), 0.0);
    }
}
