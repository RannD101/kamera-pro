# Rancangan Kamera Pro

Dokumen ini menjelaskan rancangan teknis aplikasi **Kamera Pro**:
aplikasi kamera profesional yang ringan, ditulis dalam Rust, dan
**dibuat khusus untuk Android** dengan prinsip **berguna di semua perangkat
Android**: HP kelas bawah sampai flagship, kamera belakang maupun depan,
emulator, bahkan perangkat tanpa kamera sekaligus (lewat kamera sintetis).
Inti Rust yang sama juga tersedia sebagai CLI `kamera-pro` untuk pengujian
di desktop/server.

Repositori: https://github.com/RannD101/kamera-pro
Lisensi: Apache-2.0 (lihat `LICENSE` dan `NOTICE`).
Kredit wajib: **"Kamera Pro - dibuat oleh Rann (github.com/RannD101)"**.

## 1. Tujuan dan prinsip

1. **Kompatibel untuk semua perangkat Android.**
   Setiap fitur harus tetap berguna walau hardware tidak mendukungnya.
   Kontrol yang tidak didukung perangkat (misalnya ISO/shutter manual di
   perangkat LEGACY) disembunyikan atau dinonaktifkan, bukan menyebabkan error.
2. **Ringan.**
   Bahasa Rust, pemrosesan gambar CPU-only (tanpa GPU, tanpa wgpu),
   font bitmap 5x7 tertanam, video punya fallback MJPEG AVI murni Rust
   sehingga tidak wajib `ffmpeg`.
   Dependensi eksternal dibatasi: `image` hanya di crate `encoder`,
   `nokhwa` hanya di crate `camera-native`.
3. **Tanpa hardware pun jalan.**
   `TestPatternCamera` menjadi sumber frame sintetis dengan semua kontrol
   manual, sehingga semua fitur pro bisa dipakai, diuji, dan didemokan
   di perangkat apa pun, termasuk server tanpa `/dev/video*`.
4. **Kredit pembuat wajib dan terenkripsi.**
   Kredit tidak muncul sebagai string biasa di binary, ditanam di metadata
   setiap file hasil, dan diverifikasi saat runtime serta di CI.
5. **Satu inti, banyak platform.**
   Logika pro tinggal di crate Rust murni yang bisa diuji di host tanpa
   perangkat.

## 2. Arsitektur crate

```
+-------------------------------------------------------------+
|                     crates/kamera-pro                      |
|        aplikasi CLI: argumen, perintah, selftest           |
+-------------------------------------------------------------+
      |            |            |            |        |
      v            v            v            v        v
+-----------+ +----------+ +---------+ +--------+ +--------+
|  camera-  | |  camera- | | render  | | ui     | |gallery |
|  native   | |  core    | | CPU img | | kontrol| | nama   |
|  (nokhwa) | |  setting | | overlay | | tampil | | file   |
+-----------+ +----------+ +---------+ +--------+ +--------+
      |            |            |                      |
      v            v            v                      v
+-----------------------+ +------------------+ +-------------------+
|      camera-hal     | |     encoder      | |      pipeline     |
| trait CameraDevice, | | JPEG/PNG/BMP/PPM| | capture/burst/   |
| Capabilities, Frame,| | video + metadata | | timelapse/bracket|
| TestPatternCamera    | | kredit            | | video              |
+-----------------------+ +------------------+ +-------------------+
```

Peran tiap crate:

| Crate | Isi utama | Dependensi eksternal |
|---|---|---|
| `camera-hal` | `CameraDevice`, `Capabilities`, `Frame` (RGBA8), `TestPatternCamera`, `MockCamera`, tipe error | tidak ada (std) |
| `camera-core` | `Mode`, `Settings`, `adapt_to_capabilities`, `ApplyReport`, preset, modul `credit` | tidak ada (std) |
| `camera-native` | `NativeCamera` + `enumerate()`: kamera fisik lintas platform | `nokhwa` |
| `render` | filter warna, grid, zebra, focus peaking, histogram, teks/watermark, resize | tidak ada (`camera-hal`, `camera-core`) |
| `encoder` | encode gambar, video (`ffmpeg` atau MJPEG AVI), semat/baca metadata kredit | `image` |
| `pipeline` | alur capture foto, burst, timelapse, bracketing, video, timestamp unik | crate workspace |
| `gallery` | penamaan file, deteksi media, daftar media, ukuran file, `ExifInfo` | tidak ada (std) |
| `ui` | `VisibleControls`: kontrol yang tampil sesuai `Capabilities` perangkat | crate workspace |
| `kamera-pro` | CLI binary: parsing argumen, semua perintah, selftest | crate workspace |
| `platforms/android` | aplikasi Android: Kotlin Camera2 + jembatan JNI `NativeBridge` + `build-apk.sh` | `jni` |

## 3. HAL kamera (`camera-hal`)

Semua platform mengimplementasikan trait yang sama:

```rust
pub trait CameraDevice {
    fn capabilities(&self) -> &Capabilities;
    fn descriptor(&self) -> &CameraDescriptor;

    fn start_preview(&mut self, cfg: PreviewConfig) -> Result<()>;
    fn stop_preview(&mut self);

    fn set_iso(&mut self, _iso: u32) -> Result<()>;
    fn set_shutter_secs(&mut self, _secs: f32) -> Result<()>;
    fn set_white_balance_kelvin(&mut self, _kelvin: u32) -> Result<()>;
    fn set_focus(&mut self, _distance: f32) -> Result<()>;
    fn set_exposure_comp(&mut self, _ev: f32) -> Result<()>;

    fn capture_photo(&mut self, cfg: PhotoConfig) -> Result<Photo>;
    fn capture_frame(&mut self) -> Result<Frame>;
    fn start_recording(&mut self, cfg: VideoConfig) -> Result<()>;
    fn stop_recording(&mut self) -> Result<String>;
}
```

Trait ini sengaja tidak mewajibkan `Send`, karena backend kamera asli
(mis. `nokhwa` di atas V4L2) memegang handle platform yang terikat ke
thread pembuatnya. Pipeline berjalan di satu thread per kamera.

### `Capabilities`

Kemampuan perangkat yang dibaca lapisan atas:

- `manual_iso: Option<RangeInclusive<u32>>`
- `manual_shutter_secs: Option<RangeInclusive<f32>>`
- `manual_white_balance: bool`, `manual_focus: bool`
- `raw_capture: bool`, `stabilization: bool`, `flash: bool`
- `max_photo_mp: f32`
- `lenses: Vec<LensInfo>`, `video_modes: Vec<VideoMode>`

Tersedia konstruktor `Capabilities::basic()`, `Capabilities::flagship()`,
dan `Capabilities::synthetic()`.

### `Frame`

Satu frame selalu RGBA8:

```rust
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>, // panjang = width * height * 4
}
```

### Implementasi yang tersedia

- **`TestPatternCamera`** (sintetis): 1280x720 default, ukuran bisa diatur
  dengan `with_size(w, h)`. Menghasilkan 8 color bar di 75% atas dan
  gradien abu-abu di bawah, dengan kotak fokus yang bergerak.
  Perubahan ISO, shutter, white balance, EV, dan fokus memengaruhi gambar
  (exposure factor, pergeseran warna Kelvin, ukuran kotak fokus),
  jadi screenshot/uji benar-benar mencerminkan setting.
- **`MockCamera`** (`flagship()`): untuk unit test adaptasi kapabilitas.
- **`NativeCamera`** (`camera-native`): kamera fisik lewat `nokhwa`
  0.10 (`features = ["input-native"]`). Satu kode untuk Linux V4L2,
  macOS/iOS AVFoundation, dan Windows Media Foundation.
  `enumerate()` mengembalikan `CameraDescriptor` per kamera.
  `open(index)` membuka kamera, membaca `camera_format()` untuk resolusi
  dan fps nyata, lalu mengisi `Capabilities` dari
  `supported_camera_controls()`: Gain -> ISO, Exposure -> shutter,
  WhiteBalance -> WB, Focus -> fokus. Kontrol manual hanya dilaporkan
  didukung bila driver benar-benar menyediakannya.
- **`AndroidCamera`** (`platforms/android`): kontrak HAL placeholder +
  `about_text()`; kamera Android nyata dikendalikan Camera2 di Kotlin
  (lihat bagian 10) dan JPEG hasilnya diproses oleh crate `kamera-android`
  lewat JNI (`process_capture`, `selftest`, `gallery_text`, `verify_file`).

### Pemilihan kamera di CLI

Urutan:
1. `--synthetic` / `--test` atau `--camera synthetic` -> `TestPatternCamera`.
2. `--camera <nomor>` -> buka kamera fisik nomor itu; gagal = error jelas.
3. Default `auto` -> coba kamera fisik pertama (`NativeCamera::open(0)`).
   Bila gagal, otomatis pakai `TestPatternCamera` dengan pesan alasan,
   mis. `kamera fisik tidak tersedia: error platform: buka kamera 0: ...`.

## 4. Logika inti (`camera-core`)

### Mode

`Mode`: `Auto`, `Manual`, `Night`, `Portrait`, `Video`, `SlowMotion`,
`Timelapse`. `Mode::parse` menerima alias Bahasa Indonesia dan Inggris
(`"manual" | "m" | "pro"`, `"night" | "malam"`, `"portrait" | "potret"`,
`"slowmotion" | "slow" | "slow-motion"`,
`"timelapse" | "time-lapse" | "selang"`).

### Setting

```rust
pub struct Settings {
    pub mode: Mode,
    pub iso: Option<u32>,
    pub shutter_secs: Option<f32>,
    pub white_balance_kelvin: Option<u32>,
    pub focus_distance: Option<f32>,
    pub exposure_comp_ev: f32,
    pub photo_format: PhotoFormat,
    pub grid: GridKind,
    pub zebra: bool,
    pub focus_peaking: bool,
    pub histogram: bool,
}
```

`None` berarti otomatis (kamera yang menentukan).

### Adaptasi ke kemampuan perangkat

`adapt_to_capabilities(settings, caps)` adalah kunci "berguna di semua perangkat":

- ISO/shutter di luar rentang -> dijepit (clamp) ke rentang perangkat.
- Kontrol manual yang tidak didukung -> dijadikan `None`.
- RAW/RAW+JPEG pada perangkat tanpa RAW -> kembali ke JPEG.
- Mode `Manual` tanpa satu pun kontrol manual tersisa -> kembali ke `Auto`.

`apply_settings(cam, settings)` menerapkan hasil adaptasi ke kamera dan
mengembalikan `ApplyReport { applied, warnings }`.
Setting yang tidak didukung tidak pernah menggagalkan capture:
ia hanya masuk `warnings`.

### Preset bawaan

`builtin_presets()`: `malam`, `produk`, `vlog`, `lanskap`.
`find_preset(name)` mencari tanpa peka huruf besar/kecil.

## 5. Render CPU (`render`)

Semua pemrosesan gambar berjalan di CPU, tanpa GPU:

- **Filter warna** (`Filter`): `None`, `Monochrome`, `Sepia`, `Vivid`,
  `Cool`, `Warm`, `Negative`. Nama alias Bahasa Indonesia ikut diterima
  oleh `Filter::parse`.
- **Overlay** (`OverlayConfig`): `grid`, `zebra` (ambang default 0.95),
  `focus_peaking` (warna default merah terang), `histogram`, `level_horizon`.
  `OverlayConfig::none()` dipakai sebagai default foto agar hasil bersih.
- **Grid komposisi**: `GridKind::RuleOfThirds` (garis di 1/3 dan 2/3),
  `GoldenRatio` (0.382 dan 0.618), `Square`.
- **Histogram** luma 256 bin + statistik `OverlayStats` (mean luma,
  persen clipped).
- **Teks & watermark**: font bitmap 5x7 tertanam (`src/font.rs`),
  `draw_text`, `draw_text_outlined`, `draw_watermark` (pojok kanan bawah,
  skala otomatis mengikuti lebar frame).
- **`resize_nearest(frame, w, h)`**: nearest-neighbor RGBA8, dipakai pipeline
  untuk mencocokkan ukuran frame kamera dengan ukuran mode video.

## 6. Encoder (`encoder`)

### Gambar

`ImageFormat`: `Jpeg`, `Png`, `Ppm`, `Bmp` dengan `name()`, `extension()`,
`mime()`, `parse()`.
Encode memakai crate `image` (fitur `jpeg`, `png`, `bmp`, `pnm`), PPM ditulis manual.
Kualitas JPEG/PNG 1..100. `decode_image(bytes)` mendekode JPEG/PNG/BMP/PNM menjadi
`Frame` RGBA8 (dipakai jembatan Android untuk menerima JPEG dari Camera2).

### Metadata kredit

Setiap file hasil membawa metadata kredit:

| Format | Penempatan |
|---|---|
| JPEG | segmen komentar `COM` (`KameraPro-Credit: <teks>`) |
| PNG | chunk `tEXt` dengan kunci `KameraPro-Credit` |
| PPM | baris komentar `# KameraPro-Credit: <teks>` |
| AVI | chunk `LIST INFO` (ISFT/ICMT) |
| MP4 | metadata `comment`, plus `artist` dan `copyright` (ffmpeg) |

Fungsi publik: `embed_credit`, `encode_image_with_credit`, `read_credit`,
`metadata_line`, `validate`, `clamp_bitrate`, `estimated_size_mb`,
`resolve_engine`, `start_video`, `ffmpeg_available`, `ffmpeg_has_encoder`.

### Video

- `VideoEngine::Auto`: `ffmpeg` bila ada (MP4/H.264, lewat stdin pipa
  frame mentah), kalau tidak `VideoEngine::Avi` (MJPEG AVI murni Rust).
- `VideoEngine::Ffmpeg`: MP4/H.264, nama engine `"ffmpeg"`.
- `VideoEngine::Avi`: penulis AVI sendiri, nama engine `"avi-mjpeg"`.
- `validate(cfg)` memeriksa ukuran, fps, bitrate; `clamp_bitrate`
  membatasi bitrate ke maksimum yang didukung mode video.
- `VideoWriter` menyediakan `write_frame(&Frame)` (RGBA8) dan `finish()`
  yang mengembalikan `VideoOutput { path, engine, frames, bytes }`.

## 7. Pipeline (`pipeline`)

Alur satu jepretan (`capture_photo`):

1. `apply_settings(cam, settings)` -> setting yang didukung diterapkan.
2. `cam.capture_frame()` -> `Frame` RGBA8.
3. `render_final`: filter -> overlay (bila diminta) -> watermark (bila diminta)
   -> encode + tanam metadata kredit.
4. `save_capture`: buat folder bila belum ada, tulis file, kembalikan
   `CaptureResult { path, format, width, height, bytes, credit }`.

Fungsi lain:

- `capture_burst` -> `BurstPlan { count, interval_ms }`, nama file
  `IMG_<ts>_01.jpg`, `_02`, ...
- `capture_timelapse` -> `TimelapsePlan { interval_secs, total_shots, output_fps }`
  dengan `output_duration_secs()` dan `capture_duration_secs()`.
- `capture_bracketed` -> `bracketing_evs(steps, ev_step)` menghasilkan EV
  simetris (mis. 3 langkah 1 EV -> `[-1.0, 0.0, 1.0]`), `with_ev` menerapkan EV.
- `record_video(cam, settings, video_cfg, dir, timestamp, frames, engine)` ->
  `VideoOutput`; frame yang ukurannya beda di-resize ke ukuran mode video.
- `render_final(frame, opts, grid)` -> `Vec<u8>` tanpa menulis disk (dipakai
  preview dan test).
- `read_credit_from_file(path)`, `audit_credits(dir)` untuk audit kredit.
- `format_timestamp(epoch_secs)` -> `YYYYMMDD_HHMMSS` waktu WIB (UTC+7),
  `timestamp_now()`, `now_epoch()`.
- `unique_timestamp(dir, epoch_secs)`: mencari timestamp yang belum dipakai
  (maju 1 detik bila sudah ada file `IMG_<ts>*`, `VID_<ts>*`, atau
  `PRE_<ts>*`) supaya beberapa batch dalam detik yang sama tidak saling menimpa.

## 8. Galeri & UI

### `gallery`

- Penamaan: `photo_filename(ts, ext)` -> `IMG_<ts>.<ext>`,
  `video_filename_ext(ts, "mp4" | "avi")` -> `VID_<ts>.<ext>`,
  `photo_filename_indexed(ts, n, ext)` -> `IMG_<ts>_<nn>.<ext>`.
- `is_media_file(name)`: ekstensi `jpg, jpeg, png, ppm, bmp, avi, mp4, mov, webm`.
- `list_media(dir)`: daftar file media di folder, terurut terbaru dulu;
  folder yang belum ada mengembalikan daftar kosong.
- `human_size(bytes)`: `"512 B"`, `"12.3 KB"`, `"4.5 MB"`, `"1.20 GB"`.
- `ExifInfo` + `summary()` sebagai kerangka metadata EXIF tahap berikutnya.

### `ui`

`VisibleControls::from_capabilities(caps)` memutuskan kontrol mana yang tampil
(dial ISO, dial shutter, dial WB, slider fokus, toggle RAW, pemilih lensa,
toggle flash, mode manual, mode slow motion, daftar mode tersedia).
`describe_capabilities(caps)` dan `describe_controls(controls)` menghasilkan
baris teks untuk layar "Info Perangkat" dan perintah CLI `capabilities`.

## 9. Aplikasi CLI (`crates/kamera-pro`)

Parser argumen ditulis sendiri (`src/args.rs`), tanpa dependensi eksternal.
Mendukung `--kunci nilai`, `--kunci=nilai`, flag boolean, dan `--` sebagai
pemisah akhir flag.

Perintah:

| Perintah | Fungsi |
|---|---|
| `about` | info aplikasi, status kredit, fitur |
| `credit` | teks kredit terenkripsi, SHA-256, 5 lapis penyebaran kredit |
| `devices` | daftar kamera fisik + sintetis |
| `capabilities` | kapabilitas kamera aktif + kontrol UI |
| `modes`, `presets`, `filters`, `formats` | daftar pilihan |
| `capture` | ambil satu foto |
| `burst` | beberapa foto beruntun (`--count`, `--interval-ms`) |
| `timelapse` | beberapa foto berkala (`--shots`, `--interval`, `--fps`) |
| `bracket` | exposure bracketing (`--steps`, `--step-ev`) |
| `video` | rekam video (`--frames`, `--fps`, `--bitrate`, `--engine`) |
| `preview` | simpan satu frame PNG dengan overlay |
| `gallery` | daftar file di folder output + status kredit |
| `verify <file>` | verifikasi metadata kredit di satu file |
| `selftest` | uji semua fitur tanpa hardware |
| `help` | bantuan |

Opsi setting: `--camera`, `--synthetic`, `--width`, `--height`, `--mode`,
`--preset`, `--iso`, `--shutter`, `--wb`, `--focus`, `--ev`, `--grid`.
Opsi hasil: `--dir`, `--format`, `--quality`, `--filter`, `--watermark`,
`--overlay`, `--zebra`, `--peaking`, `--histogram`, `--grid-overlay`.

Kode keluar: `0` sukses, `1` error biasa, `2` pelanggaran kredit.

Setiap output teks diakhiri kredit pembuat sebagai baris terakhir.

## 10. Aplikasi Android (`platforms/android`)

Aplikasi Android terdiri dari dua bagian yang dipisah jelas:

1. **Kotlin (UI + Camera2)**: `MainActivity.kt`, `PreviewView.kt`,
   `ViewfinderView.kt`, `ShutterButton.kt`, `GalleryActivity.kt`, `NativeBridge.kt`.
   - Izin `CAMERA` diminta saat aplikasi dibuka. Bila ditolak, kamera tidak dibuka
     tetapi Uji Sintetis, Galeri, dan Kredit tetap berfungsi. Izin `RECORD_AUDIO`
     diminta saat pertama kali mode video dipilih; bila ditolak, video direkam
     tanpa suara.
   - Kamera dibuka lewat `CameraManager.openCamera`, preview `PreviewView`
     (turunan `SurfaceView` yang menjaga rasio preview), overlay `ViewfinderView`,
     capture `ImageReader` JPEG. `CameraCharacteristics` dibaca untuk
     `SENSOR_INFO_SENSITIVITY_RANGE`, `SENSOR_INFO_EXPOSURE_TIME_RANGE`,
     `CONTROL_AE_AVAILABLE_MODES`, `CONTROL_AWB_AVAILABLE_MODES`,
     `CONTROL_AE_COMPENSATION_RANGE`, `INFO_SUPPORTED_HARDWARE_LEVEL`,
     `FLASH_INFO_AVAILABLE`, `SCALER_STREAM_CONFIGURATION_MAP`,
     `SCALER_AVAILABLE_MAX_DIGITAL_ZOOM`, `SENSOR_INFO_ACTIVE_ARRAY_SIZE`,
     `LENS_INFO_AVAILABLE_FOCAL_LENGTHS`, `SENSOR_ORIENTATION`, dan `LENS_FACING`.
   - Resolusi foto dapat dipilih dari pengaturan (hingga 6 ukuran JPEG perangkat,
     dibatasi 8 MP agar aman memori di HP kelas bawah, dan diutamakan yang aspeknya sama
     dengan sensor penuh supaya mode Full benar-benar 4:3 penuh). Ukuran preview dicari yang
     rasionya paling dekat dengan rasio terpilih, maksimal 1920 px, dengan bobot selisih rasio
     yang jauh lebih besar daripada selisih ukuran. Ukuran buffer preview dikunci dengan
     `SurfaceHolder.setFixedSize(previewSize.width, previewSize.height)`; tanpa ini SurfaceView
     memakai ukuran view sebagai ukuran buffer, camera device membulatkan stream ke ukuran
     terdekat, lalu SurfaceView meregangkan buffer ke seluruh area view sehingga preview tampak
     gepeng walaupun hasil foto normal. Ukuran video mengikuti rasio terpilih, dibatasi sampai
     1280x720.
   - `ViewfinderView` menggambar mask gelap di luar rasio foto yang dipilih, garis
     grid (sepertiga, golden ratio, kotak), bingkai sudut, dan animasi cincin fokus.
     Rasio yang tersedia hanya 3:4, 9:16, dan Full. UI selalu terkunci potret; saat HP dimiringkan, hanya hasil foto/video yang berubah menjadi lanskap (3:4 jadi 4:3, 9:16 jadi 16:9, Full mengikuti sensor penuh) memakai OrientationEventListener. Preview dan kamera dibangun ulang mengikuti rasio terpilih (tidak teregang), area di luar rasio digelapkan, dan hasil dipotong persis seperti area yang tampak. Ukuran buffer preview selalu dikunci ke ukuran stream kamera lewat `setFixedSize` sehingga SurfaceView tidak meregangkan gambar; log diagnostik menampilkan ukuran capture, preview, dan aktivasi buffer. Rasio overlay di `ViewfinderView` (mask, grid, bingkai sudut) diperbarui bersamaan dengan ukuran preview di `chooseSizes`, bukan memakai rasio mode sebelumnya, sehingga garis bingkai tidak pernah meleset dari tepi preview saat ganti rasio. Bingkai sudut digambar menempel di tepi area foto (pad 1dp) supaya garis sudut dan batas mask menjadi satu garis yang sama. Susunan layar memakai kolom vertikal (bar atas, `previewContainer` dengan bobot sisa tinggi, panel bawah) sehingga preview tidak pernah tertutup tombol dan seluruh gambar terlihat utuh; `PreviewView` dan `ViewfinderView` berada di dalam `previewContainer` yang sama sehingga bingkai rasio tepat mengikuti gambar. Konten memakai padding WindowInsets systemBars + displayCutout agar tidak tertimpa status bar dan tombol rana tidak terpotong navigation bar (wajib untuk targetSdk 35 / Android 15).
   - Kontrol yang tidak didukung hardware disembunyikan:
     - Flash hanya tampil bila `FLASH_INFO_AVAILABLE` true (Off, Auto, Torch).
     - EV hanya tampil bila `CONTROL_AE_COMPENSATION_RANGE` punya rentang.
     - ISO dan shutter manual hanya tampil bila `CONTROL_AE_MODE_OFF` tersedia,
       ada rentang ISO dan exposure, dan hardware level bukan LEGACY.
     - White balance hanya tampil bila ada lebih dari satu `CONTROL_AWB_MODE`.
     - Zoom digital hanya tampil bila `SCALER_AVAILABLE_MAX_DIGITAL_ZOOM` > 1.
     - Tombol ganti lensa hanya aktif bila lensa tujuan ada.
   - UI kamera: bar atas berbentuk pil gelap transparan (flash, rasio, timer, grid,
     pengaturan) dengan label singkat dan warna aksen kuning saat aktif, chip filter
     (Normal, Mono, Sepia, Vivid, Cool, Warm, Negative) dan chip PRO, mode
     Foto/Video, timer 3/10 detik dengan hitung mundur, tap to focus, pinch zoom,
     tombol rana (`ShutterButton`), thumbnail foto terbaru, status chip sementara,
     indikator REC, dan lembar Pengaturan bergaya bottom sheet (resolusi,
     kualitas JPEG, panel PRO, manual ISO/shutter, watermark, Uji Sintetis,
     Kredit, Tentang, log diagnostik).
   - Tombol rana menjalankan foto (`takePhoto`) atau video (`MediaRecorder`
     MPEG-4 H.264 + AAC dengan `TEMPLATE_RECORD`, lalu `stop` dan metadata kredit
     ditempel). Saat merekam, `captureSession` diganti ke sesi rekaman lalu
     dikembalikan ke sesi preview setelah selesai.
   - Galeri (`GalleryActivity`) menampilkan grid 3 kolom foto dan video, pratinjau
     layar penuh, info ukuran/tanggal, Verifikasi Kredit (lewat inti Rust), dan Hapus.
2. **Rust (`kamera-android`)**: `platforms/android/src/lib.rs`, dikompilasi menjadi
   `libkamera_android.so` untuk `arm64-v8a`, `armeabi-v7a`, dan `x86_64`.
   - `Java_com_rannd_kamerapro_NativeBridge_nativeVersion/About/Credit`: teks versi,
     info aplikasi, kredit terenkripsi + verifikasi SHA-256.
   - `..._nativeProcessCapture(data, outDir, format, quality, filter, grid, overlay,
     watermark, aspect, rotation)`: decode JPEG Camera2 (`encoder::decode_image`),
     putar sesuai `rotation` (`render::rotate`), potong ke rasio `aspect`
     (`render::crop_aspect`), terapkan filter/grid/watermark, encode ulang dengan
     metadata kredit, simpan ke `outDir` dengan nama unik. Mengembalikan
     `OK|<path>|<lebar>x<tinggi>|<byte>|<status kredit>` atau `ERR|<pesan>`.
   - `..._nativeStampVideo(path)`: menambahkan kotak MP4 `KMPR` berisi metadata
     kredit di akhir file video (`encoder::append_credit_box`), lalu mengembalikan
     `OK|<byte>` atau `ERR|<pesan>`.
   - `..._nativeSelftest(outDir)`: menjalankan `selftest` inti (4 format gambar,
     7 filter, overlay + watermark, alur JPEG masuk lalu diproses Rust dengan
     rotasi + potong rasio, dan metadata kredit video) dan mengembalikan laporan
     lulus/gagal.
   - `..._nativeGallery(outDir)` dan `..._nativeVerifyFile(path)`: daftar galeri +
     status kredit, verifikasi kredit satu file.
   - File hasil disimpan di `getExternalFilesDir(PICTURES)/KameraPro`, lalu disalin ke
     `Pictures/KameraPro` (foto) atau `Movies/KameraPro` (video) lewat MediaStore
     (Android 10+) atau MediaScanner (Android 7-9).

Konfigurasi build: AGP 8.7.3, Kotlin 2.0.21, compileSdk/targetSdk 35, minSdk 24,
tanpa dependensi AndroidX (hanya platform API), `build-apk.sh` mengotomatiskan
`cargo ndk` + Gradle + `apksigner verify`.

## 11. Kredit wajib dengan enkripsi

Implementasi: `crates/camera-core/src/credit.rs`.

- Teks kredit: `Kamera Pro - dibuat oleh Rann (github.com/RannD101)`
  (51 byte).
- Disimpan sebagai **ciphertext** 51 byte (`CREDIT_CIPHER`), bukan string
  biasa. String aslinya tidak ada di binary.
- Enkripsi: keystream **xorshift64** (seed 64-bit `0x6b616d6572617072`,
  yaitu ASCII "kamerapr"), XOR dengan plaintext.
- Integritas: **SHA-256** dari plaintext disimpan di binary
  (`CREDIT_SHA256`). Saat runtime `verify_bytes` mendekripsi ciphertext,
  menghitung SHA-256, lalu membandingkan. Bila tidak cocok, `verify()`
  mengembalikan `CreditError::Corrupted`, `credit_text()` mengembalikan
  `None`, dan `must_show()` mengembalikan `VIOLATION_NOTICE`.
- Konstanta publik: `ARTIST = "Rann (github.com/RannD101)"`,
  `COPYRIGHT = "2026 Rann - Kamera Pro (Apache-2.0)"`,
  `METADATA_KEY = "KameraPro-Credit"`.
- `ensure_credit()` dipanggil `run` sebelum perintah apa pun. Bila kredit
  rusak, aplikasi menolak berjalan (kode keluar 2) dan menampilkan
  `VIOLATION_NOTICE`.

Penyebaran kredit (5 lapis):

1. Setiap output CLI mencetak kredit (perintah `about`, `credit`,
   dan baris terakhir setiap output).
2. Metadata di setiap file foto/video (lihat tabel di bagian 6).
3. Watermark visual opsional (`--watermark`).
4. Kewajiban lisensi Apache-2.0 pasal 4d + file `NOTICE`.
5. Diperiksa otomatis oleh `cargo test` dan CI GitHub Actions.

Catatan jujur soal batasnya: pada proyek open source siapa pun bisa membaca
kode dan menghapus modul kredit. Enkripsi apa pun tidak bisa mencegah itu
karena kunci dekripsi harus ikut di dalam aplikasi. Jadi mekanisme ini
bersifat **tamper-evident** (perubahan terdeteksi dan aplikasi menolak
jalan), bukan anti-hapus mutlak. Perlindungan sebenarnya bersifat hukum dan
bukti kepengarangan: lisensi Apache-2.0 mewajibkan atribusi (pasal 4d),
dan riwayat commit di repositori resmi membuktikan kepengarangan.
Menghapus kredit berarti melanggar lisensi.

Larangan penjualan: aplikasi ini gratis dan **dilarang diperjualbelikan**.
Aturan lengkapnya ada di `NO-SALE.md` dan ikut ditampilkan di layar Tentang
Android, output `about` dan `help` CLI, serta file `NOTICE`. Penjualan,
penggabungan ke produk berbayar, atau pemasangan di balik paywall tanpa izin
tertulis pembuat tidak diizinkan. Lisensi Apache-2.0 tetap berlaku untuk kode
sumber, dengan tambahan syarat larangan penjualan tersebut.

## 12. Kompatibilitas dan fallback

| Situasi | Yang terjadi |
|---|---|
| Tidak ada kamera fisik (Android/CLI) | `TestPatternCamera` otomatis / tombol Uji Sintetis, semua fitur tetap jalan |
| Izin kamera Android ditolak | kamera tidak dibuka, Uji Sintetis, Galeri, dan Kredit tetap jalan |
| Android hardware level LEGACY / tanpa AE manual | kontrol ISO/shutter manual dinonaktifkan |
| Kamera fisik tidak punya kontrol manual (CLI) | kontrol disembunyikan/dijepit, capture tetap jalan |
| Perangkat tanpa RAW | format RAW/RAW+JPEG jatuh ke JPEG |
| Perangkat tanpa GPU | semua render di CPU |
| `ffmpeg` tidak ada | video memakai MJPEG AVI murni Rust |
| Folder output belum ada | dibuat otomatis saat capture |
| Beberapa batch di detik yang sama | `unique_timestamp` mencegah file tertimpa |
| OS tanpa backend kamera | `camera-native::is_supported()` = false, pakai sintetis |
| Driver tidak mendukung kontrol tertentu | `ApplyReport::warnings`, bukan error |

## 13. Pengujian

- `cargo test --workspace`: 103 unit test di semua crate.
  Menguji HAL, mode/setting/preset, adaptasi kapabilitas, render (filter,
  grid, zebra, peaking, histogram, teks, watermark, resize, rotasi, potong
  rasio), encode/decode gambar dan video (termasuk metadata kredit dan kotak
  `KMPR`), pipeline (foto, burst, timelapse,
  bracketing, video, timestamp unik), galeri, UI, backend native
  (`enumerate` tidak pernah panic), jembatan JNI Android (pemrosesan JPEG,
  selftest, galeri, verifikasi kredit), dan CLI (parser argumen, semua perintah,
  selftest).
- APK Android: dibangun lewat `platforms/android/build-apk.sh` (cargo-ndk 3 ABI
  + Gradle `assembleRelease`), lalu diverifikasi `apksigner verify` dan
  `aapt dump badging`.
- `kamera-pro selftest`: 22 cek end-to-end tanpa hardware: kredit,
  kamera sintetis, 4 format gambar, 7 filter, overlay + watermark, burst,
  bracketing, timelapse, video, adaptasi perangkat lemah, galeri + audit
  kredit, dan perintah `verify`.
- CI GitHub Actions menjalankan `cargo test --workspace`, build rilis,
  `kamera-pro selftest`, pemeriksaan kredit, dan job `apk-android` yang
  membangun APK lengkap (3 ABI) lalu memverifikasi tanda tangannya.

## 14. Rencana tahap lanjut

1. Uji instrumentasi di emulator/perangkat Android nyata (saat ini APK
   diverifikasi lewat build Gradle, `apksigner verify`, dan uji unit Rust
   di host karena lingkungan build tidak punya GPU/KVM untuk emulator).
2. Kontrol white balance dan fokus manual di layar Android (di inti Rust
   sudah ada; UI Android saat ini ISO, shutter, flash).
3. Zoom, tap-to-focus, dan pemilih resolusi di layar Android.
4. Gallery bawaan aplikasi dengan thumbnail dan hapus file.
5. EXIF lengkap (ISO, shutter, focal, aperture, model perangkat) di `gallery`.
6. RAW DNG asli dan profil warna Log pada `encoder`.
7. Audio untuk video (audio gain sudah ada di `VideoConfig`), meter level.
8. Terjemahan ID/EN (`assets/i18n`).
