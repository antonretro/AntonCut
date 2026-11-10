//! The player: play, pause, and show a single frame while paused.

use crate::audio::{mix, AudioOut};
use crate::decode::{decode_video, fit, VideoJob};
use crate::plan::{Blend, Plan, VideoSeg, VideoSource};
use crate::PREVIEW_MAX;
use retrocut_core::Time;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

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
    began: Instant,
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

/// Decodes single frames for the paused viewer. Only the newest request is
/// kept, so dragging the playhead never queues up stale work.
struct Scrubber {
    request: Arc<(Mutex<Option<Still>>, Condvar)>,
    result: Arc<Mutex<Option<Frame>>>,
}

impl Scrubber {
    fn new(wake: Wake) -> Scrubber {
        let request = Arc::new((Mutex::new(None::<Still>), Condvar::new()));
        let result = Arc::new(Mutex::new(None));
        let (req, res) = (request.clone(), result.clone());
        std::thread::spawn(move || loop {
            let job = {
                let mut slot = req.0.lock().unwrap();
                loop {
                    match slot.take() {
                        Some(job) => break job,
                        None => slot = req.1.wait(slot).unwrap(),
                    }
                }
            };
            let mut frame = Frame::blank(job.time);
            if let Some(seg) = &job.layered {
                let out = job.canvas;
                let _ = decode_video(
                    &VideoJob {
                        path: std::path::Path::new(""),
                        still: false,
                        source_time: Time::ZERO,
                        length: Time::from_secs(0.5),
                        source_size: (0, 0),
                        out,
                        fps: job.fps,
                        blend: None,
                        grade: None,
                        layered: Some(seg),
                    },
                    |_, rgba| {
                        frame = Frame { time: job.time, width: out.0, height: out.1, rgba };
                        false
                    },
                );
            } else if let Some(src) = &job.source {
                // In a transition the outgoing clip's time stays at the
                // transition's start; the offset moves through the blend.
                let blend = job.blend.clone().map(|mut b| {
                    b.skip += job.offset;
                    b
                });
                let out = if blend.is_some() { job.canvas } else { src.preview_size(job.canvas) };
                let _ = decode_video(
                    &VideoJob {
                        path: &src.path,
                        still: src.still,
                        source_time: if blend.is_some() { src.source_in } else { src.source_in + job.offset },
                        length: Time::from_secs(1.0),
                        source_size: (src.width, src.height),
                        out,
                        fps: job.fps,
                        blend: blend.as_ref().map(|b| (src, b)),
                        grade: src.grade.as_ref(),
                        layered: None,
                    },
                    |_, rgba| {
                        frame = Frame { time: job.time, width: out.0, height: out.1, rgba };
                        false // one frame is enough
                    },
                );
            }
            *res.lock().unwrap() = Some(frame);
            wake();
        });
        Scrubber { request, result }
    }

    fn ask(&self, job: Still) {
        *self.request.0.lock().unwrap() = Some(job);
        self.request.1.notify_one();
    }
}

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

    pub fn has_audio(&self) -> bool {
        self.audio.is_some()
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
                audio.shared.finished.store(false, Relaxed);
            }
            let (p, shared, rate, stop) = (plan.clone(), audio.shared.clone(), audio.rate, stop.clone());
            std::thread::spawn(move || mix(p, from, rate, shared, stop));
        }

        // The decoder runs up to 12 frames ahead, which covers the short
        // pause while ffmpeg starts on the next clip at a cut.
        let (tx, frames) = sync_channel::<Frame>(12);
        let (wake, stop_v) = (self.wake.clone(), stop.clone());
        let (segs, fps) = (plan.video.clone(), plan.fps);
        let canvas = fit(plan.size.0, plan.size.1, PREVIEW_MAX);
        std::thread::spawn(move || {
            for seg in segs {
                if seg.end <= from {
                    continue;
                }
                let a = seg.start.max(from);
                if !seg.overlays.is_empty() {
                    // Moved clips on top: the whole frame drawn by ffmpeg.
                    let one = seg.from_offset(a - seg.start);
                    let mut gone = false;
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
                            layered: Some(&one),
                        },
                        |i, rgba| {
                            let time = a + Time::from_frames(i as i64, fps.0 as i64, fps.1 as i64);
                            if time >= seg.end || stop_v.load(Relaxed) {
                                return false;
                            }
                            gone = tx.send(Frame { time, width: canvas.0, height: canvas.1, rgba }).is_err();
                            wake();
                            !gone
                        },
                    );
                    if gone || stop_v.load(Relaxed) {
                        return;
                    }
                    continue;
                }
                let Some(src) = &seg.source else {
                    if tx.send(Frame::blank(a)).is_err() {
                        return;
                    }
                    wake();
                    continue;
                };
                let blend = seg.blend.clone().map(|mut b| {
                    b.skip += a - seg.start;
                    b
                });
                let out = if blend.is_some() { canvas } else { src.preview_size(canvas) };
                let mut gone = false;
                let _ = decode_video(
                    &VideoJob {
                        path: &src.path,
                        still: src.still,
                        source_time: if blend.is_some() { src.source_in } else { src.source_in + (a - seg.start) },
                        length: seg.end - a,
                        source_size: (src.width, src.height),
                        out,
                        fps,
                        blend: blend.as_ref().map(|b| (src, b)),
                        grade: src.grade.as_ref(),
                        layered: None,
                    },
                    |i, rgba| {
                        let time = a + Time::from_frames(i as i64, fps.0 as i64, fps.1 as i64);
                        if time >= seg.end || stop_v.load(Relaxed) {
                            return false;
                        }
                        // Blocks while the UI has enough frames; fails once
                        // playback has been stopped.
                        gone = tx.send(Frame { time, width: out.0, height: out.1, rgba }).is_err();
                        wake();
                        !gone
                    },
                );
                if gone || stop_v.load(Relaxed) {
                    return;
                }
            }
        });

        self.session = Some(Session { start: from, duration: plan.duration, stop, frames, pending: None, began: Instant::now() });
    }

    /// Stop playing. Returns where playback was.
    pub fn pause(&mut self) -> Option<Time> {
        let at = self.session.as_ref().map(|_| self.position());
        if let Some(s) = self.session.take() {
            s.stop.store(true, Relaxed);
            if let Some(audio) = &self.audio {
                audio.shared.ring.lock().unwrap().clear();
            }
        }
        at
    }

    /// Where playback is now. The sound card's clock when there is one.
    pub fn position(&self) -> Time {
        let Some(s) = &self.session else { return Time::ZERO };
        let elapsed = match &self.audio {
            Some(audio) => {
                let played = audio.shared.played.load(Relaxed) as f64 / audio.rate as f64;
                (played - audio.shared.latency_us.load(Relaxed) as f64 / 1e6).max(0.0)
            }
            None => s.began.elapsed().as_secs_f64(),
        };
        (s.start + Time::from_secs(elapsed)).min(s.duration)
    }

    /// True once playback has reached the end of the timeline.
    pub fn ended(&self) -> bool {
        let Some(s) = &self.session else { return false };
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
        let canvas = fit(plan.size.0, plan.size.1, PREVIEW_MAX);
        let job = match plan.video_at(t) {
            Some(seg) => Still {
                layered: (!seg.overlays.is_empty()).then(|| seg.from_offset(t - seg.start)),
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

    /// The newest frame that should be on screen now, if it changed.
    pub fn poll(&mut self) -> Option<Frame> {
        let now = self.position();
        let Some(s) = &mut self.session else {
            return self.scrubber.result.lock().unwrap().take();
        };
        let mut due = None;
        loop {
            let next = match s.pending.take() {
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
