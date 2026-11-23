//! 3DS two-screen layouts. A two-screen 3DS recording has both screens in
//! one picture: the top screen (400×240) over the bottom one (320×240,
//! centred), a 400×480 picture, or the two side by side (720×240), as
//! capture cards and Azahar record them, at any size. Three ways to show it:
//!
//! - Both screens, stacked: top over bottom, as big as fits.
//! - Top screen only, zoomed: the bottom left out, the top as big as fits.
//! - Both screens, side by side: top on the left, bottom on the right, the
//!   same height.
//!
//! When the recording isn't already in the shape asked for, the bottom
//! screen is a copy of the clip (same moment, sound off) on the row above,
//! named "(bottom screen)". Choosing again replaces the last choice.

use crate::{ClipId, EditError, Time, Timeline, Transform};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Stacked,
    TopOnly,
    SideBySide,
}

impl Layout {
    pub const ALL: [(Layout, &'static str, &'static str); 3] = [
        (Layout::Stacked, "Both screens, stacked", "stacked"),
        (Layout::TopOnly, "Top screen only, zoomed", "top"),
        (Layout::SideBySide, "Both screens, side by side", "side"),
    ];

    pub fn from_name(name: &str) -> Option<Layout> {
        Layout::ALL.iter().find(|(_, long, short)| name.eq_ignore_ascii_case(short) || name.eq_ignore_ascii_case(long)).map(|(l, ..)| *l)
    }
}

/// How the two screens sit in a recording.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screens {
    /// Left, top, width, height of each screen in the picture, as shares.
    pub top: [f32; 4],
    pub bottom: [f32; 4],
    /// Top over bottom (else side by side).
    pub stacked: bool,
}

/// The screens in a picture of this size, if it has a two-screen shape.
pub fn screens(pic: (u32, u32)) -> Option<Screens> {
    let r = pic.0 as f32 / pic.1.max(1) as f32;
    if (0.75..=0.92).contains(&r) {
        // 400×480: top over bottom, the bottom 40 px in from each side.
        Some(Screens { top: [0.0, 0.0, 1.0, 0.5], bottom: [0.1, 0.5, 0.8, 0.5], stacked: true })
    } else if (2.8..=3.2).contains(&r) {
        // 720×240: top then bottom.
        let t = 400.0 / 720.0;
        Some(Screens { top: [0.0, 0.0, t, 1.0], bottom: [t, 0.0, 1.0 - t, 1.0], stacked: false })
    } else {
        None
    }
}

/// What the bottom-screen copy is called (after the clip's own name).
pub const BOTTOM_TAG: &str = " (bottom screen)";

/// Margin kept round the screens, as a share of the frame.
const MARGIN: f32 = 0.02;
/// The gap between the two screens, as a share of the frame's height.
const GAP: f32 = 0.015;

/// The transform that shows `region` of the picture at `scale` (of the
/// picture fitted to the frame), its middle at `centre` (pixels).
fn place(region: [f32; 4], scale: f32, centre: (f32, f32), frame: (f32, f32)) -> Transform {
    let [l, t, w, h] = region;
    Transform { pos: [centre.0 / frame.0 - 0.5, centre.1 / frame.1 - 0.5], scale, crop: [l, t, 1.0 - l - w, 1.0 - t - h], ..Transform::default() }
}

/// The picture fitted to the frame, in pixels.
fn fitted(pic: (u32, u32), frame: (f32, f32)) -> (f32, f32) {
    let (pw, ph) = (pic.0.max(1) as f32, pic.1.max(1) as f32);
    let fit = (frame.0 / pw).min(frame.1 / ph);
    (pw * fit, ph * fit)
}

/// The main clip's transform and, when the bottom screen needs a copy, the
/// copy's, for `layout`.
pub fn arrange(s: &Screens, pic: (u32, u32), frame: (u32, u32), layout: Layout) -> (Transform, Option<Transform>) {
    let f = (frame.0.max(1) as f32, frame.1.max(1) as f32);
    let (fw, fh) = fitted(pic, f);
    let size = |r: [f32; 4]| (fw * r[2], fh * r[3]);
    let ((tw, th), (bw, bh)) = (size(s.top), size(s.bottom));
    let gap = GAP * f.1;
    let (room_w, room_h) = (f.0 * (1.0 - 2.0 * MARGIN), f.1 * (1.0 - 2.0 * MARGIN));
    match layout {
        Layout::TopOnly => {
            let k = (f.0 / tw).min(f.1 / th);
            (place(s.top, k, (f.0 / 2.0, f.1 / 2.0), f), None)
        }
        // Already in that shape: the picture as it comes, fitted.
        Layout::Stacked if s.stacked => (Transform::default(), None),
        Layout::SideBySide if !s.stacked => (Transform::default(), None),
        Layout::Stacked => {
            let k = (room_w / tw.max(bw)).min((room_h - gap) / (th + bh));
            let top = (f.1 - (th + bh) * k - gap) / 2.0;
            (place(s.top, k, (f.0 / 2.0, top + th * k / 2.0), f), Some(place(s.bottom, k, (f.0 / 2.0, top + th * k + gap + bh * k / 2.0), f)))
        }
        Layout::SideBySide => {
            let k = ((room_w - gap) / (tw + bw)).min(room_h / th.max(bh));
            let left = (f.0 - (tw + bw) * k - gap) / 2.0;
            (place(s.top, k, (left + tw * k / 2.0, f.1 / 2.0), f), Some(place(s.bottom, k, (left + tw * k + gap + bw * k / 2.0, f.1 / 2.0), f)))
        }
    }
}

impl Timeline {
    /// Show the two-screen 3DS recording `clip` (a `pic`-sized picture) in
    /// `layout` on a `frame`-sized timeline. Returns the bottom-screen copy
    /// when one was needed.
    pub fn three_ds_layout(&mut self, clip: ClipId, pic: (u32, u32), frame: (u32, u32), layout: Layout) -> Result<Option<ClipId>, EditError> {
        let s = screens(pic).ok_or(EditError::NothingThere)?;
        // The storyline clip it hangs off, and where it starts from there.
        let (anchor, offset, media, name, source_in, duration, lane) = match self.clip(clip) {
            Some(c) => (c.id, Time::ZERO, c.media, c.name.clone(), c.source_in, c.duration, 0),
            None => {
                let c = self.connected.iter().find(|c| c.id == clip).ok_or(EditError::NoSuchClip(clip))?;
                (c.anchor, c.offset, c.media, c.name.clone(), c.source_in, c.duration, c.lane)
            }
        };
        // An earlier copy goes: this choice replaces it.
        let copy_name = format!("{name}{BOTTOM_TAG}");
        self.connected.retain(|c| !(c.anchor == anchor && c.offset == offset && c.source_in == source_in && c.name == copy_name));
        let (main, bottom) = arrange(&s, pic, frame, layout);
        let m = self.motion_mut(clip).ok_or(EditError::NoSuchClip(clip))?;
        m.keys.clear();
        m.base = main;
        let Some(b) = bottom else { return Ok(None) };
        let start = self.span_of(anchor)?.start + offset;
        let row = self.free_picture_lane(start, start + duration, &[]).max(lane + 1);
        let copy = self.connect(anchor, offset, media, &copy_name, source_in, duration, row)?;
        if let Some(snd) = self.sound_mut(copy) {
            snd.mute = true;
        }
        if let Some(m) = self.motion_mut(copy) {
            m.base = b;
        }
        Ok(Some(copy))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DS: (u32, u32) = (400, 480);
    const WIDE: (u32, u32) = (1440, 480);
    const HD: (u32, u32) = (1920, 1080);

    /// Where a transform puts what is left after its crop, in pixels: left, top, width, height.
    fn shown(t: &Transform, pic: (u32, u32), frame: (u32, u32)) -> [f32; 4] {
        let f = (frame.0 as f32, frame.1 as f32);
        let (fw, fh) = fitted(pic, f);
        let w = fw * t.scale * (1.0 - t.crop[0] - t.crop[2]);
        let h = fh * t.scale * (1.0 - t.crop[1] - t.crop[3]);
        let (cx, cy) = ((t.pos[0] + 0.5) * f.0, (t.pos[1] + 0.5) * f.1);
        [cx - w / 2.0, cy - h / 2.0, w, h]
    }

    #[test]
    fn shapes_are_known() {
        assert!(screens(DS).unwrap().stacked);
        assert!(!screens(WIDE).unwrap().stacked);
        assert!(screens(HD).is_none(), "a 16:9 recording is the top screen alone");
    }

    #[test]
    fn top_screen_fills_the_height() {
        for pic in [DS, WIDE] {
            let (t, b) = arrange(&screens(pic).unwrap(), pic, HD, Layout::TopOnly);
            assert!(b.is_none());
            let [x, y, w, h] = shown(&t, pic, HD);
            assert!((h - 1080.0).abs() < 0.5 && y.abs() < 0.5, "{pic:?}: {h} {y}");
            assert!((w - 1800.0).abs() < 0.5 && (x - 60.0).abs() < 0.5, "{pic:?}: 5:3 in 16:9: {w} wide at {x}");
        }
    }

    #[test]
    fn side_by_side_same_height_inside_the_frame() {
        let (t, b) = arrange(&screens(DS).unwrap(), DS, HD, Layout::SideBySide);
        let (a, c) = (shown(&t, DS, HD), shown(&b.unwrap(), DS, HD));
        assert!((a[3] - c[3]).abs() < 0.5, "same height");
        assert!((a[2] / a[3] - 5.0 / 3.0).abs() < 0.01 && (c[2] / c[3] - 4.0 / 3.0).abs() < 0.01);
        assert!(a[0] >= 0.0 && c[0] + c[2] <= 1920.0 && a[0] + a[2] < c[0], "{a:?} {c:?}");
        assert!(((a[0] + c[0] + c[2]) / 2.0 - 960.0).abs() < 0.5, "centred");
        // Already side by side: no copy.
        assert!(arrange(&screens(WIDE).unwrap(), WIDE, HD, Layout::SideBySide).1.is_none());
    }

    #[test]
    fn a_wide_recording_can_be_stacked_for_a_short() {
        let tall = (1080, 1920);
        let (t, b) = arrange(&screens(WIDE).unwrap(), WIDE, tall, Layout::Stacked);
        let (a, c) = (shown(&t, WIDE, tall), shown(&b.unwrap(), WIDE, tall));
        assert!(a[1] + a[3] < c[1], "top over bottom");
        assert!((a[0] + a[2] / 2.0 - 540.0).abs() < 0.5 && (c[0] + c[2] / 2.0 - 540.0).abs() < 0.5, "both centred");
        assert!(a[0] >= 0.0 && a[2] <= 1080.0);
    }

    #[test]
    fn choosing_again_replaces_the_copy() {
        let s = Time::from_secs;
        let mut tl = Timeline::default();
        let clip = tl.append(1, "3ds", s(0.0), s(10.0), s(60.0)).unwrap();
        let copy = tl.three_ds_layout(clip, DS, HD, Layout::SideBySide).unwrap().unwrap();
        assert_eq!(tl.connected.len(), 1);
        assert!(tl.sound(copy).unwrap().mute);
        assert_eq!(tl.connected[0].source_in, s(0.0));
        tl.three_ds_layout(clip, DS, HD, Layout::SideBySide).unwrap();
        assert_eq!(tl.connected.len(), 1, "not two copies");
        tl.three_ds_layout(clip, DS, HD, Layout::TopOnly).unwrap();
        assert!(tl.connected.is_empty());
        tl.three_ds_layout(clip, DS, HD, Layout::Stacked).unwrap();
        assert!(tl.motion(clip).unwrap().base.is_identity());
        assert!(tl.three_ds_layout(clip, HD, HD, Layout::Stacked).is_err());
    }
}
