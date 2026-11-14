//! Transitions on tracks above the storyline (and on titles), which AntonCut
//! can't hold as transitions, become the same visible movement on the clips
//! themselves: zoom, opacity and shift keyframes over the transition's time.
//!
//! The curves come from Resolve's Fusion templates (`Templates.drfx`, read
//! as text; see `retrocut_core::fusion_fx`):
//!
//! - **Zoom In and Out**: a linear dissolve, then the mix zoomed about the
//!   frame's middle by 1 → 1.938 → 1 (Quad, mirrored).
//! - **Crash Zoom**: the outgoing picture zooms 1 → 1.4 and the incoming
//!   0.6 → 1 (both Quad in and out), mixed on a Cubic curve. Its zoom blur
//!   is not drawn.
//! - **Zoom In**: outgoing 1 → 2, incoming 0.6 → 1, mixed, all Cubic.
//! - **Slide Left / Right / Up / Down** (Fusion): both pictures pan one
//!   frame together while they mix (Expo for Left, Cubic for the rest).
//! - **Slide** (Resolve's own, not Fusion): the incoming picture slides in
//!   from the left over the outgoing one, straight line (direction guessed).
//! - Anything else (Blur Dissolve, Cross Dissolve, Push, wipes): a plain
//!   cross-fade.

use retrocut_core::fusion_fx::{Curve, Ease};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    ZoomInOut,
    CrashZoom,
    ZoomIn,
    /// Fusion slide: direction (x, y) of the move, ease.
    Pan([f32; 2], Ease),
    /// Resolve's built-in Slide: the incoming picture comes in from the left.
    SlideIn,
    Dissolve,
}

/// The movement for a transition name, and whether it is drawn exactly.
pub fn edge_for(name: &str) -> (Edge, bool) {
    let n = name.trim_end_matches(|c: char| !c.is_ascii_graphic()).to_ascii_lowercase();
    match n.as_str() {
        "zoom in and out" => (Edge::ZoomInOut, true),
        "crash zoom" => (Edge::CrashZoom, false),
        "zoom in" => (Edge::ZoomIn, true),
        // Up/Down move 0.562 × 16/9 of the width: one frame height.
        "slide left" => (Edge::Pan([-1.0, 0.0], Ease::Expo), true),
        "slide right" => (Edge::Pan([1.0, 0.0], Ease::Cubic), true),
        "slide up" => (Edge::Pan([0.0, -1.0], Ease::Cubic), true),
        "slide down" => (Edge::Pan([0.0, 1.0], Ease::Cubic), true),
        "slide" => (Edge::SlideIn, false),
        "cross dissolve" | "additive dissolve" | "dissolve" => (Edge::Dissolve, true),
        _ => (Edge::Dissolve, false),
    }
}

/// What one side of a transition looks like at a moment: zoom about the
/// frame's middle, opacity, and shift (shares of the frame).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub zoom: f32,
    pub opacity: f32,
    pub shift: [f32; 2],
}

impl Default for Look {
    fn default() -> Self {
        Look { zoom: 1.0, opacity: 1.0, shift: [0.0, 0.0] }
    }
}

/// The outgoing and incoming pictures at share `p` (0..1) of the transition.
pub fn at(edge: Edge, p: f64) -> (Look, Look) {
    let p = p.clamp(0.0, 1.0);
    let f = |x: f64| x as f32;
    match edge {
        Edge::ZoomInOut => {
            let z = f(Curve::ease(Ease::Quad).mirror().scale(0.938, 1.0).at(p));
            (Look { zoom: z, opacity: f(1.0 - p), ..Look::default() }, Look { zoom: z, opacity: f(p), ..Look::default() })
        }
        Edge::CrashZoom => {
            let c = Curve::ease(Ease::Quad).scale(0.4, 0.6).at(p);
            let m = Curve::ease(Ease::Cubic).at(p);
            (Look { zoom: f(c + 0.4), opacity: f(1.0 - m), ..Look::default() }, Look { zoom: f(c), opacity: f(m), ..Look::default() })
        }
        Edge::ZoomIn => {
            let c = Curve::ease(Ease::Cubic).at(p);
            (Look { zoom: f(1.0 + c), opacity: f(1.0 - c), ..Look::default() }, Look { zoom: f(0.6 + 0.4 * c), opacity: f(c), ..Look::default() })
        }
        Edge::Pan(d, ease) => {
            let c = f(Curve::ease(ease).at(p));
            (
                Look { opacity: 1.0 - c, shift: [d[0] * c, d[1] * c], ..Look::default() },
                Look { opacity: c, shift: [-d[0] * (1.0 - c), -d[1] * (1.0 - c)], ..Look::default() },
            )
        }
        Edge::SlideIn => (Look::default(), Look { shift: [-f(1.0 - p), 0.0], ..Look::default() }),
        Edge::Dissolve => (Look { opacity: f(1.0 - p), ..Look::default() }, Look { opacity: f(p), ..Look::default() }),
    }
}

/// A transition touching one item: which side the item is on, and the
/// transition's span in timeline frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    pub edge: Edge,
    /// The item is the incoming one (the transition is on its start).
    pub incoming: bool,
    pub from: f64,
    pub to: f64,
    /// Another picture is on the other side (a cut between two clips).
    pub paired: bool,
}

impl Touch {
    /// The item's look at timeline frame `t` (identity outside the span).
    pub fn look(&self, t: f64) -> Look {
        if t < self.from - 1e-6 || t > self.to + 1e-6 {
            return Look::default();
        }
        let p = (t - self.from) / (self.to - self.from).max(1e-6);
        let (a, b) = at(self.edge, p);
        if self.incoming { b } else { a }
    }
}

/// Frames to put keys on: every whole frame of each touching transition.
pub fn key_frames(touches: &[Touch]) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    for t in touches {
        let n = (t.to - t.from).round().max(1.0) as usize;
        for k in 0..=n {
            out.push(t.from + (t.to - t.from) * k as f64 / n as f64);
        }
    }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    out
}

/// All touches on an item combined at frame `t`.
pub fn combined(touches: &[Touch], t: f64) -> Look {
    touches.iter().fold(Look::default(), |acc, x| {
        let l = x.look(t);
        Look { zoom: acc.zoom * l.zoom, opacity: acc.opacity * l.opacity, shift: [acc.shift[0] + l.shift[0], acc.shift[1] + l.shift[1]] }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_in_and_out_peaks_in_the_middle() {
        let (a, b) = at(Edge::ZoomInOut, 0.5);
        assert!((a.zoom - 1.938).abs() < 1e-3 && (b.zoom - 1.938).abs() < 1e-3);
        assert!((a.opacity - 0.5).abs() < 1e-6 && (b.opacity - 0.5).abs() < 1e-6);
        let (a0, b0) = at(Edge::ZoomInOut, 0.0);
        assert_eq!((a0.zoom, a0.opacity, b0.opacity), (1.0, 1.0, 0.0));
        // Mirrored: a quarter of the way in is the eased curve's half way.
        assert!((at(Edge::ZoomInOut, 0.25).0.zoom - 1.469).abs() < 1e-4);
    }

    #[test]
    fn crash_zoom_meets_in_the_middle() {
        let (a, b) = at(Edge::CrashZoom, 1.0);
        assert!((a.zoom - 1.4).abs() < 1e-6 && (b.zoom - 1.0).abs() < 1e-6 && b.opacity == 1.0);
        let (_, b0) = at(Edge::CrashZoom, 0.0);
        assert!((b0.zoom - 0.6).abs() < 1e-6 && b0.opacity == 0.0);
    }

    #[test]
    fn names_from_the_shorts() {
        // The names carry a stray byte after them in the Shorts project.
        assert_eq!(edge_for("Zoom In and Out\u{1}"), (Edge::ZoomInOut, true));
        assert_eq!(edge_for("Crash Zoom").0, Edge::CrashZoom);
        assert_eq!(edge_for("Blur Dissolve"), (Edge::Dissolve, false));
    }

    #[test]
    fn a_four_frame_transition_gets_a_key_per_frame() {
        let t = Touch { edge: Edge::ZoomInOut, incoming: false, from: 64.0, to: 68.0, paired: true };
        assert_eq!(key_frames(&[t]), [64.0, 65.0, 66.0, 67.0, 68.0]);
        assert_eq!(t.look(70.0), Look::default());
        assert!((t.look(66.0).zoom - 1.938).abs() < 1e-3);
    }
}
