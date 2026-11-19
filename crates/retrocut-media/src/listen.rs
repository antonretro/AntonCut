//! Live listening: speech to text on short pieces of sound, while recording.
//!
//! A helper keeps Whisper loaded on the graphics card, so each piece comes
//! back in about 0.3 to 0.45 s (measured on an RTX 3060 Ti with
//! large-v3-turbo: 3 s of speech 0.26 s, 8 s 0.41 s, with word times).
//! Loading the model takes 8 to 13 s, so start the listener before it is
//! needed (the Prompter starts it as its countdown begins).
//!
//! Only the newest piece matters: if pieces arrive faster than they are
//! heard, the older waiting ones are dropped.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};

/// Sample rate the listener takes.
pub const RATE: u32 = 16_000;

const SCRIPT: &str = r#"
import sys, json, types, time
def out(o):
    sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
try:
    import yaml
except Exception:
    y = types.ModuleType("yaml"); y.safe_load = lambda *a, **k: {}; y.dump = lambda *a, **k: ""; sys.modules["yaml"] = y
try:
    import numpy
    from faster_whisper import WhisperModel
except Exception:
    out({"error": "Live listening needs Python with the faster-whisper package."}); sys.exit(0)
model = sys.argv[1]
m = None
for device, kind in (("cuda", "float16"), ("cpu", "int8")):
    try:
        m = WhisperModel(model, device=device, compute_type=kind, local_files_only=True)
        # Warm up the same path real pieces take, so the first one is quick too.
        warm = (numpy.random.default_rng(0).standard_normal(48000) * 0.01).astype(numpy.float32)
        list(m.transcribe(warm, language="en", beam_size=1, word_timestamps=True, condition_on_previous_text=False)[0])
        break
    except Exception as e:
        m, why = None, e
if m is None:
    out({"error": f"Whisper could not start: {why}"}); sys.exit(0)
out({"ready": device})
inp = sys.stdin.buffer
while True:
    head = inp.readline()
    if not head:
        break
    job = json.loads(head)
    raw = inp.read(job["n"] * 4)
    audio = numpy.frombuffer(raw, numpy.float32)
    t = time.perf_counter()
    words = []
    try:
        segs, _ = m.transcribe(audio, language="en", beam_size=1, word_timestamps=True,
                               condition_on_previous_text=False, vad_filter=False)
        for s in segs:
            for w in (s.words or []):
                if w.word.strip():
                    words.append([w.word.strip(), float(w.start) + job["at"], float(w.end) + job["at"]])
    except Exception as e:
        out({"id": job["id"], "words": [], "ms": 0, "error": str(e)}); continue
    out({"id": job["id"], "words": words, "ms": int((time.perf_counter() - t) * 1000)})
"#;

/// What the listener says back.
#[derive(Debug, Clone)]
pub enum Event {
    /// Loaded and listening, on "cuda" or "cpu".
    Ready(String),
    /// The words of piece `id`, as (text, start, end) in the recording's
    /// seconds, and how long hearing them took.
    Heard { id: u64, words: Vec<(String, f64, f64)>, ms: u32 },
    Failed(String),
}

struct Job {
    id: u64,
    at: f64,
    sound: Vec<f32>,
}

/// A running listener. Dropping it stops the helper.
pub struct Listener {
    jobs: Sender<Job>,
    events: Receiver<Event>,
    child: std::sync::Arc<std::sync::Mutex<Option<Child>>>,
}

impl Listener {
    /// Starts the helper and loads the model (in the background).
    pub fn start() -> Self {
        let (jobs, job_rx) = channel::<Job>();
        let (ev_tx, events) = channel();
        let child = std::sync::Arc::new(std::sync::Mutex::new(None));
        let keep = child.clone();
        std::thread::spawn(move || {
            if let Err(why) = serve(job_rx, &ev_tx, &keep) {
                let _ = ev_tx.send(Event::Failed(why));
            }
        });
        Self { jobs, events, child }
    }

    /// Hear `sound` (one channel at [`RATE`]) that starts `at` seconds into
    /// the recording.
    pub fn hear(&self, id: u64, at: f64, sound: Vec<f32>) {
        let _ = self.jobs.send(Job { id, at, sound });
    }

    /// Whatever the listener has said since the last call.
    pub fn events(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.lock().ok().and_then(|mut c| c.take()) {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn serve(jobs: Receiver<Job>, events: &Sender<Event>, keep: &std::sync::Mutex<Option<Child>>) -> Result<(), String> {
    let script = std::env::temp_dir().join(format!("antoncut-listen-{}.py", std::process::id()));
    std::fs::write(&script, SCRIPT).map_err(|e| e.to_string())?;
    let model = std::env::var("RETROCUT_WHISPER_MODEL").unwrap_or_else(|_| "large-v3-turbo".into());
    let mut cmd = crate::command("python");
    cmd.arg("-X").arg("utf8").arg(&script).arg(model);
    crate::transcribe::with_gpu_libraries(&mut cmd);
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|_| "Live listening needs Python with the faster-whisper package.".to_string())?;
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    let mut lines = BufReader::new(child.stdout.take().ok_or("no stdout")?).lines();
    if let Ok(mut k) = keep.lock() {
        *k = Some(child);
    }
    let mut read = || -> Result<serde_json::Value, String> {
        let line = lines.next().and_then(Result::ok).ok_or("the listener stopped")?;
        serde_json::from_str(&line).map_err(|e| e.to_string())
    };
    let first = read()?;
    if let Some(why) = first["error"].as_str() {
        return Err(why.to_string());
    }
    let _ = events.send(Event::Ready(first["ready"].as_str().unwrap_or("?").to_string()));
    std::fs::remove_file(&script).ok();
    while let Ok(mut job) = jobs.recv() {
        // Only the newest piece is worth hearing.
        while let Ok(newer) = jobs.try_recv() {
            job = newer;
        }
        let head = serde_json::json!({ "id": job.id, "n": job.sound.len(), "at": job.at });
        let mut bytes = Vec::with_capacity(job.sound.len() * 4);
        for s in &job.sound {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        stdin.write_all(format!("{head}\n").as_bytes()).and_then(|_| stdin.write_all(&bytes)).and_then(|_| stdin.flush()).map_err(|_| "the listener stopped")?;
        let reply = read()?;
        let words = reply["words"]
            .as_array()
            .map(|ws| ws.iter().filter_map(|w| Some((w[0].as_str()?.to_string(), w[1].as_f64()?, w[2].as_f64()?))).collect())
            .unwrap_or_default();
        let ms = reply["ms"].as_u64().unwrap_or(0) as u32;
        if events.send(Event::Heard { id: job.id, words, ms }).is_err() {
            break;
        }
    }
    Ok(())
}

/// Brings one channel at the microphone's rate to [`RATE`], piece by piece,
/// keeping its place between pieces so times never drift. Each output
/// sample is the average of the input it covers, which is enough for speech.
pub struct Resampler {
    rate: u64,
    /// Input not used yet, and the input number of its first sample.
    held: Vec<f32>,
    held_from: u64,
    /// Output samples made so far.
    made: u64,
}

impl Resampler {
    pub fn new(rate: u32) -> Self {
        Self { rate: rate.max(1) as u64, held: Vec::new(), held_from: 0, made: 0 }
    }

    pub fn push(&mut self, sound: &[f32]) -> Vec<f32> {
        self.held.extend_from_slice(sound);
        let have = self.held_from + self.held.len() as u64;
        let mut out = Vec::new();
        loop {
            let (a, b) = (self.made * self.rate / RATE as u64, (self.made + 1) * self.rate / RATE as u64);
            if b > have || b == a && a >= have {
                break;
            }
            let part = &self.held[(a - self.held_from) as usize..(b.max(a + 1) - self.held_from) as usize];
            out.push(part.iter().sum::<f32>() / part.len() as f32);
            self.made += 1;
        }
        let keep_from = self.made * self.rate / RATE as u64;
        let drop = (keep_from.saturating_sub(self.held_from) as usize).min(self.held.len());
        self.held.drain(..drop);
        self.held_from += drop as u64;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_is_brought_to_16k_in_pieces_without_drifting() {
        for rate in [48_000_u32, 44_100, 16_000] {
            let mut r = Resampler::new(rate);
            let mut made = 0;
            // Ten minutes in uneven pieces, as a microphone hands them over.
            let mut left = rate as usize * 600;
            let mut k = 0;
            while left > 0 {
                let n = [441, 480, 1024, 333][k % 4].min(left);
                made += r.push(&vec![0.5; n]).len();
                left -= n;
                k += 1;
            }
            assert!((made as i64 - 16_000 * 600).abs() <= 1, "{rate}: {made}");
        }
        let mut r = Resampler::new(48_000);
        let out = r.push(&(0..48).map(|i| (i % 3) as f32).collect::<Vec<_>>());
        assert_eq!(out.len(), 16);
        assert!((out[5] - 1.0).abs() < 1e-6);
    }

    /// Real speech through the real helper: `cargo test -p retrocut-media live_listening -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_listening_hears_real_speech_quickly() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testmedia/speech.wav");
        let raw = crate::command("ffmpeg").args(["-v", "error", "-i", file, "-ac", "1", "-ar", "16000", "-f", "f32le", "-"]).output().unwrap().stdout;
        let sound: Vec<f32> = raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let t = std::time::Instant::now();
        let l = Listener::start();
        let wait = |want: &dyn Fn(&Event) -> bool| loop {
            if let Some(e) = l.events().into_iter().find(|e| want(e)) {
                return e;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let ready = wait(&|e| !matches!(e, Event::Heard { .. }));
        println!("ready {ready:?} after {:.1} s", t.elapsed().as_secs_f64());
        for (id, secs) in [(1, 3.0), (2, 5.0), (3, 8.0)] {
            let t = std::time::Instant::now();
            l.hear(id, 10.0, sound[..(secs * 16000.0) as usize].to_vec());
            let e = wait(&|e| matches!(e, Event::Heard { id: i, .. } if *i == id));
            if let Event::Heard { words, ms, .. } = e {
                println!("{secs} s piece: {} ms round trip ({ms} ms hearing): {:?}", t.elapsed().as_millis(), words.iter().take(4).collect::<Vec<_>>());
                assert!(words[0].1 >= 10.0, "times are in the recording's seconds");
            }
        }
    }
}
