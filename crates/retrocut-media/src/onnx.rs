//! The one runner for AntonCut's small AI models (footage search, menu
//! spotting, sound events, speech finding): ONNX Runtime inside AntonCut,
//! no Python needed.
//!
//! ONNX Runtime (MIT) is loaded at run time from `onnxruntime.dll`: next to
//! AntonCut.exe, else in `<cache root>\runtime\`. When neither is there but a
//! Python onnxruntime install is, its DLL is copied into the cache once, so
//! this PC keeps working. Everything quietly does nothing without it.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use ort::session::{Session, SessionInputValue};
use ort::value::Tensor;

fn runtime_dir() -> PathBuf {
    crate::cache::root_dir().join("runtime")
}

const DLL: &str = "onnxruntime.dll";

/// A Python install's onnxruntime DLL, if there is one (only used to set
/// this PC up the first time).
fn python_dll() -> Option<PathBuf> {
    let out = crate::command("python").args(["-c", "import onnxruntime, os; print(os.path.dirname(onnxruntime.__file__))"]).output().ok()?;
    let dir = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim()).join("capi");
    Some(dir.join(DLL)).filter(|p| p.is_file())
}

fn find_dll() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("RETROCUT_ORT_DLL").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join(DLL))).filter(|p| p.is_file());
    if beside.is_some() {
        return beside;
    }
    let cached = runtime_dir().join(DLL);
    if cached.is_file() {
        return Some(cached);
    }
    let from = python_dll()?;
    std::fs::create_dir_all(runtime_dir()).ok()?;
    for name in [DLL, "onnxruntime_providers_shared.dll"] {
        let src = from.with_file_name(name);
        if src.is_file() {
            std::fs::copy(&src, runtime_dir().join(name)).ok()?;
        }
    }
    cached.is_file().then_some(cached)
}

fn environment() -> Option<&'static ort::environment::Environment> {
    static ENV: OnceLock<Option<ort::environment::Environment>> = OnceLock::new();
    ENV.get_or_init(|| {
        let dll = find_dll()?;
        // A DLL that can't be loaded (wrong version, damaged) must not take
        // AntonCut down with it.
        std::panic::catch_unwind(|| ort::init_from(&dll).ok()?.with_name("AntonCut").build().ok()).ok().flatten()
    })
    .as_ref()
}

/// Whether models can run here at all.
pub fn available() -> bool {
    environment().is_some()
}

/// A loaded model. Runs one at a time.
pub struct Model(Mutex<Session>);

/// A tensor to hand a model.
pub enum Input {
    F32(Vec<i64>, Vec<f32>),
    I64(Vec<i64>, Vec<i64>),
}

/// What a model gives back: shape and numbers.
pub type Output = (Vec<i64>, Vec<f32>);

impl Model {
    /// Load a model file (`threads` for its maths).
    pub fn load(path: &Path, threads: usize) -> Option<Model> {
        let env = environment()?;
        let mut b = Session::builder(env).ok()?.with_intra_threads(threads.max(1)).ok()?;
        let s = b.commit_from_file(path).ok()?;
        Some(Model(Mutex::new(s)))
    }

    /// The names of its inputs, in order.
    pub fn input_names(&self) -> Vec<String> {
        self.0.lock().map(|s| s.inputs().iter().map(|i| i.name().to_string()).collect()).unwrap_or_default()
    }

    /// Run with named inputs; every output as f32, in order.
    pub fn run(&self, inputs: Vec<(&str, Input)>) -> Option<Vec<Output>> {
        let mut values: Vec<(Cow<str>, SessionInputValue)> = Vec::new();
        for (name, input) in inputs {
            let v: SessionInputValue = match input {
                Input::F32(shape, data) => Tensor::from_array((shape, data)).ok()?.into(),
                Input::I64(shape, data) => Tensor::from_array((shape, data)).ok()?.into(),
            };
            values.push((Cow::Owned(name.to_string()), v));
        }
        let mut s = self.0.lock().ok()?;
        let out = s.run(values).ok()?;
        let mut result = Vec::new();
        for (_, v) in out.iter() {
            let (shape, data) = v.try_extract_tensor::<f32>().ok()?;
            result.push((shape.to_vec(), data.to_vec()));
        }
        Some(result)
    }
}

/// Decode a file's sound as mono f32 at `rate` (from `from` seconds, for
/// `len` seconds when given).
pub fn read_sound(path: &Path, rate: u32, from: f64, len: Option<f64>) -> Option<Vec<f32>> {
    let mut cmd = crate::command("ffmpeg");
    cmd.args(["-v", "error", "-nostdin"]);
    if from > 0.0 {
        cmd.args(["-ss", &format!("{from:.3}")]);
    }
    if let Some(l) = len.filter(|l| *l > 0.0) {
        cmd.args(["-t", &format!("{l:.3}")]);
    }
    let out = cmd.arg("-i").arg(path).args(["-vn", "-ac", "1", "-ar", &rate.to_string(), "-f", "f32le", "-"]).output().ok()?;
    Some(out.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect())
}
