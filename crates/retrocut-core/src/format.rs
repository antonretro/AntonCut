//! Output formats. One project has one edit and several formats, so the same
//! cut can ship as a YouTube video, a Short, a Reel and an Instagram post.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Format {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
}

impl Format {
    pub fn new(name: &str, width: u32, height: u32) -> Format {
        Format { name: name.into(), width, height, fps_num: 60, fps_den: 1 }
    }

    pub fn aspect(&self) -> f32 {
        self.width as f32 / self.height as f32
    }

    /// The frame rates on offer, as (label, numerator, denominator).
    pub const RATES: [(&'static str, u32, u32); 8] = [
        ("23.976", 24000, 1001),
        ("24", 24, 1),
        ("25", 25, 1),
        ("29.97", 30000, 1001),
        ("30", 30, 1),
        ("50", 50, 1),
        ("59.94", 60000, 1001),
        ("60", 60, 1),
    ];

    /// The standard rate closest to a file's frame rate.
    pub fn nearest_rate(fps: f64) -> (&'static str, u32, u32) {
        let off = |r: &(&str, u32, u32)| (r.1 as f64 / r.2 as f64 - fps).abs();
        *Self::RATES.iter().min_by(|a, b| off(a).total_cmp(&off(b))).unwrap()
    }

    pub fn rate_label(&self) -> String {
        match Self::RATES.iter().find(|r| r.1 * self.fps_den == r.2 * self.fps_num) {
            Some(r) => r.0.to_string(),
            None => format!("{:.2}", self.fps_num as f64 / self.fps_den.max(1) as f64),
        }
    }

    pub fn presets() -> Vec<Format> {
        vec![
            Format::new("YouTube 16:9", 1920, 1080),
            Format::new("Shorts 9:16", 1080, 1920),
            Format::new("Reels 9:16", 1080, 1920),
            Format::new("IG Post 4:5", 1080, 1350),
            Format::new("Square 1:1", 1080, 1080),
            Format::new("TikTok 9:16", 1080, 1920),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footage_rates_snap_to_standard_ones() {
        assert_eq!(Format::nearest_rate(59.9401).0, "59.94");
        assert_eq!(Format::nearest_rate(60.0).0, "60");
        assert_eq!(Format::nearest_rate(29.8).0, "29.97"); // a variable-rate recording
        assert_eq!(Format::nearest_rate(23.976).0, "23.976");
        let mut f = Format::new("x", 1920, 1080);
        assert_eq!(f.rate_label(), "60");
        (f.fps_num, f.fps_den) = (30000, 1001);
        assert_eq!(f.rate_label(), "29.97");
    }
}
