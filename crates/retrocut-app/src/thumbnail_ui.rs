//! Thumbnail maker: a frame of the video (at the playhead or any time), one
//! to three big outlined words and an optional second picture, saved as a
//! 1280×720 PNG. The window shows the real result as it is made.
//!
//! The drawing is done by ffmpeg (scale, overlay, drawtext) so the preview
//! and the saved file are the same picture. The words are measured here
//! with the font itself to size and place them.

use crate::{accent, App, BG2, DIM, TEXT};
use eframe::egui::{self, Color32, Vec2};
use retrocut_core::thumbnail::{self, Side, Thumbnail, FONTS, HEIGHT, WIDTH};
use retrocut_core::{Project, Time};
use retrocut_playback::export::{export, Encoder, ExportJob};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

/// A thumbnail font's file on this PC.
pub(crate) fn font_file(name: &str) -> Option<PathBuf> {
    let files: &[&str] = match name {
        "Gilroy Black" => &["Gilroy-Black.ttf"],
        "Arial Black" => &["ariblk.ttf"],
        "Impact" => &["impact.ttf"],
        _ => &[],
    };
    let dirs = crate::fonts::font_dirs();
    files.iter().flat_map(|f| dirs.iter().map(move |d| d.join(f))).find(|p| p.is_file())
}

/// The font to use: the one asked for, or the first offered font on the PC.
fn usable_font(name: &str) -> Result<(String, PathBuf), String> {
    std::iter::once(name)
        .chain(FONTS)
        .find_map(|n| font_file(n).map(|p| (n.to_string(), p)))
        .ok_or_else(|| "no thumbnail font found (Gilroy Black, Arial Black or Impact)".to_string())
}

/// Line widths and the font's ascent and descent, per pixel of size.
struct Metrics {
    font: ab_glyph::FontVec,
}

impl Metrics {
    fn load(path: &Path) -> Result<Metrics, String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        Ok(Metrics { font: ab_glyph::FontVec::try_from_vec(bytes).map_err(|_| "the font file could not be read".to_string())? })
    }

    fn em(&self) -> f32 {
        use ab_glyph::Font;
        self.font.units_per_em().unwrap_or(1000.0)
    }

    fn width(&self, text: &str, size: f32) -> f32 {
        use ab_glyph::Font;
        let mut w = 0.0;
        let mut prev = None;
        for c in text.chars() {
            let id = self.font.glyph_id(c);
            if let Some(p) = prev {
                w += self.font.kern_unscaled(p, id);
            }
            w += self.font.h_advance_unscaled(id);
            prev = Some(id);
        }
        w * size / self.em()
    }

    fn ascent(&self) -> f32 {
        use ab_glyph::Font;
        self.font.ascent_unscaled() / self.em()
    }

    fn descent(&self) -> f32 {
        use ab_glyph::Font;
        -self.font.descent_unscaled() / self.em()
    }
}

/// The video's frame at `at`, 1280×720, as a PNG.
pub(crate) fn base_frame(p: &Project, at: Time, titles: bool, out: &Path) -> Result<(), String> {
    let plan = retrocut_playback::plan(p);
    let t = at.min(plan.duration - plan.frame()).max(Time::ZERO);
    let one = plan.frame_at(t).ok_or("the timeline is empty")?;
    let size = (WIDTH, HEIGHT);
    let job = ExportJob {
        plan: one,
        size,
        backdrop: p.backdrop.clone(),
        captions: if titles { retrocut_core::captions::script(p, size, &crate::fonts::ass_info) } else { None },
        overlay_from: t,
        out: out.to_path_buf(),
        encoder: Encoder::X264,
    };
    export(&job, |_, _| true).map(|_| ())
}

/// Draw the words and the second picture on a frame and save the PNG.
pub(crate) fn compose(base: &Path, th: &Thumbnail, out: &Path) -> Result<(), String> {
    let (font_name, font_path) = usable_font(&th.font)?;
    let _ = font_name;
    let m = Metrics::load(&font_path)?;
    let lines = th.lines();
    let lay = thumbnail::layout(th, &lines, &|l, s| m.width(l, s), m.ascent(), m.descent());
    // ffmpeg runs in a folder of its own with the font and the words in
    // plain-named files, so no path or text needs escaping in the filter.
    let work = tempfile::tempdir().map_err(|e| e.to_string())?;
    std::fs::copy(&font_path, work.path().join("font.ttf")).map_err(|e| e.to_string())?;
    let mut cmd = retrocut_media::command("ffmpeg");
    cmd.current_dir(work.path()).args(["-hide_banner", "-loglevel", "error", "-y", "-i"]).arg(base);
    let image = th.image.as_ref().filter(|p| p.is_file());
    if let Some(img) = image {
        cmd.arg("-i").arg(img);
    }
    let mut f = format!("[0:v]scale={WIDTH}:{HEIGHT}:force_original_aspect_ratio=increase,crop={WIDTH}:{HEIGHT},setsar=1,format=rgba[v0]");
    let mut last = "v0".to_string();
    if let (Some(_), Some((x, y, w, h))) = (image, lay.image) {
        f += &format!(
            ";[1:v]scale=w={w:.0}:h={h:.0}:force_original_aspect_ratio=decrease,format=rgba[im];[{last}][im]overlay=x={x:.0}+({w:.0}-overlay_w)/2:y={y:.0}+({h:.0}-overlay_h)/2[v1]"
        );
        last = "v1".into();
    }
    let [r, g, b] = th.rgb();
    let border = (lay.size * 0.075).round().max(2.0);
    let shadow = (lay.size * 0.045).round().max(1.0);
    for (i, (line, (x, base_y))) in lines.iter().zip(&lay.lines).enumerate() {
        std::fs::write(work.path().join(format!("line{i}.txt")), line).map_err(|e| e.to_string())?;
        let next = format!("t{i}");
        f += &format!(
            ";[{last}]drawtext=fontfile=font.ttf:textfile=line{i}.txt:fontsize={:.0}:fontcolor=0x{r:02x}{g:02x}{b:02x}:borderw={border:.0}:bordercolor=black:shadowx=0:shadowy={shadow:.0}:shadowcolor=black@0.45:y_align=baseline:x={x:.0}:y={base_y:.0}[{next}]",
            lay.size
        );
        last = next;
    }
    f += &format!(";[{last}]format=rgb24[out]");
    let tmp_out = work.path().join("out.png");
    let done = cmd.args(["-filter_complex", &f, "-map", "[out]", "-frames:v", "1"]).arg(&tmp_out).output().map_err(|e| format!("ffmpeg did not start: {e}"))?;
    if !done.status.success() {
        return Err(format!("ffmpeg: {}", String::from_utf8_lossy(&done.stderr).trim()));
    }
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::copy(&tmp_out, out).map_err(|e| e.to_string())?;
    Ok(())
}

/// The whole thumbnail in one go (for the AI tool): frame, words, picture.
pub(crate) fn make(p: &Project, th: &Thumbnail, at: Time, out: &Path) -> Result<(), String> {
    let work = tempfile::tempdir().map_err(|e| e.to_string())?;
    let base = work.path().join("frame.png");
    base_frame(p, at, th.titles, &base)?;
    compose(&base, th, out)
}

/// Where a project's thumbnail is saved unless another place is picked.
pub(crate) fn default_path(project_file: Option<&Path>, name: &str) -> PathBuf {
    let dir = project_file.and_then(Path::parent).map(Path::to_path_buf).unwrap_or_else(|| dirs_pictures());
    let stem: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    dir.join(format!("{}-thumbnail.png", if stem.is_empty() { "video" } else { &stem }))
}

fn dirs_pictures() -> PathBuf {
    std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Pictures")).unwrap_or_else(std::env::temp_dir)
}

/// A PNG as an egui picture.
fn read_png(path: &Path) -> Option<egui::ColorImage> {
    let mut dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).ok()?));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let px = &buf[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => px.to_vec(),
        png::ColorType::Rgb => px.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => px.chunks_exact(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        _ => px.iter().flat_map(|&v| [v, v, v, 255]).collect(),
    };
    Some(egui::ColorImage::from_rgba_unmultiplied([info.width as usize, info.height as usize], &rgba))
}

enum Msg {
    /// A frame for this time and titles choice is ready.
    Frame(Time, bool, Result<PathBuf, String>),
    /// The finished picture for these settings.
    Done(Thumbnail, Result<egui::ColorImage, String>),
}

/// The Thumbnail window's state.
#[derive(Default)]
pub(crate) struct State {
    pub open: bool,
    /// The frame drawn on, for (time, titles).
    frame: Option<(Time, bool, PathBuf)>,
    /// Folder the frames and previews live in while the window is used.
    work: Option<tempfile::TempDir>,
    rx: Option<Receiver<Msg>>,
    /// Settings shown in the preview now.
    shown: Option<Thumbnail>,
    preview: Option<egui::TextureHandle>,
    error: Option<String>,
    /// Typed time, "1:23".
    time_text: String,
}

/// "1:23.4" or "83.4" as seconds.
fn parse_time(s: &str) -> Option<f64> {
    let mut total = 0.0;
    for part in s.trim().split(':') {
        total = total * 60.0 + part.trim().parse::<f64>().ok()?;
    }
    Some(total)
}

fn clock(t: Time) -> String {
    let s = t.secs().max(0.0);
    format!("{}:{:04.1}", (s / 60.0).floor() as u64, s % 60.0)
}

impl App {
    /// The frame time the thumbnail uses now.
    fn thumb_time(&self) -> Time {
        self.project.thumbnail.at.map(Time::from_secs).unwrap_or(self.playhead)
    }

    pub(crate) fn open_thumbnail(&mut self) {
        self.thumb.open = true;
        self.thumb.error = None;
    }

    /// Start the next piece of work if nothing is running: the frame when the
    /// time changed, then the picture when the settings changed.
    fn thumb_work(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.thumb.rx {
            let mut finished = false;
            while let Ok(msg) = rx.try_recv() {
                finished = true;
                match msg {
                    Msg::Frame(t, titles, Ok(path)) => {
                        self.thumb.frame = Some((t, titles, path));
                        self.thumb.shown = None;
                    }
                    Msg::Frame(_, _, Err(e)) | Msg::Done(_, Err(e)) => self.thumb.error = Some(e),
                    Msg::Done(th, Ok(image)) => {
                        self.thumb.preview = Some(ctx.load_texture("thumbnail-preview", image, egui::TextureOptions::LINEAR));
                        self.thumb.shown = Some(th);
                        self.thumb.error = None;
                    }
                }
            }
            if !finished {
                return;
            }
            self.thumb.rx = None;
        }
        if self.thumb.error.is_some() {
            return;
        }
        if self.project.timeline.clips.is_empty() && self.project.timeline.connected.is_empty() {
            self.thumb.error = Some("Put some video on the timeline first.".into());
            return;
        }
        let Some(work) = self.thumb.work.as_ref().map(|w| w.path().to_path_buf()).or_else(|| {
            self.thumb.work = tempfile::tempdir().ok();
            self.thumb.work.as_ref().map(|w| w.path().to_path_buf())
        }) else {
            return;
        };
        let th = self.project.thumbnail.clone();
        let at = self.thumb_time();
        let (tx, rx) = channel();
        let ctx2 = ctx.clone();
        match &self.thumb.frame {
            Some((t, titles, _)) if *t == at && *titles == th.titles => {
                if self.thumb.shown.as_ref() == Some(&th) {
                    return;
                }
                let base = self.thumb.frame.as_ref().map(|f| f.2.clone()).unwrap_or_default();
                std::thread::spawn(move || {
                    let out = work.join("preview.png");
                    let r = compose(&base, &th, &out).and_then(|_| read_png(&out).ok_or_else(|| "the picture could not be read".into()));
                    tx.send(Msg::Done(th, r)).ok();
                    ctx2.request_repaint();
                });
            }
            _ => {
                let p = self.project.clone();
                std::thread::spawn(move || {
                    let out = work.join(format!("frame-{}.png", at.secs().to_bits()));
                    let r = base_frame(&p, at, th.titles, &out).map(|_| out);
                    tx.send(Msg::Frame(at, th.titles, r)).ok();
                    ctx2.request_repaint();
                });
            }
        }
        self.thumb.rx = Some(rx);
    }

    pub(crate) fn thumbnail_window(&mut self, ctx: &egui::Context) {
        if !self.thumb.open {
            return;
        }
        self.thumb_work(ctx);
        let mut open = true;
        let before = self.project.thumbnail.clone();
        egui::Window::new("Thumbnail")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_pos(ctx.screen_rect().center() - Vec2::new(330.0, 330.0))
            .show(ctx, |ui| {
                ui.set_width(640.0);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(640.0, 360.0), egui::Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(rect, 6.0, BG2);
                if let Some(tex) = &self.thumb.preview {
                    let shape = egui::epaint::RectShape::filled(rect, 6.0, Color32::WHITE).with_texture(tex.id(), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)));
                    painter.add(shape);
                }
                let busy = self.thumb.rx.is_some();
                if let Some(e) = &self.thumb.error {
                    painter.text(rect.center(), egui::Align2::CENTER_CENTER, e, egui::FontId::proportional(13.0), crate::theme::WARN);
                } else if busy && self.thumb.preview.is_none() {
                    painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Making the picture…", egui::FontId::proportional(13.0), DIM);
                }
                if busy {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
                ui.add_space(10.0);
                let th = &mut self.project.thumbnail;
                ui.add(egui::TextEdit::singleline(&mut th.text).hint_text("1 to 3 big words, e.g. BEST SWITCH GAMES").font(egui::FontId::proportional(18.0)).desired_width(640.0));
                ui.add_space(8.0);
                egui::Grid::new("thumb_grid").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
                    ui.label(egui::RichText::new("Frame").color(DIM));
                    ui.horizontal(|ui| {
                        let at = self.project.thumbnail.at;
                        let playhead = self.playhead;
                        if ui.selectable_label(at.is_none(), format!("Playhead ({})", clock(playhead))).on_hover_text("Use the frame wherever the playhead is").clicked() {
                            self.project.thumbnail.at = None;
                        }
                        if ui.selectable_label(at.is_some(), "Fixed time").on_hover_text("Keep this frame even when the playhead moves").clicked() && at.is_none() {
                            self.project.thumbnail.at = Some(playhead.secs());
                        }
                        if let Some(secs) = self.project.thumbnail.at {
                            if self.thumb.time_text.is_empty() || parse_time(&self.thumb.time_text).is_none_or(|t| (t - secs).abs() > 0.05) {
                                self.thumb.time_text = clock(Time::from_secs(secs));
                            }
                            let r = ui.add(egui::TextEdit::singleline(&mut self.thumb.time_text).desired_width(64.0));
                            if r.lost_focus() {
                                if let Some(t) = parse_time(&self.thumb.time_text) {
                                    let end = self.project.timeline.duration().secs();
                                    self.project.thumbnail.at = Some(t.clamp(0.0, end));
                                }
                            }
                        }
                    });
                    ui.end_row();
                    let th = &mut self.project.thumbnail;
                    ui.label(egui::RichText::new("Words").color(DIM));
                    ui.horizontal(|ui| {
                        for (i, (name, [r, g, b])) in thumbnail::COLOURS.iter().enumerate() {
                            let c = Color32::from_rgb(*r, *g, *b);
                            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::click());
                            ui.painter().circle_filled(rect.center(), 9.0, c);
                            if th.colour as usize == i {
                                ui.painter().circle_stroke(rect.center(), 11.0, egui::Stroke::new(2.0_f32, accent()));
                            }
                            if resp.on_hover_text(*name).clicked() {
                                th.colour = i as u8;
                            }
                        }
                        ui.add_space(10.0);
                        ui.checkbox(&mut th.caps, "Capitals");
                    });
                    ui.end_row();
                    ui.label(egui::RichText::new("Font").color(DIM));
                    ui.horizontal(|ui| {
                        for f in FONTS {
                            if font_file(f).is_some() && ui.selectable_label(th.font == f, f).clicked() {
                                th.font = f.to_string();
                            }
                        }
                    });
                    ui.end_row();
                    ui.label(egui::RichText::new("Words go").color(DIM));
                    ui.horizontal(|ui| {
                        for (side, name) in [(Side::Left, "Left"), (Side::Centre, "Centre"), (Side::Right, "Right")] {
                            if ui.selectable_label(th.side == side, name).clicked() {
                                th.side = side;
                            }
                        }
                    });
                    ui.end_row();
                    ui.label(egui::RichText::new("Second picture").color(DIM));
                    ui.horizontal(|ui| {
                        let name = th.image.as_deref().and_then(Path::file_name).map(|n| n.to_string_lossy().to_string());
                        if ui.button(if name.is_some() { "Change…" } else { "Choose…" }).on_hover_text("A character, console or game box; a PNG with a see-through background looks best").clicked() {
                            if let Some(p) = rfd::FileDialog::new().add_filter("Picture", &["png", "jpg", "jpeg", "webp"]).pick_file() {
                                th.image = Some(p);
                            }
                        }
                        if let Some(n) = name {
                            ui.label(egui::RichText::new(n).color(TEXT));
                            if ui.small_button("Remove").clicked() {
                                th.image = None;
                            }
                        } else {
                            ui.label(egui::RichText::new("none").color(DIM));
                        }
                    });
                    ui.end_row();
                    ui.label(egui::RichText::new("Titles").color(DIM));
                    ui.checkbox(&mut th.titles, "Keep the video's titles and captions in the frame");
                    ui.end_row();
                });
                ui.add_space(12.0);
                let ready = self.thumb.shown.is_some() && self.thumb.error.is_none();
                if ui.add_enabled(ready, egui::Button::new(egui::RichText::new("Save 1280×720 PNG…").strong().color(Color32::WHITE)).fill(accent()).min_size(Vec2::new(640.0, 32.0))).clicked() {
                    let suggest = default_path(self.path.as_deref(), &self.project.name);
                    let mut dialog = rfd::FileDialog::new().add_filter("PNG picture", &["png"]).set_file_name(suggest.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
                    if let Some(dir) = suggest.parent().filter(|d| d.is_dir()) {
                        dialog = dialog.set_directory(dir);
                    }
                    if let Some(out) = dialog.save_file() {
                        let from = self.thumb.work.as_ref().map(|w| w.path().join("preview.png"));
                        match from.map(|f| std::fs::copy(f, &out)) {
                            Some(Ok(_)) => self.status = format!("Saved the thumbnail: {}", out.display()),
                            _ => self.status = "Could not save the thumbnail".into(),
                        }
                    }
                }
            });
        if self.project.thumbnail != before {
            self.dirty = true;
            // Settings changed: try again even after an error.
            self.thumb.error = None;
        }
        if !open {
            self.thumb = State::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read() {
        assert_eq!(parse_time("1:23.5"), Some(83.5));
        assert_eq!(parse_time("90"), Some(90.0));
        assert_eq!(parse_time("x"), None);
    }

    /// The words and picture are drawn at 1280×720 (needs ffmpeg and a font).
    #[test]
    fn composes_a_1280x720_png() {
        if font_file(FONTS[0]).or_else(|| font_file(FONTS[1])).is_none() || retrocut_media::command("ffmpeg").arg("-version").output().is_err() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("base.png");
        let ok = retrocut_media::command("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=1920x1080", "-frames:v", "1"])
            .arg(&base)
            .status()
            .unwrap();
        assert!(ok.success());
        let out = dir.path().join("out.png");
        let th = Thumbnail { text: "Best switch games".into(), ..Default::default() };
        compose(&base, &th, &out).unwrap();
        let img = read_png(&out).unwrap();
        assert_eq!(img.size, [1280, 720]);
    }
}
