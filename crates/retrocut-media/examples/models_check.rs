//! Check the built-in AI models on real files (ONNX Runtime, no Python).
//!   cargo run -p retrocut-media --example models_check --profile quick -- vad <file>
use std::path::Path;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let file = Path::new(args.get(1).map_or("", |s| s.as_str()));
    let t = Instant::now();
    match args[0].as_str() {
        "vad" => {
            let sp = retrocut_media::vad::speech(file).expect("speech finding runs");
            let share = sp.iter().filter(|v| **v > 0.5).count() as f64 / sp.len().max(1) as f64;
            let mut runs = Vec::new();
            let mut on = None;
            for (i, v) in sp.iter().chain([0.0f32].iter()).enumerate() {
                let t = i as f64 * retrocut_media::vad::HOP;
                match (on, *v > 0.5) {
                    (None, true) => on = Some(t),
                    (Some(a), false) => {
                        runs.push(format!("({a:.2}, {t:.2})"));
                        on = None;
                    }
                    _ => {}
                }
            }
            println!("{:.1} s, {} values, speech share {share:.2}", t.elapsed().as_secs_f64(), sp.len());
            println!("{}", runs.iter().take(25).cloned().collect::<Vec<_>>().join(", "));
        }
        "events" => {
            let h = retrocut_media::sound_events::listen(file, 0.0, 0.0).expect("sound events run");
            let talk = h.speech.iter().filter(|v| **v > 0.5).count() as f64 / h.speech.len().max(1) as f64;
            println!("{:.1} s, {} hops, talk share {talk:.2}", t.elapsed().as_secs_f64(), h.events.len());
            let mut top = h.top.clone();
            top.sort_by(|a, b| b.2.total_cmp(&a.2));
            for (s, what, p) in top.iter().take(8) {
                println!("  {s:.2}  {what}  {p:.3}");
            }
        }
        "tokens" => {
            for q in ["racing karts on a track", "A Menu-Screen!! 2x Mario's 64"] {
                println!("{q}: {:?}", retrocut_media::clip::tokenize(q));
            }
        }
        "clean" => {
            // clean <voice> <noise> <noise dB>: mix, clean, measure against the voice.
            let sr = retrocut_media::voice_clean::SR;
            let v = retrocut_media::onnx::read_sound(file, sr, 0.0, Some(40.0)).expect("voice");
            let n = retrocut_media::onnx::read_sound(Path::new(&args[2]), sr, 30.0, Some(40.0)).expect("noise");
            let len = v.len().min(n.len());
            let rms = |x: &[f32]| (x.iter().map(|a| (*a as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt();
            let want: f64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(-10.0);
            let k = rms(&v[..len]) / rms(&n[..len]).max(1e-9) * 10f64.powf(want / 20.0);
            let mixed: Vec<f32> = (0..len).map(|i| v[i] + n[i] * k as f32).collect();
            let t = Instant::now();
            let y = retrocut_media::voice_clean::clean(&mixed).expect("cleaning runs");
            let secs = t.elapsed().as_secs_f64();
            let err = |a: &[f32]| { let e: Vec<f32> = (0..len).map(|i| a[i] - v[i]).collect(); 20.0 * (rms(&v[..len]) / rms(&e).max(1e-12)).log10() };
            println!("{:.1} s for {:.0} s of sound", secs, len as f64 / sr as f64);
            println!("voice-to-noise before: {:.1} dB, after: {:.1} dB", err(&mixed), err(&y));
            // Where nobody talks, how much is left (dB below the noise).
            let sp = retrocut_media::vad::speech(file).unwrap_or_default();
            let quiet: Vec<usize> = (0..len).filter(|i| sp.get((*i as f64 / sr as f64 / retrocut_media::vad::HOP) as usize).is_some_and(|p| *p < 0.2)).collect();
            let pick = |a: &[f32]| quiet.iter().map(|i| a[*i]).collect::<Vec<f32>>();
            println!("noise in the pauses: {:.1} dB quieter", 20.0 * (rms(&pick(&mixed)) / rms(&pick(&y)).max(1e-12)).log10());
            for (name, x) in [("mixed", &mixed), ("cleaned", &y)] {
                retrocut_media::voice_clean::write_wav(Path::new(&format!("{}/{name}.wav", std::env::temp_dir().display())), x, sr);
            }
        }
        other => panic!("unknown check {other}"),
    }
}
