//! Speech to text with word timings, fully on this PC.
//!
//! This first version runs the `faster-whisper` Python package (Whisper
//! large-v3-turbo) as a helper process. It uses the graphics card when it
//! can and falls back to the processor. Building whisper into the app, so
//! Python isn't needed, comes later.

use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::Stdio;

/// (text, start seconds, end seconds) in the file's own time.
pub type Heard = (String, f64, f64);

const SCRIPT: &str = r#"
import sys, json, types
def out(o):
    sys.stdout.write(json.dumps(o) + "\n"); sys.stdout.flush()
try:
    import yaml
except Exception:
    y = types.ModuleType("yaml")
    y.safe_load = lambda *a, **k: {}
    y.dump = lambda *a, **k: ""
    sys.modules["yaml"] = y
try:
    from faster_whisper import WhisperModel
except Exception as e:
    out({"error": "missing"}); sys.exit(0)
try:
    import onnxruntime
    HAS_ORT = True
except Exception:
    HAS_ORT = False
path, model = sys.argv[1], sys.argv[2]
# ffmpeg reads the sound, so any file AntonCut can play can be transcribed.
import subprocess, numpy
out({"status": "Extracting audio with FFmpeg…"})
raw = subprocess.run([sys.argv[4], "-v", "error", "-nostdin", "-i", path, "-vn", "-ac", "1", "-ar", "16000", "-f", "f32le", "-"],
                     stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0)).stdout
audio = numpy.frombuffer(raw, dtype=numpy.float32)
if audio.size == 0:
    out({"error": "no sound could be read from this file"}); sys.exit(0)
def load(device, kind):
    try:
        out({"status": f"Loading Whisper model ({model}) on {device.upper()}…"})
        return WhisperModel(model, device=device, compute_type=kind, local_files_only=True)
    except Exception:
        out({"status": f"Downloading Whisper model ({model}) — first run may take a few minutes…"})
        return WhisperModel(model, device=device, compute_type=kind)  # first use: download it
last = None
tries = (("cuda", "float16"), ("cpu", "int8"))
for device, kind in (tries if sys.argv[3] == "auto" else tries[1:]):
    try:
        m = load(device, kind)
        out({"status": f"Transcribing speech on {device.upper()}…"})
        segs, info = m.transcribe(audio, word_timestamps=True, vad_filter=HAS_ORT)
        out({"restart": True, "device": device})
        for s in segs:
            for w in (s.words or []):
                t = w.word.strip()
                if t:
                    out({"t": t, "s": float(w.start), "e": float(w.end)})
            out({"p": float(s.end) / max(float(info.duration), 0.001)})
        out({"done": True})
        sys.exit(0)
    except Exception as e:
        last = e
out({"error": str(last)})
"#;

const SETUP: &str = "Speech to text needs Python with the faster-whisper package. Install it with:  pip install faster-whisper";

/// Listen to a media file. `on_progress` gets 0.0 to 1.0 and returns false to
/// stop. Returns the words in order.
pub fn transcribe(path: &Path, on_progress: impl FnMut(f32) -> bool) -> Result<Vec<Heard>, String> {
    transcribe_with_status(path, on_progress, |_| {})
}

/// Listen to a media file, also reporting human-readable phase updates
/// (extracting audio, loading/downloading model, transcribing).
pub fn transcribe_with_status(
    path: &Path,
    mut on_progress: impl FnMut(f32) -> bool,
    mut on_status: impl FnMut(&str),
) -> Result<Vec<Heard>, String> {
    let heard = match run(path, "auto", &mut on_progress, &mut on_status) {
        // A broken graphics-card setup can end the helper without a word of
        // explanation, so try once more on the processor alone.
        Err(why) if why.starts_with(CRASH) => run(path, "cpu", &mut on_progress, &mut on_status),
        other => other,
    }?;
    Ok(align(path, heard, &mut on_status))
}

/// The Python set up for precise word timing (PyTorch and torchaudio):
/// `RETROCUT_ALIGN_PYTHON`, else `antoncut-alignenv` in the user's folder.
fn aligner() -> Option<std::path::PathBuf> {
    if let Some(p) = std::env::var_os("RETROCUT_ALIGN_PYTHON") {
        return Some(p.into());
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    let p = std::path::PathBuf::from(home).join("antoncut-align").join("venv").join("Scripts").join("python.exe");
    p.exists().then_some(p)
}

const ALIGN: &str = include_str!("align.py");

/// Whisper finds the words but places them only roughly (often 0.1-0.5 s out,
/// and it stretches words over pauses). When the aligner is set up, every
/// word is pinned to where it is really spoken (the WhisperX method), on the
/// graphics card. Words it can't place surely keep Whisper's times, and if
/// anything goes wrong the words come back as Whisper heard them.
fn align(path: &Path, heard: Vec<Heard>, on_status: &mut dyn FnMut(&str)) -> Vec<Heard> {
    let Some(python) = aligner() else { return heard };
    if heard.is_empty() {
        return heard;
    }
    on_status("Pinning every word to its exact timing…");
    let script = std::env::temp_dir().join(format!("retrocut-align-{}.py", std::process::id()));
    if std::fs::write(&script, ALIGN).is_err() {
        return heard;
    }
    let job = serde_json::json!({
        "audio": path.to_string_lossy(),
        "words": heard.iter().map(|(t, s, e)| serde_json::json!({"text": t, "start": s, "end": e})).collect::<Vec<_>>(),
    });
    // A full path: started as it is (`command` would look the name up).
    let mut cmd = std::process::Command::new(&python);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.arg("-X").arg("utf8").arg(&script).arg(crate::tool_path("ffmpeg"));
    // The model is kept beside the aligner, downloaded on first use.
    if let Some(root) = python.parent().and_then(|p| p.parent()).and_then(|p| p.parent()) {
        cmd.env("TORCH_HOME", root.join("torchhome"));
    }
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let out = cmd.spawn().ok().and_then(|mut child| {
        use std::io::Write;
        child.stdin.take()?.write_all(job.to_string().as_bytes()).ok()?;
        child.wait_with_output().ok()
    });
    std::fs::remove_file(&script).ok();
    let words = out
        .filter(|o| o.status.success())
        .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok())
        .and_then(|v| v["words"].as_array().cloned());
    match words {
        Some(w) if w.len() == heard.len() => {
            let placed = w.iter().filter(|x| x["aligned"].as_bool() == Some(true)).count();
            on_status(&format!("Exact timing found for {placed} of {} words.", w.len()));
            heard
                .iter()
                .zip(&w)
                .map(|((t, s, e), x)| {
                    let (ns, ne) = (x["start"].as_f64().unwrap_or(*s), x["end"].as_f64().unwrap_or(*e));
                    (t.clone(), ns, ne.max(ns))
                })
                .collect()
        }
        _ => {
            on_status("Exact word timing wasn't available; using Whisper's timings.");
            heard
        }
    }
}

/// Whisper on the graphics card needs NVIDIA's cuBLAS, which PyTorch (set
/// up for the aligner) brings: put its folder on the helper's PATH.
pub(crate) fn with_gpu_libraries(cmd: &mut std::process::Command) {
    if let Some(lib) = aligner().and_then(|p| Some(p.parent()?.parent()?.join("Lib").join("site-packages").join("torch").join("lib"))).filter(|d| d.exists()) {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut dirs = vec![lib];
        dirs.extend(std::env::split_paths(&path));
        if let Ok(joined) = std::env::join_paths(dirs) {
            cmd.env("PATH", joined);
        }
    }
}

const CRASH: &str = "speech to text stopped early";

fn run(
    path: &Path,
    device: &str,
    on_progress: &mut dyn FnMut(f32) -> bool,
    on_status: &mut dyn FnMut(&str),
) -> Result<Vec<Heard>, String> {
    let script = std::env::temp_dir().join(format!("retrocut-transcribe-{}.py", std::process::id()));
    std::fs::write(&script, SCRIPT).map_err(|e| e.to_string())?;
    let model = std::env::var("RETROCUT_WHISPER_MODEL").unwrap_or_else(|_| "large-v3-turbo".into());
    let mut cmd = crate::command("python");
    cmd.arg("-X").arg("utf8").arg(&script).arg(path).arg(model).arg(device).arg(crate::tool_path("ffmpeg"));
    with_gpu_libraries(&mut cmd);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|_| SETUP.to_string())?;
    let mut stderr = child.stderr.take().expect("stderr is piped");
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    let mut words: Vec<Heard> = Vec::new();
    let mut result: Option<Result<(), String>> = None;
    for line in BufReader::new(child.stdout.take().expect("stdout is piped")).lines().map_while(Result::ok) {
        let Ok(msg) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
        if msg["restart"].as_bool() == Some(true) {
            words.clear(); // a second try on the processor starts over
        } else if let Some(status) = msg["status"].as_str() {
            on_status(status);
        } else if let Some(text) = msg["t"].as_str() {
            let (s, e) = (msg["s"].as_f64().unwrap_or(0.0), msg["e"].as_f64().unwrap_or(0.0));
            words.push((text.to_string(), s, e.max(s)));
        } else if let Some(p) = msg["p"].as_f64() {
            if !on_progress(p.clamp(0.0, 1.0) as f32) {
                let _ = child.kill();
                result = Some(Err("cancelled".into()));
                break;
            }
        } else if msg["done"].as_bool() == Some(true) {
            result = Some(Ok(()));
        } else if let Some(why) = msg["error"].as_str() {
            result = Some(Err(if why == "missing" { SETUP.to_string() } else { format!("speech to text failed: {why}") }));
        }
    }
    let _ = child.wait();
    let errors = errors.join().unwrap_or_default();
    std::fs::remove_file(&script).ok();
    match result {
        Some(Ok(())) => Ok(words),
        Some(Err(why)) => Err(why),
        None => Err(format!("{CRASH}: {}", errors.lines().last().unwrap_or("no details"))),
    }
}
