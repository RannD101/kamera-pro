//! Abstraksi hardware encoder video.
//!
//! Encoding selalu memakai encoder bawaan OS (MediaCodec di Android,
//! VideoToolbox di iOS/macOS, Media Foundation di Windows, VA-API di
//! Linux) — bukan software encoder — supaya baterai awet dan kualitas
//! maksimal. Crate ini memvalidasi konfigurasi sebelum diteruskan.

use camera_hal::{CameraError, Result, VideoConfig};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorProfile {
    Standard,
    /// Flat/Log untuk color grading.
    Log,
    Vivid,
}

/// Pastikan bitrate yang diminta tidak melebihi kemampuan mode video
/// perangkat; jepit ke batas maksimum bila perlu.
pub fn clamp_bitrate(cfg: &VideoConfig) -> VideoConfig {
    let mut cfg = cfg.clone();
    cfg.bitrate_mbps = cfg.bitrate_mbps.clamp(1, cfg.mode.max_bitrate_mbps);
    cfg.audio_gain_db = cfg.audio_gain_db.clamp(-24.0, 24.0);
    cfg
}

/// Perkiraan ukuran file hasil rekaman (MB) untuk durasi tertentu,
/// ditampilkan ke pengguna sebelum merekam.
pub fn estimated_size_mb(cfg: &VideoConfig, duration_secs: f32) -> f32 {
    // bitrate video (Mbps) + audio AAC 0.256 Mbps, dibagi 8 -> MB/detik
    (cfg.bitrate_mbps as f32 + 0.256) / 8.0 * duration_secs
}

/// Validasi akhir sebelum start_recording diteruskan ke platform.
pub fn validate(cfg: &VideoConfig) -> Result<()> {
    if cfg.mode.fps == 0 || cfg.mode.width == 0 || cfg.mode.height == 0 {
        return Err(CameraError::OutOfRange("video mode"));
    }
    if cfg.bitrate_mbps == 0 {
        return Err(CameraError::OutOfRange("bitrate"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use camera_hal::{VideoCodec, VideoMode};

    fn cfg(bitrate: u32) -> VideoConfig {
        VideoConfig {
            mode: VideoMode {
                width: 3840,
                height: 2160,
                fps: 60,
                codec: VideoCodec::H265,
                max_bitrate_mbps: 100,
            },
            bitrate_mbps: bitrate,
            audio_gain_db: 99.0,
        }
    }

    #[test]
    fn bitrate_and_gain_are_clamped() {
        let c = clamp_bitrate(&cfg(500));
        assert_eq!(c.bitrate_mbps, 100);
        assert_eq!(c.audio_gain_db, 24.0);
    }

    #[test]
    fn size_estimate_is_sane() {
        // 100 Mbps selama 60 detik ≈ 752 MB
        let mb = estimated_size_mb(&cfg(100), 60.0);
        assert!((740.0..765.0).contains(&mb), "dapat {mb}");
    }
}
