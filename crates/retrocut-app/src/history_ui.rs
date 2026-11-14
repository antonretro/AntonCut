//! Edit ▸ History…: every undo step by name, with where you are now
//! highlighted. Clicking a step undoes or redoes everything up to it.

use crate::{App, accent, DIM, TEXT};
use eframe::egui::{self, Color32, Sense, Vec2};

/// The name shown for a step that was recorded without one.
fn shown(name: &str) -> &str {
    if name.is_empty() { "Change" } else { name }
}

impl App {
    /// Undo or redo until `done` steps are done (0 is the project as opened).
    pub(crate) fn history_go_to(&mut self, done: usize) {
        self.stop_playback();
        let moved = self.history.go_to(&mut self.project.timeline, done);
        if moved > 0 {
            self.rev += 1;
            self.dirty = true;
            self.selected = None;
            self.status = format!("Went back to: {}", self.history.names().get(done.wrapping_sub(1)).map_or("the start", |n| shown(n)));
        }
    }

    pub(crate) fn history_window(&mut self, ctx: &egui::Context) {
        if !self.history_open {
            return;
        }
        let mut open = true;
        let mut jump = None;
        egui::Window::new("History").open(&mut open).collapsible(false).resizable(true).default_width(300.0).default_pos(ctx.screen_rect().right_top() + Vec2::new(-330.0, 60.0)).show(ctx, |ui| {
            let names = self.history.names();
            let at = self.history.position();
            ui.label(egui::RichText::new("Click a step to go back (or forward) to it.").color(DIM));
            ui.add_space(4.0);
            egui::ScrollArea::vertical().max_height(380.0).auto_shrink([false, true]).stick_to_bottom(true).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                // Row 0 is the project before any of these steps.
                for row in 0..=names.len() {
                    let label = if row == 0 { "Opened" } else { shown(names[row - 1]) };
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::click());
                    let p = ui.painter();
                    let here = row == at;
                    // Steps past where you are can be redone; they're dimmed.
                    let undone = row > at;
                    if here {
                        p.rect_filled(rect, crate::theme::RADIUS_SMALL, accent().linear_multiply(0.32));
                    } else if resp.hovered() {
                        p.rect_filled(rect, crate::theme::RADIUS_SMALL, crate::theme::HOVER);
                    }
                    let colour = if here { Color32::WHITE } else if undone { DIM } else { TEXT };
                    p.text(rect.left_center() + Vec2::new(8.0, 0.0), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(crate::theme::FONT_BODY), colour);
                    if here {
                        p.text(rect.right_center() - Vec2::new(8.0, 0.0), egui::Align2::RIGHT_CENTER, "now", egui::FontId::proportional(crate::theme::FONT_SMALL), Color32::WHITE);
                    }
                    if resp.clicked() && !here {
                        jump = Some(row);
                    }
                }
            });
        });
        self.history_open = open;
        if let Some(done) = jump {
            self.history_go_to(done);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_without_a_name_still_read_as_something() {
        assert_eq!(shown(""), "Change");
        assert_eq!(shown("Split at playhead"), "Split at playhead");
    }
}
