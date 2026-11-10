//! Sound output and the mixer.
//!
//! The mixer thread fills a small buffer; the sound card empties it. The
//! number of samples the sound card has taken is the playback clock.

use crate::decode::AudioReader;
use crate::plan::AudioSeg;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};
use retrocut_core::Time;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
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
    for out in data.chunks_mut(channels) {
        if ring.len() < 2 {
            // Nothing queued: play silence and don't advance the clock, so
            // the picture waits for the sound.
            out.fill(T::EQUILIBRIUM);
            continue;
        }
        let (l, r) = (ring.pop_front().unwrap(), ring.pop_front().unwrap());
        frames += 1;
        match out {
            [mono] => *mono = T::from_sample((l + r) * 0.5),
            [a, b, rest @ ..] => {
                *a = T::from_sample(l);
                *b = T::from_sample(r);
                rest.fill(T::EQUILIBRIUM);
            }
            [] => {}
        }
    }
    shared.played.fetch_add(frames, Relaxed);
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

/// Mixes every audio segment from `from` to the end of the timeline and
/// queues it for the sound card, about half a second ahead.
pub(crate) fn mix(segs: Vec<AudioSeg>, from: Time, duration: Time, rate: u32, shared: Arc<Shared>, stop: Arc<AtomicBool>) {
    let frames = |t: Time| (t.secs() * rate as f64).round() as i64;
    let total = frames(duration);
    let spans: Vec<(i64, i64)> = segs.iter().map(|s| (frames(s.start), frames(s.end))).collect();
    let mut readers: Vec<Option<AudioReader>> = segs.iter().map(|_| None).collect();
    let mut failed = vec![false; segs.len()];
    let mut p = frames(from);
    const BLOCK: i64 = 2048;
    while p < total {
        let n = (total - p).min(BLOCK);
        let mut buf = vec![0f32; n as usize * 2];
        for (i, seg) in segs.iter().enumerate() {
            let (s, e) = spans[i];
            let (a, b) = (p.max(s), (p + n).min(e));
            if a >= b || failed[i] {
                continue;
            }
            if readers[i].is_none() {
                let at = seg.source_in + Time::from_secs((a - s) as f64 / rate as f64);
                match AudioReader::open(&seg.path, at, rate) {
                    Ok(r) => readers[i] = Some(r),
                    Err(_) => failed[i] = true,
                }
            }
            if let Some(r) = &mut readers[i] {
                let ramped = seg.fade_in.is_some() || seg.fade_out.is_some();
                let at = |k: usize| Time::from_secs((a + k as i64) as f64 / rate as f64);
                r.add_into(&mut buf[(a - p) as usize * 2..(b - p) as usize * 2], |k| if ramped { seg.gain(at(k)) } else { 1.0 });
            }
            if b == e {
                readers[i] = None; // segment over: stop its ffmpeg
            }
        }
        for v in &mut buf {
            *v = v.clamp(-1.0, 1.0);
        }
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
