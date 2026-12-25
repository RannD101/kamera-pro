//! Pipeline pengambilan gambar: burst, timelapse/intervalometer,
//! dan exposure bracketing. Perencanaan murni di sini; eksekusi
//! frame-per-frame berjalan di capture thread platform.

use camera_core::Settings;

#[derive(Debug, Clone)]
pub struct BurstPlan {
    pub count: u32,
    pub interval_ms: u32,
}

#[derive(Debug, Clone)]
pub struct TimelapsePlan {
    pub interval_secs: f32,
    pub total_shots: u32,
    /// FPS video hasil akhir (umumnya 24/30).
    pub output_fps: u32,
}

impl TimelapsePlan {
    /// Durasi video hasil akhir dalam detik.
    pub fn output_duration_secs(&self) -> f32 {
        self.total_shots as f32 / self.output_fps as f32
    }

    /// Total waktu pengambilan di lapangan dalam detik.
    pub fn capture_duration_secs(&self) -> f32 {
        self.interval_secs * self.total_shots as f32
    }
}

/// Rencana bracketing: daftar exposure compensation (EV) yang akan diambil,
/// mis. steps=3, ev_step=1.0 -> [-1.0, 0.0, 1.0] untuk HDR.
pub fn bracketing_evs(steps: u32, ev_step: f32) -> Vec<f32> {
    if steps == 0 {
        return Vec::new();
    }
    let half = (steps as f32 - 1.0) / 2.0;
    (0..steps).map(|i| (i as f32 - half) * ev_step).collect()
}

/// Terapkan satu langkah bracketing ke setting dasar.
pub fn with_ev(base: &Settings, ev: f32) -> Settings {
    let mut s = base.clone();
    s.exposure_comp_ev = (base.exposure_comp_ev + ev).clamp(-4.0, 4.0);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bracketing_is_symmetric() {
        assert_eq!(bracketing_evs(3, 1.0), vec![-1.0, 0.0, 1.0]);
        assert_eq!(bracketing_evs(5, 0.5), vec![-1.0, -0.5, 0.0, 0.5, 1.0]);
        assert!(bracketing_evs(0, 1.0).is_empty());
    }

    #[test]
    fn timelapse_math() {
        let plan = TimelapsePlan { interval_secs: 2.0, total_shots: 300, output_fps: 30 };
        assert_eq!(plan.output_duration_secs(), 10.0);
        assert_eq!(plan.capture_duration_secs(), 600.0);
    }
}
