//! The player: play, pause, and show a single frame while paused.

use crate::audio::{mix, AudioOut};
use crate::decode::{decode_video, fit, VideoJob, VideoReader};
use crate::plan::{Blend, Plan, VideoSeg, VideoSource};
use crate::PREVIEW_MAX;
use retrocut_core::Time;
use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const STARTUP_FRAMES: usize = 4;
const STARTUP_TIMEOUT: Duration = Duration::from_millis(350);

/// Called from worker threads when a new frame is ready, to wake the UI.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// A preview frame. `rgba` is empty when there is no picture at that time.
pub struct Frame {
    pub time: Time,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Frame {
    fn blank(time: Time) -> Frame {
        Frame { time, width: 0, height: 0, rgba: Vec::new() }
    }

    pub fn is_blank(&self) -> bool {
        self.rgba.is_empty()
    }
}

struct Session {
    start: Time,
    duration: Time,
    stop: Arc<AtomicBool>,
    frames: Receiver<Frame>,
    /// A decoded frame that isn't due yet.
    pending: Option<Frame>,
    primed: VecDeque<Frame>,
    requested: Instant,
    began: Option<Instant>,
}

struct Still {
    /// A segment with moved clips, already started at the wanted time.
    layered: Option<VideoSeg>,
    source: Option<VideoSource>,
    blend: Option<Blend>,
    /// Frame shape for transitions.
    canvas: (u32, u32),
    offset: Time,
    time: Time,
    fps: (u32, u32),
}

/// Bounded LRU cache of decoded preview frames for instant scrubbing & shuttle.
struct FrameCache {
    max_bytes: usize,
    used_bytes: usize,
    entries: VecDeque<(u64, u32, u32, Arc<Vec<u8>>)>,
}

impl FrameCache {
    fn new(max_mb: usize) -> Self {
        Self { max_bytes: max_mb.max(32) * 1024 * 1024, used_bytes: 0, entries: VecDeque::new() }
    }

    fn get(&mut self, key: u64, time: Time) -> Option<Frame> {
        let pos = self.entries.iter().position(|(k, ..)| *k == key)?;
        let entry = self.entries.remove(pos)?;
        let frame = Frame { time, width: entry.1, height: entry.2, rgba: (*entry.3).clone() };
        self.entries.push_back(entry);
        Some(frame)
    }

    fn insert(&mut self, key: u64, width: u32, height: u32, rgba: &[u8]) {
        if rgba.is_empty() || rgba.len() > self.max_bytes {
            return;
        }
        if let Some(pos) = self.entries.iter().position(|(k, ..)| *k == key) {
            if let Some(old) = self.entries.remove(pos) {
                self.used_bytes = self.used_bytes.saturating_sub(old.3.len());
            }
        }
        while self.used_bytes + rgba.len() > self.max_bytes {
            let Some(evicted) = self.entries.pop_front() else { break };
            self.used_bytes = self.used_bytes.saturating_sub(evicted.3.len());
        }
        self.used_bytes += rgba.len();
        self.entries.push_back((key, width, height, Arc::new(rgba.to_vec())));
    }
}

fn cache_key_at(src: &VideoSource, source_t: Time, canvas: (u32, u32)) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    src.path.hash(&mut h);
    // Quantize to ~1ms so slight float differences still hit the cache.
    (source_t.0 / 1_000).hash(&mut h);
    canvas.hash(&mut h);
    serde_json::to_string(&src.grade).unwrap_or_default().hash(&mut h);
    serde_json::to_string(&src.effects).unwrap_or_default().hash(&mut h);
    h.finish()
}

fn job_cache_key(job: &Still) -> Option<u64> {
    if job.layered.is_some() || job.blend.is_some() {
        return None;
    }
    let src = job.source.as_ref()?;
    if src.has_look() {
        return None;
    }
    Some(cache_key_at(src, src.source_in + job.offset, job.canvas))
}

/// Decodes single frames for the paused viewer. Only the newest request is
/// kept, so dragging the playhead never queues up stale work.
struct Scrubber {
    request: Arc<(Mutex<Option<Still>>, Condvar)>,
    result: Arc<Mutex<Option<Frame>>>,
    cache: Arc<Mutex<FrameCache>>,
    hits: Arc<AtomicUsize>,
    misses: Arc<AtomicUsize>,
}

impl Scrubber {
    fn new(wake: Wake) -> Scrubber {
        let rec_mb = crate::hw::system_profile().recommend().preview_cache_mb;
        let request = Arc::new((Mutex::new(None::<Still>), Condvar::new()));
        let result = Arc::new(Mutex::new(None));
        let cache = Arc::new(Mutex::new(FrameCache::new(rec_mb)));
        let hits = Arc::new(AtomicUsize::new(0));
        let misses = Arc::new(AtomicUsize::new(0));
        let (req, res, cache_bg, hits_bg, misses_bg) = (request.clone(), result.clone(), cache.clone(), hits.clone(), misses.clone());
        std::thread::spawn(move || {
            let mut stream: Option<VideoReader> = None;
            loop {
            let job = {
                let mut slot = req.0.lock().unwrap();
                loop {
                    match slot.take() {
                        Some(job) => break job,
                        None => slot = req.1.wait(slot).unwrap(),
                    }
                }
            };
            let key = job_cache_key(&job);
            if let Some(k) = key {
                if let Some(cached) = cache_bg.lock().unwrap().get(k, job.time) {
                    hits_bg.fetch_add(1, Relaxed);
                    *res.lock().unwrap() = Some(cached);
                    wake();
                    continue;
                }
            }
            misses_bg.fetch_add(1, Relaxed);
            let mut frame = Frame::blank(job.time);
            if let Some(seg) = &job.layered {
                let out = job.canvas;
                let one_frame = Time::from_frames(1, job.fps.0.max(1) as i64, job.fps.1.max(1) as i64).max(Time::from_secs(0.02));
                let _ = decode_video(
                    &VideoJob {
                        path: std::path::Path::new(""),
                        still: false,
                        source_time: Time::ZERO,
                        length: one_frame,
                        source_size: (0, 0),
                        out,
                        fps: job.fps,
                        blend: None,
                        grade: None, effects: &[],
                        layered: Some(seg),
                    },
                    |_, rgba| {
                        frame = Frame { time: job.time, width: out.0, height: out.1, rgba };
                        false
                    },
                );
            } else if job.source.is_some() || job.blend.is_some() {
                // In a transition the outgoing clip's time stays at the
                // transition's start; the offset moves through the blend.
                let blend = job.blend.clone().map(|mut b| {
                    b.skip += job.offset;
                    b
                });
                let out = if blend.is_some() { job.canvas } else { job.source.as_ref().unwrap().preview_size(job.canvas) };
                let burst = blend.is_none() && job.source.as_ref().is_some_and(|src| !src.still && key.is_some());
                if let (true, Some(src)) = (burst, job.source.as_ref()) {
                    let base_source_t = src.source_in + job.offset;
                    let can_stream = src.effects.iter().all(|e| !e.on)
                        && retrocut_media::background::parse(&src.path).is_none()
                        && src.path.exists();
                    if can_stream {
                        let grade_sig = src.grade.as_ref().and_then(|g| g.filter(out, "g"));
                        let step = Time::from_frames(1, job.fps.0.max(1) as i64, job.fps.1.max(1) as i64);
                        let reuse = stream.as_ref().is_some_and(|s| s.can_serve(&src.path, base_source_t, out, job.fps, &grade_sig));
                        if !reuse {
                            stream = VideoReader::open(&src.path, base_source_t, (src.width, src.height), out, job.fps, src.grade.as_ref()).ok();
                        }
                        if let Some(s) = stream.as_mut() {
                            while let Some((ft, rgba)) = s.next_frame() {
                                let k_ft = cache_key_at(src, ft, job.canvas);
                                cache_bg.lock().unwrap().insert(k_ft, out.0, out.1, &rgba);
                                if ft.0 + step.0 / 2 >= base_source_t.0 {
                                    frame = Frame { time: job.time, width: out.0, height: out.1, rgba };
                                    break;
                                }
                            }
                            // Read ahead 3 more frames into FrameCache while the pipe is hot.
                            for _ in 0..3 {
                                if req.0.lock().unwrap().is_some() {
                                    break;
                                }
                                if let Some((ft, rgba)) = s.next_frame() {
                                    let k_ft = cache_key_at(src, ft, job.canvas);
                                    cache_bg.lock().unwrap().insert(k_ft, out.0, out.1, &rgba);
                                } else {
                                    break;
                                }
                            }
                        }
                    }
                }
                if frame.is_blank() {
                    let burst_max: u64 = if burst { 12 } else { 1 };
                    let (path, still, source_time, source_size, grade, effects) = if let Some(src) = &job.source {
                        (
                            src.path.as_path(),
                            src.still,
                            if blend.is_some() { src.source_in } else { src.source_in + job.offset },
                            (src.width, src.height),
                            src.grade.as_ref(),
                            src.effects.as_slice(),
                        )
                    } else {
                        (std::path::Path::new(""), false, Time::ZERO, job.canvas, None, &[][..])
                    };
                    let _ = decode_video(
                        &VideoJob {
                            path,
                            still,
                            source_time,
                            length: Time::from_secs(if burst { 0.5 } else { 1.0 }),
                            source_size,
                            out,
                            fps: job.fps,
                            blend: blend.as_ref().map(|b| (job.source.as_ref(), b)),
                            grade,
                            effects,
                            layered: None,
                        },
                        |idx, rgba| {
                            if idx == 0 {
                                frame = Frame { time: job.time, width: out.0, height: out.1, rgba };
                            } else if let (true, Some(src)) = (burst, job.source.as_ref()) {
                                let dt = Time::from_frames(idx as i64, job.fps.0.max(1) as i64, job.fps.1.max(1) as i64);
                                let k_next = cache_key_at(src, source_time + dt, job.canvas);
                                cache_bg.lock().unwrap().insert(k_next, out.0, out.1, &rgba);
                            }
                            idx + 1 < burst_max
                        },
                    );
                }
            }
            if let Some(k) = key {
                if !frame.is_blank() {
                    cache_bg.lock().unwrap().insert(k, frame.width, frame.height, &frame.rgba);
                }
            }
            *res.lock().unwrap() = Some(frame);
            wake();
            }
        });
        Scrubber { request, result, cache, hits, misses }
    }

    fn ask(&self, job: Still) {
        *self.request.0.lock().unwrap() = Some(job);
        self.request.1.notify_one();
    }
}


/// How far ahead the next shots are started while one plays (see `play`).
const LOOKAHEAD_SECS: f64 = 2.5;
const LOOKAHEAD_SHOTS: usize = 2;
/// Frames a started-early shot may have ready before it waits its turn.
const LOOKAHEAD_FRAMES: usize = 8;

pub struct Player {
    audio: Option<AudioOut>,
    session: Option<Session>,
    scrubber: Scrubber,
    wake: Wake,
}

impl Player {
    pub fn new(wake: Wake) -> Player {
        Player { audio: AudioOut::open(), session: None, scrubber: Scrubber::new(wake.clone()), wake }
    }

    /// A player that never opens the sound device (for windowless runs and
    /// tests). Playing still moves the picture.
    pub fn silent(wake: Wake) -> Player {
        Player { audio: None, session: None, scrubber: Scrubber::new(wake.clone()), wake }
    }

    pub fn has_audio(&self) -> bool {
        self.audio.is_some()
    }

    /// The loudest left and right sample heard since the last call, 0.0 to
    /// 1.0, for the level meters. Silence when there is no sound device.
    pub fn take_peaks(&self) -> [f32; 2] {
        self.audio.as_ref().map_or([0.0; 2], |a| a.shared.take_peaks())
    }

    /// Sets the editor's speaker monitoring volume (0.0..=1.0) without
    /// changing the timeline mix or exported audio.
    pub fn set_monitor_volume(&self, gain: f32) {
        if let Some(a) = &self.audio {
            a.shared.monitor_gain.store(gain.clamp(0.0, 1.0).to_bits(), Relaxed);
        }
    }

    /// `(cached_frames, used_mb, cache_hits, cache_misses)`
    pub fn cache_stats(&self) -> (usize, usize, usize, usize) {
        let c = self.scrubber.cache.lock().unwrap();
        (
            c.entries.len(),
            c.used_bytes / (1024 * 1024),
            self.scrubber.hits.load(Relaxed),
            self.scrubber.misses.load(Relaxed),
        )
    }

    pub fn is_playing(&self) -> bool {
        self.session.is_some()
    }

    /// Start playing `plan` from time `from`.
    pub fn play(&mut self, plan: Plan, from: Time) {
        self.pause();
        let stop = Arc::new(AtomicBool::new(false));
        if let Some(audio) = &self.audio {
            {
                let mut ring = audio.shared.ring.lock().unwrap();
                ring.clear();
                audio.shared.played.store(0, Relaxed);
                audio.shared.priming.store(true, Relaxed);
                audio.shared.finished.store(false, Relaxed);
            }
            let (p, shared, rate, stop) = (plan.clone(), audio.shared.clone(), audio.rate, stop.clone());
            std::thread::spawn(move || mix(p, from, rate, shared, stop));
        }

        // Keep about a second ready across cuts, with a bounded RGBA queue and
        // one lookahead segment worker so cold-starting the next ffmpeg process
        // happens while the current segment is still playing.
        let rate = f64::from(plan.fps.0) / f64::from(plan.fps.1.max(1));
        let frames_ahead = ((rate * 0.75).ceil() as usize).clamp(16, 48);
        let (tx, frames) = sync_channel::<Frame>(frames_ahead);
        let (wake, stop_v) = (self.wake.clone(), stop.clone());
        let (segs, fps) = (plan.video.clone(), plan.fps);
        let canvas = (plan.size.0.max(2), plan.size.1.max(2));
        std::thread::spawn(move || {
            let active_segs: Vec<VideoSeg> = segs.into_iter().filter(|s| s.end > from).collect();
            // Shots started early, in order: (index, frames, worker).
            let mut ahead: std::collections::VecDeque<(usize, Receiver<Frame>, std::thread::JoinHandle<()>)> = Default::default();
            let spawn_seg = |seg: VideoSeg, stop_s: Arc<AtomicBool>, depth: usize| -> (Receiver<Frame>, std::thread::JoinHandle<()>) {
                let (stx, srx) = sync_channel::<Frame>(depth);
                let handle = std::thread::spawn(move || {
                    if stop_s.load(Relaxed) {
                        return;
                    }
                    let a = seg.start.max(from);
                    if seg.layered() {
                        // Moved clips on top: the whole frame drawn by ffmpeg.
                        let one = seg.from_offset(a - seg.start);
                        let _ = decode_video(
                            &VideoJob {
                                path: std::path::Path::new(""),
                                still: false,
                                source_time: Time::ZERO,
                                length: seg.end - a,
                                source_size: (0, 0),
                                out: canvas,
                                fps,
                                blend: None,
                                grade: None,
                                effects: &[],
                                layered: Some(&one),
                            },
                            |i, rgba| {
                                let time = a + Time::from_frames(i as i64, fps.0 as i64, fps.1 as i64);
                                if time >= seg.end || stop_s.load(Relaxed) {
                                    return false;
                                }
                                stx.send(Frame { time, width: canvas.0, height: canvas.1, rgba }).is_ok()
                            },
                        );
                        return;
                    }
                    if seg.source.is_none() && seg.blend.is_none() {
                        let _ = stx.send(Frame::blank(a));
                        return;
                    }
                    let blend = seg.blend.clone().map(|mut b| {
                        b.skip += a - seg.start;
                        b
                    });
                    let out = if blend.is_some() { canvas } else { seg.source.as_ref().unwrap().preview_size(canvas) };
                    let (path, still, source_time, source_size, grade, effects) = if let Some(src) = &seg.source {
                        (
                            src.path.as_path(),
                            src.still,
                            if blend.is_some() { src.source_in } else { src.source_in + (a - seg.start) },
                            (src.width, src.height),
                            src.grade.as_ref(),
                            src.effects.as_slice(),
                        )
                    } else {
                        (std::path::Path::new(""), false, Time::ZERO, canvas, None, &[][..])
                    };
                    let _ = decode_video(
                        &VideoJob {
                            path,
                            still,
                            source_time,
                            length: seg.end - a,
                            source_size,
                            out,
                            fps,
                            blend: blend.as_ref().map(|b| (seg.source.as_ref(), b)),
                            grade,
                            effects,
                            layered: None,
                        },
                        |i, rgba| {
                            let time = a + Time::from_frames(i as i64, fps.0 as i64, fps.1 as i64);
                            if time >= seg.end || stop_s.load(Relaxed) {
                                return false;
                            }
                            stx.send(Frame { time, width: out.0, height: out.1, rgba }).is_ok()
                        },
                    );
                });
                (srx, handle)
            };

            for (idx, seg) in active_segs.iter().enumerate() {
                if stop_v.load(Relaxed) {
                    return;
                }
                let (srx, handle) = match ahead.front() {
                    Some((i, ..)) if *i == idx => {
                        let (_, r, h) = ahead.pop_front().unwrap();
                        (r, h)
                    }
                    _ => spawn_seg(seg.clone(), stop_v.clone(), frames_ahead),
                };
                // Start the shots coming up while this one plays: about 2.5 s
                // of them, at most two, so quick cuts (1-3 s, as in a Top 10)
                // don't wait for ffmpeg to start and seek. Their queues are
                // short, so a waiting worker holds only a few frames.
                let mut queued: f64 = ahead.iter().filter_map(|(i, ..)| active_segs.get(*i)).map(|s| (s.end - s.start).secs()).sum();
                let mut next = idx + 1 + ahead.len();
                while ahead.len() < LOOKAHEAD_SHOTS && (ahead.is_empty() || queued < LOOKAHEAD_SECS) {
                    let Some(up) = active_segs.get(next) else { break };
                    let (r, h) = spawn_seg(up.clone(), stop_v.clone(), LOOKAHEAD_FRAMES);
                    ahead.push_back((next, r, h));
                    queued += (up.end - up.start).secs();
                    next += 1;
                }
                while let Ok(frame) = srx.recv() {
                    if stop_v.load(Relaxed) || tx.send(frame).is_err() {
                        let _ = handle.join();
                        return;
                    }
                    wake();
                }
                let _ = handle.join();
            }
        });

        self.session = Some(Session {
            start: from, duration: plan.duration, stop, frames, pending: None,
            primed: VecDeque::with_capacity(STARTUP_FRAMES), requested: Instant::now(), began: None,
        });
    }

    /// Stop playing. Returns where playback was.
    pub fn pause(&mut self) -> Option<Time> {
        let at = self.session.as_ref().map(|_| self.position());
        if let Some(s) = self.session.take() {
            s.stop.store(true, Relaxed);
            *self.scrubber.result.lock().unwrap() = None;
            if let Some(audio) = &self.audio {
                let mut ring = audio.shared.ring.lock().unwrap();
                ring.clear();
                audio.shared.priming.store(false, Relaxed);
            }
        }
        at
    }

    /// Where playback is now. The sound card's clock when there is one.
    pub fn position(&self) -> Time {
        let Some(s) = &self.session else { return Time::ZERO };
        let Some(began) = s.began else { return s.start };
        let elapsed = match &self.audio {
            Some(audio) => {
                let played = audio.shared.played.load(Relaxed) as f64 / audio.rate as f64;
                (played - audio.shared.latency_us.load(Relaxed) as f64 / 1e6).max(0.0)
            }
            None => began.elapsed().as_secs_f64(),
        };
        (s.start + Time::from_secs(elapsed)).min(s.duration)
    }

    /// True once playback has reached the end of the timeline.
    pub fn ended(&self) -> bool {
        let Some(s) = &self.session else { return false };
        if s.began.is_none() {
            return false;
        }
        match &self.audio {
            Some(audio) => audio.shared.finished.load(Relaxed) && audio.shared.ring.lock().unwrap().is_empty(),
            None => self.position() >= s.duration,
        }
    }

    /// While paused: ask for the frame at `time`. It arrives through
    /// [`Player::poll`] a moment later.
    pub fn show(&mut self, plan: &Plan, time: Time) {
        if self.session.is_some() {
            return;
        }
        // At the very end, show the last frame instead of nothing.
        let t = time.min(plan.duration - plan.frame()).max(Time::ZERO);
        let canvas = (plan.size.0.max(2), plan.size.1.max(2));
        let job = match plan.video_at(t) {
            Some(seg) => Still {
                layered: seg.layered().then(|| seg.from_offset(t - seg.start)),
                source: seg.source.clone(),
                blend: seg.blend.clone(),
                canvas,
                offset: t - seg.start,
                time,
                fps: plan.fps,
            },
            None => Still { layered: None, source: None, blend: None, canvas, offset: Time::ZERO, time, fps: plan.fps },
        };
        self.scrubber.ask(job);
    }

    fn start_when_ready(&mut self) {
        let Some(session) = self.session.as_mut().filter(|s| s.began.is_none()) else { return };
        let mut video_ready = false;
        while session.primed.len() < STARTUP_FRAMES {
            match session.frames.try_recv() {
                Ok(frame) => session.primed.push_back(frame),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    video_ready = true;
                    break;
                }
            }
        }
        video_ready |= session.primed.len() >= STARTUP_FRAMES;
        let audio_ready = self.audio.as_ref().is_none_or(|audio| {
            audio.shared.finished.load(Relaxed)
                || audio.shared.ring.lock().unwrap().len() >= audio.rate as usize / 5
        });
        if (video_ready && audio_ready) || session.requested.elapsed() >= STARTUP_TIMEOUT {
            session.began = Some(Instant::now());
            if let Some(audio) = &self.audio {
                audio.shared.priming.store(false, Relaxed);
            }
        }
    }

    /// The newest frame that should be on screen now, if it changed.
    pub fn poll(&mut self) -> Option<Frame> {
        self.start_when_ready();
        let now = self.position();
        let Some(s) = &mut self.session else {
            return self.scrubber.result.lock().unwrap().take();
        };
        s.began?;
        let mut due = None;
        loop {
            let next = match s.pending.take().or_else(|| s.primed.pop_front()) {
                Some(f) => f,
                None => match s.frames.try_recv() {
                    Ok(f) => f,
                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
                },
            };
            if next.time <= now {
                due = Some(next);
            } else {
                s.pending = Some(next);
                break;
            }
        }
        due
    }
}
