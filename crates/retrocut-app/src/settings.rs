//! App settings kept between runs: recent projects, the linked footage
//! folders and the backdrop pictures. Plain JSON in the user's app-data folder.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const MAX_RECENT: usize = 12;

/// Set by the windowless mode so pictures and tests never write the user's
/// settings file (the recent list, for one, is saved on every open).
static READ_ONLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Stop `Settings::save` writing anything, for the rest of this run.
/// Whether this process never writes the user's files (the windowless mode).
pub fn is_read_only() -> bool {
    READ_ONLY.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn read_only() {
    READ_ONLY.store(true, std::sync::atomic::Ordering::Relaxed);
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// How AI edits are shown as they happen: 0 full, 1 subtle, 2 off (`ai_fx.rs`).
    pub ai_effects: u8,
    /// Newest first.
    pub recent: Vec<PathBuf>,
    /// Folders the Library page lists footage from. Files stay where they are.
    pub libraries: Vec<PathBuf>,
    /// Pictures offered in the Backdrop menu.
    pub backdrops: Vec<PathBuf>,
    /// The frame rate picked last, used for new projects. It only changes
    /// when the user picks another one.
    pub fps: Option<(u32, u32)>,
    /// The first-run questions have been answered (or skipped).
    pub onboarded: bool,
    /// "youtube", "shorts" or "both": what new projects start as.
    pub makes: Option<String>,
    /// Bring in videos the AntonDrop phone app saves into `phone_dir`.
    pub phone_inbox: bool,
    /// The phone inbox folder; `None` = the default (see `phone_inbox.rs`).
    pub phone_dir: Option<PathBuf>,
    /// Per project (its path, "" when unsaved): inbox files already brought
    /// in, or that were there before the switch was first turned on.
    pub phone_seen: std::collections::BTreeMap<String, Vec<String>>,
    /// Don't ask GitHub for a newer version when the app starts.
    pub no_update_check: bool,
    /// Count alpha and beta versions as updates.
    pub update_previews: bool,
    /// The version last opened here, so What's new shows once per version.
    pub seen_version: String,
    /// Don't save changes by themselves while working (the last changes are
    /// still saved when the window closes). Named so `false` is the default.
    pub no_autosave: bool,
    /// The start-up tune: 0 off (the default), 1 quiet, 2 as made. Off by
    /// default: a sound every time a work app opens wears thin.
    pub startup_sound: u8,
    /// Don't make editing copies (proxies) by themselves. Named so `false`,
    /// making them, is the default.
    pub no_auto_proxies: bool,
    /// How fast you talk, in words a minute, measured from your captioned
    /// recordings (see `captions::speaking_pace`), and how many words it was
    /// measured on. Times scripts in projects you haven't recorded for yet.
    pub speaking_pace: Option<f32>,
    pub pace_words: u32,
    /// Graphics API, read at start-up: 0 Automatic (Vulkan if there is a
    /// Vulkan card, else DirectX 12), 1 Vulkan, 2 DirectX 12.
    pub graphics: u8,
    /// The accent colour picked in Preferences; `None` is Anton Retro red.
    pub accent: Option<[u8; 3]>,
    /// The folder the last video was exported to; the Ship page starts there.
    pub export_dir: Option<PathBuf>,
    /// UI animation speed multiplier (None = 1.0 smooth, Some(0.0) = instant).
    pub ui_animation_scale: Option<f32>,
    /// Hide the low-poly Retro Buddy assistant during tours/docs.
    pub hide_retro_buddy: bool,
    /// Hovering over a clip shows its frame in the viewer (skimming). Off
    /// by default: the viewer follows only the playhead.
    pub skim: bool,
    /// Clips dropped or moved onto a row stack over what is there, instead
    /// of overwriting it (the default, as in other editors). Alt does the
    /// other one for a single drop.
    pub stack_clips: bool,
    /// Push: changing or adding a voice clip moves the rest of its section
    /// with it (see `push.rs`).
    pub push_mode: bool,
    /// How fast dragging the timeline's scroll bar moves the view, as a share
    /// of a normal scroll bar (0 = the default, 0.3).
    pub scroll_bar_speed_set: Option<f32>,
    /// Default viewer preview quality: 0 = Fast (540p), 1 = High (720p), 2 = Full (Native).
    pub default_preview_quality: u8,
    /// Cross-track vertical drag lock deadzone in pixels (None = 32 px).
    pub default_cross_track_lock_px: Option<f32>,
    /// How long a caption stays up through a pause in new projects, in
    /// seconds (None = the Anton default, 1.5 s). Each project can still
    /// change its own in the Captions tab.
    pub caption_hold: Option<f64>,
    /// Edit page layout: the timeline runs the whole width of the window,
    /// with the Media Pool and Inspector stopping above it. Off: the side
    /// panels run full height and the timeline sits between them.
    pub wide_timeline: bool,
}

fn home(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_dir())
}

impl Settings {
    /// Scroll bar drag speed (see `scroll_bar_speed_set`).
    pub fn scroll_bar_speed(&self) -> f32 {
        self.scroll_bar_speed_set.unwrap_or(0.3)
    }

    pub fn file() -> PathBuf {
        let base = home("APPDATA").or_else(|| home("HOME").map(|h| h.join(".config"))).unwrap_or_default();
        // Still the old name, so settings from before the rename are kept.
        base.join("RetroCut").join("settings.json")
    }

    /// Settings from disk. On first run the user's Videos folder is linked.
    pub fn load() -> Settings {
        let file = Self::file();
        if let Ok(text) = std::fs::read_to_string(&file) {
            match serde_json::from_str(&text) {
                Ok(settings) => return settings,
                // Keep a damaged file for repair instead of saving over it.
                Err(_) => drop(std::fs::rename(&file, file.with_extension("damaged.json"))),
            }
        }
        let videos = home("USERPROFILE").or_else(|| home("HOME")).map(|h| h.join("Videos")).filter(|v| v.is_dir());
        Settings { libraries: videos.into_iter().collect(), ..Default::default() }
    }

    pub fn save(&self) {
        if READ_ONLY.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let file = Self::file();
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).ok();
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            std::fs::write(file, json).ok();
        }
    }

    /// Put a project at the top of the recent list.
    pub fn add_recent(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(MAX_RECENT);
    }

    /// Returns false when the folder was already linked.
    pub fn add_library(&mut self, dir: PathBuf) -> bool {
        if self.libraries.contains(&dir) {
            return false;
        }
        self.libraries.push(dir);
        true
    }

    pub fn add_backdrop(&mut self, picture: PathBuf) {
        if !self.backdrops.contains(&picture) {
            self.backdrops.push(picture);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_list_is_newest_first_without_repeats() {
        let mut s = Settings::default();
        for name in ["a", "b", "a", "c"] {
            s.add_recent(Path::new(name));
        }
        assert_eq!(s.recent, [PathBuf::from("c"), "a".into(), "b".into()]);
        for i in 0..40 {
            s.add_recent(Path::new(&i.to_string()));
        }
        assert_eq!(s.recent.len(), MAX_RECENT);
    }

    #[test]
    fn a_folder_is_linked_once() {
        let mut s = Settings::default();
        assert!(s.add_library("D:/Videos".into()));
        assert!(!s.add_library("D:/Videos".into()));
        assert_eq!(s.libraries.len(), 1);
    }

    #[test]
    fn old_settings_files_still_load() {
        let s: Settings = serde_json::from_str(r#"{"recent":["x.rcproj"]}"#).unwrap();
        assert_eq!(s.recent.len(), 1);
        assert!(s.libraries.is_empty());
    }

    #[test]
    fn autosave_stays_on_for_settings_files_that_never_mention_it() {
        let s: Settings = serde_json::from_str(r#"{"recent":["x.rcproj"]}"#).unwrap();
        assert!(!s.no_autosave);
        assert!(!Settings::default().no_autosave);
        let off: Settings = serde_json::from_str(r#"{"no_autosave":true}"#).unwrap();
        assert!(off.no_autosave);
    }

    #[test]
    fn the_export_folder_is_remembered_and_old_files_have_none() {
        let old: Settings = serde_json::from_str(r#"{"recent":[]}"#).unwrap();
        assert_eq!(old.export_dir, None);
        let s = Settings { export_dir: Some("D:/Exports".into()), ..Default::default() };
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.export_dir, Some(PathBuf::from("D:/Exports")));
    }
}
