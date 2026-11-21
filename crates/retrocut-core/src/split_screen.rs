//! Split screen: two, three or four pieces of gameplay on screen at once,
//! each filling its own part of the frame.
//!
//! The pieces are clips stacked at the same time: the main track clip and
//! clips on the overlay rows above it. Each gets a motion (size, place and
//! crop) so that its picture covers its cell: sized up until it fills the
//! cell both ways, the spare cut off evenly, centred in the cell. A thin
//! gap between cells is optional. Missing pieces can be copies of one clip
//! from later in its footage, so one long recording fills every cell.

use crate::{ClipId, EditError, MediaId, Time, Timeline, Transform};

/// The layouts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// Two side by side.
    Two,
    /// Two, one above the other.
    TwoStacked,
    /// Three columns.
    Three,
    /// One big on the left, two stacked on the right.
    OneTwo,
    /// Two by two.
    Four,
}

impl Layout {
    pub const ALL: [(Layout, &'static str, &'static str); 5] = [
        (Layout::Two, "2 side by side", "2"),
        (Layout::TwoStacked, "2 stacked", "2v"),
        (Layout::Three, "3 columns", "3"),
        (Layout::OneTwo, "1 big + 2", "1+2"),
        (Layout::Four, "4 (2×2)", "4"),
    ];

    pub fn from_name(name: &str) -> Option<Layout> {
        Layout::ALL.iter().find(|(_, long, short)| name.eq_ignore_ascii_case(short) || name.eq_ignore_ascii_case(long)).map(|(l, ..)| *l)
    }

    /// How many pieces it shows.
    pub fn count(self) -> usize {
        self.cells().len()
    }

    /// The cells as (left, top, width, height), shares of the frame, in the
    /// order the pieces fill them (the first is the main track clip).
    pub fn cells(self) -> Vec<[f32; 4]> {
        let third = 1.0 / 3.0;
        match self {
            Layout::Two => vec![[0.0, 0.0, 0.5, 1.0], [0.5, 0.0, 0.5, 1.0]],
            Layout::TwoStacked => vec![[0.0, 0.0, 1.0, 0.5], [0.0, 0.5, 1.0, 0.5]],
            Layout::Three => vec![[0.0, 0.0, third, 1.0], [third, 0.0, third, 1.0], [2.0 * third, 0.0, third, 1.0]],
            Layout::OneTwo => vec![[0.0, 0.0, 0.5, 1.0], [0.5, 0.0, 0.5, 0.5], [0.5, 0.5, 0.5, 0.5]],
            Layout::Four => vec![[0.0, 0.0, 0.5, 0.5], [0.5, 0.0, 0.5, 0.5], [0.0, 0.5, 0.5, 0.5], [0.5, 0.5, 0.5, 0.5]],
        }
    }
}

/// The transform that makes a `pic`-sized picture (fitted to the `frame`
/// first, as every clip is) cover `cell` (shares of the frame), less `gap`
/// (a share of the frame's height) on every side that meets another cell.
pub fn cover(cell: [f32; 4], pic: (u32, u32), frame: (u32, u32), gap: f32) -> Transform {
    let (w, h) = (frame.0.max(1) as f32, frame.1.max(1) as f32);
    let (pw, ph) = (pic.0.max(1) as f32, pic.1.max(1) as f32);
    let fit = (w / pw).min(h / ph);
    let (fw, fh) = (pw * fit, ph * fit);
    // The cell in pixels, shrunk by half the gap where it meets another.
    let g = gap * h / 2.0;
    let [l, t, cw, ch] = cell;
    let inner = |a: f32, size: f32| (if a > 0.001 { g } else { 0.0 }, if a + size < 0.999 { g } else { 0.0 });
    let (gl, gr) = inner(l, cw);
    let (gt, gb) = inner(t, ch);
    let (x0, x1) = (l * w + gl, (l + cw) * w - gr);
    let (y0, y1) = (t * h + gt, (t + ch) * h - gb);
    let (cw, ch) = ((x1 - x0).max(2.0), (y1 - y0).max(2.0));
    let scale = (cw / fw).max(ch / fh);
    let crop_x = ((1.0 - cw / (fw * scale)) / 2.0).clamp(0.0, 0.49);
    let crop_y = ((1.0 - ch / (fh * scale)) / 2.0).clamp(0.0, 0.49);
    Transform {
        pos: [(x0 + x1) / 2.0 / w - 0.5, (y0 + y1) / 2.0 / h - 0.5],
        scale,
        crop: [crop_x, crop_y, crop_x, crop_y],
        ..Transform::default()
    }
}

/// Where copies of a clip come from in its footage: `n` starts after the
/// clip's own, the next stretches if the footage is long enough, else
/// spread evenly over it.
pub fn copy_starts(source_in: Time, len: Time, media_len: Time, n: usize) -> Vec<Time> {
    let room = media_len - len;
    if room <= Time::ZERO {
        return vec![source_in; n];
    }
    let times = |k: usize| Time::from_secs(len.secs() * k as f64);
    if source_in + times(n + 1) <= media_len {
        return (1..=n).map(|k| source_in + times(k)).collect();
    }
    (1..=n).map(|k| Time::from_secs((source_in.secs() + room.secs() * k as f64 / (n as f64 + 1.0)) % room.secs().max(0.001))).collect()
}

impl Timeline {
    /// The lowest overlay row from 1 up with nothing on it between `a` and `b`.
    pub fn free_picture_lane(&self, a: Time, b: Time, skip: &[i32]) -> i32 {
        (1..64)
            .find(|lane| {
                !skip.contains(lane)
                    && !self.connected.iter().any(|c| c.lane == *lane && self.connected_start(c).is_some_and(|s| s < b && s + c.duration > a))
            })
            .unwrap_or(64)
    }

    /// Put `pieces` (clip, picture size) in `layout`: each gets the motion
    /// that fills its cell (keyframes replaced). Returns how many were placed.
    pub fn split_screen(&mut self, pieces: &[(ClipId, (u32, u32))], layout: Layout, frame: (u32, u32), gap: f32) -> Result<usize, EditError> {
        let cells = layout.cells();
        if pieces.len() < cells.len() {
            return Err(EditError::NothingThere);
        }
        for ((id, pic), cell) in pieces.iter().zip(cells) {
            let m = self.motion_mut(*id).ok_or(EditError::NoSuchClip(*id))?;
            m.keys.clear();
            m.base = cover(cell, *pic, frame, gap);
        }
        Ok(layout.count())
    }

    /// Copies of the storyline clip `id` on free overlay rows, `n` of them,
    /// from later moments of its footage (sound muted). Returns their ids.
    pub fn copies_for_split(&mut self, id: ClipId, media: MediaId, n: usize, media_len: Time) -> Result<Vec<ClipId>, EditError> {
        let span = self.span_of(id)?;
        let c = self.clip(id).ok_or(EditError::NoSuchClip(id))?.clone();
        let len = span.end - span.start;
        let mut made = Vec::new();
        let mut used = Vec::new();
        for start in copy_starts(c.source_in, len, media_len, n) {
            let lane = self.free_picture_lane(span.start, span.end, &used);
            used.push(lane);
            let copy = self.connect(id, Time::ZERO, media, &c.name, start, len, lane)?;
            if let Some(s) = self.sound_mut(copy) {
                s.mute = true;
            }
            made.push(copy);
        }
        Ok(made)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_16_9_picture_fills_a_quarter_without_cropping() {
        let t = cover(Layout::Four.cells()[3], (1920, 1080), (1920, 1080), 0.0);
        assert!((t.scale - 0.5).abs() < 1e-5);
        assert_eq!(t.pos, [0.25, 0.25]);
        assert!(t.crop.iter().all(|c| c.abs() < 1e-5));
    }

    #[test]
    fn a_column_is_filled_and_the_sides_cut_off_evenly() {
        // A third of a 16:9 frame: the picture keeps full height, so its sides go.
        let t = cover(Layout::Three.cells()[0], (1920, 1080), (1920, 1080), 0.0);
        assert!((t.scale - 1.0).abs() < 1e-5);
        assert!((t.crop[0] - 1.0 / 3.0).abs() < 1e-4 && t.crop[0] == t.crop[2] && t.crop[1] == 0.0);
        assert!((t.pos[0] + 1.0 / 3.0).abs() < 1e-5);
        // Shown width = what's left after cropping, at that scale = the cell.
        let shown = 1920.0 * t.scale * (1.0 - t.crop[0] - t.crop[2]);
        assert!((shown - 640.0).abs() < 0.5);
    }

    #[test]
    fn a_4_3_game_fills_its_half_too() {
        let t = cover(Layout::Two.cells()[1], (640, 480), (1920, 1080), 0.0);
        let fit = (1920.0f32 / 640.0).min(1080.0 / 480.0);
        let (w, h) = (640.0 * fit * t.scale * (1.0 - 2.0 * t.crop[0]), 480.0 * fit * t.scale * (1.0 - 2.0 * t.crop[1]));
        assert!((w - 960.0).abs() < 0.5 && (h - 1080.0).abs() < 0.5, "{w} x {h}");
    }

    #[test]
    fn a_gap_only_goes_between_cells() {
        let t = cover(Layout::Two.cells()[0], (1920, 1080), (1920, 1080), 0.01);
        let shown_w = 1920.0 * t.scale * (1.0 - 2.0 * t.crop[0]);
        // Half the gap (5.4 px) off its right side only; full height kept.
        assert!((shown_w - (960.0 - 5.4)).abs() < 0.5, "{shown_w}");
        assert!((1080.0 * t.scale * (1.0 - 2.0 * t.crop[1]) - 1080.0).abs() < 0.5);
    }

    #[test]
    fn copies_come_from_later_in_the_footage() {
        let s = Time::from_secs;
        assert_eq!(copy_starts(s(10.0), s(20.0), s(600.0), 3), vec![s(30.0), s(50.0), s(70.0)]);
        // Too short for that: spread over it.
        let spread = copy_starts(s(0.0), s(20.0), s(50.0), 3);
        assert!(spread.iter().all(|t| *t >= Time::ZERO && *t + s(20.0) <= s(50.0)), "{spread:?}");
    }

    #[test]
    fn one_clip_becomes_four_on_its_own_rows() {
        let s = Time::from_secs;
        let mut tl = Timeline::default();
        let main = tl.append(1, "game", Time::ZERO, s(10.0), s(300.0)).unwrap();
        let copies = tl.copies_for_split(main, 1, 3, s(300.0)).unwrap();
        let lanes: Vec<i32> = copies.iter().map(|id| tl.connected.iter().find(|c| c.id == *id).unwrap().lane).collect();
        assert_eq!(lanes, vec![1, 2, 3]);
        assert!(copies.iter().all(|id| tl.sound(*id).unwrap().mute));
        let pieces: Vec<(ClipId, (u32, u32))> = [main].iter().chain(&copies).map(|id| (*id, (1920, 1080))).collect();
        assert_eq!(tl.split_screen(&pieces, Layout::Four, (1920, 1080), 0.0).unwrap(), 4);
        assert_eq!(tl.motion(copies[2]).unwrap().base.pos, [0.25, 0.25]);
    }
}
