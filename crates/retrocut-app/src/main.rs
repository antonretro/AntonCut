//! RetroCut desktop app (milestone 0): window, pages, library with drag and
//! drop import, format switcher and the magnetic timeline.
//!
//! Milestone 1 adds preview playback with sound (Space to play and pause).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui::{self, Align2, Color32, FontId, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use retrocut_core::{ClipId, EditError, History, MediaId, MediaItem, Project, Time, Timeline};
use retrocut_playback::Player;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Instant;

const ACCENT: Color32 = Color32::from_rgb(255, 122, 26);
const CLIP_VIDEO: Color32 = Color32::from_rgb(52, 110, 190);
const CLIP_AUDIO: Color32 = Color32::from_rgb(46, 150, 96);
const CLIP_STILL: Color32 = Color32::from_rgb(150, 96, 190);
const STILL_SECS: f64 = 5.0;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Library,
    Edit,
    Look,
    Motion,
    Sound,
    Captions,
    Ship,
}

impl Page {
    const ALL: [(Page, &'static str, &'static str); 7] = [
        (Page::Library, "Library", ""),
        (Page::Edit, "Edit", ""),
        (Page::Look, "Look", "Colour, LUTs and the retro filters arrive in milestone 11."),
        (Page::Motion, "Motion", "Titles and keyframes arrive in milestone 11."),
        (Page::Sound, "Sound", "The mixer, ducking and loudness arrive in milestone 11."),
        (Page::Captions, "Captions", "Anton Captions arrive in milestone 5."),
        (Page::Ship, "Ship", "Export arrives in milestone 4."),
    ];
}

type Probed = Result<MediaItem, (PathBuf, String)>;

struct App {
    project: Project,
    history: History<Timeline>,
    path: Option<PathBuf>,
    dirty: bool,
    page: Page,
    selected: Option<ClipId>,
    lib_selected: Option<MediaId>,
    playhead: Time,
    px_per_sec: f32,
    status: String,
    pending: usize,
    tx: Sender<Probed>,
    rx: Receiver<Probed>,
    started: Instant,
    first_frame_ms: Option<u128>,
    player: Player,
    /// The frame on screen in the viewer.
    texture: Option<egui::TextureHandle>,
    /// Goes up on every timeline change, so the viewer knows to refresh.
    rev: u64,
    /// The (playhead, rev) the viewer last asked a frame for.
    shown: Option<(Time, u64)>,
    /// Dev flags: `--timeline` puts imported files on the timeline,
    /// `--play` starts playback once they are in.
    auto_timeline: bool,
    auto_play: bool,
}

fn main() -> eframe::Result {
    let started = Instant::now();
    // Probing every graphics backend costs about 0.4 s at start. DirectX 12 is
    // on every Windows 10/11 PC, so use it unless the user picked another.
    #[cfg(windows)]
    if std::env::var_os("WGPU_BACKEND").is_none() {
        std::env::set_var("WGPU_BACKEND", "dx12");
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RetroCut")
            .with_inner_size([1400.0, 860.0])
            .with_min_inner_size([900.0, 560.0])
            .with_drag_and_drop(true),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "RetroCut",
        options,
        Box::new(move |cc| {
            style(&cc.egui_ctx);
            let (tx, rx) = channel();
            let mut app = App {
                project: Project::default(),
                history: History::default(),
                path: None,
                dirty: false,
                page: Page::Edit,
                selected: None,
                lib_selected: None,
                playhead: Time::ZERO,
                px_per_sec: 60.0,
                status: "Drop video, audio or image files anywhere to import them.".into(),
                pending: 0,
                tx,
                rx,
                started,
                first_frame_ms: None,
                player: {
                    let ctx = cc.egui_ctx.clone();
                    Player::new(Arc::new(move || ctx.request_repaint()))
                },
                texture: None,
                rev: 0,
                shown: None,
                auto_timeline: false,
                auto_play: false,
            };
            // `retrocut file.rcproj` or `retrocut clip.mp4 ...`
            let mut args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
            let mut flag = |name: &str| {
                let n = args.len();
                args.retain(|a| a.as_os_str() != name);
                args.len() != n
            };
            app.auto_timeline = flag("--timeline");
            app.auto_play = flag("--play");
            match args.first() {
                Some(p) if p.extension().is_some_and(|e| e == "rcproj") => app.open(p.clone()),
                _ => app.import(args, &cc.egui_ctx),
            }
            Ok(Box::new(app))
        }),
    )
}

fn style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = Color32::from_rgb(24, 25, 29);
    v.window_fill = Color32::from_rgb(30, 31, 36);
    v.extreme_bg_color = Color32::from_rgb(14, 15, 18);
    v.selection.bg_fill = ACCENT.linear_multiply(0.55);
    v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.hyperlink_color = ACCENT;
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.button_padding = Vec2::new(10.0, 5.0);
    });
}

impl App {
    // ---- project ---------------------------------------------------------

    fn import(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        for path in paths {
            self.pending += 1;
            let (tx, ctx) = (self.tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let result = match retrocut_media::probe(&path) {
                    Ok(info) => Ok(MediaItem {
                        id: 0,
                        name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                        duration: Time::from_secs(info.duration.unwrap_or(STILL_SECS)),
                        width: info.width,
                        height: info.height,
                        fps: info.fps,
                        has_video: info.has_video,
                        has_audio: info.has_audio,
                        vfr: info.vfr,
                        still: info.still,
                        codec: if info.has_video { info.video_codec } else { info.audio_codec },
                        path,
                    }),
                    Err(e) => Err((path, e.to_string())),
                };
                tx.send(result).ok();
                ctx.request_repaint();
            });
        }
    }

    fn collect_imports(&mut self) {
        while let Ok(result) = self.rx.try_recv() {
            self.pending = self.pending.saturating_sub(1);
            match result {
                Ok(item) => {
                    let name = item.name.clone();
                    let id = self.project.add_media(item);
                    self.lib_selected = Some(id);
                    self.dirty = true;
                    self.status = format!("Imported {name}");
                    if self.auto_timeline {
                        self.append_media(id);
                    }
                }
                Err((path, why)) => {
                    self.status = format!("Could not import {}: {why}", path.display());
                }
            }
        }
    }

    fn open(&mut self, path: PathBuf) {
        match Project::load(&path) {
            Ok(p) => {
                self.player.pause();
                self.project = p;
                self.rev += 1;
                self.history.clear();
                self.selected = None;
                self.lib_selected = None;
                self.playhead = Time::ZERO;
                self.dirty = false;
                self.status = format!("Opened {}", path.display());
                self.path = Some(path);
            }
            Err(e) => self.status = format!("Could not open {}: {e}", path.display()),
        }
    }

    fn save(&mut self, save_as: bool) {
        let path = match (&self.path, save_as) {
            (Some(p), false) => Some(p.clone()),
            _ => rfd::FileDialog::new()
                .add_filter("RetroCut project", &["rcproj"])
                .set_file_name(format!("{}.rcproj", self.project.name))
                .save_file(),
        };
        let Some(path) = path else { return };
        if let Some(stem) = path.file_stem() {
            self.project.name = stem.to_string_lossy().into_owned();
        }
        match self.project.save(&path) {
            Ok(()) => {
                self.status = format!("Saved {}", path.display());
                self.path = Some(path);
                self.dirty = false;
            }
            Err(e) => self.status = format!("Save failed: {e}"),
        }
    }

    // ---- edits -----------------------------------------------------------

    /// Run an edit. If it works it becomes one undo step; if not, the
    /// timeline is untouched and the reason shows in the status bar.
    fn edit<R>(&mut self, what: &str, f: impl FnOnce(&mut Timeline) -> Result<R, EditError>) -> Option<R> {
        self.stop_playback();
        let before = self.project.timeline.clone();
        match f(&mut self.project.timeline) {
            Ok(r) => {
                self.history.record(before);
                self.rev += 1;
                self.dirty = true;
                self.status = what.to_string();
                Some(r)
            }
            Err(e) => {
                self.project.timeline = before;
                self.status = format!("{what}: {e}");
                None
            }
        }
    }

    fn media_len(m: &MediaItem) -> Time {
        // A still can be stretched as long as you like.
        if m.still { Time::from_secs(24.0 * 3600.0) } else { m.duration }
    }

    fn append_media(&mut self, id: MediaId) {
        let Some(m) = self.project.media(id).cloned() else { return };
        let new = self.edit("Added to timeline", |t| {
            t.append(m.id, &m.name, Time::ZERO, m.duration, Self::media_len(&m))
        });
        if new.is_some() {
            self.selected = new;
        }
    }

    fn connect_media(&mut self, id: MediaId) {
        let Some(m) = self.project.media(id).cloned() else { return };
        let Some(span) = self.project.timeline.span_at(self.playhead) else {
            self.status = "Put the playhead over a timeline clip first.".into();
            return;
        };
        let (offset, lane) = (self.playhead - span.start, if m.has_video { 1 } else { -1 });
        self.edit("Connected at playhead", |t| {
            t.connect(span.id, offset, m.id, &m.name, Time::ZERO, m.duration, lane)
        });
    }

    fn delete_selected(&mut self) {
        let Some(id) = self.selected.take() else { return };
        self.edit("Deleted clip", |t| {
            t.remove(id).map(|_| ()).or_else(|_| t.remove_connected(id).map(|_| ()))
        });
        self.playhead = self.playhead.min(self.project.timeline.duration());
    }

    fn split(&mut self) {
        let at = self.playhead;
        if let Some((_, right)) = self.edit("Split at playhead", |t| t.split_at(at)) {
            self.selected = Some(right);
        }
    }

    fn nudge(&mut self, by: isize) {
        let Some(id) = self.selected else { return };
        let Ok(i) = self.project.timeline.index_of(id) else { return };
        let to = i.saturating_add_signed(by);
        self.edit("Moved clip", |t| t.move_clip(id, to));
    }

    fn undo(&mut self) {
        self.stop_playback();
        if self.history.undo(&mut self.project.timeline) {
            self.rev += 1;
            self.status = "Undo".into();
            self.dirty = true;
            self.selected = None;
        }
    }

    fn redo(&mut self) {
        self.stop_playback();
        if self.history.redo(&mut self.project.timeline) {
            self.rev += 1;
            self.status = "Redo".into();
            self.dirty = true;
            self.selected = None;
        }
    }

    fn pick_files(&mut self, ctx: &egui::Context) {
        if let Some(files) = rfd::FileDialog::new().pick_files() {
            self.import(files, ctx);
        }
    }

    // ---- playback --------------------------------------------------------

    fn new_project(&mut self) {
        self.player.pause();
        self.project = Project::default();
        self.history.clear();
        self.path = None;
        self.dirty = false;
        self.selected = None;
        self.lib_selected = None;
        self.playhead = Time::ZERO;
        self.rev += 1;
        self.status = "New project".into();
    }

    /// Pause, leaving the playhead where playback had got to.
    fn stop_playback(&mut self) {
        if let Some(at) = self.player.pause() {
            self.playhead = at;
        }
    }

    fn toggle_play(&mut self) {
        if self.player.is_playing() {
            self.stop_playback();
            return;
        }
        let plan = retrocut_playback::plan(&self.project);
        if plan.duration <= Time::ZERO {
            self.status = "Nothing to play yet.".into();
            return;
        }
        if self.playhead >= plan.duration {
            self.playhead = Time::ZERO;
        }
        self.player.play(plan, self.playhead);
    }

    /// Move the playhead by hand. This pauses, so dragging scrubs.
    fn seek(&mut self, to: Time) {
        self.stop_playback();
        self.playhead = to;
    }

    /// Once per UI frame: follow playback, or refresh the paused frame, and
    /// put any new frame on screen.
    fn tick(&mut self, ctx: &egui::Context) {
        if self.auto_play && self.pending == 0 && !self.project.timeline.clips.is_empty() {
            self.auto_play = false;
            self.toggle_play();
        }
        if self.player.is_playing() {
            self.playhead = self.player.position();
            if self.player.ended() {
                self.player.pause();
                self.playhead = self.project.timeline.duration();
            }
            ctx.request_repaint();
        } else if self.shown != Some((self.playhead, self.rev)) {
            self.shown = Some((self.playhead, self.rev));
            let plan = retrocut_playback::plan(&self.project);
            self.player.show(&plan, self.playhead);
        }
        if let Some(frame) = self.player.poll() {
            if frame.is_blank() {
                self.texture = None;
            } else {
                let image = egui::ColorImage::from_rgba_premultiplied(
                    [frame.width as usize, frame.height as usize],
                    &frame.rgba,
                );
                // Small (retro) sources are scaled up with sharp pixels.
                let options = if frame.width < 640 { egui::TextureOptions::NEAREST } else { egui::TextureOptions::LINEAR };
                match &mut self.texture {
                    Some(tex) => tex.set(image, options),
                    None => self.texture = Some(ctx.load_texture("viewer", image, options)),
                }
            }
        }
    }

    // ---- input -----------------------------------------------------------

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let (del, split, undo, redo, save, save_as, open, left, right, home, end) = ctx.input(|i| {
            let cmd = i.modifiers.command;
            (
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                i.key_pressed(Key::B),
                cmd && !i.modifiers.shift && i.key_pressed(Key::Z),
                cmd && (i.key_pressed(Key::Y) || (i.modifiers.shift && i.key_pressed(Key::Z))),
                cmd && !i.modifiers.shift && i.key_pressed(Key::S),
                cmd && i.modifiers.shift && i.key_pressed(Key::S),
                cmd && i.key_pressed(Key::O),
                i.modifiers.alt && i.key_pressed(Key::ArrowLeft),
                i.modifiers.alt && i.key_pressed(Key::ArrowRight),
                i.key_pressed(Key::Home),
                i.key_pressed(Key::End),
            )
        });
        if ctx.input(|i| i.key_pressed(Key::Space)) {
            self.toggle_play();
        }
        if del {
            self.delete_selected();
        }
        if split {
            self.split();
        }
        if undo {
            self.undo();
        }
        if redo {
            self.redo();
        }
        if save {
            self.save(false);
        }
        if save_as {
            self.save(true);
        }
        if open {
            self.open_dialog();
        }
        if left {
            self.nudge(-1);
        }
        if right {
            self.nudge(1);
        }
        if home {
            self.seek(Time::ZERO);
        }
        if end {
            self.seek(self.project.timeline.duration());
        }
    }

    fn open_dialog(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("RetroCut project", &["rcproj"]).pick_file() {
            self.open(p);
        }
    }

    // ---- panels ----------------------------------------------------------

    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("New project").clicked() {
                        self.new_project();
                        ui.close_menu();
                    }
                    if ui.button("Open…   Ctrl+O").clicked() {
                        ui.close_menu();
                        self.open_dialog();
                    }
                    if ui.button("Save   Ctrl+S").clicked() {
                        ui.close_menu();
                        self.save(false);
                    }
                    if ui.button("Save as…   Ctrl+Shift+S").clicked() {
                        ui.close_menu();
                        self.save(true);
                    }
                    ui.separator();
                    if ui.button("Import media…").clicked() {
                        ui.close_menu();
                        self.pick_files(ctx);
                    }
                });
                ui.menu_button("Edit", |ui| {
                    if ui.add_enabled(self.history.can_undo(), egui::Button::new("Undo   Ctrl+Z")).clicked() {
                        self.undo();
                        ui.close_menu();
                    }
                    if ui.add_enabled(self.history.can_redo(), egui::Button::new("Redo   Ctrl+Y")).clicked() {
                        self.redo();
                        ui.close_menu();
                    }
                });
                ui.separator();
                ui.label(format!("{}{}", self.project.name, if self.dirty { " •" } else { "" }));
                ui.separator();
                ui.label("Format:");
                for (i, f) in self.project.formats.iter().enumerate() {
                    if ui.selectable_label(self.project.active_format == i, &f.name).clicked() {
                        self.project.active_format = i;
                    }
                }
            });
        });
    }

    fn bottom_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("pages").show(ctx, |ui| {
            ui.horizontal(|ui| {
                for (page, name, _) in Page::ALL {
                    ui.selectable_value(&mut self.page, page, name);
                }
                ui.separator();
                if self.pending > 0 {
                    ui.spinner();
                    ui.label(format!("Importing {}…", self.pending));
                }
                ui.label(&self.status);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(ms) = self.first_frame_ms {
                        ui.weak(format!("started in {ms} ms"));
                    }
                });
            });
        });
    }

    fn library(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.heading("Library");
            if ui.button("Import…").clicked() {
                self.pick_files(ctx);
            }
        });
        ui.separator();
        if self.project.media.is_empty() {
            ui.weak("Drop files here.\nDouble-click a file to add it to the timeline.");
        }
        let mut append = None;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for m in &self.project.media {
                let kind = if m.still {
                    "image"
                } else if m.has_video {
                    "video"
                } else {
                    "audio"
                };
                let mut detail = format!("{kind} · {}", m.duration.timecode());
                if m.has_video {
                    detail += &format!(" · {}×{}", m.width, m.height);
                    if !m.still {
                        detail += &format!(" · {:.2} fps{}", m.fps, if m.vfr { " VFR" } else { "" });
                    }
                }
                let r = ui
                    .selectable_label(self.lib_selected == Some(m.id), format!("{}\n{detail}", m.name))
                    .on_hover_text(format!("{}\n{}", m.path.display(), m.codec));
                if r.clicked() {
                    self.lib_selected = Some(m.id);
                }
                if r.double_clicked() {
                    append = Some(m.id);
                }
            }
        });
        if let Some(id) = append {
            self.append_media(id);
        }
    }

    fn viewer(&mut self, ui: &mut egui::Ui) {
        let f = self.project.format().clone();
        let avail = ui.available_rect_before_wrap().shrink(16.0);
        let (w, h) = if avail.width() / avail.height() > f.aspect() {
            (avail.height() * f.aspect(), avail.height())
        } else {
            (avail.width(), avail.width() / f.aspect())
        };
        let canvas = Rect::from_center_size(avail.center(), Vec2::new(w, h));
        let p = ui.painter();
        p.rect_filled(canvas, 2.0, Color32::BLACK);
        p.rect_stroke(canvas, 2.0, Stroke::new(1.0_f32, Color32::from_gray(70)), StrokeKind::Outside);
        match &self.texture {
            Some(tex) => {
                // Fit the frame inside the canvas, keeping its shape.
                let size = tex.size_vec2();
                let scale = (canvas.width() / size.x).min(canvas.height() / size.y);
                let rect = Rect::from_center_size(canvas.center(), size * scale);
                p.image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                let text = if self.project.timeline.clips.is_empty() { "Add a clip to the timeline" } else { "No picture here" };
                p.text(canvas.center(), Align2::CENTER_CENTER, text, FontId::proportional(18.0), Color32::from_gray(140));
            }
        }
        p.text(
            canvas.left_bottom() + Vec2::new(0.0, 3.0),
            Align2::LEFT_TOP,
            format!("{} · {}×{}{}", f.name, f.width, f.height, if self.player.has_audio() { "" } else { " · no sound device" }),
            FontId::proportional(11.0),
            Color32::from_gray(110),
        );
        ui.allocate_rect(avail, Sense::hover());
    }

    fn timeline_tools(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let lib = self.lib_selected;
            if ui.add_enabled(lib.is_some(), egui::Button::new("Add to end")).clicked() {
                self.append_media(lib.unwrap());
            }
            if ui
                .add_enabled(lib.is_some(), egui::Button::new("Connect at playhead"))
                .on_hover_text("Attach the library clip above (video) or below (audio) the clip under the playhead")
                .clicked()
            {
                self.connect_media(lib.unwrap());
            }
            ui.separator();
            let label = if self.player.is_playing() { "⏸ Pause" } else { "▶ Play" };
            if ui.button(label).on_hover_text("Space").clicked() {
                self.toggle_play();
            }
            ui.separator();
            if ui.button("Split  B").clicked() {
                self.split();
            }
            let sel = self.selected.is_some();
            if ui.add_enabled(sel, egui::Button::new("Delete  Del")).clicked() {
                self.delete_selected();
            }
            if ui.add_enabled(sel, egui::Button::new("◀ Move")).on_hover_text("Alt+Left").clicked() {
                self.nudge(-1);
            }
            if ui.add_enabled(sel, egui::Button::new("Move ▶")).on_hover_text("Alt+Right").clicked() {
                self.nudge(1);
            }
            ui.separator();
            if ui.add_enabled(self.history.can_undo(), egui::Button::new("Undo")).clicked() {
                self.undo();
            }
            if ui.add_enabled(self.history.can_redo(), egui::Button::new("Redo")).clicked() {
                self.redo();
            }
            ui.separator();
            ui.monospace(format!(
                "{} / {}",
                self.playhead.timecode(),
                self.project.timeline.duration().timecode()
            ));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::Slider::new(&mut self.px_per_sec, 4.0..=400.0).logarithmic(true).show_value(false));
                ui.label("Zoom");
            });
        });
    }

    fn timeline(&mut self, ui: &mut egui::Ui) {
        self.timeline_tools(ui);
        ui.separator();
        const RULER: f32 = 22.0;
        const LANE: f32 = 34.0;
        const MAIN: f32 = 56.0;
        let pps = self.px_per_sec;
        let total = self.project.timeline.duration().secs() as f32;
        egui::ScrollArea::horizontal().auto_shrink(false).show(ui, |ui| {
            let size = Vec2::new((total * pps + 300.0).max(ui.available_width()), ui.available_height().max(170.0));
            let (resp, p) = ui.allocate_painter(size, Sense::click_and_drag());
            let o = resp.rect.min;
            let x_of = |t: Time| o.x + t.secs() as f32 * pps;
            let main_y = o.y + RULER + LANE + 6.0;
            p.rect_filled(resp.rect, 0.0, Color32::from_rgb(18, 19, 22));

            // Ruler: pick a tick step that keeps labels about 80 px apart.
            let step = [0.1, 0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0, 300.0, 600.0]
                .into_iter()
                .find(|s| s * pps >= 80.0)
                .unwrap_or(1800.0);
            let mut t = 0.0f32;
            while o.x + t * pps < resp.rect.max.x {
                let x = o.x + t * pps;
                p.line_segment([Pos2::new(x, o.y), Pos2::new(x, o.y + RULER)], Stroke::new(1.0_f32, Color32::from_gray(60)));
                p.text(
                    Pos2::new(x + 4.0, o.y + 3.0),
                    Align2::LEFT_TOP,
                    Time::from_secs(t as f64).timecode(),
                    FontId::monospace(10.0),
                    Color32::from_gray(140),
                );
                t += step;
            }

            let click = resp.interact_pointer_pos().filter(|_| resp.clicked() || resp.dragged());
            let mut hit: Option<ClipId> = None;
            let colour = |media: MediaId| match self.project.media(media) {
                Some(m) if m.still => CLIP_STILL,
                Some(m) if !m.has_video => CLIP_AUDIO,
                _ => CLIP_VIDEO,
            };
            let draw = |rect: Rect, name: &str, fill: Color32, selected: bool| {
                p.rect_filled(rect, 4.0, fill);
                let stroke = if selected { Stroke::new(2.0_f32, ACCENT) } else { Stroke::new(1.0_f32, Color32::from_black_alpha(160)) };
                p.rect_stroke(rect, 4.0, stroke, StrokeKind::Inside);
                p.with_clip_rect(rect.shrink(4.0)).text(
                    rect.left_top() + Vec2::new(6.0, 5.0),
                    Align2::LEFT_TOP,
                    name,
                    FontId::proportional(12.0),
                    Color32::WHITE,
                );
            };

            // Main storyline: clips sit edge to edge, so there are no gaps.
            for s in self.project.timeline.spans() {
                let c = &self.project.timeline.clips[s.index];
                let rect = Rect::from_min_max(Pos2::new(x_of(s.start), main_y), Pos2::new(x_of(s.end), main_y + MAIN));
                draw(rect, &c.name, colour(c.media), self.selected == Some(c.id));
                if click.is_some_and(|pos| rect.contains(pos)) {
                    hit = Some(c.id);
                }
            }
            // Connected clips, with a stem down (or up) to their anchor.
            for c in &self.project.timeline.connected {
                let Some(start) = self.project.timeline.connected_start(c) else { continue };
                let y = if c.lane > 0 { o.y + RULER + 2.0 } else { main_y + MAIN + 6.0 };
                let rect = Rect::from_min_max(Pos2::new(x_of(start), y), Pos2::new(x_of(start + c.duration), y + LANE - 4.0));
                let stem = if c.lane > 0 { [rect.left_bottom(), Pos2::new(rect.left(), main_y)] } else { [Pos2::new(rect.left(), main_y + MAIN), rect.left_top()] };
                p.line_segment(stem, Stroke::new(1.5_f32, Color32::from_gray(160)));
                draw(rect, &c.name, colour(c.media).linear_multiply(0.8), self.selected == Some(c.id));
                if click.is_some_and(|pos| rect.contains(pos)) {
                    hit = Some(c.id);
                }
            }

            if let Some(pos) = click {
                let secs = ((pos.x - o.x) / pps).clamp(0.0, total.max(0.0));
                self.seek(Time::from_secs(secs as f64));
                if resp.clicked() {
                    self.selected = hit;
                }
            }

            let x = x_of(self.playhead);
            p.line_segment([Pos2::new(x, o.y), Pos2::new(x, resp.rect.max.y)], Stroke::new(2.0_f32, ACCENT));
            p.circle_filled(Pos2::new(x, o.y + 5.0), 5.0, ACCENT);

            if self.project.timeline.clips.is_empty() {
                p.text(
                    Pos2::new(o.x + 16.0, main_y + MAIN * 0.5),
                    Align2::LEFT_CENTER,
                    "Double-click a library file to start the timeline.",
                    FontId::proportional(14.0),
                    Color32::from_gray(120),
                );
            }
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.first_frame_ms.is_none() {
            self.first_frame_ms = Some(self.started.elapsed().as_millis());
        }
        self.collect_imports();
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            self.import(dropped, ctx);
        }
        self.shortcuts(ctx);
        self.tick(ctx);
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
            "{}{} — RetroCut",
            self.project.name,
            if self.dirty { " •" } else { "" }
        )));

        self.top_bar(ctx);
        self.bottom_bar(ctx);
        match self.page {
            Page::Edit => {
                egui::SidePanel::left("library").default_width(280.0).show(ctx, |ui| self.library(ui, ctx));
                egui::TopBottomPanel::bottom("timeline").resizable(true).default_height(260.0).show(ctx, |ui| self.timeline(ui));
                egui::CentralPanel::default().show(ctx, |ui| self.viewer(ui));
            }
            Page::Library => {
                egui::CentralPanel::default().show(ctx, |ui| self.library(ui, ctx));
            }
            page => {
                let (_, name, note) = Page::ALL.into_iter().find(|(p, ..)| *p == page).unwrap();
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.centered_and_justified(|ui| ui.weak(format!("{name}\n\n{note}")));
                });
            }
        }

        // A hint while files are dragged over the window.
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let screen = ctx.screen_rect();
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop")));
            p.rect_filled(screen, 0.0, Color32::from_black_alpha(170));
            p.text(screen.center(), Align2::CENTER_CENTER, "Drop to import", FontId::proportional(32.0), Color32::WHITE);
        }
    }
}
