//! Saving happens by itself. Every change is written to the project file a
//! moment later, and again when the window closes, so there is never a
//! "save your changes?" question.
//!
//! - A project that has never been saved gets a file of its own in
//!   `Documents\AntonCut Projects`, named after the project.
//! - The first time a file is saved over in a session, the version from
//!   before is kept next to it as `<name>.backup.rcproj`.
//! - Every 10 minutes of editing, and on closing, a copy goes into a
//!   `<name> versions` folder beside the project, stamped with the time.
//!   The newest 10 are kept. File ▸ Versions… lists and opens them.

use crate::{App, DIM, TEXT};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
use std::time::{Duration, Instant, SystemTime};

/// Seconds after a change before it is written.
const WAIT: f64 = 1.5;
/// Editing time between kept versions.
const VERSION_EVERY: Duration = Duration::from_secs(10 * 60);
/// Versions kept per project; older ones are deleted.
const KEEP_VERSIONS: usize = 10;

/// Minutes this PC's clock is ahead of UTC, so version names show the time
/// on the wall. Learned once at start (see `learn_local_offset`); until
/// then, and if that fails, names use UTC.
static UTC_OFFSET_MIN: AtomicI32 = AtomicI32::new(0);

/// Ask Windows for the local time zone's offset, in the background, so
/// starting up never waits for it. (The standard library has no local time.)
pub(crate) fn learn_local_offset() {
    #[cfg(windows)]
    std::thread::spawn(|| {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", "[int][TimeZoneInfo]::Local.GetUtcOffset([DateTime]::Now).TotalMinutes"]);
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        if let Some(min) = cmd.output().ok().and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<i32>().ok()) {
            UTC_OFFSET_MIN.store(min, Relaxed);
        }
    });
}

/// "2026-11-13 14-05" for a moment in seconds since 1970 (UTC), shifted by
/// `offset_min`. Dashes, not colons, so it can be part of a file name; it
/// sorts in time order as text.
pub(crate) fn stamp(unix_secs: i64, offset_min: i32) -> String {
    let local = unix_secs + offset_min as i64 * 60;
    let (y, m, d) = crate::library::civil(local.div_euclid(86_400));
    let in_day = local.rem_euclid(86_400);
    format!("{y}-{m:02}-{d:02} {:02}-{:02}", in_day / 3600, in_day % 3600 / 60)
}

fn stamp_now() -> String {
    let secs = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    stamp(secs, UTC_OFFSET_MIN.load(Relaxed))
}

/// The folder a project's versions are kept in: `<folder>\<name> versions`.
pub(crate) fn versions_dir(project: &Path) -> PathBuf {
    let stem = project.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    project.parent().unwrap_or(Path::new("")).join(format!("{stem} versions"))
}

/// A project that is itself a kept version (it sits in a versions folder),
/// so it doesn't get versions of its own.
fn is_inside_versions(project: &Path) -> bool {
    project.parent().and_then(Path::file_name).is_some_and(|n| n.to_string_lossy().ends_with(" versions"))
}

/// `<name> 2026-11-13 14-05.acproj` (or legacy `.rcproj`) for a project named `name`.
fn version_stamp<'a>(file: &'a str, name: &str) -> Option<&'a str> {
    let tail = file.strip_prefix(name)?.strip_prefix(' ')?;
    let rest = tail.strip_suffix(".acproj").or_else(|| tail.strip_suffix(".rcproj"))?;
    // "dddd-dd-dd dd-dd"
    let valid = rest.len() == 16 && rest.chars().enumerate().all(|(i, c)| match i {
        4 | 7 | 13 => c == '-',
        10 => c == ' ',
        _ => c.is_ascii_digit(),
    });
    valid.then_some(rest)
}

fn is_version_of(file: &str, name: &str) -> bool {
    version_stamp(file, name).is_some()
}

/// The versions to delete so only the newest `keep` remain. The time is in
/// the name, so name order is time order.
pub(crate) fn to_prune(names: &[String], keep: usize) -> Vec<String> {
    let mut sorted = names.to_vec();
    sorted.sort();
    let extra = sorted.len().saturating_sub(keep);
    sorted.truncate(extra);
    sorted
}

/// A project's kept versions, newest first: (file, its time as named, size in bytes).
pub(crate) fn list_versions(project: &Path) -> Vec<(PathBuf, String, u64)> {
    let name = project.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let Ok(dir) = std::fs::read_dir(versions_dir(project)) else { return Vec::new() };
    let mut found: Vec<(PathBuf, String, u64)> = dir
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().into_owned();
            let when = version_stamp(&file, &name)?.to_string();
            Some((e.path(), when, e.metadata().map_or(0, |m| m.len())))
        })
        .collect();
    found.sort_by(|a, b| b.1.cmp(&a.1));
    found
}

/// "2026-11-13 14-05" as people write it: "2026-11-13 14:05".
fn readable(when: &str) -> String {
    match when.rsplit_once('-') {
        Some((head, min)) if when.len() == 16 => format!("{head}:{min}"),
        _ => when.to_string(),
    }
}

/// A file name can't hold these.
fn file_name(project: &str) -> String {
    let clean: String = project.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).collect();
    let clean = clean.trim().trim_end_matches('.').to_string();
    if clean.is_empty() { "Untitled".into() } else { clean }
}

/// The first of `name.acproj`, `name 2.acproj`, `name 3.acproj`... that
/// isn't taken in `dir`.
fn free_path(dir: &Path, name: &str) -> PathBuf {
    let name = file_name(name);
    (1..)
        .map(|n| dir.join(if n == 1 { format!("{name}.acproj") } else { format!("{name} {n}.acproj") }))
        .find(|p| !p.exists())
        .expect("some number is free")
}

/// Where the version from before this session's first save is kept.
fn backup_path(project: &Path) -> PathBuf {
    project.with_extension("backup.acproj")
}

/// The folder new projects are saved in.
pub(crate) fn projects_folder() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from)?;
    let documents = home.join("Documents");
    Some(if documents.is_dir() { documents } else { home }.join("AntonCut Projects"))
}

/// Write a project to its file without asking anything. One that has never
/// been saved gets a file in the projects folder, named after it; an empty
/// new project is not given a file (`Ok(None)`). Gives the file written and
/// whether that was the project's first save. `backed_up` is the files
/// already backed up this session: the first time one is saved over, what
/// was there before is kept beside it.
///
/// It works on any open project, on screen or in another tab.
pub(crate) fn write_project(project: &mut retrocut_core::Project, path: &Option<PathBuf>, backed_up: &mut std::collections::HashSet<PathBuf>) -> Result<Option<(PathBuf, bool)>, String> {
    let to = match path.clone() {
        Some(path) => path,
        None => {
            let empty = project.media.is_empty() && project.timeline.clips.is_empty() && project.script.trim().is_empty();
            let Some(dir) = projects_folder().filter(|_| !empty) else { return Ok(None) };
            if std::fs::create_dir_all(&dir).is_err() {
                return Err(format!("Could not make the folder {} to save in", dir.display()));
            }
            free_path(&dir, &project.name)
        }
    };
    // Keep what was there before this session's first save.
    if to.is_file() && !backed_up.contains(&to) {
        std::fs::copy(&to, backup_path(&to)).ok();
    }
    backed_up.insert(to.clone());
    if let Some(stem) = to.file_stem() {
        project.name = stem.to_string_lossy().into_owned();
    }
    project.save(&to).map_err(|e| format!("Autosave failed: {e}"))?;
    let first = path.as_ref() != Some(&to);
    Ok(Some((to, first)))
}

/// Keep `project` (not yet saved anywhere) as a version of the file `path`.
pub(crate) fn keep_project_as_version(path: &Path, project: &retrocut_core::Project) {
    let dir = versions_dir(path);
    if std::fs::create_dir_all(&dir).is_ok() {
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut to = dir.join(format!("{name} {}.acproj", stamp_now()));
        if to.exists() {
            // Never over another version kept this minute.
            to = dir.join(format!("{name} {} (mine).acproj", stamp_now()));
        }
        project.save(&to).ok();
    }
}

/// Copy a saved project file into its versions folder, then delete all but
/// the newest few. Quiet: a version is a safety net, not news.
pub(crate) fn keep_version_of(path: &Path) {
    if !path.is_file() || is_inside_versions(path) {
        return;
    }
    let dir = versions_dir(path);
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if std::fs::copy(path, dir.join(format!("{name} {}.acproj", stamp_now()))).is_err() {
        return;
    }
    let names: Vec<String> = list_versions(path).into_iter().filter_map(|(p, ..)| p.file_name().map(|n| n.to_string_lossy().into_owned())).collect();
    for old in to_prune(&names, KEEP_VERSIONS) {
        std::fs::remove_file(dir.join(old)).ok();
    }
}

impl App {
    /// Call once a frame.
    /// Asks before the window closes with changes not yet saved: save them,
    /// throw them away, or stay. With nothing unsaved the window just closes.
    pub(crate) fn exit_confirm(&mut self, ctx: &egui::Context) {
        use std::sync::atomic::Ordering::Relaxed;
        if self.windowless {
            return;
        }
        if ctx.input(|i| i.viewport().close_requested()) && !EXIT_DECIDED.load(Relaxed) && (self.dirty || self.tabs.any_dirty()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            EXIT_ASKING.store(true, Relaxed);
        }
        if !EXIT_ASKING.load(Relaxed) {
            return;
        }
        let mut choice = None;
        let modal = egui::Modal::new(egui::Id::new("exit-confirm")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading("Save your changes before closing?");
            ui.add_space(4.0);
            ui.label(format!("\"{}\" has changes that are not saved yet.", self.project.name));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Save and close").clicked() {
                    choice = Some(true);
                }
                if ui.button("Close without saving").clicked() {
                    choice = Some(false);
                }
                if ui.button("Cancel").clicked() {
                    EXIT_ASKING.store(false, Relaxed);
                }
            });
        });
        if modal.should_close() {
            EXIT_ASKING.store(false, Relaxed);
        }
        if let Some(save) = choice {
            EXIT_DISCARD.store(!save, Relaxed);
            EXIT_DECIDED.store(true, Relaxed);
            EXIT_ASKING.store(false, Relaxed);
            // Closing runs `on_exit`, which saves everything unless told not to.
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    pub(crate) fn autosave(&mut self, ctx: &egui::Context) {
        // Switched off in Preferences. Closing the window still saves.
        // Not while asking which version to keep (`instances::conflict_window`).
        // Nor while recording (quiet mode): it saves once the recording stops.
        if self.x.settings.no_autosave || self.windowless || self.inst.conflict || retrocut_media::quiet::on() {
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
        // Where you are in it, kept with each save.
        self.remember_view();
        if !self.dirty {
            return;
        }
        self.keep_outside_version();
        match write_project(&mut self.project, &self.path, &mut self.autosave_backed_up) {
            Ok(None) => {}
            Ok(Some((path, first))) => {
                if first {
                    self.status = format!("Saved as {}", path.display());
                    self.remember(&path);
                } else {
                    self.note_saved(&path);
                }
                self.path = Some(path);
                self.dirty = false;
                self.saved_at = Some(std::time::Instant::now());
                // Ten minutes after the first unkept save, keep a version.
                let since = *self.version_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= VERSION_EVERY {
                    self.keep_version();
                }
            }
            Err(e) => self.status = e,
        }
    }

    /// Keep a version of the open project (see `keep_version_of`).
    pub(crate) fn keep_version(&mut self) {
        self.version_since = None;
        if let Some(path) = self.path.clone() {
            keep_version_of(&path);
        }
    }

    /// File ▸ Versions…: the kept versions of the open project.
    pub(crate) fn versions_window(&mut self, ctx: &egui::Context) {
        if !self.versions_open {
            return;
        }
        let mut open = true;
        let mut pick = None;
        egui::Window::new("Versions").open(&mut open).collapsible(false).resizable(false).default_width(420.0).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).show(ctx, |ui| {
            let Some(path) = self.path.clone() else {
                ui.label(egui::RichText::new("This project hasn't been saved yet, so it has no versions.").color(DIM));
                return;
            };
            ui.label(egui::RichText::new("A copy is kept every 10 minutes of editing and when AntonCut closes. The newest 10 stay.").color(DIM));
            ui.add_space(6.0);
            // Read again only every couple of seconds, not every repaint.
            let id = egui::Id::new("versions-list");
            let now = ui.input(|i| i.time);
            let list = match ui.data(|d| d.get_temp::<(f64, Vec<(PathBuf, String, u64)>)>(id)) {
                Some((at, list)) if now - at < 2.0 => list,
                _ => {
                    let list = list_versions(&path);
                    ui.data_mut(|d| d.insert_temp(id, (now, list.clone())));
                    list
                }
            };
            if list.is_empty() {
                ui.label(egui::RichText::new("None yet. The first one is kept after 10 minutes of editing.").color(TEXT));
            }
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                egui::Grid::new("versions").num_columns(4).spacing([14.0, 6.0]).show(ui, |ui| {
                    for (file, when, size) in &list {
                        ui.label(egui::RichText::new(readable(when)).color(TEXT));
                        ui.label(egui::RichText::new(crate::library::size_text(*size)).color(DIM));
                        if ui.button("Open this version").on_hover_text("Opens the copy itself. Your project file is not changed.").clicked() {
                            pick = Some(file.clone());
                        }
                        if ui.button("Show in folder").clicked() {
                            #[cfg(windows)]
                            std::process::Command::new("explorer").arg("/select,").arg(file).spawn().ok();
                        }
                        ui.end_row();
                    }
                });
            });
        });
        self.versions_open = open;
        if let Some(file) = pick {
            // Whatever was being edited is written first, so nothing is lost.
            self.save_now();
            self.open(file.clone());
            if let Some(stem) = file.file_stem() {
                // The title bar then says which version this is.
                self.project.name = stem.to_string_lossy().into_owned();
            }
            self.status = "Opened a kept version. Changes go into that copy; your project file is untouched.".into();
            self.versions_open = false;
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
        assert_eq!(free_path(&dir, "Untitled"), dir.join("Untitled.acproj"));
        std::fs::write(dir.join("Untitled.acproj"), "x").unwrap();
        assert_eq!(free_path(&dir, "Untitled"), dir.join("Untitled 2.acproj"));
        std::fs::write(dir.join("Untitled 2.acproj"), "x").unwrap();
        assert_eq!(free_path(&dir, "Untitled"), dir.join("Untitled 3.acproj"));
        assert_eq!(backup_path(&dir.join("Top 10.acproj")), dir.join("Top 10.backup.acproj"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn only_the_newest_ten_versions_are_kept() {
        let names: Vec<String> = (1..=13).rev().map(|m| format!("Vid 2026-11-{m:02} 09-30.rcproj")).collect();
        let gone = to_prune(&names, 10);
        assert_eq!(gone, ["Vid 2026-11-01 09-30.rcproj", "Vid 2026-11-02 09-30.rcproj", "Vid 2026-11-03 09-30.rcproj"]);
        assert!(to_prune(&names[..10], 10).is_empty());
        assert!(to_prune(&[], 10).is_empty());
        // Same day: the time decides.
        let day = ["V 2026-11-13 14-05.rcproj".to_string(), "V 2026-11-13 09-59.rcproj".into()];
        assert_eq!(to_prune(&day, 1), ["V 2026-11-13 09-59.rcproj"]);
    }

    #[test]
    fn versions_are_named_and_found_by_time() {
        // 2026-11-13 14:05 UTC.
        let secs = 1_794_578_700;
        assert_eq!(stamp(secs, 0), "2026-11-13 14-05");
        assert_eq!(stamp(secs, 60), "2026-11-13 15-05");
        assert_eq!(stamp(secs, -15 * 60), "2026-11-12 23-05");
        assert!(is_version_of("My vid 2026-11-13 14-05.acproj", "My vid"));
        assert!(is_version_of("My vid 2026-11-13 14-05.rcproj", "My vid"));
        assert!(!is_version_of("My vid 2.acproj", "My vid"));
        assert!(!is_version_of("My video 2026-11-13 14-05.acproj", "My vid"));
        assert_eq!(readable("2026-11-13 14-05"), "2026-11-13 14:05");
        let p = Path::new("C:/p/My vid.acproj");
        assert_eq!(versions_dir(p), Path::new("C:/p").join("My vid versions"));
        assert!(is_inside_versions(&versions_dir(p).join("My vid 2026-11-13 14-05.acproj")));
        assert!(!is_inside_versions(p));
    }

    #[test]
    fn the_versions_folder_lists_only_versions_newest_first() {
        let dir = std::env::temp_dir().join(format!("antoncut-versions-{}", std::process::id()));
        let vdir = dir.join("Clip versions");
        std::fs::create_dir_all(&vdir).unwrap();
        for d in 1..=12 {
            std::fs::write(vdir.join(format!("Clip 2026-10-{d:02} 10-00.rcproj")), "old").unwrap();
        }
        std::fs::write(vdir.join("notes.txt"), "not a version").unwrap();
        let listed = list_versions(&dir.join("Clip.rcproj"));
        assert_eq!(listed.len(), 12);
        assert_eq!(listed[0].1, "2026-10-12 10-00");
        std::fs::remove_dir_all(&dir).ok();
    }
}

/// The closing question is on screen.
static EXIT_ASKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The closing question has been answered, so the window may close.
static EXIT_DECIDED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The answer was "Close without saving".
static EXIT_DISCARD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether closing should leave the project files untouched.
pub(crate) fn exit_discards() -> bool {
    EXIT_DISCARD.load(std::sync::atomic::Ordering::Relaxed)
}
