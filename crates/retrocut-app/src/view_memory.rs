//! Where you were in each project: timeline zoom, scroll position and
//! playhead, kept beside the settings and put back when the project opens
//! again, so a project reopens just as you left it.

use crate::App;
use retrocut_core::Time;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct View {
    pub px_per_sec: f32,
    pub scroll_x: f32,
    pub playhead: f64,
}

fn file() -> PathBuf {
    crate::settings::Settings::file().with_file_name("views.json")
}

fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

fn load_all() -> HashMap<String, View> {
    std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// The view kept for `path`, if any.
pub(crate) fn load(path: &Path) -> Option<View> {
    load_all().get(&key(path)).copied()
}

/// Keeps `view` for `path` (the last 200 projects).
pub(crate) fn store(path: &Path, view: View) {
    let mut all = load_all();
    if all.get(&key(path)) == Some(&view) {
        return;
    }
    all.insert(key(path), view);
    if all.len() > 200 {
        if let Some(k) = all.keys().next().cloned() {
            all.remove(&k);
        }
    }
    if let Ok(t) = serde_json::to_string(&all) {
        let _ = std::fs::write(file(), t);
    }
}

impl App {
    /// Remembers where you are in the open project.
    pub(crate) fn remember_view(&self) {
        if self.windowless {
            return;
        }
        if let Some(path) = &self.path {
            store(path, View { px_per_sec: self.px_per_sec, scroll_x: self.tracks.scroll_x, playhead: self.playhead.secs() });
        }
    }

    /// Puts back where you were in the project just opened.
    pub(crate) fn restore_view(&mut self) {
        let Some(v) = self.path.as_deref().and_then(load) else { return };
        if v.px_per_sec > 0.0 {
            self.px_per_sec = v.px_per_sec;
        }
        self.seek(Time::from_secs(v.playhead.max(0.0)).min(self.project.timeline.duration()));
        self.s.scroll_to = Some(v.scroll_x.max(0.0));
    }
}
