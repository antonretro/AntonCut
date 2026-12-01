//! Push: change or add a voice clip and the rest of its section moves with
//! it. Making a voice clip longer pushes the voice and gameplay after it
//! along (the gameplay at that spot grows to cover) and the black section
//! clip on the main track grows to match; making it shorter pulls them back
//! (Tighten & close up). A new recording that would land on another voice
//! clip makes room first. Music is never chopped, only fitted at the end.
//! With Push off, everything works as before.

use crate::App;
use eframe::egui::{self, Color32, Ui};
use retrocut_core::timeline::{lane_is_sound, Connected};
use retrocut_core::{ClipId, MediaId, Time, Timeline};

impl App {
    /// The switch in the timeline bar.
    pub(crate) fn push_button(&mut self, ui: &mut Ui) {
        let on = self.x.settings.push_mode;
        let text = egui::RichText::new("\u{E064} Push").size(11.5).color(if on { Color32::WHITE } else { crate::DIM });
        let fill = if on { crate::accent().linear_multiply(0.55) } else { Color32::TRANSPARENT };
        let resp = ui.add(egui::Button::new(text).fill(fill).corner_radius(4.0)).on_hover_text(
            "Push: lengthen, shorten or add a voice clip and the rest of its section moves with it: the voice and gameplay after it, and the black section clip. Music stays whole. Off: clips change on their own",
        );
        if resp.clicked() {
            self.x.settings.push_mode = !on;
            self.x.settings.save();
            self.status = if !on { "Push is on: changing a voice clip moves the rest of its section with it.".into() } else { "Push is off: clips change on their own again.".into() };
        }
    }

}

/// Which clips Push moves for a voice clip on `voice_lane`: that voice row,
/// the picture rows and sound tied to a picture; not other sound rows
/// (music, which stays whole).
pub(crate) fn moves(voice_lane: i32) -> impl Fn(&Connected) -> bool {
    move |c: &Connected| c.lane == voice_lane || c.linked || !lane_is_sound(c.lane)
}

/// After the sound clip `id` was trimmed from `before` to `next`: pushes or
/// pulls the rest of its section to match. `end`: its end was trimmed (not
/// its start).
pub(crate) fn after_trim(next: &mut Timeline, before: &Timeline, id: ClipId, end: bool, media_len: impl Fn(MediaId) -> Time) -> Result<(), retrocut_core::EditError> {
    let span = |t: &Timeline| t.connected.iter().find(|c| c.id == id).and_then(|c| t.connected_start(c).map(|s| (c.lane, s, s + c.duration)));
    let (Some((lane, s0, e0)), Some((_, s1, e1))) = (span(before), span(next)) else { return Ok(()) };
    let cut = moves(lane);
    if end {
        if e1 > e0 {
            next.open_up(e0, e1 - e0, Some(id), cut, media_len)
        } else if e1 < e0 {
            next.close_up(e1, e0, cut)
        } else {
            Ok(())
        }
    } else if s1 < s0 {
        // Longer at the start: room is made at its old start, and it moves
        // along so it begins where it did.
        let d = s0 - s1;
        next.open_up(s0, d, Some(id), cut, media_len)?;
        next.move_connected(id, s1 + d, None)
    } else if s1 > s0 {
        next.close_up(s0, s1, cut)
    } else {
        Ok(())
    }
}
