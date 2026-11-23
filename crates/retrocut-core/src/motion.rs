//! Motion (the Motion page): where a clip's picture sits in the frame, how
//! big, turned how far, how see-through and how cropped, and keyframes that
//! animate it with eased (Bézier) curves.
//!
//! Like the grade, motion turns into ffmpeg filter expressions that the
//! viewer and the export both run, so the preview matches the file.

use crate::time::Time;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Transform {
    /// Centre of the picture, from the middle of the frame, as a share of
    /// the frame (-0.5 is the left edge, 0.5 the right).
    pub pos: [f32; 2],
    /// 1 = fit the frame.
    pub scale: f32,
    /// Degrees, clockwise.
    pub rotation: f32,
    /// 0 (invisible) to 1.
    pub opacity: f32,
    /// Cut off the left, top, right and bottom, as a share of the picture.
    pub crop: [f32; 4],
    /// Height scale ÷ width scale (1 = even). Resolve's unlinked zoom
    /// (zoom X ≠ zoom Y) comes in as `scale` = X and this = Y / X.
    pub stretch: f32,
    /// Mirror left-right and upside-down.
    pub flip: [bool; 2],
}

impl Default for Transform {
    fn default() -> Transform {
        Transform { pos: [0.0, 0.0], scale: 1.0, rotation: 0.0, opacity: 1.0, crop: [0.0; 4], stretch: 1.0, flip: [false; 2] }
    }
}

impl Transform {
    pub fn is_identity(&self) -> bool {
        *self == Transform::default()
    }

    /// True if a picture fitted to `(fw, fh)` and transformed by `self`
    /// completely covers the `(w, h)` frame with full opacity.
    pub fn covers_frame(&self, (fw, fh): (u32, u32), (w, h): (u32, u32)) -> bool {
        if self.opacity < 0.999 || self.rotation.abs() > 1e-3 {
            return false;
        }
        let [cl, ct, cr, cb] = self.crop.map(|c| c.clamp(0.0, 0.98));
        if cl + cr >= 0.98 || ct + cb >= 0.98 {
            return false;
        }
        let (sx, sy) = (self.scale.max(0.01), self.scale.max(0.01) * self.stretch.max(0.01));
        let cw = fw as f32 * (1.0 - cl - cr) * sx;
        let ch = fh as f32 * (1.0 - ct - cb) * sy;
        let (wf, hf) = (w as f32, h as f32);
        let cx = wf * (0.5 + self.pos[0]);
        let cy = hf * (0.5 + self.pos[1]);
        cx - cw * 0.5 <= 0.5 && cx + cw * 0.5 >= wf - 0.5 && cy - ch * 0.5 <= 0.5 && cy + ch * 0.5 >= hf - 0.5
    }

    fn lerp(a: &Transform, b: &Transform, k: f32) -> Transform {
        let l = |x: f32, y: f32| x + (y - x) * k;
        Transform {
            pos: [l(a.pos[0], b.pos[0]), l(a.pos[1], b.pos[1])],
            scale: l(a.scale, b.scale),
            rotation: l(a.rotation, b.rotation),
            opacity: l(a.opacity, b.opacity),
            crop: [l(a.crop[0], b.crop[0]), l(a.crop[1], b.crop[1]), l(a.crop[2], b.crop[2]), l(a.crop[3], b.crop[3])],
            stretch: l(a.stretch, b.stretch),
            // A flip can't be half done: it holds until the next keyframe.
            flip: a.flip,
        }
    }
}

/// How a keyframe moves towards the next one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Ease {
    Linear,
    EaseIn,
    EaseOut,
    #[default]
    EaseInOut,
    /// Stay put, then jump at the next keyframe.
    Hold,
    /// A cubic Bézier curve like CSS: control points (x1, y1) and (x2, y2).
    Bezier([f32; 4]),
}

impl Ease {
    /// The "nice" ease the Ease button gives: a soft start and a soft
    /// landing, stronger than plain ease in & out (an S curve like
    /// easeInOutCubic), so a move reads as one smooth motion.
    pub const SMOOTH: Ease = Ease::Bezier([0.65, 0.0, 0.35, 1.0]);

    pub const PRESETS: [(Ease, &'static str); 6] = [
        (Ease::SMOOTH, "Smooth"),
        (Ease::Linear, "Linear"),
        (Ease::EaseIn, "Ease in"),
        (Ease::EaseOut, "Ease out"),
        (Ease::EaseInOut, "Ease in & out"),
        (Ease::Hold, "Hold"),
    ];

    pub fn name(self) -> &'static str {
        match Ease::PRESETS.iter().find(|(p, _)| *p == self) {
            Some((_, n)) => n,
            None => "Custom curve",
        }
    }

    /// The Bézier control points this ease uses.
    pub fn points(self) -> [f32; 4] {
        match self {
            Ease::Linear | Ease::Hold => [0.0, 0.0, 1.0, 1.0],
            Ease::EaseIn => [0.42, 0.0, 1.0, 1.0],
            Ease::EaseOut => [0.0, 0.0, 0.58, 1.0],
            Ease::EaseInOut => [0.42, 0.0, 0.58, 1.0],
            Ease::Bezier(p) => p,
        }
    }

    /// Progress (0..1) at time share `x` (0..1).
    pub fn at(self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        if x <= 0.0 || x >= 1.0 {
            return x;
        }
        if self == Ease::Hold {
            return if x >= 1.0 { 1.0 } else { 0.0 };
        }
        let [x1, y1, x2, y2] = self.points();
        let x1 = x1.clamp(0.0, 1.0);
        let x2 = x2.clamp(0.0, 1.0);
        let bez = |a: f32, b: f32, s: f32| 3.0 * a * s * (1.0 - s) * (1.0 - s) + 3.0 * b * s * s * (1.0 - s) + s * s * s;
        // Find s with bez_x(s) = x by halving (always converges, x is monotone).
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        for _ in 0..30 {
            let mid = (lo + hi) / 2.0;
            if bez(x1, x2, mid) < x { lo = mid } else { hi = mid }
        }
        bez(y1, y2, (lo + hi) / 2.0)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    /// Time from the clip's start.
    pub at: Time,
    pub value: Transform,
    /// How it moves on to the next keyframe.
    #[serde(default)]
    pub ease: Ease,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Motion {
    /// The transform when there are no keyframes.
    pub base: Transform,
    /// Sorted by time.
    pub keys: Vec<Keyframe>,
}

/// Time samples per keyframe gap in the ffmpeg expressions. The ease curve
/// is followed through this many straight pieces.
const PIECES: usize = 12;

fn n(x: f32) -> String {
    let s = format!("{x:.5}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() { "0".into() } else { s.into() }
}

impl Motion {
    pub fn is_identity(&self) -> bool {
        self.keys.is_empty() && self.base.is_identity()
    }

    /// True if this motion completely and opaquely covers the `(w, h)` frame
    /// throughout the whole picture when the fitted picture size is `(fw, fh)`.
    pub fn covers_frame(&self, fitted: (u32, u32), frame: (u32, u32)) -> bool {
        if self.keys.is_empty() {
            self.base.covers_frame(fitted, frame)
        } else {
            self.keys.iter().all(|k| k.value.covers_frame(fitted, frame))
        }
    }

    pub fn is_animated(&self) -> bool {
        self.keys.len() > 1 && self.keys.windows(2).any(|w| w[0].value != w[1].value)
    }

    /// The transform at `local` seconds from the clip's start.
    pub fn at(&self, local: f64) -> Transform {
        let Some(first) = self.keys.first() else { return self.base };
        if local <= first.at.secs() {
            return first.value;
        }
        for w in self.keys.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            if local < b.at.secs() {
                let len = (b.at - a.at).secs().max(1e-6);
                let k = a.ease.at(((local - a.at.secs()) / len) as f32);
                return Transform::lerp(&a.value, &b.value, k);
            }
        }
        self.keys.last().unwrap().value
    }

    /// Set the transform at `local` time: changes the keyframe there, adds
    /// one when the clip is already animated, otherwise changes the base.
    pub fn set_at(&mut self, local: Time, value: Transform) {
        if self.keys.is_empty() {
            self.base = value;
            return;
        }
        match self.keys.iter_mut().find(|k| (k.at - local).secs().abs() < 1e-3) {
            Some(k) => k.value = value,
            None => self.add_key(local, value),
        }
    }

    /// Add (or replace) a keyframe.
    pub fn add_key(&mut self, local: Time, value: Transform) {
        self.keys.retain(|k| (k.at - local).secs().abs() >= 1e-3);
        let ease = self.keys.iter().rev().find(|k| k.at < local).map_or(Ease::EaseInOut, |k| k.ease);
        self.keys.push(Keyframe { at: local, value, ease });
        self.keys.sort_by_key(|k| k.at);
    }

    pub fn remove_key(&mut self, local: Time) {
        let before = self.at(local.secs());
        self.keys.retain(|k| (k.at - local).secs().abs() >= 1e-3);
        if self.keys.is_empty() {
            self.base = before;
        }
    }

    /// The largest scale it ever reaches (for sizing a rotation canvas).
    pub fn max_scale(&self) -> f32 {
        self.keys.iter().map(|k| &k.value).chain([&self.base]).map(|t| t.scale * t.stretch.max(1.0)).fold(0.0, f32::max)
    }

    /// An ffmpeg expression of `var` (the filter's time variable, in
    /// seconds from the segment's start) for one property, `offset` seconds
    /// into the clip at the segment's start.
    pub fn expr(&self, offset: f64, var: &str, get: impl Fn(&Transform) -> f32) -> String {
        if !self.is_animated() {
            return n(get(&self.at(0.0)));
        }
        // (time from segment start, value) points along the eased curves.
        let mut pts: Vec<(f64, f32)> = Vec::new();
        for w in self.keys.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            let (ta, tb) = (a.at.secs() - offset, b.at.secs() - offset);
            if a.ease == Ease::Hold {
                pts.push((ta, get(&a.value)));
                pts.push((tb - 1e-4, get(&a.value)));
                continue;
            }
            if a.ease == Ease::Linear {
                pts.push((ta, get(&a.value)));
                continue;
            }
            for i in 0..PIECES {
                let x = i as f32 / PIECES as f32;
                pts.push((ta + (tb - ta) * x as f64, get(&Transform::lerp(&a.value, &b.value, a.ease.at(x)))));
            }
        }
        let last = self.keys.last().unwrap();
        pts.push((last.at.secs() - offset, get(&last.value)));
        pts.dedup_by(|b, a| (b.0 - a.0).abs() < 1e-6);
        // Nested ifs from the end backwards: before the first point it holds
        // the first value, after the last the last.
        let mut e = n(pts.last().unwrap().1);
        for w in pts.windows(2).rev() {
            let ((t0, v0), (t1, v1)) = (w[0], w[1]);
            let piece = if (v1 - v0).abs() < 1e-6 {
                n(v0)
            } else {
                format!("{}+({var}-{})*{}", n(v0), n(t0 as f32), n(((v1 - v0) as f64 / (t1 - t0).max(1e-6)) as f32))
            };
            e = format!("if(lt({var},{}),{piece},{e})", n(t1 as f32));
        }
        format!("if(lt({var},{}),{},{e})", n(pts[0].0 as f32), n(pts[0].1))
    }

    /// Ready-made moves. `length` is the clip's length.
    pub fn presets() -> Vec<&'static str> {
        vec![
            "Top left", "Top right", "Bottom left", "Bottom right", "Ken Burns zoom", "Slide in from left", "Pop in", "Fade in", "Spin in", "Bounce in", "Whip in", "Glitch in",
            "Zoom punch", "Punch in", "Reset",
        ]
    }

    pub fn preset(name: &str, length: Time) -> Option<Motion> {
        let corner = |x: f32, y: f32| Motion { base: Transform { pos: [x, y], scale: 0.35, ..Transform::default() }, keys: Vec::new() };
        let t = Time::from_secs;
        let key = |at: Time, value: Transform, ease: Ease| Keyframe { at, value, ease };
        let id = Transform::default();
        let quick = t(0.5).min(length);
        Some(match name {
            "Top left" => corner(-0.3, -0.28),
            "Top right" => corner(0.3, -0.28),
            "Bottom left" => corner(-0.3, 0.28),
            "Bottom right" => corner(0.3, 0.28),
            "Ken Burns zoom" => Motion { base: id, keys: vec![key(Time::ZERO, id, Ease::Linear), key(length, Transform { scale: 1.2, pos: [0.04, -0.03], ..id }, Ease::Linear)] },
            "Slide in from left" => Motion { base: id, keys: vec![key(Time::ZERO, Transform { pos: [-1.0, 0.0], ..id }, Ease::EaseOut), key(quick, id, Ease::EaseOut)] },
            "Pop in" => Motion { base: id, keys: vec![key(Time::ZERO, Transform { scale: 0.05, ..id }, Ease::Bezier([0.34, 1.56, 0.64, 1.0])), key(quick, id, Ease::EaseOut)] },
            "Fade in" => Motion { base: id, keys: vec![key(Time::ZERO, Transform { opacity: 0.0, ..id }, Ease::Linear), key(quick, id, Ease::Linear)] },
            "Spin in" => Motion { base: id, keys: vec![key(Time::ZERO, Transform { scale: 0.05, rotation: -360.0, ..id }, Ease::EaseOut), key(t(0.8).min(length), id, Ease::EaseOut)] },
            // Drops in from above and settles with two small bounces.
            "Bounce in" => Motion {
                base: id,
                keys: vec![
                    key(Time::ZERO, Transform { pos: [0.0, -1.1], ..id }, Ease::EaseIn),
                    key(t(0.35).min(length), id, Ease::EaseOut),
                    key(t(0.47).min(length), Transform { pos: [0.0, -0.06], ..id }, Ease::EaseIn),
                    key(t(0.58).min(length), id, Ease::EaseOut),
                    key(t(0.65).min(length), Transform { pos: [0.0, -0.015], ..id }, Ease::EaseIn),
                    key(t(0.72).min(length), id, Ease::Linear),
                ],
            },
            // A fast slide in from the right that overshoots a touch.
            "Whip in" => Motion {
                base: id,
                keys: vec![key(Time::ZERO, Transform { pos: [1.2, 0.0], rotation: 6.0, ..id }, Ease::Bezier([0.2, 1.25, 0.35, 1.0])), key(t(0.28).min(length), id, Ease::Linear)],
            },
            // Jumps about for a moment, like a bad signal, then settles.
            "Glitch in" => Motion {
                base: id,
                keys: vec![
                    key(Time::ZERO, Transform { pos: [0.05, 0.0], scale: 1.06, opacity: 0.3, ..id }, Ease::Hold),
                    key(t(0.05).min(length), Transform { pos: [-0.06, 0.02], scale: 0.97, opacity: 0.8, ..id }, Ease::Hold),
                    key(t(0.1).min(length), Transform { pos: [0.03, -0.02], scale: 1.04, opacity: 0.5, ..id }, Ease::Hold),
                    key(t(0.15).min(length), Transform { pos: [-0.02, 0.0], scale: 1.0, opacity: 1.0, ..id }, Ease::Hold),
                    key(t(0.2).min(length), id, Ease::Linear),
                ],
            },
            // A quick punch of zoom at the start that eases back.
            "Zoom punch" => Motion {
                base: id,
                keys: vec![key(Time::ZERO, Transform { scale: 1.25, ..id }, Ease::EaseOut), key(t(0.3).min(length), id, Ease::Linear)],
            },
            // Zooms in fast and stays in, like a YouTube punch-in.
            "Punch in" => Motion {
                base: id,
                keys: vec![key(Time::ZERO, id, Ease::EaseOut), key(t(0.15).min(length), Transform { scale: 1.3, ..id }, Ease::Linear)],
            },
            "Reset" => Motion::default(),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(x: f64) -> Time {
        Time::from_secs(x)
    }

    #[test]
    fn eases_start_at_zero_end_at_one_and_bend_the_right_way() {
        for (e, _) in Ease::PRESETS {
            assert_eq!(e.at(0.0), 0.0);
            assert_eq!(e.at(1.0), 1.0);
        }
        assert!((Ease::Linear.at(0.3) - 0.3).abs() < 1e-3);
        assert!(Ease::EaseIn.at(0.3) < 0.3);
        assert!(Ease::EaseOut.at(0.3) > 0.3);
        assert_eq!(Ease::Hold.at(0.99), 0.0);
        // An overshooting curve goes past 1 on the way.
        assert!(Ease::Bezier([0.34, 1.56, 0.64, 1.0]).at(0.6) > 1.0);
    }

    #[test]
    fn keyframes_interpolate_and_hold_at_the_ends() {
        let mut m = Motion::default();
        m.add_key(s(1.0), Transform { scale: 0.5, ..Transform::default() });
        m.add_key(s(3.0), Transform { scale: 1.5, ..Transform::default() });
        m.keys[0].ease = Ease::Linear;
        assert_eq!(m.at(0.0).scale, 0.5);
        assert!((m.at(2.0).scale - 1.0).abs() < 1e-4);
        assert_eq!(m.at(9.0).scale, 1.5);
        assert!(m.is_animated());
        // Changing the picture at a time with no keyframe adds one.
        m.set_at(s(2.0), Transform { scale: 2.0, ..Transform::default() });
        assert_eq!(m.keys.len(), 3);
        m.remove_key(s(2.0));
        assert_eq!(m.keys.len(), 2);
    }

    #[test]
    fn the_ffmpeg_expression_follows_the_curve() {
        let mut m = Motion::default();
        m.add_key(s(1.0), Transform { pos: [-0.5, 0.0], ..Transform::default() });
        m.add_key(s(2.0), Transform { pos: [0.5, 0.0], ..Transform::default() });
        // Evaluate the expression by hand for a few times and compare.
        let e = m.expr(0.5, "t", |t| t.pos[0]);
        assert!(e.starts_with("if(lt(t,0.5),-0.5,"), "{e}");
        let eval = |t: f64| -> f32 {
            // Tiny evaluator for the nested if(lt(t,X),A,B) / a+(t-b)*c form.
            fn go(e: &str, t: f64) -> f32 {
                if let Some(rest) = e.strip_prefix("if(lt(t,") {
                    let close = rest.find("),").unwrap();
                    let x: f64 = rest[..close].parse().unwrap();
                    let body = &rest[close + 2..rest.len() - 1];
                    // Split body at the top-level comma.
                    let mut depth = 0;
                    let mut cut = 0;
                    for (i, ch) in body.char_indices() {
                        match ch {
                            '(' => depth += 1,
                            ')' => depth -= 1,
                            ',' if depth == 0 => {
                                cut = i;
                                break;
                            }
                            _ => {}
                        }
                    }
                    let (a, b) = (&body[..cut], &body[cut + 1..]);
                    return if t < x { go(a, t) } else { go(b, t) };
                }
                if let Some((v0, rest)) = e.split_once("+(t-") {
                    let (t0, k) = rest.split_once(")*").unwrap();
                    return v0.parse::<f32>().unwrap() + ((t - t0.parse::<f64>().unwrap()) * k.parse::<f64>().unwrap()) as f32;
                }
                e.parse().unwrap()
            }
            go(&e, t)
        };
        for local in [0.2, 1.0, 1.3, 1.5, 1.8, 2.0, 2.6] {
            let want = m.at(local).pos[0];
            let got = eval(local - 0.5);
            assert!((want - got).abs() < 0.02, "at {local}: {want} vs {got}");
        }
        // Not animated: just the number.
        assert_eq!(Motion::default().expr(0.0, "t", |t| t.scale), "1");
    }

    #[test]
    fn presets_exist_and_reset_is_identity() {
        for p in Motion::presets() {
            assert!(Motion::preset(p, s(4.0)).is_some(), "{p}");
        }
        assert!(Motion::preset("Reset", s(4.0)).unwrap().is_identity());
        assert!(Motion::preset("Ken Burns zoom", s(4.0)).unwrap().is_animated());
    }
}
