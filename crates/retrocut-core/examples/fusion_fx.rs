//! Prints the ffmpeg filter graph AntonCut builds for one of the transitions
//! rebuilt from Resolve's Fusion templates, from `[a]` to `[b]`:
//! `cargo run -p retrocut-core --example fusion_fx -- fu-slide-right 1920 1080 60 1.0`.
//! With no id, lists the ids.

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let num = |i: usize, default: f64| args.get(i).and_then(|v| v.parse().ok()).unwrap_or(default);
    match args.get(1) {
        Some(kind) => {
            let size = (num(2, 1920.0) as u32, num(3, 1080.0) as u32);
            match retrocut_core::fusion_fx::graph(kind, "a", "b", size, (num(4, 60.0) as u32, 1), num(5, 1.0)) {
                Some(g) => println!("{g}"),
                None => eprintln!("{kind} is not one of these transitions"),
            }
        }
        None => {
            for (id, name) in retrocut_core::fusion_fx::kinds() {
                println!("{id}\t{name}");
            }
        }
    }
}
