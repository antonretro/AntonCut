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
