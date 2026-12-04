//! Keyboard shortcuts: every key and key combination the editor answers to.
//! Moved out of main.rs (refactor, Nov 20); nothing changed.

use crate::*;

impl App {
    /// A click on nothing (empty panel, the space around the viewer, the bar
    /// gaps) lets go of every selected clip, title, transition and marker.
    /// Clicks on buttons, fields, the timeline or the viewer are theirs, and
    /// a click that only closes an open menu keeps the selection.
    pub(crate) fn deselect_on_empty_click(&mut self, ctx: &egui::Context) {
        let clicked = ctx.input(|i| i.pointer.primary_clicked() && !i.modifiers.shift && !i.modifiers.command);
        if !clicked || ctx.memory(|m| m.any_popup_open()) {
            return;
        }
        let on_nothing = ctx.viewport(|v| {
            let w = &v.interact_widgets;
            w.clicked.is_none() && w.drag_started.is_none() && w.dragged.is_none() && w.drag_stopped.is_none()
        });
        if !on_nothing {
            return;
        }
        let had = self.selected.is_some() || !self.tracks.multi.is_empty() || self.ti.selected.is_some() || self.t.selected.is_some() || !self.tracks.markers.is_empty();
        if had {
            self.selected = None;
            self.tracks.multi.clear();
            self.tracks.markers.clear();
            self.ti.selected = None;
            self.t.selected = None;
            self.av.selected = None;
            self.status = "Nothing selected".into();
        }
    }

    pub(crate) fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() || self.h.setup.is_some() {
            return;
        }
        let (del, split, undo, redo, save, save_as, open, left, right, home, end) = ctx.input(|i| {
            let cmd = i.modifiers.command;
            (
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                cmd && i.key_pressed(Key::B),
                cmd && !i.modifiers.shift && i.key_pressed(Key::Z),
                cmd && (i.key_pressed(Key::Y) || (i.modifiers.shift && i.key_pressed(Key::Z))),
                cmd && !i.modifiers.shift && i.key_pressed(Key::S),
                cmd && i.modifiers.shift && i.key_pressed(Key::S),
                cmd && i.key_pressed(Key::O),
                i.modifiers.alt && i.key_pressed(Key::ArrowLeft),
                i.modifiers.alt && i.key_pressed(Key::ArrowRight),
                i.key_pressed(Key::Home),
                i.key_pressed(Key::End),
            )
        });
        if ctx.input(|i| i.key_pressed(Key::Space)) {
            self.toggle_play();
        }
        if ctx.input(|i| i.modifiers.command && !i.modifiers.alt && !i.modifiers.shift && i.key_pressed(Key::L)) {
            self.loop_play = !self.loop_play;
            self.status = if self.loop_play { "Loop playback on: it plays again from the start at the end." } else { "Loop playback off." }.into();
        }
        if ctx.input(|i| i.key_pressed(Key::F9)) {
            self.toggle_game_recording();
        }
        // Tab: focus layout. The side panels go, so the viewer and the
        // timeline get the whole window; Tab again brings them back.
        // Used up here, so it doesn't also move the keyboard focus to a button.
        // Tab is taken out of the input before egui sees it (see
        // `raw_input_hook`), so it doesn't also move the keyboard focus.
        if std::mem::take(&mut self.tab_pressed) {
            self.toggle_focus_layout();
        }
        if ctx.input(|i| (!i.modifiers.command && !i.modifiers.alt && i.key_pressed(Key::F12)) || (self.viewer_fullscreen && i.key_pressed(Key::Escape))) {
            self.viewer_fullscreen = !self.viewer_fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.viewer_fullscreen));
        }
        if !self.viewer_fullscreen && ctx.input(|i| i.key_pressed(Key::F11)) {
            let fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Comma)) {
            self.h.prefs = true;
        }
        if self.page == Page::Look && ctx.input(|i| i.key_pressed(Key::Backslash)) {
            self.lk.compare = !self.lk.compare;
            self.rev += 1;
        }
        let (group, link, fit, transition, copy_attrs, paste_attrs, insert_gap) = ctx.input(|i| {
            let m = i.modifiers;
            (
                !m.command && !m.alt && i.key_pressed(Key::G),
                m.command && m.alt && i.key_pressed(Key::L),
                m.shift && !m.command && i.key_pressed(Key::Z),
                m.command && !m.shift && i.key_pressed(Key::T),
                m.command && m.alt && i.key_pressed(Key::C),
                m.command && m.alt && i.key_pressed(Key::V),
                m.alt && !m.command && !m.shift && i.key_pressed(Key::W),
            )
        });
        // Ctrl+C / Ctrl+V reach the app as Copy and Paste events, not keys.
        // With Alt held they are Copy / Paste Attributes, handled below.
        let (copy_clips, paste_text, cut_clips) = ctx.input(|i| {
            let plain = !i.modifiers.alt;
            let copy = plain && i.events.iter().any(|e| matches!(e, egui::Event::Copy));
            let cut = plain && i.events.iter().any(|e| matches!(e, egui::Event::Cut));
            let paste = i.events.iter().find_map(|e| match e {
                egui::Event::Paste(text) if plain => Some(text.clone()),
                _ => None,
            });
            (copy || cut, paste, cut)
        });
        if copy_clips {
            self.copy_clips(ctx);
        }
        // Ctrl+X: what was just copied leaves the timeline.
        if cut_clips && !self.selection().is_empty() {
            self.delete_selected();
            self.status = "Cut: Ctrl+V puts it back at the playhead.".into();
        }
        if let Some(text) = paste_text {
            // Text from somewhere else is not clips: nothing to do with it.
            if let Some(board) = retrocut_core::Clipboard::from_text(&text) {
                self.paste_clips(&board);
            }
        }
        if copy_attrs {
            if let Some(id) = self.selected.or_else(|| self.look_target()) {
                self.copy_attributes(id);
            }
        }
        if paste_attrs {
            self.paste_attributes(self.selected);
        }
        if transition {
            self.add_default_transition();
        }
        if insert_gap {
            self.insert_gap_at_playhead(1.0);
        }
        if group {
            self.group_selection();
        }
        if link {
            // With several clips selected it glues them (as the menu and the
            // Learn page say); with one, it links or unlinks its sound.
            let ids = self.selection();
            if ids.len() >= 2 {
                self.edit("Linked selected clips", |t| {
                    t.link_selection(&ids);
                    Ok(())
                });
                self.status = format!("Linked {} items — moving any of them moves them together", ids.len());
            } else {
                self.toggle_link();
            }
        }
        if fit {
            self.zoom_to_fit();
        }
        // Ctrl + / Ctrl − zoom the timeline around the playhead. "+" comes in
        // as Equals or Plus depending on the keyboard layout. egui's own
        // Ctrl +/− UI zoom is turned off at start so the two don't fight.
        let (zoom_in, zoom_out, snap) = ctx.input(|i| {
            let m = i.modifiers;
            (
                m.command && (i.key_pressed(Key::Equals) || i.key_pressed(Key::Plus)),
                m.command && i.key_pressed(Key::Minus),
                // Not while dragging: then holding N flips snapping just for that drag.
                !m.command && !m.alt && !m.shift && i.key_pressed(Key::N) && !i.pointer.primary_down(),
            )
        });
        if zoom_in {
            self.zoom_timeline(1.25, None);
        }
        if zoom_out {
            self.zoom_timeline(1.0 / 1.25, None);
        }
        if snap {
            self.toggle_snapping();
        }
        if del {
            // A range marked with I and O is deleted only with the Range tool,
            // or when nothing else is selected: a clip picked afterwards is
            // what the person means to delete.
            let avatar_picked = self.av.selected.is_some_and(|(e, _)| e == self.epoch);
            let picked = !self.selection().is_empty() || self.ti.selected.is_some() || self.t.selected.is_some() || avatar_picked || !self.tracks.markers.is_empty();
            let range = self.tracks.range.filter(|_| self.tool == edit_tools::EditTool::Range || !picked);
            if let Some((ra, rb)) = range {
                self.tracks.range = None;
                self.delete_range(ra, rb);
            } else if !self.tracks.markers.is_empty() {
                self.delete_selected_markers();
            } else if !self.delete_selected_avatar() && !self.delete_selected_title() && !self.delete_selected_transition() {
                self.delete_selected();
            }
        }
        if split {
            self.split();
        }
        // E: smooth the picked keyframes (the Ease button).
        if ctx.input(|i| !i.modifiers.command && !i.modifiers.alt && !i.modifiers.shift && i.key_pressed(Key::E)) {
            self.ease_keyframes();
        }
        // B alone picks the Blade tool; B again (or Esc) puts it away.
        let (b, esc) = ctx.input(|i| (!i.modifiers.command && !i.modifiers.alt && i.key_pressed(Key::B), i.key_pressed(Key::Escape)));
        if b && self.tool != edit_tools::EditTool::Blade {
            self.tool = edit_tools::EditTool::Blade;
            self.status = "Blade (B) — click a clip to cut it there. B again or Esc to finish; Ctrl+B cuts at the playhead".into();
        } else if (b || esc) && self.tool == edit_tools::EditTool::Blade {
            self.tool = edit_tools::EditTool::Select;
            self.status = "Selection mode (A)".into();
        }
        if undo {
            self.undo();
        }
        if redo {
            self.redo();
        }
        if save {
            self.save(false);
        }
        if save_as {
            self.save(true);
        }
        if open {
            self.open_dialog();
        }
        if left {
            self.nudge(-1);
        }
        if right {
            self.nudge(1);
        }
        if home {
            self.seek(Time::ZERO);
        }
        if end {
            self.seek(self.project.timeline.duration());
        }
        // DaVinci Resolve compatible shortcuts: A/T tools, J/K/L shuttle, I/O marks, M marker,
        // Ctrl+Shift+[/] ripple trim, Shift+V select at playhead, Alt+Y select forward, Arrow stepping.
        let (tool_a, tool_t, tool_r, tool_p, key_f, alt_g, key_j, key_k, key_l, key_i, key_o, clear_io, key_m, trim_s, trim_e, sel_v, sel_y, step_l, step_r, step_fl, step_fr) = ctx.input(|i| {
            let m = i.modifiers;
            let bare = !m.command && !m.alt && !m.shift;
            (
                bare && i.key_pressed(Key::A),
                bare && i.key_pressed(Key::T),
                bare && i.key_pressed(Key::R),
                bare && i.key_pressed(Key::P),
                bare && i.key_pressed(Key::F),
                m.alt && !m.command && i.key_pressed(Key::G),
                bare && i.key_pressed(Key::J),
                bare && i.key_pressed(Key::K),
                bare && i.key_pressed(Key::L),
                bare && i.key_pressed(Key::I),
                bare && i.key_pressed(Key::O),
                m.alt && !m.command && i.key_pressed(Key::X),
                bare && i.key_pressed(Key::M),
                m.command && m.shift && i.key_pressed(Key::OpenBracket),
                m.command && m.shift && i.key_pressed(Key::CloseBracket),
                m.shift && !m.command && !m.alt && i.key_pressed(Key::V),
                m.alt && !m.command && i.key_pressed(Key::Y),
                bare && i.key_pressed(Key::ArrowLeft),
                bare && i.key_pressed(Key::ArrowRight),
                m.shift && !m.command && !m.alt && i.key_pressed(Key::ArrowLeft),
                m.shift && !m.command && !m.alt && i.key_pressed(Key::ArrowRight),
            )
        });
        // Ctrl+A: every clip and title on the timeline (not while typing in a text box).
        if !ctx.wants_keyboard_input() && ctx.input(|i| i.modifiers.command && !i.modifiers.shift && !i.modifiers.alt && i.key_pressed(Key::A)) {
            self.select_all_clips();
        }
        if tool_a {
            self.tool = edit_tools::EditTool::Select;
            self.status = "Selection mode (A)".into();
        }
        if tool_t {
            self.tool = edit_tools::EditTool::Trim;
            self.status = "Trim Edit mode (T) — drag edges to Ripple, cuts to Roll, Alt+drag to Slip, Shift+Alt+drag to Slide".into();
        }
        if tool_r {
            self.tool = edit_tools::EditTool::Range;
            self.status = "Range Selection mode (R) — drag a range, then press Delete to ripple-cut".into();
        }
        if tool_p {
            self.tool = edit_tools::EditTool::Position;
            self.status = "Position mode (P) — drag storyline clips to any time leaving Gap Clips behind".into();
        }
        if key_f {
            self.freeze_frame_at_playhead(2.0);
        }
        if alt_g {
            self.compound_selection();
        }
        if key_k {
            self.shuttle = 0;
            self.stop_playback();
        } else if key_l {
            self.shuttle = if self.shuttle <= 0 { 1 } else { (self.shuttle * 2).min(4) };
            if !self.player.is_playing() {
                self.toggle_play();
            }
            self.status = format!("Shuttle {}x", self.shuttle);
        } else if key_j {
            self.shuttle = if self.shuttle >= 0 { -1 } else { (self.shuttle * 2).max(-4) };
            self.stop_playback();
            self.step_frames((self.shuttle as i64) * 2);
            self.status = format!("Shuttle {}x", self.shuttle);
        }
        if key_i {
            self.mark_in = Some(self.playhead);
            if let (Some(a), Some(b)) = (self.mark_in, self.mark_out) {
                if b > a {
                    self.tracks.range = Some((a, b));
                }
            }
            self.status = format!("Marked In at {}", self.playhead.timecode());
        }
        if key_o {
            self.mark_out = Some(self.playhead);
            if let (Some(a), Some(b)) = (self.mark_in, self.mark_out) {
                if b > a {
                    self.tracks.range = Some((a, b));
                }
            }
            self.status = format!("Marked Out at {}", self.playhead.timecode());
        }
        if clear_io {
            self.mark_in = None;
            self.mark_out = None;
            self.tracks.range = None;
            self.tracks.range_anchor = None;
            self.status = "Cleared In/Out marks".into();
        }
        if key_m {
            self.add_marker_at_playhead();
        }
        if trim_s {
            self.ripple_trim_to_playhead(true);
        }
        if trim_e {
            self.ripple_trim_to_playhead(false);
        }
        if sel_v {
            self.select_at_playhead();
        }
        if sel_y {
            self.select_forward();
        }
        if step_l {
            self.step_frames(-1);
        }
        if step_r {
            self.step_frames(1);
        }
        if step_fl {
            self.step_frames(-30);
        }
        if step_fr {
            self.step_frames(30);
        }
    }
}
