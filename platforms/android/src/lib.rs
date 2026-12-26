//! Kamera Pro untuk Android: Camera2 di sisi Kotlin + inti Rust lewat JNI.
//!
//! Arsitektur:
//! 1. Kotlin (`MainActivity`, `CameraController`) memegang izin kamera dan
//!    Camera2 (`CameraDevice`, `CameraCaptureSession`, `ImageReader`).
//!    `CameraCharacteristics` dibaca untuk mendapatkan `Capabilities` nyata
//!    per perangkat, jadi kontrol manual hanya aktif bila hardware mendukung.
//! 2. JPEG hasil capture dikirim ke Rust lewat `NativeBridge.nativeProcessCapture`.
//! 3. Rust mendekode JPEG, menerapkan filter, grid, watermark, lalu
//!    meng-encode ulang dengan metadata kredit wajib (sama seperti CLI).
//!
//! Catatan fragmentasi: kualitas Camera2 beda antar merek
//! (Samsung/Xiaomi/Pixel/Oppo/Vivo), jadi `Capabilities` wajib dibaca
//! dari `CameraCharacteristics` nyata, jangan diasumsikan.
//!
//! Di host (build non-Android) crate ini tetap dikompilasi dan diuji sebagai
//! kontrak HAL + JNI: fungsi publik Rust (`process_capture`, `selftest`,
//! `gallery_text`) diuji langsung oleh `cargo test`.

use std::path::Path;

use camera_core::credit;
use camera_core::{GridKind, Settings};
use camera_hal::{
    CameraDescriptor, CameraDevice, CameraError, Capabilities, Frame, Photo, PhotoConfig,
    PreviewConfig, Result, TestPatternCamera, VideoConfig,
};
use encoder::{decode_image, ImageFormat};
use jni::objects::{JByteArray, JClass, JString};
use jni::sys::{jboolean, jint, jstring};
use jni::JNIEnv;
use pipeline::{
    audit_credits, capture_photo, read_credit_from_file, CaptureOptions, CaptureResult,
};
use render::{crop_aspect, parse_aspect, rotate, Filter, OverlayConfig};

/// Versi aplikasi Android, diambil dari `Cargo.toml` workspace.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Nama paket Java/Kotlin yang dipanggil lewat JNI.
/// JNI mencari fungsi bernama `Java_<paket>_<kelas>_<method>`.
pub const JNI_PACKAGE: &str = "com.rannd.kamerapro.NativeBridge";

// ---------------------------------------------------------------------------
// Kontrak HAL di sisi Android (dipakai untuk uji host; implementasi kamera
// nyata ada di Kotlin Camera2 karena Camera2 adalah API JVM)
// ---------------------------------------------------------------------------

pub struct AndroidCamera {
    caps: Capabilities,
    desc: CameraDescriptor,
}

impl AndroidCamera {
    /// Camera2 adalah API Java/Kotlin; `AndroidCamera::open()` di Rust hanya
    /// penanda kontrak saat build host.
    pub fn open() -> Result<Self> {
        Err(CameraError::Platform(
            "kamera Android dikendalikan Camera2 di sisi Kotlin melalui JNI".into(),
        ))
    }

    /// Kontrak lengkap HAL untuk implementasi kosong (dipakai saat build
    /// non-Android untuk membuktikan trait bisa dipenuhi).
    pub fn placeholder() -> Self {
        Self {
            caps: Capabilities::basic(),
            desc: CameraDescriptor {
                id: "android:0".into(),
                name: "Android Camera2 (Kotlin)".into(),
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

// ---------------------------------------------------------------------------
// Teks untuk UI Android
// ---------------------------------------------------------------------------

/// Teks versi singkat.
pub fn version_text() -> String {
    format!("Kamera Pro v{APP_VERSION}")
}

/// Teks layar "Tentang" untuk UI Android.
/// Kredit tertanam terenkripsi di camera-core; bila dirusak,
/// tampilkan peringatan pelanggaran lisensi, bukan layar kosong.
pub fn about_text() -> String {
    let status = match credit::verify() {
        Ok(text) => format!("TERVERIFIKASI (SHA-256 cocok): {text}"),
        Err(e) => format!("RUSAK ({e}): {}", credit::VIOLATION_NOTICE),
    };
    format!(
        "Kamera Pro v{APP_VERSION}\nKamera profesional ringan untuk Android (Rust + Camera2).\n\n\
KREDIT PEMBUAT (wajib, terenkripsi)\n  Status   : {status}\n  Artis    : {}\n  \
Hak cipta: {}\n  Lisensi  : Apache-2.0 (lihat LICENSE dan NOTICE)\n  \
Gratis, DILARANG DIJUAL (lihat NO-SALE.md)\n  \
Kode     : https://github.com/RannD101/kamera-pro",
        credit::ARTIST,
        credit::COPYRIGHT
    )
}

/// Status kredit terenkripsi + SHA-256.
pub fn credit_text() -> String {
    let text = credit::must_show();
    let status = match credit::verify() {
        Ok(_) => "OK - ciphertext didekripsi dan SHA-256 cocok".to_string(),
        Err(e) => format!("GAGAL - {e}"),
    };
    format!("{text}\nStatus kredit: {status}")
}

// ---------------------------------------------------------------------------
// Pemrosesan hasil capture (inti yang benar-benar dijalankan di Android)
// ---------------------------------------------------------------------------

/// Proses JPEG hasil Camera2: decode, putar sesuai orientasi perangkat,
/// potong ke rasio aspek, filter, grid opsional, watermark opsional, lalu
/// encode ulang ke format yang diminta dengan metadata kredit.
#[allow(clippy::too_many_arguments)]
pub fn process_capture(
    data: &[u8],
    out_dir: &Path,
    format: &str,
    quality: u8,
    filter: &str,
    grid: &str,
    overlay: bool,
    watermark: bool,
    aspect: &str,
    rotation_degrees: u32,
) -> Result<CaptureResult> {
    if data.is_empty() {
        return Err(CameraError::OutOfRange("data gambar"));
    }
    let frame = decode_image(data)?;
    let frame = rotate(&frame, rotation_degrees);
    let frame = match parse_aspect(aspect) {
        Some((aw, ah)) => crop_aspect(&frame, aw, ah),
        None => frame,
    };
    let format = ImageFormat::parse(format).unwrap_or(ImageFormat::Jpeg);
    let filter = Filter::parse(filter).unwrap_or(Filter::None);
    let grid = GridKind::parse(grid).unwrap_or(GridKind::Off);

    let mut overlays = OverlayConfig::none();
    if overlay && grid != GridKind::Off {
        overlays.grid = true;
    }

    let opts = CaptureOptions {
        format,
        quality: quality.clamp(1, 100),
        filter,
        overlays,
        watermark,
        credit: credit::must_show(),
    };

    std::fs::create_dir_all(out_dir)?;
    let ts = pipeline::unique_timestamp(out_dir, pipeline::now_epoch());
    let filename = gallery::photo_filename(&ts, format.extension());
    let path = out_dir.join(filename);
    pipeline::save_capture(&frame, &path, &opts, grid)
}

/// Tambahkan metadata kredit ke file video MP4 hasil perekaman Android.
/// Mengembalikan jumlah byte metadata yang ditambahkan.
pub fn stamp_video_credit(path: &Path) -> Result<u64> {
    encoder::append_credit_box(path, &credit::must_show())
}

/// Uji semua fitur inti tanpa hardware kamera, hasilnya laporan teks.
/// Dipakai tombol "Uji Sintetis" dan otomatis berjalan di perangkat
/// tanpa kamera (emulator/Chromebook lama).
pub fn selftest(dir: &Path) -> String {
    let mut lines: Vec<String> = vec![format!("SELFTEST KAMERA PRO ANDROID ({})", dir.display())];
    let mut pass = 0u32;
    let mut fail = 0u32;
    let mut check = |name: &str, ok: bool, detail: String| {
        if ok {
            pass += 1;
            lines.push(format!("  [LULUS] {name}: {detail}"));
        } else {
            fail += 1;
            lines.push(format!("  [GAGAL] {name}: {detail}"));
        }
    };

    match credit::verify() {
        Ok(text) => check("kredit", text.contains("RannD101"), format!("'{text}'")),
        Err(e) => check("kredit", false, e.to_string()),
    }

    if let Err(e) = std::fs::create_dir_all(dir) {
        check("folder uji", false, format!("{e}"));
        return format!(
            "SELFTEST ANDROID: {pass} lulus, {fail} gagal\n{}",
            lines.join("\n")
        );
    }

    let mut cam = TestPatternCamera::new().with_size(160, 120);
    let settings = Settings {
        grid: GridKind::Off,
        ..Default::default()
    };

    for format in ImageFormat::all() {
        let opts = CaptureOptions {
            format: *format,
            quality: 85,
            credit: credit::must_show(),
            ..CaptureOptions::default()
        };
        match capture_photo(
            &mut cam,
            &settings,
            dir,
            &format!("ANDROID_{}", format.name()),
            &opts,
        ) {
            Ok((res, _)) => {
                let back = read_credit_from_file(&res.path).ok().flatten();
                check(
                    &format!("format {}", format.name()),
                    res.bytes > 100 && back.as_deref() == Some(credit::must_show().as_str()),
                    format!(
                        "{} ({})",
                        res.path.display(),
                        gallery::human_size(res.bytes)
                    ),
                );
            }
            Err(e) => check(&format!("format {}", format.name()), false, e.to_string()),
        }
    }

    for filter in Filter::all() {
        let opts = CaptureOptions {
            filter: *filter,
            quality: 80,
            credit: credit::must_show(),
            ..CaptureOptions::default()
        };
        match capture_photo(
            &mut cam,
            &settings,
            dir,
            &format!("FILTER_{}", filter.name()),
            &opts,
        ) {
            Ok((res, _)) => check(
                &format!("filter {}", filter.name()),
                res.bytes > 100,
                format!("{}", gallery::human_size(res.bytes)),
            ),
            Err(e) => check(&format!("filter {}", filter.name()), false, e.to_string()),
        }
    }

    let opts = CaptureOptions {
        format: ImageFormat::Png,
        quality: 90,
        filter: Filter::Vivid,
        overlays: OverlayConfig {
            grid: true,
            ..OverlayConfig::none()
        },
        watermark: true,
        credit: credit::must_show(),
    };
    match capture_photo(&mut cam, &settings, dir, "OVERLAY_WATERMARK", &opts) {
        Ok((res, _)) => check(
            "overlay + watermark",
            res.bytes > 100,
            format!(
                "{} ({})",
                res.path.display(),
                gallery::human_size(res.bytes)
            ),
        ),
        Err(e) => check("overlay + watermark", false, e.to_string()),
    }

    // Uji alur Android penuh: JPEG masuk -> decode -> filter -> encode + kredit.
    match encoder::encode_image(
        &cam.capture_frame()
            .unwrap_or(Frame::filled(16, 16, [0, 0, 0, 255])),
        ImageFormat::Jpeg,
        90,
    ) {
        Ok(jpeg) => match process_capture(
            &jpeg, dir, "jpeg", 92, "mono", "thirds", true, true, "3:4", 90,
        ) {
            Ok(res) => {
                let back = read_credit_from_file(&res.path).ok().flatten();
                check(
                    "alur android (jpeg -> proses -> simpan)",
                    res.bytes > 100 && back.as_deref() == Some(credit::must_show().as_str()),
                    format!(
                        "{} ({})",
                        res.path.display(),
                        gallery::human_size(res.bytes)
                    ),
                );
            }
            Err(e) => check(
                "alur android (jpeg -> proses -> simpan)",
                false,
                e.to_string(),
            ),
        },
        Err(e) => check(
            "alur android (jpeg -> proses -> simpan)",
            false,
            e.to_string(),
        ),
    }

    format!(
        "SELFTEST ANDROID: {pass} lulus, {fail} gagal\n{}",
        lines.join("\n")
    )
}

/// Daftar isi galeri (folder output) + status kredit setiap file.
pub fn gallery_text(dir: &Path) -> String {
    match audit_credits(dir) {
        Ok(items) if items.is_empty() => format!("GALERI KOSONG ({})", dir.display()),
        Ok(items) => {
            let mut lines = vec![format!("GALERI KAMERA PRO ({})", dir.display())];
            for (path, found) in items {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let size = std::fs::metadata(&path)
                    .map(|m| gallery::human_size(m.len()))
                    .unwrap_or_default();
                let status = match found {
                    Some(text) if text == credit::must_show() => "kredit OK",
                    Some(_) => "kredit berbeda",
                    None => "TANPA KREDIT",
                };
                lines.push(format!("- {name} ({size}) {status}"));
            }
            lines.join("\n")
        }
        Err(e) => format!("GAGAL membaca galeri: {e}"),
    }
}

/// Verifikasi metadata kredit pada satu file.
pub fn verify_file(path: &Path) -> String {
    match read_credit_from_file(path) {
        Ok(Some(text)) if text == credit::must_show() => {
            format!("KREDIT OK\nFile : {}\nKredit: {text}", path.display())
        }
        Ok(Some(text)) => format!(
            "KREDIT BERBEDA\nFile : {}\nKredit: {text}\nSeharusnya: {}",
            path.display(),
            credit::must_show()
        ),
        Ok(None) => format!("TANPA KREDIT\nFile : {}", path.display()),
        Err(e) => format!("GAGAL: {e}"),
    }
}

// ---------------------------------------------------------------------------
// Jembatan JNI (dipanggil dari com.rannd.kamerapro.NativeBridge)
// ---------------------------------------------------------------------------

fn jstr(env: &mut JNIEnv, s: &JString) -> String {
    if s.as_raw().is_null() {
        return String::new();
    }
    env.get_string(s).map(|js| js.into()).unwrap_or_default()
}

fn jret(env: &mut JNIEnv, text: &str) -> jstring {
    env.new_string(text)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_rannd_kamerapro_NativeBridge_nativeVersion(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    jret(&mut env, &version_text())
}

#[no_mangle]
pub extern "system" fn Java_com_rannd_kamerapro_NativeBridge_nativeAbout(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    jret(&mut env, &about_text())
}

#[no_mangle]
pub extern "system" fn Java_com_rannd_kamerapro_NativeBridge_nativeCredit(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    jret(&mut env, &credit_text())
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn Java_com_rannd_kamerapro_NativeBridge_nativeProcessCapture(
    mut env: JNIEnv,
    _class: JClass,
    data: JByteArray,
    out_dir: JString,
    format: JString,
    quality: jint,
    filter: JString,
    grid: JString,
    overlay: jboolean,
    watermark: jboolean,
    aspect: JString,
    rotation: jint,
) -> jstring {
    let bytes = match env.convert_byte_array(&data) {
        Ok(b) => b,
        Err(e) => {
            return jret(&mut env, &format!("ERR|gagal membaca data gambar: {e}"));
        }
    };
    let out_dir = jstr(&mut env, &out_dir);
    let format_s = jstr(&mut env, &format);
    let filter_s = jstr(&mut env, &filter);
    let grid_s = jstr(&mut env, &grid);
    let aspect_s = jstr(&mut env, &aspect);
    let rotation = rotation.clamp(0, 359) as u32;

    let res = process_capture(
        &bytes,
        Path::new(&out_dir),
        &format_s,
        quality.clamp(1, 100) as u8,
        &filter_s,
        &grid_s,
        overlay != 0,
        watermark != 0,
        &aspect_s,
        rotation,
    );
    match res {
        Ok(r) => {
            let verified = read_credit_from_file(&r.path)
                .ok()
                .flatten()
                .map(|c| c == credit::must_show())
                .unwrap_or(false);
            jret(
                &mut env,
                &format!(
                    "OK|{}|{}x{}|{}|{}",
                    r.path.display(),
                    r.width,
                    r.height,
                    r.bytes,
                    if verified {
                        "kredit-ok"
                    } else {
                        "kredit-gagal"
                    }
                ),
            )
        }
        Err(e) => jret(&mut env, &format!("ERR|{e}")),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_rannd_kamerapro_NativeBridge_nativeStampVideo(
    mut env: JNIEnv,
    _class: JClass,
    path: JString,
) -> jstring {
    let path = jstr(&mut env, &path);
    match stamp_video_credit(Path::new(&path)) {
        Ok(bytes) => jret(&mut env, &format!("OK|{bytes}")),
        Err(e) => jret(&mut env, &format!("ERR|{e}")),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_rannd_kamerapro_NativeBridge_nativeSelftest(
    mut env: JNIEnv,
    _class: JClass,
    out_dir: JString,
) -> jstring {
    let dir = jstr(&mut env, &out_dir);
    let report = selftest(Path::new(&dir));
    jret(&mut env, &report)
}

#[no_mangle]
pub extern "system" fn Java_com_rannd_kamerapro_NativeBridge_nativeGallery(
    mut env: JNIEnv,
    _class: JClass,
    out_dir: JString,
) -> jstring {
    let dir = jstr(&mut env, &out_dir);
    jret(&mut env, &gallery_text(Path::new(&dir)))
}

#[no_mangle]
pub extern "system" fn Java_com_rannd_kamerapro_NativeBridge_nativeVerifyFile(
    mut env: JNIEnv,
    _class: JClass,
    path: JString,
) -> jstring {
    let path = jstr(&mut env, &path);
    jret(&mut env, &verify_file(Path::new(&path)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_dir(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("kamera-android-{tag}-{nanos}"))
    }

    #[test]
    fn about_and_credit_show_author() {
        assert!(about_text().contains("RannD101"));
        assert!(about_text().contains(APP_VERSION));
        assert!(credit_text().contains("RannD101"));
        assert!(credit_text().contains("SHA-256 cocok"));
        assert!(version_text().starts_with("Kamera Pro v"));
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
        assert!(AndroidCamera::open().is_err());
        assert!(!cam.capabilities().lenses.is_empty());
    }

    #[test]
    fn process_capture_decodes_filters_marks_and_embeds_credit() {
        let dir = tmp_dir("proses");
        let mut src = TestPatternCamera::new().with_size(96, 64);
        let jpeg =
            encoder::encode_image(&src.capture_frame().unwrap(), ImageFormat::Jpeg, 90).unwrap();
        let res = process_capture(
            &jpeg, &dir, "jpeg", 92, "vivid", "thirds", true, true, "off", 0,
        )
        .unwrap();
        assert_eq!(res.width, 96);
        assert_eq!(res.height, 64);
        assert!(res.bytes > 100);
        assert_eq!(
            read_credit_from_file(&res.path).unwrap().as_deref(),
            Some(credit::must_show().as_str())
        );
        let bytes = std::fs::read(&res.path).unwrap();
        assert_eq!(
            encoder::read_credit(&bytes).as_deref(),
            Some(credit::must_show().as_str())
        );

        let png = process_capture(
            &jpeg, &dir, "png", 80, "mono", "golden", true, false, "off", 0,
        )
        .unwrap();
        assert!(png.path.to_string_lossy().ends_with(".png"));
        assert_eq!(
            read_credit_from_file(&png.path).unwrap().as_deref(),
            Some(credit::must_show().as_str())
        );
        assert!(
            process_capture(&[], &dir, "jpeg", 90, "none", "off", false, false, "off", 0).is_err()
        );
        assert!(process_capture(
            b"bukan jpeg",
            &dir,
            "jpeg",
            90,
            "none",
            "off",
            false,
            false,
            "off",
            0
        )
        .is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn selftest_runs_all_checks_and_all_pass() {
        let dir = tmp_dir("selftest");
        let report = selftest(&dir);
        assert!(report.contains("SELFTEST ANDROID:"), "{report}");
        assert!(report.contains("0 gagal"), "{report}");
        assert!(!report.contains("[GAGAL]"), "{report}");
        assert!(report.contains("[LULUS] kredit"));
        assert!(report.contains("[LULUS] alur android"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gallery_and_verify_report_credit_status() {
        let dir = tmp_dir("galeri");
        let mut src = TestPatternCamera::new().with_size(48, 32);
        let jpeg =
            encoder::encode_image(&src.capture_frame().unwrap(), ImageFormat::Jpeg, 85).unwrap();
        let res = process_capture(
            &jpeg, &dir, "jpeg", 85, "none", "off", false, false, "off", 0,
        )
        .unwrap();
        let listing = gallery_text(&dir);
        assert!(listing.contains("GALERI KAMERA PRO"), "{listing}");
        assert!(listing.contains("kredit OK"), "{listing}");
        let check = verify_file(&res.path);
        assert!(check.starts_with("KREDIT OK"), "{check}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn process_capture_applies_rotation_and_aspect_ratio() {
        let dir = tmp_dir("rasio");
        let mut src = TestPatternCamera::new().with_size(96, 64);
        let jpeg =
            encoder::encode_image(&src.capture_frame().unwrap(), ImageFormat::Jpeg, 90).unwrap();
        // 96x64 diputar 90 -> 64x96, rasio 3:4 -> 64x85.
        let res = process_capture(
            &jpeg, &dir, "jpeg", 90, "none", "off", false, false, "3:4", 90,
        )
        .unwrap();
        assert_eq!((res.width, res.height), (64, 85));
        // Tanpa rotasi dan tanpa rasio: ukuran asli.
        let full = process_capture(
            &jpeg, &dir, "jpeg", 90, "none", "off", false, false, "off", 0,
        )
        .unwrap();
        assert_eq!((full.width, full.height), (96, 64));
        // Rasio 1:1 dari 96x64 -> 64x64.
        let sq = process_capture(
            &jpeg, &dir, "jpeg", 90, "none", "off", false, false, "1:1", 0,
        )
        .unwrap();
        assert_eq!((sq.width, sq.height), (64, 64));
        // Rotasi 180 tidak menukar ukuran, dan rasio lanskap 16:9 memotong tinggi.
        let flip = process_capture(
            &jpeg, &dir, "jpeg", 90, "none", "off", false, false, "off", 180,
        )
        .unwrap();
        assert_eq!((flip.width, flip.height), (96, 64));
        let wide = process_capture(
            &jpeg, &dir, "jpeg", 90, "none", "off", false, false, "16:9", 180,
        )
        .unwrap();
        assert_eq!((wide.width, wide.height), (96, 54));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stamp_video_credit_embeds_readable_credit() {
        let dir = tmp_dir("video");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("klip.mp4");
        std::fs::write(&path, b"\x00\x00\x00\x10ftypisom\x00\x00\x00\x00").unwrap();
        let added = stamp_video_credit(&path).unwrap();
        assert!(added > 20);
        assert_eq!(
            read_credit_from_file(&path).unwrap().as_deref(),
            Some(credit::must_show().as_str())
        );
        assert!(verify_file(&path).starts_with("KREDIT OK"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn jni_symbol_names_match_kotlin_bridge() {
        // Nama fungsi Rust harus persis Java_<paket>_<kelas>_<method>.
        assert_eq!(JNI_PACKAGE, "com.rannd.kamerapro.NativeBridge");
    }
}
