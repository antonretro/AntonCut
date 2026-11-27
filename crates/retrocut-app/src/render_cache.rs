//! Render cache: shots with real work in them (blur, bokeh, a 4:3 game on
//! blur, tilt-shift, clips layered on top, transitions) are rendered once in
//! the background, at preview size, and the preview then plays the finished
//! shot instead of building it live. Each is named by a fingerprint of all
//! that goes into it, so changing a shot renders it again; the cache folder
//! is bounded like the rest of AntonCut's cache (oldest files go first).
//!
//! Work starts only while nothing is playing, one shot at a time, so it
//! never competes with playback. Exports never use it.

use crate::App;
use retrocut_playback::{Plan, VideoSeg, VideoSource};
use retrocut_core::Time;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

/// Shots shorter than this are left alone (not worth a file).
const MIN_SECS: f64 = 0.4;

/// Part of every cached shot's name: raise it whenever the way shots are
/// drawn changes (a fix in the filters), so old renderings aren't played.
/// 2: opacity hold keyframes and overlays hidden from a segment's start.
/// 3: slow moves on still pictures drawn exactly (`still_motion`).
const RENDER_REV: u32 = 3;

struct Job {
    seg: VideoSeg,
    size: (u32, u32),
    fps: (u32, u32),
    out: PathBuf,
}

pub(crate) struct State {
    tx: Sender<Job>,
    done: Receiver<PathBuf>,
    asked: HashSet<PathBuf>,
    /// Whether each rendering is on disk, as last seen (and when): looking
    /// for every heavy shot's file on each change took 86 ms in a big project.
    on_disk: std::sync::Mutex<std::collections::HashMap<PathBuf, (bool, std::time::Instant)>>,
    scanned_rev: Option<u64>,
    /// Set while playing: the worker waits.
    pub playing: Arc<AtomicBool>,
}

impl Default for State {
    fn default() -> Self {
        let (tx, rx) = channel::<Job>();
        let (done_tx, done) = channel();
        let playing = Arc::new(AtomicBool::new(false));
        let busy = playing.clone();
        std::thread::spawn(move || {
            for job in rx {
                while busy.load(Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(300));
                }
                if job.out.is_file() {
                    continue;
                }
                if let Some(dir) = job.out.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let len = job.seg.end - job.seg.start;
                let plan = Plan {
                    video: vec![job.seg],
                    avatars: Default::default(),
                    audio: Vec::new(),
                    duration: len,
                    fps: job.fps,
                    size: job.size,
                    mix: Default::default(),
                };
                let export = retrocut_playback::export::ExportJob {
                    plan,
                    size: job.size,
                    backdrop: None,
                    captions: None,
                    overlay_from: Time::ZERO,
                    out: job.out.clone(),
                    encoder: retrocut_playback::export::Encoder::X264,
                };
                if retrocut_playback::export::export(&export, |_, _| true).is_ok() {
                    let _ = done_tx.send(job.out);
                }
            }
        });
        State { tx, done, asked: HashSet::new(), on_disk: Default::default(), scanned_rev: None, playing }
    }
}

/// How long an answer about a file is trusted (the cache may be trimmed).
const KEEP: std::time::Duration = std::time::Duration::from_secs(120);

impl State {
    fn is_rendered(&self, path: &PathBuf) -> bool {
        let mut known = self.on_disk.lock().unwrap();
        if let Some((there, at)) = known.get(path) {
            if at.elapsed() < KEEP {
                return *there;
            }
        }
        let there = path.is_file();
        known.insert(path.clone(), (there, std::time::Instant::now()));
        there
    }
}

/// Whether a shot has work worth caching: effects (not just speed), a
/// look, a transition, or clips on top of it.
fn heavy(seg: &VideoSeg) -> bool {
    let busy = |s: &VideoSource| s.grade.is_some() || s.effects.iter().any(|e| e.on && e.kind != "speed");
    (seg.end - seg.start).secs() >= MIN_SECS && (seg.layered() || seg.blend.is_some() || seg.source.as_ref().is_some_and(busy))
}

/// Where a shot's rendering goes: named by everything that goes into it
/// (where it sits on the timeline doesn't count).
fn cache_path(seg: &VideoSeg, size: (u32, u32), fps: (u32, u32)) -> PathBuf {
    let mut one = seg.clone();
    one.end = seg.end - seg.start;
    one.start = Time::ZERO;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!("{RENDER_REV}|{one:?}|{size:?}|{fps:?}").hash(&mut h);
    retrocut_media::cache::root_dir().join("render").join(format!("{:016x}.mp4", h.finish()))
}

impl App {
    /// The preview plan with every cached shot swapped for its rendering.
    pub(crate) fn use_render_cache(&self, plan: &mut Plan) {
        for seg in plan.video.iter_mut() {
            if !heavy(seg) {
                continue;
            }
            let path = cache_path(seg, plan.size, plan.fps);
            if self.render_cache.is_rendered(&path) {
                *seg = VideoSeg {
                    start: seg.start,
                    end: seg.end,
                    source: Some(VideoSource { path, source_in: Time::ZERO, still: false, width: plan.size.0, height: plan.size.1, grade: None, effects: Vec::new() }),
                    blend: None,
                    overlays: Vec::new(),
                    blur_behind: false,
                };
            }
        }
    }

    /// Once a frame: note finished renderings (the preview picks them up),
    /// and when the timeline has changed, queue the heavy shots not cached.
    pub(crate) fn tend_render_cache(&mut self) {
        self.render_cache.playing.store(self.player.is_playing(), Relaxed);
        let mut ready = 0;
        while let Ok(path) = self.render_cache.done.try_recv() {
            self.render_cache.on_disk.lock().unwrap().insert(path, (true, std::time::Instant::now()));
            ready += 1;
        }
        if ready > 0 {
            self.rev += 1;
        }
        if self.render_cache.scanned_rev == Some(self.rev) || self.player.is_playing() {
            return;
        }
        self.render_cache.scanned_rev = Some(self.rev);
        let plan = {
            let _s = crate::perf::span("rc: plan");
            self.preview_plan_raw()
        };
        let _s = crate::perf::span("rc: names+files");
        // Nearest the playhead first.
        let mut segs: Vec<&VideoSeg> = plan.video.iter().filter(|s| heavy(s)).collect();
        let at = self.playhead;
        let key = |s: &VideoSeg| if s.end <= at { 1e9 + (at - s.end).secs() } else { (s.start - at).secs().abs() };
        segs.sort_by(|a, b| key(a).total_cmp(&key(b)));
        for seg in segs {
            let out = cache_path(seg, plan.size, plan.fps);
            if self.render_cache.asked.contains(&out) || self.render_cache.is_rendered(&out) {
                continue;
            }
            if !self.render_cache.asked.insert(out.clone()) {
                continue;
            }
            let _ = self.render_cache.tx.send(Job { seg: seg.clone(), size: plan.size, fps: plan.fps, out });
        }
    }
}
