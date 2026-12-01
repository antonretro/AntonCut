//! The timeline's markers (flags on the ruler you can drag, rename and
//! delete) and the bar over a highlighted range (freeze, retime, reverse).
//! Moved out of `timeline()` in timeline_ui.rs (refactor, Nov 20); nothing changed.

use crate::*;
use crate::timeline_ui::SNAP_GUIDE;

/// Where things are on the timeline this frame.
pub(crate) struct Geo {
    /// The lanes' top-left corner (time zero).
    pub o: Pos2,
    /// Pixels per second.
    pub pps: f32,
    pub ruler: Rect,
    /// The visible part of the lanes.
    pub view: Rect,
    /// The visible rows, under the pinned ruler, sections and titles.
    pub rows_view: Rect,
    /// The bottom of the lanes.
    pub bottom: f32,
    pub snapping: bool,
}

impl Geo {
    pub fn x_of(&self, t: Time) -> f32 {
        self.o.x + t.secs() as f32 * self.pps
    }

    pub fn time_at(&self, x: f32) -> Time {
        Time::from_secs(((x - self.o.x) / self.pps).max(0.0) as f64)
    }
}

/// A marker's flag on the ruler (also used by box select).
pub(crate) fn marker_pill(mx: f32, ruler_bottom: f32, name: &str) -> Rect {
    let label_w = if name.is_empty() { 14.0 } else { (name.len() as f32 * 6.2 + 16.0).clamp(24.0, 110.0) };
    Rect::from_min_size(Pos2::new(mx - 4.0, ruler_bottom - 16.0), Vec2::new(label_w, 15.0))
}

impl App {
    pub(crate) fn timeline_markers(&mut self, ui: &mut egui::Ui, p: &egui::Painter, g: &Geo) {
        // Markers along the bottom of the ruler: bright blue vertical line + draggable/editable flag pill.
        let marker_blue = Color32::from_rgb(56, 189, 248);
        let marker_count = self.project.timeline.markers.len();
        let mut move_marker: Option<(usize, Time)> = None;
        let mut seek_marker: Option<Time> = None;
        let mut delete_marker: Option<usize> = None;
        let mut open_edit_marker: Option<(usize, String)> = None;
        // A click on a flag: (marker id, Shift or Ctrl held).
        let mut pick_marker: Option<(ClipId, bool)> = None;
        let mut over_pill = false;
        self.tracks.markers.retain(|id| self.project.timeline.markers.iter().any(|m| m.id == *id));

        for mi in 0..marker_count {
            let mk = self.project.timeline.markers[mi].clone();
            let mx = g.x_of(mk.at);
            if mx < g.o.x - 40.0 || mx > g.ruler.right() + 40.0 {
                continue;
            }
            let pill = marker_pill(mx, g.ruler.bottom(), &mk.name);
            let m_resp = ui.interact(pill.expand(2.0), ui.id().with(("tl_marker", mi)), Sense::click_and_drag());
            over_pill |= m_resp.hovered();
            let picked = self.tracks.markers.contains(&mk.id);
            let hot = m_resp.hovered() || m_resp.dragged() || picked;

            // Full-height blue line through the timeline tracks
            p.line_segment(
                [Pos2::new(mx, g.ruler.bottom()), Pos2::new(mx, g.bottom)],
                Stroke::new(if hot { 2.5_f32 } else { 1.5_f32 }, if hot { Color32::from_rgb(125, 211, 252) } else { marker_blue }),
            );
            // Noticeable blue pill flag on the ruler
            p.rect_filled(
                pill,
                3.0,
                if hot { Color32::from_rgb(14, 116, 184) } else { Color32::from_rgb(12, 74, 110) },
            );
            if picked {
                // Selected: white outline, like a selected clip.
                p.rect_stroke(pill.expand(1.0), 3.0, Stroke::new(2.0_f32, Color32::WHITE), StrokeKind::Inside);
            } else {
                p.rect_stroke(pill, 3.0, Stroke::new(1.0_f32, marker_blue), StrokeKind::Inside);
            }
            let txt = if mk.name.is_empty() { "\u{E1EC}".into() } else { format!("\u{E1EC} {}", mk.name) };
            p.with_clip_rect(pill.shrink2(Vec2::new(3.0, 0.0))).text(
                Pos2::new(pill.left() + 4.0, pill.center().y),
                Align2::LEFT_CENTER,
                txt,
                FontId::proportional(9.5),
                Color32::WHITE,
            );

            if m_resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                if let Some(pos) = m_resp.interact_pointer_pos() {
                    let raw = g.time_at(pos.x).max(Time::ZERO);
                    let snapped = if g.snapping {
                        let pts = tracks::snap_points(&self.project.timeline, Some(self.playhead), None);
                        let mut snap_g = None;
                        let s = match tracks::snap_span(raw.secs(), 0.0, &pts, g.pps, tracks::SNAP_PX) {
                Some((start, point)) => {
                    snap_g = Some(point);
                    Time::from_secs(start)
                }
                None => raw,
            };
                        if let Some(gx_t) = snap_g {
                            let gx = g.x_of(Time::from_secs(gx_t));
                            p.line_segment([Pos2::new(gx, g.ruler.bottom()), Pos2::new(gx, g.bottom)], Stroke::new(1.0_f32, SNAP_GUIDE));
                        }
                        s
                    } else {
                        raw
                    };
                    move_marker = Some((mi, snapped));
                }
            } else if m_resp.clicked() {
                let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
                if m_resp.double_clicked() && !add {
                    open_edit_marker = Some((mi, mk.name.clone()));
                } else {
                    pick_marker = Some((mk.id, add));
                    if !add {
                        seek_marker = Some(mk.at);
                    }
                }
            }
            m_resp.clone().on_hover_text(format!("Marker: {}\n{}\nDrag to move (Shift = free place) · Double-click or Right-click to rename", mk.name, mk.at.timecode()));
            m_resp.context_menu(|ui| {
                if ui.button("Jump to Marker").clicked() {
                    seek_marker = Some(mk.at);
                    ui.close_menu();
                }
                if ui.button("\u{E3B4} Rename Marker...").clicked() {
                    open_edit_marker = Some((mi, mk.name.clone()));
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("Delete Marker").clicked() {
                    delete_marker = Some(mi);
                    ui.close_menu();
                }
            });
        }
        if let Some((id, add)) = pick_marker {
            if add {
                if let Some(i) = self.tracks.markers.iter().position(|m| *m == id) {
                    self.tracks.markers.remove(i);
                } else {
                    self.tracks.markers.push(id);
                }
            } else {
                self.tracks.markers = vec![id];
                self.tracks.multi.clear();
                self.selected = None;
                self.ti.selected = None;
                self.t.selected = None;
            }
            let n = self.tracks.markers.len();
            if n > 0 {
                self.status = format!("{n} marker{} selected. Press Del to delete.", if n == 1 { "" } else { "s" });
            }
        } else if !over_pill && self.tracks.box_select.is_none() && !self.tracks.markers.is_empty() {
            // A plain click anywhere else on the timeline lets go of them.
            let clicked_elsewhere = ui.input(|i| {
                i.pointer.primary_clicked() && !i.modifiers.shift && !i.modifiers.command && i.pointer.interact_pos().is_some_and(|pos| g.view.contains(pos))
            });
            if clicked_elsewhere {
                self.tracks.markers.clear();
            }
        }
        if let Some((mi, new_t)) = move_marker {
            // One undo step per drag: the timeline from before the
            // drag is kept until the marker is let go.
            let start = ui.ctx().data(|d| d.get_temp::<Timeline>(egui::Id::new("marker-drag-before")));
            if start.is_none() {
                let before = self.project.timeline.clone();
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("marker-drag-before"), before));
            }
            if let Some(m) = self.project.timeline.markers.get_mut(mi) {
                m.at = new_t;
                self.dirty = true;
                self.rev += 1;
            }
        }
        if !ui.input(|i| i.pointer.any_down()) {
            if let Some(before) = ui.ctx().data_mut(|d| d.remove_temp::<Timeline>(egui::Id::new("marker-drag-before"))) {
                if before != self.project.timeline {
                    self.history.record_named(before, "Moved a marker");
                }
            }
        }
        if let Some(t) = seek_marker {
            self.seek(t);
        }
        if let Some(mi) = delete_marker {
            self.edit("Deleted marker", |t| {
                if mi < t.markers.len() {
                    t.markers.remove(mi);
                }
                Ok(())
            });
        }
        let edit_id = egui::Id::new("tl_marker_edit_state");
        if let Some((mi, name)) = open_edit_marker {
            ui.ctx().data_mut(|d| d.insert_temp(edit_id, Some((mi, name))));
        }
        let editing_mk: Option<(usize, String)> = ui.ctx().data_mut(|d| d.get_temp(edit_id).flatten());
        if let Some((mi, mut draft)) = editing_mk {
            let mut keep = true;
            let mut save_name = false;
            egui::Window::new("Edit Marker")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ui.ctx(), |ui| {
                    ui.label("Marker / Chapter name:");
                    let r = ui.add(egui::TextEdit::singleline(&mut draft).desired_width(220.0));
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        save_name = true;
                        keep = false;
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() {
                            save_name = true;
                            keep = false;
                        }
                        if ui.button("Delete").clicked() {
                            if mi < self.project.timeline.markers.len() {
                                self.edit("Deleted marker", |t| {
                                    if mi < t.markers.len() { t.markers.remove(mi); }
                                    Ok(())
                                });
                            }
                            keep = false;
                        }
                        if ui.button("Cancel").clicked() {
                            keep = false;
                        }
                    });
                });
            if save_name {
                self.edit("Renamed marker", |t| {
                    if let Some(m) = t.markers.get_mut(mi) {
                        m.name = draft.trim().to_string();
                    }
                    Ok(())
                });
            }
            ui.ctx().data_mut(|d| d.insert_temp(edit_id, if keep { Some((mi, draft)) } else { None::<(usize, String)> }));
        }
    }

    pub(crate) fn timeline_range_bar(&mut self, ui: &mut egui::Ui, p: &egui::Painter, g: &Geo) {
        // FCPX/DaVinci-style Range Selection highlight box + quick Retime & Freeze action bar.
        if let Some((ra, rb)) = self.tracks.range {
            if rb > ra + Time::from_secs(0.05) {
                let rx0 = g.x_of(ra);
                let rx1 = g.x_of(rb);
                let rr = Rect::from_min_max(Pos2::new(rx0, g.rows_view.top()), Pos2::new(rx1, g.bottom));
                p.rect_filled(rr, 0.0, Color32::from_rgba_unmultiplied(255, 214, 64, 34));
                p.rect_stroke(rr, 0.0, Stroke::new(1.5_f32, Color32::from_rgb(255, 214, 64)), StrokeKind::Inside);

                let mut action: Option<(Option<f32>, bool, bool)> = None; // (retime_speed, freeze, clear)
                let bar_cx = ((rx0 + rx1) * 0.5).clamp(g.view.left() + 140.0, (g.view.right() - 140.0).max(g.view.left() + 140.0));
                let bar_y = (g.rows_view.top() + 4.0).min(g.bottom - 26.0);
                egui::Area::new(egui::Id::new("timeline_range_actions"))
                    .fixed_pos(Pos2::new(bar_cx - 135.0, bar_y))
                    .order(egui::Order::Foreground)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(18, 22, 30, 238))
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(255, 214, 64)))
                            .corner_radius(6.0)
                            .inner_margin(egui::Margin::symmetric(6, 3))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    if ui.small_button("Freeze").on_hover_text("Freeze this highlighted range").clicked() {
                                        action = Some((None, true, false));
                                    }
                                    if ui.small_button("0.25×").on_hover_text("Snail slow-motion on highlighted range").clicked() {
                                        action = Some((Some(0.25), false, false));
                                    }
                                    if ui.small_button("0.5×").on_hover_text("Half speed on highlighted range").clicked() {
                                        action = Some((Some(0.5), false, false));
                                    }
                                    if ui.small_button("2×").on_hover_text("Fast 2× on highlighted range").clicked() {
                                        action = Some((Some(2.0), false, false));
                                    }
                                    if ui.small_button("4×").on_hover_text("Fire 4× on highlighted range").clicked() {
                                        action = Some((Some(4.0), false, false));
                                    }
                                    if ui.small_button("◀ Rev").on_hover_text("Reverse highlighted range").clicked() {
                                        action = Some((Some(-1.0), false, false));
                                    }
                                    if ui.small_button("\u{E4F6}").on_hover_text("Clear range (Alt+X)").clicked() {
                                        action = Some((None, false, true));
                                    }
                                });
                            });
                    });
                if let Some((spd, frz, clr)) = action {
                    if frz {
                        self.freeze_range(ra, rb);
                    } else if let Some(s) = spd {
                        self.retime_range(ra, rb, s);
                    } else if clr {
                        self.tracks.range = None;
                        self.tracks.range_anchor = None;
                    }
                }
            }
        }
    }
}
