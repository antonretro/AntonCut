//! Groups ("sections") and linked sound on the Edit page.
//!
//! A section is a named run of storyline clips. It is never closed up like a
//! compound clip: everything inside stays editable. Sections show as
//! coloured bands above the tracks and in a list; click one to jump there.

use crate::{strip, App, accent, BG2, DIM, TEXT};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use retrocut_core::{ClipId, GroupId, Time};

pub const COLOURS: [Color32; 8] = [
    Color32::from_rgb(232, 120, 40),
    Color32::from_rgb(70, 150, 230),
    Color32::from_rgb(90, 190, 110),
    Color32::from_rgb(200, 90, 200),
    Color32::from_rgb(230, 200, 60),
    Color32::from_rgb(60, 200, 200),
    Color32::from_rgb(230, 80, 90),
    Color32::from_rgb(150, 130, 230),
];

pub fn colour(i: u8) -> Color32 {
    COLOURS[i as usize % COLOURS.len()]
}

#[derive(Default)]
pub struct State {
    /// The other end of a Shift+click range on the storyline.
    pub from: Option<ClipId>,
    /// Scroll the timeline to this x (pixels from its start) next frame.
    pub scroll_to: Option<f32>,
    /// Width of the visible part of the timeline, for zoom to fit.
    pub view_width: f32,
    pub show: bool,
    renaming: Option<(GroupId, String)>,
    /// Focus mode: the section opened on its own (double-click it). The
    /// timeline zooms to it, dims the rest, and shows its start and end
    /// lines, which can be dragged to make it shorter or longer.
    pub focus: Option<GroupId>,
    /// While a focus line is dragged: is it the end line, and how far (s).
    pub focus_drag: Option<(bool, f64)>,
}

/// Seconds of silence kept after a section's voice before the next one.
pub const TOP10_TAIL: f64 = 0.6;

/// The Top 10 template's layout for this project: a dark footage slot
/// (a built-in background, so it stretches to any length) and the
/// "Switch Top 10 Hero" number card for 3 seconds.
pub fn top10_layout(project: &mut retrocut_core::project::Project) -> retrocut_core::top10::Layout {
    let f = project.format();
    let fps = f.fps_num.max(1) as f64 / f.fps_den.max(1) as f64;
    let bg = crate::backgrounds_ui::from_kind("colour", Some("#17171B"), None).expect("a plain colour background");
    let slot_media = project.add_media(crate::backgrounds_ui::media_item(bg, (f.width, f.height), fps));
    let card = retrocut_core::titles::preset("top10_switch_card").map(|(_, look)| (look, Time::from_secs(3.0)));
    retrocut_core::top10::Layout { slot_media, slot_name: "Footage slot".into(), slot_len: Time::from_secs(8.0), card }
}

impl App {
    /// Build the Top 10 template from the script's # headings (a 10-entry
    /// starting script is written first if there are none).
    pub(crate) fn build_top10(&mut self) {
        if retrocut_core::top10::entries(&self.project.script).is_empty() {
            self.project.script = retrocut_core::top10::skeleton(10);
            self.dirty = true;
        }
        let list = retrocut_core::top10::entries(&self.project.script);
        let layout = top10_layout(&mut self.project);
        if let Some(built) = self.edit("Built the Top 10 template", |t| t.build_top10(&list, &layout)) {
            self.s.show = true;
            self.status = format!("Made {} sections from the script. Click one, record its voiceover there, then press Fit to voice.", built.len());
        }
    }

    /// Make every section as long as the voice recorded in it.
    pub(crate) fn fit_sections_to_voice(&mut self) {
        match self.edit("Fitted sections to their voice", |t| t.fit_all_sections_to_voice(Time::from_secs(TOP10_TAIL))) {
            Some(0) => self.status = "No voice found in any section yet. Record at the start of a section first.".into(),
            Some(n) => self.status = format!("Fitted {n} sections to their voiceover."),
            None => {}
        }
    }
    /// The storyline clips selected now: a Shift+click range, or one clip.
    pub(crate) fn selection(&self) -> Vec<ClipId> {
        if !self.tracks.multi.is_empty() {
            return self.tracks.multi.clone();
        }
        let tl = &self.project.timeline;
        let Some(Ok(b)) = self.selected.map(|id| tl.index_of(id)) else { return self.selected.into_iter().collect() };
        let a = self.s.from.and_then(|id| tl.index_of(id).ok()).unwrap_or(b);
        tl.clips[a.min(b)..=a.max(b)].iter().map(|c| c.id).collect()
    }

    /// A click on a clip. With Shift held on the storyline it extends the selection.
    pub(crate) fn click_clip(&mut self, hit: Option<ClipId>, shift: bool) {
        self.click_clip_with(hit, shift, false);
    }

    /// A click with modifiers: Shift selects everything from the last
    /// clicked clip to this one (on the storyline, or along one connected
    /// row); Ctrl adds or removes just this clip.
    pub(crate) fn click_clip_with(&mut self, hit: Option<ClipId>, shift: bool, ctrl: bool) {
        if ctrl && !shift {
            if let Some(id) = hit.filter(|id| !self.clip_locked(*id)) {
                if self.tracks.multi.is_empty() {
                    if let Some(prev) = self.selected.filter(|p| *p != id) {
                        self.tracks.multi.push(prev);
                    }
                }
                if let Some(at) = self.tracks.multi.iter().position(|m| *m == id) {
                    self.tracks.multi.remove(at);
                    self.selected = self.tracks.multi.last().copied();
                } else {
                    self.tracks.multi.push(id);
                    self.selected = Some(id);
                }
                self.s.from = self.selected;
                let n = self.tracks.multi.len().max(1);
                self.status = format!("{n} clip{} selected (Ctrl+click adds or removes one).", if n == 1 { "" } else { "s" });
            }
            return;
        }
        if shift {
            if let (Some(a), Some(b)) = (self.selected, hit) {
                let tl = &self.project.timeline;
                let range: Vec<ClipId> = match (tl.index_of(a), tl.index_of(b)) {
                    (Ok(i), Ok(j)) => tl.clips[i.min(j)..=i.max(j)].iter().map(|c| c.id).collect(),
                    _ => {
                        // Along one connected row, by time.
                        let row = |id| tl.connected.iter().find(|c| c.id == id).and_then(|c| Some((c.lane, tl.connected_start(c)?)));
                        match (row(a), row(b)) {
                            (Some((la, ta)), Some((lb, tb))) if la == lb => {
                                let (lo, hi) = if ta <= tb { (ta, tb) } else { (tb, ta) };
                                tl.connected.iter().filter(|c| c.lane == la && tl.connected_start(c).is_some_and(|t| t >= lo && t <= hi)).map(|c| c.id).collect()
                            }
                            _ => Vec::new(),
                        }
                    }
                };
                if range.len() > 2 {
                    let mut multi = std::mem::take(&mut self.tracks.multi);
                    for id in range {
                        if !multi.contains(&id) && !self.clip_locked(id) {
                            multi.push(id);
                        }
                    }
                    self.tracks.multi = multi;
                }
            }
        }
        // Clips on a locked track can't be selected, so nothing can move,
        // trim or delete them by way of the selection.
        let hit = match hit {
            Some(id) if self.clip_locked(id) => {
                self.status = "That clip's track is locked. Unlock it on its header to change it.".into();
                None
            }
            h => h,
        };
        if shift {
            if let Some(id) = hit {
                if self.tracks.multi.is_empty() {
                    if let Some(prev) = self.selected {
                        self.tracks.multi.push(prev);
                    }
                }
                if !self.tracks.multi.contains(&id) {
                    self.tracks.multi.push(id);
                }
            }
        } else {
            self.tracks.multi.clear();
        }
        let on_storyline = |id: Option<ClipId>| id.is_some_and(|id| self.project.timeline.index_of(id).is_ok());
        if shift && on_storyline(hit) && on_storyline(self.selected) {
            self.s.from = self.s.from.or(self.selected);
        } else {
            self.s.from = hit;
        }
        self.selected = hit;
    }

    fn select_range(&mut self, first: usize, last: usize) {
        let tl = &self.project.timeline;
        self.s.from = tl.clips.get(first).map(|c| c.id);
        self.selected = tl.clips.get(last).map(|c| c.id);
    }

    pub(crate) fn group_selection(&mut self) {
        let clips: Vec<ClipId> = self.selection().into_iter().filter(|id| self.project.timeline.index_of(*id).is_ok()).collect();
        if clips.is_empty() {
            self.status = "Select clips first (Shift+click to select several), then press G.".into();
            return;
        }
        let name = format!("Section {}", self.project.timeline.groups.len() + 1);
        if let Some(id) = self.edit("Grouped into a section", |t| t.make_group(&name, &clips)) {
            self.s.show = true;
            self.s.renaming = Some((id, name));
        }
    }

    /// Create or open a Compound Clip (`Alt+G`, like FCPX).
    pub(crate) fn compound_selection(&mut self) {
        let clips: Vec<ClipId> = self.selection().into_iter().filter(|id| self.project.timeline.index_of(*id).is_ok()).collect();
        if clips.is_empty() {
            self.status = "Select storyline clips first, then press Alt+G to create a Compound Clip.".into();
            return;
        }
        if let Some(gid) = clips.first().and_then(|c| self.project.timeline.compound_of(*c)).map(|g| g.id) {
            if self.edit("Opened compound clip", |t| t.set_compound(gid, false)).is_some() {
                self.status = "Opened Compound Clip back into editable clips".into();
            }
            return;
        }
        let name = format!("Compound {}", self.project.timeline.groups.len() + 1);
        if let Some(id) = self.edit("Created compound clip", |t| t.make_compound(&name, &clips)) {
            self.s.show = true;
            self.s.renaming = Some((id, name));
            self.status = "Collapsed into a Compound Clip (Alt+G again to open)".into();
        }
    }

    /// Jump the playhead to a section and select it. `zoom` also fits it
    /// to the visible timeline.
    pub(crate) fn jump_to_group(&mut self, id: GroupId, zoom: bool) {
        let Some(span) = self.project.timeline.group_span(id) else { return };
        self.seek(span.start);
        self.select_range(span.first, span.last);
        let secs = (span.end - span.start).secs() as f32;
        if zoom && secs > 0.0 && self.s.view_width > 50.0 {
            self.px_per_sec = (self.s.view_width * 0.9 / secs).clamp(0.25, 400.0);
        }
        self.s.scroll_to = Some((span.start.secs() as f32 * self.px_per_sec - 30.0).max(0.0));
    }

    /// Open one section on its own (focus mode): zoomed to fill the
    /// timeline, the rest dimmed. View only: no clip moves.
    pub(crate) fn focus_group(&mut self, id: GroupId) {
        self.s.focus = Some(id);
        self.s.focus_drag = None;
        self.jump_to_group(id, true);
    }

    /// In focus mode, open the next (+1) or previous (-1) section.
    pub(crate) fn focus_step(&mut self, by: i32) {
        let order: Vec<GroupId> = self.project.timeline.groups_in_order().into_iter().map(|(g, _)| g.id).collect();
        let Some(at) = self.s.focus.and_then(|f| order.iter().position(|g| *g == f)) else { return };
        let to = at as i32 + by;
        if to >= 0 && (to as usize) < order.len() {
            self.focus_group(order[to as usize]);
        }
    }

    /// Fit the whole timeline in view (Shift+Z, like Resolve).
    pub(crate) fn zoom_to_fit(&mut self) {
        let secs = self.project.timeline.duration().secs() as f32;
        if secs > 0.0 && self.s.view_width > 50.0 {
            self.px_per_sec = (self.s.view_width * 0.95 / secs).clamp(0.25, 400.0);
            self.s.scroll_to = Some(0.0);
        }
    }

    /// Link the selected sound in the media pool to the selected clip: it
    /// starts with the clip and is trimmed and split with it.
    pub(crate) fn link_sound(&mut self) {
        let (Some(media), Some(clip)) = (self.lib_selected, self.selected) else {
            self.status = "Select a sound in the media pool and a clip on the timeline, then Link.".into();
            return;
        };
        let Some(m) = self.project.media(media).cloned().filter(|m| m.has_audio) else {
            self.status = "That media has no sound to link.".into();
            return;
        };
        let Some(c) = self.project.timeline.clip(clip).cloned() else {
            self.status = "Select a clip on the main storyline to link the sound to.".into();
            return;
        };
        let len = c.duration.min(m.duration);
        self.edit("Linked sound to clip", |t| {
            let id = t.connect(c.id, Time::ZERO, m.id, &m.name, Time::ZERO, len, -1)?;
            t.set_linked(id, true)
        });
    }

    /// Link or unlink the selected clip (Ctrl+Alt+L, like Resolve):
    /// if a video clip still has embedded audio attached, detach/unlink its
    /// audio first; otherwise toggle link to the storyline anchor.
    pub(crate) fn toggle_link(&mut self) {
        let Some(id) = self.selected else { return };
        if self
            .project
            .timeline
            .clip(id)
            .is_some_and(|c| !c.audio_detached && !c.sound.mute && self.project.media(c.media).is_some_and(|m| m.has_audio))
        {
            self.detach_audio_to_lane(id, -1);
            return;
        }
        if self
            .project
            .timeline
            .connected
            .iter()
            .find(|c| c.id == id)
            .is_some_and(|c| retrocut_core::timeline::is_picture_lane(c.lane) && !c.sound.mute && self.project.media(c.media).is_some_and(|m| m.has_video && m.has_audio))
        {
            self.detach_connected_audio(id, None, None);
            return;
        }
        let Some(now) = self.project.timeline.connected.iter().find(|c| c.id == id).map(|c| c.linked) else {
            self.status = "Select a clip to unlink its audio or link it to the storyline.".into();
            return;
        };
        let what = if now { "Unlinked from its clip" } else { "Linked to its clip: it trims and splits with it now" };
        self.edit(what, |t| t.set_linked(id, !now));
    }

    /// The coloured section bands in the row above the tracks. Returns the
    /// section clicked, if any, and whether it was a double-click.
    pub(crate) fn paint_sections(&self, p: &egui::Painter, row: Rect, lanes: Rect, x_of: impl Fn(Time) -> f32, click: Option<Pos2>) -> Option<GroupId> {
        p.rect_filled(row, 0.0, Color32::from_rgb(23, 23, 27));
        let sel = self.selection();
        let mut hit = None;
        for (g, span) in self.project.timeline.groups_in_order() {
            let (a, b) = (x_of(span.start), x_of(span.end));
            let band = Rect::from_min_max(Pos2::new(a + 1.0, row.top() + 3.0), Pos2::new(b - 1.0, row.bottom() - 3.0));
            let c = colour(g.colour);
            let chosen = g.clips.iter().all(|id| sel.contains(id));
            p.rect_filled(band, 3.0, c.linear_multiply(if chosen { 0.95 } else { 0.6 }));
            if g.compound {
                p.rect_stroke(band, 3.0, Stroke::new(1.5_f32, Color32::WHITE), StrokeKind::Inside);
            }
            let label = if g.compound { format!("▣ {}", g.name) } else { g.name.clone() };
            p.with_clip_rect(band.shrink2(Vec2::new(4.0, 0.0))).text(band.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, &label, FontId::proportional(10.5), Color32::WHITE);
            // A faint wash over the tracks so the section reads at a glance.
            p.rect_filled(Rect::from_min_max(Pos2::new(a, lanes.top()), Pos2::new(b, lanes.bottom())), 0.0, c.linear_multiply(0.025));
            p.line_segment([Pos2::new(a, row.top()), Pos2::new(a, lanes.bottom())], Stroke::new(1.0_f32, c.linear_multiply(0.45)));
            if click.is_some_and(|pos| band.expand(2.0).contains(pos)) {
                hit = Some(g.id);
            }
        }
        hit
    }

    /// The Sections list: every section in order. Click to jump there,
    /// double-click the name to rename, arrows to move a whole section.
    pub(crate) fn sections_panel(&mut self, ui: &mut egui::Ui) {
        let head = strip(ui, crate::theme::HEADER_H, BG2);
        crate::theme::panel_title(ui.painter(), head, "Sections");
        let close_rect = Rect::from_center_size(Pos2::new(head.right() - 16.0, head.center().y), Vec2::new(22.0, 22.0));
        if ui.put(close_rect, egui::Button::new(egui::RichText::new("\u{E4F6}").color(DIM)).frame(false)).on_hover_text("Close Sections panel").clicked() {
            self.s.show = false;
        }
        let groups: Vec<_> = self.project.timeline.groups_in_order().into_iter().map(|(g, s)| (g.clone(), s)).collect();
        let (mut jump, mut zoom, mut up, mut down, mut drop, mut toggle_compound, mut rename, mut focus) = (None, None, None, None, None, None, None, None);
        egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let group = egui::Button::new("Group clips  G");
                if ui.add_enabled(self.selected.is_some(), group).on_hover_text("Shift+click clips to select several first").clicked() {
                    self.group_selection();
                }
                let comp = egui::Button::new("Compound Clip  Alt+G");
                if ui.add_enabled(self.selected.is_some(), comp).on_hover_text("Collapse selected clips into a single Compound Clip (or open an existing one)").clicked() {
                    self.compound_selection();
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Top 10 from script").on_hover_text("One section per # heading in the script (\"# 10. Metroid Dread\"): a footage slot, a number card and a chapter marker.
With no headings yet, a 10-entry script is started for you.").clicked() {
                    self.build_top10();
                }
                if ui
                    .button("Auto Top 10")
                    .on_hover_text("In one go: the sections from the script (if not made yet), the transcribed voice recording dropped into them and fitted, and every section without footage filled from the pool folder named after its game. Sections that already have footage are left alone.")
                    .clicked()
                {
                    self.auto_top10(ui.ctx());
                }
                if ui.button("Sponsor…").on_hover_text("Put a saved sponsor in as its own section (read, logo, lower third, chapter) at the section edge nearest the playhead").clicked() {
                    self.open_sponsors();
                }
                if ui.add_enabled(!groups.is_empty(), egui::Button::new("Fit to voice")).on_hover_text("Make each section as long as the voiceover recorded in it, so the footage lines up. Later sections move, nothing is cut.").clicked() {
                    self.fit_sections_to_voice();
                }
            });
            ui.add_space(6.0);
            if groups.is_empty() {
                ui.label(egui::RichText::new("Group clips into sections like Intro, #10, #9… Outro.\n\nSections stay open: no need to expand them to edit. Click one here to jump straight to it.").color(DIM));
            }
            let here = self.project.timeline.span_at(self.playhead).and_then(|s| self.project.timeline.group_of(s.id)).map(|g| g.id);
            for (i, (g, span)) in groups.iter().enumerate() {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
                let p = ui.painter().with_clip_rect(rect);
                let on = here == Some(g.id);
                p.rect_filled(rect, 3.0, if on { accent().linear_multiply(0.2) } else if resp.hovered() { Color32::from_white_alpha(10) } else { Color32::TRANSPARENT });
                p.rect_filled(Rect::from_min_size(rect.min + Vec2::new(4.0, 6.0), Vec2::new(6.0, 18.0)), 2.0, colour(g.colour));
                p.text(rect.right_center() - Vec2::new(104.0, 0.0), Align2::RIGHT_CENTER, (span.end - span.start).timecode(), FontId::monospace(10.0), DIM);
                if let Some((id, text)) = &mut self.s.renaming {
                    if *id == g.id {
                        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(rect.min + Vec2::new(16.0, 4.0), Pos2::new(rect.right() - 170.0, rect.bottom() - 4.0))));
                        let edit = child.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                        if !edit.has_focus() && !edit.lost_focus() {
                            edit.request_focus();
                        }
                        if edit.lost_focus() {
                            rename = Some((g.id, text.clone(), ui.input(|i| i.key_pressed(egui::Key::Escape))));
                        }
                    }
                }
                if self.s.renaming.as_ref().is_none_or(|(id, _)| *id != g.id) {
                    let title = if g.compound { format!("▣ {}", g.name) } else { g.name.clone() };
                    // Clipped short of the length and buttons, so long names don't run over them.
                    let name_area = Rect::from_min_max(rect.min, Pos2::new(rect.right() - 170.0, rect.bottom()));
                    p.with_clip_rect(name_area).text(rect.left_center() + Vec2::new(16.0, 0.0), Align2::LEFT_CENTER, &title, FontId::proportional(12.5), if on { Color32::WHITE } else { TEXT });
                }
                // Small buttons on the right: collapse/open compound, move up, move down, ungroup.
                let small = |k: f32| Rect::from_center_size(Pos2::new(rect.right() - 12.0 - k * 20.0, rect.center().y), Vec2::new(18.0, 18.0));
                let comp_rect = small(3.0);
                let comp_resp = ui.interact(comp_rect, ui.id().with(("sect-comp", g.id)), Sense::click());
                let comp_col = if g.compound { accent() } else if comp_resp.hovered() { Color32::WHITE } else { DIM };
                p.rect_stroke(comp_rect.shrink(4.0), 2.0, Stroke::new(1.5_f32, comp_col), StrokeKind::Inside);
                if comp_resp.on_hover_text(if g.compound { "Open Compound Clip" } else { "Collapse into Compound Clip (Alt+G)" }).clicked() {
                    toggle_compound = Some((g.id, !g.compound));
                }
                // Edit on its own: the timeline shows just this section.
                let focus_rect = small(4.0);
                let focus_resp = ui.interact(focus_rect, ui.id().with(("sect-focus", g.id)), Sense::click());
                let focused = self.s.focus == Some(g.id);
                let focus_col = if focused { accent() } else if focus_resp.hovered() { Color32::WHITE } else { DIM };
                let fc = focus_rect.center();
                for sx in [-1.0_f32, 1.0] {
                    p.line_segment([fc + Vec2::new(sx * 6.0, -5.0), fc + Vec2::new(sx * 6.0, 5.0)], Stroke::new(1.5_f32, focus_col));
                    p.line_segment([fc + Vec2::new(sx * 6.0, -5.0), fc + Vec2::new(sx * 3.0, -5.0)], Stroke::new(1.5_f32, focus_col));
                    p.line_segment([fc + Vec2::new(sx * 6.0, 5.0), fc + Vec2::new(sx * 3.0, 5.0)], Stroke::new(1.5_f32, focus_col));
                }
                p.circle_filled(fc, 2.0, focus_col);
                if focus_resp.on_hover_text(if focused { "Back to the whole video" } else { "Edit this section on its own: the timeline shows just it" }).clicked() {
                    focus = Some((g.id, !focused));
                }
                for (k, label, tip) in [(2.0, "▲", "Move this section earlier"), (1.0, "▼", "Move this section later"), (0.0, "\u{E4F6}", "Ungroup (the clips stay)")] {
                    let r = ui.interact(small(k), ui.id().with(("sect", g.id, k as i32)), Sense::click());
                    // Drawn, not typed: the UI font has no arrow or cross glyphs.
                    let (c, colour) = (small(k).center(), if r.hovered() { Color32::WHITE } else { DIM });
                    let _ = label;
                    match k as i32 {
                        2 => drop_shape(&p, vec![c + Vec2::new(-5.0, 3.0), c + Vec2::new(5.0, 3.0), c + Vec2::new(0.0, -4.0)], colour),
                        1 => drop_shape(&p, vec![c + Vec2::new(-5.0, -3.0), c + Vec2::new(5.0, -3.0), c + Vec2::new(0.0, 4.0)], colour),
                        _ => {
                            p.line_segment([c + Vec2::new(-4.0, -4.0), c + Vec2::new(4.0, 4.0)], Stroke::new(1.5_f32, colour));
                            p.line_segment([c + Vec2::new(-4.0, 4.0), c + Vec2::new(4.0, -4.0)], Stroke::new(1.5_f32, colour));
                        }
                    }
                    if r.on_hover_text(tip).clicked() {
                        match k as i32 {
                            2 => up = Some(i),
                            1 => down = Some(i),
                            _ => drop = Some(g.id),
                        }
                    }
                }
                if resp.clicked() {
                    jump = Some(g.id);
                }
                if resp.double_clicked() {
                    zoom = Some(g.id);
                    self.s.renaming = Some((g.id, g.name.clone()));
                }
                resp.on_hover_text("Click to jump here. Double-click to rename it and edit it on its own.");
            }
        });
        if let Some(id) = jump {
            self.jump_to_group(id, false);
        }
        if let Some(id) = zoom {
            self.focus_group(id);
        }
        match focus {
            Some((id, true)) => self.focus_group(id),
            Some((_, false)) => {
                self.s.focus = None;
                self.zoom_to_fit();
            }
            None => {}
        }
        // Moving: the section swaps places with its neighbour.
        let swap = |i: usize, j: usize| (groups[i].0.id, groups[j].1.first, groups[j].1.last);
        if let Some(i) = up.filter(|i| *i > 0) {
            let (id, to, _) = swap(i, i - 1);
            self.edit("Moved section earlier", |t| t.move_group(id, to));
            self.jump_to_group(id, false);
        }
        if let Some(i) = down.filter(|i| i + 1 < groups.len()) {
            let (id, _, last) = swap(i, i + 1);
            let size = groups[i].1.last - groups[i].1.first + 1;
            self.edit("Moved section later", |t| t.move_group(id, last + 1 - size));
            self.jump_to_group(id, false);
        }
        if let Some(id) = drop {
            self.edit("Ungrouped (the clips stay)", |t| t.ungroup(id));
        }
        if let Some((id, on)) = toggle_compound {
            let msg = if on { "Collapsed into Compound Clip" } else { "Opened Compound Clip" };
            self.edit(msg, |t| t.set_compound(id, on));
        }
        if let Some((id, name, cancelled)) = rename {
            self.s.renaming = None;
            let name = name.trim().to_string();
            if !cancelled && !name.is_empty() && self.project.timeline.group(id).is_some_and(|g| g.name != name) {
                self.edit("Renamed section", |t| t.rename_group(id, &name));
            }
        }
    }
}

fn drop_shape(p: &egui::Painter, pts: Vec<Pos2>, colour: Color32) {
    p.add(egui::Shape::convex_polygon(pts, colour, Stroke::NONE));
}
