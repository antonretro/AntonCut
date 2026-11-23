//! Effects on the Edit page: the FX tab (every effect as a tile with a
//! small preview), dropping one onto a clip, and the Inspector's Effects tab
//! where a clip's effects are switched, set, reordered and removed.
//!
//! Drag a tile onto a clip, or double-click it to add it to the selected
//! clip. Each add is one undo step. The effects themselves are AntonCut's
//! own, made from ffmpeg filters (see `retrocut_core::effects`).
//!
//! The FX layer tile puts down a clip with no picture of its own (like an
//! adjustment layer): its effects change everything on the tracks below it,
//! for as long as it lasts.

use crate::inspector_ui::{self, Kind, Tab};
use crate::{App, accent, BG2, DIM, TEXT};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use retrocut_core::effects::{self, Effect, EFFECTS, GROUPS};
use retrocut_core::{ClipId, MediaId, MediaItem, Time, Timeline};
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::mpsc::{channel, Receiver, Sender};

/// Preview picture size (16:9, like the tiles).
const PREVIEW: (u32, u32) = (192, 108);

/// An effect's id and its preview picture (RGBA).
type Preview = (String, Vec<u8>);

/// What is dragged from the FX tab onto the timeline: an effect id.
#[derive(Clone)]
pub struct Dragged(pub String);

pub struct State {
    /// Show the FX tab instead of the media pool.
    pub browsing: bool,
    search: String,
    previews: HashMap<String, egui::TextureHandle>,
    asked: bool,
    rx: Receiver<Preview>,
    tx: Sender<Preview>,
    /// The timeline before a run of slider changes, so a drag is one undo step.
    before: Option<Timeline>,
    /// User-saved default settings per effect kind (e.g. custom Drop shadow distance/angle).
    defaults: HashMap<String, Effect>,
    /// Named multi-effect attribute presets (e.g. "YouTube Subscribe").
    presets: std::collections::BTreeMap<String, Vec<Effect>>,
    preset_name: String,
    /// The effect tile under the pointer and since when (seconds).
    hover: Option<(&'static str, f64)>,
    /// The effect being tried on the selected clip in the viewer.
    pub trying: Option<&'static str>,
    /// Starred effects (video and sound ids), shown first.
    favs: Vec<String>,
    /// One row per effect instead of tiles.
    list: bool,
    /// Video effects, sound effects or generators.
    tab: FxTab,
}

/// The library's tabs, like Resolve's Effects panel.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum FxTab {
    #[default]
    Video,
    Audio,
    Generators,
}

fn favs_path() -> std::path::PathBuf {
    retrocut_media::background::cache_dir().join("fx-favourites.json")
}

fn load_favs() -> Vec<String> {
    std::fs::read(favs_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Star or unstar `kind`, and keep the list on disk.
pub(crate) fn toggle_fav(favs: &mut Vec<String>, kind: &str) {
    if let Some(i) = favs.iter().position(|f| f == kind) {
        favs.remove(i);
    } else {
        favs.push(kind.to_string());
    }
    if let Ok(json) = serde_json::to_vec_pretty(favs) {
        let _ = std::fs::write(favs_path(), json);
    }
}

fn defaults_path() -> std::path::PathBuf {
    retrocut_media::background::cache_dir().join("fx-defaults.json")
}

fn presets_path() -> std::path::PathBuf {
    retrocut_media::background::cache_dir().join("fx-presets.json")
}

fn load_fx_defaults() -> HashMap<String, Effect> {
    let Ok(bytes) = std::fs::read(defaults_path()) else { return HashMap::new() };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn save_fx_defaults(map: &HashMap<String, Effect>) {
    if let Ok(json) = serde_json::to_vec_pretty(map) {
        let _ = std::fs::write(defaults_path(), json);
    }
}

fn load_fx_presets() -> std::collections::BTreeMap<String, Vec<Effect>> {
    let Ok(bytes) = std::fs::read(presets_path()) else { return std::collections::BTreeMap::new() };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn save_fx_presets(map: &std::collections::BTreeMap<String, Vec<Effect>>) {
    if let Ok(json) = serde_json::to_vec_pretty(map) {
        let _ = std::fs::write(presets_path(), json);
    }
}

impl Default for State {
    fn default() -> Self {
        let (tx, rx) = channel();
        State {
            browsing: false,
            search: String::new(),
            previews: HashMap::new(),
            asked: false,
            rx,
            tx,
            before: None,
            defaults: load_fx_defaults(),
            presets: load_fx_presets(),
            preset_name: String::new(),
            hover: None,
            trying: None,
            favs: load_favs(),
            list: false,
            tab: FxTab::default(),
        }
    }
}

/// The ffmpeg command line that draws `kind` on ffmpeg's own colourful test
/// picture, at preview size, as one RGBA frame.
fn preview_args(kind: &str) -> Vec<String> {
    let (w, h) = PREVIEW;
    // A little stronger than a new effect, so the tile shows what it does.
    let fx = Effect { amount: Effect::new(kind).amount.max(0.8), ..Effect::new(kind) };
    let graph = match effects::shadow_filter(std::slice::from_ref(&fx), PREVIEW, "p") {
        // A shadow needs something smaller than the frame to fall from:
        // the test picture shrunk, over a plain light background.
        Some(shadow) => format!(
            "[0:v]setsar=1,scale={}:{},{shadow}[p];color=c=0xd8d8dc:s={w}x{h}:r=10:d=1[bg];[bg][p]overlay=(W-w)/2:(H-h)/2,format=rgba[out]",
            w * 11 / 20 * 2 / 2,
            h * 11 / 20 * 2 / 2
        ),
        None => {
            let chain = effects::filter_at(&[fx], PREVIEW, (10, 1), 0.0, "p").map(|f| f + ",").unwrap_or_default();
            format!("[0:v]setsar=1,{chain}format=rgba[out]")
        }
    };
    [
        "-v", "error", "-nostdin", "-f", "lavfi", "-i", &format!("testsrc2=s={w}x{h}:r=10:d=1"),
        "-filter_complex", &graph,
        "-map", "[out]", "-ss", "0.6", "-frames:v", "1", "-f", "rawvideo", "-",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// Renders one still of every effect with ffmpeg, on one background thread,
/// once per run of the app.
fn make_previews(tx: Sender<Preview>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let size = (PREVIEW.0 * PREVIEW.1 * 4) as usize;
        for (kind, ..) in EFFECTS {
            let out = retrocut_media::command("ffmpeg").args(preview_args(kind)).stdin(Stdio::null()).stderr(Stdio::null()).output();
            let Ok(out) = out else { return };
            if out.stdout.len() >= size {
                tx.send((kind.to_string(), out.stdout[..size].to_vec())).ok();
                ctx.request_repaint();
            }
        }
    });
}

/// What a click in the Effects tab asks for, done after drawing.
enum Act {
    Toggle(usize),
    Up(usize),
    Down(usize),
    Remove(usize),
    Add(&'static str),
}

/// The colour of FX layer clips on the timeline, so they read as layers,
/// not footage.
pub const FX_LAYER: Color32 = Color32::from_rgb(132, 84, 196);

/// The library entry for FX layers in a project of this format: no file, no
/// picture of its own, no sound, as long as you like.
pub fn layer_media_item(size: (u32, u32), fps: f64) -> MediaItem {
    MediaItem {
        id: 0,
        path: effects::LAYER_PATH.into(),
        name: "FX layer".into(),
        duration: Time::from_secs(effects::LAYER_SECS),
        width: size.0,
        height: size.1,
        fps,
        has_video: true,
        has_audio: false,
        vfr: false,
        still: false,
        codec: "built-in".into(),
    }
}

impl App {
    /// Put the FX layer in the project's media (once) and return its id.
    pub(crate) fn add_fx_layer_media(&mut self) -> MediaId {
        let f = self.project.format();
        let fps = f.fps_num.max(1) as f64 / f.fps_den.max(1) as f64;
        let known = self.project.media.len();
        let id = self.project.add_media(layer_media_item((f.width, f.height), fps));
        if self.project.media.len() > known {
            self.dirty = true;
        }
        id
    }

    /// Whether `id` is a clip that shows a picture (so effects can go on it).
    fn shows_picture(&self, id: ClipId) -> bool {
        let tl = &self.project.timeline;
        let found = tl.clip(id).map(|c| (c.media, true)).or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| (c.media, retrocut_core::timeline::is_picture_lane(c.lane))));
        found.is_some_and(|(media, lane)| lane && self.project.media(media).is_some_and(|m| m.has_video))
    }

    /// Add an effect to the end of a clip's list (or all multi-selected
    /// picture clips), as one undo step, and show the effects in the Inspector.
    pub(crate) fn add_effect(&mut self, clip: ClipId, kind: &str, ctx: &egui::Context) {
        let batch_ids: Vec<ClipId> = if self.tracks.multi.len() > 1 && self.tracks.multi.contains(&clip) {
            self.tracks.multi.iter().copied().filter(|&cid| self.shows_picture(cid)).collect()
        } else if self.shows_picture(clip) {
            vec![clip]
        } else {
            Vec::new()
        };
        if batch_ids.is_empty() {
            self.status = "Effects go on clips with a picture. Drop it on a video clip, picture or background.".into();
            return;
        }
        let fx = self.fx.defaults.get(kind).cloned().unwrap_or_else(|| Effect::new(kind));
        let name = fx.name().to_string();
        let count = batch_ids.len();
        let label = if count > 1 {
            format!("Added {name} to {count} clips")
        } else {
            format!("Added {name}")
        };
        let added = self.edit(&label, |t| {
            for &cid in &batch_ids {
                if let Some(list) = t.effects_mut(cid) {
                    list.push(fx.clone());
                }
            }
            Ok(())
        });
        if added.is_some() && kind == "autocrop" {
            for &cid in &batch_ids {
                self.start_border_detect(cid, ctx);
            }
        }
        if added.is_some() {
            self.selected = Some(clip);
            self.ti.selected = None;
            self.t.selected = None;
            for kind in [Kind::VideoClip, Kind::Picture] {
                inspector_ui::remember_tab(ctx, kind, Tab::Effects);
            }
        }
    }

    /// The picture clip under `pos` on the timeline: one above the storyline
    /// first (it is drawn on top), then the storyline.
    pub(crate) fn effect_target(&self, pos: Pos2, story: &[(ClipId, Rect)], connected: &[(ClipId, Rect, i32, bool)]) -> Option<(ClipId, Rect)> {
        connected
            .iter()
            .rev()
            .find(|r| r.2 > 0 && r.3 && r.1.contains(pos))
            .map(|r| (r.0, r.1))
            .or_else(|| story.iter().find(|r| r.1.contains(pos) && self.shows_picture(r.0)).copied())
    }

    /// The FX tab, in place of the media pool.
    pub(crate) fn fx_browser(&mut self, ui: &mut egui::Ui) {
        if !self.fx.asked {
            self.fx.asked = true;
            make_previews(self.fx.tx.clone(), ui.ctx().clone());
        }
        while let Ok((kind, rgba)) = self.fx.rx.try_recv() {
            let image = egui::ColorImage::from_rgba_unmultiplied([PREVIEW.0 as usize, PREVIEW.1 as usize], &rgba);
            let tex = ui.ctx().load_texture(format!("fx-{kind}"), image, egui::TextureOptions::LINEAR);
            self.fx.previews.insert(kind, tex);
        }
        // Video / Audio / Generators, and tiles or a list.
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            for (tab, label, tip) in [
                (FxTab::Video, "Video", "Effects for pictures"),
                (FxTab::Audio, "Audio", "Sound effects (Reverb, Echo, Pitch...) for sound clips"),
                (FxTab::Generators, "Generators", "Backgrounds, patterns and test bars to put on the timeline"),
            ] {
                ui.selectable_value(&mut self.fx.tab, tab, label).on_hover_text(tip);
            }
            if self.fx.tab == FxTab::Video {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(8.0);
                    ui.selectable_value(&mut self.fx.list, true, "List").on_hover_text("One row per effect");
                    ui.selectable_value(&mut self.fx.list, false, "Tiles").on_hover_text("Tiles with a preview");
                });
            }
        });
        match self.fx.tab {
            FxTab::Video => {}
            FxTab::Audio => {
                self.fx.hover = None;
                return self.audio_fx_browser(ui);
            }
            FxTab::Generators => {
                self.fx.hover = None;
                return self.backgrounds_browser(ui);
            }
        }
        let mut apply: Option<&'static str> = None;
        let mut hovered: Option<&'static str> = None;
        let mut star: Option<&'static str> = None;
        // The FX layer tile: dragged (with its response) or double-clicked.
        let mut layer: Option<Option<egui::Response>> = None;
        let width = ui.available_width();
        egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
            ui.set_max_width(width - 16.0);
            ui.add(egui::TextEdit::singleline(&mut self.fx.search).hint_text("Search effects").desired_width(f32::INFINITY));
            ui.add_space(4.0);
            ui.add(egui::Label::new(egui::RichText::new("Drag onto a clip. Double-click to add to the selected clip. Set them in the Inspector's Effects tab.").color(DIM).small()).wrap());
            ui.add_space(4.0);
            let query = self.fx.search.to_lowercase();
            let matches = |e: &(&str, &str, &str, &str)| query.is_empty() || [e.1, e.2, e.3].iter().any(|s| s.to_lowercase().contains(&query));
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(width - 16.0);
                if query.is_empty() || "fx layer adjustment".contains(&query) {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("Layer").color(TEXT).strong());
                    ui.add_space(2.0);
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(100.0, 74.0), Sense::click_and_drag());
                    let p = ui.painter();
                    let thumb = Rect::from_min_size(rect.min, Vec2::new(100.0, 56.0));
                    p.rect_filled(thumb, 3.0, FX_LAYER.linear_multiply(0.6));
                    p.text(thumb.center(), Align2::CENTER_CENTER, "fx", FontId::proportional(22.0), Color32::WHITE);
                    let edge = if resp.hovered() { accent() } else { Color32::from_gray(70) };
                    p.rect_stroke(thumb, 3.0, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
                    p.with_clip_rect(rect).text(Pos2::new(rect.left() + 1.0, thumb.bottom() + 4.0), Align2::LEFT_TOP, "FX layer", FontId::proportional(10.5), TEXT);
                    if resp.double_clicked() {
                        layer = Some(None);
                    }
                    if resp.drag_started() {
                        layer = Some(Some(resp));
                    } else {
                        resp.on_hover_text("FX layer\nNo picture of its own: its effects change everything on the tracks below it.\nDrag onto a track above the main one, or double-click to put one at the playhead");
                    }
                }
                let favs = self.fx.favs.clone();
                let is_fav = |k: &str| favs.iter().any(|f| f == k);
                let searching = !query.is_empty();
                let mut sections: Vec<(&str, Vec<&(&str, &str, &str, &str)>)> =
                    vec![("★ Favourites", EFFECTS.iter().filter(|e| is_fav(e.0) && matches(e)).collect())];
                sections.extend(GROUPS.iter().map(|g| (*g, EFFECTS.iter().filter(|e| e.2 == *g && matches(e)).collect())));
                for (group, list) in sections {
                    if list.is_empty() {
                        continue;
                    }
                    ui.add_space(4.0);
                    // Groups fold up; while searching they are all open.
                    let header = egui::CollapsingHeader::new(egui::RichText::new(format!("{group}  ({})", list.len())).color(TEXT).strong())
                        .id_salt(("fx-group", group))
                        .default_open(true);
                    let header = if searching { header.open(Some(true)) } else { header };
                    header.show(ui, |ui| {
                    if self.fx.list {
                        for (kind, name, _, hint) in &list {
                            let id = egui::Id::new(("fx-row", kind));
                            let row_w = ui.available_width();
                            let row = ui.dnd_drag_source(id, Dragged(kind.to_string()), |ui| {
                                let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, 26.0), Sense::click_and_drag());
                                let p = ui.painter();
                                if resp.hovered() {
                                    p.rect_filled(rect, 3.0, BG2);
                                }
                                let thumb = Rect::from_min_size(rect.min + Vec2::new(2.0, 2.0), Vec2::new(39.0, 22.0));
                                if let Some(tex) = self.fx.previews.get(*kind) {
                                    p.image(tex.id(), thumb, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                                }
                                let text = p.with_clip_rect(Rect::from_min_max(rect.min, Pos2::new(rect.right() - 24.0, rect.bottom())));
                                text.text(Pos2::new(thumb.right() + 6.0, rect.center().y), Align2::LEFT_CENTER, *name, FontId::proportional(11.5), TEXT);
                                let star_rect = Rect::from_center_size(Pos2::new(rect.right() - 12.0, rect.center().y), Vec2::splat(20.0));
                                let lit = is_fav(kind);
                                p.text(star_rect.center(), Align2::CENTER_CENTER, if lit { "★" } else { "☆" }, FontId::proportional(13.0), if lit { Color32::from_rgb(255, 205, 60) } else { DIM });
                                (resp, star_rect)
                            });
                            let (resp, star_rect) = row.inner;
                            if resp.clicked() && resp.interact_pointer_pos().is_some_and(|p| star_rect.contains(p)) {
                                star = Some(kind);
                            } else if resp.double_clicked() {
                                apply = Some(kind);
                            }
                            if row.response.hovered() {
                                hovered = Some(kind);
                            }
                            row.response.on_hover_text(format!("{name}\n{hint}\nDrag onto a clip, or double-click. ☆ stars it"));
                        }
                    } else {
                    // Narrower than the panel: the group is indented.
                    let cols = (((ui.available_width() + 8.0) / 108.0).floor() as usize).max(1);
                    for row in list.chunks(cols) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                            for (kind, name, _, hint) in row {
                                let id = egui::Id::new(("fx-tile", kind));
                                let tile = ui.dnd_drag_source(id, Dragged(kind.to_string()), |ui| {
                                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(100.0, 74.0), Sense::click_and_drag());
                                    let p = ui.painter();
                                    let thumb = Rect::from_min_size(rect.min, Vec2::new(100.0, 56.0));
                                    p.rect_filled(thumb, 3.0, BG2);
                                    if let Some(tex) = self.fx.previews.get(*kind) {
                                        p.image(tex.id(), thumb.shrink(1.0), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                                    }
                                    let edge = if resp.hovered() { accent() } else { Color32::from_gray(70) };
                                    p.rect_stroke(thumb, 3.0, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
                                    p.with_clip_rect(rect).text(Pos2::new(rect.left() + 1.0, thumb.bottom() + 4.0), Align2::LEFT_TOP, *name, FontId::proportional(10.5), TEXT);
                                    if is_fav(kind) {
                                        p.text(thumb.right_top() + Vec2::new(-4.0, 3.0), Align2::RIGHT_TOP, "★", FontId::proportional(12.0), Color32::from_rgb(255, 205, 60));
                                    }
                                    resp
                                });
                                if tile.inner.double_clicked() {
                                    apply = Some(kind);
                                }
                                if tile.response.hovered() {
                                    hovered = Some(kind);
                                }
                                tile.response.on_hover_text(format!("{name}\n{hint}\nDrag onto a clip, or double-click. Right-click to star it"))
                                    .context_menu(|ui| {
                                        if ui.button(if is_fav(kind) { "☆ Remove from favourites" } else { "★ Add to favourites" }).clicked() {
                                            star = Some(kind);
                                            ui.close_menu();
                                        }
                                    });
                            }
                        });
                        ui.add_space(2.0);
                    }
                    }
                    });
                }
                ui.add_space(8.0);
                ui.add(egui::Label::new(egui::RichText::new("Stabilization and effect keyframes are in the selected clip’s Effects inspector.").color(DIM).small()).wrap());
            });
        });
        if let Some(kind) = star {
            toggle_fav(&mut self.fx.favs, kind);
        }
        // Rest on an effect for a moment: the viewer shows the selected clip with it.
        let now = ui.input(|i| i.time);
        match (hovered, self.fx.hover) {
            (Some(k), Some((was, _))) if k == was => {}
            (Some(k), _) => self.fx.hover = Some((k, now)),
            (None, _) => self.fx.hover = None,
        }
        let want = self.fx.hover.filter(|(_, since)| now - since > 0.3).map(|(k, _)| k).filter(|_| self.selected.is_some() && !self.player.is_playing());
        if self.fx.hover.is_some() && want.is_none() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
        if want != self.fx.trying {
            self.fx.trying = want;
            self.rev += 1;
        }
        match layer {
            // The timeline takes it like a media file from the pool.
            Some(Some(resp)) => {
                let id = self.add_fx_layer_media();
                resp.dnd_set_drag_payload(crate::tracks::MediaDrag(id));
            }
            Some(None) => {
                let id = self.add_fx_layer_media();
                self.connect_media_at(id, self.playhead, 1);
                self.status = "Added an FX layer at the playhead: give it effects in the Inspector".into();
            }
            None => {}
        }
        if let Some(kind) = apply {
            match self.selected.or_else(|| self.look_target()) {
                Some(clip) => self.add_effect(clip, kind, &ui.ctx().clone()),
                None => self.status = "Select a clip first, or drag the effect onto one.".into(),
            }
        }
    }

    /// A small change to a clip's effects (a slider); a run of them is one
    /// undo step, settled when the pointer is let go.
    pub(crate) fn tweak_effects(&mut self, id: ClipId, f: impl FnOnce(&mut Vec<Effect>)) {
        if self.fx.before.is_none() {
            self.fx.before = Some(self.project.timeline.clone());
        }
        if let Some(list) = self.project.timeline.effects_mut(id) {
            f(list);
            self.rev += 1;
            self.dirty = true;
        }
    }

    /// Once per UI frame: turn a finished run of slider changes into one undo step.
    pub(crate) fn fx_edit_pending(&self) -> bool {
        self.fx.before.is_some()
    }

    pub(crate) fn settle_fx_edits(&mut self, ctx: &egui::Context) {
        if self.fx.before.is_some() && !ctx.is_using_pointer() && !ctx.wants_keyboard_input() {
            if let Some(before) = self.fx.before.take() {
                if before != self.project.timeline {
                    self.history.record_named(before, "Changed an effect");
                    self.status = "Changed an effect".into();
                }
            }
        }
    }

    /// The Inspector's Effects tab for a clip: its effects in the order they
    /// run, each with an on/off switch, its sliders, and buttons to move or
    /// remove it, then a menu to add another.
    pub(crate) fn effects_sections(&mut self, ui: &mut egui::Ui, id: ClipId) {
        self.stabilization_section(ui, id);
        let Some(list) = self.project.timeline.effects(id).cloned() else { return };
        let (start, length) = self.clip_span(id).unwrap_or((Time::ZERO, Time::ZERO));
        let local = (self.playhead - start).max(Time::ZERO).min(length);
        let mut jump = None;
        let batch_ids: Vec<ClipId> = if self.tracks.multi.len() > 1 && self.tracks.multi.contains(&id) {
            self.tracks.multi.iter().copied().filter(|&cid| self.shows_picture(cid)).collect()
        } else {
            vec![id]
        };
        if batch_ids.len() > 1 {
            ui.label(egui::RichText::new(format!("✨ Editing FX across {} selected clips", batch_ids.len())).small().color(accent()));
            ui.add_space(4.0);
        }
        let mut act: Option<Act> = None;
        let mut slid: Option<(usize, Effect)> = None;
        let mut save_default: Option<Effect> = None;
        let reset = inspector_ui::section(ui, "inspector-fx", "Effects", true, Some(!list.is_empty()), |ui| {
            if list.is_empty() {
                ui.add(egui::Label::new(egui::RichText::new("No effects yet. Drag one from the FX tab onto the clip, or add one below.").color(DIM)).wrap());
            }
            let last = list.len().saturating_sub(1);
            for (i, e) in list.iter().enumerate() {
                if i > 0 {
                    ui.separator();
                }
                ui.horizontal(|ui| {
                    if crate::theme::animated_switch(ui, ui.id().with(("fx_sw", id, i)), e.on)
                        .on_hover_text("Switch this effect on or off")
                        .clicked()
                    {
                        act = Some(Act::Toggle(i));
                    }
                    let name = if effects::is_known(&e.kind) { e.name().to_string() } else { format!("{} (newer version)", e.kind) };
                    ui.label(egui::RichText::new(name).color(if e.on { TEXT } else { DIM }).strong()).on_hover_text(effects::hint(&e.kind));
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(i > 0, egui::Button::new("Up").small()).on_hover_text("Run this one earlier").clicked() {
                        act = Some(Act::Up(i));
                    }
                    if ui.add_enabled(i < last, egui::Button::new("Down").small()).on_hover_text("Run this one later").clicked() {
                        act = Some(Act::Down(i));
                    }
                    if ui.small_button("★ Default").on_hover_text("Save these current settings as your default whenever you add this effect").clicked() {
                        save_default = Some(e.clone());
                    }
                    if ui.small_button("Remove").clicked() {
                        act = Some(Act::Remove(i));
                    }
                });
                let usual = Effect::new(&e.kind);
                let mut edited = e.clone();
                let (changed, seek) = crate::fx_keys_ui::controls(ui, id, i, &mut edited, local, length);
                if changed { slid = Some((i, edited.clone())); }
                if let Some(at) = seek { jump = Some(start + at); }
                for d in effects::dials(&e.kind) {
                    let mut v = e.dial(d.key);
                    crate::theme::prop_row(ui, d.label, (v - d.usual).abs() > 1e-3, |ui| {
                        let slider = egui::Slider::new(&mut v, d.min..=d.max).suffix(d.suffix).show_value(!d.suffix.is_empty()).max_decimals(1);
                        if ui.add(slider).on_hover_text(d.hint).changed() {
                            edited.dials.insert(d.key.to_string(), v);
                            slid = Some((i, edited.clone()));
                        }
                        if d.key == "hue" {
                            let (swatch, _) = ui.allocate_exact_size(Vec2::new(18.0, 14.0), Sense::hover());
                            ui.painter().rect_filled(swatch, 3.0, egui::ecolor::Hsva::new(v, 0.6, 1.0, 1.0));
                        }
                    });
                }
                if e.kind == "autocrop" {
                    // Two choices kept as dials: which sides to cut, and
                    // whether the picture then fills the frame or fits in it.
                    for (key, label, names) in [
                        ("sides", "Sides", &["All sides", "Top and bottom", "Left and right"][..]),
                        ("fit", "After crop", &["Fill the frame", "Fit, keep it all"][..]),
                    ] {
                        let now = (e.dial(key).round() as usize).min(names.len() - 1);
                        let mut pick = now;
                        crate::theme::prop_row(ui, label, now != 0, |ui| {
                            egui::ComboBox::from_id_salt(("autocrop", key, i)).selected_text(names[now]).show_ui(ui, |ui| {
                                for (n, name) in names.iter().enumerate() {
                                    ui.selectable_value(&mut pick, n, *name);
                                }
                            });
                        });
                        if pick != now {
                            edited.dials.insert(key.to_string(), pick as f32);
                            slid = Some((i, edited.clone()));
                        }
                    }
                }
                if let Some(mut c) = e.colour {
                    crate::theme::prop_row(ui, "Colour", Some(c) != usual.colour, |ui| {
                        if egui::color_picker::color_edit_button_srgb(ui, &mut c).changed() {
                            edited.colour = Some(c);
                            slid = Some((i, edited.clone()));
                        }
                    });
                }
            }
            ui.add_space(4.0);
            ui.menu_button("Add effect", |ui| {
                ui.set_min_width(170.0);
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    for group in GROUPS {
                        ui.label(egui::RichText::new(group).color(DIM).small());
                        for (kind, name, _, hint) in EFFECTS.iter().filter(|e| e.2 == group) {
                            if ui.button(*name).on_hover_text(*hint).clicked() {
                                act = Some(Act::Add(kind));
                                ui.close_menu();
                            }
                        }
                    }
                });
            });
            let mut apply_preset: Option<(String, Vec<Effect>)> = None;
            let mut delete_preset: Option<String> = None;
            ui.horizontal(|ui| {
                ui.menu_button("★ Attribute Presets", |ui| {
                    if !list.is_empty() {
                        ui.label(egui::RichText::new("Save current FX stack as preset:").small().color(DIM));
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut self.fx.preset_name).hint_text("e.g. Subscribe Overlay").desired_width(140.0));
                            if ui.button("Save").clicked() {
                                let key = if self.fx.preset_name.trim().is_empty() {
                                    format!("Preset {}", self.fx.presets.len() + 1)
                                } else {
                                    self.fx.preset_name.trim().to_string()
                                };
                                self.fx.presets.insert(key.clone(), list.clone());
                                save_fx_presets(&self.fx.presets);
                                self.fx.preset_name.clear();
                                self.status = format!("Saved FX attribute preset \"{key}\"");
                                ui.close_menu();
                            }
                        });
                        ui.separator();
                    }
                    if self.fx.presets.is_empty() {
                        ui.label(egui::RichText::new("No saved attribute presets yet.").small().color(DIM));
                    } else {
                        for (pname, stack) in &self.fx.presets {
                            ui.horizontal(|ui| {
                                if ui.button(format!("★ {pname} ({} FX)", stack.len())).clicked() {
                                    apply_preset = Some((pname.clone(), stack.clone()));
                                    ui.close_menu();
                                }
                                if ui.small_button("✕").clicked() {
                                    delete_preset = Some(pname.clone());
                                }
                            });
                        }
                    }
                });
            });
            if let Some(del) = delete_preset {
                self.fx.presets.remove(&del);
                save_fx_presets(&self.fx.presets);
            }
            if let Some((pname, stack)) = apply_preset {
                let ids = batch_ids.clone();
                self.edit(&format!("Applied preset \"{pname}\""), |t| {
                    for cid in ids {
                        if let Some(l) = t.effects_mut(cid) {
                            *l = stack.clone();
                        }
                    }
                    Ok(())
                });
            }
        });
        if let Some(at) = jump { self.seek(at); }
        if let Some((i, edited)) = slid {
            self.tweak_effects(id, |l| {
                if let Some(e) = l.get_mut(i) {
                    *e = edited.clone();
                }
            });
            for &cid in &batch_ids {
                if cid == id {
                    continue;
                }
                self.tweak_effects(cid, |l| {
                    if let Some(e) = l.iter_mut().find(|e| e.kind == edited.kind) {
                        *e = edited.clone();
                    } else {
                        l.push(edited.clone());
                    }
                });
            }
        }
        if reset {
            let label = if batch_ids.len() > 1 {
                format!("Removed effects from {} clips", batch_ids.len())
            } else {
                "Removed the clip's effects".into()
            };
            self.edit(&label, |t| {
                for &cid in &batch_ids {
                    if let Some(l) = t.effects_mut(cid) {
                        l.clear();
                    }
                }
                Ok(())
            });
        }
        if let Some(mut def) = save_default {
            def.amount = def.amount_at(local);
            def.keys.clear();
            let name = def.name().to_string();
            self.fx.defaults.insert(def.kind.clone(), def);
            save_fx_defaults(&self.fx.defaults);
            self.status = format!("Saved default settings for {name}");
        }
        let Some(act) = act else { return };
        let name = |i: usize| list.get(i).map_or("effect", |e| e.name());
        let what = match &act {
            Act::Toggle(i) => format!("Switched {} {}", name(*i), if list.get(*i).is_some_and(|e| e.on) { "off" } else { "on" }),
            Act::Up(i) | Act::Down(i) => format!("Moved {}", name(*i)),
            Act::Remove(i) => format!("Removed {}", name(*i)),
            Act::Add(kind) => format!("Added {}", effects::name(kind)),
        };
        let target_kind = match &act {
            Act::Toggle(i) | Act::Remove(i) => list.get(*i).map(|e| e.kind.clone()),
            _ => None,
        };
        let new_on = matches!(act, Act::Toggle(i) if !list.get(i).is_some_and(|e| e.on));
        let add_fx = match &act {
            Act::Add(kind) => Some(self.fx.defaults.get(*kind).cloned().unwrap_or_else(|| Effect::new(kind))),
            _ => None,
        };
        self.edit(&what, |t| {
            for &cid in &batch_ids {
                let Some(l) = t.effects_mut(cid) else { continue };
                if let Some(ref fx) = add_fx {
                    l.push(fx.clone());
                } else if cid == id {
                    apply(l, &act);
                } else {
                    match &act {
                        Act::Add(_) => {}
                        Act::Toggle(_) => {
                            if let Some(ref k) = target_kind {
                                if let Some(e) = l.iter_mut().find(|e| e.kind == *k) {
                                    e.on = new_on;
                                }
                            }
                        }
                        Act::Remove(_) => {
                            if let Some(ref k) = target_kind {
                                l.retain(|e| e.kind != *k);
                            }
                        }
                        Act::Up(_) | Act::Down(_) => apply(l, &act),
                    }
                }
            }
            Ok(())
        });
    }
}

/// Carry out a button in the Effects tab on a clip's list. Out-of-range
/// places do nothing.
fn apply(list: &mut Vec<Effect>, act: &Act) {
    match *act {
        Act::Toggle(i) => {
            if let Some(e) = list.get_mut(i) {
                e.on = !e.on;
            }
        }
        Act::Up(i) if i > 0 && i < list.len() => list.swap(i - 1, i),
        Act::Down(i) if i + 1 < list.len() => list.swap(i, i + 1),
        Act::Remove(i) if i < list.len() => {
            list.remove(i);
        }
        Act::Add(kind) => list.push(Effect::new(kind)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(list: &[Effect]) -> Vec<&str> {
        list.iter().map(|e| e.kind.as_str()).collect()
    }

    #[test]
    fn moving_an_effect_swaps_it_with_its_neighbour() {
        let mut l = vec![Effect::new("blur"), Effect::new("crt"), Effect::new("glitch")];
        apply(&mut l, &Act::Up(2));
        assert_eq!(kinds(&l), ["blur", "glitch", "crt"]);
        apply(&mut l, &Act::Down(0));
        assert_eq!(kinds(&l), ["glitch", "blur", "crt"]);
    }

    #[test]
    fn moving_past_either_end_does_nothing() {
        let mut l = vec![Effect::new("blur"), Effect::new("crt")];
        apply(&mut l, &Act::Up(0));
        apply(&mut l, &Act::Down(1));
        apply(&mut l, &Act::Remove(5));
        assert_eq!(kinds(&l), ["blur", "crt"]);
    }

    #[test]
    fn switching_off_keeps_the_effect_in_its_place() {
        let mut l = vec![Effect::new("blur"), Effect::new("crt")];
        apply(&mut l, &Act::Toggle(0));
        assert!(!l[0].on && l[1].on);
        apply(&mut l, &Act::Remove(0));
        apply(&mut l, &Act::Add("vhs"));
        assert_eq!(kinds(&l), ["crt", "vhs"]);
    }

    #[test]
    fn every_preview_asks_ffmpeg_for_one_raw_frame() {
        for (kind, ..) in EFFECTS {
            let args = preview_args(kind);
            assert!(args.iter().any(|a| a.starts_with("[0:v]setsar=1,") && a.ends_with("format=rgba[out]")), "{kind}");
            assert!(args.windows(2).any(|w| w[0] == "-frames:v" && w[1] == "1"));
        }
    }
}

/// Borders found in the background, waiting for the app to put them on their clips.
static BORDERS_FOUND: std::sync::Mutex<Vec<(ClipId, Option<[f32; 4]>)>> = std::sync::Mutex::new(Vec::new());

impl App {
    /// Auto crop: look at the clip on another thread and find its black border.
    fn start_border_detect(&mut self, clip: ClipId, ctx: &egui::Context) {
        let tl = &self.project.timeline;
        let (media, source_in, len) = if let Some(c) = tl.clips.iter().find(|c| c.id == clip) {
            (c.media, c.source_in, c.duration)
        } else if let Some(c) = tl.connected.iter().find(|c| c.id == clip) {
            (c.media, c.source_in, c.duration)
        } else {
            return;
        };
        let Some(m) = self.project.media(media) else { return };
        let (path, size) = (m.path.clone(), (m.width, m.height));
        let secs = len.secs().clamp(1.0, 30.0);
        self.status = "Auto crop: looking for the black border…".into();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let found = retrocut_media::detect_borders(&path, source_in.secs(), secs, size);
            if let Ok(mut list) = BORDERS_FOUND.lock() {
                list.push((clip, found));
            }
            ctx.request_repaint();
        });
    }

    /// Puts borders found in the background onto their Auto crop effects.
    pub(crate) fn collect_borders(&mut self) {
        let found: Vec<(ClipId, Option<[f32; 4]>)> = BORDERS_FOUND.lock().map(|mut l| std::mem::take(&mut *l)).unwrap_or_default();
        for (clip, sides) in found {
            let Some(sides) = sides else {
                self.status = "Auto crop couldn't read that clip.".into();
                continue;
            };
            let none = sides.iter().all(|s| *s < 0.002);
            let done = self.edit("Auto crop found the border", |t| {
                if let Some(list) = t.effects_mut(clip) {
                    if let Some(e) = list.iter_mut().rev().find(|e| e.kind == "autocrop") {
                        for (key, v) in ["cl", "ct", "cr", "cb"].iter().zip(sides) {
                            e.dials.insert((*key).into(), v);
                        }
                    }
                }
                Ok(())
            });
            if done.is_some() {
                self.status = if none {
                    "Auto crop: no black border found on this clip.".into()
                } else {
                    format!("Auto crop: cut {:.0}% off the left, {:.0}% top, {:.0}% right, {:.0}% bottom.", sides[0] * 100.0, sides[1] * 100.0, sides[2] * 100.0, sides[3] * 100.0)
                };
            }
        }
    }
}
