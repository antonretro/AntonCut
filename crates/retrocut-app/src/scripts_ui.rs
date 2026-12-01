//! The Scripts tab on the Edit page (beside Media and Effects): one-click
//! routines that each do a few set edits to the whole video. Nothing has to
//! be selected first. Each run is one undo step.
//!
//! Built-in scripts live in `retrocut_core::scripts`; your own (pasted from
//! ChatGPT or Claude, or written by hand) in `user_scripts`. The AI tools
//! run the same ones (`run_script` in `mcp.rs`).

use crate::theme::{accent, BG2, DIM, LINE, OK, TEXT, WARN};
use crate::user_scripts::{self, UserScript};
use crate::App;
use eframe::egui::{self, Align2, FontId, Rect, Sense, Stroke, StrokeKind, Vec2};
use retrocut_core::scripts::BUILT_IN;

#[derive(Default)]
pub struct State {
    /// Your saved scripts, read when the tab first opens and after a change.
    mine: Option<Vec<UserScript>>,
    /// The "New script" window: open, its text, and what was wrong with it.
    pasting: bool,
    text: String,
    error: String,
    /// A script whose Delete was clicked once (click again to delete).
    confirm_delete: Option<String>,
    /// What the last run did, shown under its card until something else runs.
    last: Option<LastRun>,
}

/// What a script run did, in its own words.
struct LastRun {
    /// The id or name it was run by (to find its card).
    name: String,
    /// Its undo step's name (to offer Undo while it is still the newest).
    title: String,
    lines: Vec<String>,
    /// How many places on the timeline it changed.
    places: usize,
}

/// What a card's buttons asked for.
enum Ask {
    Run(String),
    Delete(String),
}

impl App {
    pub(crate) fn scripts_browser(&mut self, ui: &mut egui::Ui) {
        if self.scripts.mine.is_none() {
            self.scripts.mine = Some(user_scripts::load_all());
        }
        let width = ui.available_width();
        let mut ask = None;
        let mut undo = false;
        egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
            ui.set_max_width(width - 16.0);
            ui.add(egui::Label::new(egui::RichText::new("One click does a few edits to the whole video for you. Ctrl+Z takes it all back.").color(DIM).small()).wrap());
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if ui.add(egui::Button::new(egui::RichText::new("+  New script").color(TEXT)).corner_radius(4.0)).on_hover_text("Paste a script from ChatGPT, Claude or a file").clicked() {
                    self.scripts.pasting = true;
                    self.scripts.error.clear();
                }
                if ui.add(egui::Button::new(egui::RichText::new("Copy instructions for an AI").color(TEXT)).corner_radius(4.0)).on_hover_text("Copies a message for ChatGPT or Claude: paste it there, add what you want, and paste its reply into New script").clicked() {
                    ui.ctx().copy_text(user_scripts::ai_instructions());
                    self.status = "Copied. Paste it into ChatGPT or Claude, say what you want, then paste the reply into New script.".into();
                }
            });
            ui.add_space(8.0);
            // Room for the scroll bar beside the cards.
            let card_w = (width - 16.0 - 14.0).max(120.0);
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(width - 16.0);
                for s in BUILT_IN {
                    let steps: Vec<String> = s.steps.iter().map(|x| x.to_string()).collect();
                    if card(ui, card_w, s.name, s.about, &steps, s.id == "intro_fade", None).0 {
                        ask = Some(Ask::Run(s.id.to_string()));
                    }
                    if self.what_it_did(ui, card_w, s.id) {
                        undo = true;
                    }
                    ui.add_space(8.0);
                }
                ui.add_space(4.0);
                ui.label(egui::RichText::new("Your scripts").color(TEXT).strong());
                ui.add_space(4.0);
                let mine = self.scripts.mine.clone().unwrap_or_default();
                if mine.is_empty() {
                    ui.add(egui::Label::new(egui::RichText::new("None yet. Click New script, or ask an AI to write one with Copy instructions.").color(DIM).small()).wrap());
                }
                for s in &mine {
                    let steps: Vec<String> = s.steps.iter().map(user_scripts::describe).collect();
                    let confirm = self.scripts.confirm_delete.as_deref() == Some(s.name.as_str());
                    let (run, delete) = card(ui, card_w, &s.name, &s.about, &steps, false, Some(confirm));
                    if run {
                        ask = Some(Ask::Run(s.name.clone()));
                    } else if delete {
                        ask = Some(Ask::Delete(s.name.clone()));
                    }
                    if self.what_it_did(ui, card_w, &s.name) {
                        undo = true;
                    }
                    ui.add_space(8.0);
                }
                if ui.link(egui::RichText::new("Open the scripts folder").small()).on_hover_text("Your scripts are small .json files you can change by hand").clicked() {
                    let dir = user_scripts::folder();
                    std::fs::create_dir_all(&dir).ok();
                    std::process::Command::new("explorer").arg(&dir).spawn().ok();
                }
            });
        });
        if undo {
            self.undo();
            self.scripts.last = None;
        }
        match ask {
            Some(Ask::Run(name)) => {
                self.scripts.confirm_delete = None;
                self.run_script(&name);
            }
            Some(Ask::Delete(name)) if self.scripts.confirm_delete.as_deref() == Some(name.as_str()) => {
                self.scripts.confirm_delete = None;
                self.status = match user_scripts::remove(&name) {
                    Ok(()) => format!("Deleted \"{name}\" (kept in the scripts folder's \"deleted\" folder)."),
                    Err(e) => format!("Couldn't delete \"{name}\": {e}"),
                };
                self.scripts.mine = None;
            }
            Some(Ask::Delete(name)) => self.scripts.confirm_delete = Some(name),
            None => {}
        }
        self.new_script_window(ui.ctx());
    }

    /// Paste a script and save it.
    fn new_script_window(&mut self, ctx: &egui::Context) {
        if !self.scripts.pasting {
            return;
        }
        let mut open = true;
        let mut save = false;
        egui::Window::new("New script").open(&mut open).collapsible(false).default_width(460.0).show(ctx, |ui| {
            ui.add(egui::Label::new(egui::RichText::new("Paste a script here: the reply from ChatGPT or Claude is fine, AntonCut reads the part in { }.").color(DIM).small()).wrap());
            ui.add_space(4.0);
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut self.scripts.text).code_editor().desired_rows(12).desired_width(f32::INFINITY).hint_text("{ \"name\": \"...\", \"about\": \"...\", \"steps\": [ ... ] }"));
            });
            if !self.scripts.error.is_empty() {
                ui.add(egui::Label::new(egui::RichText::new(&self.scripts.error).color(WARN).small()).wrap());
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                save = ui.add(egui::Button::new(egui::RichText::new("Save script").color(egui::Color32::WHITE)).fill(accent()).corner_radius(4.0)).clicked();
                if ui.button("Copy instructions for an AI").clicked() {
                    ui.ctx().copy_text(user_scripts::ai_instructions());
                    self.scripts.error = "Copied. Paste it into ChatGPT or Claude and say what you want the script to do.".into();
                }
            });
        });
        if save {
            match user_scripts::parse(&self.scripts.text) {
                Ok(s) => {
                    let replacing = self.scripts.mine.as_ref().is_some_and(|m| m.iter().any(|x| x.name.eq_ignore_ascii_case(&s.name)));
                    match user_scripts::save(&s) {
                        Ok(_) => {
                            self.status = format!("{} \"{}\". It's in Your scripts.", if replacing { "Updated" } else { "Saved" }, s.name);
                            self.scripts = State::default();
                            return;
                        }
                        Err(e) => self.scripts.error = format!("Couldn't save: {e}"),
                    }
                }
                Err(e) => self.scripts.error = e,
            }
        }
        if !open {
            self.scripts.pasting = false;
        }
    }

    /// Under a card that was just run: what it did, line by line, and Undo
    /// while it is still the newest thing to undo. Returns Undo clicked.
    fn what_it_did(&mut self, ui: &mut egui::Ui, width: f32, name: &str) -> bool {
        let Some(last) = self.scripts.last.as_ref().filter(|l| l.name == name) else { return false };
        let can_undo = self.history.undo_name() == Some(last.title.as_str());
        let mut undo = false;
        ui.add_space(2.0);
        egui::Frame::new().fill(OK.gamma_multiply(0.08)).stroke(Stroke::new(1.0_f32, OK.gamma_multiply(0.5))).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
            ui.set_width(width - 18.0);
            ui.horizontal(|ui| {
                let places = match last.places {
                    0 => "Done".to_string(),
                    1 => "Done: 1 change on the timeline".to_string(),
                    n => format!("Done: {n} changes on the timeline"),
                };
                ui.label(egui::RichText::new(places).color(OK).small().strong());
                if can_undo {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        undo = ui.small_button("Undo").on_hover_text("Take back everything this script did (Ctrl+Z)").clicked();
                    });
                }
            });
            for line in &last.lines {
                ui.add(egui::Label::new(egui::RichText::new(format!("\u{E182}  {line}")).color(TEXT).small()).wrap());
            }
        });
        undo
    }

    /// Run a script (built-in id or your script's name) on the open
    /// project, as one undo step. If a step fails, nothing is changed.
    pub(crate) fn run_script(&mut self, name: &str) {
        self.stop_playback();
        let before = self.project.clone();
        let known = self.project.media.len();
        let mut selected = self.selection();
        selected.extend(self.ti.selected);
        let picked = user_scripts::Picked { selected, playhead: self.playhead };
        match user_scripts::run_on(&mut self.project, name, &picked) {
            Ok(lines) => {
                let what = retrocut_core::scripts::info(name).map_or(name, |i| i.name).to_string();
                let targets = crate::ai_fx::script_changes(&before, &self.project);
                self.history.record_named(before.timeline, &what);
                self.rev += 1;
                self.dirty = true;
                let ids: Vec<_> = self.project.media[known.min(self.project.media.len())..].iter().map(|m| m.id).collect();
                for id in ids {
                    self.queue_assets(id);
                }
                // Show it happening: the timeline scrolls to each change and
                // it lights up, as the AI's edits do (AI edit effects setting).
                let show = self.x.settings.ai_effects < 2;
                let places = targets.iter().filter(|t| **t != crate::ai_fx::Target::Whole).count();
                self.inst.ai.script_ran(&what, targets, show);
                self.scripts.last = Some(LastRun { name: name.to_string(), title: what, lines: lines.clone(), places });
                self.status = lines.join(". ");
            }
            Err(e) => {
                self.project = before;
                self.status = e;
            }
        }
    }
}

/// One script as a card: name, what it does, its steps, Run (and Delete
/// for your own). Returns (Run clicked, Delete clicked).
fn card(ui: &mut egui::Ui, width: f32, name: &str, about: &str, steps: &[String], intro_picture: bool, delete: Option<bool>) -> (bool, bool) {
    let (mut run, mut del) = (false, false);
    egui::Frame::new().fill(BG2).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| {
        // A set width: filling what is available makes the panel creep wider each frame.
        ui.set_width(width - 22.0);
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(egui::RichText::new(name).size(14.0).color(TEXT).strong()).truncate());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let b = egui::Button::new(egui::RichText::new("▶  Run").color(egui::Color32::WHITE)).fill(accent()).corner_radius(4.0).min_size(Vec2::new(64.0, 24.0));
                run = ui.add(b).on_hover_text(steps.join("\n")).clicked();
                if let Some(confirm) = delete {
                    let text = if confirm { egui::RichText::new("Delete?").color(WARN) } else { egui::RichText::new("🗑").color(DIM) };
                    del = ui.add(egui::Button::new(text).frame(false)).on_hover_text(if confirm { "Click again to delete this script" } else { "Delete this script" }).clicked();
                }
            });
        });
        if !about.is_empty() {
            ui.add_space(2.0);
            ui.add(egui::Label::new(egui::RichText::new(about).color(DIM).small()).wrap());
        }
        if intro_picture {
            ui.add_space(6.0);
            intro_fade_picture(ui);
        }
        ui.add_space(4.0);
        for step in steps {
            ui.add(egui::Label::new(egui::RichText::new(format!("•  {step}")).color(DIM).small()).wrap());
        }
    });
    (run, del)
}

/// A tiny timeline of the intro: black, then the picture fading in; the
/// music starting halfway through the black; the voice after it.
fn intro_fade_picture(ui: &mut egui::Ui) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 54.0), Sense::hover());
    let p = ui.painter_at(rect);
    // 0..1.5 s across the card.
    let x = |secs: f32| rect.left() + rect.width() * secs / 1.5;
    let row = |i: f32| Rect::from_min_max(egui::pos2(rect.left(), rect.top() + i * 18.0), egui::pos2(rect.right(), rect.top() + i * 18.0 + 15.0));
    let font = FontId::proportional(10.0);
    // Picture: black, a fade, then the picture.
    let r = row(0.0);
    p.rect_filled(Rect::from_min_max(r.min, egui::pos2(x(0.5), r.bottom())), 3.0, egui::Color32::BLACK);
    let steps = 12;
    for i in 0..steps {
        let a = (i as f32 + 0.5) / steps as f32;
        let (x0, x1) = (x(0.38 * i as f32 / steps as f32), x(0.38 * (i + 1) as f32 / steps as f32));
        p.rect_filled(Rect::from_min_max(egui::pos2(x0, r.top() + 2.0), egui::pos2(x1, r.bottom() - 2.0)), 0.0, accent().gamma_multiply(a * 0.9));
    }
    p.rect_filled(Rect::from_min_max(egui::pos2(x(0.38), r.top() + 2.0), egui::pos2(x(0.5), r.bottom() - 2.0)), 0.0, accent().gamma_multiply(0.9));
    p.rect_filled(Rect::from_min_max(egui::pos2(x(0.5), r.top()), r.max), 3.0, accent().gamma_multiply(0.9));
    p.text(egui::pos2(x(0.5) + 4.0, r.center().y), Align2::LEFT_CENTER, "picture", font.clone(), egui::Color32::WHITE);
    p.text(egui::pos2(r.left() + 3.0, r.center().y), Align2::LEFT_CENTER, "black", font.clone(), DIM);
    // Music from 0.25 s, voice from 0.5 s.
    for (i, at, name, colour) in [(1.0, 0.25, "music  0.25 s", OK), (2.0, 0.5, "voice  0.5 s", WARN)] {
        let r = row(i);
        let bar = Rect::from_min_max(egui::pos2(x(at), r.top()), r.max);
        p.rect_filled(bar, 3.0, colour.gamma_multiply(0.35));
        p.rect_stroke(bar, 3.0, Stroke::new(1.0_f32, colour.gamma_multiply(0.8)), StrokeKind::Inside);
        p.text(egui::pos2(bar.left() + 4.0, r.center().y), Align2::LEFT_CENTER, name, font.clone(), TEXT);
    }
}
