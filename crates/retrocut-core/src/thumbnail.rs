//! The YouTube thumbnail: a frame of the video, one to three big outlined
//! words and an optional second picture, as a 1280×720 PNG. This is what is
//! kept in the project; the app does the drawing.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 720;

/// Text colours offered: (name, RGB). The outline is always black.
pub const COLOURS: [(&str, [u8; 3]); 4] = [("White", [255, 255, 255]), ("Yellow", [255, 214, 10]), ("Red", [255, 59, 48]), ("Green", [52, 199, 89])];

/// Fonts offered, heaviest first. The first one on the PC is the default.
pub const FONTS: [&str; 3] = ["Gilroy Black", "Arial Black", "Impact"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    #[default]
    Left,
    Centre,
    Right,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Thumbnail {
    pub text: String,
    /// The frame, in seconds on the timeline. None: wherever the playhead is.
    pub at: Option<f64>,
    /// A second picture (a character, a console, a game box), on the other side.
    pub image: Option<PathBuf>,
    pub side: Side,
    /// Index into `COLOURS`.
    pub colour: u8,
    pub font: String,
    /// Write the words in capitals.
    pub caps: bool,
    /// Keep the video's own titles and captions in the frame.
    pub titles: bool,
}

impl Default for Thumbnail {
    fn default() -> Self {
        Thumbnail { text: String::new(), at: None, image: None, side: Side::Left, colour: 0, font: FONTS[0].into(), caps: true, titles: false }
    }
}

impl Thumbnail {
    pub fn is_default(&self) -> bool {
        *self == Thumbnail::default()
    }

    pub fn rgb(&self) -> [u8; 3] {
        COLOURS[(self.colour as usize).min(COLOURS.len() - 1)].1
    }

    /// The text in lines: as typed when it has line breaks, otherwise one
    /// line when short, else a word a line (little words like "of" pair up
    /// with the next word).
    pub fn lines(&self) -> Vec<String> {
        let text = if self.caps { self.text.to_uppercase() } else { self.text.clone() };
        let typed: Vec<String> = text.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).collect();
        if typed.len() > 1 {
            return typed;
        }
        let words: Vec<&str> = text.split_whitespace().collect();
        if words.len() <= 1 || text.trim().chars().count() <= 10 {
            return typed;
        }
        let mut out: Vec<String> = Vec::new();
        let mut carry = String::new();
        for w in words {
            if !carry.is_empty() {
                carry.push(' ');
            }
            carry.push_str(w);
            if w.chars().count() > 3 || carry.contains(' ') {
                out.push(std::mem::take(&mut carry));
            }
        }
        if !carry.is_empty() {
            match out.last_mut() {
                Some(last) => {
                    last.push(' ');
                    last.push_str(&carry);
                }
                None => out.push(carry),
            }
        }
        out
    }
}

/// Where things go on the 1280×720 picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// Font size in pixels.
    pub size: f32,
    /// Each line's left edge and baseline.
    pub lines: Vec<(f32, f32)>,
    /// The second picture's box: x, y, width, height (it is fitted inside, centred).
    pub image: Option<(f32, f32, f32, f32)>,
}

const MARGIN: f32 = 56.0;

/// Lay the lines out. `width_at(line, size)` is how wide a line is at a font
/// size; `ascent` and `descent` are the font's, per pixel of size.
pub fn layout(t: &Thumbnail, lines: &[String], width_at: &dyn Fn(&str, f32) -> f32, ascent: f32, descent: f32) -> Layout {
    let (w, h) = (WIDTH as f32, HEIGHT as f32);
    let has_image = t.image.is_some();
    // With a second picture the text keeps to its side, the picture takes the other.
    let side = if has_image && t.side == Side::Centre { Side::Left } else { t.side };
    let text_w = if has_image { w * 0.56 - MARGIN } else { w - 2.0 * MARGIN };
    let (box_left, box_right) = match side {
        Side::Left => (MARGIN, MARGIN + text_w),
        Side::Right => (w - MARGIN - text_w, w - MARGIN),
        Side::Centre => (MARGIN, w - MARGIN),
    };
    let image = has_image.then(|| {
        let iw = w - text_w - 2.0 * MARGIN - 16.0;
        let x = if side == Side::Right { MARGIN * 0.5 } else { w - MARGIN * 0.5 - iw };
        (x, h * 0.06, iw, h * 0.88)
    });
    if lines.is_empty() {
        return Layout { size: 0.0, lines: Vec::new(), image };
    }
    let gap = 0.02;
    let line_h = ascent + descent + gap;
    let n = lines.len() as f32;
    // As big as fits the width and 80% of the height, never huge.
    let widest = lines.iter().map(|l| width_at(l, 100.0)).fold(0.0f32, f32::max).max(1.0);
    let size = (100.0 * text_w / widest).min(h * 0.8 / (n * line_h)).min(220.0);
    let block_h = n * line_h * size - gap * size;
    let top = (h - block_h) / 2.0;
    let placed = lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let lw = width_at(l, size);
            let x = match side {
                Side::Left => box_left,
                Side::Right => box_right - lw,
                Side::Centre => (w - lw) / 2.0,
            };
            (x, top + i as f32 * line_h * size + ascent * size)
        })
        .collect();
    Layout { size, lines: placed, image }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(text: &str) -> Thumbnail {
        Thumbnail { text: text.into(), ..Default::default() }
    }

    #[test]
    fn lines_split_long_text_by_word() {
        assert_eq!(t("Best 3DS?").lines(), ["BEST 3DS?"]);
        assert_eq!(t("best switch games").lines(), ["BEST", "SWITCH", "GAMES"]);
        assert_eq!(t("top 10 of all time").lines(), ["TOP 10", "OF ALL", "TIME"]);
        assert_eq!(t("Which\n3DS?").lines(), ["WHICH", "3DS?"]);
    }

    #[test]
    fn layout_fits_and_keeps_to_its_side() {
        let width = |l: &str, size: f32| l.chars().count() as f32 * size * 0.6;
        let mut th = t("best switch games");
        let lines = th.lines();
        let l = layout(&th, &lines, &width, 0.8, 0.2);
        assert!(l.size > 50.0 && l.size <= 220.0);
        let widest = lines.iter().map(|x| width(x, l.size)).fold(0.0, f32::max);
        assert!(l.lines[0].0 + widest <= WIDTH as f32 - MARGIN + 0.5);
        assert!(l.lines[2].1 + 0.2 * l.size <= HEIGHT as f32);
        th.image = Some("mario.png".into());
        th.side = Side::Right;
        let l = layout(&th, &lines, &width, 0.8, 0.2);
        let (ix, _, iw, _) = l.image.unwrap();
        assert!(ix + iw < l.lines[0].0, "picture left of the text");
    }
}
