//! Menu odds for moments of videos: `menu_check <video> <seconds> [<video> <seconds> ...]`.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let items: Vec<(std::path::PathBuf, f64)> = args.chunks(2).map(|c| (std::path::PathBuf::from(&c[0]), c[1].parse().unwrap_or(0.0))).collect();
    let refs: Vec<(&std::path::Path, f64)> = items.iter().map(|(p, t)| (p.as_path(), *t)).collect();
    println!("available: {}", retrocut_media::menu_spot::available());
    let t = std::time::Instant::now();
    match retrocut_media::menu_spot::menu_odds(&refs) {
        Some(odds) => {
            for ((p, t), o) in items.iter().zip(odds) {
                println!("{:.2}  {}  {} @ {t:.1}s", o, if o > retrocut_media::menu_spot::THRESHOLD { "MENU" } else { "game" }, p.file_name().unwrap().to_string_lossy());
            }
        }
        None => println!("menu spotting couldn't run"),
    }
    println!("{:.1} s", t.elapsed().as_secs_f64());
}
