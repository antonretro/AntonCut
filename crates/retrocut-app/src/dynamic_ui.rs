//! Moves made in one go: a punch-in at the playhead, and the picture
//! pulsing or shaking on every beat of the music underneath.

use crate::App;
use retrocut_core::motion::{Ease, Keyframe, Transform};
use retrocut_core::{ClipId, Time};

/// What happens on each beat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum BeatMove {
    /// A small zoom that eases back.
    Pulse,
    /// A quick jolt sideways and back.
    Shake,
}

/// Keyframes for `beats` (seconds from the clip's start) within `len`.
pub(crate) fn beat_keys(beats: &[f64], len: f64, kind: BeatMove, base: Transform) -> Vec<Keyframe> {
    let t = Time::from_secs;
    let mut keys = Vec::new();
    let mut last_end = -1.0;
    for (i, b) in beats.iter().enumerate() {
        let b = *b;
        // Beats closer than this make a mess; skip to the next.
        if b < 0.0 || b + 0.2 > len || b < last_end {
            continue;
        }
        let hit = match kind {
            BeatMove::Pulse => Transform { scale: base.scale * 1.07, ..base },
            BeatMove::Shake => {
                let side = if i % 2 == 0 { 0.012 } else { -0.012 };
                Transform { pos: [base.pos[0] + side, base.pos[1] + side * 0.5], rotation: base.rotation + side * 60.0, scale: base.scale * 1.03, ..base }
            }
        };
        let back = if kind == BeatMove::Pulse { 0.22 } else { 0.12 };
        keys.push(Keyframe { at: t(b), value: hit, ease: Ease::EaseOut });
        keys.push(Keyframe { at: t(b + back), value: base, ease: Ease::Linear });
        last_end = b + back + 0.02;
    }
    keys
}

impl App {
    /// The clip to change: the selected one, else the main-track clip under the playhead.
    fn target_clip(&self) -> Option<ClipId> {
        self.selected.or_else(|| self.project.timeline.span_at(self.playhead).map(|s| s.id))
    }

    /// Zoom in fast at the playhead and stay in (Ctrl+K "Punch in").
    pub(crate) fn punch_in_at_playhead(&mut self) {
        let Some(id) = self.target_clip() else {
            self.status = "Put the playhead over a clip (or select one) to punch in.".into();
            return;
        };
        let Some((start, len)) = crate::tracking_ui::span(&self.project, id) else { return };
        let local = self.playhead - start;
        if local < Time::ZERO || local > len {
            self.status = "The playhead isn't over that clip.".into();
            return;
        }
        let in_at = (local + Time::from_secs(0.15)).min(len);
        let done = self.edit("Punch in", |t| {
            let m = t.motion_mut(id).ok_or(retrocut_core::EditError::NoSuchClip(id))?;
            let now = m.at(local.secs());
            m.add_key(local, now);
            m.add_key(in_at, Transform { scale: now.scale * 1.3, ..now });
            for k in m.keys.iter_mut().filter(|k| k.at == local) {
                k.ease = Ease::EaseOut;
            }
            Ok(())
        });
        if done.is_some() {
            self.status = "Punched in at the playhead (130%). Ctrl+Z to undo.".into();
        }
    }

    /// Pulse or shake the selected clips (or the main-track clip under the
    /// playhead) on every beat of the music under them.
    pub(crate) fn move_on_beats(&mut self, kind: BeatMove) {
        let mut ids = self.selection();
        if ids.is_empty() {
            ids.extend(self.target_clip());
        }
        let mut changed = 0;
        let mut skipped = 0;
        let mut bpm = 0.0;
        let mut plans = Vec::new();
        for id in ids {
            let Some((start, len)) = crate::tracking_ui::span(&self.project, id) else { continue };
            let (a, b) = (start.secs(), (start + len).secs());
            let Some(music) = crate::beats_ui::music_under(&self.project, a, b) else { continue };
            let Some(beats) = crate::beats_ui::clip_beats(&self.project, music) else { continue };
            bpm = beats.bpm;
            let Some(m) = self.project.timeline.motion(id) else { continue };
            if m.is_animated() {
                // Keep moves already made by hand.
                skipped += 1;
                continue;
            }
            let local: Vec<f64> = beats.beats.iter().map(|t| t - a).collect();
            let keys = beat_keys(&local, len.secs(), kind, m.base);
            if !keys.is_empty() {
                plans.push((id, keys));
            }
        }
        if plans.is_empty() {
            self.status = if skipped > 0 {
                "Those clips already move (keyframes): clear their motion first.".into()
            } else {
                "No music with a steady beat under these clips: put a song on a sound row first.".into()
            };
            return;
        }
        let what = if kind == BeatMove::Pulse { "Pulse on the beat" } else { "Shake on the beat" };
        self.edit(what, |t| {
            for (id, keys) in &plans {
                if let Some(m) = t.motion_mut(*id) {
                    m.keys = keys.clone();
                    changed += 1;
                }
            }
            Ok::<(), retrocut_core::EditError>(())
        });
        self.status = format!(
            "{what}: {changed} clip(s) at {bpm:.0} BPM{}.",
            if skipped > 0 { format!(", {skipped} left alone (they already move)") } else { String::new() }
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pulse_on_each_beat_returns_to_rest() {
        let base = Transform::default();
        let keys = beat_keys(&[0.5, 1.0, 1.5, 1.9], 2.0, BeatMove::Pulse, base);
        // The last beat is too near the end; the others hit and come back.
        assert_eq!(keys.len(), 6);
        assert!(keys[0].value.scale > 1.0);
        assert_eq!(keys[1].value, base);
        let shake = beat_keys(&[0.5, 1.0], 2.0, BeatMove::Shake, base);
        assert!(shake[0].value.pos[0] > 0.0 && shake[2].value.pos[0] < 0.0);
    }
}
