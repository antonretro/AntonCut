//! Built-in low-overhead Game & Audio Recorder + "What game is it?" -> Cutting Board.

use crate::{App, Page, accent, BG1, BG2, DIM, TEXT};
use eframe::egui::{self, Color32, Vec2};
use retrocut_playback::capture::{GameCaptureConfig, GameCaptureSession};
use retrocut_playback::export::Encoder;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub struct State {
    pub open: bool,
    pub cfg: GameCaptureConfig,
    pub session: Option<GameCaptureSession>,
    pub started: Option<Instant>,
    pub pending_clip: Option<PathBuf>,
    pub game_name: String,
    pub clip_name: String,
    pub known_games: Vec<String>,
    pub open_in_cutting: bool,
    pub open_when_imported: Option<PathBuf>,
    pub err: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            open: false,
            cfg: GameCaptureConfig::default(),
            session: None,
            started: None,
            pending_clip: None,
            game_name: String::new(),
            clip_name: String::new(),
            known_games: Vec::new(),
            open_in_cutting: true,
            open_when_imported: None,
            err: None,
        }
    }
}

fn recordings_root() -> PathBuf {
    let base = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let docs = base.join("Documents");
    if docs.is_dir() {
        docs.join("AntonCut Recordings")
    } else {
        base.join("AntonCut Recordings")
    }
}

fn scan_games(root: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(root) else { return Vec::new() };
    let mut out: Vec<String> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    out.sort_by_key(|s| s.to_lowercase());
    out
}

fn safe_name(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') { '_' } else { c })
        .collect();
    if cleaned.is_empty() { fallback.to_string() } else { cleaned }
}

impl App {
    pub(crate) fn toggle_game_recording(&mut self) {
        // AntonRecord is the suite's recorder. When it is installed, Record
        // and F9 open it; the small recorder below is the fallback, and still
        // stops a recording it has already started.
        if self.cap.session.is_none() {
            if let Some(exe) = anton_record_exe() {
                match std::process::Command::new(&exe).spawn() {
                    Ok(_) => {
                        self.status = "Opened AntonRecord.".into();
                        return;
                    }
                    Err(e) => self.status = format!("Couldn't open AntonRecord ({e}); using the built-in recorder."),
                }
            }
        }
        if let Some(session) = self.cap.session.take() {
            self.cap.started = None;
            match session.stop() {
                Ok(mp4) => {
                    self.cap.known_games = scan_games(&recordings_root());
                    if self.cap.game_name.is_empty() {
                        if let Some(first) = self.cap.known_games.first() {
                            self.cap.game_name = first.clone();
                        }
                    }
                    self.cap.clip_name = format!(
                        "clip_{}",
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs())
                            .unwrap_or(0)
                    );
                    self.cap.pending_clip = Some(mp4);
                    self.cap.err = None;
                    self.status = "Recording saved — pick which game it is.".into();
                }
                Err(e) => {
                    self.cap.err = Some(e.clone());
                    self.status = e;
                }
            }
        } else {
            self.cap.err = None;
            match GameCaptureSession::start(&self.cap.cfg) {
                Ok(session) => {
                    self.cap.session = Some(session);
                    self.cap.started = Some(Instant::now());
                    self.status = "Recording gameplay… Press F9 or Stop when done.".into();
                }
                Err(e) => {
                    self.cap.err = Some(e.clone());
                    self.status = e;
                }
            }
        }
    }

    pub(crate) fn poll_capture_import(&mut self) {
        let Some(target) = self.cap.open_when_imported.clone() else { return };
        if let Some(m) = self.project.media.iter().find(|m| m.path == target) {
            let id = m.id;
            self.cap.open_when_imported = None;
            self.open_in_cutting_board(id);
            self.status = "Loaded recording onto the Cutting Board.".into();
        }
    }

    pub(crate) fn capture_windows(&mut self, ctx: &egui::Context) {
        self.poll_capture_import();

        if self.cap.session.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }

        if self.cap.open {
            let mut open = self.cap.open;
            let recording = self.cap.session.is_some();
            egui::Window::new("Game & Audio Recorder")
                .open(&mut open)
                .resizable(false)
                .default_width(340.0)
                .show(ctx, |ui| {
                    ui.visuals_mut().widgets.inactive.bg_fill = BG2;
                    egui::Grid::new("cap_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                        ui.label(egui::RichText::new("FPS").color(DIM));
                        ui.horizontal(|ui| {
                            for fps in [30u32, 60, 120] {
                                ui.add_enabled(!recording, egui::SelectableLabel::new(self.cap.cfg.fps == fps, format!("{fps}")))
                                    .clicked()
                                    .then(|| self.cap.cfg.fps = fps);
                            }
                        });
                        ui.end_row();

                        ui.label(egui::RichText::new("Capture").color(DIM));
                        ui.horizontal(|ui| {
                            ui.add_enabled(!recording, egui::RadioButton::new(self.cap.cfg.use_dda, "GPU Desktop (DDA)"))
                                .clicked()
                                .then(|| self.cap.cfg.use_dda = true);
                            ui.add_enabled(!recording, egui::RadioButton::new(!self.cap.cfg.use_dda, "GDI"))
                                .clicked()
                                .then(|| self.cap.cfg.use_dda = false);
                        });
                        ui.end_row();

                        ui.label(egui::RichText::new("Encoder").color(DIM));
                        let prof = retrocut_playback::hw::system_profile();
                        egui::ComboBox::from_id_salt("cap_enc")
                            .selected_text(self.cap.cfg.encoder.label())
                            .width(200.0)
                            .show_ui(ui, |ui| {
                                for enc in &prof.available_encoders {
                                    ui.add_enabled(!recording, egui::SelectableLabel::new(self.cap.cfg.encoder == *enc, enc.label()))
                                        .clicked()
                                        .then(|| self.cap.cfg.encoder = *enc);
                                }
                                if !prof.available_encoders.contains(&Encoder::X264) {
                                    ui.add_enabled(!recording, egui::SelectableLabel::new(self.cap.cfg.encoder == Encoder::X264, Encoder::X264.label()))
                                        .clicked()
                                        .then(|| self.cap.cfg.encoder = Encoder::X264);
                                }
                            });
                        ui.end_row();

                        ui.label(egui::RichText::new("Mic").color(DIM));
                        ui.horizontal(|ui| {
                            ui.add_enabled(!recording, egui::Checkbox::new(&mut self.cap.cfg.record_mic, "Record microphone"));
                            if let Some(s) = &self.cap.session {
                                let peak = s.mic_peak();
                                ui.add(egui::ProgressBar::new(peak).desired_width(80.0));
                            }
                        });
                        ui.end_row();
                    });

                    ui.add_space(8.0);
                    let elapsed = self.cap.started.map(|s| s.elapsed().as_secs_f32()).unwrap_or(0.0);
                    let label = if recording {
                        format!("■ Stop Recording  ({:02}:{:04.1})   F9", (elapsed as u64) / 60, elapsed % 60.0)
                    } else {
                        "● Start Recording   F9".to_string()
                    };
                    let fill = if recording { Color32::from_rgb(200, 50, 50) } else { accent() };
                    let btn = egui::Button::new(egui::RichText::new(label).color(Color32::WHITE))
                        .fill(fill)
                        .min_size(Vec2::new(ui.available_width(), 32.0));
                    if ui.add(btn).clicked() {
                        self.toggle_game_recording();
                    }
                    if let Some(err) = &self.cap.err {
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new(err).small().color(Color32::from_rgb(245, 120, 110)));
                    }
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(format!("Saves into {}\\<Game Name>\\", recordings_root().display())).small().color(DIM));
                });
            self.cap.open = open;
        }

        if let Some(tmp_mp4) = self.cap.pending_clip.clone() {
            let mut keep_open = true;
            egui::Window::new("What game is it?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .default_width(360.0)
                .show(ctx, |ui| {
                    ui.visuals_mut().widgets.inactive.bg_fill = BG1;
                    ui.label(egui::RichText::new("File this clip into a game folder and start slicing:").color(TEXT));
                    ui.add_space(6.0);
                    if !self.cap.known_games.is_empty() {
                        egui::ComboBox::from_label("Existing games")
                            .selected_text(if self.cap.game_name.is_empty() { "Choose a game…" } else { &self.cap.game_name })
                            .width(210.0)
                            .show_ui(ui, |ui| {
                                for g in &self.cap.known_games {
                                    if ui.selectable_label(self.cap.game_name == *g, g).clicked() {
                                        self.cap.game_name = g.clone();
                                    }
                                }
                            });
                    }
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Game").color(DIM));
                        ui.add(egui::TextEdit::singleline(&mut self.cap.game_name).hint_text("e.g. Luigi's Mansion").desired_width(240.0));
                    });
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Clip  ").color(DIM));
                        ui.add(egui::TextEdit::singleline(&mut self.cap.clip_name).desired_width(240.0));
                    });
                    ui.checkbox(&mut self.cap.open_in_cutting, "Open straight in Cutting Board");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let save_btn = egui::Button::new(egui::RichText::new("Save & Slice").color(Color32::WHITE))
                            .fill(accent())
                            .min_size(Vec2::new(140.0, 28.0));
                        if ui.add(save_btn).clicked() {
                            let game = safe_name(&self.cap.game_name, "Unsorted");
                            let clip = safe_name(&self.cap.clip_name, "recording");
                            let dir = recordings_root().join(&game);
                            if std::fs::create_dir_all(&dir).is_ok() {
                                let dest = dir.join(format!("{clip}.mp4"));
                                let moved = std::fs::rename(&tmp_mp4, &dest).or_else(|_| {
                                    std::fs::copy(&tmp_mp4, &dest).map(|_| {
                                        let _ = std::fs::remove_file(&tmp_mp4);
                                    })
                                });
                                if moved.is_ok() {
                                    if self.cap.open_in_cutting {
                                        self.cap.open_when_imported = Some(dest.clone());
                                    }
                                    self.import(vec![dest], ctx);
                                    if self.page == Page::Home {
                                        self.page = Page::Edit;
                                    }
                                    keep_open = false;
                                }
                            }
                        }
                        if ui.button("Discard").clicked() {
                            let _ = std::fs::remove_file(&tmp_mp4);
                            keep_open = false;
                        }
                    });
                });
            if !keep_open {
                self.cap.pending_clip = None;
            }
        }
    }
}

/// Where AntonRecord is, if it is installed: named by `ANTONRECORD_EXE`,
/// beside this program, or in the user's Downloads folder.
fn anton_record_exe() -> Option<PathBuf> {
    let name = if cfg!(windows) { "AntonRecord.exe" } else { "AntonRecord" };
    let beside = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(name)));
    let downloads = std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Downloads").join(name));
    std::env::var_os("ANTONRECORD_EXE").map(PathBuf::from).into_iter().chain(beside).chain(downloads).find(|p| p.is_file())
}
