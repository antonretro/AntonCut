//! Drawing pieces of the timeline: the ruler and the marks on clips (name
//! band, fades, keyframes, look dot, fx tag, freeze hatching). Only drawing,
//! no input. Moved out of `timeline()` in timeline_ui.rs (refactor, Nov 21).

use crate::*;

/// The ruler: labelled ticks about 90 px apart, with 4 small ticks between,
/// drawn from `left` to `right` (screen x).
pub(crate) fn ruler(p: &egui::Painter, ruler: Rect, origin_x: f32, pps: f32, left: f32, right: f32) {
    p.rect_filled(ruler, 0.0, BG1);
    p.line_segment([ruler.left_bottom(), ruler.right_bottom()], Stroke::new(1.0_f32, LINE));
    let step = [0.1, 0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0, 300.0, 600.0, 1800.0, 3600.0]
        .into_iter()
        .find(|s| s * pps >= 90.0)
        .unwrap_or_else(|| (90.0 / pps.max(1e-4)).ceil());
    let tick_width = step * pps / 5.0;
    let first = ((left - origin_x - 72.0) / tick_width).floor() as usize;
    let last = ((right - origin_x) / tick_width).ceil() as usize;
    for n in first..last {
        let x = origin_x + n as f32 * tick_width;
        let major = n % 5 == 0;
        let top = ruler.bottom() - if major { 12.0 } else { 5.0 };
        p.line_segment([Pos2::new(x, top), Pos2::new(x, ruler.bottom())], Stroke::new(1.0_f32, Color32::from_gray(if major { 110 } else { 62 })));
        if major {
            p.text(
                Pos2::new(x + 4.0, ruler.top() + 4.0),
                Align2::LEFT_TOP,
                Time::from_secs((n as f32 * step / 5.0) as f64).timecode(),
                FontId::monospace(10.0),
                Color32::from_gray(150),
            );
        }
    }
}

/// A clip's box: fill, a darker name band along the top, outline, name.
pub(crate) fn clip_box(p: &egui::Painter, lane: Rect, name: &str, fill: Color32, selected: bool) {
    // Clips that touch are drawn edge to edge: their dark outlines make the
    // thin line between them, with no visible gap (Anthony, Nov 28). Square-ish
    // corners, so no notch shows where two clips meet. Never thinner than 2 px.
    let mut r = lane.shrink2(Vec2::new(0.0, 2.0));
    if r.width() < 2.0 {
        r = Rect::from_min_size(Pos2::new(lane.center().x - 1.0, r.top()), Vec2::new(2.0, r.height()));
    }
    const ROUND: f32 = 1.0;
    p.rect_filled(r, ROUND, fill);
    // Darker title band along the top of the clip.
    let band = Rect::from_min_size(r.min, Vec2::new(r.width(), r.height().min(15.0)));
    p.rect_filled(band, ROUND, Color32::from_black_alpha(70));
    let edge = if selected { Stroke::new(2.0_f32, accent()) } else { Stroke::new(1.0_f32, Color32::from_black_alpha(190)) };
    p.rect_stroke(r, ROUND, edge, StrokeKind::Inside);
    p.with_clip_rect(r.shrink2(Vec2::new(4.0, 0.0))).text(
        r.left_top() + Vec2::new(6.0, 1.5),
        Align2::LEFT_TOP,
        name,
        FontId::proportional(10.5),
        Color32::WHITE,
    );
}

/// Fades as slopes and the volume change as a number on sound clips.

/// Clips narrower than this (pixels) show no fade handles: too small to grab.
pub(crate) const FADE_MIN_WIDTH: f32 = 36.0;

/// Where a sound clip's fade-in and fade-out handles sit on screen, for the
/// clip drawn in `r`: on its top edge, in from each end by the fade's length.
pub(crate) fn fade_handles(pps: f32, r: Rect, s: &retrocut_core::Sound) -> (Pos2, Pos2) {
    let body = clip_body(r);
    let y = body.top();
    let fin = (body.left() + s.fade_in * pps).clamp(body.left() + 4.0, body.center().x);
    let fout = (body.right() - s.fade_out * pps).clamp(body.center().x, body.right() - 4.0);
    (Pos2::new(fin, y), Pos2::new(fout, y))
}

/// Fades as slopes and the volume change as a number on sound clips.
pub(crate) fn sound_marks(p: &egui::Painter, pps: f32, r: Rect, s: &retrocut_core::Sound) {
    let body = clip_body(r);
    let line = Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 200));
    if s.fade_in > 0.0 {
        let x = (body.left() + s.fade_in * pps).min(body.right());
        p.line_segment([body.left_bottom(), Pos2::new(x, body.top())], line);
    }
    if s.fade_out > 0.0 {
        let x = (body.right() - s.fade_out * pps).max(body.left());
        p.line_segment([Pos2::new(x, body.top()), body.right_bottom()], line);
    }
    // The handles to drag them (see the timeline's fade drag).
    if r.width() >= FADE_MIN_WIDTH {
        let (fin, fout) = fade_handles(pps, r, s);
        for h in [fin, fout] {
            p.circle(h, 3.5, Color32::WHITE, Stroke::new(1.0_f32, Color32::from_black_alpha(160)));
        }
    }
    let label = if s.mute { Some("muted".to_string()) } else if s.gain_db != 0.0 { Some(format!("{:+.0} dB", s.gain_db)) } else { None };
    let label = match (label, s.duck) {
        (Some(l), true) => Some(format!("{l} · ducks")),
        (None, true) => Some("ducks".into()),
        (l, false) => l,
    };
    if let Some(l) = label.filter(|_| r.width() > 50.0) {
        p.with_clip_rect(r).text(r.right_top() + Vec2::new(-6.0, 1.5), Align2::RIGHT_TOP, l, FontId::proportional(10.0), Color32::WHITE);
    }
}

/// Keyframes as small diamonds along the bottom of the clip.

/// Keyframes as small diamonds along the bottom of the clip.
pub(crate) fn keys(p: &egui::Painter, pps: f32, r: Rect, m: &retrocut_core::Motion, fx: &[retrocut_core::Effect]) {
    if r.width() < 4.0 {
        return;
    }
    for at in m.keys.iter().map(|k| k.at).chain(fx.iter().flat_map(|e| e.keys.iter().map(|k| k.at))) {
        let x = r.left() + at.secs() as f32 * pps;
        if x >= r.left() - 1.0 && x <= r.right() + 1.0 {
            let cx = if r.width() >= 8.0 {
                x.clamp(r.left() + 4.0, r.right() - 4.0)
            } else {
                r.center().x
            };
            let c = Pos2::new(cx, r.bottom() - 7.0);
            let d = 4.0;
            p.add(egui::Shape::convex_polygon(vec![c + Vec2::new(0.0, -d), c + Vec2::new(d, 0.0), c + Vec2::new(0.0, d), c + Vec2::new(-d, 0.0)], Color32::WHITE, Stroke::new(1.0_f32, Color32::BLACK)));
        }
    }
}

/// A small colour dot on clips that have a look.

/// A small colour dot on clips that have a look.
pub(crate) fn graded(p: &egui::Painter, r: Rect) {
    if r.width() > 24.0 {
        let c = Pos2::new(r.right() - 9.0, r.top() + 9.0);
        p.circle(c, 4.0, accent(), Stroke::new(1.0_f32, Color32::from_black_alpha(200)));
    }
}

/// A small "fx" tag on clips with effects (dim when all are off).

/// A small "fx" tag on clips with effects (dim when all are off).
pub(crate) fn fx_badge(p: &egui::Painter, r: Rect, on: bool) {
    if r.width() > 48.0 {
        let tag = Rect::from_min_size(Pos2::new(r.right() - 36.0, r.top() + 3.0), Vec2::new(18.0, 12.0));
        p.rect_filled(tag, 3.0, Color32::from_black_alpha(170));
        p.text(tag.center(), Align2::CENTER_CENTER, "fx", FontId::proportional(9.5), if on { Color32::WHITE } else { Color32::from_gray(130) });
    }
}

/// Visual overlay for freeze-frame hold areas: icy frost tint,
/// diagonal hatch pattern, cyan border, and a "❄ FREEZE · X.Xs" pill.

/// A freeze-frame hold: icy tint, diagonal hatching, cyan border and a
/// "FREEZE · X.Xs" pill.
pub(crate) fn freeze_area(p: &egui::Painter, view: Rect, r: Rect, dur_secs: f64, selected: bool) {
    let inner = r.shrink2(Vec2::new(0.5, 2.0));
    let body = clip_body(r);
    if body.width() > 2.0 && body.height() > 2.0 {
        let vis_body = body.intersect(view);
        if vis_body.width() > 0.0 {
            let hp = p.with_clip_rect(vis_body);
            hp.rect_filled(vis_body, 2.0, Color32::from_rgba_unmultiplied(56, 189, 248, 44));
            let step = 12.0_f32;
            let h = body.height();
            let mut x = ((vis_body.left() - h - body.left()) / step).floor() * step + body.left();
            let end_x = vis_body.right();
            while x < end_x {
                hp.line_segment(
                    [Pos2::new(x, body.bottom()), Pos2::new(x + h, body.top())],
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(125, 211, 252, 70)),
                );
                x += step;
            }
        }
    }
    if !selected {
        p.rect_stroke(inner, 3.0, Stroke::new(1.5_f32, Color32::from_rgb(56, 189, 248)), StrokeKind::Inside);
    }
    if inner.width() >= 24.0 && body.height() >= 14.0 {
        let (badge_w, label): (f32, String) = if inner.width() >= 104.0 {
            (90.0_f32, format!("❄ FREEZE · {dur_secs:.1}s"))
        } else if inner.width() >= 66.0 {
            (58.0_f32, "❄ FREEZE".to_string())
        } else {
            (18.0_f32, "❄".to_string())
        };
        let pill = Rect::from_center_size(
            Pos2::new(inner.center().x, body.center().y.max(inner.top() + 18.0)),
            Vec2::new(badge_w.min(inner.width() - 6.0), 14.0),
        );
        p.rect_filled(pill, 4.0, Color32::from_rgba_unmultiplied(12, 38, 62, 228));
        p.rect_stroke(pill, 4.0, Stroke::new(1.0_f32, Color32::from_rgb(56, 189, 248)), StrokeKind::Inside);
        p.with_clip_rect(pill).text(
            pill.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(9.5),
            Color32::from_rgb(186, 230, 253),
        );
    }
}
