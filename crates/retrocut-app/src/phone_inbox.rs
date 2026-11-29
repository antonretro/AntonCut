//! Phone inbox: videos and photos the AntonDrop companion app saves into a
//! folder on this PC are brought into the open project's Media pool.
//!
//! Opt-in (Preferences > Phone). AntonDrop writes into dated subfolders
//! (YYYY-MM-DD), keeping unfinished data under a hidden `.antondrop` folder
//! and renaming it into place only when whole. We still skip `.part` files
//! and anything whose size is still changing. What was brought in is
//! remembered per project, and files already in the folder when the switch
//! was first turned on for that project are never imported.

use crate::App;
use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_secs(4);
const MEDIA: &[&str] = &["mp4", "mov", "m4v", "mkv", "webm", "avi", "png", "jpg", "jpeg", "heic", "webp", "gif", "bmp"];

#[derive(Default)]
pub struct State {
    last: Option<Instant>,
    /// Sizes seen at the previous poll: a file is whole when it hasn't grown since.
    prev: HashMap<String, u64>,
    /// The project this `prev` belongs to.
    key: Option<String>,
}

/// Where the inbox is when the user hasn't picked a folder.
pub fn default_dir() -> PathBuf {
    let footage = PathBuf::from(r"E:\01 Footage Library\Inbox");
    if footage.is_dir() {
        return footage;
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default();
    home.join("Videos").join("AntonDrop")
}

fn is_media(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    !lower.starts_with('.') && !lower.ends_with(".part") && Path::new(&lower).extension().and_then(|e| e.to_str()).is_some_and(|e| MEDIA.contains(&e))
}

/// Every finished-looking media file under `root` (names and sizes only):
/// relative path with `/`, and byte size. Hidden folders (`.antondrop`) are skipped.
pub fn list(root: &Path) -> Vec<(String, u64)> {
    fn walk(dir: &Path, rel: &str, depth: u32, out: &mut Vec<(String, u64)>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let Ok(meta) = e.metadata() else { continue };
            let here = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            if meta.is_dir() {
                if !name.starts_with('.') && depth < 3 {
                    walk(&e.path(), &here, depth + 1, out);
                }
            } else if meta.is_file() && is_media(&name) {
                out.push((here, meta.len()));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, "", 0, &mut out);
    out.sort();
    out
}

/// Files to bring in now: not seen before, not empty, and the same size as
/// at the previous poll (so no longer being written).
pub fn ready(listing: &[(String, u64)], seen: &HashSet<String>, prev: &HashMap<String, u64>) -> Vec<String> {
    listing.iter().filter(|(n, s)| *s > 0 && !seen.contains(n) && prev.get(n) == Some(s)).map(|(n, _)| n.clone()).collect()
}

impl App {
    /// Once a frame: every few seconds look in the phone inbox and import
    /// what's new into the open project.
    pub(crate) fn phone_inbox_tick(&mut self, ctx: &egui::Context) {
        if !self.x.settings.phone_inbox || crate::settings::is_read_only() {
            return;
        }
        ctx.request_repaint_after(POLL);
        if self.h.phone.last.is_some_and(|t| t.elapsed() < POLL) {
            return;
        }
        self.h.phone.last = Some(Instant::now());
        let root = self.x.settings.phone_dir.clone().unwrap_or_else(default_dir);
        if !root.is_dir() {
            return;
        }
        let key = self.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
        let listing = list(&root);
        if self.h.phone.key.as_deref() != Some(&key) {
            self.h.phone.key = Some(key.clone());
            self.h.phone.prev.clear();
        }
        if !self.x.settings.phone_seen.contains_key(&key) {
            // What's already there stays there.
            self.x.settings.phone_seen.insert(key, listing.iter().map(|(n, _)| n.clone()).collect());
            self.x.settings.save();
            self.h.phone.prev = listing.into_iter().collect();
            return;
        }
        let seen: HashSet<String> = self.x.settings.phone_seen.get(&key).map(|v| v.iter().cloned().collect()).unwrap_or_default();
        let go = ready(&listing, &seen, &self.h.phone.prev);
        self.h.phone.prev = listing.into_iter().collect();
        if go.is_empty() {
            return;
        }
        let paths: Vec<PathBuf> = go.iter().map(|n| root.join(n)).collect();
        if let Some(list) = self.x.settings.phone_seen.get_mut(&key) {
            list.extend(go.iter().cloned());
        }
        self.x.settings.save();
        let first = Path::new(&go[0]).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        self.status = if go.len() == 1 { format!("Added {first} from your phone") } else { format!("Added {first} and {} more from your phone", go.len() - 1) };
        self.import(paths, ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_finished_media_counts() {
        assert!(is_media("IMG_0074.MOV"));
        assert!(is_media("a.jpg"));
        assert!(!is_media("IMG_0074.MOV.part"));
        assert!(!is_media(".hidden.mp4"));
        assert!(!is_media("notes.txt"));
    }

    #[test]
    fn new_files_wait_until_they_stop_growing() {
        let l = vec![("2026-11-29/a.mov".to_string(), 100), ("2026-11-29/b.mov".to_string(), 50), ("old.mov".to_string(), 9), ("e.mov".to_string(), 0)];
        let seen: HashSet<String> = ["old.mov".to_string()].into();
        let mut prev = HashMap::new();
        assert!(ready(&l, &seen, &prev).is_empty());
        prev.insert("2026-11-29/a.mov".to_string(), 100);
        prev.insert("2026-11-29/b.mov".to_string(), 40);
        prev.insert("old.mov".to_string(), 9);
        prev.insert("e.mov".to_string(), 0);
        assert_eq!(ready(&l, &seen, &prev), ["2026-11-29/a.mov"]);
    }

    #[test]
    fn listing_skips_the_hidden_antondrop_folder_and_part_files() {
        let dir = std::env::temp_dir().join(format!("phone_inbox_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("2026-11-29")).unwrap();
        std::fs::create_dir_all(dir.join(".antondrop")).unwrap();
        std::fs::write(dir.join("2026-11-29/IMG_1.MOV"), b"abc").unwrap();
        std::fs::write(dir.join("2026-11-29/IMG_2.MOV.part"), b"abc").unwrap();
        std::fs::write(dir.join(".antondrop/IMG_3.MOV"), b"abc").unwrap();
        let got = list(&dir);
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(got, [("2026-11-29/IMG_1.MOV".to_string(), 3)]);
    }
}
