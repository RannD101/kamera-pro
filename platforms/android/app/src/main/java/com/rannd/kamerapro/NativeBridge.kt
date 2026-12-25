package com.rannd.kamerapro

/**
 * Jembatan ke inti Rust (libkamera_android.so).
 *
 * Nama method dan paket harus cocok persis dengan fungsi JNI di
 * platforms/android/src/lib.rs:
 * Java_com_rannd_kamerapro_NativeBridge_<method>.
 */
object NativeBridge {
    init {
        System.loadLibrary("kamera_android")
    }

    /** Versi aplikasi, misalnya "Kamera Pro v0.1.0". */
    external fun nativeVersion(): String

    /** Info aplikasi + status kredit pembuat terenkripsi. */
    external fun nativeAbout(): String

    /** Teks kredit pembuat + verifikasi SHA-256. */
    external fun nativeCredit(): String

    /**
     * Proses JPEG hasil Camera2: decode, filter, grid, watermark, lalu
     * encode ulang dengan metadata kredit wajib.
     *
     * Hasil: "OK|<path>|<lebar>x<tinggi>|<byte>|<status kredit>" atau "ERR|<pesan>".
     */
    external fun nativeProcessCapture(
        data: ByteArray,
        outDir: String,
        format: String,
        quality: Int,
        filter: String,
        grid: String,
        overlay: Boolean,
        watermark: Boolean,
    ): String

    /** Uji semua fitur inti tanpa hardware kamera (kamera sintetis). */
    external fun nativeSelftest(outDir: String): String

    /** Daftar isi folder hasil + status kredit tiap file. */
    external fun nativeGallery(outDir: String): String

    /** Verifikasi metadata kredit pada satu file. */
    external fun nativeVerifyFile(path: String): String
}
