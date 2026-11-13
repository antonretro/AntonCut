//! The Sound page: a mixer (track faders, mute, solo, ducking, master and
//! loudness) and the selected clip's volume, fades and effects.
//!
//! The preview and the export share one mixer, so what you hear here is
//! what ships.

use crate::{App, ACCENT, BG2, DIM, TEXT};
use eframe::egui::{self, Align2, Color32, FontId, Sense, Vec2};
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
                self.history.record(before);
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
        let head = crate::strip(ui, 26.0, BG2);
        ui.painter().text(head.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, "Mixer", FontId::proportional(12.0), TEXT);
        let lanes = self.sound_lanes();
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
                    for lane in &lanes {
                        let lane = *lane;
                        egui::Frame::new().fill(Color32::from_gray(32)).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
                            ui.set_width(74.0);
                            ui.vertical_centered(|ui| {
                                ui.label(egui::RichText::new(lane_name(lane)).color(TEXT).small());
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
                            ui.label(egui::RichText::new("Master").color(ACCENT).small());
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
        let head = crate::strip(ui, 26.0, BG2);
        let target = self.sound_target();
        let tl = &self.project.timeline;
        let name = target.and_then(|id| tl.clips.iter().find(|c| c.id == id).map(|c| c.name.clone()).or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| c.name.clone())));
        let length = target.and_then(|id| tl.clips.iter().find(|c| c.id == id).map(|c| c.duration).or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| c.duration)));
        let title = name.map_or("Clip sound".into(), |n| format!("Clip sound  ·  {n}"));
        ui.painter().text(head.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, title, FontId::proportional(12.0), TEXT);
        let (Some(id), Some(length)) = (target, length) else {
            egui::Frame::new().inner_margin(12.0).show(ui, |ui| {
                ui.add(egui::Label::new(egui::RichText::new("Click a clip with sound on the timeline (or move the playhead over one) to change its volume, fades and effects.").color(DIM)).wrap());
            });
            return;
        };
        let old = self.project.timeline.sound(id).cloned().unwrap_or_default();
        let mut s = old.clone();
        let half = (length.secs() as f32 / 2.0).max(0.1);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::Grid::new("clip-sound").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                    let label = |ui: &mut egui::Ui, t: &str, on: bool| ui.add(egui::Label::new(egui::RichText::new(t).color(if on { TEXT } else { DIM })).sense(Sense::click()));
                    if label(ui, "Volume", s.gain_db != 0.0).on_hover_text("Double-click to reset").double_clicked() {
                        s.gain_db = 0.0;
                    }
                    ui.horizontal(|ui| {
                        ui.add(egui::Slider::new(&mut s.gain_db, -60.0..=12.0).custom_formatter(|v, _| db_text(v as f32)));
                        ui.checkbox(&mut s.mute, "Mute");
                    });
                    ui.end_row();
                    if label(ui, "Fade in", s.fade_in > 0.0).double_clicked() {
                        s.fade_in = 0.0;
                    }
                    ui.add(egui::Slider::new(&mut s.fade_in, 0.0..=half).suffix(" s").max_decimals(2));
                    ui.end_row();
                    if label(ui, "Fade out", s.fade_out > 0.0).double_clicked() {
                        s.fade_out = 0.0;
                    }
                    ui.add(egui::Slider::new(&mut s.fade_out, 0.0..=half).suffix(" s").max_decimals(2));
                    ui.end_row();
                });
                ui.add_space(10.0);
                ui.label(egui::RichText::new("Clean up").color(TEXT).strong());
                egui::Grid::new("clip-fx").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                    ui.label(egui::RichText::new("Noise removal").color(if s.denoise > 0.0 { TEXT } else { DIM }));
                    ui.add(egui::Slider::new(&mut s.denoise, 0.0..=1.0).custom_formatter(|v, _| if v == 0.0 { "Off".into() } else { format!("{:.0} %", v * 100.0) }))
                        .on_hover_text("Takes out steady background noise: fans, hiss, hum");
                    ui.end_row();
                    ui.label(egui::RichText::new("Voice").color(if s.voice { TEXT } else { DIM }));
                    ui.checkbox(&mut s.voice, "Clean up a voice").on_hover_text("Cuts low rumble and evens out loud and quiet words");
                    ui.end_row();
                    ui.label(egui::RichText::new("Bass").color(if s.bass != 0.0 { TEXT } else { DIM }));
                    ui.add(egui::Slider::new(&mut s.bass, -12.0..=12.0).custom_formatter(|v, _| format!("{v:+.1} dB")));
                    ui.end_row();
                    ui.label(egui::RichText::new("Treble").color(if s.treble != 0.0 { TEXT } else { DIM }));
                    ui.add(egui::Slider::new(&mut s.treble, -12.0..=12.0).custom_formatter(|v, _| format!("{v:+.1} dB")));
                    ui.end_row();
                });
                ui.add_space(10.0);
                ui.label(egui::RichText::new("Music").color(TEXT).strong());
                ui.checkbox(&mut s.duck, "Lower under voices").on_hover_text("This clip dips while any other sound plays (set how far in the mixer). Use it on music.");
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.add_enabled(!s.is_neutral(), egui::Button::new("Reset")).clicked() {
                        s = Sound::default();
                    }
                });
                ui.add_space(6.0);
                ui.add(egui::Label::new(egui::RichText::new("Tip: double-click a name to reset it. Press Space to hear the change.").color(DIM).small()).wrap());
            });
        });
        if s != old {
            self.tweak_sound(|t| {
                if let Some(x) = t.sound_mut(id) {
                    *x = s;
                }
            });
        }
    }
}
