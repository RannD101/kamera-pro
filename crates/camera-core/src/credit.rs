//! Kredit pembuat yang tertanam di binary.
//!
//! Teks kredit disimpan **terenkripsi** (keystream xorshift64 dari kunci
//! 64-bit) dan integritasnya diverifikasi dengan **SHA-256** saat runtime.
//! Teks asli tidak pernah muncul sebagai string biasa di binary: hanya
//! ciphertext. Kalau ciphertext diubah/dihapus, [`credit_text`] mengembalikan
//! `None`, [`verify`] error, dan aplikasi menolak jalan (lihat `main`).
//!
//! Kredit disebar ke banyak lapisan:
//! 1. Ditampilkan di setiap perintah (`about` dan footer output).
//! 2. Ditanam sebagai metadata di setiap file foto/video yang dihasilkan
//!    (lihat crate `encoder`).
//! 3. Opsional dibakar sebagai watermark visual di foto (`--watermark`).
//! 4. Diwajibkan lisensi Apache-2.0 pasal 4d lewat file `NOTICE`.
//! 5. Diverifikasi CI: jika kredit hilang, `cargo test` dan workflow CI gagal.
//!
//! Catatan jujur soal batasnya: ini *tamper-evident*, bukan anti-hapus
//! mutlak. Pada proyek open source siapa pun bisa membaca kode dan
//! menghapus modul ini; enkripsi apa pun tidak bisa mencegah itu, karena
//! kunci dekripsi harus ikut di dalam aplikasi. Perlindungan sebenarnya
//! bersifat hukum & bukti: lisensi Apache-2.0 mewajibkan mempertahankan
//! atribusi (lihat `NOTICE`, pasal 4d), dan riwayat commit di repo resmi
//! membuktikan kepengarangan. Menghapus kredit = melanggar lisensi.

/// Panjang plaintext kredit (byte).
const CREDIT_LEN: usize = 51;

/// Ciphertext kredit (panjang = `CREDIT_LEN`). Plaintext hanya ada
/// setelah dekripsi runtime.
const CREDIT_CIPHER: [u8; CREDIT_LEN] = [
    89, 47, 57, 67, 78, 181, 219, 54, 42, 197, 155, 183, 123, 73, 164, 154, 56, 152, 224, 251, 47,
    212, 140, 26, 104, 190, 222, 150, 127, 23, 47, 108, 4, 87, 1, 74, 251, 224, 34, 62, 46, 174,
    160, 34, 1, 235, 140, 200, 200, 22, 192,
];

/// Kunci keystream xorshift64 (seed 64-bit).
const CREDIT_SEED: u64 = 0x6b61_6d65_7261_7072;

/// SHA-256 dari plaintext kredit.
const CREDIT_SHA256: [u8; 32] = [
    0x40, 0x2e, 0xe5, 0x55, 0xc2, 0x47, 0x29, 0xbc, 0x79, 0x5f, 0x58, 0xe6, 0xac, 0xaf, 0xac, 0x41,
    0x0a, 0xff, 0xb8, 0x19, 0xe6, 0xd2, 0x9b, 0xdf, 0x91, 0x88, 0x37, 0x2a, 0x07, 0x15, 0x16, 0x68,
];

/// Pesan saat kredit tertanam rusak/diubah.
pub const VIOLATION_NOTICE: &str = "PERINGATAN: kredit pembuat telah diubah atau dihapus - \
ini melanggar lisensi Apache-2.0. Lihat file NOTICE di repositori resmi \
https://github.com/RannD101/kamera-pro";

/// Kunci metadata kredit yang ditanam ke file foto/video.
pub const METADATA_KEY: &str = "KameraPro-Credit";
pub const ARTIST: &str = "Rann (github.com/RannD101)";
pub const COPYRIGHT: &str = "2026 Rann - Kamera Pro (Apache-2.0)";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreditError {
    /// Ciphertext tidak menghasilkan SHA-256 yang diharapkan.
    Corrupted,
    /// Plaintext bukan UTF-8 valid.
    InvalidUtf8,
}

impl std::fmt::Display for CreditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Corrupted => write!(f, "kredit pembuat rusak atau telah diubah"),
            Self::InvalidUtf8 => write!(f, "kredit pembuat bukan UTF-8 valid"),
        }
    }
}

impl std::error::Error for CreditError {}

fn decrypt(cipher: &[u8]) -> Vec<u8> {
    let mut state = CREDIT_SEED;
    cipher
        .iter()
        .map(|&b| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            b ^ (state & 0xFF) as u8
        })
        .collect()
}

/// SHA-256 standar (FIPS 180-4), implementasi murni Rust tanpa dependensi.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn verify_bytes(cipher: &[u8]) -> Result<String, CreditError> {
    let plain = decrypt(cipher);
    if sha256(&plain) != CREDIT_SHA256 {
        return Err(CreditError::Corrupted);
    }
    String::from_utf8(plain).map_err(|_| CreditError::InvalidUtf8)
}

/// Teks kredit untuk layar "Tentang" dan footer CLI.
/// Mengembalikan `None` bila kredit telah diubah/dirusak.
pub fn credit_text() -> Option<String> {
    verify_bytes(&CREDIT_CIPHER).ok()
}

/// True bila kredit tertanam utuh dan belum dirusak.
pub fn credit_intact() -> bool {
    credit_text().is_some()
}

/// Verifikasi kredit; dipanggil `main` sebelum perintah apa pun dijalankan.
pub fn verify() -> Result<String, CreditError> {
    verify_bytes(&CREDIT_CIPHER)
}

/// Teks yang WAJIB ditampilkan: kredit asli, atau peringatan pelanggaran
/// bila kredit telah dirusak. Tidak pernah mengembalikan string kosong.
pub fn must_show() -> String {
    match verify() {
        Ok(text) => text,
        Err(_) => VIOLATION_NOTICE.to_string(),
    }
}

/// Teks kredit untuk metadata file (foto/video).
pub fn metadata_text() -> String {
    must_show()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(d: [u8; 32]) -> String {
        d.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn sha256_known_vectors() {
        // Vektor uji standar FIPS 180-4.
        assert_eq!(
            hex(sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex(sha256(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn credit_decrypts_and_names_author() {
        let text = credit_text().expect("kredit harus utuh");
        assert!(text.contains("Rann"), "kredit: {text}");
        assert!(text.contains("RannD101"), "kredit: {text}");
        assert!(text.contains("Kamera Pro"), "kredit: {text}");
        assert!(credit_intact());
        assert_eq!(verify().unwrap(), text);
        assert_eq!(must_show(), text);
        assert_eq!(text.len(), CREDIT_LEN);
    }

    #[test]
    fn ciphertext_is_actually_encrypted() {
        let raw = CREDIT_CIPHER.to_vec();
        assert!(!raw.windows(4).any(|w| w == b"Rann"));
        assert!(!raw.windows(4).any(|w| w == b"Kama"));
    }

    #[test]
    fn tampering_is_detected() {
        let mut forged = CREDIT_CIPHER;
        forged[10] ^= 0xFF;
        assert_eq!(verify_bytes(&forged), Err(CreditError::Corrupted));
        let mut truncated = CREDIT_CIPHER.to_vec();
        truncated.truncate(CREDIT_LEN - 1);
        assert_eq!(verify_bytes(&truncated), Err(CreditError::Corrupted));
        assert_eq!(verify_bytes(&[]), Err(CreditError::Corrupted));
    }

    #[test]
    fn violation_notice_is_never_empty() {
        assert!(VIOLATION_NOTICE.contains("Apache-2.0"));
        assert!(VIOLATION_NOTICE.contains("NOTICE"));
        assert!(!VIOLATION_NOTICE.is_empty());
    }
}
