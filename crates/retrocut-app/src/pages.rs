//! The Library and Ship pages, the backdrop picture, recent projects, and
//! reloading a project that was changed on disk (by the MCP server).

use crate::library::{self, Kind, LibFile};
use crate::relink;
use crate::settings::Settings;
use crate::{strip, App, accent, BG0, BG1, BG2, CLIP_AUDIO, CLIP_STILL, CLIP_VIDEO, DIM, LINE, TEXT};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Vec2};
use retrocut_media::background::{self, Background};
use retrocut_playback::export::{self, export, Encoder, ExportJob, Report};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

enum ExportMsg {
    Progress(f64, String),
    Done(Result<Report, String>),
}

type Picture = (PathBuf, (u32, u32), Vec<u8>);

pub struct State {
    pub settings: Settings,
    // Library page.
    files: Vec<LibFile>,
    scan_tx: Sender<Vec<LibFile>>,
    scan_rx: Receiver<Vec<LibFile>>,
    scanning: bool,
    /// The linked folder being shown; `None` shows them all.
    pub(crate) root: Option<usize>,
    query: String,
    picked: Option<PathBuf>,
    // Backdrop.
    backdrop: Option<egui::TextureHandle>,
    /// The picture `backdrop` was (or is being) loaded from.
    backdrop_for: Option<PathBuf>,
    picture_tx: Sender<Picture>,
    picture_rx: Receiver<Picture>,
    // Ship page.
    out: String,
    encoder: Encoder,
    seamless_loop: bool,
    loop_secs: f32,
    export_rx: Option<Receiver<ExportMsg>>,
    /// The export thread, so closing the window can stop it cleanly.
    export_thread: Option<std::thread::JoinHandle<()>>,
    stage: String,
    cancel: Arc<AtomicBool>,
    progress: f32,
    confirm_export: bool,
    /// The export running is "Export for all three": copy it for TikTok and Reels when done.
    all_three: bool,
    export_started: Option<Instant>,
    result: Option<Result<Report, String>>,
    // Footage that has gone missing, and the search for it.
    missing: Vec<u64>,
    relink_rx: Option<Receiver<Vec<(u64, PathBuf)>>>,
    relink_stop: Arc<AtomicBool>,
    // Project file watching.
    stamp: Option<SystemTime>,
    checked: Instant,
    /// The look for missing footage, running apart from the window: it reads
    /// every media file's details, 70-90 ms on a USB drive.
    missing_rx: Option<Receiver<Vec<u64>>>,
    /// Clips remembered on their side, found once per opened project (see
    /// `relink::upright_sizes`): the project it was asked for, and the answer.
    sizes_for: Option<PathBuf>,
    sizes_rx: Option<Receiver<Vec<(u64, u32, u32)>>>,
}

/// The Ship page's one-click shapes: (button, format name, width, height,
/// added to the file name).
const SHIP_PRESETS: [(&str, &str, u32, u32, &str); 4] = [
    ("YouTube", "YouTube 16:9", 1920, 1080, ""),
    ("YouTube 4K", "YouTube 4K 16:9", 3840, 2160, " (4K)"),
    ("Shorts / Reels / TikTok", "Shorts 9:16", 1080, 1920, " (Short)"),
    ("Square", "Square 1:1", 1080, 1080, " (Square)"),
];

/// The output file for a preset: in the same folder as `current`, named
/// after the project with the preset's `suffix`.
/// Prefer the quality-focused H.264 software encoder for platform uploads,
/// falling back to a detected H.264 hardware encoder if needed.
/// The quickest H.264 encoder available: the graphics card's first (many
/// times faster, same quality setting), the processor's when there is none.
fn platform_encoder(available: &[Encoder]) -> Encoder {
    [Encoder::Nvenc, Encoder::Qsv, Encoder::Amf, Encoder::X264]
        .into_iter()
        .find(|encoder| available.contains(encoder))
        .unwrap_or(Encoder::X264)
}

fn preset_output(current: &str, project: &str, suffix: &str) -> String {
    let dir = Path::new(current.trim()).parent().map(Path::to_path_buf).unwrap_or_default();
    let name: String = project.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).collect();
    let name = match name.trim() {
        "" => "Video",
        n => n,
    };
    dir.join(format!("{name}{suffix}.mp4")).display().to_string()
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn file_name(path: &Path) -> String {
    // Built-in backdrops have a name, not a file.
    if let Some(bg) = retrocut_media::background::parse(path) {
        return bg.name();
    }
    if retrocut_media::background::is_blurred_clip(path) {
        return "Blurred clip".into();
    }
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

impl State {
    pub fn new() -> State {
        State::with_settings(Settings::load())
    }

    /// The same with these settings instead of the user's file.
    pub fn with_settings(settings: Settings) -> State {
        let (scan_tx, scan_rx) = channel();
        let (picture_tx, picture_rx) = channel();
        State {
            settings,
            files: Vec::new(),
            scan_tx,
            scan_rx,
            scanning: false,
            root: None,
            query: String::new(),
            picked: None,
            backdrop: None,
            backdrop_for: None,
            picture_tx,
            picture_rx,
            out: String::new(),
            encoder: Encoder::X264,
            seamless_loop: false,
            loop_secs: 1.5,
            export_rx: None,
            export_thread: None,
            stage: String::new(),
            cancel: Arc::new(AtomicBool::new(false)),
            progress: 0.0,
            confirm_export: false,
            all_three: false,
            export_started: None,
            result: None,
            missing: Vec::new(),
            relink_rx: None,
            relink_stop: Arc::new(AtomicBool::new(false)),
            stamp: None,
            checked: Instant::now(),
            missing_rx: None,
            sizes_for: None,
            sizes_rx: None,
        }
    }

    pub fn backdrop_texture(&self) -> Option<&egui::TextureHandle> {
        self.backdrop.as_ref()
    }

    pub fn is_missing(&self, id: u64) -> bool {
        self.missing.contains(&id)
    }

    /// Closing the window: stop a running export and wait for it to clean up.
    pub fn stop_export(&mut self) {
        if let Some(t) = self.export_thread.take() {
            self.cancel.store(true, Relaxed);
            let _ = t.join();
        }
    }

    pub fn forget_file(&mut self) {
        self.stamp = None;
    }
}

impl App {
    /// A project was opened or saved: put it in the recent list and note the
    /// file's time, so a later change on disk is noticed.
    pub(crate) fn remember(&mut self, path: &Path) {
        self.x.settings.add_recent(path);
        self.x.settings.save();
        self.x.stamp = modified(path);
        self.x.out.clear();
    }

    /// The app just wrote the project file itself: note the file's time, so
    /// it isn't taken for a change made outside.
    pub(crate) fn note_saved(&mut self, path: &Path) {
        self.x.stamp = modified(path);
    }

    pub(crate) fn rescan_library(&mut self, ctx: &egui::Context) {
        self.x.scanning = true;
        let (folders, tx, ctx) = (self.x.settings.libraries.clone(), self.x.scan_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            tx.send(library::scan(&folders)).ok();
            ctx.request_repaint();
        });
    }

    /// Once per UI frame: take in finished background work.
    pub(crate) fn background(&mut self, ctx: &egui::Context) {
        self.collect_captions();
        self.collect_relink();
        while let Ok(files) = self.x.scan_rx.try_recv() {
            self.x.files = files;
            self.x.scanning = false;
        }

        // Backdrop: load the picture when the project's choice changes.
        if self.project.backdrop != self.x.backdrop_for {
            self.x.backdrop_for = self.project.backdrop.clone();
            self.x.backdrop = None;
            // The blurred clip is drawn with each frame, so it has no picture here.
            if let Some(path) = self.project.backdrop.clone().filter(|p| !background::is_blurred_clip(p)) {
                let (tx, ctx) = (self.x.picture_tx.clone(), ctx.clone());
                let f = self.project.format();
                let frame = (f.width, f.height);
                std::thread::spawn(move || {
                    // A built-in backdrop is drawn at the frame's shape (still, in the viewer).
                    let source = match background::parse(&path) {
                        Some(_) => frame,
                        None => {
                            let Ok(info) = retrocut_media::probe(&path) else { return };
                            (info.width, info.height)
                        }
                    };
                    let size = retrocut_playback::decode::fit(source.0, source.1, (1280, 720));
                    if let Some(rgba) = retrocut_media::thumbs::thumbnail(&path, true, 0.0, size) {
                        tx.send((path, size, rgba)).ok();
                        ctx.request_repaint();
                    }
                });
            }
        }
        while let Ok((path, size, rgba)) = self.x.picture_rx.try_recv() {
            if Some(&path) == self.x.backdrop_for.as_ref() {
                let image = egui::ColorImage::from_rgba_premultiplied([size.0 as usize, size.1 as usize], &rgba);
                self.x.backdrop = Some(ctx.load_texture("backdrop", image, egui::TextureOptions::LINEAR));
            }
        }

        // Export progress.
        let mut finished = None;
        if let Some(rx) = &self.x.export_rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    ExportMsg::Progress(p, stage) => {
                        self.x.progress = p as f32;
                        self.x.stage = stage;
                    }
                    ExportMsg::Done(r) => finished = Some(r),
                }
            }
        }
        if let Some(result) = finished {
            self.x.export_rx = None;
            self.x.export_thread = None;
            let all_three = std::mem::take(&mut self.x.all_three);
            if let (true, Ok(r)) = (all_three, &result) {
                self.status = match copy_for_platforms(&r.path) {
                    Ok(names) => format!("Exported for Shorts, TikTok and Reels (1080×1920, captions burned in, −14 LUFS): {}", names.join(", ")),
                    Err(e) => format!("Exported {} but couldn't make the TikTok and Reels copies: {e}", r.path.display()),
                };
                self.x.result = Some(result);
                return;
            }
            self.status = match &result {
                Ok(r) => format!("Exported and checked {}", r.path.display()),
                Err(why) if why == "cancelled" => "Export cancelled. Nothing was left behind.".into(),
                Err(why) => format!("Export failed: {why}. The unfinished file was deleted."),
            };
            self.x.result = Some(result);
        }

        // The project file changed on disk (an AI edit through MCP): reload
        // it, unless there are unsaved changes here that it would throw away.
        match self.x.missing_rx.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(found)) => {
                self.x.missing = found;
                self.x.missing_rx = None;
            }
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => self.x.missing_rx = None,
            _ => {}
        }
        // Phone clips remembered on their side, once per opened project.
        if let Some(Ok(turned)) = self.x.sizes_rx.as_ref().map(|rx| rx.try_recv()) {
            self.x.sizes_rx = None;
            if !turned.is_empty() {
                for (id, w, h) in &turned {
                    if let Some(m) = self.project.media.iter_mut().find(|m| m.id == *id) {
                        (m.width, m.height) = (*w, *h);
                    }
                }
                self.rev += 1;
                self.dirty = true;
                self.status = format!("Turned {} phone clip(s) upright: they were filmed standing up.", turned.len());
            }
        }
        if self.path.is_some() && self.x.sizes_for != self.path && self.x.sizes_rx.is_none() {
            self.x.sizes_for = self.path.clone();
            let media: Vec<(u64, PathBuf, (u32, u32))> = self
                .project
                .media
                .iter()
                .filter(|m| m.has_video && !m.still)
                .map(|m| (m.id, m.path.clone(), (m.width, m.height)))
                .collect();
            let (tx, rx) = std::sync::mpsc::channel();
            self.x.sizes_rx = Some(rx);
            std::thread::spawn(move || {
                tx.send(relink::upright_sizes(media)).ok();
            });
        }
        if self.x.checked.elapsed() > Duration::from_millis(700) {
            self.x.checked = Instant::now();
            if self.x.missing_rx.is_none() {
                let media: Vec<(u64, PathBuf)> = self.project.media.iter().map(|m| (m.id, m.path.clone())).collect();
                let (tx, rx) = std::sync::mpsc::channel();
                self.x.missing_rx = Some(rx);
                std::thread::spawn(move || {
                    tx.send(media.into_iter().filter(|(_, p)| relink::is_lost(p)).map(|(id, _)| id).collect()).ok();
                });
            }
            if let Some(path) = self.path.clone() {
                let now = modified(&path);
                if now.is_some() && now != self.x.stamp {
                    self.x.stamp = now;
                    if self.dirty {
                        // Asked in `instances::conflict_window`; autosave waits.
                        self.inst.conflict = true;
                        self.status = "The project file changed outside AntonCut while you have unsaved changes.".into();
                    } else {
                        self.reload(&path);
                    }
                }
            }
            ctx.request_repaint_after(Duration::from_millis(800));
        }
        self.serve_windows(ctx);
    }

    /// Take in a changed project file without losing the playhead, the page,
    /// or the thumbnails already made.
    fn reload(&mut self, path: &Path) {
        // The writer may be mid-save; a failed read is retried on the next change.
        let Ok(new) = retrocut_core::Project::load(path) else { return };
        self.take_in(new, "Changed outside AntonCut");
        self.status = "Reloaded: the project was changed outside AntonCut".into();
    }

    /// Put a changed version of the project on screen as one undo step,
    /// keeping the playhead, the page and the thumbnails already made.
    pub(crate) fn take_in(&mut self, new: retrocut_core::Project, what: &str) {
        self.stop_playback();
        let old: Vec<(u64, PathBuf)> = self.project.media.iter().map(|m| (m.id, m.path.clone())).collect();
        let before = std::mem::replace(&mut self.project, new);
        self.history.record_named(before.timeline, what);
        let keep = |id: u64, path: &Path| old.iter().any(|(i, p)| *i == id && p == path);
        let fresh: Vec<u64> = self.project.media.iter().filter(|m| !keep(m.id, &m.path)).map(|m| m.id).collect();
        self.strips.retain(|id, _| !fresh.contains(id) && self.project.media(*id).is_some());
        self.waves.retain(|id, _| !fresh.contains(id) && self.project.media(*id).is_some());
        for id in fresh {
            self.queue_assets(id);
        }
        self.selected = None;
        self.playhead = self.playhead.min(self.project.timeline.duration());
        self.rev += 1;
    }

    // ---- frame rate ------------------------------------------------------

    /// New projects start at the frame rate picked last, and with the caption
    /// hold set in Preferences.
    pub(crate) fn apply_default_fps(&mut self) {
        if let Some((n, d)) = self.x.settings.fps {
            self.project.set_fps(n, d);
        }
        if let Some(hold) = self.x.settings.caption_hold {
            self.project.captions.rules.hold_gap = hold;
        }
    }

    pub(crate) fn fps_menu(&mut self, ui: &mut egui::Ui) {
        let current = self.project.format().rate_label();
        let mut pick = None;
        egui::ComboBox::from_id_salt("fps").selected_text(format!("{current} fps")).width(84.0).show_ui(ui, |ui| {
            for (label, n, d) in retrocut_core::Format::RATES {
                if ui.selectable_label(label == current, format!("{label} fps")).clicked() {
                    pick = Some((label, n, d));
                }
            }
        });
        if let Some((label, n, d)) = pick.filter(|p| p.0 != current) {
            self.stop_playback();
            self.project.set_fps(n, d);
            self.x.settings.fps = Some((n, d));
            self.x.settings.save();
            self.rev += 1;
            self.dirty = true;
            self.status = format!("Frame rate is {label} fps. It stays that way, and new projects start at {label} too.");
        }
    }

    // ---- missing footage -------------------------------------------------

    pub(crate) fn start_relink(&mut self, ctx: &egui::Context) {
        self.x.missing = relink::missing(&self.project);
        let lost: Vec<_> = self.project.media.iter().filter(|m| self.x.is_missing(m.id)).cloned().collect();
        if lost.is_empty() {
            self.status = "No files are missing.".into();
            return;
        }
        if self.x.relink_rx.is_some() {
            return;
        }
        let roots = relink::search_roots(&self.project, self.path.as_deref(), &self.x.settings.libraries, true);
        let (tx, rx) = channel();
        self.x.relink_stop = Arc::new(AtomicBool::new(false));
        self.x.relink_rx = Some(rx);
        self.status = format!("Looking for {} missing file(s)…", lost.len());
        let (stop, ctx) = (self.x.relink_stop.clone(), ctx.clone());
        std::thread::spawn(move || {
            tx.send(relink::search(&lost, &roots, &stop)).ok();
            ctx.request_repaint();
        });
    }

    fn collect_relink(&mut self) {
        let Some(found) = self.x.relink_rx.as_ref().and_then(|rx| rx.try_recv().ok()) else { return };
        self.x.relink_rx = None;
        relink::apply(&mut self.project, &found);
        for (id, _) in &found {
            self.strips.remove(id);
            self.waves.remove(id);
            self.queue_assets(*id);
        }
        self.x.missing = relink::missing(&self.project);
        if !found.is_empty() {
            self.rev += 1;
            self.dirty = true;
        }
        self.status = match (found.len(), self.x.missing.len()) {
            (0, _) => "None of the missing files were found on this PC.".into(),
            (n, 0) => format!("Found and linked {n} file(s). Nothing is missing now."),
            (n, left) => format!("Found and linked {n} file(s). {left} still missing."),
        };
    }

    /// A red bar at the top of the media pool while footage is missing.
    pub(crate) fn missing_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.x.missing.is_empty() {
            return;
        }
        egui::Frame::new().fill(Color32::from_rgb(96, 24, 22)).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                if self.x.relink_rx.is_some() {
                    ui.spinner();
                    ui.label("Searching this PC…");
                    if ui.small_button("Stop").clicked() {
                        self.x.relink_stop.store(true, Relaxed);
                    }
                } else {
                    ui.label(egui::RichText::new(format!("{} file(s) missing", self.x.missing.len())).color(Color32::WHITE));
                    if ui.button("Find them").on_hover_text("Search this PC for the moved files and link them back").clicked() {
                        self.start_relink(ctx);
                    }
                }
            });
        });
    }

    // ---- backdrop --------------------------------------------------------

    pub(crate) fn backdrop_menu(&mut self, ui: &mut egui::Ui) {
        let current = self.project.backdrop.as_deref().map(file_name);
        let label = match &current {
            Some(name) => format!("Backdrop: {name}"),
            None => "Backdrop".to_string(),
        };
        let mut choice: Option<Option<PathBuf>> = None;
        let mut add_blurred_bg: Option<bool> = None;
        ui.menu_button(label, |ui| {
            ui.set_max_width(320.0);
            ui.weak("Shown behind footage that doesn't fill the frame");
            ui.separator();
            if ui.selectable_label(self.project.backdrop.is_none(), "None (black)").clicked() {
                choice = Some(None);
            }
            let retro = Background::AntonRetro { size: background::DEFAULT_SIZE }.path();
            let on = self.project.backdrop.as_deref().and_then(background::parse).is_some_and(|b| b.animated());
            if ui.selectable_label(on, "Anton Retro (moving)").on_hover_text("The moving Anton Retro pattern from the website").clicked() {
                choice = Some(Some(retro));
            }
            let has_blurred_bg = self.project.timeline.connected.iter().any(|c| c.blurred_background);
            if ui.selectable_label(has_blurred_bg, "Blurred clip (on BG track)").on_hover_text("Adds a linked blurred background clip on BG1 for each video clip").clicked() {
                add_blurred_bg = Some(false);
                ui.close_menu();
            }
            if ui.button("Blurred clip + drop shadow (on BG track)").on_hover_text("Adds a linked blurred background on BG1 and a Drop shadow to each video clip").clicked() {
                add_blurred_bg = Some(true);
                ui.close_menu();
            }
            ui.separator();
            for picture in &self.x.settings.backdrops {
                let on = self.project.backdrop.as_ref() == Some(picture);
                if ui.selectable_label(on, file_name(picture)).on_hover_text(picture.display().to_string()).clicked() {
                    choice = Some(Some(picture.clone()));
                }
            }
            ui.separator();
            if ui.button("Choose a picture…").clicked() {
                if let Some(picture) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "bmp"]).pick_file() {
                    self.x.settings.add_backdrop(picture.clone());
                    self.x.settings.save();
                    choice = Some(Some(picture));
                }
            }
            if choice.is_some() {
                ui.close_menu();
            }
        });
        if let Some(with_shadow) = add_blurred_bg {
            if self.project.backdrop.as_deref().is_some_and(background::is_blurred_clip) {
                self.project.backdrop = None;
                self.dirty = true;
            }
            let added = self.add_all_linked_blurred_backgrounds(with_shadow);
            let suffix = if with_shadow { " + drop shadow" } else { "" };
            self.status = if added > 0 {
                format!("Added {added} linked blurred background(s){suffix} on BG1")
            } else if with_shadow {
                "Applied Drop shadow (linked blurred backgrounds already on BG1)".into()
            } else {
                "Linked blurred backgrounds already on BG1 (or no video clips on V1)".into()
            };
        }
        if let Some(backdrop) = choice {
            if self.project.backdrop != backdrop {
                self.project.backdrop = backdrop;
                self.dirty = true;
                self.status = "Backdrop changed".into();
            }
        }
    }

    // ---- library page ----------------------------------------------------

    pub(crate) fn library_page(&mut self, ctx: &egui::Context) {
        let flat = |fill: Color32| egui::Frame::new().fill(fill);
        let mut open: Option<PathBuf> = None;
        let mut rescan = false;

        egui::SidePanel::left("libraries").frame(flat(BG1)).default_width(250.0).width_range(180.0..=420.0).show(ctx, |ui| {
            let head = strip(ui, crate::theme::HEADER_H, BG2);
            crate::theme::panel_title(ui.painter(), head, "Footage libraries");
            egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if ui.selectable_label(self.x.root.is_none(), format!("All footage  ({})", self.x.files.len())).clicked() {
                    self.x.root = None;
                }
                let mut unlink = None;
                for (i, dir) in self.x.settings.libraries.iter().enumerate() {
                    let count = self.x.files.iter().filter(|f| f.root == i).count();
                    ui.horizontal(|ui| {
                        if ui.small_button("×").on_hover_text("Unlink this folder. Nothing is deleted.").clicked() {
                            unlink = Some(i);
                        }
                        let label = format!("{}  ({count})", file_name(dir));
                        if ui.selectable_label(self.x.root == Some(i), label).on_hover_text(dir.display().to_string()).clicked() {
                            self.x.root = Some(i);
                        }
                    });
                }
                if let Some(i) = unlink {
                    self.x.settings.libraries.remove(i);
                    self.x.settings.save();
                    self.x.root = None;
                    rescan = true;
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Link a folder…").on_hover_text("Footage stays where it is; AntonCut only lists it").clicked() {
                        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                            if self.x.settings.add_library(dir) {
                                self.x.settings.save();
                                rescan = true;
                            }
                        }
                    }
                    if ui.button("Rescan").clicked() {
                        rescan = true;
                    }
                });
                if self.x.scanning {
                    ui.weak("Looking for footage…");
                }
                ui.add_space(6.0);
                self.download_button(ui);

                ui.add_space(14.0);
                ui.label(egui::RichText::new("Recent projects").color(DIM));
                ui.separator();
                if self.x.settings.recent.is_empty() {
                    ui.weak("Projects you save show up here.");
                }
                for path in &self.x.settings.recent {
                    let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let here = self.path.as_ref() == Some(path);
                    if ui.selectable_label(here, name).on_hover_text(path.display().to_string()).clicked() && !here {
                        open = Some(path.clone());
                    }
                }
            });
        });
        if rescan {
            self.rescan_library(ctx);
        }
        if let Some(path) = open {
            self.open(path);
            self.page = crate::Page::Edit;
        }

        let mut import: Option<PathBuf> = None;
        egui::CentralPanel::default().frame(flat(BG0)).show(ctx, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let query = self.x.query.to_lowercase();
            let shown: Vec<usize> = (0..self.x.files.len())
                .filter(|&i| {
                    let f = &self.x.files[i];
                    self.x.root.is_none_or(|r| r == f.root) && f.key.contains(&query)
                })
                .collect();

            egui::Frame::new().fill(BG2).inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.add(egui::TextEdit::singleline(&mut self.x.query).hint_text("Search footage").desired_width(260.0));
                    ui.label(egui::RichText::new(format!("{} files, newest first", shown.len())).color(DIM));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let picked = self.x.picked.clone();
                        if ui.add_enabled(picked.is_some(), egui::Button::new("Add to project")).on_hover_text("Or double-click a file").clicked() {
                            import = picked;
                        }
                    });
                });
                if retrocut_media::clip_search::available() {
                    ui.add_space(5.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let edit = ui
                            .add(egui::TextEdit::singleline(&mut self.shots.query).hint_text("Describe a shot: racing karts, a dark cave…").desired_width(260.0))
                            .on_hover_text("Finds moments by what is on screen, in the videos listed below. Narrow the list with the search box first (a game's folder name, say). Each video is looked at once; it all runs on this PC.");
                        let go = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let busy = self.shots.busy();
                        if (ui.add_enabled(!busy && !self.shots.query.trim().is_empty(), egui::Button::new("Find")).clicked() || go) && !busy {
                            let files: Vec<PathBuf> = shown.iter().map(|&i| &self.x.files[i]).filter(|f| f.kind == Kind::Video).map(|f| f.path.clone()).collect();
                            self.find_shots(files, ctx);
                        }
                        if !self.shots.hits.is_empty() && ui.small_button("× Clear").on_hover_text("Back to the file list").clicked() {
                            self.shots.hits.clear();
                            self.shots.note.clear();
                        }
                        if !self.shots.note.is_empty() {
                            ui.label(egui::RichText::new(&self.shots.note).color(DIM));
                        }
                    });
                }
            });

            if self.x.settings.libraries.is_empty() {
                ui.centered_and_justified(|ui| ui.weak("Link a folder on the left to see your footage here."));
                return;
            }
            if !self.shots.hits.is_empty() {
                let mut add = None;
                egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 24.0, self.shots.hits.len(), |ui, rows| {
                    for row in rows {
                        let h = &self.shots.hits[row];
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click());
                        let p = ui.painter().with_clip_rect(rect);
                        if resp.hovered() {
                            p.rect_filled(rect, 0.0, Color32::from_white_alpha(10));
                        } else if row % 2 == 1 {
                            p.rect_filled(rect, 0.0, Color32::from_white_alpha(3));
                        }
                        // How good a match: 0.18 and below reads as empty, 0.32 as full.
                        let fill = ((h.score - 0.18) / 0.14).clamp(0.05, 1.0);
                        let bar = Rect::from_min_size(Pos2::new(rect.left() + 10.0, rect.center().y - 4.0), Vec2::new(40.0, 8.0));
                        p.rect_filled(bar, 3.0, Color32::from_white_alpha(18));
                        p.rect_filled(Rect::from_min_size(bar.min, Vec2::new(40.0 * fill, 8.0)), 3.0, accent());
                        let y = rect.center().y;
                        p.text(Pos2::new(rect.left() + 62.0, y), Align2::LEFT_CENTER, crate::shot_search_ui::clock(h.secs), FontId::monospace(12.0), TEXT);
                        let name = h.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let used = self.project.media.iter().any(|m| m.path == h.path);
                        p.text(Pos2::new(rect.left() + 130.0, y), Align2::LEFT_CENTER, if used { format!("{name}   ✔ in project") } else { name }, FontId::proportional(12.0), TEXT);
                        p.line_segment([rect.left_bottom(), rect.right_bottom()], egui::Stroke::new(1.0_f32, LINE.linear_multiply(0.4)));
                        if resp.double_clicked() {
                            add = Some(h.clone());
                        }
                        resp.on_hover_text(format!("{}
Double-click: add 5 s from here to the end of the storyline", h.path.display()));
                    }
                });
                if let Some(h) = add {
                    self.add_found_shot(&h, ctx);
                }
                return;
            }
            let now = SystemTime::now();
            let in_project = |p: &Path| self.project.media.iter().any(|m| m.path == p);
            egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 24.0, shown.len(), |ui, rows| {
                for row in rows {
                    let f = &self.x.files[shown[row]];
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click());
                    let p = ui.painter().with_clip_rect(rect);
                    let on = self.x.picked.as_ref() == Some(&f.path);
                    if on {
                        p.rect_filled(rect, 0.0, accent().linear_multiply(0.28));
                    } else if resp.hovered() {
                        p.rect_filled(rect, 0.0, Color32::from_white_alpha(10));
                    } else if row % 2 == 1 {
                        p.rect_filled(rect, 0.0, Color32::from_white_alpha(3));
                    }
                    let (tint, tag) = match f.kind {
                        Kind::Video => (CLIP_VIDEO, "VIDEO"),
                        Kind::Audio => (CLIP_AUDIO, "AUDIO"),
                        Kind::Picture => (CLIP_STILL, "IMAGE"),
                    };
                    let badge = Rect::from_center_size(Pos2::new(rect.left() + 30.0, rect.center().y), Vec2::new(42.0, 15.0));
                    p.rect_filled(badge, 3.0, tint.linear_multiply(0.6));
                    p.text(badge.center(), Align2::CENTER_CENTER, tag, FontId::proportional(9.0), Color32::WHITE);
                    let y = rect.center().y;
                    let right = rect.right();
                    p.text(Pos2::new(right - 12.0, y), Align2::RIGHT_CENTER, library::size_text(f.size), FontId::proportional(11.0), DIM);
                    p.text(Pos2::new(right - 90.0, y), Align2::RIGHT_CENTER, library::age_text(f.modified, now), FontId::proportional(11.0), DIM);
                    // The folder it sits in, relative to the linked folder.
                    let folder = self.x.settings.libraries.get(f.root).and_then(|root| f.path.parent()?.strip_prefix(root.parent()?).ok());
                    let folder_x = (rect.left() + rect.width() * 0.55).max(rect.left() + 300.0);
                    if let Some(folder) = folder {
                        p.with_clip_rect(Rect::from_min_max(Pos2::new(folder_x, rect.top()), Pos2::new(right - 190.0, rect.bottom()))).text(
                            Pos2::new(folder_x, y),
                            Align2::LEFT_CENTER,
                            folder.display().to_string(),
                            FontId::proportional(11.0),
                            DIM,
                        );
                    }
                    let used = in_project(&f.path);
                    p.with_clip_rect(Rect::from_min_max(rect.min, Pos2::new(folder_x - 12.0, rect.bottom()))).text(
                        Pos2::new(rect.left() + 60.0, y),
                        Align2::LEFT_CENTER,
                        if used { format!("{}   ✔ in project", f.name) } else { f.name.clone() },
                        FontId::proportional(12.0),
                        if on { Color32::WHITE } else { TEXT },
                    );
                    p.line_segment([rect.left_bottom(), rect.right_bottom()], egui::Stroke::new(1.0_f32, LINE.linear_multiply(0.4)));
                    if resp.clicked() {
                        self.x.picked = Some(f.path.clone());
                    }
                    if resp.double_clicked() {
                        import = Some(f.path.clone());
                    }
                    resp.on_hover_text(f.path.display().to_string());
                }
            });
        });
        if let Some(path) = import {
            self.import(vec![path], ctx);
        }
    }

    // ---- ship page -------------------------------------------------------

    fn default_output(&self) -> String {
        // The folder the last export went to, while it's still there.
        let last = self.x.settings.export_dir.clone().filter(|d| d.is_dir());
        let dir = match (&last, &self.path) {
            (Some(d), _) => Some(d.clone()),
            (None, Some(p)) => p.parent().map(Path::to_path_buf),
            (None, None) => std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Videos")),
        }
        .unwrap_or_default();
        let format = self.project.format().name.split_whitespace().next().unwrap_or("video").to_string();
        dir.join(format!("{} - {format}.mp4", self.project.name)).display().to_string()
    }

    /// Before the Export button: is there room on the drive, and is the file
    /// about to be replaced open somewhere? Said now, not half-way through.
    fn export_checks(&mut self, ui: &mut egui::Ui, length: retrocut_core::Time) {
        let out = PathBuf::from(self.x.out.trim());
        let Some(dir) = out.parent().filter(|d| d.is_dir()).map(Path::to_path_buf) else { return };
        if length <= retrocut_core::Time::ZERO {
            return;
        }
        // Looked up about once a second, not on every repaint.
        let id = egui::Id::new("export-checks");
        let now = ui.input(|i| i.time);
        let cached = ui.data(|d| d.get_temp::<(f64, PathBuf, Option<u64>, bool)>(id)).filter(|c| now - c.0 < 1.0 && c.1 == out);
        let (_, _, free, open) = cached.unwrap_or_else(|| {
            let fresh = (now, out.clone(), export::free_space(&dir), export::in_use(&out));
            ui.data_mut(|d| d.insert_temp(id, fresh.clone()));
            fresh
        });
        let f = self.project.format();
        let need = export::estimate_bytes(length.secs(), (f.width, f.height), (f.fps_num.max(1), f.fps_den.max(1)));
        let gb = |b: u64| b as f64 / 1_073_741_824.0;
        let warn = Color32::from_rgb(240, 190, 70);
        match free {
            Some(free) if free < need => {
                ui.label(egui::RichText::new(format!("Not enough space: this needs about {:.1} GB and the drive has {:.1} GB free. Free some space or pick another folder.", gb(need), gb(free))).color(Color32::from_rgb(240, 120, 110)));
            }
            Some(free) => {
                ui.label(egui::RichText::new(format!("Space: needs about {:.1} GB, {:.1} GB free.", gb(need), gb(free))).small().color(DIM));
            }
            None => {}
        }
        if open {
            let name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            ui.label(egui::RichText::new(format!("\"{name}\" is open in another program. Close it there to replace it; otherwise the new video is saved next to it under a new name.")).color(warn));
        }
        ui.add_space(6.0);
    }

    /// One of the Ship page's one-click shapes: switch the format (adding
    /// it to the project if it isn't there, like 4K), pick the best encoder
    /// for compatible high-quality uploads, and name the file after it.
    fn apply_ship_preset(&mut self, i: usize) {
        let Some(&(label, format, width, height, suffix)) = SHIP_PRESETS.get(i) else { return };
        let index = match self.project.formats.iter().position(|f| f.name == format) {
            Some(index) => index,
            None => {
                // Same frame rate as the rest of the project.
                let rate = self.project.format().clone();
                self.project.formats.push(retrocut_core::Format { name: format.into(), width, height, fps_num: rate.fps_num, fps_den: rate.fps_den });
                self.project.formats.len() - 1
            }
        };
        if self.project.active_format != index {
            self.stop_playback();
            self.project.active_format = index;
            self.rev += 1;
            self.dirty = true;
        }
        self.x.encoder = platform_encoder(&retrocut_playback::hw::system_profile().available_encoders);
        self.x.out = preset_output(&self.x.out, &self.project.name, suffix);
        self.status = format!("Set up for {label}: {width}×{height}, {}", self.x.encoder.label());
    }

    /// The file the last export in this session made, if it worked and is
    /// still there (the Check tab checks it).
    pub(crate) fn last_export(&self) -> Option<PathBuf> {
        match &self.x.result {
            Some(Ok(report)) if report.path.is_file() => Some(report.path.clone()),
            _ => None,
        }
    }

    fn start_export(&mut self, ctx: &egui::Context) {
        self.stop_playback();
        // The Ship page starts in this folder next time.
        if let Some(dir) = Path::new(self.x.out.trim()).parent().filter(|d| d.is_dir()) {
            if self.x.settings.export_dir.as_deref() != Some(dir) {
                self.x.settings.export_dir = Some(dir.to_path_buf());
                self.x.settings.save();
            }
        }
        let mut proj = self.project.clone();
        proj.timeline.titles.retain(|t| !self.title_hidden(t.id));
        proj.timeline.trim_to_export_end();
        self.x.all_three = false;
        if self.x.seamless_loop {
            let loop_secs = self.x.loop_secs as f64;
            if proj.timeline.apply_preroll_loop(loop_secs).is_err() {
                let _ = proj.timeline.append_seamless_loop_tail(retrocut_core::Time::from_secs(loop_secs));
            }
        }
        let out = PathBuf::from(&self.x.out);
        self.run_export(ctx, &proj, out);
    }

    /// "Export for Shorts, TikTok & Reels": one 1080×1920 file with the
    /// captions burned in and the sound at −14 LUFS, then the same file
    /// copied under each platform's name ("<project> - Shorts.mp4",
    /// " - TikTok.mp4", " - Reels.mp4") in the export folder. No watermark:
    /// the app never adds one.
    fn start_export_all_three(&mut self, ctx: &egui::Context) {
        self.stop_playback();
        let mut proj = self.project.clone();
        proj.timeline.titles.retain(|t| !self.title_hidden(t.id));
        let proj = phone_project(&proj);
        let dir = Path::new(self.x.out.trim())
            .parent()
            .filter(|d| d.is_dir())
            .map(Path::to_path_buf)
            .or_else(|| self.path.as_deref().and_then(Path::parent).map(Path::to_path_buf))
            .unwrap_or_else(std::env::temp_dir);
        let out = phone_file(&dir, &self.project.name);
        self.run_export(ctx, &proj, out);
        self.x.all_three = true;
    }

    fn run_export(&mut self, ctx: &egui::Context, proj: &retrocut_core::Project, out: PathBuf) {
        let f = proj.format();
        let job = ExportJob {
            plan: retrocut_playback::plan(proj),
            size: (f.width, f.height),
            backdrop: proj.backdrop.clone(),
            captions: retrocut_core::captions::script(proj, (f.width, f.height), &crate::fonts::ass_info),
            overlay_from: retrocut_core::Time::ZERO,
            out,
            encoder: self.x.encoder,
        };
        let (tx, rx) = channel();
        self.x.cancel = Arc::new(AtomicBool::new(false));
        self.x.export_rx = Some(rx);
        self.x.progress = 0.0;
        self.x.confirm_export = false;
        self.x.export_started = Some(Instant::now());
        self.x.result = None;
        let (cancel, ctx) = (self.x.cancel.clone(), ctx.clone());
        self.x.stage = "Starting".into();
        self.x.export_thread = Some(std::thread::spawn(move || {
            let result = export(&job, |p, stage| {
                tx.send(ExportMsg::Progress(p, stage.to_string())).ok();
                ctx.request_repaint();
                !cancel.load(Relaxed)
            });
            tx.send(ExportMsg::Done(result)).ok();
            ctx.request_repaint();
        }));
    }

    pub(crate) fn generate_youtube_chapters(&self) -> Vec<(retrocut_core::Time, String)> {
        let tl = &self.project.timeline;
        // Sections make the chapters, the same as the Upload text panel.
        if !tl.groups.is_empty() {
            return retrocut_core::upload::chapters(tl);
        }
        let mut chapters: Vec<(retrocut_core::Time, String)> = Vec::new();
        if !tl.markers.is_empty() {
            let non_beats: Vec<_> = tl.markers.iter().filter(|m| !m.name.starts_with("Beat ")).collect();
            let chosen: Vec<_> = if non_beats.is_empty() { tl.markers.iter().collect() } else { non_beats };
            for m in chosen {
                let label = if m.name.trim().is_empty() { "Chapter".into() } else { m.name.trim().to_string() };
                chapters.push((m.at.max(retrocut_core::Time::ZERO), label));
            }
        } else if !tl.groups.is_empty() || !tl.titles.is_empty() {
            for (g, sp) in tl.groups_in_order() {
                let label = if g.name.trim().is_empty() { "Section".into() } else { g.name.trim().to_string() };
                chapters.push((sp.start.max(retrocut_core::Time::ZERO), label));
            }
            for title in &tl.titles {
                if let Ok(anchor_sp) = tl.span_of(title.anchor) {
                    let at = (anchor_sp.start + title.offset).max(retrocut_core::Time::ZERO);
                    let first_line = title.text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("Title").to_string();
                    chapters.push((at, first_line));
                }
            }
        } else {
            for sp in tl.spans() {
                if let Some(c) = tl.clip(sp.id) {
                    let label = Path::new(&c.name)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or(&c.name)
                        .trim();
                    let label = if label.is_empty() { "Clip".into() } else { label.to_string() };
                    chapters.push((sp.start.max(retrocut_core::Time::ZERO), label));
                }
            }
        }
        chapters.sort_by_key(|(t, _)| *t);
        let mut deduped: Vec<(retrocut_core::Time, String)> = Vec::with_capacity(chapters.len());
        for (at, label) in chapters {
            if let Some((prev_t, _)) = deduped.last() {
                if (at.secs() - prev_t.secs()).abs() < 1.0 {
                    continue;
                }
            }
            deduped.push((at, label));
        }
        if let Some((first_t, _)) = deduped.first() {
            if first_t.secs() > 0.5 {
                deduped.insert(0, (retrocut_core::Time::ZERO, "Intro".into()));
            }
        }
        deduped
    }

    pub(crate) fn format_youtube_chapters(&self) -> String {
        self.generate_youtube_chapters()
            .into_iter()
            .map(|(at, name)| {
                let s = at.secs().floor().max(0.0) as u64;
                let h = s / 3600;
                let min = (s % 3600) / 60;
                let sec = s % 60;
                if h > 0 {
                    format!("{h}:{min:02}:{sec:02} {name}")
                } else {
                    format!("{min}:{sec:02} {name}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub(crate) fn ship_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.x.out.is_empty() {
            self.x.out = self.default_output();
        }
        let length = self.project.timeline.effective_duration();
        let running = self.x.export_rx.is_some();
        ui.vertical_centered(|ui| {
            ui.set_max_width(560.0);
            ui.add_space(36.0);
            ui.label(egui::RichText::new("Ship").size(22.0).color(Color32::WHITE));
            ui.label(egui::RichText::new("Render the timeline to a video file").color(DIM));
            ui.add_space(14.0);
            // One click sets the shape, the encoder and the file name.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let mut pick = None;
                for (i, (label, format, w, h, _)) in SHIP_PRESETS.iter().enumerate() {
                    let on = self.project.format().name == *format;
                    let button = egui::Button::new(egui::RichText::new(*label).color(if on { Color32::WHITE } else { TEXT })).selected(on).min_size(Vec2::new(0.0, 28.0));
                    if ui.add_enabled(!running, button).on_hover_text(format!("{w}×{h} · high-quality H.264 MP4 with AAC audio · keeps the timeline frame rate")).clicked() {
                        pick = Some(i);
                    }
                }
                if let Some(i) = pick {
                    self.apply_ship_preset(i);
                }
            });
            let f = self.project.format().clone();
            ui.add_space(12.0);
            egui::Frame::new().fill(BG2).corner_radius(6.0).inner_margin(16.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::Grid::new("ship").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                    ui.label(egui::RichText::new("Format").color(DIM));
                    ui.label(format!("{}   {}×{}   {} fps", f.name, f.width, f.height, f.rate_label()));
                    ui.end_row();
                    ui.label(egui::RichText::new("Length").color(DIM));
                    ui.label(length.timecode());
                    ui.end_row();
                    ui.label(egui::RichText::new("Backdrop").color(DIM));
                    ui.label(self.project.backdrop.as_deref().map(file_name).unwrap_or_else(|| "None (black)".into()));
                    ui.end_row();
                    ui.label(egui::RichText::new("Captions").color(DIM));
                    ui.label(match (self.project.transcripts.is_empty(), self.project.captions.show) {
                        (true, _) => "None yet (make them on the Captions page)".to_string(),
                        (false, true) => format!("Burned in, {} style", self.project.captions.style.name()),
                        (false, false) => "Hidden".to_string(),
                    });
                    ui.end_row();
                    ui.label(egui::RichText::new("PC & GPU").color(DIM));
                    let prof = retrocut_playback::hw::system_profile();
                    let rec = prof.recommend();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(&rec.summary).small().color(TEXT));
                        if ui.add_enabled(!running, egui::Button::new("Use recommended upload settings").small())
                            .on_hover_text("Select high-quality H.264 for uploading")
                            .clicked()
                        {
                            self.x.encoder = platform_encoder(&prof.available_encoders);
                        }
                    });
                    ui.end_row();
                    ui.label(egui::RichText::new("Video codec").color(DIM));
                    egui::ComboBox::from_id_salt("ship_encoder")
                        .selected_text(self.x.encoder.label())
                        .width(330.0)
                        .show_ui(ui, |ui| {
                            ui.label("H.264 is the recommended upload format.");
                            ui.label("H.265 (HEVC) suits destinations that support it.");
                            ui.separator();
                            for enc in &prof.available_encoders {
                                ui.selectable_value(&mut self.x.encoder, *enc, enc.label());
                            }
                            if !prof.available_encoders.contains(&Encoder::ProRes) {
                                ui.selectable_value(&mut self.x.encoder, Encoder::ProRes, Encoder::ProRes.label());
                            }
                            if !prof.available_encoders.contains(&Encoder::DnxHr) {
                                ui.selectable_value(&mut self.x.encoder, Encoder::DnxHr, Encoder::DnxHr.label());
                            }
                        });
                    ui.end_row();
                    ui.label(egui::RichText::new("Shorts Loop").color(DIM));
                    ui.horizontal_wrapped(|ui| {
                        ui.add_enabled(!running, egui::Checkbox::new(&mut self.x.seamless_loop, "Seamless loop (pre-roll or repeat start)"));
                        if self.x.seamless_loop {
                            ui.add_enabled(!running, egui::Slider::new(&mut self.x.loop_secs, 0.5..=5.0).suffix("s").fixed_decimals(1));
                            let has_preroll = self.project.timeline.clips.first().is_some_and(|c| c.source_in.secs() >= self.x.loop_secs as f64);
                            let (msg, col) = if has_preroll {
                                ("✔ Using pre-roll before Clip 1".to_string(), Color32::from_rgb(125, 225, 155))
                            } else {
                                (format!("Repeats opening (trim Clip 1 forward {:.1}s for pre-roll)", self.x.loop_secs), Color32::from_rgb(240, 190, 80))
                            };
                            ui.label(egui::RichText::new(msg).small().color(col));
                        }
                        if ui.add_enabled(!running && !self.project.timeline.clips.is_empty(), egui::Button::new("Add to Timeline").small())
                            .on_hover_text("Appends the pre-roll (or opening slice) onto the timeline so you can preview the loop")
                            .clicked()
                        {
                            let secs = self.x.loop_secs as f64;
                            self.edit("Added seamless loop tail", |t| {
                                if t.apply_preroll_loop(secs).is_err() {
                                    t.append_seamless_loop_tail(retrocut_core::Time::from_secs(secs))?;
                                }
                                Ok(())
                            });
                        }
                    });
                    ui.end_row();
                    if let Some(end_t) = self.project.timeline.export_end {
                        ui.label(egui::RichText::new("End Line").color(DIM));
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!("Export stops at {} (clips after it are skipped)", end_t.timecode()))
                                    .color(Color32::from_rgb(245, 165, 65)),
                            );
                            if ui.add_enabled(!running, egui::Button::new("Clear").small()).clicked() {
                                self.edit("Cleared Export End Line", |t| {
                                    t.export_end = None;
                                    Ok(())
                                });
                            }
                        });
                        ui.end_row();
                    }
                    ui.label(egui::RichText::new("YouTube Chapters").color(DIM));
                    ui.horizontal_wrapped(|ui| {
                        let preview = self.format_youtube_chapters();
                        let has_chapters = !preview.is_empty();
                        if ui.add_enabled(has_chapters, egui::Button::new("📋 Copy YouTube Chapters").small())
                            .on_hover_text(if has_chapters { preview.clone() } else { "Add clips, titles, section groups, or markers on the timeline first".into() })
                            .clicked()
                        {
                            ctx.copy_text(preview);
                            self.status = "Copied YouTube chapter timestamps to clipboard!".into();
                        }
                        if ui.add_enabled(!running && has_chapters, egui::Button::new("🏷 Stamp to Markers").small())
                            .on_hover_text("Places these generated chapter timestamps onto the timeline ruler as Markers")
                            .clicked()
                        {
                            let chapters = self.generate_youtube_chapters();
                            let count = chapters.len();
                            self.edit("Stamped YouTube chapter markers", |t| {
                                t.markers.clear();
                                for (i, (at, label)) in chapters.into_iter().enumerate() {
                                    t.add_marker(at, &label, (i % 6) as u8);
                                }
                                Ok(())
                            });
                            self.status = format!("Stamped {count} YouTube chapters onto timeline markers!");
                        }
                    });
                    ui.end_row();
                    ui.label(egui::RichText::new("Save to").color(DIM));
                    ui.horizontal(|ui| {
                        ui.add_enabled(!running, egui::TextEdit::singleline(&mut self.x.out).desired_width(330.0));
                        if ui.add_enabled(!running, egui::Button::new("Browse…")).clicked() {
                            let here = PathBuf::from(&self.x.out);
                            let mut dialog = rfd::FileDialog::new().add_filter("MP4 video", &["mp4"]).set_file_name(file_name(&here));
                            if let Some(dir) = here.parent().filter(|d| d.is_dir()) {
                                dialog = dialog.set_directory(dir);
                            }
                            if let Some(path) = dialog.save_file() {
                                self.x.out = path.display().to_string();
                            }
                        }
                    });
                    ui.end_row();
                });
            });
            ui.add_space(16.0);
            if running {
                ctx.request_repaint();
                let doing = match self.x.stage.as_str() {
                    "Checking" => "Checking every frame of the finished file…",
                    "Measuring loudness" => "Analyzing loudness across timeline…",
                    "Rendering" => "Encoding & rendering video…",
                    _ => "Starting export…",
                };
                let p = self.x.progress.clamp(0.0, 1.0);
                let elapsed = self.x.export_started.map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0);
                let speed_x = if elapsed > 0.4 && p > 0.01 { (length.secs() as f32 * p) / elapsed } else { 0.0 };
                let eta_secs = if p > 0.02 { (elapsed * (1.0 - p) / p).round() as u64 } else { 0 };
                let fmt_dur = |s: u64| if s >= 60 { format!("{}m {:02}s", s / 60, s % 60) } else { format!("{s}s") };

                ui.label(egui::RichText::new(doing).strong().color(TEXT));
                ui.add_space(6.0);
                let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(560.0, 26.0), egui::Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(bar_rect, 7.0, BG2);
                painter.rect_stroke(bar_rect, 7.0, egui::Stroke::new(1.0_f32, LINE), egui::StrokeKind::Inside);
                let fill_w = (bar_rect.width() * p).max(if p > 0.0 { 10.0 } else { 0.0 });
                if fill_w > 0.0 {
                    let fill_rect = Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_rect.height()));
                    let base = accent();
                    painter.rect_filled(fill_rect, 7.0, base);
                    // Animated glossy shimmer sweeping across the active progress fill.
                    let t = ui.input(|i| i.time) as f32;
                    let phase = (t * 0.85).fract();
                    let sweep_x = fill_rect.left() - 60.0 + (fill_rect.width() + 120.0) * phase;
                    let shimmer = Rect::from_min_size(Pos2::new(sweep_x, fill_rect.top()), Vec2::new(54.0, fill_rect.height()))
                        .intersect(fill_rect);
                    if shimmer.is_positive() {
                        painter.rect_filled(shimmer, 4.0, Color32::from_rgba_unmultiplied(255, 255, 255, 55));
                    }
                }
                painter.text(
                    bar_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("{:.0}%", p * 100.0),
                    egui::FontId::proportional(12.5),
                    Color32::WHITE,
                );
                ui.add_space(4.0);
                let telemetry = if p > 0.02 {
                    format!(
                        "Speed: {:.1}× realtime  ·  ETA: ~{}  ·  Elapsed: {}",
                        speed_x,
                        fmt_dur(eta_secs),
                        fmt_dur(elapsed.round() as u64)
                    )
                } else {
                    format!("Preparing encoder…  ·  Elapsed: {}", fmt_dur(elapsed.round() as u64))
                };
                ui.label(egui::RichText::new(telemetry).small().color(DIM));
                ui.add_space(8.0);
                if ui.button("Cancel").clicked() {
                    self.x.cancel.store(true, Relaxed);
                }
            } else {
                self.export_checks(ui, length);
                self.check_summary(ui);
                let ready = length > retrocut_core::Time::ZERO && !self.x.out.trim().is_empty();
                if self.x.confirm_export && ready {
                    let out_path = PathBuf::from(self.x.out.trim());
                    let fmt = self.project.format().clone();
                    let need = export::estimate_bytes(length.secs(), (fmt.width, fmt.height), (fmt.fps_num.max(1), fmt.fps_den.max(1)));
                    let free = out_path.parent().and_then(export::free_space);
                    let total_secs = length.secs().round() as u64;
                    let mins = total_secs / 60;
                    let secs = total_secs % 60;
                    let fmt_size = |b: u64| {
                        let mb = b as f64 / 1_048_576.0;
                        if mb >= 1024.0 { format!("{:.2} GB", mb / 1024.0) } else { format!("{mb:.0} MB") }
                    };
                    egui::Frame::new()
                        .fill(BG2)
                        .stroke(egui::Stroke::new(1.0_f32, accent()))
                        .corner_radius(8.0)
                        .inner_margin(14.0)
                        .show(ui, |ui| {
                            ui.set_width(532.0);
                            ui.label(egui::RichText::new("Ready to Export").size(14.5).strong().color(TEXT));
                            ui.add_space(4.0);
                            match free {
                                Some(f) if f >= need => {
                                    ui.label(
                                        egui::RichText::new(format!("✔ Okay, you have enough space ({} free).", fmt_size(f)))
                                            .color(Color32::from_rgb(125, 225, 155)),
                                    );
                                }
                                Some(f) => {
                                    ui.label(
                                        egui::RichText::new(format!("⚠ Low disk space: needs ~{}, only {} free.", fmt_size(need), fmt_size(f)))
                                            .color(Color32::from_rgb(245, 150, 90)),
                                    );
                                }
                                None => {}
                            }
                            ui.label(egui::RichText::new(format!("• Going to: {}", out_path.display())).color(TEXT));
                            ui.label(
                                egui::RichText::new(format!(
                                    "• Estimated file size: ~{}  ({}×{} @ {} fps · {})",
                                    fmt_size(need),
                                    fmt.width,
                                    fmt.height,
                                    fmt.rate_label(),
                                    self.x.encoder.label()
                                ))
                                .color(TEXT),
                            );
                            ui.label(egui::RichText::new(format!("• Video length: {mins}m {secs:02}s")).color(TEXT));
                            ui.add_space(8.0);
                            ui.label(egui::RichText::new("Would you like to export the video?").strong().color(TEXT));
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                let yes_btn = egui::Button::new(egui::RichText::new("Yes, Export Video").size(13.5).strong().color(Color32::WHITE))
                                    .fill(Color32::from_rgb(38, 138, 78))
                                    .min_size(Vec2::new(160.0, 32.0));
                                if ui.add(yes_btn).clicked() {
                                    self.start_export(ctx);
                                }
                                if ui.add_sized([90.0, 32.0], egui::Button::new("Cancel")).clicked() {
                                    self.x.confirm_export = false;
                                }
                            });
                        });
                } else {
                    let button = egui::Button::new(egui::RichText::new("Export video").size(14.0).color(Color32::WHITE))
                        .fill(accent().linear_multiply(0.85))
                        .min_size(Vec2::new(180.0, 34.0));
                    if ui.add_enabled(ready, button).on_disabled_hover_text("Put a clip on the timeline first").clicked() {
                        self.x.confirm_export = true;
                    }
                    ui.add_space(6.0);
                    let all = egui::Button::new("Export for Shorts, TikTok & Reels").min_size(Vec2::new(180.0, 26.0));
                    let stem = platform_stem(&self.project.name);
                    let tip = format!(
                        "One clean 1080×1920 video, captions burned in, sound at −14 LUFS, no watermark, saved three times in the export folder:\n{stem} - Shorts.mp4\n{stem} - TikTok.mp4\n{stem} - Reels.mp4\nA 16:9 project is fitted into the tall frame."
                    );
                    if ui.add_enabled(ready, all).on_hover_text(tip).clicked() {
                        self.start_export_all_three(ctx);
                    }
                    let too_long = retrocut_core::platforms::too_long_for(length.secs());
                    if !too_long.is_empty() {
                        ui.label(egui::RichText::new(format!("Too long for {}", too_long.join(", "))).small().color(crate::theme::WARN));
                    }
                    egui::CollapsingHeader::new(egui::RichText::new("What each app takes").small().color(DIM)).id_salt("platform_limits").show(ui, |ui| {
                        egui::Grid::new("platforms").num_columns(4).spacing([12.0, 4.0]).striped(true).show(ui, |ui| {
                            for p in retrocut_core::platforms::PLATFORMS.iter() {
                                ui.label(egui::RichText::new(p.name).small().strong().color(TEXT));
                                ui.label(egui::RichText::new(p.shape).small().color(DIM));
                                let m = p.max_secs;
                                ui.label(egui::RichText::new(if m % 60 == 0 { format!("up to {} min", m / 60) } else { format!("up to {}:{:02}", m / 60, m % 60) }).small().color(DIM));
                                ui.label(egui::RichText::new(p.max_size).small().color(DIM)).on_hover_text(p.note);
                                ui.end_row();
                            }
                        });
                        ui.label(egui::RichText::new("From 2026 spec guides; the apps change them, so check before a big upload.").small().color(DIM));
                    });
                }
            }
            ui.add_space(12.0);
            match self.x.result.clone() {
                Some(Ok(report)) => {
                    egui::Frame::new().fill(Color32::from_rgb(24, 52, 34)).corner_radius(6.0).inner_margin(12.0).show(ui, |ui| {
                        ui.set_width(536.0);
                        ui.label(egui::RichText::new("✔ Exported and checked").strong().color(Color32::from_rgb(130, 230, 160)));
                        ui.label(report.path.display().to_string());
                        ui.label(egui::RichText::new(report.summary()).color(DIM));
                        ui.horizontal(|ui| {
                            if ui.button("Play it").on_hover_text("Open the video in this PC's usual video player").clicked() {
                                #[cfg(windows)]
                                std::process::Command::new("explorer").arg(&report.path).spawn().ok();
                            }
                            if ui.button("Open folder").on_hover_text("Show the video in its folder").clicked() {
                                #[cfg(windows)]
                                std::process::Command::new("explorer").arg("/select,").arg(&report.path).spawn().ok();
                            }
                        });
                    });
                }
                Some(Err(why)) if why == "cancelled" => {
                    ui.label(egui::RichText::new("Cancelled. Nothing was left behind, and any older file with that name is untouched.").color(DIM));
                }
                Some(Err(why)) => {
                    egui::Frame::new().fill(Color32::from_rgb(60, 26, 24)).corner_radius(6.0).inner_margin(12.0).show(ui, |ui| {
                        ui.set_width(536.0);
                        ui.label(egui::RichText::new("Export failed").strong().color(Color32::from_rgb(240, 120, 110)));
                        ui.label(why);
                        ui.label(egui::RichText::new("The unfinished file was deleted. Any older file with that name is untouched.").color(DIM));
                    });
                }
                None => {}
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_name_the_file_after_the_project_in_the_same_folder() {
        let out = preset_output(r"D:\Exports\Old name - YouTube.mp4", "My trip", " (Short)");
        assert_eq!(PathBuf::from(out), Path::new(r"D:\Exports").join("My trip (Short).mp4"));
        let plain = preset_output("", "Top 10: games?", "");
        assert_eq!(plain, "Top 10  games.mp4");
        assert_eq!(preset_output("", "  ", " (4K)"), "Video (4K).mp4");
    }

    #[test]
    fn every_preset_has_a_distinct_shape_and_suffix() {
        for (i, a) in SHIP_PRESETS.iter().enumerate() {
            for b in &SHIP_PRESETS[i + 1..] {
                assert_ne!(a.1, b.1);
                assert_ne!(a.4, b.4);
            }
        }
    }
}

/// The project name made safe for a file name.
fn platform_stem(name: &str) -> String {
    let s: String = name.chars().map(|c| if "<>:\"/\\|?*".contains(c) { '-' } else { c }).collect();
    if s.trim().is_empty() { "Video".into() } else { s.trim().to_string() }
}

/// The finished "<project> - Shorts.mp4" copied as " - TikTok.mp4" and
/// " - Reels.mp4" beside it. Returns the three file names.
pub(crate) fn copy_for_platforms(shorts: &Path) -> Result<Vec<String>, String> {
    let name = shorts.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = name.strip_suffix(" - Shorts.mp4").ok_or("unexpected file name")?;
    let mut names = vec![name.clone()];
    for platform in ["TikTok", "Reels"] {
        let to = shorts.with_file_name(format!("{stem} - {platform}.mp4"));
        std::fs::copy(shorts, &to).map_err(|e| e.to_string())?;
        names.push(to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    }
    Ok(names)
}

#[cfg(test)]
mod platform_tests {
    use super::*;

    #[test]
    fn one_export_becomes_three_named_files() {
        assert_eq!(platform_stem("Top 10: Switch?"), "Top 10- Switch-");
        let dir = tempfile::tempdir().unwrap();
        let shorts = dir.path().join("Top 10 - Shorts.mp4");
        std::fs::write(&shorts, b"video").unwrap();
        let names = copy_for_platforms(&shorts).unwrap();
        assert_eq!(names, ["Top 10 - Shorts.mp4", "Top 10 - TikTok.mp4", "Top 10 - Reels.mp4"]);
        assert_eq!(std::fs::read(dir.path().join("Top 10 - Reels.mp4")).unwrap(), b"video");
    }
}

/// The project as it goes to Shorts, TikTok and Reels: 1080×1920, sound at
/// −14 LUFS, captions on (when there are any) and clear of the apps' buttons.
pub(crate) fn phone_project(p: &retrocut_core::Project) -> retrocut_core::Project {
    let mut proj = p.clone();
    proj.timeline.trim_to_export_end();
    let index = match proj.formats.iter().position(|f| (f.width, f.height) == (1080, 1920)) {
        Some(i) => i,
        None => {
            let rate = proj.format().clone();
            proj.formats.push(retrocut_core::Format { name: "Shorts 9:16".into(), width: 1080, height: 1920, fps_num: rate.fps_num, fps_den: rate.fps_den });
            proj.formats.len() - 1
        }
    };
    proj.active_format = index;
    proj.timeline.mix.loudness = retrocut_core::Loudness::Web;
    if !proj.transcripts.is_empty() {
        proj.captions.show = true;
    }
    crate::viewer_ui::clear_captions(&mut proj.captions);
    proj
}

/// "<project> - Shorts.mp4" in `dir`, ready for `copy_for_platforms`.
pub(crate) fn phone_file(dir: &Path, project_name: &str) -> PathBuf {
    dir.join(format!("{} - Shorts.mp4", platform_stem(project_name)))
}
