//! Built-in microphone voiceover recorder writing standard 16-bit PCM WAV
//! files via `cpal` with real-time peak level metering.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

pub struct RecordingSession {
    path: PathBuf,
    stop: Arc<AtomicBool>,
    peak: Arc<AtomicU32>,
    samples_written: Arc<AtomicU32>,
    sample_rate: u32,
    channels: u16,
    _stream: Option<cpal::Stream>,
    writer: Arc<Mutex<Option<BufWriter<File>>>>,
    /// What the microphone heard, one channel, since it was last taken
    /// (only when started with [`Self::start_listening`]): for checking speech live.
    tap: Arc<Mutex<Option<Vec<f32>>>>,
}

/// Mixes interleaved frames down to one channel into the tap, if it is on.
fn feed(tap: &Mutex<Option<Vec<f32>>>, data: impl Iterator<Item = f32>, channels: usize) {
    let Ok(mut guard) = tap.lock() else { return };
    let Some(buf) = guard.as_mut() else { return };
    let ch = channels.max(1);
    let mut sum = 0.0;
    for (i, s) in data.enumerate() {
        sum += s;
        if i % ch == ch - 1 {
            buf.push(sum / ch as f32);
            sum = 0.0;
        }
    }
}

impl RecordingSession {
    /// Starts recording from the default system microphone to `out_wav`.
    pub fn start(out_wav: PathBuf) -> Result<Self, String> {
        Self::start_with(out_wav, false)
    }

    /// Like [`Self::start`], also keeping what is heard for [`Self::take_heard`]
    /// from the very first sample.
    pub fn start_listening(out_wav: PathBuf) -> Result<Self, String> {
        Self::start_with(out_wav, true)
    }

    fn start_with(out_wav: PathBuf, listen: bool) -> Result<Self, String> {
        if let Some(parent) = out_wav.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        // For trying the app without a person at the microphone: a sound
        // file is played in, in real time, as if it were being said.
        if let Some(src) = std::env::var_os("ANTONCUT_FAKE_MIC") {
            return Self::from_file(PathBuf::from(src), out_wav, listen);
        }
        let host = cpal::default_host();
        let device = host.default_input_device().ok_or("No microphone / audio input device found")?;
        let config = device.default_input_config().map_err(|e| format!("Mic config error: {e}"))?;
        let sample_rate = config.sample_rate().0;
        let channels = config.channels();

        let file = File::create(&out_wav).map_err(|e| format!("Could not create {}: {e}", out_wav.display()))?;
        let mut bw = BufWriter::new(file);
        write_wav_header(&mut bw, sample_rate, channels, 0).map_err(|e| e.to_string())?;
        let writer = Arc::new(Mutex::new(Some(bw)));
        let stop = Arc::new(AtomicBool::new(false));
        let peak = Arc::new(AtomicU32::new(0));
        let samples_written = Arc::new(AtomicU32::new(0));
        let tap: Arc<Mutex<Option<Vec<f32>>>> = Arc::new(Mutex::new(listen.then(Vec::new)));

        let (w_bg, s_bg, p_bg, n_bg, t_bg) = (writer.clone(), stop.clone(), peak.clone(), samples_written.clone(), tap.clone());
        let ch = channels as usize;
        let err_fn = |err| eprintln!("Mic stream error: {err}");

        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => device.build_input_stream(
                &config.into(),
                move |data: &[f32], _| {
                    if s_bg.load(Relaxed) {
                        return;
                    }
                    let mut max_p = 0.0f32;
                    let mut bytes = Vec::with_capacity(data.len() * 2);
                    for &s in data {
                        max_p = max_p.max(s.abs());
                        let q = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
                        bytes.extend_from_slice(&q.to_le_bytes());
                    }
                    p_bg.store(max_p.to_bits(), Relaxed);
                    feed(&t_bg, data.iter().copied(), ch);
                    if let Ok(mut guard) = w_bg.lock() {
                        if let Some(ref mut f) = *guard {
                            if f.write_all(&bytes).is_ok() {
                                n_bg.fetch_add(data.len() as u32, Relaxed);
                            }
                        }
                    }
                },
                err_fn,
                None,
            ),
            cpal::SampleFormat::I16 => device.build_input_stream(
                &config.into(),
                move |data: &[i16], _| {
                    if s_bg.load(Relaxed) {
                        return;
                    }
                    let mut max_p = 0.0f32;
                    let mut bytes = Vec::with_capacity(data.len() * 2);
                    for &s in data {
                        max_p = max_p.max((s as f32 / 32768.0).abs());
                        bytes.extend_from_slice(&s.to_le_bytes());
                    }
                    p_bg.store(max_p.to_bits(), Relaxed);
                    feed(&t_bg, data.iter().map(|s| *s as f32 / 32768.0), ch);
                    if let Ok(mut guard) = w_bg.lock() {
                        if let Some(ref mut f) = *guard {
                            if f.write_all(&bytes).is_ok() {
                                n_bg.fetch_add(data.len() as u32, Relaxed);
                            }
                        }
                    }
                },
                err_fn,
                None,
            ),
            other => return Err(format!("Unsupported mic sample format: {other:?}")),
        }
        .map_err(|e| format!("Could not open mic stream: {e}"))?;

        stream.play().map_err(|e| format!("Could not start mic stream: {e}"))?;
        Ok(Self {
            path: out_wav,
            stop,
            peak,
            samples_written,
            sample_rate,
            channels,
            _stream: Some(stream),
            writer,
            tap,
        })
    }

    fn from_file(src: PathBuf, out_wav: PathBuf, listen: bool) -> Result<Self, String> {
        let (sample_rate, channels) = (48_000_u32, 1_u16);
        let raw = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&src)
            .args(["-ac", "1", "-ar", "48000", "-f", "f32le", "-"])
            .output()
            .map_err(|e| format!("ffmpeg: {e}"))?
            .stdout;
        let sound: Vec<f32> = raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let file = File::create(&out_wav).map_err(|e| e.to_string())?;
        let mut bw = BufWriter::new(file);
        write_wav_header(&mut bw, sample_rate, channels, 0).map_err(|e| e.to_string())?;
        let writer = Arc::new(Mutex::new(Some(bw)));
        let stop = Arc::new(AtomicBool::new(false));
        let peak = Arc::new(AtomicU32::new(0));
        let samples_written = Arc::new(AtomicU32::new(0));
        let tap: Arc<Mutex<Option<Vec<f32>>>> = Arc::new(Mutex::new(listen.then(Vec::new)));
        let (w_bg, s_bg, p_bg, n_bg, t_bg) = (writer.clone(), stop.clone(), peak.clone(), samples_written.clone(), tap.clone());
        std::thread::spawn(move || {
            let t0 = std::time::Instant::now();
            let block = 480;
            let mut at = 0;
            // The file, then silence, until stopped.
            while !s_bg.load(Relaxed) {
                let due = (t0.elapsed().as_secs_f64() * sample_rate as f64) as usize;
                while at + block <= due {
                    let data: Vec<f32> = (at..at + block).map(|i| sound.get(i).copied().unwrap_or(0.0)).collect();
                    p_bg.store(data.iter().fold(0.0_f32, |m, s| m.max(s.abs())).to_bits(), Relaxed);
                    feed(&t_bg, data.iter().copied(), 1);
                    if let Ok(mut g) = w_bg.lock() {
                        if let Some(f) = g.as_mut() {
                            let bytes: Vec<u8> = data.iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect();
                            if f.write_all(&bytes).is_ok() {
                                n_bg.fetch_add(block as u32, Relaxed);
                            }
                        }
                    }
                    at += block;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        });
        Ok(Self { path: out_wav, stop, peak, samples_written, sample_rate, channels, _stream: None, writer, tap })
    }

    /// Current microphone peak amplitude `0.0..=1.0`.
    pub fn peak_level(&self) -> f32 {
        f32::from_bits(self.peak.load(Relaxed)).clamp(0.0, 1.0)
    }

    /// Elapsed recording duration in seconds.
    pub fn elapsed_secs(&self) -> f64 {
        let total_samples = self.samples_written.load(Relaxed) as f64;
        total_samples / (self.sample_rate.max(1) as f64 * self.channels.max(1) as f64)
    }

    /// One channel of sound heard since the last call, at [`Self::sample_rate`].
    /// Its first sample is the recording's first, so times line up with the file.
    pub fn take_heard(&self) -> Vec<f32> {
        self.tap.lock().ok().and_then(|mut t| t.as_mut().map(std::mem::take)).unwrap_or_default()
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Stops recording, finalizes the WAV header size, and returns the `.wav` path.
    pub fn finish(self) -> Result<PathBuf, String> {
        self.stop.store(true, Relaxed);
        drop(self._stream);
        let data_bytes = self.samples_written.load(Relaxed) * 2;
        if let Some(mut bw) = self.writer.lock().unwrap().take() {
            bw.flush().map_err(|e| e.to_string())?;
            bw.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
            write_wav_header(&mut bw, self.sample_rate, self.channels, data_bytes).map_err(|e| e.to_string())?;
            bw.flush().map_err(|e| e.to_string())?;
        }
        Ok(self.path)
    }
}

fn write_wav_header<W: Write>(w: &mut W, sample_rate: u32, channels: u16, data_bytes: u32) -> std::io::Result<()> {
    let byte_rate = sample_rate * channels as u32 * 2;
    let block_align = channels * 2;
    w.write_all(b"RIFF")?;
    w.write_all(&(36 + data_bytes).to_le_bytes())?;
    w.write_all(b"WAVE")?;
    w.write_all(b"fmt ")?;
    w.write_all(&16u32.to_le_bytes())?;
    w.write_all(&1u16.to_le_bytes())?; // PCM
    w.write_all(&channels.to_le_bytes())?;
    w.write_all(&sample_rate.to_le_bytes())?;
    w.write_all(&byte_rate.to_le_bytes())?;
    w.write_all(&block_align.to_le_bytes())?;
    w.write_all(&16u16.to_le_bytes())?;
    w.write_all(b"data")?;
    w.write_all(&data_bytes.to_le_bytes())?;
    Ok(())
}
