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

/// Nama file frame ke-N dalam satu burst, mis. "IMG_20261225_193000_01.jpg".
pub fn photo_filename_indexed(timestamp: &str, index: u32, extension: &str) -> String {
    format!(
        "IMG_{timestamp}_{:02}.{}",
        index,
        extension.trim_start_matches('.')
    )
}

/// Nama file video dengan ekstensi tertentu (mp4 untuk ffmpeg, avi untuk MJPEG).
pub fn video_filename_ext(timestamp: &str, extension: &str) -> String {
    format!("VID_{timestamp}.{}", extension.trim_start_matches('.'))
}

/// True bila nama file berekstensi media yang dikenali Kamera Pro.
pub fn is_media_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    const EXTS: [&str; 9] = [
        "jpg", "jpeg", "png", "ppm", "bmp", "avi", "mp4", "mov", "webm",
    ];
    EXTS.iter().any(|e| lower.ends_with(&format!(".{e}")))
}

/// Daftar file media di `dir`, terbaru dulu (nama file memakai timestamp).
pub fn list_media(dir: &std::path::Path) -> std::io::Result<Vec<PathBuf>> {
    let mut files: Vec<PathBuf> = Vec::new();
    if !dir.exists() {
        return Ok(files);
    }
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_file() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if is_media_file(name) {
                files.push(path);
            }
        }
    }
    files.sort();
    files.reverse();
    Ok(files)
}

/// Ukuran file dalam satuan yang mudah dibaca: "512 B", "12.3 KB", "4.5 MB".
pub fn human_size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    if bytes < 1024 * 1024 {
        return format!("{:.1} KB", bytes as f64 / 1024.0);
    }
    if bytes < 1024 * 1024 * 1024 {
        return format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0));
    }
    format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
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
        assert_eq!(
            photo_filename("20261225_193000", "jpg"),
            "IMG_20261225_193000.jpg"
        );
        assert_eq!(
            photo_filename("20261225_193000", ".dng"),
            "IMG_20261225_193000.dng"
        );
        assert_eq!(video_filename("20261225_193000"), "VID_20261225_193000.mp4");
        assert_eq!(
            photo_filename_indexed("20261225_193000", 7, "png"),
            "IMG_20261225_193000_07.png"
        );
        assert_eq!(
            video_filename_ext("20261225_193000", "avi"),
            "VID_20261225_193000.avi"
        );
    }

    #[test]
    fn media_detection_and_human_size() {
        assert!(is_media_file("IMG_1.jpg"));
        assert!(is_media_file("VID_1.AVI"));
        assert!(!is_media_file("catatan.txt"));
        assert!(!is_media_file("README.md"));
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(2048), "2.0 KB");
        assert_eq!(human_size(5 * 1024 * 1024), "5.0 MB");
    }

    #[test]
    fn list_media_sorted_newest_first_and_filters() {
        let base = std::env::temp_dir().join(format!("kamera-pro-gallery-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("IMG_20260101_000000.jpg"), b"a").unwrap();
        std::fs::write(base.join("IMG_20260202_000000.png"), b"b").unwrap();
        std::fs::write(base.join("catatan.txt"), b"c").unwrap();
        let list = list_media(&base).unwrap();
        assert_eq!(list.len(), 2);
        assert!(list[0].ends_with("IMG_20260202_000000.png"));
        assert!(list[1].ends_with("IMG_20260101_000000.jpg"));
        let _ = std::fs::remove_dir_all(&base);
        assert!(list_media(&base).unwrap().is_empty());
    }
}
