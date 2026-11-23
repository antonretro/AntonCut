//! The Upload text panel on the Export page: title, description draft with
//! the sponsor line and link, chapters from the sections, and tags, each
//! with a Copy button. What is typed is kept in the project.

use crate::{strip, App, BG1, BG2, DIM, TEXT};
use eframe::egui::{self, Color32};
use retrocut_core::upload;

impl App {
    pub(crate) fn upload_panel(&mut self, ctx: &egui::Context) {
        let flat = |fill: Color32| egui::Frame::new().fill(fill);
        egui::SidePanel::right("upload_text").frame(flat(BG1)).default_width(400.0).width_range(320.0..=620.0).show(ctx, |ui| {
            let head = strip(ui, crate::theme::HEADER_H, BG2);
            crate::theme::panel_title(ui.painter(), head, "Upload text");
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::new().inner_margin(12.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if ui.add_sized([ui.available_width(), 28.0], egui::Button::new("Make the thumbnail…")).on_hover_text("A frame, big words and a picture, saved as a 1280×720 PNG").clicked() {
                        self.open_thumbnail();
                    }
                    ui.add_space(4.0);
                    if ui.add_sized([ui.available_width(), 28.0], egui::Button::new("Make 3 Shorts from this video")).on_hover_text("Picks three strong moments (the top of a list first) and saves each as a 9:16 draft project with captions, in a Shorts folder beside this one. Nothing is exported.").clicked() {
                        self.make_three_shorts();
                    }
                    ui.add_space(10.0);
                    self.upload_fields(ui);
                    ui.add_space(10.0);
                    self.upload_preview(ui, ctx);
                });
            });
        });
    }

    fn upload_fields(&mut self, ui: &mut egui::Ui) {
        let before = self.project.upload.clone();
        let w = ui.available_width();
        let hint = |s: &str| egui::RichText::new(s).color(DIM);
        let u = &mut self.project.upload;
        let title_hint = self.project.name.replace(['-', '_'], " ");
        crate::theme::sub_heading(ui, "Title");
        ui.add(egui::TextEdit::singleline(&mut u.title).hint_text(hint(&title_hint)).desired_width(w));
        ui.add_space(6.0);
        crate::theme::sub_heading(ui, "What it's about (top of the description)");
        ui.add(egui::TextEdit::multiline(&mut u.summary).hint_text(hint("Left empty: \"<title>. Which one is your favourite? …\"")).desired_rows(2).desired_width(w));
        ui.add_space(6.0);
        let sponsor = upload::sponsor(&self.project.timeline);
        crate::theme::sub_heading(ui, &match &sponsor {
            Some(name) => format!("Sponsor: {name} (from the \"Sponsor\" section)"),
            None => "Sponsor (name a section \"Sponsor: Name\" to add one)".into(),
        });
        let u = &mut self.project.upload;
        ui.add(egui::TextEdit::singleline(&mut u.sponsor_line).hint_text(hint("Their line, e.g. \"Buy from Japan with no hidden fees.\"")).desired_width(w));
        ui.add(egui::TextEdit::singleline(&mut u.sponsor_link).hint_text(hint("Sponsor link (https://…)")).desired_width(w));
        ui.add_space(6.0);
        crate::theme::sub_heading(ui, "Extra tags (commas between)");
        ui.add(egui::TextEdit::singleline(&mut u.tags).hint_text(hint("nintendo switch, best switch games, …")).desired_width(w));
        if self.project.upload != before {
            self.dirty = true;
        }
    }

    fn upload_preview(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let p = &self.project;
        let chapters = upload::chapters(&p.timeline);
        let blocks: [(&str, String); 3] = [
            ("Description", upload::description(p)),
            ("Chapters", upload::chapters_text(&p.timeline)),
            ("Tags", upload::tags(p).join(", ")),
        ];
        let mut copied = None;
        if ui.add_sized([ui.available_width(), 30.0], egui::Button::new(egui::RichText::new("Copy all (title, description, tags)").strong()).fill(crate::accent())).clicked() {
            ctx.copy_text(upload::all_text(p));
            copied = Some("title, description and tags");
        }
        if chapters.len() < 3 {
            ui.add_space(4.0);
            ui.label(egui::RichText::new("YouTube shows chapters only when there are 3 or more, each 10 s or longer. Make a section for each part.").small().color(crate::theme::WARN));
        }
        for (name, body) in &blocks {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(*name).strong().color(TEXT));
                if *name == "Tags" {
                    ui.label(egui::RichText::new(format!("{} / {} characters", body.len(), upload::TAGS_LIMIT)).small().color(DIM));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(!body.is_empty(), egui::Button::new("Copy").small()).clicked() {
                        ctx.copy_text(body.clone());
                        copied = Some(*name);
                    }
                });
            });
            egui::Frame::new().fill(BG2).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let shown = if body.is_empty() { "Nothing yet: add sections to the timeline." } else { body.as_str() };
                ui.add(egui::Label::new(egui::RichText::new(shown).monospace().size(11.5).color(if body.is_empty() { DIM } else { TEXT })).wrap());
            });
        }
        if let Some(what) = copied {
            self.status = format!("Copied the {} for YouTube", what.to_lowercase());
        }
    }
}
