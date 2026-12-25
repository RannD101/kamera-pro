# Kamera Pro

Aplikasi kamera profesional ringan yang **berjalan dan berguna di semua perangkat**:
kamera HP, webcam laptop, kamera USB, sampai server tanpa kamera sekalipun.
Ditulis murni dalam **Rust** (CPU-only, tanpa GPU, tanpa dependensi UI berat).

> **Kamera Pro - dibuat oleh Rann ([github.com/RannD101](https://github.com/RannD101)).**
> Kredit ini wajib dipertahankan di semua redistribusi dan fork.
> Lihat [Lisensi & Kredit Wajib](#lisensi--kredit-wajib).

Dokumen rancangan lengkap: [`docs/RANCANGAN.md`](docs/RANCANGAN.md).

## Fitur

- **Mode pengambilan**: auto, manual, night, portrait, video, slow motion, timelapse.
- **Kontrol pro**: ISO, shutter, white balance (Kelvin), fokus, exposure compensation (EV).
  Kontrol yang tidak didukung perangkat otomatis dijepit atau disembunyikan, tidak bikin crash.
- **Overlay kamera**: grid komposisi (rule of thirds, golden ratio, persegi),
  zebra highlight, focus peaking, histogram.
- **Filter warna**: mono, sepia, vivid, cool, warm, negative.
- **Capture lengkap**: foto tunggal, burst, timelapse/intervalometer,
  exposure bracketing (HDR), video.
- **Format output**: JPEG, PNG, BMP, PPM. Video MP4/H.264 lewat `ffmpeg` bila tersedia,
  atau fallback **MJPEG AVI murni Rust** bila `ffmpeg` tidak ada.
- **Galeri & audit**: daftar file hasil, ukuran file, dan cek metadata kredit tiap file.
- **Kamera fisik lintas platform** lewat `nokhwa`: Linux V4L2, macOS/iOS AVFoundation,
  Windows Media Foundation.
- **Sumber sintetis `TestPatternCamera`**: semua fitur pro tetap bisa dipakai,
  diuji, dan didemokan di perangkat mana pun, termasuk mesin tanpa `/dev/video*`.
- **Kredit wajib terenkripsi** yang ditanam di binary dan di setiap file foto/video.

## Struktur repositori

```
kamera-pro/
├── crates/
│   ├── camera-hal/      # trait CameraDevice, Capabilities, Frame, TestPatternCamera, MockCamera
│   ├── camera-core/     # mode, setting, adaptasi kemampuan, preset, kredit terenkripsi
│   ├── camera-native/   # backend kamera fisik lintas platform di atas nokhwa
│   ├── render/          # pemrosesan gambar CPU: filter, grid, zebra, peaking, histogram, watermark
│   ├── encoder/         # encode JPEG/PNG/BMP/PPM, video ffmpeg/MJPEG AVI, metadata kredit
│   ├── pipeline/        # capture foto, burst, timelapse, bracketing, video
│   ├── gallery/         # penamaan file, daftar media, ukuran file, EXIF
│   ├── ui/              # kontrol tampil sesuai Capabilities perangkat
│   └── kamera-pro/      # aplikasi CLI: perintah, parsing argumen, selftest
├── platforms/
│   └── android/         # kerangka Camera2 via JNI/NDK (tahap lanjut)
├── docs/RANCANGAN.md    # rancangan teknis
├── assets/i18n/         # terjemahan ID/EN
├── NOTICE                 # atribusi wajib (Apache-2.0 pasal 4d)
└── LICENSE                # Apache License 2.0
```

## Cara build & jalankan

Butuh Rust stable (`rustup`), dan di Linux butuh `libclang-dev` untuk build `nokhwa`:

```bash
# Linux (Debian/Ubuntu)
sudo apt-get install -y libclang-dev

# build
cargo build --release -p kamera-pro
# binary: target/release/kamera-pro

# atau jalankan langsung
cargo run -p kamera-pro -- help
```

Semua perintah:

```bash
kamera-pro help
kamera-pro about
kamera-pro credit
kamera-pro devices
kamera-pro capabilities
kamera-pro modes
kamera-pro presets
kamera-pro filters
kamera-pro formats
kamera-pro capture
kamera-pro burst
kamera-pro timelapse
kamera-pro bracket
kamera-pro video
kamera-pro preview
kamera-pro gallery
kamera-pro verify <file>
kamera-pro selftest
```

Contoh pemakaian:

```bash
# Foto dengan setting manual + watermark kredit
kamera-pro capture --mode manual --iso 800 --shutter 0.01 --wb 5000 --watermark

# Foto memakai preset + filter + overlay pro
kamera-pro capture --preset malam --filter mono --overlay

# Burst 5 foto PNG
kamera-pro burst --count 5 --format png

# Timelapse 10 shot tanpa jeda, video 1 detik @ 24 fps
kamera-pro timelapse --shots 10 --interval 0 --fps 24

# Exposure bracketing 3 langkah 1 EV
kamera-pro bracket --steps 3 --step-ev 1

# Video 24 frame 640x480 (ffmpeg bila ada, kalau tidak MJPEG AVI)
kamera-pro video --frames 24 --width 640 --height 480

# Galeri + audit kredit, lalu cek satu file
kamera-pro gallery --dir kamera-output
kamera-pro verify kamera-output/IMG_20261225_193000.jpg

# Uji semua fitur sekaligus tanpa hardware
kamera-pro selftest
```

Folder output default `./kamera-output` (bisa diubah dengan `--dir` atau env `KAMERA_PRO_DIR`).

## Kompatibilitas perangkat

| Perangkat | Backend | Status |
|---|---|---|
| Linux (webcam USB, kamera laptop) | V4L2 lewat `nokhwa` | Tersedia di build ini |
| macOS / iOS | AVFoundation lewat `nokhwa` | Tersedia di build ini |
| Windows | Media Foundation lewat `nokhwa` | Tersedia di build ini |
| Android | Camera2 via JNI/NDK | Kerangka di `platforms/android` (tahap lanjut) |
| Tanpa kamera / server / CI | `TestPatternCamera` | Selalu tersedia |

Prinsipnya: setiap platform mengimplementasikan trait `CameraDevice` yang sama
(`crates/camera-hal`). Lapisan atas hanya membaca `Capabilities` lalu menampilkan
kontrol yang benar-benar didukung. Bila kamera fisik tidak ada atau gagal dibuka,
aplikasi otomatis memakai `TestPatternCamera` dan memberi tahu alasannya,
sehingga semua fitur tetap berguna.

## Pengujian

```bash
cargo test --workspace
```

Semua logika inti (HAL, mode, setting, adaptasi kapabilitas, render, encode,
metadata kredit, pipeline, galeri, UI, CLI) diuji unit tanpa hardware.
Selftest end-to-end:

```bash
cargo run -p kamera-pro -- selftest
```

Selftest memeriksa: integritas kredit, kamera sintetis, 4 format gambar,
7 filter, overlay + watermark, burst, bracketing, timelapse, video (MP4 atau AVI),
adaptasi setting ke perangkat lemah, galeri + audit kredit, dan perintah `verify`.

## Rancangan singkat

- `Frame` selalu RGBA8; semua transformasi gambar di CPU tanpa GPU.
- Satu jepretan: `apply_settings` (yang tidak didukung jadi peringatan, bukan error)
  lalu `capture_frame` lalu filter/overlay/watermark lalu encode + tanam metadata kredit.
- Video: `encoder::resolve_engine` memilih `ffmpeg` (MP4/H.264) bila ada,
  atau penulis MJPEG AVI murni Rust. Setiap file video membawa metadata kredit.
- Nama file memakai timestamp `YYYYMMDD_HHMMSS` (WIB) dan otomatis maju satu detik
  bila bentrok, jadi burst/timelapse/bracket dalam detik yang sama tidak saling menimpa.
- Font 5x7 bitmap tertanam di `crates/render/src/font.rs`, tanpa dependensi font eksternal.

Detail lengkap ada di [`docs/RANCANGAN.md`](docs/RANCANGAN.md).

## Lisensi & Kredit Wajib

Proyek ini open source di bawah **Apache License 2.0** (lihat `LICENSE`).
Sesuai pasal 4d lisensi tersebut, setiap redistribusi, source maupun binary,
diubah maupun tidak, **wajib**:

1. Mempertahankan file `NOTICE` beserta atribusi pembuatnya.
2. Menampilkan kredit **"Kamera Pro - dibuat oleh Rann (github.com/RannD101)"**
   di aplikasi. Kredit ini tertanam **terenkripsi** di binary
   (`crates/camera-core/src/credit.rs`), dienkripsi keystream xorshift64 dan
   integritasnya diverifikasi SHA-256 saat runtime. Bila diubah atau dihapus,
   aplikasi menolak berjalan dan menampilkan peringatan pelanggaran lisensi.
3. Metadata kredit (`KameraPro-Credit`) ditanam di setiap file foto/video yang dihasilkan.
4. Pemeriksaan kredit dijalankan otomatis oleh `cargo test` dan CI GitHub Actions.

Catatan jujur: pada proyek open source, enkripsi membuat kredit menjadi
**tamper-evident** (perubahan terdeteksi), bukan mutlak tidak bisa dihapus,
karena kunci dekripsi harus ikut di dalam aplikasi. Perlindungan sebenarnya
bersifat hukum dan bukti kepengarangan: lisensi Apache-2.0 dan riwayat commit
di repositori resmi.

Boleh dipakai, dimodifikasi, dan dijual, asal kredit pembuatnya tidak dihapus.

Kontak: Rann - [github.com/RannD101](https://github.com/RannD101)
