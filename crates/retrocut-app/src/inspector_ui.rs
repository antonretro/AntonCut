//! The Inspector on the Edit page: click a clip, title or transition and its
//! settings are on the right, without leaving the page, the way Resolve's
//! Inspector works.
//!
//! Only the tabs that fit the selection are shown, and each tab is split into
//! folding sections with their own reset. The sections are the same ones the
//! Look, Motion and Sound pages show, so every control lives in one place.

use crate::{App, BG2, DIM, TEXT};
use eframe::egui::{self, collapsing_header::CollapsingState, Color32, Sense, Vec2};
use retrocut_core::{ClipId, Time, TitleId, TransitionId};

/// What kind of thing is selected, for the header and the tabs.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Kind {
    VideoClip,
    AudioClip,
    Picture,
    Title,
    Transition,
    /// A clip with no picture whose effects change the tracks below it.
    FxLayer,
}

impl Kind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Kind::VideoClip => "Video clip",
            Kind::AudioClip => "Audio clip",
            Kind::Picture => "Picture",
            Kind::Title => "Title",
            Kind::Transition => "Transition",
            Kind::FxLayer => "FX layer",
        }
    }
}

/// One tab across the top of the Inspector.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tab {
    Quick,
    Video,
    Colour,
    Effects,
    Audio,
    Text,
    Transition,
}

impl Tab {
    fn name(self) -> &'static str {
        match self {
            Tab::Quick => "Quick",
            Tab::Video => "Video",
            Tab::Colour => "Colour",
            Tab::Effects => "Effects",
            Tab::Audio => "Audio",
            Tab::Text => "Text",
            Tab::Transition => "Transition",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Tab::Quick => "The settings used most: size, speed, volume",
            Tab::Video => "Position, size, turn, crop, opacity and animation",
            Tab::Colour => "Colour, curves, LUTs, masks and retro looks",
            Tab::Effects => "Blur, glow, CRT TV, glitch, drop shadow and more, run in order",
            Tab::Audio => "Volume, fades and clean-up",
            Tab::Text => "The title's words, style, place and animation",
            Tab::Transition => "The transition's look and length",
        }
    }
}

/// A clip's kind from its file. A file with pictures on a sound lane is
/// treated as sound, because that lane only plays its audio.
pub(crate) fn clip_kind(has_video: bool, still: bool, on_picture_lane: bool) -> Kind {
    match (has_video && on_picture_lane, still) {
        (true, true) => Kind::Picture,
        (true, false) => Kind::VideoClip,
        (false, _) => Kind::AudioClip,
    }
}

/// The tabs that apply to a kind of selection, in order.
pub(crate) fn tabs_for(kind: Kind, has_audio: bool) -> Vec<Tab> {
    match kind {
        Kind::VideoClip | Kind::Picture => {
            let mut tabs = vec![Tab::Quick, Tab::Video, Tab::Colour, Tab::Effects];
            if has_audio {
                tabs.push(Tab::Audio);
            }
            tabs
        }
        Kind::AudioClip => vec![Tab::Audio],
        Kind::Title => vec![Tab::Text],
        Kind::Transition => vec![Tab::Transition],
        Kind::FxLayer => vec![Tab::Effects],
    }
}

/// The tab to show: the one last chosen for this kind if it still applies,
/// otherwise the first.
pub(crate) fn pick_tab(remembered: Option<Tab>, tabs: &[Tab]) -> Option<Tab> {
    remembered.filter(|t| tabs.contains(t)).or_else(|| tabs.first().copied())
}

/// Make `tab` the one shown next time a `kind` is selected.
pub(crate) fn remember_tab(ctx: &egui::Context, kind: Kind, tab: Tab) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(("inspector-tab", kind)), tab));
}

/// What the Inspector is showing.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Selected {
    Clip(ClipId),
    Title(TitleId),
    Transition(TransitionId),
}

/// One folding section of settings: a header band (title, an accent dot
/// when its values aren't the defaults, a reset button) over a card with
/// the controls. `differs` is `None` for a section with nothing to reset.
/// The open or closed state is kept under `scope` and `title` while the app
/// is open. Returns true when the reset was clicked.
pub(crate) fn section(ui: &mut egui::Ui, scope: &str, title: &str, open: bool, differs: Option<bool>, body: impl FnOnce(&mut egui::Ui)) -> bool {
    let id = egui::Id::new(("inspector-section", scope, title));
    let mut state = CollapsingState::load_with_default_open(ui.ctx(), id, open);
    let openness = state.openness(ui.ctx());
    let (toggle, reset) = crate::theme::section_header(ui, id, title, openness, differs);
    if toggle {
        state.toggle(ui);
    }
    // No gap between the band and its card, so they read as one piece.
    let gap = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = 0.0;
    state.show_body_unindented(ui, |ui| {
        ui.spacing_mut().item_spacing.y = gap;
        crate::theme::section_body(ui, body);
    });
    ui.spacing_mut().item_spacing.y = gap;
    ui.add_space(crate::theme::SECTION_GAP);
    reset
}

/// Whether a section starts open: on a full page every section does, in the
/// Inspector only the first, so a long tab isn't a wall of controls.
pub(crate) fn starts_open(on_page: bool, index: usize) -> bool {
    on_page || index == 0
}

impl App {
    /// What is selected on the timeline, if it still exists. A title wins
    /// over a transition, and a transition over a clip, because selecting
    /// a title or transition is the newer, narrower choice.
    fn inspected(&self) -> Option<Selected> {
        let tl = &self.project.timeline;
        if let Some(id) = self.ti.selected.filter(|id| tl.title(*id).is_some()) {
            return Some(Selected::Title(id));
        }
        if let Some(id) = self.t.selected.filter(|id| tl.transition(*id).is_some()) {
            return Some(Selected::Transition(id));
        }
        let id = self.selected?;
        (tl.clips.iter().any(|c| c.id == id) || tl.connected.iter().any(|c| c.id == id)).then_some(Selected::Clip(id))
    }

    /// True when the Inspector has something to show.
    pub(crate) fn inspector_wanted(&self) -> bool {
        self.inspected().is_some()
    }

    /// The selected item's name, kind and whether its file has sound.
    fn describe(&self, sel: Selected) -> (String, Kind, bool) {
        let tl = &self.project.timeline;
        match sel {
            Selected::Title(id) => {
                let text = tl.title(id).map(|t| t.text.lines().next().unwrap_or("").to_string()).unwrap_or_default();
                (if text.trim().is_empty() { "Title".into() } else { text }, Kind::Title, false)
            }
            Selected::Transition(id) => {
                let name = tl.transition(id).map(|t| retrocut_core::transitions::name_of(&t.kind).to_string()).unwrap_or_default();
                (name, Kind::Transition, false)
            }
            Selected::Clip(id) => {
                let (name, media, picture_lane) = match tl.clips.iter().find(|c| c.id == id) {
                    Some(c) => (c.name.clone(), Some(c.media), true),
                    None => tl.connected.iter().find(|c| c.id == id).map_or((String::new(), None, false), |c| (c.name.clone(), Some(c.media), retrocut_core::timeline::is_picture_lane(c.lane))),
                };
                let m = media.and_then(|m| self.project.media(m));
                let kind = if m.is_some_and(|m| retrocut_core::effects::is_layer(&m.path)) {
                    Kind::FxLayer
                } else {
                    clip_kind(m.is_some_and(|m| m.has_video), m.is_some_and(|m| m.still), picture_lane)
                };
                (name, kind, m.is_some_and(|m| m.has_audio))
            }
        }
    }

    pub(crate) fn focus_inspector_for(
        &mut self,
        ctx: &egui::Context,
        item: crate::ai_fx::InspectItem,
        tab: Tab,
        section: Option<(&'static str, &'static str)>,
    ) {
        self.show_inspector = true;
        self.right_tab = 0;
        let sel = match item {
            crate::ai_fx::InspectItem::Clip(id) => {
                self.selected = Some(id);
                self.ti.selected = None;
                self.t.selected = None;
                Selected::Clip(id)
            }
            crate::ai_fx::InspectItem::Title(id) => {
                self.ti.selected = Some(id);
                self.t.selected = None;
                Selected::Title(id)
            }
            crate::ai_fx::InspectItem::Transition(id) => {
                self.t.selected = Some(id);
                self.ti.selected = None;
                Selected::Transition(id)
            }
        };
        let (_, kind, _) = self.describe(sel);
        remember_tab(ctx, kind, tab);
        if let Some((scope, title)) = section {
            let sec_id = egui::Id::new(("inspector-section", scope, title));
            let mut state = CollapsingState::load_with_default_open(ctx, sec_id, true);
            state.set_open(true);
            state.store(ctx);
        }
    }

    /// The right-hand panel on the Edit page: a switcher along its top
    /// (Inspector, Scopes, Color, Mixer), then what it shows.
    pub(crate) fn right_panel(&mut self, ui: &mut egui::Ui) {
        crate::ai_fx::begin_inspector_frame(ui.ctx(), ui.max_rect());
        egui::Frame::new().fill(crate::BG2).inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let tabs: [(u8, &str, &str); 4] = [
                    (0, "Inspector", "The selected clip's properties"),
                    (1, "Scopes", "The RGB parade of the picture in the viewer"),
                    (2, "Color", "Grade the selected clip on the Color page"),
                    (3, "Mixer", "Levels, ducking and loudness on the Audio page"),
                ];
                for (k, name, hint) in tabs {
                    let on = k == self.right_tab;
                    let text = egui::RichText::new(name).size(12.0).color(if on { egui::Color32::WHITE } else { crate::DIM });
                    let b = egui::Button::new(text).fill(if on { egui::Color32::from_rgb(52, 54, 64) } else { egui::Color32::TRANSPARENT }).corner_radius(4.0);
                    if ui.add(b).on_hover_text(hint).clicked() {
                        match k {
                            2 => self.page = crate::Page::Look,
                            3 => self.page = crate::Page::Sound,
                            _ => self.right_tab = k,
                        }
                    }
                }
            });
        });
        if self.right_tab == 1 {
            egui::Frame::new().inner_margin(10.0).show(ui, |ui| {
                ui.label(egui::RichText::new("RGB Parade").color(crate::TEXT).strong());
                ui.add_space(6.0);
                let h = (ui.available_width() * 0.62).clamp(140.0, 320.0);
                Self::paint_rgb_parade_sized(ui, self.lk.scope.as_ref(), h);
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Red, green and blue of the picture in the viewer, left to right across the frame. Higher is brighter.").small().color(crate::DIM));
            });
            return;
        }
        if self.inspector_wanted() {
            if self.player.is_playing() {
                ui.disable();
            }
            self.inspector(ui);
        } else {
            egui::Frame::new().inner_margin(14.0).show(ui, |ui| {
                // With nothing selected, show the project: what it is, how
                // long, and its sections to jump to.
                let mmss = |t: Time| {
                    let s = t.secs().max(0.0).round() as u64;
                    format!("{}:{:02}", s / 60, s % 60)
                };
                let tl = &self.project.timeline;
                let f = self.project.format();
                ui.label(egui::RichText::new(&self.project.name).color(crate::TEXT).strong().size(14.0));
                ui.label(
                    egui::RichText::new(format!(
                        "{} long · {}×{} · {} clips · {} titles",
                        mmss(tl.duration()),
                        f.width,
                        f.height,
                        tl.clips.len() + tl.connected.len(),
                        tl.titles.iter().filter(|t| !t.is_caption).count()
                    ))
                    .small()
                    .color(crate::DIM),
                );
                let sections: Vec<(retrocut_core::timeline::GroupId, String, u8, Time, Time)> =
                    tl.groups_in_order().iter().map(|(g, s)| (g.id, g.name.clone(), g.colour, s.start, s.end)).collect();
                if !sections.is_empty() {
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new("Sections").color(crate::TEXT).strong());
                    ui.label(egui::RichText::new("Click to jump there, double-click to open it on its own.").small().color(crate::DIM));
                    ui.add_space(4.0);
                    for (id, name, colour, start, end) in sections {
                        let r = ui
                            .horizontal(|ui| {
                                let (dot, _) = ui.allocate_exact_size(Vec2::new(8.0, 14.0), Sense::hover());
                                ui.painter().circle_filled(dot.center(), 4.0, crate::sections::colour(colour));
                                // Time on the right first, so a long name is cut short instead of running into it.
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(egui::RichText::new(format!("{}  ({})", mmss(start), mmss(end - start))).small().color(crate::DIM));
                                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                        ui.add(egui::Label::new(egui::RichText::new(&name).color(crate::TEXT)).sense(Sense::click()).truncate())
                                            .on_hover_text(&name)
                                    })
                                    .inner
                                })
                                .inner
                            })
                            .inner;
                        if r.clicked() || r.double_clicked() {
                            self.jump_to_group(id, r.double_clicked());
                            if r.double_clicked() {
                                self.s.focus = Some(id);
                            }
                        }
                    }
                }
                ui.add_space(12.0);
                ui.label(egui::RichText::new("Click a clip, title or transition on the timeline to see and change its settings here.").small().color(crate::DIM));
                if self.project.timeline.titles.iter().any(|t| t.is_caption) {
                    ui.add_space(14.0);
                    ui.label(egui::RichText::new("Captions").color(crate::TEXT).strong());
                    ui.label(egui::RichText::new(format!("Style: {}.", self.project.captions.style.name())).small().color(crate::DIM));
                    ui.add_space(4.0);
                    if ui.button("All caption settings").on_hover_text("Style, size, outline, shadow, animation and timing, on the Captions page").clicked() {
                        self.open_caption_settings();
                    }
                }
            });
        }
    }

    /// The words a clip says, from its recording's transcript, if it has one.
    fn clip_says(&self, id: ClipId) -> Option<String> {
        let tl = &self.project.timeline;
        let (media, from, len) = tl
            .connected
            .iter()
            .find(|c| c.id == id)
            .map(|c| (c.media, c.source_in, c.duration))
            .or_else(|| tl.clips.iter().find(|c| c.id == id).map(|c| (c.media, c.source_in, c.duration)))?;
        let words = self.project.transcripts.get(&media)?;
        let to = from + len;
        let said: Vec<&str> = words.iter().filter(|w| w.start >= from && w.start < to).map(|w| w.text.trim()).collect();
        (!said.is_empty()).then(|| said.join(" "))
    }

    pub(crate) fn inspector(&mut self, ui: &mut egui::Ui) {
        let Some(sel) = self.inspected() else {
            ui.add_space(64.0);
            egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 0)).show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add(egui::Label::new(egui::RichText::new("Click a clip, title or transition on the timeline to see its settings here.").color(DIM)).wrap());
                });
            });
            return;
        };
        let (name, kind, has_audio) = self.describe(sel);
        let tabs = tabs_for(kind, has_audio);
        // The tab is remembered per kind while the app is open.
        let tab_id = egui::Id::new(("inspector-tab", kind));
        let mut tab = pick_tab(ui.data(|d| d.get_temp::<Tab>(tab_id)), &tabs);

        // The header and tabs stay put; only the settings below scroll.
        egui::Frame::new().fill(BG2).inner_margin(egui::Margin { left: 10, right: 8, top: 8, bottom: 8 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (chip, _) = ui.allocate_exact_size(Vec2::new(6.0, 32.0), Sense::hover());
                ui.painter().rect_filled(chip, 3.0, kind_colour(kind));
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.set_max_width((ui.available_width() - 88.0).max(80.0));
                    ui.add(egui::Label::new(egui::RichText::new(&name).font(crate::theme::title_font()).color(TEXT)).truncate());
                    ui.label(egui::RichText::new(kind.name()).color(DIM).small());
                    // What a transcribed clip says (its part of the recording).
                    if let Selected::Clip(id) = sel {
                        if let Some(said) = self.clip_says(id) {
                            let short: String = if said.chars().count() > 110 { said.chars().take(110).collect::<String>() + "…" } else { said.clone() };
                            ui.add(egui::Label::new(egui::RichText::new(format!("“{short}”")).italics().color(TEXT).small()).wrap())
                                .on_hover_text(said);
                        }
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if close_button(ui).on_hover_text("Close (clears the selection)").clicked() {
                        self.selected = None;
                        self.ti.selected = None;
                        self.t.selected = None;
                    }
                    if let Selected::Clip(id) = sel {
                        // One menu for copying a clip's settings and saving them as a
                        // preset; a quick Paste only shows once something is copied.
                        ui.menu_button("···", |ui| {
                            if ui.add(crate::theme::menu_button("Copy settings (motion, colour, effects, sound)   Ctrl+Alt+C")).clicked() {
                                self.copy_attributes(id);
                                ui.close_menu();
                            }
                            let has_copied = self.lk.copied_attrs.is_some();
                            let paste_label = match &self.lk.copied_attrs {
                                Some(a) => format!("Paste from \"{}\"   Ctrl+Alt+V", a.from_name),
                                None => "Paste Attributes   Ctrl+Alt+V".into(),
                            };
                            if ui.add_enabled(has_copied, egui::Button::new(paste_label)).clicked() {
                                self.paste_attributes(Some(id));
                                ui.close_menu();
                            }
                            ui.separator();
                            ui.label(egui::RichText::new("Include when pasting:").small().color(DIM));
                            for (i, label) in ["Motion", "Colour", "FX", "Audio"].into_iter().enumerate() {
                                ui.checkbox(&mut self.lk.paste_flags[i], label);
                            }
                            ui.separator();
                            if ui.button("Save as a preset to reuse…").clicked() {
                                self.open_save_preset_modal(id);
                                ui.close_menu();
                            }
                            if let Some(pid) = self.project.timeline.preset_links.get(&id).cloned() {
                                if ui.button("\u{E3B4} Edit Linked Preset").clicked() {
                                    self.enter_preset_editor(&pid);
                                    ui.close_menu();
                                }
                            }
                        })
                        .response
                        .on_hover_text("Copy or paste this clip's settings, or save them as a preset to reuse");
                        if let Some(a) = &self.lk.copied_attrs.clone() {
                            if ui.small_button("Paste").on_hover_text(format!("Paste the settings copied from \"{}\" (Ctrl+Alt+V)", a.from_name)).clicked() {
                                self.paste_attributes(Some(id));
                            }
                        }
                    }
                });
            });
            ui.add_space(6.0);
            let items: Vec<(&str, &str)> = tabs.iter().map(|t| (t.name(), t.hint())).collect();
            let at = tab.and_then(|t| tabs.iter().position(|x| *x == t));
            if let Some(i) = crate::theme::segmented(ui, &items, at) {
                tab = tabs.get(i).copied();
            }
        });
        ui.painter().line_segment([ui.min_rect().left_bottom(), ui.min_rect().right_bottom()], egui::Stroke::new(1.0_f32, crate::LINE));
        if let Some(t) = tab {
            remember_tab(ui.ctx(), kind, t);
        }
        // Closed with the ✕ above.
        if self.inspected().is_none() {
            return;
        }
        egui::ScrollArea::vertical().auto_shrink(false).id_salt(("inspector-scroll", kind)).show(ui, |ui| {
            egui::Frame::new().inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                match (sel, tab) {
                    (Selected::Clip(id), Some(Tab::Quick)) => self.quick_sections(ui, id, has_audio),
                    (Selected::Clip(id), Some(Tab::Video)) => self.motion_sections(ui, id, false),
                    (Selected::Clip(id), Some(Tab::Colour)) => self.look_sections(ui, id, false),
                    (Selected::Clip(id), Some(Tab::Effects)) => self.effects_sections(ui, id),
                    (Selected::Clip(id), Some(Tab::Audio)) => self.sound_sections(ui, id, false),
                    (Selected::Title(id), _) => self.title_sections(ui, id),
                    (Selected::Transition(id), _) => self.transition_sections(ui, id),
                    _ => {}
                }
            });
        });
    }
}

impl App {
    /// The Quick tab: the few settings changed most, on one screen.
    fn quick_sections(&mut self, ui: &mut egui::Ui, id: ClipId, has_audio: bool) {
        let row = |ui: &mut egui::Ui, label: &str| {
            ui.add_sized([70.0, 20.0], egui::Label::new(egui::RichText::new(label).color(DIM)));
        };
        // Size and place (an animated clip's size is set in the Video tab,
        // where its keyframes are).
        if self.project.timeline.motion(id).is_some_and(|m| !m.keys.is_empty()) {
            ui.horizontal(|ui| {
                row(ui, "Size");
                ui.label(egui::RichText::new("Animated: change it in the Video tab").small().color(DIM));
            });
            ui.add_space(8.0);
        } else if let Some(m) = self.project.timeline.motion(id).cloned() {
            let mut scale = m.base.scale * 100.0;
            let mut changed = false;
            ui.horizontal(|ui| {
                row(ui, "Size");
                changed |= ui.add(egui::Slider::new(&mut scale, 10.0..=400.0).suffix(" %").max_decimals(0)).changed();
            });
            ui.horizontal(|ui| {
                row(ui, "");
                for (label, s) in [("Fit", 100.0_f32), ("Half", 50.0), ("Quarter", 25.0)] {
                    if ui.small_button(label).clicked() {
                        scale = s;
                        changed = true;
                    }
                }
                if ui.small_button("Centre").on_hover_text("Back to the middle of the frame").clicked() {
                    if let Some(mm) = self.project.timeline.motion_mut(id) {
                        mm.base.pos = [0.0, 0.0];
                    }
                    self.rev += 1;
                    self.dirty = true;
                }
            });
            if changed {
                if let Some(mm) = self.project.timeline.motion_mut(id) {
                    mm.base.scale = (scale / 100.0).clamp(0.1, 4.0);
                }
                self.rev += 1;
                self.dirty = true;
            }
            ui.add_space(8.0);
        }
        // Speed.
        let speed = self.project.timeline.effects(id).and_then(|fx| fx.iter().find(|e| e.on && e.kind == "speed")).map_or(1.0_f32, |e| e.amount);
        ui.horizontal(|ui| {
            row(ui, "Speed");
            for (label, s) in [("0.5×", 0.5_f32), ("1×", 1.0), ("2×", 2.0), ("4×", 4.0)] {
                if ui.selectable_label((speed.abs() - s).abs() < 0.03, label).clicked() {
                    self.set_speed_of(&[id], if speed < 0.0 && s != 1.0 { -s } else { s });
                }
            }
        });
        ui.add_space(8.0);
        // Sound.
        if has_audio {
            if let Some(snd) = self.project.timeline.sound(id).cloned() {
                let (mut gain, mut mute) = (snd.gain_db, snd.mute);
                let mut changed = false;
                ui.horizontal(|ui| {
                    row(ui, "Volume");
                    changed |= ui.add(egui::Slider::new(&mut gain, -60.0..=12.0).suffix(" dB").max_decimals(1)).changed();
                });
                ui.horizontal(|ui| {
                    row(ui, "");
                    changed |= ui.checkbox(&mut mute, "Mute").changed();
                });
                if changed {
                    if let Some(s) = self.project.timeline.sound_mut(id) {
                        s.gain_db = gain;
                        s.mute = mute;
                    }
                    self.rev += 1;
                    self.dirty = true;
                }
            }
        }
        ui.add_space(10.0);
        ui.label(egui::RichText::new("Everything else is in the Video, Colour, Effects and Audio tabs.").small().color(DIM));
    }
}

/// A small flat ✕, drawn rather than typed because the interface font has
/// no such letter.
fn close_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, crate::theme::RADIUS_SMALL, crate::theme::HOVER);
    }
    let colour = if resp.hovered() { Color32::WHITE } else { crate::theme::ICON };
    let r = rect.shrink(7.0);
    let stroke = egui::Stroke::new(1.5_f32, colour);
    p.line_segment([r.left_top(), r.right_bottom()], stroke);
    p.line_segment([r.right_top(), r.left_bottom()], stroke);
    resp
}

/// The kind's colour, the same as its clips on the timeline.
fn kind_colour(kind: Kind) -> Color32 {
    match kind {
        Kind::VideoClip => crate::CLIP_VIDEO,
        Kind::AudioClip => crate::CLIP_AUDIO,
        Kind::Picture => crate::CLIP_STILL,
        Kind::Title => crate::titles_ui::CLIP_TITLE,
        Kind::Transition => Color32::from_gray(150),
        Kind::FxLayer => crate::fx_ui::FX_LAYER,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_clip_with_sound_gets_video_colour_and_audio() {
        assert_eq!(tabs_for(Kind::VideoClip, true), vec![Tab::Quick, Tab::Video, Tab::Colour, Tab::Effects, Tab::Audio]);
    }

    #[test]
    fn a_silent_video_clip_has_no_audio_tab() {
        assert_eq!(tabs_for(Kind::VideoClip, false), vec![Tab::Quick, Tab::Video, Tab::Colour, Tab::Effects]);
        assert_eq!(tabs_for(Kind::Picture, false), vec![Tab::Quick, Tab::Video, Tab::Colour, Tab::Effects]);
    }

    #[test]
    fn sound_titles_and_transitions_get_one_tab_each() {
        assert_eq!(tabs_for(Kind::AudioClip, true), vec![Tab::Audio]);
        // Even a file whose sound wasn't detected keeps its Audio tab.
        assert_eq!(tabs_for(Kind::AudioClip, false), vec![Tab::Audio]);
        assert_eq!(tabs_for(Kind::Title, false), vec![Tab::Text]);
        assert_eq!(tabs_for(Kind::Transition, false), vec![Tab::Transition]);
        // An FX layer has nothing but its effects.
        assert_eq!(tabs_for(Kind::FxLayer, false), vec![Tab::Effects]);
    }

    #[test]
    fn the_remembered_tab_is_used_when_it_applies() {
        let tabs = tabs_for(Kind::VideoClip, true);
        assert_eq!(pick_tab(Some(Tab::Audio), &tabs), Some(Tab::Audio));
    }

    #[test]
    fn a_tab_that_does_not_apply_falls_back_to_the_first() {
        let tabs = tabs_for(Kind::VideoClip, false);
        assert_eq!(pick_tab(Some(Tab::Audio), &tabs), Some(Tab::Quick));
        assert_eq!(pick_tab(None, &tabs), Some(Tab::Quick));
        assert_eq!(pick_tab(None, &[]), None);
    }

    #[test]
    fn clip_kind_comes_from_the_file_and_its_lane() {
        assert_eq!(clip_kind(true, false, true), Kind::VideoClip);
        assert_eq!(clip_kind(true, true, true), Kind::Picture);
        assert_eq!(clip_kind(false, false, true), Kind::AudioClip);
        // A video file on a sound lane only plays its sound.
        assert_eq!(clip_kind(true, false, false), Kind::AudioClip);
    }

    #[test]
    fn only_the_first_section_starts_open_in_the_inspector() {
        assert!(starts_open(false, 0));
        assert!(!starts_open(false, 1));
        assert!(starts_open(true, 3));
    }
}
