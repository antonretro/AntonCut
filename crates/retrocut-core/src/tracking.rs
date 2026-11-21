//! Motion tracking: follow one point of a video from frame to frame, so a
//! title or an overlay can move with it.
//!
//! The tracker is plain pattern matching. A small square around the point
//! (the "patch") is looked for in each next frame, near where it was, and
//! the best match (normalised cross-correlation, so a brighter or darker
//! frame still matches) is the point's new place, to a fraction of a pixel.
//! The patch slowly takes on the new look as the thing turns or changes, but
//! only from good matches, so it doesn't drift onto the background. When no
//! match is good enough (covered, out of frame) the point holds still and
//! is marked lost, and the search widens until it is found again.
//!
//! What is followed becomes keyframes (see [`follow_shift`]): editable like
//! any others, and drawn by the same viewer and export code.

use crate::Time;

/// A grey picture, one byte per pixel, rows top to bottom.
#[derive(Clone, Debug)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Gray {
    fn at(&self, x: usize, y: usize) -> f32 {
        self.px[y * self.w + x] as f32
    }
}

/// Where the point is in one frame, as shares of the picture (0..1 from the
/// left and from the top), and how sure the tracker is (0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackPoint {
    pub x: f32,
    pub y: f32,
    pub score: f32,
    /// No good match in this frame: the point held its last place.
    pub lost: bool,
}

/// Settings, in pixels of the frames given.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Half the patch side (patch = 2r+1 square).
    pub radius: usize,
    /// How far from the last place to look, each way.
    pub search: usize,
    /// Below this the match counts as lost.
    pub min_score: f32,
    /// How much of a good match's look the patch takes on (0 = never changes).
    pub adapt: f32,
}

impl Default for Options {
    fn default() -> Options {
        Options { radius: 12, search: 24, min_score: 0.55, adapt: 0.12 }
    }
}

/// Follows a point through frames, one frame at a time.
pub struct Tracker {
    o: Options,
    /// The patch as last seen (blended over time), its weights (the middle
    /// counts most, so the edges, often background, matter less), and the
    /// patch ready to match: weighted, its weighted mean taken off.
    raw: Vec<f32>,
    w: Vec<f32>,
    sw: f32,
    pw: Vec<f32>,
    pnorm: f32,
    x: f32,
    y: f32,
    /// Pixels a frame it has been moving: the next search starts ahead.
    vx: f32,
    vy: f32,
    lost_for: usize,
    /// The picked point less the pixel the patch is centred on, so the
    /// reported places keep the exact spot that was picked.
    off: (f32, f32),
}

/// The patch at (cx, cy) as it is, or None near an edge.
fn patch_at(f: &Gray, cx: usize, cy: usize, r: usize) -> Option<Vec<f32>> {
    if cx < r || cy < r || cx + r >= f.w || cy + r >= f.h {
        return None;
    }
    let mut v = Vec::with_capacity((2 * r + 1) * (2 * r + 1));
    for y in cy - r..=cy + r {
        for x in cx - r..=cx + r {
            v.push(f.at(x, y));
        }
    }
    Some(v)
}

/// A soft round weight over the patch: 1 in the middle, about 0.2 at the edges.
fn weights(r: usize) -> Vec<f32> {
    let s = r as f32 * 0.6;
    let mut w = Vec::new();
    for y in 0..=2 * r {
        for x in 0..=2 * r {
            let (dx, dy) = (x as f32 - r as f32, y as f32 - r as f32);
            w.push(0.15 + 0.85 * (-(dx * dx + dy * dy) / (2.0 * s * s)).exp());
        }
    }
    w
}

/// Weighted normalised cross-correlation of the ready patch with the frame
/// at (cx, cy). `pw` has its weighted mean taken off, so the frame's own
/// mean drops out of the cross term.
fn ncc(f: &Gray, pw: &[f32], w: &[f32], sw: f32, pnorm: f32, cx: usize, cy: usize, r: usize) -> f32 {
    let side = 2 * r + 1;
    let (mut swv, mut swv2, mut cross) = (0.0f32, 0.0f32, 0.0f32);
    for dy in 0..side {
        let row = (cy - r + dy) * f.w + cx - r;
        let (prow, wrow) = (&pw[dy * side..dy * side + side], &w[dy * side..dy * side + side]);
        for dx in 0..side {
            let v = f.px[row + dx] as f32;
            let wv = wrow[dx] * v;
            swv += wv;
            swv2 += wv * v;
            cross += v * prow[dx];
        }
    }
    let var = (swv2 - swv * swv / sw).max(0.0);
    if var < 1e-3 || pnorm < 1e-3 {
        return 0.0;
    }
    cross / (var.sqrt() * pnorm)
}

/// Where the peak of three scores next to each other really is (-0.5..0.5).
fn sub_pixel(l: f32, c: f32, r: f32) -> f32 {
    let d = l - 2.0 * c + r;
    if d.abs() < 1e-6 {
        0.0
    } else {
        (0.5 * (l - r) / d).clamp(-0.5, 0.5)
    }
}

impl Tracker {
    /// Start at (x, y), shares of `first`. None if the point is too near the
    /// edge or the patch there is flat (nothing to follow).
    pub fn new(first: &Gray, x: f32, y: f32, o: Options) -> Option<Tracker> {
        let (px, py) = ((x * first.w as f32).round() as usize, (y * first.h as f32).round() as usize);
        let raw = patch_at(first, px, py, o.radius)?;
        let w = weights(o.radius);
        let sw = w.iter().sum();
        let off = (x * first.w as f32 - px as f32, y * first.h as f32 - py as f32);
        let mut t = Tracker { o, raw, w, sw, pw: Vec::new(), pnorm: 0.0, x: px as f32, y: py as f32, vx: 0.0, vy: 0.0, lost_for: 0, off };
        t.ready();
        // Too plain: its weighted spread is under 2 grey levels.
        if t.pnorm / t.sw.sqrt() < 2.0 {
            return None;
        }
        Some(t)
    }

    /// Make the patch ready to match after it changed.
    fn ready(&mut self) {
        let mean = self.raw.iter().zip(&self.w).map(|(v, w)| v * w).sum::<f32>() / self.sw;
        self.pw = self.raw.iter().zip(&self.w).map(|(v, w)| (v - mean) * w).collect();
        self.pnorm = self.raw.iter().zip(&self.w).map(|(v, w)| w * (v - mean) * (v - mean)).sum::<f32>().sqrt();
    }

    fn score(&self, f: &Gray, x: i64, y: i64) -> f32 {
        let r = self.o.radius as i64;
        if x < r || y < r || x > f.w as i64 - r - 1 || y > f.h as i64 - r - 1 {
            return f32::MIN;
        }
        ncc(f, &self.pw, &self.w, self.sw, self.pnorm, x as usize, y as usize, self.o.radius)
    }

    /// Find the point in the next frame.
    pub fn step(&mut self, f: &Gray) -> TrackPoint {
        let r = self.o.radius as i64;
        // Look where it is heading, and further while lost (up to 4 times).
        let search = (self.o.search * (1 + self.lost_for.min(3))) as i64;
        let (px, py) = (self.x + self.vx, self.y + self.vy);
        let (cx, cy) = (px.round() as i64, py.round() as i64);
        let (lo_x, hi_x) = ((cx - search).max(r), (cx + search).min(f.w as i64 - r - 1));
        let (lo_y, hi_y) = ((cy - search).max(r), (cy + search).min(f.h as i64 - r - 1));
        let mut best = (f32::MIN, cx, cy);
        if lo_x <= hi_x && lo_y <= hi_y {
            // Every other place first, then every place round the best.
            for y in (lo_y..=hi_y).step_by(2) {
                for x in (lo_x..=hi_x).step_by(2) {
                    let s = self.score(f, x, y);
                    if s > best.0 {
                        best = (s, x, y);
                    }
                }
            }
            let (_, bx, by) = best;
            for y in (by - 1).max(lo_y)..=(by + 1).min(hi_y) {
                for x in (bx - 1).max(lo_x)..=(bx + 1).min(hi_x) {
                    let s = self.score(f, x, y);
                    if s > best.0 {
                        best = (s, x, y);
                    }
                }
            }
        }
        let (score, bx, by) = best;
        // Found again far from where it should be: only if it is a sure match.
        let far = ((bx as f32 - px).powi(2) + (by as f32 - py).powi(2)).sqrt() > self.o.search as f32;
        let need = if self.lost_for > 0 && far { self.o.min_score + 0.2 } else { self.o.min_score };
        if score < need {
            self.lost_for += 1;
            // Carry on along the way it was going, slowing down.
            (self.x, self.y) = (px, py);
            (self.vx, self.vy) = (self.vx * 0.8, self.vy * 0.8);
            return TrackPoint { x: (self.x + self.off.0) / f.w as f32, y: (self.y + self.off.1) / f.h as f32, score: score.max(0.0), lost: true };
        }
        let fx = bx as f32 + sub_pixel(self.score(f, bx - 1, by).max(0.0), score, self.score(f, bx + 1, by).max(0.0));
        let fy = by as f32 + sub_pixel(self.score(f, bx, by - 1).max(0.0), score, self.score(f, bx, by + 1).max(0.0));
        if self.lost_for == 0 {
            (self.vx, self.vy) = (0.5 * self.vx + 0.5 * (fx - self.x), 0.5 * self.vy + 0.5 * (fy - self.y));
        } else {
            (self.vx, self.vy) = (0.0, 0.0);
        }
        self.lost_for = 0;
        (self.x, self.y) = (fx, fy);
        if score > 0.8 && self.o.adapt > 0.0 {
            if let Some(now) = patch_at(f, bx as usize, by as usize, self.o.radius) {
                let a = self.o.adapt;
                self.raw.iter_mut().zip(now).for_each(|(p, n)| *p = *p * (1.0 - a) + n * a);
                self.ready();
            }
        }
        TrackPoint { x: (fx + self.off.0) / f.w as f32, y: (fy + self.off.1) / f.h as f32, score, lost: false }
    }
}

/// Follow a point through `frames` (the first is where it was picked).
/// One point per frame, the first being the start.
pub fn track(frames: impl IntoIterator<Item = Gray>, x: f32, y: f32, o: Options) -> Option<Vec<TrackPoint>> {
    let mut it = frames.into_iter();
    let first = it.next()?;
    let mut t = Tracker::new(&first, x, y, o)?;
    let mut out = vec![TrackPoint { x, y, score: 1.0, lost: false }];
    out.extend(it.map(|f| t.step(&f)));
    Some(out)
}

/// The path as moves from where it started, one every `every` seconds of
/// track (the frames are `fps` apart), smoothed over `smooth` frames each
/// way so the follower doesn't shake with every pixel. Lost frames are left
/// out (the follower glides across them). Returns (seconds, [dx, dy]).
pub fn follow_shift(points: &[TrackPoint], fps: f64, every: f64, smooth: usize) -> Vec<(f64, [f32; 2])> {
    let Some(first) = points.first() else { return Vec::new() };
    let good: Vec<(usize, &TrackPoint)> = points.iter().enumerate().filter(|(_, p)| !p.lost).collect();
    let smoothed = |i: usize| -> [f32; 2] {
        let near: Vec<&TrackPoint> = good.iter().filter(|(j, _)| j.abs_diff(i) <= smooth).map(|(_, p)| *p).collect();
        let n = near.len().max(1) as f32;
        [near.iter().map(|p| p.x).sum::<f32>() / n - first.x, near.iter().map(|p| p.y).sum::<f32>() / n - first.y]
    };
    let step = ((every * fps).round() as usize).max(1);
    let mut out = Vec::new();
    let mut last = usize::MAX;
    for (i, _) in &good {
        if last == usize::MAX || i - last >= step || *i == good.last().map_or(0, |g| g.0) {
            out.push((*i as f64 / fps, if *i == 0 { [0.0, 0.0] } else { smoothed(*i) }));
            last = *i;
        }
    }
    out
}

/// A tracked point (shares of the clip's own picture) to shares of the
/// output frame, for a clip `pic` big placed by `t` in a `frame` big
/// video (fitted, then sized and moved; turn and crop are left out).
pub fn to_frame(x: f32, y: f32, pic: (u32, u32), frame: (u32, u32), t: &crate::Transform) -> [f32; 2] {
    let (fw, fh) = (pic.0.max(1) as f32, pic.1.max(1) as f32);
    let (w, h) = (frame.0.max(1) as f32, frame.1.max(1) as f32);
    let fit = (w / fw).min(h / fh);
    let (sx, sy) = (t.scale * fit, t.scale * t.stretch * fit);
    let (u, v) = (if t.flip[0] { 1.0 - x } else { x }, if t.flip[1] { 1.0 - y } else { y });
    [(w * (0.5 + t.pos[0]) + (u - 0.5) * fw * sx) / w, (h * (0.5 + t.pos[1]) + (v - 0.5) * fh * sy) / h]
}

/// Seconds of track time to time from the clip's start, for a clip played
/// at `speed` (track time is source time).
pub fn clip_time(secs: f64, speed: f64) -> Time {
    Time::from_secs(secs / speed.abs().max(0.01))
}

/// Make a title follow: `moves` are (seconds from the title's start, how
/// far the point has moved, shares of the frame). Inside that stretch the
/// title gets a key at every move with its shift added to what it already
/// had there (its zoom and fade stay as they were); keys outside are kept.
pub fn follow_title(look: &mut crate::TitleLook, moves: &[(f64, [f32; 2])]) {
    let (Some(first), Some(last)) = (moves.first(), moves.last()) else { return };
    let before = look.clone();
    let (a, b) = (first.0 as f32, last.0 as f32);
    let mut keys: Vec<crate::titles::TitleKey> = before.keys.iter().filter(|k| k.at < a - 1e-4 || k.at > b + 1e-4).copied().collect();
    for (t, d) in moves {
        let mut k = crate::titles::key_state(&before, *t);
        k.at = *t as f32;
        k.shift = [k.shift[0] + d[0], k.shift[1] + d[1]];
        keys.push(k);
    }
    keys.sort_by(|x, y| x.at.total_cmp(&y.at));
    look.keys = keys;
}

/// Make a clip's picture follow: like [`follow_title`] for its motion
/// keyframes (times from the clip's start); the moves are added to where it
/// already was, and the new keys go straight from one to the next.
pub fn follow_motion(m: &mut crate::Motion, moves: &[(Time, [f32; 2])]) {
    let (Some(first), Some(last)) = (moves.first(), moves.last()) else { return };
    let before = m.clone();
    let mut keys: Vec<crate::Keyframe> = before.keys.iter().filter(|k| k.at < first.0 || k.at > last.0).cloned().collect();
    for (t, d) in moves {
        let mut value = before.at(t.secs());
        value.pos = [value.pos[0] + d[0], value.pos[1] + d[1]];
        keys.push(crate::Keyframe { at: *t, value, ease: crate::Ease::Linear });
    }
    keys.sort_by_key(|k| k.at);
    keys.dedup_by(|x, y| x.at == y.at);
    m.keys = keys;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame with a soft bright blob at (bx, by) on a textured background.
    fn frame(w: usize, h: usize, bx: f32, by: f32, light: f32) -> Gray {
        let mut px = vec![0u8; w * h];
        for y in 0..h {
            for x in 0..w {
                let bg = ((x * 7 + y * 13) % 23) as f32 * 2.0 + 40.0;
                // The thing itself: a disc with its own pattern, which moves with it.
                let (dx, dy) = (x as f32 - bx, y as f32 - by);
                let inside = ((dx * dx + dy * dy).sqrt() - 11.0).clamp(0.0, 1.0);
                let look = 120.0 + 60.0 * (dx * 0.7).sin() * (dy * 0.5).cos() + 40.0 * (-(dx * dx + dy * dy) / 20.0).exp();
                px[y * w + x] = ((look * (1.0 - inside) + bg * inside) * light).clamp(0.0, 255.0) as u8;
            }
        }
        Gray { w, h, px }
    }

    #[test]
    fn follows_a_moving_point_to_a_fraction_of_a_pixel() {
        let (w, h) = (200, 120);
        let path: Vec<(f32, f32)> = (0..40).map(|i| (60.0 + i as f32 * 1.7, 50.0 + (i as f32 * 0.3).sin() * 12.0)).collect();
        let frames: Vec<Gray> = path.iter().enumerate().map(|(i, (x, y))| frame(w, h, *x, *y, 1.0 - i as f32 * 0.005)).collect();
        let pts = track(frames, path[0].0 / w as f32, path[0].1 / h as f32, Options::default()).unwrap();
        assert_eq!(pts.len(), path.len());
        for (p, (x, y)) in pts.iter().zip(&path) {
            assert!(!p.lost);
            assert!((p.x * w as f32 - x).abs() < 0.8 && (p.y * h as f32 - y).abs() < 0.8, "{p:?} vs {x},{y}");
        }
    }

    #[test]
    fn a_covered_point_is_lost_then_found_again() {
        let (w, h) = (200, 120);
        let mut frames: Vec<Gray> = (0..10).map(|i| frame(w, h, 80.0 + i as f32, 60.0, 1.0)).collect();
        // Covered for three frames.
        for i in 4..7 {
            let f = &mut frames[i];
            for y in 40..80 {
                for x in 70..110 {
                    f.px[y * w + x] = 128;
                }
            }
        }
        let pts = track(frames, 80.0 / w as f32, 60.0 / h as f32, Options::default()).unwrap();
        assert!(pts[5].lost);
        assert!(!pts[9].lost && (pts[9].x * w as f32 - 89.0).abs() < 1.0);
    }

    #[test]
    fn a_flat_spot_cant_be_followed() {
        let f = Gray { w: 100, h: 100, px: vec![90; 10_000] };
        assert!(Tracker::new(&f, 0.5, 0.5, Options::default()).is_none());
    }

    #[test]
    fn the_path_becomes_smooth_moves_from_the_start() {
        let pts: Vec<TrackPoint> = (0..31).map(|i| TrackPoint { x: 0.5 + i as f32 * 0.01, y: 0.5, score: 1.0, lost: i == 10 }).collect();
        let keys = follow_shift(&pts, 30.0, 0.2, 2);
        assert_eq!(keys[0], (0.0, [0.0, 0.0]));
        assert!((keys.last().unwrap().0 - 1.0).abs() < 1e-9);
        // Smoothing pulls the very end in a little, never past the path.
        let end = keys.last().unwrap().1[0];
        assert!(end > 0.28 && end <= 0.3 + 1e-6, "{end}");
        assert!(keys.iter().all(|(t, _)| (*t * 30.0).round() as usize != 10), "lost frames are left out");
    }

    #[test]
    fn a_title_follows_and_keeps_its_fade() {
        let mut look = crate::TitleLook::default();
        look.keys = vec![
            crate::titles::TitleKey { at: 0.0, opacity: 0.0, ..Default::default() },
            crate::titles::TitleKey { at: 0.5, ..Default::default() },
            crate::titles::TitleKey { at: 5.0, zoom: 2.0, ..Default::default() },
        ];
        follow_title(&mut look, &[(1.0, [0.0, 0.0]), (2.0, [0.1, -0.05]), (3.0, [0.2, 0.0])]);
        let at = |t: f32| look.keys.iter().find(|k| (k.at - t).abs() < 1e-4).copied().unwrap();
        assert_eq!(at(0.0).opacity, 0.0, "the fade in is kept");
        assert_eq!(at(2.0).shift, [0.1, -0.05]);
        assert!((at(2.0).zoom - (1.0 + 1.5 / 4.5)).abs() < 1e-4, "the zoom it had there is kept");
        assert_eq!(at(5.0).zoom, 2.0);
        assert!(look.keys.windows(2).all(|w| w[0].at < w[1].at));
    }

    #[test]
    fn a_clip_follows_from_where_it_was() {
        let mut m = crate::Motion::default();
        m.base.pos = [0.3, 0.2];
        m.base.scale = 0.4;
        let s = Time::from_secs;
        follow_motion(&mut m, &[(s(0.0), [0.0, 0.0]), (s(1.0), [0.05, 0.01])]);
        assert_eq!(m.keys.len(), 2);
        let p = m.keys[1].value.pos;
        assert!((p[0] - 0.35).abs() < 1e-5 && (p[1] - 0.21).abs() < 1e-5, "{p:?}");
        assert_eq!(m.keys[1].value.scale, 0.4);
        assert_eq!(m.keys[0].ease, crate::Ease::Linear);
    }

    #[test]
    fn a_point_on_a_fitted_4_3_picture_maps_into_the_16_9_frame() {
        let t = crate::Transform::default();
        // The left edge of a 4:3 picture fitted in 16:9 sits 1/8 in.
        let [x, y] = to_frame(0.0, 0.5, (640, 480), (1920, 1080), &t);
        assert!((x - 0.125).abs() < 1e-4 && (y - 0.5).abs() < 1e-4);
        let half = crate::Transform { scale: 0.5, pos: [0.25, 0.0], ..Default::default() };
        let [x, _] = to_frame(1.0, 0.5, (1920, 1080), (1920, 1080), &half);
        assert!((x - 1.0).abs() < 1e-4);
    }
}
