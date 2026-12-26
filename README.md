# Kamera Pro (Android)

Aplikasi kamera profesional ringan yang **dibuat khusus untuk Android** dan
**berguna di semua perangkat Android**: kamera utama maupun kamera depan,
HP kelas bawah sampai flagship, bahkan emulator atau perangkat tanpa kamera
sekalipun (lewat kamera sintetis `TestPatternCamera`).

Kamera dan izin ditangani Kotlin lewat **Camera2**, sedangkan seluruh
pengolahan gambar (filter, grid, watermark, encode, metadata kredit) dijalankan
oleh **inti Rust** lewat JNI. Inti Rust yang sama juga bisa dipakai sebagai CLI
`kamera-pro` di desktop/server untuk pengujian dan otomatisasi.

> **Kamera Pro - dibuat oleh Rann ([github.com/RannD101](https://github.com/RannD101)).**
> Kredit ini wajib dipertahankan di semua redistribusi dan fork.
> Lihat [Lisensi & Kredit Wajib](#lisensi--kredit-wajib).

Dokumen rancangan lengkap: [`docs/RANCANGAN.md`](docs/RANCANGAN.md).

## Fitur aplikasi Android

- **UI kamera lengkap** dengan tema gelap: preview berada di area sendiri di antara
  bar atas dan panel bawah sehingga seluruh gambar terlihat (tidak ada bagian preview
  yang tertutup tombol), bingkai sudut area foto, dan mask gelap di luar rasio yang
  dipilih sehingga terlihat persis bagian yang akan tersimpan.
- **Rasio ukuran (aspect ratio)**: hanya `3:4`, `9:16`, dan `Full` (memakai
  rasio sensor). UI selalu terkunci potret; saat HP dimiringkan, hanya hasil foto
  yang berubah menjadi lanskap (`3:4` jadi `4:3`, `9:16` jadi `16:9`, `Full`
  mengikuti sensor penuh). Preview dibangun ulang mengikuti rasio terpilih sehingga
  gambar tidak teregang atau gepeng: rasio stream preview dipilih dengan prioritas
  rasio, ukuran buffer preview dikunci ke ukuran stream kamera
  (`SurfaceHolder.setFixedSize`), ukuran preview selalu sama dengan rasio foto,
  area preview tidak tertutup kontrol, area di luar rasio digelapkan, dan hasil akhir
  diputar sesuai orientasi fisik HP lalu dipotong tepat pada rasio yang tampil di
  layar (`render::rotate` + `render::crop_aspect`). Overlay (mask gelap, grid, dan
  bingkai sudut) selalu mengikuti rasio preview yang baru setelah kamera dibuka ulang,
  dan garis sudut menempel tepat di tepi area foto sehingga hanya ada satu garis batas
  yang benar.
- **Mode Foto dan Video**:
  - Foto: `ImageReader` JPEG, lalu diproses inti Rust (rotasi, potong rasio,
    filter, watermark opsional, encode ulang JPEG + metadata kredit wajib).
  - Video: `MediaRecorder` MPEG-4 (H.264, AAC bila izin mikrofon diberikan)
    dengan `TEMPLATE_RECORD`; setelah selesai, metadata kredit ditambahkan
    ke file MP4 sebagai kotak `KMPR` lewat inti Rust.
- **Timer** 3 detik atau 10 detik dengan hitung mundur besar di layar.
- **Flash**: Off, Auto (untuk foto), dan Torch (lampu nyala saat preview).
- **Tap to focus**: ketuk layar untuk cincin fokus dan pemicu autofocus.
- **Zoom digital**: cubit (pinch) di preview atau slider zoom di panel PRO,
  dibatasi `SCALER_AVAILABLE_MAX_DIGITAL_ZOOM` (maksimal 8x).
- **Grid bantu**: off, sepertiga (rule of thirds), golden ratio, kotak.
  Grid hanya tampilan preview, tidak dibakar ke foto.
- **Filter warna**: Normal, Mono, Sepia, Vivid, Cool, Warm, Negative,
  dipilih lewat chip yang bisa digeser.
- **Panel PRO** (tombol PRO di baris chip): exposure compensation (EV),
  ISO & shutter manual, white balance, dan zoom digital.
- **Kontrol manual ISO & shutter** hanya muncul dan aktif bila perangkat
  mendukung (dibaca dari `CameraCharacteristics`): `SENSOR_INFO_SENSITIVITY_RANGE`,
  `SENSOR_INFO_EXPOSURE_TIME_RANGE`, `CONTROL_AE_AVAILABLE_MODES`,
  `INFO_SUPPORTED_HARDWARE_LEVEL`. Di perangkat LEGACY atau tanpa dukungan,
  kontrol tersebut disembunyikan dan dinonaktifkan otomatis.
- **Flash otomatis** hanya ditampilkan bila perangkat punya flash
  (`FLASH_INFO_AVAILABLE`).
- **Ganti lensa depan/belakang** (tombol disembunyikan bila perangkat hanya
  punya satu kamera).
- **Resolusi foto** dapat diganti dari Pengaturan (daftar hingga 6 ukuran JPEG
  perangkat, dibatasi 8 MP), kualitas JPEG dapat dipilih 100, 95, 92, 85, 75.
- **Lembar Pengaturan**: resolusi foto, kualitas JPEG, panel PRO, manual
  ISO/shutter, watermark kredit, Uji Sintetis, Kredit Pembuat, Tentang,
  dan log diagnostik.
- **Galeri aplikasi**: grid 3 kolom foto dan video, pratinjau layar penuh,
  info ukuran dan tanggal, tombol **Verifikasi Kredit** (memanggil inti Rust)
  dan **Hapus**.
- **Thumbnail** foto terbaru di sebelah tombol rana, ketuk untuk membuka galeri.
- **Simpan ke galeri publik**: foto ke Pictures/KameraPro, video ke
  Movies/KameraPro lewat MediaStore (Android 10+) atau MediaScanner (Android 7
  sampai 9).
- **Uji Sintetis**: menjalankan semua fitur inti tanpa kamera (4 format gambar,
  7 filter, overlay + watermark, alur JPEG masuk lalu diproses Rust, rotasi +
  potong rasio, dan metadata kredit video) dan melaporkan lulus/gagal per item.
- **Kredit wajib terenkripsi** ditanam di binary dan di setiap file foto/video.

## Fitur inti Rust (CLI `kamera-pro`)

Inti yang sama juga tersedia sebagai CLI untuk pengujian tanpa HP:

- Mode pengambilan: auto, manual, night, portrait, video, slow motion, timelapse.
- Kontrol pro: ISO, shutter, white balance (Kelvin), fokus, exposure compensation (EV),
  dengan adaptasi otomatis ke `Capabilities` perangkat.
- Overlay: grid, zebra highlight, focus peaking, histogram.
- Capture lengkap: foto tunggal, burst, timelapse/intervalometer, exposure
  bracketing (HDR), video.
- Format output: JPEG, PNG, BMP, PPM. Video MP4/H.264 lewat `ffmpeg` bila tersedia,
  atau fallback **MJPEG AVI murni Rust** bila tidak ada.
- Galeri & audit: daftar file hasil, ukuran file, cek metadata kredit tiap file.
- Selftest 22 cek end-to-end tanpa hardware.

## Struktur repositori

```
kamera-pro/
├── crates/
│   ├── camera-hal/      # trait CameraDevice, Capabilities, Frame, TestPatternCamera, MockCamera
│   ├── camera-core/     # mode, setting, adaptasi kemampuan, preset, kredit terenkripsi
│   ├── camera-native/   # backend kamera fisik desktop lintas platform di atas nokhwa
│   ├── render/          # pemrosesan gambar CPU: filter, grid, zebra, peaking, histogram, watermark
│   ├── encoder/         # encode/decode JPEG/PNG/BMP/PPM, video ffmpeg/MJPEG AVI, metadata kredit
│   ├── pipeline/        # capture foto, burst, timelapse, bracketing, video, timestamp unik
│   ├── gallery/         # penamaan file, daftar media, ukuran file, EXIF
│   ├── ui/              # kontrol tampil sesuai Capabilities perangkat
│   └── kamera-pro/      # aplikasi CLI: perintah, parsing argumen, selftest
├── platforms/
│   └── android/         # aplikasi Android: Kotlin Camera2 + JNI ke inti Rust
│       ├── app/         # AndroidManifest, MainActivity.kt, NativeBridge.kt, layout, ikon
│       ├── build-apk.sh # build Rust 3 ABI + APK sekaligus
│       └── Cargo.toml   # crate kamera-android (cdylib libkamera_android.so)
├── docs/RANCANGAN.md    # rancangan teknis
├── assets/i18n/         # terjemahan ID/EN
├── NOTICE                 # atribusi wajib (Apache-2.0 pasal 4d)
└── LICENSE                # Apache License 2.0
```

## Cara build APK Android

Prasyarat:

- Rust stable + target Android:
  `rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android`
- `cargo install cargo-ndk --locked`
- Android SDK (platform 35, build-tools 35.0.0) dan NDK `27.2.12479018`
- JDK 17 dan Gradle 8.x (diuji Gradle 8.11.1, Android Gradle Plugin 8.7.3,
  Kotlin 2.0.21)

```bash
# 1. Setel lokasi SDK/NDK (atau isi platforms/android/local.properties)
export ANDROID_HOME=/opt/android-sdk
export ANDROID_NDK_HOME=$ANDROID_HOME/ndk/27.2.12479018

# 2. Build inti Rust untuk Android + APK
platforms/android/build-apk.sh
# hasil: platforms/android/dist/kamera-pro-0.2.5.apk
```

Skrip build melakukan:

1. `cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -o platforms/android/app/src/main/jniLibs`
   lalu `build --release -p kamera-android` (menghasilkan `libkamera_android.so` per ABI).
2. Gradle `assembleRelease` bila `platforms/android/keystore.properties` ada,
   atau `assembleDebug` bila tidak ada.
3. Menyalin APK ke `platforms/android/dist/` dan memverifikasi tanda tangan dengan `apksigner`.

Untuk rilis bertanda tangan sendiri, buat `platforms/android/keystore.properties`
(tidak ikut ke repo):

```properties
storeFile=/path/keystore.jks
storePassword=...
keyAlias=...
keyPassword=...
```

ABI yang dibundel: `arm64-v8a`, `armeabi-v7a`, `x86_64`. Minimal Android 7.0
(API 24), target SDK 35.

## Cara build & jalankan CLI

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
| Android 7.0+ (API 24+), arm64-v8a / armeabi-v7a / x86_64 | Camera2 (Kotlin) + inti Rust via JNI | Tersedia (APK) |
| Android tanpa kamera / izin kamera ditolak | Camera2 gagal halus + `TestPatternCamera` (Uji Sintetis) | Tersedia |
| Android dengan kontrol manual terbatas (LEGACY/LIMITED) | ISO/shutter manual dinonaktifkan otomatis, capture tetap jalan | Tersedia |
| Linux (webcam USB, kamera laptop) | V4L2 lewat `nokhwa` (CLI) | Tersedia |
| macOS / iOS | AVFoundation lewat `nokhwa` (CLI) | Tersedia |
| Windows | Media Foundation lewat `nokhwa` (CLI) | Tersedia |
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

Semua logika inti (HAL, mode, setting, adaptasi kapabilitas, render, encode/decode,
metadata kredit, pipeline, galeri, UI, CLI, jembatan Android) diuji unit tanpa hardware.
Selftest end-to-end CLI:

```bash
cargo run -p kamera-pro -- selftest
```

Selftest memeriksa: integritas kredit, kamera sintetis, 4 format gambar,
7 filter, overlay + watermark, burst, bracketing, timelapse, video (MP4 atau AVI),
adaptasi setting ke perangkat lemah, galeri + audit kredit, dan perintah `verify`.

CI GitHub Actions menjalankan seluruh unit test, selftest, pemeriksaan kredit,
dan membangun APK Android 3 ABI lalu memverifikasi tanda tangannya.

Di Android, tombol **Uji Sintetis** menjalankan pemeriksaan inti yang sama
(termasuk alur JPEG masuk lalu diproses Rust) tanpa membutuhkan kamera.

## Rancangan singkat

- `Frame` selalu RGBA8; semua transformasi gambar di CPU tanpa GPU.
- Di Android: Kotlin Camera2 mengambil JPEG, lalu `NativeBridge.nativeProcessCapture`
  memanggil Rust: decode JPEG, filter, grid/overlay, watermark, encode ulang,
  tanam metadata kredit, simpan ke folder aplikasi lalu disalin ke MediaStore.
- Satu jepretan di CLI: `apply_settings` (yang tidak didukung jadi peringatan, bukan error)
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

Gratis dan **DILARANG DIPERJUALBELIKAN**, asal kredit pembuatnya tidak dihapus.
Lihat [`NO-SALE.md`](NO-SALE.md) untuk rincian larangan penjualan.

Kontak: Rann - [github.com/RannD101](https://github.com/RannD101)
