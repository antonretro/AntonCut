//! The Library and Ship pages, the backdrop picture, recent projects, and
//! reloading a project that was changed on disk (by the MCP server).

use crate::library::{self, Kind, LibFile};
use crate::relink;
use crate::settings::Settings;
use crate::{strip, App, ACCENT, BG0, BG1, BG2, CLIP_AUDIO, CLIP_STILL, CLIP_VIDEO, DIM, LINE, TEXT};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Vec2};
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
    result: Option<Result<Report, String>>,
    // Footage that has gone missing, and the search for it.
    missing: Vec<u64>,
    relink_rx: Option<Receiver<Vec<(u64, PathBuf)>>>,
    relink_stop: Arc<AtomicBool>,
    // Project file watching.
    stamp: Option<SystemTime>,
    checked: Instant,
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

impl State {
    pub fn new() -> State {
        let (scan_tx, scan_rx) = channel();
        let (picture_tx, picture_rx) = channel();
        State {
            settings: Settings::load(),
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
            result: None,
            missing: Vec::new(),
            relink_rx: None,
            relink_stop: Arc::new(AtomicBool::new(false)),
            stamp: None,
            checked: Instant::now(),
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
            if let Some(path) = self.project.backdrop.clone() {
                let (tx, ctx) = (self.x.picture_tx.clone(), ctx.clone());
                std::thread::spawn(move || {
                    let Ok(info) = retrocut_media::probe(&path) else { return };
                    let size = retrocut_playback::decode::fit(info.width, info.height, (1280, 720));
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
            self.status = match &result {
                Ok(r) => format!("Exported and checked {}", r.path.display()),
                Err(why) if why == "cancelled" => "Export cancelled. Nothing was left behind.".into(),
                Err(why) => format!("Export failed: {why}. The unfinished file was deleted."),
            };
            self.x.result = Some(result);
        }

        // The project file changed on disk (an AI edit through MCP): reload
        // it, unless there are unsaved changes here that it would throw away.
        if self.x.checked.elapsed() > Duration::from_millis(700) {
            self.x.checked = Instant::now();
            self.x.missing = relink::missing(&self.project);
            if let Some(path) = self.path.clone() {
                let now = modified(&path);
                if now.is_some() && now != self.x.stamp {
                    self.x.stamp = now;
                    if self.dirty {
                        self.status = "The project file changed on disk. Save to keep your version, or reopen it.".into();
                    } else {
                        self.reload(&path);
                    }
                }
            }
            ctx.request_repaint_after(Duration::from_millis(800));
        }
    }

    /// Take in a changed project file without losing the playhead, the page,
    /// or the thumbnails already made.
    fn reload(&mut self, path: &Path) {
        // The writer may be mid-save; a failed read is retried on the next change.
        let Ok(new) = retrocut_core::Project::load(path) else { return };
        self.stop_playback();
        let old: Vec<(u64, PathBuf)> = self.project.media.iter().map(|m| (m.id, m.path.clone())).collect();
        self.project = new;
        let keep = |id: u64, path: &Path| old.iter().any(|(i, p)| *i == id && p == path);
        let fresh: Vec<u64> = self.project.media.iter().filter(|m| !keep(m.id, &m.path)).map(|m| m.id).collect();
        self.strips.retain(|id, _| !fresh.contains(id) && self.project.media(*id).is_some());
        self.waves.retain(|id, _| !fresh.contains(id) && self.project.media(*id).is_some());
        for id in fresh {
            self.queue_assets(id);
        }
        self.history.clear();
        self.selected = None;
        self.playhead = self.playhead.min(self.project.timeline.duration());
        self.rev += 1;
        self.status = "Reloaded: the project was changed outside AntonCut".into();
    }

    // ---- frame rate ------------------------------------------------------

    /// New projects start at the frame rate picked last.
    pub(crate) fn apply_default_fps(&mut self) {
        if let Some((n, d)) = self.x.settings.fps {
            self.project.set_fps(n, d);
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
        ui.menu_button(label, |ui| {
            ui.set_max_width(320.0);
            ui.weak("Shown behind footage that doesn't fill the frame");
            ui.separator();
            if ui.selectable_label(self.project.backdrop.is_none(), "None (black)").clicked() {
                choice = Some(None);
            }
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
            });

            if self.x.settings.libraries.is_empty() {
                ui.centered_and_justified(|ui| ui.weak("Link a folder on the left to see your footage here."));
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
                        p.rect_filled(rect, 0.0, ACCENT.linear_multiply(0.28));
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
        let dir = match &self.path {
            Some(p) => p.parent().map(Path::to_path_buf),
            None => std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Videos")),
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

    fn start_export(&mut self, ctx: &egui::Context) {
        self.stop_playback();
        let mut proj = self.project.clone();
        if self.x.seamless_loop {
            let _ = proj.timeline.append_seamless_loop_tail(retrocut_core::Time::from_secs(self.x.loop_secs as f64));
        }
        let f = proj.format();
        let job = ExportJob {
            plan: retrocut_playback::plan(&proj),
            size: (f.width, f.height),
            backdrop: proj.backdrop.clone(),
            captions: retrocut_core::captions::script(&proj, (f.width, f.height), &crate::fonts::ass_info),
            overlay_from: retrocut_core::Time::ZERO,
            out: PathBuf::from(&self.x.out),
            encoder: self.x.encoder,
        };
        let (tx, rx) = channel();
        self.x.cancel = Arc::new(AtomicBool::new(false));
        self.x.export_rx = Some(rx);
        self.x.progress = 0.0;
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

    pub(crate) fn ship_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.x.out.is_empty() {
            self.x.out = self.default_output();
        }
        let f = self.project.format().clone();
        let length = self.project.timeline.duration();
        let running = self.x.export_rx.is_some();
        ui.vertical_centered(|ui| {
            ui.set_max_width(560.0);
            ui.add_space(36.0);
            ui.label(egui::RichText::new("Ship").size(22.0).color(Color32::WHITE));
            ui.label(egui::RichText::new("Render the timeline to a video file").color(DIM));
            ui.add_space(18.0);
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
                        if ui.small_button("Use Best Settings").on_hover_text("Pick the fastest high-quality encoder for this PC & GPU").clicked() {
                            self.x.encoder = rec.encoder;
                        }
                    });
                    ui.end_row();
                    ui.label(egui::RichText::new("Encoder").color(DIM));
                    egui::ComboBox::from_id_salt("ship_encoder")
                        .selected_text(self.x.encoder.label())
                        .width(330.0)
                        .show_ui(ui, |ui| {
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
                        ui.add_enabled(!running, egui::Checkbox::new(&mut self.x.seamless_loop, "Seamless loop (repeat opening at end)"));
                        if self.x.seamless_loop {
                            ui.add_enabled(!running, egui::Slider::new(&mut self.x.loop_secs, 0.5..=5.0).suffix("s").fixed_decimals(1));
                        }
                        if ui.add_enabled(!running && !self.project.timeline.clips.is_empty(), egui::Button::new("Add to Timeline").small())
                            .on_hover_text("Appends the opening slice onto the timeline so you can preview or tweak the loop")
                            .clicked()
                        {
                            let secs = self.x.loop_secs as f64;
                            self.edit("Added seamless loop tail", |t| t.append_seamless_loop_tail(retrocut_core::Time::from_secs(secs)));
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
                let doing = match self.x.stage.as_str() {
                    "Checking" => "Checking every frame of the finished file…",
                    "Rendering" => "Rendering…",
                    _ => "Starting…",
                };
                ui.label(egui::RichText::new(doing).color(TEXT));
                ui.add(egui::ProgressBar::new(self.x.progress).show_percentage().desired_width(560.0));
                ui.add_space(8.0);
                if ui.button("Cancel").clicked() {
                    self.x.cancel.store(true, Relaxed);
                }
            } else {
                self.export_checks(ui, length);
                self.check_summary(ui);
                let ready = length > retrocut_core::Time::ZERO && !self.x.out.trim().is_empty();
                let button = egui::Button::new(egui::RichText::new("Export video").size(14.0).color(Color32::WHITE)).fill(ACCENT.linear_multiply(0.85)).min_size(Vec2::new(180.0, 34.0));
                if ui.add_enabled(ready, button).on_disabled_hover_text("Put a clip on the timeline first").clicked() {
                    self.start_export(ctx);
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
                        if ui.button("Show in folder").clicked() {
                            #[cfg(windows)]
                            std::process::Command::new("explorer").arg("/select,").arg(&report.path).spawn().ok();
                        }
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
