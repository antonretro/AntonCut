//! One slider look for the timeline and viewer controls, matching the
//! timeline's scroll bar: a dark track, the part up to the handle a little
//! lighter, and a grey round handle that turns the accent colour when used.

use crate::theme::accent;
use eframe::egui::{self, Color32, Pos2, Rect, Response, Sense, Ui, Vec2};

/// A slider `ui.spacing().slider_width` wide for `value` in `range`
/// (`log`: on a logarithmic scale, as for zoom). Its response says
/// `changed()` when the value moved.
pub(crate) fn bar_slider(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, log: bool) -> Response {
    let (lo, hi) = (*range.start(), *range.end());
    let width = ui.spacing().slider_width.max(24.0);
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(width, 18.0), Sense::click_and_drag());
    let to_t = |v: f32| -> f32 {
        let v = v.clamp(lo, hi);
        if log && lo > 0.0 { (v / lo).ln() / (hi / lo).ln() } else { (v - lo) / (hi - lo).max(f32::EPSILON) }
    };
    let from_t = |t: f32| -> f32 {
        let t = t.clamp(0.0, 1.0);
        if log && lo > 0.0 { lo * (hi / lo).powf(t) } else { lo + (hi - lo) * t }
    };
    let r = 7.0;
    let (left, right) = (rect.left() + r, rect.right() - r);
    if resp.dragged() || resp.clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            let t = (p.x - left) / (right - left).max(1.0);
            let new = from_t(t);
            if (new - *value).abs() > f32::EPSILON {
                *value = new;
                resp.mark_changed();
            }
        }
    }
    let x = left + (right - left) * to_t(*value);
    let used = resp.dragged() || resp.hovered();
    let p = ui.painter();
    let track = Rect::from_min_max(Pos2::new(left, rect.center().y - 2.0), Pos2::new(right, rect.center().y + 2.0));
    p.rect_filled(track, 2.0, Color32::from_gray(48));
    let filled = Rect::from_min_max(track.min, Pos2::new(x, track.max.y));
    p.rect_filled(filled, 2.0, if used { accent().linear_multiply(0.55) } else { Color32::from_gray(80) });
    p.circle_filled(Pos2::new(x, rect.center().y), r, if used { accent() } else { Color32::from_gray(150) });
    p.circle_stroke(Pos2::new(x, rect.center().y), r, egui::Stroke::new(1.0, Color32::from_gray(30)));
    resp
}
