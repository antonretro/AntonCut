//! The viewer on a second screen: a window of its own that shows the same
//! picture as the viewer, to drag onto another monitor (double-click it, or
//! F11, for full screen). The timeline and everything else stay in the main
//! window.

use crate::App;
use eframe::egui::{self, Color32, Rect, Vec2};

fn on_id() -> egui::Id {
    egui::Id::new("second-screen-on")
}

/// Whether the second-screen viewer is open.
pub(crate) fn is_on(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(on_id())).unwrap_or(false)
}

pub(crate) fn set(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(on_id(), on));
}

impl App {
    /// Call once a frame: draws the second-screen viewer while it is open.
    pub(crate) fn second_screen(&mut self, ctx: &egui::Context) {
        if !is_on(ctx) {
            return;
        }
        let tex = self.texture.as_ref().map(|t| (t.id(), t.size_vec2()));
        let mut close = false;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("antoncut-second-screen"),
            egui::ViewportBuilder::default().with_title("AntonCut Viewer").with_inner_size([960.0, 540.0]).with_min_inner_size([320.0, 180.0]),
            |ctx, _class| {
                egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::BLACK)).show(ctx, |ui| {
                    let area = ui.max_rect();
                    match tex {
                        Some((id, size)) if size.x > 0.0 && size.y > 0.0 => {
                            let k = (area.width() / size.x).min(area.height() / size.y);
                            let r = Rect::from_center_size(area.center(), size * k);
                            ui.painter().image(id, r, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                        }
                        _ => {
                            ui.painter().text(area.center(), egui::Align2::CENTER_CENTER, "The picture shows here", egui::FontId::proportional(16.0), Color32::GRAY);
                        }
                    }
                    let r = ui.interact(area, ui.id().with("second-screen-area"), egui::Sense::click());
                    let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                    if r.double_clicked() || ctx.input(|i| i.key_pressed(egui::Key::F11)) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
                    }
                    if full && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                    }
                    r.on_hover_text("Drag this window to your other screen. Double-click (or F11) for full screen; Esc leaves it.");
                });
                if ctx.input(|i| i.viewport().close_requested()) {
                    close = true;
                }
            },
        );
        if close {
            set(ctx, false);
        }
        let _ = Vec2::ZERO;
    }
}
