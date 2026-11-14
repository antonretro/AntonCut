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
    if args.get(2).map(String::as_str) == Some("--fx4") {
        let c = retrocut_import::db::open(&db).unwrap();
        let tl = retrocut_import::db::timelines(&c).unwrap();
        let t = tl.iter().max_by_key(|t| t.items).unwrap();
        let seq = retrocut_import::db::Reader::new(&c).sequence(&t.sequence, 0).unwrap();
        let mut stats: std::collections::BTreeMap<(u64, u64), (usize, f64, f64, Vec<f64>)> = Default::default();
        let mut walk = vec![seq];
        while let Some(s) = walk.pop() {
            for (k, tr) in s.video.iter().enumerate() {
                for it in &tr.items {
                    if let Some(c) = &it.compound { walk.push((**c).clone()); }
                    for e in retrocut_import::blob::effects(&it.effects) {
                        for (id, v) in &e.numbers {
                            let st = stats.entry((e.kind, *id)).or_insert((0, f64::MAX, f64::MIN, vec![]));
                            st.0 += 1; st.1 = st.1.min(*v); st.2 = st.2.max(*v);
                            if st.3.len() < 6 && !st.3.contains(v) { st.3.push(*v); }
                        }
                        if args.get(3).is_some() && e.kind == 4 && k > 0 { println!("V{} {} {:?} raw {:?}", k + 1, it.name, e.numbers, e.raw.keys().collect::<Vec<_>>()); }
                    }
                }
            }
        }
        for ((k, id), (n, lo, hi, ex)) in stats { println!("effect {k} param {id}: n={n} min={lo:.4} max={hi:.4} e.g. {ex:?}"); }
        return;
    }
    let probe = |_: &Path| None;
    let out = retrocut_import::import(&db, args.get(3).map(String::as_str), &probe, &std::env::temp_dir().join("retrocut-import")).expect("import");
    println!("{}", out.report.text());
    if let Some(p) = args.get(2) {
        out.project.save(Path::new(p)).expect("save");
    }
}
