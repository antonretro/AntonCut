//! Sound output and the mixer.
//!
//! The mixer thread fills a small buffer; the sound card empties it. The
//! number of samples the sound card has taken is the playback clock.
//!
//! The same [`Mixer`] makes the export's sound track, so the preview and
//! the export sound the same: clip volume, fades, crossfades, track faders,
//! ducking and the master all happen here.

use crate::decode::AudioReader;
use crate::plan::{AudioSeg, Plan};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};
use retrocut_core::sound::db;
use retrocut_core::Time;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

pub(crate) struct Shared {
    /// Interleaved stereo samples waiting to be played.
    pub ring: Mutex<VecDeque<f32>>,
    /// Stereo frames the sound card has taken since playback started.
    pub played: AtomicU64,
    /// The mixer has queued everything up to the end of the timeline.
    pub finished: AtomicBool,
    /// Delay between handing samples over and hearing them, in microseconds.
    pub latency_us: AtomicU64,
    /// The loudest left and right sample sent to the speakers since the
    /// meter last read them, as `f32` bits. Positive floats sort the same
    /// as their bits, so `fetch_max` keeps the peak without a lock.
    pub peaks: [AtomicU32; 2],
    /// Editor speaker monitoring volume (0.0..=1.0 as `f32` bits). Scales
    /// playback output only; never affects the timeline mix or export.
    pub monitor_gain: AtomicU32,
}

impl Shared {
    /// The peaks since the last call (0.0 to 1.0, left and right), and start
    /// again from silence.
    pub fn take_peaks(&self) -> [f32; 2] {
        [0, 1].map(|c| f32::from_bits(self.peaks[c].swap(0, Relaxed)))
    }
}

pub(crate) struct AudioOut {
    _stream: cpal::Stream,
    pub rate: u32,
    pub shared: Arc<Shared>,
}

fn fill<T: SizedSample + FromSample<f32>>(data: &mut [T], channels: usize, shared: &Shared, info: &cpal::OutputCallbackInfo) {
    let ts = info.timestamp();
    if let Some(d) = ts.playback.duration_since(&ts.callback) {
        shared.latency_us.store(d.as_micros() as u64, Relaxed);
    }
    let mut ring = shared.ring.lock().unwrap();
    let mut frames = 0;
    // For the level meters: two compares a frame, nothing allocated.
    let (mut peak_l, mut peak_r) = (0f32, 0f32);
    let mon = f32::from_bits(shared.monitor_gain.load(Relaxed)).clamp(0.0, 1.0);
    for out in data.chunks_mut(channels) {
        if ring.len() < 2 {
            // Nothing queued: play silence and don't advance the clock, so
            // the picture waits for the sound.
            out.fill(T::EQUILIBRIUM);
            continue;
        }
        let (l, r) = (ring.pop_front().unwrap(), ring.pop_front().unwrap());
        frames += 1;
        peak_l = peak_l.max(l.abs());
        peak_r = peak_r.max(r.abs());
        let (ml, mr) = (l * mon, r * mon);
        match out {
            [mono] => *mono = T::from_sample((ml + mr) * 0.5),
            [a, b, rest @ ..] => {
                *a = T::from_sample(ml);
                *b = T::from_sample(mr);
                rest.fill(T::EQUILIBRIUM);
            }
            [] => {}
        }
    }
    shared.played.fetch_add(frames, Relaxed);
    if frames > 0 {
        // NaN never reaches here (the mixer clamps), and a positive float's
        // bits order like the float itself.
        shared.peaks[0].fetch_max(peak_l.min(1.0).to_bits(), Relaxed);
        shared.peaks[1].fetch_max(peak_r.min(1.0).to_bits(), Relaxed);
    }
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    shared: Arc<Shared>,
) -> Result<cpal::Stream, cpal::BuildStreamError> {
    let channels = config.channels as usize;
    device.build_output_stream(
        config,
        move |data: &mut [T], info: &cpal::OutputCallbackInfo| fill(data, channels, &shared, info),
        |e| eprintln!("audio output error: {e}"),
        None,
    )
}

impl AudioOut {
    /// Opens the default speakers. `None` if there is no usable device, in
    /// which case playback is silent and runs on the system clock.
    pub fn open() -> Option<AudioOut> {
        let device = cpal::default_host().default_output_device()?;
        let supported = device.default_output_config().ok()?;
        let config = supported.config();
        let shared = Arc::new(Shared {
            ring: Mutex::new(VecDeque::new()),
            played: AtomicU64::new(0),
            finished: AtomicBool::new(false),
            latency_us: AtomicU64::new(0),
            peaks: [AtomicU32::new(0), AtomicU32::new(0)],
            monitor_gain: AtomicU32::new(1.0_f32.to_bits()),
        });
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => build::<f32>(&device, &config, shared.clone()),
            cpal::SampleFormat::I16 => build::<i16>(&device, &config, shared.clone()),
            cpal::SampleFormat::U16 => build::<u16>(&device, &config, shared.clone()),
            _ => return None,
        }
        .ok()?;
        stream.play().ok()?;
        Some(AudioOut { _stream: stream, rate: config.sample_rate.0, shared })
    }
}

/// Mixes a plan's sound, block by block, from any point.
pub struct Mixer {
    segs: Vec<AudioSeg>,
    spans: Vec<(i64, i64)>,
    readers: Vec<Option<AudioReader>>,
    failed: Vec<bool>,
    rate: u32,
    master: f32,
    /// Ducking: level of the other sound (follows quickly), and the gain on
    /// ducked clips (moves smoothly).
    level: f32,
    duck: f32,
    duck_floor: f32,
    k: DuckRates,
    /// The next frame to mix.
    pos: i64,
}

struct DuckRates {
    level_up: f32,
    level_down: f32,
    gain_down: f32,
    gain_up: f32,
}

/// Other sound louder than this (about -38 dBFS) ducks the music.
const DUCK_THRESHOLD: f32 = 0.0125;

impl Mixer {
    /// A mixer for `plan` at `rate` frames a second, starting at `from`.
    pub fn new(plan: &Plan, from: Time, rate: u32) -> Mixer {
        let frames = |t: Time| (t.secs() * rate as f64).round() as i64;
        let coef = |secs: f32| 1.0 - (-1.0 / (secs * rate as f32)).exp();
        let segs = plan.audio.clone();
        Mixer {
            spans: segs.iter().map(|s| (frames(s.start), frames(s.end))).collect(),
            readers: segs.iter().map(|_| None).collect(),
            failed: vec![false; segs.len()],
            segs,
            rate,
            master: plan.mix.master_gain(),
            level: 0.0,
            duck: 1.0,
            duck_floor: db(-plan.mix.duck_db.clamp(0.0, 60.0)),
            k: DuckRates { level_up: coef(0.005), level_down: coef(0.15), gain_down: coef(0.12), gain_up: coef(0.3) },
            pos: frames(from),
        }
    }

    /// Mixes the next `n` stereo frames (interleaved).
    pub fn next_block(&mut self, n: usize) -> Vec<f32> {
        let (p, n64) = (self.pos, n as i64);
        let rate = self.rate;
        let mut main = vec![0f32; n * 2];
        let mut ducked = vec![0f32; n * 2];
        let mut any_ducked = false;
        for (i, seg) in self.segs.iter().enumerate() {
            let (s, e) = self.spans[i];
            let (a, b) = (p.max(s), (p + n64).min(e));
            if a >= b || self.failed[i] || seg.gain <= 0.0 {
                continue;
            }
            if self.readers[i].is_none() {
                let at = seg.source_in + Time::from_secs((a - s) as f64 / rate as f64);
                match AudioReader::open(&seg.path, at, rate, seg.effects.as_deref()) {
                    Ok(r) => self.readers[i] = Some(r),
                    Err(_) => self.failed[i] = true,
                }
            }
            if let Some(r) = &mut self.readers[i] {
                let at = |k: usize| Time::from_secs((a + k as i64) as f64 / rate as f64);
                let dst = if seg.duck { &mut ducked } else { &mut main };
                any_ducked |= seg.duck;
                r.add_into(&mut dst[(a - p) as usize * 2..(b - p) as usize * 2], |k| seg.gain(at(k)));
            }
            if b == e {
                self.readers[i] = None; // segment over: stop its ffmpeg
            }
        }
        for k in 0..n {
            let (l, r) = (main[2 * k], main[2 * k + 1]);
            // Ducking follows the other sound, so the music dips under a voice.
            let peak = l.abs().max(r.abs());
            let c = if peak > self.level { self.k.level_up } else { self.k.level_down };
            self.level += (peak - self.level) * c;
            if any_ducked || self.duck < 1.0 {
                let target = if self.level > DUCK_THRESHOLD { self.duck_floor } else { 1.0 };
                let c = if target < self.duck { self.k.gain_down } else { self.k.gain_up };
                self.duck += (target - self.duck) * c;
            }
            main[2 * k] = ((l + ducked[2 * k] * self.duck) * self.master).clamp(-1.0, 1.0);
            main[2 * k + 1] = ((r + ducked[2 * k + 1] * self.duck) * self.master).clamp(-1.0, 1.0);
        }
        self.pos += n64;
        main
    }
}

/// Mixes every audio segment from `from` to the end of the timeline and
/// queues it for the sound card, about half a second ahead.
pub(crate) fn mix(plan: Plan, from: Time, rate: u32, shared: Arc<Shared>, stop: Arc<AtomicBool>) {
    let total = (plan.duration.secs() * rate as f64).round() as i64;
    let mut mixer = Mixer::new(&plan, from, rate);
    let mut p = (from.secs() * rate as f64).round() as i64;
    const BLOCK: i64 = 2048;
    while p < total {
        let n = (total - p).min(BLOCK);
        let buf = mixer.next_block(n as usize);
        loop {
            // `stop` is checked while holding the lock, so a stopped mixer
            // can never add to a buffer the next playback has cleared.
            let mut ring = shared.ring.lock().unwrap();
            if stop.load(Relaxed) {
                return;
            }
            if ring.len() < rate as usize {
                ring.extend(buf.iter());
                break;
            }
            drop(ring);
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        p += n;
    }
    let _ring = shared.ring.lock().unwrap();
    if !stop.load(Relaxed) {
        shared.finished.store(true, Relaxed);
    }
}

/// Mixes the whole timeline as fast as possible, handing each block of
/// interleaved stereo f32 samples to `out`. Stops early when `out` returns
/// false. Used by the export and the loudness measurement.
pub fn mix_all(plan: &Plan, rate: u32, mut out: impl FnMut(&[f32], f64) -> bool) {
    let total = (plan.duration.secs() * rate as f64).round() as i64;
    let mut mixer = Mixer::new(plan, Time::ZERO, rate);
    let mut p = 0;
    while p < total {
        let n = (total - p).min(8192);
        let buf = mixer.next_block(n as usize);
        p += n;
        if !out(&buf, p as f64 / total.max(1) as f64) {
            return;
        }
    }
}
