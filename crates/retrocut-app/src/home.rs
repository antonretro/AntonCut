//! The Home screen, first-run setup, the guided tour, the shortcuts list
//! and the About window.

use crate::{paint_cover, App, Page, accent, BG0, BG1, BG2, DIM, LINE, TEXT};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use retrocut_core::{Project, Time};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::SystemTime;

/// What a recent project looks like on its card.
struct Card {
    name: String,
    length: Time,
    clips: usize,
    modified: Option<SystemTime>,
    format: String,
    thumb: Option<egui::TextureHandle>,
}

type Loaded = (PathBuf, Option<(String, Time, usize, String)>, Option<((u32, u32), Vec<u8>)>);

#[derive(Clone, Debug)]
pub struct NewProjectSurvey {
    pub name: String,
    pub format: String,
    pub fps: u32,
    pub vibe: &'static str,
}

pub struct State {
    cards: HashMap<PathBuf, Option<Card>>,
    tx: Sender<Loaded>,
    rx: Receiver<Loaded>,
    /// First-run setup: the step showing, or `None` when closed.
    pub setup: Option<usize>,
    take_tour: bool,
    /// The guided tour: the step showing.
    pub tour: Option<usize>,
    pub about: bool,
    pub keys: bool,
    /// The Preferences window is open (see `prefs_ui.rs`).
    pub prefs: bool,
    /// Where things are on screen this frame, for the tour to point at.
    pub areas: HashMap<&'static str, Rect>,
    /// New-version note and the What's new window.
    pub updates: crate::updates::State,
    /// Phone inbox polling (see `phone_inbox.rs`).
    pub phone: crate::phone_inbox::State,
    /// The Ideas board (see `ideas.rs`).
    pub ideas: crate::ideas::State,
    /// The Cutting Board's scrubber and preview (see `cutting_ui.rs`).
    pub cutting: crate::cutting_ui::State,
    /// What the Check tab is following while it plays (see `check_ui.rs`).
    pub check: crate::check_ui::State,
    /// "Check the shots" on the Check page (see `shot_check`).
    pub shots: crate::shot_check::State,
    /// New-project setup survey modal when starting a project from Home.
    pub survey: Option<NewProjectSurvey>,
}

impl Default for State {
    fn default() -> Self {
        let (tx, rx) = channel();
        State { cards: HashMap::new(), tx, rx, setup: None, take_tour: true, tour: None, about: false, keys: false, prefs: false, areas: HashMap::new(), updates: Default::default(), phone: Default::default(), ideas: Default::default(), cutting: Default::default(), check: Default::default(), shots: Default::default(), survey: None }
    }
}

/// The formats offered for a new project, as (format name, label, note).
const STARTS: [(&str, &str, &str); 4] = [
    ("YouTube 16:9", "YouTube video", "16:9 · 1920×1080"),
    ("Shorts 9:16", "Short / Reel / TikTok", "9:16 · 1080×1920"),
    ("IG Post 4:5", "Instagram post", "4:5 · 1080×1350"),
    ("Square 1:1", "Square", "1:1 · 1080×1080"),
];

/// Shortcuts that work today, grouped. Kept in step with `shortcuts()` in main.rs.
pub const KEYS: &[(&str, &[(&str, &str)])] = &[
    ("Playback", &[("Space", "Play / pause"), ("Home / End", "Go to start / end"), ("F11", "Full screen on / off")]),
    (
        "Editing",
        &[
            ("B", "Split at the playhead"),
            ("Delete", "Delete the selected clip, range or transition (the gap closes)"),
            ("Alt + ← / →", "Move the selected clip earlier / later"),
            ("Shift + click", "Select a range of clips"),
            ("G", "Group the selection into a section"),
            ("Ctrl + T", "Add a cross dissolve"),
            ("Ctrl + Alt + L", "Link / unlink a sound to its clip"),
            ("Ctrl + Z / Ctrl + Y", "Undo / redo"),
        ],
    ),
    ("View", &[("Shift + Z", "Zoom the timeline to fit")]),
    ("Project", &[("Ctrl + S", "Save"), ("Ctrl + Shift + S", "Save as"), ("Ctrl + O", "Open")]),
];

/// The tour: (area to point at, title, text).
const TOUR: [(&str, &str, &str); 6] = [
    ("pool", "Your media", "Switch between ⊞ Grid and ☰ List next to Search. Drop files from File Explorer here to import—or drop directly onto the Timeline to import & add them right away. Transitions & FX sit in the tabs beside Media. Move the pointer over a video to scrub through it, and rest on an effect to try it on the selected clip."),
    ("viewer", "The viewer", "Shows the edit at the playhead, or hover any timeline clip to skim it. Space plays and pauses with sound. Double-click a title to type into it, and ▶ YT shows where YouTube's play bar and buttons will sit."),
    ("timeline", "The magnetic timeline", "Clips snap edge to edge with clip audio tucked cleanly into the bottom sublayer (toggle Sublayer anytime, or drag the audio strip down to detach to A2+). Press B to split, G to group, Ctrl+T or drag over yellow [ ] cut brackets for transitions, or right-click for freeze frames and Move it (punch-ins, pulse on the beat). Shift+click selects a range, Ctrl+click adds one, and Ctrl+K finds any command."),
    ("format", "One edit, every shape", "Switch the same edit between YouTube, Shorts and Instagram here. The frame rate stays where you set it, and Backdrop puts a picture behind footage that doesn't fill the frame."),
    ("pages", "Pages", "Library lists your footage folders, Captions writes subtitles from what's said, Ship exports the video. Home brings you back to your projects."),
    ("", "You're set", "Help > Getting started brings this tour back any time. Help > Keyboard shortcuts lists every key."),
];

fn ago(t: SystemTime) -> String {
    let secs = SystemTime::now().duration_since(t).map(|d| d.as_secs()).unwrap_or(0);
    match secs {
        0..=89 => "just now".into(),
        90..=3599 => format!("{} minutes ago", secs / 60),
        3600..=86_399 => format!("{} hours ago", secs / 3600),
        86_400..=172_799 => "yesterday".into(),
        _ => format!("{} days ago", secs / 86_400),
    }
}

/// Reads a project's name, length and first picture, off the UI thread.
fn load_card(path: PathBuf, tx: Sender<Loaded>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let Ok(p) = Project::load(&path) else {
            tx.send((path, None, None)).ok();
            ctx.request_repaint();
            return;
        };
        let info = (p.name.clone(), p.timeline.duration(), p.timeline.clips.len(), p.format().name.clone());
        // The first frame of the first clip with a picture.
        let thumb = p.timeline.clips.iter().find_map(|c| {
            let m = p.media(c.media).filter(|m| m.has_video && (m.path.is_file() || retrocut_media::background::is_generated(&m.path)))?;
            let size = retrocut_media::thumbs::thumb_size(m.width, m.height, 124);
            let rgba = retrocut_media::thumbs::thumbnail(&m.path, m.still, c.source_in.secs(), size)?;
            Some((size, rgba))
        });
        tx.send((path, Some(info), thumb)).ok();
        ctx.request_repaint();
    });
}

impl App {
    /// Once per UI frame: take in loaded project cards.
    pub(crate) fn collect_cards(&mut self, ctx: &egui::Context) {
        while let Ok((path, info, thumb)) = self.h.rx.try_recv() {
            let card = info.map(|(name, length, clips, format)| Card {
                name,
                length,
                clips,
                format,
                modified: std::fs::metadata(&path).and_then(|m| m.modified()).ok(),
                thumb: thumb.map(|((w, h), rgba)| {
                    ctx.load_texture(format!("card-{}", path.display()), egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], &rgba), egui::TextureOptions::LINEAR)
                }),
            });
            self.h.cards.insert(path, card);
        }
    }

    /// A new, empty project in the chosen format, ready to edit.
    fn start_project(&mut self, format: &str) {
        self.new_project();
        if let Some(i) = self.project.formats.iter().position(|f| f.name == format) {
            self.project.active_format = i;
        }
        self.page = Page::Edit;
        self.status = format!("New {format} project. Drop footage anywhere to begin.");
    }

    fn open_from_home(&mut self, path: PathBuf) {
        self.open(path);
        self.h.cards.clear(); // dates change once it's saved again
        self.page = Page::Edit;
    }

    pub(crate) fn home_page(&mut self, ctx: &egui::Context) {
        self.collect_cards(ctx);
        let mut open: Option<PathBuf> = None;
        let mut forget: Option<PathBuf> = None;
        let mut start: Option<&str> = None;

        egui::SidePanel::left("home-left").frame(egui::Frame::new().fill(BG1).inner_margin(24.0)).exact_width(330.0).resizable(false).show(ctx, |ui| {
            // Without ffmpeg nothing opens or exports: say so first, with the fix.
            if self.ffmpeg_missing() {
                egui::Frame::new().fill(Color32::from_rgb(64, 28, 30)).inner_margin(10.0).corner_radius(6.0).show(ui, |ui| {
                    ui.label(egui::RichText::new("AntonCut needs ffmpeg to open and export video.").strong().color(Color32::WHITE));
                    ui.add_space(4.0);
                    self.ready_panel(ui, true);
                });
                ui.add_space(12.0);
            }
            // The wordmark.
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Anton").size(30.0).strong().color(Color32::WHITE));
                ui.add_space(-6.0);
                ui.label(egui::RichText::new("Cut").size(30.0).strong().color(accent()));
            });
            ui.label(egui::RichText::new("Fast, free, open-source video editing").color(DIM));
            ui.add_space(26.0);

            ui.label(egui::RichText::new("New project").strong().color(TEXT));
            ui.add_space(6.0);
            for (format, label, note) in STARTS {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 46.0), Sense::click());
                let p = ui.painter();
                p.rect_filled(rect, 6.0, if resp.hovered() { Color32::from_rgb(52, 52, 60) } else { BG2 });
                // A little frame in the format's shape.
                let f = self.project.formats.iter().find(|f| f.name == format).map_or(16.0 / 9.0, |f| f.aspect());
                let box_h = 28.0;
                let shape = Rect::from_center_size(Pos2::new(rect.left() + 28.0, rect.center().y), Vec2::new((box_h * f).min(40.0), if f > 1.4 { box_h * f.min(1.43) / f } else { box_h }));
                p.rect_stroke(shape, 2.0, Stroke::new(1.5_f32, if resp.hovered() { accent() } else { Color32::from_gray(150) }), StrokeKind::Inside);
                p.text(Pos2::new(rect.left() + 58.0, rect.center().y - 7.0), Align2::LEFT_CENTER, label, FontId::proportional(13.0), Color32::WHITE);
                p.text(Pos2::new(rect.left() + 58.0, rect.center().y + 9.0), Align2::LEFT_CENTER, note, FontId::proportional(10.5), DIM);
                if resp.clicked() {
                    start = Some(format);
                }
                ui.add_space(6.0);
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Open project…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("AntonCut project", &["acproj", "rcproj"]).pick_file() {
                        open = Some(p);
                    }
                }
                if ui.button("Footage library").clicked() {
                    self.page = Page::Library;
                }
            });
            ui.add_space(24.0);
            ui.separator();
            ui.add_space(8.0);
            if ui.link("Getting started tour").clicked() {
                self.start_tour();
            }
            if ui.link("Keyboard shortcuts").clicked() {
                self.h.keys = true;
            }
            if ui.link("About AntonCut").clicked() {
                self.h.about = true;
            }
        });

        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG0).inner_margin(24.0)).show(ctx, |ui| {
            ui.label(egui::RichText::new("Recent projects").size(16.0).strong().color(Color32::WHITE));
            ui.add_space(12.0);
            let recent = self.x.settings.recent.clone();
            if recent.is_empty() {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    ui.label(egui::RichText::new("No projects yet").size(15.0).color(TEXT));
                    ui.label(egui::RichText::new("Start one on the left, or drop footage anywhere in this window.").color(DIM));
                });
                return;
            }
            for path in &recent {
                if !self.h.cards.contains_key(path) {
                    if path.is_file() {
                        self.h.cards.insert(path.clone(), None);
                        load_card(path.clone(), self.h.tx.clone(), ctx.clone());
                    }
                }
            }
            const W: f32 = 230.0;
            let cols = (((ui.available_width() + 16.0) / (W + 16.0)).floor() as usize).max(1);
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                for row in recent.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        for path in row {
                            let (rect, resp) = ui.allocate_exact_size(Vec2::new(W, 186.0), Sense::click());
                            let p = ui.painter();
                            let missing = !path.is_file();
                            let card = self.h.cards.get(path).and_then(Option::as_ref);
                            p.rect_filled(rect, 8.0, if resp.hovered() && !missing { Color32::from_rgb(40, 40, 47) } else { BG1 });
                            if resp.hovered() && !missing {
                                p.rect_stroke(rect, 8.0, Stroke::new(1.5_f32, accent()), StrokeKind::Inside);
                            }
                            let thumb = Rect::from_min_size(rect.min + Vec2::splat(8.0), Vec2::new(W - 16.0, (W - 16.0) * 9.0 / 16.0));
                            p.rect_filled(thumb, 5.0, Color32::BLACK);
                            match card.and_then(|c| c.thumb.as_ref()) {
                                Some(tex) => paint_cover(p, tex, thumb),
                                None => {
                                    let note = if missing { "File not found" } else if card.is_none() { "" } else { "Empty project" };
                                    p.text(thumb.center(), Align2::CENTER_CENTER, note, FontId::proportional(11.5), Color32::from_gray(100));
                                }
                            }
                            let name = card.map(|c| c.name.clone()).unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
                            p.with_clip_rect(rect.shrink(8.0)).text(Pos2::new(thumb.left(), thumb.bottom() + 8.0), Align2::LEFT_TOP, name, FontId::proportional(13.5), if missing { DIM } else { Color32::WHITE });
                            let line = match card {
                                Some(c) => format!(
                                    "{}  ·  {} clip{}  ·  {}",
                                    c.length.timecode(),
                                    c.clips,
                                    if c.clips == 1 { "" } else { "s" },
                                    c.modified.map(ago).unwrap_or_default()
                                ),
                                None if missing => "Moved or deleted".into(),
                                None => String::new(),
                            };
                            p.with_clip_rect(rect.shrink(8.0)).text(Pos2::new(thumb.left(), thumb.bottom() + 28.0), Align2::LEFT_TOP, line, FontId::proportional(10.5), DIM);
                            if let Some(c) = card {
                                p.text(thumb.right_bottom() - Vec2::new(6.0, 6.0), Align2::RIGHT_BOTTOM, &c.format, FontId::proportional(9.5), Color32::from_white_alpha(200));
                            }
                            // Remove from the list (the file stays).
                            let x = Rect::from_center_size(rect.right_top() + Vec2::new(-16.0, 16.0), Vec2::splat(20.0));
                            if resp.hovered() || missing {
                                let xr = ui.interact(x, ui.id().with(("forget", path)), Sense::click());
                                p.circle_filled(x.center(), 10.0, Color32::from_black_alpha(if xr.hovered() { 230 } else { 160 }));
                                let c = x.center();
                                for (a, b) in [(Vec2::new(-4.0, -4.0), Vec2::new(4.0, 4.0)), (Vec2::new(-4.0, 4.0), Vec2::new(4.0, -4.0))] {
                                    p.line_segment([c + a, c + b], Stroke::new(1.5_f32, Color32::WHITE));
                                }
                                if xr.on_hover_text("Remove from this list. The project file is not deleted.").clicked() {
                                    forget = Some(path.clone());
                                    continue;
                                }
                            }
                            if resp.clicked() && !missing {
                                open = Some(path.clone());
                            }
                            resp.on_hover_text(path.display().to_string());
                        }
                    });
                    ui.add_space(16.0);
                }
            });
        });

        if let Some(f) = start {
            self.h.survey = Some(NewProjectSurvey {
                name: if f.contains("Shorts") { "My Short".into() } else { "My Video".into() },
                format: f.to_string(),
                fps: self.x.settings.fps.map_or(60, |r| (r.0 / r.1.max(1)).max(24)),
                vibe: if f.contains("Shorts") { "shorts" } else { "blank" },
            });
        }
        if let Some(path) = forget {
            self.x.settings.recent.retain(|p| *p != path);
            self.x.settings.save();
            self.h.cards.remove(&path);
        }
        if let Some(path) = open {
            self.open_from_home(path);
        }
        self.survey_window(ctx);
    }

    fn survey_window(&mut self, ctx: &egui::Context) {
        let Some(mut s) = self.h.survey.take() else { return };
        let mut open = true;
        let mut create = false;
        let mut cancel = false;
        egui::Window::new("New Project Setup")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(egui::RichText::new("Give your project a name and pick your initial settings.").color(DIM));
                ui.add_space(10.0);

                ui.label(egui::RichText::new("Project name").strong());
                ui.add(egui::TextEdit::singleline(&mut s.name).desired_width(f32::INFINITY).hint_text("e.g. Episode 1"));
                ui.add_space(8.0);

                ui.label(egui::RichText::new("Format & resolution").strong());
                egui::ComboBox::from_id_salt("survey-format").selected_text(&s.format).width(ui.available_width()).show_ui(ui, |ui| {
                    for f in &self.project.formats {
                        let label = format!("{} ({}×{})", f.name, f.width, f.height);
                        ui.selectable_value(&mut s.format, f.name.clone(), label);
                    }
                });
                ui.add_space(8.0);

                ui.label(egui::RichText::new("Frame rate").strong());
                ui.horizontal(|ui| {
                    for fps in [24u32, 30, 60] {
                        ui.selectable_value(&mut s.fps, fps, format!("{fps} fps"));
                    }
                });
                ui.add_space(8.0);

                ui.label(egui::RichText::new("Project style").strong());
                ui.horizontal_wrapped(|ui| {
                    for (id, label) in [("blank", "Blank timeline"), ("youtube", "YouTube video"), ("top10", "Top 10 countdown"), ("shorts", "Short / Reel")] {
                        ui.selectable_value(&mut s.vibe, id, label);
                    }
                });
                ui.add_space(14.0);

                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("Create Project").color(Color32::WHITE).strong()).fill(accent())).clicked() {
                        create = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });

        if create {
            self.start_project(&s.format);
            let clean_name = s.name.trim();
            if !clean_name.is_empty() {
                self.project.name = clean_name.to_string();
            }
            self.project.set_fps(s.fps, 1);
            self.status = format!("Created \"{}\" ({}, {} fps). Drop footage anywhere to begin.", self.project.name, s.format, s.fps);
        } else if open && !cancel {
            self.h.survey = Some(s);
        }
    }

    // ---- first-run setup ---------------------------------------------------

    /// The three-step welcome shown on first launch.
    pub(crate) fn setup_window(&mut self, ctx: &egui::Context) {
        let Some(step) = self.h.setup else { return };
        let mut next = Some(step);
        egui::Modal::new(egui::Id::new("setup"))
            .frame(egui::Frame::window(&ctx.style()).fill(BG1).inner_margin(26.0).corner_radius(10.0))
            .backdrop_color(Color32::from_black_alpha(175))
            .show(ctx, |ui| {
                ui.set_width(520.0);
                ui.horizontal(|ui| {
                    for i in 0..3 {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(26.0, 4.0), Sense::hover());
                        ui.painter().rect_filled(r, 2.0, if i <= step { accent() } else { LINE });
                    }
                });
                ui.add_space(14.0);
                match step {
                    0 => {
                        ui.label(egui::RichText::new("Welcome to AntonCut").size(22.0).strong().color(Color32::WHITE));
                        ui.label(egui::RichText::new("A fast, free video editor. Three quick questions and you're editing.").color(DIM));
                        ui.add_space(14.0);
                        ui.label(egui::RichText::new("Get ready").strong());
                        ui.add_space(4.0);
                        self.ready_panel(ui, false);
                        ui.add_space(18.0);
                        ui.label(egui::RichText::new("What do you mostly make?").strong());
                        ui.add_space(6.0);
                        for (key, label, note) in [("youtube", "YouTube videos", "New projects start at 16:9"), ("shorts", "Shorts, Reels and TikToks", "New projects start at 9:16"), ("both", "Both", "16:9 first; switch any edit to 9:16 in one click")] {
                            let on = self.x.settings.makes.as_deref() == Some(key);
                            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::click());
                            let p = ui.painter();
                            p.rect_filled(rect, 6.0, if on { accent().linear_multiply(0.3) } else if resp.hovered() { Color32::from_rgb(52, 52, 60) } else { BG2 });
                            p.rect_stroke(rect, 6.0, Stroke::new(1.0_f32, if on { accent() } else { LINE }), StrokeKind::Inside);
                            p.text(Pos2::new(rect.left() + 14.0, rect.center().y - 6.0), Align2::LEFT_CENTER, label, FontId::proportional(13.0), Color32::WHITE);
                            p.text(Pos2::new(rect.left() + 14.0, rect.center().y + 9.0), Align2::LEFT_CENTER, note, FontId::proportional(10.5), DIM);
                            if resp.clicked() {
                                self.x.settings.makes = Some(key.into());
                            }
                            ui.add_space(4.0);
                        }
                    }
                    1 => {
                        ui.label(egui::RichText::new("Where is your footage?").size(22.0).strong().color(Color32::WHITE));
                        ui.label(egui::RichText::new("AntonCut lists these folders in the Library, newest first. Files are never moved or copied.").color(DIM));
                        ui.add_space(14.0);
                        let mut drop = None;
                        egui::ScrollArea::vertical().max_height(170.0).show(ui, |ui| {
                            if self.x.settings.libraries.is_empty() {
                                ui.label(egui::RichText::new("No folders yet.").color(DIM));
                            }
                            for (i, dir) in self.x.settings.libraries.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    if ui.small_button("Remove").clicked() {
                                        drop = Some(i);
                                    }
                                    ui.label(dir.display().to_string());
                                });
                            }
                        });
                        if let Some(i) = drop {
                            self.x.settings.libraries.remove(i);
                        }
                        ui.add_space(6.0);
                        if ui.button("Add a folder…").clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                self.x.settings.add_library(dir);
                            }
                        }
                    }
                    _ => {
                        ui.label(egui::RichText::new("Keys you already know").size(22.0).strong().color(Color32::WHITE));
                        ui.label(egui::RichText::new("Shortcuts follow DaVinci Resolve where they can.").color(DIM));
                        ui.add_space(12.0);
                        egui::Grid::new("setup-keys").num_columns(2).spacing([18.0, 6.0]).show(ui, |ui| {
                            for (k, what) in [("Space", "Play / pause"), ("B", "Split at the playhead"), ("Delete", "Delete; the gap closes"), ("Ctrl + T", "Add a cross dissolve"), ("G", "Group clips into a section"), ("Ctrl + Z", "Undo anything")] {
                                key_cap(ui, k);
                                ui.label(what);
                                ui.end_row();
                            }
                        });
                        ui.add_space(14.0);
                        ui.checkbox(&mut self.h.take_tour, "Show me around (a one-minute tour)");
                    }
                }
                // Buttons along the bottom, right-aligned.
                ui.add_space(18.0);
                ui.separator();
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.set_width(520.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let last = step == 2;
                        let label = if last { "Start editing" } else { "Next" };
                        let ready = step != 0 || self.x.settings.makes.is_some();
                        if ui.add_enabled(ready, egui::Button::new(egui::RichText::new(label).color(Color32::WHITE)).fill(accent().linear_multiply(0.85)).min_size(Vec2::new(120.0, 30.0))).clicked() {
                            next = if last { None } else { Some(step + 1) };
                        }
                        if step > 0 && ui.button("Back").clicked() {
                            next = Some(step - 1);
                        }
                        if ui.button("Skip").clicked() {
                            next = None;
                        }
                    });
                });
            });
        if next.is_none() {
            self.h.setup = None;
            self.x.settings.onboarded = true;
            self.x.settings.save();
            self.rescan_library(ctx);
            if step == 2 && self.h.take_tour {
                self.start_tour();
            }
        } else {
            self.h.setup = next;
        }
    }

    /// The format a new project starts in, from the first-run answer.
    pub(crate) fn preferred_format(&self) -> &'static str {
        match self.x.settings.makes.as_deref() {
            Some("shorts") => "Shorts 9:16",
            _ => "YouTube 16:9",
        }
    }

    // ---- guided tour -------------------------------------------------------

    pub(crate) fn start_tour(&mut self) {
        if self.page != Page::Edit {
            if self.page == Page::Home && self.project.timeline.clips.is_empty() && self.path.is_none() {
                let f = self.preferred_format();
                self.start_project(f);
            }
            self.page = Page::Edit;
        }
        self.show_pool = true;
        self.h.tour = Some(0);
    }

    /// Dims the window except the area the current step is about, with a
    /// note next to it.
    pub(crate) fn tour_overlay(&mut self, ctx: &egui::Context) {
        let Some(step) = self.h.tour else { return };
        if self.page != Page::Edit {
            self.page = Page::Edit;
        }
        let (area, title, text) = TOUR[step.min(TOUR.len() - 1)];
        let target = self.h.areas.get(area).copied();
        dim(ctx, target);
        let screen = ctx.screen_rect();
        // Put the note beside the target where there is room, else in the middle.
        let (anchor, offset) = match target {
            Some(r) if area == "pool" => (Align2::LEFT_TOP, Vec2::new(r.right() + 16.0, r.top() + 60.0)),
            Some(r) if area == "pages" => (Align2::CENTER_BOTTOM, Vec2::new(screen.center().x, r.top() - 16.0)),
            Some(r) if area == "timeline" => (Align2::CENTER_BOTTOM, Vec2::new(r.center().x, r.top() - 16.0)),
            Some(r) if area == "format" => (Align2::RIGHT_TOP, Vec2::new(r.right(), r.bottom() + 16.0)),
            Some(r) => (Align2::CENTER_CENTER, r.center().to_vec2()),
            None => (Align2::CENTER_CENTER, screen.center().to_vec2()),
        };
        let mut next = Some(step);
        egui::Area::new(egui::Id::new("tour"))
            .order(egui::Order::Foreground)
            .pivot(anchor)
            .fixed_pos(offset.to_pos2())
            .show(ctx, |ui| {
                egui::Frame::new().fill(BG1).stroke(Stroke::new(1.5_f32, accent())).corner_radius(8.0).inner_margin(16.0).show(ui, |ui| {
                    ui.set_width(350.0);
                    ui.horizontal(|ui| {
                        if !self.x.settings.hide_retro_buddy {
                            self.paint_retro_buddy(ui, ctx, 64.0);
                        }
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(format!("{} of {}", step + 1, TOUR.len())).small().color(DIM));
                            ui.label(egui::RichText::new(title).size(16.0).strong().color(Color32::WHITE));
                            ui.add_space(4.0);
                            ui.label(text);
                        });
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let last = step + 1 == TOUR.len();
                        if ui.add(egui::Button::new(egui::RichText::new(if last { "Done" } else { "Next" }).color(Color32::WHITE)).fill(accent().linear_multiply(0.85))).clicked() {
                            next = if last { None } else { Some(step + 1) };
                            if !self.x.settings.hide_retro_buddy {
                                retrocut_playback::audio::play_retro_chime("joycon", self.monitor_vol);
                            }
                        }
                        if step > 0 && ui.button("Back").clicked() {
                            next = Some(step - 1);
                        }
                        if !last && ui.button("End tour").clicked() {
                            next = None;
                        }
                    });
                });
            });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            next = None;
        }
        self.h.tour = next;
    }

    // ---- help windows ------------------------------------------------------

    pub(crate) fn help_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Help", |ui| {
            if ui.button("Open crash & log folder").on_hover_text("AntonCut.log (what it was doing, memory use, the last words of a crash) and any crash reports").clicked() {
                ui.close_menu();
                let dir = crate::settings::Settings::file().parent().map(|d| d.join("sessions")).unwrap_or_default();
                let _ = std::process::Command::new("explorer").arg(&dir).spawn();
            }
            if ui.add(crate::theme::menu_button("📘 Documentation   F1")).clicked() {
                ui.close_menu();
                self.learn.open = true;
            }
            if ui.button("Getting started tour").clicked() {
                ui.close_menu();
                self.start_tour();
                if !self.x.settings.hide_retro_buddy {
                    retrocut_playback::audio::play_retro_chime("xp_ding", self.monitor_vol);
                }
            }
            if ui.button("Keyboard shortcuts").clicked() {
                ui.close_menu();
                self.h.keys = true;
            }
            if ui.button("Set up again…").on_hover_text("The first-run questions: what you make and where your footage is").clicked() {
                ui.close_menu();
                self.h.setup = Some(0);
            }
            if ui.button("What's new").clicked() {
                ui.close_menu();
                self.show_whats_new();
            }
            if ui.button("Check for updates").on_hover_text("Asks GitHub now whether a newer AntonCut is out").clicked() {
                ui.close_menu();
                self.check_for_updates_now();
            }
            ui.separator();
            if ui.button("About AntonCut").clicked() {
                ui.close_menu();
                self.h.about = true;
            }
        });
    }

    pub(crate) fn help_windows(&mut self, ctx: &egui::Context) {
        self.updates_ui(ctx);
        self.prefs_window(ctx);
        let mut keys = self.h.keys;
        egui::Window::new("Keyboard shortcuts").open(&mut keys).collapsible(false).resizable(false).default_width(420.0).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            for (group, list) in KEYS {
                ui.add_space(6.0);
                ui.label(egui::RichText::new(*group).strong().color(accent()));
                egui::Grid::new(("keys", *group)).num_columns(2).spacing([18.0, 5.0]).min_col_width(130.0).show(ui, |ui| {
                    for (k, what) in *list {
                        key_cap(ui, k);
                        ui.label(*what);
                        ui.end_row();
                    }
                });
            }
            ui.add_space(8.0);
            ui.label(egui::RichText::new("They follow DaVinci Resolve where they can. More (J/K/L, I/O, markers) are on the way.").color(DIM).small());
        });
        self.h.keys = keys;

        let mut about = self.h.about;
        egui::Window::new("About AntonCut").open(&mut about).collapsible(false).resizable(false).default_width(380.0).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.vertical_centered(|ui| {
                ui.add_space(6.0);
                // One label, so the two colours sit together with no gap.
                let mut word = egui::text::LayoutJob::default();
                word.append("Anton", 0.0, egui::TextFormat { font_id: FontId::proportional(40.0), color: Color32::WHITE, ..Default::default() });
                word.append("Cut", 0.0, egui::TextFormat { font_id: FontId::proportional(40.0), color: accent(), ..Default::default() });
                ui.label(word);
                ui.label(egui::RichText::new(format!("Version {}", crate::updates::VERSION)).color(DIM));
                ui.add_space(8.0);
                ui.label("A fast, free video editor for YouTube videos and Shorts.");
                ui.add_space(4.0);
                ui.label(egui::RichText::new("Made by Anthony Micallef (antonretro)").color(TEXT));
                ui.add_space(8.0);
            });
            // The three links as one centred row: a box of about their width,
            // itself centred in the window.
            ui.vertical_centered(|ui| {
                ui.allocate_ui(Vec2::new(212.0, 20.0), |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        ui.hyperlink_to("Website", "https://www.antonretro.com");
                        ui.hyperlink_to("Downloads", crate::updates::RELEASES_PAGE);
                        if ui.link("What's new").clicked() {
                            self.show_whats_new();
                        }
                    });
                });
            });
            ui.add_space(8.0);
            egui::CollapsingHeader::new("Credits and licences").default_open(false).show(ui, |ui| {
                ui.label(egui::RichText::new("Built with").strong());
                // One credit a line, its licence under it. (A two-column grid
                // squeezed the names into a column one word wide.)
                for (what, licence) in [
                    ("egui, eframe and wgpu: the interface and graphics", "MIT / Apache-2.0"),
                    ("FFmpeg: decoding, encoding and transitions. Runs as a separate program", "LGPL / GPL"),
                    ("cpal: sound output and recording", "Apache-2.0"),
                    ("faster-whisper and Whisper: speech to text", "MIT"),
                    ("Open Sans: the caption font, from Windows", "SIL OFL"),
                    ("rfd (file dialogs) and serde (project files)", "MIT"),
                ] {
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(egui::RichText::new(what).color(TEXT)).wrap());
                    ui.label(egui::RichText::new(licence).small().color(DIM));
                }
                ui.add_space(6.0);
                ui.label(egui::RichText::new("AntonCut is open source under the MIT licence.").color(DIM).small());
                ui.label(egui::RichText::new("AntonCut copies ideas from other editors, never their code or artwork.").color(DIM).small());
            });
        });
        self.h.about = about;
    }
}

/// Darkens the whole window, leaving `hole` clear with an accent outline.
fn dim(ctx: &egui::Context, hole: Option<Rect>) {
    let screen = ctx.screen_rect();
    // Above the panels; the tour note sits above it in the foreground.
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("dim")));
    let shade = Color32::from_black_alpha(175);
    match hole {
        Some(h) => {
            let h = h.intersect(screen);
            for r in [
                Rect::from_min_max(screen.min, Pos2::new(screen.max.x, h.min.y)),
                Rect::from_min_max(Pos2::new(screen.min.x, h.max.y), screen.max),
                Rect::from_min_max(Pos2::new(screen.min.x, h.min.y), Pos2::new(h.min.x, h.max.y)),
                Rect::from_min_max(Pos2::new(h.max.x, h.min.y), Pos2::new(screen.max.x, h.max.y)),
            ] {
                p.rect_filled(r, 0.0, shade);
            }
            p.rect_stroke(h, 4.0, Stroke::new(2.0_f32, accent()), StrokeKind::Outside);
        }
        None => {
            p.rect_filled(screen, 0.0, shade);
        }
    }
}

/// A key drawn as a key cap.
fn key_cap(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new().fill(BG2).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(4.0).inner_margin(egui::Margin::symmetric(7, 2)).show(ui, |ui| {
        ui.label(egui::RichText::new(text).monospace().color(Color32::WHITE));
    });
}
