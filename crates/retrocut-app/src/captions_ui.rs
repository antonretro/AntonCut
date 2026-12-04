//! Captions in the app: transcribing the timeline's sound, drawing the
//! caption over the viewer, and the Captions page.

use crate::{strip, App, accent, BG0, BG1, BG2, DIM, TEXT};
use eframe::egui::{self, text::LayoutJob, Align2, Color32, FontFamily, FontId, Pos2, Rect, Sense, TextFormat, Vec2};
use retrocut_core::captions::{self, Line};
use retrocut_core::{CaptionAnim, CaptionRules, CaptionStyle, MediaId, Time, Word};
use retrocut_media::transcribe::{transcribe_with_status, Heard};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

enum Msg {
    Status { name: String, file: usize, of: usize, detail: String },
    Progress { name: String, file: usize, of: usize, part: f32 },
    Words(MediaId, Vec<Heard>),
    Failed(String),
    Done,
}

/// A caption style picked up from the Captions tab, to drop on a clip,
/// the timeline or the viewer.
pub struct StyleDrag(pub CaptionStyle);

/// A caption style you saved to use in any project: the Custom look and
/// everything else that makes it (animation, size, place, shadow).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct MyCaptionStyle {
    pub name: String,
    pub look: retrocut_core::captions::CustomLook,
    #[serde(default)]
    pub anim: CaptionAnim,
    #[serde(default = "one")]
    pub scale: f32,
    #[serde(default)]
    pub raise: f32,
    #[serde(default)]
    pub shadow_size: Option<f32>,
    #[serde(default = "half")]
    pub shadow_dark: f32,
    #[serde(default)]
    pub shadow_colour: Option<[u8; 3]>,
    #[serde(default = "down_right")]
    pub shadow_angle: f32,
    #[serde(default)]
    pub outline_colour: Option<[u8; 3]>,
    #[serde(default)]
    pub outline_size: Option<f32>,
    #[serde(default)]
    pub auto_size: bool,
}

fn down_right() -> f32 {
    45.0
}

fn one() -> f32 {
    1.0
}

fn half() -> f32 {
    0.5
}

fn my_styles_file() -> PathBuf {
    crate::settings::Settings::file().with_file_name("my-caption-styles.json")
}

fn load_my_styles() -> Vec<MyCaptionStyle> {
    std::fs::read(my_styles_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_my_styles(list: &[MyCaptionStyle]) {
    if let Some(dir) = my_styles_file().parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_vec_pretty(list) {
        let _ = std::fs::write(my_styles_file(), json);
    }
}

#[derive(Default)]
pub struct State {
    /// Your saved caption styles, read once.
    my_styles: Option<Vec<MyCaptionStyle>>,
    /// The saved style whose remove button was pressed once.
    removing_style: Option<String>,
    /// The name being typed for a style about to be saved.
    naming: Option<String>,
    /// What the Take Picker cut last: (from, to, what), timeline seconds
    /// before the cut, so each join can be listened to.
    pub(crate) last_cuts: Vec<(f64, f64, String)>,
    /// The Voice Editor window, while open (see `voice_editor_ui.rs`).
    pub(crate) voice_editor: Option<crate::voice_editor_ui::VoiceEditor>,
    /// Voice Editor work not yet applied, per recording, so closing the
    /// window or switching recording never throws it away.
    pub(crate) voice_drafts: std::collections::HashMap<MediaId, Vec<(f64, f64)>>,
    /// Recordings whose every join has been listened to and okayed.
    pub(crate) voice_checked: std::collections::HashSet<MediaId>,
    /// Show the Captions tab instead of the media pool.
    pub(crate) browsing: bool,
    /// The Captions page shows the words (transcript and takes) instead of
    /// its settings.
    pub(crate) words_tab: bool,
    lines: Vec<Line>,
    /// The timeline revision `lines` was worked out for.
    lines_rev: Option<(u64, u64)>,
    rx: Option<Receiver<Msg>>,
    cancel: Arc<AtomicBool>,
    progress: String,
    clip_dialog: Option<MediaId>,
    part: f32,
    /// When Make captions started, and how far it is over all files (0 to 1),
    /// for the time-left estimate.
    run_started: Option<std::time::Instant>,
    overall: f32,
    note: Option<String>,
    /// The line being retyped: its number and the text so far.
    editing: Option<(usize, String)>,
    /// Lines picked in the transcript (click, Shift+click, Ctrl+click), to cut
    /// from the video or put B-roll over.
    picked: Vec<usize>,
    /// What Take Picker found, while its list is open (see `takes_ui.rs`).
    pub(crate) takes: Option<Vec<retrocut_core::takes::Phrase>>,
    /// Speech sources currently checked for transcription on the Captions page.
    selected_sources: std::collections::HashSet<MediaId>,
    /// Speech sources already seen so newly added files default to checked once.
    known_sources: std::collections::HashSet<MediaId>,
}

/// Load the caption fonts from Windows. Without them the app's own font is
/// used, so captions still show.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let folders: Vec<PathBuf> = [("WINDIR", "Fonts"), ("LOCALAPPDATA", "Microsoft/Windows/Fonts")]
        .iter()
        .filter_map(|(var, sub)| std::env::var_os(var).map(|base| PathBuf::from(base).join(sub)))
        .collect();
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (family, files) in [("captions", ["OpenSans-Bold.ttf", "arialbd.ttf", "segoeuib.ttf"]), ("captions-round", ["ARLRDBD.TTF", "arialbd.ttf", "segoeuib.ttf"])] {
        let found = files.iter().flat_map(|f| folders.iter().map(move |d| d.join(f))).find_map(|p| std::fs::read(p).ok());
        let mut list = fallback.clone();
        if let Some(bytes) = found {
            fonts.font_data.insert(family.into(), Arc::new(egui::FontData::from_owned(bytes)));
            list.insert(0, family.into());
        }
        fonts.families.insert(FontFamily::Name(family.into()), list);
    }
    // After the caption families, so their fallback list stays as it was.
    crate::theme::install_fonts(&mut fonts);
    crate::fonts::install(&mut fonts);
    ctx.set_fonts(fonts);
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

impl App {
    /// Keep the caption lines in step with the timeline.
    /// Work the caption lines out again when the timeline or the caption
    /// settings have changed. Run every frame, so captions follow a moved
    /// voice clip on any page (it is free when nothing changed).
    pub(crate) fn refresh_captions(&mut self) {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        format!("{:?}", self.project.captions).hash(&mut h);
        let key = (self.rev, h.finish());
        if self.c.lines_rev != Some(key) {
            self.c.lines_rev = Some(key);
            self.c.lines = captions::lines(&self.project);
        }
    }

    /// The caption lines as they are now (call `refresh_captions` first).
    /// The caption lines, for snapping to; none while captions are off.
    pub(crate) fn caption_lines(&self) -> &[Line] {
        if self.project.captions.show { &self.c.lines } else { &[] }
    }

    /// Draw the caption for the playhead over the viewer's picture, the same
    /// size and place it will have in the export.
    pub(crate) fn draw_captions(&self, p: &egui::Painter, canvas: Rect) {
        if !self.project.captions.show {
            return;
        }
        let Some(t) = self.viewer_frame_time else { return };
        // Stopped at the end, the playhead sits just past the last frame:
        // show that last frame's caption, as the exported video has it.
        let end = self.project.timeline.duration();
        let t = if t >= end && end > Time::ZERO {
            let f = self.project.format();
            end - Time::from_secs(f.fps_den.max(1) as f64 / f.fps_num.max(1) as f64)
        } else {
            t
        };
        let Some(li) = self.c.lines.iter().position(|l| t >= l.start && t < l.end) else { return };
        let line = &self.c.lines[li];
        let look = self.project.captions.look();
        let words: Vec<&str> = line.words.iter().map(|w| w.text.as_str()).collect();
        let mut centre = Pos2::new(canvas.center().x, canvas.bottom() - self.project.captions.height_from_bottom() * canvas.height());
        let mut letter = look.size * canvas.width();
        let mut painter = p.with_clip_rect(canvas);
        // How the caption leaves: only when no caption follows straight away.
        let exit = self.project.captions.exit;
        let left = line.end.secs() - t.secs();
        if exit != captions::CaptionExit::Cut && left < captions::EXIT_SECS && captions::leaves_into_gap(&self.c.lines, li) {
            let k = (1.0 - left / captions::EXIT_SECS).clamp(0.0, 1.0) as f32;
            painter.multiply_opacity(1.0 - k);
            match exit {
                captions::CaptionExit::Pop => letter *= 1.0 - 0.4 * k,
                captions::CaptionExit::Drop => centre.y += 0.6 * letter * k,
                _ => {}
            }
        }
        let on = line.spoken_at(t);
        // How long the spoken word has been heard, and how long it lasts
        // (until the next word, as the export counts it).
        let timing = on.map_or((0.0, 0.0), |i| {
            let start = line.words[i].start;
            let next = line.words.get(i + 1).map_or(line.end.secs(), |n| n.start);
            (t.secs() - start, next - start)
        });
        // Never past the frame's edges, even if a line is longer than expected.
        paint_words(&painter, look, self.project.captions.anim, &words, on, timing, letter, centre, Some(canvas.width() * 0.96));
    }

    /// Size and place of every caption at once (in the Captions tab and in
    /// the Inspector when nothing is selected).
    pub(crate) fn caption_size_controls(&mut self, ui: &mut egui::Ui) {
        let look = self.project.captions.look();
        let mut c = self.project.captions.clone();
        let mut scale = c.scale * 100.0;
        let mut raise = c.raise * 100.0;
        let mut outline_col = look.outline;
        let mut outline = look.outline_size * 100.0;
        let mut shadow = if look.shadow { look.shadow_depth / 0.04 * 100.0 } else { 0.0 };
        let mut shadow_col = look.shadow_colour;
        let mut angle = look.shadow_angle;
        let mut dark = look.shadow_dark * 100.0;
        let mut soft = look.shadow_soft * 100.0;
        let mut auto = c.auto_size;
        let (mut gradient, mut grad_top, mut grad_bottom) = (c.gradient, c.gradient_top, c.gradient_bottom);
        egui::Grid::new("caption-size").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label(egui::RichText::new("Size").color(TEXT));
            ui.horizontal(|ui| {
                ui.add_enabled(!auto, egui::Slider::new(&mut scale, 40.0..=200.0).suffix(" %").step_by(1.0)).on_hover_text("Every caption bigger or smaller (100 % is the style as designed)");
                ui.checkbox(&mut auto, "Auto").on_hover_text("Size the captions to the frame: a full line fills most of the width, in any format and style");
            });
            ui.end_row();
            ui.label(egui::RichText::new("Height").color(TEXT));
            ui.add(egui::Slider::new(&mut raise, -10.0..=70.0).suffix(" %").step_by(1.0)).on_hover_text("Move every caption up or down the frame");
            ui.end_row();
        });
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Fill").color(TEXT).strong());
        ui.horizontal(|ui| {
            ui.checkbox(&mut gradient, "Gradient").on_hover_text("Colour the letters from top to bottom instead of one colour. The word being spoken keeps its highlight colour");
            ui.add_enabled_ui(gradient, |ui| {
                ui.color_edit_button_srgb(&mut grad_top).on_hover_text("Top colour");
                ui.color_edit_button_srgb(&mut grad_bottom).on_hover_text("Bottom colour");
            });
        });
        ui.add_space(6.0);
        ui.label(egui::RichText::new(if look.boxed { "Box" } else { "Outline" }).color(TEXT).strong());
        egui::Grid::new("caption-outline").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label(egui::RichText::new("Colour").color(TEXT));
            ui.color_edit_button_srgb(&mut outline_col);
            ui.end_row();
            ui.label(egui::RichText::new(if look.boxed { "Padding" } else { "Thickness" }).color(TEXT));
            ui.add(egui::Slider::new(&mut outline, 0.0..=50.0).suffix(" %").step_by(1.0)).on_hover_text(if look.boxed { "Space round the words inside the box" } else { "How thick the outline is (0 = none)" });
            ui.end_row();
        });
        if !look.boxed {
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Shadow").color(TEXT).strong());
            egui::Grid::new("caption-shadow").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                ui.label(egui::RichText::new("Colour").color(TEXT));
                ui.color_edit_button_srgb(&mut shadow_col);
                ui.end_row();
                ui.label(egui::RichText::new("Distance").color(TEXT));
                ui.add(egui::Slider::new(&mut shadow, 0.0..=400.0).suffix(" %").step_by(5.0)).on_hover_text("How far the shadow falls (0 = no shadow)");
                ui.end_row();
                ui.label(egui::RichText::new("Angle").color(TEXT));
                ui.add(egui::Slider::new(&mut angle, 0.0..=360.0).suffix("°").step_by(1.0)).on_hover_text("Which way it falls: 0° right, 90° down, 180° left, 270° up");
                ui.end_row();
                ui.label(egui::RichText::new("Opacity").color(TEXT));
                ui.add(egui::Slider::new(&mut dark, 0.0..=100.0).suffix(" %").step_by(1.0)).on_hover_text("How dark the shadow is");
                ui.end_row();
                ui.label(egui::RichText::new("Softness").color(TEXT));
                ui.add(egui::Slider::new(&mut soft, 0.0..=100.0).suffix(" %").step_by(1.0)).on_hover_text("How blurred the shadow's edge is: 0 is a sharp copy, 100 is soft like the Drop shadow effect. The words stay sharp");
                ui.end_row();
            });
        }
        // Only what was changed is kept, so switching style keeps the rest
        // of the style's own look.
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        c.scale = scale / 100.0;
        c.raise = raise / 100.0;
        c.auto_size = auto;
        (c.gradient, c.gradient_top, c.gradient_bottom) = (gradient, grad_top, grad_bottom);
        if outline_col != look.outline {
            c.outline_colour = Some(outline_col);
        }
        if !near(outline, look.outline_size * 100.0) {
            c.outline_size = Some(outline / 100.0);
        }
        if !near(shadow, if look.shadow { look.shadow_depth / 0.04 * 100.0 } else { 0.0 }) {
            c.shadow_size = Some(shadow / 100.0);
        }
        if shadow_col != look.shadow_colour {
            c.shadow_colour = Some(shadow_col);
        }
        c.shadow_angle = angle;
        c.shadow_dark = dark / 100.0;
        c.shadow_soft = soft / 100.0;
        let tweaked = c.scale != 1.0 || c.raise != 0.0 || c.auto_size || c.outline_colour.is_some() || c.outline_size.is_some() || c.shadow_size.is_some() || c.shadow_colour.is_some() || c.shadow_angle != 45.0 || c.shadow_dark != 0.5 || c.shadow_soft != 0.0;
        if tweaked && ui.small_button("Reset to the style").on_hover_text("Size, place, outline and shadow back to the style's own").clicked() {
            (c.scale, c.raise, c.auto_size, c.shadow_angle, c.shadow_dark, c.shadow_soft) = (1.0, 0.0, false, 45.0, 0.5, 0.0);
            (c.outline_colour, c.outline_size, c.shadow_size, c.shadow_colour) = (None, None, None, None);
        }
        if c != self.project.captions {
            c.show = true;
            self.project.captions = c;
            self.dirty = true;
        }
    }

    /// The Captions tab: every style drawn as it looks, to drag onto a clip,
    /// the timeline or the viewer, or double-click to use.
    pub(crate) fn captions_browser(&mut self, ui: &mut egui::Ui) {
        let mut apply: Option<CaptionStyle> = None;
        let width = ui.available_width();
        egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
            ui.set_max_width(width - 16.0);
            ui.add(egui::Label::new(egui::RichText::new("Drag a style onto a clip with sound, the timeline or the viewer. Double-click to use it.").color(DIM).small()).wrap());
            if self.project.transcripts.is_empty() {
                ui.add_space(2.0);
                ui.add(egui::Label::new(egui::RichText::new("No captions yet: drop a style on a clip with sound to make them.").color(DIM).small()).wrap());
            }
            ui.add_space(6.0);
            if ui
                .add(egui::Button::new(egui::RichText::new("All caption settings").strong()).min_size(Vec2::new(width - 16.0, 28.0)))
                .on_hover_text("Making, style, size, outline, shadow, animation and timing are all on the Captions page")
                .clicked()
            {
                self.open_caption_settings();
            }
            ui.add_space(6.0);
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(width - 16.0);
                apply = self.caption_style_tiles(ui, width - 16.0, false);
            });
        });
        if let Some(style) = apply {
            self.use_caption_style(style, None);
        }
    }

    /// Go to the Captions page's settings (the one home for captions).
    pub(crate) fn open_caption_settings(&mut self) {
        self.page = crate::Page::Captions;
        self.c.words_tab = false;
    }

    /// Every built-in style drawn as it looks. Each tile can be dragged onto
    /// a clip, the timeline or the viewer; `one_click` uses a style on a
    /// single click (the Captions page), otherwise on a double-click.
    fn caption_style_tiles(&mut self, ui: &mut egui::Ui, width: f32, one_click: bool) -> Option<CaptionStyle> {
        let mut apply = None;
        const TILE: f32 = 150.0;
        let cols = (((width + 8.0) / (TILE + 8.0)).floor() as usize).max(1);
        for row in CaptionStyle::ALL.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                for &style in row {
                    let current = self.project.captions.show && style == self.project.captions.style;
                    let tile = ui.dnd_drag_source(egui::Id::new(("caption-style", style.name())), StyleDrag(style), |ui| {
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(TILE, 74.0), Sense::click_and_drag());
                        let thumb = Rect::from_min_size(rect.min, Vec2::new(TILE, 56.0));
                        let p = ui.painter();
                        p.rect_filled(thumb, 3.0, Color32::from_rgb(48, 54, 66));
                        paint_words(&p.with_clip_rect(thumb.shrink(2.0)), style.look(), CaptionAnim::None, &["Your", "captions", "here"], Some(1), (1.0, 1.0), 15.0, thumb.center(), Some(TILE - 16.0));
                        let edge = if current || resp.hovered() { accent() } else { Color32::from_gray(70) };
                        p.rect_stroke(thumb, 3.0, egui::Stroke::new(if current { 2.0_f32 } else { 1.0 }, edge), egui::StrokeKind::Inside);
                        let label = if current { format!("{}  (in use)", style.name()) } else { style.name().to_string() };
                        p.with_clip_rect(rect).text(Pos2::new(rect.left() + 1.0, thumb.bottom() + 4.0), Align2::LEFT_TOP, label, FontId::proportional(10.5), TEXT);
                        resp
                    });
                    if tile.inner.double_clicked() || (one_click && tile.inner.clicked()) {
                        apply = Some(style);
                    }
                    let how = if one_click { "Click to use it, or drag onto a clip with sound" } else { "Drag onto a clip with sound, the timeline or the viewer, or double-click" };
                    tile.response.on_hover_text(format!("{}\n{how}", style.name()));
                }
            });
            ui.add_space(2.0);
        }
        apply
    }

    /// The animations, each tile playing on three words over and over.
    fn caption_anim_tiles(&mut self, ui: &mut egui::Ui, width: f32) {
        let now = ui.input(|i| i.time);
        const STEP: f64 = 0.45;
        let cycle = now % (STEP * 4.0);
        let on = ((cycle / STEP) as usize).min(2);
        let timing = (cycle - on as f64 * STEP, STEP);
        const SMALL: f32 = 104.0;
        let cols = (((width + 8.0) / (SMALL + 8.0)).floor() as usize).max(1);
        for row in CaptionAnim::ALL.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                for &anim in row {
                    let current = anim == self.project.captions.anim;
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(SMALL, 64.0), Sense::click());
                    let thumb = Rect::from_min_size(rect.min, Vec2::new(SMALL, 46.0));
                    let p = ui.painter();
                    p.rect_filled(thumb, 3.0, Color32::from_rgb(48, 54, 66));
                    let look = self.project.captions.look();
                    paint_words(&p.with_clip_rect(thumb.shrink(2.0)), look, anim, &["Say", "it", "loud"], Some(on), timing, 13.0, thumb.center() + Vec2::new(0.0, 3.0), Some(SMALL - 12.0));
                    let edge = if current || resp.hovered() { accent() } else { Color32::from_gray(70) };
                    p.rect_stroke(thumb, 3.0, egui::Stroke::new(if current { 2.0_f32 } else { 1.0 }, edge), egui::StrokeKind::Inside);
                    p.with_clip_rect(rect).text(Pos2::new(rect.left() + 1.0, thumb.bottom() + 3.0), Align2::LEFT_TOP, anim.name(), FontId::proportional(10.5), TEXT);
                    if resp.on_hover_text(anim.hint()).clicked() && !current {
                        self.project.captions.anim = anim;
                        self.project.captions.show = true;
                        self.dirty = true;
                        self.rev += 1;
                        self.status = format!("Caption animation: {}.", anim.name());
                    }
                }
            });
            ui.add_space(2.0);
        }
        ui.ctx().request_repaint();
    }

    /// "My styles": caption styles you saved, the same in every project.
    /// Click one to use it; save the Custom style (with its animation, size
    /// and shadow) to add one.
    fn my_caption_styles(&mut self, ui: &mut egui::Ui) {
        let list = self.c.my_styles.get_or_insert_with(load_my_styles).clone();
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("My styles").color(TEXT).strong());
            if self.c.naming.is_none() && ui.small_button("+ Save current style").on_hover_text("Keep the captions' current look (with its animation, size and shadow) to use in any project").clicked() {
                self.c.naming = Some(format!("My style {}", list.len() + 1));
            }
        });
        if let Some(mut name) = self.c.naming.clone() {
            let mut done = None;
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(150.0));
                if !r.has_focus() && !r.lost_focus() {
                    r.request_focus();
                }
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.small_button("Save").clicked() || enter {
                    done = Some(true);
                }
                if ui.small_button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    done = Some(false);
                }
            });
            self.c.naming = Some(name.clone());
            if let Some(save) = done {
                self.c.naming = None;
                if save && !name.trim().is_empty() {
                    let c = &self.project.captions;
                    // Any style can be saved: a built-in one is kept as a
                    // Custom look with the same colours, font and size.
                    let l = c.look();
                    let look = if c.style == CaptionStyle::Custom {
                        c.custom
                    } else {
                        retrocut_core::captions::CustomLook {
                            font: retrocut_core::captions::CUSTOM_FONTS.iter().position(|f| *f == l.font).unwrap_or(0),
                            size: l.size / c.scale.clamp(0.4, 2.0),
                            fill: l.fill,
                            outline: l.outline,
                            outline_size: l.outline_size,
                            highlight: l.highlight,
                            shadow: c.style.look().shadow,
                            boxed: l.boxed,
                        }
                    };
                    let entry = MyCaptionStyle { name: name.trim().to_string(), look, anim: c.anim, scale: c.scale, raise: c.raise, shadow_size: c.shadow_size, shadow_dark: c.shadow_dark, shadow_colour: c.shadow_colour, shadow_angle: c.shadow_angle, outline_colour: c.outline_colour, outline_size: c.outline_size, auto_size: c.auto_size };
                    let mine = self.c.my_styles.get_or_insert_with(Vec::new);
                    mine.retain(|s| s.name != entry.name);
                    mine.push(entry);
                    save_my_styles(mine);
                    self.status = format!("Saved \"{}\" to My styles.", name.trim());
                }
            }
        }
        if list.is_empty() {
            ui.add(egui::Label::new(egui::RichText::new("Make a style you like, then Save current style to keep it for every project.").small().color(DIM)).wrap());
            return;
        }
        const TILE: f32 = 150.0;
        let cols = (((ui.available_width() + 8.0) / (TILE + 8.0)).floor() as usize).max(1);
        let mut use_it: Option<MyCaptionStyle> = None;
        let mut remove: Option<String> = None;
        for row in list.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                for s in row {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(TILE, 74.0), Sense::click());
                    let thumb = Rect::from_min_size(rect.min, Vec2::new(TILE, 56.0));
                    let p = ui.painter();
                    p.rect_filled(thumb, 3.0, Color32::from_rgb(48, 54, 66));
                    paint_words(&p.with_clip_rect(thumb.shrink(2.0)), s.look.look(), CaptionAnim::None, &["Your", "captions", "here"], Some(1), (1.0, 1.0), 15.0, thumb.center(), Some(TILE - 16.0));
                    p.rect_stroke(thumb, 3.0, egui::Stroke::new(1.0_f32, if resp.hovered() { accent() } else { Color32::from_gray(70) }), egui::StrokeKind::Inside);
                    p.with_clip_rect(rect).text(Pos2::new(rect.left() + 1.0, thumb.bottom() + 4.0), Align2::LEFT_TOP, &s.name, FontId::proportional(10.5), TEXT);
                    // A small remove button in the tile's corner.
                    let x = Rect::from_min_size(Pos2::new(thumb.right() - 20.0, thumb.top() + 2.0), Vec2::splat(18.0));
                    let sure = self.c.removing_style.as_deref() == Some(s.name.as_str());
                    let xr = ui.interact(x, ui.id().with(("my-style-x", &s.name)), Sense::click());
                    if resp.hovered() || xr.hovered() || sure {
                        p.rect_filled(x, 3.0, if sure { Color32::from_rgb(170, 40, 40) } else { Color32::from_black_alpha(160) });
                        p.text(x.center(), Align2::CENTER_CENTER, "\u{E4F6}", FontId::proportional(11.0), Color32::WHITE);
                    }
                    if xr.on_hover_text(if sure { "Click again to remove it" } else { "Remove from My styles" }).clicked() {
                        if sure { remove = Some(s.name.clone()) } else { self.c.removing_style = Some(s.name.clone()) }
                    } else if resp.on_hover_text(format!("{}\nClick to use it for the captions", s.name)).clicked() {
                        use_it = Some(s.clone());
                    }
                }
            });
            ui.add_space(2.0);
        }
        if let Some(name) = remove {
            let mine = self.c.my_styles.get_or_insert_with(Vec::new);
            mine.retain(|s| s.name != name);
            save_my_styles(mine);
            self.c.removing_style = None;
            self.status = format!("Removed \"{name}\" from My styles.");
        }
        if let Some(s) = use_it {
            let c = &mut self.project.captions;
            c.custom = s.look;
            c.style = CaptionStyle::Custom;
            c.anim = s.anim;
            c.scale = s.scale;
            c.raise = s.raise;
            c.shadow_size = s.shadow_size;
            c.shadow_dark = s.shadow_dark;
            c.shadow_colour = s.shadow_colour;
            c.shadow_angle = s.shadow_angle;
            c.outline_colour = s.outline_colour;
            c.outline_size = s.outline_size;
            c.auto_size = s.auto_size;
            c.show = true;
            self.dirty = true;
            self.status = format!("Captions: {}.", s.name);
        }
    }

    /// The Custom style: a tile to drag like the others, and everything about
    /// it to change. Changing anything switches the captions to it.
    fn custom_caption_editor(&mut self, ui: &mut egui::Ui, apply: &mut Option<CaptionStyle>) {
        use retrocut_core::captions::{CustomLook, CUSTOM_FONTS};
        let current = self.project.captions.show && self.project.captions.style == CaptionStyle::Custom;
        let look = self.project.captions.custom.look();
        let tile = ui.dnd_drag_source(egui::Id::new("caption-style-custom"), StyleDrag(CaptionStyle::Custom), |ui| {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(220.0, 64.0), Sense::click_and_drag());
            let p = ui.painter();
            p.rect_filled(rect, 3.0, Color32::from_rgb(48, 54, 66));
            paint_words(&p.with_clip_rect(rect.shrink(2.0)), look, CaptionAnim::None, &["Your", "own", "style"], Some(1), (1.0, 1.0), 18.0, rect.center(), Some(204.0));
            let edge = if current || resp.hovered() { accent() } else { Color32::from_gray(70) };
            p.rect_stroke(rect, 3.0, egui::Stroke::new(if current { 2.0_f32 } else { 1.0 }, edge), egui::StrokeKind::Inside);
            resp
        });
        if tile.inner.double_clicked() {
            *apply = Some(CaptionStyle::Custom);
        }
        tile.response.on_hover_text("Your own style\nDrag onto a clip with sound, the timeline or the viewer, or double-click");
        ui.add_space(4.0);
        let mut c: CustomLook = self.project.captions.custom;
        egui::Grid::new("custom-caption").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("Font");
            egui::ComboBox::from_id_salt("custom-caption-font").selected_text(CUSTOM_FONTS[c.font.min(CUSTOM_FONTS.len() - 1)]).show_ui(ui, |ui| {
                for (i, name) in CUSTOM_FONTS.iter().enumerate() {
                    ui.selectable_value(&mut c.font, i, *name);
                }
            });
            ui.end_row();
            ui.label("Size");
            let mut size = c.size * 100.0;
            if ui.add(egui::Slider::new(&mut size, 3.0..=12.0).suffix("% wide").max_decimals(1)).changed() {
                c.size = size / 100.0;
            }
            ui.end_row();
            ui.label("Text");
            ui.color_edit_button_srgb(&mut c.fill);
            ui.end_row();
            ui.label("Spoken word");
            ui.color_edit_button_srgb(&mut c.highlight);
            ui.end_row();
            ui.label(if c.boxed { "Box colour" } else { "Outline colour" });
            ui.color_edit_button_srgb(&mut c.outline);
            ui.end_row();
            ui.label(if c.boxed { "Box padding" } else { "Outline" });
            ui.add(egui::Slider::new(&mut c.outline_size, 0.0..=0.35).show_value(false));
            ui.end_row();
            ui.label("");
            ui.horizontal(|ui| {
                ui.checkbox(&mut c.boxed, "Box behind");
                ui.checkbox(&mut c.shadow, "Shadow");
            });
            ui.end_row();
        });
        let from_current = self.project.captions.style != CaptionStyle::Custom
            && ui.button("Start from the style in use").on_hover_text("Copy the colours, size and outline of the style in use into Custom").clicked();
        if from_current {
            let l = self.project.captions.look();
            c = CustomLook {
                font: CUSTOM_FONTS.iter().position(|f| *f == l.font).unwrap_or(0),
                size: l.size,
                fill: l.fill,
                outline: l.outline,
                outline_size: l.outline_size,
                highlight: l.highlight,
                shadow: l.shadow,
                boxed: l.boxed,
            };
        }
        if c != self.project.captions.custom {
            self.project.captions.custom = c;
            self.project.captions.style = CaptionStyle::Custom;
            self.project.captions.show = true;
            self.dirty = true;
            self.status = "Captions: your own style.".into();
        }
    }

    /// Use `style` for the captions and show them. Dropped on a clip with
    /// sound that has no captions yet, it opens Create Captions for it.
    pub(crate) fn use_caption_style(&mut self, style: CaptionStyle, clip: Option<retrocut_core::ClipId>) {
        if self.project.captions.style != style || !self.project.captions.show {
            self.project.captions.style = style;
            self.project.captions.show = true;
            self.dirty = true;
        }
        let tl = &self.project.timeline;
        let media = clip
            .and_then(|clip| tl.clip(clip).map(|c| c.media).or_else(|| tl.connected.iter().find(|c| c.id == clip).map(|c| c.media)))
            .and_then(|id| self.project.media(id))
            .filter(|m| m.has_audio)
            .map(|m| m.id);
        match media {
            Some(id) if !self.project.transcripts.contains_key(&id) => {
                self.c.clip_dialog = Some(id);
                self.c.note = None;
                self.status = format!("{} style picked. Press Generate to make this clip's captions.", style.name());
            }
            _ if self.project.transcripts.is_empty() => {
                self.status = format!("Captions style: {}. There are no captions yet: drop it on a clip with sound to make them.", style.name());
            }
            _ => self.status = format!("Captions style: {}.", style.name()),
        }
    }
}

/// A small margin round cut words, so the start or end of a breath or a
/// consonant isn't left behind.
const CUT_PAD: f64 = 0.05;

/// The seconds a whole caption line covers, from its first word to its last.
fn line_span(line: &Line) -> Option<(f64, f64)> {
    Some(((line.words.first()?.start - CUT_PAD).max(0.0), line.words.last()?.end + CUT_PAD))
}

/// The seconds word `k` of a line covers, kept clear of its neighbours.
fn word_span(line: &Line, k: usize) -> (f64, f64) {
    let w = &line.words[k];
    let lo = k.checked_sub(1).map_or(f64::NEG_INFINITY, |p| line.words[p].end);
    let hi = line.words.get(k + 1).map_or(f64::INFINITY, |n| n.start);
    ((w.start - CUT_PAD).max(lo).max(0.0), (w.end + CUT_PAD).min(hi))
}

/// The filler words said in a line ("um", "uh"...), as spans to cut.
fn filler_spans(line: &Line) -> Vec<(f64, f64)> {
    const FILLERS: [&str; 7] = ["um", "umm", "uh", "uhh", "er", "erm", "hmm"];
    line.words
        .iter()
        .enumerate()
        .filter(|(_, w)| {
            let plain: String = w.text.chars().filter(|c| c.is_alphabetic()).flat_map(char::to_lowercase).collect();
            FILLERS.contains(&plain.as_str())
        })
        .map(|(k, _)| word_span(line, k))
        .collect()
}

impl App {
    /// Put the video or picture picked in the Media Pool on the first free
    /// overlay row from `from` to `to` seconds, glued to the voiceover under
    /// those words so later cuts take it along.
    fn put_broll_over(&mut self, from: f64, to: f64) {
        let Some(media) = self.lib_selected.and_then(|id| self.project.media(id)).cloned() else { return };
        let (at, len) = (Time::from_secs(from.max(0.0)), Time::from_secs((to - from).max(0.1)));
        let mid = Time::from_secs((from + to) / 2.0);
        // The first overlay row with room for it.
        let tl = &self.project.timeline;
        let busy = |lane: i32| {
            tl.connected.iter().any(|c| c.lane == lane && tl.connected_start(c).is_some_and(|s| s < at + len && at < s + c.duration))
        };
        let lane = (1..32).find(|l| !busy(*l)).unwrap_or(1);
        // The voiceover clip under the words, if it is on a sound row.
        let voice = tl
            .connected
            .iter()
            .filter(|c| retrocut_core::timeline::lane_is_sound(c.lane) && self.project.transcripts.contains_key(&c.media))
            .find(|c| tl.connected_start(c).is_some_and(|s| s <= mid && mid < s + c.duration))
            .map(|c| c.id);
        let still = media.still || !media.has_audio && media.duration <= Time::ZERO;
        let source_len = if still { Time::from_secs(3600.0) } else { media.duration };
        let len = len.min(source_len.max(Time::from_secs(0.1)));
        let placed = self.edit("Put B-roll over the words", |t| {
            let span = t.span_at(at).ok_or(retrocut_core::EditError::NothingThere)?;
            let id = t.connect(span.id, at - span.start, media.id, &media.name, Time::ZERO, len, lane)?;
            if let Some(v) = voice {
                t.glue(&[v, id]);
            }
            Ok(id)
        });
        self.c.picked.clear();
        if let Some(id) = placed {
            self.selected = Some(id);
            self.status = format!(
                "Put \"{}\" over the words on {}{}",
                media.name,
                crate::tracks::Track::Connected(lane).long_name(),
                if voice.is_some() { ", glued to the voiceover" } else { "" }
            );
        }
    }
}

/// Draw `words` in a caption style, centred on `centre`, with word `on` in
/// the spoken colour and moved by `anim`: `since` seconds after the word
/// started, `len` seconds long (see `CaptionAnim::spoken_word`, which the
/// export follows too). `letter` is the letter size in points; with `fit`,
/// the line shrinks until it is no wider than that.
#[allow(clippy::too_many_arguments)]
fn paint_words(p: &egui::Painter, look: captions::Look, anim: CaptionAnim, words: &[&str], on: Option<usize>, (since, len): (f64, f64), letter: f32, centre: Pos2, fit: Option<f32>) {
    // The style's own font where Windows has it, so the preview matches the
    // export; the caption font otherwise. egui sizes a font by its letter
    // size, so no line-height factor here.
    let caption_family = if look.font.starts_with("Arial Rounded") { FontFamily::Name("captions-round".into()) } else { crate::fonts::family(look.font) };
    let w = if on.is_some() { anim.spoken_word(since, len) } else { captions::CaptionAnim::None.spoken_word(0.0, 0.0) };
    let (grow, lift, solid) = (w.size, w.lift, w.solid);
    // Flash: the spoken word starts white and turns its colour.
    let spoken_colour = rgb(look.highlight).lerp_to_gamma(Color32::WHITE, w.white);
    let unspoken = |i: usize| anim.hides_unspoken() && on.is_none_or(|on| i > on);
    // The line with each word in `colour(i)`; the spoken word at its grown size.
    let layout = |letter: f32, grown: bool, colour: &dyn Fn(usize) -> Color32| {
        let mut job = LayoutJob::default();
        for (i, w) in words.iter().enumerate() {
            let size = if grown && Some(i) == on { letter * grow } else { letter };
            // No space after a hyphenated word's first part ("3DS-" "style").
            let text = if i > 0 && !captions::glued(words[i - 1]) { format!(" {w}") } else { w.to_string() };
            job.append(&text, 0.0, TextFormat { font_id: FontId::new(size, caption_family.clone()), color: colour(i), ..Default::default() });
        }
        p.layout_job(job)
    };
    let mut letter = letter;
    if let Some(max) = fit {
        // Room for the outline or box on both sides too.
        let room = max - 2.0 * letter * look.outline_size * if look.boxed { 1.4 } else { 1.0 };
        let width = layout(letter, false, &|_| Color32::WHITE).size().x;
        if width > room && room > 0.0 {
            letter *= room / width;
        }
    }
    // The line is always laid out and placed at its resting size, on whole
    // pixels, so it never shifts while a word animates. Growing the spoken
    // word inside the line used to re-centre the whole line every frame and
    // the other words shimmered by fractions of a pixel.
    let base = layout(letter, false, &|_| Color32::WHITE);
    let size = base.size();
    let pos = (centre - size / 2.0).round();
    let edge = letter * look.outline_size;
    if look.boxed {
        p.rect_filled(Rect::from_min_size(pos, size).expand2(Vec2::new(edge * 1.4, edge * 0.4)), letter * 0.25, rgb(look.outline));
    }
    // A word that grows or moves is drawn on its own, over its own slot in
    // the resting line, with the rest of the line drawn without it.
    let moving = on.is_some() && ((grow - 1.0).abs() > 1e-3 || lift != 0.0);
    let slot = on.filter(|_| moving).and_then(|i| word_slot(&base, i));
    let tint = |i: usize, c: Color32| {
        if unspoken(i) || (slot.is_some() && Some(i) == on) {
            Color32::TRANSPARENT
        } else if Some(i) == on {
            c.gamma_multiply(solid)
        } else {
            c
        }
    };
    // Shadow, outline and fill of one galley at `at`; `make` lays it out in a colour.
    let stamp = |at: Pos2, make: &dyn Fn(&dyn Fn(usize) -> Color32) -> std::sync::Arc<egui::Galley>| {
        if !look.boxed {
            if look.shadow {
                let [sr, sg, sb] = look.shadow_colour;
                let (sa, ca) = look.shadow_angle.to_radians().sin_cos();
                let reach = if look.shadow_depth > 1e-4 { (edge + letter * look.shadow_depth) * std::f32::consts::SQRT_2 } else { 0.0 };
                for (o, a) in shadow_taps(soft_spread(letter, look), look.shadow_dark) {
                    let shadow = make(&|i| tint(i, Color32::from_rgba_unmultiplied(sr, sg, sb, a)));
                    p.galley(at + Vec2::new(ca, sa) * reach + o, shadow, Color32::WHITE);
                }
            }
            // The outline: the text stamped close enough all round itself to
            // read as one solid stroke.
            let outline = make(&|i| tint(i, rgb(look.outline)));
            for o in outline_offsets(edge) {
                p.galley(at + o, outline.clone(), Color32::WHITE);
            }
        }
        if let Some((top, bottom)) = look.gradient {
            // Letters in the gradient: the fill is laid out in a marker
            // colour and each marked vertex takes its height's colour.
            let galley = make(&|i| tint(i, if Some(i) == on { spoken_colour } else { GRADIENT_MARK }));
            let (y0, y1) = (centre.y - 0.5 * letter, centre.y + 0.5 * letter);
            paint_gradient(p, at, galley, (rgb(top), rgb(bottom)), (y0, y1));
        } else {
            p.galley(at, make(&|i| tint(i, if Some(i) == on { spoken_colour } else { rgb(look.fill) })), Color32::WHITE);
        }
    };
    stamp(pos, &|colour| layout(letter, false, colour));
    if let (Some(i), Some(slot)) = (on, slot) {
        if !unspoken(i) {
            // The spoken word alone, grown about the middle of its slot and
            // lifted; its own colours, ignoring the hide-in-line rule above.
            let word = |colour: Color32| {
                let mut job = LayoutJob::default();
                job.append(words[i], 0.0, TextFormat { font_id: FontId::new(letter * grow, caption_family.clone()), color: colour.gamma_multiply(solid), ..Default::default() });
                p.layout_job(job)
            };
            let probe = word(Color32::WHITE);
            let at = pos + slot.center().to_vec2() - probe.size() / 2.0 + Vec2::new(0.0, -lift * letter);
            if !look.boxed {
                if look.shadow {
                    let [sr, sg, sb] = look.shadow_colour;
                    let (sa, ca) = look.shadow_angle.to_radians().sin_cos();
                    let reach = if look.shadow_depth > 1e-4 { (edge + letter * look.shadow_depth) * std::f32::consts::SQRT_2 } else { 0.0 };
                    for (o, a) in shadow_taps(soft_spread(letter, look), look.shadow_dark) {
                        p.galley(at + Vec2::new(ca, sa) * reach + o, word(Color32::from_rgba_unmultiplied(sr, sg, sb, a)), Color32::WHITE);
                    }
                }
                let outline = word(rgb(look.outline));
                for o in outline_offsets(edge * grow) {
                    p.galley(at + o, outline.clone(), Color32::WHITE);
                }
            }
            p.galley(at, word(spoken_colour), Color32::WHITE);
        }
    }
}

/// Stands in for the fill colour in a laid-out galley that [`paint_gradient`]
/// repaints.
pub(crate) const GRADIENT_MARK: Color32 = Color32::from_rgb(1, 2, 3);

/// Draw `galley` at `at` with every glyph vertex of the marker colour
/// coloured by its height: `top` at `y.0` fading to `bottom` at `y.1`.
pub(crate) fn paint_gradient(p: &egui::Painter, at: Pos2, galley: std::sync::Arc<egui::Galley>, (top, bottom): (Color32, Color32), (y0, y1): (f32, f32)) {
    let [tw, th] = p.ctx().fonts(|f| f.font_image_size());
    let norm = Vec2::new(1.0 / tw.max(1) as f32, 1.0 / th.max(1) as f32);
    let mut mesh = egui::Mesh::with_texture(egui::TextureId::default());
    for row in &galley.rows {
        let base = mesh.vertices.len() as u32;
        mesh.indices.extend(row.visuals.mesh.indices.iter().map(|i| i + base));
        for v in &row.visuals.mesh.vertices {
            let pos = v.pos + at.to_vec2();
            let colour = if v.color == GRADIENT_MARK {
                let k = ((pos.y - y0) / (y1 - y0).max(1.0)).clamp(0.0, 1.0);
                top.lerp_to_gamma(bottom, k)
            } else {
                v.color
            };
            mesh.vertices.push(egui::epaint::Vertex { pos, uv: egui::pos2(v.uv.x * norm.x, v.uv.y * norm.y), color: colour });
        }
    }
    p.add(egui::Shape::mesh(mesh));
}

/// How far the preview's soft shadow spreads, in points, for captions with
/// letters `letter` points big: twice the export's blur (the Drop shadow
/// effect's), taking the frame as tall (9:16), where its width is the
/// shorter side.
fn soft_spread(letter: f32, look: captions::Look) -> f32 {
    let frame_w = letter / look.size.max(0.001);
    2.0 * captions::shadow_blur_px(look.shadow_soft, frame_w, frame_w)
}

/// Where to stamp a caption's shadow and how see-through each stamp is, for
/// a shadow `spread` pixels soft and `dark` (0..1) in the middle. A sharp
/// shadow is one stamp. A soft one is a small cloud of fainter stamps: where
/// they all overlap it is as dark as asked, and it fades towards the edge,
/// close to the blurred shadow the export draws.
fn shadow_taps(spread: f32, dark: f32) -> Vec<(Vec2, u8)> {
    let dark = dark.clamp(0.0, 1.0);
    if spread < 0.5 {
        return vec![(Vec2::ZERO, (dark * 255.0) as u8)];
    }
    let mut taps = vec![Vec2::ZERO];
    for (ring, count) in [(0.5_f32, 6), (1.0, 10)] {
        for k in 0..count {
            let a = std::f32::consts::TAU * k as f32 / count as f32 + ring;
            taps.push(Vec2::angled(a) * spread * ring);
        }
    }
    // n stamps of alpha a cover 1 - (1 - a)^n where they all overlap.
    let each = 1.0 - (1.0 - dark).powf(1.0 / taps.len() as f32);
    let alpha = (each * 255.0).round().clamp(1.0, 255.0) as u8;
    taps.into_iter().map(|o| (o, alpha)).collect()
}

/// Where word `i` of a caption line laid out by `paint_words` sits in the
/// galley (each word is its own section; the space before it is left out).
fn word_slot(galley: &egui::Galley, i: usize) -> Option<Rect> {
    let mut slot: Option<Rect> = None;
    for row in &galley.rows {
        for g in row.glyphs.iter().filter(|g| g.section_index as usize == i && !g.chr.is_whitespace()) {
            let r = g.logical_rect();
            slot = Some(slot.map_or(r, |s| s.union(r)));
        }
    }
    slot
}

impl App {
    /// The media on the timeline that has sound, and whether it has been
    /// listened to yet.
    fn speech_sources(&self) -> Vec<(MediaId, PathBuf, String, bool)> {
        let tl = &self.project.timeline;
        let mut ids: Vec<MediaId> = tl.clips.iter().map(|c| c.media).chain(tl.connected.iter().map(|c| c.media)).collect();
        ids.sort();
        ids.dedup();
        ids.into_iter()
            .filter_map(|id| self.project.media(id))
            .filter(|m| m.has_audio)
            .map(|m| (m.id, m.path.clone(), m.name.clone(), self.project.transcripts.contains_key(&m.id)))
            .collect()
    }

    /// The sound files that are probably someone talking, ticked for Make
    /// captions by default: ones with captions already, and clips marked as
    /// voice. With no clip marked as voice, videos and sound longer than 20
    /// seconds, so short sound effects are left out.
    fn likely_voices(&self, sources: &[(MediaId, PathBuf, String, bool)]) -> std::collections::HashSet<MediaId> {
        let tl = &self.project.timeline;
        let marked: std::collections::HashSet<MediaId> = tl.clips.iter().filter(|c| c.sound.voice).map(|c| c.media)
            .chain(tl.connected.iter().filter(|c| c.sound.voice).map(|c| c.media))
            .collect();
        sources.iter()
            .filter(|(id, _, _, done)| {
                *done || marked.contains(id) || (marked.is_empty() && self.project.media(*id).is_some_and(|m| m.has_video || m.duration.secs() > 20.0))
            })
            .map(|s| s.0)
            .collect()
    }

    pub(crate) fn start_transcribe(&mut self, ctx: &egui::Context, again: bool) {
        let jobs: Vec<_> = self.speech_sources().into_iter().filter(|s| again || !s.3).collect();
        self.transcribe_sources(ctx, jobs);
    }

    fn start_transcribe_selected(&mut self, ctx: &egui::Context, again: bool) {
        let selected = self.c.selected_sources.clone();
        let jobs: Vec<_> = self
            .speech_sources()
            .into_iter()
            .filter(|s| selected.contains(&s.0) && (again || !s.3))
            .collect();
        self.transcribe_sources(ctx, jobs);
    }

    pub(crate) fn caption_clip_menu(&mut self, ui: &mut egui::Ui, clip: retrocut_core::ClipId) -> bool {
        let sounds = {
            let tl = &self.project.timeline;
            tl.clip(clip).map(|c| c.media).or_else(|| tl.connected.iter().find(|c| c.id == clip).map(|c| c.media))
                .and_then(|id| self.project.media(id)).is_some_and(|m| m.has_audio)
        };
        if sounds && ui.button("\u{E326} Make my voice sound good").on_hover_text("Cleans up and levels this clip's voice (and any others selected)").clicked() {
            if !self.selection().contains(&clip) {
                self.click_clip(Some(clip), false);
            }
            crate::voice_ui::ask(ui.ctx());
            return true;
        }
        let tl = &self.project.timeline;
        let Some(media) = tl.clip(clip).map(|c| c.media)
            .or_else(|| tl.connected.iter().find(|c| c.id == clip).map(|c| c.media))
            .and_then(|id| self.project.media(id)).filter(|media| media.has_audio)
        else { return false };
        let id = media.id;
        if self.project.transcripts.contains_key(&id) {
            if ui.button("Edit Captions").clicked() {
                self.page = crate::Page::Captions;
                return true;
            }
        }
        if ui.add_enabled(self.c.rx.is_none(), egui::Button::new("Create Captions…")).clicked() {
            self.c.clip_dialog = Some(id);
            self.c.note = None;
            return true;
        }
        false
    }

    pub(crate) fn caption_clip_window(&mut self, ctx: &egui::Context) {
        let Some(id) = self.c.clip_dialog else { return };
        let Some(media) = self.project.media(id) else {
            self.c.clip_dialog = None;
            return;
        };
        let (path, name) = (media.path.clone(), media.name.clone());
        let running = self.c.rx.is_some();
        let mut open = true;
        egui::Window::new("Create Captions").open(&mut open).collapsible(false).show(ctx, |ui| {
            ui.label(&name);
            ui.label(egui::RichText::new(format!("Style: {}", self.project.captions.style.name())).small().color(DIM));
            if running {
                ui.label(&self.c.progress);
                ui.add(egui::ProgressBar::new(self.c.overall).text(self.time_left_text()));
                if ui.button("Cancel").clicked() {
                    self.c.cancel.store(true, Relaxed);
                }
            } else {
                if let Some(note) = &self.c.note {
                    ui.label(note);
                }
                if ui.button("Generate").clicked() {
                    self.project.captions.show = true;
                    self.transcribe_sources(ctx, vec![(id, path, name, false)]);
                }
                if ui.button("All caption settings").on_hover_text("Style, size, animation and timing, on the Captions page").clicked() {
                    self.open_caption_settings();
                    self.c.clip_dialog = None;
                }
            }
        });
        if !open {
            self.c.clip_dialog = None;
        }
    }

    pub(crate) fn reset_caption_job(&mut self) {
        self.c.cancel.store(true, Relaxed);
        self.c = State::default();
    }

    /// "42%  ·  about 3 min left", once there is enough to go on.
    fn time_left_text(&self) -> String {
        let pct = (self.c.overall * 100.0).round();
        let Some(started) = self.c.run_started else { return format!("{pct:.0}%") };
        let spent = started.elapsed().as_secs_f32();
        match time_left(spent, self.c.overall) {
            Some(left) => format!("{pct:.0}%  ·  {left}"),
            None => format!("{pct:.0}%  ·  working out how long…"),
        }
    }

    fn transcribe_sources(&mut self, ctx: &egui::Context, jobs: Vec<(MediaId, PathBuf, String, bool)>) {
        if self.c.rx.is_some() {
            return;
        }
        if jobs.is_empty() {
            self.c.note = Some("Everything on the timeline has been transcribed already.".into());
            return;
        }
        let (tx, rx) = channel();
        self.c.cancel = Arc::new(AtomicBool::new(false));
        self.c.rx = Some(rx);
        self.c.note = None;
        self.c.part = 0.0;
        self.c.overall = 0.0;
        self.c.run_started = Some(std::time::Instant::now());
        self.c.progress = "Starting speech to text…".into();
        let (cancel, ctx) = (self.c.cancel.clone(), ctx.clone());
        std::thread::spawn(move || {
            let of = jobs.len();
            for (file, (id, path, name, _)) in jobs.into_iter().enumerate() {
                let result = transcribe_with_status(
                    &path,
                    |part| {
                        tx.send(Msg::Progress { name: name.clone(), file, of, part }).ok();
                        ctx.request_repaint();
                        !cancel.load(Relaxed)
                    },
                    |detail| {
                        tx.send(Msg::Status { name: name.clone(), file, of, detail: detail.to_string() }).ok();
                        ctx.request_repaint();
                    },
                );
                match result {
                    Ok(words) => tx.send(Msg::Words(id, words)).ok(),
                    Err(why) => {
                        tx.send(Msg::Failed(why)).ok();
                        break;
                    }
                };
            }
            tx.send(Msg::Done).ok();
            ctx.request_repaint();
        });
    }

    /// Once per UI frame: take in finished transcripts.
    pub(crate) fn collect_captions(&mut self) {
        let mut done = false;
        if let Some(rx) = &self.c.rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    Msg::Status { name, file, of, detail } => {
                        self.c.progress = format!("{detail}  — {name} ({} of {of})", file + 1);
                    }
                    Msg::Progress { name, file, of, part } => {
                        self.c.progress = format!("Listening to {name}  ({} of {of})", file + 1);
                        self.c.part = part;
                        self.c.overall = ((file as f32 + part) / of.max(1) as f32).clamp(0.0, 1.0);
                    }
                    Msg::Words(id, heard) => {
                        let words = heard.into_iter().map(|(text, s, e)| Word { text, start: Time::from_secs(s), end: Time::from_secs(e) }).collect();
                        self.project.transcripts.insert(id, words);
                        self.rev += 1;
                        self.dirty = true;
                    }
                    Msg::Failed(why) => self.c.note = Some(why),
                    Msg::Done => done = true,
                }
            }
        }
        if done {
            self.c.rx = None;
            if self.c.note.is_none() {
                self.refresh_captions();
                self.c.note = Some(format!("Done: {} caption lines.", self.c.lines.len()));
                self.status = "Captions ready".into();
            }
        }
        self.refresh_captions();
    }

    fn save_subtitles(&mut self, ext: &str) {
        let name = format!("{}.{ext}", self.project.name);
        let Some(path) = rfd::FileDialog::new().add_filter("Subtitles", &[ext]).set_file_name(name).save_file() else { return };
        let f = self.project.format();
        let blocks = captions::blocks(&captions::spoken(&self.project).0, (f.fps_num.max(1), f.fps_den.max(1)));
        let text = if ext == "vtt" { captions::vtt(&blocks) } else { captions::srt(&blocks) };
        self.status = match std::fs::write(&path, text) {
            Ok(()) => format!("Saved {}", path.display()),
            Err(e) => format!("Could not save {}: {e}", path.display()),
        };
    }

    pub(crate) fn captions_page(&mut self, ctx: &egui::Context) {
        let flat = |fill: Color32| egui::Frame::new().fill(fill);
        egui::SidePanel::right("captions").frame(flat(BG1)).default_width(400.0).width_range(300.0..=640.0).show(ctx, |ui| {
            let head = strip(ui, crate::theme::HEADER_H, BG2);
            crate::theme::panel_title(ui.painter(), head, "Captions");
            egui::Frame::new().inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                // Always in view: captions on or off, and which half to see.
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut self.project.captions.show, egui::RichText::new("Show captions on the video").strong()).on_hover_text("Draw captions in the viewer and burn them into exports").changed() {
                        self.rev += 1;
                        self.dirty = true;
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let tab = |ui: &mut egui::Ui, on: bool, text: &str, tip: &str| {
                        ui.add(egui::Button::new(egui::RichText::new(text).strong()).selected(on).min_size(Vec2::new(120.0, 26.0))).on_hover_text(tip).clicked()
                    };
                    if tab(ui, !self.c.words_tab, "Settings", "Make captions, and how they look, move and time") {
                        self.c.words_tab = false;
                    }
                    if tab(ui, self.c.words_tab, "Words", "Every caption line: read, fix words, cut lines from the video, and pick voice takes") {
                        self.c.words_tab = true;
                    }
                });
                ui.add_space(4.0);
                ui.separator();
                if !self.c.words_tab {
                    egui::ScrollArea::vertical().id_salt("caption-settings").auto_shrink(false).show(ui, |ui| {
                        self.caption_controls(ui, ctx);
                    });
                    return;
                }
                self.take_picker(ui);
                ui.separator();
                self.transcript(ui);
                let mut converted: Vec<_> = self.project.timeline.titles.iter()
                    .filter(|title| title.is_caption)
                    .filter_map(|title| self.project.timeline.title_start(title).map(|at| (at, title.id, title.text.clone())))
                    .collect();
                if !converted.is_empty() {
                    converted.sort_by_key(|entry| entry.0);
                    ui.separator();
                    egui::CollapsingHeader::new("Converted titles").show(ui, |ui| {
                        egui::ScrollArea::vertical().id_salt("converted-captions").max_height(130.0).show(ui, |ui| {
                            for (at, id, label) in converted {
                                if ui.button(format!("{}  {label}", at.timecode())).clicked() {
                                    self.seek(at);
                                    self.page = crate::Page::Edit;
                                    self.select_title(id, true);
                                }
                            }
                        });
                    });
                }
            });
        });
        egui::CentralPanel::default().frame(flat(BG0)).show(ctx, |ui| self.viewer(ui));
    }

    /// The Captions page's settings: every caption setting in the app, in
    /// sections with a plain line on what each is for.
    fn caption_controls(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let width = ui.available_width();
        let mut changed = false;
        section(ui, "Make captions", "Listens to the voice and writes down every word.", true, |ui| self.caption_make(ui, ctx));
        section(ui, "Style", "The overall look. Click one to use it, or drag it onto a clip with sound.", true, |ui| {
            if let Some(style) = self.caption_style_tiles(ui, width, true) {
                self.use_caption_style(style, None);
            }
            ui.add_space(6.0);
            self.my_caption_styles(ui);
        });
        section(ui, "Size, colour, outline and shadow", "Changes the style in use: bigger or smaller, higher or lower, its colours and edges.", false, |ui| self.caption_size_controls(ui));
        section(ui, "Animation", "How the words move as they are spoken.", false, |ui| self.caption_anim_tiles(ui, width));
        section(ui, "Make your own style", "Pick the font and every colour yourself. Saved with this project.", false, |ui| {
            let mut apply = None;
            self.custom_caption_editor(ui, &mut apply);
            if let Some(style) = apply {
                self.use_caption_style(style, None);
            }
        });
        section(ui, "Timing", "How long each caption stays up, and how lines are split.", false, |ui| changed |= self.caption_timing(ui));
        section(ui, "Subtitle file", "Save the captions as a file to upload to YouTube, instead of burning them in.", false, |ui| {
            ui.horizontal(|ui| {
                let have = !self.c.lines.is_empty();
                if ui.add_enabled(have, egui::Button::new("Save SRT…")).on_hover_text("Subtitle file for YouTube: 42 letters a line, 2 lines").clicked() {
                    self.save_subtitles("srt");
                }
                if ui.add_enabled(have, egui::Button::new("Save VTT…")).on_hover_text("The same, as a web subtitle file").clicked() {
                    self.save_subtitles("vtt");
                }
            });
        });
        if changed {
            self.rev += 1;
            self.dirty = true;
        }
    }

    /// Make captions: which files to listen to, and the button.
    fn caption_make(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // Captions need Python and faster-whisper: offer to install them here.
        if self.captions_missing() {
            egui::Frame::new().fill(BG2).inner_margin(10.0).corner_radius(6.0).show(ui, |ui| {
                ui.label(egui::RichText::new("Captions need two free tools first.").strong().color(Color32::WHITE));
                ui.add_space(4.0);
                self.ready_panel(ui, true);
            });
            ui.add_space(8.0);
        }
        let sources = self.speech_sources();
        let voices = self.likely_voices(&sources);
        for (id, _, _, _) in &sources {
            if self.c.known_sources.insert(*id) && voices.contains(id) {
                self.c.selected_sources.insert(*id);
            }
        }
        // The files that were ticked may have left the timeline; then
        // there would be nothing to tick (the list hides with one file), so
        // start again from the voices, or from all of them.
        if !sources.is_empty() && !sources.iter().any(|s| self.c.selected_sources.contains(&s.0)) {
            if voices.is_empty() {
                self.c.selected_sources.extend(sources.iter().map(|s| s.0));
            } else {
                self.c.selected_sources.extend(voices.iter().copied());
            }
        }
        let chosen: Vec<_> = sources.iter().filter(|s| self.c.selected_sources.contains(&s.0)).collect();
        let waiting = chosen.iter().filter(|s| !s.3).count();
        let running = self.c.rx.is_some();

        if running {
            ui.horizontal(|ui| {
                if self.c.part <= 0.0 {
                    ui.spinner();
                }
                ui.label(&self.c.progress);
            });
            ui.add(egui::ProgressBar::new(self.c.overall).text(self.time_left_text()));
            if ui.button("Cancel").clicked() {
                self.c.cancel.store(true, Relaxed);
            }
        } else {
            if sources.len() > 1 {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Audio files to transcribe:").small().color(DIM));
                    if ui.small_button("All").clicked() {
                        for (id, _, _, _) in &sources {
                            self.c.selected_sources.insert(*id);
                        }
                    }
                    if ui.small_button("None").clicked() {
                        self.c.selected_sources.clear();
                    }
                });
                egui::ScrollArea::vertical().id_salt("caption-source-picker").max_height(110.0).show(ui, |ui| {
                    for (id, _, name, done) in &sources {
                        ui.horizontal(|ui| {
                            let mut checked = self.c.selected_sources.contains(id);
                            let label = if *done { format!("{name} (done)") } else { name.clone() };
                            if ui.checkbox(&mut checked, label).changed() {
                                if checked {
                                    self.c.selected_sources.insert(*id);
                                } else {
                                    self.c.selected_sources.remove(id);
                                }
                            }
                            if ui.small_button("Only").on_hover_text("Select only this file").clicked() {
                                self.c.selected_sources.clear();
                                self.c.selected_sources.insert(*id);
                            }
                        });
                    }
                });
                ui.add_space(4.0);
            }
            ui.horizontal(|ui| {
                let label = if waiting > 0 || chosen.is_empty() { "Make captions" } else { "Transcribe again" };
                let button = egui::Button::new(egui::RichText::new(label).color(Color32::WHITE)).fill(accent().linear_multiply(0.85)).min_size(Vec2::new(130.0, 28.0));
                let tip = if sources.is_empty() {
                    "Put a clip with sound on the timeline first"
                } else {
                    "Check at least one audio file above"
                };
                if ui.add_enabled(!chosen.is_empty(), button).on_disabled_hover_text(tip).clicked() {
                    self.start_transcribe_selected(ctx, waiting == 0);
                }
                ui.label(egui::RichText::new(match (sources.len(), chosen.len(), waiting) {
                    (0, _, _) => "Nothing with sound on the timeline".to_string(),
                    (_, 0, _) => "No file selected".to_string(),
                    (_, n, 0) => format!("{n} selected file(s) transcribed"),
                    (_, n, w) => format!("{w} of {n} selected file(s) to listen to"),
                }).color(DIM));
            });
        }
        if let Some(note) = &self.c.note {
            ui.label(egui::RichText::new(note).color(DIM));
        }
    }

    /// Timing: pauses, how a caption leaves, and the line rules. Says
    /// whether anything changed.
    fn caption_timing(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        // What a caption does when nobody is talking: (name, hint, pauses it
        // stays through, how long it stays after the last word otherwise).
        const PAUSES: [(&str, &str, f64, f64); 4] = [
            ("Anton default", "Stays through pauses up to 1.5 seconds, otherwise goes half a second after the last word", 1.5, 0.5),
            ("Stay until the next line", "The caption stays up until the next one starts", 600.0, 0.5),
            ("Hide after 1 second of silence", "Goes away when nothing has been said for a second, and comes back with the next words", 1.0, 1.0),
            ("Hide when the voice stops", "Goes away right after the last word", 0.0, 0.15),
        ];
        ui.horizontal_wrapped(|ui| {
            ui.label("When the voice pauses:");
            let r = &mut self.project.captions.rules;
            for (name, hint, hold_gap, tail) in PAUSES {
                let on = r.hold_gap == hold_gap && r.tail == tail;
                if ui.selectable_label(on, name).on_hover_text(hint).clicked() && !on {
                    (r.hold_gap, r.tail) = (hold_gap, tail);
                    changed = true;
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("When a caption ends:");
            let mut exit = self.project.captions.exit;
            egui::ComboBox::from_id_salt("caption-exit").selected_text(exit.name()).width(90.0).show_ui(ui, |ui| {
                for e in captions::CaptionExit::ALL {
                    ui.selectable_value(&mut exit, e, e.name());
                }
            }).response.on_hover_text("How a caption leaves when nothing follows it straight away. Captions that go straight into the next one just swap");
            if exit != self.project.captions.exit {
                self.project.captions.exit = exit;
                changed = true;
            }
        });
        ui.collapsing("Line rules", |ui| {
            let r = &mut self.project.captions.rules;
            egui::Grid::new("rules").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
                ui.label("Most words on a line");
                changed |= ui.add(egui::Slider::new(&mut r.max_words, 1..=12)).changed();
                ui.end_row();
                ui.label("Fewest words on a line");
                changed |= ui.add(egui::Slider::new(&mut r.min_words, 1..=6)).changed();
                ui.end_row();
                ui.label("Most letters on a line");
                changed |= ui.add(egui::Slider::new(&mut r.max_chars, 8..=42)).changed();
                ui.end_row();
                ui.label("Pause that starts a new line");
                changed |= ui.add(egui::Slider::new(&mut r.break_pause, 0.2..=2.0).suffix(" s")).changed();
                ui.end_row();
                ui.label("Stay on screen through pauses up to");
                changed |= ui.add(egui::Slider::new(&mut r.hold_gap, 0.0..=6.0).suffix(" s")).changed();
                ui.end_row();
            });
            if ui.button("Back to the Anton Captions defaults").clicked() {
                *r = CaptionRules::default();
                changed = true;
            }
        });
        changed
    }

    /// The caption lines as a list: click to jump there, double-click to retype.
    fn transcript(&mut self, ui: &mut egui::Ui) {
        if self.c.lines.is_empty() {
            ui.add_space(8.0);
            ui.label(egui::RichText::new("No captions yet.\n\n\"Make captions\" listens to the sound on the timeline and writes them for you. It runs on this PC; nothing is uploaded.").color(DIM));
            return;
        }
        let now = self.c.lines.iter().position(|l| self.playhead >= l.start && self.playhead < l.end);
        let (mut seek, mut commit, mut cancel) = (None, None, false);
        // What to cut from the video, in seconds, and what to put B-roll over.
        let mut cut: Vec<(f64, f64)> = Vec::new();
        let mut broll: Option<(f64, f64)> = None;
        self.c.picked.retain(|&i| i < self.c.lines.len());
        // The tools for the picked lines, and for filler words.
        ui.horizontal_wrapped(|ui| {
            let n = self.c.picked.len();
            let spans: Vec<(f64, f64)> = self.c.picked.iter().filter_map(|&i| line_span(&self.c.lines[i])).collect();
            if ui.add_enabled(n > 0, egui::Button::new(if n > 1 { format!("Cut {n} lines from the video") } else { "Cut from the video".into() }))
                .on_hover_text("Removes what was said there, and the picture with it on the main track. The gap closes. Undo brings it back.")
                .on_disabled_hover_text("Click a line to pick it; Shift+click picks a run of lines.")
                .clicked()
            {
                cut.extend(spans.iter().copied());
            }
            let media = self.lib_selected.and_then(|id| self.project.media(id)).filter(|m| m.has_video).map(|m| m.name.clone());
            let over = spans.iter().map(|s| s.0).fold(f64::INFINITY, f64::min);
            let till = spans.iter().map(|s| s.1).fold(f64::NEG_INFINITY, f64::max);
            let tip = match &media {
                Some(name) => format!("Puts \"{name}\" above these words, glued to the voiceover so it stays with them."),
                None => "Pick a video or picture in the Media Pool first.".to_string(),
            };
            if ui.add_enabled(n > 0 && media.is_some(), egui::Button::new("Put B-roll over these")).on_hover_text(tip.clone()).on_disabled_hover_text(tip).clicked() {
                broll = Some((over, till));
            }
            if ui.button("Remove filler words").on_hover_text("Cuts every \"um\", \"uh\", \"er\", \"erm\" and \"hmm\" said on its own").clicked() {
                cut.extend(self.c.lines.iter().flat_map(|l| filler_spans(l)));
                if cut.is_empty() {
                    self.status = "No filler words found.".into();
                }
            }
            if n > 0 && ui.small_button("Clear").clicked() {
                self.c.picked.clear();
            }
        });
        ui.add_space(4.0);
        let follow = self.player.is_playing();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            for (i, line) in self.c.lines.iter().enumerate() {
                if let Some((n, text)) = &mut self.c.editing {
                    if *n == i {
                        let edit = ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY));
                        if !edit.has_focus() && !edit.lost_focus() {
                            edit.request_focus();
                        }
                        if edit.lost_focus() {
                            if ui.input(|inp| inp.key_pressed(egui::Key::Escape)) {
                                cancel = true;
                            } else {
                                commit = Some((i, text.clone()));
                            }
                        }
                        continue;
                    }
                }
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::click());
                let p = ui.painter().with_clip_rect(rect);
                let on = now == Some(i);
                let picked = self.c.picked.contains(&i);
                if picked {
                    p.rect_filled(rect, 3.0, Color32::from_rgba_unmultiplied(64, 175, 255, 46));
                    p.rect_stroke(rect, 3.0, egui::Stroke::new(1.0_f32, Color32::from_rgb(64, 175, 255)), egui::StrokeKind::Inside);
                }
                if on {
                    p.rect_filled(rect, 3.0, accent().linear_multiply(0.22));
                    p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(3.0, rect.height())), 0.0, accent());
                    if follow {
                        ui.scroll_to_rect(rect, None);
                    }
                } else if resp.hovered() {
                    p.rect_filled(rect, 3.0, Color32::from_white_alpha(10));
                }
                p.text(rect.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, line.start.timecode(), FontId::monospace(10.5), DIM);
                p.text(rect.left_center() + Vec2::new(78.0, 0.0), Align2::LEFT_CENTER, line.text(), FontId::proportional(13.0), if on { Color32::WHITE } else { TEXT });
                if resp.clicked() {
                    seek = Some(line.start);
                    let (shift, ctrl) = ui.input(|inp| (inp.modifiers.shift, inp.modifiers.command));
                    if shift {
                        // A run of lines from the last one picked.
                        let from = self.c.picked.last().copied().unwrap_or(i);
                        let (lo, hi) = (from.min(i), from.max(i));
                        for k in lo..=hi {
                            if !self.c.picked.contains(&k) {
                                self.c.picked.push(k);
                            }
                        }
                    } else if ctrl {
                        if let Some(at) = self.c.picked.iter().position(|&k| k == i) {
                            self.c.picked.remove(at);
                        } else {
                            self.c.picked.push(i);
                        }
                    } else {
                        self.c.picked = vec![i];
                    }
                }
                if resp.double_clicked() {
                    self.c.editing = Some((i, line.text()));
                }
                let mut retype = false;
                resp.context_menu(|ui| {
                    if ui.button("✏ Fix the words…").on_hover_text("Retype this line (a misheard word, a name)").clicked() {
                        retype = true;
                        ui.close_menu();
                    }
                    if ui.button("Cut this line from the video").clicked() {
                        cut.extend(line_span(line));
                        ui.close_menu();
                    }
                    // One word at a time, for an "um" or a slip.
                    ui.menu_button("Cut one word", |ui| {
                        for (k, w) in line.words.iter().enumerate() {
                            if ui.button(&w.text).clicked() {
                                cut.push(word_span(line, k));
                                ui.close_menu();
                            }
                        }
                    });
                });
                if retype {
                    self.c.editing = Some((i, line.text()));
                }
                resp.on_hover_text("Click to jump and pick it; Shift+click picks a run, Ctrl+click adds one.\nDouble-click (or right-click, Fix the words) to retype. Right-click to cut the line or one word.");
            }
        });
        if !cut.is_empty() {
            let n = self.cut_time_ranges(cut, "Cut from the transcript");
            self.c.picked.clear();
            self.status = if n == 0 {
                "Nothing was cut: no transcribed clip is under those words.".into()
            } else {
                format!("Cut {n} piece{} from the video. Undo brings {} back.", if n == 1 { "" } else { "s" }, if n == 1 { "it" } else { "them" })
            };
        }
        if let Some((from, to)) = broll {
            self.put_broll_over(from, to);
        }
        if let Some(t) = seek {
            self.seek(t);
        }
        if cancel {
            self.c.editing = None;
        }
        if let Some((i, text)) = commit {
            self.c.editing = None;
            if let Some(line) = self.c.lines.get(i).cloned() {
                if line.text() != text.trim() {
                    match captions::retext(&mut self.project, &line, &text) {
                        Ok(()) => {
                            self.rev += 1;
                            self.dirty = true;
                            self.status = "Caption changed".into();
                        }
                        Err(why) => self.status = format!("Caption not changed: {why}"),
                    }
                }
            }
        }
    }
}

/// Offsets that fill a disc of `radius` points: stamping text at each one
/// draws a solid, round-cornered outline (or a soft shadow) of that width.
/// Rings about a point apart, spots about a point and a half apart round
/// each; capped so a thick outline stays quick to draw.
/// One section of the Captions page: a heading that opens and closes, a
/// plain line on what it is for, then its settings.
fn section(ui: &mut egui::Ui, title: &str, hint: &str, open: bool, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(4.0);
    egui::CollapsingHeader::new(egui::RichText::new(title).strong().size(14.0).color(TEXT))
        .id_salt(("caption-section", title))
        .default_open(open)
        .show(ui, |ui| {
            ui.add(egui::Label::new(egui::RichText::new(hint).small().color(DIM)).wrap());
            ui.add_space(4.0);
            add(ui);
            ui.add_space(6.0);
        });
}

pub(crate) fn outline_offsets(radius: f32) -> Vec<Vec2> {
    if radius < 0.3 {
        return Vec::new();
    }
    let rings = (radius.ceil() as usize).clamp(1, 12);
    let mut out = Vec::new();
    for r in 1..=rings {
        let rr = radius * r as f32 / rings as f32;
        let n = ((std::f32::consts::TAU * rr / 1.5).ceil() as usize).clamp(8, 64);
        for k in 0..n {
            let a = (k as f32 + 0.5 * (r % 2) as f32) / n as f32 * std::f32::consts::TAU;
            out.push(Vec2::new(a.cos(), a.sin()) * rr);
        }
    }
    out
}

/// How long is left, in words, from the seconds spent so far and the share
/// done. `None` until there is enough to guess from (5 s and 2%).
pub(crate) fn time_left(spent: f32, done: f32) -> Option<String> {
    if spent < 5.0 || done < 0.02 {
        return None;
    }
    let left = (spent / done * (1.0 - done)).max(0.0);
    Some(if left < 10.0 {
        "almost done".to_string()
    } else if left < 60.0 {
        format!("about {} s left", (left / 5.0).round() * 5.0)
    } else {
        format!("about {} min left", (left / 60.0).round().max(1.0))
    })
}

#[cfg(test)]
mod word_slot_tests {
    use eframe::egui::{self, text::LayoutJob, FontId, TextFormat};

    /// Each word's slot is found in order, left to right, without the space
    /// before it: the spoken word is drawn on its own exactly there.
    #[test]
    fn word_slots_run_left_to_right_without_spaces() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |_| {});
        let mut job = LayoutJob::default();
        for (i, w) in ["I", "got", "the", "phone."].iter().enumerate() {
            let text = if i > 0 { format!(" {w}") } else { w.to_string() };
            job.append(&text, 0.0, TextFormat { font_id: FontId::proportional(20.0), ..Default::default() });
        }
        let galley = ctx.fonts(|f| f.layout_job(job));
        let slots: Vec<_> = (0..4).map(|i| super::word_slot(&galley, i).unwrap()).collect();
        for pair in slots.windows(2) {
            assert!(pair[0].max.x <= pair[1].min.x + 0.01, "{pair:?}");
            assert!(pair[1].min.x - pair[0].max.x > 1.0, "the space between words is left out");
        }
        assert!(super::word_slot(&galley, 9).is_none());
    }

    /// A sharp shadow is one full stamp; a soft one is many faint stamps
    /// that add back up to the asked darkness where they all overlap.
    #[test]
    fn soft_shadow_stamps_add_up_to_the_asked_darkness() {
        assert_eq!(super::shadow_taps(0.0, 0.8), vec![(egui::Vec2::ZERO, 204)]);
        let taps = super::shadow_taps(10.0, 0.8);
        assert!(taps.len() > 10);
        assert!(taps.iter().all(|(o, _)| o.length() <= 10.0 + 1e-3));
        let a = taps[0].1 as f32 / 255.0;
        let middle = 1.0 - (1.0 - a).powi(taps.len() as i32);
        assert!((middle - 0.8).abs() < 0.03, "{middle}");
    }
}

#[cfg(test)]
mod time_left_tests {
    #[test]
    fn time_left_reads_naturally() {
        assert_eq!(super::time_left(2.0, 0.5), None);
        assert_eq!(super::time_left(60.0, 0.01), None);
        assert_eq!(super::time_left(60.0, 0.5).as_deref(), Some("about 1 min left"));
        assert_eq!(super::time_left(30.0, 0.5).as_deref(), Some("about 30 s left"));
        assert_eq!(super::time_left(60.0, 0.1).as_deref(), Some("about 9 min left"));
        assert_eq!(super::time_left(100.0, 0.99).as_deref(), Some("almost done"));
    }
}
