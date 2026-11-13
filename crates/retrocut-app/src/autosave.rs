//! Saving happens by itself. Every change is written to the project file a
//! moment later, and again when the window closes, so there is never a
//! "save your changes?" question.
//!
//! - A project that has never been saved gets a file of its own in
//!   `Documents\AntonCut Projects`, named after the project.
//! - The first time a file is saved over in a session, the version from
//!   before is kept next to it as `<name>.backup.rcproj`.

use crate::App;
use eframe::egui;
use std::path::{Path, PathBuf};

/// Seconds after a change before it is written.
const WAIT: f64 = 1.5;

/// A file name can't hold these.
fn file_name(project: &str) -> String {
    let clean: String = project.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).collect();
    let clean = clean.trim().trim_end_matches('.').to_string();
    if clean.is_empty() { "Untitled".into() } else { clean }
}

/// The first of `name.rcproj`, `name 2.rcproj`, `name 3.rcproj`... that
/// isn't taken in `dir`.
fn free_path(dir: &Path, name: &str) -> PathBuf {
    let name = file_name(name);
    (1..)
        .map(|n| dir.join(if n == 1 { format!("{name}.rcproj") } else { format!("{name} {n}.rcproj") }))
        .find(|p| !p.exists())
        .expect("some number is free")
}

/// Where the version from before this session's first save is kept.
fn backup_path(project: &Path) -> PathBuf {
    project.with_extension("backup.rcproj")
}

/// The folder new projects are saved in.
pub(crate) fn projects_folder() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from)?;
    let documents = home.join("Documents");
    Some(if documents.is_dir() { documents } else { home }.join("AntonCut Projects"))
}

impl App {
    /// Call once a frame.
    pub(crate) fn autosave(&mut self, ctx: &egui::Context) {
        // Switched off in Preferences. Closing the window still saves.
        if self.x.settings.no_autosave {
            return;
        }
        let since = egui::Id::new("autosave-changed-at");
        if !self.dirty {
            ctx.data_mut(|d| d.remove::<f64>(since));
            return;
        }
        let now = ctx.input(|i| i.time);
        let changed_at = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(since, || now));
        // Not in the middle of a drag: that is one change, saved when it ends.
        let busy = ctx.input(|i| i.pointer.any_down());
        if now - changed_at >= WAIT && !busy {
            ctx.data_mut(|d| d.remove::<f64>(since));
            self.save_now();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
    }

    /// Write the project now, without asking anything. Used by autosave and
    /// when the window closes. An empty new project is not given a file.
    pub(crate) fn save_now(&mut self) {
        if !self.dirty {
            return;
        }
        let path = match self.path.clone() {
            Some(path) => path,
            None => {
                let p = &self.project;
                let empty = p.media.is_empty() && p.timeline.clips.is_empty() && p.script.trim().is_empty();
                let Some(dir) = projects_folder().filter(|_| !empty) else { return };
                if std::fs::create_dir_all(&dir).is_err() {
                    self.status = format!("Could not make the folder {} to save in", dir.display());
                    return;
                }
                free_path(&dir, &self.project.name)
            }
        };
        // Keep what was there before this session's first save.
        if path.is_file() && !self.autosave_backed_up.contains(&path) {
            std::fs::copy(&path, backup_path(&path)).ok();
        }
        self.autosave_backed_up.insert(path.clone());
        if let Some(stem) = path.file_stem() {
            self.project.name = stem.to_string_lossy().into_owned();
        }
        match self.project.save(&path) {
            Ok(()) => {
                let first = self.path.as_ref() != Some(&path);
                if first {
                    self.status = format!("Saved as {}", path.display());
                    self.remember(&path);
                } else {
                    self.note_saved(&path);
                }
                self.path = Some(path);
                self.dirty = false;
            }
            Err(e) => self.status = format!("Autosave failed: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_made_safe_and_never_overwrite_another_project() {
        assert_eq!(file_name("Top 10: Switch Games?"), "Top 10  Switch Games");
        assert_eq!(file_name("  "), "Untitled");
        assert_eq!(file_name("a/b\\c."), "a b c");
        let dir = std::env::temp_dir().join(format!("antoncut-autosave-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(free_path(&dir, "Untitled"), dir.join("Untitled.rcproj"));
        std::fs::write(dir.join("Untitled.rcproj"), "x").unwrap();
        assert_eq!(free_path(&dir, "Untitled"), dir.join("Untitled 2.rcproj"));
        std::fs::write(dir.join("Untitled 2.rcproj"), "x").unwrap();
        assert_eq!(free_path(&dir, "Untitled"), dir.join("Untitled 3.rcproj"));
        assert_eq!(backup_path(&dir.join("Top 10.rcproj")), dir.join("Top 10.backup.rcproj"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
