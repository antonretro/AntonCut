//! Turns a project's timeline into a flat playback plan.
//!
//! Picture: at each moment the highest connected video clip wins, otherwise
//! the storyline clip (real compositing comes with the Look page).
//! Sound: every clip with audio plays, mixed together.

use retrocut_core::{Effect, Grade, MediaItem, Mix, Motion, Project, Sound, Time};
use retrocut_media::background;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct VideoSource {
    pub path: PathBuf,
    /// Source time shown at the segment's start.
    pub source_in: Time,
    pub still: bool,
    pub width: u32,
    pub height: u32,
    /// The clip's grade; `None` when neutral.
    pub grade: Option<Grade>,
    /// The clip's effects (the FX tab), switched-off ones included.
    pub effects: Vec<Effect>,
}

impl VideoSource {
    /// The grade's ffmpeg filters, then the effects', for this source fitted
    /// inside `frame`, followed by a comma, or nothing.
    pub fn grade_filter(&self, frame: (u32, u32), fps: (u32, u32), tag: &str) -> String {
        let size = crate::decode::fit_inside(self.width, self.height, frame);
        let grade = self.grade.as_ref().and_then(|g| g.filter(size, tag));
        // Moving effects follow the source's own time, so they look the
        // same wherever the segment (or playback) starts.
        let fx = retrocut_core::effects::filter_at(&self.effects, size, fps, self.source_in.secs(), tag);
        [grade, fx].into_iter().flatten().map(|f| f + ",").collect()
    }

    /// Whether the picture is changed by a grade or an effect.
    pub fn has_look(&self) -> bool {
        self.grade.is_some() || self.effects.iter().any(|e| e.on)
    }

    /// The size the viewer decodes this source at. A graded source is
    /// drawn at its place in the frame, the same shape as in the export, so
    /// big pixels, scanlines and effects match.
    pub fn preview_size(&self, canvas: (u32, u32)) -> (u32, u32) {
        if self.has_look() {
            crate::decode::fit_inside(self.width, self.height, canvas)
        } else {
            crate::decode::fit(self.width, self.height, canvas)
        }
    }
}

/// A transition: the segment's `source` is the outgoing clip, this is the
/// incoming one. Both source times are where they stand at the start of the
/// transition, so the look is the same however the segment is cut up.
#[derive(Clone, Debug, PartialEq)]
pub struct Blend {
    /// ffmpeg's name for the look ("fade", "wipeleft", ...).
    pub kind: String,
    /// The incoming clip, or `None` when fading/transitioning out to nothing.
    pub to: Option<VideoSource>,
    /// Length of the whole transition.
    pub window: Time,
    /// How far into the transition this segment starts.
    pub skip: Time,
}

/// A transition on an overlay/connected clip: either an open edge (`Start`/`End`)
/// against transparent, or a two-clip cut into `to`.
#[derive(Clone, Debug, PartialEq)]
pub struct OverlayBlend {
    pub kind: String,
    pub edge: retrocut_core::TransitionEdge,
    pub to: Option<Box<Overlay>>,
    pub window: Time,
    pub skip: Time,
}

/// A clip with motion (moved, scaled, turned, see-through or cropped),
/// drawn over what is below it.
#[derive(Clone, Debug, PartialEq)]
pub struct Overlay {
    pub clip_id: retrocut_core::ClipId,
    pub src: VideoSource,
    pub motion: Motion,
    /// Seconds into the clip at the segment's start (for keyframes).
    pub offset: f64,
    pub blend: Option<OverlayBlend>,
}

/// One stretch of the timeline with a single picture underneath (or none)
/// and any moved clips on top of it, bottom first.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoSeg {
    pub start: Time,
    pub end: Time,
    pub source: Option<VideoSource>,
    pub blend: Option<Blend>,
    pub overlays: Vec<Overlay>,
    /// Draw the clip itself, blurred, behind it where it doesn't fill the
    /// frame (the "blurred clip" backdrop). Set only when that is so.
    pub blur_behind: bool,
}

impl VideoSeg {
    /// Whether the whole frame has to be drawn by ffmpeg's filter graph
    /// (see `decode::segment_graph`) rather than just the clip.
    pub fn layered(&self) -> bool {
        // A drop shadow falls outside the clip, so the whole frame is drawn.
        let shadow = self.source.as_ref().is_some_and(|s| s.effects.iter().any(|e| e.on && e.is_shadow()));
        let backdrop = self.source.as_ref().is_some_and(|s| retrocut_core::effects::backdrop_blur(&s.effects).is_some());
        !self.overlays.is_empty() || self.blur_behind || shadow || backdrop
    }

    /// The same segment starting `off` later (for starting mid-way).
    pub fn from_offset(&self, off: Time) -> VideoSeg {
        let mut one = self.clone();
        if let Some(b) = &mut one.blend {
            b.skip += off;
        } else if let Some(src) = &mut one.source {
            src.source_in += off;
        }
        for o in &mut one.overlays {
            if let Some(ob) = &mut o.blend {
                ob.skip += off;
            } else {
                o.src.source_in += off;
            }
            o.offset += off.secs();
        }
        one.start += off;
        one
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioSeg {
    pub start: Time,
    pub end: Time,
    pub path: PathBuf,
    /// Source time heard at the segment's start.
    pub source_in: Time,
    /// Volume ramps for crossfades, as timeline (from, to) times: rising
    /// from silent at `from` to full at `to`, or falling the other way.
    pub fade_in: Option<(Time, Time)>,
    pub fade_out: Option<(Time, Time)>,
    /// Clip volume times track volume (0 when muted).
    pub gain: f32,
    /// The clip's own fades, as timeline (from, to, rising) ramps.
    pub fades: Vec<(Time, Time, bool)>,
    /// Turned down while other sound plays.
    pub duck: bool,
    /// ffmpeg audio filters for the clip's effects.
    pub effects: Option<String>,
    pub lane: i32,
}

impl AudioSeg {
    /// Volume at timeline time `t`, 0 to 1.
    pub fn gain(&self, t: Time) -> f32 {
        let ramp = |(a, b): (Time, Time), up: bool| {
            let len = (b - a).secs();
            if len <= 0.0 {
                return 1.0;
            }
            let x = ((t - a).secs() / len).clamp(0.0, 1.0) as f32;
            if up { x } else { 1.0 - x }
        };
        let fades: f32 = self.fades.iter().map(|&(a, b, up)| ramp((a, b), up)).product();
        self.gain * fades * self.fade_in.map_or(1.0, |r| ramp(r, true)) * self.fade_out.map_or(1.0, |r| ramp(r, false))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub video: Vec<VideoSeg>,
    pub avatars: crate::avatars::Track,
    pub audio: Vec<AudioSeg>,
    pub duration: Time,
    pub fps: (u32, u32),
    /// The output frame size; transitions are drawn at this shape.
    pub size: (u32, u32),
    /// Track faders, ducking and master.
    pub mix: Mix,
}

impl Plan {
    pub fn frame(&self) -> Time {
        Time::from_frames(1, self.fps.0 as i64, self.fps.1 as i64)
    }

    /// Folds pieces shorter than half a frame into their neighbour. Clip
    /// times that don't land on the frame grid (an imported edit, say) leave
    /// such slivers; given to ffmpeg they make no frame at all, and the
    /// concat waiting for one never finishes, so an export stalls for good.
    pub fn without_slivers(mut self) -> Plan {
        let half = Time::from_secs(self.frame().secs() / 2.0);
        let mut out: Vec<VideoSeg> = Vec::with_capacity(self.video.len());
        let mut carry: Option<Time> = None;
        for mut seg in std::mem::take(&mut self.video) {
            if let Some(start) = carry.take() {
                seg.start = start;
            }
            if seg.end - seg.start < half {
                match out.last_mut() {
                    Some(prev) => prev.end = seg.end,
                    None => carry = Some(seg.start),
                }
                continue;
            }
            out.push(seg);
        }
        // Only slivers: keep the last as it was, rather than nothing.
        if out.is_empty() {
            if let Some(start) = carry {
                out.push(VideoSeg { start, end: self.duration, source: None, blend: None, overlays: Vec::new(), blur_behind: false });
            }
        }
        self.video = out;
        self
    }

    pub fn video_at(&self, t: Time) -> Option<&VideoSeg> {
        self.video.iter().find(|s| t >= s.start && t < s.end)
    }

    /// The picture from `a` to `b`, as a plan of its own starting at 0:00
    /// (no sound: a part of an export in parts, see `export`).
    pub fn range(&self, a: Time, b: Time) -> Plan {
        let video = self
            .video
            .iter()
            .filter(|s| s.end > a && s.start < b)
            .map(|s| {
                let mut one = if s.start < a { s.from_offset(a - s.start) } else { s.clone() };
                one.end = s.end.min(b) - a;
                one.start -= a;
                one
            })
            .collect();
        let mut avatars = self.avatars.clone();
        avatars.origin += a;
        Plan { video, avatars, audio: Vec::new(), duration: b - a, fps: self.fps, size: self.size, mix: self.mix.clone() }.without_slivers()
    }

    /// A one-frame plan showing time `t`, for rendering a still.
    pub fn frame_at(&self, t: Time) -> Option<Plan> {
        let seg = self.video_at(t)?;
        let mut one = seg.from_offset(t - seg.start);
        (one.start, one.end) = (Time::ZERO, self.frame());
        let mut avatars = self.avatars.clone();
        avatars.origin += t;
        Some(Plan { avatars, video: vec![one], audio: Vec::new(), duration: self.frame(), fps: self.fps, size: self.size, mix: self.mix.clone() })
    }
}

struct Layer<'a> {
    id: retrocut_core::ClipId,
    start: Time,
    end: Time,
    lane: i32,
    media: &'a MediaItem,
    source_in: Time,
    grade: &'a Grade,
    effects: &'a [Effect],
    sound: &'a Sound,
    motion: &'a Motion,
    /// The clip's own start and end, for its fades.
    clip: (Time, Time),
    /// A Gap Clip on the main track (what the Position tool leaves behind): it shows nothing,
    /// so the background rows under it show through.
    gap: bool,
    blurred_background: bool,
}

pub fn plan(project: &Project) -> Plan {
    let tl = &project.timeline;
    let duration = tl.duration();
    let f = project.format();

    let mut layers = Vec::new();
    // Storyline index -> its layer.
    let mut story: Vec<Option<usize>> = Vec::new();
    for s in tl.spans() {
        let c = &tl.clips[s.index];
        story.push(project.media(c.media).map(|media| {
            layers.push(Layer { id: c.id, start: s.start, end: s.end, lane: 0, media, source_in: c.source_in, grade: &c.grade, effects: &c.effects, sound: &c.sound, motion: &c.motion, clip: (s.start, s.end), gap: c.name == "Gap", blurred_background: false });
            layers.len() - 1
        }));
    }
    let windows = tl.transition_windows();
    for c in &tl.connected {
        let (Some(media), Some(start)) = (project.media(c.media), tl.connected_start(c)) else { continue };
        let mut l = Layer { id: c.id, start, end: start + c.duration, lane: c.lane, media, source_in: c.source_in, grade: &c.grade, effects: &c.effects, sound: &c.sound, motion: &c.motion, clip: (start, start + c.duration), gap: false,
            blurred_background: c.blurred_background && retrocut_core::timeline::bg_row(c.lane).is_some() };
        // Keep connected clips inside the timeline.
        if l.start < Time::ZERO {
            let cut = -l.start;
            l.source_in += cut;
            l.start = Time::ZERO;
        }
        l.end = l.end.min(duration);
        if l.start < l.end {
            layers.push(l);
        }
    }

    let mut audio: Vec<AudioSeg> = Vec::new();
    for (i, l) in layers.iter().enumerate().filter(|(_, l)| l.media.has_audio) {
        let (cs, ce) = l.clip;
        let mut fades = Vec::new();
        if l.sound.fade_in > 0.0 {
            fades.push((cs, cs + Time::from_secs(l.sound.fade_in as f64), true));
        }
        if l.sound.fade_out > 0.0 {
            fades.push((ce - Time::from_secs(l.sound.fade_out as f64), ce, false));
        }
        let speed_af = l
            .effects
            .iter()
            .find(|e| e.on && e.kind == "speed")
            .and_then(|e| {
                let s = if e.amount < 0.0 { e.amount.clamp(-8.0, -0.1) } else { e.amount.clamp(0.1, 8.0) };
                if (s - 1.0).abs() < 0.01 {
                    return None;
                }
                let mut parts: Vec<String> = Vec::new();
                let mut rem = s.abs() as f64;
                while rem > 2.0 + 1e-4 {
                    parts.push("atempo=2.0".into());
                    rem /= 2.0;
                }
                while rem < 0.5 - 1e-4 {
                    parts.push("atempo=0.5".into());
                    rem *= 2.0;
                }
                if (rem - 1.0).abs() > 1e-3 {
                    parts.push(format!("atempo={rem:.4}"));
                }
                if s < 0.0 {
                    parts.push("areverse".into());
                }
                Some(parts.join(","))
            });
        // The clip's own sound, then its track's EQ and compressor, then speed.
        // Noise removal uses DeepFilterNet's cleaned copy once it is made
        // (see retrocut_media::voice_clean); until then, the plain filter.
        let cleaned = (l.sound.denoise > 0.0).then(|| retrocut_media::voice_clean::existing(&l.media.path, l.sound.denoise)).flatten();
        let clip_af = match (l.sound.filter_with(cleaned.is_none()), tl.mix.track_filter(l.lane)) {
            (Some(a), Some(b)) => Some(format!("{a},{b}")),
            (a, b) => a.or(b),
        };
        let combined_af = match (clip_af, speed_af) {
            (Some(a), Some(b)) => Some(format!("{a},{b}")),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let mut seg = AudioSeg {
            start: l.start,
            end: l.end,
            path: cleaned.unwrap_or_else(|| l.media.path.clone()),
            source_in: l.source_in,
            fade_in: None,
            fade_out: None,
            gain: l.sound.gain() * tl.mix.track_gain(l.lane),
            fades,
            duck: l.sound.duck,
            effects: combined_af,
            lane: l.lane,
        };
        if l.lane == 0 {
            // Crossfade or fade the storyline's sound under each transition.
            for w in windows.iter().filter(|w| w.lane == 0) {
                let wants_audio = tl.transition(w.id).is_none_or(|t| t.audio);
                if !wants_audio {
                    continue;
                }
                if w.from.and_then(|fi| story.get(fi).copied().flatten()) == Some(i) {
                    if w.to.is_some() {
                        seg.end = w.end; // plays on past the cut, fading out
                    }
                    seg.fade_out = Some((w.start, w.end));
                } else if w.to.and_then(|ti| story.get(ti).copied().flatten()) == Some(i) {
                    // Starts early on a cut, fading in, as far as there is sound before the cut.
                    if w.from.is_some() {
                        let early = (w.cut - w.start).min(seg.source_in);
                        seg.start -= early;
                        seg.source_in -= early;
                    }
                    seg.fade_in = Some((w.start, w.end));
                }
            }
        } else {
            for w in windows.iter().filter(|w| w.lane == l.lane) {
                let wants_audio = tl.transition(w.id).is_none_or(|t| t.audio);
                if !wants_audio {
                    continue;
                }
                if w.clip_id == l.id && w.edge == retrocut_core::TransitionEdge::End {
                    if w.to_clip_id.is_some() {
                        seg.end = w.end;
                    }
                    seg.fade_out = Some((w.start, w.end));
                } else if (w.clip_id == l.id && w.edge == retrocut_core::TransitionEdge::Start)
                    || w.to_clip_id == Some(l.id)
                {
                    if w.to_clip_id == Some(l.id) {
                        let early = (w.cut - w.start).min(seg.source_in);
                        seg.start -= early;
                        seg.source_in -= early;
                    }
                    seg.fade_in = Some((w.start, w.end));
                }
            }
        }
        audio.push(seg);
    }

    // A hidden video track (the eye on its header) keeps its sound but
    // shows no picture, in the viewer and the export alike.
    let is_video = |l: &Layer| l.media.has_video && !l.gap && retrocut_core::timeline::lane_is_picture(l.lane) && !project.lane_hidden(l.lane);
    // Worked out once per layer: `lane_hidden` builds a name to look up, and
    // the loop below asks for every layer at every boundary (16 ms a plan
    // on a 500-clip project).
    let visible: Vec<bool> = layers.iter().map(is_video).collect();
    let mut bounds = vec![Time::ZERO, duration];
    for l in layers.iter().zip(&visible).filter(|(_, v)| **v).map(|(l, _)| l) {
        bounds.extend([l.start, l.end]);
    }
    for w in &windows {
        bounds.extend([w.start, w.end]);
    }
    let frame = (f.width.max(2), f.height.max(2));
    // A built-in background is drawn at the frame's own shape, whatever
    // shape the project had when it was added.
    let size_of = |m: &MediaItem| if background::is_generated(&m.path) || retrocut_core::effects::is_layer(&m.path) { frame } else { (m.width, m.height) };
    let blur = project.backdrop.as_deref().is_some_and(background::is_blurred_clip);
    let source_of = |l: &Layer, at: Time| VideoSource {
        path: l.media.path.clone(),
        source_in: l.source_in + (at - l.start),
        still: l.media.still,
        width: size_of(l.media).0,
        height: size_of(l.media).1,
        grade: (!l.grade.is_neutral()).then(|| l.grade.clone()),
        effects: l.effects.iter().cloned().map(|mut e| { e.shift_keys(l.source_in - (l.start - l.clip.0)); e }).collect(),
    };
    bounds.sort();
    bounds.dedup();

    let mut video: Vec<VideoSeg> = Vec::new();
    #[allow(clippy::type_complexity)]
    let mut last: Option<(Option<usize>, Option<u64>, Vec<(Option<usize>, Option<u64>)>)> = None;
    for pair in bounds.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let mut active: Vec<usize> = layers.iter().enumerate().filter(|(i, l)| visible[*i] && l.start <= a && a < l.end).map(|(i, _)| i).collect();
        active.sort_by_key(|i| (layers[*i].lane, *i));
        let has_linked_background = active.iter().any(|i| layers[*i].blurred_background);
        let has_background = active.iter().any(|i| retrocut_core::timeline::bg_row(layers[*i].lane).is_some());
        let transition = windows.iter().find(|w| w.lane == 0 && w.start <= a && a < w.end);
        // From the top down: clips with motion are drawn over what's below;
        // the first plain clip fills the frame and hides the rest.
        let mut over: Vec<usize> = Vec::new();
        let mut top = None;
        for i in active.iter().rev() {
            // An FX layer has no picture of its own, so it never hides what
            // is below it.
            let layer = &layers[*i];
            let in_conn_transition = layer.lane != 0
                && windows.iter().any(|w| w.lane == layer.lane && w.start <= a && a < w.end && (w.clip_id == layer.id || w.to_clip_id == Some(layer.id)));
            // A fitted picture leaves the background visible in the margins.
            // Stills may also have transparent pixels inside the fitted image.
            let may_have_alpha = layer.lane > 0
                && layer.media.still
                && layer
                    .media
                    .path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "webp" | "gif" | "tga"));
            let composite = may_have_alpha || in_conn_transition || (layer.lane == 0 && (has_linked_background || (
                has_background && transition.is_none() &&
                (layer.media.still || crate::decode::fit_inside(layer.media.width, layer.media.height, frame) != frame)
            )));
            let is_plain_visual = !composite
                && !retrocut_core::effects::is_layer(&layers[*i].media.path)
                && !layers[*i].effects.iter().any(|effect| effect.on && (effect.is_chroma_key() || effect.moves_overlay()));
            if layer.motion.is_identity() && is_plain_visual {
                top = Some(*i);
                break;
            }
            over.push(*i);
            let fitted = crate::decode::fit_inside(size_of(layer.media).0, size_of(layer.media).1, frame);
            if is_plain_visual && layer.motion.covers_frame(fitted, frame) {
                break;
            }
        }
        over.reverse();
        // What each overlay is, worked out first: most boundaries carry on the
        // segment before, and then the overlays (copies of every effect and
        // keyframe) need not be built at all.
        let window_of = |l: &Layer| windows.iter().find(|w| w.start <= a && a < w.end && (w.clip_id == l.id || w.to_clip_id == Some(l.id)));
        let over_key: Vec<(Option<usize>, Option<u64>)> = over
            .iter()
            .map(|i| {
                let l = &layers[*i];
                if let Some(w) = window_of(l).filter(|w| tl.transition(w.id).is_some()) {
                    match w.to_clip_id {
                        Some(to_id) => {
                            if layers.iter().any(|x| x.id == w.clip_id) && layers.iter().any(|x| x.id == to_id) {
                                return (None, Some(w.id));
                            }
                        }
                        None => return (Some(*i), Some(w.id)),
                    }
                }
                (Some(*i), None)
            })
            .collect();
        // Inside a transition, when the storyline is what shows, blend the
        // outgoing and incoming clips (or either edge against transparent).
        let blend = top.filter(|i| layers[*i].lane == 0).and_then(|_| {
            let w = transition?;
            let from = w.from.and_then(|fi| story.get(fi).copied().flatten()).map(|fi| &layers[fi]).filter(|l| l.media.has_video);
            let to = w.to.and_then(|ti| story.get(ti).copied().flatten()).map(|ti| &layers[ti]).filter(|l| l.media.has_video);
            if from.is_none() && to.is_none() {
                return None;
            }
            let kind = tl.transition(w.id)?.kind.clone();
            let blend = Blend { kind, to: to.map(|lt| source_of(lt, w.start)), window: w.end - w.start, skip: a - w.start };
            Some((w.id, from.map(|lf| source_of(lf, w.start)), blend))
        });
        // A transition is one segment from start to end, whichever clip is
        // on top on each side of the cut.
        let key = match &blend {
            Some(b) => (None, Some(b.0), over_key),
            None => (top, None, over_key),
        };
        // Same source carrying on: one segment, so the decoder isn't restarted.
        if last.as_ref() == Some(&key) {
            video.last_mut().unwrap().end = b;
            continue;
        }
        last = Some(key);
        let overlays: Vec<Overlay> = over
            .iter()
            .map(|i| {
                let l = &layers[*i];
                if let Some(w) = window_of(l) {
                    if let Some(kind) = tl.transition(w.id).map(|t| t.kind.clone()) {
                        if let Some(to_id) = w.to_clip_id {
                            if let (Some(lf), Some(lt)) = (
                                layers.iter().find(|x| x.id == w.clip_id),
                                layers.iter().find(|x| x.id == to_id),
                            ) {
                                let to_ov = Overlay {
                                    clip_id: lt.id,
                                    src: source_of(lt, w.start),
                                    motion: lt.motion.clone(),
                                    offset: (w.start - lt.clip.0).secs(),
                                    blend: None,
                                };
                                return Overlay {
                                    clip_id: lf.id,
                                    src: source_of(lf, w.start),
                                    motion: lf.motion.clone(),
                                    offset: (w.start - lf.clip.0).secs(),
                                    blend: Some(OverlayBlend {
                                        kind,
                                        edge: retrocut_core::TransitionEdge::End,
                                        to: Some(Box::new(to_ov)),
                                        window: w.end - w.start,
                                        skip: a - w.start,
                                    }),
                                };
                            }
                        } else {
                            return Overlay {
                                clip_id: l.id,
                                src: source_of(l, w.start),
                                motion: l.motion.clone(),
                                offset: (w.start - l.clip.0).secs(),
                                blend: Some(OverlayBlend {
                                    kind,
                                    edge: w.edge,
                                    to: None,
                                    window: w.end - w.start,
                                    skip: a - w.start,
                                }),
                            };
                        }
                    }
                }
                Overlay { clip_id: l.id, src: source_of(l, a), motion: l.motion.clone(), offset: (a - l.clip.0).secs(), blend: None }
            })
            .collect();
        let seg = match blend {
            Some((_, from, blend)) => VideoSeg { start: a, end: b, source: from, blend: Some(blend), overlays, blur_behind: false },
            None => {
                let source = top.map(|i| source_of(&layers[i], a));
                let blur_behind = blur && source.as_ref().is_some_and(|s| crate::decode::fit_inside(s.width, s.height, frame) != frame);
                VideoSeg { start: a, end: b, source, blend: None, overlays, blur_behind }
            }
        };
        video.push(seg);
    }

    Plan { avatars: crate::avatars::Track::new(project), video, audio, duration, fps: (f.fps_num.max(1), f.fps_den.max(1)), size: (f.width.max(2), f.height.max(2)), mix: tl.mix.clone() }.without_slivers()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slivers_shorter_than_half_a_frame_fold_into_a_neighbour() {
        let seg = |a: f64, b: f64| VideoSeg { start: Time::from_secs(a), end: Time::from_secs(b), source: None, blend: None, overlays: Vec::new(), blur_behind: false };
        // 60 fps: a frame is 16.7 ms. 8 ms and 0.4 ms pieces, as left by an imported edit.
        let plan = Plan { avatars: Default::default(), video: vec![seg(0.0, 0.0004), seg(0.0004, 2.0), seg(2.0, 2.008), seg(2.008, 4.0), seg(4.0, 4.0079)], audio: Vec::new(), duration: Time::from_secs(4.0079), fps: (60, 1), size: (1920, 1080), mix: Default::default() }.without_slivers();
        let got: Vec<(f64, f64)> = plan.video.iter().map(|s| ((s.start.secs() * 1e4).round() / 1e4, (s.end.secs() * 1e4).round() / 1e4)).collect();
        assert_eq!(got, vec![(0.0, 2.008), (2.008, 4.0079)]);
        // Nothing left uncovered, nothing shorter than half a frame.
        assert!(plan.video.iter().all(|s| s.end - s.start >= Time::from_secs(1.0 / 120.0)));
    }

    fn s(x: f64) -> Time {
        Time::from_secs(x)
    }

    fn media(p: &mut Project, name: &str, video: bool, audio: bool) -> u64 {
        p.add_media(MediaItem {
            id: 0,
            path: name.into(),
            name: name.into(),
            duration: s(10.0),
            width: if video { 400 } else { 0 },
            height: if video { 240 } else { 0 },
            fps: 60.0,
            has_video: video,
            has_audio: audio,
            vfr: false,
            still: false,
            codec: String::new(),
        })
    }

    #[test]
    fn storyline_becomes_back_to_back_segments() {
        let mut p = Project::default();
        let (a, b) = (media(&mut p, "a.mp4", true, true), media(&mut p, "b.mp4", true, false));
        p.timeline.append(a, "a", s(1.0), s(2.0), s(10.0)).unwrap();
        p.timeline.append(b, "b", s(0.0), s(3.0), s(10.0)).unwrap();
        let plan = plan(&p);
        assert_eq!(plan.duration, s(5.0));
        assert_eq!(plan.video.len(), 2);
        assert_eq!((plan.video[0].start, plan.video[0].end), (s(0.0), s(2.0)));
        assert_eq!(plan.video[0].source.as_ref().unwrap().source_in, s(1.0));
        assert_eq!((plan.video[1].start, plan.video[1].end), (s(2.0), s(5.0)));
        // Only a.mp4 has sound.
        assert_eq!(plan.audio.len(), 1);
        assert_eq!((plan.audio[0].start, plan.audio[0].end, plan.audio[0].source_in), (s(0.0), s(2.0), s(1.0)));
    }

    #[test]
    fn connected_video_covers_the_storyline_then_hands_back() {
        let mut p = Project::default();
        let (a, b) = (media(&mut p, "a.mp4", true, true), media(&mut p, "broll.mp4", true, false));
        let clip = p.timeline.append(a, "a", s(0.0), s(6.0), s(10.0)).unwrap();
        p.timeline.connect(clip, s(2.0), b, "broll", s(0.5), s(1.0), 1).unwrap();
        let plan = plan(&p);
        let got: Vec<_> = plan
            .video
            .iter()
            .map(|v| (v.start, v.end, v.source.as_ref().map(|x| (x.path.to_string_lossy().into_owned(), x.source_in))))
            .collect();
        assert_eq!(
            got,
            vec![
                (s(0.0), s(2.0), Some(("a.mp4".into(), s(0.0)))),
                (s(2.0), s(3.0), Some(("broll.mp4".into(), s(0.5)))),
                // Back on a.mp4, 3 s into it.
                (s(3.0), s(6.0), Some(("a.mp4".into(), s(3.0)))),
            ]
        );
    }

    #[test]
    fn a_background_takes_the_frames_shape_and_the_blurred_backdrop_marks_clips_that_dont_fill() {
        let mut p = Project::default();
        let (a, bg) = (media(&mut p, "a.mp4", true, true), media(&mut p, "antoncut-bg:anton-retro", true, false));
        p.timeline.append(a, "a", s(0.0), s(2.0), s(10.0)).unwrap();
        p.timeline.append(bg, "bg", s(5.0), s(2.0), s(24.0 * 3600.0)).unwrap();
        p.backdrop = Some(background::BLURRED_CLIP.into());
        let f = p.format();
        let plan = plan(&p);
        let bg_src = plan.video[1].source.as_ref().unwrap();
        // Added as 400x240 but drawn at the frame's own shape, carrying on from its source time.
        assert_eq!(((bg_src.width, bg_src.height), bg_src.source_in), ((f.width, f.height), s(5.0)));
        // a.mp4 (5:3) doesn't fill a 16:9 frame; the background does.
        assert_eq!(plan.video.iter().map(|v| v.blur_behind).collect::<Vec<_>>(), vec![true, false]);
        assert!(plan.video[0].layered());
    }

    #[test]
    fn audio_only_storyline_clip_has_no_picture_and_music_mixes_in() {
        let mut p = Project::default();
        let (vo, music) = (media(&mut p, "vo.wav", false, true), media(&mut p, "music.mp3", false, true));
        let clip = p.timeline.append(vo, "vo", s(0.0), s(4.0), s(10.0)).unwrap();
        // Music extends past the main clip and plays to its full end.
        p.timeline.connect(clip, s(1.0), music, "music", s(0.0), s(9.0), -1).unwrap();
        let plan = plan(&p);
        assert_eq!(plan.video, vec![VideoSeg { start: s(0.0), end: s(10.0), source: None, blend: None, overlays: Vec::new(), blur_behind: false }]);
        assert_eq!(plan.audio.len(), 2);
        assert_eq!((plan.audio[1].start, plan.audio[1].end), (s(1.0), s(10.0)));
    }

    #[test]
    fn split_clip_plays_as_one_unbroken_segment() {
        let mut p = Project::default();
        let a = media(&mut p, "a.mp4", true, true);
        p.timeline.append(a, "a", s(0.0), s(6.0), s(10.0)).unwrap();
        p.timeline.split_at(s(2.0)).unwrap();
        // Two clips, but they are different layers, so two segments that line
        // up exactly in source time.
        let plan = plan(&p);
        assert_eq!(plan.video.len(), 2);
        assert_eq!(plan.video[1].source.as_ref().unwrap().source_in, s(2.0));
    }

    #[test]
    fn a_moved_clip_is_drawn_over_the_storyline_not_instead_of_it() {
        let mut p = Project::default();
        let (a, b) = (media(&mut p, "a.mp4", true, true), media(&mut p, "pip.mp4", true, false));
        let clip = p.timeline.append(a, "a", s(0.0), s(6.0), s(10.0)).unwrap();
        let pip = p.timeline.connect(clip, s(2.0), b, "pip", s(0.0), s(2.0), 1).unwrap();
        *p.timeline.motion_mut(pip).unwrap() = Motion::preset("Bottom right", s(2.0)).unwrap();
        let plan = plan(&p);
        assert_eq!(plan.video.len(), 3);
        let mid = &plan.video[1];
        // a.mp4 stays underneath, 2 s in, with the picture-in-picture on top.
        assert_eq!(mid.source.as_ref().unwrap().source_in, s(2.0));
        assert_eq!(mid.overlays.len(), 1);
        assert_eq!(mid.overlays[0].src.path.to_string_lossy(), "pip.mp4");
        // Halfway through, the overlay's keyframe clock has moved on too.
        let one = plan.frame_at(s(3.0)).unwrap();
        assert_eq!(one.video[0].overlays[0].offset, 1.0);
    }

    #[test]
    fn empty_timeline_is_an_empty_plan() {
        let plan = plan(&Project::default());
        assert!(plan.video.is_empty() && plan.audio.is_empty());
        assert_eq!(plan.duration, Time::ZERO);
    }

    #[test]
    fn a_transition_blends_both_clips_and_crossfades_their_sound() {
        let mut p = Project::default();
        let (a, b) = (media(&mut p, "a.mp4", true, true), media(&mut p, "b.mp4", true, true));
        let ca = p.timeline.append(a, "a", s(1.0), s(4.0), s(10.0)).unwrap();
        // b starts 0.2 s into its file: only 0.2 s of footage before the cut.
        p.timeline.append(b, "b", s(0.2), s(4.0), s(10.0)).unwrap();
        p.timeline.set_transition(ca, "wipeleft", s(1.0)).unwrap();
        let plan = plan(&p);
        let got: Vec<_> = plan.video.iter().map(|v| (v.start, v.end, v.blend.is_some())).collect();
        assert_eq!(got, [(s(0.0), s(3.5), false), (s(3.5), s(4.5), true), (s(4.5), s(8.0), false)]);
        let mid = &plan.video[1];
        // At the start of the transition a is 3.5 s in (from 1.0) and b is 0.5 s before its in point.
        assert_eq!(mid.source.as_ref().unwrap().source_in, s(4.5));
        let blend = mid.blend.as_ref().unwrap();
        assert_eq!((blend.kind.as_str(), blend.to.as_ref().unwrap().source_in, blend.window), ("wipeleft", s(-0.3), s(1.0)));
        // a's sound runs on to 4.5 s fading out; b's starts as early as its footage allows.
        assert_eq!((plan.audio[0].end, plan.audio[0].fade_out), (s(4.5), Some((s(3.5), s(4.5)))));
        assert_eq!((plan.audio[1].start, plan.audio[1].source_in), (s(3.8), s(0.0)));
        assert_eq!(plan.audio[1].gain(s(4.0)), 0.5);
        assert_eq!(plan.audio[0].gain(s(4.0)), 0.5);
        // A still taken halfway through keeps its place in the transition.
        let one = plan.frame_at(s(4.0)).unwrap();
        assert_eq!(one.video[0].blend.as_ref().unwrap().skip, s(0.5));
        assert_eq!(plan.duration, s(8.0));
    }
    #[test]
    fn fx_clock_keeps_clip_local_keys_on_trimmed_sources_and_segment_seeks() {
        let mut p = Project::default();
        let a = media(&mut p,"clip.mp4",true,false);
        let clip = p.timeline.append(a,"clip",s(4.0),s(5.0),s(10.0)).unwrap();
        let mut e = Effect::new("blur");
        e.set_key(s(0.0),0.0,retrocut_core::Ease::Linear);
        e.set_key(s(4.0),1.0,retrocut_core::Ease::Linear);
        p.timeline.effects_mut(clip).unwrap().push(e);
        let plan = plan(&p);
        let src = plan.video[0].source.as_ref().unwrap();
        assert!((src.effects[0].amount_at(src.source_in+s(2.0))-0.5).abs()<0.001);
        let segment = plan.video[0].from_offset(s(2.0));
        let src = segment.source.as_ref().unwrap();
        assert!((src.effects[0].amount_at(src.source_in)-0.5).abs()<0.001);
        assert_eq!(p.timeline.effects(clip).unwrap()[0].keys[0].at,s(0.0));
    }

}
