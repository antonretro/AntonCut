use crate::{App, Page, DIM, TEXT};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use retrocut_core::avatars::{self, AvatarClip, Design, Expression, Eyes, Look};
use retrocut_core::{ClipId, EditError, Time};
use retrocut_playback::avatars as renderer;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Serialize, Deserialize)]
struct Preset {
    name: String,
    design: Design,
}

struct Builder {
    design: Design,
    name: String,
    target: Option<(u64, ClipId)>,
    preview_started: Option<f64>,
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) selected: Option<(u64, ClipId)>,
    track: Option<(u64, renderer::Track)>,
    textures: HashMap<Sprite, egui::TextureHandle>,
    library: Option<Result<Vec<Preset>, String>>,
    builder: Option<Builder>,
    placement: Option<(u64, ClipId, Placement)>,
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct Sprite {
    look: Look,
    eyes: Eyes,
    custom: Option<Design>,
    pose: renderer::Pose,
}

#[derive(Clone)]
struct Placement {
    start: f64,
    duration: f64,
    x: f32,
    y: f32,
    scale: f32,
    flip: bool,
}

impl State {
    fn texture(&mut self, ctx: &egui::Context, sprite: Sprite) -> Option<egui::TextureId> {
        if let Some(texture) = self.textures.get(&sprite) {
            return Some(texture.id());
        }
        let pixels = renderer::pixels(
            sprite.look,
            sprite.eyes,
            sprite.custom.as_ref(),
            sprite.pose,
        )
        .ok()?;
        // Builder color drags can generate many one-off textures. Keep the
        // ones used in the current frame alive when trimming the cache.
        let texture = ctx.load_texture(
            "avatar",
            egui::ColorImage::from_rgba_unmultiplied([renderer::SIDE; 2], &pixels),
            egui::TextureOptions::LINEAR,
        );
        let id = texture.id();
        self.textures.insert(sprite, texture);
        Some(id)
    }
}

fn library_file() -> PathBuf {
    crate::settings::Settings::file().with_file_name("avatars.json")
}

fn load_library(path: &Path) -> Result<Vec<Preset>, String> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| error.to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.to_string()),
    }
}

fn save_preset(path: &Path, preset: Preset) -> Result<Vec<Preset>, String> {
    use std::io::Write as _;
    let mut presets = load_library(path)?;
    if let Some(existing) = presets
        .iter_mut()
        .find(|item| item.name.eq_ignore_ascii_case(&preset.name))
    {
        *existing = preset;
    } else {
        presets.push(preset);
    }
    let folder = path.parent().ok_or("Missing avatar library folder")?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let mut file = tempfile::NamedTempFile::new_in(folder).map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(&mut file, &presets).map_err(|e| e.to_string())?;
    file.flush().map_err(|e| e.to_string())?;
    file.persist(path).map_err(|e| e.to_string())?;
    Ok(presets)
}

fn uv(flip: bool) -> Rect {
    if flip {
        Rect {
            min: Pos2::new(1.0, 0.0),
            max: Pos2::new(0.0, 1.0),
        }
    } else {
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0))
    }
}

fn eye_options(ui: &mut egui::Ui, eyes: &mut Eyes) {
    egui::ComboBox::from_label("Eyes")
        .selected_text(eyes.name())
        .show_ui(ui, |ui| {
            for style in Eyes::ALL {
                ui.selectable_value(eyes, style, style.name());
            }
        });
}

fn selector(ui: &mut egui::Ui, value: &mut usize, label: &str, names: &[&str]) {
    egui::ComboBox::from_label(label)
        .selected_text(names.get(*value).copied().unwrap_or(names[0]))
        .show_ui(ui, |ui| {
            for (index, name) in names.iter().enumerate() {
                ui.selectable_value(value, index, *name);
            }
        });
}

// Keep avatar lanes distinct from video blue and title pink.
fn avatar_lane_colour(lane: usize) -> Color32 {
    const PALETTE: [[u8; 3]; 5] = [
        [35, 109, 96],
        [114, 74, 145],
        [137, 90, 42],
        [130, 60, 72],
        [66, 102, 64],
    ];
    let [r, g, b] = PALETTE[lane % PALETTE.len()];
    Color32::from_rgb(r, g, b)
}

fn paint_avatar_band(painter: &egui::Painter, row: Rect) {
    painter.rect_filled(row, 0.0, Color32::from_rgb(23, 24, 28));
    painter.line_segment(
        [row.left_top(), row.right_top()],
        Stroke::new(1.0_f32, crate::LINE),
    );
}

impl App {
    /// The "+" menu's Avatar: the default look, no preset.
    pub(crate) fn add_default_avatar(&mut self) {
        self.add_avatar_at_playhead(Look::default(), None);
    }

    fn add_avatar_at_playhead(&mut self, look: Look, preset: Option<Preset>) {
        let time = self.playhead;
        let label = format!(
            "Add {}",
            preset.as_ref().map_or(look.name(), |p| p.name.as_str())
        );
        if let Some(id) = self.edit(&label, |timeline| {
            let id = timeline.add_avatar(time, look)?;
            if let Some(preset) = preset {
                let clip = timeline.avatars.last_mut().expect("added avatar");
                clip.custom = Some(preset.design);
                clip.custom_name = Some(preset.name);
            }
            Ok(id)
        }) {
            self.av.selected = Some((self.epoch, id));
            self.av.placement = None;
        }
    }

    pub(crate) fn delete_selected_avatar(&mut self) -> bool {
        let Some((epoch, id)) = self.av.selected else {
            return false;
        };
        if epoch != self.epoch {
            self.av.selected = None;
            return false;
        }
        self.remove_avatar_clip(id)
    }

    fn remove_avatar_clip(&mut self, id: ClipId) -> bool {
        if !self.project.timeline.avatars.iter().any(|c| c.id == id) {
            self.av.selected = None;
            return false;
        }
        let done = self.edit("Removed avatar", |timeline| {
            timeline.avatars.retain(|clip| clip.id != id);
            Ok(())
        });
        if done.is_some() {
            if self.av.selected.is_some_and(|(_, s)| s == id) {
                self.av.selected = None;
            }
            self.av.placement = None;
            return true;
        }
        false
    }

    pub(crate) fn avatar_section(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.strong("Avatars");
            if ui.small_button("Create character…").clicked() {
                self.av.builder = Some(Builder {
                    design: Design::default(),
                    name: String::new(),
                    target: None,
                    preview_started: None,
                });
            }
        });

        let library = self
            .av
            .library
            .get_or_insert_with(|| load_library(&library_file()))
            .clone();
        if self.avatar_clip_controls(ui, library.as_deref().unwrap_or_default()) {
            ui.separator();
        }

        let can_place = !self.project.timeline.clips.is_empty();
        if !can_place {
            ui.label(
                egui::RichText::new("Add a clip to the timeline to place an avatar.")
                    .small()
                    .color(DIM),
            );
        }
        ui.horizontal_wrapped(|ui| {
            for look in Look::CHARACTERS {
                let texture = self.av.texture(
                    ui.ctx(),
                    Sprite {
                        look,
                        eyes: Eyes::Friendly,
                        custom: None,
                        pose: renderer::Pose {
                            mouth: 0,
                            blink: false,
                        },
                    },
                );
                let card = texture.map_or_else(
                    || egui::Button::new(look.name()),
                    |id| egui::Button::image_and_text((id, Vec2::splat(30.0)), look.name()),
                );
                if ui
                    .add_enabled(can_place, card)
                    .on_hover_text("Add at the playhead")
                    .clicked()
                {
                    self.add_avatar_at_playhead(look, None);
                }
            }
        });
        match library {
            Ok(presets) if !presets.is_empty() => {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Saved characters");
                    for preset in presets {
                        if ui
                            .add_enabled(can_place, egui::Button::new(preset.name.clone()).small())
                            .clicked()
                        {
                            self.add_avatar_at_playhead(Look::Anton, Some(preset));
                        }
                    }
                });
            }
            Err(error) => {
                ui.label(format!("Could not read saved characters. {error}"));
            }
            _ => {}
        }
    }

    fn avatar_clip_controls(&mut self, ui: &mut egui::Ui, presets: &[Preset]) -> bool {
        let Some((epoch, id)) = self.av.selected else {
            return false;
        };
        if epoch != self.epoch {
            return false;
        }
        let Some(mut clip) = self
            .project
            .timeline
            .avatars
            .iter()
            .find(|clip| clip.id == id)
            .cloned()
        else {
            return false;
        };
        let Some(start) = self.project.timeline.avatar_start(&clip) else {
            return false;
        };
        let before = clip.clone();
        ui.separator();
        ui.strong("Selected avatar");
        ui.horizontal(|ui| {
            ui.label("Character");
            egui::ComboBox::from_id_salt(("avatar-character", id))
                .selected_text(clip.name())
                .show_ui(ui, |ui| {
                    for family in Look::CHARACTERS {
                        let styles = family.styles();
                        let choices = if styles.is_empty() {
                            std::slice::from_ref(&family)
                        } else {
                            styles
                        };
                        for &look in choices {
                            let active = clip.custom.is_none() && clip.look == look;
                            if ui.selectable_label(active, look.name()).clicked() {
                                clip.look = look;
                                clip.custom = None;
                                clip.custom_name = None;
                            }
                        }
                    }
                    if !presets.is_empty() {
                        ui.separator();
                        ui.label("Saved characters");
                        for preset in presets {
                            let active = clip.custom_name.as_deref() == Some(preset.name.as_str())
                                && clip.custom.as_ref() == Some(&preset.design);
                            if ui.selectable_label(active, &preset.name).clicked() {
                                clip.custom = Some(preset.design.clone());
                                clip.custom_name = Some(preset.name.clone());
                            }
                        }
                    }
                });
        });
        if let Some(design) = &mut clip.custom {
            eye_options(ui, &mut design.eyes);
        } else if clip.look.has_eye_styles() {
            eye_options(ui, &mut clip.eyes);
        }
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut clip.expression, Expression::Smile, "Smile");
            ui.selectable_value(&mut clip.expression, Expression::Neutral, "Neutral");
        });
        ui.checkbox(&mut clip.speak, "Sync mouth to transcript");
        if clip.speak && self.project.transcripts.is_empty() {
            if ui
                .small_button("Transcribe audio…")
                .on_hover_text("Generate timed words from project audio")
                .clicked()
            {
                self.page = Page::Captions;
            }
        }
        if clip != before {
            let changed = clip.clone();
            let swapped = before.look != clip.look || before.custom_name != clip.custom_name;
            let label = if swapped {
                "Swap avatar character"
            } else {
                "Change avatar look"
            };
            self.edit(label, |timeline| {
                let selected = timeline
                    .avatars
                    .iter_mut()
                    .find(|a| a.id == id)
                    .ok_or(EditError::NoSuchClip(id))?;
                *selected = changed;
                Ok(())
            });
        }
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("Customize…").clicked() {
                self.av.builder = Some(Builder {
                    design: clip.custom.clone().unwrap_or_else(|| {
                        let mut design = clip.look.design();
                        design.eyes = clip.eyes;
                        design
                    }),
                    name: clip.custom_name.clone().unwrap_or_default(),
                    target: Some((epoch, id)),
                    preview_started: None,
                });
            }
            if ui.small_button("Remove clip").clicked() {
                self.edit("Remove avatar", |timeline| {
                    timeline.avatars.retain(|clip| clip.id != id);
                    Ok(())
                });
                self.av.selected = None;
            }
        });

        if !self
            .av
            .placement
            .as_ref()
            .is_some_and(|(rev, i, _)| *rev == self.rev && *i == id)
        {
            self.av.placement = Some((
                self.rev,
                id,
                Placement {
                    start: start.secs(),
                    duration: clip.duration.secs(),
                    x: clip.position[0],
                    y: clip.position[1],
                    scale: clip.scale,
                    flip: clip.flip,
                },
            ));
        }
        let (_, _, placement) = self.av.placement.as_mut().unwrap();
        let max = self.project.timeline.duration().secs().max(0.1);
        let mut apply = false;
        ui.collapsing("Timing and position", |ui| {
            ui.add(
                egui::DragValue::new(&mut placement.start)
                    .speed(0.05)
                    .range(0.0..=max)
                    .prefix("Start ")
                    .suffix(" s"),
            );
            ui.add(
                egui::DragValue::new(&mut placement.duration)
                    .speed(0.05)
                    .range(0.05..=36000.0)
                    .prefix("Duration ")
                    .suffix(" s"),
            );
            ui.add(egui::Slider::new(&mut placement.x, 0.0..=1.0).text("Horizontal"));
            ui.add(egui::Slider::new(&mut placement.y, 0.0..=1.0).text("Vertical"));
            ui.add(egui::Slider::new(&mut placement.scale, 0.08..=1.25).text("Size"));
            ui.checkbox(&mut placement.flip, "Flip horizontally");
            apply = ui.small_button("Apply timing and position").clicked();
        });
        if apply {
            let placement = placement.clone();
            clip.position = [placement.x, placement.y];
            clip.scale = placement.scale;
            clip.flip = placement.flip;
            clip.duration = Time::from_secs(placement.duration);
            self.edit("Set avatar timing and position", |timeline| {
                timeline.update_avatar(clip, Time::from_secs(placement.start))
            });
        }
        ui.add_space(8.0);
        true
    }

    pub(crate) fn avatar_builder(&mut self, ctx: &egui::Context) {
        let Some(mut builder) = self.av.builder.take() else {
            return;
        };
        let mut open = true;
        let mut save = false;
        let mut apply = false;
        let mut add = false;
        let valid_target = builder.target.filter(|(epoch, id)| {
            *epoch == self.epoch
                && self
                    .project
                    .timeline
                    .avatars
                    .iter()
                    .any(|clip| clip.id == *id)
        });
        let can_place = !self.project.timeline.clips.is_empty();
        egui::Window::new("Character Builder")
            .open(&mut open)
            .default_width(530.0)
            .vscroll(true)
            .show(ctx, |ui| {
                let design = &mut builder.design;
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        let now = ui.input(|input| input.time);
                        let elapsed = builder.preview_started.map(|start| now - start);
                        let animated = elapsed.filter(|time| *time < 4.2);
                        let sample = [0, 1, 4, 4, 2, 0, 2, 3, 5, 1, 0, 2, 5, 1, 4, 2, 0];
                        let mouth =
                            animated.map_or(0, |time| sample[(time * 7.0) as usize % sample.len()]);
                        let blink = animated.is_some_and(|time| (1.34..1.49).contains(&time))
                            && design.eyes != Eyes::CreepyStare;
                        if animated.is_some() {
                            ctx.request_repaint_after(std::time::Duration::from_millis(33));
                        }
                        let sprite = |mouth, blink| Sprite {
                            look: Look::Anton,
                            eyes: design.eyes,
                            custom: Some(design.clone()),
                            pose: renderer::Pose { mouth, blink },
                        };
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(188.0), Sense::hover());
                        ui.painter()
                            .rect_filled(rect, 8.0, Color32::from_rgb(30, 33, 42));
                        if let Some(id) = self.av.texture(ctx, sprite(mouth, blink)) {
                            ui.painter().image(id, rect, uv(false), Color32::WHITE);
                        }
                        if ui.small_button("Preview speech poses").clicked() {
                            builder.preview_started = Some(now);
                        }
                    });
                    ui.vertical(|ui| {
                        selector(ui, &mut design.face, "Face", avatars::FACE_NAMES);
                        selector(ui, &mut design.hair, "Hair", avatars::HAIR_NAMES);
                        eye_options(ui, &mut design.eyes);
                        selector(ui, &mut design.brows, "Brows", avatars::BROW_NAMES);
                        selector(ui, &mut design.nose, "Nose", avatars::NOSE_NAMES);
                        selector(ui, &mut design.mouth, "Mouth", avatars::MOUTH_NAMES);
                        selector(
                            ui,
                            &mut design.accessory,
                            "Accessory",
                            avatars::ACCESSORY_NAMES,
                        );
                    });
                });
                ui.separator();
                egui::Grid::new("avatar-palette")
                    .num_columns(4)
                    .show(ui, |ui| {
                        for (index, (label, color)) in [
                            ("Skin", &mut design.skin),
                            ("Hair", &mut design.hair_color),
                            ("Eyes", &mut design.eye_color),
                            ("Shirt", &mut design.shirt),
                            ("Mouth", &mut design.mouth_color),
                            ("Accessory", &mut design.accessory_color),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            ui.label(label);
                            ui.color_edit_button_srgb(color);
                            if index % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    });
                ui.separator();
                ui.add(
                    egui::TextEdit::singleline(&mut builder.name)
                        .char_limit(50)
                        .hint_text("Character name"),
                );
                let named = !builder.name.trim().is_empty();
                ui.horizontal_wrapped(|ui| {
                    let already_saved = self
                        .av
                        .library
                        .as_ref()
                        .and_then(|list| list.as_ref().ok())
                        .is_some_and(|list| {
                            list.iter()
                                .any(|p| p.name.eq_ignore_ascii_case(builder.name.trim()))
                        });
                    save = ui
                        .add_enabled(
                            named,
                            egui::Button::new(if already_saved {
                                "Update saved character"
                            } else {
                                "Save character"
                            }),
                        )
                        .clicked();
                    if valid_target.is_some() {
                        apply = ui.button("Apply to clip").clicked();
                    } else {
                        add = ui
                            .add_enabled(can_place, egui::Button::new("Add to timeline"))
                            .clicked();
                    }
                });
            });
        let as_preset = || Preset {
            name: if builder.name.trim().is_empty() {
                "Custom avatar".into()
            } else {
                builder.name.trim().into()
            },
            design: builder.design.clone(),
        };
        if save {
            match save_preset(&library_file(), as_preset()) {
                Ok(presets) => {
                    self.av.library = Some(Ok(presets));
                    self.status = format!("Saved character {}", builder.name.trim());
                }
                Err(error) => self.status = format!("Could not save character. {error}"),
            }
        }
        if add {
            self.add_avatar_at_playhead(Look::Anton, Some(as_preset()));
            open = false;
        }
        if let Some((_, id)) = valid_target.filter(|_| apply) {
            let preset = as_preset();
            self.edit("Customize avatar", |timeline| {
                let clip = timeline
                    .avatars
                    .iter_mut()
                    .find(|clip| clip.id == id)
                    .ok_or(EditError::NoSuchClip(id))?;
                clip.custom_name = Some(preset.name);
                clip.custom = Some(preset.design);
                Ok(())
            });
            open = false;
        }
        if open {
            self.av.builder = Some(builder);
        }
    }

    pub(crate) fn paint_avatars(&mut self, painter: &egui::Painter, canvas: Rect) {
        if self.project.timeline.avatars.is_empty() {
            return;
        }
        if !self
            .av
            .track
            .as_ref()
            .is_some_and(|(rev, _)| *rev == self.rev)
        {
            self.av.track = Some((self.rev, renderer::Track::new(&self.project)));
        }
        let track = &self.av.track.as_ref().unwrap().1;
        let time = self.playhead;
        let poses: Vec<_> = track
            .clips
            .iter()
            .filter(|clip| clip.start <= time && time < clip.end())
            .map(|placed| {
                let [x, y] = placed.position();
                let center = canvas.left_top()
                    + Vec2::new(
                        canvas.width() * x,
                        canvas.height() * (y + placed.bob(time) as f32),
                    );
                let rect =
                    Rect::from_center_size(center, Vec2::splat(canvas.height() * placed.scale()));
                (
                    Sprite {
                        look: placed.clip.look,
                        eyes: placed.clip.eyes,
                        custom: placed.clip.custom.clone(),
                        pose: track.pose(placed, time),
                    },
                    rect,
                    placed.clip.flip,
                )
            })
            .collect();
        let painter = painter.with_clip_rect(canvas);
        for (sprite, rect, flip) in poses {
            if let Some(id) = self.av.texture(painter.ctx(), sprite) {
                painter.image(id, rect, uv(flip), Color32::WHITE);
            }
        }
    }

    pub(crate) fn trim_avatar_texture_cache(&mut self) {
        if self.av.textures.len() > 180 {
            self.av.textures.clear();
        }
    }

    pub(crate) fn avatar_header(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        row: Rect,
        lane: usize,
    ) {
        let parts = crate::sublayers::header_parts(row, &[]);
        paint_avatar_band(painter, row);
        painter.rect_filled(parts.badge, 3.0, avatar_lane_colour(lane));
        painter.text(
            parts.badge.center(),
            Align2::CENTER_CENTER,
            format!("AV{}", lane + 1),
            FontId::proportional(10.5),
            Color32::WHITE,
        );
        painter.with_clip_rect(parts.name).text(
            parts.name.left_center(),
            Align2::LEFT_CENTER,
            format!("Avatar {}", lane + 1),
            FontId::proportional(11.0),
            TEXT,
        );
        let resp = ui
            .interact(row, ui.id().with(("avatar-header", lane)), Sense::click())
            .on_hover_text("Click to open avatar controls; right-click for track options");
        if resp.clicked() {
            self.el_browsing = true;
            self.scripts_browsing = false;
            (self.t.browsing, self.ti.browsing, self.bg.browsing, self.fx.browsing, self.presets.browsing, self.c.browsing) =
                (false, false, false, false, false, false);
        }
        resp.context_menu(|ui| {
            if ui.button(format!("Delete all avatars on AV{}", lane + 1)).clicked() {
                let ids: Vec<ClipId> = self.avatar_lanes()
                    .get(lane)
                    .map(|clips| clips.iter().map(|(_, c)| c.id).collect())
                    .unwrap_or_default();
                if !ids.is_empty() {
                    let done = self.edit("Removed avatar track", |timeline| {
                        timeline.avatars.retain(|clip| !ids.contains(&clip.id));
                        Ok(())
                    });
                    if done.is_some() {
                        if self.av.selected.is_some_and(|(_, s)| ids.contains(&s)) {
                            self.av.selected = None;
                        }
                        self.av.placement = None;
                    }
                }
                ui.close_menu();
            }
        });
    }

    pub(crate) fn avatar_lanes(&self) -> Vec<Vec<(Time, AvatarClip)>> {
        let timeline = &self.project.timeline;
        let mut clips: Vec<_> = timeline
            .avatars
            .iter()
            .filter_map(|clip| Some((timeline.avatar_start(clip)?, clip.clone())))
            .collect();
        clips.sort_by_key(|(start, clip)| (*start, clip.id));
        // No avatars, no avatar row: it appears once one is added (+ button).
        let mut lanes: Vec<Vec<(Time, AvatarClip)>> = Vec::new();
        let mut ends: Vec<Time> = Vec::new();
        for (start, clip) in clips {
            let lane = match ends.iter().position(|end| *end <= start) {
                Some(index) => index,
                None => {
                    ends.push(Time::ZERO);
                    lanes.push(Vec::new());
                    ends.len() - 1
                }
            };
            ends[lane] = start + clip.duration;
            lanes[lane].push((start, clip));
        }
        lanes
    }

    pub(crate) fn avatar_row(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        row: Rect,
        pps: f32,
        lane: usize,
        clips: &[(Time, AvatarClip)],
    ) {
        let painter = painter.with_clip_rect(row.intersect(ui.clip_rect()));
        paint_avatar_band(&painter, row);
        let colour = avatar_lane_colour(lane);
        for (start, clip) in clips {
            let selected = self.av.selected == Some((self.epoch, clip.id));
            let x = row.left() + start.secs() as f32 * pps;
            let rect = Rect::from_min_size(
                Pos2::new(x, row.top() + 2.0),
                Vec2::new(
                    (clip.duration.secs() as f32 * pps - 1.0).max(3.0),
                    row.height() - 4.0,
                ),
            );
            let hit = rect.intersect(ui.clip_rect());
            if !hit.is_positive() {
                continue;
            }
            let response = ui.interact(
                hit,
                ui.id().with(("avatar-clip", clip.id)),
                Sense::click_and_drag(),
            );
            let drag = ui.ctx().input(|input| input.pointer.delta().x);
            let offset_id = response.id.with("move");
            let mut offset = ui
                .ctx()
                .data(|data| data.get_temp::<f32>(offset_id))
                .unwrap_or_default();
            if response.drag_started() {
                offset = 0.0;
            }
            if response.dragged() {
                offset += drag;
                ui.ctx()
                    .data_mut(|data| data.insert_temp(offset_id, offset));
            }
            let shifted = rect.translate(Vec2::new(
                if response.dragged() { offset } else { 0.0 },
                0.0,
            ));
            painter.rect_filled(shifted, 4.0, colour);
            if selected {
                painter.rect_stroke(
                    shifted,
                    4.0,
                    Stroke::new(1.2_f32, colour.lerp_to_gamma(Color32::WHITE, 0.63)),
                    StrokeKind::Inside,
                );
            }
            painter
                .with_clip_rect(shifted.intersect(painter.clip_rect()))
                .text(
                    shifted.left_center() + Vec2::new(7.0, 0.0),
                    Align2::LEFT_CENTER,
                    clip.name(),
                    FontId::proportional(11.0),
                    Color32::WHITE,
                );
            if response.clicked() || response.drag_started() {
                self.av.selected = Some((self.epoch, clip.id));
                self.selected = None;
                self.tracks.multi.clear();
                self.ti.selected = None;
                self.t.selected = None;
                self.el_browsing = true;
                self.scripts_browsing = false;
                (self.t.browsing, self.ti.browsing, self.bg.browsing, self.fx.browsing, self.presets.browsing, self.c.browsing) =
                    (false, false, false, false, false, false);
                if response.clicked() {
                    self.seek((*start).max(Time::ZERO));
                }
            }
            response.context_menu(|ui| {
                if ui.button("Delete avatar").clicked() {
                    self.remove_avatar_clip(clip.id);
                    ui.close_menu();
                }
            });
            if response.drag_stopped() {
                ui.ctx().data_mut(|data| data.remove::<f32>(offset_id));
                let at = (*start + Time::from_secs((offset / pps) as f64)).max(Time::ZERO);
                if at != *start {
                    self.edit("Move avatar", |timeline| {
                        timeline.update_avatar(clip.clone(), at)
                    });
                    self.av.placement = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_character_retains_its_parts_palette_and_update() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("avatars.json");
        let mut julia = Look::Julia.design();
        julia.eyes = Eyes::Relaxed;
        julia.accessory_color = [41, 15, 220];
        let mut preset = Preset {
            name: "Julia Alt".into(),
            design: julia.clone(),
        };
        save_preset(&path, preset.clone()).unwrap();
        let first = load_library(&path).unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].design, julia);
        preset.design.hair = 3;
        save_preset(&path, preset.clone()).unwrap();
        let updated = load_library(&path).unwrap();
        assert_eq!(updated.len(), 1);
        assert_eq!(updated[0].name, preset.name);
        assert_eq!(updated[0].design, preset.design);
    }

    #[test]
    fn deleting_selected_avatar_removes_clip_and_clears_selection() {
        crate::settings::read_only();
        let ctx = egui::Context::default();
        let mut app = App::new(&ctx);
        let m = app.project.add_media(retrocut_core::MediaItem {
            id: 0,
            path: PathBuf::from("a.mp4"),
            name: "a.mp4".into(),
            duration: Time::from_secs(10.0),
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_video: true,
            has_audio: false,
            vfr: false,
            still: false,
            codec: "h264".into(),
        });
        app.project.timeline.append(m, "a", Time::ZERO, Time::from_secs(10.0), Time::from_secs(10.0)).unwrap();
        let id = app.project.timeline.add_avatar(Time::from_secs(1.0), Look::Anton).unwrap();
        app.av.selected = Some((app.epoch, id));
        assert!(app.delete_selected_avatar());
        assert!(app.project.timeline.avatars.is_empty());
        assert!(app.av.selected.is_none());
        assert!(!app.delete_selected_avatar());
    }
}
