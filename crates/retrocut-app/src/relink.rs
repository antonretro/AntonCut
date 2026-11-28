//! Finds footage that was moved or renamed out from under a project.
//!
//! A missing file is looked for by name: next to the project first, then in
//! the linked library folders, the folders the files used to be in, the
//! user's own folders, and last every drive. A file only counts as found
//! when its length and picture size match what the project remembers, so a
//! different file with the same name is never linked by mistake.

use retrocut_core::{MediaId, MediaItem, Project};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

const MAX_DEPTH: usize = 14;
/// Folders are read on this many threads at once.
const THREADS: usize = 8;
/// Folders that never hold footage and take a long time to walk.
const SKIP: [&str; 12] = [
    "windows", "program files", "program files (x86)", "programdata", "appdata", "node_modules", ".git", "target",
    "system volume information", "$recycle.bin", "windowsapps", "winsxs",
];

/// A clip's file that isn't there. A built-in background never is.
pub fn is_lost(path: &Path) -> bool {
    !path.is_file() && !retrocut_media::background::is_generated(path) && !retrocut_core::effects::is_layer(path)
}

/// A clip remembered on its side: the file is now read as `probed` but the
/// project still holds `stored` with width and height swapped. Phones film
/// upright by saving the picture sideways with a note to turn it; projects
/// made before AntonCut read that note kept the sideways size, so the clip
/// showed small and squashed.
pub fn turned(stored: (u32, u32), probed: (u32, u32)) -> bool {
    stored.0 != stored.1 && stored == (probed.1, probed.0)
}

/// The video clips of `media` (id, path, remembered size) whose file is now
/// read as the other way up, with the size to use instead. Reads every
/// file's details (70-90 ms each on a USB drive), so run it off the window.
pub fn upright_sizes(media: Vec<(MediaId, PathBuf, (u32, u32))>) -> Vec<(MediaId, u32, u32)> {
    media
        .into_iter()
        .filter(|(_, p, _)| p.is_file())
        .filter_map(|(id, p, stored)| {
            let info = retrocut_media::probe(&p).ok()?;
            (info.has_video && !info.still && turned(stored, (info.width, info.height))).then_some((id, info.width, info.height))
        })
        .collect()
}

pub fn missing(project: &Project) -> Vec<MediaId> {
    // Built-in backgrounds have no file to find.
    project.media.iter().filter(|m| is_lost(&m.path)).map(|m| m.id).collect()
}

/// Where to look, nearest first. Every drive is only on the list when
/// `everywhere` is set: that search can take minutes on big drives.
pub fn search_roots(project: &Project, project_file: Option<&Path>, libraries: &[PathBuf], everywhere: bool) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut add = |p: Option<PathBuf>| {
        if let Some(p) = p.filter(|p| p.is_dir() && !roots.contains(p)) {
            roots.push(p);
        }
    };
    add(project_file.and_then(Path::parent).map(Path::to_path_buf));
    for lib in libraries {
        add(Some(lib.clone()));
    }
    // The nearest folder that still exists above each missing file.
    for m in project.media.iter().filter(|m| is_lost(&m.path)) {
        add(m.path.ancestors().skip(1).find(|a| a.is_dir() && a.parent().is_some()).map(Path::to_path_buf));
    }
    add(std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from));
    #[cfg(windows)]
    if everywhere {
        for letter in b'A'..=b'Z' {
            add(Some(PathBuf::from(format!("{}:\\", letter as char))));
        }
    }
    roots
}

fn walk(dir: &Path, depth: usize, wanted: &HashMap<String, Vec<usize>>, done: &[PathBuf], stop: &AtomicBool, hits: &mut Vec<(usize, PathBuf)>) {
    if stop.load(Relaxed) || done.iter().any(|d| d == dir) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            if depth < MAX_DEPTH && !name.starts_with('$') && !SKIP.contains(&name.as_str()) {
                walk(&entry.path(), depth + 1, wanted, done, stop, hits);
            }
        } else if let Some(which) = wanted.get(&name) {
            hits.extend(which.iter().map(|i| (*i, entry.path())));
        }
    }
}

/// The folders in `dir` worth looking in. Wanted files in `dir` itself go
/// to `hits`.
fn folders(dir: &Path, wanted: &HashMap<String, Vec<usize>>, done: &[PathBuf], hits: &mut Vec<(usize, PathBuf)>) -> Vec<PathBuf> {
    let mut found = Vec::new();
    if done.iter().any(|d| d == dir) {
        return found;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return found };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            if !name.starts_with('$') && !SKIP.contains(&name.as_str()) {
                found.push(entry.path());
            }
        } else if let Some(which) = wanted.get(&name) {
            hits.extend(which.iter().map(|i| (*i, entry.path())));
        }
    }
    found
}

/// Walks everything under `root` on several threads at once. The top two
/// levels are listed first and their folders shared out, so one huge folder
/// doesn't leave the other threads with nothing to do.
fn walk_root(root: &Path, wanted: &HashMap<String, Vec<usize>>, done: &[PathBuf], stop: &AtomicBool) -> Vec<(usize, PathBuf)> {
    let mut hits = Vec::new();
    let mut queue = Vec::new();
    for dir in folders(root, wanted, done, &mut hits) {
        queue.extend(folders(&dir, wanted, done, &mut hits));
    }
    let queue = std::sync::Mutex::new(queue);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..THREADS)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let Some(dir) = queue.lock().ok().and_then(|mut q| q.pop()) else { break };
                        walk(&dir, 2, wanted, done, stop, &mut mine);
                    }
                    mine
                })
            })
            .collect();
        for worker in workers {
            hits.extend(worker.join().unwrap_or_default());
        }
    });
    hits
}

/// True when the file at `path` is the one the project remembers.
fn same_file(item: &MediaItem, path: &Path) -> bool {
    let Ok(info) = retrocut_media::probe(path) else { return false };
    let size = !item.has_video || (info.width, info.height) == (item.width, item.height);
    let length = item.still || info.duration.is_some_and(|d| (d - item.duration.secs()).abs() < 0.1);
    size && length && info.has_video == item.has_video && info.has_audio == item.has_audio
}

/// Look for each missing item. Returns the new path for every one found.
/// Stops early once everything is found, so the whole PC is only searched
/// when the nearer places didn't have it.
pub fn search(lost: &[MediaItem], roots: &[PathBuf], stop: &AtomicBool) -> Vec<(MediaId, PathBuf)> {
    let mut wanted: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, m) in lost.iter().enumerate() {
        if let Some(name) = m.path.file_name() {
            wanted.entry(name.to_string_lossy().to_lowercase()).or_default().push(i);
        }
    }
    let mut found: Vec<Option<PathBuf>> = vec![None; lost.len()];
    let mut done: Vec<PathBuf> = Vec::new();
    for root in roots {
        let hits = walk_root(root, &wanted, &done, stop);
        done.push(root.clone());
        for (i, path) in hits {
            if found[i].is_none() && same_file(&lost[i], &path) {
                found[i] = Some(path);
            }
        }
        if stop.load(Relaxed) || found.iter().all(Option::is_some) {
            break;
        }
    }
    lost.iter().zip(found).filter_map(|(m, path)| Some((m.id, path?))).collect()
}

/// Point the project at the new places.
pub fn apply(project: &mut Project, found: &[(MediaId, PathBuf)]) {
    for (id, path) in found {
        if let Some(m) = project.media.iter_mut().find(|m| m.id == *id) {
            m.path = path.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_clip_remembered_on_its_side_is_turned_upright() {
        // Remembered as 1920x1080, read now as the upright 1080x1920.
        assert!(turned((1920, 1080), (1080, 1920)));
        // Same size, a square, or a different size altogether: left alone.
        assert!(!turned((1920, 1080), (1920, 1080)));
        assert!(!turned((1080, 1080), (1080, 1080)));
        assert!(!turned((1920, 1080), (720, 1280)));
    }

    #[test]
    fn walking_finds_a_moved_file_by_name_and_skips_system_folders() {
        let dir = std::env::temp_dir().join(format!("retrocut-relink-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("moved/deeper")).unwrap();
        std::fs::create_dir_all(dir.join("node_modules")).unwrap();
        std::fs::write(dir.join("moved/deeper/Clip One.MP4"), b"x").unwrap();
        std::fs::write(dir.join("node_modules/clip one.mp4"), b"x").unwrap();
        let wanted = HashMap::from([("clip one.mp4".to_string(), vec![0])]);
        let mut hits = Vec::new();
        walk(&dir, 0, &wanted, &[], &AtomicBool::new(false), &mut hits);
        // A folder that was searched already is not searched twice.
        let mut again = Vec::new();
        walk(&dir, 0, &wanted, &[dir.join("moved")], &AtomicBool::new(false), &mut again);
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].1.ends_with("moved/deeper/Clip One.MP4"));
        assert!(again.is_empty());
    }
}
