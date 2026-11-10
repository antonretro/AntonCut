//! `cargo run --release -p retrocut-import --example resolve_dump -- "<project>" [out.rcproj] [timeline]`
//! Imports a Resolve project (media not probed) and prints the report.
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let name = args.get(1).map(String::as_str).unwrap_or("Top 10 2026");
    let db = retrocut_import::find_project(name).expect("project");
    if args.get(2).map(String::as_str) == Some("--fx") {
        let c = retrocut_import::db::open(&db).unwrap();
        let tl = retrocut_import::db::timelines(&c).unwrap();
        let t = tl.iter().max_by_key(|t| t.items).unwrap();
        let seq = retrocut_import::db::Reader::new(&c).sequence(&t.sequence, 0).unwrap();
        for tr in seq.video.iter() {
            for it in tr.items.iter().filter(|i| i.kind == retrocut_import::db::Kind::Generator) {
                for e in retrocut_import::blob::effects(&it.effects) {
                    println!("{} kind {} nums {:?}", it.name, e.kind, e.numbers);
                    for (k, r) in &e.raw {
                        println!("  raw {k}: {:?}", retrocut_import::blob::utf16le_strings(r));
                    }
                }
            }
        }
        return;
    }
    let probe = |_: &Path| None;
    let out = retrocut_import::import(&db, args.get(3).map(String::as_str), &probe, &std::env::temp_dir().join("retrocut-import")).expect("import");
    println!("{}", out.report.text());
    if let Some(p) = args.get(2) {
        out.project.save(Path::new(p)).expect("save");
    }
}
