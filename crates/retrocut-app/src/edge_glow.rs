//! Shows which clip edge a drag will move, as Resolve does: a red glow fades
//! in from that edge while the pointer is near it and while it is dragged.
//! At a cut that rolls (both clips selected, or the Trim tool) both sides
//! glow. The rules here follow the ones the drag itself uses in
//! `timeline_ui.rs`: the clip the pointer is inside wins at a cut, the
//! selected clip first on the rows, then the clip on top.

use crate::edit_tools::{EditTool, TrimKind};
use crate::App;
use eframe::egui::{Color32, Painter, Pos2, Rect};
use retrocut_core::ClipId;

const RED: Color32 = Color32::from_rgb(235, 52, 52);
const EDGE_PX: f32 = 8.0;

/// Which side of a clip glows.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Start,
    End,
}

impl App {
    /// Paints the glow on the edge being dragged, or the one under the pointer.
    pub(crate) fn paint_edge_glow(&self, p: &Painter, pointer: Option<Pos2>, story: &[(ClipId, Rect)], connected: &[(ClipId, Rect, i32, bool)], shift: bool) {
        let mut glow: Vec<(Rect, Side)> = Vec::new();
        let find = |id: ClipId| story.iter().find(|r| r.0 == id).map(|r| r.1).or_else(|| connected.iter().find(|r| r.0 == id).map(|r| r.1));
        if let Some(d) = &self.trim_drag {
            let Some(r) = find(d.clip_id) else { return };
            match d.kind {
                TrimKind::RippleStart | TrimKind::ConnStart => glow.push((r, Side::Start)),
                TrimKind::RippleEnd | TrimKind::ConnEnd => glow.push((r, Side::End)),
                TrimKind::Roll => {
                    glow.push((r, Side::End));
                    // The clip after it on the same row (storyline clips are
                    // listed once per row they show on).
                    let row: Vec<&(ClipId, Rect)> = story.iter().filter(|s| (s.1.top() - r.top()).abs() < 0.5).collect();
                    if let Some(i) = row.iter().position(|s| s.0 == d.clip_id) {
                        if let Some(next) = row.get(i + 1) {
                            glow.push((next.1, Side::Start));
                        }
                    }
                }
                _ => return,
            }
        } else if let Some(pos) = pointer.filter(|_| self.tracks.drag.is_none()) {
            glow = self.edge_under(pos, story, connected, shift);
        }
        for (r, side) in glow {
            paint(p, r, side);
        }
    }

    fn edge_under(&self, pos: Pos2, story: &[(ClipId, Rect)], connected: &[(ClipId, Rect, i32, bool)], shift: bool) -> Vec<(Rect, Side)> {
        let picked = self.selection();
        // The storyline row.
        let story: Vec<(ClipId, Rect)> = story.iter().copied().filter(|s| s.1.y_range().contains(pos.y)).collect();
        if !story.is_empty() {
            let roll = |a: ClipId, b: ClipId| self.tool == EditTool::Trim || (picked.contains(&a) && picked.contains(&b));
            for (i, &(id, r)) in story.iter().enumerate() {
                let near_left = (pos.x - r.left()).abs() <= EDGE_PX && (i == 0 || pos.x >= r.left());
                let near_right = (pos.x - r.right()).abs() <= EDGE_PX && (i + 1 == story.len() || pos.x < r.right());
                if near_left {
                    return match i.checked_sub(1).map(|j| story[j]) {
                        Some(before) if !shift && roll(before.0, id) => vec![(before.1, Side::End), (r, Side::Start)],
                        _ => vec![(r, Side::Start)],
                    };
                }
                if near_right {
                    return match story.get(i + 1) {
                        Some(after) if !shift && roll(id, after.0) => vec![(r, Side::End), (after.1, Side::Start)],
                        _ => vec![(r, Side::End)],
                    };
                }
            }
            return Vec::new();
        }
        // The other rows: the selected clip first, then the one on top.
        let mut order: Vec<&(ClipId, Rect, i32, bool)> = connected.iter().rev().collect();
        order.sort_by_key(|c| !picked.contains(&c.0));
        for c in order {
            let r = c.1;
            if !r.y_range().contains(pos.y) {
                continue;
            }
            if (pos.x - r.left()).abs() <= EDGE_PX {
                return vec![(r, Side::Start)];
            }
            if (pos.x - r.right()).abs() <= EDGE_PX {
                return vec![(r, Side::End)];
            }
        }
        Vec::new()
    }
}

/// A solid red line on the edge fading into the clip.
fn paint(p: &Painter, r: Rect, side: Side) {
    let width = (r.width() * 0.4).min(18.0);
    if width < 2.0 {
        return;
    }
    let steps = 9;
    for k in 0..steps {
        let t0 = k as f32 / steps as f32;
        let t1 = (k + 1) as f32 / steps as f32;
        let alpha = (1.0 - t0).powf(1.6) * 0.55;
        let (a, b) = match side {
            Side::Start => (r.left() + width * t0, r.left() + width * t1),
            Side::End => (r.right() - width * t1, r.right() - width * t0),
        };
        p.rect_filled(Rect::from_x_y_ranges(a..=b, r.y_range()), 0.0, RED.gamma_multiply(alpha));
    }
    let x = if side == Side::Start { r.left() + 1.0 } else { r.right() - 1.0 };
    p.line_segment([Pos2::new(x, r.top()), Pos2::new(x, r.bottom())], (2.5, RED));
}
