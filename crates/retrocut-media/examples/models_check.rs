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
        other => panic!("unknown check {other}"),
    }
}
