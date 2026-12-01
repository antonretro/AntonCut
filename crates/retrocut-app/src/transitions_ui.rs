//! Transitions on the Edit page: the browser (with moving previews), the
//! boxes drawn over cuts on the timeline, and the controls for the selected
//! transition.
//!
//! Drag a transition onto a cut, double-click one to put it on the cut
//! nearest the playhead, or press Ctrl+T for a cross dissolve (like Resolve).

use crate::{App, accent, BG2, DIM, TEXT};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use retrocut_core::transitions::{self, DEFAULT_KIND, DEFAULT_SECS, FAVOURITES, KINDS};
use retrocut_core::{ClipId, Time, TransitionEdge, TransitionId};
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::mpsc::{channel, Receiver, Sender};

const PREVIEW: (u32, u32) = (96, 54);
const PREVIEW_FRAMES: usize = 14;

/// A transition's id and its preview frames (RGBA).
type Preview = (String, Vec<Vec<u8>>);

/// What is dragged from the browser onto the timeline.
#[derive(Clone)]
pub struct Dragged(pub String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FilterTab {
    #[default]
    All,
    BuiltIn,
    Plugins,
    Favorites,
}

#[derive(Clone, Debug)]
pub struct ImportedPlugin {
    pub name: String,
    pub mapped_kind: String,
    pub source_fmt: String,
}

pub struct State {
    /// Show the transitions browser instead of the media pool.
    pub browsing: bool,
    pub selected: Option<TransitionId>,
    /// The Transition properties window (double-click a transition).
    pub props_open: bool,
    /// A transition's edge being dragged on the timeline: (it, where its cut is on screen, the timeline before).
    pub resize: Option<(TransitionId, f32, retrocut_core::Timeline)>,
    search: String,
    pub filter: FilterTab,
    pub favs: Vec<String>,
    pub imported: Vec<ImportedPlugin>,
    previews: HashMap<String, Vec<egui::TextureHandle>>,
    asked: bool,
    rx: Receiver<Preview>,
    tx: Sender<Preview>,
    /// When the pointer started resting on a preview, to animate it.
    hover_since: Option<(String, f64)>,
}

impl Default for State {
    fn default() -> Self {
        let (tx, rx) = channel();
        State {
            browsing: false,
            selected: None,
            props_open: false,
            resize: None,
            search: String::new(),
            filter: FilterTab::All,
            favs: FAVOURITES.iter().map(|s| (*s).to_string()).collect(),
            imported: Vec::new(),
            previews: HashMap::new(),
            asked: false,
            rx,
            tx,
            hover_since: None,
        }
    }
}

/// Inspect a Resolve Fusion `.setting` / FCPX `.motr` / Premiere `.prfpset`
/// text template and map it to AntonCut's closest fast native transition.
fn map_plugin_template(filename: &str, content: &str) -> ImportedPlugin {
    let lower = format!("{} {}", filename.to_lowercase(), content.to_lowercase());
    let source_fmt = if filename.ends_with(".setting") || filename.ends_with(".drfx") {
        "Resolve"
    } else if filename.ends_with(".prfpset") {
        "Premiere"
    } else if filename.ends_with(".motr") || filename.ends_with(".moef") || filename.ends_with(".moti") {
        "FCPX"
    } else {
        "Template"
    };
    let mapped_kind = if lower.contains("whip") && lower.contains("right") {
        "fu-whip-right"
    } else if lower.contains("whip") && lower.contains("up") {
        "fu-whip-up"
    } else if lower.contains("whip") && lower.contains("down") {
        "fu-whip-down"
    } else if lower.contains("whip") {
        "fu-whip-left"
    } else if lower.contains("wobble") && lower.contains("wipe") {
        "fu-wobble-wipe"
    } else if lower.contains("wobble") || lower.contains("elastic") {
        "fu-pop-wobble"
    } else if lower.contains("flash") && lower.contains("neg") {
        "fu-inverse-flash"
    } else if lower.contains("flash") || lower.contains("exposure") {
        "fu-camera-flash"
    } else if lower.contains("glitch") || lower.contains("rgb") || lower.contains("chroma") {
        "fu-glitch-flash"
    } else if lower.contains("spin") || lower.contains("rotate") || lower.contains("swirl") {
        "fu-spin-360"
    } else if lower.contains("zoom") && lower.contains("out") {
        "fu-zoom-in-out"
    } else if lower.contains("zoom") {
        "fu-zoom-in"
    } else if lower.contains("bounce") || lower.contains("fall") {
        "fu-fall-bounce"
    } else if lower.contains("slide") && lower.contains("right") {
        "fu-slide-right"
    } else if lower.contains("slide") && lower.contains("up") {
        "fu-slide-up"
    } else if lower.contains("slide") && lower.contains("down") {
        "fu-slide-down"
    } else if lower.contains("slide") {
        "fu-slide-left"
    } else if lower.contains("blur") {
        "hblur"
    } else if lower.contains("wipe") {
        "wipeleft"
    } else {
        "fade"
    };
    let stem = std::path::Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Imported Transition")
        .to_string();
    ImportedPlugin {
        name: stem,
        mapped_kind: mapped_kind.to_string(),
        source_fmt: source_fmt.to_string(),
    }
}

/// Renders a small looping preview of every transition with ffmpeg, from a
/// gradient in the accent colour to colour bars, on one background thread.
fn make_previews(tx: Sender<Preview>, ctx: egui::Context, accent: Color32) {
    let dark = accent.linear_multiply(0.25);
    let (c0, c1) = (
        format!("0x{:02x}{:02x}{:02x}", dark.r(), dark.g(), dark.b()),
        format!("0x{:02x}{:02x}{:02x}", accent.r(), accent.g(), accent.b()),
    );
    std::thread::spawn(move || {
        let (w, h) = PREVIEW;
        let rate = PREVIEW_FRAMES as f64 / 1.2;
        for (kind, ..) in KINDS {
            // Looks rebuilt from Resolve's Fusion templates draw themselves.
            let look = retrocut_core::fusion_fx::graph(kind, "a", "b", (w as u32, h as u32), ((rate * 1000.0).round() as u32, 1000), 1.1)
                .unwrap_or_else(|| format!("[a][b]xfade=transition={kind}:duration=1:offset=0.1"));
            let graph = format!(
                "gradients=s={w}x{h}:c0={c0}:c1={c1}:x0=0:y0=0:x1={w}:y1={h}:r={rate}:d=2,format=gbrap[a];\
                 smptehdbars=s={w}x{h}:r={rate}:d=2,format=gbrap[b];\
                 {look},trim=duration=1.2,format=rgba[out]"
            );
            let out = retrocut_media::command("ffmpeg")
                .args(["-v", "error", "-nostdin", "-filter_complex", &graph, "-map", "[out]", "-f", "rawvideo", "-"])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output();
            let Ok(out) = out else { return };
            let size = (w * h * 4) as usize;
            let frames: Vec<Vec<u8>> = out.stdout.chunks_exact(size).map(<[u8]>::to_vec).collect();
            if !frames.is_empty() {
                tx.send((kind.to_string(), frames)).ok();
                ctx.request_repaint();
            }
        }
    });
}

impl App {
    /// Once per UI frame: take in finished previews.
    pub(crate) fn collect_transition_previews(&mut self, ctx: &egui::Context) {
        while let Ok((kind, frames)) = self.t.rx.try_recv() {
            let textures = frames
                .iter()
                .enumerate()
                .map(|(i, rgba)| {
                    let image = egui::ColorImage::from_rgba_unmultiplied([PREVIEW.0 as usize, PREVIEW.1 as usize], rgba);
                    ctx.load_texture(format!("tr-{kind}-{i}"), image, egui::TextureOptions::LINEAR)
                })
                .collect();
            self.t.previews.insert(kind, textures);
        }
    }

    /// Put a transition on the cut or trailing edge after `clip`.
    pub(crate) fn apply_transition(&mut self, clip: ClipId, kind: &str) {
        self.apply_transition_edge(clip, TransitionEdge::End, kind);
    }

    /// Put a transition on `edge` of `clip` (storyline or connected picture clip).
    pub(crate) fn apply_transition_edge(&mut self, clip: ClipId, edge: TransitionEdge, kind: &str) {
        // Keep the length of one already there.
        let secs = self
            .project
            .timeline
            .transition_at(clip, edge)
            .map_or(Time::from_secs(DEFAULT_SECS), |t| t.duration);
        let name = transitions::name_of(kind).to_string();
        if let Some(id) = self.edit(&format!("Added {name}"), |t| t.set_transition_edge(clip, edge, kind, secs)) {
            self.t.selected = Some(id);
        }
    }

    /// Ctrl+T: a cross dissolve at both ends of the selected clip (on V1, V2, or BG),
    /// or on the cut/edge nearest the playhead.
    pub(crate) fn add_default_transition(&mut self) {
        let tl = &self.project.timeline;
        let mut targets: Vec<(ClipId, TransitionEdge)> = Vec::new();
        if let Some(id) = self.selected {
            let is_story = tl.index_of(id).is_ok_and(|i| tl.clips[i].name != "Gap");
            let is_conn_pic = tl
                .connected
                .iter()
                .any(|c| c.id == id && retrocut_core::timeline::lane_is_picture(c.lane));
            if is_story || is_conn_pic {
                targets.push((id, TransitionEdge::Start));
                targets.push((id, TransitionEdge::End));
            }
        }
        if targets.is_empty() {
            if let Some((clip, edge, _, _, _)) = tl.cut_or_edge_near(self.playhead, None) {
                targets.push((clip, edge));
            }
        }
        if targets.is_empty() {
            self.status = "Put a clip on the timeline first.".into();
            return;
        }
        let added = self.edit("Added Cross Dissolve", |t| {
            targets
                .iter()
                .map(|(c, edge)| t.set_transition_edge(*c, *edge, DEFAULT_KIND, Time::from_secs(DEFAULT_SECS)))
                .collect::<Result<Vec<_>, _>>()
        });
        if let Some(ids) = added {
            self.t.selected = ids.last().copied();
        }
    }

    pub(crate) fn delete_selected_transition(&mut self) -> bool {
        let Some(id) = self.t.selected.take() else { return false };
        self.edit("Removed transition", |t| t.remove_transition(id).map(|_| ()));
        true
    }

    /// Transition boxes over their cuts/edges on any picture row (and A1 when
    /// storyline transitions crossfade sound). Returns the one clicked.
    pub(crate) fn paint_transitions(
        &self,
        p: &egui::Painter,
        row_for: impl Fn(i32) -> Option<(f32, f32)>,
        a1_row: (f32, f32),
        x_of: impl Fn(Time) -> f32,
        click: Option<Pos2>,
    ) -> Option<TransitionId> {
        let tl = &self.project.timeline;
        let mut hit = None;
        for w in tl.transition_windows() {
            let Some(t) = tl.transition(w.id) else { continue };
            let Some((top, height)) = row_for(w.lane) else { continue };
            let on = self.t.selected == Some(w.id);
            let mut draw_box = |box_top: f32, box_h: f32, show_label: bool| {
                let r = Rect::from_min_max(Pos2::new(x_of(w.start), box_top + 3.0), Pos2::new(x_of(w.end), box_top + box_h - 3.0));
                p.rect_filled(r, 4.0, Color32::from_rgba_unmultiplied(28, 28, 34, 225));
                p.line_segment([r.left_bottom(), r.right_top()], Stroke::new(1.0_f32, Color32::from_gray(120)));
                let edge = if on { Stroke::new(2.0_f32, accent()) } else { Stroke::new(1.0_f32, Color32::from_gray(150)) };
                p.rect_stroke(r, 4.0, edge, StrokeKind::Inside);
                if show_label && r.width() > 40.0 {
                    p.with_clip_rect(r.shrink(2.0)).text(r.center(), Align2::CENTER_CENTER, transitions::name_of(&t.kind), FontId::proportional(10.0), Color32::WHITE);
                }
                if click.is_some_and(|pos| r.expand(2.0).contains(pos)) {
                    hit = Some(w.id);
                }
            };
            draw_box(top, height, true);
            if w.lane == 0 && t.audio {
                draw_box(a1_row.0, a1_row.1, false);
            }
            // A bow-tie icon on a two-clip cut (or half bow-tie on an open start/end
            // edge), always a readable size even when zoomed out.
            let c = Pos2::new(x_of(w.cut), top + height * 0.5);
            let d = 7.0;
            let fill = if on { accent() } else { Color32::from_rgb(255, 214, 48) };
            let ink = Stroke::new(1.0_f32, Color32::from_black_alpha(200));
            if w.to_clip_id.is_some() {
                p.add(egui::Shape::convex_polygon(vec![c + egui::vec2(-d, -d), c, c + egui::vec2(-d, d)], fill, ink));
                p.add(egui::Shape::convex_polygon(vec![c + egui::vec2(d, -d), c, c + egui::vec2(d, d)], fill, ink));
            } else if w.edge == TransitionEdge::Start {
                p.add(egui::Shape::convex_polygon(vec![c + egui::vec2(0.0, -d), c + egui::vec2(d, 0.0), c + egui::vec2(0.0, d)], fill, ink));
            } else {
                p.add(egui::Shape::convex_polygon(vec![c + egui::vec2(0.0, -d), c + egui::vec2(-d, 0.0), c + egui::vec2(0.0, d)], fill, ink));
            }
            if click.is_some_and(|pos| Rect::from_center_size(c, egui::vec2(2.0 * d + 6.0, 2.0 * d + 6.0)).contains(pos)) {
                hit = Some(w.id);
            }
        }
        hit
    }

    /// While a transition is dragged over the timeline: mark the cut/edge it would land on.
    pub(crate) fn paint_drop_target(&self, p: &egui::Painter, cut_x: f32, top: f32, bottom: f32) {
        p.line_segment([Pos2::new(cut_x, top), Pos2::new(cut_x, bottom)], Stroke::new(3.0_f32, accent()));
        p.circle_filled(Pos2::new(cut_x, top + 4.0), 5.0, accent());
    }

    /// FCPX-style yellow `[ ]` brackets straddling a cut, or `[` / `]` on an open edge.
    pub(crate) fn paint_cut_brackets(&self, p: &egui::Painter, cut_x: f32, top: f32, bottom: f32) {
        self.paint_edge_brackets(p, cut_x, top, bottom, None);
    }

    pub(crate) fn paint_edge_brackets(&self, p: &egui::Painter, cut_x: f32, top: f32, bottom: f32, open_edge: Option<TransitionEdge>) {
        let gold = Color32::from_rgb(255, 214, 48);
        let stroke = Stroke::new(2.5_f32, gold);
        let gap = 3.0;
        let arm = 6.0;
        let lx = cut_x - gap;
        let rx = cut_x + gap;
        if open_edge != Some(TransitionEdge::Start) {
            // Left bracket `]`
            p.line_segment([Pos2::new(lx - arm, top + 2.0), Pos2::new(lx, top + 2.0)], stroke);
            p.line_segment([Pos2::new(lx, top + 2.0), Pos2::new(lx, bottom - 2.0)], stroke);
            p.line_segment([Pos2::new(lx - arm, bottom - 2.0), Pos2::new(lx, bottom - 2.0)], stroke);
        }
        if open_edge != Some(TransitionEdge::End) {
            // Right bracket `[`
            p.line_segment([Pos2::new(rx, top + 2.0), Pos2::new(rx + arm, top + 2.0)], stroke);
            p.line_segment([Pos2::new(rx, top + 2.0), Pos2::new(rx, bottom - 2.0)], stroke);
            p.line_segment([Pos2::new(rx, bottom - 2.0), Pos2::new(rx + arm, bottom - 2.0)], stroke);
        }
    }

    /// The selected transition's controls in the timeline tool strip, on
    /// the pages without the Inspector.
    pub(crate) fn transition_controls(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.t.selected.filter(|id| self.project.timeline.transition(*id).is_some()) else {
            self.t.selected = None;
            return;
        };
        ui.add_space(6.0);
        ui.separator();
        ui.label(egui::RichText::new("Transition").color(DIM));
        self.transition_look(ui, id, 150.0);
        self.transition_length(ui, id);
        if ui.small_button("Remove").on_hover_text("Delete").clicked() {
            self.delete_selected_transition();
        }
    }

    /// The selected transition as folding sections, for the Inspector.
    pub(crate) fn transition_sections(&mut self, ui: &mut egui::Ui, id: TransitionId) {
        let Some(t) = self.project.timeline.transition(id).cloned() else { return };
        for (i, part) in TransitionPart::ALL.into_iter().enumerate() {
            let open = crate::inspector_ui::starts_open(false, i);
            let reset = crate::inspector_ui::section(ui, "inspector-transition", part.title(), open, Some(part.differs(&t)), |ui| match part {
                TransitionPart::Look => {
                    crate::theme::prop_row(ui, "Look", true, |ui| {
                        let w = ui.available_width() - 8.0;
                        self.transition_look(ui, id, w);
                    });
                }
                TransitionPart::Length => {
                    crate::theme::prop_row(ui, "Length", true, |ui| {
                        // Leave room for the Sound tick box beside the slider.
                        ui.spacing_mut().slider_width = (ui.spacing().slider_width - 70.0).max(40.0);
                        self.transition_length(ui, id);
                    });
                }
            });
            if reset {
                let mut x = t.clone();
                part.reset(&mut x);
                self.change_transition(id, &x.kind, x.duration, x.audio);
            }
        }
        ui.add_space(6.0);
        if ui.button("Remove transition").clicked() {
            self.delete_selected_transition();
        }
    }

    /// The Transition properties window: opened by double-clicking a transition on
    /// the timeline. Change it to another transition, set its speed (how long it
    /// takes), the sound crossfade, or remove it.
    pub(crate) fn transition_props_window(&mut self, ctx: &egui::Context) {
        if !self.t.props_open {
            return;
        }
        let Some(id) = self.t.selected.filter(|id| self.project.timeline.transition(*id).is_some()) else {
            self.t.props_open = false;
            return;
        };
        let Some(t) = self.project.timeline.transition(id).cloned() else { return };
        let mut open = true;
        egui::Window::new("Transition properties")
            .id(egui::Id::new("transition-props-win"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(300.0)
            .show(ctx, |ui| {
                ui.label(egui::RichText::new(transitions::name_of(&t.kind)).strong());
                ui.add_space(6.0);
                crate::theme::prop_row(ui, "Transition", true, |ui| {
                    let w = ui.available_width() - 8.0;
                    self.transition_look(ui, id, w);
                });
                crate::theme::prop_row(ui, "Speed", true, |ui| {
                    self.transition_length(ui, id);
                });
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Quick").color(DIM));
                    for (label, secs) in [("Fast 0.25s", 0.25), ("0.5s", 0.5), ("1s", 1.0), ("Slow 2s", 2.0)] {
                        if ui.small_button(label).clicked() {
                            self.change_transition(id, &t.kind, Time::from_secs(secs), t.audio);
                        }
                    }
                });
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Speed is how long the transition takes. It can't use more than half of either clip.").color(DIM).small());
                ui.add_space(6.0);
                if ui.button("Remove transition").clicked() {
                    self.delete_selected_transition();
                    self.t.props_open = false;
                }
            });
        if !open {
            self.t.props_open = false;
        }
    }

    /// Put a new look, length and sound on a transition, as one undo step.
    fn change_transition(&mut self, id: TransitionId, kind: &str, len: Time, audio: bool) {
        let Some((clip, edge)) = self.project.timeline.transition(id).map(|t| (t.after, t.edge)) else { return };
        self.edit("Changed transition", |tl| {
            let id = tl.set_transition_edge(clip, edge, kind, len)?;
            if let Some(x) = tl.transitions.iter_mut().find(|x| x.id == id) {
                x.audio = audio;
            }
            Ok(())
        });
    }

    /// The menu of transition looks.
    fn transition_look(&mut self, ui: &mut egui::Ui, id: TransitionId, width: f32) {
        let Some(t) = self.project.timeline.transition(id).cloned() else { return };
        let mut kind = t.kind.clone();
        egui::ComboBox::from_id_salt("tr-kind").selected_text(transitions::name_of(&kind)).width(width).height(400.0).show_ui(ui, |ui| {
            let mut group = "";
            for (k, name, g) in KINDS {
                if *g != group {
                    group = g;
                    ui.label(egui::RichText::new(*g).color(DIM).small());
                }
                ui.selectable_value(&mut kind, k.to_string(), *name);
            }
        });
        if kind != t.kind {
            self.change_transition(id, &kind, t.duration, t.audio);
        }
    }

    /// The length slider and whether the sound crossfades too.
    fn transition_length(&mut self, ui: &mut egui::Ui, id: TransitionId) {
        let Some(t) = self.project.timeline.transition(id).cloned() else { return };
        let window = self.project.timeline.transition_windows().into_iter().find(|w| w.id == id);
        let mut secs = t.duration.secs() as f32;
        let slider = ui.add(egui::Slider::new(&mut secs, 0.1..=4.0).suffix(" s").max_decimals(2).step_by(0.05)).on_hover_text("Length. It can't take more than half of either clip.");
        let mut audio = t.audio;
        ui.checkbox(&mut audio, "Sound").on_hover_text("Crossfade the two clips' sound too");
        if let Some(w) = window.filter(|w| (w.end - w.start) < t.duration) {
            ui.label(egui::RichText::new(format!("shown {:.2} s", (w.end - w.start).secs())).color(DIM)).on_hover_text("A clip next to it is short, so the transition is shortened to fit");
        }
        let new_len = Time::from_secs(secs as f64);
        // Dragging the slider makes one undo step, not one per frame.
        let changed_len = slider.drag_stopped() || (slider.changed() && !slider.dragged());
        if changed_len || audio != t.audio {
            self.change_transition(id, &t.kind, if changed_len { new_len } else { t.duration }, audio);
        } else if slider.dragged() {
            // Live while dragging, recorded on release.
            if let Some(x) = self.project.timeline.transitions.iter_mut().find(|x| x.id == id) {
                x.duration = new_len;
                self.rev += 1;
            }
        }
    }

    /// The transitions browser, in place of the media pool.
    pub(crate) fn transitions_browser(&mut self, ui: &mut egui::Ui) {
        // Previews are drawn in the accent colour: again when it changes.
        let acc = accent();
        let key = egui::Id::new("transition-previews-accent");
        if !self.t.asked || ui.ctx().data(|d| d.get_temp::<Color32>(key)) != Some(acc) {
            self.t.asked = true;
            ui.ctx().data_mut(|d| d.insert_temp(key, acc));
            make_previews(self.t.tx.clone(), ui.ctx().clone(), acc);
        }
        let now = ui.input(|i| i.time);
        let mut apply: Option<String> = None;
        // Keep the grid to the panel's width; wrapped tiles must never widen it.
        let width = ui.available_width();
        egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
            ui.set_max_width(width - 16.0);
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.t.search).hint_text("Search transitions").desired_width((width - 110.0).max(80.0)));
                if ui.button("+ Match template").on_hover_text("Approximate: picks the closest built-in transition by the template's name and keywords. It does not run the template.").clicked() {
                    if let Some(paths) = rfd::FileDialog::new()
                        .add_filter("Transition templates", &["setting", "prfpset", "motr", "moef", "moti"])
                        .pick_files()
                    {
                        let mut count = 0usize;
                        for p in paths {
                            let content = std::fs::read_to_string(&p).unwrap_or_default();
                            let fname = p.file_name().and_then(|s| s.to_str()).unwrap_or("template");
                            self.t.imported.push(map_plugin_template(fname, &content));
                            count += 1;
                        }
                        if count > 0 {
                            self.t.filter = FilterTab::Plugins;
                            self.status = format!("Matched {count} template(s) to the closest built-in look (approximate).");
                        }
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for (tab, label) in [
                    (FilterTab::All, "All"),
                    (FilterTab::BuiltIn, "Built-in"),
                    (FilterTab::Plugins, "Matched"),
                    (FilterTab::Favorites, "★ Favorites"),
                ] {
                    ui.selectable_value(&mut self.t.filter, tab, label);
                }
            });
            ui.add_space(4.0);
            ui.add(egui::Label::new(egui::RichText::new("Drag onto a cut, double-click to apply, or click ★ to favorite.").color(DIM).small()).wrap());
            ui.add_space(4.0);
            let query = self.t.search.to_lowercase();
            let filter_now = self.t.filter;
            let favs_now = self.t.favs.clone();
            let matches = move |k: &(&str, &str, &str)| {
                let text_ok = query.is_empty() || k.1.to_lowercase().contains(&query) || k.2.to_lowercase().contains(&query);
                let tab_ok = match filter_now {
                    FilterTab::All => true,
                    FilterTab::BuiltIn => !k.0.starts_with("fu-"),
                    FilterTab::Plugins => k.0.starts_with("fu-"),
                    FilterTab::Favorites => favs_now.iter().any(|f| f == k.0),
                };
                text_ok && tab_ok
            };
            let query = self.t.search.to_lowercase();
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(width - 16.0);
                if matches!(self.t.filter, FilterTab::All | FilterTab::Plugins) && !self.t.imported.is_empty() {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("Imported Plugins / Templates").color(TEXT).strong());
                    for imp in &self.t.imported {
                        if !query.is_empty() && !imp.name.to_lowercase().contains(&query) {
                            continue;
                        }
                        let btn = ui.button(format!("[{}] {}  →  {}", imp.source_fmt, imp.name, transitions::name_of(&imp.mapped_kind)));
                        if btn.double_clicked() || btn.clicked() {
                            apply = Some(imp.mapped_kind.clone());
                        }
                    }
                    ui.add_space(4.0);
                }
                let mut sections: Vec<(&str, Vec<&(&str, &str, &str)>)> = Vec::new();
                if query.is_empty() && self.t.filter == FilterTab::All {
                    let fav_items: Vec<_> = self.t.favs.iter().filter_map(|f| KINDS.iter().find(|k| k.0 == f)).collect();
                    if !fav_items.is_empty() {
                        sections.push(("Your favourites", fav_items));
                    }
                }
                for k in KINDS.iter().filter(|k| matches(k)) {
                    match sections.iter_mut().find(|s| s.0 == k.2) {
                        Some(s) => s.1.push(k),
                        None => sections.push((k.2, vec![k])),
                    }
                }
                for (title, kinds) in sections {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(title).color(TEXT).strong());
                    ui.add_space(2.0);
                    // Rows sized to the panel, so the grid can never push it wider.
                    let cols = (((width - 16.0 + 8.0) / 108.0).floor() as usize).max(1);
                    for row in kinds.chunks(cols) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                            for (kind, name, _) in row {
                                let id = egui::Id::new(("tr-tile", title, kind));
                                let tile = ui.dnd_drag_source(id, Dragged(kind.to_string()), |ui| {
                                    let (rect, _) = ui.allocate_exact_size(Vec2::new(100.0, 78.0), Sense::hover());
                                    let p = ui.painter();
                                    let thumb = Rect::from_min_size(rect.min, Vec2::new(100.0, 56.0));
                                    p.rect_filled(thumb, 3.0, BG2);
                                    if let Some(frames) = self.t.previews.get(*kind) {
                                        // Still on the middle frame; it plays while the pointer rests on it.
                                        let frame = match &self.t.hover_since {
                                            Some((k, since)) if k == kind => ((now - since) * PREVIEW_FRAMES as f64 / 1.2) as usize % frames.len(),
                                            _ => frames.len() / 2,
                                        };
                                        p.image(frames[frame].id(), thumb.shrink(1.0), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                                    }
                                    p.rect_stroke(thumb, 3.0, Stroke::new(1.0_f32, Color32::from_gray(70)), StrokeKind::Inside);
                                    p.with_clip_rect(rect).text(Pos2::new(rect.left() + 1.0, thumb.bottom() + 4.0), Align2::LEFT_TOP, *name, FontId::proportional(10.5), TEXT);
                                });
                                let is_fav = self.t.favs.iter().any(|f| f == kind);
                                let star_r = Rect::from_min_size(Pos2::new(tile.response.rect.right() - 18.0, tile.response.rect.top() + 2.0), Vec2::splat(16.0));
                                let resp = ui.interact(tile.response.rect, id.with("click"), Sense::click());
                                // The star after the tile, so it is on top and gets its own clicks.
                                let star_resp = ui.interact(star_r, id.with("star"), Sense::click());
                                ui.painter().text(
                                    star_r.center(),
                                    Align2::CENTER_CENTER,
                                    if is_fav { "★" } else { "☆" },
                                    FontId::proportional(12.0),
                                    if is_fav { Color32::from_rgb(255, 214, 48) } else { Color32::from_gray(170) },
                                );
                                if star_resp.clicked() {
                                    if is_fav {
                                        self.t.favs.retain(|f| f != kind);
                                    } else {
                                        self.t.favs.push((*kind).to_string());
                                    }
                                }
                                if resp.hovered() {
                                    if self.t.hover_since.as_ref().is_none_or(|(k, _)| k != kind) {
                                        self.t.hover_since = Some((kind.to_string(), now));
                                    }
                                    ui.painter().rect_stroke(
                                        Rect::from_min_size(resp.rect.min, Vec2::new(100.0, 56.0)),
                                        3.0,
                                        Stroke::new(1.5_f32, accent()),
                                        StrokeKind::Inside,
                                    );
                                    ui.ctx().request_repaint();
                                }
                                if resp.double_clicked() {
                                    apply = Some(kind.to_string());
                                } else if resp.clicked() {
                                    if self.project.timeline.cut_or_edge_near(self.playhead, None).is_none() {
                                        self.status = "Put a clip on the timeline first.".into();
                                    } else {
                                        self.status = format!("{name}: drag onto any clip edge or cut on V1, V2, or BG — or double-click to apply.");
                                    }
                                }
                                resp.on_hover_text(format!("{name}\nDrag onto any clip edge or cut, or double-click"));
                            }
                        });
                        ui.add_space(2.0);
                    }
                }
            });
        });
        if !ui.ui_contains_pointer() {
            self.t.hover_since = None;
        }
        if let Some(kind) = apply {
            let target = self
                .selected
                .and_then(|sel| {
                    let targets = self.project.timeline.transition_targets();
                    targets
                        .into_iter()
                        .filter(|t| t.0 == sel)
                        .min_by_key(|t| (t.3 .0 - self.playhead.0).abs())
                })
                .or_else(|| self.project.timeline.cut_or_edge_near(self.playhead, None));
            match target {
                Some((clip, edge, _, _, _)) => self.apply_transition_edge(clip, edge, &kind),
                None => self.status = "Put a clip on the timeline first.".into(),
            }
        }
    }
}

impl App {
    /// The tabs at the top of the left panel on the Edit page.
    pub(crate) fn left_tabs(&mut self, ui: &mut egui::Ui) {
        // Which browser is open: 0 Media, 1 Transitions, 2 Titles,
        // 3 Backgrounds, 4 FX, 5 Elements, 6 Presets, 7 Captions.
        let open = [
            self.t.browsing,
            self.ti.browsing,
            self.bg.browsing,
            self.fx.browsing,
            self.el_browsing,
            self.presets.browsing,
            self.c.browsing,
        ]
        .iter()
        .position(|b| *b)
        .map_or(0, |i| i + 1);
        let last_key = egui::Id::new("effects-last");
        if open > 0 {
            ui.ctx().data_mut(|d| d.insert_temp(last_key, open));
        }
        let mut pick = None;
        let scripts = self.scripts_browsing;
        let mut open_scripts = false;
        // Three big tabs: Media, Effects and Scripts (one-click routines).
        egui::Frame::new().fill(BG2).inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (k, name, hint) in [
                    (0, "\u{E464}  Media", "Your imported files"),
                    (1, "✨  Effects", "Transitions, titles, backgrounds, effects, elements, presets and caption styles"),
                    (2, "⚡  Scripts", "One click does a few edits for you, like your intro fade"),
                ] {
                    let on = if scripts { k == 2 } else { (open > 0) == (k == 1) };
                    let text = egui::RichText::new(name).size(13.0).color(if on { egui::Color32::WHITE } else { DIM });
                    let b = egui::Button::new(text).fill(if on { egui::Color32::from_rgb(52, 54, 64) } else { egui::Color32::TRANSPARENT }).corner_radius(4.0).min_size(Vec2::new(78.0, 26.0));
                    if ui.add(b).on_hover_text(hint).clicked() {
                        if k == 2 {
                            open_scripts = true;
                        } else {
                            pick = Some(if k == 0 { 0 } else if open > 0 { open } else { ui.ctx().data(|d| d.get_temp::<usize>(last_key)).unwrap_or(1) });
                        }
                    }
                }
            });
            // Under Effects, its kinds in one slim row.
            if open > 0 && !scripts {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
                    let kinds: [(&str, &str); 7] = [
                        ("Transitions", "Drag one onto a cut or a clip's edge"),
                        ("Titles", "Drag one onto the timeline"),
                        ("Backgrounds", "Drag one under your clips"),
                        ("FX", "Effects: drag one onto a clip"),
                        ("Elements", "Avatars, your own files (like green screens), and saved blocks"),
                        ("Presets", "Saved Element Presets: keyed, resized & styled clips you can reuse and edit together"),
                        ("Captions", "Caption styles and animations"),
                    ];
                    for (i, (name, hint)) in kinds.iter().enumerate() {
                        let on = open == i + 1;
                        let text = egui::RichText::new(*name).size(11.5).color(if on { egui::Color32::WHITE } else { DIM });
                        let b = egui::Button::new(text).fill(if on { accent().linear_multiply(0.22) } else { egui::Color32::TRANSPARENT }).corner_radius(3.0);
                        if ui.add(b).on_hover_text(*hint).clicked() {
                            pick = Some(i + 1);
                        }
                    }
                });
            }
        });
        if open_scripts {
            self.scripts_browsing = true;
        }
        if let Some(i) = pick {
            self.scripts_browsing = false;
            (self.t.browsing, self.ti.browsing, self.bg.browsing, self.fx.browsing, self.el_browsing, self.presets.browsing, self.c.browsing) =
                (i == 1, i == 2, i == 3, i == 4, i == 5, i == 6, i == 7);
        }
    }
}

/// The parts of a transition, one folding section each.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum TransitionPart {
    Look,
    Length,
}

impl TransitionPart {
    pub(crate) const ALL: [TransitionPart; 2] = [TransitionPart::Look, TransitionPart::Length];

    pub(crate) fn title(self) -> &'static str {
        match self {
            TransitionPart::Look => "Look",
            TransitionPart::Length => "Length and sound",
        }
    }

    /// Put this part back to a new transition's: a one-second cross
    /// dissolve that crossfades the sound.
    pub(crate) fn reset(self, t: &mut retrocut_core::transitions::Transition) {
        match self {
            TransitionPart::Look => t.kind = DEFAULT_KIND.into(),
            TransitionPart::Length => (t.duration, t.audio) = (Time::from_secs(DEFAULT_SECS), true),
        }
    }

    pub(crate) fn differs(self, t: &retrocut_core::transitions::Transition) -> bool {
        let mut d = t.clone();
        self.reset(&mut d);
        d != *t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use retrocut_core::transitions::Transition;

    fn dissolve() -> Transition {
        Transition { id: 1, after: 1, edge: TransitionEdge::End, kind: DEFAULT_KIND.into(), duration: Time::from_secs(DEFAULT_SECS), audio: true }
    }

    #[test]
    fn a_new_cross_dissolve_has_no_changed_sections() {
        assert!(TransitionPart::ALL.iter().all(|p| !p.differs(&dissolve())));
    }

    #[test]
    fn a_longer_silent_transition_marks_length_and_sound() {
        let mut t = Transition { duration: Time::from_secs(2.0), audio: false, ..dissolve() };
        assert!(TransitionPart::Length.differs(&t));
        assert!(!TransitionPart::Look.differs(&t));
        TransitionPart::Length.reset(&mut t);
        assert_eq!(t, dissolve());
    }
}
