//! The Ideas tab: a board of video and Shorts ideas, from first thought to
//! published. An idea becomes a project with one click ("Start"), and once
//! it is out, its links say which platforms it is on and which it isn't.
//!
//! The board belongs to the app, not to one project: it is kept in
//! `ideas.json` next to the settings.

use crate::settings::Settings;
use crate::{App, Page, accent, BG0, BG1, BG2, DIM, TEXT};
use eframe::egui::{self, Color32};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Where a video can be published. An idea's links are keyed by these.
pub const PLATFORMS: [&str; 4] = ["YouTube", "TikTok", "Instagram", "X"];

/// How far along an idea is. The columns of the board, left to right.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stage {
    #[default]
    Idea,
    Writing,
    Recording,
    Editing,
    Published,
}

impl Stage {
    pub const ALL: [Stage; 5] = [Stage::Idea, Stage::Writing, Stage::Recording, Stage::Editing, Stage::Published];

    pub fn name(self) -> &'static str {
        match self {
            Stage::Idea => "Ideas",
            Stage::Writing => "Writing",
            Stage::Recording => "Recording",
            Stage::Editing => "Editing",
            Stage::Published => "Published",
        }
    }

    /// The column `by` places along (-1 = back, 1 = on), stopping at the ends.
    pub fn moved(self, by: i32) -> Stage {
        let at = Stage::ALL.iter().position(|s| *s == self).unwrap_or(0) as i32;
        Stage::ALL[(at + by).clamp(0, Stage::ALL.len() as i32 - 1) as usize]
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Idea {
    pub id: u64,
    pub title: String,
    pub notes: String,
    /// A Short (9:16), not a full video.
    pub short: bool,
    pub stage: Stage,
    /// Platform name -> where the finished video is.
    pub links: BTreeMap<String, String>,
    /// The name of the project started from this idea.
    pub project: Option<String>,
    /// The day it is to come out, "YYYY-MM-DD" ("" = not on the calendar).
    pub due: String,
    /// About how many hours of work it is.
    pub hours: f32,
    /// What to do, in order, ticked off as it is done.
    pub steps: Vec<Step>,
    /// The thumbnail picture (made in Photoshop or anywhere), "" for none.
    pub thumb: String,
    /// The project file, for the calendar's Go buttons ("" = not linked).
    pub path: String,
    /// The video's length in seconds, last time its project was open (0 = unknown).
    pub secs: f64,
}

/// One thing to do for a video.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    pub text: String,
    pub done: bool,
}

/// The usual steps for a video or a Short, with rough hours.
pub fn usual_steps(short: bool) -> (Vec<Step>, f32) {
    let list: &[&str] = if short {
        &["Pick the moment", "Cut it 9:16 with captions", "Upload"]
    } else {
        &["Script: AI draft, then fix it", "Footage", "Voice with the Prompter", "Edit in AntonCut", "Thumbnail and title", "Upload"]
    };
    (list.iter().map(|t| Step { text: t.to_string(), done: false }).collect(), if short { 0.5 } else { 6.0 })
}

impl Idea {
    /// The platforms this video has a link for, and the ones it doesn't.
    pub fn platforms(&self) -> (Vec<&'static str>, Vec<&'static str>) {
        PLATFORMS.iter().partition(|p| self.links.get(**p).is_some_and(|l| !l.trim().is_empty()))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Board {
    pub ideas: Vec<Idea>,
    next_id: u64,
}

impl Board {
    pub(crate) fn file() -> PathBuf {
        Settings::file().with_file_name("ideas.json")
    }

    pub fn load() -> Board {
        std::fs::read_to_string(Self::file()).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }

    /// When ideas.json last changed.
    pub(crate) fn modified() -> Option<std::time::SystemTime> {
        std::fs::metadata(Self::file()).and_then(|m| m.modified()).ok()
    }

    pub fn save(&self) {
        let file = Self::file();
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).ok();
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            std::fs::write(file, json).ok();
        }
    }

    /// Add an idea to the first column. Nothing is added for an empty title.
    pub fn add(&mut self, title: &str, short: bool) -> Option<u64> {
        let title = title.trim();
        if title.is_empty() {
            return None;
        }
        self.next_id += 1;
        self.ideas.push(Idea { id: self.next_id, title: title.into(), short, ..Default::default() });
        Some(self.next_id)
    }

    pub(crate) fn get(&mut self, id: u64) -> Option<&mut Idea> {
        self.ideas.iter_mut().find(|i| i.id == id)
    }

    /// A video with a link is out: it belongs in Published.
    pub(crate) fn settle(&mut self) {
        for idea in &mut self.ideas {
            if !idea.platforms().0.is_empty() {
                idea.stage = Stage::Published;
            }
        }
    }
}

pub struct State {
    pub(crate) board: Board,
    /// When ideas.json was last read or written here (the AI tools change it too).
    stamp: Option<std::time::SystemTime>,
    /// The video picked on the Calendar (else the next one due).
    pub(crate) focus: Option<u64>,
    /// The month the Calendar shows, as months since year 0 (None = this month).
    pub(crate) month: Option<i64>,
    pub(crate) new_due: String,
    /// The card the calendar shows big (a picture or project dropped on the
    /// Calendar goes to it).
    pub(crate) shown: Option<u64>,
    /// Thumbnail pictures, loaded off the main thread.
    pub(crate) thumbs: std::collections::HashMap<String, Option<eframe::egui::TextureHandle>>,
    pub(crate) thumb_tx: std::sync::mpsc::Sender<(String, Option<(u32, u32, Vec<u8>)>)>,
    pub(crate) thumb_rx: std::sync::mpsc::Receiver<(String, Option<(u32, u32, Vec<u8>)>)>,
    pub(crate) new_title: String,
    pub(crate) new_short: bool,
    /// The card opened for editing.
    open: Option<u64>,
    /// The card whose Delete was pressed once; a second press deletes it.
    deleting: Option<u64>,
}

impl State {
    /// Reads ideas.json again if something else (the AI tools) changed it.
    pub(crate) fn fresh(&mut self) {
        let now = Board::modified();
        if now != self.stamp {
            self.board = Board::load();
            self.stamp = now;
        }
    }

    /// Saves the board and notes the file's new time.
    pub(crate) fn save(&mut self) {
        self.board.save();
        self.stamp = Board::modified();
    }
}

impl Default for State {
    fn default() -> Self {
        let (thumb_tx, thumb_rx) = std::sync::mpsc::channel();
        State { board: Board::load(), stamp: Board::modified(), focus: None, month: None, new_due: String::new(), shown: None, thumbs: Default::default(), thumb_tx, thumb_rx, new_title: String::new(), new_short: false, open: None, deleting: None }
    }
}

/// What a click on the board asks for; done after the board is drawn.
enum Act {
    Move(u64, i32),
    Toggle(u64),
    Start(u64),
    Open(String),
    Delete(u64),
    AskDelete(u64),
    Changed,
}

impl App {
    /// Make a project from an idea: its title is the project's name and its
    /// notes start the script.
    pub(crate) fn start_idea(&mut self, id: u64) {
        let Some(idea) = self.h.ideas.board.get(id).cloned() else { return };
        // Whatever was open is saved first.
        self.save_now();
        self.new_project();
        let format = if idea.short { "Shorts 9:16" } else { "YouTube 16:9" };
        if let Some(i) = self.project.formats.iter().position(|f| f.name == format) {
            self.project.active_format = i;
        }
        self.project.name = idea.title.clone();
        self.project.script = if idea.notes.trim().is_empty() { format!("# {}\n\n", idea.title) } else { format!("# {}\n\n[IDEA: {}]\n\n", idea.title, idea.notes.trim()) };
        self.dirty = true;
        self.page = Page::Script;
        self.status = format!("Started \"{}\". Write the script here, then record it.", idea.title);
        if let Some(card) = self.h.ideas.board.get(id) {
            card.project = Some(idea.title);
            if card.stage == Stage::Idea {
                card.stage = Stage::Writing;
            }
        }
        self.h.ideas.save();
    }

    /// Open the project that was started from an idea, if it can be found
    /// among the recent projects.
    pub(crate) fn open_idea_project(&mut self, name: &str) {
        let found = self.x.settings.recent.iter().find(|p| p.file_stem().is_some_and(|s| s.to_string_lossy() == name)).cloned();
        match found {
            Some(path) => {
                self.save_now();
                self.open(path);
                self.page = Page::Script;
            }
            None => self.status = format!("Could not find the project \"{name}\" among the recent projects. Open it from File > Open."),
        }
    }

    pub(crate) fn ideas_page(&mut self, ctx: &egui::Context) {
        self.h.ideas.fresh();
        let mut acts: Vec<Act> = Vec::new();
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG0).inner_margin(16.0)).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Ideas").size(18.0).strong().color(Color32::WHITE));
                ui.add_space(12.0);
                let field = ui.add(egui::TextEdit::singleline(&mut self.h.ideas.new_title).hint_text("A new video idea…").desired_width(360.0));
                ui.selectable_value(&mut self.h.ideas.new_short, false, "Video");
                ui.selectable_value(&mut self.h.ideas.new_short, true, "Short");
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("Add").clicked() || enter {
                    let (title, short) = (self.h.ideas.new_title.clone(), self.h.ideas.new_short);
                    if self.h.ideas.board.add(&title, short).is_some() {
                        self.h.ideas.new_title.clear();
                        acts.push(Act::Changed);
                    }
                }
            });
            ui.label(egui::RichText::new("From first thought to published. \"Start\" makes a project from an idea and takes you to its script.").small().color(DIM));
            ui.add_space(10.0);
            let (open, deleting) = (self.h.ideas.open, self.h.ideas.deleting);
            let board = &mut self.h.ideas.board;
            ui.columns(Stage::ALL.len(), |cols| {
                for (col, stage) in cols.iter_mut().zip(Stage::ALL) {
                    let count = board.ideas.iter().filter(|i| i.stage == stage).count();
                    egui::Frame::new().fill(BG2).inner_margin(egui::Margin::symmetric(8, 5)).show(col, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(egui::RichText::new(format!("{}  ·  {count}", stage.name())).strong().color(if stage == Stage::Published { Color32::from_rgb(110, 210, 120) } else { TEXT }));
                    });
                    egui::ScrollArea::vertical().id_salt(stage.name()).auto_shrink(false).show(col, |ui| {
                        if board.ideas.is_empty() && stage == Stage::ALL[0] {
                            crate::theme::empty_hint(ui, "No ideas yet. Type one above and press Add.");
                        }
                        for idea in board.ideas.iter_mut().filter(|i| i.stage == stage) {
                            ui.add_space(6.0);
                            egui::Frame::new().fill(BG1).corner_radius(4).inner_margin(8.0).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                card(ui, idea, open == Some(idea.id), deleting == Some(idea.id), &mut acts);
                            });
                        }
                    });
                }
            });
        });
        for act in acts {
            let ideas = &mut self.h.ideas;
            match act {
                Act::Move(id, by) => {
                    if let Some(idea) = ideas.board.get(id) {
                        idea.stage = idea.stage.moved(by);
                    }
                }
                Act::Toggle(id) => ideas.open = if ideas.open == Some(id) { None } else { Some(id) },
                Act::AskDelete(id) => ideas.deleting = Some(id),
                Act::Delete(id) => {
                    ideas.board.ideas.retain(|i| i.id != id);
                    ideas.deleting = None;
                }
                Act::Start(id) => {
                    self.start_idea(id);
                    continue;
                }
                Act::Open(name) => {
                    self.open_idea_project(&name);
                    continue;
                }
                Act::Changed => {}
            }
            self.h.ideas.board.settle();
            self.h.ideas.save();
        }
    }
}

/// One card on the board.
fn card(ui: &mut egui::Ui, idea: &mut Idea, open: bool, deleting: bool, acts: &mut Vec<Act>) {
    let id = idea.id;
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(if idea.short { "SHORT" } else { "VIDEO" }).small().color(accent()));
        if ui.link(egui::RichText::new(&idea.title).strong().color(Color32::WHITE)).on_hover_text("Click to edit the notes and links").clicked() {
            acts.push(Act::Toggle(id));
        }
    });
    if idea.stage == Stage::Published {
        let (on, not_on) = idea.platforms();
        if !on.is_empty() {
            ui.label(egui::RichText::new(format!("✔ On {}", on.join(", "))).small().color(Color32::from_rgb(110, 210, 120)));
        }
        if !not_on.is_empty() {
            ui.label(egui::RichText::new(format!("Not on {}", not_on.join(", "))).small().color(Color32::from_rgb(240, 190, 70)));
        }
    } else if !open && !idea.notes.trim().is_empty() {
        ui.add(egui::Label::new(egui::RichText::new(idea.notes.trim()).small().color(DIM)).truncate());
    }
    if open {
        let mut changed = ui.add(egui::TextEdit::singleline(&mut idea.title).desired_width(f32::INFINITY)).changed();
        changed |= ui.add(egui::TextEdit::multiline(&mut idea.notes).hint_text("What is it about?").desired_rows(3).desired_width(f32::INFINITY)).changed();
        ui.horizontal(|ui| {
            changed |= ui.selectable_value(&mut idea.short, false, "Video").changed();
            changed |= ui.selectable_value(&mut idea.short, true, "Short").changed();
        });
        ui.label(egui::RichText::new("Where it's published (paste the link):").small().color(DIM));
        for platform in PLATFORMS {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(format!("{platform:<10}")).small().monospace().color(TEXT));
                let link = idea.links.entry(platform.to_string()).or_default();
                // A link is saved when you leave the box, so half a link doesn't publish it.
                let field = ui.add(egui::TextEdit::singleline(link).hint_text("https://…").desired_width(f32::INFINITY));
                changed |= field.lost_focus() && field.changed() || field.lost_focus();
            });
        }
        if changed {
            acts.push(Act::Changed);
        }
    }
    ui.horizontal(|ui| {
        if ui.small_button("◀").on_hover_text("Move back a column").clicked() {
            acts.push(Act::Move(id, -1));
        }
        if ui.small_button("▶").on_hover_text("Move on a column").clicked() {
            acts.push(Act::Move(id, 1));
        }
        match &idea.project {
            Some(name) => {
                if ui.small_button("Open").on_hover_text("Open this video's project").clicked() {
                    acts.push(Act::Open(name.clone()));
                }
            }
            None => {
                if ui.small_button("Start").on_hover_text("Make a project from this idea and go to its script").clicked() {
                    acts.push(Act::Start(id));
                }
            }
        }
        if open {
            let label = if deleting { "Really delete?" } else { "Delete" };
            if ui.small_button(label).clicked() {
                acts.push(if deleting { Act::Delete(id) } else { Act::AskDelete(id) });
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ideas_move_along_the_board_and_stop_at_the_ends() {
        assert_eq!(Stage::Idea.moved(1), Stage::Writing);
        assert_eq!(Stage::Idea.moved(-1), Stage::Idea);
        assert_eq!(Stage::Editing.moved(1), Stage::Published);
        assert_eq!(Stage::Published.moved(1), Stage::Published);
        assert_eq!(Stage::Published.moved(-1), Stage::Editing);
    }

    #[test]
    fn a_link_publishes_an_idea_and_shows_where_it_is_missing() {
        let mut board = Board::default();
        assert_eq!(board.add("   ", false), None);
        let id = board.add(" Is the Switch Lite still good in 2026 ", false).unwrap();
        let short = board.add("Wii Points Cards", true).unwrap();
        assert_ne!(id, short);
        assert_eq!(board.ideas[0].title, "Is the Switch Lite still good in 2026");
        assert!(board.ideas[1].short && board.ideas[1].stage == Stage::Idea);

        board.get(id).unwrap().links.insert("YouTube".into(), "https://youtu.be/x".into());
        board.get(id).unwrap().links.insert("TikTok".into(), "  ".into());
        board.settle();
        let idea = &board.ideas[0];
        assert_eq!(idea.stage, Stage::Published);
        assert_eq!(idea.platforms(), (vec!["YouTube"], vec!["TikTok", "Instagram", "X"]));
        // An idea with no link stays where it is.
        assert_eq!(board.ideas[1].stage, Stage::Idea);
    }

    #[test]
    fn the_board_survives_saving_and_older_files() {
        let mut board = Board::default();
        board.add("Top 10 Switch games 2026", false);
        let json = serde_json::to_string(&board).unwrap();
        assert_eq!(serde_json::from_str::<Board>(&json).unwrap(), board);
        // A file from before a field existed still opens.
        let old: Board = serde_json::from_str(r#"{"ideas":[{"id":1,"title":"Old"}]}"#).unwrap();
        assert_eq!(old.ideas[0].stage, Stage::Idea);
    }
}
