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
    /// Holds audio while the player primes the preview buffer.
    pub priming: AtomicBool,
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
    if shared.priming.load(Relaxed) {
        data.fill(T::EQUILIBRIUM);
        return;
    }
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
            priming: AtomicBool::new(false),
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
    /// Readers of clips that have ended, kept for a later clip of the same
    /// recording (a voiceover cut into many pieces plays without a stall at
    /// every piece).
    spare: Vec<AudioReader>,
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
            spare: Vec::new(),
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
                // A reader of the same recording a little way back carries on.
                let near = self.spare.iter().position(|r| {
                    r.path == seg.path && r.effects.as_deref() == seg.effects.as_deref() && r.position() <= at && (at - r.position()).secs() < 20.0
                });
                if let Some(k) = near {
                    let mut r = self.spare.swap_remove(k);
                    if r.skip_to(at) {
                        self.readers[i] = Some(r);
                    }
                }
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
                // Segment over: keep its reader for a later piece of the same file.
                if let Some(r) = self.readers[i].take() {
                    self.spare.push(r);
                    if self.spare.len() > 6 {
                        self.spare.remove(0); // stops the oldest ffmpeg
                    }
                }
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

/// AntonCut's start-up tune at `rate` Hz (interleaved `[L, R, ...]`): the
/// AntonSuite tune every app in the suite plays, ending on AntonCut's own note.
pub fn synth_y2k_startup_song(rate: u32) -> Vec<f32> {
    anton_sound::startup_jingle(rate, anton_sound::App::Cut)
}

/// Plays the start-up tune on a background thread, without waiting for it,
/// at `gain` (1.0 is the tune as made; 0.0 plays nothing).
pub fn play_startup_jingle(gain: f32) {
    if gain <= 0.0 {
        return;
    }
    std::thread::spawn(move || {
        let Some(out) = AudioOut::open() else { return };
        let mut samples = synth_y2k_startup_song(out.rate);
        samples.iter_mut().for_each(|v| *v *= gain.min(1.0));
        if let Ok(mut ring) = out.shared.ring.lock() {
            ring.extend(samples);
        }
        // Keep the sound card open until the tune's tail has faded.
        std::thread::sleep(std::time::Duration::from_secs_f32(anton_sound::SECONDS + 0.2));
        drop(out);
    });
}

/// Available synthesized Y2K / retro video essay sound effects: `(id, display_name)`.
pub const RETRO_SFX: &[(&str, &str)] = &[
    ("whoosh", "SFX - Fast Whoosh"),
    ("joycon", "SFX - Switch Click"),
    ("coin", "SFX - 16-Bit Coin"),
    ("powerup", "SFX - Y2K Chime"),
    ("shutter", "SFX - Camera Shutter"),
    ("bassdrop", "SFX - Sub Bass Drop"),
    ("record_scratch", "SFX - Vinyl Scratch"),
    ("xp_ding", "SFX - XP Chord Ding"),
];

/// Deterministic fast noise for percussion / whoosh / shutter textures.
fn sfx_noise(i: usize) -> f32 {
    let mut x = (i as u32).wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    x = ((x >> ((x >> 28).wrapping_add(4))) ^ x).wrapping_mul(277_803_737);
    let u = (x >> 22) ^ x;
    (u as f32 / u32::MAX as f32) * 2.0 - 1.0
}

/// Synthesizes one of the `RETRO_SFX` effects as interleaved stereo `f32` PCM at `rate` Hz.
pub fn synth_retro_sfx(kind: &str, rate: u32) -> Vec<f32> {
    let dur = match kind {
        "joycon" | "shutter" => 0.24,
        "whoosh" | "coin" | "record_scratch" => 0.45,
        "xp_ding" => 0.65,
        "powerup" => 0.78,
        "bassdrop" => 0.95,
        _ => 0.45,
    };
    let frames = ((dur * rate as f32).round() as usize).max(1);
    let mut out = vec![0.0_f32; frames * 2];
    let tau = std::f32::consts::TAU;
    let mut phase = 0.0_f32;
    let mut lp = 0.0_f32;

    for i in 0..frames {
        let t = i as f32 / rate as f32;
        let (mut l, mut r) = (0.0_f32, 0.0_f32);
        match kind {
            "whoosh" => {
                let p = t / dur;
                let bell = (std::f32::consts::PI * p).sin().powf(1.4);
                let cutoff = 0.02 + 0.35 * bell;
                let n = sfx_noise(i);
                lp += cutoff * (n - lp);
                let sub = (tau * (180.0 - 110.0 * p) * t).sin() * (-t * 6.0).exp() * 0.25;
                let sig = (lp * 2.1 * bell + sub).tanh() * 0.85;
                l = sig * (1.0 - 0.12 * p);
                r = sig * (0.88 + 0.12 * p);
            }
            "joycon" => {
                // Iconic two-stage wooden/plastic snap click at 0ms and 68ms
                for &(at, pitch) in &[(0.002_f32, 920.0_f32), (0.070_f32, 1340.0_f32)] {
                    if t >= at {
                        let dt = t - at;
                        let snap = (tau * pitch * dt * (-dt * 12.0).exp()).sin() * (-dt * 85.0).exp();
                        let tick = sfx_noise(i + 17) * (-dt * 140.0).exp() * 0.45;
                        let s = (snap * 0.75 + tick) * 0.9;
                        l += s;
                        r += s * 0.95;
                    }
                }
            }
            "coin" => {
                // B5 (987.77 Hz) for 0..85ms then E6 (1318.51 Hz) sparkling square+sine
                let (freq, dt, decay) = if t < 0.085 {
                    (987.77_f32, t, 8.0_f32)
                } else {
                    (1318.51_f32, t - 0.085, 9.5_f32)
                };
                let fund = (tau * freq * dt).sin();
                let harm = (tau * freq * 3.0 * dt).sin() * 0.22 + (tau * freq * 5.0 * dt).sin() * 0.08;
                let env = (dt * 240.0).min(1.0) * (-dt * decay).exp();
                let sig = (fund + harm) * env * 0.65;
                l = sig;
                r = sig;
            }
            "powerup" => {
                // Rising Y2K glass shimmer arpeggio: C5, E5, G5, B5, D6, G6
                let notes = [523.25_f32, 659.25, 783.99, 987.77, 1174.66, 1567.98];
                for (ni, &freq) in notes.iter().enumerate() {
                    let at = ni as f32 * 0.068;
                    if t >= at {
                        let dt = t - at;
                        let env = (dt * 140.0).min(1.0) * (-dt * 5.2).exp();
                        let fm = (tau * freq * 2.0 * dt).sin() * 1.1 * (-dt * 12.0).exp();
                        let tone = (tau * freq * dt + fm).sin() * env * 0.34;
                        let pan = (ni as f32 / (notes.len() - 1) as f32) * 2.0 - 1.0;
                        l += tone * (1.0 - pan * 0.25);
                        r += tone * (1.0 + pan * 0.25);
                    }
                }
            }
            "shutter" => {
                for &(at, freq) in &[(0.001_f32, 1650.0_f32), (0.058_f32, 1150.0_f32)] {
                    if t >= at {
                        let dt = t - at;
                        let click = sfx_noise(i * 3 + 5) * (-dt * 180.0).exp() * 0.7;
                        let body = (tau * freq * dt).sin() * (-dt * 95.0).exp() * 0.45;
                        l += click + body;
                        r += click * 0.9 + body;
                    }
                }
            }
            "bassdrop" => {
                let p = (t / dur).clamp(0.0, 1.0);
                let freq = 38.0 + 98.0 * (-t * 7.5).exp();
                phase += tau * freq / rate as f32;
                let sub = phase.sin();
                let click = (tau * 220.0 * t).sin() * (-t * 60.0).exp() * 0.35;
                let env = (t * 250.0).min(1.0) * (1.0 - p).powf(0.8);
                let sig = ((sub * 1.3 + click) * env).tanh() * 0.9;
                l = sig;
                r = sig;
            }
            "record_scratch" => {
                let chirp = (t * 26.0).sin();
                let freq = 420.0 + 980.0 * chirp.abs();
                phase += tau * freq / rate as f32 * if chirp >= 0.0 { 1.0 } else { -0.85 };
                let grit = sfx_noise(i) * 0.14;
                let env = (t * 100.0).min(1.0) * ((dur - t) * 14.0).clamp(0.0, 1.0);
                let sig = (phase.sin() * 0.65 + (phase * 2.0).sin() * 0.25 + grit) * env;
                l = sig;
                r = sig;
            }
            _ => {
                // Warm glassy XP chord ding: Eb5 + G5 + Bb5
                let chord = [(622.25_f32, 0.36_f32), (783.99, 0.30), (932.33, 0.28)];
                for (ci, &(freq, amp)) in chord.iter().enumerate() {
                    let at = ci as f32 * 0.025;
                    if t >= at {
                        let dt = t - at;
                        let env = (dt * 160.0).min(1.0) * (-dt * 5.0).exp();
                        let fm = (tau * freq * 3.0 * dt).sin() * 0.55 * (-dt * 14.0).exp();
                        let sig = (tau * freq * dt + fm).sin() * amp * env;
                        l += sig * (1.0 - (ci as f32 - 1.0) * 0.15);
                        r += sig * (1.0 + (ci as f32 - 1.0) * 0.15);
                    }
                }
            }
        }
        out[2 * i] = (l * 0.9).tanh();
        out[2 * i + 1] = (r * 0.9).tanh();
    }
    out
}

fn write_stereo_wav(path: &std::path::Path, rate: u32, samples: &[f32]) -> std::io::Result<()> {
    let data_bytes = (samples.len() * 2) as u32;
    let mut bytes = Vec::with_capacity(44 + data_bytes as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes()); // PCM
    bytes.extend_from_slice(&2u16.to_le_bytes()); // stereo
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * 4).to_le_bytes());
    bytes.extend_from_slice(&4u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        let q = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        bytes.extend_from_slice(&q.to_le_bytes());
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(path, bytes)
}

/// Synthesizes one of the `RETRO_SFX` effects and writes it as a 48 kHz 16-bit stereo WAV file.
pub fn write_retro_sfx_wav(kind: &str, path: &std::path::Path) -> std::io::Result<()> {
    let rate = 48_000u32;
    let samples = synth_retro_sfx(kind, rate);
    write_stereo_wav(path, rate, &samples)
}

/// Writes the Y2K startup song as a 16-bit stereo WAV file at `path`.
pub fn write_startup_jingle_wav(path: &std::path::Path) -> std::io::Result<()> {
    let rate = 48_000u32;
    let samples = synth_y2k_startup_song(rate);
    write_stereo_wav(path, rate, &samples)
}

/// Non-blocking one-shot retro UI/assistant chime using `cpal` on a background thread.
pub fn play_retro_chime(kind: &str, volume: f32) {
    let kind = kind.to_string();
    let vol = volume.clamp(0.0, 1.0) * 0.35;
    if vol <= 0.001 {
        return;
    }
    std::thread::spawn(move || {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let host = cpal::default_host();
        let Some(dev) = host.default_output_device() else { return };
        let Ok(cfg) = dev.default_output_config() else { return };
        let rate = cfg.sample_rate().0;
        let channels = cfg.channels() as usize;
        let samples = synth_retro_sfx(&kind, rate);
        let frames = samples.len() / 2;
        let mut cursor = 0usize;
        let stream = dev.build_output_stream(
            &cfg.into(),
            move |data: &mut [f32], _| {
                for frame in data.chunks_mut(channels) {
                    if cursor < frames {
                        let l = samples[cursor * 2] * vol;
                        let r = samples[cursor * 2 + 1] * vol;
                        if channels >= 2 {
                            frame[0] = l;
                            frame[1] = r;
                            for ch in &mut frame[2..] {
                                *ch = (l + r) * 0.5;
                            }
                        } else if channels == 1 {
                            frame[0] = (l + r) * 0.5;
                        }
                        cursor += 1;
                    } else {
                        for ch in frame {
                            *ch = 0.0;
                        }
                    }
                }
            },
            |_| {},
            None,
        );
        if let Ok(stream) = stream {
            let _ = stream.play();
            let ms = ((frames as f64 / rate as f64) * 1000.0) as u64 + 80;
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
    });
}
