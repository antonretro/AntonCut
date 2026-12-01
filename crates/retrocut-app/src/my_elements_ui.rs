//! My elements: your own reusable files (a green-screen explosion, a
//! subscribe button, a sound effect), listed in the Elements tab. Add any
//! video, picture or sound; remove it from the list whenever (the file
//! itself is never touched). A green or blue background is spotted when it
//! is added, and keyed out whenever it's used.
//!
//! The list lives beside AntonCut's settings (`my-elements.json`), so it is
//! the same in every project.

use crate::{App, DIM, TEXT};
use eframe::egui::{self, RichText};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct MyElement {
    pub name: String,
    pub path: PathBuf,
    /// "green-screen" or "blue-screen" when its background is keyed out.
    #[serde(default)]
    pub key: Option<String>,
}

/// Music that comes with AntonCut: (name, file name, the file).
pub(crate) const BUILT_IN_MUSIC: &[(&str, &str, &[u8])] = &[
    ("AntonCut Theme (DS)", "antoncut-theme.m4a", include_bytes!("../assets/music/antoncut-theme.m4a")),
];

/// A built-in file written out beside AntonCut's settings (kept, so
/// projects that use it still find it next time).
pub(crate) fn built_in_file(name: &str, bytes: &[u8]) -> Option<PathBuf> {
    let dir = file().with_file_name("music");
    let path = dir.join(name);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() == bytes.len() as u64) {
        return Some(path);
    }
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(&path, bytes).ok()?;
    Some(path)
}

fn file() -> PathBuf {
    crate::settings::Settings::file().with_file_name("my-elements.json")
}

pub(crate) fn load() -> Vec<MyElement> {
    std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save(list: &[MyElement]) {
    if let Some(dir) = file().parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_vec_pretty(list) {
        let _ = std::fs::write(file(), json);
    }
}

/// Which key a picture's corners call for: most of them strongly green (or
/// blue) means a green (or blue) screen. `rgb` is a few pixels across the
/// frame, three bytes each.
pub(crate) fn key_from_pixels(rgb: &[u8]) -> Option<&'static str> {
    let px: Vec<(i32, i32, i32)> = rgb.chunks_exact(3).map(|p| (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]))).collect();
    if px.is_empty() {
        return None;
    }
    let share = |test: &dyn Fn(&(i32, i32, i32)) -> bool| px.iter().filter(|p| test(p)).count() * 2 > px.len();
    if share(&|&(r, g, b)| g > r + 40 && g > b + 40) {
        Some("green-screen")
    } else if share(&|&(r, g, b)| b > r + 40 && b > g + 30) {
        Some("blue-screen")
    } else {
        None
    }
}

/// Look at a frame of a video or picture and see whether it is a green or
/// blue screen. Sound and unreadable files have no key.
fn spot_key(path: &Path) -> Option<&'static str> {
    let out = retrocut_media::command("ffmpeg")
        .args(["-v", "error", "-nostdin", "-ss", "0.2", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf", "scale=4:4:flags=area", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .ok()?;
    // The 12 pixels round the edge of a 4x4 shrink: the background, if any.
    let all = out.stdout;
    if all.len() < 48 {
        return None;
    }
    let edge: Vec<u8> = (0..16).filter(|i| !matches!(i, 5 | 6 | 9 | 10)).flat_map(|i| all[i * 3..i * 3 + 3].to_vec()).collect();
    key_from_pixels(&edge)
}

#[derive(Default)]
pub(crate) struct State {
    pub list: Option<Vec<MyElement>>,
    /// An element waiting for its file to finish importing, to be placed.
    pending: Option<MyElement>,
    /// The element whose remove button was pressed once.
    removing: Option<PathBuf>,
}

impl App {
    fn my_list(&mut self) -> &mut Vec<MyElement> {
        self.my_elements.list.get_or_insert_with(load)
    }

    /// The "My elements" part of the Elements tab.
    pub(crate) fn my_elements_section(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("My elements").color(TEXT).strong());
            if ui.small_button("+ Add element…").on_hover_text("Add your own video, picture or sound to use again in any project. Green and blue screens are keyed out for you.").clicked() {
                if let Some(paths) = rfd::FileDialog::new().pick_files() {
                    let mut added = 0;
                    for path in paths {
                        if self.my_list().iter().any(|e| e.path == path) {
                            continue;
                        }
                        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Element".into());
                        let key = spot_key(&path).map(str::to_string);
                        self.my_list().push(MyElement { name, path, key });
                        added += 1;
                    }
                    let list = self.my_list().clone();
                    save(&list);
                    self.status = format!("Added {added} element{} to My elements.", if added == 1 { "" } else { "s" });
                }
            }
        });
        let list = self.my_list().clone();
        if list.is_empty() {
            ui.label(RichText::new("Add your own green screens, overlays and sounds here to use them in any project.").small().color(DIM));
        }
        let mut place: Option<MyElement> = None;
        let mut remove: Option<PathBuf> = None;
        for e in &list {
            ui.horizontal(|ui| {
                let missing = !e.path.is_file();
                let badge = match (missing, e.key.as_deref()) {
                    (true, _) => "  (file missing)",
                    (_, Some("green-screen")) => "  · green screen",
                    (_, Some(_)) => "  · blue screen",
                    _ => "",
                };
                let row = ui.add_enabled(!missing, egui::Button::new(RichText::new(format!("{}{badge}", e.name)).color(TEXT)).min_size(egui::vec2(170.0, 22.0)));
                if row.on_hover_text(e.path.display().to_string()).on_hover_text("Double-click to put it at the playhead").double_clicked() {
                    place = Some(e.clone());
                }
                let sure = self.my_elements.removing.as_ref() == Some(&e.path);
                if ui.small_button(if sure { "Sure? Remove" } else { "\u{E4F6}" }).on_hover_text("Take it off this list (the file itself is kept)").clicked() {
                    if sure {
                        remove = Some(e.path.clone());
                    } else {
                        self.my_elements.removing = Some(e.path.clone());
                    }
                }
            });
        }
        if let Some(path) = remove {
            self.my_list().retain(|e| e.path != path);
            let list = self.my_list().clone();
            save(&list);
            self.my_elements.removing = None;
            self.status = "Removed it from My elements. The file is still where it was.".into();
        }
        if let Some(e) = place {
            if self.project.media.iter().any(|m| m.path == e.path) {
                self.place_my_element(&e, ctx);
            } else {
                // Import first; it is placed as soon as the import is done.
                self.import(vec![e.path.clone()], ctx);
                self.my_elements.pending = Some(e);
            }
        }
        ui.add_space(8.0);
    }

    /// Every saved element, for the timeline's "+" menu.
    pub(crate) fn my_elements_list(&mut self) -> Vec<MyElement> {
        self.my_list().clone()
    }

    /// Put a saved element at the playhead, importing it first if needed.
    pub(crate) fn use_my_element(&mut self, e: MyElement, ctx: &egui::Context) {
        if self.project.media.iter().any(|m| m.path == e.path) {
            self.place_my_element(&e, ctx);
        } else {
            self.import(vec![e.path.clone()], ctx);
            self.my_elements.pending = Some(e);
        }
    }

    /// Put any file at the playhead (sound on a sound row), importing it
    /// first if the project doesn't have it yet.
    pub(crate) fn add_file_at_playhead(&mut self, name: &str, path: PathBuf, ctx: &egui::Context) {
        let e = MyElement { name: name.to_string(), path, key: None };
        if self.project.media.iter().any(|m| m.path == e.path) {
            self.place_my_element(&e, ctx);
        } else {
            self.import(vec![e.path.clone()], ctx);
            self.my_elements.pending = Some(e);
        }
    }

    /// Once a frame: place an element whose file has just been imported.
    pub(crate) fn collect_my_elements(&mut self, ctx: &egui::Context) {
        let Some(e) = &self.my_elements.pending else { return };
        if self.project.media.iter().any(|m| m.path == e.path) {
            let e = e.clone();
            self.my_elements.pending = None;
            self.place_my_element(&e, ctx);
        }
    }

    /// Put an element at the playhead on the first free overlay row (sound on
    /// a sound row), keyed if it is a green or blue screen.
    fn place_my_element(&mut self, e: &MyElement, ctx: &egui::Context) {
        let Some(m) = self.project.media.iter().find(|m| m.path == e.path).cloned() else { return };
        let at = self.playhead;
        let len = Self::placement_duration(&m);
        let tl = &self.project.timeline;
        let busy = |lane: i32| tl.connected.iter().any(|c| c.lane == lane && tl.connected_start(c).is_some_and(|s| s < at + len && at < s + c.duration));
        let lane = if m.has_video { (1..32).find(|l| !busy(*l)).unwrap_or(1) } else { (1..32).map(|l| -l).find(|l| !busy(*l)).unwrap_or(-1) };
        let before: Vec<retrocut_core::ClipId> = self.project.timeline.connected.iter().map(|c| c.id).collect();
        self.connect_media_at(m.id, at, lane);
        let new = self.project.timeline.connected.iter().find(|c| !before.contains(&c.id)).map(|c| c.id);
        if let (Some(id), Some(key)) = (new, e.key.as_deref()) {
            self.add_effect(id, key, ctx);
        }
        if let Some(id) = new {
            self.selected = Some(id);
            self.status = format!("Added \"{}\" at the playhead{}.", e.name, if e.key.is_some() { ", keyed" } else { "" });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::key_from_pixels;

    #[test]
    fn green_and_blue_screens_are_spotted_from_their_edges() {
        let green = [53, 174, 51].repeat(12);
        assert_eq!(key_from_pixels(&green), Some("green-screen"));
        let blue = [20, 60, 220].repeat(12);
        assert_eq!(key_from_pixels(&blue), Some("blue-screen"));
        // A normal shot (greys and skin tones) is left alone.
        let shot = [120, 110, 100, 200, 160, 140, 40, 40, 45].repeat(4);
        assert_eq!(key_from_pixels(&shot), None);
    }
}
