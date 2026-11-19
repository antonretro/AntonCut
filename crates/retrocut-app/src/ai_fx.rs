//! AI editing made visible: the AI button in the top bar, its panel, and
//! the glow and ghost cursor that replay each AI change in the window.
//!
//! The AI tools (`AntonCut --mcp`, see `mcp.rs`) tell the window which AI
//! is connected, what it is working on and, with each change, a short
//! label. The change itself is already one undo step (`instances.rs`); this
//! only draws it: a ghost cursor glides to where the change is, a title
//! types itself in, a new clip slides into place, a cut flashes where it
//! lands. Each takes under a second and never holds up editing. Preferences:
//! AI edit effects Full, Subtle or Off.

use crate::tracks::{Spots, Track};
use crate::theme::{BG0, BG1, DIM, LINE, TEXT, WINDOW};
use crate::{App, Page};
use eframe::egui::{self, Align2, Color32, FontId, Id, LayerId, Mesh, Order, Pos2, Rect, Shape, Stroke, Vec2};
use retrocut_core::{Project, Time};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How long the cursor takes to reach the change, and the change to play.
const TRAVEL: f32 = 0.35;
const ACT: f32 = 0.5;
const SETTLE: f32 = 0.3;
/// An AI not heard from for this long is no longer shown as connected.
const FORGET: Duration = Duration::from_secs(30 * 60);

/// Where on the timeline a change happened.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Target {
    /// A new or rewritten title: it types itself in.
    Title { start: Time, end: Time, text: String },
    /// A new clip: it slides into place.
    Clip { track: Track, start: Time, end: Time, name: String },
    /// A cut: it flashes where it lands.
    Cut { at: Time },
    /// Something without a place of its own (a look, the mix, the script).
    Whole,
}

struct Anim {
    label: String,
    target: Target,
    start: Option<Instant>,
    /// The timeline glides from one scroll to the other first, when the
    /// change is out of sight, as a person editing would scroll to it.
    scroll: Option<(f32, f32)>,
}

impl Target {
    /// When on the timeline it is, if it has a place.
    fn time(&self) -> Option<Time> {
        match self {
            Target::Title { start, .. } | Target::Clip { start, .. } => Some(*start),
            Target::Cut { at } => Some(*at),
            Target::Whole => None,
        }
    }
}

/// The two colours of an AI's glow, by its name.
pub(crate) fn colours(name: &str) -> (Color32, Color32) {
    let n = name.to_lowercase();
    if n.contains("claude") {
        // Warm: amber into coral pink.
        (Color32::from_rgb(255, 176, 72), Color32::from_rgb(236, 72, 118))
    } else if n.contains("chatgpt") || n.contains("openai") || n.contains("codex") || n.contains("gpt") {
        // Fresh: teal into lime.
        (Color32::from_rgb(16, 190, 220), Color32::from_rgb(120, 236, 110))
    } else {
        // The default AI look: blue into violet.
        (Color32::from_rgb(64, 132, 255), Color32::from_rgb(190, 90, 255))
    }
}

/// The name to show for an AI client ("claude-code" -> "Claude").
pub(crate) fn display_name(client: &str) -> String {
    let n = client.to_lowercase();
    if n.contains("claude") {
        "Claude".into()
    } else if n.contains("codex") || n.contains("chatgpt") || n.contains("openai") {
        "ChatGPT".into()
    } else if n.contains("gemini") {
        "Gemini".into()
    } else if client.trim().is_empty() {
        "AI".into()
    } else {
        client.trim().to_string()
    }
}

/// What changed between two versions of a project, as places to show.
/// The most telling change first: a title, a cut, a new clip.
pub(crate) fn what_changed(before: &Project, after: &Project) -> Vec<Target> {
    let (b, a) = (&before.timeline, &after.timeline);
    let mut out = Vec::new();
    for t in &a.titles {
        let old = b.titles.iter().find(|o| o.id == t.id);
        if old.is_none_or(|o| o.text != t.text) {
            if let Some(start) = a.title_start(t) {
                out.push(Target::Title { start, end: start + t.duration, text: t.text.lines().next().unwrap_or("").to_string() });
            }
        }
    }
    let old_ids: Vec<u64> = b.clips.iter().map(|c| c.id).collect();
    let spans = a.spans();
    for s in &spans {
        if old_ids.contains(&s.id) {
            continue;
        }
        let clip = &a.clips[s.index];
        // A new clip right after one of the same footage that was there
        // before: that is a cut, not a new clip.
        let split = s.index > 0 && {
            let prev = &a.clips[s.index - 1];
            old_ids.contains(&prev.id) && prev.media == clip.media
        };
        out.push(if split { Target::Cut { at: s.start } } else { Target::Clip { track: Track::V1, start: s.start, end: s.end, name: clip.name.clone() } });
    }
    for c in &a.connected {
        if b.connected.iter().any(|o| o.id == c.id) {
            continue;
        }
        if let Some(start) = a.connected_start(c) {
            out.push(Target::Clip { track: Track::from_lane(c.lane), start, end: start + c.duration, name: c.name.clone() });
        }
    }
    if out.is_empty() && before != after {
        out.push(Target::Whole);
    }
    out
}

/// The AI side of a window: who is connected, what it is doing, and the
/// changes still to be shown.
#[derive(Default)]
pub(crate) struct AiFx {
    /// The connected AI's name and when it was last heard from.
    pub name: Option<(String, Instant)>,
    /// What it is working on, while a tool runs.
    pub busy: Option<(String, Instant)>,
    queue: VecDeque<Anim>,
    cursor: Option<Pos2>,
    trail: VecDeque<(Pos2, Instant)>,
    pub panel_open: bool,
    /// The AI changes made in this window, newest first: (undo name, label, when).
    pub recent: Vec<(String, String, Instant)>,
    /// What the last Connect button did.
    connect_note: Option<String>,
    connect_rx: Option<std::sync::mpsc::Receiver<String>>,
}

impl AiFx {
    pub fn connected(&self) -> Option<&str> {
        self.name.as_ref().filter(|(_, at)| at.elapsed() < FORGET).map(|(n, _)| n.as_str())
    }

    pub fn heard(&mut self, client: &str) {
        self.name = Some((display_name(client), Instant::now()));
    }

    pub fn gone(&mut self) {
        self.name = None;
        self.busy = None;
    }

    /// A change came in: show it (if effects are on) and list it.
    pub fn changed(&mut self, what: &str, label: &str, targets: Vec<Target>, show: bool) {
        let label = if label.is_empty() { what.to_string() } else { label.to_string() };
        self.recent.insert(0, (what.to_string(), label.clone(), Instant::now()));
        self.recent.truncate(8);
        self.busy = None;
        if show {
            let target = targets.into_iter().next().unwrap_or(Target::Whole);
            // Never more than a few behind: a burst of edits plays quickly.
            while self.queue.len() >= 3 {
                self.queue.pop_front();
            }
            self.queue.push_back(Anim { label, target, start: None, scroll: None });
        }
    }

    fn animating(&self) -> bool {
        !self.queue.is_empty() || !self.trail.is_empty()
    }
}

/// How strong the effects are: 1 full, 0.45 subtle, 0 off.
fn strength(setting: u8) -> f32 {
    match setting {
        0 => 1.0,
        1 => 0.45,
        _ => 0.0,
    }
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn mix(a: Color32, b: Color32, t: f32, alpha: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Points round a rounded rectangle, close enough together that colour
/// can change along a long straight edge, with their outward directions
/// and distance along the edge.
fn outline(rect: Rect, r: f32) -> Vec<(Pos2, Vec2, f32)> {
    let r = r.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    let corners = [
        (Pos2::new(rect.right() - r, rect.top() + r), -90.0f32),
        (Pos2::new(rect.right() - r, rect.bottom() - r), 0.0),
        (Pos2::new(rect.left() + r, rect.bottom() - r), 90.0),
        (Pos2::new(rect.left() + r, rect.top() + r), 180.0),
    ];
    let mut corner_pts = Vec::new();
    for (c, from) in corners {
        for i in 0..=8 {
            let ang = (from + i as f32 * 11.25).to_radians();
            let n = Vec2::new(ang.cos(), ang.sin());
            corner_pts.push((c + n * r, n));
        }
    }
    // Straight edges filled in every few points.
    let mut pts: Vec<(Pos2, Vec2)> = Vec::new();
    for (i, &(p, n)) in corner_pts.iter().enumerate() {
        if let Some(&(q, m)) = pts.last() {
            let gap = (p - q).length();
            let steps = (gap / 6.0) as usize;
            for k in 1..steps {
                let f = k as f32 / steps as f32;
                pts.push((q + (p - q) * f, (m + (n - m) * f).normalized()));
            }
        }
        pts.push((p, n));
        let _ = i;
    }
    let first = pts[0];
    let last = *pts.last().unwrap();
    let steps = ((first.0 - last.0).length() / 6.0) as usize;
    for k in 1..steps {
        let f = k as f32 / steps as f32;
        pts.push((last.0 + (first.0 - last.0) * f, (last.1 + (first.1 - last.1) * f).normalized()));
    }
    let mut out = Vec::with_capacity(pts.len());
    let mut along = 0.0;
    for (i, &(p, n)) in pts.iter().enumerate() {
        if i > 0 {
            along += (p - pts[i - 1].0).length();
        }
        out.push((p, n, along));
    }
    out
}

/// Light added to what is underneath (not painted over it), so the glow
/// brightens the editor like real light.
fn light(c: Color32, k: f32) -> Color32 {
    let k = k.clamp(0.0, 1.0);
    Color32::from_rgba_premultiplied((c.r() as f32 * k) as u8, (c.g() as f32 * k) as u8, (c.b() as f32 * k) as u8, 0)
}

/// A band round the outline from `inner` to `outer` (distances outward),
/// coloured at each point by `inside` and `outside`.
fn band(painter: &egui::Painter, pts: &[(Pos2, Vec2, f32)], inner: f32, outer: f32, inside: impl Fn(f32) -> Color32, outside: impl Fn(f32) -> Color32) {
    let mut mesh = Mesh::default();
    for &(p, n, along) in pts.iter().chain(pts.first()) {
        let i = mesh.vertices.len() as u32;
        mesh.colored_vertex(p + n * inner, inside(along));
        mesh.colored_vertex(p + n * outer, outside(along));
        if i >= 2 {
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// A soft, living glow round `rect`: the two colours flow round it, a
/// bright spark runs along the edge, and the halo breathes in and out.
pub(crate) fn glow(painter: &egui::Painter, rect: Rect, rounding: f32, (a, b): (Color32, Color32), time: f64, power: f32) {
    if power <= 0.0 {
        return;
    }
    let pts = outline(rect, rounding);
    let Some(&(_, _, total)) = pts.last() else { return };
    let total = total.max(1.0);
    let breathe = 0.5 + 0.5 * (time * 2.6).sin() as f32;
    let reach = 10.0 + 9.0 * breathe;
    let head = (time * 0.45).fract() as f32 * total;
    // The colour at a point: the two colours chase each other round, with
    // a white-hot spark where the head is.
    let colour = |along: f32| -> (Color32, f32) {
        let phase = (along / total) as f64 * std::f64::consts::TAU * 1.5 - time * 1.8;
        let t = 0.5 + 0.5 * phase.sin() as f32;
        let mut d = (along - head).abs();
        d = d.min(total - d);
        let spark = (-(d / 38.0).powi(2)).exp();
        (mix(mix(a, b, t, 1.0), Color32::WHITE, spark * 0.65, 1.0), spark)
    };
    // A wide faint bloom, then a breathing halo, both fading to nothing.
    band(painter, &pts, 0.0, reach * 2.2, |s| light(colour(s).0, 0.22 * power), |_| Color32::TRANSPARENT);
    let halo = 0.8 * power * (0.6 + 0.4 * breathe);
    band(painter, &pts, 0.0, reach, |s| { let (c, sp) = colour(s); light(c, halo * (1.0 + 0.6 * sp)) }, |_| Color32::TRANSPARENT);
    // A little light spills inwards.
    band(painter, &pts, -4.0, 0.0, |_| Color32::TRANSPARENT, |s| light(colour(s).0, 0.35 * power));
    // The bright edge itself.
    band(painter, &pts, -0.8, 0.9, |s| { let (c, sp) = colour(s); mix(c, c, 0.0, power * (0.75 + 0.25 * sp)) }, |s| { let (c, sp) = colour(s); mix(c, c, 0.0, power * (0.75 + 0.25 * sp)) });
}

/// A soft round light, brightest in the middle.
fn soft_disc(painter: &egui::Painter, at: Pos2, r: f32, c: Color32, k: f32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(at, light(c, k));
    for i in 0..=24 {
        let ang = i as f32 / 24.0 * std::f32::consts::TAU;
        mesh.colored_vertex(at + Vec2::new(ang.cos(), ang.sin()) * r, Color32::TRANSPARENT);
        if i > 0 {
            mesh.add_triangle(0, i, i + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// The ghost cursor: a glowing arrow with a label beside it.
fn cursor(painter: &egui::Painter, at: Pos2, label: &str, (a, b): (Color32, Color32), time: f64, power: f32) {
    let pulse = 0.5 + 0.5 * (time * 3.5).sin() as f32;
    let k = power.max(0.35);
    soft_disc(painter, at + Vec2::new(4.0, 7.0), 26.0 + 8.0 * pulse, mix(a, b, pulse, 1.0), 0.55 * k);
    soft_disc(painter, at + Vec2::new(4.0, 7.0), 11.0, Color32::WHITE, 0.25 * k);
    let arrow = [Vec2::new(0.0, 0.0), Vec2::new(0.0, 15.0), Vec2::new(4.0, 11.5), Vec2::new(7.0, 17.5), Vec2::new(9.0, 16.5), Vec2::new(6.2, 10.8), Vec2::new(11.0, 10.8)];
    let pts: Vec<Pos2> = arrow.iter().map(|v| at + *v).collect();
    painter.add(Shape::convex_polygon(pts.clone(), Color32::WHITE, Stroke::NONE));
    painter.add(Shape::closed_line(pts, Stroke::new(1.2, a)));
    if !label.is_empty() {
        let galley = painter.layout_no_wrap(label.to_string(), FontId::proportional(11.5), Color32::WHITE);
        let pill = Rect::from_min_size(at + Vec2::new(16.0, 12.0), galley.size() + Vec2::new(16.0, 6.0));
        painter.rect_filled(pill, 6.0, Color32::from_rgb(30, 30, 34));
        painter.rect_stroke(pill, 6.0, Stroke::new(1.0, mix(a, b, 0.5, 0.9)), egui::StrokeKind::Inside);
        painter.galley(pill.min + Vec2::new(8.0, 3.0), galley, Color32::WHITE);
    }
}

/// A four-pointed star: the AI mark.
fn sparkle(painter: &egui::Painter, at: Pos2, r: f32, colour: Color32) {
    let pts: Vec<Pos2> = (0..8)
        .map(|i| {
            let ang = i as f32 * std::f32::consts::FRAC_PI_4 - std::f32::consts::FRAC_PI_2;
            let len = if i % 2 == 0 { r } else { r * 0.3 };
            at + Vec2::new(ang.cos(), ang.sin()) * len
        })
        .collect();
    // Not convex: drawn as four triangles round the middle.
    for i in 0..8 {
        painter.add(Shape::convex_polygon(vec![at, pts[i], pts[(i + 1) % 8]], colour, Stroke::NONE));
    }
}

/// Where a target is on screen, from where the timeline was drawn.
fn place(spots: &Spots, target: &Target) -> Option<Rect> {
    let x = |t: Time| spots.origin_x + t.secs() as f32 * spots.pps;
    let rect = match target {
        Target::Title { start, end, .. } => Rect::from_x_y_ranges(x(*start)..=x(*end).max(x(*start) + 24.0), spots.title_row.y_range()),
        Target::Clip { track, start, end, .. } => {
            let (top, h) = spots.layout.span(*track, spots.rows_top)?;
            Rect::from_x_y_ranges(x(*start)..=x(*end).max(x(*start) + 24.0), (top + 2.0)..=(top + h - 2.0))
        }
        Target::Cut { at } => Rect::from_x_y_ranges(x(*at) - 1.0..=x(*at) + 1.0, spots.rows_view.y_range()),
        Target::Whole => spots.rows_view,
    };
    // Off to the side of what is shown: point at the nearest edge.
    let view = spots.rows_view.union(spots.title_row);
    Some(if rect.intersects(view) { rect.intersect(view.expand(4.0)) } else { Rect::from_center_size(view.clamp(rect.center()), Vec2::splat(20.0)) })
}

impl App {
    /// Every frame: draw the AI's changes over the editor.
    pub(crate) fn ai_paint(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.inst.ai.connect_rx {
            if let Ok(note) = rx.try_recv() {
                self.inst.ai.connect_note = Some(note);
                self.inst.ai.connect_rx = None;
            }
        }
        let power = strength(self.x.settings.ai_effects);
        if power == 0.0 {
            self.inst.ai.queue.clear();
            self.inst.ai.trail.clear();
            return;
        }
        let ai = &mut self.inst.ai;
        if !ai.animating() {
            ai.cursor = None;
            return;
        }
        let spots: Option<Spots> = ctx.data(|d| d.get_temp(Id::new("timeline-spots")));
        let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("ai-fx")));
        let time = ctx.input(|i| i.time);
        let now = Instant::now();
        let cols = colours(ai.connected().unwrap_or(""));
        ai.trail.retain(|(_, at)| at.elapsed() < Duration::from_millis(450));
        for (p, at) in &ai.trail {
            let age = at.elapsed().as_secs_f32() / 0.45;
            soft_disc(&painter, *p + Vec2::new(4.0, 7.0), 14.0 * (1.0 - age) + 3.0, mix(cols.0, cols.1, age, 1.0), 0.6 * (1.0 - age) * power);
        }
        // A burst of changes: play the waiting ones faster.
        let speed = if ai.queue.len() > 1 { 1.8 } else { 1.0 };
        let Some(anim) = ai.queue.front_mut() else {
            ctx.request_repaint();
            return;
        };
        let (Some(spots), false) = (spots, self.page != Page::Edit) else {
            // The timeline isn't on screen: the change is listed, not drawn.
            ai.queue.pop_front();
            ctx.request_repaint();
            return;
        };
        if anim.start.is_none() {
            anim.start = Some(now);
            let width = self.s.view_width;
            if let (Some(t), true) = (anim.target.time(), width > 50.0) {
                let x = t.secs() as f32 * spots.pps - self.tracks.scroll_x;
                if !(width * 0.05..=width * 0.85).contains(&x) {
                    anim.scroll = Some((self.tracks.scroll_x, (t.secs() as f32 * spots.pps - width * 0.3).max(0.0)));
                }
            }
        }
        let start = anim.start.unwrap_or(now);
        if let Some((a, b)) = anim.scroll {
            let k = ease(start.elapsed().as_secs_f32() * speed / TRAVEL);
            if k < 1.0 || self.tracks.scroll_x != b {
                self.s.scroll_to = Some(a + (b - a) * k);
            }
        }
        let Some(rect) = place(&spots, &anim.target) else {
            ai.queue.pop_front();
            return;
        };
        // The change and its glow stay inside the timeline; the cursor and its
        // label may go over the edge.
        let inside = painter.with_clip_rect(spots.rows_view.union(spots.title_row).expand(40.0));
        let t = start.elapsed().as_secs_f32();
        let t = t * speed;
        let from = ai.cursor.unwrap_or(rect.center() + Vec2::new(-60.0, -50.0));
        let goal = match &anim.target {
            Target::Cut { .. } => Pos2::new(rect.center().x, spots.rows_view.top() + 12.0),
            _ => rect.left_center() + Vec2::new(8.0, 0.0),
        };
        let travel = ease(t / TRAVEL);
        let at = from + (goal - from) * travel;
        if t < TRAVEL {
            ai.trail.push_back((at, now));
        }
        let act = ((t - TRAVEL) / ACT).clamp(0.0, 1.0);
        // Until it is done, the finished title or clip isn't shown yet.
        if t < TRAVEL {
            match &anim.target {
                Target::Title { .. } => {
                    inside.rect_filled(rect, 4.0, BG1);
                }
                Target::Clip { .. } => {
                    inside.rect_filled(rect, 4.0, BG0);
                }
                _ => {}
            }
        }
        let fade = 1.0 - ((t - TRAVEL - ACT) / SETTLE).clamp(0.0, 1.0);
        if t >= TRAVEL {
            match &anim.target {
                Target::Title { text, .. } => {
                    // Covers the title already drawn, then reveals it as it types.
                    let shown = ((text.chars().count() as f32) * ease(act)).round() as usize;
                    if act < 1.0 {
                        inside.rect_filled(rect, 4.0, BG1);
                        let grown = Rect::from_min_size(rect.min, Vec2::new(rect.width() * ease(act).max(0.05), rect.height()));
                        inside.rect_filled(grown, 4.0, Color32::from_rgb(74, 31, 51));
                        let typed: String = text.chars().take(shown).collect();
                        inside.text(grown.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, format!("{typed}|"), FontId::proportional(11.0), Color32::WHITE);
                    }
                    glow(&inside, rect, 4.0, cols, time, power * fade);
                }
                Target::Clip { name, .. } => {
                    if act < 1.0 {
                        // Slides in from the right of the rows.
                        let off = (spots.rows_view.right() - rect.left()).max(80.0) * (1.0 - ease(act));
                        inside.rect_filled(rect, 4.0, BG0);
                        let moving = rect.translate(Vec2::new(off, 0.0));
                        inside.rect_filled(moving, 4.0, Color32::from_rgb(29, 53, 80));
                        inside.text(moving.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(11.0), Color32::from_rgb(181, 212, 244));
                        glow(&inside, moving, 4.0, cols, time, power);
                    } else {
                        glow(&inside, rect, 4.0, cols, time, power * fade);
                    }
                }
                Target::Cut { .. } => {
                    // Two quick flashes, then fades.
                    let flash = if act < 1.0 { (0.5 + 0.5 * (act * std::f32::consts::TAU * 2.0).cos()).max(0.2) } else { fade };
                    let line = Rect::from_center_size(rect.center(), Vec2::new(2.0, rect.height()));
                    inside.rect_filled(line, 1.0, mix(cols.0, Color32::WHITE, 0.4, flash));
                    glow(&inside, line.expand2(Vec2::new(1.0, 0.0)), 1.0, cols, time, power * flash);
                }
                Target::Whole => glow(&inside, rect, 6.0, cols, time, power * fade * act.max(0.3)),
            }
        }
        cursor(&painter, at, &anim.label, cols, time, power);
        ai.cursor = Some(at);
        if t >= TRAVEL + ACT + SETTLE {
            ai.queue.pop_front();
        }
        ctx.request_repaint();
    }

    /// The AI button in the top bar: who is connected, glowing while it works.
    pub(crate) fn ai_button(&mut self, ui: &mut egui::Ui) {
        let ai = &self.inst.ai;
        let who = ai.connected().map(str::to_string);
        let busy = ai.busy.as_ref().filter(|(_, at)| at.elapsed() < Duration::from_secs(120)).map(|(l, _)| l.clone());
        let text = format!("     {}", who.clone().unwrap_or_else(|| "AI".into()));
        let colour = if who.is_some() { Color32::WHITE } else { DIM };
        let button = egui::Button::new(egui::RichText::new(text).size(12.0).color(colour)).fill(if who.is_some() { Color32::from_rgb(30, 30, 34) } else { Color32::TRANSPARENT });
        let tip = match (&who, &busy) {
            (Some(w), Some(b)) => format!("{w} is working: {b}"),
            (Some(w), None) => format!("{w} is connected to AntonCut. Click for the AI panel."),
            _ => "No AI connected. Click for the AI panel: AI tools and connecting Claude or ChatGPT.".into(),
        };
        let r = ui.add(button).on_hover_text(tip);
        let tint = who.as_deref().map_or(DIM, |w| colours(w).0);
        sparkle(ui.painter(), r.rect.left_center() + Vec2::new(11.0, 0.0), 5.5, tint);
        if r.clicked() {
            self.inst.ai.panel_open = !self.inst.ai.panel_open;
        }
        let power = strength(self.x.settings.ai_effects).max(if who.is_some() { 0.3 } else { 0.0 });
        if let Some(w) = &who {
            let time = ui.input(|i| i.time);
            // A slow shimmer while connected; it breathes while the AI works.
            let breathe = if busy.is_some() { 0.6 + 0.4 * (time * 4.5).sin() as f32 } else { 0.6 };
            // Drawn above the top bar, so the bar's edge and the buttons
            // beside it don't cut the glow off.
            let above = ui.ctx().layer_painter(LayerId::new(Order::Middle, Id::new("ai-button-glow")));
            glow(&above, r.rect.shrink(1.0), 5.0, colours(w), time, power * breathe);
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
        if self.inst.ai.panel_open {
            self.ai_panel(ui.ctx(), r.rect);
        }
    }

    /// The AI panel: connection, effects, the AI tools and recent AI changes.
    fn ai_panel(&mut self, ctx: &egui::Context, below: Rect) {
        let mut close = false;
        let area = egui::Area::new(Id::new("ai-panel")).order(Order::Foreground).fixed_pos(Pos2::new((below.right() - 340.0).max(4.0), below.bottom() + 6.0)).show(ctx, |ui| {
            egui::Frame::new().fill(WINDOW).stroke(Stroke::new(1.0, LINE)).corner_radius(10.0).inner_margin(12.0).show(ui, |ui| {
                ui.set_width(316.0);
                let head = |ui: &mut egui::Ui, s: &str| {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(s).size(11.0).color(DIM));
                };
                head(ui, "AI connection");
                let who = self.inst.ai.connected().map(str::to_string);
                match &who {
                    Some(w) => {
                        let state = match &self.inst.ai.busy {
                            Some((l, at)) if at.elapsed() < Duration::from_secs(120) => format!("Working: {l}"),
                            _ => "Connected to this window".into(),
                        };
                        ui.horizontal(|ui| {
                            let (spot, _) = ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::hover());
                            sparkle(ui.painter(), spot.center(), 5.5, colours(w).0);
                            ui.label(egui::RichText::new(w).color(colours(w).0).strong());
                            ui.label(egui::RichText::new(state).size(11.0).color(DIM));
                        });
                    }
                    None => {
                        ui.label(egui::RichText::new("No AI is connected right now.").color(DIM));
                    }
                }
                let exe = std::env::current_exe().unwrap_or_default();
                for (name, app, linked) in [("Claude", "Claude Code", claude_linked()), ("ChatGPT", "Codex app", codex_linked())] {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(name).color(TEXT));
                        ui.label(egui::RichText::new(app).size(11.0).color(DIM));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if linked {
                                ui.label(egui::RichText::new("✓ Linked").size(11.0).color(crate::theme::OK));
                            } else if self.inst.ai.connect_rx.is_none() && ui.button("Connect").on_hover_text(format!("Let {name} use AntonCut's editing tools")).clicked() {
                                let (tx, rx) = std::sync::mpsc::channel();
                                let (exe, which) = (exe.clone(), name);
                                std::thread::spawn(move || {
                                    tx.send(if which == "Claude" { connect_claude(&exe) } else { connect_codex(&exe) }).ok();
                                });
                                self.inst.ai.connect_rx = Some(rx);
                            }
                        });
                    });
                }
                if let Some(note) = &self.inst.ai.connect_note {
                    ui.label(egui::RichText::new(note).size(11.0).color(DIM));
                }
                ui.horizontal(|ui| {
                    ui.label("AI edit effects");
                    let mut v = self.x.settings.ai_effects;
                    for (i, name) in ["Full", "Subtle", "Off"].iter().enumerate() {
                        ui.selectable_value(&mut v, i as u8, *name);
                    }
                    if v != self.x.settings.ai_effects {
                        self.x.settings.ai_effects = v;
                        self.x.settings.save();
                    }
                });
                ui.separator();
                head(ui, "AI tools");
                let tool = |ui: &mut egui::Ui, name: &str, what: &str| -> bool {
                    let r = ui.add(egui::Button::new(egui::RichText::new(name).color(TEXT)).frame(false)).on_hover_text(what);
                    ui.label(egui::RichText::new(what).size(11.0).color(DIM));
                    r.clicked()
                };
                if tool(ui, "Voice Editor and Take Picker", "Pick the best take of each line") {
                    self.open_voice_editor(None);
                    close = true;
                }
                if tool(ui, "Make captions", "Word-timed captions from your voice") {
                    self.page = Page::Captions;
                    close = true;
                }
                if tool(ui, "Prompter recording", "Read your script while you record") {
                    self.open_prompter();
                    close = true;
                }
                if tool(ui, "What's missing", "Script lines not recorded yet") {
                    self.page = Page::Script;
                    close = true;
                }
                ui.separator();
                head(ui, "Recent AI changes");
                if self.inst.ai.recent.is_empty() {
                    ui.label(egui::RichText::new("None yet").size(11.0).color(DIM));
                }
                let newest_undoable = self.history.undo_name().map(str::to_string);
                let mut undo = false;
                for (i, (what, label, at)) in self.inst.ai.recent.iter().take(5).enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(label).color(TEXT));
                        ui.label(egui::RichText::new(ago(*at)).size(11.0).color(DIM));
                        if i == 0 && newest_undoable.as_deref() == Some(what.as_str()) {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                undo = ui.button("Undo").clicked();
                            });
                        }
                    });
                }
                if undo {
                    self.undo();
                    self.inst.ai.recent.remove(0);
                }
            });
        });
        let clicked_away = ctx.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer() && !ctx.input(|i| i.pointer.interact_pos().is_some_and(|p| below.contains(p)));
        if close || clicked_away || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.inst.ai.panel_open = false;
        }
    }
}

fn ago(at: Instant) -> String {
    match at.elapsed().as_secs() {
        s if s < 60 => "just now".into(),
        s if s < 3600 => format!("{} min ago", s / 60),
        s => format!("{} h ago", s / 3600),
    }
}

fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default()
}

fn codex_config() -> PathBuf {
    home().join(".codex").join("config.toml")
}

/// AntonCut is among Claude Code's tools (user-wide).
fn claude_linked() -> bool {
    std::fs::read_to_string(home().join(".claude.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .is_some_and(|v| v["mcpServers"].get("antoncut").is_some())
}

/// AntonCut is among the Codex app's (ChatGPT's) tools.
fn codex_linked() -> bool {
    std::fs::read_to_string(codex_config()).is_ok_and(|t| has_codex_entry(&t))
}

fn has_codex_entry(config: &str) -> bool {
    config.lines().any(|l| l.trim() == "[mcp_servers.antoncut]")
}

/// The lines that give the Codex app AntonCut's tools.
pub(crate) fn codex_entry(exe: &std::path::Path) -> String {
    format!("\n[mcp_servers.antoncut]\ncommand = '{}'\nargs = [\"--mcp\"]\n", exe.display())
}

/// Claude Code adds AntonCut with its own command, so its settings file is
/// never edited behind its back.
fn connect_claude(exe: &std::path::Path) -> String {
    let mut cmd = std::process::Command::new("cmd");
    cmd.args(["/c", "claude", "mcp", "add", "--scope", "user", "antoncut", "--"]).arg(exe).arg("--mcp");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // no console window
    }
    match cmd.output() {
        Ok(o) if o.status.success() => "Linked. Start a new Claude chat to use AntonCut's tools.".into(),
        Ok(o) => format!("Claude Code said: {}", String::from_utf8_lossy(&o.stderr).trim()),
        Err(_) => "Claude Code isn't installed on this PC.".into(),
    }
}

/// The Codex app keeps its tools in a text file: AntonCut is added at the
/// end, after keeping a copy of the file as it was.
fn connect_codex(exe: &std::path::Path) -> String {
    let path = codex_config();
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    if has_codex_entry(&old) {
        return "Already linked.".into();
    }
    if path.exists() && std::fs::copy(&path, path.with_extension("toml.before-antoncut")).is_err() {
        return "Couldn't keep a copy of the Codex settings, so nothing was changed.".into();
    }
    std::fs::create_dir_all(path.parent().unwrap_or(std::path::Path::new("."))).ok();
    let mut text = old;
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&codex_entry(exe));
    match std::fs::write(&path, text) {
        Ok(()) => "Linked. Restart the Codex app to use AntonCut's tools.".into(),
        Err(e) => format!("Couldn't write the Codex settings: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use retrocut_core::project::MediaItem;

    fn media(p: &mut Project, name: &str) -> u64 {
        p.add_media(MediaItem {
            id: 0,
            path: PathBuf::from(format!("C:/v/{name}")),
            name: name.into(),
            duration: Time::from_secs(60.0),
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_video: true,
            has_audio: true,
            vfr: false,
            still: false,
            codec: String::new(),
        })
    }

    #[test]
    fn each_ai_has_its_own_colours_and_name() {
        assert_eq!(display_name("claude-code"), "Claude");
        assert_eq!(display_name("codex-mcp-client"), "ChatGPT");
        assert_eq!(display_name(""), "AI");
        assert_ne!(colours("Claude"), colours("ChatGPT"));
        assert_eq!(colours("Gemini"), colours("something else"), "blue and purple is the default");
    }

    #[test]
    fn a_change_is_found_where_it_happened() {
        let mut before = Project::default();
        let id = media(&mut before, "Dread.mp4");
        before.timeline.append(id, "Dread.mp4", Time::ZERO, Time::from_secs(60.0), Time::from_secs(60.0)).unwrap();
        // A title.
        let mut after = before.clone();
        let look = retrocut_core::titles::presets()[0].3.clone();
        after.timeline.add_title(Time::from_secs(1.0), Time::from_secs(2.0), "TOP 10\nsmall", look).unwrap();
        assert!(matches!(&what_changed(&before, &after)[0], Target::Title { text, .. } if text == "TOP 10"));
        // A cut.
        let mut after = before.clone();
        after.timeline.split_at(Time::from_secs(20.0)).unwrap();
        assert_eq!(what_changed(&before, &after), vec![Target::Cut { at: Time::from_secs(20.0) }]);
        // A new clip.
        let mut after = before.clone();
        let other = media(&mut after, "Wonder.mp4");
        after.timeline.append(other, "Wonder.mp4", Time::ZERO, Time::from_secs(10.0), Time::from_secs(60.0)).unwrap();
        assert!(matches!(&what_changed(&before, &after)[0], Target::Clip { name, track: Track::V1, .. } if name == "Wonder.mp4"));
        // Something with no place.
        let mut after = before.clone();
        after.script = "new words".into();
        assert_eq!(what_changed(&before, &after), vec![Target::Whole]);
        assert!(what_changed(&before, &before).is_empty());
    }

    #[test]
    fn a_burst_of_changes_never_queues_up_far_behind() {
        let mut ai = AiFx::default();
        ai.heard("claude-code");
        for i in 0..10 {
            ai.changed(&format!("AI: {i}"), "", vec![Target::Whole], true);
        }
        assert_eq!(ai.queue.len(), 3);
        assert_eq!(ai.recent.len(), 8);
        assert_eq!(ai.recent[0].0, "AI: 9");
        // Off: listed, not shown.
        let mut ai = AiFx::default();
        ai.changed("AI: x", "Adding title: X", vec![], false);
        assert!(ai.queue.is_empty());
        assert_eq!(ai.recent[0].1, "Adding title: X");
    }

    #[test]
    fn codex_is_linked_once() {
        let entry = codex_entry(std::path::Path::new(r"C:\Users\A\Downloads\AntonCut.exe"));
        assert!(has_codex_entry(&entry));
        assert!(entry.contains(r"command = 'C:\Users\A\Downloads\AntonCut.exe'"));
        assert!(!has_codex_entry("[mcp_servers.node_repl]\n"));
    }
}

#[cfg(test)]
mod picture {
    /// `AI_PANEL_PICTURE=out.png cargo test ai_panel_picture`: the AI panel, to look at.
    #[test]
    fn ai_panel_picture() {
        let Some(out) = std::env::var_os("AI_PANEL_PICTURE") else { return };
        let mut w = crate::windowless::Windowless::new(1500.0, 760.0);
        w.app.inst.ai.heard("claude-code");
        w.app.inst.ai.busy = Some(("Adding title: TOP 10".into(), std::time::Instant::now()));
        w.app.inst.ai.changed("AI: append clip", "Adding clip: Xenoblade.mp4", vec![], false);
        w.app.inst.ai.changed("AI: add title", "Adding title: TOP 10", vec![], false);
        w.app.inst.ai.panel_open = true;
        for _ in 0..30 {
            w.frame();
        }
        w.picture(std::path::Path::new(&out)).unwrap();
    }
}
