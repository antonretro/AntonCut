//! Transitions between storyline clips.
//!
//! A transition sits centred on a cut: it starts half its length before the
//! cut and ends half after, so the timeline keeps its length and everything
//! stays in sync. During it the outgoing clip keeps playing past its end and
//! the incoming clip starts a little early, using footage the cut had hidden
//! ("handles"). Where a clip has no footage to spare, its edge frame is held.
//!
//! The looks are ffmpeg's `xfade` transitions, so the preview and the export
//! draw exactly the same thing.

use crate::time::Time;
use crate::timeline::{ClipId, Timeline};
use serde::{Deserialize, Serialize};

pub type TransitionId = u64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub id: TransitionId,
    /// The storyline clip whose end the transition sits on.
    pub after: ClipId,
    /// One of [`KINDS`]' ids.
    pub kind: String,
    pub duration: Time,
    /// Crossfade the clips' sound too.
    #[serde(default = "yes")]
    pub audio: bool,
}

fn yes() -> bool {
    true
}

/// (id, name shown, group). The id is ffmpeg's name for the look.
pub const KINDS: &[(&str, &str, &str)] = &[
    ("fade", "Cross Dissolve", "Dissolve"),
    ("fadeblack", "Dip to Black", "Dissolve"),
    ("fadewhite", "Dip to White", "Dissolve"),
    ("hblur", "Blur Dissolve", "Dissolve"),
    ("fadegrays", "Dissolve Through Grey", "Dissolve"),
    ("fadefast", "Fast Dissolve", "Dissolve"),
    ("fadeslow", "Slow Dissolve", "Dissolve"),
    ("dissolve", "Noise Dissolve", "Dissolve"),
    ("pixelize", "Pixelate", "Dissolve"),
    ("distance", "Smooth Cut", "Dissolve"),
    ("slideleft", "Push Left", "Push & Slide"),
    ("slideright", "Push Right", "Push & Slide"),
    ("slideup", "Push Up", "Push & Slide"),
    ("slidedown", "Push Down", "Push & Slide"),
    ("coverleft", "Slide In Left", "Push & Slide"),
    ("coverright", "Slide In Right", "Push & Slide"),
    ("coverup", "Slide In Up", "Push & Slide"),
    ("coverdown", "Slide In Down", "Push & Slide"),
    ("revealleft", "Slide Out Left", "Push & Slide"),
    ("revealright", "Slide Out Right", "Push & Slide"),
    ("revealup", "Slide Out Up", "Push & Slide"),
    ("revealdown", "Slide Out Down", "Push & Slide"),
    ("wipeleft", "Wipe Left", "Wipe"),
    ("wiperight", "Wipe Right", "Wipe"),
    ("wipeup", "Wipe Up", "Wipe"),
    ("wipedown", "Wipe Down", "Wipe"),
    ("smoothleft", "Soft Wipe Left", "Wipe"),
    ("smoothright", "Soft Wipe Right", "Wipe"),
    ("smoothup", "Soft Wipe Up", "Wipe"),
    ("smoothdown", "Soft Wipe Down", "Wipe"),
    ("wipetl", "Corner Wipe Top Left", "Wipe"),
    ("wipetr", "Corner Wipe Top Right", "Wipe"),
    ("wipebl", "Corner Wipe Bottom Left", "Wipe"),
    ("wipebr", "Corner Wipe Bottom Right", "Wipe"),
    ("diagtl", "Diagonal Top Left", "Wipe"),
    ("diagtr", "Diagonal Top Right", "Wipe"),
    ("diagbl", "Diagonal Bottom Left", "Wipe"),
    ("diagbr", "Diagonal Bottom Right", "Wipe"),
    ("radial", "Clock Wipe", "Wipe"),
    ("circleopen", "Iris Open", "Shape"),
    ("circleclose", "Iris Close", "Shape"),
    ("circlecrop", "Circle Crop", "Shape"),
    ("rectcrop", "Box Crop", "Shape"),
    ("horzopen", "Barn Door Open", "Shape"),
    ("horzclose", "Barn Door Close", "Shape"),
    ("vertopen", "Split Open", "Shape"),
    ("vertclose", "Split Close", "Shape"),
    ("hlslice", "Blinds Left", "Blinds"),
    ("hrslice", "Blinds Right", "Blinds"),
    ("vuslice", "Blinds Up", "Blinds"),
    ("vdslice", "Blinds Down", "Blinds"),
    ("hlwind", "Wind Left", "Blinds"),
    ("hrwind", "Wind Right", "Blinds"),
    ("vuwind", "Wind Up", "Blinds"),
    ("vdwind", "Wind Down", "Blinds"),
    ("zoomin", "Zoom In", "Zoom"),
    ("squeezeh", "Squeeze Sideways", "Zoom"),
    ("squeezev", "Squeeze Up", "Zoom"),
    // Rebuilt from Resolve's Fusion transition templates. `fusion_fx::xfade_arg`
    // turns these ids into expressions.
    ("fu-slide-left", "Slide Left", "Resolve"),
    ("fu-slide-right", "Slide Right", "Resolve"),
    ("fu-slide-up", "Slide Up", "Resolve"),
    ("fu-slide-down", "Slide Down", "Resolve"),
    ("fu-whip-left", "Whip Pan Left", "Whip & Flash"),
    ("fu-whip-right", "Whip Pan Right", "Whip & Flash"),
    ("fu-whip-up", "Whip Pan Up", "Whip & Flash"),
    ("fu-whip-down", "Whip Pan Down", "Whip & Flash"),
    ("fu-elastic-left", "Elastic Slide Left", "Whip & Flash"),
    ("fu-elastic-right", "Elastic Slide Right", "Whip & Flash"),
    ("fu-bounce-slide-down", "Bounce Slide Down", "Whip & Flash"),
    ("fu-hold-up", "Slide and Hold", "Resolve"),
    ("fu-hold-down", "Slide and Hold (Down)", "Resolve"),
    ("fu-hold-left", "Slide and Hold (Left)", "Resolve"),
    ("fu-hold-right", "Slide and Hold (Right)", "Resolve"),
    ("fu-zoom-in", "Zoom In", "Resolve"),
    ("fu-zoom-in-out", "Zoom In and Out", "Resolve"),
    ("fu-pop-wobble", "Pop Wobble", "Resolve"),
    ("fu-fall-bounce", "Fall and Bounce", "Resolve"),
    ("fu-brightness-flash", "Brightness Flash", "Resolve"),
    ("fu-camera-flash", "Camera Flash", "Whip & Flash"),
    ("fu-rotate", "Rotate", "Resolve"),
    ("fu-spin-360", "Spin 360°", "Whip & Flash"),
    ("fu-spin-ccw", "Spin Counter-Clockwise", "Whip & Flash"),
    ("fu-inverse-flash", "Inverse Flash", "Resolve"),
    ("fu-glitch-flash", "Glitch Cut", "Whip & Flash"),
    ("fu-wobble-wipe", "Wobble Wipe", "Whip & Flash"),
];

/// The transitions shown first, from what Anthony used most in Resolve.
pub const FAVOURITES: &[&str] = &["fade", "slideleft", "coverright", "fadeblack", "hblur", "zoomin", "wipeleft", "circleopen"];

pub const DEFAULT_KIND: &str = "fade";
/// One second, Resolve's standard length.
pub const DEFAULT_SECS: f64 = 1.0;

pub fn name_of(kind: &str) -> &str {
    KINDS.iter().find(|k| k.0 == kind).map_or(kind, |k| k.1)
}

pub fn is_kind(kind: &str) -> bool {
    KINDS.iter().any(|k| k.0 == kind)
}

/// A transition's window on the timeline, worked out from the clips.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub id: TransitionId,
    /// Storyline indexes of the outgoing and incoming clips.
    pub from: usize,
    pub to: usize,
    pub cut: Time,
    pub start: Time,
    pub end: Time,
}

impl Timeline {
    /// Where every transition sits now. A transition on the last clip, or
    /// on a cut too close to another transition, is skipped. It can never
    /// take more than half of either clip, so neighbours never overlap.
    pub fn transition_windows(&self) -> Vec<Window> {
        let spans = self.spans();
        let mut out = Vec::new();
        for t in &self.transitions {
            let Some(a) = spans.iter().position(|s| s.id == t.after) else { continue };
            let Some(b) = spans.get(a + 1) else { continue };
            let a_len = spans[a].end - spans[a].start;
            let b_len = b.end - b.start;
            let half = Time((t.duration.0 / 2).min(a_len.0 / 2).min(b_len.0 / 2));
            if half <= Time::ZERO {
                continue;
            }
            let cut = spans[a].end;
            out.push(Window { id: t.id, from: a, to: a + 1, cut, start: cut - half, end: cut + half });
        }
        out.sort_by_key(|w| w.start);
        out
    }

    pub fn transition(&self, id: TransitionId) -> Option<&Transition> {
        self.transitions.iter().find(|t| t.id == id)
    }

    /// The transition on the cut after `clip`.
    pub fn transition_after(&self, clip: ClipId) -> Option<&Transition> {
        self.transitions.iter().find(|t| t.after == clip)
    }

    /// Put a transition on the cut after `clip`, or change the one there.
    pub fn set_transition(&mut self, clip: ClipId, kind: &str, duration: Time) -> Result<TransitionId, crate::EditError> {
        let i = self.index_of(clip)?;
        if i + 1 >= self.clips.len() {
            return Err(crate::EditError::NothingThere);
        }
        if duration <= Time::ZERO {
            return Err(crate::EditError::ZeroLength);
        }
        if let Some(t) = self.transitions.iter_mut().find(|t| t.after == clip) {
            t.kind = kind.into();
            t.duration = duration;
            return Ok(t.id);
        }
        let id = self.fresh_id();
        self.transitions.push(Transition { id, after: clip, kind: kind.into(), duration, audio: true });
        Ok(id)
    }

    pub fn remove_transition(&mut self, id: TransitionId) -> Result<Transition, crate::EditError> {
        let i = self.transitions.iter().position(|t| t.id == id).ok_or(crate::EditError::NoSuchClip(id))?;
        Ok(self.transitions.remove(i))
    }

    /// The cut nearest to `t`, as the clip before it. `None` when there is
    /// no cut (fewer than two clips).
    pub fn cut_near(&self, t: Time) -> Option<(ClipId, Time)> {
        let spans = self.spans();
        spans.iter().take(spans.len().saturating_sub(1)).map(|s| (s.id, s.end)).min_by_key(|(_, end)| (end.0 - t.0).abs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(x: f64) -> Time {
        Time::from_secs(x)
    }

    fn three() -> (Timeline, ClipId, ClipId, ClipId) {
        let mut t = Timeline::default();
        let a = t.append(1, "a", s(0.0), s(4.0), s(10.0)).unwrap();
        let b = t.append(2, "b", s(1.0), s(2.0), s(10.0)).unwrap();
        let c = t.append(3, "c", s(0.0), s(6.0), s(10.0)).unwrap();
        (t, a, b, c)
    }

    #[test]
    fn every_kind_has_a_unique_id_and_the_favourites_exist() {
        let mut ids: Vec<_> = KINDS.iter().map(|k| k.0).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), KINDS.len());
        assert!(FAVOURITES.iter().all(|f| is_kind(f)));
        assert!(is_kind(DEFAULT_KIND));
    }

    #[test]
    fn a_transition_is_centred_on_its_cut_and_never_takes_over_half_a_clip() {
        let (mut t, a, b, c) = three();
        t.set_transition(a, "fade", s(1.0)).unwrap();
        // b is only 2 s long, so a 3 s transition after it is cut down to 2 s.
        t.set_transition(b, "wipeleft", s(3.0)).unwrap();
        let w = t.transition_windows();
        assert_eq!((w[0].start, w[0].cut, w[0].end), (s(3.5), s(4.0), s(4.5)));
        assert_eq!((w[1].start, w[1].end), (s(5.0), s(7.0)));
        assert!(w[0].end <= w[1].start, "neighbours never overlap");
        // None after the last clip.
        assert!(t.set_transition(c, "fade", s(1.0)).is_err());
        // Setting it again changes it instead of adding a second one.
        t.set_transition(a, "zoomin", s(0.5)).unwrap();
        assert_eq!(t.transitions.len(), 2);
        assert_eq!(t.transition_after(a).unwrap().kind, "zoomin");
        assert_eq!(t.duration(), s(12.0), "the timeline keeps its length");
    }

    #[test]
    fn transitions_follow_their_cut_through_edits() {
        let (mut t, a, b, c) = three();
        let id = t.set_transition(a, "fade", s(1.0)).unwrap();
        // Splitting the clip moves the transition to the new end.
        let (_l, r) = t.split_at(s(2.0)).unwrap();
        assert_eq!(t.transition(id).unwrap().after, r);
        // Deleting the clip deletes its transition.
        t.set_transition(b, "fade", s(1.0)).unwrap();
        t.remove(b).unwrap();
        assert_eq!(t.transitions.len(), 1);
        // Moving the clip to the end leaves its transition with no cut: it is kept but not shown.
        t.move_clip(r, usize::MAX).unwrap();
        assert!(t.transition_windows().is_empty());
        t.move_clip(r, 0).unwrap();
        assert_eq!(t.transition_windows().len(), 1);
        assert_eq!(t.cut_near(s(100.0)).map(|c| c.0), t.clips.iter().rev().nth(1).map(|x| x.id));
        let _ = c;
        t.check().unwrap();
    }
}
