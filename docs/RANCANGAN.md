# Rancangan Aplikasi Kamera Profesional — Rust, Ringan, Semua Perangkat

> **KEPUTUSAN 2026-12-25: proyek ini KHUSUS ANDROID.** Rann tidak punya
> perangkat desktop/iOS/web untuk testing, jadi semua platform selain
> Android dicabut dari repo. Bagian dokumen di bawah yang membahas
> platform lain adalah arsip pertimbangan awal; yang berlaku sekarang:
> inti Rust (`crates/`) + lapisan Android Camera2 (`platforms/android/`),
> diuji langsung di HP Android Rann. Arsitektur HAL tetap dipertahankan
> supaya logika inti bisa di-unit-test di host dan tidak tercampur API Android.

## 1. Konsep Inti

Satu aplikasi kamera profesional dengan **satu inti (core) Rust** yang dipakai bersama di semua platform, dan lapisan tipis khusus platform hanya untuk mengakses kamera bawaan perangkat.

Prinsipnya: **fitur yang sama di mana-mana, menyesuaikan kemampuan hardware.** Kalau perangkat tidak mendukung RAW atau kontrol manual penuh, fitur itu disembunyikan/dinonaktifkan otomatis — aplikasi tidak crash, tidak memaksa.

Target platform:

| Platform | Akses Kamera | Catatan |
|---|---|---|
| Android 8+ | Camera2 API (via JNI/NDK) | Kontrol manual paling lengkap |
| iOS 15+ | AVFoundation (bridge Swift tipis) | RAW & manual terbatas aturan Apple |
| Windows 10+ | Media Foundation | Webcam & kamera USB |
| macOS 12+ | AVFoundation | Sama seperti iOS |
| Linux | V4L2 / PipeWire | Webcam & kamera USB |
| Web (browser) | getUserMedia + WASM | Fitur dasar + overlay pro |

Target ringan: binary ±15–25 MB, tanpa Electron/Tauri WebView, preview GPU langsung, RAM rendah.

## 2. Arsitektur

```
┌─────────────────────────────────────────────┐
│  UI (Slint) — sama di semua platform        │
│  viewfinder, dial manual, histogram, menu   │
├─────────────────────────────────────────────┤
│  camera-core (Rust murni)                   │
│  state, mode, logika pro, capability check  │
├──────────────┬──────────────┬───────────────┤
│ render       │ pipeline     │ encoder       │
│ wgpu+shader  │ foto/video   │ H.264/H.265   │
│ zebra,focus  │ RAW, burst   │ hardware      │
│ peaking,hist │ timelapse    │ encoder OS    │
├──────────────┴──────────────┴───────────────┤
│  HAL — trait CameraDevice (Rust)            │
├──────────┬──────────┬──────────┬────────────┤
│ Android  │ iOS/mac  │ Windows  │ Linux/Web  │
│ Camera2  │ AVFound. │ Media F. │ V4L2/WASM  │
└──────────┴──────────┴──────────┴────────────┘
```

Kuncinya di **HAL (Hardware Abstraction Layer)**: core tidak pernah tahu platform apa. Setiap platform mengimplementasikan trait yang sama.

```rust
pub trait CameraDevice: Send {
    fn capabilities(&self) -> Capabilities;
    fn start_preview(&mut self, cfg: PreviewConfig) -> Result<()>;
    fn set_iso(&mut self, iso: u32) -> Result<()>;
    fn set_shutter(&mut self, secs: f32) -> Result<()>;
    fn set_white_balance(&mut self, kelvin: u32) -> Result<()>;
    fn set_focus(&mut self, distance: f32) -> Result<()>;
    fn capture_photo(&mut self, cfg: PhotoConfig) -> Result<Photo>;
    fn start_recording(&mut self, cfg: VideoConfig) -> Result<()>;
    fn stop_recording(&mut self) -> Result<VideoFile>;
}

pub struct Capabilities {
    pub manual_iso: Option<Range<u32>>,
    pub manual_shutter: Option<Range<f32>>,
    pub manual_focus: bool,
    pub raw_capture: bool,
    pub max_photo_mp: f32,
    pub video_modes: Vec<VideoMode>, // resolusi + fps + codec
    pub lenses: Vec<LensInfo>,       // wide, ultrawide, tele
    pub stabilization: bool,
}
```

UI membaca `Capabilities` lalu hanya menampilkan kontrol yang benar-benar didukung perangkat itu. Inilah yang membuat satu aplikasi terasa "profesional" di HP flagship maupun webcam laptop lama.

## 3. Fitur Profesional

### Foto
- Mode: Auto, Manual (M), Aperture/Shutter priority (simulasi via ISO+shutter), Night, Portrait (depth bila ada), Panorama (stitching sederhana)
- Kontrol manual: ISO, shutter speed, white balance (Kelvin), fokus manual + focus peaking, exposure compensation
- Format: JPEG, HEIF (bila didukung), **RAW/DNG** (bila didukung), JPEG+RAW
- Burst mode, timer, intervalometer/timelapse, bracketing (HDR/exposure)
- Grid (rule of thirds, golden ratio), level horizon, histogram live, zebra untuk highlight clipping

### Video
- Resolusi/fps mengikuti hardware: 720p–4K (8K bila ada), 24/30/60/120/240 fps slow-motion
- Bitrate manual, codec H.264/H.265/AV1 (hardware encoder OS, bukan software — hemat baterai)
- Profil warna: Standard, Flat/Log (untuk grading), Vivid
- Audio: level meter, gain manual, pilihan mic (internal/eksternal/Bluetooth), wind-noise reduction bila OS mendukung
- Stabilisasi (OIS/EIS dari hardware), focus peaking & zebra saat rekam, waveform sederhana
- Timelapse video, hyperlapse dasar

### Umum
- Ganti lensa (ultrawide/wide/tele/front), zoom digital halus
- Galeri bawaan ringan: lihat, hapus, share, info EXIF lengkap
- Preset pengguna: simpan kombinasi setting (mis. "Malam", "Produk", "Vlog")
- Pengaturan: kualitas, lokasi simpan, watermark, suara shutter, bahasa (ID/EN)
- Aksesibilitas: tombol besar, kontras tinggi, getaran saat fokus terkunci

## 4. Teknologi (semua ringan)

| Kebutuhan | Pilihan | Alasan |
|---|---|---|
| Bahasa inti | **Rust** | Cepat, aman memori, satu codebase |
| UI | **Slint** | Deklaratif, ringan, jalan di mobile+desktop+web, bukan WebView |
| Render preview & efek | **wgpu** + shader WGSL | Satu API GPU untuk Vulkan/Metal/DX12/WebGPU |
| Overlay pro | Shader custom | Zebra, focus peaking, histogram di GPU — CPU bebas |
| Concurrency | std thread + `crossbeam-channel` | Tanpa runtime async berat |
| Gambar/EXIF | `image`, `kamadak-exif` | Murni Rust, kecil |
| Video encode | Encoder hardware OS | Baterai awet, kualitas maksimal |
| Konfigurasi | `serde` + TOML/JSON | Preset & setting |

Yang **dihindari**: Electron/Tauri (berat, preview kamera lewat WebView lambat), OpenCV (raksasa), Flutter/React Native (bukan Rust, kontrol kamera terbatas plugin).

## 5. Pipeline & Performa

Empat thread terpisah, tidak saling memblokir:

1. **Capture thread** — terima frame dari kamera (zero-copy bila platform mendukung: AHardwareBuffer di Android, CVPixelBuffer di iOS, DMA-BUF di Linux)
2. **Preview thread (GPU)** — tampilkan frame + overlay zebra/peaking/histogram lewat shader, target 60 fps
3. **Encode thread** — kirim frame langsung ke hardware encoder saat merekam
4. **UI thread** — hanya menggambar kontrol, tidak pernah menyentuh frame

Aturan emas: frame tidak pernah disalin ke CPU kecuali saat foto diambil. Itu yang membuat aplikasi ringan dan tidak panas.

## 6. Struktur Project (Cargo Workspace)

```
kamera-pro/
├── Cargo.toml
├── crates/
│   ├── camera-core/      # state, mode, logika pro, Capabilities
│   ├── camera-hal/       # trait CameraDevice + tipe bersama
│   ├── render/           # wgpu preview + shader overlay
│   ├── pipeline/         # foto, burst, timelapse, bracketing
│   ├── encoder/          # abstraksi hardware encoder
│   ├── gallery/          # EXIF, thumbnail, manajemen file
│   └── ui/               # Slint UI bersama
├── platforms/
│   ├── android/          # Camera2 via JNI + Gradle wrapper
│   ├── ios/              # AVFoundation bridge + Xcode wrapper
│   ├── desktop/          # Windows/macOS/Linux (winit + Slint)
│   └── web/              # WASM + getUserMedia
└── assets/               # ikon, font, terjemahan ID/EN
```

±80% kode ada di `crates/` (bersama), ±20% di `platforms/` (tipis).

## 7. Roadmap Pembangunan

**Tahap 1 — MVP (bukti konsep)**
Preview kamera + foto JPEG + rekam video + ganti kamera depan/belakang + grid. Jalan dulu di Android + Windows/Linux (paling terbuka), baru iOS/macOS.

**Tahap 2 — Kontrol Pro**
Manual ISO/shutter/WB/fokus, histogram, zebra, focus peaking, RAW/DNG, burst, timelapse, preset.

**Tahap 3 — Video Pro**
Bitrate manual, profil Log, audio meter + gain, slow-motion, stabilisasi, ganti lensa.

**Tahap 4 — Poles & Rilis**
Galeri + EXIF, bahasa ID/EN, ikon & branding, uji di banyak perangkat, rilis Play Store / App Store / installer desktop / versi web.

## 8. Risiko & Batasan Jujur

- **iOS paling ketat**: akses RAW dan kontrol manual dibatasi Apple; bridge Swift tetap dibutuhkan (tidak bisa 100% Rust di iOS).
- **Android terfragmentasi**: tiap merek beda kualitas Camera2; wajib uji di beberapa merek (Samsung, Xiaomi, Pixel, Oppo/Vivo).
- **Fitur ≠ sama persis di semua perangkat**: yang sama adalah UI dan logikanya; kemampuan akhir mengikuti hardware — ini normal untuk semua aplikasi kamera pro (bahkan Filmic Pro/ProCamera begitu).
- **Lisensi Slint**: gratis untuk open-source/personal, komersial perlu lisensi — alternatif full-Rust adalah `egui` bila ingin 100% bebas.
- **Web**: browser membatasi kontrol manual; versi web fokus ke preview + overlay + foto/video dasar.

## 9. Keputusan yang Perlu Diambil Sebelum Coding

1. Nama aplikasi & target utama dulu: HP saja, atau langsung desktop juga?
2. UI Slint (lebih rapi, ada isu lisensi komersial) vs egui (100% Rust & bebas, tampilan lebih teknis)?
3. Open-source atau komersial? Ini menentukan lisensi UI dan strategi rilis.
4. Prioritas fitur tahap 1: foto pro dulu atau video pro dulu?
