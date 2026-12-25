//! Preview + overlay profesional dan pemrosesan gambar.
//!
//! Semua operasi di sini murni CPU (bisa jalan di perangkat apa pun,
//! termasuk server tanpa GPU): filter warna, grid komposisi, zebra,
//! focus peaking, histogram, dan watermark teks. Fungsi CPU yang sama
//! dipakai untuk preview dan render foto final.
//!
//! Catatan desain: crate ini hanya bergantung pada `camera-hal` dan
//! `camera-core`, tidak ada API platform sama sekali.

pub mod font;

use camera_core::GridKind;
use camera_hal::Frame;

#[derive(Debug, Clone)]
pub struct OverlayConfig {
    pub zebra: bool,
    /// Ambang zebra 0.0..=1.0 - area lebih terang dari ini ditandai bergaris.
    pub zebra_threshold: f32,
    pub focus_peaking: bool,
    /// Warna peaking RGBA, default merah terang.
    pub peaking_color: [f32; 4],
    pub histogram: bool,
    pub grid: bool,
    pub level_horizon: bool,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            zebra: false,
            zebra_threshold: 0.95,
            focus_peaking: false,
            peaking_color: [1.0, 0.15, 0.15, 1.0],
            histogram: true,
            grid: true,
            level_horizon: true,
        }
    }
}

/// Overlay "bersih" untuk foto final: tidak menggambar apa pun kecuali
/// pengguna meminta. Dipakai pipeline sebagai default foto.
impl OverlayConfig {
    pub fn none() -> Self {
        Self {
            zebra: false,
            zebra_threshold: 0.95,
            focus_peaking: false,
            peaking_color: [1.0, 0.15, 0.15, 1.0],
            histogram: false,
            grid: false,
            level_horizon: false,
        }
    }
}

/// Statistik frame sebelum overlay digambar (dipakai CLI untuk ringkasan).
#[derive(Debug, Clone)]
pub struct OverlayStats {
    pub histogram: [u32; 256],
    pub clipped_percent: f32,
    pub mean_luma: f32,
}

impl OverlayStats {
    pub fn peak_bin(&self) -> usize {
        let mut best = 0;
        for i in 1..256 {
            if self.histogram[i] > self.histogram[best] {
                best = i;
            }
        }
        best
    }
}

// ---------------------------------------------------------------------------
// Filter warna
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    None,
    Monochrome,
    Sepia,
    Vivid,
    Cool,
    Warm,
    Negative,
}

impl Filter {
    pub fn all() -> &'static [Filter] {
        &[
            Filter::None,
            Filter::Monochrome,
            Filter::Sepia,
            Filter::Vivid,
            Filter::Cool,
            Filter::Warm,
            Filter::Negative,
        ]
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Monochrome => "mono",
            Self::Sepia => "sepia",
            Self::Vivid => "vivid",
            Self::Cool => "cool",
            Self::Warm => "warm",
            Self::Negative => "negative",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.to_lowercase().as_str() {
            "none" | "normal" | "off" => Self::None,
            "mono" | "monochrome" | "bw" | "hitamputih" => Self::Monochrome,
            "sepia" => Self::Sepia,
            "vivid" | "cerah" => Self::Vivid,
            "cool" | "dingin" => Self::Cool,
            "warm" | "hangat" => Self::Warm,
            "negative" | "invert" | "negatif" => Self::Negative,
            _ => return None,
        })
    }

    pub fn describe(&self) -> &'static str {
        match self {
            Self::None => "tanpa filter",
            Self::Monochrome => "hitam putih",
            Self::Sepia => "sepia klasik",
            Self::Vivid => "kontras & saturasi tinggi",
            Self::Cool => "nuansa dingin (biru)",
            Self::Warm => "nuansa hangat (kuning-jingga)",
            Self::Negative => "negatif (warna terbalik)",
        }
    }
}

/// Terapkan filter warna ke frame, di tempat (in-place).
pub fn apply_filter(frame: &mut Frame, filter: Filter) {
    if filter == Filter::None {
        return;
    }
    for px in frame.pixels.chunks_exact_mut(4) {
        let (r, g, b) = (px[0] as f32, px[1] as f32, px[2] as f32);
        let (nr, ng, nb) = match filter {
            Filter::None => (r, g, b),
            Filter::Monochrome => {
                let y = 0.299 * r + 0.587 * g + 0.114 * b;
                (y, y, y)
            }
            Filter::Sepia => {
                let y = 0.299 * r + 0.587 * g + 0.114 * b;
                (
                    (y * 1.07 + 20.0).min(255.0),
                    (y * 0.95 + 10.0).min(255.0),
                    (y * 0.72).min(255.0),
                )
            }
            Filter::Vivid => {
                // Kontras S-curve ringan + saturasi 1.35x.
                let y = 0.299 * r + 0.587 * g + 0.114 * b;
                let boost = |c: f32| {
                    let s = y + (c - y) * 1.35;
                    let c2 = (s - 128.0) * 1.15 + 128.0;
                    c2.clamp(0.0, 255.0)
                };
                (boost(r), boost(g), boost(b))
            }
            Filter::Cool => (r * 0.88, g * 0.97, (b * 1.12 + 10.0).min(255.0)),
            Filter::Warm => ((r * 1.12 + 10.0).min(255.0), g * 1.02, b * 0.85),
            Filter::Negative => (255.0 - r, 255.0 - g, 255.0 - b),
        };
        px[0] = nr.clamp(0.0, 255.0) as u8;
        px[1] = ng.clamp(0.0, 255.0) as u8;
        px[2] = nb.clamp(0.0, 255.0) as u8;
    }
}

// ---------------------------------------------------------------------------
// Histogram & statistik
// ---------------------------------------------------------------------------

/// Histogram luminance 256 bin dari frame grayscale.
/// Di versi GPU ini dihitung compute shader; versi CPU ini untuk
/// fallback perangkat tanpa compute shader, foto final, dan unit test.
pub fn histogram_luma(gray: &[u8]) -> [u32; 256] {
    let mut hist = [0u32; 256];
    for &px in gray {
        hist[px as usize] += 1;
    }
    hist
}

/// Persentase piksel yang clipping (putih total) - indikator zebra ringkas.
pub fn clipped_percent(gray: &[u8], threshold: u8) -> f32 {
    if gray.is_empty() {
        return 0.0;
    }
    let clipped = gray.iter().filter(|&&px| px >= threshold).count();
    clipped as f32 / gray.len() as f32 * 100.0
}

/// Rata-rata luminance 0..=255.
pub fn mean_luma(gray: &[u8]) -> f32 {
    if gray.is_empty() {
        return 0.0;
    }
    let sum: u64 = gray.iter().map(|&p| p as u64).sum();
    (sum as f64 / gray.len() as f64) as f32
}

pub fn stats_for(frame: &Frame) -> OverlayStats {
    let luma = frame.luma();
    OverlayStats {
        histogram: histogram_luma(&luma),
        clipped_percent: clipped_percent(&luma, 250),
        mean_luma: mean_luma(&luma),
    }
}

/// Hitung statistik lalu gambar overlay yang diminta langsung ke frame.
/// Urutan: grid -> zebra -> focus peaking -> histogram mini.
pub fn apply_overlays(frame: &mut Frame, cfg: &OverlayConfig, grid: GridKind) -> OverlayStats {
    let stats = stats_for(frame);

    if cfg.grid {
        draw_grid(frame, grid, [255, 255, 255, 160]);
    }
    if cfg.zebra {
        let threshold = (cfg.zebra_threshold.clamp(0.0, 1.0) * 255.0) as u8;
        draw_zebra(frame, threshold);
    }
    if cfg.focus_peaking {
        let c = cfg.peaking_color;
        let rgba = [
            (c[0].clamp(0.0, 1.0) * 255.0) as u8,
            (c[1].clamp(0.0, 1.0) * 255.0) as u8,
            (c[2].clamp(0.0, 1.0) * 255.0) as u8,
            (c[3].clamp(0.0, 1.0) * 255.0) as u8,
        ];
        draw_focus_peaking(frame, rgba, 90);
    }
    if cfg.histogram {
        draw_histogram(frame, &stats.histogram);
    }
    stats
}

// ---------------------------------------------------------------------------
// Menggambar
// ---------------------------------------------------------------------------

#[inline]
fn blend(dst: [u8; 4], src: [u8; 4], alpha: u8) -> [u8; 4] {
    let a = alpha as f32 / 255.0;
    [
        (dst[0] as f32 * (1.0 - a) + src[0] as f32 * a) as u8,
        (dst[1] as f32 * (1.0 - a) + src[1] as f32 * a) as u8,
        (dst[2] as f32 * (1.0 - a) + src[2] as f32 * a) as u8,
        dst[3],
    ]
}

fn draw_hline(frame: &mut Frame, y: u32, x0: u32, x1: u32, color: [u8; 4], alpha: u8) {
    for x in x0..x1.min(frame.width) {
        let blended = blend(frame.pixel(x, y), color, alpha);
        frame.set_pixel(x, y, blended);
    }
}

fn draw_vline(frame: &mut Frame, x: u32, y0: u32, y1: u32, color: [u8; 4], alpha: u8) {
    for y in y0..y1.min(frame.height) {
        let blended = blend(frame.pixel(x, y), color, alpha);
        frame.set_pixel(x, y, blended);
    }
}

/// Gambar grid komposisi: rule of thirds, golden ratio, atau bingkai persegi.
pub fn draw_grid(frame: &mut Frame, kind: GridKind, color: [u8; 4]) {
    if kind == GridKind::Off {
        return;
    }
    let (w, h) = (frame.width, frame.height);
    if w < 3 || h < 3 {
        return;
    }
    match kind {
        GridKind::Off => {}
        GridKind::RuleOfThirds => {
            for i in [1u32, 2] {
                draw_vline(frame, (w * i) / 3, 0, h, color, 160);
                draw_hline(frame, (h * i) / 3, 0, w, color, 160);
            }
        }
        GridKind::GoldenRatio => {
            for num in [382u32, 618] {
                draw_vline(frame, (w * num) / 1000, 0, h, color, 160);
                draw_hline(frame, (h * num) / 1000, 0, w, color, 160);
            }
        }
        GridKind::Square => {
            let side = w.min(h);
            let x0 = (w - side) / 2;
            let y0 = (h - side) / 2;
            let x1 = x0 + side - 1;
            let y1 = y0 + side - 1;
            draw_hline(frame, y0, x0, x1 + 1, color, 200);
            draw_hline(frame, y1, x0, x1 + 1, color, 200);
            draw_vline(frame, x0, y0, y1 + 1, color, 200);
            draw_vline(frame, x1, y0, y1 + 1, color, 200);
        }
    }
}

/// Zebra: tandai area yang luminansinya >= `threshold` dengan garis miring
/// magenta, seperti zebra highlight clipping di kamera pro.
pub fn draw_zebra(frame: &mut Frame, threshold: u8) {
    let luma = frame.luma();
    let w = frame.width as usize;
    for (i, &y) in luma.iter().enumerate() {
        if y < threshold {
            continue;
        }
        let x = (i % w) as u32;
        let row = (i / w) as u32;
        if (x + row) % 6 < 3 {
            frame.set_pixel(x, row, [255, 0, 255, 255]);
        }
    }
}

/// Focus peaking: deteksi tepi Sobel pada luminance, tandai piksel tepi
/// dengan warna terang. Area yang tajam (fokus) langsung terlihat.
pub fn draw_focus_peaking(frame: &mut Frame, color: [u8; 4], edge_threshold: u8) {
    let (w, h) = (frame.width as i32, frame.height as i32);
    if w < 3 || h < 3 {
        return;
    }
    let luma = frame.luma();
    let at = |x: i32, y: i32| -> i32 {
        let xi = x.clamp(0, w - 1) as usize;
        let yi = y.clamp(0, h - 1) as usize;
        luma[yi * w as usize + xi] as i32
    };
    let mut marks: Vec<(u32, u32)> = Vec::new();
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let gx = -at(x - 1, y - 1) + at(x + 1, y - 1) - 2 * at(x - 1, y) + 2 * at(x + 1, y)
                - at(x - 1, y + 1)
                + at(x + 1, y + 1);
            let gy = -at(x - 1, y - 1) - 2 * at(x, y - 1) - at(x + 1, y - 1)
                + at(x - 1, y + 1)
                + 2 * at(x, y + 1)
                + at(x + 1, y + 1);
            let magnitude = (gx.abs() + gy.abs()) / 2;
            if magnitude > edge_threshold as i32 {
                marks.push((x as u32, y as u32));
            }
        }
    }
    for (x, y) in marks {
        frame.set_pixel(x, y, color);
    }
}

/// Histogram mini di pojok kiri atas: 128x48 piksel, 64 kolom.
pub fn draw_histogram(frame: &mut Frame, hist: &[u32; 256]) {
    let cols = 64u32;
    let max_h = 48u32;
    let margin = 8u32;
    if frame.width < cols + margin * 2 || frame.height < max_h + margin * 2 {
        return;
    }
    let mut max_count = 1u32;
    for c in 0..cols {
        let bin = (c * 4) as usize;
        let sum = hist[bin] + hist[bin + 1] + hist[bin + 2] + hist[bin + 3];
        max_count = max_count.max(sum);
    }
    for c in 0..cols {
        let bin = (c * 4) as usize;
        let sum = hist[bin] + hist[bin + 1] + hist[bin + 2] + hist[bin + 3];
        let bar_h = ((sum as f32 / max_count as f32) * max_h as f32) as u32;
        for dy in 0..bar_h {
            let x = margin + c;
            let y = margin + max_h - 1 - dy;
            let blended = blend(frame.pixel(x, y), [0, 255, 120, 255], 200);
            frame.set_pixel(x, y, blended);
        }
    }
}

/// Ubah ukuran frame (nearest-neighbor, RGBA8).
/// Dipakai agar frame dari kamera bisa dipaskan ke ukuran mode video
/// yang diminta di perangkat apa pun.
pub fn resize_nearest(frame: &Frame, width: u32, height: u32) -> Frame {
    if width == 0 || height == 0 {
        return Frame {
            width: 0,
            height: 0,
            pixels: Vec::new(),
        };
    }
    if frame.width == width && frame.height == height && frame.is_valid() {
        return frame.clone();
    }
    let mut out = Frame {
        width,
        height,
        pixels: vec![0u8; width as usize * height as usize * 4],
    };
    if frame.width == 0 || frame.height == 0 || !frame.is_valid() {
        return out;
    }
    for y in 0..height {
        let sy = (y as u64 * frame.height as u64 / height as u64) as u32;
        for x in 0..width {
            let sx = (x as u64 * frame.width as u64 / width as u64) as u32;
            let px = frame.pixel(sx, sy);
            out.set_pixel(x, y, px);
        }
    }
    out
}

/// Putar frame 90 derajat searah jarum jam (lebar dan tinggi bertukar).
pub fn rotate_90_cw(frame: &Frame) -> Frame {
    if !frame.is_valid() {
        return frame.clone();
    }
    let mut out = Frame {
        width: frame.height,
        height: frame.width,
        pixels: vec![0u8; frame.pixels.len()],
    };
    for y in 0..frame.height {
        for x in 0..frame.width {
            out.set_pixel(frame.height - 1 - y, x, frame.pixel(x, y));
        }
    }
    out
}

/// Putar frame 180 derajat.
pub fn rotate_180(frame: &Frame) -> Frame {
    if !frame.is_valid() {
        return frame.clone();
    }
    let mut out = Frame {
        width: frame.width,
        height: frame.height,
        pixels: vec![0u8; frame.pixels.len()],
    };
    for y in 0..frame.height {
        for x in 0..frame.width {
            out.set_pixel(frame.width - 1 - x, frame.height - 1 - y, frame.pixel(x, y));
        }
    }
    out
}

/// Putar frame 270 derajat searah jarum jam (90 derajat berlawanan arah jarum jam).
pub fn rotate_270_cw(frame: &Frame) -> Frame {
    if !frame.is_valid() {
        return frame.clone();
    }
    let mut out = Frame {
        width: frame.height,
        height: frame.width,
        pixels: vec![0u8; frame.pixels.len()],
    };
    for y in 0..frame.height {
        for x in 0..frame.width {
            out.set_pixel(y, frame.width - 1 - x, frame.pixel(x, y));
        }
    }
    out
}

/// Putar frame sesuai derajat kelipatan 90 (0, 90, 180, 270).
/// Nilai lain dianggap 0 (tidak diputar).
pub fn rotate(frame: &Frame, degrees: u32) -> Frame {
    match degrees % 360 {
        90 => rotate_90_cw(frame),
        180 => rotate_180(frame),
        270 => rotate_270_cw(frame),
        _ => frame.clone(),
    }
}

/// Potong frame di tengah mengikuti rasio aspek `aspect_w : aspect_h`.
/// Frame yang sudah sesuai rasio dikembalikan apa adanya (salinan).
pub fn crop_aspect(frame: &Frame, aspect_w: u32, aspect_h: u32) -> Frame {
    if !frame.is_valid() || aspect_w == 0 || aspect_h == 0 {
        return frame.clone();
    }
    let target = aspect_w as f64 / aspect_h as f64;
    let current = frame.width as f64 / frame.height as f64;
    let (new_w, new_h) = if current > target {
        // frame terlalu lebar: potong kiri-kanan
        let w = ((frame.height as f64 * target).round() as u32).clamp(1, frame.width);
        (w, frame.height)
    } else {
        // frame terlalu tinggi: potong atas-bawah
        let h = ((frame.width as f64 / target).round() as u32).clamp(1, frame.height);
        (frame.width, h)
    };
    if new_w == frame.width && new_h == frame.height {
        return frame.clone();
    }
    let left = (frame.width - new_w) / 2;
    let top = (frame.height - new_h) / 2;
    let row_bytes = new_w as usize * 4;
    let mut pixels = Vec::with_capacity(row_bytes * new_h as usize);
    for y in 0..new_h {
        let start = ((top + y) as usize * frame.width as usize + left as usize) * 4;
        pixels.extend_from_slice(&frame.pixels[start..start + row_bytes]);
    }
    Frame {
        width: new_w,
        height: new_h,
        pixels,
    }
}

/// Baca label rasio aspek `"W:H"` (mis. `"3:4"`). `None` bila label
/// kosong, `"off"`, `"full"`, atau tidak valid.
pub fn parse_aspect(label: &str) -> Option<(u32, u32)> {
    let label = label.trim();
    if label.is_empty() || label.eq_ignore_ascii_case("off") || label.eq_ignore_ascii_case("full") {
        return None;
    }
    let (w, h) = label.split_once(':')?;
    let w: u32 = w.trim().parse().ok()?;
    let h: u32 = h.trim().parse().ok()?;
    if w == 0 || h == 0 {
        return None;
    }
    Some((w, h))
}

/// Ukuran frame setelah diputar dan dipotong ke rasio aspek tertentu.
/// Dipakai untuk menampilkan ukuran hasil sebelum capture.
pub fn oriented_size(width: u32, height: u32, rotation: u32, aspect: &str) -> (u32, u32) {
    let (w, h) = if rotation % 180 == 90 {
        (height, width)
    } else {
        (width, height)
    };
    match parse_aspect(aspect) {
        Some((aw, ah)) => {
            let target = aw as f64 / ah as f64;
            let current = w as f64 / h as f64;
            if current > target {
                let nw = ((h as f64 * target).round() as u32).clamp(1, w);
                (nw, h)
            } else {
                let nh = ((w as f64 / target).round() as u32).clamp(1, h);
                (w, nh)
            }
        }
        None => (w, h),
    }
}

// ---------------------------------------------------------------------------
// Teks & watermark
// ---------------------------------------------------------------------------

/// Ukuran teks (piksel) untuk skala tertentu.
pub fn text_size(text: &str, scale: u32) -> (u32, u32) {
    let n = text.chars().count() as u32;
    if n == 0 {
        return (0, 0);
    }
    let w = (n * (font::GLYPH_W + 1) - 1) * scale;
    let h = font::GLYPH_H * scale;
    (w, h)
}

/// Gambar teks memakai font 5x7. `scale` = 1, 2, 3, dst.
pub fn draw_text(frame: &mut Frame, x: u32, y: u32, text: &str, scale: u32, color: [u8; 4]) {
    if scale == 0 {
        return;
    }
    let mut cursor = x;
    for ch in text.chars() {
        let rows = font::glyph(ch);
        for (ry, bits) in rows.iter().enumerate() {
            for cx in 0..font::GLYPH_W {
                // bit 4 = kolom paling kiri
                if bits & (1 << (font::GLYPH_W - 1 - cx)) != 0 {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            let px = cursor + cx * scale + dx;
                            let py = y + ry as u32 * scale + dy;
                            let blended = blend(frame.pixel(px, py), color, color[3]);
                            frame.set_pixel(px, py, blended);
                        }
                    }
                }
            }
        }
        cursor += (font::GLYPH_W + 1) * scale;
    }
}

/// Gambar teks dengan outline (biar tetap terbaca di latar terang).
pub fn draw_text_outlined(
    frame: &mut Frame,
    x: u32,
    y: u32,
    text: &str,
    scale: u32,
    color: [u8; 4],
    outline: [u8; 4],
) {
    let ox = scale.max(1);
    for (dx, dy) in [
        (-(ox as i32), 0),
        (ox as i32, 0),
        (0, -(ox as i32)),
        (0, ox as i32),
    ] {
        let px = (x as i32 + dx).max(0) as u32;
        let py = (y as i32 + dy).max(0) as u32;
        draw_text(frame, px, py, text, scale, outline);
    }
    draw_text(frame, x, y, text, scale, color);
}

/// Skala watermark otomatis yang muat di lebar frame.
pub fn watermark_scale(width: u32, text: &str) -> u32 {
    let n = text.chars().count().max(1) as u32;
    let max_by_width = (width.saturating_sub(16) / (n * (font::GLYPH_W + 1))).max(1);
    max_by_width.clamp(1, 3)
}

/// Gambar watermark kredit di pojok kanan bawah (dengan outline hitam).
/// Mengembalikan kotak (x, y, lebar, tinggi) yang digambar.
pub fn draw_watermark(frame: &mut Frame, text: &str, color: [u8; 4]) -> (u32, u32, u32, u32) {
    let scale = watermark_scale(frame.width, text);
    let (tw, th) = text_size(text, scale);
    let margin = 8u32;
    let x = frame.width.saturating_sub(tw + margin);
    let y = frame.height.saturating_sub(th + margin);
    draw_text_outlined(frame, x, y, text, scale, color, [0, 0, 0, 255]);
    (x, y, tw, th)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame_with_pattern(w: u32, h: u32) -> Frame {
        let mut f = Frame::filled(w, h, [40, 40, 40, 255]);
        for y in 0..h {
            for x in 0..w {
                if x < w / 2 {
                    f.set_pixel(x, y, [220, 220, 220, 255]);
                } else {
                    f.set_pixel(x, y, [20, 20, 20, 255]);
                }
            }
        }
        f
    }

    #[test]
    fn histogram_counts_pixels() {
        let hist = histogram_luma(&[0, 0, 128, 255]);
        assert_eq!(hist[0], 2);
        assert_eq!(hist[128], 1);
        assert_eq!(hist[255], 1);
    }

    #[test]
    fn clipped_percent_works() {
        assert_eq!(clipped_percent(&[255, 255, 0, 0], 250), 50.0);
        assert_eq!(clipped_percent(&[], 250), 0.0);
    }

    #[test]
    fn mean_luma_works() {
        assert_eq!(mean_luma(&[0, 100, 200]), 100.0);
        assert_eq!(mean_luma(&[]), 0.0);
    }

    #[test]
    fn monochrome_filter_equalizes_channels() {
        let mut f = Frame::filled(2, 1, [200, 100, 50, 255]);
        apply_filter(&mut f, Filter::Monochrome);
        let p = f.pixel(0, 0);
        assert_eq!(p[0], p[1]);
        assert_eq!(p[1], p[2]);
        let expected = (0.299 * 200.0 + 0.587 * 100.0 + 0.114 * 50.0) as u8;
        assert_eq!(p[0], expected);
    }

    #[test]
    fn negative_filter_inverts() {
        let mut f = Frame::filled(1, 1, [0, 100, 255, 255]);
        apply_filter(&mut f, Filter::Negative);
        assert_eq!(f.pixel(0, 0), [255, 155, 0, 255]);
    }

    #[test]
    fn filter_none_does_nothing() {
        let mut f = Frame::filled(1, 1, [10, 20, 30, 255]);
        apply_filter(&mut f, Filter::None);
        assert_eq!(f.pixel(0, 0), [10, 20, 30, 255]);
    }

    #[test]
    fn filter_names_roundtrip() {
        for f in Filter::all() {
            assert_eq!(Filter::parse(f.name()), Some(*f));
            assert!(!f.describe().is_empty());
        }
        assert_eq!(Filter::parse("ngawur"), None);
    }

    #[test]
    fn grid_thirds_draws_lines_at_one_third() {
        let mut f = frame_with_pattern(90, 60);
        let before = f.clone();
        draw_grid(&mut f, GridKind::RuleOfThirds, [255, 255, 255, 255]);
        assert_ne!(f.pixel(30, 5), before.pixel(30, 5));
        assert_ne!(f.pixel(60, 5), before.pixel(60, 5));
        assert_ne!(f.pixel(5, 20), before.pixel(5, 20));
        assert_eq!(f.pixel(10, 5), before.pixel(10, 5));
    }

    #[test]
    fn grid_square_and_golden_and_off() {
        let mut f = frame_with_pattern(100, 80);
        let before = f.clone();
        draw_grid(&mut f, GridKind::Square, [255, 255, 255, 255]);
        assert_ne!(f.pixel(10, 0), before.pixel(10, 0));

        let mut g = frame_with_pattern(100, 80);
        let before_g = g.clone();
        draw_grid(&mut g, GridKind::GoldenRatio, [255, 255, 255, 255]);
        assert_ne!(g.pixel(38, 3), before_g.pixel(38, 3));

        let mut o = frame_with_pattern(100, 80);
        let before_o = o.clone();
        draw_grid(&mut o, GridKind::Off, [255, 255, 255, 255]);
        assert_eq!(o, before_o);
    }

    #[test]
    fn zebra_marks_bright_pixels_only() {
        let mut f = frame_with_pattern(20, 10);
        draw_zebra(&mut f, 200);
        // Area terang (kiri) kena pola zebra magenta di sebagian piksel.
        let mut magenta = 0;
        for x in 0..10 {
            for y in 0..10 {
                if f.pixel(x, y) == [255, 0, 255, 255] {
                    magenta += 1;
                }
            }
        }
        assert!(magenta > 0, "harus ada piksel zebra magentana");
        // Area gelap tidak disentuh.
        assert_eq!(f.pixel(15, 3), [20, 20, 20, 255]);
    }

    #[test]
    fn focus_peaking_marks_edges() {
        let mut f = frame_with_pattern(20, 10);
        draw_focus_peaking(&mut f, [255, 0, 0, 255], 40);
        let red = |x: u32, y: u32| f.pixel(x, y) == [255, 0, 0, 255];
        // Tepi vertikal ada di sekitar x = 9..10
        let mut edge_marks = 0;
        for y in 1..9 {
            for x in 8..12 {
                if red(x, y) {
                    edge_marks += 1;
                }
            }
        }
        assert!(edge_marks > 0, "tepi harus ditandai");
        assert!(!red(2, 2), "area datar tidak ditandai");
    }

    #[test]
    fn text_draws_inside_expected_box() {
        let mut f = Frame::filled(100, 40, [0, 0, 0, 255]);
        let (w, h) = text_size("AB", 2);
        assert_eq!(w, (2 * 6 - 1) * 2);
        assert_eq!(h, 14);
        draw_text(&mut f, 5, 5, "AB", 2, [255, 255, 255, 255]);
        // Harus ada piksel putih di dalam kotak dan tidak ada di luar kotak.
        let mut inside = 0;
        for y in 0..40 {
            for x in 0..100 {
                let white = f.pixel(x, y) == [255, 255, 255, 255];
                let in_box = x >= 5 && x < 5 + w && y >= 5 && y < 5 + h;
                if white {
                    assert!(in_box, "piksel di luar kotak: ({x},{y})");
                    inside += 1;
                }
            }
        }
        assert!(inside > 0);
    }

    #[test]
    fn text_is_clipped_safely_at_edges() {
        let mut f = Frame::filled(10, 10, [0, 0, 0, 255]);
        draw_text(&mut f, 8, 8, "WWWW", 3, [255, 255, 255, 255]);
        // Tidak panik dan ukuran tetap valid.
        assert!(f.is_valid());
    }

    #[test]
    fn watermark_lands_in_bottom_right() {
        let mut f = Frame::filled(200, 100, [0, 0, 0, 255]);
        let mut scratch = f.clone();
        let (x, y, w, h) = draw_watermark(&mut scratch, "KAMERA PRO", [255, 255, 255, 255]);
        assert!(x + w <= 200);
        assert!(y + h <= 100);
        assert!(x > 0 && y > 0);
        draw_watermark(&mut f, "KAMERA PRO", [255, 255, 255, 255]);
        let mut white = 0;
        for yy in y..y + h {
            for xx in x..x + w {
                if f.pixel(xx, yy)[0] > 200 && f.pixel(xx, yy)[1] > 200 {
                    white += 1;
                }
            }
        }
        assert!(white > 0);
    }

    #[test]
    fn watermark_scale_fits_small_frames() {
        assert_eq!(watermark_scale(50, "KREDIT PANJANG SEKALI"), 1);
        assert_eq!(watermark_scale(1280, "KAMERA PRO"), 3);
        assert!(watermark_scale(320, "KAMERA PRO - DIBUAT OLEH RANN") >= 1);
    }

    #[test]
    fn resize_nearest_maps_corners_and_is_noop_when_same() {
        let f = frame_with_pattern(10, 8);
        let same = resize_nearest(&f, 10, 8);
        assert_eq!(same, f);
        let up = resize_nearest(&f, 20, 16);
        assert_eq!((up.width, up.height), (20, 16));
        assert_eq!(up.pixel(0, 0), f.pixel(0, 0));
        assert_eq!(up.pixel(19, 15), f.pixel(9, 7));
        // kiri terang, kanan gelap tetap terjaga
        assert!(up.pixel(2, 2)[0] > 200);
        assert!(up.pixel(17, 2)[0] < 40);
        let down = resize_nearest(&f, 5, 4);
        assert_eq!((down.width, down.height), (5, 4));
        assert!(down.is_valid());
        assert_eq!(resize_nearest(&f, 0, 4).pixels.len(), 0);
    }

    #[test]
    fn apply_overlays_draws_histogram_and_reports_stats() {
        let mut f = frame_with_pattern(160, 100);
        let cfg = OverlayConfig::default();
        let stats = apply_overlays(&mut f, &cfg, GridKind::RuleOfThirds);
        assert!(f.is_valid());
        assert_eq!(stats.histogram.iter().sum::<u32>(), 160 * 100);
        assert!(stats.mean_luma > 0.0);
        assert!(stats.peak_bin() < 256);
        // histogram mini digambar di pojok kiri atas
        assert!(f.pixel(8, 8)[1] > 40);
    }

    #[test]
    fn clean_overlay_draws_nothing() {
        let mut f = frame_with_pattern(160, 100);
        let before = f.clone();
        let cfg = OverlayConfig::none();
        let stats = apply_overlays(&mut f, &cfg, GridKind::RuleOfThirds);
        assert_eq!(f, before);
        assert!(stats.clipped_percent >= 0.0);
    }

    #[test]
    fn rotate_maps_corners_and_swaps_dimensions() {
        // Frame 3x2: pojok kiri atas merah, pojok kanan atas hijau,
        // pojok kiri bawah biru, pojok kanan bawah putih.
        let mut f = Frame::filled(3, 2, [0, 0, 0, 255]);
        f.set_pixel(0, 0, [255, 0, 0, 255]);
        f.set_pixel(2, 0, [0, 255, 0, 255]);
        f.set_pixel(0, 1, [0, 0, 255, 255]);
        f.set_pixel(2, 1, [255, 255, 255, 255]);

        // 90 derajat searah jarum jam: (0,0) -> (height-1, 0) = (1, 0).
        let r90 = rotate(&f, 90);
        assert_eq!((r90.width, r90.height), (2, 3));
        assert_eq!(r90.pixel(1, 0), [255, 0, 0, 255]);
        assert_eq!(r90.pixel(1, 2), [0, 255, 0, 255]);
        assert_eq!(r90.pixel(0, 0), [0, 0, 255, 255]);
        assert_eq!(r90.pixel(0, 2), [255, 255, 255, 255]);

        // 180 derajat: pojok kiri atas pindah ke kanan bawah.
        let r180 = rotate(&f, 180);
        assert_eq!((r180.width, r180.height), (3, 2));
        assert_eq!(r180.pixel(2, 1), [255, 0, 0, 255]);
        assert_eq!(r180.pixel(0, 0), [255, 255, 255, 255]);

        // 270 derajat: (0,0) -> (0, width-1) = (0, 2).
        let r270 = rotate(&f, 270);
        assert_eq!((r270.width, r270.height), (2, 3));
        assert_eq!(r270.pixel(0, 2), [255, 0, 0, 255]);
        assert_eq!(r270.pixel(0, 0), [0, 255, 0, 255]);

        // 0 dan 360 tidak mengubah apa pun.
        assert_eq!(rotate(&f, 0), f);
        assert_eq!(rotate(&f, 360), f);
        // Empat kali 90 kembali ke asal.
        assert_eq!(rotate(&rotate(&rotate(&rotate(&f, 90), 90), 90), 90), f);
    }

    #[test]
    fn crop_aspect_centers_and_keeps_requested_ratio() {
        let mut f = Frame::filled(8, 6, [10, 20, 30, 255]);
        // tandai baris paling atas dan kolom 1 (yang menjadi kolom kiri setelah potong)
        for x in 0..8 {
            f.set_pixel(x, 0, [255, 0, 0, 255]);
        }
        for y in 0..6 {
            f.set_pixel(1, y, [0, 255, 0, 255]);
        }
        // 1:1 dari 8x6 -> 6x6, potong kiri-kanan 1 piksel.
        let sq = crop_aspect(&f, 1, 1);
        assert_eq!((sq.width, sq.height), (6, 6));
        // kolom kiri hasil adalah kolom 1 asli (hijau di baris 2)
        assert_eq!(sq.pixel(0, 2), [0, 255, 0, 255]);
        // baris atas hasil adalah baris 0 asli mulai kolom 1 (merah)
        assert_eq!(sq.pixel(2, 0), [255, 0, 0, 255]);

        // 3:4 dari 8x6 (lebar) -> lebar 4.5 dibulatkan 5, tinggi 6.
        let portrait = crop_aspect(&f, 3, 4);
        assert_eq!((portrait.width, portrait.height), (5, 6));

        // 4:3 dari 8x6 sudah sesuai -> salinan identik.
        assert_eq!(crop_aspect(&f, 4, 3), f);

        // 9:16 dari 8x6 -> tinggi 8*16/9 = 14 -> dijepit ke 6? tidak:
        // 8/6 = 1.333 < 0.5625? salah, 1.333 > 0.5625 -> potong lebar:
        // 6 * 9 / 16 = 3.375 -> 3, jadi 3x6.
        let tall = crop_aspect(&f, 9, 16);
        assert_eq!((tall.width, tall.height), (3, 6));

        // Label tidak valid atau off -> frame apa adanya.
        assert_eq!(parse_aspect("off"), None);
        assert_eq!(parse_aspect("full"), None);
        assert_eq!(parse_aspect(""), None);
        assert_eq!(parse_aspect("abc"), None);
        assert_eq!(parse_aspect("0:4"), None);
        assert_eq!(parse_aspect(" 3 : 4 "), Some((3, 4)));
    }

    #[test]
    fn oriented_size_matches_rotate_then_crop() {
        // Sensor 4000x3000 (4:3), diputar 90 -> 3000x4000 (3:4).
        assert_eq!(oriented_size(4000, 3000, 90, "3:4"), (3000, 4000));
        assert_eq!(oriented_size(4000, 3000, 90, "9:16"), (2250, 4000));
        assert_eq!(oriented_size(4000, 3000, 90, "1:1"), (3000, 3000));
        assert_eq!(oriented_size(4000, 3000, 90, "4:3"), (3000, 2250));
        assert_eq!(oriented_size(4000, 3000, 90, "off"), (3000, 4000));
        assert_eq!(oriented_size(4000, 3000, 0, "4:3"), (4000, 3000));
    }
}
