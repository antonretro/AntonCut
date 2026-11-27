//! A real-window speed test: `ANTONCUT_PERF_DRIVE=<report.txt> AntonCut.exe <copy.acproj>`.
//! The window opens off-screen without taking focus, waits for the project,
//! then plays made-up mouse input through the real pipeline (graphics card,
//! viewer, decoders): hovering, clicking clips, dragging, trimming and the
//! Blade. Each phase's frame times go to the report and the window closes.
//! Use a copy of a project: the edits are undone, but the copy is saved.

use std::cell::RefCell;
use std::io::Write;
use std::time::Instant;

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2};

use crate::tracks::{Spots, Track};
use crate::App;

pub(crate) fn wanted() -> bool {
    std::env::var_os("ANTONCUT_PERF_DRIVE").is_some()
}

#[derive(Default)]
struct Drive {
    started: Option<Instant>,
    /// Frame number within the script.
    step: usize,
    script: Vec<Action>,
    phase: &'static str,
    /// (phase, ui ms, whole frame cpu ms, time since the frame before ms).
    samples: Vec<(&'static str, f32, f32, f32)>,
    last_frame: Option<Instant>,
    done: bool,
}

#[derive(Clone)]
enum Action {
    Phase(&'static str),
    Move(Pos2),
    Press(Pos2),
    Release(Pos2),
    Tool(crate::edit_tools::EditTool),
    Undo,
    Idle,
}

thread_local! {
    static D: RefCell<Drive> = RefCell::new(Drive::default());
}

/// Where clips sit on screen, for aiming.
fn targets(app: &App, spots: &Spots) -> Vec<(Pos2, f32)> {
    let tl = &app.project.timeline;
    let view = spots.rows_view;
    tl.connected
        .iter()
        .filter_map(|c| {
            let start = tl.connected_start(c)?.secs();
            let mid = start + c.duration.secs() * 0.5;
            let p = spots.at(Track::Connected(c.lane), mid)?;
            let w = c.duration.secs() as f32 * spots.pps;
            (view.shrink(4.0).contains(p) && w > 24.0).then_some((p, w))
        })
        .collect()
}

fn script(app: &App, spots: &Spots) -> Vec<Action> {
    use Action::*;
    let mut s = Vec::new();
    let t = targets(app, spots);
    let view = spots.rows_view;
    s.push(Phase("idle"));
    s.extend(std::iter::repeat_n(Idle, 60));
    s.push(Phase("hover"));
    for i in 0..120 {
        let x = view.left() + 20.0 + (view.width() - 40.0) * (i as f32 / 120.0);
        s.push(Move(Pos2::new(x, view.center().y)));
    }
    s.push(Phase("click clips"));
    for &(p, _) in t.iter().take(30) {
        s.push(Move(p));
        s.push(Press(p));
        s.push(Release(p));
        s.extend(std::iter::repeat_n(Idle, 6));
    }
    if let Some(&(p, _)) = t.iter().find(|(p, _)| p.x < view.center().x) {
        s.push(Phase("drag clip"));
        s.push(Move(p));
        s.push(Press(p));
        for i in 1..=60 {
            s.push(Move(p + egui::vec2(i as f32 * 4.0, 0.0)));
        }
        s.push(Release(p + egui::vec2(240.0, 0.0)));
        s.extend(std::iter::repeat_n(Idle, 10));
        s.push(Undo);
        s.extend(std::iter::repeat_n(Idle, 10));
    }
    if let Some(&(p, w)) = t.iter().find(|(p, w)| p.x < view.center().x && *w > 60.0) {
        s.push(Phase("trim edge"));
        let edge = p + egui::vec2(w * 0.5 - 2.0, 0.0);
        s.push(Move(edge));
        s.push(Idle);
        s.push(Press(edge));
        for i in 1..=40 {
            s.push(Move(edge - egui::vec2(i as f32 * 0.6, 0.0)));
        }
        s.push(Release(edge - egui::vec2(24.0, 0.0)));
        s.extend(std::iter::repeat_n(Idle, 10));
        s.push(Undo);
        s.extend(std::iter::repeat_n(Idle, 10));
    }
    s.push(Phase("blade"));
    s.push(Tool(crate::edit_tools::EditTool::Blade));
    let cuts: Vec<Pos2> = t.iter().filter(|(_, w)| *w > 40.0).take(10).map(|(p, _)| *p).collect();
    for &p in &cuts {
        s.push(Move(p));
        s.push(Press(p));
        s.push(Release(p));
        s.extend(std::iter::repeat_n(Idle, 6));
    }
    s.push(Tool(crate::edit_tools::EditTool::Select));
    for _ in &cuts {
        s.push(Undo);
        s.push(Idle);
    }
    s.extend(std::iter::repeat_n(Idle, 10));
    s
}

/// Runs before each frame: adds this frame's made-up input.
pub(crate) fn before_frame(app: &mut App, ctx: &egui::Context, raw: &mut egui::RawInput) {
    D.with(|d| {
        let mut d = d.borrow_mut();
        if d.done {
            return;
        }
        let started = *d.started.get_or_insert_with(Instant::now);
        ctx.request_repaint();
        if d.script.is_empty() {
            // Wait for the project and its timeline to be on screen.
            let spots: Option<Spots> = ctx.data(|x| x.get_temp(egui::Id::new("timeline-spots")));
            let ready = started.elapsed().as_secs_f32() > 8.0 && app.pending == 0;
            if let (true, Some(spots)) = (ready, spots) {
                d.script = script(app, &spots);
            }
            return;
        }
        let Some(a) = d.script.get(d.step).cloned() else {
            d.done = true;
            report(&d);
            app.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        };
        d.step += 1;
        let m = Modifiers::NONE;
        match a {
            Action::Phase(p) => d.phase = p,
            Action::Move(p) => raw.events.push(Event::PointerMoved(p)),
            Action::Press(p) => {
                raw.events.push(Event::PointerMoved(p));
                raw.events.push(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: true, modifiers: m });
            }
            Action::Release(p) => {
                raw.events.push(Event::PointerMoved(p));
                raw.events.push(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: false, modifiers: m });
            }
            Action::Tool(t) => app.tool = t,
            Action::Undo => {
                let ctrl = Modifiers::COMMAND;
                for pressed in [true, false] {
                    raw.events.push(Event::Key { key: Key::Z, physical_key: None, pressed, repeat: false, modifiers: ctrl });
                }
                raw.modifiers = ctrl;
            }
            Action::Idle => {}
        }
    });
}

/// Runs after each frame with its times.
pub(crate) fn after_frame(ui_ms: f32, cpu_ms: f32) {
    D.with(|d| {
        let mut d = d.borrow_mut();
        let now = Instant::now();
        let gap = d.last_frame.map(|t| (now - t).as_secs_f32() * 1000.0).unwrap_or(0.0);
        d.last_frame = Some(now);
        if d.script.is_empty() || d.done || d.phase.is_empty() {
            return;
        }
        let phase = d.phase;
        d.samples.push((phase, ui_ms, cpu_ms, gap));
    });
}

fn report(d: &Drive) {
    let Some(path) = std::env::var_os("ANTONCUT_PERF_DRIVE") else { return };
    let mut out = String::from("phase          frames | ui median  worst | whole median  worst | gap median  worst  (ms)\n");
    let mut phases: Vec<&'static str> = Vec::new();
    for s in &d.samples {
        if !phases.contains(&s.0) {
            phases.push(s.0);
        }
    }
    let stat = |mut v: Vec<f32>| -> (f32, f32) {
        v.sort_by(f32::total_cmp);
        (v.get(v.len() / 2).copied().unwrap_or(0.0), v.last().copied().unwrap_or(0.0))
    };
    for p in phases {
        let rows: Vec<_> = d.samples.iter().filter(|s| s.0 == p).collect();
        let (um, uw) = stat(rows.iter().map(|s| s.1).collect());
        let (cm, cw) = stat(rows.iter().map(|s| s.2).collect());
        let (gm, gw) = stat(rows.iter().map(|s| s.3).collect());
        out.push_str(&format!("{p:<14} {:>6} | {um:9.1} {uw:6.1} | {cm:12.1} {cw:6.1} | {gm:10.1} {gw:6.1}\n", rows.len()));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{out}");
    }
}
