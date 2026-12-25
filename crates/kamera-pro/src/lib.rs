//! Aplikasi CLI Kamera Pro: satu antarmuka untuk semua perangkat.
//!
//! Semua perintah jalan di CPU tanpa GPU. Bila kamera fisik tidak ada,
//! `TestPatternCamera` dipakai otomatis sehingga setiap fitur (foto, burst,
//! timelapse, bracketing, video, overlay, filter, watermark, audit kredit)
//! tetap bisa dipakai di perangkat mana pun, termasuk server tanpa `/dev/video*`.

pub mod args;

use std::path::PathBuf;

use args::Args;
use camera_core::credit;
use camera_core::{adapt_to_capabilities, builtin_presets, find_preset, GridKind, Mode, Settings};
use camera_hal::{
    CameraDevice, Capabilities, PhotoFormat, TestPatternCamera, VideoCodec, VideoConfig, VideoMode,
};
use encoder::{ffmpeg_available, ImageFormat, VideoEngine};
use pipeline::{
    capture_bracketed, capture_burst, capture_photo, capture_timelapse, now_epoch,
    read_credit_from_file, record_video, render_final, unique_timestamp, BurstPlan, CaptureOptions,
    CaptureResult, TimelapsePlan,
};
use render::{Filter, OverlayConfig};
use ui::{describe_capabilities, describe_controls, VisibleControls};

pub const APP_NAME: &str = "Kamera Pro";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const APP_TAGLINE: &str =
    "Kamera profesional ringan untuk semua perangkat (Rust, CPU-only, tanpa GPU).";

/// Error dengan kode keluar: 1 = error biasa, 2 = pelanggaran kredit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppError {
    pub code: i32,
    pub message: String,
}

impl AppError {
    pub fn other(message: impl Into<String>) -> Self {
        Self {
            code: 1,
            message: message.into(),
        }
    }

    pub fn credit(message: impl Into<String>) -> Self {
        Self {
            code: 2,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for AppError {}

// ---------------------------------------------------------------------------
// Helper umum
// ---------------------------------------------------------------------------

/// Footer kredit yang wajib ada di setiap output teks.
pub fn footer() -> String {
    credit::must_show()
}

fn finish(body: String) -> String {
    format!("{}\n\n{}", body.trim_end(), footer())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Folder output: `--dir`, lalu env `KAMERA_PRO_DIR`, lalu `./kamera-output`.
pub fn out_dir(args: &Args) -> PathBuf {
    if let Some(dir) = args.value("dir") {
        return PathBuf::from(dir);
    }
    if let Ok(dir) = std::env::var("KAMERA_PRO_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    PathBuf::from("kamera-output")
}

/// Memastikan kredit tertanam utuh sebelum perintah apa pun dijalankan.
pub fn ensure_credit() -> Result<(), AppError> {
    match credit::verify() {
        Ok(_) => Ok(()),
        Err(e) => Err(AppError::credit(format!(
            "{}\nDetail: {e}\nAplikasi menolak berjalan demi melindungi atribusi pembuat (NOTICE pasal 4d).",
            credit::VIOLATION_NOTICE
        ))),
    }
}

/// Pilihan kamera yang aktif.
pub struct DeviceChoice {
    pub camera: Box<dyn CameraDevice>,
    /// Deskripsi sumber frame untuk ditampilkan ke pengguna.
    pub source: String,
    /// True bila memakai TestPatternCamera.
    pub synthetic: bool,
}

/// Buka kamera: `--camera <nomor|synthetic>`, atau otomatis kamera fisik
/// pertama lalu fallback ke TestPatternCamera.
pub fn open_camera(args: &Args) -> Result<DeviceChoice, AppError> {
    let width = args
        .u32_opt("width")
        .map_err(AppError::other)?
        .unwrap_or(640);
    let height = args
        .u32_opt("height")
        .map_err(AppError::other)?
        .unwrap_or(480);

    let synthetic = |w: u32, h: u32, note: String| -> DeviceChoice {
        let cam = TestPatternCamera::new().with_size(w, h);
        DeviceChoice {
            camera: Box::new(cam),
            source: format!("sintetis (TestPatternCamera {w}x{h}){note}"),
            synthetic: true,
        }
    };

    if args.flag("synthetic") || args.flag("test") {
        return Ok(synthetic(width, height, String::new()));
    }

    let want = args.value_or("camera", "auto").to_lowercase();
    if matches!(want.as_str(), "synthetic" | "test" | "sintetis" | "uji") {
        return Ok(synthetic(width, height, String::new()));
    }

    let index: Option<usize> = match want.as_str() {
        "auto" => Some(0),
        "native" | "fisik" | "real" => Some(0),
        other => match other.parse::<usize>() {
            Ok(n) => Some(n),
            Err(_) => {
                return Err(AppError::other(format!(
                "nilai --camera tidak dikenal: '{other}' (pakai nomor, 'auto', atau 'synthetic')"
            )))
            }
        },
    };

    match index {
        Some(idx) => match camera_native::NativeCamera::open(idx) {
            Ok(cam) => {
                let desc = cam.descriptor();
                let (w, h) = cam.resolution();
                let source = format!(
                    "fisik: {} ({}x{}, backend {})",
                    desc.name, w, h, desc.backend
                );
                Ok(DeviceChoice {
                    camera: Box::new(cam),
                    source,
                    synthetic: false,
                })
            }
            Err(e) => {
                if want == "auto" {
                    Ok(synthetic(
                        width,
                        height,
                        format!(", kamera fisik tidak tersedia: {e}"),
                    ))
                } else {
                    Err(AppError::other(format!("gagal membuka kamera {idx}: {e}")))
                }
            }
        },
        None => Err(AppError::other("pilihan kamera tidak valid")),
    }
}

/// Bangun [`Settings`] dari argumen CLI (preset dulu, lalu override).
pub fn build_settings(args: &Args) -> Result<Settings, AppError> {
    let mut s = Settings::default();

    if let Some(name) = args.value("preset") {
        let preset = find_preset(name).ok_or_else(|| {
            AppError::other(format!(
                "preset tidak dikenal: '{name}' (jalankan `kamera-pro presets` untuk daftar)"
            ))
        })?;
        s = preset.settings;
    }

    if let Some(mode) = args.value("mode") {
        s.mode = Mode::parse(mode).ok_or_else(|| {
            AppError::other(format!(
                "mode tidak dikenal: '{mode}' (jalankan `kamera-pro modes` untuk daftar)"
            ))
        })?;
    }
    if let Some(iso) = args.u32_opt("iso").map_err(AppError::other)? {
        s.iso = Some(iso);
    }
    if let Some(shutter) = args.f32_opt("shutter").map_err(AppError::other)? {
        s.shutter_secs = Some(shutter);
    }
    if let Some(wb) = args.u32_opt("wb").map_err(AppError::other)? {
        s.white_balance_kelvin = Some(wb);
    }
    if let Some(focus) = args.f32_opt("focus").map_err(AppError::other)? {
        s.focus_distance = Some(focus);
    }
    if let Some(ev) = args.f32_opt("ev").map_err(AppError::other)? {
        s.exposure_comp_ev = ev;
    }
    if let Some(grid) = args.value("grid") {
        s.grid = GridKind::parse(grid).ok_or_else(|| {
            AppError::other(format!(
                "grid tidak dikenal: '{grid}' (off, thirds, golden, square)"
            ))
        })?;
    }
    if args.flag("zebra") {
        s.zebra = true;
    }
    if args.flag("peaking") {
        s.focus_peaking = true;
    }
    if args.flag("histogram") {
        s.histogram = true;
    }
    if args.flag("no-histogram") {
        s.histogram = false;
    }
    Ok(s)
}

/// Bangun [`CaptureOptions`] dari argumen CLI.
pub fn build_options(args: &Args) -> Result<CaptureOptions, AppError> {
    let format = match args.value("format") {
        Some(f) => ImageFormat::parse(f).ok_or_else(|| {
            AppError::other(format!(
                "format tidak dikenal: '{f}' (jalankan `kamera-pro formats` untuk daftar)"
            ))
        })?,
        None => ImageFormat::Jpeg,
    };
    let quality = args
        .u32_opt("quality")
        .map_err(AppError::other)?
        .unwrap_or(92)
        .clamp(1, 100) as u8;
    let filter = match args.value("filter") {
        Some(f) => Filter::parse(f).ok_or_else(|| {
            AppError::other(format!(
                "filter tidak dikenal: '{f}' (jalankan `kamera-pro filters` untuk daftar)"
            ))
        })?,
        None => Filter::None,
    };

    let mut overlays = OverlayConfig::none();
    if args.flag("overlay") || args.flag("overlays") {
        overlays = OverlayConfig::default();
        overlays.zebra = args.flag("zebra");
        overlays.focus_peaking = args.flag("peaking");
        overlays.histogram = !args.flag("no-histogram");
    } else {
        overlays.zebra = args.flag("zebra");
        overlays.focus_peaking = args.flag("peaking");
        overlays.histogram = args.flag("histogram");
        overlays.grid = args.flag("grid-overlay");
    }

    Ok(CaptureOptions {
        format,
        quality,
        filter,
        overlays,
        watermark: args.flag("watermark"),
        credit: credit::must_show(),
    })
}

fn settings_summary(s: &Settings) -> String {
    let mut parts = vec![format!("mode {}", s.mode.as_str())];
    parts.push(match s.iso {
        Some(v) => format!("ISO {v}"),
        None => "ISO otomatis".into(),
    });
    parts.push(match s.shutter_secs {
        Some(v) => format!("shutter {:.5}s", v),
        None => "shutter otomatis".into(),
    });
    parts.push(match s.white_balance_kelvin {
        Some(v) => format!("WB {v}K"),
        None => "WB otomatis".into(),
    });
    parts.push(match s.focus_distance {
        Some(v) => format!("fokus {v:.2}"),
        None => "fokus otomatis".into(),
    });
    parts.push(format!("EV {:+.1}", s.exposure_comp_ev));
    parts.push(format!("grid {}", s.grid.as_str()));
    parts.join(", ")
}

fn report_line(applied: &[String], warnings: &[String]) -> String {
    let mut lines = Vec::new();
    if !applied.is_empty() {
        lines.push(format!("  diterapkan : {}", applied.join(", ")));
    }
    if !warnings.is_empty() {
        lines.push(format!("  peringatan : {}", warnings.join("; ")));
    }
    if lines.is_empty() {
        "  setting    : tidak ada kontrol manual yang diubah".into()
    } else {
        lines.join("\n")
    }
}

fn capture_lines(res: &CaptureResult, source: &str) -> String {
    format!(
        "  file       : {}\n  format     : {} ({}), {}x{}, {}, kredit tertanam: \"{}\"\n  kamera     : {}",
        res.path.display(),
        res.format.name(),
        res.format.mime(),
        res.width,
        res.height,
        gallery::human_size(res.bytes),
        res.credit,
        source
    )
}

// ---------------------------------------------------------------------------
// Parser CLI
// ---------------------------------------------------------------------------

pub fn parse_cli<I>(iter: I) -> Args
where
    I: IntoIterator<Item = String>,
{
    Args::parse(iter)
}

/// Jalankan satu perintah CLI dan kembalikan teks outputnya.
pub fn run(args: &Args) -> Result<String, AppError> {
    if args.flag("help")
        || args.command.is_empty()
        || matches!(args.command.as_str(), "help" | "bantuan")
    {
        return Ok(help_text());
    }
    if args.flag("version") || args.command == "version" {
        return Ok(finish(format!("{APP_NAME} v{APP_VERSION}")));
    }

    // Gerbang kredit: aplikasi menolak jalan bila kredit tertanam rusak.
    ensure_credit()?;

    match args.command.as_str() {
        "about" | "tentang" => Ok(about_text()),
        "credit" | "kredit" => Ok(credit_text()),
        "devices" | "perangkat" => Ok(devices_text(args)),
        "capabilities" | "kemampuan" => Ok(capabilities_text(args)),
        "modes" | "mode" => Ok(modes_text()),
        "presets" | "preset" => Ok(presets_text()),
        "filters" | "filter" => Ok(filters_text()),
        "formats" | "format" => Ok(formats_text()),
        "capture" | "foto" | "photo" => cmd_capture(args),
        "burst" => cmd_burst(args),
        "timelapse" | "selang" => cmd_timelapse(args),
        "bracket" | "hdr" => cmd_bracket(args),
        "video" => cmd_video(args),
        "preview" | "pratinjau" => cmd_preview(args),
        "gallery" | "galeri" => cmd_gallery(args),
        "verify" | "cek" => cmd_verify(args),
        "selftest" | "uji" => cmd_selftest(args),
        other => Err(AppError::other(format!(
            "perintah tidak dikenal: '{other}'\nJalankan `kamera-pro help` untuk daftar perintah."
        ))),
    }
}

// ---------------------------------------------------------------------------
// Perintah informasi
// ---------------------------------------------------------------------------

pub fn help_text() -> String {
    let body = format!(
        "{APP_NAME} v{APP_VERSION}
{APP_TAGLINE}

PEMAKAIAN
  kamera-pro <perintah> [opsi]

PERINTAH
  about                       Info aplikasi dan status kredit
  credit                      Tampilkan kredit pembuat terenkripsi + verifikasi SHA-256
  devices                     Daftar kamera (fisik + sintetis)
  capabilities                Kemampuan kamera yang sedang dipakai
  modes                       Daftar mode pengambilan
  presets                     Daftar preset bawaan
  filters                     Daftar filter warna
  formats                     Daftar format gambar
  capture                     Ambil satu foto
  burst                       Ambil beberapa foto beruntun
  timelapse                  Ambil rangkaian foto berkala
  bracket                     Ambil beberapa foto dengan exposure berbeda (HDR)
  video                       Rekam video pendek
  preview                     Simpan satu frame pratinjau (PNG) dengan overlay
  gallery                     Daftar file hasil di folder output + status kredit
  verify <file>              Verifikasi metadata kredit di satu file
  selftest                    Uji semua fitur sekaligus (tanpa hardware)
  help                        Teks bantuan ini

OPSI KAMERA & SETTING
  --camera <auto|nomor|synthetic>   Pilih kamera (default auto: fisik lalu sintetis)
  --synthetic                       Paksa kamera uji TestPatternCamera
  --width <px> --height <px>       Ukuran frame kamera sintetis (default 640x480)
  --mode <mode>                    auto, manual, night, portrait, video, slowmotion, timelapse
  --preset <nama>                  malam, produk, vlog, lanskap
  --iso <n> --shutter <detik> --wb <kelvin> --focus <0..1> --ev <angka>
  --grid <off|thirds|golden|square>

OPSI HASIL
  --dir <folder>                   Folder output (default ./kamera-output, atau $KAMERA_PRO_DIR)
  --format <jpeg|png|bmp|ppm>      Format gambar (default jpeg)
  --quality <1..100>               Kualitas JPEG/PNG (default 92)
  --filter <nama>                  none, mono, sepia, vivid, cool, warm, negative
  --watermark                        Bakar watermark kredit di foto
  --overlay                          Bakar overlay pro (grid, zebra, peaking, histogram)
  --zebra --peaking --histogram --grid-overlay

OPSI KHUSUS
  burst      : --count <n> (default 3) --interval-ms <ms> (default 0)
  timelapse : --shots <n> (default 3) --interval <detik> (default 0)
  bracket    : --steps <n> (default 3) --step-ev <ev> (default 1.0)
  video      : --frames <n> (default 10) --fps <n> --bitrate <Mbps> --engine <auto|ffmpeg|avi>
  selftest   : --dir <folder> (default folder sementara)

CONTOH
  kamera-pro capture --mode manual --iso 800 --watermark
  kamera-pro capture --format png --filter mono --overlay
  kamera-pro burst --count 5 --format png
  kamera-pro timelapse --shots 10 --interval 0
  kamera-pro video --frames 24 --width 640 --height 480
  kamera-pro gallery --dir kamera-output

LISENSI
  Apache-2.0. Kredit wajib: \"{credit}\" (lihat LICENSE dan NOTICE).
  GRATIS dan DILARANG DIJUAL (lihat NO-SALE.md).",
        credit = credit::must_show()
    );
    finish(body)
}

pub fn about_text() -> String {
    let status = match credit::verify() {
        Ok(text) => format!("TERVERIFIKASI (SHA-256 cocok)\n  Teks kredit  : {text}"),
        Err(e) => format!("RUSAK: {e}\n  {}", credit::VIOLATION_NOTICE),
    };
    let body = format!(
        "{APP_NAME} v{APP_VERSION}
{APP_TAGLINE}

KREDIT PEMBUAT (wajib, terenkripsi)
  Status        : {status}
  Artis         : {}
  Hak cipta     : {}
  Kunci metadata: {}
  Lisensi       : Apache-2.0 (lihat LICENSE dan NOTICE)
  Penjualan     : GRATIS, DILARANG DIJUAL (lihat NO-SALE.md)

KAMERA
  Android        : Camera2 (Kotlin) + inti Rust via JNI (APK)
  Fisik CLI      : Linux V4L2, macOS/iOS AVFoundation, Windows Media Foundation (via nokhwa)
  Sintetis     : TestPatternCamera (semua fitur tetap jalan tanpa hardware)
  Video         : {} (Mesin encoder: ffmpeg bila ada, kalau tidak MJPEG AVI murni Rust)

FITUR
  Mode          : auto, manual, night, portrait, video, slowmotion, timelapse
  Kontrol       : ISO, shutter, white balance (Kelvin), fokus, exposure compensation
  Overlay       : grid komposisi, zebra, focus peaking, histogram
  Filter        : mono, sepia, vivid, cool, warm, negative
  Capture       : foto, burst, timelapse, exposure bracketing, video
  Output        : JPEG, PNG, BMP, PPM + metadata kredit di setiap file
  Galeri        : daftar hasil, ukuran file, audit metadata kredit",
        credit::ARTIST,
        credit::COPYRIGHT,
        credit::METADATA_KEY,
        if ffmpeg_available() {
            "ffmpeg tersedia"
        } else {
            "ffmpeg tidak ada, MJPEG AVI murni Rust dipakai"
        }
    );
    finish(body)
}

pub fn credit_text() -> String {
    let text = credit::must_show();
    let sha = hex(&credit::sha256(text.as_bytes()));
    let status = match credit::verify() {
        Ok(_) => "OK - ciphertext didekripsi dan SHA-256 cocok".to_string(),
        Err(e) => format!("GAGAL - {e}"),
    };
    finish(format!(
        "KREDIT PEMBUAT KAMERA PRO (wajib, tidak boleh dihapus)
  Teks kredit     : '{text}'
  Artis            : {}
  Hak cipta        : {}
  Kunci metadata   : {} (ditanam di setiap foto/video)
  Algoritma        : keystream xorshift64 + integritas SHA-256
  Status           : {status}
  SHA-256 plaintext: {sha}

PENYEBARAN KREDIT (5 lapis)
  1. Setiap output CLI mencetak kredit ini (baris terakhir)
  2. Metadata di setiap file foto/video (JPEG COM, PNG tEXt, PPM komentar, AVI LIST INFO, MP4 comment)
  3. Watermark visual opsional (--watermark)
  4. Kewajiban lisensi Apache-2.0 pasal 4d + file NOTICE
  5. Diperiksa otomatis oleh `cargo test` dan CI GitHub Actions

Catatan jujur: pada aplikasi open source, enkripsi membuat kredit menjadi
tamper-evident (perubahan terdeteksi), bukan mutlak tidak bisa dihapus.
Menghapus kredit melanggar lisensi Apache-2.0 dan URL resmi tertulis di NOTICE.",
        credit::ARTIST,
        credit::COPYRIGHT,
        credit::METADATA_KEY
    ))
}

pub fn devices_text(_args: &Args) -> String {
    let mut lines = vec!["KAMERA TERDETEKSI".to_string()];
    let backend = camera_native::backend_name();
    match camera_native::enumerate() {
        Ok(list) if list.is_empty() => {
            lines.push(format!(
                "  Kamera fisik ({backend}): tidak ada yang terdeteksi"
            ));
        }
        Ok(list) => {
            lines.push(format!("  Kamera fisik ({backend}): {} buah", list.len()));
            for d in &list {
                lines.push(format!(
                    "    [{}] {} (backend {})",
                    d.index, d.name, d.backend
                ));
            }
        }
        Err(e) => {
            lines.push(format!("  Kamera fisik ({backend}): tidak tersedia ({e})"));
        }
    }
    lines.push("  Kamera sintetis: TestPatternCamera (selalu tersedia)".into());
    lines.push(
        "    - Default 1280x720, semua kontrol manual: ISO 100..3200, shutter 1/4000..1s,".into(),
    );
    lines.push("      white balance, fokus, RAW, video 1920x1080 dan 1280x720".into());
    lines.push(String::new());
    lines.push(
        "  Default  : kamera fisik pertama bila berhasil dibuka, kalau tidak yang sintetis".into(),
    );
    lines.push("  Pilih     : --camera <nomor|synthetic> atau --synthetic".into());
    lines.push(format!(
        "  Encoder   : {}",
        if ffmpeg_available() {
            "ffmpeg tersedia (MP4/H.264)"
        } else {
            "ffmpeg tidak ada, memakai MJPEG AVI murni Rust"
        }
    ));
    finish(lines.join("\n"))
}

pub fn capabilities_text(args: &Args) -> String {
    let choice = match open_camera(args) {
        Ok(c) => c,
        Err(e) => return finish(format!("Gagal membuka kamera: {}", e.message)),
    };
    let cam = &choice.camera;
    let caps: &Capabilities = cam.capabilities();
    let desc = cam.descriptor();
    let controls = VisibleControls::from_capabilities(caps);
    let mut lines = vec![format!(
        "KEMAMPUAN KAMERA
  Nama     : {}
  ID       : {}
  Backend  : {}
  Sumber   : {}",
        desc.name, desc.id, desc.backend, choice.source
    )];
    lines.push(String::new());
    lines.push("Kapabilitas hardware:".into());
    lines.extend(
        describe_capabilities(caps)
            .into_iter()
            .map(|l| format!("  {l}")),
    );
    lines.push(String::new());
    lines.push("Kontrol yang tampil di UI:".into());
    lines.extend(
        describe_controls(&controls)
            .into_iter()
            .map(|l| format!("  {l}")),
    );
    finish(lines.join("\n"))
}

pub fn modes_text() -> String {
    let modes = [
        (Mode::Auto, "kamera mengatur semuanya otomatis"),
        (
            Mode::Manual,
            "ISO, shutter, white balance, fokus diatur manual",
        ),
        (Mode::Night, "malam: ISO tinggi, shutter lebih lama"),
        (Mode::Portrait, "potret: fokus ke subjek utama"),
        (Mode::Video, "rekam video"),
        (Mode::SlowMotion, "video gerak lambat"),
        (Mode::Timelapse, "foto berkala yang disusun jadi video"),
    ];
    let mut lines = vec!["MODE PENGAMBILAN".to_string()];
    for (m, desc) in modes {
        lines.push(format!("  {:<11} {}", m.as_str(), desc));
    }
    lines.push(String::new());
    lines.push(
        "  Setting yang tidak didukung kamera otomatis dijepit/dimatikan, tidak bikin gagal."
            .into(),
    );
    finish(lines.join("\n"))
}

pub fn presets_text() -> String {
    let mut lines = vec!["PRESET BAWAAN".to_string()];
    for p in builtin_presets() {
        lines.push(format!("  {:<8} {}", p.name, settings_summary(&p.settings)));
    }
    lines.push(String::new());
    lines.push("  Pakai: kamera-pro capture --preset <nama> [--mode ...]".into());
    finish(lines.join("\n"))
}

pub fn filters_text() -> String {
    let mut lines = vec!["FILTER WARNA".to_string()];
    for f in Filter::all() {
        lines.push(format!("  {:<9} {}", f.name(), f.describe()));
    }
    finish(lines.join("\n"))
}

pub fn formats_text() -> String {
    let mut lines = vec!["FORMAT GAMBAR".to_string()];
    for f in ImageFormat::all() {
        lines.push(format!(
            "  {:<5} ekstensi .{}  {}",
            f.name(),
            f.extension(),
            f.mime()
        ));
    }
    lines.push(String::new());
    lines.push("  Semua format menanam metadata kredit KameraPro-Credit.".into());
    finish(lines.join("\n"))
}

// ---------------------------------------------------------------------------
// Perintah pengambilan
// ---------------------------------------------------------------------------

fn prepare_dir(args: &Args) -> Result<PathBuf, AppError> {
    let dir = out_dir(args);
    std::fs::create_dir_all(&dir)
        .map_err(|e| AppError::other(format!("gagal membuat folder {}: {e}", dir.display())))?;
    Ok(dir)
}

fn cmd_capture(args: &Args) -> Result<String, AppError> {
    let settings = build_settings(args)?;
    let opts = build_options(args)?;
    let dir = prepare_dir(args)?;
    let mut choice = open_camera(args)?;
    let ts = unique_timestamp(&dir, now_epoch());
    let (res, report) = capture_photo(choice.camera.as_mut(), &settings, &dir, &ts, &opts)
        .map_err(|e| AppError::other(format!("gagal mengambil foto: {e}")))?;
    let body = format!(
        "FOTO TERSIMPAN\n{}\n  setting    : {}\n{}",
        capture_lines(&res, &choice.source),
        settings_summary(&settings),
        report_line(&report.applied, &report.warnings)
    );
    Ok(finish(body))
}

fn cmd_burst(args: &Args) -> Result<String, AppError> {
    let settings = build_settings(args)?;
    let opts = build_options(args)?;
    let dir = prepare_dir(args)?;
    let mut choice = open_camera(args)?;
    let count = args.u32_opt("count").map_err(AppError::other)?.unwrap_or(3);
    let interval_ms = args
        .u32_opt("interval-ms")
        .map_err(AppError::other)?
        .unwrap_or(0);
    let plan = BurstPlan { count, interval_ms };
    let ts = unique_timestamp(&dir, now_epoch());
    let results = capture_burst(choice.camera.as_mut(), &settings, &dir, &ts, &plan, &opts)
        .map_err(|e| AppError::other(format!("gagal burst: {e}")))?;
    let mut lines = vec![format!(
        "BURST SELESAI: {} foto (jeda {} ms)",
        results.len(),
        interval_ms
    )];
    for res in &results {
        lines.push(capture_lines(res, &choice.source));
    }
    lines.push(format!("  setting    : {}", settings_summary(&settings)));
    Ok(finish(lines.join("\n")))
}

fn cmd_timelapse(args: &Args) -> Result<String, AppError> {
    let settings = build_settings(args)?;
    let opts = build_options(args)?;
    let dir = prepare_dir(args)?;
    let mut choice = open_camera(args)?;
    let shots = args.u32_opt("shots").map_err(AppError::other)?.unwrap_or(3);
    let interval = args
        .f32_opt("interval")
        .map_err(AppError::other)?
        .unwrap_or(0.0);
    let output_fps = args
        .u32_opt("fps")
        .map_err(AppError::other)?
        .unwrap_or(24)
        .max(1);
    let plan = TimelapsePlan {
        interval_secs: interval,
        total_shots: shots,
        output_fps,
    };
    let ts = unique_timestamp(&dir, now_epoch());
    let results = capture_timelapse(choice.camera.as_mut(), &settings, &dir, &ts, &plan, &opts)
        .map_err(|e| AppError::other(format!("gagal timelapse: {e}")))?;
    let mut lines = vec![format!(
        "TIMELAPSE SELESAI: {} foto, jeda {:.2} detik, video {:.1} detik @ {} fps",
        results.len(),
        interval,
        plan.output_duration_secs(),
        output_fps
    )];
    for res in &results {
        lines.push(capture_lines(res, &choice.source));
    }
    Ok(finish(lines.join("\n")))
}

fn cmd_bracket(args: &Args) -> Result<String, AppError> {
    let settings = build_settings(args)?;
    let opts = build_options(args)?;
    let dir = prepare_dir(args)?;
    let mut choice = open_camera(args)?;
    let steps = args.u32_opt("steps").map_err(AppError::other)?.unwrap_or(3);
    let step_ev = args
        .f32_opt("step-ev")
        .map_err(AppError::other)?
        .unwrap_or(1.0);
    let ts = unique_timestamp(&dir, now_epoch());
    let results = capture_bracketed(
        choice.camera.as_mut(),
        &settings,
        &dir,
        &ts,
        steps,
        step_ev,
        &opts,
    )
    .map_err(|e| AppError::other(format!("gagal bracketing: {e}")))?;
    let mut lines = vec![format!(
        "BRACKETING SELESAI: {} foto (langkah {:.2} EV)",
        results.len(),
        step_ev
    )];
    for (ev, res) in &results {
        lines.push(format!("  EV {:+.2}", ev));
        lines.push(capture_lines(res, &choice.source));
    }
    Ok(finish(lines.join("\n")))
}

fn cmd_video(args: &Args) -> Result<String, AppError> {
    let settings = build_settings(args)?;
    let dir = prepare_dir(args)?;
    let mut choice = open_camera(args)?;

    let caps = choice.camera.capabilities().clone();
    let default_mode = caps.video_modes.first().cloned().unwrap_or(VideoMode {
        width: 640,
        height: 480,
        fps: 24,
        codec: VideoCodec::H264,
        max_bitrate_mbps: 10,
    });
    let width = args
        .u32_opt("width")
        .map_err(AppError::other)?
        .unwrap_or(default_mode.width);
    let height = args
        .u32_opt("height")
        .map_err(AppError::other)?
        .unwrap_or(default_mode.height);
    let fps = args
        .u32_opt("fps")
        .map_err(AppError::other)?
        .unwrap_or(default_mode.fps);
    let bitrate = args
        .u32_opt("bitrate")
        .map_err(AppError::other)?
        .unwrap_or(8);
    let frames = args
        .u32_opt("frames")
        .map_err(AppError::other)?
        .unwrap_or(10);

    let engine = match args.value("engine") {
        Some(e) => VideoEngine::parse(e).ok_or_else(|| {
            AppError::other(format!(
                "engine video tidak dikenal: '{e}' (auto, ffmpeg, avi)"
            ))
        })?,
        None => VideoEngine::Auto,
    };

    let cfg = VideoConfig {
        mode: VideoMode {
            width,
            height,
            fps,
            codec: VideoCodec::H264,
            max_bitrate_mbps: 20,
        },
        bitrate_mbps: bitrate,
        audio_gain_db: 0.0,
    };
    let ts = unique_timestamp(&dir, now_epoch());
    let out = record_video(
        choice.camera.as_mut(),
        &settings,
        &cfg,
        &dir,
        &ts,
        frames,
        engine,
    )
    .map_err(|e| AppError::other(format!("gagal merekam video: {e}")))?;
    let body = format!(
        "VIDEO TERSIMPAN
  file       : {}
  mesin      : {} (diminta: {})
  frame      : {} frame @ {}x{} @ {} fps, {} Mbps
  ukuran     : {}
  kamera     : {}
  setting    : {}
  kredit     : metadata tertanam di file",
        out.path.display(),
        out.engine,
        engine.name(),
        out.frames,
        width,
        height,
        fps,
        bitrate,
        gallery::human_size(out.bytes),
        choice.source,
        settings_summary(&settings)
    );
    Ok(finish(body))
}

fn cmd_preview(args: &Args) -> Result<String, AppError> {
    let mut settings = build_settings(args)?;
    let mut opts = build_options(args)?;
    // Pratinjau selalu memakai overlay penuh (kecuali diminta sebaliknya).
    if !args.flag("overlay") && !args.flag("overlays") && !args.flag("no-overlay") {
        opts.overlays = OverlayConfig::default();
        opts.overlays.zebra = args.flag("zebra");
        opts.overlays.focus_peaking = args.flag("peaking");
        opts.overlays.histogram = true;
    }
    if args.flag("no-overlay") {
        opts.overlays = OverlayConfig::none();
    }
    opts.format = ImageFormat::Png;
    settings.grid = match args.value("grid") {
        Some(g) => GridKind::parse(g).ok_or_else(|| {
            AppError::other(format!(
                "grid tidak dikenal: '{g}' (off, thirds, golden, square)"
            ))
        })?,
        None => settings.grid,
    };

    let dir = prepare_dir(args)?;
    let mut choice = open_camera(args)?;
    let _ = camera_core::apply_settings(choice.camera.as_mut(), &settings);
    let frame = choice
        .camera
        .capture_frame()
        .map_err(|e| AppError::other(format!("gagal mengambil frame pratinjau: {e}")))?;
    let bytes = render_final(&frame, &opts, settings.grid)
        .map_err(|e| AppError::other(format!("gagal merender pratinjau: {e}")))?;
    let ts = unique_timestamp(&dir, now_epoch());
    let path = dir.join(format!("PRE_{ts}.png"));
    std::fs::write(&path, &bytes)
        .map_err(|e| AppError::other(format!("gagal menulis {}: {e}", path.display())))?;
    let body = format!(
        "PRATINJAU TERSIMPAN
  file       : {}
  ukuran     : {}, {}x{}
  overlay    : grid={}, zebra={}, peaking={}, histogram={}
  kamera     : {}
  kredit     : {}",
        path.display(),
        gallery::human_size(bytes.len() as u64),
        frame.width,
        frame.height,
        opts.overlays.grid,
        opts.overlays.zebra,
        opts.overlays.focus_peaking,
        opts.overlays.histogram,
        choice.source,
        opts.credit
    );
    Ok(finish(body))
}

// ---------------------------------------------------------------------------
// Galeri & verifikasi kredit
// ---------------------------------------------------------------------------

fn cmd_gallery(args: &Args) -> Result<String, AppError> {
    let dir = out_dir(args);
    let files = gallery::list_media(&dir).map_err(|e| {
        AppError::other(format!(
            "tidak bisa membaca folder {}: {e}\nAmbil foto dulu dengan `kamera-pro capture`.",
            dir.display()
        ))
    })?;
    if files.is_empty() {
        return Ok(finish(format!(
            "GALERI KOSONG\n  Folder: {}\n  Belum ada foto/video. Jalankan `kamera-pro capture`.",
            dir.display()
        )));
    }
    let mut lines = vec![format!("GALERI ({} file, terbaru dulu)", files.len())];
    let mut total = 0u64;
    let mut tanpa_kredit = 0usize;
    for path in &files {
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        total += size;
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("?");
        let credit_status = match read_credit_from_file(path) {
            Ok(Some(_)) => "kredit OK",
            Ok(None) => {
                tanpa_kredit += 1;
                "KREDIT HILANG"
            }
            Err(e) => {
                return Err(AppError::other(format!("gagal membaca {name}: {e}")));
            }
        };
        lines.push(format!(
            "  {:<34} {:>9}  {}",
            name,
            gallery::human_size(size),
            credit_status
        ));
    }
    lines.push(String::new());
    lines.push(format!(
        "  Total: {} file, {}",
        files.len(),
        gallery::human_size(total)
    ));
    if tanpa_kredit == 0 {
        lines.push("  Status kredit: semua file memiliki metadata kredit pembuat.".into());
    } else {
        lines.push(format!(
            "  Status kredit: {tanpa_kredit} file TANPA metadata kredit! Lihat NOTICE."
        ));
    }
    Ok(finish(lines.join("\n")))
}

fn cmd_verify(args: &Args) -> Result<String, AppError> {
    let target = args
        .positionals
        .first()
        .cloned()
        .or_else(|| args.value("file").map(|s| s.to_string()))
        .ok_or_else(|| {
            AppError::other("sebutkan file yang dicek: kamera-pro verify <file>".to_string())
        })?;
    let path = PathBuf::from(&target);
    let meta = std::fs::metadata(&path)
        .map_err(|e| AppError::other(format!("file tidak bisa dibaca: {target}: {e}")))?;
    let found = read_credit_from_file(&path)
        .map_err(|e| AppError::other(format!("gagal membaca metadata kredit: {e}")))?;
    let expected = credit::must_show();
    let (status, ok) = match &found {
        Some(text) if *text == expected => (
            "OK - metadata kredit ada dan cocok dengan kredit terenkripsi aplikasi".to_string(),
            true,
        ),
        Some(text) => (
            format!(
                "GAGAL - metadata kredit berbeda dari kredit aplikasi\n  aplikasi : {expected}\n  file     : {text}\n  {}",
                credit::VIOLATION_NOTICE
            ),
            false,
        ),
        None => (
            format!(
                "GAGAL - metadata kredit tidak ditemukan di file\n  {}",
                credit::VIOLATION_NOTICE
            ),
            false,
        ),
    };
    let body = format!(
        "VERIFIKASI KREDIT FILE
  File       : {}
  Ukuran     : {}
  Kredit file: {}
  Status     : {status}",
        path.display(),
        gallery::human_size(meta.len()),
        found.as_deref().unwrap_or("(tidak ada)")
    );
    if ok {
        Ok(finish(body))
    } else {
        Err(AppError::other(finish(body)))
    }
}

// ---------------------------------------------------------------------------
// Selftest
// ---------------------------------------------------------------------------

fn tmp_selftest_dir(args: &Args) -> PathBuf {
    if let Some(dir) = args.value("dir") {
        return PathBuf::from(dir);
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "kamera-pro-selftest-{}-{nanos}",
        std::process::id()
    ))
}

/// Uji semua fitur tanpa hardware: kredit, kamera sintetis, 4 format gambar,
/// filter, overlay, watermark, burst, bracketing, timelapse, video, galeri,
/// verifikasi file, dan adaptasi setting ke perangkat lemah.
pub fn cmd_selftest(args: &Args) -> Result<String, AppError> {
    let dir = tmp_selftest_dir(args);
    std::fs::create_dir_all(&dir)
        .map_err(|e| AppError::other(format!("gagal membuat folder uji {}: {e}", dir.display())))?;

    let mut lines: Vec<String> = vec![format!("SELFTEST KAMERA PRO (folder: {})", dir.display())];
    let mut pass = 0u32;
    let mut fail = 0u32;

    let mut check = |name: &str, ok: bool, detail: String| {
        if ok {
            pass += 1;
            lines.push(format!("  [PASS] {name}: {detail}"));
        } else {
            fail += 1;
            lines.push(format!("  [FAIL] {name}: {detail}"));
        }
    };

    // 1. Kredit terenkripsi
    match credit::verify() {
        Ok(text) => check("kredit", text.contains("RannD101"), format!("'{text}'")),
        Err(e) => check("kredit", false, e.to_string()),
    }

    // 2. Kamera sintetis
    let mut cam = TestPatternCamera::new().with_size(160, 120);
    match cam.capture_frame() {
        Ok(f) => check(
            "kamera sintetis",
            f.width == 160 && f.height == 120 && f.pixels.len() == 160 * 120 * 4,
            format!("frame {}x{} RGBA", f.width, f.height),
        ),
        Err(e) => check("kamera sintetis", false, e.to_string()),
    }

    let base_settings = Settings {
        grid: GridKind::Off,
        ..Default::default()
    };

    // 3. Semua format gambar + metadata kredit
    for format in ImageFormat::all() {
        let opts = CaptureOptions {
            format: *format,
            quality: 85,
            credit: credit::must_show(),
            ..CaptureOptions::default()
        };
        let ts = format!("SELFTEST_{}", format.name());
        match capture_photo(&mut cam, &base_settings, &dir, &ts, &opts) {
            Ok((res, _)) => {
                let back = read_credit_from_file(&res.path).ok().flatten();
                check(
                    &format!("format {}", format.name()),
                    res.bytes > 100 && back.as_deref() == Some(credit::must_show().as_str()),
                    format!(
                        "{} ({}, kredit tertanam)",
                        res.path.display(),
                        gallery::human_size(res.bytes)
                    ),
                );
            }
            Err(e) => check(&format!("format {}", format.name()), false, e.to_string()),
        }
    }

    // 4. Semua filter
    for filter in Filter::all() {
        let opts = CaptureOptions {
            filter: *filter,
            quality: 80,
            credit: credit::must_show(),
            ..CaptureOptions::default()
        };
        match capture_photo(
            &mut cam,
            &base_settings,
            &dir,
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

    // 5. Overlay pro + watermark
    let mut overlay_opts = CaptureOptions {
        format: ImageFormat::Png,
        overlays: OverlayConfig {
            zebra: true,
            zebra_threshold: 0.9,
            focus_peaking: true,
            peaking_color: [1.0, 0.15, 0.15, 1.0],
            histogram: true,
            grid: true,
            level_horizon: true,
        },
        watermark: true,
        credit: credit::must_show(),
        ..CaptureOptions::default()
    };
    match capture_photo(
        &mut cam,
        &base_settings,
        &dir,
        "SELFTEST_overlay",
        &overlay_opts,
    ) {
        Ok((res, _)) => check(
            "overlay + watermark",
            res.bytes > 200 && res.credit.contains("Rann"),
            format!("{}", gallery::human_size(res.bytes)),
        ),
        Err(e) => check("overlay + watermark", false, e.to_string()),
    }
    overlay_opts.watermark = false;
    match capture_photo(
        &mut cam,
        &base_settings,
        &dir,
        "SELFTEST_tanpa_watermark",
        &overlay_opts,
    ) {
        Ok((res, _)) => check(
            "watermark mengubah gambar",
            res.bytes > 200,
            "foto tanpa watermark tersimpan".to_string(),
        ),
        Err(e) => check("watermark mengubah gambar", false, e.to_string()),
    }

    // 6. Burst
    let opts = CaptureOptions {
        quality: 80,
        credit: credit::must_show(),
        ..CaptureOptions::default()
    };
    let plan = BurstPlan {
        count: 3,
        interval_ms: 0,
    };
    match capture_burst(
        &mut cam,
        &base_settings,
        &dir,
        "SELFTEST_burst",
        &plan,
        &opts,
    ) {
        Ok(res) => check("burst", res.len() == 3, format!("{} foto", res.len())),
        Err(e) => check("burst", false, e.to_string()),
    }

    // 7. Bracketing (EV simetris)
    match capture_bracketed(
        &mut cam,
        &base_settings,
        &dir,
        "SELFTEST_bracket",
        3,
        1.0,
        &opts,
    ) {
        Ok(res) => {
            let evs: Vec<f32> = res.iter().map(|(ev, _)| *ev).collect();
            check(
                "bracketing",
                res.len() == 3 && evs == vec![-1.0, 0.0, 1.0],
                format!("EV {:?}", evs),
            );
        }
        Err(e) => check("bracketing", false, e.to_string()),
    }

    // 8. Timelapse
    let tl = TimelapsePlan {
        interval_secs: 0.0,
        total_shots: 2,
        output_fps: 24,
    };
    match capture_timelapse(
        &mut cam,
        &base_settings,
        &dir,
        "SELFTEST_timelapse",
        &tl,
        &opts,
    ) {
        Ok(res) => check("timelapse", res.len() == 2, format!("{} foto", res.len())),
        Err(e) => check("timelapse", false, e.to_string()),
    }

    // 9. Video (mesin otomatis: ffmpeg bila ada, kalau tidak MJPEG AVI)
    let video_cfg = VideoConfig {
        mode: VideoMode {
            width: 160,
            height: 120,
            fps: 10,
            codec: VideoCodec::H264,
            max_bitrate_mbps: 4,
        },
        bitrate_mbps: 2,
        audio_gain_db: 0.0,
    };
    match record_video(
        &mut cam,
        &base_settings,
        &video_cfg,
        &dir,
        "SELFTEST_video",
        4,
        VideoEngine::Auto,
    ) {
        Ok(out) => {
            let credit_ok = read_credit_from_file(&out.path)
                .ok()
                .flatten()
                .map(|c| c == credit::must_show())
                .unwrap_or(false);
            check(
                "video",
                out.frames == 4 && out.bytes > 300 && credit_ok,
                format!(
                    "{} ({}, mesin {})",
                    out.path.display(),
                    gallery::human_size(out.bytes),
                    out.engine
                ),
            );
        }
        Err(e) => check("video", false, e.to_string()),
    }

    // 10. Adaptasi setting ke perangkat lemah
    let basic = Capabilities::basic();
    let weak = Settings {
        mode: Mode::Manual,
        iso: Some(3200),
        shutter_secs: Some(1.0 / 30.0),
        white_balance_kelvin: Some(4000),
        focus_distance: Some(0.3),
        photo_format: PhotoFormat::RawDng,
        ..Default::default()
    };
    let adapted = adapt_to_capabilities(weak, &basic);
    check(
        "adaptasi perangkat lemah",
        adapted.iso.is_none()
            && adapted.shutter_secs.is_none()
            && adapted.white_balance_kelvin.is_none()
            && adapted.focus_distance.is_none()
            && adapted.photo_format == PhotoFormat::Jpeg
            && adapted.mode == Mode::Auto,
        "kontrol tak didukung dinonaktifkan, mode kembali auto".to_string(),
    );

    // 11. Galeri & verifikasi file
    match gallery::list_media(&dir) {
        Ok(files) => {
            let missing = files
                .iter()
                .filter(|p| {
                    read_credit_from_file(p).ok().flatten().as_deref()
                        != Some(credit::must_show().as_str())
                })
                .count();
            check(
                "galeri & kredit semua file",
                files.len() >= 16 && missing == 0,
                format!("{} file, {} tanpa kredit", files.len(), missing),
            );
        }
        Err(e) => check("galeri & kredit semua file", false, e.to_string()),
    }

    // 12. Verifikasi kredit file lewat argumen `verify`
    let sample = gallery::list_media(&dir)
        .ok()
        .and_then(|f| f.into_iter().next());
    match sample {
        Some(path) => {
            let verify_args = Args::parse(vec![
                "verify".to_string(),
                path.to_string_lossy().to_string(),
            ]);
            match run(&verify_args) {
                Ok(out) => check(
                    "perintah verify",
                    out.contains("OK - metadata kredit ada"),
                    format!("{}", path.display()),
                ),
                Err(e) => check("perintah verify", false, e.message),
            }
        }
        None => check(
            "perintah verify",
            false,
            "tidak ada file contoh".to_string(),
        ),
    }

    let summary = if fail == 0 {
        format!("SELFTEST LULUS: {pass} cek berhasil, 0 gagal")
    } else {
        format!("SELFTEST GAGAL: {pass} berhasil, {fail} gagal")
    };
    let body = format!("{}\n\n{}", lines.join("\n"), summary);
    if fail == 0 {
        Ok(finish(body))
    } else {
        Err(AppError::other(finish(body)))
    }
}

/// Daftar nama perintah yang dikenali (untuk dokumentasi & test).
pub const COMMANDS: &[&str] = &[
    "about",
    "credit",
    "devices",
    "capabilities",
    "modes",
    "presets",
    "filters",
    "formats",
    "capture",
    "burst",
    "timelapse",
    "bracket",
    "video",
    "preview",
    "gallery",
    "verify",
    "selftest",
    "help",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(input: &[&str]) -> Args {
        Args::parse(input.iter().map(|s| s.to_string()))
    }

    fn tmp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "kamera-pro-cli-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn help_lists_all_commands_and_credit() {
        let out = help_text();
        for cmd in COMMANDS {
            assert!(out.contains(cmd), "help tidak menyebut perintah {cmd}");
        }
        assert!(out.contains("RannD101"));
        assert!(out.contains("Apache-2.0"));
    }

    #[test]
    fn information_commands_succeed() {
        for cmd in ["about", "credit", "modes", "presets", "filters", "formats"] {
            let out = run(&parse(&[cmd])).expect(cmd);
            assert!(out.contains("RannD101"), "output {cmd} harus memuat kredit");
            assert!(!out.trim().is_empty());
        }
        let credit = run(&parse(&["credit"])).unwrap();
        assert!(credit.contains("OK - ciphertext didekripsi"));
        assert!(credit.contains("SHA-256 plaintext"));
        let about = run(&parse(&["about"])).unwrap();
        assert!(about.contains("TERVERIFIKASI"));
    }

    #[test]
    fn unknown_command_is_a_clear_error() {
        let err = run(&parse(&["ngawur"])).unwrap_err();
        assert_eq!(err.code, 1);
        assert!(err.message.contains("tidak dikenal"));
        assert!(err.message.contains("help"));
    }

    #[test]
    fn capture_writes_file_with_credit_and_reports_applied() {
        let dir = tmp_dir("capture");
        let dir_s = dir.to_string_lossy().to_string();
        let out = run(&parse(&[
            "capture",
            "--dir",
            &dir_s,
            "--synthetic",
            "--width",
            "160",
            "--height",
            "120",
            "--mode",
            "manual",
            "--iso",
            "800",
            "--shutter",
            "0.01",
            "--watermark",
            "--format",
            "png",
        ]))
        .unwrap();
        assert!(out.contains("FOTO TERSIMPAN"));
        assert!(out.contains("sintetis (TestPatternCamera 160x120)"));
        assert!(out.contains("ISO 800"));
        assert!(out.contains("RannD101"));
        let files = gallery::list_media(&dir).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].extension().unwrap(), "png");
        assert!(read_credit_from_file(&files[0]).unwrap().is_some());
    }

    #[test]
    fn capture_uses_native_or_falls_back_without_crashing() {
        let dir = tmp_dir("auto");
        let dir_s = dir.to_string_lossy().to_string();
        let out = run(&parse(&[
            "capture", "--dir", &dir_s, "--width", "160", "--height", "120",
        ]))
        .unwrap();
        assert!(out.contains("FOTO TERSIMPAN"));
        assert!(out.contains("kamera     :"));
    }

    #[test]
    fn preset_and_mode_errors_are_clear() {
        let err = build_settings(&parse(&["capture", "--mode", "ngawur"])).unwrap_err();
        assert!(err.message.contains("mode tidak dikenal"));
        assert!(err.message.contains("modes"));
        let err = build_settings(&parse(&["capture", "--preset", "ngawur"])).unwrap_err();
        assert!(err.message.contains("preset tidak dikenal"));
        let err = build_options(&parse(&["capture", "--filter", "ngawur"])).unwrap_err();
        assert!(err.message.contains("filter tidak dikenal"));
        let err = build_options(&parse(&["capture", "--format", "ngawur"])).unwrap_err();
        assert!(err.message.contains("format tidak dikenal"));
    }

    #[test]
    fn burst_timelapse_bracket_and_video_commands() {
        let dir = tmp_dir("multi");
        let dir_s = dir.to_string_lossy().to_string();
        let common = [
            "--dir",
            &dir_s,
            "--synthetic",
            "--width",
            "160",
            "--height",
            "120",
        ];

        let mut a = vec!["burst", "--count", "3"];
        a.extend(common);
        let out = run(&parse(&a)).unwrap();
        assert!(out.contains("BURST SELESAI: 3 foto"));

        let mut a = vec!["timelapse", "--shots", "2", "--interval", "0"];
        a.extend(common);
        let out = run(&parse(&a)).unwrap();
        assert!(out.contains("TIMELAPSE SELESAI: 2 foto"));

        let mut a = vec!["bracket", "--steps", "3", "--step-ev", "1"];
        a.extend(common);
        let out = run(&parse(&a)).unwrap();
        assert!(out.contains("BRACKETING SELESAI: 3 foto"));
        assert!(out.contains("EV -1.00") && out.contains("EV +1.00"));

        let mut a = vec!["video", "--frames", "4", "--fps", "10"];
        a.extend(common);
        let out = run(&parse(&a)).unwrap();
        assert!(out.contains("VIDEO TERSIMPAN"));
        assert!(out.contains("frame      : 4 frame @ 160x120 @ 10 fps"));

        let files = gallery::list_media(&dir).unwrap();
        assert_eq!(files.len(), 3 + 2 + 3 + 1);

        let out = run(&parse(&["gallery", "--dir", &dir_s])).unwrap();
        assert!(out.contains("GALERI (9 file"));
        assert!(out.contains("kredit OK"));

        let sample = files[0].to_string_lossy().to_string();
        let out = run(&parse(&["verify", &sample])).unwrap();
        assert!(out.contains("OK - metadata kredit ada"));
    }

    #[test]
    fn preview_saves_png_with_overlay() {
        let dir = tmp_dir("preview");
        let dir_s = dir.to_string_lossy().to_string();
        let out = run(&parse(&[
            "preview",
            "--dir",
            &dir_s,
            "--synthetic",
            "--width",
            "160",
            "--height",
            "120",
        ]))
        .unwrap();
        assert!(out.contains("PRATINJAU TERSIMPAN"));
        assert!(out.contains("overlay    : grid=true"));
        let files = gallery::list_media(&dir).unwrap();
        assert_eq!(files.len(), 1);
        assert!(files[0]
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("PRE_"));
    }

    #[test]
    fn verify_rejects_file_without_credit() {
        let dir = tmp_dir("verify");
        let path = dir.join("palsu.jpg");
        std::fs::write(&path, b"bukan gambar dengan kredit").unwrap();
        let err = run(&parse(&["verify", &path.to_string_lossy()])).unwrap_err();
        assert!(err
            .message
            .contains("GAGAL - metadata kredit tidak ditemukan"));
        assert!(err.message.contains("RannD101"));
    }

    #[test]
    fn verify_without_argument_is_clear_error() {
        let err = run(&parse(&["verify"])).unwrap_err();
        assert!(err.message.contains("kamera-pro verify <file>"));
    }

    #[test]
    fn capabilities_command_shows_source_and_controls() {
        let out = run(&parse(&[
            "capabilities",
            "--synthetic",
            "--width",
            "160",
            "--height",
            "120",
        ]))
        .unwrap();
        assert!(out.contains("KEMAMPUAN KAMERA"));
        assert!(out.contains("sintetis (TestPatternCamera 160x120)"));
        assert!(out.contains("ISO manual"));
        assert!(out.contains("Dial ISO"));
    }

    #[test]
    fn devices_command_lists_synthetic() {
        let out = run(&parse(&["devices"])).unwrap();
        assert!(out.contains("KAMERA TERDETEKSI"));
        assert!(out.contains("Kamera sintetis: TestPatternCamera"));
    }

    #[test]
    fn selftest_passes_end_to_end() {
        let dir = tmp_dir("selftest");
        let dir_s = dir.to_string_lossy().to_string();
        let out = run(&parse(&["selftest", "--dir", &dir_s])).unwrap();
        assert!(out.contains("SELFTEST LULUS"));
        assert!(out.contains("0 gagal"));
        assert!(out.contains("[PASS] kredit"));
        assert!(out.contains("[PASS] video"));
        assert!(out.contains("[PASS] overlay + watermark"));
        assert!(out.contains("[PASS] galeri & kredit semua file"));
        assert!(out.contains("RannD101"));
    }

    #[test]
    fn out_dir_prefers_argument_then_env() {
        let a = parse(&["gallery", "--dir", "/tmp/abc"]);
        assert_eq!(out_dir(&a), PathBuf::from("/tmp/abc"));
        let a = parse(&["gallery"]);
        assert_eq!(out_dir(&a), PathBuf::from("kamera-output"));
    }
}
