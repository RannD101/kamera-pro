//! Pipeline pengambilan gambar: capture foto, burst, timelapse/intervalometer,
//! exposure bracketing, dan perekaman video.
//!
//! Alur satu jepretan:
//! 1. [`camera_core::apply_settings`] menerapkan setting yang didukung kamera
//!    (yang tidak didukung hanya jadi peringatan, bukan gagal).
//! 2. `capture_frame()` mengambil frame RGBA8 dari perangkat (atau dari
//!    `TestPatternCamera` bila tidak ada hardware).
//! 3. [`render`] menerapkan filter, overlay, dan watermark kredit opsional.
//! 4. [`encoder`] meng-encode JPEG/PNG/BMP/PPM dan menanam metadata kredit
//!    pembuat di dalam file.
//!
//! Semua fungsi berjalan di CPU tanpa GPU, sehingga berguna di perangkat
//! mana pun.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use camera_core::{apply_settings, credit, ApplyReport, GridKind, Settings};
use camera_hal::{CameraDevice, Frame, PhotoFormat, PreviewConfig, Result, VideoConfig};
use encoder::{
    clamp_bitrate, encode_image_with_credit, read_credit, resolve_engine, start_video, validate,
    ImageFormat, VideoEngine, VideoOutput, VideoWriter,
};
use gallery::{photo_filename, photo_filename_indexed, video_filename_ext};
use render::{apply_filter, apply_overlays, draw_watermark, resize_nearest, Filter, OverlayConfig};

// ---------------------------------------------------------------------------
// Perencanaan burst / timelapse / bracketing
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct BurstPlan {
    pub count: u32,
    pub interval_ms: u32,
}

#[derive(Debug, Clone)]
pub struct TimelapsePlan {
    pub interval_secs: f32,
    pub total_shots: u32,
    /// FPS video hasil akhir (umumnya 24/30).
    pub output_fps: u32,
}

impl TimelapsePlan {
    /// Durasi video hasil akhir dalam detik.
    pub fn output_duration_secs(&self) -> f32 {
        self.total_shots as f32 / self.output_fps as f32
    }

    /// Total waktu pengambilan di lapangan dalam detik.
    pub fn capture_duration_secs(&self) -> f32 {
        self.interval_secs * self.total_shots as f32
    }
}

/// Rencana bracketing: daftar exposure compensation (EV) yang akan diambil,
/// mis. steps=3, ev_step=1.0 -> [-1.0, 0.0, 1.0] untuk HDR.
pub fn bracketing_evs(steps: u32, ev_step: f32) -> Vec<f32> {
    if steps == 0 {
        return Vec::new();
    }
    let half = (steps as f32 - 1.0) / 2.0;
    (0..steps).map(|i| (i as f32 - half) * ev_step).collect()
}

/// Terapkan satu langkah bracketing ke setting dasar.
pub fn with_ev(base: &Settings, ev: f32) -> Settings {
    let mut s = base.clone();
    s.exposure_comp_ev = (base.exposure_comp_ev + ev).clamp(-4.0, 4.0);
    s
}

// ---------------------------------------------------------------------------
// Opsi hasil capture
// ---------------------------------------------------------------------------

/// Opsi pemrosesan dan peng-encode-an hasil capture.
#[derive(Debug, Clone)]
pub struct CaptureOptions {
    pub format: ImageFormat,
    /// Kualitas JPEG/PNG 1..=100.
    pub quality: u8,
    pub filter: Filter,
    /// Overlay yang dibakar ke foto; default [`OverlayConfig::none`].
    pub overlays: OverlayConfig,
    /// Bakar watermark kredit di pojok kanan bawah foto.
    pub watermark: bool,
    /// Teks kredit yang ditanam di metadata file.
    pub credit: String,
}

impl Default for CaptureOptions {
    fn default() -> Self {
        Self {
            format: ImageFormat::Jpeg,
            quality: 92,
            filter: Filter::None,
            overlays: OverlayConfig::none(),
            watermark: false,
            credit: credit::must_show(),
        }
    }
}

impl CaptureOptions {
    /// Opsi dengan format tertentu, kredit diambil dari modul kredit terenkripsi.
    pub fn with_format(format: ImageFormat) -> Self {
        Self {
            format,
            ..Self::default()
        }
    }
}

/// Hasil satu file yang berhasil disimpan.
#[derive(Debug, Clone)]
pub struct CaptureResult {
    pub path: PathBuf,
    pub format: ImageFormat,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
    /// Teks kredit yang ditanam di metadata file.
    pub credit: String,
}

/// Format gambar yang dipakai untuk [`PhotoFormat`] perangkat.
/// HEIF dipetakan ke PNG dan RAW ke PPM (lossless 8-bit) agar semua
/// perangkat bisa menyimpan tanpa codec eksternal.
pub fn image_format_for(photo: PhotoFormat) -> ImageFormat {
    match photo {
        PhotoFormat::Jpeg => ImageFormat::Jpeg,
        PhotoFormat::Heif => ImageFormat::Png,
        PhotoFormat::RawDng => ImageFormat::Ppm,
        PhotoFormat::JpegPlusRaw => ImageFormat::Jpeg,
    }
}

/// Timestamp nama file dalam waktu lokal (UTC+7 untuk perangkat Indonesia?
/// tidak: memakai jam sistem apa adanya) dengan format `YYYYMMDD_HHMMSS`.
pub fn timestamp_now() -> String {
    format_timestamp(now_epoch())
}

/// Detik Unix sekarang.
pub fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Cari timestamp `YYYYMMDD_HHMMSS` yang belum dipakai di `dir`.
///
/// Mulai dari `epoch_secs` dan maju satu detik setiap kali sudah ada file
/// `IMG_<ts>*`, `VID_<ts>*`, atau `PRE_<ts>*`, supaya beberapa batch yang
/// jalan dalam detik yang sama (burst lalu timelapse lalu bracket) tidak
/// saling menimpa.
pub fn unique_timestamp(dir: &Path, epoch_secs: u64) -> String {
    let existing: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();
    for offset in 0..3600u64 {
        let ts = format_timestamp(epoch_secs + offset);
        let conflict = existing.iter().any(|name| {
            name.starts_with(&format!("IMG_{ts}"))
                || name.starts_with(&format!("VID_{ts}"))
                || name.starts_with(&format!("PRE_{ts}"))
        });
        if !conflict {
            return ts;
        }
    }
    format_timestamp(epoch_secs)
}

/// Format detik epoch menjadi `YYYYMMDD_HHMMSS` (UTC+7, WIB).
pub fn format_timestamp(epoch_secs: u64) -> String {
    // Konversi sipil yang benar untuk tanggal Gregorian (Algoritma Howard Hinnant).
    let local = epoch_secs + 7 * 3600; // WIB = UTC+7
    let days = local / 86_400;
    let rem = local % 86_400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);

    let z = days as i64 + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let mth = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = if mth <= 2 { y + 1 } else { y };
    format!("{year:04}{mth:02}{d:02}_{h:02}{m:02}{s:02}")
}

// ---------------------------------------------------------------------------
// Pemrosesan & penyimpanan satu frame
// ---------------------------------------------------------------------------

/// Terapkan filter, overlay, dan watermark ke frame lalu encode dengan
/// metadata kredit. Tidak menulis ke disk (dipakai test & preview).
pub fn render_final(frame: &Frame, opts: &CaptureOptions, grid: GridKind) -> Result<Vec<u8>> {
    let mut f = frame.clone();
    apply_filter(&mut f, opts.filter);
    if opts.overlays.grid
        || opts.overlays.zebra
        || opts.overlays.focus_peaking
        || opts.overlays.histogram
    {
        apply_overlays(&mut f, &opts.overlays, grid);
    }
    if opts.watermark {
        draw_watermark(&mut f, &opts.credit, [255, 255, 255, 230]);
    }
    encode_image_with_credit(&f, opts.format, opts.quality, &opts.credit)
}

/// Proses frame dan simpan ke `path` (folder otomatis dibuat).
pub fn save_capture(
    frame: &Frame,
    path: &Path,
    opts: &CaptureOptions,
    grid: GridKind,
) -> Result<CaptureResult> {
    let bytes = render_final(frame, opts, grid)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(path, &bytes)?;
    Ok(CaptureResult {
        path: path.to_path_buf(),
        format: opts.format,
        width: frame.width,
        height: frame.height,
        bytes: bytes.len() as u64,
        credit: opts.credit.clone(),
    })
}

/// Ambil satu foto: terapkan setting, capture frame, proses, simpan.
pub fn capture_photo(
    cam: &mut dyn CameraDevice,
    settings: &Settings,
    out_dir: &Path,
    timestamp: &str,
    opts: &CaptureOptions,
) -> Result<(CaptureResult, ApplyReport)> {
    let report = apply_settings(cam, settings);
    let frame = cam.capture_frame()?;
    let filename = photo_filename(timestamp, opts.format.extension());
    let result = save_capture(&frame, &out_dir.join(filename), opts, settings.grid)?;
    Ok((result, report))
}

/// Ambil beberapa foto beruntun (burst).
pub fn capture_burst(
    cam: &mut dyn CameraDevice,
    settings: &Settings,
    out_dir: &Path,
    timestamp: &str,
    plan: &BurstPlan,
    opts: &CaptureOptions,
) -> Result<Vec<CaptureResult>> {
    if plan.count == 0 {
        return Ok(Vec::new());
    }
    let report = apply_settings(cam, settings);
    drop(report); // warning setting tidak menggagalkan burst
    let mut results = Vec::with_capacity(plan.count as usize);
    for i in 0..plan.count {
        let frame = cam.capture_frame()?;
        let filename = photo_filename_indexed(timestamp, i + 1, opts.format.extension());
        results.push(save_capture(
            &frame,
            &out_dir.join(filename),
            opts,
            settings.grid,
        )?);
        if plan.interval_ms > 0 && i + 1 < plan.count {
            std::thread::sleep(Duration::from_millis(plan.interval_ms as u64));
        }
    }
    Ok(results)
}

/// Ambil rangkaian foto timelapse; interval antar jepretan dihormati.
pub fn capture_timelapse(
    cam: &mut dyn CameraDevice,
    settings: &Settings,
    out_dir: &Path,
    timestamp: &str,
    plan: &TimelapsePlan,
    opts: &CaptureOptions,
) -> Result<Vec<CaptureResult>> {
    if plan.total_shots == 0 {
        return Ok(Vec::new());
    }
    let _ = apply_settings(cam, settings);
    let mut results = Vec::with_capacity(plan.total_shots as usize);
    for i in 0..plan.total_shots {
        let frame = cam.capture_frame()?;
        let filename = photo_filename_indexed(timestamp, i + 1, opts.format.extension());
        results.push(save_capture(
            &frame,
            &out_dir.join(filename),
            opts,
            settings.grid,
        )?);
        if plan.interval_secs > 0.0 && i + 1 < plan.total_shots {
            std::thread::sleep(Duration::from_secs_f32(plan.interval_secs));
        }
    }
    Ok(results)
}

/// Ambil beberapa foto dengan exposure berbeda (bracketing HDR).
pub fn capture_bracketed(
    cam: &mut dyn CameraDevice,
    settings: &Settings,
    out_dir: &Path,
    timestamp: &str,
    steps: u32,
    ev_step: f32,
    opts: &CaptureOptions,
) -> Result<Vec<(f32, CaptureResult)>> {
    let evs = bracketing_evs(steps, ev_step);
    let mut results = Vec::with_capacity(evs.len());
    for (i, ev) in evs.iter().enumerate() {
        let shot_settings = with_ev(settings, *ev);
        let _ = apply_settings(cam, &shot_settings);
        let frame = cam.capture_frame()?;
        let filename = photo_filename_indexed(timestamp, (i + 1) as u32, opts.format.extension());
        let res = save_capture(&frame, &out_dir.join(filename), opts, settings.grid)?;
        results.push((*ev, res));
    }
    Ok(results)
}

// ---------------------------------------------------------------------------
// Video
// ---------------------------------------------------------------------------

/// Rekam video `frames` frame sesuai `video_cfg` dan simpan ke `out_dir`.
/// Ukuran frame kamera otomatis dipaskan ke ukuran mode video.
pub fn record_video(
    cam: &mut dyn CameraDevice,
    settings: &Settings,
    video_cfg: &VideoConfig,
    out_dir: &Path,
    timestamp: &str,
    frames: u32,
    engine: VideoEngine,
) -> Result<VideoOutput> {
    let cfg = clamp_bitrate(video_cfg);
    validate(&cfg)?;
    let _ = apply_settings(cam, settings);

    let (w, h) = (cfg.mode.width, cfg.mode.height);
    let lens_id = cam
        .capabilities()
        .lenses
        .first()
        .map(|l| l.id.clone())
        .unwrap_or_else(|| "0".into());
    // Minta ukuran preview sesuai mode video; kamera yang tidak mendukung
    // akan di-resize di bawah sehingga tetap jalan.
    let _ = cam.start_preview(PreviewConfig {
        width: w,
        height: h,
        lens_id,
    });

    let ext = match resolve_engine(engine) {
        VideoEngine::Ffmpeg => "mp4",
        _ => "avi",
    };
    let path = out_dir.join(video_filename_ext(timestamp, ext));
    let credit = credit::must_show();
    let mut writer: Box<dyn VideoWriter> =
        start_video(&path, w, h, cfg.mode.fps, cfg.bitrate_mbps, &credit, engine)?;

    for _ in 0..frames {
        let frame = cam.capture_frame()?;
        let frame = if frame.width == w && frame.height == h {
            frame
        } else {
            resize_nearest(&frame, w, h)
        };
        writer.write_frame(&frame)?;
    }
    let out = writer.finish()?;
    cam.stop_preview();
    Ok(out)
}

// ---------------------------------------------------------------------------
// Verifikasi kredit file
// ---------------------------------------------------------------------------

/// Baca metadata kredit dari file media di disk.
pub fn read_credit_from_file(path: &Path) -> Result<Option<String>> {
    let bytes = std::fs::read(path)?;
    Ok(read_credit(&bytes))
}

/// Daftar file di folder output beserta status kreditnya.
pub fn audit_credits(dir: &Path) -> Result<Vec<(PathBuf, Option<String>)>> {
    let files = gallery::list_media(dir)?;
    let mut out = Vec::with_capacity(files.len());
    for f in files {
        let credit = read_credit_from_file(&f)?;
        out.push((f, credit));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Test
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use camera_hal::{CameraError, TestPatternCamera, VideoCodec, VideoMode};

    fn tmp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "kamera-pro-pipe-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn video_cfg() -> VideoConfig {
        VideoConfig {
            mode: VideoMode {
                width: 320,
                height: 240,
                fps: 24,
                codec: VideoCodec::H264,
                max_bitrate_mbps: 8,
            },
            bitrate_mbps: 4,
            audio_gain_db: 0.0,
        }
    }

    #[test]
    fn bracketing_is_symmetric() {
        assert_eq!(bracketing_evs(3, 1.0), vec![-1.0, 0.0, 1.0]);
        assert_eq!(bracketing_evs(5, 0.5), vec![-1.0, -0.5, 0.0, 0.5, 1.0]);
        assert!(bracketing_evs(0, 1.0).is_empty());
    }

    #[test]
    fn unique_timestamp_skips_existing_files() {
        let dir = tmp_dir("uniq");
        // 2026-12-25 12:00:00 UTC = 20261225_190000 WIB
        assert_eq!(unique_timestamp(&dir, 1_798_200_000), "20261225_190000");
        std::fs::write(dir.join("IMG_20261225_190000.jpg"), b"x").unwrap();
        assert_eq!(unique_timestamp(&dir, 1_798_200_000), "20261225_190001");
        std::fs::write(dir.join("VID_20261225_190001.avi"), b"x").unwrap();
        assert_eq!(unique_timestamp(&dir, 1_798_200_000), "20261225_190002");
        std::fs::write(dir.join("PRE_20261225_190002.png"), b"x").unwrap();
        assert_eq!(unique_timestamp(&dir, 1_798_200_000), "20261225_190003");
    }

    #[test]
    fn timelapse_math() {
        let plan = TimelapsePlan {
            interval_secs: 2.0,
            total_shots: 300,
            output_fps: 30,
        };
        assert_eq!(plan.output_duration_secs(), 10.0);
        assert_eq!(plan.capture_duration_secs(), 600.0);
    }

    #[test]
    fn photo_format_mapping() {
        assert_eq!(image_format_for(PhotoFormat::Jpeg), ImageFormat::Jpeg);
        assert_eq!(image_format_for(PhotoFormat::Heif), ImageFormat::Png);
        assert_eq!(image_format_for(PhotoFormat::RawDng), ImageFormat::Ppm);
        assert_eq!(
            image_format_for(PhotoFormat::JpegPlusRaw),
            ImageFormat::Jpeg
        );
    }

    #[test]
    fn timestamp_format_is_wib() {
        // 2026-12-25 12:00:00 UTC = 2026-12-25 19:00:00 WIB
        assert_eq!(format_timestamp(1_798_200_000), "20261225_190000");
        // 0 = 1970-01-01 07:00:00 WIB
        assert_eq!(format_timestamp(0), "19700101_070000");
        assert_eq!(timestamp_now().len(), 15);
    }

    #[test]
    fn capture_photo_saves_file_with_credit_and_applies_settings() {
        let dir = tmp_dir("photo");
        let mut cam = TestPatternCamera::new().with_size(160, 120);
        let settings = Settings {
            grid: GridKind::Off,
            ..Default::default()
        };
        let mut opts = CaptureOptions::default();
        opts.format = ImageFormat::Jpeg;
        opts.quality = 85;

        let (res, report) =
            capture_photo(&mut cam, &settings, &dir, "20261225_190000", &opts).unwrap();
        assert!(report.is_clean());
        assert_eq!(res.path, dir.join("IMG_20261225_190000.jpg"));
        assert_eq!((res.width, res.height), (160, 120));
        assert!(res.bytes > 100);
        assert_eq!(res.format, ImageFormat::Jpeg);
        assert!(res.path.exists());

        let saved = read_credit_from_file(&res.path).unwrap();
        assert_eq!(saved.as_deref(), Some(opts.credit.as_str()));
        assert!(opts.credit.contains("Rann"));

        // File benar-benar bisa didekode sebagai JPEG.
        let bytes = std::fs::read(&res.path).unwrap();
        assert_eq!(&bytes[..2], &[0xFF, 0xD8]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn render_final_applies_filter_and_watermark() {
        let mut cam = TestPatternCamera::new().with_size(200, 100);
        let frame = cam.capture_frame().unwrap();

        let plain = CaptureOptions {
            format: ImageFormat::Png,
            ..Default::default()
        };
        let mut mono = plain.clone();
        mono.filter = Filter::Monochrome;
        let mut marked = plain.clone();
        marked.watermark = true;

        let a = render_final(&frame, &plain, GridKind::Off).unwrap();
        let b = render_final(&frame, &mono, GridKind::Off).unwrap();
        let c = render_final(&frame, &marked, GridKind::Off).unwrap();
        assert_ne!(a, b, "filter harus mengubah hasil");
        assert_ne!(a, c, "watermark harus mengubah hasil");
        assert!(c.len() > a.len(), "watermark menambah piksel teks");
        assert_eq!(read_credit(&c).as_deref(), Some(plain.credit.as_str()));
    }

    #[test]
    fn overlays_are_burned_when_requested() {
        let mut cam = TestPatternCamera::new().with_size(200, 120);
        let frame = cam.capture_frame().unwrap();
        let plain = CaptureOptions {
            format: ImageFormat::Png,
            ..Default::default()
        };
        let mut over = plain.clone();
        over.overlays = OverlayConfig::default();
        let a = render_final(&frame, &plain, GridKind::RuleOfThirds).unwrap();
        let b = render_final(&frame, &over, GridKind::RuleOfThirds).unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn capture_burst_saves_numbered_files() {
        let dir = tmp_dir("burst");
        let mut cam = TestPatternCamera::new().with_size(64, 48);
        let settings = Settings {
            grid: GridKind::Off,
            ..Default::default()
        };
        let opts = CaptureOptions::with_format(ImageFormat::Png);
        let plan = BurstPlan {
            count: 3,
            interval_ms: 0,
        };
        let results =
            capture_burst(&mut cam, &settings, &dir, "20261225_190001", &plan, &opts).unwrap();
        assert_eq!(results.len(), 3);
        for (i, res) in results.iter().enumerate() {
            assert_eq!(
                res.path.file_name().unwrap().to_str().unwrap(),
                format!("IMG_20261225_190001_{:02}.png", i + 1)
            );
            assert!(res.path.exists());
            assert_eq!(
                read_credit_from_file(&res.path).unwrap().as_deref(),
                Some(opts.credit.as_str())
            );
        }
        let empty = capture_burst(
            &mut cam,
            &settings,
            &dir,
            "20261225_190002",
            &BurstPlan {
                count: 0,
                interval_ms: 0,
            },
            &opts,
        )
        .unwrap();
        assert!(empty.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn timelapse_and_bracketing_save_all_shots() {
        let dir = tmp_dir("tl");
        let mut cam = TestPatternCamera::new().with_size(64, 48);
        let settings = Settings {
            grid: GridKind::Off,
            ..Default::default()
        };
        let opts = CaptureOptions::with_format(ImageFormat::Jpeg);

        let plan = TimelapsePlan {
            interval_secs: 0.0,
            total_shots: 4,
            output_fps: 24,
        };
        let shots =
            capture_timelapse(&mut cam, &settings, &dir, "20261225_190010", &plan, &opts).unwrap();
        assert_eq!(shots.len(), 4);

        let evs =
            capture_bracketed(&mut cam, &settings, &dir, "20261225_190020", 3, 1.0, &opts).unwrap();
        assert_eq!(evs.len(), 3);
        assert_eq!(evs[0].0, -1.0);
        assert_eq!(evs[2].0, 1.0);

        let audit = audit_credits(&dir).unwrap();
        assert_eq!(audit.len(), 7);
        assert!(audit
            .iter()
            .all(|(_, c)| c.as_deref() == Some(opts.credit.as_str())));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn record_video_avi_works_everywhere() {
        let dir = tmp_dir("video-avi");
        let mut cam = TestPatternCamera::new().with_size(160, 120);
        let settings = Settings {
            grid: GridKind::Off,
            ..Default::default()
        };
        let out = record_video(
            &mut cam,
            &settings,
            &video_cfg(),
            &dir,
            "20261225_190030",
            6,
            VideoEngine::Avi,
        )
        .unwrap();
        assert_eq!(out.engine, "avi-mjpeg");
        assert_eq!(out.frames, 6);
        assert!(out.path.ends_with("VID_20261225_190030.avi"));
        assert!(out.bytes > 500);
        let credit = read_credit_from_file(&out.path).unwrap();
        assert_eq!(credit.as_deref(), Some(credit::must_show().as_str()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn record_video_auto_picks_available_engine() {
        let dir = tmp_dir("video-auto");
        let mut cam = TestPatternCamera::new().with_size(160, 120);
        let settings = Settings {
            grid: GridKind::Off,
            ..Default::default()
        };
        let out = record_video(
            &mut cam,
            &settings,
            &video_cfg(),
            &dir,
            "20261225_190040",
            4,
            VideoEngine::Auto,
        )
        .unwrap();
        assert_eq!(out.frames, 4);
        if encoder::ffmpeg_available() {
            assert_eq!(out.engine, "ffmpeg");
            assert!(out.path.to_string_lossy().ends_with(".mp4"));
        } else {
            assert_eq!(out.engine, "avi-mjpeg");
            assert!(out.path.to_string_lossy().ends_with(".avi"));
        }
        let credit = read_credit_from_file(&out.path).unwrap();
        assert_eq!(credit.as_deref(), Some(credit::must_show().as_str()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn record_video_rejects_invalid_cfg() {
        let dir = tmp_dir("video-bad");
        let mut cam = TestPatternCamera::new().with_size(64, 48);
        let settings = Settings::default();
        let mut cfg = video_cfg();
        cfg.mode.width = 0;
        assert!(matches!(
            record_video(&mut cam, &settings, &cfg, &dir, "x", 2, VideoEngine::Avi),
            Err(CameraError::OutOfRange(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
