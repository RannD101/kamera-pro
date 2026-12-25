//! Kredit pembuat yang tertanam di binary.
//!
//! Teks kredit disimpan terenkripsi (keystream xorshift64) dan hanya
//! didekripsi saat ditampilkan di layar "Tentang". Integritasnya dijaga
//! hash FNV-1a: kalau ciphertext diubah, [`credit_text`] mengembalikan
//! `None` dan aplikasi tahu kreditnya telah dirusak.
//!
//! Catatan jujur soal batasnya: ini *tamper-evident*, bukan anti-hapus
//! mutlak. Pada proyek open source siapa pun bisa membaca kode dan
//! menghapus modul ini — enkripsi apa pun tidak bisa mencegah itu,
//! karena kunci dekripsi harus ikut di dalam aplikasi. Perlindungan
//! sebenarnya bersifat hukum & bukti: lisensi Apache-2.0 mewajibkan
//! mempertahankan atribusi (lihat file `NOTICE`, pasal 4d), dan riwayat
//! commit di repo resmi membuktikan kepengarangan. Menghapus kredit
//! = melanggar lisensi.

/// Ciphertext kredit. Plaintext hanya ada setelah dekripsi runtime.
const CREDIT_CIPHER: [u8; 128] = [
    140, 243, 190, 29, 28, 203, 167, 44, 36, 49, 196, 119, 82, 105, 246, 61, 102, 193, 43, 9, 72,
    222, 226, 254, 40, 35, 193, 92, 21, 92, 112, 80, 238, 204, 47, 98, 194, 190, 8, 50, 127, 249,
    228, 199, 177, 175, 141, 38, 90, 191, 203, 155, 180, 106, 6, 69, 8, 57, 36, 143, 157, 60, 57,
    122, 29, 66, 157, 244, 202, 58, 33, 37, 245, 193, 141, 35, 104, 2, 17, 114, 179, 205, 173, 130,
    240, 213, 83, 39, 221, 38, 144, 71, 238, 233, 79, 137, 68, 175, 29, 209, 97, 182, 30, 189, 80,
    219, 11, 137, 87, 113, 23, 17, 153, 19, 12, 198, 239, 173, 147, 51, 166, 109, 40, 67, 22, 204,
    181, 59,
];

const CREDIT_SEED: u64 = 0x3a16_c93a_b092_0a13;
/// Hash FNV-1a 64-bit dari plaintext kredit.
const CREDIT_HASH: u64 = 0xde63_e0e5_8ef7_b9bd;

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

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash = (hash ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Teks kredit untuk layar "Tentang".
/// Mengembalikan `None` bila kredit telah diubah/dirusak —
/// pemanggil wajib menampilkan peringatan atribusi dalam kasus itu.
pub fn credit_text() -> Option<String> {
    let plain = decrypt(&CREDIT_CIPHER);
    if fnv1a(&plain) != CREDIT_HASH {
        return None;
    }
    String::from_utf8(plain).ok()
}

/// True bila kredit tertanam utuh dan belum dirusak.
pub fn credit_intact() -> bool {
    credit_text().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credit_decrypts_and_names_author() {
        let text = credit_text().expect("kredit harus utuh");
        assert!(text.contains("Rann"), "kredit: {text}");
        assert!(text.contains("RannD101"), "kredit: {text}");
        assert!(credit_intact());
    }

    #[test]
    fn tampering_is_detected() {
        let mut forged = CREDIT_CIPHER;
        forged[10] ^= 0xFF;
        let plain = decrypt(&forged);
        assert_ne!(fnv1a(&plain), CREDIT_HASH);
    }
}
