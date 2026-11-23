//! Titles on the Edit page: the Titles tab (ready-made looks), the Titles
//! row on the timeline, the inspector, and drawing titles over the viewer,
//! where the selected one can be dragged into place.

use crate::{fonts, App, accent, DIM, TEXT};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use retrocut_core::titles::{self, anim_state, Anim, CardStyle, TitleLook, DEFAULT_SECS};
use retrocut_core::{Time, Timeline, TitleId};

pub const CLIP_TITLE: Color32 = Color32::from_rgb(196, 84, 140);

/// What is dragged from the Titles tab onto the timeline: a preset id.
#[derive(Clone)]
pub struct TitleDrag(pub &'static str);

#[derive(Default)]
pub struct State {
    pub browsing: bool,
    pub selected: Option<TitleId>,
    /// The timeline before a run of small changes (typing, a slider drag),
    /// recorded as one undo step when the run ends.
    before: Option<Timeline>,
    /// Viewer drag: where the title's anchor point was when the drag began.
    drag_from: Option<[f32; 2]>,
    focus_text: bool,
    /// Typing straight into a title on the viewer (double-click it).
    inline: Option<TitleId>,
    pub rank_badge: String,
    pub banner_title: String,
    pub banner_sub: String,
}

fn rgb(c: [u8; 3], alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Positions offered as a 3×3 grid: (anchor, x, y).
const PLACES: [(u8, f32, f32); 9] = [
    (7, 0.06, 0.08), (8, 0.5, 0.08), (9, 0.94, 0.08),
    (4, 0.06, 0.5), (5, 0.5, 0.5), (6, 0.94, 0.5),
    (1, 0.06, 0.92), (2, 0.5, 0.92), (3, 0.94, 0.92),
];

/// Lays out and draws one title over `canvas`. Returns the text block's
/// rectangle. `local` is seconds since the title started.
pub(crate) fn draw_title(p: &egui::Painter, canvas: Rect, text: &str, look: &TitleLook, local: f64, duration: f64) -> Rect {
    if let Some(card) = &look.card {
        return draw_card_title(p, canvas, text, look, card, local, duration);
    }
    let (alpha, scale, lift, shown) = titles::anim_state_text(look, local, duration, text);
    let anim_p = (local / look.anim_secs.max(0.001) as f64).clamp(0.0, 1.0) as f32;
    // Keyframed zoom / fade / move (Resolve transitions on the title's edges).
    let key = titles::key_state(look, local);
    let alpha = alpha * key.opacity;
    let letter = look.size * key.zoom * canvas.width().min(canvas.height());
    let slide_x = if look.anim == Anim::SlideLeft { -2.5 * letter * (1.0 - anim_p) } else { 0.0 };
    let spoken = titles::spoken_word(look, local);
    fonts::ensure(p.ctx(), &look.font);
    let family = fonts::family(&look.font);
    // Each line laid out in full (for its place) and as far as it is shown.
    let mut left = shown;
    let mut lines = Vec::new();
    for (i, line) in text.split('\n').enumerate() {
        let size = letter * scale * if i > 0 { look.sub_size } else { 1.0 };
        let font = FontId::new(size.max(1.0), family.clone());
        let full = p.layout_no_wrap(line.to_string(), font.clone(), Color32::WHITE);
        let n = line.chars().count().min(left);
        left -= n;
        let part: String = line.chars().take(n).collect();
        let seen = p.layout_no_wrap(part, font.clone(), Color32::WHITE);
        lines.push((full, seen, line, font));
    }
    let w = lines.iter().map(|l| l.0.size().x).fold(0.0, f32::max);
    let h: f32 = lines.iter().map(|l| l.0.size().y).sum();
    let a = look.anchor.clamp(1, 9);
    let (col, row) = ((a - 1) % 3, (a - 1) / 3); // col 0 left; row 0 bottom
    let place = key.place(look.pos);
    let at = canvas.min + Vec2::new(place[0] * canvas.width() + slide_x, place[1] * canvas.height() - lift * letter);
    let x0 = at.x - w * [0.0, 0.5, 1.0][col as usize];
    let y0 = at.y - h * [1.0, 0.5, 0.0][row as usize];
    let block = Rect::from_min_size(Pos2::new(x0, y0), Vec2::new(w, h));
    let p = p.with_clip_rect(canvas);
    let pad = letter * look.outline_size;
    if look.shadow && shown > 0 {
        // The shadow is built at the title's own size (no zoom or animation)
        // so it is made once, then scaled with the text.
        let base_letter = look.size * canvas.width().min(canvas.height());
        let align_frac = [0.0, 0.5, 1.0][col as usize];
        let mut left = shown;
        let mut laid = Vec::new();
        for (i, line) in text.split('\n').enumerate() {
            let font = FontId::new((base_letter * if i > 0 { look.sub_size } else { 1.0 }).max(1.0), family.clone());
            let full = p.layout_no_wrap(line.to_string(), font.clone(), Color32::WHITE).size();
            let n = line.chars().count().min(left);
            left -= n;
            laid.push((full, p.layout_no_wrap(line.chars().take(n).collect(), font, Color32::WHITE)));
        }
        let bw = laid.iter().map(|l| l.0.x).fold(0.0, f32::max);
        let mut by = 0.0;
        if look.boxed {
            let base_pad = base_letter * look.outline_size;
            let mut box_rects = Vec::new();
            for (full, seen) in &laid {
                let x = (bw - full.x) * align_frac;
                if seen.size().x > 0.0 {
                    box_rects.push(Rect::from_min_size(Pos2::new(x, by), *full).expand(base_pad));
                }
                by += full.y;
            }
            crate::title_shadow::draw_boxed(&p, look, &box_rects, base_letter, block.min, key.zoom * scale, letter, alpha);
        } else {
            let mut slines = Vec::new();
            for (full, seen) in &laid {
                slines.push((seen, Vec2::new((bw - full.x) * align_frac, by)));
                by += full.y;
            }
            let base = crate::title_shadow::ShadowLines { lines: slines, block: Vec2::new(bw, by) };
            crate::title_shadow::draw(&p, look, &base, base_letter, block.min, key.zoom * scale, letter, alpha);
        }
    }
    let mut y = y0;
    let mut words_before = 0;
    for (full, seen, line, font) in &lines {
        let lw = full.size().x;
        let x = x0 + (w - lw) * [0.0, 0.5, 1.0][col as usize];
        let pos = Pos2::new(x, y);
        if seen.size().x > 0.0 {
            if look.boxed {
                p.rect_filled(Rect::from_min_size(pos, full.size()).expand(pad), pad * 0.4, rgb(look.outline, alpha));
            } else {
                let ring = crate::captions_ui::outline_offsets(pad);
                for o in &ring {
                    p.galley_with_override_text_color(pos + *o, seen.clone(), rgb(look.outline, alpha));
                }
            }
            p.galley_with_override_text_color(pos, seen.clone(), rgb(look.fill, alpha));
            // The spoken word, over the fill in its highlight colour.
            if let (Some(hl), Some(k)) = (look.highlight, spoken) {
                let mut x_at = 0usize;
                for (j, word) in line.split(' ').enumerate() {
                    if !word.is_empty() && words_before + line.split(' ').take(j).filter(|w| !w.is_empty()).count() == k {
                        let lead = p.layout_no_wrap(line[..x_at].to_string(), font.clone(), Color32::WHITE).size().x;
                        p.galley_with_override_text_color(pos + Vec2::new(lead, 0.0), p.layout_no_wrap(word.to_string(), font.clone(), Color32::WHITE), rgb(hl, alpha));
                    }
                    x_at += word.len() + 1;
                }
            }
        }
        words_before += line.split(' ').filter(|w| !w.is_empty()).count();
        y += full.size().y;
    }
    block
}

/// Renders a live rounded lower-third / badge card title in the viewer and
/// returns its outer card rectangle for selection and dragging.
fn draw_card_title(p: &egui::Painter, canvas: Rect, text: &str, look: &TitleLook, card: &CardStyle, local: f64, duration: f64) -> Rect {
    let (alpha, scale, lift, shown) = titles::anim_state_text(look, local, duration, text);
    let anim_p = (local / look.anim_secs.max(0.001) as f64).clamp(0.0, 1.0) as f32;
    let key = titles::key_state(look, local);
    let alpha = alpha * key.opacity;
    let base_letter = look.size * canvas.width().min(canvas.height());
    let letter = base_letter * key.zoom * scale;
    let slide_x = if look.anim == Anim::SlideLeft { -2.5 * letter * (1.0 - anim_p) } else { 0.0 };

    fonts::ensure(p.ctx(), &look.font);
    fonts::ensure(p.ctx(), &card.sub_font);
    fonts::ensure(p.ctx(), &card.badge_font);
    let title_family = fonts::family(&look.font);
    let sub_family = fonts::family(&card.sub_font);
    let badge_family = fonts::family(&card.badge_font);

    let mut left = shown;
    let mut lines = Vec::new();
    for (i, line) in text.split('\n').enumerate() {
        let (sz, fam) = if i == 0 { (letter, &title_family) } else { (letter * look.sub_size, &sub_family) };
        let font = FontId::new(sz.max(1.0), fam.clone());
        let full = p.layout_no_wrap(line.to_string(), font.clone(), Color32::WHITE);
        let n = line.chars().count().min(left);
        left -= n;
        let seen = p.layout_no_wrap(line.chars().take(n).collect(), font, Color32::WHITE);
        lines.push((full, seen));
    }

    let pad_x = letter * 0.72;
    let pad_y = letter * 0.44;
    let line_gap = letter * 0.22;
    let text_w = lines.iter().map(|l| l.0.size().x).fold(0.0, f32::max).max(letter * 2.0);
    let text_block_h: f32 = lines.iter().map(|l| l.0.size().y).sum::<f32>() + (lines.len().saturating_sub(1) as f32) * line_gap;
    let card_h = (letter * 2.95).max(text_block_h + pad_y * 2.0);

    let badge_trim = card.badge.trim();
    let has_badge = !badge_trim.is_empty();
    let badge_galley = has_badge.then(|| p.layout_no_wrap(badge_trim.to_string(), FontId::new((letter * 1.22).max(1.0), badge_family), Color32::WHITE));
    let badge_w = if let Some(bg) = &badge_galley {
        (card_h * 1.05).max(bg.size().x + letter * 0.9)
    } else {
        (letter * 0.30).max(4.0)
    };
    let card_w = badge_w + pad_x + text_w + pad_x;
    let r = (letter * card.radius.max(0.0)).min(card_h * 0.5).min(card_w * 0.5);

    let a = look.anchor.clamp(1, 9);
    let (col, row) = ((a - 1) % 3, (a - 1) / 3);
    let place = key.place(look.pos);
    let at = canvas.min + Vec2::new(place[0] * canvas.width() + slide_x, place[1] * canvas.height() - lift * letter);
    let x0 = at.x - card_w * [0.0, 0.5, 1.0][col as usize];
    let y0 = at.y - card_h * [1.0, 0.5, 0.0][row as usize];
    let card_rect = Rect::from_min_size(Pos2::new(x0, y0), Vec2::new(card_w, card_h));
    let p = p.with_clip_rect(canvas);

    if look.shadow && alpha > 0.001 {
        let k = (key.zoom * scale).max(0.01);
        let unscaled = Rect::from_min_size(Pos2::ZERO, card_rect.size() / k);
        crate::title_shadow::draw_rounded(&p, look, &[unscaled], r / k, base_letter, card_rect.min, k, base_letter * key.zoom, alpha);
    }

    p.rect_filled(card_rect, r, rgb(card.card_colour, alpha * card.card_opacity));
    let badge_rect = Rect::from_min_size(card_rect.min, Vec2::new(badge_w, card_h));
    let ru = r.min(badge_w * 0.98).round().clamp(0.0, 255.0) as u8;
    p.rect_filled(badge_rect, CornerRadius { nw: ru, sw: ru, ne: 0, se: 0 }, rgb(card.badge_colour, alpha));
    if card.border_opacity > 0.005 {
        p.rect_stroke(card_rect, r, Stroke::new((letter * 0.04).clamp(1.0, 2.5), rgb(card.border_colour, alpha * card.border_opacity)), StrokeKind::Inside);
    }
    if let Some(bg) = badge_galley {
        let bpos = badge_rect.center() - bg.size() * 0.5;
        p.galley_with_override_text_color(bpos, bg, rgb(card.badge_text, alpha));
    }
    // The tab above the card ("HONORABLE MENTION").
    let kicker = card.kicker.trim();
    if !kicker.is_empty() {
        let kg = p.layout_no_wrap(kicker.to_string(), FontId::new((letter * 0.62).max(1.0), fonts::family(&card.badge_font)), Color32::WHITE);
        let (kh, kpad, kgap) = (letter * 1.0, letter * 0.4, letter * 0.14);
        let tab = Rect::from_min_size(Pos2::new(card_rect.left(), card_rect.top() - kgap - kh), Vec2::new(kg.size().x + kpad * 2.0, kh));
        p.rect_filled(tab, (kh * 0.35).min(r), rgb(card.badge_colour, alpha));
        p.galley_with_override_text_color(Pos2::new(tab.left() + kpad, tab.center().y - kg.size().y * 0.5), kg, rgb(card.badge_text, alpha));
    }

    let mut ty = card_rect.center().y - text_block_h * 0.5;
    let tx = card_rect.left() + badge_w + pad_x;
    for (i, (full, seen)) in lines.iter().enumerate() {
        let col_rgb = if i == 0 { look.fill } else { card.sub_colour };
        if seen.size().x > 0.0 {
            p.galley_with_override_text_color(Pos2::new(tx, ty), seen.clone(), rgb(col_rgb, alpha));
        }
        ty += full.size().y + line_gap;
    }
    card_rect
}

fn short_preview_line(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() { format!("{head}…") } else { head }
}

impl App {
    pub(crate) fn add_title_at(&mut self, preset: &str, at: Time) {
        let Some((text, look)) = titles::preset(preset) else { return };
        if self.project.timeline.clips.is_empty() {
            self.status = "Put a clip on the timeline first; titles sit on top of it.".into();
            return;
        }
        let more = titles::preset_companions(preset);
        if let Some(id) = self.edit("Added title", |t| {
            let id = t.add_title(at, Time::from_secs(DEFAULT_SECS), text, look)?;
            for (text, look) in more {
                t.add_title(at, Time::from_secs(DEFAULT_SECS), text, look)?;
            }
            Ok(id)
        }) {
            self.ti.selected = Some(id);
            self.ti.focus_text = true;
            self.selected = None;
            self.t.selected = None;
        }
    }

    pub(crate) fn delete_selected_title(&mut self) -> bool {
        let Some(id) = self.ti.selected.take() else { return false };
        self.edit("Deleted title", |t| t.remove_title(id).map(|_| ()));
        true
    }

    /// A small change to the selected title, without its own undo step: the
    /// whole run of changes becomes one step when it ends.
    fn tweak(&mut self, id: TitleId, f: impl FnOnce(&mut retrocut_core::Title)) {
        if self.ti.before.is_none() {
            self.ti.before = Some(self.project.timeline.clone());
        }
        if self.project.timeline.update_title(id, f).is_ok() {
            self.rev += 1;
            self.dirty = true;
        }
    }

    /// Once per frame: close a run of tweaks once nothing is being typed or dragged.
    pub(crate) fn settle_title_edits(&mut self, ctx: &egui::Context) {
        if self.ti.before.is_some() && !ctx.is_using_pointer() && !ctx.wants_keyboard_input() {
            let before = self.ti.before.take().unwrap();
            if before != self.project.timeline {
                self.history.record_named(before, "Changed title");
                self.status = "Changed title".into();
            }
        }
    }

    // ---- the Titles tab --------------------------------------------------

    pub(crate) fn titles_browser(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width();
        let mut add: Option<&'static str> = None;
        let mut make_card = false;
        if self.ti.rank_badge.is_empty() && self.ti.banner_title.is_empty() && self.ti.banner_sub.is_empty() {
            self.ti.rank_badge = "#10".into();
            self.ti.banner_title = "METROID DREAD".into();
            self.ti.banner_sub = "Nintendo / MercurySteam · 2021".into();
        }
        egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
            ui.set_max_width(width - 16.0);
            egui::Frame::new().fill(crate::BG2).stroke(Stroke::new(1.0_f32, crate::LINE)).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                ui.set_width((width - 34.0).max(120.0));
                ui.label(egui::RichText::new("Switch Lower-Third Card (Live Title)").color(TEXT).strong().size(12.5));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Rank").color(DIM).small());
                    ui.add(egui::TextEdit::singleline(&mut self.ti.rank_badge).desired_width(42.0).hint_text("#10"));
                    ui.label(egui::RichText::new("Title").color(DIM).small());
                    ui.add(egui::TextEdit::singleline(&mut self.ti.banner_title).desired_width((ui.available_width() - 8.0).max(60.0)).hint_text("GAME TITLE"));
                });
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Subtitle").color(DIM).small());
                    ui.add(egui::TextEdit::singleline(&mut self.ti.banner_sub).desired_width((ui.available_width() - 8.0).max(60.0)).hint_text("Nintendo / Studio · 2021"));
                });
                ui.add_space(4.0);
                if ui.add(egui::Button::new(egui::RichText::new("+ Add Live Card at Playhead").color(Color32::WHITE)).fill(accent()).corner_radius(4.0)).clicked() {
                    make_card = true;
                }
            });
            ui.add_space(8.0);
            ui.add(egui::Label::new(egui::RichText::new("Drag a title onto the timeline, or double-click to add it at the playhead. Then edit every card, colour and shadow property on the right.").color(DIM).small()).wrap());
            ui.add_space(6.0);
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(width - 16.0);
                // Search, then AntonCut's own titles and Resolve's in groups that fold.
                let search_id = egui::Id::new("title-search");
                let mut search: String = ui.data(|d| d.get_temp(search_id)).unwrap_or_default();
                ui.add(egui::TextEdit::singleline(&mut search).hint_text("Search titles").desired_width(f32::INFINITY));
                ui.data_mut(|d| d.insert_temp(search_id, search.clone()));
                let q = search.to_lowercase();
                let all: Vec<_> = titles::presets().into_iter().filter(|p| q.is_empty() || p.1.to_lowercase().contains(&q) || p.2.to_lowercase().contains(&q)).collect();
                let (resolve, own): (Vec<_>, Vec<_>) = all.into_iter().partition(|p| p.0.starts_with("rs_"));
                for (group, list) in [("AntonCut titles", own), ("Resolve titles", resolve)] {
                if list.is_empty() {
                    continue;
                }
                let header = egui::CollapsingHeader::new(egui::RichText::new(format!("{group}  ({})", list.len())).color(TEXT).strong())
                    .id_salt(("title-group", group))
                    .default_open(group == "AntonCut titles");
                let header = if q.is_empty() { header } else { header.open(Some(true)) };
                header.show(ui, |ui| {
                let cols = (((ui.available_width() + 8.0) / 138.0).floor() as usize).max(1);
                for row in list.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                        for (id, name, text, look) in row {
                            let drag_id = egui::Id::new(("title-tile", id));
                            let tile = ui.dnd_drag_source(drag_id, TitleDrag(id), |ui| {
                                let (rect, resp) = ui.allocate_exact_size(Vec2::new(130.0, 92.0), Sense::click_and_drag());
                                let p = ui.painter();
                                let thumb = Rect::from_min_size(rect.min, Vec2::new(130.0, 73.0));
                                p.rect_filled(thumb, 4.0, Color32::from_rgb(34, 38, 52));
                                // Hovered, the tile plays the title's animation on a loop.
                                let now = ui.input(|i| i.time);
                                let key = egui::Id::new(("title-tile-hover", id));
                                let (local, len) = if resp.hovered() {
                                    let since = ui.ctx().data_mut(|d| *d.get_temp_mut_or_insert_with(key, || now));
                                    ui.ctx().request_repaint();
                                    let len = (look.anim_secs as f64 * 2.0 + 1.6).max(2.2);
                                    (((now - since) % (len + 0.4)).min(len - 0.01), len)
                                } else {
                                    ui.ctx().data_mut(|d| d.remove::<f64>(key));
                                    (30.0, 60.0)
                                };
                                let shown_text = |t: &str| if local < 30.0 { titles::animated_text(t, look.anim, local, look.anim_secs) } else { t.to_string() };
                                if look.card.is_some() {
                                    let mut parts = text.split('\n');
                                    let l1 = short_preview_line(parts.next().unwrap_or(""), 12);
                                    let l2 = parts.next().map(|s| short_preview_line(s, 17));
                                    let preview = match l2 {
                                        Some(s) => format!("{l1}\n{s}"),
                                        None => l1,
                                    };
                                    let big = TitleLook { anchor: 5, pos: [0.5, 0.5], size: 0.115, anim: if local < 30.0 { look.anim } else { Anim::None }, ..look.clone() };
                                    draw_title(p, thumb.shrink(1.0), &shown_text(&preview), &big, local, len);
                                } else {
                                    // The look itself, at rest, enlarged so it reads on a small tile.
                                    let longest = text.split('\n').map(|l| l.chars().count()).max().unwrap_or(1).max(1) as f32;
                                    // Pixel fonts are about twice as wide per letter as normal ones.
                                    let fit = if look.font.contains("Press Start") { 1.5 } else { 2.6 };
                                    let big = TitleLook { size: (look.size * 2.6).min(0.32).min(fit / longest), ..look.clone() };
                                    draw_title(p, thumb.shrink(1.0), &shown_text(text), &big, local, len);
                                }
                                let edge = if resp.hovered() { Stroke::new(1.5_f32, accent()) } else { Stroke::new(1.0_f32, Color32::from_gray(70)) };
                                p.rect_stroke(thumb, 4.0, edge, StrokeKind::Inside);
                                p.with_clip_rect(rect).text(Pos2::new(rect.left() + 1.0, thumb.bottom() + 4.0), Align2::LEFT_TOP, *name, FontId::proportional(10.5), TEXT);
                                resp
                            });
                            if tile.inner.double_clicked() {
                                add = Some(id);
                            }
                            tile.response.on_hover_text(format!("{name}\nDrag onto the timeline, or double-click to add at playhead"));
                        }
                    });
                    ui.add_space(2.0);
                }
                });
                }
            });
        });
        if let Some(id) = add {
            self.add_title_at(id, self.playhead);
        }
        if make_card {
            self.add_switch_card_at_playhead();
        }
    }

    pub(crate) fn add_switch_card_at_playhead(&mut self) {
        if self.project.timeline.clips.is_empty() {
            self.status = "Put a clip on the timeline first; titles sit on top of it.".into();
            return;
        }
        let Some((_, mut look)) = titles::preset("switch_rank_card") else { return };
        let rank = self.ti.rank_badge.trim().to_string();
        let title_raw = self.ti.banner_title.trim();
        let title = if title_raw.is_empty() { "METROID DREAD" } else { title_raw };
        let sub = self.ti.banner_sub.trim();
        let body = if sub.is_empty() { title.to_string() } else { format!("{title}\n{sub}") };
        if let Some(card) = &mut look.card {
            card.badge = rank;
        }
        let at = self.playhead;
        if let Some(id) = self.edit(&format!("Added card \"{title}\""), |t| {
            let id = t.add_title(at, Time::from_secs(5.0), &body, look)?;
            t.update_title(id, |x| x.lane = Some(1))?;
            Ok(id)
        }) {
            self.ti.selected = Some(id);
            self.ti.focus_text = false;
            self.selected = None;
            self.t.selected = None;
            self.av.selected = None;
        }
    }

    // ---- the timeline row ------------------------------------------------

    /// Packs overlapping titles into stacked sub-rows (row 0 = T1, 1 = T2...),
    /// respecting any explicit `Title::lane` set by dragging or tools.
    /// Returns `(total_rows, [(title_id, row_index)])`.
    pub(crate) fn title_lane_layout(&self) -> (usize, Vec<(TitleId, usize)>) {
        let tl = &self.project.timeline;
        let mut spans_by_row: Vec<Vec<(Time, Time)>> = Vec::new();
        let mut placed = Vec::with_capacity(tl.titles.len());
        let mut titles: Vec<_> = tl.titles.iter()
            .filter_map(|title| tl.title_start(title).map(|start| (start, title)))
            .collect();
        titles.sort_by_key(|(start, _)| *start);
        for &(start, t) in titles.iter().filter(|(_, t)| t.lane.is_some()) {
            let row = t.lane.unwrap_or(1).saturating_sub(1);
            if spans_by_row.len() <= row {
                spans_by_row.resize_with(row + 1, Vec::new);
            }
            spans_by_row[row].push((start, start + t.duration));
            placed.push((t.id, row));
        }
        for &(start, t) in titles.iter().filter(|(_, t)| t.lane.is_none()) {
            let end = start + t.duration;
            let row = if let Some(idx) = spans_by_row.iter().position(|spans| {
                spans.iter().all(|&(s, e)| e <= start || end <= s)
            }) {
                spans_by_row[idx].push((start, end));
                idx
            } else {
                spans_by_row.push(vec![(start, end)]);
                spans_by_row.len() - 1
            };
            placed.push((t.id, row));
        }
        // Layers added from the + menu show as empty rows even before a title is placed on them.
        (spans_by_row.len().max(1 + self.tracks.extra_title as usize), placed)
    }

    fn title_lane_colour(&self, key: &str) -> Color32 {
        self.project.track_style(key).colour
            .map(|[r, g, b]| Color32::from_rgb(r, g, b))
            .unwrap_or(CLIP_TITLE)
    }

    pub(crate) fn title_lane_badge(&mut self, ui: &mut egui::Ui, painter: &egui::Painter, badge: Rect, lane: usize) {
        let key = format!("T{}", lane + 1);
        let response = ui.interact(badge, ui.id().with(("title-lane-colour", lane)), Sense::click())
            .on_hover_text("Change title lane colour");
        let opacity = if response.hovered() { 0.85 } else { 0.6 };
        painter.rect_filled(badge, 3.0, self.title_lane_colour(&key).linear_multiply(opacity));
        painter.text(badge.center(), Align2::CENTER_CENTER, &key, FontId::proportional(9.5), Color32::WHITE);

        let popup = response.id.with("palette");
        if response.clicked() {
            ui.memory_mut(|memory| memory.toggle_popup(popup));
        }
        let current = self.project.track_style(&key).colour;
        egui::popup::popup_below_widget(ui, popup, &response, egui::PopupCloseBehavior::CloseOnClick, |ui| {
            if let Some(colour) = crate::sublayers::track_colour_picker(ui, current) {
                self.project.set_track_style(&key, |style| style.colour = colour);
                self.dirty = true;
            }
        });
    }

    /// Titles in their row(s) above the tracks. Overlapping titles stack onto
    /// extra rows automatically so multiple title layers stay visible.
    pub(crate) fn paint_title_row(&self, p: &egui::Painter, row: Rect, x_of: impl Fn(Time) -> f32, click: Option<Pos2>, rects: &mut Vec<(TitleId, Rect)>) -> Option<TitleId> {
        p.rect_filled(row, 0.0, Color32::from_rgb(22, 20, 26));
        let edge = Stroke::new(1.0_f32, Color32::from_rgb(38, 38, 43));
        p.line_segment([row.left_top(), row.right_top()], edge);
        let tl = &self.project.timeline;
        let (rows, placed) = self.title_lane_layout();
        let lane_h = (row.height() / rows.max(1) as f32).max(16.0);
        for lane_i in 1..rows {
            let y = row.top() + lane_i as f32 * lane_h;
            p.line_segment([Pos2::new(row.left(), y), Pos2::new(row.right(), y)], edge);
        }
        p.line_segment([row.left_bottom(), row.right_bottom()], edge);
        let mut hit = None;
        for (t, lane) in tl.titles.iter().filter_map(|t| {
            let lane = placed.iter().find(|(id, _)| *id == t.id)?.1;
            Some((t, lane))
        }) {
            let Some(start) = tl.title_start(t) else { continue };
            let top = row.top() + lane as f32 * lane_h;
            let x0 = x_of(start);
            let x1 = x_of(start + t.duration);
            let r = Rect::from_min_max(
                Pos2::new(x0 + 1.0, top + 3.0),
                Pos2::new((x1 - 1.0).max(x0 + 5.0), top + lane_h - 3.0),
            );
            rects.push((t.id, r));
            let on = self.ti.selected == Some(t.id) || self.tracks.multi.contains(&t.id);
            let linked = !tl.link_peers(t.id).is_empty();
            let track = crate::tracks::Track::Title(lane as i32 + 1);
            let hidden = self.track_hidden(track);
            let locked = self.track_locked(track);
            let colour = self.title_lane_colour(&format!("T{}", lane + 1));
            let alpha = if hidden { 0.35 } else if on { 1.0 } else { 0.8 };
            p.rect_filled(r, 4.0, colour.linear_multiply(alpha));
            p.rect_stroke(r, 4.0, if on { Stroke::new(2.0_f32, accent()) } else { Stroke::new(1.0_f32, Color32::from_black_alpha(180)) }, StrokeKind::Inside);
            if locked {
                crate::sublayers::paint_locked(&p, r.shrink2(Vec2::new(0.5, 2.0)));
            }
            let prefix = if t.is_caption { "CC  " } else if linked { "🔗 T  " } else { "T  " };
            let label = format!("{prefix}{}", t.text.replace('\n', " / "));
            p.with_clip_rect(r.shrink2(Vec2::new(4.0, 0.0))).text(r.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, label, FontId::proportional(10.5), Color32::WHITE);
            if !locked && click.is_some_and(|pos| r.contains(pos)) {
                hit = Some(t.id);
            }
        }
        hit
    }

    pub(crate) fn select_title(&mut self, id: TitleId, double: bool) {
        self.ti.selected = Some(id);
        self.selected = None;
        self.t.selected = None;
        self.av.selected = None;
        if double {
            self.ti.focus_text = true;
        }
    }

    // ---- the viewer --------------------------------------------------------

    /// Draw titles for the frame currently displayed in the viewer.
    /// The selected one can be dragged to move it.
    pub(crate) fn titles_on_canvas(&mut self, ui: &mut egui::Ui, canvas: Rect) {
        let Some(t) = self.viewer_frame_time else { return };
        let tl = &self.project.timeline;
        let showing: Vec<(TitleId, f64, f64)> = tl
            .titles
            .iter()
            .filter_map(|x| {
                if x.is_caption && !self.project.captions.show { return None; }
                if self.title_hidden(x.id) { return None; }
                let start = tl.title_start(x)?;
                (t >= start && t < start + x.duration).then(|| (x.id, (t - start).secs(), x.duration.secs()))
            })
            .collect();
        let p = ui.painter().clone();
        let mut picked = None;
        for (id, local, len) in showing {
            let Some(title) = self.project.timeline.title(id).cloned() else { continue };
            // While moving it, show it fully in.
            let local = if self.ti.drag_from.is_some() && self.ti.selected == Some(id) { len / 2.0 } else { local };
            let display_text = titles::animated_text(&title.text, title.look.anim, local, title.look.anim_secs);
            let block = draw_title(&p, canvas, &display_text, &title.look, local, len);
            let resp = ui.interact(block.expand(6.0), ui.id().with(("title-on-canvas", id)), Sense::click_and_drag());
            if resp.double_clicked() {
                self.ti.inline = Some(id);
                picked = Some(id);
            }
            if self.ti.inline == Some(id) {
                // Type over the title; Enter or a click elsewhere keeps it, Esc too (undo with Ctrl+Z).
                let mut text = title.text.clone();
                let rows = text.lines().count().max(1);
                let area = egui::Area::new(ui.id().with(("title-inline", id)))
                    .order(egui::Order::Foreground)
                    .fixed_pos(block.left_top() - Vec2::new(6.0, 6.0))
                    .show(ui.ctx(), |ui| {
                        egui::Frame::new().fill(Color32::from_black_alpha(200)).stroke(Stroke::new(1.5_f32, accent())).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
                            let edit = ui.add(
                                egui::TextEdit::multiline(&mut text)
                                    .desired_width(block.width().max(180.0))
                                    .desired_rows(rows)
                                    .font(egui::FontId::proportional(16.0)),
                            );
                            edit.request_focus();
                            ui.label(egui::RichText::new("Enter to finish · Shift+Enter for a new line").small().color(DIM));
                            edit
                        })
                    });
                let _ = area.inner.inner;
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
                if enter {
                    // The newline the Enter key typed is not wanted.
                    text = text.trim_end_matches('\n').to_string();
                }
                if text != title.text {
                    self.tweak(id, |x| x.text = text.clone());
                }
                let clicked_away = ui.input(|i| i.pointer.any_pressed()) && !area.response.hovered() && !resp.hovered();
                if enter || ui.input(|i| i.key_pressed(egui::Key::Escape)) || clicked_away {
                    self.ti.inline = None;
                    self.status = "Title text changed.".into();
                }
                continue;
            }
            if self.ti.selected == Some(id) {
                p.rect_stroke(block.expand(6.0), 3.0, Stroke::new(1.5_f32, accent()), StrokeKind::Outside);
                if resp.drag_started() {
                    self.ti.drag_from = Some(title.look.pos);
                }
                if resp.dragged() {
                    let d = resp.drag_delta();
                    let (dx, dy) = (d.x / canvas.width(), d.y / canvas.height());
                    self.tweak(id, |x| x.look.pos = [(x.look.pos[0] + dx).clamp(0.0, 1.0), (x.look.pos[1] + dy).clamp(0.0, 1.0)]);
                }
                if resp.drag_stopped() {
                    self.ti.drag_from = None;
                }
                resp.on_hover_cursor(egui::CursorIcon::Move);
            } else if resp.clicked() {
                picked = Some(id);
            }
        }
        if let Some(id) = picked {
            self.select_title(id, false);
        }
    }

    // ---- the inspector ----------------------------------------------------

    /// The selected title as folding sections, for the Inspector's Text tab.
    pub(crate) fn title_sections(&mut self, ui: &mut egui::Ui, id: TitleId) {
        if ui.ctx().data_mut(|d| d.remove_temp::<bool>(egui::Id::new("number-rank-cards"))).unwrap_or(false) {
            self.number_rank_cards();
        }
        let Some(title) = self.project.timeline.title(id).cloned() else {
            self.ti.selected = None;
            return;
        };
        let mut look = title.look.clone();
        for (i, part) in TitlePart::ALL.into_iter().enumerate() {
            let open = crate::inspector_ui::starts_open(false, i);
            let differs = part.differs(&look);
            let reset = crate::inspector_ui::section(ui, "inspector-text", part.title(), open, differs, |ui| match part {
                TitlePart::Text => self.title_text(ui, id, &title),
                TitlePart::Style => title_style(ui, &mut look, title.text.contains('\n')),
                TitlePart::Position => title_position(ui, &mut look),
                TitlePart::Animation => title_animation(ui, &mut look),
            });
            if reset {
                part.reset(&mut look);
            }
        }
        if look != title.look {
            self.tweak(id, |t| t.look = look.clone());
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Start at playhead").clicked() {
                let at = self.playhead;
                self.edit("Moved title", |t| t.move_title(id, at));
            }
            if ui.button("Delete").clicked() {
                self.delete_selected_title();
            }
        });
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Tip: drag the title in the viewer to place it exactly.").color(DIM).small());
    }

    /// The words and how long the title stays up.
    fn title_text(&mut self, ui: &mut egui::Ui, id: TitleId, title: &retrocut_core::Title) {
        let mut text = title.text.clone();
        let hint = if title.look.card.is_some() {
            "Line 1: card title. Enter for Line 2: subtitle (e.g. Nintendo · 2021)."
        } else {
            "Type your title. Enter makes a smaller second line."
        };
        let edit = ui.add(egui::TextEdit::multiline(&mut text).desired_rows(3).desired_width(f32::INFINITY).hint_text(hint));
        if std::mem::take(&mut self.ti.focus_text) {
            edit.request_focus();
        }
        if edit.changed() {
            self.tweak(id, |t| t.text = text.clone());
        }
        crate::theme::prop_row(ui, "Length", true, |ui| {
            let mut secs = title.duration.secs() as f32;
            if ui.add(egui::Slider::new(&mut secs, 0.5..=30.0).suffix(" s").max_decimals(1)).changed() {
                self.tweak(id, |t| t.duration = Time::from_secs(secs as f64));
            }
        });
        let (rows, _) = self.title_lane_layout();
        let cur_lane = self.title_lane(id).unwrap_or(0).max(0) as usize + 1;
        let max_lane = rows.max(cur_lane) + 1;
        crate::theme::prop_row(ui, "Layer", title.lane.is_some(), |ui| {
            let mut lane = cur_lane;
            egui::ComboBox::from_id_salt("title-layer-row").selected_text(format!("T{lane}")).width(72.0).show_ui(ui, |ui| {
                for l in 1..=max_lane {
                    let label = if l > rows { format!("T{l} (new)") } else { format!("T{l}") };
                    ui.selectable_value(&mut lane, l, label);
                }
            });
            if lane != cur_lane {
                self.tweak(id, |t| t.lane = Some(lane));
            }
            if ui.small_button("+ Layer").on_hover_text("Add another title layer row").clicked() {
                self.add_title_layer();
            }
        });
    }
}

/// The parts of a title, one folding section each.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum TitlePart {
    Text,
    Style,
    Position,
    Animation,
}

impl TitlePart {
    pub(crate) const ALL: [TitlePart; 4] = [TitlePart::Text, TitlePart::Style, TitlePart::Position, TitlePart::Animation];

    pub(crate) fn title(self) -> &'static str {
        match self {
            TitlePart::Text => "Text",
            TitlePart::Style => "Style",
            TitlePart::Position => "Position",
            TitlePart::Animation => "Animation",
        }
    }

    /// Put this part of the look back to the default title look. The words
    /// have no default, so the Text part has nothing to reset.
    pub(crate) fn reset(self, l: &mut TitleLook) {
        let d = TitleLook::default();
        match self {
            TitlePart::Text => {}
            TitlePart::Style => {
                (l.font, l.size, l.sub_size) = (d.font, d.size, d.sub_size);
                (l.fill, l.outline, l.outline_size, l.shadow, l.boxed) = (d.fill, d.outline, d.outline_size, d.shadow, d.boxed);
                (l.shadow_size, l.shadow_dark, l.shadow_colour, l.shadow_angle, l.shadow_blur) = (d.shadow_size, d.shadow_dark, d.shadow_colour, d.shadow_angle, d.shadow_blur);
                l.card = d.card;
            }
            TitlePart::Position => (l.pos, l.anchor) = (d.pos, d.anchor),
            TitlePart::Animation => (l.anim, l.anim_secs, l.fade_out) = (d.anim, d.anim_secs, d.fade_out),
        }
    }

    /// Whether this part differs from the default look; `None` for a part
    /// with nothing to reset.
    pub(crate) fn differs(self, l: &TitleLook) -> Option<bool> {
        if self == TitlePart::Text {
            return None;
        }
        let mut d = l.clone();
        self.reset(&mut d);
        Some(d != *l)
    }
}

fn font_picker_row(ui: &mut egui::Ui, label: &str, salt: &str, selected: &mut String) {
    crate::theme::prop_row(ui, label, true, |ui| {
        egui::ComboBox::from_id_salt(salt).selected_text(selected.as_str()).width(ui.available_width() - 8.0).height(300.0).show_ui(ui, |ui| {
            for f in fonts::list() {
                // Your own fonts are listed by name only (hundreds of files
                // aren't loaded just to show the list).
                let text = if fonts::is_user_font(f) {
                    egui::RichText::new(f.name).size(15.0)
                } else {
                    egui::RichText::new(f.name).family(egui::FontFamily::Name(f.family.clone().into())).size(15.0)
                };
                if ui.selectable_label(*selected == f.name, text).clicked() {
                    *selected = f.name.to_string();
                }
            }
        });
    });
}

fn title_style(ui: &mut egui::Ui, look: &mut TitleLook, two_lines: bool) {
    let all_presets = titles::presets();
    let current_idx = all_presets.iter().position(|(_, _, _, p)| p == look);
    let current_name = current_idx.map(|i| all_presets[i].1).unwrap_or("Custom");
    let list_id = ui.make_persistent_id("title-looks-open");
    let mut open = ui.data(|d| d.get_temp::<bool>(list_id)).unwrap_or(false);
    crate::theme::prop_row(ui, "Look", true, |ui| {
        let n = all_presets.len();
        if ui.small_button("◀").on_hover_text("Previous look").clicked() && n > 0 {
            let prev = current_idx.map(|i| (i + n - 1) % n).unwrap_or(n - 1);
            *look = all_presets[prev].3.clone();
        }
        if ui.small_button("▶").on_hover_text("Next look").clicked() && n > 0 {
            let next = current_idx.map(|i| (i + 1) % n).unwrap_or(0);
            *look = all_presets[next].3.clone();
        }
        let arrow = if open { "▴" } else { "▾" };
        let btn_w = (ui.available_width() - 4.0).max(60.0);
        if ui.add_sized([btn_w, 20.0], egui::Button::new(format!("{current_name} {arrow}")))
            .on_hover_text("Open look list (stays open so you can try looks live)")
            .clicked()
        {
            open = !open;
        }
    });
    ui.data_mut(|d| d.insert_temp(list_id, open));
    if open {
        egui::Frame::new()
            .fill(crate::BG2)
            .stroke(Stroke::new(1.0_f32, crate::LINE))
            .corner_radius(4.0)
            .inner_margin(4.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("title-looks-scroll").max_height(180.0).show(ui, |ui| {
                    for (idx, (_, name, _, preset)) in all_presets.iter().enumerate() {
                        let active = current_idx == Some(idx);
                        ui.horizontal(|ui| {
                            let swatch = if let Some(c) = &preset.card {
                                c.badge_colour
                            } else if preset.boxed {
                                preset.outline
                            } else {
                                preset.fill
                            };
                            let (sr, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                            ui.painter().rect_filled(sr, 2.0, Color32::from_rgb(swatch[0], swatch[1], swatch[2]));
                            if ui.selectable_label(active, *name).clicked() {
                                *look = preset.clone();
                            }
                        });
                    }
                });
            });
    }
    font_picker_row(ui, "Font", "title-font", &mut look.font);
    crate::theme::prop_row(ui, "Size", true, |ui| {
        let mut pct = look.size * 100.0;
        if ui.add(egui::Slider::new(&mut pct, 2.0..=30.0).suffix(" %").max_decimals(1)).changed() {
            look.size = pct / 100.0;
        }
    });
    if two_lines {
        crate::theme::prop_row(ui, "Lines 2+", true, |ui| ui.add(egui::Slider::new(&mut look.sub_size, 0.2..=1.0).custom_formatter(|v, _| format!("{:.0} %", v * 100.0))));
    }
    crate::theme::prop_row(ui, "Colours", true, |ui| {
        ui.color_edit_button_srgb(&mut look.fill).on_hover_text("Text");
        if look.card.is_none() {
            ui.color_edit_button_srgb(&mut look.outline).on_hover_text(if look.boxed { "Box" } else { "Border" });
            if !look.boxed {
                let mut border = look.outline_size > 0.001;
                if ui.checkbox(&mut border, "Border").changed() {
                    look.outline_size = if border { 0.08 } else { 0.0 };
                }
            }
        }
        if ui.checkbox(&mut look.boxed, "Box").changed() && look.boxed {
            look.card = None;
        }
        let mut has_card = look.card.is_some();
        if ui.checkbox(&mut has_card, "Card").changed() {
            if has_card {
                look.card = Some(CardStyle::default());
                look.boxed = false;
                look.outline_size = 0.0;
            } else {
                look.card = None;
            }
        }
        ui.checkbox(&mut look.shadow, "Shadow");
    });
    if let Some(card) = &mut look.card {
        crate::theme::prop_row(ui, "Badge", true, |ui| {
            ui.add(egui::TextEdit::singleline(&mut card.badge).desired_width(58.0).hint_text("#10 / HM"));
            ui.color_edit_button_srgb(&mut card.badge_colour).on_hover_text("Badge fill colour");
            ui.color_edit_button_srgb(&mut card.badge_text).on_hover_text("Badge text colour");
            ui.add(egui::TextEdit::singleline(&mut card.kicker).desired_width(120.0).hint_text("Tab above (optional)"));
            if ui
                .small_button("Number all")
                .on_hover_text("Number every card on the timeline in order: #10 down to #1 (HM cards keep HM)")
                .clicked()
            {
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("number-rank-cards"), true));
            }
        });
        font_picker_row(ui, "Badge font", "title-badge-font", &mut card.badge_font);
        font_picker_row(ui, "Subtitle font", "title-sub-font", &mut card.sub_font);
        crate::theme::prop_row(ui, "Card", true, |ui| {
            ui.color_edit_button_srgb(&mut card.card_colour).on_hover_text("Card background");
            ui.color_edit_button_srgb(&mut card.sub_colour).on_hover_text("Subtitle text");
            ui.color_edit_button_srgb(&mut card.border_colour).on_hover_text("Border colour");
        });
        crate::theme::prop_row(ui, "Card opacity", true, |ui| {
            ui.add(egui::Slider::new(&mut card.card_opacity, 0.0..=1.0).custom_formatter(|v, _| format!("{:.0} %", v * 100.0)))
        });
        crate::theme::prop_row(ui, "Border opacity", true, |ui| {
            ui.add(egui::Slider::new(&mut card.border_opacity, 0.0..=1.0).custom_formatter(|v, _| format!("{:.0} %", v * 100.0)))
        });
        crate::theme::prop_row(ui, "Corners", true, |ui| {
            ui.add(egui::Slider::new(&mut card.radius, 0.0..=1.0).custom_formatter(|v, _| format!("{:.0} %", v * 100.0)))
        });
    }
    if look.shadow {
        crate::theme::prop_row(ui, "Shadow colour", true, |ui| ui.color_edit_button_srgb(&mut look.shadow_colour));
        crate::theme::prop_row(ui, "Distance", true, |ui| ui.add(egui::Slider::new(&mut look.shadow_size, 0.0..=4.0).custom_formatter(|v, _| format!("{:.0} %", v * 100.0))).on_hover_text("How far the shadow falls"));
        crate::theme::prop_row(ui, "Angle", true, |ui| ui.add(egui::Slider::new(&mut look.shadow_angle, 0.0..=360.0).suffix("°").step_by(1.0)).on_hover_text("Which way it falls: 0° right, 90° down, 180° left, 270° up"));
        crate::theme::prop_row(ui, "Softness", true, |ui| {
            const MAX: f32 = titles::SHADOW_BLUR_MAX;
            ui.add(egui::Slider::new(&mut look.shadow_blur, 0.0..=MAX).custom_formatter(|v, _| format!("{:.0} %", v / MAX as f64 * 100.0))).on_hover_text("0 % is a sharp shadow; higher is softer. With distance 0 it is a glow round the letters")
        });
        crate::theme::prop_row(ui, "Opacity", true, |ui| ui.add(egui::Slider::new(&mut look.shadow_dark, 0.0..=1.0).custom_formatter(|v, _| format!("{:.0} %", v * 100.0))).on_hover_text("How strong the shadow is; its colour stays the same"));
    }
    let size_label = if look.card.is_some() {
        None
    } else if look.boxed {
        Some("Box padding")
    } else if look.outline_size > 0.001 {
        Some("Border")
    } else {
        None
    };
    if let Some(name) = size_label {
        crate::theme::prop_row(ui, name, true, |ui| ui.add(egui::Slider::new(&mut look.outline_size, 0.0..=0.6).custom_formatter(|v, _| format!("{:.0} %", v * 100.0))));
    }
}

fn title_position(ui: &mut egui::Ui, look: &mut TitleLook) {
    crate::theme::prop_row(ui, "Place", true, |ui| {
        egui::Grid::new("title-place").spacing([3.0, 3.0]).show(ui, |ui| {
            for (k, (anchor, x, y)) in PLACES.iter().enumerate() {
                let on = look.anchor == *anchor && (look.pos[0] - x).abs() < 0.01 && (look.pos[1] - y).abs() < 0.01;
                let (r, resp) = ui.allocate_exact_size(Vec2::new(22.0, 14.0), Sense::click());
                ui.painter().rect_filled(r, 2.0, if on { accent() } else if resp.hovered() { Color32::from_gray(90) } else { Color32::from_gray(55) });
                if resp.on_hover_text("Move the title here (or drag it in the viewer)").clicked() {
                    (look.anchor, look.pos) = (*anchor, [*x, *y]);
                }
                if k % 3 == 2 {
                    ui.end_row();
                }
            }
        });
    });
}

fn title_animation(ui: &mut egui::Ui, look: &mut TitleLook) {
    crate::theme::prop_row(ui, "Animate in", true, |ui| {
        egui::ComboBox::from_id_salt("title-anim").selected_text(look.anim.name()).width(100.0).show_ui(ui, |ui| {
            for a in Anim::ALL {
                ui.selectable_value(&mut look.anim, a, a.name());
            }
        });
        crate::theme::wide_drag(ui, egui::DragValue::new(&mut look.anim_secs).range(0.05..=3.0).speed(0.02).suffix(" s"));
    });
    // Impact: falls or shoots in, hits, bounces and settles. Made as
    // keyframes from these settings, so changing one remakes them.
    let mut impact = look.impact;
    crate::theme::prop_row(ui, "Impact", impact.is_some(), |ui| {
        for (label, above) in [("From above", true), ("From below", false)] {
            let on = impact.is_some_and(|i| i.from_above == above);
            if ui.selectable_label(on, label).on_hover_text("Comes in fast, overshoots its place, bounces and settles. Give two titles opposite sides and they hit each other in the middle").clicked() {
                impact = if on { None } else { Some(titles::Impact { from_above: above, ..impact.unwrap_or(titles::Impact { from_above: above, travel: 0.45, secs: 0.7, bounce: 0.8 }) }) };
            }
        }
    });
    if let Some(i) = impact.as_mut() {
        crate::theme::prop_row(ui, "Distance", true, |ui| ui.add(egui::Slider::new(&mut i.travel, 0.05..=1.0).show_value(false)).on_hover_text("How far it comes from"));
        crate::theme::prop_row(ui, "Duration", true, |ui| crate::theme::wide_drag(ui, egui::DragValue::new(&mut i.secs).range(0.15..=3.0).speed(0.02).suffix(" s")));
        crate::theme::prop_row(ui, "Bounce", true, |ui| ui.add(egui::Slider::new(&mut i.bounce, 0.0..=1.0).show_value(false)).on_hover_text("None to springy"));
    }
    if impact != look.impact {
        look.keys = impact.map(|i| i.keys()).unwrap_or_default();
        if impact.is_some() {
            look.anim = Anim::None;
        }
        look.impact = impact;
    }
    crate::theme::prop_row(ui, "Fade out", look.fade_out, |ui| ui.checkbox(&mut look.fade_out, "at the end"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_look_has_no_changed_sections() {
        let l = TitleLook::default();
        assert!(TitlePart::ALL.iter().all(|p| p.differs(&l) != Some(true)));
    }

    #[test]
    fn the_text_section_has_no_reset() {
        assert_eq!(TitlePart::Text.differs(&TitleLook::default()), None);
    }

    #[test]
    fn moving_a_title_marks_only_its_position() {
        let mut l = TitleLook { pos: [0.5, 0.9], anchor: 2, ..TitleLook::default() };
        let changed: Vec<TitlePart> = TitlePart::ALL.into_iter().filter(|p| p.differs(&l) == Some(true)).collect();
        assert_eq!(changed, vec![TitlePart::Position]);
        TitlePart::Position.reset(&mut l);
        assert_eq!(l, TitleLook::default());
    }

    #[test]
    fn adding_card_marks_style_changed_and_reset_clears_it() {
        let (_, card_look) = titles::preset("switch_rank_card").unwrap();
        assert_eq!(TitlePart::Style.differs(&card_look), Some(true));
        let mut l = card_look;
        TitlePart::Style.reset(&mut l);
        assert_eq!(l.card, None);
        assert_eq!(TitlePart::Style.differs(&l), Some(false));
    }
}
