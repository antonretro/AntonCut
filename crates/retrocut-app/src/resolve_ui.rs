//! File > Open DaVinci Resolve project…: pick one of the projects in
//! Resolve's local database, pick a timeline, and open it as a new
//! (unsaved) RetroCut project. The import report says what was matched,
//! what is drawn differently and what was left out.

use crate::App;
use eframe::egui;
use retrocut_core::{Project, Time};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

type Done = Result<(Project, String), String>;

#[derive(Default)]
pub struct State {
    open: bool,
    projects: Vec<(String, PathBuf)>,
    filter: String,
    chosen: Option<usize>,
    timelines: Vec<(String, i64)>,
    timeline: Option<String>,
    job: Option<Receiver<Done>>,
    /// The last import's report, shown until closed.
    report: Option<(String, String)>,
}

/// Folder for the import's black gap picture.
pub fn cache_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("APPDATA")).map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("RetroCut").join("import")
}

/// Imports a Resolve project (by name or Project.db path). Shared by the
/// window and the MCP tool. Returns the project and the report text.
pub fn import(project: &str, timeline: Option<&str>) -> Result<(Project, String), String> {
    let db = retrocut_import::find_project(project).map_err(|e| e.to_string())?;
    let probe = |p: &Path| crate::media_item(p.to_path_buf()).ok();
    let out = retrocut_import::import(&db, timeline, &probe, &cache_dir()).map_err(|e| e.to_string())?;
    Ok((out.project, out.report.text()))
}

impl App {
    pub(crate) fn open_resolve_dialog(&mut self) {
        self.ri.open = true;
        self.ri.projects = retrocut_import::list_projects();
        if self.ri.projects.is_empty() {
            self.status = "No DaVinci Resolve projects found in Resolve's local database on this PC.".into();
        }
    }

    pub(crate) fn resolve_windows(&mut self, ctx: &egui::Context) {
        self.collect_resolve(ctx);
        if self.ri.open {
            let mut open = true;
            egui::Window::new("Open DaVinci Resolve project").open(&mut open).default_size([460.0, 520.0]).collapsible(false).show(ctx, |ui| self.resolve_picker(ui, ctx));
            self.ri.open &= open;
        }
        if let Some((name, text)) = self.ri.report.clone() {
            let mut open = true;
            egui::Window::new(format!("Imported \"{name}\"")).open(&mut open).default_size([560.0, 420.0]).show(ctx, |ui| {
                ui.label("What came across from Resolve, and what didn't:");
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add(egui::TextEdit::multiline(&mut text.as_str()).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
                });
            });
            if !open {
                self.ri.report = None;
            }
        }
    }

    fn resolve_picker(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.ri.job.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Reading the project and checking its media…");
            });
            return;
        }
        ui.label("Your projects in Resolve's local database. They are only read, never changed.");
        ui.add(egui::TextEdit::singleline(&mut self.ri.filter).hint_text("Search projects"));
        let filter = self.ri.filter.to_lowercase();
        let mut pick = None;
        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            for (i, (name, _)) in self.ri.projects.iter().enumerate() {
                if !filter.is_empty() && !name.to_lowercase().contains(&filter) {
                    continue;
                }
                if ui.selectable_label(self.ri.chosen == Some(i), name).clicked() {
                    pick = Some(i);
                }
            }
        });
        if let Some(i) = pick {
            self.ri.chosen = Some(i);
            self.ri.timelines = retrocut_import::timelines(&self.ri.projects[i].1).unwrap_or_default();
            self.ri.timeline = self.ri.timelines.first().map(|t| t.0.clone());
        }
        let Some(i) = self.ri.chosen else { return };
        ui.separator();
        if self.ri.timelines.len() > 1 {
            egui::ComboBox::from_label("Timeline").selected_text(self.ri.timeline.clone().unwrap_or_default()).show_ui(ui, |ui| {
                for (name, items) in &self.ri.timelines {
                    ui.selectable_value(&mut self.ri.timeline, Some(name.clone()), format!("{name}  ({items} items)"));
                }
            });
        }
        if ui.button(format!("Open \"{}\"", self.ri.projects[i].0)).clicked() {
            let db = self.ri.projects[i].1.to_string_lossy().into_owned();
            let timeline = self.ri.timeline.clone();
            let (tx, rx) = channel();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                tx.send(import(&db, timeline.as_deref())).ok();
                ctx.request_repaint();
            });
            self.ri.job = Some(rx);
        }
    }

    fn collect_resolve(&mut self, _ctx: &egui::Context) {
        let Some(rx) = &self.ri.job else { return };
        let Ok(done) = rx.try_recv() else { return };
        self.ri.job = None;
        match done {
            Ok((project, report)) => {
                self.player.pause();
                let name = project.name.clone();
                self.project = project;
                self.reset_assets();
                self.rev += 1;
                self.history.clear();
                self.selected = None;
                self.lib_selected = None;
                self.playhead = Time::ZERO;
                self.path = None;
                self.x.forget_file();
                self.dirty = true;
                self.status = format!("Opened Resolve project \"{name}\". Save it to keep it as a RetroCut project.");
                self.ri.open = false;
                self.ri.report = Some((name, report));
            }
            Err(e) => self.status = format!("Could not open the Resolve project: {e}"),
        }
    }
}
