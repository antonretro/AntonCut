//! Saved sponsors (Timeline > Sponsor block, or the command search): a
//! sponsor is saved once (name, read, logo, link, description line, lower
//! third) and put into any video as a section of its own with a chapter
//! marker, at the section edge nearest the playhead. See
//! `retrocut_core::sponsor`.
//!
//! Saved in `sponsors.json` beside the settings, read fresh each time, so the
//! AI tools and every window see the same list.

use crate::{accent, App, BG2, DIM, TEXT};
use eframe::egui::{self, Color32, Vec2};
use retrocut_core::sponsor::{Parts, Sponsor};
use retrocut_core::Project;
use std::path::PathBuf;

fn file() -> PathBuf {
    crate::settings::Settings::file().with_file_name("sponsors.json")
}

pub(crate) fn load() -> Vec<Sponsor> {
    std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub(crate) fn save(list: &[Sponsor]) -> Result<(), String> {
    if crate::settings::is_read_only() {
        return Ok(());
    }
    let f = file();
    if let Some(dir) = f.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&f, serde_json::to_string_pretty(list).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// A saved sponsor by name (any case).
pub(crate) fn find(name: &str) -> Option<Sponsor> {
    load().into_iter().find(|s| s.name.trim().eq_ignore_ascii_case(name.trim()))
}

/// The media the block needs, added to the project: a placeholder slot and
/// the logo (reused when the project has it already).
pub(crate) fn parts(p: &mut Project, s: &Sponsor) -> Result<Parts, String> {
    let f = p.format().clone();
    let fps = f.fps_num.max(1) as f64 / f.fps_den.max(1) as f64;
    let bg = crate::backgrounds_ui::from_kind("colour", Some("#17171B"), None).ok_or("no placeholder background")?;
    let slot_media = p.add_media(crate::backgrounds_ui::media_item(bg, (f.width, f.height), fps));
    let logo_media = match s.logo.as_ref().filter(|l| l.is_file()) {
        Some(path) => match p.media.iter().find(|m| &m.path == path) {
            Some(m) => Some(m.id),
            None => Some(p.add_media(crate::media_item(path.clone()).map_err(|(_, e)| format!("the logo could not be read: {e}"))?)),
        },
        None => None,
    };
    let lower_look = retrocut_core::titles::preset("clean_pill_card").or_else(|| retrocut_core::titles::preset("lower")).map(|(_, l)| l).unwrap_or_default();
    Ok(Parts { slot_media, logo_media, lower_look })
}

/// After the block is in: its read in the script before the next section's
/// heading, and the link and line in the upload text if they were empty.
pub(crate) fn after(p: &mut Project, s: &Sponsor, next_section: Option<&str>) {
    p.script = s.into_script(&p.script, next_section);
    if p.upload.sponsor_link.trim().is_empty() {
        p.upload.sponsor_link = s.link.trim().to_string();
    }
    if p.upload.sponsor_line.trim().is_empty() {
        p.upload.sponsor_line = s.line.trim().to_string();
    }
}

/// The name of the section that starts at storyline index `i`.
pub(crate) fn section_at(p: &Project, i: usize) -> Option<String> {
    p.timeline.groups_in_order().into_iter().find(|(_, g)| g.first == i).map(|(g, _)| g.name.clone())
}

#[derive(Default)]
pub(crate) struct State {
    pub open: bool,
    list: Vec<Sponsor>,
    /// The sponsor being edited: its place in the list (None: a new one) and the copy.
    editing: Option<(Option<usize>, Sponsor)>,
    error: Option<String>,
}

impl App {
    pub(crate) fn open_sponsors(&mut self) {
        self.sponsor = State { open: true, list: load(), ..Default::default() };
        if self.sponsor.list.is_empty() {
            self.sponsor.editing = Some((None, Sponsor::default()));
        }
    }

    /// Put a saved sponsor's block in at the section edge nearest the playhead.
    pub(crate) fn put_sponsor_in(&mut self, s: &Sponsor) {
        let parts = match parts(&mut self.project, s) {
            Ok(p) => p,
            Err(e) => {
                self.status = format!("Couldn't add the sponsor: {e}");
                return;
            }
        };
        let index = self.project.timeline.sponsor_index(self.playhead);
        let next = section_at(&self.project, index);
        if let Some(made) = self.edit(&format!("Added the {} sponsor block", s.name.trim()), |t| t.insert_sponsor(index, s, &parts)) {
            after(&mut self.project, s, next.as_deref());
            self.dirty = true;
            self.playhead = made.start;
            self.status = format!(
                "Added \"{}\" at {} ({:.0} s, from its read). Its read is in the script; record it, then Fit to voice.",
                s.section_name(),
                made.start.timecode(),
                made.len.secs()
            );
        }
    }

    pub(crate) fn sponsors_window(&mut self, ctx: &egui::Context) {
        if !self.sponsor.open {
            return;
        }
        let mut open = true;
        let mut put: Option<Sponsor> = None;
        egui::Window::new("Sponsors").open(&mut open).collapsible(false).resizable(false).default_width(460.0).show(ctx, |ui| {
            ui.set_width(460.0);
            if let Some((at, s)) = self.sponsor.editing.as_mut() {
                let w = ui.available_width();
                let hint = |t: &str| egui::RichText::new(t.to_string()).color(DIM);
                crate::theme::sub_heading(ui, "Name");
                ui.add(egui::TextEdit::singleline(&mut s.name).hint_text(hint("JPFans")).desired_width(w));
                crate::theme::sub_heading(ui, "Link");
                ui.add(egui::TextEdit::singleline(&mut s.link).hint_text(hint("https://…")).desired_width(w));
                crate::theme::sub_heading(ui, "Line for the description");
                ui.add(egui::TextEdit::singleline(&mut s.line).hint_text(hint("Buy from Japan with no hidden fees.")).desired_width(w));
                crate::theme::sub_heading(ui, "Lower third");
                let lower_hint = Sponsor { lower: String::new(), ..s.clone() }.lower_text().replace('\n', " · ");
                ui.add(egui::TextEdit::singleline(&mut s.lower).hint_text(hint(&lower_hint)).desired_width(w));
                crate::theme::sub_heading(ui, "Logo");
                ui.horizontal(|ui| {
                    if ui.button(if s.logo.is_some() { "Change…" } else { "Choose…" }).clicked() {
                        if let Some(p) = rfd::FileDialog::new().add_filter("Picture", &["png", "jpg", "jpeg", "webp"]).pick_file() {
                            s.logo = Some(p);
                        }
                    }
                    match s.logo.as_ref().and_then(|p| p.file_name()) {
                        Some(n) => {
                            ui.label(egui::RichText::new(n.to_string_lossy()).color(TEXT));
                            if ui.small_button("Remove").clicked() {
                                s.logo = None;
                            }
                        }
                        None => {
                            ui.label(egui::RichText::new("none (a PNG with a see-through background is best)").color(DIM));
                        }
                    }
                });
                crate::theme::sub_heading(ui, &format!("The read ({} words, about {:.0} s)", s.read.split_whitespace().count(), s.read_len().secs()));
                ui.add(egui::TextEdit::multiline(&mut s.read).hint_text(hint("What you say about them. It goes into the script for the Prompter.")).desired_rows(6).desired_width(w));
                ui.add_space(8.0);
                let mut done = None;
                ui.horizontal(|ui| {
                    let ok = !s.name.trim().is_empty();
                    if ui.add_enabled(ok, egui::Button::new(egui::RichText::new("Save sponsor").color(Color32::WHITE)).fill(accent())).clicked() {
                        done = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        done = Some(false);
                    }
                });
                match done {
                    Some(true) => {
                        let (at, s) = (*at, s.clone());
                        match at {
                            Some(i) if i < self.sponsor.list.len() => self.sponsor.list[i] = s,
                            _ => {
                                self.sponsor.list.retain(|o| !o.name.trim().eq_ignore_ascii_case(s.name.trim()));
                                self.sponsor.list.push(s);
                            }
                        }
                        self.sponsor.error = save(&self.sponsor.list).err();
                        self.sponsor.editing = None;
                    }
                    Some(false) => self.sponsor.editing = None,
                    None => {}
                }
                return;
            }
            ui.label(egui::RichText::new("Saved once, put into any video as its own section with a chapter, the logo and a lower third.").color(DIM));
            ui.add_space(6.0);
            let mut edit = None;
            let mut delete = None;
            for (i, s) in self.sponsor.list.iter().enumerate() {
                egui::Frame::new().fill(BG2).corner_radius(6.0).inner_margin(10.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(s.name.trim()).strong().size(14.0).color(TEXT));
                            let link = if s.link.trim().is_empty() { "no link yet".to_string() } else { s.link.trim().to_string() };
                            let logo = if s.logo.is_some() { "logo" } else { "no logo" };
                            ui.label(egui::RichText::new(format!("{link} · {logo} · {:.0} s read", s.read_len().secs())).small().color(DIM));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Delete").clicked() {
                                delete = Some(i);
                            }
                            if ui.small_button("Edit").clicked() {
                                edit = Some(i);
                            }
                            if ui
                                .add(egui::Button::new(egui::RichText::new("Put in this video").color(Color32::WHITE)).fill(accent()))
                                .on_hover_text("A new section at the section edge nearest the playhead; what comes after moves later")
                                .clicked()
                            {
                                put = Some(s.clone());
                            }
                        });
                    });
                });
                ui.add_space(4.0);
            }
            if let Some(i) = edit {
                self.sponsor.editing = Some((Some(i), self.sponsor.list[i].clone()));
            }
            if let Some(i) = delete {
                self.sponsor.list.remove(i);
                self.sponsor.error = save(&self.sponsor.list).err();
            }
            ui.add_space(4.0);
            if ui.add_sized(Vec2::new(ui.available_width(), 28.0), egui::Button::new("+ New sponsor")).clicked() {
                self.sponsor.editing = Some((None, Sponsor::default()));
            }
            if let Some(e) = &self.sponsor.error {
                ui.label(egui::RichText::new(format!("Couldn't save: {e}")).color(crate::theme::WARN));
            }
        });
        if let Some(s) = put {
            self.put_sponsor_in(&s);
            open = false;
        }
        if !open {
            self.sponsor.open = false;
        }
    }
}
