//! Frame-time readout (Ctrl+Shift+F): how long the last frame took, the
//! worst in the last 2 s, and which part of the editor took it. Costs a few
//! clock reads a frame. `ANTONCUT_PERF_LOG=<file>` also writes every slow
//! frame (over 20 ms) with its parts to that file.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::Write;
use std::time::{Duration, Instant};

use eframe::egui;

/// A frame slower than this goes into the log.
const SLOW_MS: f32 = 20.0;
const WINDOW: Duration = Duration::from_secs(2);

#[derive(Default)]
struct Rec {
    /// This frame's parts, in the order they ended.
    parts: Vec<(&'static str, f32)>,
    started: Option<Instant>,
    /// (when, ui ms, whole cpu ms of the frame before, parts).
    history: VecDeque<(Instant, f32, f32, Vec<(&'static str, f32)>)>,
    log: Option<std::fs::File>,
    log_checked: bool,
    frames: u64,
}

thread_local! {
    static REC: RefCell<Rec> = RefCell::new(Rec::default());
}

/// Times the rest of the scope as one named part of the frame.
pub(crate) struct Span(&'static str, Instant);

impl Drop for Span {
    fn drop(&mut self) {
        let ms = self.1.elapsed().as_secs_f32() * 1000.0;
        REC.with(|r| r.borrow_mut().parts.push((self.0, ms)));
    }
}

pub(crate) fn span(name: &'static str) -> Span {
    Span(name, Instant::now())
}

/// Adds time measured elsewhere as a part (summed if named twice).
pub(crate) fn add(name: &'static str, ms: f32) {
    REC.with(|r| r.borrow_mut().parts.push((name, ms)));
}

pub(crate) fn frame_begin() {
    REC.with(|r| {
        let mut r = r.borrow_mut();
        r.parts.clear();
        r.started = Some(Instant::now());
    });
}

/// Ends the frame. `cpu_ms` is eframe's measure of the previous whole frame
/// (layout, shapes to triangles and the hand-off to the graphics card).
pub(crate) fn frame_end(cpu_ms: f32) -> f32 {
    REC.with(|r| {
        let mut r = r.borrow_mut();
        let Some(t0) = r.started.take() else { return 0.0 };
        let ui_ms = t0.elapsed().as_secs_f32() * 1000.0;
        let now = Instant::now();
        let parts = std::mem::take(&mut r.parts);
        r.frames += 1;
        if !r.log_checked {
            r.log_checked = true;
            if let Some(p) = std::env::var_os("ANTONCUT_PERF_LOG") {
                r.log = std::fs::OpenOptions::new().create(true).append(true).open(p).ok();
            }
        }
        if ui_ms >= SLOW_MS || cpu_ms >= SLOW_MS {
            let frames = r.frames;
            if let Some(f) = r.log.as_mut() {
                let mut line = format!("frame {frames}: ui {ui_ms:.1} ms, prev whole {cpu_ms:.1} ms |");
                for (n, ms) in merged(&parts).iter().filter(|(_, ms)| *ms >= 1.0) {
                    line.push_str(&format!(" {n} {ms:.1}"));
                }
                let _ = writeln!(f, "{line}");
            }
        }
        r.history.push_back((now, ui_ms, cpu_ms, parts));
        while r.history.front().is_some_and(|h| now - h.0 > WINDOW) {
            r.history.pop_front();
        }
        ui_ms
    })
}

fn merged(parts: &[(&'static str, f32)]) -> Vec<(&'static str, f32)> {
    let mut out: Vec<(&'static str, f32)> = Vec::new();
    for &(n, ms) in parts {
        match out.iter_mut().find(|(m, _)| *m == n) {
            Some(e) => e.1 += ms,
            None => out.push((n, ms)),
        }
    }
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out
}

/// The overlay in the top right corner.
pub(crate) fn overlay(ctx: &egui::Context, viewer_ms: Option<f32>) {
    let text = REC.with(|r| {
        let r = r.borrow();
        let last = r.history.back()?;
        let worst = r.history.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let worst_cpu = r.history.iter().map(|h| h.2).fold(0.0, f32::max);
        let mut s = format!(
            "frame  {:5.1} ms   (whole {:5.1})\nworst 2 s  {:5.1} ms   (whole {:5.1})\n",
            last.1, last.2, worst.1, worst_cpu
        );
        if let Some(v) = viewer_ms {
            s.push_str(&format!("viewer picture  {v:5.1} ms\n"));
        }
        s.push_str("worst frame's parts:\n");
        for (n, ms) in merged(&worst.3).iter().take(6) {
            s.push_str(&format!("  {n:<14} {ms:5.1}\n"));
        }
        Some(s)
    });
    let Some(text) = text else { return };
    egui::Area::new(egui::Id::new("perf_overlay"))
        .order(egui::Order::Tooltip)
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-8.0, 40.0))
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::new().fill(egui::Color32::from_black_alpha(210)).inner_margin(8.0).corner_radius(4.0).show(ui, |ui| {
                ui.label(egui::RichText::new(text).monospace().size(11.0).color(egui::Color32::WHITE));
            });
        });
    ctx.request_repaint_after(Duration::from_millis(250));
}

#[cfg(test)]
pub(crate) fn reset() {
    REC.with(|r| r.borrow_mut().history.clear());
}

/// The parts of the slowest frame kept (for the probe).
#[cfg(test)]
pub(crate) fn worst_parts() -> Vec<(&'static str, f32)> {
    REC.with(|r| {
        let r = r.borrow();
        r.history.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|w| merged(&w.3)).unwrap_or_default()
    })
}
