//! Sound level meters: a small stereo bar next to the playback buttons (and
//! on the Sound page), so a too-loud or too-quiet mix shows while it plays.
//!
//! The sound card callback keeps the loudest sample it played (see
//! `Player::take_peaks`); here that is turned into a falling bar with a
//! peak mark that holds for a moment, green, then yellow from -6 dBFS and
//! red from -1 dBFS.

use eframe::egui::{self, Color32, Rect, Stroke, Vec2};

/// The quietest level drawn; the bar's left end.
const FLOOR_DB: f32 = -48.0;
/// How fast the bar falls back, in dB a second.
const FALL_DB: f32 = 24.0;
/// How long the peak mark stays before falling.
const HOLD_SECS: f64 = 1.5;
const YELLOW_DB: f32 = -6.0;
const RED_DB: f32 = -1.0;

pub(crate) const GREEN: Color32 = Color32::from_rgb(80, 200, 110);
pub(crate) const YELLOW: Color32 = Color32::from_rgb(235, 200, 70);
pub(crate) const RED: Color32 = Color32::from_rgb(235, 72, 64);

/// A sample level (0.0 to 1.0) in dBFS, with silence at the floor.
pub(crate) fn dbfs(level: f32) -> f32 {
    if level <= 0.0 { FLOOR_DB } else { (20.0 * level.log10()).max(FLOOR_DB) }
}

/// The colour for a level in dBFS.
pub(crate) fn zone(db: f32) -> Color32 {
    if db >= RED_DB {
        RED
    } else if db >= YELLOW_DB {
        YELLOW
    } else {
        GREEN
    }
}

/// How far along the bar a level sits, 0.0 to 1.0.
pub(crate) fn fraction(db: f32) -> f32 {
    ((db - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0)
}

/// One channel: the bar and its held peak, both in dBFS.
#[derive(Clone, Copy)]
struct Channel {
    level: f32,
    hold: f32,
    held_at: f64,
}

impl Default for Channel {
    fn default() -> Self {
        Channel { level: FLOOR_DB, hold: FLOOR_DB, held_at: 0.0 }
    }
}

impl Channel {
    /// Take in a new peak (dBFS) at `now`, `dt` seconds after the last one:
    /// the bar jumps up at once and falls slowly; the mark holds, then falls.
    fn update(&mut self, peak: f32, now: f64, dt: f32) {
        self.level = peak.max(self.level - FALL_DB * dt).max(FLOOR_DB);
        if peak >= self.hold {
            self.hold = peak;
            self.held_at = now;
        } else if now - self.held_at > HOLD_SECS {
            self.hold = (self.hold - FALL_DB * dt).max(self.level);
        }
    }
}

/// Left and right meters.
#[derive(Default)]
pub struct Meter {
    ch: [Channel; 2],
    last: f64,
}

impl Meter {
    /// Take in the latest peaks (0.0 to 1.0). Call once a frame.
    pub fn update(&mut self, peaks: [f32; 2], now: f64) {
        let dt = if self.last > 0.0 { (now - self.last).clamp(0.0, 0.25) as f32 } else { 0.0 };
        self.last = now;
        for (c, p) in self.ch.iter_mut().zip(peaks) {
            c.update(dbfs(p), now, dt);
        }
    }

    /// Something is still showing, so keep drawing while it falls.
    pub fn busy(&self) -> bool {
        self.ch.iter().any(|c| c.level > FLOOR_DB || c.hold > FLOOR_DB)
    }

    /// Two thin bars, one above the other, filling `rect`.
    pub fn paint(&self, p: &egui::Painter, rect: Rect) {
        let gap = 2.0;
        let h = (rect.height() - gap) / 2.0;
        for (i, c) in self.ch.iter().enumerate() {
            let row = Rect::from_min_size(rect.min + Vec2::new(0.0, i as f32 * (h + gap)), Vec2::new(rect.width(), h));
            p.rect_filled(row, 1.0, Color32::from_rgb(16, 16, 19));
            // Green, yellow and red parts, each up to the bar's level.
            let to_x = |db: f32| row.left() + row.width() * fraction(db);
            for (from, to, colour) in [(FLOOR_DB, YELLOW_DB, GREEN), (YELLOW_DB, RED_DB, YELLOW), (RED_DB, 0.0, RED)] {
                let end = c.level.min(to);
                if end > from {
                    p.rect_filled(Rect::from_x_y_ranges(to_x(from)..=to_x(end), row.y_range()), 0.0, colour);
                }
            }
            if c.hold > FLOOR_DB {
                let x = to_x(c.hold).min(row.right() - 1.0);
                p.line_segment([egui::pos2(x + 0.5, row.top()), egui::pos2(x + 0.5, row.bottom())], Stroke::new(1.5_f32, zone(c.hold)));
            }
        }
        // Ticks at the yellow and red lines.
        for db in [YELLOW_DB, RED_DB] {
            let x = rect.left() + rect.width() * fraction(db);
            p.line_segment([egui::pos2(x, rect.top() - 1.0), egui::pos2(x, rect.top())], Stroke::new(1.0_f32, crate::DIM));
        }
    }

    /// A tall stereo meter for the mixer: L and R bars rising from the
    /// bottom, a dB scale on the left, and the held peak written on top.
    /// Measured before the playback volume, so turning the speakers down
    /// does not change it: it shows what the export will hold.
    pub fn paint_tall(&self, p: &egui::Painter, rect: Rect) {
        let scale_w = 22.0;
        let top_text = 14.0;
        let bars = Rect::from_min_max(rect.min + Vec2::new(scale_w, top_text), rect.max);
        let to_y = |db: f32| bars.bottom() - bars.height() * fraction(db);
        // The scale.
        for db in [0.0_f32, -6.0, -12.0, -24.0, -36.0, -48.0] {
            let y = to_y(db);
            p.line_segment([egui::pos2(bars.left() - 4.0, y), egui::pos2(bars.right(), y)], Stroke::new(1.0_f32, Color32::from_gray(48)));
            p.text(egui::pos2(bars.left() - 6.0, y), egui::Align2::RIGHT_CENTER, format!("{}", db as i32), egui::FontId::monospace(9.0), crate::DIM);
        }
        let gap = 4.0;
        let w = (bars.width() - gap) / 2.0;
        for (i, c) in self.ch.iter().enumerate() {
            let col = Rect::from_min_size(egui::pos2(bars.left() + i as f32 * (w + gap), bars.top()), Vec2::new(w, bars.height()));
            p.rect_filled(col, 2.0, Color32::from_rgba_unmultiplied(16, 16, 19, 220));
            for (from, to, colour) in [(FLOOR_DB, YELLOW_DB, GREEN), (YELLOW_DB, RED_DB, YELLOW), (RED_DB, 0.0, RED)] {
                let end = c.level.min(to);
                if end > from {
                    p.rect_filled(Rect::from_x_y_ranges(col.x_range(), to_y(end)..=to_y(from)), 0.0, colour);
                }
            }
            if c.hold > FLOOR_DB {
                let y = to_y(c.hold).max(col.top() + 1.0);
                p.line_segment([egui::pos2(col.left(), y), egui::pos2(col.right(), y)], Stroke::new(2.0_f32, zone(c.hold)));
            }
            p.text(egui::pos2(col.center().x, rect.bottom() + 2.0), egui::Align2::CENTER_TOP, if i == 0 { "L" } else { "R" }, egui::FontId::proportional(9.0), crate::DIM);
        }
        // The loudest of the two held peaks, written above.
        let hold = self.ch[0].hold.max(self.ch[1].hold);
        let text = if hold <= FLOOR_DB { "—".to_string() } else { format!("{hold:.1}") };
        p.text(egui::pos2(bars.center().x, rect.top()), egui::Align2::CENTER_TOP, text, egui::FontId::monospace(10.0), if hold <= FLOOR_DB { crate::DIM } else { zone(hold) });
    }

    /// The hover text: the held peaks in dBFS.
    pub fn tip(&self) -> String {
        let show = |db: f32| if db <= FLOOR_DB { "silent".to_string() } else { format!("{db:.1} dBFS") };
        format!("Sound level while playing\nPeak  L {}   R {}\nYellow from -6 dBFS, red from -1 dBFS", show(self.ch[0].hold), show(self.ch[1].hold))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_turn_into_decibels() {
        assert!((dbfs(1.0) - 0.0).abs() < 1e-4);
        assert!((dbfs(0.5) + 6.02).abs() < 0.01);
        assert_eq!(dbfs(0.0), FLOOR_DB);
        assert_eq!(dbfs(1e-9), FLOOR_DB);
    }

    #[test]
    fn colours_change_at_minus_six_and_minus_one() {
        assert_eq!(zone(-20.0), GREEN);
        assert_eq!(zone(-6.0), YELLOW);
        assert_eq!(zone(-3.0), YELLOW);
        assert_eq!(zone(-1.0), RED);
        assert_eq!(zone(0.0), RED);
    }

    #[test]
    fn the_bar_jumps_up_and_falls_slowly() {
        let mut m = Meter::default();
        m.update([1.0, 0.5], 1.0);
        assert!((m.ch[0].level - 0.0).abs() < 1e-3);
        m.update([0.0, 0.0], 1.1);
        // 0.1 s at 24 dB a second.
        assert!((m.ch[0].level + 2.4).abs() < 1e-3);
    }

    #[test]
    fn the_peak_mark_holds_then_falls() {
        let mut m = Meter::default();
        m.update([1.0, 1.0], 1.0);
        m.update([0.0, 0.0], 2.0);
        assert_eq!(m.ch[0].hold, 0.0);
        m.update([0.0, 0.0], 2.6);
        assert!(m.ch[0].hold < 0.0);
        for i in 0..200 {
            m.update([0.0, 0.0], 2.7 + i as f64 * 0.1);
        }
        assert!(!m.busy());
    }
}
