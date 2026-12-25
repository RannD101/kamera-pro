# Kamera Pro (Rust, khusus Android)

Aplikasi kamera profesional ringan **khusus Android**, ditulis dengan inti
Rust + lapisan Camera2. Diuji langsung di perangkat Android nyata.

Dokumen rancangan: [`docs/RANCANGAN.md`](docs/RANCANGAN.md)
(keputusan 2026-12-25: Android saja, platform lain dicabut).

> **Kamera Pro — dibuat oleh Rann ([github.com/RannD101](https://github.com/RannD101)).**
> Kredit ini wajib dipertahankan di semua redistribusi & fork — lihat [Lisensi](#lisensi--kredit-wajib).

## Struktur

```
kamera-pro/
├── crates/                  # inti Rust (bisa di-unit-test di host)
│   ├── camera-hal/          # trait CameraDevice + Capabilities + MockCamera
│   ├── camera-core/         # mode, setting, adaptasi kemampuan, kredit terenkripsi
│   ├── render/              # preview GPU (wgpu) + overlay zebra/peaking/histogram
│   ├── pipeline/            # burst, timelapse, bracketing
│   ├── encoder/             # validasi bitrate (encode via MediaCodec)
│   ├── gallery/             # EXIF, penamaan file
│   └── ui/                  # kontrol tampil sesuai Capabilities perangkat
├── platforms/
│   └── android/             # satu-satunya platform: Camera2 via JNI/NDK
├── docs/RANCANGAN.md
└── assets/i18n/             # terjemahan ID/EN
```

Kenapa inti dipisah dari lapisan Android: logika pro (validasi setting,
kontrol UI per kemampuan perangkat, kredit) bisa di-test cepat di host
tanpa HP, dan tidak tercampur API Camera2 yang beda-beda tiap merek
(Samsung/Xiaomi/Pixel/Oppo/Vivo). `Capabilities` selalu dibaca dari
`CameraCharacteristics` nyata — kontrol yang tidak didukung HP tidak tampil.

## Status saat ini

Skeleton v0.1.0: semua crate **std-only** (tanpa dependensi eksternal),
14+ unit test hijau. Dependensi ditambahkan per tahap, hanya di crate
yang membutuhkannya:

| Tahap | Bagian | Yang ditambahkan |
|---|---|---|
| 1 MVP | `platforms/android` | Gradle wrapper + Kotlin Activity tipis, `jni`/`ndk`, preview Camera2, foto JPEG, rekam video |
| 1 MVP | `render` + `ui` | `wgpu` preview zero-copy (AHardwareBuffer), UI Slint |
| 2 Kontrol Pro | `camera-core`, `gallery` | manual ISO/shutter/WB/fokus, RAW DNG, `serde` preset, `image` + EXIF |
| 3 Video Pro | `encoder` | bitrate manual, profil Log, audio meter (MediaCodec) |
| 4 Rilis | — | galeri, bahasa ID/EN, Play Store |

## Cara test inti (di host)

```bash
cargo test --workspace
```

Build APK menyusul di tahap 1 (butuh Android SDK/NDK + cargo-ndk);
target minimum Android 8 (API 26) supaya Camera2 manual control tersedia luas.

## Prinsip

1. UI hanya menampilkan kontrol yang didukung `Capabilities` HP itu.
2. Frame tidak disalin ke CPU kecuali saat foto diambil (zero-copy preview).
3. Video memakai hardware encoder MediaCodec, bukan software encoder.
4. Kredit pembuat tertanam terenkripsi dan wajib tampil di layar Tentang.

## Lisensi & Kredit Wajib

Proyek ini open source di bawah **Apache License 2.0** (lihat `LICENSE`).
Sesuai pasal 4d lisensi tersebut, setiap redistribusi — source maupun
binary, diubah maupun tidak — **wajib**:

1. Mempertahankan file `NOTICE` beserta atribusi pembuatnya.
2. Menampilkan kredit **"Kamera Pro — dibuat oleh Rann (github.com/RannD101)"**
   di layar Tentang aplikasi. Kredit ini tertanam terenkripsi di dalam
   binary (`crates/camera-core/src/credit.rs`) dan integritasnya diverifikasi
   hash saat runtime; mengubahnya terdeteksi dan merupakan pelanggaran lisensi.

Boleh dipakai, dimodifikasi, dan dijual — asal kredit pembuatnya tidak dihapus.
