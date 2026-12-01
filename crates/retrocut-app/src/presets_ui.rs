//! Element Presets: save any configured clip (media + motion/position/size +
//! FX/chroma-key/drop-shadow + color + sound) as a reusable preset in Elements,
//! insert it in one click, or open it in an isolated Preset Editor to update
//! every instance across the timeline.

use crate::theme::*;
use crate::App;
use eframe::egui::{self, Color32, RichText, Stroke};
use retrocut_core::effects::Effect;
use retrocut_core::grade::Grade;
use retrocut_core::history::History;
use retrocut_core::motion::Motion;
use retrocut_core::project::{MediaItem, Project};
use retrocut_core::sound::Sound;
use retrocut_core::time::Time;
use retrocut_core::timeline::{ClipId, Timeline};
use retrocut_media::background::Background;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A reusable, fully-configured clip preset (media + transform + FX + look + sound).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ElementPreset {
    pub id: String,
    pub name: String,
    pub media: MediaItem,
    pub source_in: Time,
    pub duration: Time,
    #[serde(default = "default_lane")]
    pub lane: i32,
    #[serde(default)]
    pub grade: Grade,
    #[serde(default)]
    pub sound: Sound,
    #[serde(default)]
    pub motion: Motion,
    #[serde(default)]
    pub effects: Vec<Effect>,
}

fn default_lane() -> i32 {
    1
}

/// Stashed main project state while editing a single Element Preset in isolation.
pub(crate) struct PresetEditorSession {
    pub preset_id: String,
    pub preset_name: String,
    pub clip_id: ClipId,
    pub parent_project: Project,
    pub parent_path: Option<PathBuf>,
    pub parent_dirty: bool,
    pub parent_playhead: Time,
    pub parent_selected: Option<ClipId>,
}

pub(crate) struct State {
    pub presets: Vec<ElementPreset>,
    pub editor: Option<PresetEditorSession>,
    /// Modal dialog to name & save a clip as a preset: `(clip_id, draft_name)`.
    pub save_modal: Option<(ClipId, String)>,
    pub browsing: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            presets: load_presets(),
            editor: None,
            save_modal: None,
            browsing: false,
        }
    }
}

fn presets_path() -> PathBuf {
    crate::settings::Settings::file().with_file_name("element-presets.json")
}

fn load_presets() -> Vec<ElementPreset> {
    let path = presets_path();
    let loaded = std::fs::read(&path).or_else(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            std::fs::read(retrocut_media::background::cache_dir().join("element-presets.json"))
        } else {
            Err(err)
        }
    });
    let Ok(bytes) = loaded else {
        return Vec::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn save_presets(list: &[ElementPreset]) {
    let path = presets_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_vec_pretty(list) {
        let _ = std::fs::write(path, json);
    }
}

fn fresh_preset_id(existing: &[ElementPreset]) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let mut idx = existing.len() + 1;
    loop {
        let candidate = format!("preset_{nanos}_{idx}");
        if !existing.iter().any(|p| p.id == candidate) {
            return candidate;
        }
        idx += 1;
    }
}

/// Sync all clips in `tl` linked to `preset.id` with the preset's updated settings.
/// Returns the number of timeline instances updated.
pub fn sync_preset_instances(tl: &mut Timeline, preset: &ElementPreset) -> usize {
    let linked_ids: Vec<ClipId> = tl
        .preset_links
        .iter()
        .filter_map(|(&cid, pid)| (pid == &preset.id).then_some(cid))
        .collect();
    let mut count = 0usize;
    for cid in linked_ids {
        if let Some(c) = tl.clips.iter_mut().find(|c| c.id == cid) {
            c.source_in = preset.source_in;
            c.duration = preset.duration.min(c.media_duration).max(Time::from_secs(0.1));
            c.grade = preset.grade.clone();
            c.sound = preset.sound.clone();
            c.motion = preset.motion.clone();
            c.effects = preset.effects.clone();
            count += 1;
        } else if let Some(c) = tl.connected.iter_mut().find(|c| c.id == cid) {
            c.source_in = preset.source_in;
            c.duration = preset.duration.max(Time::from_secs(0.1));
            c.grade = preset.grade.clone();
            c.sound = preset.sound.clone();
            c.motion = preset.motion.clone();
            c.effects = preset.effects.clone();
            count += 1;
        }
    }
    count
}

impl App {
    /// Snapshot a timeline clip (Main or Overlay/Audio) into an `ElementPreset`.
    fn snapshot_clip_as_preset(&self, clip_id: ClipId, name: String, id: String) -> Option<ElementPreset> {
        if let Some(c) = self.project.timeline.clips.iter().find(|c| c.id == clip_id) {
            let media = self.project.media(c.media)?.clone();
            return Some(ElementPreset {
                id,
                name,
                media,
                source_in: c.source_in,
                duration: c.duration,
                lane: 1,
                grade: c.grade.clone(),
                sound: c.sound.clone(),
                motion: c.motion.clone(),
                effects: c.effects.clone(),
            });
        }
        if let Some(c) = self.project.timeline.connected.iter().find(|c| c.id == clip_id) {
            let media = self.project.media(c.media)?.clone();
            return Some(ElementPreset {
                id,
                name,
                media,
                source_in: c.source_in,
                duration: c.duration,
                lane: c.lane,
                grade: c.grade.clone(),
                sound: c.sound.clone(),
                motion: c.motion.clone(),
                effects: c.effects.clone(),
            });
        }
        None
    }

    /// Save `clip_id` directly as an Element Preset named `final_name` without opening a modal.
    pub(crate) fn save_clip_as_preset_direct(&mut self, clip_id: ClipId, final_name: &str) {
        let new_id = fresh_preset_id(&self.presets.presets);
        if let Some(preset) = self.snapshot_clip_as_preset(clip_id, final_name.to_string(), new_id.clone()) {
            self.presets.presets.push(preset);
            save_presets(&self.presets.presets);
            self.project.timeline.preset_links.insert(clip_id, new_id);
            self.dirty = true;
            self.status = format!("Added and saved \"{final_name}\" in Effects → Presets");
        }
    }

    /// Open the "Save as Element Preset" modal for a clip.
    pub(crate) fn open_save_preset_modal(&mut self, clip_id: ClipId) {
        let default_name = self
            .project
            .timeline
            .preset_links
            .get(&clip_id)
            .and_then(|pid| self.presets.presets.iter().find(|p| &p.id == pid))
            .map(|p| p.name.clone())
            .or_else(|| {
                self.project
                    .timeline
                    .clips
                    .iter()
                    .find(|c| c.id == clip_id)
                    .map(|c| c.name.clone())
                    .or_else(|| {
                        self.project
                            .timeline
                            .connected
                            .iter()
                            .find(|c| c.id == clip_id)
                            .map(|c| c.name.clone())
                    })
            })
            .unwrap_or_else(|| format!("Element {}", self.presets.presets.len() + 1));
        self.presets.save_modal = Some((clip_id, default_name));
    }

    /// Render the "Save as Element Preset" modal if open.
    pub(crate) fn save_preset_modal_ui(&mut self, ctx: &egui::Context) {
        let Some((clip_id, mut name)) = self.presets.save_modal.take() else {
            return;
        };
        let linked_preset = self
            .project
            .timeline
            .preset_links
            .get(&clip_id)
            .and_then(|pid| self.presets.presets.iter().find(|p| &p.id == pid).map(|p| (p.id.clone(), p.name.clone())));
        let mut keep_open = true;
        let mut action: Option<bool> = None; // Some(true) = update existing, Some(false) = save as new

        egui::Window::new("★ Save Element Preset")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_min_width(300.0);
                ui.label(RichText::new("Saves media, scale/position, chroma key, drop shadow, color & sound.").small().color(DIM));
                ui.add_space(6.0);
                ui.label("Preset name:");
                let resp = ui.add(egui::TextEdit::singleline(&mut name).desired_width(280.0));
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    action = Some(false);
                    keep_open = false;
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("★ Save as New Preset").clicked() {
                        action = Some(false);
                        keep_open = false;
                    }
                    if let Some((_, ref existing_name)) = linked_preset {
                        if ui.button(format!("\u{E182} Update \"{existing_name}\" & Sync All")).clicked() {
                            action = Some(true);
                            keep_open = false;
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        keep_open = false;
                    }
                });
            });

        if let Some(update_existing) = action {
            let final_name = if name.trim().is_empty() {
                format!("Element {}", self.presets.presets.len() + 1)
            } else {
                name.trim().to_string()
            };
            if update_existing {
                if let Some((pid, _)) = linked_preset {
                    if let Some(updated) = self.snapshot_clip_as_preset(clip_id, final_name.clone(), pid.clone()) {
                        if let Some(slot) = self.presets.presets.iter_mut().find(|p| p.id == pid) {
                            *slot = updated.clone();
                        }
                        save_presets(&self.presets.presets);
                        let count = sync_preset_instances(&mut self.project.timeline, &updated);
                        if count > 0 {
                            self.dirty = true;
                            self.rev += 1;
                        }
                        self.status = format!("Updated preset \"{final_name}\" and synced {count} instance{}", if count == 1 { "" } else { "s" });
                    }
                }
            } else {
                let new_id = fresh_preset_id(&self.presets.presets);
                if let Some(preset) = self.snapshot_clip_as_preset(clip_id, final_name.clone(), new_id.clone()) {
                    self.presets.presets.push(preset);
                    save_presets(&self.presets.presets);
                    self.project.timeline.preset_links.insert(clip_id, new_id);
                    self.dirty = true;
                    self.status = format!("Saved Element Preset \"{final_name}\" in Effects → Presets");
                }
            }
        } else if keep_open {
            self.presets.save_modal = Some((clip_id, name));
        }
    }

    /// Insert an Element Preset onto the current timeline at `at_time` (on V2+ or V1 if empty).
    pub(crate) fn insert_element_preset(&mut self, preset_id: &str, at_time: Time, lane_override: Option<i32>) {
        let Some(preset) = self.presets.presets.iter().find(|p| p.id == preset_id).cloned() else {
            return;
        };
        // Find matching media in project or register it from preset.media.
        let media_id = if let Some(existing) = self.project.media.iter().find(|m| m.path == preset.media.path) {
            existing.id
        } else {
            self.project.add_media(preset.media.clone())
        };

        // Ensure thumbnails / waveforms load for the newly added media if needed.
        if self.project.timeline.clips.is_empty() {
            let new = self.edit(&format!("Added preset \"{}\"", preset.name), |t| {
                let id = t.append(media_id, &preset.name, preset.source_in, preset.duration, preset.media.duration)?;
                if let Some(c) = t.clips.iter_mut().find(|c| c.id == id) {
                    c.grade = preset.grade.clone();
                    c.sound = preset.sound.clone();
                    c.motion = preset.motion.clone();
                    c.effects = preset.effects.clone();
                }
                t.preset_links.insert(id, preset.id.clone());
                Ok(id)
            });
            if new.is_some() {
                self.selected = new;
            }
            return;
        }

        let spans = self.project.timeline.spans();
        let clamped = at_time.max(Time::ZERO);
        let Some(span) = spans.iter().find(|s| clamped < s.end).or_else(|| spans.last()) else {
            return;
        };
        let offset = if clamped >= span.start { clamped - span.start } else { Time::ZERO };
        let target_lane = lane_override.unwrap_or(preset.lane).max(1);
        let new = self.edit(&format!("Added preset \"{}\"", preset.name), |t| {
            let id = t.connect(span.id, offset, media_id, &preset.name, preset.source_in, preset.duration, target_lane)?;
            if let Some(c) = t.connected.iter_mut().find(|c| c.id == id) {
                c.grade = preset.grade.clone();
                c.sound = preset.sound.clone();
                c.motion = preset.motion.clone();
                c.effects = preset.effects.clone();
            }
            t.preset_links.insert(id, preset.id.clone());
            Ok(id)
        });
        if new.is_some() {
            self.selected = new;
        }
    }

    /// Delete a saved Element Preset by ID.
    pub(crate) fn delete_element_preset(&mut self, preset_id: &str) {
        self.presets.presets.retain(|p| p.id != preset_id);
        save_presets(&self.presets.presets);
        self.status = "Deleted Element Preset".into();
    }

    /// Enter Isolated Preset Editor Mode for `preset_id`.
    pub(crate) fn enter_preset_editor(&mut self, preset_id: &str) {
        if self.presets.editor.is_some() {
            self.status = "Finish or cancel the current Preset Edit first.".into();
            return;
        }
        let Some(preset) = self.presets.presets.iter().find(|p| p.id == preset_id).cloned() else {
            return;
        };

        let mut temp = Project::default();
        temp.name = format!("Preset: {}", preset.name);
        let fmt = self.project.format();
        let fps = fmt.fps_num as f64 / fmt.fps_den.max(1) as f64;

        // Add a dark gap clip on V1 so V2 overlay presets (chroma key + drop shadow + corner position)
        // can be previewed cleanly against a dark canvas.
        let bg_id = temp.add_media(crate::backgrounds_ui::media_item(
            Background::Color([18, 18, 22]),
            (fmt.width, fmt.height),
            fps,
        ));
        let gap_dur = preset.duration.max(Time::from_secs(1.0));
        let Ok(anchor_id) = temp.timeline.append(bg_id, "Canvas", Time::ZERO, gap_dur, gap_dur) else {
            return;
        };
        let media_id = temp.add_media(preset.media.clone());
        let Ok(clip_id) = temp.timeline.connect(
            anchor_id,
            Time::ZERO,
            media_id,
            &preset.name,
            preset.source_in,
            preset.duration,
            preset.lane.max(1),
        ) else {
            return;
        };
        if let Some(c) = temp.timeline.connected.iter_mut().find(|c| c.id == clip_id) {
            c.grade = preset.grade.clone();
            c.sound = preset.sound.clone();
            c.motion = preset.motion.clone();
            c.effects = preset.effects.clone();
        }

        let parent_project = std::mem::replace(&mut self.project, temp);
        let parent_path = self.path.take();
        let parent_dirty = self.dirty;
        let parent_playhead = self.playhead;
        let parent_selected = self.selected;

        self.presets.editor = Some(PresetEditorSession {
            preset_id: preset.id,
            preset_name: preset.name.clone(),
            clip_id,
            parent_project,
            parent_path,
            parent_dirty,
            parent_playhead,
            parent_selected,
        });
        self.history = History::default();
        self.dirty = false;
        self.selected = Some(clip_id);
        self.playhead = Time::from_secs((preset.duration.secs() * 0.25).min(1.0));
        self.rev += 1;
        self.status = format!("Editing preset \"{}\" — adjust Motion, FX, Color, or Sound, then click Save & Update All", preset.name);
    }

    /// Top banner shown when in Isolated Preset Editor Mode.
    pub(crate) fn preset_editor_banner(&mut self, ui: &mut egui::Ui) {
        let Some(sess) = self.presets.editor.as_mut() else {
            return;
        };
        let mut commit_as_new: Option<bool> = None;
        let mut cancel = false;

        egui::Frame::new()
            .fill(Color32::from_rgb(38, 28, 64))
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(138, 92, 246)))
            .inner_margin(egui::Margin::symmetric(12, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("★ PRESET EDITOR").strong().color(Color32::from_rgb(196, 165, 255)));
                    ui.separator();
                    ui.label(RichText::new("Name:").color(TEXT));
                    ui.add(egui::TextEdit::singleline(&mut sess.preset_name).desired_width(170.0));
                    ui.add_space(6.0);
                    let save_btn = egui::Button::new(RichText::new("\u{E182} Save & Update All Instances").strong().color(Color32::WHITE))
                        .fill(Color32::from_rgb(28, 128, 72))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(74, 222, 128)));
                    if ui.add(save_btn).clicked() {
                        commit_as_new = Some(false);
                    }
                    if ui.button("+ Save as New Preset").clicked() {
                        commit_as_new = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });

        if let Some(as_new) = commit_as_new {
            self.commit_preset_editor(as_new);
        } else if cancel {
            self.cancel_preset_editor();
        }
    }

    /// Save changes from the Isolated Preset Editor and return to the main project.
    pub(crate) fn commit_preset_editor(&mut self, as_new: bool) {
        let Some(sess) = self.presets.editor.take() else {
            return;
        };
        let final_name = if sess.preset_name.trim().is_empty() {
            format!("Element {}", self.presets.presets.len() + 1)
        } else {
            sess.preset_name.trim().to_string()
        };

        let target_id = if as_new {
            fresh_preset_id(&self.presets.presets)
        } else {
            sess.preset_id.clone()
        };
        let snapshot = self.snapshot_clip_as_preset(sess.clip_id, final_name.clone(), target_id.clone());

        // Restore parent project.
        self.project = sess.parent_project;
        self.path = sess.parent_path;
        self.dirty = sess.parent_dirty;
        self.playhead = sess.parent_playhead;
        self.selected = sess.parent_selected;
        self.history = History::default();

        if let Some(preset) = snapshot {
            if as_new {
                self.presets.presets.push(preset);
                save_presets(&self.presets.presets);
                self.status = format!("Saved new Element Preset \"{final_name}\"");
            } else {
                if let Some(slot) = self.presets.presets.iter_mut().find(|p| p.id == preset.id) {
                    *slot = preset.clone();
                } else {
                    self.presets.presets.push(preset.clone());
                }
                save_presets(&self.presets.presets);
                let synced = sync_preset_instances(&mut self.project.timeline, &preset);
                if synced > 0 {
                    self.dirty = true;
                }
                self.status = format!(
                    "Updated \"{final_name}\" and synced {synced} timeline instance{}",
                    if synced == 1 { "" } else { "s" }
                );
            }
        }
        self.rev += 1;
    }

    /// Discard Preset Editor changes and return to the main project.
    pub(crate) fn cancel_preset_editor(&mut self) {
        let Some(sess) = self.presets.editor.take() else {
            return;
        };
        self.project = sess.parent_project;
        self.path = sess.parent_path;
        self.dirty = sess.parent_dirty;
        self.playhead = sess.parent_playhead;
        self.selected = sess.parent_selected;
        self.history = History::default();
        self.rev += 1;
        self.status = "Exited Preset Editor without saving".into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use retrocut_core::timeline::Timeline;

    #[test]
    fn sync_preset_instances_updates_all_linked_clips() {
        let mut tl = Timeline::default();
        let m1 = 1;
        let a1 = tl.append(m1, "Main", Time::ZERO, Time::from_secs(10.0), Time::from_secs(10.0)).unwrap();
        let c1 = tl.connect(a1, Time::from_secs(1.0), 2, "Sub1", Time::ZERO, Time::from_secs(3.0), 1).unwrap();
        let c2 = tl.connect(a1, Time::from_secs(5.0), 2, "Sub2", Time::ZERO, Time::from_secs(3.0), 1).unwrap();
        tl.preset_links.insert(c1, "p_sub".into());
        tl.preset_links.insert(c2, "p_sub".into());

        let mut motion = Motion::default();
        motion.base.scale = 0.35;
        motion.base.pos = [0.3, 0.3];
        let preset = ElementPreset {
            id: "p_sub".into(),
            name: "Subscribe Corner".into(),
            media: MediaItem {
                id: 2,
                path: PathBuf::from("sub.mp4"),
                name: "sub.mp4".into(),
                duration: Time::from_secs(3.0),
                width: 1920,
                height: 1080,
                fps: 30.0,
                has_video: true,
                has_audio: false,
                vfr: false,
                still: false,
                codec: "h264".into(),
            },
            source_in: Time::ZERO,
            duration: Time::from_secs(3.0),
            lane: 1,
            grade: Grade::default(),
            sound: Sound::default(),
            motion,
            effects: vec![Effect::new("drop_shadow")],
        };

        let synced = sync_preset_instances(&mut tl, &preset);
        assert_eq!(synced, 2);
        assert!((tl.connected[0].motion.base.scale - 0.35).abs() < 1e-6);
        assert!((tl.connected[1].motion.base.scale - 0.35).abs() < 1e-6);
        assert_eq!(tl.connected[0].effects.len(), 1);
        assert_eq!(tl.connected[1].effects.len(), 1);
        // Preserves each instance's original timeline offset.
        assert_eq!(tl.connected[0].offset, Time::from_secs(1.0));
        assert_eq!(tl.connected[1].offset, Time::from_secs(5.0));
    }
}
