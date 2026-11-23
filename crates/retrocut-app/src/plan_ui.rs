//! The Calendar tab (Plan): what to make next, what comes after, and a month
//! of release days. Built on the Ideas board: an idea with a date is on the
//! calendar, its steps are the "here's what you do" list.
//!
//! Kept simple on purpose: one big "Up next" card, a short "After that"
//! list, and a month with a pill on each day something comes out.

use crate::ideas::{usual_steps, Stage};
use crate::{accent, App, BG0, BG1, BG2, DIM, TEXT};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

const SHORT_BLUE: Color32 = Color32::from_rgb(90, 160, 255);
const DONE_GREEN: Color32 = Color32::from_rgb(110, 210, 120);
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// Days since 1970-01-01 of a "YYYY-MM-DD" date.
pub(crate) fn day_of(date: &str) -> Option<i64> {
    let mut it = date.trim().splitn(3, '-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (it.next()??, it.next()??, it.next()??);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// "YYYY-MM-DD" of a day.
pub(crate) fn date_of(day: i64) -> String {
    let (y, m, d) = crate::library::civil(day);
    format!("{y}-{m:02}-{d:02}")
}

/// Today, as days since 1970-01-01 (local time is close enough for a calendar).
pub(crate) fn today() -> i64 {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    secs.div_euclid(86_400)
}

/// Monday = 0.
fn weekday(day: i64) -> usize {
    (day + 3).rem_euclid(7) as usize
}

/// "Sun 6 Dec".
fn short_date(day: i64) -> String {
    let (_, m, d) = crate::library::civil(day);
    format!("{} {d} {}", DAYS[weekday(day)], &MONTHS[(m - 1) as usize][..3])
}

/// "in 13 days", "today", "3 days late".
fn when(day: i64, now: i64) -> (String, Color32) {
    match day - now {
        0 => ("today".into(), accent()),
        1 => ("tomorrow".into(), accent()),
        n if n > 1 => (format!("in {n} days"), DIM),
        -1 => ("1 day late".into(), Color32::from_rgb(240, 150, 70)),
        n => (format!("{} days late", -n), Color32::from_rgb(240, 150, 70)),
    }
}

/// What a click asks for, done after drawing.
enum Act {
    Focus(u64),
    Tick(u64, usize),
    Publish(u64),
    Start(u64),
    Open(String),
    Month(i64),
    Add,
    /// Choose a thumbnail picture for it.
    PickThumb(u64),
    /// Link its project file.
    PickProject(u64),
    /// Open its project and go where its step is done.
    Go(u64, Go),
}

/// Where a step is done in AntonCut.
#[derive(Clone, Copy)]
pub(crate) enum Go {
    Voice,
    Page(crate::Page),
    Thumb,
}

/// Where the step `text` is done, if AntonCut does it.
fn go_for(text: &str) -> Option<(Go, &'static str)> {
    let t = text.to_lowercase();
    if t.contains("voice") {
        Some((Go::Voice, "Voice it"))
    } else if t.contains("thumbnail") {
        Some((Go::Thumb, "Add thumbnail"))
    } else if t.contains("script") {
        Some((Go::Page(crate::Page::Script), "Open script"))
    } else if t.contains("quality") || t.contains("export") {
        Some((Go::Page(crate::Page::Check), "Check it"))
    } else if t.contains("upload") {
        Some((Go::Page(crate::Page::Ship), "Export"))
    } else if t.contains("edit") || t.contains("fit") || t.contains("cut it") || t.contains("moment") || t.contains("card") {
        Some((Go::Page(crate::Page::Edit), "Edit"))
    } else {
        None
    }
}

impl App {
    pub(crate) fn calendar_page(&mut self, ctx: &egui::Context) {
        self.h.ideas.fresh();
        let now = today();
        let mut acts: Vec<Act> = Vec::new();
        // On the calendar, not out yet, in date order.
        let mut queue: Vec<(i64, u64)> = self.h.ideas.board.ideas.iter().filter(|i| i.stage != Stage::Published).filter_map(|i| day_of(&i.due).map(|d| (d, i.id))).collect();
        queue.sort();
        let focus = self.h.ideas.focus.filter(|id| self.h.ideas.board.ideas.iter().any(|i| i.id == *id)).or(queue.first().map(|q| q.1));
        self.h.ideas.shown = focus;
        // Thumbnails finished loading.
        while let Ok((path, img)) = self.h.ideas.thumb_rx.try_recv() {
            let tex = img.map(|(w, h, rgba)| ctx.load_texture(format!("plan-thumb-{path}"), egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba), egui::TextureOptions::LINEAR));
            self.h.ideas.thumbs.insert(path, tex);
        }
        let (ty, tm, _) = crate::library::civil(now);
        let month = self.h.ideas.month.unwrap_or(ty * 12 + tm - 1);

        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG0).inner_margin(28.0)).show(ctx, |ui| {
            // Title and a one-line add.
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Plan").size(26.0).strong().color(Color32::WHITE));
                ui.add_space(10.0);
                ui.label(egui::RichText::new(format!("Today is {}", short_date(now))).size(14.0).color(DIM));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("Add").color(Color32::WHITE)).fill(accent())).clicked() {
                        acts.push(Act::Add);
                    }
                    ui.add(egui::TextEdit::singleline(&mut self.h.ideas.new_due).hint_text("YYYY-MM-DD").desired_width(96.0));
                    ui.selectable_value(&mut self.h.ideas.new_short, true, "Short");
                    ui.selectable_value(&mut self.h.ideas.new_short, false, "Video");
                    let field = ui.add(egui::TextEdit::singleline(&mut self.h.ideas.new_title).hint_text("Add a video to the plan…").desired_width(260.0));
                    if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        acts.push(Act::Add);
                    }
                });
            });
            ui.add_space(18.0);

            let full = ui.available_rect_before_wrap();
            let left = Rect::from_min_size(full.min, Vec2::new((full.width() * 0.42).clamp(340.0, 520.0), full.height()));
            let right = Rect::from_min_max(Pos2::new(left.max.x + 28.0, full.min.y), full.max);

            // Left: up next, then after that.
            let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(left).layout(egui::Layout::top_down(egui::Align::Min)));
            egui::ScrollArea::vertical().id_salt("plan-left").auto_shrink(false).show(&mut lui, |ui| {
                let picked = focus.and_then(|id| self.h.ideas.board.ideas.iter().find(|i| i.id == id)).cloned();
                match picked {
                    None => {
                        egui::Frame::new().fill(BG1).corner_radius(14).inner_margin(24.0).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(egui::RichText::new("Nothing planned yet").size(20.0).strong().color(TEXT));
                            ui.add_space(6.0);
                            ui.label(egui::RichText::new("Add a video with a date above, or ask the AI to plan your next weeks.").color(DIM));
                        });
                    }
                    Some(idea) => {
                        let is_next = queue.first().map(|q| q.1) == Some(idea.id);
                        let tex = self.thumb(ctx, &idea.thumb);
                        // Its length, when its project is the one open.
                        let open_len = (!idea.path.is_empty() && self.path.as_deref() == Some(std::path::Path::new(&idea.path))).then(|| self.project.timeline.duration().secs());
                        if let Some(l) = open_len.filter(|l| (l - idea.secs).abs() > 0.5) {
                            if let Some(i) = self.h.ideas.board.get(idea.id) {
                                i.secs = l;
                            }
                            self.h.ideas.save();
                        }
                        let length = open_len.or(Some(idea.secs));
                        egui::Frame::new().fill(BG1).corner_radius(14).inner_margin(24.0).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            // The thumbnail, 16:9, or a place to put one.
                            let w = ui.available_width();
                            let (bx, resp) = ui.allocate_exact_size(Vec2::new(w, (w * 9.0 / 16.0).min(240.0)), Sense::click());
                            let bx = Rect::from_center_size(bx.center(), Vec2::new(bx.height() * 16.0 / 9.0, bx.height()));
                            let p = ui.painter();
                            let dragging = ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
                            match &tex {
                                Some(t) => {
                                    // As YouTube shows it: rounded corners, "New" and the length.
                                    egui::Image::new((t.id(), bx.size())).corner_radius(12).paint_at(ui, bx);
                                    let badge = |p: &egui::Painter, text: String, at: Pos2, align: Align2| {
                                        let g = p.layout_no_wrap(text, FontId::proportional(12.5), Color32::WHITE);
                                        let r = align.anchor_size(at, g.size() + Vec2::new(10.0, 4.0));
                                        p.rect_filled(r, 4.0, Color32::from_black_alpha(200));
                                        p.galley(r.min + Vec2::new(5.0, 2.0), g, Color32::WHITE);
                                    };
                                    if idea.stage != Stage::Published {
                                        badge(p, "New".into(), bx.min + Vec2::new(8.0, 8.0), Align2::LEFT_TOP);
                                    }
                                    if let Some(len) = length.filter(|l| *l > 0.0) {
                                        let s = len.round() as u64;
                                        let text = if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) };
                                        badge(p, text, bx.max - Vec2::new(8.0, 8.0), Align2::RIGHT_BOTTOM);
                                    }
                                    if resp.hovered() || dragging {
                                        p.rect_filled(bx, 10.0, Color32::from_black_alpha(140));
                                        p.text(bx.center(), Align2::CENTER_CENTER, if dragging { "Drop to replace" } else { "Change thumbnail" }, FontId::proportional(15.0), Color32::WHITE);
                                    }
                                }
                                None => {
                                    p.rect_filled(bx, 10.0, if resp.hovered() || dragging { BG2 } else { BG0 });
                                    p.rect_stroke(bx, 10.0, Stroke::new(1.5_f32, if dragging { accent() } else { DIM.gamma_multiply(0.5) }), StrokeKind::Inside);
                                    p.text(bx.center() - Vec2::new(0.0, 10.0), Align2::CENTER_CENTER, "Thumbnail", FontId::proportional(17.0), TEXT);
                                    p.text(bx.center() + Vec2::new(0.0, 14.0), Align2::CENTER_CENTER, "Drop your picture here, or click to choose", FontId::proportional(12.5), DIM);
                                }
                            }
                            if resp.clicked() {
                                acts.push(Act::PickThumb(idea.id));
                            }
                            ui.add_space(14.0);
                            let label = if idea.stage == Stage::Published { "OUT" } else if is_next { "UP NEXT" } else { "PLANNED" };
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(label).size(12.0).strong().color(accent()));
                                ui.label(egui::RichText::new(if idea.short { "· SHORT" } else { "· VIDEO" }).size(12.0).color(if idea.short { SHORT_BLUE } else { DIM }));
                            });
                            ui.add_space(4.0);
                            ui.add(egui::Label::new(egui::RichText::new(&idea.title).size(24.0).strong().color(Color32::WHITE)).wrap());
                            ui.add_space(4.0);
                            if let Some(d) = day_of(&idea.due) {
                                let (w, c) = when(d, now);
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(format!("Out {}", short_date(d))).size(15.0).color(TEXT));
                                    ui.label(egui::RichText::new(format!("· {w}")).size(15.0).color(c));
                                });
                            }
                            let done = idea.steps.iter().filter(|s| s.done).count();
                            if idea.hours > 0.0 || !idea.steps.is_empty() {
                                let hours = if idea.hours >= 1.0 { format!("about {} h of work", idea.hours.round()) } else { format!("about {} min of work", (idea.hours * 60.0).round()) };
                                ui.label(egui::RichText::new(format!("{hours} · {done} of {} done", idea.steps.len())).color(DIM));
                            }
                            if !idea.steps.is_empty() {
                                ui.add_space(8.0);
                                let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), Sense::hover());
                                ui.painter().rect_filled(bar, 3.0, BG2);
                                let f = done as f32 / idea.steps.len() as f32;
                                ui.painter().rect_filled(Rect::from_min_size(bar.min, Vec2::new(bar.width() * f, bar.height())), 3.0, if f >= 1.0 { DONE_GREEN } else { accent() });
                                ui.add_space(10.0);
                                // The first step not done is the one to do now.
                                let now_step = idea.steps.iter().position(|s| !s.done);
                                for (k, s) in idea.steps.iter().enumerate() {
                                    let (row, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
                                    let p = ui.painter();
                                    if resp.hovered() {
                                        p.rect_filled(row, 6.0, BG2);
                                    }
                                    let c = Pos2::new(row.min.x + 14.0, row.center().y);
                                    if s.done {
                                        p.circle_filled(c, 8.0, DONE_GREEN);
                                        p.text(c, Align2::CENTER_CENTER, "✔", FontId::proportional(10.0), Color32::BLACK);
                                    } else {
                                        p.circle_stroke(c, 8.0, Stroke::new(1.5_f32, if Some(k) == now_step { accent() } else { DIM }));
                                    }
                                    let colour = if s.done { DIM } else if Some(k) == now_step { Color32::WHITE } else { TEXT };
                                    // Long steps fade out before the Go button rather than run under it.
                                    let right = if Some(k) == now_step && go_for(&s.text).is_some() { row.max.x - 124.0 } else { row.max.x - 6.0 };
                                    let g = p.layout_no_wrap(s.text.clone(), FontId::proportional(15.0), colour);
                                    let clip = Rect::from_min_max(Pos2::new(row.min.x + 32.0, row.min.y), Pos2::new(right, row.max.y));
                                    let long = g.size().x > clip.width();
                                    p.with_clip_rect(clip).galley(Pos2::new(clip.min.x, row.center().y - g.size().y / 2.0), g, colour);
                                    if long {
                                        let fade = Rect::from_min_max(Pos2::new(right - 28.0, row.min.y), Pos2::new(right, row.max.y));
                                        let bg = if resp.hovered() { BG2 } else { BG1 };
                                        let mut mesh = egui::Mesh::default();
                                        mesh.colored_vertex(fade.left_top(), Color32::TRANSPARENT);
                                        mesh.colored_vertex(fade.right_top(), bg);
                                        mesh.colored_vertex(fade.right_bottom(), bg);
                                        mesh.colored_vertex(fade.left_bottom(), Color32::TRANSPARENT);
                                        mesh.add_triangle(0, 1, 2);
                                        mesh.add_triangle(0, 2, 3);
                                        p.add(mesh);
                                    }
                                    if long && resp.hovered() {
                                        resp.clone().on_hover_text(&s.text);
                                    }
                                    let mut go_hit = false;
                                    if Some(k) == now_step {
                                        match go_for(&s.text) {
                                            Some((go, label)) => {
                                                let b = Rect::from_min_size(Pos2::new(row.max.x - 116.0, row.min.y + 3.0), Vec2::new(112.0, row.height() - 6.0));
                                                let r = ui.interact(b, ui.id().with(("plan-go", idea.id, k)), Sense::click()).on_hover_text("Go and do it now");
                                                p.rect_filled(b, 7.0, if r.hovered() { accent() } else { accent().gamma_multiply(0.85) });
                                                p.text(b.center(), Align2::CENTER_CENTER, format!("{label}  →"), FontId::proportional(13.0), Color32::WHITE);
                                                if r.clicked() {
                                                    acts.push(Act::Go(idea.id, go));
                                                }
                                                go_hit = r.hovered();
                                            }
                                            None => {
                                                p.text(Pos2::new(row.max.x - 8.0, row.center().y), Align2::RIGHT_CENTER, "do this now", FontId::proportional(12.0), accent());
                                            }
                                        }
                                    }
                                    if resp.clicked() && !go_hit {
                                        acts.push(Act::Tick(idea.id, k));
                                    }
                                }
                            }
                            if !idea.notes.trim().is_empty() {
                                ui.add_space(8.0);
                                ui.add(egui::Label::new(egui::RichText::new(idea.notes.trim()).color(DIM)).wrap());
                            }
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                let name = std::path::Path::new(&idea.path).file_stem().map(|s| s.to_string_lossy().to_string());
                                ui.label(egui::RichText::new("Project:").color(DIM));
                                match &name {
                                    Some(n) => ui.label(egui::RichText::new(n).color(TEXT)),
                                    None => ui.label(egui::RichText::new("not linked").color(DIM)),
                                };
                                if ui.small_button(if name.is_some() { "Change" } else { "Link…" }).on_hover_text("Choose this video's project file (or drop it on the Calendar)").clicked() {
                                    acts.push(Act::PickProject(idea.id));
                                }
                            });
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                if !idea.path.is_empty() {
                                    if ui.add(egui::Button::new(egui::RichText::new("Open project").color(Color32::WHITE)).fill(accent()).min_size(Vec2::new(130.0, 30.0))).clicked() {
                                        acts.push(Act::Go(idea.id, Go::Page(crate::Page::Edit)));
                                    }
                                } else {
                                match &idea.project {
                                    Some(name) => {
                                        if ui.add(egui::Button::new(egui::RichText::new("Open project").color(Color32::WHITE)).fill(accent()).min_size(Vec2::new(130.0, 30.0))).clicked() {
                                            acts.push(Act::Open(name.clone()));
                                        }
                                    }
                                    None => {
                                        if ui.add(egui::Button::new(egui::RichText::new("Start project").color(Color32::WHITE)).fill(accent()).min_size(Vec2::new(130.0, 30.0))).on_hover_text("Make a project from it and go to its script").clicked() {
                                            acts.push(Act::Start(idea.id));
                                        }
                                    }
                                }
                                }
                                if idea.stage != Stage::Published && ui.add(egui::Button::new("It's out").min_size(Vec2::new(90.0, 30.0))).on_hover_text("Mark it published").clicked() {
                                    acts.push(Act::Publish(idea.id));
                                }
                            });
                        });
                    }
                }

                // After that: the next few in date order.
                let after: Vec<(i64, u64)> = queue.iter().filter(|q| Some(q.1) != focus).take(6).copied().collect();
                if !after.is_empty() {
                    ui.add_space(22.0);
                    ui.label(egui::RichText::new("After that").size(15.0).strong().color(TEXT));
                    ui.add_space(6.0);
                    for (d, id) in after {
                        let Some(idea) = self.h.ideas.board.ideas.iter().find(|i| i.id == id) else { continue };
                        let (row, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::click());
                        let p = ui.painter();
                        p.rect_filled(row, 8.0, if resp.hovered() { BG2 } else { BG1 });
                        p.text(Pos2::new(row.min.x + 14.0, row.center().y), Align2::LEFT_CENTER, short_date(d), FontId::proportional(13.0), DIM);
                        let dot = Pos2::new(row.min.x + 104.0, row.center().y);
                        p.circle_filled(dot, 4.0, if idea.short { SHORT_BLUE } else { accent() });
                        let thumb_tex = self.h.ideas.thumbs.get(&idea.thumb).cloned().flatten();
                        let dot = match thumb_tex {
                            Some(t) => {
                                let r = Rect::from_min_size(Pos2::new(dot.x + 10.0, row.min.y + 6.0), Vec2::new(28.0 * 16.0 / 9.0, 28.0));
                                p.add(egui::Shape::image(t.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE));
                                Pos2::new(r.max.x, dot.y)
                            }
                            None => dot,
                        };
                        let title = p.layout_no_wrap(idea.title.clone(), FontId::proportional(14.5), TEXT);
                        let clip = Rect::from_min_max(Pos2::new(dot.x + 12.0, row.min.y), Pos2::new(row.max.x - 60.0, row.max.y));
                        p.with_clip_rect(clip).galley(Pos2::new(clip.min.x, row.center().y - title.size().y / 2.0), title, TEXT);
                        if idea.hours > 0.0 {
                            let h = if idea.hours >= 1.0 { format!("{} h", idea.hours.round()) } else { format!("{} min", (idea.hours * 60.0).round()) };
                            p.text(Pos2::new(row.max.x - 12.0, row.center().y), Align2::RIGHT_CENTER, h, FontId::proportional(12.0), DIM);
                        }
                        if resp.clicked() {
                            acts.push(Act::Focus(id));
                        }
                        ui.add_space(4.0);
                    }
                }
            });

            // Right: the month.
            self.month_grid(ui, right, month, now, focus, &mut acts);
        });

        for act in acts {
            let ideas = &mut self.h.ideas;
            match act {
                Act::Focus(id) => ideas.focus = Some(id),
                Act::Month(m) => ideas.month = Some(m),
                Act::Tick(id, k) => {
                    if let Some(s) = ideas.board.get(id).and_then(|i| i.steps.get_mut(k)) {
                        s.done = !s.done;
                    }
                    ideas.save();
                }
                Act::Publish(id) => {
                    if let Some(i) = ideas.board.get(id) {
                        i.stage = Stage::Published;
                        i.steps.iter_mut().for_each(|s| s.done = true);
                    }
                    ideas.focus = None;
                    ideas.save();
                }
                Act::PickThumb(id) => {
                    if let Some(f) = rfd::FileDialog::new().set_title("Choose the thumbnail").add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "bmp"]).pick_file() {
                        self.set_plan_thumb(id, f);
                    }
                }
                Act::PickProject(id) => {
                    if let Some(f) = rfd::FileDialog::new().set_title("Choose this video's project").add_filter("AntonCut project", &["acproj", "rcproj"]).pick_file() {
                        self.set_plan_project(id, f);
                    }
                }
                Act::Go(id, go) => self.plan_go(id, go),
                Act::Start(id) => self.start_idea(id),
                Act::Open(name) => self.open_idea_project(&name),
                Act::Add => {
                    let (title, short) = (ideas.new_title.clone(), ideas.new_short);
                    let due = day_of(&ideas.new_due).map(date_of).unwrap_or_else(|| date_of(now + 7));
                    if let Some(id) = ideas.board.add(&title, short) {
                        let (steps, hours) = usual_steps(short);
                        if let Some(i) = ideas.board.get(id) {
                            i.due = due;
                            i.steps = steps;
                            i.hours = hours;
                        }
                        ideas.new_title.clear();
                        ideas.focus = Some(id);
                        ideas.save();
                    }
                }
            }
        }
    }

    /// The thumbnail's texture, loading it in the background the first time.
    fn thumb(&mut self, ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
        if path.is_empty() {
            return None;
        }
        if let Some(t) = self.h.ideas.thumbs.get(path) {
            return t.clone();
        }
        self.h.ideas.thumbs.insert(path.to_string(), None);
        let (tx, ctx, path) = (self.h.ideas.thumb_tx.clone(), ctx.clone(), path.to_string());
        std::thread::spawn(move || {
            let size = (640, 360);
            let img = retrocut_media::thumbs::thumbnail(std::path::Path::new(&path), true, 0.0, size).map(|rgba| (size.0, size.1, rgba));
            tx.send((path, img)).ok();
            ctx.request_repaint();
        });
        None
    }

    /// Puts a picture on a card as its thumbnail.
    pub(crate) fn set_plan_thumb(&mut self, id: u64, file: std::path::PathBuf) {
        let ideas = &mut self.h.ideas;
        if let Some(i) = ideas.board.get(id) {
            i.thumb = file.to_string_lossy().to_string();
            // Making the thumbnail is a step: tick it.
            if let Some(s) = i.steps.iter_mut().find(|s| s.text.to_lowercase().contains("thumbnail")) {
                s.done = true;
            }
            self.status = format!("Thumbnail added to \"{}\".", i.title);
        }
        ideas.thumbs.remove(&file.to_string_lossy().to_string());
        ideas.save();
    }

    /// Links a card to its project file.
    pub(crate) fn set_plan_project(&mut self, id: u64, file: std::path::PathBuf) {
        let ideas = &mut self.h.ideas;
        if let Some(i) = ideas.board.get(id) {
            i.path = file.to_string_lossy().to_string();
            self.status = format!("\"{}\" is linked to its project.", i.title);
        }
        ideas.save();
    }

    /// A picture or a project dropped on the Calendar goes to the card on show.
    pub(crate) fn plan_dropped(&mut self, files: &[std::path::PathBuf]) {
        let Some(id) = self.h.ideas.shown else { return };
        let ext = |p: &std::path::PathBuf| p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if let Some(pic) = files.iter().find(|p| ["png", "jpg", "jpeg", "webp", "bmp"].contains(&ext(p).as_str())) {
            self.set_plan_thumb(id, pic.clone());
        }
        if let Some(proj) = files.iter().find(|p| ["acproj", "rcproj"].contains(&ext(p).as_str())) {
            self.set_plan_project(id, proj.clone());
        }
    }

    /// Opens the card's project and goes where the step is done.
    fn plan_go(&mut self, id: u64, go: Go) {
        if let Go::Thumb = go {
            if let Some(f) = rfd::FileDialog::new().set_title("Choose the thumbnail").add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "bmp"]).pick_file() {
                self.set_plan_thumb(id, f);
            }
            return;
        }
        let Some(idea) = self.h.ideas.board.ideas.iter().find(|i| i.id == id).cloned() else { return };
        if !idea.path.is_empty() {
            let path = std::path::PathBuf::from(&idea.path);
            if self.path.as_deref() != Some(path.as_path()) {
                self.save_now();
                self.open(path);
            }
        } else if let Some(name) = &idea.project {
            self.open_idea_project(name);
        } else {
            self.status = "Link this video's project first: click Link… on the card, or drop the project file on the Calendar.".into();
            return;
        }
        match go {
            Go::Voice => {
                self.page = crate::Page::Script;
                self.open_prompter();
            }
            Go::Page(page) => self.page = page,
            Go::Thumb => {}
        }
    }

    /// A month of days, a pill on each day something comes out.
    fn month_grid(&mut self, ui: &mut egui::Ui, area: Rect, month: i64, now: i64, focus: Option<u64>, acts: &mut Vec<Act>) {
        let (y, m) = (month.div_euclid(12), month.rem_euclid(12) + 1);
        let first = day_of(&format!("{y}-{m:02}-01")).unwrap_or(now);
        let next = day_of(&format!("{}-{:02}-01", if m == 12 { y + 1 } else { y }, if m == 12 { 1 } else { m + 1 })).unwrap_or(first + 31);
        let p = ui.painter_at(area);
        // Header: month name and arrows.
        let head = Rect::from_min_size(area.min, Vec2::new(area.width(), 36.0));
        p.text(head.left_center(), Align2::LEFT_CENTER, format!("{} {y}", MONTHS[(m - 1) as usize]), FontId::proportional(22.0), Color32::WHITE);
        let mut arrow = |rect: Rect, text: &str, to: i64, tip: &str| {
            let r = ui.interact(rect, ui.id().with(("plan-month", text)), Sense::click()).on_hover_text(tip);
            p.rect_filled(rect, 8.0, if r.hovered() { BG2 } else { BG1 });
            p.text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(15.0), TEXT);
            if r.clicked() {
                acts.push(Act::Month(to));
            }
        };
        arrow(Rect::from_min_size(Pos2::new(head.max.x - 32.0, head.min.y + 2.0), Vec2::splat(32.0)), "›", month + 1, "Next month");
        arrow(Rect::from_min_size(Pos2::new(head.max.x - 104.0, head.min.y + 2.0), Vec2::new(66.0, 32.0)), "Today", { let (ty, tm, _) = crate::library::civil(now); ty * 12 + tm - 1 }, "This month");
        arrow(Rect::from_min_size(Pos2::new(head.max.x - 140.0, head.min.y + 2.0), Vec2::splat(32.0)), "‹", month - 1, "Last month");

        // Weekday names.
        let grid = Rect::from_min_max(Pos2::new(area.min.x, head.max.y + 34.0), area.max);
        let cw = grid.width() / 7.0;
        for (k, d) in DAYS.iter().enumerate() {
            p.text(Pos2::new(grid.min.x + cw * (k as f32 + 0.5), head.max.y + 18.0), Align2::CENTER_CENTER, *d, FontId::proportional(12.0), DIM);
        }
        let start = first - weekday(first) as i64;
        let weeks = ((next - start) as f32 / 7.0).ceil() as usize;
        let ch = (grid.height() / weeks as f32).min(130.0);
        let ideas = &self.h.ideas.board.ideas;
        for w in 0..weeks {
            for k in 0..7 {
                let day = start + (w * 7 + k) as i64;
                let cell = Rect::from_min_size(Pos2::new(grid.min.x + cw * k as f32, grid.min.y + ch * w as f32), Vec2::new(cw, ch)).shrink(3.0);
                let inside = day >= first && day < next;
                p.rect_filled(cell, 10.0, if inside { BG1 } else { BG0 });
                let (_, _, dn) = crate::library::civil(day);
                let num = Pos2::new(cell.min.x + 16.0, cell.min.y + 16.0);
                if day == now {
                    p.circle_filled(num, 12.0, accent());
                }
                p.text(num, Align2::CENTER_CENTER, dn.to_string(), FontId::proportional(13.0), if day == now { Color32::WHITE } else if inside { TEXT } else { DIM.gamma_multiply(0.5) });
                // What comes out that day.
                let mut y0 = cell.min.y + 34.0;
                for idea in ideas.iter().filter(|i| day_of(&i.due) == Some(day)) {
                    if y0 + 20.0 > cell.max.y {
                        break;
                    }
                    let pill = Rect::from_min_size(Pos2::new(cell.min.x + 5.0, y0), Vec2::new(cell.width() - 10.0, 20.0));
                    let colour = if idea.short { SHORT_BLUE } else { accent() };
                    let out = idea.stage == Stage::Published;
                    let fill = if out { colour.gamma_multiply(0.25) } else { colour.gamma_multiply(0.85) };
                    let r = ui.interact(pill, ui.id().with(("plan-pill", idea.id)), Sense::click()).on_hover_text(&idea.title);
                    p.rect_filled(pill, CornerRadius::same(6), if r.hovered() { colour } else { fill });
                    if focus == Some(idea.id) {
                        p.rect_stroke(pill, CornerRadius::same(6), Stroke::new(1.5_f32, Color32::WHITE), StrokeKind::Outside);
                    }
                    let text = format!("{}{}", if out { "✔ " } else { "" }, idea.title);
                    let g = p.layout_no_wrap(text, FontId::proportional(11.5), Color32::WHITE);
                    p.with_clip_rect(pill.shrink2(Vec2::new(6.0, 0.0))).galley(Pos2::new(pill.min.x + 6.0, pill.center().y - g.size().y / 2.0), g, Color32::WHITE);
                    if r.clicked() {
                        acts.push(Act::Focus(idea.id));
                    }
                    y0 += 23.0;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_go_there_and_back() {
        for d in ["1970-01-01", "2026-11-23", "2027-02-28", "2028-02-29", "2026-12-31"] {
            assert_eq!(date_of(day_of(d).unwrap()), d);
        }
        assert_eq!(weekday(day_of("2026-11-23").unwrap()), 0, "a Monday");
        assert_eq!(day_of("2026-13-01"), None);
        assert_eq!(day_of("soon"), None);
    }
}
