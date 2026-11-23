//! The Backgrounds tab on the Edit page: the moving Anton Retro pattern, the
//! abstract looks and plain colours, ready to drag onto the timeline.
//!
//! A background goes on the timeline like any clip and can be stretched to
//! any length. It is made by ffmpeg as it plays (see
//! `retrocut_media::background`), so there is no file to lose. Dragging or
//! double-clicking a tile first puts it in the project's media, then it is
//! added the same way a media file is.

use crate::{tracks, App, accent, BG2, DIM, TEXT};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use retrocut_core::{MediaId, MediaItem, Time};
use retrocut_media::background::{self, Background, GradientPreset, Scene, StarburstPreset, RED, SIZES};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

/// Preview picture size (16:9, like the tiles).
const PREVIEW: (u32, u32) = (192, 108);
/// How long a background is when double-clicked onto the end of the timeline.
pub const DEFAULT_SECS: f64 = 10.0;

/// A finished preview: the background's path and its RGBA picture.
type Preview = (PathBuf, Vec<u8>);

pub struct State {
    /// Show the Backgrounds tab instead of the media pool.
    pub browsing: bool,
    /// Pattern tile width (Small, Medium or Large).
    size: u32,
    /// The colour in the picker, and colours picked so far.
    custom: [u8; 3],
    picked: Vec<[u8; 3]>,
    /// The colour scheme the abstract looks are shown and added in.
    scheme: Option<retrocut_media::scenes::Colours>,
    pub(crate) previews: HashMap<PathBuf, egui::TextureHandle>,
    asked: HashSet<PathBuf>,
    rx: Receiver<Preview>,
    tx: Sender<Preview>,
}

impl Default for State {
    fn default() -> Self {
        let (tx, rx) = channel();
        State {
            browsing: false,
            size: background::DEFAULT_SIZE,
            custom: [0x1d, 0x2a, 0x44],
            picked: Vec::new(),
            scheme: None,
            previews: HashMap::new(),
            asked: HashSet::new(),
            rx,
            tx,
        }
    }
}

/// The library entry for a background in a project of this format: no
/// file, no sound, as long as you like.
pub fn media_item(bg: Background, size: (u32, u32), fps: f64) -> MediaItem {
    MediaItem {
        id: 0,
        path: bg.path(),
        name: bg.name(),
        // What it starts as on the timeline; it can be stretched (see `App::media_len`).
        duration: Time::from_secs(DEFAULT_SECS),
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

/// What a background kind word (as the assistant gives it) means.
pub fn from_kind(kind: &str, colour: Option<&str>, size: Option<u32>) -> Option<Background> {
    let hex = |s: &str| {
        let s = s.trim_start_matches('#');
        background::parse(std::path::Path::new(&format!("{}color/{s}", background::PREFIX)))
    };
    let kind = kind.to_lowercase().replace([' ', '_'], "-");
    if let Some(scene) = Scene::parse(&kind) {
        return Some(Background::Scene(scene, None));
    }
    match kind.as_str() {
        "dots" | "dot-wave" => Some(Background::Scene(Scene::Dotwave, None)),
        k if background::Generator::parse(k).is_some() => background::Generator::parse(k).map(Background::Generator),
        "crumpled-paper" | "paper" => Some(Background::CrumpledPaper { moving: true }),
        "anton-retro" | "retro" | "pattern" => Some(Background::AntonRetro { size: size.unwrap_or(background::DEFAULT_SIZE).clamp(400, 3000) }),
        "black" => Some(Background::Color([0, 0, 0])),
        "white" => Some(Background::Color([255, 255, 255])),
        "red" | "anton-retro-red" => Some(Background::Color(RED)),
        "colour" | "color" => hex(colour?),
        _ => None,
    }
}

impl App {
    /// Put a background in the project's media (once) and return its id.
    pub(crate) fn add_background(&mut self, bg: Background) -> MediaId {
        let f = self.project.format();
        let fps = f.fps_num.max(1) as f64 / f.fps_den.max(1) as f64;
        let known = self.project.media.len();
        let id = self.project.add_media(media_item(bg, (f.width, f.height), fps));
        if self.project.media.len() > known {
            self.queue_assets(id);
            self.dirty = true;
        }
        id
    }

    /// Asks for a preview picture of `bg`, made on another thread.
    pub(crate) fn ask_preview(&mut self, bg: Background, ctx: &egui::Context) {
        let path = bg.path();
        if !self.bg.asked.insert(path.clone()) {
            return;
        }
        let (tx, ctx) = (self.bg.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            // A little way in, so the pattern isn't at its starting corner.
            if let Some(rgba) = retrocut_media::thumbs::thumbnail(&path, false, 30.0, PREVIEW) {
                tx.send((path, rgba)).ok();
                ctx.request_repaint();
            }
        });
    }

    /// The Backgrounds tab, in place of the media pool.
    pub(crate) fn backgrounds_browser(&mut self, ui: &mut egui::Ui) {
        while let Ok((path, rgba)) = self.bg.rx.try_recv() {
            let image = egui::ColorImage::from_rgba_unmultiplied([PREVIEW.0 as usize, PREVIEW.1 as usize], &rgba);
            let tex = ui.ctx().load_texture(format!("bg-{}", path.display()), image, egui::TextureOptions::LINEAR);
            self.bg.previews.insert(path, tex);
        }
        let mut add: Option<Background> = None;
        let mut drag: Option<(Background, egui::Response)> = None;
        let width = ui.available_width();
        egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
            ui.set_max_width(width - 16.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new("Drag one onto the timeline and stretch it as long as you like. Double-click to add 10 seconds at the end.")
                        .color(DIM)
                        .small(),
                )
                .wrap(),
            );
            ui.add_space(4.0);
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(width - 16.0);
                let cols = (((width - 16.0 + 8.0) / 108.0).floor() as usize).max(1);

                ui.add_space(6.0);
                ui.label(egui::RichText::new("Abstract").color(TEXT).strong());
                ui.add_space(2.0);
                self.scheme_picker(ui);
                ui.add_space(4.0);
                let scheme = self.bg.scheme;
                let scenes = Scene::ALL.map(|s| Background::Scene(s, scheme));
                for bg in scenes {
                    self.ask_preview(bg, ui.ctx());
                }
                for row in scenes.chunks(cols) {
                    self.background_row(ui, row, &mut add, &mut drag);
                }

                ui.add_space(8.0);
                ui.label(egui::RichText::new("Moving").color(TEXT).strong());
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Pattern size").color(DIM).small());
                    for (label, size) in SIZES {
                        ui.selectable_value(&mut self.bg.size, size, label);
                    }
                });
                ui.add_space(2.0);
                let retro = Background::AntonRetro { size: self.bg.size };
                let paper = Background::CrumpledPaper { moving: true };
                let wood = Background::Wood { moving: true };
                let moving_bgs = [
                    retro,
                    paper,
                    wood,
                    Background::Starburst { preset: StarburstPreset::Sun, moving: true },
                    Background::Starburst { preset: StarburstPreset::Retro, moving: true },
                    Background::Starburst { preset: StarburstPreset::Sky, moving: true },
                    Background::Starburst { preset: StarburstPreset::Cyber, moving: true },
                    Background::Starburst { preset: StarburstPreset::Gold, moving: true },
                    Background::Starburst { preset: StarburstPreset::Mint, moving: true },
                    Background::Gradient { preset: GradientPreset::Sunset, moving: true },
                    Background::Gradient { preset: GradientPreset::Ocean, moving: true },
                    Background::Gradient { preset: GradientPreset::Aurora, moving: true },
                    Background::Gradient { preset: GradientPreset::Neon, moving: true },
                    Background::Gradient { preset: GradientPreset::Synthwave, moving: true },
                    Background::Gradient { preset: GradientPreset::CyberGrid, moving: true },
                    Background::Grid,
                    Background::Checker,
                ];
                for bg in moving_bgs {
                    self.ask_preview(bg, ui.ctx());
                }
                for row in moving_bgs.chunks(cols) {
                    self.background_row(ui, row, &mut add, &mut drag);
                }

                // Resolve's Generators list.
                for (title, list) in [
                    ("Generators", &background::Generator::LOOKS[..]),
                    ("Test patterns", &background::Generator::TEST_PATTERNS[..]),
                ] {
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(title).color(TEXT).strong());
                    ui.add_space(2.0);
                    let gens: Vec<Background> = list.iter().map(|g| Background::Generator(*g)).collect();
                    for &bg in &gens {
                        self.ask_preview(bg, ui.ctx());
                    }
                    for row in gens.chunks(cols) {
                        self.background_row(ui, row, &mut add, &mut drag);
                    }
                }

                ui.add_space(8.0);
                ui.label(egui::RichText::new("Gradients").color(TEXT).strong());
                let gradients = [
                    Background::Gradient { preset: GradientPreset::Sunset, moving: false },
                    Background::Gradient { preset: GradientPreset::Ocean, moving: false },
                    Background::Gradient { preset: GradientPreset::Midnight, moving: false },
                    Background::Gradient { preset: GradientPreset::CottonCandy, moving: false },
                    Background::Gradient { preset: GradientPreset::Crimson, moving: false },
                    Background::Gradient { preset: GradientPreset::WarmPaper, moving: false },
                    Background::Gradient { preset: GradientPreset::Synthwave, moving: false },
                    Background::Gradient { preset: GradientPreset::CyberGrid, moving: false },
                    Background::Gradient { preset: GradientPreset::Emerald, moving: false },
                    Background::Gradient { preset: GradientPreset::Volcano, moving: false },
                    Background::Gradient { preset: GradientPreset::Lavender, moving: false },
                    Background::Gradient { preset: GradientPreset::Obsidian, moving: false },
                ];
                for bg in gradients { self.ask_preview(bg, ui.ctx()); }
                for row in gradients.chunks(cols) {
                    self.background_row(ui, row, &mut add, &mut drag);
                }

                ui.add_space(8.0);
                ui.label(egui::RichText::new("Still textures").color(TEXT).strong());
                let mut stills = vec![Background::CrumpledPaper { moving: false }, Background::Wood { moving: false }];
                for n in 1..=8u8 {
                    stills.push(Background::CrumpledPaperFrame(n));
                }
                for &bg in &stills { self.ask_preview(bg, ui.ctx()); }
                for row in stills.chunks(cols) {
                    self.background_row(ui, row, &mut add, &mut drag);
                }
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Colours").color(TEXT).strong());
                ui.add_space(2.0);
                let mut colours: Vec<Background> = [[0, 0, 0], RED, [255, 255, 255]].into_iter().map(Background::Color).collect();
                colours.extend(self.bg.picked.iter().map(|c| Background::Color(*c)));
                for row in colours.chunks(cols) {
                    self.background_row(ui, row, &mut add, &mut drag);
                    ui.add_space(2.0);
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Pick a colour…").color(TEXT));
                    egui::color_picker::color_edit_button_srgb(ui, &mut self.bg.custom);
                    if ui.button("Add tile").on_hover_text("Adds a tile in this colour above").clicked() && !self.bg.picked.contains(&self.bg.custom) {
                        self.bg.picked.push(self.bg.custom);
                    }
                });
            });
        });
        if let Some((bg, resp)) = drag {
            // The timeline takes it like a media file from the pool.
            let id = self.add_background(bg);
            resp.dnd_set_drag_payload(tracks::MediaDrag(id));
        }
        if let Some(bg) = add {
            let id = self.add_background(bg);
            self.append_media(id);
            self.status = format!("Added {} at the end of the timeline", bg.name());
        }
    }

    /// The colour schemes for the abstract looks: their own colours, ten
    /// ready-made schemes, or five colours of your own.
    fn scheme_picker(&mut self, ui: &mut egui::Ui) {
        use retrocut_media::scenes::THEMES;
        let swatch = |ui: &mut egui::Ui, colours: Option<&[[u8; 3]; 5]>, on: bool, tip: &str| {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(38.0, 20.0), Sense::click());
            let p = ui.painter();
            match colours {
                Some(c) => {
                    for (i, x) in c.iter().enumerate() {
                        let w = rect.width() / 5.0;
                        p.rect_filled(Rect::from_min_size(Pos2::new(rect.left() + w * i as f32, rect.top()), Vec2::new(w, rect.height())), 0.0, Color32::from_rgb(x[0], x[1], x[2]));
                    }
                }
                None => {
                    p.rect_filled(rect, 3.0, BG2);
                    p.text(rect.center(), Align2::CENTER_CENTER, "Own", FontId::proportional(10.0), TEXT);
                }
            }
            p.rect_stroke(rect, 3.0, Stroke::new(if on { 2.0_f32 } else { 1.0 }, if on { accent() } else if resp.hovered() { TEXT } else { Color32::from_gray(70) }), StrokeKind::Inside);
            resp.on_hover_text(tip).clicked()
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
            ui.label(egui::RichText::new("Colours").color(DIM).small());
            if swatch(ui, None, self.bg.scheme.is_none(), "Each look's own colours") {
                self.bg.scheme = None;
            }
            for (name, c) in THEMES {
                if swatch(ui, Some(&c), self.bg.scheme == Some(c), name) {
                    self.bg.scheme = Some(c);
                }
            }
        });
        // Your own: start from the scheme in use and change any colour.
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Your own").color(DIM).small());
            let mut c = self.bg.scheme.unwrap_or(THEMES[0].1);
            let mut changed = false;
            for x in c.iter_mut() {
                changed |= ui.color_edit_button_srgb(x).changed();
            }
            if changed {
                self.bg.scheme = Some(c);
            }
        });
    }

    /// One row of background tiles.
    fn background_row(&mut self, ui: &mut egui::Ui, row: &[Background], add: &mut Option<Background>, drag: &mut Option<(Background, egui::Response)>) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
            for bg in row {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(100.0, 74.0), Sense::click_and_drag());
                let p = ui.painter();
                let thumb = Rect::from_min_size(rect.min, Vec2::new(100.0, 56.0));
                match bg {
                    Background::Color(c) => {
                        p.rect_filled(thumb, 3.0, Color32::from_rgb(c[0], c[1], c[2]));
                    }
                    Background::AntonRetro { .. }
                    | Background::CrumpledPaper { .. }
                    | Background::CrumpledPaperFrame(_)
                    | Background::Wood { .. }
                    | Background::Gradient { .. }
                    | Background::Starburst { .. }
                    | Background::Grid
                    | Background::Checker
                    | Background::Generator(_)
                    | Background::Scene(..) => {
                        p.rect_filled(thumb, 3.0, BG2);
                        if let Some(tex) = self.bg.previews.get(&bg.path()) {
                            p.image(tex.id(), thumb.shrink(1.0), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                        }
                    }
                }
                let edge = if resp.hovered() { accent() } else { Color32::from_gray(70) };
                p.rect_stroke(thumb, 3.0, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
                p.with_clip_rect(rect).text(Pos2::new(rect.left() + 1.0, thumb.bottom() + 4.0), Align2::LEFT_TOP, bg.name(), FontId::proportional(10.5), TEXT);
                if resp.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                }
                if resp.double_clicked() {
                    *add = Some(*bg);
                }
                let tip = if bg.animated() { "Animated. Drag onto the timeline, or double-click" } else { "Drag onto the timeline, or double-click" };
                if resp.drag_started() {
                    *drag = Some((*bg, resp));
                } else {
                    resp.on_hover_text(format!("{}\n{tip}", bg.name()));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_background_item_has_no_sound_and_starts_ten_seconds_long() {
        let m = media_item(Background::AntonRetro { size: 1200 }, (1080, 1920), 30.0);
        assert!(m.has_video && !m.has_audio && !m.still);
        assert_eq!(m.duration, Time::from_secs(DEFAULT_SECS));
        assert_eq!((m.width, m.height), (1080, 1920));
        assert_eq!(m.name, "Anton Retro");
        assert!(background::parse(&m.path).is_some());
    }

    #[test]
    fn kind_words_name_backgrounds() {
        assert_eq!(from_kind("Anton Retro", None, None), Some(Background::AntonRetro { size: 1200 }));
        assert_eq!(from_kind("anton_retro", None, Some(1800)), Some(Background::AntonRetro { size: 1800 }));
        assert_eq!(from_kind("black", None, None), Some(Background::Color([0, 0, 0])));
        assert_eq!(from_kind("colour", Some("#12AB34"), None), Some(Background::Color([0x12, 0xab, 0x34])));
        assert_eq!(from_kind("colour", None, None), None);
        assert_eq!(from_kind("stars", None, None), None);
    }

    #[test]
    fn the_abstract_looks_are_reachable_by_name() {
        for (kind, scene) in [("aurora", Scene::Aurora), ("Glass", Scene::Glass), ("orbs", Scene::Orbs), ("RIBBONS", Scene::Ribbons), ("prism", Scene::Prism), ("dotwave", Scene::Dotwave), ("dot wave", Scene::Dotwave)] {
            assert_eq!(from_kind(kind, None, None), Some(Background::Scene(scene, None)), "{kind}");
        }
        // Each is a library item like any other background, in any format.
        for scene in Scene::ALL {
            let m = media_item(Background::Scene(scene, None), (1080, 1350), 30.0);
            assert_eq!(m.name, scene.label());
            assert_eq!(background::parse(&m.path), Some(Background::Scene(scene, None)));
            assert!(Background::Scene(scene, None).animated());
        }
    }
}
