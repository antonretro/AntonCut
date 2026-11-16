use crate::App;
use eframe::egui::{self, Color32, Pos2, Rect, Vec2};
use retrocut_core::{motion::{Motion, Transform}, ClipId, Time};
use retrocut_playback::{decode::{self, VideoJob}, Frame, VideoSeg, PREVIEW_MAX};
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(crate) struct Preview {
    id: ClipId,
    time: Time,
    epoch: u64,
    transform: Transform,
    state: State,
}

enum State {
    Waiting(Receiver<Option<Frames>>),
    Ready {
        under: egui::TextureHandle,
        foreground: egui::TextureHandle,
        fitted: Vec2,
    },
    Unavailable,
}

struct Frames {
    under: Frame,
    foreground: Frame,
    fitted: Vec2,
}

impl App {
    pub(crate) fn preview_motion_drag(&mut self, ctx: &egui::Context, id: ClipId, transform: Transform) {
        if self.player.is_playing() || !ctx.input(|i| i.pointer.primary_down()) || self.tracks.multi.len() > 1 {
            return;
        }
        let time = self.playhead;
        if let Some(preview) = self.motion_preview.as_mut().filter(|p| {
            p.id == id && p.time == time && p.epoch == self.epoch
        }) {
            preview.transform = transform;
            return;
        }
        let state = self.prepare_motion_drag(ctx, id, time).unwrap_or(State::Unavailable);
        self.motion_preview = Some(Preview { id, time, epoch: self.epoch, transform, state });
    }

    fn prepare_motion_drag(&self, ctx: &egui::Context, id: ClipId, time: Time) -> Option<State> {
        let current = self.view_plan();
        if current.video_at(time)?.blend.is_some() {
            return None;
        }
        let mut project = self.project.clone();
        // Force this clip to be represented as its own layer, even at 100%.
        *project.timeline.motion_mut(id)? = Motion {
            base: Transform { opacity: 0.5, ..Transform::default() },
            keys: Vec::new(),
        };
        let mut plan = self.view_plan_for(&project).frame_at(time)?;
        let mut under = plan.video.pop()?;
        let mut foreground = under.overlays.pop()?;
        if foreground.clip_id != id
            || foreground.src.effects.iter().any(|fx| fx.on && fx.moves_overlay())
            || retrocut_core::effects::is_layer(&foreground.src.path)
        {
            return None;
        }
        let size = decode::fit(plan.size.0, plan.size.1, PREVIEW_MAX);
        let fit = decode::fit_inside(foreground.src.width, foreground.src.height, size);
        let fitted = Vec2::new(fit.0 as f32 / size.0 as f32, fit.1 as f32 / size.1 as f32);
        if retrocut_core::effects::backdrop_blur(&foreground.src.effects).is_some() {
            let mut backdrop = foreground.clone();
            backdrop.src.effects.retain(|fx| fx.kind == "blurred_backdrop");
            backdrop.motion.base.opacity = 0.0;
            under.overlays.push(backdrop);
            foreground.src.effects.retain(|fx| fx.kind != "blurred_backdrop");
        }
        foreground.motion = Motion::default();
        let frame = VideoSeg {
            start: under.start, end: under.end, source: None, blend: None,
            overlays: vec![foreground], blur_behind: false,
        };
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = draw_frame(&under, size, plan.fps).and_then(|under| {
                let foreground = draw_frame(&frame, size, plan.fps)?;
                Some(Frames { under, foreground, fitted })
            });
            let _ = send.send(result);
            ctx.request_repaint();
        });
        Some(State::Waiting(receive))
    }

    pub(crate) fn collect_motion_preview(&mut self, ctx: &egui::Context) {
        let Some(preview) = &mut self.motion_preview else { return };
        if self.player.is_playing() || preview.epoch != self.epoch
            || preview.time != self.playhead || !ctx.input(|i| i.pointer.primary_down())
        {
            self.motion_preview = None;
            self.shown = None;
            return;
        }
        let State::Waiting(receive) = &preview.state else { return };
        match receive.try_recv() {
            Ok(Some(frames)) => {
                let texture = |name, image: Frame| ctx.load_texture(
                    name,
                    egui::ColorImage::from_rgba_unmultiplied([image.width as usize, image.height as usize], &image.rgba),
                    egui::TextureOptions::LINEAR,
                );
                preview.state = State::Ready {
                    under: texture("motion-preview-under", frames.under),
                    foreground: texture("motion-preview-foreground", frames.foreground),
                    fitted: frames.fitted,
                };
            }
            Ok(None) | Err(TryRecvError::Disconnected) => preview.state = State::Unavailable,
            Err(TryRecvError::Empty) => {}
        }
    }

    pub(crate) fn paint_motion_preview(&self, painter: &egui::Painter, canvas: Rect) -> bool {
        let Some(preview) = &self.motion_preview else { return false };
        let State::Ready { under, foreground, fitted } = &preview.state else { return false };
        let painter = painter.with_clip_rect(painter.clip_rect().intersect(canvas));
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        painter.image(under.id(), canvas, uv, Color32::WHITE);
        let v = preview.transform;
        let [left, top, right, bottom] = v.crop;
        let source = if v.crop == [0.0; 4] { uv } else { Rect::from_center_size(uv.center(), *fitted) };
        let cropped = Rect::from_min_max(
            source.min + Vec2::new(left * source.width(), top * source.height()),
            source.max - Vec2::new(right * source.width(), bottom * source.height()),
        );
        let extent = cropped.size() * canvas.size() * v.scale * Vec2::new(1.0, v.stretch);
        let centre = canvas.center() + Vec2::new(v.pos[0] * canvas.width(), v.pos[1] * canvas.height());
        let (sin, cos) = v.rotation.to_radians().sin_cos();
        let colour = Color32::from_white_alpha((v.opacity.clamp(0.0, 1.0) * 255.0).round() as u8);
        let mut mesh = egui::Mesh::with_texture(foreground.id());
        for [x, y] in [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]] {
            let offset = Vec2::new((x - 0.5) * extent.x, (y - 0.5) * extent.y);
            let pos = centre + Vec2::new(offset.x * cos - offset.y * sin, offset.x * sin + offset.y * cos);
            let u = if v.flip[0] { 1.0 - x } else { x };
            let w = if v.flip[1] { 1.0 - y } else { y };
            let uv = cropped.min + Vec2::new(u * cropped.width(), w * cropped.height());
            mesh.vertices.push(egui::epaint::Vertex { pos, uv, color: colour });
        }
        mesh.indices.extend([0, 1, 2, 0, 2, 3]);
        painter.add(egui::Shape::mesh(mesh));
        true
    }
}

fn draw_frame(segment: &VideoSeg, size: (u32, u32), fps: (u32, u32)) -> Option<Frame> {
    let mut frame = None;
    decode::decode_video(&VideoJob {
        path: std::path::Path::new(""), still: false, source_time: Time::ZERO,
        length: (segment.end - segment.start).max(Time::from_secs(0.02)),
        source_size: (0, 0), out: size, fps, blend: None, grade: None,
        effects: &[], layered: Some(segment),
    }, |_, rgba| {
        frame = Some(Frame { time: Time::ZERO, width: size.0, height: size.1, rgba });
        false
    }).ok()?;
    frame
}
