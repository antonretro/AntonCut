//! Interactive Learn & Documentation Hub + low-poly 90s 3D Retro Buddy
//! assistant (animated at a stepped 6 fps retro frame rate with optional
//! synthesized chimes).

use crate::theme::*;
use crate::{accent, App, Page};
use eframe::egui::{self, Align2, Color32, Pos2, Rect, RichText, Stroke, StrokeKind, Vec2};

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GuideTarget {
    MediaPool,
    ElementsTab,
    FxTab,
    TitlesTab,
    BackgroundsTab,
    Timeline,
    Viewer,
    LookPage,
    SoundPage,
    ExportPage,
}

#[derive(Clone, Copy)]
pub(crate) struct DocTopic {
    pub id: &'static str,
    pub category: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    pub steps: &'static [&'static str],
    pub shortcut: Option<&'static str>,
    pub target: GuideTarget,
    pub buddy_tip: &'static str,
}

pub(crate) const TOPICS: &[DocTopic] = &[
    DocTopic {
        id: "getting_started",
        category: "Getting Started",
        title: "Importing Media & Building Your Edit",
        summary: "Drop videos, images, or audio into the Media Pool or straight onto the timeline. AntonCut keeps your Main (V1) track gap-free while letting Overlays (V2+) float freely above it.",
        steps: &[
            "1. Drag files from Windows Explorer into the Media Pool (or click + Import).",
            "2. Drag a clip onto Main (V1) — hovering before Clip 0 shows a bright + INSERT bar.",
            "3. Drag B-roll, PNGs, or green-screen overlays onto Overlay 1 (V2) above your Main clip.",
            "4. Press Space to play/pause, J/K/L to shuttle, and B (or Ctrl+B) to split at the playhead.",
        ],
        shortcut: Some("Space = Play/Pause · B = Blade · Ctrl+B = Split"),
        target: GuideTarget::MediaPool,
        buddy_tip: "Hey! Drop your main video onto V1 first, then stack B-roll and Subscribe buttons on Overlay 1 above it!",
    },
    DocTopic {
        id: "timeline_tracks",
        category: "Timeline & Tracks",
        title: "Main Track, Overlays, Vertical Lock & Linking",
        summary: "Moving clips between tracks (e.g. Main up to Overlay) locks their horizontal time position within 32 px so they stay lined up unless you deliberately drag them away.",
        steps: &[
            "• Lift Main → Overlay: Drag any Main (V1) clip straight up onto Overlay 1 (V2). Linked/selected overlays lift up a lane with it.",
            "• Stay Aligned: Moving vertically between tracks keeps your exact timecode until you drag >32 px left or right.",
            "• Group / Link: Box-select multiple clips (video, audio, titles) and press G to Group or Ctrl+Alt+L to Link/Glue.",
            "• Freeze Frame: Press F (or right-click a clip) to insert a 2-second freeze-frame hold.",
        ],
        shortcut: Some("G = Group · Ctrl+Alt+L = Link/Glue · F = Freeze Frame"),
        target: GuideTarget::Timeline,
        buddy_tip: "Dragging a clip straight up to Overlay locks its timing automatically — no more accidental slips!",
    },
    DocTopic {
        id: "element_presets",
        category: "Element Presets",
        title: "Saving & Editing Reusable Element Presets",
        summary: "Configure a clip once (green-screen Chroma Key, corner scale & position, Drop Shadow, Color, Sound), save it as an Element Preset, and reuse it in one click across any project.",
        steps: &[
            "1. Style your clip (e.g. Subscribe button scaled to corner + Chroma Key + Drop Shadow).",
            "2. Right-click the clip → \"★ Save as Element Preset...\" and give it a name.",
            "3. Click the preset card in Elements → Saved Presets to drop it onto V2 at the playhead.",
            "4. Click ✎ on any preset card to open the isolated Preset Editor — saving updates every linked instance on your timeline!",
        ],
        shortcut: Some("Right-click clip → ★ Save as Element Preset..."),
        target: GuideTarget::ElementsTab,
        buddy_tip: "Save your Subscribe button once as an Element Preset! Edit it later with ✎ and every copy updates at once!",
    },
    DocTopic {
        id: "greenscreen_fx",
        category: "Effects & Green Screen",
        title: "Chroma Key, Drop Shadow & FX Adjustment Layers",
        summary: "Remove green/blue backgrounds cleanly while keeping crisp whites, add soft Drop Shadows or glows, or drop an FX Adjustment Layer over multiple clips.",
        steps: &[
            "1. Select an overlay clip and open the FX tab in the Inspector (or drag effects from the FX browser).",
            "2. Add Chroma Key to remove green screen (adjust Amount & Despill).",
            "3. Add Drop Shadow: set Distance = 0, Angle = 0, and raise Softness for a clean uniform glow/shadow.",
            "4. Save your favorite multi-effect stack under ★ Attribute Presets ▾, or save the whole clip as an Element Preset.",
        ],
        shortcut: Some("FX Tab → + Add Effect → Chroma Key / Drop Shadow"),
        target: GuideTarget::FxTab,
        buddy_tip: "Tip: Set Drop Shadow Distance to 0 and turn up Softness to get a smooth ambient shadow or glow!",
    },
    DocTopic {
        id: "motion_titles",
        category: "Motion, Titles & Backgrounds",
        title: "Corner PiP, Keyframes, Title Layers & Retro Backgrounds",
        summary: "Resize and position overlays directly on the Viewer or in the Motion tab, animate with keyframes, and add retro Crumpled Paper or Starburst backgrounds.",
        steps: &[
            "• Motion / PiP: Select any overlay clip to drag its corner handles directly in the Viewer, or dial exact Scale/X/Y in Inspector → Video.",
            "• Title Layers: Open the Titles tab to add text overlays that live on their own Title track and can be dragged/trimmed freely.",
            "• Retro Backgrounds: Open Backgrounds or Elements for animated Crumpled Paper (1–8), Starbursts, and Gradients.",
        ],
        shortcut: Some("Titles Tab / Backgrounds Tab in Left Panel"),
        target: GuideTarget::TitlesTab,
        buddy_tip: "Select an overlay clip and drag its corners right on the video viewer to resize and park it in any corner!",
    },
    DocTopic {
        id: "viewer_export",
        category: "Viewer, Scale & Export",
        title: "100% Scale, High-Res Preview, Fullscreen & Export",
        summary: "Inspect fine details at 100% or 200% scale, switch Preview Quality from Fast (540p) to 720p or Full native resolution, or watch in Fullscreen.",
        steps: &[
            "• Viewer Scale: Click the Scale pill (Fit / 50% / 100% / 200%) in the viewer header or right-click the video.",
            "• Preview Resolution: Click Fast → 720p → Full to preview native 1080p+ sharpness without proxies.",
            "• Fullscreen Preview: Click ⛶ or press F11 (Esc to exit).",
            "• Export: Switch to the Export tab in the bottom bar to render MP4/YouTube-ready video.",
        ],
        shortcut: Some("F11 = Fullscreen · Esc = Exit · Right-click Viewer for Scale/Quality"),
        target: GuideTarget::Viewer,
        buddy_tip: "Want to check crisp edges on your green screen? Switch Quality to Full and Scale to 100%, or hit F11!",
    },
];

pub(crate) struct ActiveGuide {
    pub title: &'static str,
    pub tip: &'static str,
    pub area: &'static str,
    pub step_text: &'static str,
}

pub(crate) struct State {
    pub open: bool,
    pub filter: String,
    pub selected_id: &'static str,
    pub active_guide: Option<ActiveGuide>,
    buddy_tex: Option<egui::TextureHandle>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            open: false,
            filter: String::new(),
            selected_id: TOPICS[0].id,
            active_guide: None,
            buddy_tex: None,
        }
    }
}

impl App {
    /// Lazily load the 256×256 low-poly 90s 3D Retro Buddy 2×2 sprite sheet.
    pub(crate) fn retro_buddy_texture(&mut self, ctx: &egui::Context) -> &egui::TextureHandle {
        self.learn.buddy_tex.get_or_insert_with(|| {
            let raw = include_bytes!("../assets/retro_buddy_sheet.rgba");
            let img = egui::ColorImage::from_rgba_unmultiplied([256, 256], raw);
            ctx.load_texture("retro_buddy_sheet", img, egui::TextureOptions::NEAREST)
        })
    }

    /// Draw the low-poly Retro Buddy animated at a chunky 6 fps stepped frame rate!
    pub(crate) fn paint_retro_buddy(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, size: f32) {
        let t = ctx.input(|i| i.time);
        // Authentic 90s MS Agent stepped 6 fps animation!
        let frame_idx = ((t * 6.0).floor() as usize) % 4;
        let col = (frame_idx % 2) as f32 * 0.5;
        let row = (frame_idx / 2) as f32 * 0.5;
        let uv = Rect::from_min_max(Pos2::new(col, row), Pos2::new(col + 0.5, row + 0.5));
        let tex_id = self.retro_buddy_texture(ctx).id();

        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, 6.0, Color32::from_rgb(18, 18, 22));
        p.rect_stroke(rect, 6.0, Stroke::new(1.0_f32, accent().linear_multiply(0.65)), StrokeKind::Inside);
        // Subtle stepped retro vertical bob on frame 3
        let y_off = if frame_idx == 3 { -2.0 } else { 0.0 };
        let img_rect = rect.shrink(3.0).translate(Vec2::new(0.0, y_off));
        p.image(tex_id, img_rect, uv, Color32::WHITE);
        ctx.request_repaint_after(std::time::Duration::from_millis(166));
    }

    /// Jump straight to the live editor feature for a documentation topic and summon Retro Buddy!
    pub(crate) fn launch_doc_guide(&mut self, topic: &DocTopic) {
        self.learn.open = false;
        self.viewer_fullscreen = false;
        let area = match topic.target {
            GuideTarget::MediaPool => {
                self.page = Page::Edit;
                self.show_pool = true;
                (self.t.browsing, self.ti.browsing, self.bg.browsing, self.fx.browsing, self.el_browsing) = (false, false, false, false, false);
                "pool"
            }
            GuideTarget::ElementsTab => {
                self.page = Page::Edit;
                self.show_pool = true;
                (self.t.browsing, self.ti.browsing, self.bg.browsing, self.fx.browsing, self.el_browsing) = (false, false, false, false, true);
                "pool"
            }
            GuideTarget::FxTab => {
                self.page = Page::Edit;
                self.show_pool = true;
                (self.t.browsing, self.ti.browsing, self.bg.browsing, self.fx.browsing, self.el_browsing) = (false, false, false, true, false);
                "pool"
            }
            GuideTarget::TitlesTab => {
                self.page = Page::Edit;
                self.show_pool = true;
                (self.t.browsing, self.ti.browsing, self.bg.browsing, self.fx.browsing, self.el_browsing) = (false, true, false, false, false);
                "pool"
            }
            GuideTarget::BackgroundsTab => {
                self.page = Page::Edit;
                self.show_pool = true;
                (self.t.browsing, self.ti.browsing, self.bg.browsing, self.fx.browsing, self.el_browsing) = (false, false, true, false, false);
                "pool"
            }
            GuideTarget::Timeline => {
                self.page = Page::Edit;
                "timeline"
            }
            GuideTarget::Viewer => {
                self.page = Page::Edit;
                "viewer"
            }
            GuideTarget::LookPage => {
                self.page = Page::Look;
                "pages"
            }
            GuideTarget::SoundPage => {
                self.page = Page::Sound;
                "pages"
            }
            GuideTarget::ExportPage => {
                self.page = Page::Ship;
                "pages"
            }
        };
        self.learn.active_guide = Some(ActiveGuide {
            title: topic.title,
            tip: topic.buddy_tip,
            area,
            step_text: topic.steps.first().copied().unwrap_or(""),
        });
        if !self.x.settings.hide_retro_buddy {
            retrocut_playback::audio::play_retro_chime("xp_ding", self.monitor_vol);
        }
    }

    /// Render the interactive Learn & Documentation Hub window.
    pub(crate) fn learn_window(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.key_pressed(egui::Key::F1)) {
            self.learn.open = !self.learn.open;
        }
        let mut open = self.learn.open;
        if !open {
            return;
        }
        let mut jump_to: Option<DocTopic> = None;
        let mut start_tour = false;

        egui::Window::new("📘 Learn AntonCut — Interactive Docs")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(760.0, 500.0))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Search docs:");
                    ui.add(egui::TextEdit::singleline(&mut self.learn.filter).hint_text("e.g. preset, green screen, 100%, freeze…").desired_width(240.0));
                    if ui.button("🚀 Start Guided Tour").clicked() {
                        start_tour = true;
                    }
                });
                ui.separator();

                let q = self.learn.filter.trim().to_lowercase();
                let filtered: Vec<&DocTopic> = TOPICS
                    .iter()
                    .filter(|t| {
                        q.is_empty()
                            || t.title.to_lowercase().contains(&q)
                            || t.category.to_lowercase().contains(&q)
                            || t.summary.to_lowercase().contains(&q)
                    })
                    .collect();

                ui.columns(2, |cols| {
                    // Left column: categories & topics
                    cols[0].set_max_width(250.0);
                    egui::ScrollArea::vertical().id_salt("learn_nav").show(&mut cols[0], |ui| {
                        if filtered.is_empty() {
                            ui.label(RichText::new("No matching topics.").color(DIM));
                        }
                        for topic in &filtered {
                            let selected = self.learn.selected_id == topic.id;
                            ui.label(RichText::new(topic.category).small().color(DIM));
                            if ui.selectable_label(selected, RichText::new(topic.title).strong()).clicked() {
                                self.learn.selected_id = topic.id;
                            }
                            ui.add_space(6.0);
                        }
                    });

                    // Right column: interactive article + Retro Buddy tip + Show me in Editor
                    let current = filtered
                        .iter()
                        .copied()
                        .find(|t| t.id == self.learn.selected_id)
                        .or_else(|| filtered.first().copied());

                    if let Some(topic) = current {
                        egui::ScrollArea::vertical().id_salt("learn_body").show(&mut cols[1], |ui| {
                            ui.label(RichText::new(topic.category).small().color(accent()));
                            ui.label(RichText::new(topic.title).size(19.0).strong().color(Color32::WHITE));
                            ui.add_space(6.0);
                            ui.label(RichText::new(topic.summary).color(TEXT));
                            ui.add_space(10.0);

                            egui::Frame::new()
                                .fill(BG2)
                                .stroke(Stroke::new(1.0_f32, LINE))
                                .corner_radius(6.0)
                                .inner_margin(12.0)
                                .show(ui, |ui| {
                                    ui.label(RichText::new("How to do it").strong().color(Color32::WHITE));
                                    ui.add_space(4.0);
                                    for step in topic.steps {
                                        ui.label(*step);
                                        ui.add_space(3.0);
                                    }
                                    if let Some(sc) = topic.shortcut {
                                        ui.add_space(4.0);
                                        ui.label(RichText::new(format!("Shortcut: {sc}")).monospace().small().color(accent()));
                                    }
                                });

                            ui.add_space(12.0);
                            if !self.x.settings.hide_retro_buddy {
                                egui::Frame::new()
                                    .fill(Color32::from_rgb(26, 30, 44))
                                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(80, 125, 210)))
                                    .corner_radius(6.0)
                                    .inner_margin(10.0)
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            self.paint_retro_buddy(ui, ctx, 64.0);
                                            ui.vertical(|ui| {
                                                ui.label(RichText::new("Clappy (Retro Buddy)").strong().color(Color32::from_rgb(140, 195, 255)));
                                                ui.label(topic.buddy_tip);
                                            });
                                        });
                                    });
                                ui.add_space(10.0);
                            }

                            let show_btn = egui::Button::new(RichText::new("👁 Show me in Editor →").strong().color(Color32::WHITE))
                                .fill(accent().linear_multiply(0.9));
                            if ui.add(show_btn).clicked() {
                                jump_to = Some(*topic);
                            }
                        });
                    }
                });
            });

        self.learn.open = open;
        if start_tour {
            self.learn.open = false;
            self.start_tour();
            if !self.x.settings.hide_retro_buddy {
                retrocut_playback::audio::play_retro_chime("xp_ding", self.monitor_vol);
            }
        } else if let Some(topic) = jump_to {
            self.launch_doc_guide(&topic);
        }
    }

    /// Render the live spotlight + Retro Buddy speech bubble when a doc guide is active.
    pub(crate) fn active_guide_overlay(&mut self, ctx: &egui::Context) {
        let Some(guide) = self.learn.active_guide.as_ref() else {
            return;
        };
        let title = guide.title;
        let tip = guide.tip;
        let step_text = guide.step_text;
        let target = self.h.areas.get(guide.area).copied();

        if let Some(rect) = target {
            let pulse = ((ctx.input(|i| i.time) * 3.5).sin() * 0.5 + 0.5) as f32;
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("guide_hl")));
            p.rect_stroke(
                rect.expand(2.0),
                4.0,
                Stroke::new(2.5_f32, accent().linear_multiply(0.65 + 0.35 * pulse)),
                StrokeKind::Outside,
            );
        }

        let mut close_guide = false;
        let mut reopen_docs = false;
        let screen = ctx.screen_rect();
        let pos = Pos2::new(screen.right() - 20.0, screen.bottom() - 64.0);
        egui::Area::new(egui::Id::new("retro_buddy_guide"))
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_BOTTOM)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Color32::from_rgb(24, 28, 40))
                    .stroke(Stroke::new(1.5_f32, Color32::from_rgb(100, 155, 240)))
                    .corner_radius(10.0)
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.set_max_width(370.0);
                        ui.horizontal(|ui| {
                            if !self.x.settings.hide_retro_buddy {
                                self.paint_retro_buddy(ui, ctx, 76.0);
                            }
                            ui.vertical(|ui| {
                                ui.label(RichText::new(title).strong().color(Color32::WHITE));
                                ui.add_space(3.0);
                                ui.label(RichText::new(tip).color(TEXT));
                                if !step_text.is_empty() {
                                    ui.add_space(3.0);
                                    ui.label(RichText::new(step_text).small().color(DIM));
                                }
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    if ui.button("📘 Back to Docs").clicked() {
                                        reopen_docs = true;
                                        close_guide = true;
                                    }
                                    if ui.button("Got it!").clicked() {
                                        close_guide = true;
                                    }
                                });
                            });
                        });
                    });
            });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close_guide = true;
        }
        if close_guide {
            self.learn.active_guide = None;
            if reopen_docs {
                self.learn.open = true;
            }
        }
    }
}
