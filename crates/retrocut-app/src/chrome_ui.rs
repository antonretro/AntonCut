//! The window's chrome: the top bar, the page tabs and the bottom page bar.
//! Moved out of main.rs (refactor, Nov 20); nothing changed.

use crate::*;

impl App {
    /// Thin bar across the top: panel toggle and menus on the left, the
    /// project name in the middle, the output format on the right.
    pub(crate) fn top_bar(&mut self, ctx: &egui::Context) {
        let frame = egui::Frame::new().fill(BG2).inner_margin(egui::Margin::symmetric(6, 3));
        egui::TopBottomPanel::top("top").frame(frame).show(ctx, |ui| {
            let bar = ui.max_rect();
            ui.horizontal(|ui| {
                // Flat menus and buttons, like a pro editor's menu bar: no box
                // until the pointer is over one. Buttons with their own colour
                // (Record) keep it.
                let w = &mut ui.style_mut().visuals.widgets;
                w.inactive.weak_bg_fill = Color32::TRANSPARENT;
                w.inactive.bg_fill = Color32::TRANSPARENT;
                w.inactive.bg_stroke = Stroke::NONE;
                self.file_menu(ui, ctx);
                self.timeline_menu_bar(ui);
                self.help_menu(ui);
                if ui.button(Icon::Docs.label("Documentation")).on_hover_text("How to use AntonCut: guides for every part of the editor (F1)").clicked() {
                    self.learn.open = true;
                }
                let (search, _) = ui.allocate_exact_size(Vec2::new(26.0, 20.0), Sense::hover());
                if icon_at(ui, search, "command-search", Icon::Search, &format!("Search every command   {}", commands::SEARCH_KEYS), true, self.cmds.open) {
                    self.cmds.show();
                }
                ui.separator();
                let rec = self.cap.session.is_some();
                let label = if rec {
                    let secs = self.cap.started.map(|s| s.elapsed().as_secs()).unwrap_or(0);
                    Icon::Stop.label(&format!("Stop ({:02}:{:02})", secs / 60, secs % 60))
                } else {
                    Icon::Record.label("Record (F9)")
                };
                let btn = egui::Button::new(
                    egui::RichText::new(label)
                        .size(12.0)
                        .color(if rec { Color32::WHITE } else { Color32::from_rgb(245, 110, 105) }),
                )
                .fill(if rec { Color32::from_rgb(185, 42, 42) } else { BG2 });
                // No separate gear: the recorder will be its own app
                // (AntonRecord). Its settings are a right-click away.
                let rec_btn = ui.add(btn).on_hover_text(commands::with_keys(
                    "Start / stop low-lag GPU game & mic recording. Right-click for recorder settings.",
                    commands::Cmd::Record,
                ));
                if rec_btn.clicked() {
                    self.toggle_game_recording();
                }
                rec_btn.context_menu(|ui| {
                    if ui.button("Recorder settings…").clicked() {
                        self.cap.open = true;
                        ui.close_menu();
                    }
                });
                self.ai_button(ui);
                let right = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let fmt = self.project.format().clone();
                    ui.label(egui::RichText::new(format!("{}×{}", fmt.width, fmt.height)).size(11.0).color(DIM))
                        .on_hover_text("Timeline output resolution");
                    egui::ComboBox::from_id_salt("format").selected_text(fmt.name.clone()).width(124.0).show_ui(ui, |ui| {
                        for (i, f) in self.project.formats.iter().enumerate() {
                            let label = format!("{}   {}×{}", f.name, f.width, f.height);
                            ui.selectable_value(&mut self.project.active_format, i, label);
                        }
                    });
                    ui.label(egui::RichText::new("Format").color(DIM));
                    ui.separator();
                    self.fps_menu(ui);
                    if self.player.is_playing() {
                        let live_fps = (1.0 / self.frame_dt_ema.max(0.004)).round() as u32;
                        let lagging = self.last_dt > 0.085 || live_fps < 20;
                        let colour = if lagging { Color32::from_rgb(245, 165, 65) } else { Color32::from_rgb(120, 210, 140) };
                        ui.label(egui::RichText::new(format!("{live_fps} UI fps")).size(11.0).color(colour))
                            .on_hover_text("Interface redraw rate during playback. The project frame rate is shown next to it.");
                    } else {
                        ui.label(egui::RichText::new("Paused").size(11.0).color(DIM));
                    }
                    ui.separator();
                    self.backdrop_menu(ui);
                });
                self.h.areas.insert("format", right.response.rect);
            });
            ui.painter().text(
                bar.center(),
                Align2::CENTER_CENTER,
                &self.project.name,
                FontId::proportional(12.5),
                TEXT,
            );
            // Whether the work is on disk: autosave writes a few seconds
            // after a change, so this mostly says it is.
            let name_w = ui.fonts(|f| f.layout_no_wrap(self.project.name.clone(), FontId::proportional(12.5), TEXT).size().x);
            let (state, colour) = if self.dirty {
                ("Not saved yet: saving in a moment".to_string(), Color32::from_rgb(235, 200, 70))
            } else if let Some(at) = self.saved_at {
                let s = at.elapsed().as_secs();
                let when = if s < 60 { "just now".to_string() } else if s < 3600 { format!("{} min ago", s / 60) } else { format!("{} h ago", s / 3600) };
                (format!("Saved {when}"), DIM)
            } else if self.path.is_some() {
                ("Saved".to_string(), DIM)
            } else {
                ("Not saved to a file yet".to_string(), DIM)
            };
            ui.painter().text(
                bar.center() + Vec2::new(name_w / 2.0 + 12.0, 0.0),
                Align2::LEFT_CENTER,
                state,
                FontId::proportional(10.5),
                colour,
            );
            if self.saved_at.is_some() {
                ctx.request_repaint_after(std::time::Duration::from_secs(30));
            }
        });
    }

    /// The pages of the place on screen, as tabs along its top, when it has
    /// more than one (Plan: Ideas and Script; Edit: Timeline, Captions and
    /// Motion...).
    pub(crate) fn space_tabs(&mut self, ctx: &egui::Context) {
        if self.viewer_fullscreen {
            return;
        }
        let Some(space) = Space::of(self.page) else { return };
        if space.pages().len() < 2 {
            return;
        }
        egui::TopBottomPanel::top("space-tabs").exact_height(30.0).frame(egui::Frame::new().fill(BG2).inner_margin(egui::Margin::symmetric(10, 0))).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (page, name) in space.pages() {
                    let on = self.page == *page;
                    let text = egui::RichText::new(*name).size(12.5).color(if on { Color32::WHITE } else { DIM });
                    let resp = ui.add(egui::Button::new(text).fill(if on { accent().linear_multiply(0.2) } else { Color32::TRANSPARENT }).stroke(egui::Stroke::NONE).corner_radius(4.0).min_size(Vec2::new(0.0, 22.0)));
                    if on {
                        let r = resp.rect;
                        ui.painter().rect_filled(Rect::from_min_size(Pos2::new(r.left() + 6.0, r.bottom() + 1.0), Vec2::new(r.width() - 12.0, 2.0)), 1.0, accent());
                    }
                    if resp.clicked() {
                        self.page = *page;
                    }
                }
            });
        });
    }

    /// Page switcher along the bottom, centred, with the status on the left.
    pub(crate) fn bottom_bar(&mut self, ctx: &egui::Context) {
        let pages = egui::TopBottomPanel::bottom("pages").exact_height(48.0).frame(egui::Frame::new().fill(BG2)).show(ctx, |ui| {
            let bar = ui.max_rect();
            ui.allocate_rect(bar, Sense::hover());
            let p = ui.painter().clone();
            p.line_segment([bar.left_top(), bar.right_top()], Stroke::new(1.0_f32, LINE));

            // Six places, centred; the status on the left, Home on the right.
            let count = Space::ALL.len() as f32;
            let tab = ((bar.width() - 320.0) / count).clamp(64.0, 108.0);
            let total_tabs_w = tab * count;
            let x0 = (bar.center().x - total_tabs_w * 0.5).max(bar.left() + 8.0);

            if x0 - bar.left() > 140.0 {
                let status = if self.pending > 0 { format!("Loading media ({} left)…", self.pending) } else { self.status.clone() };
                p.with_clip_rect(Rect::from_min_max(bar.min, Pos2::new(x0 - 12.0, bar.max.y))).text(
                    bar.left_center() + Vec2::new(12.0, 0.0),
                    Align2::LEFT_CENTER,
                    status,
                    FontId::proportional(11.5),
                    DIM,
                );
            }
            // Home, at the far right.
            let home = Rect::from_center_size(Pos2::new(bar.right() - 26.0, bar.center().y), Vec2::new(36.0, 36.0));
            let home_resp = ui.interact(home, ui.id().with("home-button"), Sense::click());
            let home_on = self.page == Page::Home;
            if home_resp.hovered() || home_on {
                p.rect_filled(home, 4.0, if home_on { accent().linear_multiply(0.18) } else { theme::HOVER });
            }
            anton_ui::icons::paint(&p, Icon::Home, Rect::from_center_size(home.center(), Vec2::splat(18.0)), if home_on { accent() } else { TEXT }, home_on);
            if home_resp.on_hover_text("Home: your projects").clicked() {
                self.page = Page::Home;
            }
            if bar.right() - (x0 + total_tabs_w) > 190.0 {
                let version_label = match self.first_frame_ms {
                    Some(ms) => format!("v{} ({}) · opened in {ms} ms", updates::VERSION, env!("ANTONCUT_BUILD_STAMP")),
                    None => format!("v{} ({})", updates::VERSION, env!("ANTONCUT_BUILD_STAMP")),
                };
                p.text(
                    home.left_center() - Vec2::new(10.0, 0.0),
                    Align2::RIGHT_CENTER,
                    version_label,
                    FontId::proportional(11.0),
                    Color32::from_gray(90),
                );
            }

            let here = Space::of(self.page);
            // Each place remembers the page last used in it.
            if let Some(space) = here {
                ctx.data_mut(|d| d.insert_temp(egui::Id::new(("space-last", space.name())), self.page));
            }
            if let Some(active_idx) = here.and_then(|h| Space::ALL.iter().position(|s| *s == h)) {
                let anim_idx = ctx.animate_value_with_time(ui.id().with("page_slide_idx"), active_idx as f32, 0.18);
                let slide_tile = Rect::from_min_size(Pos2::new(x0 + anim_idx * tab, bar.top()), Vec2::new(tab, bar.height())).shrink2(Vec2::new(3.0, 0.0));
                p.rect_filled(slide_tile, 3.0, accent().linear_multiply(0.11));
                p.rect_filled(Rect::from_min_size(Pos2::new(slide_tile.left() + 8.0, slide_tile.bottom() - 3.0), Vec2::new(slide_tile.width() - 16.0, 2.5)), 1.0, accent());
            }

            for (i, space) in Space::ALL.into_iter().enumerate() {
                let rect = Rect::from_min_size(Pos2::new(x0 + i as f32 * tab, bar.top()), Vec2::new(tab, bar.height()));
                let resp = ui.interact(rect, ui.id().with(("space", i)), Sense::click());
                let on = here == Some(space);
                let active_t = ctx.animate_bool_with_time(ui.id().with(("page_on", i)), on, 0.16);
                let hover_t = ctx.animate_bool_with_time(ui.id().with(("page_hov", i)), resp.hovered() && !on, 0.14);
                if hover_t > 0.01 {
                    p.rect_filled(rect.shrink2(Vec2::new(3.0, 0.0)), 3.0, theme::HOVER.linear_multiply(hover_t));
                }
                let base_col = DIM.lerp_to_gamma(TEXT, hover_t);
                let colour = base_col.lerp_to_gamma(Color32::WHITE, active_t);
                let icon_col = base_col.lerp_to_gamma(accent(), active_t);
                let icon = Rect::from_center_size(rect.center() - Vec2::new(0.0, 7.0), Vec2::splat(16.0));
                anton_ui::icons::paint(&p, space.icon(), icon, icon_col, on);
                p.text(rect.center() + Vec2::new(0.0, 12.0), Align2::CENTER_CENTER, space.name(), FontId::proportional(11.0), colour);
                if resp.clicked() && !on {
                    let last = ctx.data(|d| d.get_temp::<Page>(egui::Id::new(("space-last", space.name()))));
                    self.page = last.unwrap_or(space.pages()[0].0);
                }
                let inside: Vec<&str> = space.pages().iter().map(|(_, n)| *n).collect();
                resp.on_hover_text(inside.join(" · "));
            }
        });
        self.h.areas.insert("pages", pages.response.rect);
    }
}
