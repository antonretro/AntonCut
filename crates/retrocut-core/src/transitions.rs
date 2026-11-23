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
use crate::timeline::{lane_is_picture, ClipId, Timeline};
use serde::{Deserialize, Serialize};

pub type TransitionId = u64;

/// Which end of a clip a transition sits on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionEdge {
    /// On the cut after `after` (between two clips) or its trailing open edge.
    #[default]
    End,
    /// On the leading open edge (start) of `after`.
    Start,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub id: TransitionId,
    /// The clip this transition is attached to (storyline or connected).
    pub after: ClipId,
    /// Which end of `after` the transition sits on (`End` by default).
    #[serde(default)]
    pub edge: TransitionEdge,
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
    // Stingers: a graphic sweeps over the cut (see `stingers`).
    ("st-wipe", "Stinger Wipe", "Stinger"),
    ("st-band-wipe", "Band Wipe", "Stinger"),
    ("st-generic", "Generic", "Stinger"),
    ("st-generic-simple", "Generic Simple BG", "Stinger"),
    ("st-generic-label", "Generic Label", "Stinger"),
    ("st-generic-label-wipe", "Generic Label Wipe", "Stinger"),
    ("st-broadcast", "Broadcast News", "Stinger"),
    ("st-circles", "Circles", "Stinger"),
    ("st-circles-out", "Circles Scale Out", "Stinger"),
    ("st-round", "Round", "Stinger"),
    ("st-round-lines", "Round Lines", "Stinger"),
    ("st-radial", "Radial Shape", "Stinger"),
    ("st-blobs", "Blobs", "Stinger"),
    ("st-electro-h", "Electro Horizontal", "Stinger"),
    ("st-electro-v", "Electro Vertical", "Stinger"),
    ("st-fold", "Fold Wipe", "Stinger"),
    ("st-triangles", "Triangle Cascade", "Stinger"),
    ("st-bars", "Vertical Bars Wipe", "Stinger"),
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
    /// The clip this transition belongs to (outgoing clip on a two-clip cut).
    pub clip_id: ClipId,
    /// Incoming clip when two clips meet at a cut.
    pub to_clip_id: Option<ClipId>,
    /// Which edge of `clip_id` (or `End` on a two-clip cut).
    pub edge: TransitionEdge,
    /// Track lane (`0` = V1 Main, `> 0` = V2+, `< 0` = BG1+).
    pub lane: i32,
    /// Storyline indexes of the outgoing and incoming clips (when `lane == 0`).
    pub from: Option<usize>,
    pub to: Option<usize>,
    pub cut: Time,
    pub start: Time,
    pub end: Time,
}

impl Timeline {
    fn clip_exists(&self, id: ClipId) -> bool {
        self.clips.iter().any(|c| c.id == id) || self.connected.iter().any(|c| c.id == id)
    }

    fn connected_picture_spans(&self) -> Vec<(ClipId, i32, Time, Time)> {
        let mut out = Vec::new();
        for c in &self.connected {
            if !lane_is_picture(c.lane) || c.duration <= Time::ZERO {
                continue;
            }
            let Some(start) = self.connected_start(c) else { continue };
            out.push((c.id, c.lane, start, start + c.duration));
        }
        out
    }

    /// Where every transition sits now. Works on V1 cuts, V1 open start/end
    /// edges, and connected picture tracks (`V2+`, `BG+`). Never takes more
    /// than half of any clip so neighbours on the same clip never overlap.
    pub fn transition_windows(&self) -> Vec<Window> {
        let spans = self.spans();
        let conn = self.connected_picture_spans();
        let mut out = Vec::new();
        for t in &self.transitions {
            if let Some(a) = spans.iter().position(|s| s.id == t.after) {
                if self.clips[a].name == "Gap" {
                    continue;
                }
                let a_len = spans[a].end - spans[a].start;
                if a_len <= Time::ZERO {
                    continue;
                }
                match t.edge {
                    TransitionEdge::End => {
                        let next_ok = spans.get(a + 1).filter(|_| self.clips[a + 1].name != "Gap");
                        if let Some(b) = next_ok {
                            let b_len = b.end - b.start;
                            let half = Time((t.duration.0 / 2).min(a_len.0 / 2).min(b_len.0 / 2));
                            if half <= Time::ZERO {
                                continue;
                            }
                            let cut = spans[a].end;
                            out.push(Window {
                                id: t.id,
                                clip_id: t.after,
                                to_clip_id: Some(b.id),
                                edge: TransitionEdge::End,
                                lane: 0,
                                from: Some(a),
                                to: Some(a + 1),
                                cut,
                                start: cut - half,
                                end: cut + half,
                            });
                        } else {
                            let len = Time(t.duration.0.min(a_len.0 / 2));
                            if len <= Time::ZERO {
                                continue;
                            }
                            let cut = spans[a].end;
                            out.push(Window {
                                id: t.id,
                                clip_id: t.after,
                                to_clip_id: None,
                                edge: TransitionEdge::End,
                                lane: 0,
                                from: Some(a),
                                to: None,
                                cut,
                                start: cut - len,
                                end: cut,
                            });
                        }
                    }
                    TransitionEdge::Start => {
                        let len = Time(t.duration.0.min(a_len.0 / 2));
                        if len <= Time::ZERO {
                            continue;
                        }
                        let cut = spans[a].start;
                        out.push(Window {
                            id: t.id,
                            clip_id: t.after,
                            to_clip_id: None,
                            edge: TransitionEdge::Start,
                            lane: 0,
                            from: None,
                            to: Some(a),
                            cut,
                            start: cut,
                            end: cut + len,
                        });
                    }
                }
            } else if let Some(&(_, lane, c_start, c_end)) = conn.iter().find(|(id, _, _, _)| *id == t.after) {
                let c_len = c_end - c_start;
                if c_len <= Time::ZERO {
                    continue;
                }
                match t.edge {
                    TransitionEdge::End => {
                        let next = conn.iter().find(|(id, l, ns, _)| *id != t.after && *l == lane && (ns.0 - c_end.0).abs() <= 1_000_000);
                        if let Some(&(b_id, _, b_start, b_end)) = next {
                            let b_len = b_end - b_start;
                            let half = Time((t.duration.0 / 2).min(c_len.0 / 2).min(b_len.0 / 2));
                            if half <= Time::ZERO {
                                continue;
                            }
                            out.push(Window {
                                id: t.id,
                                clip_id: t.after,
                                to_clip_id: Some(b_id),
                                edge: TransitionEdge::End,
                                lane,
                                from: None,
                                to: None,
                                cut: c_end,
                                start: c_end - half,
                                end: c_end + half,
                            });
                        } else {
                            let len = Time(t.duration.0.min(c_len.0 / 2));
                            if len <= Time::ZERO {
                                continue;
                            }
                            out.push(Window {
                                id: t.id,
                                clip_id: t.after,
                                to_clip_id: None,
                                edge: TransitionEdge::End,
                                lane,
                                from: None,
                                to: None,
                                cut: c_end,
                                start: c_end - len,
                                end: c_end,
                            });
                        }
                    }
                    TransitionEdge::Start => {
                        let len = Time(t.duration.0.min(c_len.0 / 2));
                        if len <= Time::ZERO {
                            continue;
                        }
                        out.push(Window {
                            id: t.id,
                            clip_id: t.after,
                            to_clip_id: None,
                            edge: TransitionEdge::Start,
                            lane,
                            from: None,
                            to: None,
                            cut: c_start,
                            start: c_start,
                            end: c_start + len,
                        });
                    }
                }
            }
        }
        out.sort_by_key(|w| (w.lane, w.start, w.id));
        out
    }

    pub fn transition(&self, id: TransitionId) -> Option<&Transition> {
        self.transitions.iter().find(|t| t.id == id)
    }

    /// The transition on the cut/edge after `clip`.
    pub fn transition_after(&self, clip: ClipId) -> Option<&Transition> {
        self.transition_at(clip, TransitionEdge::End)
    }

    /// The transition on a specific edge of `clip`.
    pub fn transition_at(&self, clip: ClipId, edge: TransitionEdge) -> Option<&Transition> {
        self.transitions.iter().find(|t| t.after == clip && t.edge == edge)
    }

    /// Normalize `(clip, edge)` so a cut between two touching clips on the same
    /// track always attaches to the left clip's `End`.
    fn normalize_transition_target(&self, clip: ClipId, edge: TransitionEdge) -> (ClipId, TransitionEdge) {
        if edge != TransitionEdge::Start {
            return (clip, edge);
        }
        if let Ok(i) = self.index_of(clip) {
            if i > 0 && self.clips[i - 1].name != "Gap" {
                return (self.clips[i - 1].id, TransitionEdge::End);
            }
            return (clip, TransitionEdge::Start);
        }
        let conn = self.connected_picture_spans();
        if let Some(&(_, lane, c_start, _)) = conn.iter().find(|(id, _, _, _)| *id == clip) {
            if let Some(&(prev_id, _, _, _)) = conn.iter().find(|(id, l, _, pe)| *id != clip && *l == lane && (pe.0 - c_start.0).abs() <= 1_000_000) {
                return (prev_id, TransitionEdge::End);
            }
        }
        (clip, edge)
    }

    /// Put a transition on the cut or trailing edge after `clip`, or change the one there.
    pub fn set_transition(&mut self, clip: ClipId, kind: &str, duration: Time) -> Result<TransitionId, crate::EditError> {
        self.set_transition_edge(clip, TransitionEdge::End, kind, duration)
    }

    /// Put a transition on `edge` of `clip` (storyline or connected picture clip),
    /// or change the one already there.
    pub fn set_transition_edge(&mut self, clip: ClipId, edge: TransitionEdge, kind: &str, duration: Time) -> Result<TransitionId, crate::EditError> {
        if !self.clip_exists(clip) {
            return Err(crate::EditError::NoSuchClip(clip));
        }
        if duration <= Time::ZERO {
            return Err(crate::EditError::ZeroLength);
        }
        let (clip, edge) = self.normalize_transition_target(clip, edge);
        if let Some(t) = self.transitions.iter_mut().find(|t| t.after == clip && t.edge == edge) {
            t.kind = kind.into();
            t.duration = duration;
            return Ok(t.id);
        }
        let id = self.fresh_id();
        self.transitions.push(Transition { id, after: clip, edge, kind: kind.into(), duration, audio: true });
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

    /// All valid transition targets on the timeline:
    /// `(clip_id, edge, lane, cut_time, is_two_clip_cut)`.
    pub fn transition_targets(&self) -> Vec<(ClipId, TransitionEdge, i32, Time, bool)> {
        let mut out = Vec::new();
        let spans = self.spans();
        for (i, s) in spans.iter().enumerate() {
            if self.clips[i].name == "Gap" {
                continue;
            }
            if i == 0 || self.clips[i - 1].name == "Gap" {
                out.push((s.id, TransitionEdge::Start, 0, s.start, false));
            }
            let two_clip = i + 1 < spans.len() && self.clips[i + 1].name != "Gap";
            out.push((s.id, TransitionEdge::End, 0, s.end, two_clip));
        }
        let conn = self.connected_picture_spans();
        for &(id, lane, start, end) in &conn {
            let has_prev = conn.iter().any(|(pid, l, _, pe)| *pid != id && *l == lane && (pe.0 - start.0).abs() <= 1_000_000);
            if !has_prev {
                out.push((id, TransitionEdge::Start, lane, start, false));
            }
            let has_next = conn.iter().any(|(nid, l, ns, _)| *nid != id && *l == lane && (ns.0 - end.0).abs() <= 1_000_000);
            out.push((id, TransitionEdge::End, lane, end, has_next));
        }
        out
    }

    /// Nearest cut or open clip edge to `t` (optionally preferring `lane`).
    pub fn cut_or_edge_near(&self, t: Time, lane: Option<i32>) -> Option<(ClipId, TransitionEdge, i32, Time, bool)> {
        let targets = self.transition_targets();
        if let Some(l) = lane {
            if let Some(best) = targets.iter().filter(|x| x.2 == l).min_by_key(|x| (x.3 .0 - t.0).abs()) {
                return Some(*best);
            }
        }
        targets.into_iter().min_by_key(|x| (x.3 .0 - t.0).abs())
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
        assert_eq!(w[1].start, s(5.0));
        assert_eq!(w[1].end, s(7.0));
        assert!(w[0].end <= w[1].start, "neighbours never overlap");
        // Trailing open edge on the last clip sits inside its end, up to half its length.
        t.set_transition(c, "fade", s(1.0)).unwrap();
        // Leading open edge on the first clip sits inside its start, up to half its length.
        t.set_transition_edge(a, TransitionEdge::Start, "coverright", s(1.0)).unwrap();
        let w = t.transition_windows();
        assert_eq!(w.len(), 4);
        assert_eq!((w[0].start, w[0].cut, w[0].end, w[0].edge), (s(0.0), s(0.0), s(1.0), TransitionEdge::Start));
        assert_eq!((w[3].start, w[3].cut, w[3].end, w[3].edge), (s(11.0), s(12.0), s(12.0), TransitionEdge::End));
        // Setting it again changes it instead of adding a second one.
        t.set_transition(a, "zoomin", s(0.5)).unwrap();
        assert_eq!(t.transitions.len(), 4);
        assert_eq!(t.transition_after(a).unwrap().kind, "zoomin");
        assert_eq!(t.duration(), s(12.0), "the timeline keeps its length");
    }

    #[test]
    fn transitions_follow_their_cut_through_edits() {
        let (mut t, a, b, c) = three();
        let id = t.set_transition(a, "fade", s(1.0)).unwrap();
        // Splitting the clip moves the End transition to the new end.
        let (_l, r) = t.split_at(s(2.0)).unwrap();
        assert_eq!(t.transition(id).unwrap().after, r);
        // Deleting the clip deletes its transition.
        t.set_transition(b, "fade", s(1.0)).unwrap();
        t.remove(b).unwrap();
        assert_eq!(t.transitions.len(), 1);
        // Moving the clip to the end turns its End transition into a trailing open-edge transition.
        t.move_clip(r, usize::MAX).unwrap();
        assert_eq!(t.transition_windows().len(), 1);
        assert!(t.transition_windows()[0].to_clip_id.is_none());
        t.move_clip(r, 0).unwrap();
        assert_eq!(t.transition_windows().len(), 1);
        assert!(t.transition_windows()[0].to_clip_id.is_some());
        assert_eq!(t.cut_near(s(100.0)).map(|c| c.0), t.clips.iter().rev().nth(1).map(|x| x.id));
        let _ = c;
        t.check().unwrap();
    }

    #[test]
    fn connected_clips_support_edge_and_cut_transitions() {
        let mut t = Timeline::default();
        let main = t.append(1, "main", s(0.0), s(10.0), s(10.0)).unwrap();
        let ov1 = t.connect(main, s(2.0), 2, "logo.png", s(0.0), s(4.0), 1).unwrap();
        let ov2 = t.connect(main, s(6.0), 3, "logo2.png", s(0.0), s(4.0), 1).unwrap();
        // Open Start edge on V2 clip 1, and two-clip cut between V2 clip 1 and V2 clip 2.
        t.set_transition_edge(ov1, TransitionEdge::Start, "coverright", s(1.0)).unwrap();
        t.set_transition_edge(ov1, TransitionEdge::End, "fade", s(1.0)).unwrap();
        // Touching Start on ov2 normalizes onto (ov1, End).
        let norm = t.set_transition_edge(ov2, TransitionEdge::Start, "wipeleft", s(1.0)).unwrap();
        assert_eq!(t.transition(norm).unwrap().after, ov1);
        assert_eq!(t.transition(norm).unwrap().edge, TransitionEdge::End);
        let w = t.transition_windows();
        assert_eq!(w.len(), 2);
        assert_eq!((w[0].lane, w[0].start, w[0].end, w[0].to_clip_id), (1, s(2.0), s(3.0), None));
        assert_eq!((w[1].lane, w[1].start, w[1].end, w[1].to_clip_id), (1, s(5.5), s(6.5), Some(ov2)));
        t.remove_connected(ov1).unwrap();
        assert!(t.transitions.is_empty());
        t.check().unwrap();
    }
}
