//! Plays chosen parts of one sound file, one after another, the way they
//! will sound once cut: the Voice Editor's preview. Runs on its own thread
//! and its own connection to the speakers, so the timeline player is not
//! touched.

use crate::audio::AudioOut;
use std::io::Read;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

pub struct Audition {
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    /// Stereo frames the speakers have played.
    heard: Arc<AtomicU64>,
    rate: Arc<AtomicU64>,
    /// The parts being played, in source seconds.
    pub parts: Vec<(f64, f64)>,
}

/// The ffmpeg filter that joins `parts` of input 0's sound end to end.
pub fn join_filter(parts: &[(f64, f64)]) -> String {
    let mut f = String::new();
    for (k, (a, b)) in parts.iter().enumerate() {
        f += &format!("[0:a]atrim=start={a:.4}:end={b:.4},asetpts=PTS-STARTPTS[p{k}];");
    }
    for k in 0..parts.len() {
        f += &format!("[p{k}]");
    }
    f += &format!("concat=n={}:v=0:a=1[out]", parts.len());
    f
}

impl Audition {
    /// Starts playing `parts` (source seconds) of `path` in order.
    pub fn play(path: PathBuf, parts: Vec<(f64, f64)>) -> Audition {
        let parts: Vec<(f64, f64)> = parts.into_iter().filter(|(a, b)| b - a > 0.01).collect();
        let me = Audition {
            stop: Arc::new(AtomicBool::new(false)),
            done: Arc::new(AtomicBool::new(parts.is_empty())),
            heard: Arc::new(AtomicU64::new(0)),
            rate: Arc::new(AtomicU64::new(0)),
            parts: parts.clone(),
        };
        if parts.is_empty() {
            return me;
        }
        let (stop, done, heard, rate) = (me.stop.clone(), me.done.clone(), me.heard.clone(), me.rate.clone());
        std::thread::spawn(move || {
            let finish = || done.store(true, Relaxed);
            let Some(out) = AudioOut::open() else { return finish() };
            rate.store(out.rate as u64, Relaxed);
            let mut cmd = retrocut_media::command("ffmpeg");
            cmd.args(["-v", "error", "-nostdin", "-i"]).arg(&path);
            cmd.args(["-filter_complex", &join_filter(&parts), "-map", "[out]", "-ac", "2", "-ar", &out.rate.to_string(), "-f", "f32le", "-"]);
            let Ok(mut child) = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else { return finish() };
            let Some(mut pipe) = child.stdout.take() else { return finish() };
            let ahead = out.rate as usize; // half a second of stereo samples
            let mut buf = vec![0u8; 16384];
            let mut carry: Vec<u8> = Vec::new();
            let keep_count = |out: &AudioOut| heard.store(out.shared.played.load(Relaxed), Relaxed);
            'read: loop {
                let n = match pipe.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                carry.extend_from_slice(&buf[..n]);
                let whole = carry.len() / 4 * 4;
                let samples: Vec<f32> = carry[..whole].chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
                carry.drain(..whole);
                // Don't run far ahead of the speakers, so Stop is instant.
                loop {
                    if stop.load(Relaxed) {
                        break 'read;
                    }
                    keep_count(&out);
                    if out.shared.ring.lock().map(|r| r.len()).unwrap_or(0) < ahead {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                if let Ok(mut ring) = out.shared.ring.lock() {
                    ring.extend(samples);
                }
            }
            let _ = child.kill();
            let _ = child.wait();
            // Let the tail play out, unless stopped.
            while !stop.load(Relaxed) && out.shared.ring.lock().map(|r| r.len() >= 2).unwrap_or(false) {
                keep_count(&out);
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            if let Ok(mut ring) = out.shared.ring.lock() {
                ring.clear();
            }
            finish();
        });
        me
    }

    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }

    pub fn finished(&self) -> bool {
        self.done.load(Relaxed)
    }

    /// Where in the source file the sound being heard comes from, seconds.
    pub fn position(&self) -> Option<f64> {
        let rate = self.rate.load(Relaxed);
        if rate == 0 || self.finished() {
            return None;
        }
        position_in(&self.parts, self.heard.load(Relaxed) as f64 / rate as f64)
    }
}

/// The source time heard `secs` into playing `parts` end to end.
pub fn position_in(parts: &[(f64, f64)], mut secs: f64) -> Option<f64> {
    for (a, b) in parts {
        if secs < b - a {
            return Some(a + secs);
        }
        secs -= b - a;
    }
    None
}

impl Drop for Audition {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_join_in_order_and_position_maps_back() {
        let f = join_filter(&[(1.0, 2.0), (5.0, 5.5)]);
        assert!(f.contains("atrim=start=1.0000:end=2.0000") && f.ends_with("[p0][p1]concat=n=2:v=0:a=1[out]"));
        let parts = [(1.0, 2.0), (5.0, 5.5)];
        assert_eq!(position_in(&parts, 0.5), Some(1.5));
        assert_eq!(position_in(&parts, 1.25), Some(5.25));
        assert_eq!(position_in(&parts, 2.0), None);
    }
}
