//! Opens DaVinci Resolve projects as AntonCut projects.
//!
//! Resolve keeps each project in a SQLite file
//! (`...\Resolve Projects\Users\<user>\Projects\<name>\Project.db`). This
//! crate reads it read-only and maps the timeline onto AntonCut's model.
//! Everything it can't draw the same way is listed in the [`Report`].
//!
//! How the file is laid out, and what is and isn't brought across, is
//! written up in `docs/resolve-import.md`.

pub mod autosubs;
pub mod blob;
pub mod db;
pub mod edges;
pub mod inspector;
pub mod interchange;
pub mod map;
pub mod resolvefx;
pub mod text;

pub use map::{transition_kind, Imported, Level, Note, Probe, Report};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error(transparent)]
    Db(#[from] db::DbError),
    #[error("no Resolve project called \"{0}\" (looked in {1})")]
    NoProject(String, String),
    #[error("the project has no timeline called \"{0}\". Timelines: {1}")]
    NoTimeline(String, String),
    #[error("the project has no timelines")]
    Empty,
    #[error("could not write the black gap picture: {0}")]
    Io(#[from] std::io::Error),
}

/// Where Resolve's local ("disk") database keeps projects, for every user.
pub fn project_roots() -> Vec<PathBuf> {
    let Some(appdata) = std::env::var_os("APPDATA") else { return Vec::new() };
    let users = PathBuf::from(appdata).join("Blackmagic Design/DaVinci Resolve/Support/Resolve Disk Database/Resolve Projects/Users");
    let Ok(rd) = std::fs::read_dir(&users) else { return Vec::new() };
    let mut out: Vec<PathBuf> = rd.flatten().map(|e| e.path().join("Projects")).filter(|p| p.is_dir()).collect();
    out.sort();
    out
}

/// Every Resolve project on this PC: (name, path to its Project.db).
/// Folders of projects are searched too.
pub fn list_projects() -> Vec<(String, PathBuf)> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>, depth: u32) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            let name = format!("{prefix}{}", e.file_name().to_string_lossy());
            let db = p.join("Project.db");
            if db.is_file() {
                out.push((name, db));
            } else if depth < 4 {
                walk(&p, &format!("{name}/"), out, depth + 1);
            }
        }
    }
    let mut out = Vec::new();
    for root in project_roots() {
        walk(&root, "", &mut out, 0);
    }
    out.sort_by_key(|(n, _)| n.to_lowercase());
    out
}

/// A project by name (as [`list_projects`] shows it) or a path to a
/// Project.db file or its folder.
pub fn find_project(name_or_path: &str) -> Result<PathBuf, ImportError> {
    let p = PathBuf::from(name_or_path);
    if p.is_file() {
        return Ok(p);
    }
    if p.join("Project.db").is_file() {
        return Ok(p.join("Project.db"));
    }
    let all = list_projects();
    all.iter()
        .find(|(n, _)| n == name_or_path)
        .or_else(|| all.iter().find(|(n, _)| n.eq_ignore_ascii_case(name_or_path)))
        .or_else(|| all.iter().find(|(n, _)| n.rsplit('/').next().is_some_and(|last| last.eq_ignore_ascii_case(name_or_path))))
        .map(|(_, p)| p.clone())
        .ok_or_else(|| ImportError::NoProject(name_or_path.into(), project_roots().iter().map(|r| r.display().to_string()).collect::<Vec<_>>().join("; ")))
}

/// The project's timelines: (name, number of items), biggest first.
pub fn timelines(db_path: &Path) -> Result<Vec<(String, i64)>, ImportError> {
    let c = db::open(db_path)?;
    let mut t: Vec<(String, i64)> = db::timelines(&c)?.into_iter().map(|t| (t.name, t.items)).collect();
    t.sort_by(|a, b| b.1.cmp(&a.1));
    Ok(t)
}

/// Reads a Resolve project and builds the AntonCut project.
///
/// `timeline`: which timeline to open; `None` picks the one with the most
/// items (usually the real edit, not an old "Timeline 1").
/// `probe`: reads a media file's details (ffprobe); offline files fall back
/// to what Resolve stored. `cache`: folder for the black gap picture.
pub fn import(db_path: &Path, timeline: Option<&str>, probe: Probe, cache: &Path) -> Result<Imported, ImportError> {
    let c = db::open(db_path)?;
    let list = db::timelines(&c)?;
    let pick = match timeline {
        Some(name) => list
            .iter()
            .find(|t| t.name == name)
            .or_else(|| list.iter().find(|t| t.name.eq_ignore_ascii_case(name)))
            .ok_or_else(|| ImportError::NoTimeline(name.into(), list.iter().map(|t| t.name.clone()).collect::<Vec<_>>().join(", ")))?,
        None => list.iter().max_by_key(|t| t.items).ok_or(ImportError::Empty)?,
    };
    let mut reader = db::Reader::new(&c);
    let seq = reader.sequence(&pick.sequence, 0)?;
    let gap = gap_picture(cache)?;
    let project_name = db_path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Resolve project".into());
    let name = if list.len() > 1 { format!("{project_name} - {}", pick.name) } else { project_name };
    Ok(map::build(&name, &seq, probe, &gap))
}

/// A 16×9 black PNG for empty stretches of the storyline.
pub fn gap_picture(cache: &Path) -> std::io::Result<PathBuf> {
    let path = cache.join("resolve-gap-black.png");
    if path.is_file() {
        return Ok(path);
    }
    std::fs::create_dir_all(cache)?;
    let (w, h) = (16u32, 9u32);
    let mut raw = Vec::new();
    for _ in 0..h {
        raw.push(0u8); // filter: none
        raw.extend(std::iter::repeat_n(0u8, (w * 3) as usize));
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(&raw)?;
    let idat = z.finish()?;
    let mut ihdr = Vec::new();
    ihdr.extend(w.to_be_bytes());
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, 2, 0, 0, 0]); // 8-bit RGB
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    for (tag, data) in [(b"IHDR", &ihdr), (b"IDAT", &idat), (b"IEND", &Vec::new())] {
        png.extend((data.len() as u32).to_be_bytes());
        let mut chunk = tag.to_vec();
        chunk.extend(data);
        png.extend(&chunk);
        png.extend(crc32(&chunk).to_be_bytes());
    }
    let tmp = path.with_extension("png.tmp");
    std::fs::write(&tmp, png)?;
    std::fs::rename(&tmp, &path)?;
    Ok(path)
}

fn crc32(b: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for &x in b {
        c ^= x as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_crc() {
        assert_eq!(crc32(b"IEND"), 0xae42_6082);
    }

    /// Opens Anthony's real "Top 10 2026" project when it is on this PC.
    #[test]
    fn top10_2026_if_present() {
        let Ok(db) = find_project("Top 10 2026") else { return };
        let probe = |_: &Path| None;
        let out = import(&db, None, &probe, &std::env::temp_dir().join("retrocut-import-test")).unwrap();
        let tl = &out.project.timeline;
        assert!(tl.check().is_ok());
        assert!(out.report.storyline_clips > 300, "{}", out.report.text());
        assert!(out.report.titles >= 16, "{}", out.report.text());
        assert!(out.report.transitions >= 18, "{}", out.report.text());
        println!("{}", out.report.text());
    }
}
