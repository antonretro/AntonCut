//! The editor with no window: frames are run in memory with made-up mouse and
//! keyboard input, so tests can replay drags and any page can be saved as a
//! picture. Nothing here touches the user's settings, sound or project files
//! unless a step saves on purpose.
//!
//! From the command line (any page, menu or window as a PNG):
//!
//! ```text
//! AntonCut.exe --picture out.png [--size 1600x1000] [project.rcproj] [dev flags]
//!     [--wait 2] [--seek SECS] [--click X,Y] [--hover X,Y] [--drag X0,Y0,X1,Y1] [--key Escape]
//!     [--shot more.png] ...
//! ```
//!
//! Steps run in the order given, after the project and flags are applied;
//! `--picture` is taken last. Coordinates are in points from the top left.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Vec2};
use eframe::egui_wgpu;

use crate::App;

/// One frame is this long in the made-up clock.
const FRAME: f64 = 1.0 / 60.0;

pub(crate) struct Windowless {
    pub ctx: egui::Context,
    pub app: App,
    size: Vec2,
    time: f64,
    events: Vec<Event>,
    dropped: Vec<PathBuf>,
    pointer: Pos2,
    modifiers: Modifiers,
    last: Option<egui::FullOutput>,
    /// Every frame's texture changes, in order, until a picture uploads them.
    textures: Vec<egui::TexturesDelta>,
    gpu: Option<Gpu>,
}

impl Windowless {
    /// A window-less editor of `width` by `height` points. Settings are never
    /// written from here on in this process.
    pub fn new(width: f32, height: f32) -> Windowless {
        crate::settings::read_only();
        let ctx = egui::Context::default();
        crate::captions_ui::install_fonts(&ctx);
        crate::theme::apply(&ctx);
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let app = App::new(&ctx);
        let mut w = Windowless {
            ctx,
            app,
            size: Vec2::new(width, height),
            time: 0.0,
            events: Vec::new(),
            dropped: Vec::new(),
            pointer: Pos2::new(-10.0, -10.0),
            modifiers: Modifiers::NONE,
            last: None,
            textures: Vec::new(),
            gpu: None,
        };
        w.frame();
        w
    }

    /// Run one frame with the input gathered since the last one.
    pub fn frame(&mut self) {
        self.time += FRAME;
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            predicted_dt: FRAME as f32,
            modifiers: self.modifiers,
            events: std::mem::take(&mut self.events),
            dropped_files: std::mem::take(&mut self.dropped)
                .into_iter()
                .map(|p| egui::DroppedFile { path: Some(p), ..Default::default() })
                .collect(),
            focused: true,
            ..Default::default()
        };
        // As the real window does, before egui sees the input.
        eframe::App::raw_input_hook(&mut self.app, &self.ctx, &mut raw);
        let app = &mut self.app;
        let mut out = self.ctx.run(raw, |ctx| app.ui(ctx));
        self.textures.push(std::mem::take(&mut out.textures_delta));
        self.last = Some(out);
    }

    /// Run `n` frames with no new input.
    pub fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame();
        }
    }

    /// Run frames for `secs` of real time, so work on other threads
    /// (thumbnails, imports, decoding) can land.
    pub fn wait(&mut self, secs: f64) {
        let end = Instant::now() + Duration::from_secs_f64(secs);
        while Instant::now() < end {
            self.frame();
            std::thread::sleep(Duration::from_millis(16));
        }
    }

    pub fn hover(&mut self, pos: Pos2) {
        self.pointer = pos;
        self.events.push(Event::PointerMoved(pos));
        self.frame();
    }

    fn button(&mut self, button: PointerButton, pressed: bool) {
        self.events.push(Event::PointerButton { pos: self.pointer, button, pressed, modifiers: self.modifiers });
        self.frame();
    }

    pub fn click(&mut self, pos: Pos2) {
        self.hover(pos);
        self.button(PointerButton::Primary, true);
        self.button(PointerButton::Primary, false);
        self.frame();
    }

    /// Two quick clicks in the same frame run: a double-click.
    pub fn double_click(&mut self, pos: Pos2) {
        self.hover(pos);
        for _ in 0..2 {
            self.button(PointerButton::Primary, true);
            self.button(PointerButton::Primary, false);
        }
        self.frame();
        self.frame();
    }

    pub fn right_click(&mut self, pos: Pos2) {
        self.hover(pos);
        self.button(PointerButton::Secondary, true);
        self.button(PointerButton::Secondary, false);
        self.frame();
    }

    /// Press at `from`, move to `to` in even steps (one frame each), and let
    /// go. `during` runs while still held over `to`, to look at the outline.
    pub fn drag_with(&mut self, from: Pos2, to: Pos2, mut during: impl FnMut(&mut Windowless)) {
        const STEPS: usize = 24;
        self.hover(from);
        self.button(PointerButton::Primary, true);
        for i in 1..=STEPS {
            let t = i as f32 / STEPS as f32;
            self.hover(from + (to - from) * t);
        }
        self.frames(2);
        during(self);
        self.button(PointerButton::Primary, false);
        self.frames(2);
    }

    pub fn drag(&mut self, from: Pos2, to: Pos2) {
        self.drag_with(from, to, |_| {});
    }

    pub fn key(&mut self, key: Key) {
        for pressed in [true, false] {
            self.events.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: self.modifiers });
        }
        self.frame();
    }

    /// Files let go over `pos`, as if dragged in from Explorer.
    pub fn drop_files(&mut self, pos: Pos2, paths: Vec<PathBuf>) {
        self.hover(pos);
        self.dropped = paths;
        self.frame();
    }

    /// Where the media tile for `id` was drawn last frame.
    pub fn media_tile(&self, id: retrocut_core::timeline::MediaId) -> Option<egui::Rect> {
        self.ctx.data(|d| d.get_temp(egui::Id::new(("media-tile", id))))
    }

    /// Where the timeline rows were drawn last frame.
    pub fn timeline(&self) -> Option<crate::tracks::Spots> {
        self.ctx.data(|d| d.get_temp(egui::Id::new("timeline-spots")))
    }

    /// Save the last frame as a PNG.
    pub fn picture(&mut self, path: &Path) -> Result<(), String> {
        let out = self.last.as_ref().ok_or("no frame yet")?;
        let ppp = out.pixels_per_point;
        let jobs = self.ctx.tessellate(out.shapes.clone(), ppp);
        let gpu = match &mut self.gpu {
            Some(g) => g,
            None => self.gpu.insert(Gpu::new()?),
        };
        let size = [(self.size.x * ppp).round() as u32, (self.size.y * ppp).round() as u32];
        let pixels = gpu.render(std::mem::take(&mut self.textures), &jobs, size, ppp);
        write_png(path, size, &pixels)
    }
}

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: egui_wgpu::Renderer,
}

impl Gpu {
    fn new() -> Result<Gpu, String> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor { backends: wgpu::Backends::DX12, ..Default::default() });
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .ok_or("no graphics adapter")?;
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor::default(), None)).map_err(|e| e.to_string())?;
        let renderer = egui_wgpu::Renderer::new(&device, FORMAT, None, 1, false);
        Ok(Gpu { device, queue, renderer })
    }

    /// Draw `jobs` into a `size` picture and read it back as RGBA rows.
    fn render(&mut self, textures: Vec<egui::TexturesDelta>, jobs: &[egui::ClippedPrimitive], size: [u32; 2], ppp: f32) -> Vec<u8> {
        let (device, queue) = (&self.device, &self.queue);
        // Apply texture updates before rendering and defer frees until after submit,
        // matching eframe so textures dropped during the rendered frame stay valid.
        let mut to_free = Vec::new();
        for delta in textures {
            for (id, image) in &delta.set {
                self.renderer.update_texture(device, queue, *id, image);
            }
            to_free.extend(delta.free);
        }
        let extent = wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 };
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("windowless"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: size, pixels_per_point: ppp };
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut commands = self.renderer.update_buffers(device, queue, &mut encoder, jobs, &screen);
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("windowless"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                })
                .forget_lifetime();
            self.renderer.render(&mut pass, jobs, &screen);
        }
        let row = (size[0] * 4).div_ceil(256) * 256;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("windowless"),
            size: u64::from(row * size[1]),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &target, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(size[1]) },
            },
            extent,
        );
        commands.push(encoder.finish());
        queue.submit(commands);
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::Maintain::Wait);
        let data = slice.get_mapped_range();
        let mut pixels = Vec::with_capacity((size[0] * size[1] * 4) as usize);
        for y in 0..size[1] as usize {
            let start = y * row as usize;
            pixels.extend_from_slice(&data[start..start + size[0] as usize * 4]);
        }
        drop(data);
        for id in to_free {
            self.renderer.free_texture(&id);
        }
        pixels
    }
}

/// wgpu's futures are ready at once on the desktop; poll until they are.
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::yield_now();
    }
}

fn write_png(path: &Path, size: [u32; 2], rgba: &[u8]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), size[0], size[1]);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    // egui leaves some pixels see-through; a picture should not be.
    let opaque: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
    w.write_image_data(&opaque).map_err(|e| e.to_string())
}

fn point(s: &str) -> Option<Vec<f32>> {
    s.split(',').map(|n| n.trim().parse().ok()).collect()
}

/// `AntonCut.exe --picture ...`: see the top of this file. Returns the
/// process exit code.
pub(crate) fn run_cli(args: Vec<String>) -> i32 {
    let mut size = (1600.0, 1000.0);
    let mut picture: Option<PathBuf> = None;
    let mut steps: Vec<(String, String)> = Vec::new();
    let mut rest: Vec<PathBuf> = Vec::new();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--picture" => picture = it.next().map(PathBuf::from),
            "--size" => {
                if let Some(v) = it.next().and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))) {
                    size = v;
                }
            }
            "--wait" | "--seek" | "--click" | "--double-click" | "--right-click" | "--hover" | "--drag" | "--key" | "--shot" => {
                let v = it.next().unwrap_or_default();
                steps.push((a, v));
            }
            _ => rest.push(PathBuf::from(a)),
        }
    }
    let Some(picture) = picture else {
        eprintln!("--picture needs a file name");
        return 2;
    };
    let mut w = Windowless::new(size.0, size.1);
    let ctx = w.ctx.clone();
    w.app.apply_args(rest, &ctx);
    // Let the project's media, thumbnails and first frame load.
    w.wait(2.0);
    for (step, v) in steps {
        let p = point(&v).unwrap_or_default();
        let at = |i: usize| Pos2::new(p.get(i).copied().unwrap_or(0.0), p.get(i + 1).copied().unwrap_or(0.0));
        match step.as_str() {
            "--wait" => w.wait(v.parse().unwrap_or(1.0)),
            // Move the playhead (seconds), then let the frame there load.
            "--seek" => {
                w.app.playhead = retrocut_core::Time::from_secs(v.parse().unwrap_or(0.0));
                w.wait(1.5);
            }
            "--click" => w.click(at(0)),
            "--double-click" => w.double_click(at(0)),
            "--right-click" => w.right_click(at(0)),
            "--hover" => w.hover(at(0)),
            "--drag" => w.drag(at(0), at(2)),
            "--key" => match Key::from_name(&v) {
                Some(k) => w.key(k),
                None => eprintln!("unknown key {v}"),
            },
            "--shot" => {
                if let Err(e) = w.picture(Path::new(&v)) {
                    eprintln!("{e}");
                }
            }
            _ => {}
        }
        // Menus and windows open over a few frames.
        w.wait(0.3);
    }
    match w.picture(&picture) {
        Ok(()) => {
            println!("{}", picture.display());
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    //! Drags replayed on the real editor, frame by frame, with no window.
    use super::*;
    use crate::tracks::Track;
    use retrocut_core::project::MediaItem;
    use retrocut_core::time::Time;
    use retrocut_core::timeline::MediaId;

    fn media(path: &str, secs: f64, video: bool, audio: bool) -> MediaItem {
        MediaItem {
            id: 0,
            path: PathBuf::from(path),
            name: path.rsplit(['/', '\\', ':']).next().unwrap_or(path).to_string(),
            duration: Time::from_secs(secs),
            width: if video { 1920 } else { 0 },
            height: if video { 1080 } else { 0 },
            fps: 30.0,
            has_video: video,
            has_audio: audio,
            vfr: false,
            still: false,
            codec: String::new(),
        }
    }

    /// Two 4-second clips on the main track, with a sound file and a
    /// background in the media pool. Returns the editor and (sound, background).
    fn editor() -> (Windowless, MediaId, MediaId) {
        let mut w = Windowless::new(1600.0, 1100.0);
        let clip = w.app.project.add_media(media("Z:/no-such/clip.mp4", 8.0, true, true));
        let sound = w.app.project.add_media(media("Z:/no-such/voice.wav", 9.0, false, true));
        let bg = w.app.project.add_media(media("antoncut-bg:anton-retro", 10.0, true, false));
        w.app.append_media(clip);
        w.app.append_media(clip);
        w.app.px_per_sec = 60.0;
        w.frames(5);
        (w, sound, bg)
    }

    /// The main track as (clip id, start, length) in seconds.
    fn main_track(w: &Windowless) -> Vec<(u64, f64, f64)> {
        let t = &w.app.project.timeline;
        t.spans().iter().map(|s| (t.clips[s.index].id, s.start.secs(), (s.end - s.start).secs())).collect()
    }

    /// Clips attached to the main track: (media, lane, start in seconds).
    fn attached(w: &Windowless) -> Vec<(MediaId, i32, f64)> {
        let t = &w.app.project.timeline;
        let spans = t.spans();
        t.connected
            .iter()
            .map(|c| {
                let at = spans.iter().find(|s| t.clips[s.index].id == c.anchor).map_or(0.0, |s| s.start.secs()) + c.offset.secs();
                (c.media, c.lane, (at * 100.0).round() / 100.0)
            })
            .collect()
    }

    fn tile(w: &Windowless, id: MediaId) -> Pos2 {
        w.media_tile(id).unwrap_or_else(|| panic!("media {id} not drawn in the pool")).center()
    }

    #[test]
    fn sound_dragged_onto_the_main_sound_row_goes_underneath() {
        let (mut w, sound, _) = editor();
        let before = main_track(&w);
        let spots = w.timeline().expect("timeline drawn");
        let to = spots.at(Track::A1, 2.0).expect("A1 row");
        assert!(spots.rows_view.contains(to), "the main sound row is off screen at 1600x1100: {:?} not in {:?}", to, spots.rows_view);
        w.drag(tile(&w, sound), to);
        assert_eq!(main_track(&w), before, "the main track must not change");
        let a = attached(&w);
        assert_eq!(a.len(), 1, "one clip attached: {a:?}");
        assert_eq!((a[0].0, a[0].1), (sound, -1), "on the first sound row under the main track: {a:?}");
        assert!((a[0].2 - 2.0).abs() < 0.1, "where it was let go: {a:?}");
    }

    #[test]
    fn background_dragged_onto_the_title_strip_goes_to_a_bg_row() {
        let (mut w, _, bg) = editor();
        let before = main_track(&w);
        let spots = w.timeline().expect("timeline drawn");
        // The middle of the second clip, away from the cut.
        let to = Pos2::new(spots.origin_x + 6.0 * spots.pps, spots.title_row.center().y);
        w.drag(tile(&w, bg), to);
        assert_eq!(main_track(&w), before, "the main track must not change");
        let a = attached(&w);
        assert_eq!(a.len(), 1, "one clip attached: {a:?}");
        assert_eq!(a[0].0, bg);
        assert!(retrocut_core::timeline::bg_row(a[0].1).is_some(), "on a BG row: {a:?}");
    }

    #[test]
    fn footage_dragged_onto_the_sound_row_mid_clip_pushes_nothing() {
        let (mut w, _, _) = editor();
        let clip = w.app.project.media[0].id;
        let before = main_track(&w);
        let spots = w.timeline().expect("timeline drawn");
        let to = spots.at(Track::A1, 6.0).expect("A1 row");
        w.drag(tile(&w, clip), to);
        assert_eq!(main_track(&w), before, "a drop away from a cut must stack, not push the main track");
    }

    #[test]
    fn dragging_a_fade_handle_sets_the_fade_and_is_one_undo() {
        let (mut w, sound, _) = editor();
        let first = main_track(&w)[0].0;
        // A 6 s voice clip on A2 from 1 s.
        let id = w.app.project.timeline.connect(first, Time::from_secs(1.0), sound, "voice", Time::ZERO, Time::from_secs(6.0), -1).unwrap();
        w.app.history.clear();
        w.frames(3);
        let spots = w.timeline().expect("timeline drawn");
        let (top, h) = spots.layout.span(Track::from_lane(crate::tracks::shown_lane(-1, false)), spots.rows_top).expect("A2 row");
        let x = |s: f32| spots.origin_x + s * spots.pps;
        let r = egui::Rect::from_min_max(Pos2::new(x(1.0), top), Pos2::new(x(7.0), top + h));
        let sound_of = |w: &Windowless| w.app.project.timeline.connected.iter().find(|c| c.id == id).unwrap().sound.clone();
        // The fade-out handle, pulled 1 s to the left.
        let (_, out) = crate::timeline_paint::fade_handles(spots.pps, r, &sound_of(&w));
        w.drag(out, out - egui::vec2(spots.pps, 0.0));
        let s = sound_of(&w);
        assert!((s.fade_out - 1.0).abs() < 0.11, "a 1 s fade out: {s:?}");
        assert_eq!(s.fade_in, 0.0, "the fade in is left alone");
        assert_eq!(w.app.project.timeline.connected.iter().find(|c| c.id == id).unwrap().duration, Time::from_secs(6.0), "the clip keeps its length");
        assert_eq!(w.app.history.names().len(), 1, "one undo step: {:?}", w.app.history.names());
        // The fade-in handle, pulled 0.5 s in.
        w.frames(30);
        let (fin, _) = crate::timeline_paint::fade_handles(spots.pps, r, &sound_of(&w));
        w.drag(fin, fin + egui::vec2(spots.pps * 0.5, 0.0));
        assert!((sound_of(&w).fade_in - 0.5).abs() < 0.11, "a 0.5 s fade in: {:?}", sound_of(&w));
        assert!(w.app.history.undo(&mut w.app.project.timeline));
        assert_eq!(sound_of(&w).fade_in, 0.0, "undo takes the fade in back off");
    }

    #[test]
    fn dragging_one_selected_clips_edge_leaves_its_neighbour_alone() {
        let (mut w, _, _) = editor();
        let before = main_track(&w);
        let (first, second) = (before[0].0, before[1].0);
        w.app.selected = Some(first);
        w.frames(2);
        let spots = w.timeline().expect("timeline drawn");
        // Grab the first clip's end, just inside it, and pull it 1 s left.
        let from = spots.at(Track::V1, 8.0).expect("V1 row") - egui::vec2(2.0, 0.0);
        w.drag(from, from - egui::vec2(spots.pps, 0.0));
        let after = main_track(&w);
        assert!((after[0].2 - 7.0).abs() < 0.1, "the selected clip got shorter: {after:?}");
        assert_eq!(after[1].0, second);
        assert!((after[1].2 - 8.0).abs() < 1e-6, "the clip next to it must keep its length: {after:?}");
    }

    #[test]
    fn with_both_clips_selected_the_cut_between_them_moves() {
        let (mut w, _, _) = editor();
        // Spare footage either side of the cut, so it has room to move:
        // the first clip ends 2 s early, the second starts 2 s in.
        let ids: Vec<u64> = main_track(&w).iter().map(|c| c.0).collect();
        w.app.project.timeline.trim_end(ids[0], Time::from_secs(-2.0)).unwrap();
        w.app.project.timeline.trim_start(ids[1], Time::from_secs(2.0)).unwrap();
        w.frames(2);
        let before = main_track(&w);
        assert!((before[0].2 - 6.0).abs() < 1e-6 && (before[1].2 - 6.0).abs() < 1e-6, "{before:?}");
        // As a Shift+click on the second clip after clicking the first does.
        w.app.selected = Some(before[1].0);
        w.app.s.from = Some(before[0].0);
        w.frames(2);
        let spots = w.timeline().expect("timeline drawn");
        let from = spots.at(Track::V1, 6.0).expect("V1 row") - egui::vec2(2.0, 0.0);
        w.drag(from, from - egui::vec2(spots.pps, 0.0));
        let after = main_track(&w);
        assert!((after[0].2 - 5.0).abs() < 0.1 && (after[1].2 - 7.0).abs() < 0.1, "both change: {after:?}");
    }

    #[test]
    fn markers_select_by_click_shift_click_and_box_and_delete_as_one_undo() {
        let (mut w, _, _) = editor();
        let ids: Vec<u64> = [(1.0, "A"), (4.0, "B"), (9.0, "C")].iter().map(|&(t, n)| w.app.project.timeline.add_marker(Time::from_secs(t), n, 0)).collect();
        w.app.history.clear();
        w.frames(3);
        // The flag sits on the ruler, just above the sections strip. A click
        // seeks, which can scroll the timeline, so look again each time.
        let flag = |w: &Windowless, secs: f64| {
            let s = w.timeline().expect("timeline drawn");
            Pos2::new(s.origin_x + secs as f32 * s.pps + 4.0, s.title_row.top() - 20.0 - 8.0)
        };
        let at = flag(&w, 1.0);
        w.click(at);
        assert_eq!(w.app.tracks.markers, vec![ids[0]], "a click selects one marker");
        w.frames(30); // not a double-click
        let at = flag(&w, 4.0);
        w.modifiers = Modifiers::SHIFT;
        w.click(at);
        w.modifiers = Modifiers::NONE;
        assert_eq!(w.app.tracks.markers, vec![ids[0], ids[1]], "Shift+click adds one");
        // A plain click on empty rows lets go of them.
        w.frames(30);
        let s = w.timeline().unwrap();
        w.click(Pos2::new(s.rows_view.right() - 10.0, s.rows_view.bottom() - 4.0));
        assert!(w.app.tracks.markers.is_empty(), "a click elsewhere clears: {:?}", w.app.tracks.markers);
        // Box from empty title strip up onto the ruler, over B and C.
        w.frames(3);
        let s = w.timeline().unwrap();
        let from = Pos2::new(s.origin_x + 3.0 * s.pps, s.title_row.center().y);
        let to = flag(&w, 10.0) - egui::vec2(0.0, 4.0);
        w.drag(from, to);
        assert_eq!(w.app.tracks.markers, vec![ids[1], ids[2]], "the box picks the flags it covers");
        w.key(Key::Delete);
        let left: Vec<u64> = w.app.project.timeline.markers.iter().map(|m| m.id).collect();
        assert_eq!(left, vec![ids[0]], "Delete removes the picked markers");
        assert_eq!(w.app.history.names().len(), 1, "one undo step: {:?}", w.app.history.names());
        assert!(w.app.history.undo(&mut w.app.project.timeline));
        assert_eq!(w.app.project.timeline.markers.len(), 3);
    }

    #[test]
    fn a_page_can_be_saved_as_a_picture() {
        let (mut w, _, _) = editor();
        let out = std::env::temp_dir().join("antoncut-windowless-test.png");
        match w.picture(&out) {
            Ok(()) => assert!(std::fs::metadata(&out).map(|m| m.len() > 10_000).unwrap_or(false)),
            // A PC with no graphics card can still run the other tests.
            Err(e) => eprintln!("no picture: {e}"),
        }
    }
    #[test]
    fn effect_diamond_drag_retimes_only_the_effect_and_undo_restores_it() {
        let (mut w, _, _) = editor();
        let clip = w.app.project.timeline.clips[0].id;
        let mut effect = retrocut_core::Effect::new("blur");
        effect.set_key(Time::from_secs(1.0),0.0,retrocut_core::Ease::Linear);
        effect.set_key(Time::from_secs(4.0),0.5,retrocut_core::Ease::Linear);
        w.app.project.timeline.effects_mut(clip).unwrap().push(effect.clone());
        w.app.project.set_track_style("V1", |s| s.open = true);
        let panel = egui::containers::panel::PanelState::load(&w.ctx,egui::Id::new("timeline")).unwrap();
        let top = panel.rect.center_top();
        w.drag(top,top-egui::vec2(0.0,300.0));
        w.app.history.clear();
        w.frames(4);
        let spots = w.timeline().unwrap();
        let (top, height) = spots.layout.sub_span(Track::V1,2,spots.rows_top).unwrap();
        let from = Pos2::new(spots.origin_x + spots.pps, top+height/2.0);
        assert!(spots.rows_view.contains(from),"FX row is offscreen: {from:?}");
        let before = main_track(&w);
        w.drag(from, from + egui::vec2(spots.pps,0.0));
        let after = &w.app.project.timeline.effects(clip).unwrap()[0];
        assert!((after.keys[0].at.secs()-2.0).abs()<0.1,"{:?}",after.keys);
        assert_eq!(main_track(&w),before,"dragging a keyframe moved the clip");
        assert_eq!(w.app.history.names().len(),1,"one drag must be one undo");
        assert!(w.app.history.undo(&mut w.app.project.timeline));
        assert_eq!(w.app.project.timeline.effects(clip).unwrap()[0],effect);
    }

    #[test]
    fn opening_titles_browser_renders_all_presets_and_card_without_panicking() {
        let (mut w, _, _) = editor();
        w.app.ti.browsing = true;
        w.app.add_title_at("switch_rank_card", Time::from_secs(1.0));
        w.app.playhead = Time::from_secs(2.0);
        w.frames(4);
        assert!(w.app.ti.selected.is_some());
        let out = std::env::temp_dir().join("antoncut-titles-browser-test.png");
        match w.picture(&out) {
            Ok(()) => assert!(std::fs::metadata(&out).map(|m| m.len() > 10_000).unwrap_or(false)),
            Err(e) => eprintln!("no picture: {e}"),
        }
    }

}
