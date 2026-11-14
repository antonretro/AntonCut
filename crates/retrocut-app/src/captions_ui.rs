//! Captions in the app: transcribing the timeline's sound, drawing the
//! caption over the viewer, and the Captions page.

use crate::{strip, App, accent, BG0, BG1, BG2, DIM, TEXT};
use eframe::egui::{self, text::LayoutJob, Align2, Color32, FontFamily, FontId, Pos2, Rect, Sense, TextFormat, Vec2};
use retrocut_core::captions::{self, Line};
use retrocut_core::{CaptionRules, CaptionStyle, MediaId, Time, Word};
use retrocut_media::transcribe::{transcribe_with_status, Heard};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

enum Msg {
    Status { name: String, file: usize, of: usize, detail: String },
    Progress { name: String, file: usize, of: usize, part: f32 },
    Words(MediaId, Vec<Heard>),
    Failed(String),
    Done,
}

#[derive(Default)]
pub struct State {
    lines: Vec<Line>,
    /// The timeline revision `lines` was worked out for.
    lines_rev: Option<u64>,
    rx: Option<Receiver<Msg>>,
    cancel: Arc<AtomicBool>,
    progress: String,
    clip_dialog: Option<MediaId>,
    part: f32,
    note: Option<String>,
    /// The line being retyped: its number and the text so far.
    editing: Option<(usize, String)>,
    /// What Take Picker found, while its list is open (see `takes_ui.rs`).
    pub(crate) takes: Option<Vec<retrocut_core::takes::Phrase>>,
}

/// Load the caption fonts from Windows. Without them the app's own font is
/// used, so captions still show.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let folders: Vec<PathBuf> = [("WINDIR", "Fonts"), ("LOCALAPPDATA", "Microsoft/Windows/Fonts")]
        .iter()
        .filter_map(|(var, sub)| std::env::var_os(var).map(|base| PathBuf::from(base).join(sub)))
        .collect();
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (family, files) in [("captions", ["OpenSans-Bold.ttf", "arialbd.ttf", "segoeuib.ttf"]), ("captions-round", ["ARLRDBD.TTF", "arialbd.ttf", "segoeuib.ttf"])] {
        let found = files.iter().flat_map(|f| folders.iter().map(move |d| d.join(f))).find_map(|p| std::fs::read(p).ok());
        let mut list = fallback.clone();
        if let Some(bytes) = found {
            fonts.font_data.insert(family.into(), Arc::new(egui::FontData::from_owned(bytes)));
            list.insert(0, family.into());
        }
        fonts.families.insert(FontFamily::Name(family.into()), list);
    }
    // After the caption families, so their fallback list stays as it was.
    crate::theme::install_fonts(&mut fonts);
    crate::fonts::install(&mut fonts);
    ctx.set_fonts(fonts);
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

impl App {
    /// Keep the caption lines in step with the timeline.
    pub(crate) fn refresh_captions(&mut self) {
        if self.c.lines_rev != Some(self.rev) {
            self.c.lines_rev = Some(self.rev);
            self.c.lines = captions::lines(&self.project);
        }
    }

    /// The caption lines as they are now (call `refresh_captions` first).
    pub(crate) fn caption_lines(&self) -> &[Line] {
        &self.c.lines
    }

    /// Draw the caption for the playhead over the viewer's picture, the same
    /// size and place it will have in the export.
    pub(crate) fn draw_captions(&self, p: &egui::Painter, canvas: Rect) {
        if !self.project.captions.show {
            return;
        }
        let t = self.playhead;
        let Some(line) = self.c.lines.iter().find(|l| t >= l.start && t < l.end) else { return };
        let look = self.project.captions.style.look();
        let letter = look.size * canvas.width();
        let family = if look.font.starts_with("Arial Rounded") { "captions-round" } else { "captions" };
        // egui sizes a font by its letter size, so no line-height factor here.
        let caption_family = if self.project.captions.style == captions::CaptionStyle::ThreeDsPhone {
            crate::fonts::family(look.font)
        } else {
            FontFamily::Name(family.into())
        };
        let font = FontId::new(letter, caption_family);
        let on = line.spoken_at(t);
        let mut job = LayoutJob::default();
        for (i, w) in line.words.iter().enumerate() {
            let colour = if Some(i) == on { rgb(look.highlight) } else { rgb(look.fill) };
            let text = if i > 0 { format!(" {}", w.text) } else { w.text.clone() };
            job.append(&text, 0.0, TextFormat { font_id: font.clone(), color: colour, ..Default::default() });
        }
        let p = p.with_clip_rect(canvas);
        let galley = p.layout_job(job);
        let centre = Pos2::new(canvas.center().x, canvas.bottom() - self.project.captions.style.height_from_bottom() * canvas.height());
        let pos = centre - galley.size() / 2.0;
        let edge = letter * look.outline_size;
        if look.boxed {
            p.rect_filled(Rect::from_min_size(pos, galley.size()).expand2(Vec2::new(edge * 1.4, edge * 0.4)), letter * 0.25, rgb(look.outline));
        } else {
            if look.shadow {
                p.galley_with_override_text_color(pos + Vec2::splat(edge + letter * 0.04), galley.clone(), Color32::from_black_alpha(128));
            }
            // The outline: the text stamped in a ring around itself.
            for ring in [edge, edge * 0.5] {
                for k in 0..20 {
                    let a = k as f32 / 20.0 * std::f32::consts::TAU;
                    p.galley_with_override_text_color(pos + Vec2::new(a.cos(), a.sin()) * ring, galley.clone(), rgb(look.outline));
                }
            }
        }
        p.galley(pos, galley, Color32::WHITE);
    }

    /// The media on the timeline that has sound, and whether it has been
    /// listened to yet.
    fn speech_sources(&self) -> Vec<(MediaId, PathBuf, String, bool)> {
        let tl = &self.project.timeline;
        let mut ids: Vec<MediaId> = tl.clips.iter().map(|c| c.media).chain(tl.connected.iter().map(|c| c.media)).collect();
        ids.sort();
        ids.dedup();
        ids.into_iter()
            .filter_map(|id| self.project.media(id))
            .filter(|m| m.has_audio)
            .map(|m| (m.id, m.path.clone(), m.name.clone(), self.project.transcripts.contains_key(&m.id)))
            .collect()
    }

    pub(crate) fn start_transcribe(&mut self, ctx: &egui::Context, again: bool) {
        let jobs: Vec<_> = self.speech_sources().into_iter().filter(|s| again || !s.3).collect();
        self.transcribe_sources(ctx, jobs);
    }

    pub(crate) fn caption_clip_menu(&mut self, ui: &mut egui::Ui, clip: retrocut_core::ClipId) -> bool {
        let tl = &self.project.timeline;
        let Some(media) = tl.clip(clip).map(|c| c.media)
            .or_else(|| tl.connected.iter().find(|c| c.id == clip).map(|c| c.media))
            .and_then(|id| self.project.media(id)).filter(|media| media.has_audio)
        else { return false };
        let id = media.id;
        if self.project.transcripts.contains_key(&id) && ui.button("Edit Captions").clicked() {
            self.page = crate::Page::Captions;
            return true;
        }
        if ui.add_enabled(self.c.rx.is_none(), egui::Button::new("Create Captions…")).clicked() {
            self.c.clip_dialog = Some(id);
            self.c.note = None;
            return true;
        }
        false
    }

    pub(crate) fn caption_clip_window(&mut self, ctx: &egui::Context) {
        let Some(id) = self.c.clip_dialog else { return };
        let Some(media) = self.project.media(id) else {
            self.c.clip_dialog = None;
            return;
        };
        let (path, name) = (media.path.clone(), media.name.clone());
        let running = self.c.rx.is_some();
        let mut open = true;
        egui::Window::new("Create Captions").open(&mut open).collapsible(false).show(ctx, |ui| {
            ui.label(&name);
            let mut style = self.project.captions.style;
            egui::ComboBox::from_id_salt("clip-caption-style").selected_text(style.name()).show_ui(ui, |ui| {
                for preset in CaptionStyle::ALL {
                    ui.selectable_value(&mut style, preset, preset.name());
                }
            });
            if style != self.project.captions.style {
                self.project.captions.style = style;
                self.dirty = true;
            }
            if running {
                ui.label(&self.c.progress);
                ui.add(egui::ProgressBar::new(self.c.part).show_percentage());
                if ui.button("Cancel").clicked() {
                    self.c.cancel.store(true, Relaxed);
                }
            } else {
                if let Some(note) = &self.c.note {
                    ui.label(note);
                }
                if ui.button("Generate").clicked() {
                    self.project.captions.show = true;
                    self.transcribe_sources(ctx, vec![(id, path, name, false)]);
                }
                if self.project.transcripts.contains_key(&id) && ui.button("Edit Captions").clicked() {
                    self.page = crate::Page::Captions;
                    self.c.clip_dialog = None;
                }
            }
        });
        if !open {
            self.c.clip_dialog = None;
        }
    }

    pub(crate) fn reset_caption_job(&mut self) {
        self.c.cancel.store(true, Relaxed);
        self.c = State::default();
    }

    fn transcribe_sources(&mut self, ctx: &egui::Context, jobs: Vec<(MediaId, PathBuf, String, bool)>) {
        if self.c.rx.is_some() {
            return;
        }
        if jobs.is_empty() {
            self.c.note = Some("Everything on the timeline has been transcribed already.".into());
            return;
        }
        let (tx, rx) = channel();
        self.c.cancel = Arc::new(AtomicBool::new(false));
        self.c.rx = Some(rx);
        self.c.note = None;
        self.c.part = 0.0;
        self.c.progress = "Starting speech to text…".into();
        let (cancel, ctx) = (self.c.cancel.clone(), ctx.clone());
        std::thread::spawn(move || {
            let of = jobs.len();
            for (file, (id, path, name, _)) in jobs.into_iter().enumerate() {
                let result = transcribe_with_status(
                    &path,
                    |part| {
                        tx.send(Msg::Progress { name: name.clone(), file, of, part }).ok();
                        ctx.request_repaint();
                        !cancel.load(Relaxed)
                    },
                    |detail| {
                        tx.send(Msg::Status { name: name.clone(), file, of, detail: detail.to_string() }).ok();
                        ctx.request_repaint();
                    },
                );
                match result {
                    Ok(words) => tx.send(Msg::Words(id, words)).ok(),
                    Err(why) => {
                        tx.send(Msg::Failed(why)).ok();
                        break;
                    }
                };
            }
            tx.send(Msg::Done).ok();
            ctx.request_repaint();
        });
    }

    /// Once per UI frame: take in finished transcripts.
    pub(crate) fn collect_captions(&mut self) {
        let mut done = false;
        if let Some(rx) = &self.c.rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    Msg::Status { name, file, of, detail } => {
                        self.c.progress = format!("{detail}  — {name} ({} of {of})", file + 1);
                    }
                    Msg::Progress { name, file, of, part } => {
                        self.c.progress = format!("Listening to {name}  ({} of {of})", file + 1);
                        self.c.part = part;
                    }
                    Msg::Words(id, heard) => {
                        let words = heard.into_iter().map(|(text, s, e)| Word { text, start: Time::from_secs(s), end: Time::from_secs(e) }).collect();
                        self.project.transcripts.insert(id, words);
                        self.rev += 1;
                        self.dirty = true;
                    }
                    Msg::Failed(why) => self.c.note = Some(why),
                    Msg::Done => done = true,
                }
            }
        }
        if done {
            self.c.rx = None;
            if self.c.note.is_none() {
                self.refresh_captions();
                self.c.note = Some(format!("Done: {} caption lines.", self.c.lines.len()));
                self.status = "Captions ready".into();
            }
        }
        self.refresh_captions();
    }

    fn save_subtitles(&mut self, ext: &str) {
        let name = format!("{}.{ext}", self.project.name);
        let Some(path) = rfd::FileDialog::new().add_filter("Subtitles", &[ext]).set_file_name(name).save_file() else { return };
        let f = self.project.format();
        let blocks = captions::blocks(&captions::spoken(&self.project).0, (f.fps_num.max(1), f.fps_den.max(1)));
        let text = if ext == "vtt" { captions::vtt(&blocks) } else { captions::srt(&blocks) };
        self.status = match std::fs::write(&path, text) {
            Ok(()) => format!("Saved {}", path.display()),
            Err(e) => format!("Could not save {}: {e}", path.display()),
        };
    }

    pub(crate) fn captions_page(&mut self, ctx: &egui::Context) {
        let flat = |fill: Color32| egui::Frame::new().fill(fill);
        egui::SidePanel::right("captions").frame(flat(BG1)).default_width(400.0).width_range(300.0..=640.0).show(ctx, |ui| {
            let head = strip(ui, crate::theme::HEADER_H, BG2);
            crate::theme::panel_title(ui.painter(), head, "Captions");
            egui::Frame::new().inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.caption_controls(ui, ctx);
                ui.add_space(8.0);
                ui.separator();
                self.take_picker(ui);
                ui.separator();
                self.transcript(ui);
                let mut converted: Vec<_> = self.project.timeline.titles.iter()
                    .filter(|title| title.is_caption)
                    .filter_map(|title| self.project.timeline.title_start(title).map(|at| (at, title.id, title.text.clone())))
                    .collect();
                if !converted.is_empty() {
                    converted.sort_by_key(|entry| entry.0);
                    ui.separator();
                    egui::CollapsingHeader::new("Converted titles").show(ui, |ui| {
                        egui::ScrollArea::vertical().id_salt("converted-captions").max_height(130.0).show(ui, |ui| {
                            for (at, id, label) in converted {
                                if ui.button(format!("{}  {label}", at.timecode())).clicked() {
                                    self.seek(at);
                                    self.page = crate::Page::Edit;
                                    self.select_title(id, true);
                                }
                            }
                        });
                    });
                }
            });
        });
        egui::CentralPanel::default().frame(flat(BG0)).show(ctx, |ui| self.viewer(ui));
    }

    fn caption_controls(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let sources = self.speech_sources();
        let waiting = sources.iter().filter(|s| !s.3).count();
        let running = self.c.rx.is_some();
        let mut changed = false;

        if running {
            ui.horizontal(|ui| {
                if self.c.part <= 0.0 {
                    ui.spinner();
                }
                ui.label(&self.c.progress);
            });
            ui.add(egui::ProgressBar::new(self.c.part).show_percentage());
            if ui.button("Cancel").clicked() {
                self.c.cancel.store(true, Relaxed);
            }
        } else {
            ui.horizontal(|ui| {
                let label = if waiting > 0 || sources.is_empty() { "Make captions" } else { "Transcribe again" };
                let button = egui::Button::new(egui::RichText::new(label).color(Color32::WHITE)).fill(accent().linear_multiply(0.85)).min_size(Vec2::new(130.0, 28.0));
                if ui.add_enabled(!sources.is_empty(), button).on_disabled_hover_text("Put a clip with sound on the timeline first").clicked() {
                    self.start_transcribe(ctx, waiting == 0);
                }
                ui.label(egui::RichText::new(match (sources.len(), waiting) {
                    (0, _) => "Nothing with sound on the timeline".to_string(),
                    (n, 0) => format!("{n} file(s) transcribed"),
                    (n, w) => format!("{w} of {n} file(s) to listen to"),
                }).color(DIM));
            });
        }
        if let Some(note) = &self.c.note {
            ui.label(egui::RichText::new(note).color(DIM));
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            changed |= ui.checkbox(&mut self.project.captions.show, "Show on video").on_hover_text("Draw captions in the viewer and burn them into exports").changed();
            ui.add_space(10.0);
            ui.label(egui::RichText::new("Style").color(DIM));
            let mut style = self.project.captions.style;
            egui::ComboBox::from_id_salt("caption-style").selected_text(style.name()).width(90.0).show_ui(ui, |ui| {
                for s in CaptionStyle::ALL {
                    ui.selectable_value(&mut style, s, s.name());
                }
            });
            if style != self.project.captions.style {
                self.project.captions.style = style;
                changed = true;
            }
        });
        // What a caption does when nobody is talking: (name, hint, pauses it
        // stays through, how long it stays after the last word otherwise).
        const PAUSES: [(&str, &str, f64, f64); 4] = [
            ("Anton default", "Stays through pauses up to 3 seconds, otherwise goes half a second after the last word", 3.0, 0.5),
            ("Stay until the next line", "The caption stays up until the next one starts", 600.0, 0.5),
            ("Hide after 1 second of silence", "Goes away when nothing has been said for a second, and comes back with the next words", 1.0, 1.0),
            ("Hide when the voice stops", "Goes away right after the last word", 0.0, 0.15),
        ];
        ui.horizontal_wrapped(|ui| {
            ui.label("When the voice pauses:");
            let r = &mut self.project.captions.rules;
            for (name, hint, hold_gap, tail) in PAUSES {
                let on = r.hold_gap == hold_gap && r.tail == tail;
                if ui.selectable_label(on, name).on_hover_text(hint).clicked() && !on {
                    (r.hold_gap, r.tail) = (hold_gap, tail);
                    changed = true;
                }
            }
        });
        ui.collapsing("Line rules", |ui| {
            let r = &mut self.project.captions.rules;
            egui::Grid::new("rules").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
                ui.label("Most words on a line");
                changed |= ui.add(egui::Slider::new(&mut r.max_words, 1..=12)).changed();
                ui.end_row();
                ui.label("Fewest words on a line");
                changed |= ui.add(egui::Slider::new(&mut r.min_words, 1..=6)).changed();
                ui.end_row();
                ui.label("Most letters on a line");
                changed |= ui.add(egui::Slider::new(&mut r.max_chars, 8..=42)).changed();
                ui.end_row();
                ui.label("Pause that starts a new line");
                changed |= ui.add(egui::Slider::new(&mut r.break_pause, 0.2..=2.0).suffix(" s")).changed();
                ui.end_row();
                ui.label("Stay on screen through pauses up to");
                changed |= ui.add(egui::Slider::new(&mut r.hold_gap, 0.0..=6.0).suffix(" s")).changed();
                ui.end_row();
            });
            if ui.button("Back to the Anton Captions defaults").clicked() {
                *r = CaptionRules::default();
                changed = true;
            }
        });
        ui.horizontal(|ui| {
            let have = !self.c.lines.is_empty();
            if ui.add_enabled(have, egui::Button::new("Save SRT…")).on_hover_text("Subtitle file for YouTube: 42 letters a line, 2 lines").clicked() {
                self.save_subtitles("srt");
            }
            if ui.add_enabled(have, egui::Button::new("Save VTT…")).clicked() {
                self.save_subtitles("vtt");
            }
        });
        if changed {
            self.rev += 1;
            self.dirty = true;
        }
    }

    /// The caption lines as a list: click to jump there, double-click to retype.
    fn transcript(&mut self, ui: &mut egui::Ui) {
        if self.c.lines.is_empty() {
            ui.add_space(8.0);
            ui.label(egui::RichText::new("No captions yet.\n\n\"Make captions\" listens to the sound on the timeline and writes them for you. It runs on this PC; nothing is uploaded.").color(DIM));
            return;
        }
        let now = self.c.lines.iter().position(|l| self.playhead >= l.start && self.playhead < l.end);
        let (mut seek, mut commit, mut cancel) = (None, None, false);
        let mut cut_line: Option<(Time, Time)> = None;
        let follow = self.player.is_playing();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            for (i, line) in self.c.lines.iter().enumerate() {
                if let Some((n, text)) = &mut self.c.editing {
                    if *n == i {
                        let edit = ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                        if !edit.has_focus() && !edit.lost_focus() {
                            edit.request_focus();
                        }
                        if edit.lost_focus() {
                            if ui.input(|inp| inp.key_pressed(egui::Key::Escape)) {
                                cancel = true;
                            } else {
                                commit = Some((i, text.clone()));
                            }
                        }
                        continue;
                    }
                }
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::click());
                let p = ui.painter().with_clip_rect(rect);
                let on = now == Some(i);
                if on {
                    p.rect_filled(rect, 3.0, accent().linear_multiply(0.22));
                    p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(3.0, rect.height())), 0.0, accent());
                    if follow {
                        ui.scroll_to_rect(rect, None);
                    }
                } else if resp.hovered() {
                    p.rect_filled(rect, 3.0, Color32::from_white_alpha(10));
                }
                p.text(rect.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, line.start.timecode(), FontId::monospace(10.5), DIM);
                p.text(rect.left_center() + Vec2::new(78.0, 0.0), Align2::LEFT_CENTER, line.text(), FontId::proportional(13.0), if on { Color32::WHITE } else { TEXT });
                if resp.clicked() {
                    seek = Some(line.start);
                }
                if resp.double_clicked() {
                    self.c.editing = Some((i, line.text()));
                }
                let (l_start, l_end) = (line.start, line.end);
                resp.context_menu(|ui| {
                    if ui.button("Cut this line from video").clicked() {
                        cut_line = Some((l_start, l_end));
                        ui.close_menu();
                    }
                });
                resp.on_hover_text("Click to jump, double-click to edit, right-click to cut from video.");
            }
        });
        if let Some((a, b)) = cut_line {
            self.edit("Text-based cut", |t| {
                let _ = t.split_at(b);
                let _ = t.split_at(a);
                let mid = Time::from_secs((a.secs() + b.secs()) * 0.5);
                if let Some(span) = t.span_at(mid) {
                    t.remove(span.id).map(|_| ())
                } else {
                    Ok(())
                }
            });
        }
        if let Some(t) = seek {
            self.seek(t);
        }
        if cancel {
            self.c.editing = None;
        }
        if let Some((i, text)) = commit {
            self.c.editing = None;
            if let Some(line) = self.c.lines.get(i).cloned() {
                if line.text() != text.trim() {
                    match captions::retext(&mut self.project, &line, &text) {
                        Ok(()) => {
                            self.rev += 1;
                            self.dirty = true;
                            self.status = "Caption changed".into();
                        }
                        Err(why) => self.status = format!("Caption not changed: {why}"),
                    }
                }
            }
        }
    }
}
