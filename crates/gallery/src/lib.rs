//! Galeri bawaan: penamaan file, metadata EXIF, thumbnail.
//! Tahap 2 menambahkan `image` + `kamadak-exif` di crate ini saja.

use std::path::PathBuf;

#[derive(Debug, Clone, Default)]
pub struct ExifInfo {
    pub iso: Option<u32>,
    pub shutter_secs: Option<f32>,
    pub focal_mm: Option<f32>,
    pub aperture: Option<f32>,
    pub white_balance_kelvin: Option<u32>,
    pub device_model: String,
}

impl ExifInfo {
    /// Ringkasan satu baris untuk ditampilkan di galeri,
    /// mis. "ISO 400 · 1/250s · 24mm · f/1.8".
    pub fn summary(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let Some(iso) = self.iso {
            parts.push(format!("ISO {iso}"));
        }
        if let Some(secs) = self.shutter_secs {
            if secs >= 1.0 {
                parts.push(format!("{secs:.0}s"));
            } else {
                parts.push(format!("1/{:.0}s", 1.0 / secs));
            }
        }
        if let Some(mm) = self.focal_mm {
            parts.push(format!("{mm:.0}mm"));
        }
        if let Some(f) = self.aperture {
            parts.push(format!("f/{f:.1}"));
        }
        parts.join(" · ")
    }
}

/// Nama file hasil jepretan, mis. "IMG_20261225_193000.jpg".
/// Pemanggil menyediakan timestamp supaya fungsi ini murni & teruji.
pub fn photo_filename(timestamp: &str, extension: &str) -> String {
    format!("IMG_{timestamp}.{}", extension.trim_start_matches('.'))
}

pub fn video_filename(timestamp: &str) -> String {
    format!("VID_{timestamp}.mp4")
}

/// Folder simpan default per platform ditentukan lapisan platform;
/// core hanya menggabungkan path.
pub fn output_path(base_dir: &str, filename: &str) -> PathBuf {
    PathBuf::from(base_dir).join(filename)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exif_summary_formats() {
        let exif = ExifInfo {
            iso: Some(400),
            shutter_secs: Some(1.0 / 250.0),
            focal_mm: Some(24.0),
            aperture: Some(1.8),
            ..Default::default()
        };
        assert_eq!(exif.summary(), "ISO 400 · 1/250s · 24mm · f/1.8");
    }

    #[test]
    fn filenames() {
        assert_eq!(photo_filename("20261225_193000", "jpg"), "IMG_20261225_193000.jpg");
        assert_eq!(photo_filename("20261225_193000", ".dng"), "IMG_20261225_193000.dng");
        assert_eq!(video_filename("20261225_193000"), "VID_20261225_193000.mp4");
    }
}
