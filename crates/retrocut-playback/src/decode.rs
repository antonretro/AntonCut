//! Reads frames and audio by running ffmpeg and reading raw data from it.
//!
//! ffmpeg's `fps` filter turns any source, including variable frame rate
//! recordings, into evenly spaced frames using the real timestamps, so the
//! preview stays in sync.

use crate::plan::{Blend, Overlay, VideoSeg, VideoSource};
use retrocut_core::Time;
use retrocut_media::background;
use std::ffi::OsString;
use std::io::Read;
use std::path::Path;
use std::process::{Child, ChildStdout, Stdio};

/// Kills the ffmpeg process when dropped, so nothing is left running.
pub(crate) struct Proc(Child);

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Size to decode at: fits inside `max`, never scaled up, even numbers.
pub fn fit(w: u32, h: u32, max: (u32, u32)) -> (u32, u32) {
    if w == 0 || h == 0 {
        return max;
    }
    let s = (max.0 as f64 / w as f64).min(max.1 as f64 / h as f64);
    if s >= 1.0 {
        return (w, h);
    }
    let even = |v: f64| ((v.round() as u32).max(2)) & !1;
    (even(w as f64 * s), even(h as f64 * s))
}

/// Size of a `w`x`h` picture scaled (up or down) to fit inside `frame`,
/// like ffmpeg's `force_original_aspect_ratio=decrease`, in even numbers.
pub fn fit_inside(w: u32, h: u32, frame: (u32, u32)) -> (u32, u32) {
    if w == 0 || h == 0 {
        return frame;
    }
    let s = (frame.0 as f64 / w as f64).min(frame.1 as f64 / h as f64);
    let even = |v: f64, max: u32| (((v.round() as u32).max(2)) & !1).min(max & !1);
    (even(w as f64 * s, frame.0), even(h as f64 * s, frame.1))
}

/// ffmpeg inputs and filter graph for a transition: the outgoing clip
/// `from` and `blend.to`, both brought to `size`, mixed with ffmpeg's xfade,
/// cut to `length` starting `blend.skip` in. Inputs are numbered from
/// `first`; the result is labelled `[out]` in RGBA with a clear border, so
/// a backdrop shows around footage that doesn't fill the frame.
///
/// Used by both the preview and the export, so they always match.
pub fn blend_graph(from: Option<&VideoSource>, blend: &Blend, size: (u32, u32), fps: (u32, u32), length: Time, first: usize, out: &str) -> (Vec<OsString>, String) {
    let s = |t: Time| format!("{:.6}", t.secs().max(0.0));
    let win = s(blend.window);
    let mut args: Vec<OsString> = Vec::new();
    let mut graph = String::new();
    let (w, h) = size;
    for (k, maybe_src) in [from, blend.to.as_ref()].into_iter().enumerate() {
        let i = first + k;
        let Some(src) = maybe_src else {
            // An open edge: nothing on this side. The input keeps the
            // numbering the same; the picture for this side is made below.
            args.extend(
                ["-f", "lavfi", "-t", &win, "-i", &format!("color=c=black@0:s={w}x{h}:r={}/{}", fps.0, fps.1)]
                    .map(OsString::from),
            );
            graph += &format!("[{i}:v]nullsink;");
            continue;
        };
        let bg_speed = src
            .effects
            .iter()
            .find(|e| e.on && e.kind == "speed")
            .map_or(1.0, |e| f64::from(e.amount.clamp(0.05, 8.0)));
        if let Some(bg) = background::parse(&src.path) {
            args.extend(background::input_args_with_speed(bg, size, fps, (blend.window + Time::from_secs(0.2)).secs(), src.source_in.secs(), bg_speed));
        } else if let Some(card) = offline_card(&src.path, (src.width, src.height), fps, &s(blend.window + Time::from_secs(0.2))) {
            args.extend(card);
        } else {
            if src.still {
                args.extend(["-loop", "1", "-t"].map(OsString::from));
                args.push(s(blend.window + Time::from_secs(0.2)).into());
            } else {
                args.extend(["-ss".into(), s(src.source_in).into(), "-t".into(), OsString::from(&win)]);
            }
            args.push("-i".into());
            args.push(src.path.clone().into());
        }
        // With no footage before the cut, hold the first frame until it starts.
        let lead = if src.still { Time::ZERO } else { -src.source_in.min(Time::ZERO) };
        let flags = if src.width > 0 && src.width < 640 { "neighbor" } else { "lanczos" };
        let grade = src.grade_filter(size, fps, &format!("x{i}"));
        let input = format!("[{i}:v]fps={}/{}", fps.0, fps.1);
        let foreground = format!("scale={w}:{h}:force_original_aspect_ratio=decrease:flags={flags},setsar=1,{grade}");
        if let Some(amount) = retrocut_core::effects::backdrop_blur(&src.effects) {
            let shadow = retrocut_core::effects::shadow_filter(&src.effects, size, &format!("x{i}bg"))
                .map(|s| format!(",{s}")).unwrap_or_default();
            let foreground = format!("{foreground}format=rgba{shadow}");
            graph += &fitted_backdrop(&input, &format!("x{i}bg"), &foreground, size, amount);
            graph += ",format=gbrap,";
        } else {
            graph += &format!(
                "{input},{foreground}format=gbrap,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black@0,"
            );
        }
        graph += &format!(
            "tpad=start_mode=clone:start_duration={}:stop_mode=clone:stop_duration={win},\
             trim=duration={win},setpts=PTS-STARTPTS[x{i}];",
            s(lead)
        );
    }
    // A look rebuilt from a Resolve Fusion template is its own small graph;
    // the rest are ffmpeg's xfade looks.
    let (mut a, mut b) = (format!("x{first}"), format!("x{}", first + 1));
    // On an open edge the empty side is the same picture made fully clear.
    // Fading to transparent black instead would blend black into the
    // colours and darken the clip as it fades.
    match (from.is_some(), blend.to.is_some()) {
        (true, false) => {
            graph += &clear_copy(&a, &format!("{a}v"), &b);
            a = format!("{a}v");
        }
        (false, true) => {
            graph += &clear_copy(&b, &format!("{b}v"), &a);
            b = format!("{b}v");
        }
        _ => {}
    }
    let mix = retrocut_core::fusion_fx::graph(&blend.kind, &a, &b, size, fps, blend.window.secs()).unwrap_or_else(|| format!("[{a}][{b}]xfade=transition={}:duration={win}:offset=0", blend.kind));
    graph += &format!("{mix},trim=start={}:duration={},setpts=PTS-STARTPTS,format=rgba[{out}]", s(blend.skip), s(length));
    (args, graph)
}

/// Filter text that splits `[picture]` into `[kept]` and `[clear]`, a copy
/// with the same colours made fully see-through.
fn clear_copy(picture: &str, kept: &str, clear: &str) -> String {
    format!("[{picture}]split[{kept}][{clear}c];[{clear}c]colorchannelmixer=aa=0[{clear}];")
}

fn secs(t: Time) -> String {
    format!("{:.6}", t.secs().max(0.0))
}

/// Whether a clip's file can't be found (moved, renamed, or on a drive that
/// isn't plugged in).
pub fn is_offline(path: &Path) -> bool {
    !path.is_file() && !background::is_generated(path)
}

/// ffmpeg input that stands in for a file that can't be found: a dark red
/// "Media offline" card, `len` seconds long. `None` when the file is there.
/// So one missing file never stops the viewer or an export.
fn offline_card(path: &Path, size: (u32, u32), fps: (u32, u32), len: &str) -> Option<Vec<OsString>> {
    if !is_offline(path) {
        return None;
    }
    let (w, h) = if size.0 >= 16 && size.1 >= 16 { size } else { (1280, 720) };
    let mut card = format!("color=c=0x5c1215:s={w}x{h}:r={}/{}", fps.0.max(1), fps.1.max(1));
    // The words need a font file; without one the card is plain.
    let font = Path::new("C:/Windows/Fonts/arialbd.ttf");
    if font.is_file() {
        card += ",drawtext=fontfile='C\\:/Windows/Fonts/arialbd.ttf':text='Media offline':fontcolor=white:fontsize=h/9:x=(w-text_w)/2:y=(h-text_h)/2";
    }
    Some(["-f", "lavfi", "-t", len, "-i", &card].map(OsString::from).to_vec())
}

fn speed_of(effects: &[retrocut_core::Effect]) -> f64 {
    let raw = effects
        .iter()
        .find(|e| e.on && e.kind == "speed")
        .map_or(1.0, |e| f64::from(e.amount));
    if raw < 0.0 {
        raw.clamp(-8.0, -0.1)
    } else {
        raw.clamp(0.1, 8.0)
    }
}

fn video_speed_filter(speed: f64) -> String {
    if (speed - 1.0).abs() < 0.01 {
        return String::new();
    }
    let abs = speed.abs().clamp(0.1, 8.0);
    if speed < 0.0 {
        format!("setpts=(PTS-STARTPTS)/{abs:.4},reverse,setpts=PTS-STARTPTS,")
    } else {
        format!("setpts=(PTS-STARTPTS)/{abs:.4},")
    }
}

/// Input arguments for one source, `len` long from its `source_in`. A
/// built-in background is drawn at `frame`, the size it will be shown at.
fn source_input(src: &VideoSource, len: Time, fps: (u32, u32), frame: (u32, u32)) -> Vec<OsString> {
    if let Some(bg) = background::parse(&src.path) {
        let bg_speed = speed_of(&src.effects).abs();
        return background::input_args_with_speed(bg, frame, fps, len.secs(), src.source_in.secs(), bg_speed);
    }
    if let Some(card) = offline_card(&src.path, (src.width, src.height), fps, &secs(len)) {
        return card;
    }
    let mut args: Vec<OsString> = Vec::new();
    if src.still {
        args.extend(["-loop", "1", "-t"].map(OsString::from));
        args.push(secs(len).into());
    } else {
        let spd = speed_of(&src.effects).abs();
        let src_len = Time::from_secs(len.secs() * spd);
        args.extend(["-ss".into(), secs(src.source_in).into(), "-t".into(), secs(src_len).into()]);
    }
    args.push("-i".into());
    args.push(src.path.clone().into());
    args
}

fn even(v: f32) -> u32 {
    ((v.round() as u32).max(2)) & !1
}

/// Fill the frame with a darker, blurred copy at quarter resolution.
fn backdrop_chain(size: (u32, u32), amount: f32) -> String {
    let (w, h) = size;
    let (qw, qh) = (even(w as f32 / 4.0).max(8), even(h as f32 / 4.0).max(8));
    let usual = (qw.min(qh) / 36).max(1) as f32;
    let radius = (usual * amount * 2.0).round() as u32;
    format!(
        "scale={qw}:{qh}:force_original_aspect_ratio=increase:flags=bilinear,crop={qw}:{qh},boxblur={radius}:2,\
         colorchannelmixer=rr=0.7:gg=0.7:bb=0.7,scale={w}:{h}:flags=bilinear,setsar=1,format=rgba"
    )
}

fn fitted_backdrop(input: &str, tag: &str, foreground: &str, size: (u32, u32), amount: f32) -> String {
    let background = backdrop_chain(size, amount);
    format!(
        "{input},split[{tag}back][{tag}front];\
         [{tag}back]{background}[{tag}blur];\
         [{tag}front]{foreground}[{tag}sharp];\
         [{tag}blur][{tag}sharp]overlay=(W-w)/2:(H-h)/2:format=rgb,format=rgba"
    )
}

/// The filters for one moved clip, ending in `[{label}]`, and the overlay
/// that puts it on `[{under}]` as `[{out}]`.
/// Opacity keyframes that only fade fully in (0 to 1) and then, maybe, fully
/// out (1 to 0) as ffmpeg alpha fades, timed from the segment start
/// (`offset` seconds into the clip). `None` for anything else (partial
/// opacity, fading in twice), which needs the exact per-pixel formula.
/// The fades are straight lines; at the usual fifth of a second the easing
/// can't be seen.
fn whole_fades(m: &retrocut_core::motion::Motion, offset: f64) -> Option<String> {
    let full = |v: f32| v <= 0.001 || v >= 0.999;
    if !m.keys.iter().all(|k| full(k.value.opacity)) {
        return None;
    }
    let mut out = String::new();
    let (mut faded_in, mut faded_out) = (false, false);
    for w in m.keys.windows(2) {
        let (a, b) = (w[0].value.opacity >= 0.5, w[1].value.opacity >= 0.5);
        if a == b {
            continue;
        }
        // A hold stays put, then changes at once at the next keyframe.
        let (start, len) = if w[0].ease == retrocut_core::Ease::Hold {
            (w[1].at.secs() - offset - 0.001, 0.001)
        } else {
            (w[0].at.secs() - offset, (w[1].at.secs() - w[0].at.secs()).max(0.001))
        };
        // The segment starts after this fade ended: in, nothing to do; out,
        // hidden from the start.
        if start + len <= 0.0 {
            if b {
                faded_in = true;
            } else {
                faded_out = true;
                // Hidden from the very first frame (a fade starting at 0
                // still shows frame 0 whole).
                out += ",colorchannelmixer=aa=0";
            }
            continue;
        }
        // The segment starts part-way through a fade: keep it exact.
        if start < 0.0 {
            return None;
        }
        if b {
            // A fade in hides everything before it, so only one, first.
            if faded_in || faded_out {
                return None;
            }
            faded_in = true;
            out += &format!(",fade=t=in:st={start:.4}:d={len:.4}:alpha=1");
        } else {
            if faded_out {
                return None;
            }
            faded_out = true;
            out += &format!(",fade=t=out:st={start:.4}:d={len:.4}:alpha=1");
        }
    }
    // Starting hidden with no fade in would show the picture: keep it exact.
    if m.keys.first().is_some_and(|k| k.value.opacity < 0.5) && !faded_in {
        return None;
    }
    Some(out)
}

fn overlay_chain(o: &Overlay, size: (u32, u32), fps: (u32, u32), len: Time, input: usize, under: &str, out: &str) -> String {
    let (w, h) = size;
    let m = &o.motion;
    let now = m.at(o.offset);
    let (fw, fh) = fit_inside(o.src.width, o.src.height, size);
    let flags = if o.src.width > 0 && o.src.width < 640 { "neighbor" } else { "lanczos" };
    let grade = o.src.grade_filter(size, fps, &format!("o{input}"));
    let spd = if !o.src.still && background::parse(&o.src.path).is_none() {
        video_speed_filter(speed_of(&o.src.effects))
    } else {
        String::new()
    };
    let mut f = format!(
        "[{input}:v]{spd}fps={}/{},trim=duration={},setpts=PTS-STARTPTS",
        fps.0, fps.1, secs(len)
    );
    let orig_under = under;
    let backdrop_under = format!("o{input}under");
    let under = if let Some(amount) = retrocut_core::effects::backdrop_blur(&o.src.effects) {
        let background = backdrop_chain(size, amount);
        f += &format!(
            ",split[o{input}back][o{input}front];\
             [o{input}back]{background}[o{input}blur];\
             [{orig_under}][o{input}blur]overlay=format=rgb,format=rgba[{backdrop_under}];[o{input}front]"
        );
        &backdrop_under
    } else {
        f += ",";
        under
    };
    f += &format!("scale={fw}:{fh}:force_original_aspect_ratio=decrease:flags={flags},format=rgba,pad={fw}:{fh}:(ow-iw)/2:(oh-ih)/2:color=black@0,setsar=1,{grade}format=rgba");
    if let Some(key) = o.src.effects.iter().find(|effect| effect.on && effect.is_chroma_key()) {
        let (color, spill) = if key.kind == "green-screen" { ("0x00ff00", "green") } else { ("0x0000ff", "blue") };
        let similarity = 0.10 + 0.22 * key.amount.clamp(0.0, 1.0);
        f += &format!(",chromakey={color}:{similarity:.4}:0.04,despill=type={spill}:mix=0.15");
    }
    // Crop (as it is at the segment's start).
    // Each side up to 98%, and never all of the picture across or down.
    let [cl, ct, cr, cb] = now.crop.map(|c| c.clamp(0.0, 0.98));
    let fit2 = |a: f32, b: f32| if a + b > 0.98 { (a * 0.98 / (a + b), b * 0.98 / (a + b)) } else { (a, b) };
    let ((cl, cr), (ct, cb)) = (fit2(cl, cr), fit2(ct, cb));
    let (cw, ch) = ((fw as f32 * (1.0 - cl - cr)).max(2.0), (fh as f32 * (1.0 - ct - cb)).max(2.0));
    if cl + ct + cr + cb > 0.0 {
        f += &format!(",crop={}:{}:{}:{}", even(cw), even(ch), (fw as f32 * cl).round() as u32, (fh as f32 * ct).round() as u32);
    }
    let animated = m.is_animated();
    // Mirror (as it is at the segment's start).
    if now.flip[0] {
        f += ",hflip";
    }
    if now.flip[1] {
        f += ",vflip";
    }
    // See-through.
    let opacity = m.expr(o.offset, "T", |t| t.opacity);
    if animated && m.keys.iter().any(|k| k.value.opacity != m.keys[0].value.opacity) {
        // A fade fully in and/or fully out uses ffmpeg's own alpha fade, many
        // times quicker than working out a formula for every pixel (geq).
        match whole_fades(m, o.offset) {
            Some(fades) => f += &fades,
            None => f += &format!(",geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='alpha(X,Y)*clip({opacity},0,1)'"),
        }
    } else if now.opacity < 0.999 {
        f += &format!(",colorchannelmixer=aa={:.4}", now.opacity.clamp(0.0, 1.0));
    }
    // Size.
    // Size: width by `scale`, height by `scale × stretch`.
    let scale = m.expr(o.offset, "t", |t| t.scale.max(0.01));
    let scale_h = m.expr(o.offset, "t", |t| t.scale.max(0.01) * t.stretch.max(0.01));
    let (sx, sy) = (now.scale.max(0.01), now.scale.max(0.01) * now.stretch.max(0.01));
    // A still picture zoomed far past the screen: enlarge only the part that
    // shows, so a 16x zoom doesn't make a frame gigabytes big.
    let geometry_changes = animated && m.keys.iter().any(|k| {
        let first = &m.keys[0].value;
        k.value.pos != first.pos || k.value.scale != first.scale || k.value.stretch != first.stretch
            || k.value.rotation != first.rotation || k.value.crop != first.crop || k.value.flip != first.flip
    });
    let moves = geometry_changes || now.rotation.abs() > 1e-3 || o.src.effects.iter().any(|e| e.on && e.moves_overlay());
    let shadowed = retrocut_core::effects::shadow_filter(&o.src.effects, size, "x").is_some();
    let mut placed = None;
    if !moves && !shadowed && (cw * sx > w as f32 + 1.0 || ch * sy > h as f32 + 1.0) {
        let (big_w, big_h) = (cw * sx, ch * sy);
        let left = w as f32 / 2.0 + now.pos[0] * w as f32 - big_w / 2.0;
        let top = h as f32 / 2.0 + now.pos[1] * h as f32 - big_h / 2.0;
        // The source pixels that land on screen, with a little margin.
        let span = |start: f32, screen: f32, scale: f32, len: f32| {
            let a = ((-start).max(0.0) / scale - 2.0).floor().clamp(0.0, len - 2.0);
            let b = ((screen - start).min(len * scale) / scale + 2.0).ceil().clamp(a + 2.0, len);
            (a, b)
        };
        let (x0, x1) = span(left, w as f32, sx, cw);
        let (y0, y1) = span(top, h as f32, sy, ch);
        if o.src.width > 0
            && o.src.height > 0
            && (cl + ct + cr + cb == 0.0)
            && !now.flip[0]
            && !now.flip[1]
            && o.src.effects.iter().all(|e| !e.on || !e.is_chroma_key())
        {
            // Crop directly from the native-resolution (or proxy-scaled) input using
            // FFmpeg `iw`/`ih` expressions before scaling or running grade/blur effects,
            // so any zoomed clip (>100%, including 200%) keeps full source sharpness and
            // smooth blur instead of blurring a tiny fitted preview and upscaling it.
            let fx0 = (x0 / fw.max(1) as f32).clamp(0.0, 1.0);
            let fy0 = (y0 / fh.max(1) as f32).clamp(0.0, 1.0);
            let fw_frac = ((x1 - x0) / fw.max(1) as f32).clamp(1e-4, (1.0 - fx0).max(1e-4));
            let fh_frac = ((y1 - y0) / fh.max(1) as f32).clamp(1e-4, (1.0 - fy0).max(1e-4));
            let out_w = even((x1 - x0) * sx);
            let out_h = even((y1 - y0) * sy);
            f = format!(
                "[{input}:v]{spd}fps={}/{},trim=duration={},setpts=PTS-STARTPTS",
                fps.0, fps.1, secs(len)
            );
            if let Some(amount) = retrocut_core::effects::backdrop_blur(&o.src.effects) {
                let background = backdrop_chain(size, amount);
                f += &format!(
                    ",split[o{input}back][o{input}front];\
                     [o{input}back]{background}[o{input}blur];\
                     [{orig_under}][o{input}blur]overlay=format=rgb,format=rgba[{backdrop_under}];[o{input}front]"
                );
            } else {
                f += ",";
            }
            f += &format!(
                "crop=w='max(2,min(iw,trunc(iw*{fw_frac:.6}/2)*2))':h='max(2,min(ih,trunc(ih*{fh_frac:.6}/2)*2))':x='min(iw-ow,trunc(iw*{fx0:.6}/2)*2)':y='min(ih-oh,trunc(ih*{fy0:.6}/2)*2)',scale={out_w}:{out_h}:flags={flags},setsar=1,{grade}format=rgba"
            );
            if animated && m.keys.iter().any(|k| k.value.opacity != m.keys[0].value.opacity) {
                match whole_fades(m, o.offset) {
                    Some(fade) => f += &fade,
                    None => f += &format!(",geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='alpha(X,Y)*clip({opacity},0,1)'"),
                }
            } else if now.opacity < 0.999 {
                f += &format!(",colorchannelmixer=aa={:.4}", now.opacity.clamp(0.0, 1.0));
            }
            placed = Some((left + x0 * sx, top + y0 * sy));
        } else {
            f += &format!(",crop={}:{}:{}:{}", (x1 - x0) as u32, (y1 - y0) as u32, x0 as u32, y0 as u32);
            f += &format!(",scale={}:{}:flags={flags}", ((x1 - x0) * sx).round().max(2.0) as u32, ((y1 - y0) * sy).round().max(2.0) as u32);
            placed = Some((left + x0 * sx, top + y0 * sy));
        }
    } else if animated && m.keys.iter().any(|k| k.value.scale != m.keys[0].value.scale || k.value.stretch != m.keys[0].value.stretch) {
        // The size changes every frame, but the filters after this one (the
        // shadow, the turn, the overlay) are set up for the first frame's
        // size: a picture that starts small and grows was cut down to that
        // first size. So each frame is centred on a canvas as big as the
        // picture ever gets, which never changes size.
        let most_w = m.keys.iter().map(|k| k.value.scale.max(0.01)).fold(sx, f32::max);
        let most_h = m.keys.iter().map(|k| k.value.scale.max(0.01) * k.value.stretch.max(0.01)).fold(sy, f32::max);
        let (canvas_w, canvas_h) = (even(cw * most_w + 2.0), even(ch * most_h + 2.0));
        // Sizes are whole pixels (even ones, here), so a slow zoom holds still
        // for frames and then jumps 2 px: it looks stepped. A slow one is
        // drawn 4x bigger, where it can grow in quarter steps, and averaged
        // back down, so its edges move a little every frame. (Measured on a
        // card growing 0.50 to 0.53 of the frame over 2.5 s: still on 18 of
        // 29 frames before, 1 of 29 after.) A fast pop already moves several
        // pixels a frame and skips the cost.
        let px_per_frame = m
            .keys
            .windows(2)
            .map(|k| {
                let ds = ((k[1].value.scale - k[0].value.scale).abs() as f64) * cw.max(ch) as f64;
                let dt = (k[1].at.secs() - k[0].at.secs()).max(1e-3) * fps.0 as f64 / fps.1.max(1) as f64;
                ds / dt
            })
            .filter(|v| *v > 1e-6)
            .fold(f64::INFINITY, f64::min);
        let ss = if px_per_frame < 2.5 { if canvas_w.max(canvas_h) <= 1400 { 4 } else { 2 } } else { 1 };
        if ss > 1 {
            f += &format!(
                ",premultiply=inplace=1,scale=w='max(2,trunc({ss}*{cw:.1}*({scale})))':h='max(2,trunc({ss}*{ch:.1}*({scale_h})))':eval=frame:flags=bicubic,\
                 pad=w={}:h={}:x='(ow-iw)/2':y='(oh-ih)/2':color=black@0:eval=frame,scale={canvas_w}:{canvas_h}:flags=area,unpremultiply=inplace=1",
                canvas_w * ss,
                canvas_h * ss
            );
        } else {
            f += &format!(
                ",scale=w='max(2,trunc({cw:.1}*({scale})/2)*2)':h='max(2,trunc({ch:.1}*({scale_h})/2)*2)':eval=frame:flags=bilinear,\
                 pad=w={canvas_w}:h={canvas_h}:x='(ow-iw)/2':y='(oh-ih)/2':color=black@0:eval=frame"
            );
        }
    } else if (sx - 1.0).abs() > 1e-4 || (sy - 1.0).abs() > 1e-4 {
        f += &format!(",scale={}:{}:flags={flags}", even(cw * sx), even(ch * sy));
    }
    // Turn, on a canvas big enough for any angle.
    let rotation = m.expr(o.offset, "t", |t| t.rotation);
    if animated && m.keys.iter().any(|k| k.value.rotation != m.keys[0].value.rotation) || now.rotation.abs() > 1e-3 {
        let d = even((cw * cw + ch * ch).sqrt() * m.max_scale().max(sx).max(sy) + 4.0);
        f += &format!(",rotate=a='({rotation})*PI/180':ow={d}:oh={d}:c=black@0");
    }
    // The drop shadow goes on last, so it matches the picture as it is
    // moved, sized and turned on screen.
    if let Some(shadow) = retrocut_core::effects::shadow_filter(&o.src.effects, size, &format!("o{input}")) {
        f += ",";
        f += &shadow;
    }
    f += &format!("[o{input}];");
    let (ox, oy, eval) = if let Some((px, py)) = placed {
        (format!("{px:.2}"), format!("{py:.2}"), "init")
    } else {
        let mut x = m.expr(o.offset, "t", |t| t.pos[0]);
        let mut y = m.expr(o.offset, "t", |t| t.pos[1]);
        let movement = o.src.effects.iter().find(|effect| effect.on && effect.moves_overlay());
        if let Some(effect) = movement {
            let time = format!("(t+{:.6})", o.src.source_in.secs());
            let amount = f64::from(effect.amount.clamp(0.0, 1.0)) * 0.025;
            let (phase, horizontal, vertical) = if effect.kind == "float" {
                (time, 2.1, 2.8)
            } else {
                (format!("(floor({time}*9)/9)"), 29.0, 31.0)
            };
            x = format!("({x})+{amount:.5}*sin({phase}*{horizontal})");
            y = format!("({y})+{amount:.5}*cos({phase}*{vertical})");
        }
        let eval = if animated || movement.is_some() { "frame" } else { "init" };
        (
            format!("'{w}/2+({x})*{w}-overlay_w/2'"),
            format!("'{h}/2+({y})*{h}-overlay_h/2'"),
            eval,
        )
    };
    f += &format!("[{under}][o{input}]overlay=x={ox}:y={oy}:eval={eval}:format=auto,format=rgba[{out}]");
    f
}

fn overlay_with_blend(
    o: &Overlay,
    ob: &crate::plan::OverlayBlend,
    size: (u32, u32),
    fps: (u32, u32),
    len: Time,
    first_input: usize,
    under: &str,
    out: &str,
) -> (Vec<OsString>, String, usize) {
    let (w, h) = size;
    let win = ob.window;
    let win_s = secs(win);
    let mut args = source_input(&o.src, win, fps, size);
    let mut n = first_input + 1;
    let blank_in = n;
    n += 1;
    // The empty canvas the clip is placed on. `format=rgba` has to be part
    // of the source itself: without it ffmpeg hands the canvas over without
    // its see-through channel, as solid black, and fading the clip then
    // fades that black over everything below it.
    args.extend(
        ["-f", "lavfi", "-t", &win_s, "-i", &format!("color=c=black@0:s={w}x{h}:r={}/{},format=rgba", fps.0, fps.1)]
            .map(OsString::from),
    );
    let mut g = format!("[{blank_in}:v]format=gbrap,setpts=PTS-STARTPTS,split[ob{first_input}a][ob{first_input}b];");
    let pos_a = format!("opos{first_input}a");
    let mut o_plain = o.clone();
    o_plain.blend = None;
    g += &overlay_chain(&o_plain, size, fps, win, first_input, &format!("ob{first_input}a"), &pos_a);
    g += ";";
    let (src_a, src_b) = if let Some(to_ov) = &ob.to {
        let to_in = n;
        n += 1;
        args.extend(source_input(&to_ov.src, win, fps, size));
        let pos_b = format!("opos{first_input}b");
        g += &overlay_chain(to_ov, size, fps, win, to_in, &format!("ob{first_input}b"), &pos_b);
        g += ";";
        (pos_a, pos_b)
    } else {
        // An open edge: fade against a clear copy of the clip itself (see
        // `clear_copy`); the blank canvas's second half is not needed.
        let (kept, clear) = (format!("{pos_a}v"), format!("{pos_a}z"));
        g += &format!("[ob{first_input}b]nullsink;");
        g += &clear_copy(&pos_a, &kept, &clear);
        if ob.edge == retrocut_core::TransitionEdge::Start {
            (clear, kept)
        } else {
            (kept, clear)
        }
    };
    g += &format!("[{src_a}]format=gbrap[{src_a}g];[{src_b}]format=gbrap[{src_b}g];");
    let (ga, gb) = (format!("{src_a}g"), format!("{src_b}g"));
    let mix = retrocut_core::fusion_fx::graph(&ob.kind, &ga, &gb, size, fps, win.secs())
        .unwrap_or_else(|| format!("[{ga}][{gb}]xfade=transition={}:duration={win_s}:offset=0", ob.kind));
    let tr = format!("otr{first_input}");
    g += &format!(
        "{mix},trim=start={}:duration={},setpts=PTS-STARTPTS,format=rgba[{tr}];\
         [{under}][{tr}]overlay=0:0:format=auto,format=rgba[{out}]",
        secs(ob.skip),
        secs(len)
    );
    (args, g, n - first_input)
}

/// ffmpeg inputs and filter graph that draw one segment at `size`: the
/// picture underneath (a clip, a transition, or nothing), then each moved
/// clip on top. Inputs are numbered from `first`; the result is `[{out}]`
/// in RGBA, clear where nothing is drawn. Returns the inputs, the graph and
/// how many inputs it used.
///
/// Used by both the preview and the export, so they always match.
pub fn segment_graph(seg: &VideoSeg, size: (u32, u32), fps: (u32, u32), first: usize, out: &str) -> (Vec<OsString>, String, usize) {
    let (w, h) = size;
    let (fps_n, fps_d) = fps;
    let len = seg.end - seg.start;
    let l = secs(len);
    let mut args: Vec<OsString> = Vec::new();
    let mut graph = String::new();
    let mut n = first;
    let base = if seg.overlays.is_empty() { out.to_string() } else { format!("b{first}") };
    match (&seg.source, &seg.blend) {
        (from, Some(blend)) => {
            let (inputs, g) = blend_graph(from.as_ref(), blend, size, fps, len, n, &base);
            args.extend(inputs);
            graph += &g;
            n += 2;
        }
        (Some(src), None) => {
            args.extend(source_input(src, len, fps, size));
            // Small (retro) sources are scaled up with sharp pixels.
            let flags = if src.width > 0 && src.width < 640 { "neighbor" } else { "lanczos" };
            let grade = src.grade_filter(size, fps, &format!("v{n}"));
            let spd = if !src.still && background::parse(&src.path).is_none() {
                video_speed_filter(speed_of(&src.effects))
            } else {
                String::new()
            };
            let shadow = retrocut_core::effects::shadow_filter(&src.effects, size, &format!("v{n}"));
            let amount = retrocut_core::effects::backdrop_blur(&src.effects)
                .or_else(|| (seg.blur_behind && fit_inside(src.width, src.height, size) != size
                    && !background::is_generated(&src.path)).then_some(0.5));
            if let Some(amount) = amount {
                let foreground_shadow = shadow.as_ref().map(|s| format!(",{s}")).unwrap_or_default();
                let foreground = format!(
                    "scale={w}:{h}:force_original_aspect_ratio=decrease:flags={flags},setsar=1,{grade}format=rgba{foreground_shadow}"
                );
                let input = format!("[{n}:v]{spd}fps={fps_n}/{fps_d},setpts=PTS-STARTPTS,setsar=1");
                let fitted = fitted_backdrop(&input, &format!("v{n}bg"), &foreground, size, amount);
                graph += &format!("{fitted},trim=duration={l},setpts=PTS-STARTPTS[{base}]");
            } else {
                // A drop shadow on a clip that doesn't fill the frame falls
                // on what is around it, and is cut back to the frame.
                let shadow = shadow.map(|s| format!("{s},crop={w}:{h},")).unwrap_or_default();
                graph += &format!(
                    "[{n}:v]{spd}fps={fps_n}/{fps_d},setpts=PTS-STARTPTS,scale={w}:{h}:force_original_aspect_ratio=decrease:flags={flags},\
                     setsar=1,{grade}format=rgba,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black@0,{shadow}\
                     trim=duration={l},setpts=PTS-STARTPTS[{base}]"
                );
            }
            n += 1;
        }
        _ => {
            args.extend(["-f", "lavfi", "-t", &l, "-i", &format!("color=c=black@0:s={w}x{h}:r={fps_n}/{fps_d},format=rgba")].map(OsString::from));
            graph += &format!("[{n}:v]setsar=1,setpts=PTS-STARTPTS[{base}]");
            n += 1;
        }
    }
    let mut under = base;
    for (k, o) in seg.overlays.iter().enumerate() {
        // Named by the segment's first input and the layer's place, which
        // stays unique even for FX layers, which take no input.
        let next = if k + 1 == seg.overlays.len() { out.to_string() } else { format!("u{first}k{k}") };
        graph += ";";
        if retrocut_core::effects::is_layer(&o.src.path) {
            // An FX layer has no picture: everything drawn so far, below it,
            // goes through its effects; nothing above it does.
            let fx = retrocut_core::effects::filter_at(&o.src.effects, size, fps, o.src.source_in.secs(), &format!("l{first}k{k}")).unwrap_or_else(|| "null".into());
            graph += &format!("[{under}]{fx},format=rgba[{next}]");
        } else if let Some(ob) = &o.blend {
            let (inputs, g, used) = overlay_with_blend(o, ob, size, fps, len, n, &under, &next);
            args.extend(inputs);
            graph += &g;
            n += used;
        } else {
            // A still picture with a slow move: drawn exactly by AntonCut
            // (see `still_motion`) and played as a plain video overlay.
            let exact = crate::still_motion::prepare(o, size, fps, len);
            let o = exact.as_ref().unwrap_or(o);
            args.extend(source_input(&o.src, len, fps, size));
            graph += &overlay_chain(o, size, fps, len, n, &under, &next);
            n += 1;
        }
        under = next;
    }
    (args, graph, n - first)
}

pub struct VideoJob<'a> {
    pub path: &'a Path,
    pub still: bool,
    /// Source time of the first frame wanted.
    pub source_time: Time,
    pub length: Time,
    /// Size of the source, used to decide on hardware decoding.
    pub source_size: (u32, u32),
    /// Size of the frames handed back.
    pub out: (u32, u32),
    pub fps: (u32, u32),
    /// A transition: `path`/`source_time` are the outgoing clip at the start
    /// of the transition, and `out` must be the frame shape.
    pub blend: Option<(Option<&'a VideoSource>, &'a Blend)>,
    /// The clip's grade filters (ignored for transitions, which carry their own).
    pub grade: Option<&'a retrocut_core::Grade>,
    /// The clip's effects, run after the grade (ignored like the grade).
    pub effects: &'a [retrocut_core::Effect],
    /// A segment with moved clips on top, already started where wanted:
    /// drawn whole at `out` (the frame shape) by [`segment_graph`].
    pub layered: Option<&'a VideoSeg>,
}

/// Decodes RGBA frames and hands each to `on_frame(index, pixels)`. Stops at
/// the end of `length`, the end of the file, or when `on_frame` returns false.
/// Returns how many frames were handed over.
/// Whether decoding on the graphics card is worth its start-up cost for a job
/// of this size and length.
///
/// Setting up the card's decoder takes about a third of a second every time
/// ffmpeg starts. Measured on a 12-thread PC with an NVIDIA card (seek to one
/// frame, scaled to the preview): 1080p 0.64 s on the card against 0.29 s on
/// the processor, 1440p 0.71 s against 0.43 s, 4K 1.02 s against 0.46 s. So a
/// short job (a scrubbed frame, a small burst) is always quicker on the
/// processor. Over a long run the card wins from 720p up: 600 frames of 1080p
/// took 1.3 s on the card and 2.7 s on the processor. `antoncut-bench`
/// measures the result.
pub fn hardware_pays(source_size: (u32, u32), length: Time) -> bool {
    length.secs() > 1.0 && source_size.0 * source_size.1 >= 1280 * 720
}

pub fn decode_video(job: &VideoJob, on_frame: impl FnMut(u64, Vec<u8>) -> bool) -> std::io::Result<u64> {
    let mut cmd = retrocut_media::command("ffmpeg");
    // Preview graphs run beside the editor. Avoid spawning a worker per CPU
    // for every small paused frame; the export path has its own settings.
    // Playing a shot of several layers is the heaviest preview work: give
    // it more threads (a paused frame keeps 2). On the Top 10, 3-layer shots
    // went from 42-56 to 62-84 fps. RC_LAYER_THREADS sets it by hand, for
    // measuring with the heavy_fps example.
    let threads = match job.layered {
        Some(seg) if job.length.secs() > 0.5 => std::env::var("RC_LAYER_THREADS").ok().and_then(|v| v.parse().ok()).unwrap_or(2 + 2 * seg.overlays.len().min(2)),
        _ => 2,
    }
    .to_string();
    cmd.args(["-v", "error", "-nostdin", "-filter_threads", &threads, "-filter_complex_threads", &threads]);
    if let Some(seg) = job.layered {
        let (inputs, graph, _) = segment_graph(seg, job.out, job.fps, 0, "out");
        cmd.args(inputs).args(["-filter_complex", &graph, "-map", "[out]"]);
        cmd.args(["-t", &secs(job.length), "-pix_fmt", "rgba", "-f", "rawvideo", "-"]);
        return run_frames(cmd, job.out, on_frame);
    }
    if let Some((from, blend)) = job.blend {
        let (inputs, graph) = blend_graph(from, blend, job.out, job.fps, job.length, 0, "out");
        cmd.args(inputs).args(["-filter_complex", &graph, "-map", "[out]"]);
        cmd.args(["-pix_fmt", "rgba", "-f", "rawvideo", "-"]);
        return run_frames(cmd, job.out, on_frame);
    }
    if let Some(bg) = background::parse(job.path) {
        cmd.args(background::input_args(bg, job.out, job.fps, job.length.secs(), job.source_time.secs()));
    } else if let Some(card) = offline_card(job.path, job.source_size, job.fps, &secs(job.length)) {
        cmd.args(card);
    } else {
        if hardware_pays(job.source_size, job.length) && !job.still {
            cmd.args(["-hwaccel", "auto"]);
        }
        if job.still {
            cmd.args(["-loop", "1"]);
        } else {
            cmd.args(["-ss", &format!("{:.6}", job.source_time.secs().max(0.0))]);
        }
        cmd.arg("-i").arg(job.path);
    }
    cmd.args(["-t", &format!("{:.6}", job.length.secs())]);
    // A graded source is scaled the way the export scales it, so it matches.
    // Moving effects read the source's own time, as in the export.
    let start = job.source_time.secs();
    let look: Vec<String> = [job.grade.and_then(|g| g.filter(job.out, "g")), retrocut_core::effects::filter_at(job.effects, job.out, job.fps, start, "g")].into_iter().flatten().collect();
    let (flags, grade) = if look.is_empty() {
        ("", String::new())
    } else {
        (if job.source_size.0 > 0 && job.source_size.0 < 640 { ":flags=neighbor" } else { ":flags=lanczos" }, format!(",{}", look.join(",")))
    };
    let spd = if !job.still && background::parse(job.path).is_none() {
        video_speed_filter(speed_of(job.effects))
    } else {
        String::new()
    };
    cmd.args(["-an", "-sn", "-vf", &format!("{spd}fps={}/{},setpts=PTS-STARTPTS,scale={}:{}:force_original_aspect_ratio=decrease{flags},pad={}:{}:(ow-iw)/2:(oh-ih)/2:color=black@0{grade}", job.fps.0, job.fps.1, job.out.0, job.out.1, job.out.0, job.out.1)]);
    cmd.args(["-pix_fmt", "rgba", "-f", "rawvideo", "-"]);
    run_frames(cmd, job.out, on_frame)
}

fn run_frames(mut cmd: std::process::Command, out_size: (u32, u32), mut on_frame: impl FnMut(u64, Vec<u8>) -> bool) -> std::io::Result<u64> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut proc = Proc(cmd.spawn()?);
    let mut out = proc.0.stdout.take().expect("stdout is piped");
    let size = out_size.0 as usize * out_size.1 as usize * 4;
    let mut n = 0;
    loop {
        let mut frame = vec![0u8; size];
        if out.read_exact(&mut frame).is_err() {
            break; // end of the stream
        }
        n += 1;
        if !on_frame(n - 1, frame) {
            break;
        }
    }
    Ok(n)
}

/// A stream of stereo f32 samples from one file.
pub(crate) struct AudioReader {
    _proc: Proc,
    out: ChildStdout,
    done: bool,
    bytes: Vec<u8>,
    /// What it reads, so a finished clip's reader can carry on into the next
    /// clip of the same recording instead of starting ffmpeg again.
    pub(crate) path: std::path::PathBuf,
    pub(crate) effects: Option<String>,
    rate: u32,
    start: Time,
    frames: i64,
}

impl AudioReader {
    /// `effects` is an ffmpeg audio filter chain for the clip (noise
    /// removal, EQ ...), run before the sound is handed over.
    pub fn open(path: &Path, source_time: Time, rate: u32, effects: Option<&str>) -> std::io::Result<AudioReader> {
        let mut cmd = retrocut_media::command("ffmpeg");
        cmd.args(["-v", "error", "-nostdin", "-ss", &format!("{:.6}", source_time.secs().max(0.0))]);
        cmd.arg("-i").arg(path);
        cmd.args(["-vn", "-sn"]);
        if let Some(f) = effects {
            cmd.args(["-af", f]);
        }
        cmd.args(["-ac", "2", "-ar", &rate.to_string(), "-f", "f32le", "-"]);
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut proc = Proc(cmd.spawn()?);
        let out = proc.0.stdout.take().expect("stdout is piped");
        Ok(AudioReader {
            _proc: proc,
            out,
            done: false,
            bytes: Vec::new(),
            path: path.to_path_buf(),
            effects: effects.map(str::to_string),
            rate,
            start: source_time.max(Time::ZERO),
            frames: 0,
        })
    }

    /// Where in the file the next sample comes from.
    pub fn position(&self) -> Time {
        self.start + Time::from_secs(self.frames as f64 / self.rate as f64)
    }

    /// Reads on to `to` in the file, throwing the sound away: much quicker
    /// than starting ffmpeg again for a short way ahead. False if it can't.
    pub fn skip_to(&mut self, to: Time) -> bool {
        let want = ((to - self.position()).secs() * self.rate as f64).round() as i64;
        if want < 0 || self.done {
            return false;
        }
        let mut left = want as usize * 8;
        let mut buf = [0u8; 32768];
        while left > 0 {
            match self.out.read(&mut buf[..left.min(32768)]) {
                Ok(0) | Err(_) => {
                    self.done = true;
                    return false;
                }
                Ok(n) => left -= n,
            }
        }
        self.frames += want;
        true
    }

    /// Adds the next samples into `dst` (interleaved stereo), each stereo
    /// frame scaled by `gain(frame index)`. Past the end of the file it adds
    /// nothing, which leaves silence.
    pub fn add_into(&mut self, dst: &mut [f32], gain: impl Fn(usize) -> f32) {
        if self.done {
            return;
        }
        self.bytes.resize(dst.len() * 4, 0);
        let mut got = 0;
        while got < self.bytes.len() {
            match self.out.read(&mut self.bytes[got..]) {
                Ok(0) | Err(_) => {
                    self.done = true;
                    break;
                }
                Ok(n) => got += n,
            }
        }
        self.frames += (got / 8) as i64;
        for (i, (d, b)) in dst.iter_mut().zip(self.bytes[..got - got % 4].chunks_exact(4)).enumerate() {
            *d += f32::from_le_bytes([b[0], b[1], b[2], b[3]]) * gain(i / 2);
        }
    }
}

/// A persistent video decoder session kept warm across sequential frame
/// steps, J/K/L shuttling, and forward scrubbing so `Scrubber` does not
/// respawn `ffmpeg.exe` on every frame.
///
/// It decodes on the processor at every size. A scrub is a seek, and a seek
/// is quicker without the graphics card's start-up (see [`hardware_pays`]);
/// once running, the processor still delivers 140 preview frames a second
/// from 4K and over 200 from 1080p, far more than stepping or shuttling needs.
pub struct VideoReader {
    _proc: Proc,
    out: ChildStdout,
    path: std::path::PathBuf,
    out_size: (u32, u32),
    fps: (u32, u32),
    grade_sig: Option<String>,
    base_time: Time,
    frames_read: i64,
    done: bool,
}

impl VideoReader {
    pub fn open(
        path: &Path,
        source_time: Time,
        source_size: (u32, u32),
        out_size: (u32, u32),
        fps: (u32, u32),
        grade: Option<&retrocut_core::Grade>,
    ) -> std::io::Result<VideoReader> {
        let mut cmd = retrocut_media::command("ffmpeg");
        cmd.args(["-v", "error", "-nostdin"]);
        cmd.args(["-ss", &format!("{:.6}", source_time.secs().max(0.0))]);
        cmd.arg("-i").arg(path);
        cmd.args(["-t", "30"]);
        let grade_sig = grade.and_then(|g| g.filter(out_size, "g"));
        let (flags, g_part) = match &grade_sig {
            None => ("", String::new()),
            Some(g) => (
                if source_size.0 > 0 && source_size.0 < 640 { ":flags=neighbor" } else { ":flags=lanczos" },
                format!(",{g}"),
            ),
        };
        cmd.args([
            "-an",
            "-sn",
            "-vf",
            &format!("fps={}/{},scale={}:{}:force_original_aspect_ratio=decrease{flags},pad={}:{}:(ow-iw)/2:(oh-ih)/2:color=black@0{g_part}", fps.0, fps.1, out_size.0, out_size.1, out_size.0, out_size.1),
            "-pix_fmt",
            "rgba",
            "-f",
            "rawvideo",
            "-",
        ]);
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut proc = Proc(cmd.spawn()?);
        let out = proc.0.stdout.take().expect("stdout is piped");
        Ok(VideoReader {
            _proc: proc,
            out,
            path: path.to_path_buf(),
            out_size,
            fps,
            grade_sig,
            base_time: source_time,
            frames_read: 0,
            done: false,
        })
    }

    pub fn current_time(&self) -> Time {
        self.base_time + Time::from_frames(self.frames_read, self.fps.0.max(1) as i64, self.fps.1.max(1) as i64)
    }

    pub fn can_serve(
        &self,
        path: &Path,
        target: Time,
        out_size: (u32, u32),
        fps: (u32, u32),
        grade_sig: &Option<String>,
    ) -> bool {
        if self.done || self.path != path || self.out_size != out_size || self.fps != fps || &self.grade_sig != grade_sig {
            return false;
        }
        let step = Time::from_frames(1, fps.0.max(1) as i64, fps.1.max(1) as i64);
        let cur = self.current_time();
        target >= Time(cur.0 - step.0 / 2) && (target - cur).secs() <= 1.0
    }

    pub fn next_frame(&mut self) -> Option<(Time, Vec<u8>)> {
        if self.done {
            return None;
        }
        let t = self.current_time();
        let size = self.out_size.0 as usize * self.out_size.1 as usize * 4;
        let mut buf = vec![0u8; size];
        if self.out.read_exact(&mut buf).is_err() {
            self.done = true;
            return None;
        }
        self.frames_read += 1;
        Some((t, buf))
    }
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn the_graphics_card_is_only_used_for_long_runs_of_big_video() {
        use super::hardware_pays;
        use retrocut_core::Time;
        // A scrubbed frame or a short burst: never, whatever the size.
        assert!(!hardware_pays((3840, 2160), Time::from_secs(0.5)));
        assert!(!hardware_pays((1920, 1080), Time::from_secs(1.0)));
        // Playback of 720p and up: yes.
        assert!(hardware_pays((1280, 720), Time::from_secs(30.0)));
        assert!(hardware_pays((1920, 1080), Time::from_secs(5.0)));
        // Small footage never needs it.
        assert!(!hardware_pays((400, 240), Time::from_secs(30.0)));
    }

    /// A cross dissolve on a clip's open edge, with nothing beside it,
    /// rendered by ffmpeg halfway through: the clip keeps its colour and is
    /// half see-through. It used to blend in transparent black, so a clip
    /// over a background darkened toward black as it faded.
    #[test]
    fn an_open_edge_dissolve_fades_the_clip_out_without_darkening_it() {
        use crate::plan::{Blend, VideoSource};
        use retrocut_core::Time;
        let dir = std::env::temp_dir().join(format!("antoncut-open-edge-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("red.png");
        let made = retrocut_media::command("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=red:s=64x64", "-frames:v", "1"])
            .arg(&png)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            eprintln!("ffmpeg not found; skipped");
            return;
        }
        let src = VideoSource { path: png, source_in: Time::ZERO, still: true, width: 64, height: 64, grade: None, effects: Vec::new() };
        let at_half = |from: Option<&VideoSource>, to: Option<VideoSource>| {
            let blend = Blend { kind: "fade".into(), to, window: Time::from_secs(1.0), skip: Time::from_secs(0.5) };
            let (inputs, graph) = super::blend_graph(from, &blend, (64, 64), (30, 1), Time::from_secs(0.1), 0, "out");
            let out = retrocut_media::command("ffmpeg")
                .args(["-v", "error"])
                .args(inputs)
                .args(["-filter_complex", &graph, "-map", "[out]", "-frames:v", "1", "-pix_fmt", "rgba", "-f", "rawvideo", "-"])
                .output()
                .unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            let px = &out.stdout[(32 * 64 + 32) * 4..][..4];
            (px[0], px[3])
        };
        for (red, alpha) in [at_half(Some(&src), None), at_half(None, Some(src.clone()))] {
            assert!(red > 230, "the clip darkened as it faded: red {red}");
            assert!((100..=160).contains(&alpha), "the clip should be about half see-through: alpha {alpha}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The same on a row above the main track: a small picture dissolving
    /// out over a red background. The background must stay as it was, and
    /// the picture must keep its colour while it fades.
    #[test]
    fn an_overlay_dissolving_out_leaves_the_background_alone() {
        use crate::plan::{Overlay, OverlayBlend, VideoSeg, VideoSource};
        use retrocut_core::{Time, TransitionEdge};
        let dir = std::env::temp_dir().join(format!("antoncut-overlay-edge-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let make = |name: &str, colour: &str, size: &str| {
            let path = dir.join(name);
            let ok = retrocut_media::command("ffmpeg")
                .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("color=c={colour}:s={size}"), "-frames:v", "1"])
                .arg(&path)
                .status()
                .is_ok_and(|s| s.success());
            ok.then_some(path)
        };
        let (Some(bg), Some(logo)) = (make("bg.png", "red", "64x64"), make("logo.png", "blue", "16x16")) else {
            eprintln!("ffmpeg not found; skipped");
            return;
        };
        let still = |path: std::path::PathBuf, side: u32| VideoSource { path, source_in: Time::ZERO, still: true, width: side, height: side, grade: None, effects: Vec::new() };
        let frame = |blend: Option<OverlayBlend>| {
            let seg = VideoSeg {
                start: Time::ZERO,
                end: Time::from_secs(0.1),
                source: Some(still(bg.clone(), 64)),
                blend: None,
                overlays: vec![Overlay { clip_id: 2, src: still(logo.clone(), 16), motion: retrocut_core::motion::Motion { base: retrocut_core::motion::Transform { scale: 0.25, ..Default::default() }, ..Default::default() }, offset: 0.0, blend }],
                blur_behind: false,
            };
            let (inputs, graph, _) = super::segment_graph(&seg, (64, 64), (30, 1), 0, "out");
            let out = retrocut_media::command("ffmpeg")
                .args(["-v", "error"])
                .args(inputs)
                .args(["-filter_complex", &graph, "-map", "[out]", "-frames:v", "1", "-pix_fmt", "rgba", "-f", "rawvideo", "-"])
                .output()
                .unwrap();
            assert!(out.status.success(), "{}
{graph}", String::from_utf8_lossy(&out.stderr));
            out.stdout
        };
        let px = |f: &[u8], x: usize, y: usize| [f[(y * 64 + x) * 4], f[(y * 64 + x) * 4 + 1], f[(y * 64 + x) * 4 + 2]];
        let plain = frame(None);
        let fading = frame(Some(OverlayBlend { kind: "fade".into(), edge: TransitionEdge::End, to: None, window: Time::from_secs(1.0), skip: Time::from_secs(0.5) }));
        // A corner far from the picture: the red background, untouched.
        assert_eq!(px(&fading, 2, 2), px(&plain, 2, 2), "the background changed during the dissolve");
        // The middle: half the blue picture over the red, not darkened.
        let [r, _, b] = px(&fading, 32, 32);
        assert!(r > 90 && b > 90, "the picture should be half over the red background: {:?}", [r, b]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn keys(points: &[(f64, f32, f32)]) -> retrocut_core::motion::Motion {
        use retrocut_core::motion::{Ease, Keyframe, Motion, Transform};
        use retrocut_core::Time;
        Motion {
            base: Transform::default(),
            keys: points.iter().map(|(at, scale, opacity)| Keyframe { at: Time::from_secs(*at), value: Transform { scale: *scale, opacity: *opacity, ..Default::default() }, ease: Ease::Linear }).collect(),
        }
    }

    #[test]
    fn whole_fades_use_the_quick_alpha_fade() {
        let m = keys(&[(0.0, 1.0, 0.0), (0.2, 1.0, 1.0), (2.0, 1.0, 1.0), (2.2, 1.0, 0.0)]);
        let f = super::whole_fades(&m, 0.0).unwrap();
        assert!(f.contains("fade=t=in:st=0.0000:d=0.2000:alpha=1") && f.contains("fade=t=out:st=2.0000:d=0.2000:alpha=1"), "{f}");
        // A segment that starts after the fade in: only the fade out, moved.
        let f = super::whole_fades(&m, 1.0).unwrap();
        assert!(!f.contains("t=in") && f.contains("fade=t=out:st=1.0000"), "{f}");
        // Part-way through a fade, or a partial opacity: the exact formula.
        assert!(super::whole_fades(&m, 0.1).is_none());
        assert!(super::whole_fades(&keys(&[(0.0, 1.0, 0.0), (0.5, 1.0, 0.6)]), 0.0).is_none());
        // Faded out before the segment starts: hidden from its first frame
        // (a fade starting at 0 would still show frame 0).
        let f = super::whole_fades(&m, 3.0).unwrap();
        assert_eq!(f, ",colorchannelmixer=aa=0");
    }

    #[test]
    fn hold_keyframes_cut_at_once_at_the_next_key() {
        let mut m = keys(&[(3.5, 1.0, 0.0), (8.5, 1.0, 1.0), (13.5, 1.0, 0.0)]);
        m.keys.iter_mut().for_each(|k| k.ease = retrocut_core::Ease::Hold);
        let f = super::whole_fades(&m, 0.0).unwrap();
        assert!(f.contains("fade=t=in:st=8.4990:d=0.0010") && f.contains("fade=t=out:st=13.4990:d=0.0010"), "{f}");
    }

    /// A picture that pops in from small and grows, with a drop shadow, as
    /// the intro's logo did: every frame must show all of it. The size
    /// changing each frame used to cut later frames down to the first,
    /// tiny, frame's size, so only a corner of the logo showed.
    #[test]
    fn a_picture_that_grows_is_never_cut_to_its_first_size() {
        use crate::plan::{Overlay, VideoSeg, VideoSource};
        use retrocut_core::{Effect, Time};
        let dir = std::env::temp_dir().join(format!("antoncut-grow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let make = |name: &str, colour: &str, size: &str| {
            let path = dir.join(name);
            let ok = retrocut_media::command("ffmpeg")
                .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("color=c={colour}:s={size}"), "-frames:v", "1"])
                .arg(&path)
                .status()
                .is_ok_and(|s| s.success());
            ok.then_some(path)
        };
        let (Some(bg), Some(logo)) = (make("bg.png", "red", "128x128"), make("logo.png", "blue", "128x128")) else {
            eprintln!("ffmpeg not found; skipped");
            return;
        };
        let still = |path: std::path::PathBuf, effects: Vec<Effect>| VideoSource { path, source_in: Time::ZERO, still: true, width: 128, height: 128, grade: None, effects };
        let shadow = Effect { kind: "shadow".into(), amount: 0.4, on: true, ..Default::default() };
        let seg = VideoSeg {
            start: Time::ZERO,
            end: Time::from_secs(1.0),
            source: Some(still(bg, Vec::new())),
            blend: None,
            // From 5% at the start to half the frame at 0.5 s.
            overlays: vec![Overlay { clip_id: 2, src: still(logo, vec![shadow]), motion: keys(&[(0.0, 0.05, 1.0), (0.5, 0.5, 1.0)]), offset: 0.0, blend: None }],
            blur_behind: false,
        };
        let (inputs, graph, _) = super::segment_graph(&seg, (128, 128), (30, 1), 0, "out");
        let out = retrocut_media::command("ffmpeg")
            .args(["-v", "error"])
            .args(inputs)
            .args(["-filter_complex", &graph, "-map", "[out]", "-ss", "0.8", "-frames:v", "1", "-pix_fmt", "rgba", "-f", "rawvideo", "-"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{}
{graph}", String::from_utf8_lossy(&out.stderr));
        let f = &out.stdout;
        let blue = |x: usize, y: usize| f[(y * 128 + x) * 4 + 2] > 200 && f[(y * 128 + x) * 4] < 60;
        // Half the frame, centred: 32..96 both ways. Check near each corner.
        for (x, y) in [(36, 36), (92, 36), (36, 92), (92, 92), (64, 64)] {
            assert!(blue(x, y), "the grown picture is cut off at ({x}, {y})
{graph}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fit_shrinks_big_sources_and_leaves_small_ones() {
        assert_eq!(fit(3840, 2160, (960, 540)), (960, 540));
        assert_eq!(fit(1080, 1920, (960, 540)), (304, 540));
        // A 3DS top screen is never scaled up here; the viewer does that sharply.
        assert_eq!(fit(400, 240, (960, 540)), (400, 240));
        assert_eq!(fit(0, 0, (960, 540)), (960, 540));
    }

    #[test]
    fn zoomed_200_percent_blurred_overlay_crops_natively_and_works_on_proxies() {
        use crate::plan::{Overlay, VideoSeg, VideoSource};
        use retrocut_core::motion::{Motion, Transform};
        use retrocut_core::{Effect, Time};
        let dir = std::env::temp_dir().join(format!("antoncut-zoomblur-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let make = |name: &str, colour: &str, size: &str| {
            let path = dir.join(name);
            let ok = retrocut_media::command("ffmpeg")
                .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("color=c={colour}:s={size}"), "-frames:v", "1"])
                .arg(&path)
                .status()
                .is_ok_and(|s| s.success());
            ok.then_some(path)
        };
        let (Some(bg), Some(full), Some(proxy)) = (
            make("bg.png", "black", "1920x1080"),
            make("full.png", "blue", "1920x1080"),
            make("proxy.png", "blue", "960x540"),
        ) else {
            eprintln!("ffmpeg not found; skipped");
            return;
        };
        let mut blur = Effect::new("blur");
        blur.amount = 0.1;
        let motion = Motion { base: Transform { scale: 2.0, ..Default::default() }, keys: Vec::new() };
        let run_case = |path: std::path::PathBuf, motion: Motion| {
            let seg = VideoSeg {
                start: Time::ZERO,
                end: Time::from_secs(0.5),
                source: Some(VideoSource { path: bg.clone(), source_in: Time::ZERO, still: true, width: 1920, height: 1080, grade: None, effects: Vec::new() }),
                blend: None,
                overlays: vec![Overlay {
                    clip_id: 125,
                    src: VideoSource { path, source_in: Time::ZERO, still: true, width: 1920, height: 1080, grade: None, effects: vec![blur.clone()] },
                    motion: motion.clone(),
                    offset: 0.0,
                    blend: None,
                }],
                blur_behind: false,
            };
            let (inputs, graph, _) = super::segment_graph(&seg, (768, 432), (30, 1), 0, "out");
            let overlay_part = graph.split("[1:v]").nth(1).expect(&graph);
            let crop_pos = overlay_part.find("crop=w='max(2,min(iw,").expect(&graph);
            let blur_pos = overlay_part.find("gblur=sigma=").expect(&graph);
            assert!(crop_pos < blur_pos, "crop must run before blur:\n{graph}");
            assert!(!overlay_part.contains("scale=768:432:force_original_aspect_ratio=decrease"), "{graph}");
            let out = retrocut_media::command("ffmpeg")
                .args(["-v", "error"])
                .args(inputs)
                .args(["-filter_complex", &graph, "-map", "[out]", "-frames:v", "1", "-f", "null", "-"])
                .output()
                .unwrap();
            assert!(out.status.success(), "{}\n{graph}", String::from_utf8_lossy(&out.stderr));
        };
        run_case(full.clone(), motion.clone());
        run_case(proxy.clone(), motion.clone());
        let mut opacity_only = motion.clone();
        opacity_only.keys = vec![
            retrocut_core::Keyframe { at: Time::ZERO, value: Transform { opacity:0.0, ..opacity_only.base }, ease: retrocut_core::Ease::Linear },
            retrocut_core::Keyframe { at: Time::from_secs(0.5), value: opacity_only.base, ease: retrocut_core::Ease::Linear },
        ];
        run_case(full.clone(), opacity_only.clone());
        run_case(proxy.clone(), opacity_only);

        let mut anim_blur = Effect::new("blur");
        anim_blur.amount = 0.53;
        anim_blur.set_key(Time::ZERO, 0.0, retrocut_core::Ease::Hold);
        anim_blur.set_key(Time::from_secs(0.2), 0.0, retrocut_core::Ease::EaseInOut);
        anim_blur.set_key(Time::from_secs(0.4), 0.53, retrocut_core::Ease::Hold);
        anim_blur.set_key(Time::from_secs(0.8), 0.53, retrocut_core::Ease::Linear);
        let seg = VideoSeg {
            start: Time::ZERO,
            end: Time::from_secs(0.8),
            source: Some(VideoSource { path: bg, source_in: Time::ZERO, still: true, width: 1920, height: 1080, grade: None, effects: Vec::new() }),
            blend: None,
            overlays: vec![Overlay {
                clip_id: 125,
                src: VideoSource { path: full, source_in: Time::ZERO, still: true, width: 1920, height: 1080, grade: None, effects: vec![anim_blur] },
                motion: Motion { base: Transform { scale: 2.1, ..Default::default() }, keys: Vec::new() },
                offset: 0.0,
                blend: None,
            }],
            blur_behind: false,
        };
        let (inputs, graph, _) = super::segment_graph(&seg, (768, 432), (30, 1), 0, "out");
        let overlay_part = graph.split("[1:v]").nth(1).expect(&graph);
        assert!(overlay_part.contains("crop=w='max(2,min(iw,"), "{graph}");
        assert!(overlay_part.contains("maskedmerge"), "{graph}");
        let out = retrocut_media::command("ffmpeg")
            .args(["-v", "error"])
            .args(inputs)
            .args(["-filter_complex", &graph, "-map", "[out]", "-frames:v", "1", "-f", "null", "-"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{}\n{graph}", String::from_utf8_lossy(&out.stderr));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod animated_fx_render_tests {
    use retrocut_core::{effects::{self, Effect}, Ease, Time};
    fn render(e: &[Effect], offset: f64) -> Vec<u8> {
        let graph = effects::filter_at(e,(64,64),(10,1),offset,"test").unwrap_or_else(|| "null".into());
        let out = retrocut_media::command("ffmpeg").args(["-v","error","-filter_complex_threads","1","-f","lavfi","-i","testsrc=s=64x64:r=10:d=1", "-filter_complex", &format!("[0:v]{graph},format=rgba[out]"),"-map","[out]","-f","rawvideo","-"]).output().unwrap();
        assert!(out.status.success(),"{}\n{graph}",String::from_utf8_lossy(&out.stderr));
        out.stdout
    }
    #[test]
    fn animated_strength_renders_dry_and_wet_frames_at_source_offsets() {
        let mut e = Effect::new("blur");
        e.amount = 0.4;
        e.set_key(Time::from_secs(5.0),0.0,Ease::Hold);
        e.set_key(Time::from_secs(5.2),0.0,Ease::EaseInOut);
        e.set_key(Time::from_secs(5.5),0.4,Ease::Linear);
        e.set_key(Time::from_secs(6.0),0.4,Ease::Linear);
        let frames = render(&[e],5.0);
        let dry = render(&[],5.0);
        let wet = render(&[Effect { amount:0.4, ..Effect::new("blur") }],5.0);
        let frame = 64*64*4;
        assert_eq!(&frames[..frame],&dry[..frame]);
        // Format conversion is allowed a rounding step per channel.
        let diff: usize = frames[frame*7..frame*8].iter().zip(&wet[frame*7..frame*8]).map(|(a,b)| a.abs_diff(*b) as usize).sum();
        assert!(diff < frame*2,"wet render differs: {diff}");
        assert_ne!(&frames[frame*7..frame*8],&dry[frame*7..frame*8]);
    }
    #[test]
    fn every_advertised_keyframe_effect_renders_a_real_animated_graph() {
        for (kind, ..) in effects::EFFECTS {
            let mut e = Effect::new(kind);
            if !e.supports_keys() { continue; }
            e.set_key(Time::ZERO,0.2,Ease::Linear);
            e.set_key(Time::from_secs(1.0),0.8,Ease::Linear);
            let output = render(&[e],0.0);
            assert!(output.len()>=64*64*4,"{kind} produced no picture");
        }
    }

}
