//! Effect-strength animation controls, shared by every blendable effect.
use eframe::egui;
use retrocut_core::{effects::{self, Effect}, ClipId, Ease, Time};

pub(crate) fn controls(ui: &mut egui::Ui, id: ClipId, index: usize, effect: &mut Effect, local: Time, length: Time) -> (bool, Option<Time>) {
    let before = effect.clone();
    let mut jump = None;
    ui.push_id(("effect-animation", id, index), |ui| {
        if effects::has_amount(&effect.kind) {
            let mut amount = effect.amount_at(local) * 100.0;
            let label = if effect.is_shadow() { "Opacity" } else { "Amount" };
            crate::theme::prop_row(ui, label, !effect.keys.is_empty() || (effect.amount - Effect::new(&effect.kind).amount).abs() > 1e-3, |ui| {
                if ui.add(egui::Slider::new(&mut amount, 0.0..=100.0).suffix("%").max_decimals(0)).changed() {
                    if effect.keys.is_empty() { effect.amount = amount / 100.0; }
                    else {
                        let at = effect.keys.iter().find(|k| (k.at - local).secs().abs() <= 0.04).map_or(local, |k| k.at);
                        let ease = effect.keys.iter().rev().find(|k| k.at <= at).map_or(Ease::default(), |k| k.ease);
                        effect.set_key(at, amount / 100.0, ease);
                    }
                }
            });
        }
        if !effect.supports_keys() { return; }
        let near = effect.keys.iter().position(|k| (k.at - local).secs().abs() <= 0.04);
        ui.horizontal(|ui| {
            let prev = effect.keys.iter().rev().find(|k| k.at < local - Time::from_secs(0.04) && k.at >= Time::ZERO).map(|k| k.at);
            let next = effect.keys.iter().find(|k| k.at > local + Time::from_secs(0.04) && k.at <= length).map(|k| k.at);
            if ui.add_enabled(prev.is_some(), egui::Button::new("<").small()).on_hover_text("Previous effect keyframe").clicked() { jump = prev; }
            let button = ui.add(egui::Button::new("").small().min_size(egui::vec2(22.0, 18.0)));
            let centre = button.rect.center();
            let points = vec![centre + egui::vec2(0.0, -4.5), centre + egui::vec2(4.5, 0.0), centre + egui::vec2(0.0, 4.5), centre + egui::vec2(-4.5, 0.0)];
            let (fill, stroke_col, stroke_w) = if near.is_some() {
                (crate::accent(), egui::Color32::WHITE, 1.2_f32)
            } else {
                (egui::Color32::TRANSPARENT, crate::TEXT, 1.1_f32)
            };
            ui.painter().add(egui::Shape::convex_polygon(points, fill, egui::Stroke::new(stroke_w, stroke_col)));
            if button.on_hover_text("Add or remove a strength keyframe at the playhead").clicked() {
                if let Some(k) = near { effect.remove_key(effect.keys[k].at); }
                else {
                    let amount = effect.amount_at(local);
                    if effect.keys.is_empty() && local > Time::ZERO { effect.set_key(Time::ZERO, effect.amount, Ease::default()); }
                    effect.set_key(local, amount, Ease::default());
                }
            }
            if ui.add_enabled(next.is_some(), egui::Button::new(">").small()).on_hover_text("Next effect keyframe").clicked() { jump = next; }
            ui.label(format!("{} keys", effect.keys.iter().filter(|k| k.at >= Time::ZERO && k.at <= length).count()));
            if !effect.keys.is_empty() && ui.small_button("Clear animation").clicked() {
                effect.amount = effect.amount_at(local);
                effect.keys.clear();
            }
        });
        if let Some(k) = effect.keys.iter().position(|k| (k.at - local).secs().abs() <= 0.04) {
            let mut ease = effect.keys[k].ease;
            egui::ComboBox::from_id_salt("ease").selected_text(ease.name()).show_ui(ui, |ui| {
                for (value, name) in Ease::PRESETS { ui.selectable_value(&mut ease, value, name); }
                if ui.selectable_label(matches!(ease, Ease::Bezier(_)), "Custom curve").clicked() { ease = Ease::Bezier(ease.points()); }
            });
            if let Ease::Bezier(mut points) = ease {
                ui.horizontal(|ui| {
                    for (n, value) in points.iter_mut().enumerate() {
                        ui.add(egui::DragValue::new(value).speed(0.01).range(0.0..=1.0).prefix(["x1 ", "y1 ", "x2 ", "y2 "][n]));
                    }
                });
                ease = Ease::Bezier(points);
            }
            effect.keys[k].ease = ease;
        }
    });
    (*effect != before, jump)
}

impl crate::App {
    pub(crate) fn effect_keyframe_menu(&mut self, ui: &mut egui::Ui, clip: ClipId, index: usize, at: Time) -> bool {
        let Some(mut effect) = self.project.timeline.effects(clip).and_then(|fx| fx.get(index)).cloned() else { return false };
        let Some(key) = effect.keys.iter().find(|k| k.at == at).copied() else { return false };
        ui.label(format!("{} · {:.0}%",effect.name(),key.amount*100.0));
        let locked = self.clip_locked(clip);
        let mut changed = false;
        for (ease,name) in Ease::PRESETS {
            if ui.add_enabled(!locked,egui::SelectableLabel::new(key.ease == ease,name)).clicked() { effect.set_key(at,key.amount,ease); changed = true; }
        }
        if ui.button("Go to keyframe").clicked() {
            if let Some((start,_)) = self.clip_span(clip) { self.seek(start+at); }
            return true;
        }
        if ui.add_enabled(!locked,egui::Button::new("Delete keyframe")).clicked() { effect.remove_key(at); changed = true; }
        if ui.add_enabled(!locked,egui::Button::new("Clear effect animation")).clicked() { effect.amount = effect.amount_at(at); effect.keys.clear(); changed = true; }
        if changed {
            self.edit("Changed effect keyframe", |timeline| {
                let fx = timeline.effects_mut(clip).ok_or(retrocut_core::EditError::NoSuchClip(clip))?;
                let slot = fx.get_mut(index).ok_or(retrocut_core::EditError::NothingThere)?;
                *slot = effect;
                Ok(())
            });
        }
        changed
    }
}
