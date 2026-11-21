//! Motion tracking in the editor (see `retrocut_core::tracking` for the
//! tracker itself).
//!
//! 1. Right-click a clip > Speed & Footage > Track a point…: the viewer
//!    waits for a click on the point.
//! 2. From the playhead to the clip's end, the clip's frames are read small
//!    and grey by ffmpeg and the point is followed, in the background. Its
//!    path is drawn over the viewer as it goes.
//! 3. A small window then asks what should follow it: a title or an overlay
//!    clip that is on screen then, or a new title at the point. That
//!    becomes keyframes (one undo step), editable like any others.
//!
//! The AI tool `track_point` does the same without the window (see
//! [`track_blocking`] and [`plan_follow`]).

use crate::App;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use retrocut_core::tracking::{self, Gray, Options, TrackPoint};
use retrocut_core::{ClipId, EditError, Project, Time, Timeline, TitleId, TitleLook};
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

/// Frames a second the point is followed at, and the width they are read at.
pub(crate) const FPS: f64 = 30.0;
const WIDTH: u32 = 480;

/// A finished (or growing) track.
#[derive(Clone)]
pub(crate) struct Track {
    pub clip: ClipId,
    /// Time from the clip's start where the track begins.
    pub from: Time,
    pub speed: f64,
    pub points: Vec<TrackPoint>,
    pub done: bool,
}

enum Msg {
    Point(TrackPoint),
    Done(Result<(), String>),
}

#[derive(Default)]
pub(crate) struct State {
    /// Waiting for a click on the point to follow in this clip.
    pub picking: Option<ClipId>,
    pub track: Option<Track>,
    rx: Option<Receiver<Msg>>,
    cancel: Arc<AtomicBool>,
    /// The "what should follow it" window is open.
    asking: bool,
}

/// What can follow a track.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Follower {
    Title(TitleId),
    Clip(ClipId),
    NewTitle,
}

/// A follow worked out, ready to go into the timeline.
pub(crate) enum Follow {
    Title(TitleId, Vec<(f64, [f32; 2])>),
    Clip(ClipId, Vec<(Time, [f32; 2])>),
    NewTitle { at: Time, len: Time, look: TitleLook },
}

impl Follow {
    /// Put it in. Returns the title made or moved, if any.
    pub fn apply(self, tl: &mut Timeline) -> Result<Option<TitleId>, EditError> {
        match self {
            Follow::Title(id, moves) => {
                let x = tl.titles.iter_mut().find(|x| x.id == id).ok_or(EditError::NothingThere)?;
                tracking::follow_title(&mut x.look, &moves);
                Ok(Some(id))
            }
            Follow::Clip(id, moves) => {
                let m = tl.motion_mut(id).ok_or(EditError::NoSuchClip(id))?;
                tracking::follow_motion(m, &moves);
                Ok(None)
            }
            Follow::NewTitle { at, len, look } => tl.add_title(at, len, "Text", look).map(Some),
        }
    }

    pub fn keys(&self) -> usize {
        match self {
            Follow::Title(_, m) => m.len(),
            Follow::Clip(_, m) => m.len(),
            Follow::NewTitle { look, .. } => look.keys.len(),
        }
    }
}

/// The clip's start on the timeline and its length.
pub(crate) fn span(project: &Project, id: ClipId) -> Option<(Time, Time)> {
    let tl = &project.timeline;
    if let Ok(s) = tl.span_of(id) {
        return Some((s.start, s.end - s.start));
    }
    let c = tl.connected.iter().find(|c| c.id == id)?;
    Some((tl.connected_start(c)?, c.duration))
}

/// The tracked clip's footage: file, where it starts in it, speed, size.
fn tracked_source(project: &Project, clip: ClipId) -> Option<(PathBuf, Time, f64, (u32, u32))> {
    let tl = &project.timeline;
    let (media, source_in) = tl.clip(clip).map(|c| (c.media, c.source_in)).or_else(|| tl.connected.iter().find(|c| c.id == clip).map(|c| (c.media, c.source_in)))?;
    let m = project.media(media)?;
    let speed = crate::stabilization_ui::clip_speed(project, clip);
    (m.has_video && !m.still && speed > 0.0 && m.path.is_file()).then(|| (m.path.clone(), source_in, speed, (m.width.max(1), m.height.max(1))))
}

struct Job {
    path: PathBuf,
    /// Source seconds to start at, and how many source seconds to read.
    start: f64,
    secs: f64,
    size: (u32, u32),
    at: [f32; 2],
}

/// The job for tracking `clip` from timeline time `at_time`, and the track
/// it fills in.
fn job_for(project: &Project, clip: ClipId, at_time: Time, at: [f32; 2]) -> Result<(Job, Track), String> {
    let (path, source_in, speed, (mw, mh)) = tracked_source(project, clip).ok_or("only a video clip played forwards can be tracked")?;
    let (start, len) = span(project, clip).ok_or("that clip has gone")?;
    let from = (at_time - start).max(Time::ZERO).min(len);
    let secs = (len - from).secs() * speed;
    if secs < 0.2 {
        return Err("the playhead is at the very end of that clip: move it to where the tracking should start".into());
    }
    let h = ((WIDTH as f64 * mh as f64 / mw as f64 / 2.0).round() as u32 * 2).max(2);
    Ok((Job { path, start: source_in.secs() + from.secs() * speed, secs, size: (WIDTH, h), at }, Track { clip, from, speed, points: Vec::new(), done: false }))
}

fn run(job: Job, cancel: Arc<AtomicBool>, tx: Sender<Msg>, wake: impl Fn()) {
    let (w, h) = job.size;
    let child = retrocut_media::command("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-ss", &format!("{:.4}", job.start), "-i"])
        .arg(&job.path)
        .args(["-t", &format!("{:.4}", job.secs), "-an", "-vf", &format!("fps={FPS},scale={w}:{h}:flags=area,format=gray"), "-f", "rawvideo", "-pix_fmt", "gray", "-"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            let _ = tx.send(Msg::Done(Err(format!("ffmpeg didn't start: {e}"))));
            return;
        }
    };
    let mut out = child.stdout.take().expect("piped");
    let mut buf = vec![0u8; (w * h) as usize];
    let mut frame = |buf: &mut Vec<u8>| out.read_exact(buf).ok().map(|_| Gray { w: w as usize, h: h as usize, px: buf.clone() });
    let result = (|| -> Result<(), String> {
        let first = frame(&mut buf).ok_or("the footage couldn't be read there")?;
        let o = Options { radius: 12, search: 26, ..Options::default() };
        let mut t = tracking::Tracker::new(&first, job.at[0], job.at[1], o).ok_or("that spot is too plain (or too near the edge) to follow: pick a corner, a letter, a detail")?;
        let _ = tx.send(Msg::Point(TrackPoint { x: job.at[0], y: job.at[1], score: 1.0, lost: false }));
        let mut n = 0;
        while let Some(f) = frame(&mut buf) {
            if cancel.load(Relaxed) {
                return Err("stopped".to_string());
            }
            let _ = tx.send(Msg::Point(t.step(&f)));
            n += 1;
            if n % 6 == 0 {
                wake();
            }
        }
        Ok(())
    })();
    let _ = child.kill();
    let _ = child.wait();
    let _ = tx.send(Msg::Done(result));
    wake();
}

/// Track and wait for it (the AI tools).
pub(crate) fn track_blocking(project: &Project, clip: ClipId, at_time: Time, at: [f32; 2]) -> Result<Track, String> {
    let (job, mut track) = job_for(project, clip, at_time, at)?;
    let (tx, rx) = channel();
    run(job, Arc::new(AtomicBool::new(false)), tx, || {});
    for m in rx.try_iter() {
        match m {
            Msg::Point(p) => track.points.push(p),
            Msg::Done(r) => r?,
        }
    }
    track.done = true;
    Ok(track)
}

/// Work out how `f` follows track `t`: where the point is in the output
/// frame at each moment, smoothed, as moves from where it began.
pub(crate) fn plan_follow(project: &Project, t: &Track, f: Follower) -> Result<Follow, String> {
    let (start, _) = span(project, t.clip).ok_or("the tracked clip has gone")?;
    let tl = &project.timeline;
    let pic = tracked_source(project, t.clip).map_or((16, 9), |s| s.3);
    let format = project.format();
    let frame = (format.width, format.height);
    let motion = tl.motion(t.clip).cloned().unwrap_or_default();
    let where_at = |i: usize| {
        let q = &t.points[i];
        let local = t.from + tracking::clip_time(i as f64 / FPS, t.speed);
        tracking::to_frame(q.x, q.y, pic, frame, &motion.at(local.secs()))
    };
    if t.points.is_empty() {
        return Err("the track is empty".into());
    }
    let origin = where_at(0);
    // (timeline time, move in the frame), a key every 0.1 s, each the mean
    // of the good frames round it so the follower doesn't shake.
    let moves: Vec<(Time, [f32; 2])> = tracking::follow_shift(&t.points, FPS, 0.1, 2)
        .iter()
        .map(|(secs, _)| {
            let i = (secs * FPS).round() as usize;
            let near: Vec<[f32; 2]> = (i.saturating_sub(2)..=(i + 2).min(t.points.len() - 1)).filter(|j| !t.points[*j].lost).map(where_at).collect();
            let n = near.len().max(1) as f32;
            let p = [near.iter().map(|q| q[0]).sum::<f32>() / n, near.iter().map(|q| q[1]).sum::<f32>() / n];
            (start + t.from + tracking::clip_time(*secs, t.speed), if i == 0 { [0.0, 0.0] } else { [p[0] - origin[0], p[1] - origin[1]] })
        })
        .collect();
    let span_end = moves.last().map_or(start, |m| m.0);
    Ok(match f {
        Follower::Title(id) => {
            let x = tl.title(id).ok_or("that title has gone")?;
            let s = tl.title_start(x).ok_or("that title has gone")?;
            let m: Vec<(f64, [f32; 2])> = moves.iter().filter(|(at, _)| *at >= s && *at <= s + x.duration).map(|(at, d)| ((*at - s).secs(), *d)).collect();
            if m.is_empty() {
                return Err("that title isn't on screen while the point is tracked".into());
            }
            Follow::Title(id, m)
        }
        Follower::Clip(id) => {
            let (cs, clen) = span(project, id).ok_or("that clip has gone")?;
            let m: Vec<(Time, [f32; 2])> = moves.iter().filter(|(at, _)| *at >= cs && *at <= cs + clen).map(|(at, d)| (*at - cs, *d)).collect();
            if m.is_empty() {
                return Err("that clip isn't on screen while the point is tracked".into());
            }
            Follow::Clip(id, m)
        }
        Follower::NewTitle => {
            let at = start + t.from;
            let len = (span_end - at).max(Time::from_secs(0.5));
            // Just above the point, so the text doesn't cover it.
            let mut look = TitleLook { pos: [origin[0].clamp(0.0, 1.0), (origin[1] - 0.06).clamp(0.0, 1.0)], anchor: 2, ..Default::default() };
            let m: Vec<(f64, [f32; 2])> = moves.iter().map(|(t2, d)| ((*t2 - at).secs(), *d)).collect();
            tracking::follow_title(&mut look, &m);
            Follow::NewTitle { at, len, look }
        }
    })
}

/// A line of text on a dark strip at the top of the viewer, readable on
/// any picture.
fn banner(p: &egui::Painter, canvas: Rect, text: &str) {
    let g = p.layout_no_wrap(text.to_string(), FontId::proportional(14.0), Color32::WHITE);
    let r = Rect::from_center_size(canvas.center_top() + Vec2::new(0.0, 24.0), g.size() + Vec2::new(20.0, 10.0));
    p.rect_filled(r, 5.0, Color32::from_black_alpha(200));
    p.galley(r.min + Vec2::new(10.0, 5.0), g, Color32::WHITE);
}

impl App {
    /// Start: wait for a click on the point in the viewer.
    pub(crate) fn start_track_pick(&mut self, clip: ClipId) {
        if tracked_source(&self.project, clip).is_none() {
            self.status = "Only a video clip played forwards can be tracked.".into();
            return;
        }
        self.player.pause();
        self.trk.picking = Some(clip);
        self.trk.asking = false;
        self.selected = Some(clip);
        self.status = "Click the point to follow in the viewer (a corner, a letter, a detail). Esc to stop.".into();
    }

    /// The point under a viewer click, as shares of the clip's own picture.
    fn point_on_clip(&self, clip: ClipId, canvas: Rect, at: Pos2) -> Option<[f32; 2]> {
        let (c, half, angle, t) = self.motion_box(clip, canvas)?;
        let v = at - c;
        let (s, co) = (-angle).sin_cos();
        let local = Vec2::new(v.x * co - v.y * s, v.x * s + v.y * co);
        let (u, w) = (0.5 + local.x / (2.0 * half.x.max(1.0)), 0.5 + local.y / (2.0 * half.y.max(1.0)));
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&w) {
            return None;
        }
        let [cl, ct, cr, cb] = t.crop;
        let (mut u, mut w) = (cl + u * (1.0 - cl - cr), ct + w * (1.0 - ct - cb));
        if t.flip[0] {
            u = 1.0 - u;
        }
        if t.flip[1] {
            w = 1.0 - w;
        }
        Some([u, w])
    }

    fn begin_track(&mut self, clip: ClipId, at: [f32; 2], ctx: &egui::Context) {
        let (job, track) = match job_for(&self.project, clip, self.playhead, at) {
            Ok(j) => j,
            Err(e) => {
                self.status = format!("Can't track: {e}.");
                return;
            }
        };
        let (tx, rx) = channel();
        self.trk.cancel = Arc::new(AtomicBool::new(false));
        let (cancel, wake) = (self.trk.cancel.clone(), ctx.clone());
        std::thread::spawn(move || run(job, cancel, tx, move || wake.request_repaint()));
        self.trk.rx = Some(rx);
        self.trk.track = Some(track);
        self.status = "Following the point…".into();
    }

    /// Once a frame: take in new points, and open the question when done.
    pub(crate) fn collect_tracking(&mut self) {
        let Some(rx) = &self.trk.rx else { return };
        let mut finished = None;
        while let Ok(m) = rx.try_recv() {
            match m {
                Msg::Point(p) => {
                    if let Some(t) = self.trk.track.as_mut() {
                        t.points.push(p);
                    }
                }
                Msg::Done(r) => finished = Some(r),
            }
        }
        let Some(r) = finished else { return };
        self.trk.rx = None;
        match (r, self.trk.track.as_mut()) {
            (Ok(()), Some(t)) => {
                t.done = true;
                let lost = t.points.iter().filter(|p| p.lost).count();
                let secs = t.points.len() as f64 / FPS;
                self.status = if lost * 3 > t.points.len() {
                    format!("Followed the point for {secs:.1} s, but lost it a lot ({lost} frames): a sharper detail tracks better.")
                } else {
                    format!("Followed the point for {secs:.1} s. Pick what should follow it.")
                };
                self.trk.asking = true;
            }
            (Err(e), _) => {
                self.trk.track = None;
                self.status = format!("Tracking stopped: {e}");
            }
            _ => {}
        }
    }

    /// Over the viewer: the crosshair while picking, and the path.
    pub(crate) fn tracking_on_canvas(&mut self, ui: &mut egui::Ui, canvas: Rect) {
        if let Some(clip) = self.trk.picking {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.trk.picking = None;
                self.status = "Tracking: nothing picked.".into();
                return;
            }
            let r = ui.interact(canvas, egui::Id::new("track-pick"), Sense::click());
            let p = ui.painter().with_clip_rect(canvas);
            if let Some(pos) = r.hover_pos() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                let ok = self.point_on_clip(clip, canvas, pos).is_some();
                let c = if ok { Color32::from_rgb(80, 230, 120) } else { Color32::from_rgb(230, 80, 80) };
                p.circle_stroke(pos, 14.0, Stroke::new(1.5_f32, c));
                p.line_segment([pos - Vec2::new(22.0, 0.0), pos + Vec2::new(22.0, 0.0)], Stroke::new(1.0_f32, c));
                p.line_segment([pos - Vec2::new(0.0, 22.0), pos + Vec2::new(0.0, 22.0)], Stroke::new(1.0_f32, c));
            }
            banner(&p, canvas, "Click the point to follow (Esc to stop)");
            if r.clicked() {
                if let Some(at) = r.interact_pointer_pos().and_then(|pos| self.point_on_clip(clip, canvas, pos)) {
                    self.trk.picking = None;
                    self.begin_track(clip, at, ui.ctx());
                }
            }
            return;
        }
        let Some(t) = self.trk.track.as_ref() else { return };
        if self.trk.rx.is_some() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.trk.cancel.store(true, Relaxed);
        }
        let Some((c, half, angle, tr)) = self.motion_box(t.clip, canvas) else { return };
        let [cl, ct, cr, cb] = tr.crop;
        let to_screen = |q: &TrackPoint| {
            let (mut u, mut w) = (q.x, q.y);
            if tr.flip[0] {
                u = 1.0 - u;
            }
            if tr.flip[1] {
                w = 1.0 - w;
            }
            let (u, w) = ((u - cl) / (1.0 - cl - cr).max(0.01), (w - ct) / (1.0 - ct - cb).max(0.01));
            let v = Vec2::new((u - 0.5) * 2.0 * half.x, (w - 0.5) * 2.0 * half.y);
            let (s, co) = angle.sin_cos();
            c + Vec2::new(v.x * co - v.y * s, v.x * s + v.y * co)
        };
        let p = ui.painter().with_clip_rect(canvas);
        let line: Vec<Pos2> = t.points.iter().filter(|q| !q.lost).map(to_screen).collect();
        if line.len() > 1 {
            p.add(egui::Shape::line(line, Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(80, 230, 120, 180))));
        }
        // The point at the playhead.
        if let Some((start, _)) = span(&self.project, t.clip) {
            let i = (((self.playhead - start - t.from).secs() * t.speed * FPS).round()).max(0.0) as usize;
            if let Some(q) = t.points.get(i) {
                let at = to_screen(q);
                let col = if q.lost { Color32::from_rgb(230, 80, 80) } else { Color32::from_rgb(80, 230, 120) };
                p.circle_stroke(at, 10.0, Stroke::new(2.0_f32, col));
                p.circle_filled(at, 2.5, col);
            }
        }
        if self.trk.rx.is_some() {
            let secs = t.points.len() as f64 / FPS;
            banner(&p, canvas, &format!("Following… {secs:.1} s (Esc to stop)"));
        }
    }

    /// What is on screen while the track runs and can follow it.
    fn followers(&self, t: &Track) -> Vec<(Follower, String)> {
        let Some((start, _)) = span(&self.project, t.clip) else { return Vec::new() };
        let a = start + t.from;
        let b = a + tracking::clip_time(t.points.len() as f64 / FPS, t.speed);
        let overlaps = |s: Time, e: Time| s < b && e > a;
        let tl = &self.project.timeline;
        let mut out = Vec::new();
        for ti in tl.titles.iter().filter(|x| !x.is_caption) {
            if let Some(s) = tl.title_start(ti) {
                if overlaps(s, s + ti.duration) {
                    let text: String = ti.text.lines().next().unwrap_or("").chars().take(28).collect();
                    out.push((Follower::Title(ti.id), format!("Title \"{text}\"")));
                }
            }
        }
        for c in tl.connected.iter().filter(|c| c.id != t.clip && retrocut_core::timeline::is_picture_lane(c.lane)) {
            if let Some((s, len)) = span(&self.project, c.id) {
                if overlaps(s, s + len) {
                    out.push((Follower::Clip(c.id), format!("Clip \"{}\"", c.name)));
                }
            }
        }
        out.push((Follower::NewTitle, "A new title at the point".into()));
        out
    }

    /// The question once a track is done: what should follow it.
    pub(crate) fn tracking_window(&mut self, ctx: &egui::Context) {
        if !self.trk.asking {
            return;
        }
        let Some(t) = self.trk.track.clone() else {
            self.trk.asking = false;
            return;
        };
        let choices = self.followers(&t);
        let mut pick = None;
        let mut open = true;
        egui::Window::new("Make something follow it").collapsible(false).resizable(false).open(&mut open).anchor(Align2::RIGHT_TOP, Vec2::new(-20.0, 80.0)).show(ctx, |ui| {
            ui.label(format!("The point was followed for {:.1} s.", t.points.len() as f64 / FPS));
            ui.add_space(4.0);
            for (f, name) in &choices {
                if ui.button(name).clicked() {
                    pick = Some(*f);
                }
            }
            ui.add_space(4.0);
            ui.label(egui::RichText::new("It moves with the point as keyframes you can still change. The green line shows the path.").small().color(crate::DIM));
        });
        if let Some(f) = pick {
            self.follow_track(f);
            self.trk.asking = false;
        }
        if !open {
            self.trk.asking = false;
            self.trk.track = None;
        }
    }

    /// Make `f` follow the last track: one undo step.
    fn follow_track(&mut self, f: Follower) {
        let Some(t) = self.trk.track.clone().filter(|t| t.done) else { return };
        let plan = match plan_follow(&self.project, &t, f) {
            Ok(p) => p,
            Err(e) => {
                self.status = format!("Can't follow: {e}.");
                return;
            }
        };
        let keys = plan.keys();
        if let Some(made) = self.edit("Follows the tracked point", |tl| plan.apply(tl)) {
            match (f, made) {
                (Follower::Clip(id), _) => self.selected = Some(id),
                (_, Some(id)) => self.ti.selected = Some(id),
                _ => {}
            }
            self.status = match f {
                Follower::NewTitle => "A new title follows the point: double-click it to type.".into(),
                _ => format!("It follows the point now ({keys} keyframes)."),
            };
        }
    }
}
