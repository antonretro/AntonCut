//! The Sound page: a mixer (track faders, mute, solo, ducking, master and
//! loudness) and the selected clip's volume, fades and effects.
//!
//! The preview and the export share one mixer, so what you hear here is
//! what ships.

use crate::{App, accent, BG2, DIM, TEXT};
use eframe::egui::{self, Color32};
use retrocut_core::{ClipId, Loudness, Sound, Time, Timeline};
use std::sync::mpsc::{channel, Receiver};

#[derive(Default)]
pub struct State {
    /// The timeline before a run of slider drags, recorded as one undo step.
    before: Option<Timeline>,
    /// A loudness measurement running in the background.
    measuring: Option<Receiver<Result<Option<(f32, f32)>, String>>>,
    /// The last measurement: (LUFS, true peak).
    pub last: Option<(f32, f32)>,
}

/// A lane's name in the mixer.
pub(crate) fn lane_name(lane: i32) -> String {
    match lane {
        0 => "Main audio".into(),
        -1 => "Music & VO".into(),
        l if l < 0 => format!("Audio {}", 1 - l),
        l => format!("Overlay {l} sound"),
    }
}

fn db_text(v: f32) -> String {
    if v <= -59.9 { "-∞ dB".into() } else { format!("{v:+.1} dB") }
}

impl App {
    /// The clip whose sound is edited: the selected clip with sound,
    /// otherwise the storyline clip under the playhead.
    pub(crate) fn sound_target(&self) -> Option<ClipId> {
        let tl = &self.project.timeline;
        let has_audio = |m| self.project.media(m).is_some_and(|x| x.has_audio);
        if let Some(id) = self.selected {
            if tl.clips.iter().any(|c| c.id == id && has_audio(c.media)) || tl.connected.iter().any(|c| c.id == id && has_audio(c.media)) {
                return Some(id);
            }
        }
        let span = tl.span_at(self.playhead.min(tl.duration() - Time::from_frames(1, 600, 1)))?;
        tl.clip(span.id).filter(|c| has_audio(c.media)).map(|c| c.id)
    }

    /// A change to the mix or a clip's sound; a run of them is one undo step.
    fn tweak_sound(&mut self, f: impl FnOnce(&mut Timeline)) {
        if self.sd.before.is_none() {
            self.sd.before = Some(self.project.timeline.clone());
        }
        f(&mut self.project.timeline);
        self.rev += 1;
        self.dirty = true;
    }

    pub(crate) fn settle_sound_edits(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.sd.measuring {
            if let Ok(result) = rx.try_recv() {
                self.sd.measuring = None;
                match result {
                    Ok(Some((i, tp))) => {
                        self.sd.last = Some((i, tp));
                        let target = self.project.timeline.mix.loudness.lufs();
                        self.project.timeline.mix.measured_db = target.map(|t| retrocut_playback::export::loudness_gain(i, t));
                        self.rev += 1;
                        self.dirty = true;
                        self.status = format!("Loudness: {i:.1} LUFS, peaks {tp:.1} dBTP");
                    }
                    Ok(None) => self.status = "The timeline is silent: nothing to measure.".into(),
                    Err(e) => self.status = format!("Could not measure the loudness: {e}"),
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
            }
        }
        if self.sd.before.is_some() && !ctx.is_using_pointer() && !ctx.wants_keyboard_input() {
            let before = self.sd.before.take().unwrap();
            if before != self.project.timeline {
                self.history.record_named(before, "Changed the sound");
                self.status = "Changed the sound".into();
            }
        }
    }

    fn measure_loudness(&mut self) {
        let plan = retrocut_playback::plan(&self.project);
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            tx.send(retrocut_playback::export::measure_loudness(&plan, |_| true)).ok();
        });
        self.sd.measuring = Some(rx);
        self.status = "Measuring the loudness…".into();
    }

    /// Lanes that have sound on them, main first.
    fn sound_lanes(&self) -> Vec<i32> {
        let tl = &self.project.timeline;
        let has_audio = |m| self.project.media(m).is_some_and(|x| x.has_audio);
        let mut lanes: Vec<i32> = Vec::new();
        if tl.clips.iter().any(|c| has_audio(c.media)) {
            lanes.push(0);
        }
        for c in tl.connected.iter().filter(|c| has_audio(c.media)) {
            if !lanes.contains(&c.lane) {
                lanes.push(c.lane);
            }
        }
        lanes.sort_by_key(|l| if *l == 0 { (0, 0) } else if *l < 0 { (1, -*l) } else { (2, *l) });
        lanes
    }

    pub(crate) fn mixer_panel(&mut self, ui: &mut egui::Ui) {
        let head = crate::strip(ui, crate::theme::HEADER_H, BG2);
        crate::theme::panel_title(ui.painter(), head, "Mixer");
        // The whole mix's level while playing. (The mixer adds every clip
        // into one stereo pair, so there is no level per track to show.)
        let meter = egui::Rect::from_min_size(egui::pos2(head.right() - 130.0, head.center().y - 5.0), egui::vec2(118.0, 10.0));
        if meter.left() > head.left() + 80.0 {
            self.meter.paint(ui.painter(), meter);
            ui.interact(meter.expand(3.0), ui.id().with("mixer-meter"), egui::Sense::hover()).on_hover_text(self.meter.tip());
        }
        let lanes = self.sound_lanes();
        // With the names given to the timeline's tracks.
        let names: Vec<String> = lanes.iter().map(|l| self.mixer_lane_name(*l)).collect();
        let mut mix = self.project.timeline.mix.clone();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Auto YouTube Master (-14 LUFS)").on_hover_text("One-click YouTube loudness target, voice clarity, and music ducking").clicked() {
                        self.tweak_sound(|tl| retrocut_core::auto_youtube_master(tl));
                        self.measure_loudness();
                        self.status = "Applied Auto YouTube Mastering (-14 LUFS) & measuring loudness…".into();
                        return;
                    }
                    if ui.button("Balance Music & Voice (-20 dB)").on_hover_text("Drops music to -20 dB or lower, ducks it under speech, and keeps voice louder").clicked() {
                        self.tweak_sound(|tl| retrocut_core::balance_music_and_voice(tl));
                        self.status = "Balanced music (-20 dB) under voice".into();
                        return;
                    }
                    ui.menu_button("Emotive Mix…", |ui| {
                        for (preset, name) in retrocut_core::EmotivePreset::ALL {
                            if ui.button(name).clicked() {
                                self.tweak_sound(|tl| preset.apply(tl));
                                self.measure_loudness();
                                self.status = format!("Applied Emotive Mix: {name}");
                                ui.close_menu();
                            }
                        }
                    });
                });
                ui.add_space(6.0);
                if lanes.is_empty() {
                    ui.label(egui::RichText::new("No sound on the timeline yet.").color(DIM));
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    // Tall faders.
                    ui.spacing_mut().slider_width = 150.0;
                    for (lane, name) in lanes.iter().zip(&names) {
                        let lane = *lane;
                        egui::Frame::new().fill(Color32::from_gray(32)).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
                            ui.set_width(74.0);
                            ui.vertical_centered(|ui| {
                                ui.label(egui::RichText::new(name.as_str()).color(TEXT).small());
                                let mut v = mix.tracks.get(&lane).copied().unwrap_or(0.0);
                                let r = ui.add(egui::Slider::new(&mut v, -60.0..=12.0).vertical().show_value(false));
                                if r.double_clicked() {
                                    v = 0.0;
                                }
                                if v != mix.tracks.get(&lane).copied().unwrap_or(0.0) {
                                    if v == 0.0 { mix.tracks.remove(&lane) } else { mix.tracks.insert(lane, v) };
                                }
                                ui.label(egui::RichText::new(db_text(v)).small().monospace());
                                ui.horizontal(|ui| {
                                    let mut m = mix.muted.contains(&lane);
                                    if ui.toggle_value(&mut m, "M").on_hover_text("Mute this track").changed() {
                                        if m { mix.muted.push(lane) } else { mix.muted.retain(|x| *x != lane) }
                                    }
                                    let mut s = mix.solo.contains(&lane);
                                    if ui.toggle_value(&mut s, "S").on_hover_text("Solo: hear only the soloed tracks").changed() {
                                        if s { mix.solo.push(lane) } else { mix.solo.retain(|x| *x != lane) }
                                    }
                                });
                            });
                        });
                    }
                    egui::Frame::new().fill(Color32::from_gray(40)).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
                        ui.set_width(74.0);
                        ui.vertical_centered(|ui| {
                            ui.label(egui::RichText::new("Master").color(accent()).small());
                            let r = ui.add(egui::Slider::new(&mut mix.master_db, -30.0..=12.0).vertical().show_value(false));
                            if r.double_clicked() {
                                mix.master_db = 0.0;
                            }
                            ui.label(egui::RichText::new(db_text(mix.master_db)).small().monospace());
                        });
                    });
                });
                ui.add_space(12.0);
                ui.label(egui::RichText::new("Ducking").color(TEXT).strong());
                ui.add(egui::Label::new(egui::RichText::new("Clips set to \"Lower under voices\" (on the right) dip by this much while other sound plays.").color(DIM).small()).wrap());
                ui.add(egui::Slider::new(&mut mix.duck_db, 3.0..=30.0).custom_formatter(|v, _| format!("-{v:.0} dB")));
                ui.add_space(12.0);
                ui.label(egui::RichText::new("Loudness").color(TEXT).strong());
                egui::ComboBox::from_id_salt("loudness").selected_text(mix.loudness.name()).width(220.0).show_ui(ui, |ui| {
                    for (l, name) in Loudness::ALL {
                        ui.selectable_value(&mut mix.loudness, l, name);
                    }
                });
                ui.add(egui::Label::new(egui::RichText::new("The export measures the whole mix and brings it to this level, with a limiter so nothing clips.").color(DIM).small()).wrap());
                ui.horizontal(|ui| {
                    let busy = self.sd.measuring.is_some();
                    if ui.add_enabled(!busy && !lanes.is_empty(), egui::Button::new(if busy { "Measuring…" } else { "Measure now" })).on_hover_text("Measure the mix, so the preview plays at the export's level too").clicked() {
                        self.measure_loudness();
                    }
                    if let Some((i, tp)) = self.sd.last {
                        ui.label(egui::RichText::new(format!("{i:.1} LUFS · peak {tp:.1}")).small().monospace());
                    }
                });
                if let (Some(target), Some(g)) = (mix.loudness.lufs(), mix.measured_db) {
                    ui.label(egui::RichText::new(format!("Preview plays {g:+.1} dB to reach {target:.0} LUFS")).color(DIM).small());
                }
            });
        });
        if mix != self.project.timeline.mix {
            if mix.loudness != self.project.timeline.mix.loudness {
                // A new target needs a new measurement.
                mix.measured_db = match (mix.loudness.lufs(), self.sd.last) {
                    (Some(t), Some((i, _))) => Some(retrocut_playback::export::loudness_gain(i, t)),
                    _ => None,
                };
            }
            self.tweak_sound(|t| t.mix = mix);
        }
    }

    pub(crate) fn sound_inspector(&mut self, ui: &mut egui::Ui) {
        let head = crate::strip(ui, crate::theme::HEADER_H, BG2);
        let target = self.sound_target();
        let tl = &self.project.timeline;
        let name = target.and_then(|id| tl.clips.iter().find(|c| c.id == id).map(|c| c.name.clone()).or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| c.name.clone())));
        let length = target.and_then(|id| tl.clips.iter().find(|c| c.id == id).map(|c| c.duration).or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| c.duration)));
        let title = name.map_or("Clip sound".into(), |n| format!("Clip sound  ·  {n}"));
        crate::theme::panel_title(ui.painter(), head, title);
        let (Some(id), Some(length)) = (target, length) else {
            egui::Frame::new().inner_margin(12.0).show(ui, |ui| {
                ui.add(egui::Label::new(egui::RichText::new("Click a clip with sound on the timeline (or move the playhead over one) to change its volume, fades and effects.").color(DIM)).wrap());
            });
            return;
        };
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.sound_sections_for(ui, id, length, true);
            });
        });
    }

    /// A clip's sound as folding sections, for the Inspector's Audio tab.
    pub(crate) fn sound_sections(&mut self, ui: &mut egui::Ui, id: ClipId, on_page: bool) {
        let tl = &self.project.timeline;
        let length = tl.clips.iter().find(|c| c.id == id).map(|c| c.duration).or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| c.duration));
        if let Some(length) = length {
            self.sound_sections_for(ui, id, length, on_page);
        }
    }

    /// The sections themselves, for the Inspector and the Sound page.
    fn sound_sections_for(&mut self, ui: &mut egui::Ui, id: ClipId, length: Time, on_page: bool) {
        let batch_ids: Vec<ClipId> = if self.tracks.multi.len() > 1 && self.tracks.multi.contains(&id) {
            self.tracks.multi.clone()
        } else {
            vec![id]
        };
        if batch_ids.len() > 1 {
            ui.label(egui::RichText::new(format!("⚡ Adjusting audio across {} selected clips", batch_ids.len())).small().color(accent()));
            ui.add_space(4.0);
        }
        let old = self.project.timeline.sound(id).cloned().unwrap_or_default();
        let mut s = old.clone();
        let half = (length.secs() as f32 / 2.0).max(0.1);
        let scope = if on_page { "sound-page" } else { "inspector-audio" };
        for (i, part) in SoundPart::ALL.into_iter().enumerate() {
            let open = crate::inspector_ui::starts_open(on_page, i);
            let differs = part.differs(&s);
            let reset = crate::inspector_ui::section(ui, scope, part.title(), open, Some(differs), |ui| match part {
                SoundPart::Volume => sound_volume(ui, &mut s),
                SoundPart::Fades => sound_fades(ui, &mut s, half),
                SoundPart::CleanUp => sound_clean_up(ui, &mut s),
                SoundPart::Ducking => sound_ducking(ui, &mut s),
            });
            if reset {
                part.reset(&mut s);
            }
        }
        ui.add_space(6.0);
        let has_beat_markers = self.project.timeline.markers.iter().any(|m| m.name.starts_with("Beat "));
        ui.horizontal_wrapped(|ui| {
            if ui.button("🥁 Auto-Detect Beats → Add Markers")
                .on_hover_text("Scans this audio clip's waveform peaks for beats/transients and places snapping markers along the timeline")
                .clicked()
            {
                let beats = self.detect_clip_beats(id);
                let count = beats.len();
                if count > 0 {
                    let existing = self.project.timeline.markers.iter().filter(|m| m.name.starts_with("Beat ")).count();
                    self.edit(&format!("Added {count} beat markers"), |t| {
                        for (i, bt) in beats.iter().enumerate() {
                            t.add_marker(*bt, &format!("Beat {}", existing + i + 1), 2);
                        }
                        Ok(())
                    });
                    self.status = format!("Added {count} beat markers — clips and cuts will snap to them!");
                } else {
                    self.status = "No clear beats found in this clip.".into();
                }
            }
            if ui.add_enabled(has_beat_markers, egui::Button::new("🧹 Clear Beats"))
                .on_hover_text("Remove all auto-detected Beat markers from the timeline")
                .clicked()
            {
                self.edit("Cleared beat markers", |t| {
                    t.markers.retain(|m| !m.name.starts_with("Beat "));
                    Ok(())
                });
                self.status = "Cleared Beat markers from timeline.".into();
            }
        });
        ui.add_space(6.0);
        if ui.add_enabled(!s.is_neutral(), egui::Button::new("Reset")).on_hover_text("Put all of this clip's sound settings back").clicked() {
            s = Sound::default();
        }
        ui.add_space(6.0);
        ui.add(egui::Label::new(egui::RichText::new("Tip: double-click a name to reset it. Press Space to hear the change.").color(DIM).small()).wrap());
        if s != old {
            self.tweak_sound(|t| {
                for &cid in &batch_ids {
                    if let Some(x) = t.sound_mut(cid) {
                        *x = s.clone();
                    }
                }
            });
        }
    }

    /// Detect beat/transient timeline timestamps for a clip using its cached
    /// waveform peaks (or a clean 1.0s rhythmic grid fallback while still loading).
    fn detect_clip_beats(&self, id: ClipId) -> Vec<Time> {
        let tl = &self.project.timeline;
        let info = tl
            .clips
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| tl.span_of(id).ok().map(|sp| (c.media, sp.start, c.source_in, c.duration)))
            .or_else(|| {
                tl.connected
                    .iter()
                    .find(|c| c.id == id)
                    .and_then(|c| tl.connected_start(c).map(|st| (c.media, st, c.source_in, c.duration)))
            });
        let Some((media_id, tl_start, source_in, duration)) = info else {
            return Vec::new();
        };
        let dur_s = duration.secs().max(0.0);
        if dur_s < 0.2 {
            return Vec::new();
        }
        let media_dur_s = self.project.media(media_id).map_or(dur_s, |m| m.duration.secs()).max(0.1);
        let mut beats = Vec::new();
        if let Some(peaks) = self.waves.get(&media_id).filter(|p| !p.is_empty()) {
            let n = peaks.len();
            let start_frac = (source_in.secs() / media_dur_s).clamp(0.0, 1.0);
            let end_frac = ((source_in.secs() + dur_s) / media_dur_s).clamp(start_frac, 1.0);
            let i0 = ((start_frac * n as f64).floor() as usize).min(n - 1);
            let i1 = ((end_frac * n as f64).ceil() as usize).clamp(i0 + 1, n);
            let span_bins = (i1 - i0).max(1);
            let half_win = ((0.35 / dur_s) * span_bins as f64).round().clamp(2.0, 12.0) as usize;
            let mut last_beat_s = -1.0_f64;
            for i in i0..i1 {
                let p = peaks[i];
                if p <= 0.14 {
                    continue;
                }
                let prev = i.checked_sub(1).map_or(0.0, |j| peaks[j]);
                let next = peaks.get(i + 1).copied().unwrap_or(0.0);
                if p < prev || p < next {
                    continue;
                }
                let w0 = i.saturating_sub(half_win).max(i0);
                let w1 = (i + half_win + 1).min(i1);
                let avg = peaks[w0..w1].iter().copied().sum::<f32>() / (w1 - w0).max(1) as f32;
                if p > avg * 1.35 {
                    let local_s = ((i - i0) as f64 / span_bins as f64) * dur_s;
                    if last_beat_s < 0.0 || (local_s - last_beat_s) >= 0.38 {
                        beats.push(tl_start + Time::from_secs(local_s));
                        last_beat_s = local_s;
                    }
                }
            }
        }
        if beats.is_empty() {
            let mut t = 0.0_f64;
            while t < dur_s - 0.15 {
                beats.push(tl_start + Time::from_secs(t));
                t += 1.0;
            }
        }
        beats
    }
}

/// The parts of a clip's sound, one folding section each.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum SoundPart {
    Volume,
    Fades,
    CleanUp,
    Ducking,
}

impl SoundPart {
    pub(crate) const ALL: [SoundPart; 4] = [SoundPart::Volume, SoundPart::Fades, SoundPart::CleanUp, SoundPart::Ducking];

    pub(crate) fn title(self) -> &'static str {
        match self {
            SoundPart::Volume => "Volume",
            SoundPart::Fades => "Fades",
            SoundPart::CleanUp => "Voice and clean-up",
            SoundPart::Ducking => "Ducking",
        }
    }

    /// Put this part of the clip's sound back to the default.
    pub(crate) fn reset(self, s: &mut Sound) {
        let d = Sound::default();
        match self {
            SoundPart::Volume => (s.gain_db, s.mute) = (d.gain_db, d.mute),
            SoundPart::Fades => (s.fade_in, s.fade_out) = (d.fade_in, d.fade_out),
            SoundPart::CleanUp => (s.denoise, s.voice, s.bass, s.treble) = (d.denoise, d.voice, d.bass, d.treble),
            SoundPart::Ducking => s.duck = d.duck,
        }
    }

    /// True when this part isn't at its default.
    pub(crate) fn differs(self, s: &Sound) -> bool {
        let mut d = s.clone();
        self.reset(&mut d);
        d != *s
    }
}

fn sound_volume(ui: &mut egui::Ui, s: &mut Sound) {
    let (l, _) = crate::theme::prop_row(ui, "Volume", s.gain_db != 0.0, |ui| {
        ui.spacing_mut().slider_width = (ui.available_width() - crate::theme::VALUE_W - 64.0).max(40.0);
        ui.add(egui::Slider::new(&mut s.gain_db, -60.0..=12.0).custom_formatter(|v, _| db_text(v as f32)));
        ui.checkbox(&mut s.mute, "Mute");
    });
    if l.on_hover_text("Double-click to reset").double_clicked() {
        s.gain_db = 0.0;
    }
}

fn sound_fades(ui: &mut egui::Ui, s: &mut Sound, half: f32) {
    let (l, _) = crate::theme::prop_row(ui, "Fade in", s.fade_in > 0.0, |ui| ui.add(egui::Slider::new(&mut s.fade_in, 0.0..=half).suffix(" s").max_decimals(2)));
    if l.double_clicked() {
        s.fade_in = 0.0;
    }
    let (l, _) = crate::theme::prop_row(ui, "Fade out", s.fade_out > 0.0, |ui| ui.add(egui::Slider::new(&mut s.fade_out, 0.0..=half).suffix(" s").max_decimals(2)));
    if l.double_clicked() {
        s.fade_out = 0.0;
    }
}

fn sound_clean_up(ui: &mut egui::Ui, s: &mut Sound) {
    crate::theme::prop_row(ui, "Noise removal", s.denoise > 0.0, |ui| {
        ui.add(egui::Slider::new(&mut s.denoise, 0.0..=1.0).custom_formatter(|v, _| if v == 0.0 { "Off".into() } else { format!("{:.0} %", v * 100.0) }))
            .on_hover_text("Takes out steady background noise: fans, hiss, hum");
    });
    crate::theme::prop_row(ui, "Voice", s.voice, |ui| {
        ui.checkbox(&mut s.voice, "Clean up a voice").on_hover_text("Cuts low rumble and evens out loud and quiet words");
    });
    crate::theme::prop_row(ui, "Bass", s.bass != 0.0, |ui| ui.add(egui::Slider::new(&mut s.bass, -12.0..=12.0).custom_formatter(|v, _| format!("{v:+.1} dB"))));
    crate::theme::prop_row(ui, "Treble", s.treble != 0.0, |ui| ui.add(egui::Slider::new(&mut s.treble, -12.0..=12.0).custom_formatter(|v, _| format!("{v:+.1} dB"))));
}

fn sound_ducking(ui: &mut egui::Ui, s: &mut Sound) {
    ui.checkbox(&mut s.duck, "Lower under voices").on_hover_text("This clip dips while any other sound plays (set how far in the mixer). Use it on music.");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_clip_has_no_changed_sound_sections() {
        assert!(SoundPart::ALL.iter().all(|p| !p.differs(&Sound::default())));
    }

    #[test]
    fn mute_marks_volume_and_resetting_it_keeps_the_fades() {
        let mut s = Sound { mute: true, fade_in: 1.0, ..Sound::default() };
        let changed: Vec<SoundPart> = SoundPart::ALL.into_iter().filter(|p| p.differs(&s)).collect();
        assert_eq!(changed, vec![SoundPart::Volume, SoundPart::Fades]);
        SoundPart::Volume.reset(&mut s);
        assert!(!s.mute);
        assert_eq!(s.fade_in, 1.0);
    }

    #[test]
    fn ducking_is_its_own_section() {
        let s = Sound { duck: true, ..Sound::default() };
        assert!(SoundPart::Ducking.differs(&s));
        assert!(!SoundPart::CleanUp.differs(&s));
    }
}
