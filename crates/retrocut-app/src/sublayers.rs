//! Sub-layers: rows that open under a timeline track, so everything about
//! that track is right there without cluttering the timeline when closed.
//!
//! A picture track (V1, V2, ...) opens its Motion rows, one per property its
//! clips animate (Size, Position, Turn, Opacity, Crop) with each keyframe as
//! a diamond, and an Effects row. A sound track that carries the voice opens
//! its Captions. The small arrow on a track's header opens and closes them;
//! which tracks are open is saved with the project.
//!
//! This file also holds the rest of the track header: the name and colour a
//! track can be given, and its mute / solo / lock / hide buttons.

use crate::inspector_ui;
use crate::tracks::{self, Layout, MenuTarget, Track};
use crate::{accent, App, BG2, CLIP_AUDIO, CLIP_VIDEO, DIM, LINE, TEXT};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use retrocut_core::captions::{self, Line};
use retrocut_core::{ClipId, Ease, EditError, MediaId, Motion, Time, Timeline, Transform};

// ---- what a track opens ------------------------------------------------------

/// A property that keyframes can animate. Each gets its own Motion row.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Prop {
    Size,
    Position,
    Turn,
    Opacity,
    Crop,
}

impl Prop {
    pub const ALL: [Prop; 5] = [Prop::Size, Prop::Position, Prop::Turn, Prop::Opacity, Prop::Crop];

    pub fn name(self) -> &'static str {
        match self {
            Prop::Size => "Size",
            Prop::Position => "Position",
            Prop::Turn => "Turn",
            Prop::Opacity => "Opacity",
            Prop::Crop => "Crop",
        }
    }

    /// Whether this property is different in `a` and `b`. Uneven zoom
    /// counts as size and a flip as turning, the way the Inspector groups them.
    pub fn differs(self, a: &Transform, b: &Transform) -> bool {
        match self {
            Prop::Size => a.scale != b.scale || a.stretch != b.stretch,
            Prop::Position => a.pos != b.pos,
            Prop::Turn => a.rotation != b.rotation || a.flip != b.flip,
            Prop::Opacity => a.opacity != b.opacity,
            Prop::Crop => a.crop != b.crop,
        }
    }
}

/// The properties a clip's keyframes change, in the order of `Prop::ALL`.
pub fn animated_props(m: &Motion) -> Vec<Prop> {
    Prop::ALL.into_iter().filter(|p| m.keys.windows(2).any(|w| p.differs(&w[0].value, &w[1].value))).collect()
}

/// Whether keyframe `i` matters to `prop`: the property changes on the way
/// into it or on the way out. Keys that only hold other properties stay off
/// that property's row, so each row shows where its own property moves.
pub fn key_touches(m: &Motion, i: usize, prop: Prop) -> bool {
    let Some(k) = m.keys.get(i) else { return false };
    let before = i.checked_sub(1).and_then(|j| m.keys.get(j)).is_some_and(|p| prop.differs(&p.value, &k.value));
    let after = m.keys.get(i + 1).is_some_and(|n| prop.differs(&k.value, &n.value));
    before || after
}

/// One sub-layer row.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SubRow {
    Audio,
    /// Keyframes for one property, or every keyframe (`None`) while the
    /// clips on the track don't animate anything yet.
    Keys(Option<Prop>),
    Effects,
    Captions,
}

impl SubRow {
    pub fn label(self) -> &'static str {
        match self {
            SubRow::Audio => "Audio",
            SubRow::Keys(Some(p)) => p.name(),
            SubRow::Keys(None) => "Keyframes",
            SubRow::Effects => "Effects",
            SubRow::Captions => "Captions",
        }
    }
}

/// The rows a track opens. A picture track: Audio sublayer, one Motion row per property
/// that `props` says its clips animate (or a single Keyframes row when they
/// animate nothing, so there is somewhere to add the first), then Effects.
/// A sound track: its Captions, only when it carries a transcribed voice.
pub fn sub_rows(video: bool, props: &[Prop], has_voice: bool) -> Vec<SubRow> {
    if video {
        let mut rows: Vec<SubRow> = vec![SubRow::Audio];
        let mut keys: Vec<SubRow> = Prop::ALL.into_iter().filter(|p| props.contains(p)).map(|p| SubRow::Keys(Some(p))).collect();
        if keys.is_empty() {
            keys.push(SubRow::Keys(None));
        }
        rows.append(&mut keys);
        rows.push(SubRow::Effects);
        rows
    } else if has_voice {
        vec![SubRow::Captions]
    } else {
        Vec::new()
    }
}

/// Every track's open sub-layer rows this frame.
pub type Open = Vec<(Track, Vec<SubRow>)>;

/// The rows open under `track`, if any.
pub fn rows_of(open: &Open, track: Track) -> &[SubRow] {
    open.iter().find(|(t, _)| *t == track).map_or(&[], |(_, rows)| rows.as_slice())
}

// ---- keyframe edits (pure) -----------------------------------------------------

/// Two keyframes closer than this are the same one (as in `Motion`).
const SAME: f64 = 1e-3;

/// `m` with the keyframe at `from` moved to `to` (clip time), kept in time
/// order. `None` when there is no keyframe at `from`, or another keyframe
/// already sits at `to` (two can't share a time).
pub fn retime_key(m: &Motion, from: Time, to: Time) -> Option<Motion> {
    let i = m.keys.iter().position(|k| (k.at - from).secs().abs() < SAME)?;
    let to = to.max(Time::ZERO);
    if m.keys.iter().enumerate().any(|(j, k)| j != i && (k.at - to).secs().abs() < SAME) {
        return None;
    }
    let mut out = m.clone();
    out.keys[i].at = to;
    out.keys.sort_by_key(|k| k.at);
    Some(out)
}

/// `m` with a keyframe added at `local` holding the picture as it is there.
/// The first keyframe on a clip also pins the start, so adding one doesn't
/// change how the clip looks before it (as the Inspector's "Add keyframe"
/// does). `None` when there is already a keyframe there.
pub fn key_at(m: &Motion, local: Time) -> Option<Motion> {
    if m.keys.iter().any(|k| (k.at - local).secs().abs() < SAME) {
        return None;
    }
    let mut out = m.clone();
    let now = m.at(local.secs());
    if out.keys.is_empty() && local > Time::ZERO {
        out.add_key(Time::ZERO, now);
    }
    out.add_key(local, now);
    Some(out)
}

/// A keyframe diamond being dragged along a Motion row. Every frame works
/// from the timeline as it was when the drag began, like a trim.
pub struct KeyDrag {
    clip: ClipId,
    effect: Option<usize>,
    track: Track,
    /// The keyframe's time in the clip when the drag began, and now.
    from: Time,
    now: Time,
    clip_start: Time,
    clip_len: Time,
    start_x: f32,
    snapshot: Timeline,
}

/// A caption line's start or end being dragged on the Captions row. Like a
/// trim, every frame works from the timeline as it was when the drag began.
pub struct CaptionDrag {
    /// The word the line starts (start edge) or ends (end edge) with.
    word: captions::Spoken,
    start: bool,
    /// The edge's time and its hand-made shift when the drag began.
    from: f64,
    base: f64,
    start_x: f32,
    snapshot: Timeline,
}

// ---- track header (pure) -----------------------------------------------------

/// A toggle button on a track header.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Toggle {
    Mute,
    Solo,
    Lock,
    Hide,
    Props,
}

impl Toggle {
    fn tip(self, on: bool) -> &'static str {
        match (self, on) {
            (Toggle::Mute, false) => "Mute this track (playback and export)",
            (Toggle::Mute, true) => "Muted: click to hear it again",
            (Toggle::Solo, false) => "Solo: hear only this track (and other solo tracks)",
            (Toggle::Solo, true) => "Solo is on: click to hear every track",
            (Toggle::Lock, false) => "Lock: its clips can't be selected, moved, trimmed or deleted",
            (Toggle::Lock, true) => "Locked: click to unlock",
            (Toggle::Hide, false) => "Hide this track's pictures in the viewer and the export",
            (Toggle::Hide, true) => "Hidden: click to show it again",
            (Toggle::Props, _) => "Layer properties: mute, volume, colour, name, and captions",
        }
    }
}

/// The buttons a track's header has, left to right. Sound tracks mute and
/// solo through the mixer; picture tracks above the main one can be hidden,
/// and muted too: phone or camera clips there carry their own sound.
pub fn toggles_for(track: Track) -> &'static [Toggle] {
    match track {
        Track::V1 => &[Toggle::Mute, Toggle::Lock, Toggle::Props],
        Track::Connected(l) if l > 0 => &[Toggle::Mute, Toggle::Hide, Toggle::Lock, Toggle::Props],
        Track::Title(_) | Track::Bg(_) => &[Toggle::Hide, Toggle::Lock, Toggle::Props],
        _ => &[Toggle::Mute, Toggle::Solo, Toggle::Lock, Toggle::Props],
    }
}

/// The mixer lane a track's mute, solo and volume use (see `Mix`): A1/V1 is
/// the main audio (0), A2 is -1 and so on; the sound of picture tracks above
/// is V2 = 1, V3 = 2 and so on.
pub fn mixer_lane(track: Track) -> Option<i32> {
    match track {
        Track::A1 | Track::V1 => Some(0),
        Track::Connected(l) if l != 0 => Some(l),
        _ => None,
    }
}

/// Where the parts of a track header go, for a track row `row`.
pub struct HeaderParts {
    pub arrow: Rect,
    pub badge: Rect,
    pub name: Rect,
    pub buttons: Vec<(Toggle, Rect)>,
}

const BUTTON: f32 = 17.0;

pub fn header_parts(row: Rect, toggles: &[Toggle]) -> HeaderParts {
    let cy = row.center().y;
    let arrow = Rect::from_center_size(Pos2::new(row.left() + 9.0, cy), Vec2::splat(14.0));
    let badge = Rect::from_center_size(Pos2::new(row.left() + 32.0, cy), Vec2::new(26.0, 17.0));
    let mut x = row.right() - 4.0;
    let mut buttons: Vec<(Toggle, Rect)> = toggles
        .iter()
        .rev()
        .map(|t| {
            let r = Rect::from_min_size(Pos2::new(x - BUTTON, cy - BUTTON / 2.0), Vec2::splat(BUTTON));
            x -= BUTTON + 2.0;
            (*t, r)
        })
        .collect();
    buttons.reverse();
    let name = Rect::from_min_max(Pos2::new(badge.right() + 6.0, row.top()), Pos2::new((x - 2.0).max(badge.right() + 6.0), row.bottom()));
    HeaderParts { arrow, badge, name, buttons }
}

/// The colours a track can be given from its header's menu.
pub(crate) fn track_colour_picker(ui: &mut egui::Ui, current: Option<[u8; 3]>) -> Option<Option<[u8; 3]>> {
    ui.label(egui::RichText::new("Colour").color(DIM).small());
    let mut pick: Option<Option<[u8; 3]>> = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for (name, rgb) in TRACK_COLOURS {
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
            ui.painter().rect_filled(r, 3.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
            if current == Some(rgb) {
                ui.painter().rect_stroke(r, 3.0, Stroke::new(2.0_f32, Color32::WHITE), StrokeKind::Outside);
            } else if resp.hovered() {
                ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0_f32, TEXT), StrokeKind::Outside);
            }
            if resp.on_hover_text(name).clicked() {
                pick = Some(Some(rgb));
            }
        }
        if ui.small_button("Default").clicked() {
            pick = Some(None);
        }
    });
    pick
}

pub const TRACK_COLOURS: [(&str, [u8; 3]); 8] = [
    ("Red", [190, 64, 64]),
    ("Orange", [204, 116, 40]),
    ("Yellow", [178, 152, 36]),
    ("Green", [62, 148, 76]),
    ("Teal", [38, 144, 148]),
    ("Blue", [58, 106, 190]),
    ("Purple", [128, 84, 190]),
    ("Pink", [190, 74, 140]),
];

/// A clip's fill on a coloured track: mostly the track's colour, with a
/// little of the clip's own kind (video, still, FX) still showing.
pub fn tint(base: Color32, colour: [u8; 3]) -> Color32 {
    let mix = |a: u8, b: u8| (a as f32 * 0.3 + b as f32 * 0.7).round() as u8;
    Color32::from_rgba_unmultiplied(mix(base.r(), colour[0]), mix(base.g(), colour[1]), mix(base.b(), colour[2]), base.a())
}

/// Thin diagonal lines over a locked clip, so it reads as fixed in place.
pub fn paint_locked(p: &egui::Painter, r: Rect) {
    let p = p.with_clip_rect(p.clip_rect().intersect(r));
    p.rect_filled(r, 3.0, Color32::from_black_alpha(90));
    let stroke = Stroke::new(1.0_f32, Color32::from_white_alpha(28));
    let mut x = r.left() - r.height();
    while x < r.right() {
        p.line_segment([Pos2::new(x, r.bottom()), Pos2::new(x + r.height(), r.top())], stroke);
        x += 7.0;
    }
}

/// The background colour of the caption blocks.
const CAPTION_FILL: Color32 = Color32::from_rgb(122, 104, 46);

/// A keyframe's diamond, centred on `c`.
fn diamond(p: &egui::Painter, c: Pos2, d: f32, fill: Color32) {
    p.add(egui::Shape::convex_polygon(
        vec![c + Vec2::new(0.0, -d), c + Vec2::new(d, 0.0), c + Vec2::new(0.0, d), c + Vec2::new(-d, 0.0)],
        fill,
        Stroke::new(1.0_f32, Color32::BLACK),
    ));
}

/// A clip on a track, as far as the sub-layers care.
#[derive(Clone, Copy)]
pub struct OnTrack {
    pub id: ClipId,
    pub start: Time,
    pub len: Time,
    pub media: MediaId,
}

/// What the sub-layers did with this frame's pointer, for the timeline.
#[derive(Default)]
pub struct SubOutcome {
    /// The press or click was used here: the timeline mustn't also seek,
    /// select or drag for it.
    pub claimed: bool,
    /// Where a dragged keyframe snapped to, for the guide line.
    pub guide: Option<f64>,
    /// A right-click on a keyframe.
    pub menu: Option<MenuTarget>,
}

/// What a click on a sub-layer row landed on.
enum Hit {
    Key(ClipId, Time, Time, Option<usize>),
    Effects(ClipId),
    Caption(usize),
    /// A caption line's start (true) or end edge.
    CaptionEdge(usize, bool),
}

impl App {
    /// What dragging an edge of caption line `n` moves: the word it belongs
    /// to, whether that is a line's start, and the edge's time now. The end
    /// of a line that runs straight into the next is the next line's start,
    /// so dragging it moves that boundary for both.
    fn caption_edge(&self, n: usize, start: bool) -> Option<(captions::Spoken, bool, f64)> {
        let lines = self.caption_lines();
        let line = lines.get(n)?;
        if start {
            return Some((line.words.first()?.clone(), true, line.start.secs()));
        }
        match lines.get(n + 1).filter(|next| next.start == line.end) {
            Some(next) => Some((next.words.first()?.clone(), true, next.start.secs())),
            None => Some((line.words.last()?.clone(), false, line.end.secs())),
        }
    }

    // ---- which tracks, which clips ---------------------------------------------

    /// The clips drawn on a track. A sound track also counts the sound of
    /// clips above the main track that shows on its row.
    pub(crate) fn clips_on(&self, track: Track) -> Vec<OnTrack> {
        let tl = &self.project.timeline;
        let has = |m: MediaId, video: bool| self.project.media(m).is_some_and(|x| if video { x.has_video } else { x.has_audio });
        match track {
            Track::V1 | Track::A1 => {
                let video = track == Track::V1;
                tl.spans()
                    .into_iter()
                    .filter_map(|s| {
                        let c = &tl.clips[s.index];
                        let shown = if video { has(c.media, true) } else { has(c.media, false) && !c.audio_detached };
                        shown.then_some(OnTrack { id: c.id, start: s.start, len: s.end - s.start, media: c.media })
                    })
                    .collect()
            }
            Track::Title(_) => Vec::new(),
            Track::Connected(_) | Track::Bg(_) => {
                let lane = track.lane().unwrap_or(0);
                let mut out: Vec<OnTrack> = tl
                    .connected
                    .iter()
                    .filter(|c| tracks::shown_lane(c.lane, self.has_picture(c.media)) == lane)
                    .filter_map(|c| Some(OnTrack { id: c.id, start: tl.connected_start(c)?, len: c.duration, media: c.media }))
                    .collect();
                if retrocut_core::timeline::lane_is_sound(lane) {
                    for (id, row) in self.sound_parts() {
                        let Some(c) = tl.connected.iter().find(|c| c.id == id).filter(|_| row == lane) else { continue };
                        if let Some(start) = tl.connected_start(c) {
                            out.push(OnTrack { id, start, len: c.duration, media: c.media });
                        }
                    }
                }
                out
            }
        }
    }

    /// Whether a sound track carries a transcribed voice (its captions).
    fn has_voice(&self, track: Track) -> bool {
        !track.is_video() && self.clips_on(track).iter().any(|c| self.project.transcripts.get(&c.media).is_some_and(|w| !w.is_empty()))
    }

    /// The sub-layer rows `track` would open.
    fn rows_for(&self, track: Track) -> Vec<SubRow> {
        let video = track.is_video();
        let mut props: Vec<Prop> = Vec::new();
        if video {
            for c in self.clips_on(track) {
                if let Some(m) = self.project.timeline.motion(c.id) {
                    props.extend(animated_props(m));
                }
            }
        }
        sub_rows(video, &props, !video && self.has_voice(track))
    }

    /// Whether `track` has anything to open (its header shows the arrow).
    pub(crate) fn can_open(&self, track: Track) -> bool {
        !self.rows_for(track).is_empty()
    }

    /// The sub-layers open under each track of `base` this frame.
    pub(crate) fn open_sublayers(&self, base: Layout) -> Open {
        (0..base.rows())
            .filter_map(|row| base.track(row))
            .filter(|t| self.project.tracks.get(&t.short_name()).is_some_and(|s| s.open))
            .map(|t| (t, self.rows_for(t)))
            .filter(|(_, rows)| !rows.is_empty())
            .collect()
    }

    // ---- names, colours, lock and hide ---------------------------------------------

    /// A track's name: the one it was given, or the usual one.
    pub(crate) fn track_name(&self, track: Track) -> String {
        let style = self.project.tracks.get(&track.short_name());
        style.map(|s| s.name.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| track.long_name())
    }

    /// The fill for a clip of kind colour `base` on `track`.
    pub(crate) fn track_fill(&self, track: Track, base: Color32) -> Color32 {
        match self.project.tracks.get(&track.short_name()).and_then(|s| s.colour) {
            Some(c) => tint(base, c),
            None => base,
        }
    }

    pub(crate) fn track_locked(&self, track: Track) -> bool {
        self.project.tracks.get(&track.short_name()).is_some_and(|s| s.locked)
    }

    pub(crate) fn track_hidden(&self, track: Track) -> bool {
        match track {
            Track::Connected(l) => self.project.lane_hidden(l),
            Track::Bg(n) => self.project.lane_hidden(retrocut_core::timeline::bg_lane(n)),
            Track::Title(_) => self.project.tracks.get(&track.short_name()).is_some_and(|s| s.hidden),
            _ => false,
        }
    }

    /// Whether a clip sits on a locked track. A main-track clip is locked
    /// with either V1 or A1, since its picture and sound move together.
    pub(crate) fn clip_locked(&self, id: ClipId) -> bool {
        if self.project.timeline.index_of(id).is_ok() {
            return self.track_locked(Track::V1) || self.track_locked(Track::A1);
        }
        if let Some((lane, _)) = self.connected_lane(id) {
            return self.track_locked(Track::from_lane(lane));
        }
        self.title_locked(id)
    }

    pub(crate) fn title_lane(&self, id: u64) -> Option<i32> {
        let (_, placed) = self.title_lane_layout();
        placed.into_iter().find(|(tid, _)| *tid == id).map(|(_, lane)| lane as i32)
    }

    pub(crate) fn title_locked(&self, id: u64) -> bool {
        self.title_lane(id).is_some_and(|lane| self.track_locked(Track::Title(lane + 1)))
    }

    pub(crate) fn title_hidden(&self, id: u64) -> bool {
        self.title_lane(id).is_some_and(|lane| self.track_hidden(Track::Title(lane + 1)))
    }

    /// A mixer lane's name, with the name its timeline track was given.
    pub(crate) fn mixer_lane_name(&self, lane: i32) -> String {
        let track = match lane {
            0 => Track::A1,
            l => Track::Connected(l),
        };
        let given = self.project.tracks.get(&track.short_name()).map(|s| s.name.trim().to_string()).filter(|n| !n.is_empty());
        match given {
            Some(n) if lane > 0 => format!("{n} sound"),
            Some(n) => n,
            None => crate::sound_ui::lane_name(lane),
        }
    }

    fn toggle_on(&self, track: Track, t: Toggle) -> bool {
        let mix = &self.project.timeline.mix;
        match t {
            Toggle::Mute => mixer_lane(track).is_some_and(|l| mix.muted.contains(&l)),
            Toggle::Solo => mixer_lane(track).is_some_and(|l| mix.solo.contains(&l)),
            Toggle::Lock => self.track_locked(track),
            Toggle::Hide => self.track_hidden(track),
            Toggle::Props => self.tracks.layer_props == Some(track),
        }
    }

    /// A header button. Mute and solo go through the mixer as an undo step,
    /// so playback and the export follow; lock and hide are the track's own.
    fn flip_toggle(&mut self, track: Track, t: Toggle) {
        let name = track.short_name();
        let on = self.toggle_on(track, t);
        match t {
            Toggle::Props => {
                self.tracks.layer_props = if on { None } else { Some(track) };
            }
            Toggle::Mute | Toggle::Solo => {
                let Some(lane) = mixer_lane(track) else { return };
                let what = match (t, on) {
                    (Toggle::Mute, false) => format!("Muted {name}"),
                    (Toggle::Mute, true) => format!("Unmuted {name}"),
                    (_, false) => format!("Solo on {name}"),
                    (_, true) => format!("Solo off {name}"),
                };
                self.edit(&what, |tl| {
                    let list = if t == Toggle::Mute { &mut tl.mix.muted } else { &mut tl.mix.solo };
                    if on {
                        list.retain(|l| *l != lane);
                    } else {
                        list.push(lane);
                    }
                    Ok::<(), EditError>(())
                });
            }
            Toggle::Lock => {
                self.project.set_track_style(&name, |s| s.locked = !on);
                if !on && self.selected.is_some_and(|id| self.clip_locked(id)) {
                    self.selected = None;
                }
                self.dirty = true;
                self.status = if on { format!("Unlocked {name}.") } else { format!("Locked {name}: its clips stay where they are.") };
            }
            Toggle::Hide => {
                self.project.set_track_style(&name, |s| s.hidden = !on);
                self.dirty = true;
                // The viewer and the export work from a new plan.
                self.rev += 1;
                self.status = if on { format!("{name} shows again.") } else { format!("Hid {name}: its pictures are left out of the viewer and the export.") };
            }
        }
    }

    fn set_open(&mut self, track: Track, open: bool) {
        self.project.set_track_style(&track.short_name(), |s| s.open = open);
        self.dirty = true;
    }

    // ---- track headers -----------------------------------------------------------

    /// Track headers down the left: an arrow that opens the sub-layers, a
    /// badge ("V3", "A2") in the track's colour, its name, its buttons, and
    /// the open sub-layers' names under it. Lined up with `tracks::paint_rows`.
    pub(crate) fn paint_track_headers(&self, p: &egui::Painter, layout: Layout, open: &Open, left: f32, top: f32, width: f32) {
        let mut y = top;
        let sub_h = layout.sub_height();
        for row in 0..layout.rows() {
            let Some(track) = layout.track(row) else { continue };
            let th = layout.track_height(track);
            if th <= 0.0 {
                continue;
            }
            let r = Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, th));
            p.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0_f32, LINE));
            let toggles = toggles_for(track);
            let parts = header_parts(r, toggles);
            let subs = rows_of(open, track);
            if self.can_open(track) {
                let c = parts.arrow.center();
                let d = 4.0;
                let tri = if subs.is_empty() {
                    vec![c + Vec2::new(-d * 0.6, -d), c + Vec2::new(d * 0.8, 0.0), c + Vec2::new(-d * 0.6, d)]
                } else {
                    vec![c + Vec2::new(-d, -d * 0.6), c + Vec2::new(d, -d * 0.6), c + Vec2::new(0.0, d * 0.8)]
                };
                p.add(egui::Shape::convex_polygon(tri, if subs.is_empty() { DIM } else { TEXT }, Stroke::NONE));
            }
            let base = if track.is_video() { CLIP_VIDEO } else { CLIP_AUDIO };
            p.rect_filled(parts.badge, 3.0, self.track_fill(track, base).linear_multiply(0.7));
            p.text(parts.badge.center(), Align2::CENTER_CENTER, track.short_name(), FontId::proportional(10.5), Color32::WHITE);
            let renaming = self.tracks.renaming.as_ref().is_some_and(|(n, _)| *n == track.short_name());
            if !renaming {
                let colour = if self.track_hidden(track) { DIM } else { TEXT };
                p.with_clip_rect(parts.name).text(parts.name.left_center(), Align2::LEFT_CENTER, self.track_name(track), FontId::proportional(11.0), colour);
            }
            self.paint_toggles(p, &parts, track);
            y += th;
            for sub in subs {
                let s = Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, sub_h));
                p.rect_filled(s, 0.0, tracks::SUB_FILL);
                p.line_segment([s.left_top(), s.right_top()], Stroke::new(1.0_f32, Color32::from_rgb(28, 28, 32)));
                // A short stem from the badge shows which track it belongs to.
                let x = parts.badge.center().x;
                p.line_segment([Pos2::new(x, s.top()), Pos2::new(x, s.center().y)], Stroke::new(1.0_f32, Color32::from_gray(70)));
                p.line_segment([Pos2::new(x, s.center().y), Pos2::new(x + 8.0, s.center().y)], Stroke::new(1.0_f32, Color32::from_gray(70)));
                p.text(Pos2::new(left + 52.0, s.center().y), Align2::LEFT_CENTER, sub.label(), FontId::proportional(10.0), DIM);
                y += sub_h;
            }
        }
        p.line_segment([Pos2::new(left, y), Pos2::new(left + width, y)], Stroke::new(1.0_f32, LINE));
    }

    pub(crate) fn paint_toggles(&self, p: &egui::Painter, parts: &HeaderParts, track: Track) {
        for (t, b) in &parts.buttons {
            let on = self.toggle_on(track, *t);
            let fill = match (t, on) {
                (_, false) => BG2,
                (Toggle::Solo, true) => Color32::from_rgb(196, 160, 40),
                (Toggle::Mute | Toggle::Hide | Toggle::Props, true) => accent().linear_multiply(0.85),
                (Toggle::Lock, true) => Color32::from_gray(96),
            };
            p.rect_filled(*b, 3.0, fill);
            let ink = if on { Color32::WHITE } else { DIM };
            match t {
                Toggle::Mute => {
                    p.text(b.center(), Align2::CENTER_CENTER, "M", FontId::proportional(10.0), ink);
                }
                Toggle::Solo => {
                    p.text(b.center(), Align2::CENTER_CENTER, "S", FontId::proportional(10.0), ink);
                }
                Toggle::Lock => paint_lock(p, b.shrink(4.0), ink),
                Toggle::Hide => paint_eye(p, b.shrink(3.0), ink, on),
                Toggle::Props => {
                    p.text(b.center(), Align2::CENTER_CENTER, "⚙", FontId::proportional(11.0), ink);
                }
            }
        }
    }

    pub(crate) fn handle_toggles(&mut self, ui: &mut egui::Ui, parts: &HeaderParts, track: Track, clip: Rect) {
        let short = track.short_name();
        for (t, b) in &parts.buttons {
            let b = b.intersect(clip);
            if !b.is_positive() {
                continue;
            }
            let on = self.toggle_on(track, *t);
            let r = ui.interact(b, egui::Id::new(("track-toggle", short.as_str(), *t as u8)), Sense::click()).on_hover_text(t.tip(on));
            if r.clicked() {
                self.flip_toggle(track, *t);
            }
        }
    }

    /// The header's clickable parts: the arrow, the buttons, double-click to
    /// rename, the right-click menu, and the "+" buttons that add a video
    /// track (top) or an audio track (bottom). `rows_top` is where the first
    /// row starts; `plus_top` is the top button's place in the band above.
    /// `rows_clip` is the part of the rows on screen below the pinned ruler:
    /// rows scrolled under it can't be clicked through it.
    pub(crate) fn track_header_controls(&mut self, ui: &mut egui::Ui, layout: Layout, rows_top: Pos2, width: f32, plus_top: Rect, rows_clip: Rect) {
        for row in 0..layout.rows() {
            let Some(track) = layout.track(row) else { continue };
            let Some((top, height)) = layout.span(track, rows_top.y) else { continue };
            let full = Rect::from_min_size(Pos2::new(rows_top.x, top), Vec2::new(width, height));
            let rect = full.intersect(rows_clip);
            if !rect.is_positive() {
                continue;
            }
            let short = track.short_name();
            let parts = header_parts(full, toggles_for(track));
            // The menu answers on the track's sub-layer headers too.
            let block = layout.block_span(track, rows_top.y).map_or(rect, |(t, h)| Rect::from_min_size(Pos2::new(rows_top.x, t), Vec2::new(width, h)).intersect(rows_clip));
            let head = ui.interact(block,egui::Id::new(("track-header", short.as_str())), Sense::click());
            if head.double_clicked() {
                self.tracks.renaming = Some((short.clone(), self.track_name(track)));
            }
            head.context_menu(|ui| self.track_menu(ui, track));
            if self.can_open(track) {
                let arrow = parts.arrow.expand(2.0).intersect(rows_clip);
                if arrow.is_positive() {
                    let open = self.project.tracks.get(&short).is_some_and(|s| s.open);
                    let tip = if open { "Close the sub-layers" } else if track.is_video() { "Open the sub-layers: keyframes and effects" } else { "Open the sub-layers: captions" };
                    let r = ui.interact(arrow, egui::Id::new(("track-arrow", short.as_str())), Sense::click()).on_hover_text(tip);
                    if r.clicked() {
                        self.set_open(track, !open);
                    }
                }
            }
            self.handle_toggles(ui, &parts, track, rows_clip);
            // Retyping the name, in place.
            if let Some((name, text)) = self.tracks.renaming.as_mut().filter(|(n, _)| *n == short) {
                let _ = name;
                let edit = ui.put(parts.name.shrink2(Vec2::new(0.0, (parts.name.height() - 18.0).max(0.0) / 2.0)), egui::TextEdit::singleline(text).font(FontId::proportional(11.0)));
                if !edit.has_focus() && !edit.lost_focus() {
                    edit.request_focus();
                }
                if edit.lost_focus() {
                    let cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
                    let text = text.trim().to_string();
                    self.tracks.renaming = None;
                    if !cancel {
                        // The usual name back means no name of its own.
                        let own = if text == track.long_name() { String::new() } else { text };
                        self.project.set_track_style(&short, |s| s.name = own);
                        self.dirty = true;
                        self.status = format!("Renamed {short}.");
                    }
                }
            }
        }
        let plus_bottom = Rect::from_min_size(Pos2::new(rows_top.x + width - 24.0, rows_top.y + layout.height() + 4.0), plus_top.size());
        for (rect, top, tip, id) in [(plus_top, true, "Add anything: a title, music, an element, an avatar, a background, an effect, or a track", "add-track-menu"), (plus_bottom, false, "Add an audio track", "add-audio-track")] {
            // The bottom button scrolls with the rows, so it hides under the ruler too.
            if !top && rect.top() < rows_clip.top() {
                continue;
            }
            let resp = ui.interact(rect, egui::Id::new(id), Sense::click()).on_hover_text(tip);
            let fill = if resp.hovered() { BG2.linear_multiply(1.6) } else { BG2 };
            ui.painter().rect_filled(rect, 3.0, fill);
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "+", FontId::proportional(14.0), TEXT);
            if !top {
                if resp.clicked() {
                    self.add_track(false);
                }
                continue;
            }
            // The top "+" asks what to add, so it isn't a guess.
            let popup = egui::Id::new("add-track-popup");
            if resp.clicked() {
                ui.memory_mut(|m| m.toggle_popup(popup));
            }
            egui::popup::popup_below_widget(ui, popup, &resp, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
                ui.set_min_width(210.0);
                // One place for everything that can be added.
                let ctx = ui.ctx().clone();
                ui.label(egui::RichText::new("Add at the playhead").small().color(DIM));
                if ui.button("Title").clicked() {
                    let at = self.playhead;
                    self.add_title_at("basic", at);
                    ui.memory_mut(|m| m.close_popup());
                }
                ui.menu_button("Music", |ui| {
                    for (name, file, bytes) in crate::my_elements_ui::BUILT_IN_MUSIC {
                        if ui.button(*name).clicked() {
                            if let Some(path) = crate::my_elements_ui::built_in_file(file, bytes) {
                                self.add_file_at_playhead(name, path, &ctx);
                            }
                            ui.close_menu();
                            ui.memory_mut(|m| m.close_popup());
                        }
                    }
                });
                let mine = self.my_elements_list();
                ui.menu_button("My elements", |ui| {
                    if mine.is_empty() {
                        ui.label("None yet: add one in the Elements tab");
                    }
                    for e in mine {
                        if ui.button(&e.name).clicked() {
                            self.use_my_element(e, &ctx);
                            ui.close_menu();
                            ui.memory_mut(|m| m.close_popup());
                        }
                    }
                });
                if ui.button("Avatar").clicked() {
                    self.add_default_avatar();
                    ui.memory_mut(|m| m.close_popup());
                }
                ui.separator();
                ui.label(egui::RichText::new("Choose from").small().color(DIM));
                for (label, which) in [("Titles and cards…", 0), ("Backgrounds…", 1), ("Effects…", 2), ("Transitions…", 3), ("Elements…", 4)] {
                    if ui.button(label).clicked() {
                        self.el_browsing = false;
                        self.scripts_browsing = false;
                        (self.t.browsing, self.ti.browsing, self.bg.browsing, self.fx.browsing, self.presets.browsing, self.c.browsing) = (false, false, false, false, false, false);
                        match which {
                            0 => self.ti.browsing = true,
                            1 => self.bg.browsing = true,
                            2 => self.fx.browsing = true,
                            3 => self.t.browsing = true,
                            _ => self.el_browsing = true,
                        }
                        ui.memory_mut(|m| m.close_popup());
                    }
                }
                ui.separator();
                ui.label(egui::RichText::new("Tracks").small().color(DIM));
                if ui.button("Add a video track").clicked() {
                    self.add_track(true);
                }
                if ui.button("Add a background track").on_hover_text("One more row under the main track for backgrounds or any clip").clicked() {
                    self.add_bg_track();
                }
                if ui.button("Add an audio track").clicked() {
                    self.add_track(false);
                }
                if ui.button("Add a title layer").on_hover_text("One more title row above the tracks").clicked() {
                    self.add_title_layer();
                }
            });
        }
        self.layer_props_window(ui.ctx());
    }

    /// Floating Layer Properties window for adjusting an entire track/layer
    /// (mute, solo, hide, lock, volume, name, colour, and caption settings).
    fn layer_props_window(&mut self, ctx: &egui::Context) {
        let Some(track) = self.tracks.layer_props else { return };
        let short = track.short_name();
        let mut open = true;
        let mut deleted = false;
        egui::Window::new(format!("Layer Properties · {short}"))
            .id(egui::Id::new("layer-props-win"))
            .open(&mut open)
            .resizable(false)
            .default_width(270.0)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                let mut name = self.track_name(track);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Name").color(DIM));
                    if ui.text_edit_singleline(&mut name).changed() {
                        let own = if name.trim() == track.long_name() { String::new() } else { name.trim().to_string() };
                        self.project.set_track_style(&short, |s| s.name = own);
                        self.dirty = true;
                    }
                });
                ui.separator();
                if mixer_lane(track).is_some() {
                    let mut muted = self.toggle_on(track, Toggle::Mute);
                    if ui.checkbox(&mut muted, "Mute entire layer").changed() {
                        self.flip_toggle(track, Toggle::Mute);
                    }
                    let mut solo = self.toggle_on(track, Toggle::Solo);
                    if ui.checkbox(&mut solo, "Solo layer").changed() {
                        self.flip_toggle(track, Toggle::Solo);
                    }
                }
                if matches!(track, Track::Connected(l) if l > 0) || matches!(track, Track::Title(_) | Track::Bg(_)) {
                    let mut hidden = self.toggle_on(track, Toggle::Hide);
                    if ui.checkbox(&mut hidden, "Hide layer").changed() {
                        self.flip_toggle(track, Toggle::Hide);
                    }
                }
                let mut locked = self.toggle_on(track, Toggle::Lock);
                if ui.checkbox(&mut locked, "Lock layer").changed() {
                    self.flip_toggle(track, Toggle::Lock);
                }
                if let Some(lane) = mixer_lane(track) {
                    ui.separator();
                    let cur = self.project.timeline.mix.tracks.get(&lane).copied().unwrap_or(0.0);
                    let mut db = cur;
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Layer volume").color(DIM));
                        ui.add(egui::Slider::new(&mut db, -36.0..=12.0).suffix(" dB").fixed_decimals(1));
                    });
                    if (db - cur).abs() > 0.05 {
                        self.project.timeline.mix.tracks.insert(lane, db);
                        self.rev += 1;
                        self.dirty = true;
                    }
                }
                ui.separator();
                if ui.button("Caption settings").on_hover_text("Captions are set up on the Captions page").clicked() {
                    self.open_caption_settings();
                }
                if matches!(track, Track::Connected(_) | Track::Bg(_) | Track::Title(_)) {
                    ui.separator();
                    if ui.button("Delete this track").on_hover_text("Removes everything on it. Ctrl+Z brings it back.").clicked() {
                        match track {
                            Track::Connected(lane) => self.delete_track(lane),
                            Track::Bg(row) => self.delete_bg_track(row),
                            Track::Title(row) => self.delete_title_layer(row),
                            Track::V1 | Track::A1 => {}
                        }
                        deleted = true;
                    }
                }
            });
        if !open || deleted {
            self.tracks.layer_props = None;
        }
    }

    /// The right-click menu on a track header.
    pub(crate) fn track_menu(&mut self, ui: &mut egui::Ui, track: Track) {
        let short = track.short_name();
        if ui.button("Layer properties…").clicked() {
            self.tracks.layer_props = Some(track);
            ui.close_menu();
        }
        if ui.button("Rename track…").on_hover_text("Or double-click its name").clicked() {
            self.tracks.renaming = Some((short.clone(), self.track_name(track)));
            ui.close_menu();
        }
        let current = self.project.tracks.get(&short).and_then(|s| s.colour);
        let pick = track_colour_picker(ui, current);
        if let Some(colour) = pick {
            self.project.set_track_style(&short, |s| s.colour = colour);
            self.dirty = true;
            ui.close_menu();
        }
        if self.can_open(track) {
            let open = self.project.tracks.get(&short).is_some_and(|s| s.open);
            if ui.button(if open { "Close the sub-layers" } else { "Open the sub-layers" }).clicked() {
                self.set_open(track, !open);
                ui.close_menu();
            }
        }
        if matches!(track, Track::Connected(_) | Track::Bg(_) | Track::Title(_)) {
            ui.separator();
            if ui.button("Delete this track").on_hover_text("Removes everything on it. Ctrl+Z brings it back.").clicked() {
                match track {
                    Track::Connected(lane) => self.delete_track(lane),
                    Track::Bg(row) => self.delete_bg_track(row),
                    Track::Title(row) => self.delete_title_layer(row),
                    Track::V1 | Track::A1 => {}
                }
                ui.close_menu();
            }
        }
    }

    // ---- the sub-layer rows on the timeline ------------------------------------------

    /// Draw the open sub-layers and handle the pointer on them: keyframe
    /// diamonds (drag to retime, click to go there, right-click for the
    /// ease), effect bars (click to open them in the Inspector) and caption
    /// blocks (double-click to retype). `rows_top` is the top of the first
    /// track row, `ox` the x of time zero.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint_sublayers(
        &mut self,
        ui: &mut egui::Ui,
        p: &egui::Painter,
        resp: &egui::Response,
        layout: Layout,
        open: &Open,
        rows_top: f32,
        ox: f32,
        pps: f32,
        rows_view: Rect,
        snapping: bool,
    ) -> SubOutcome {
        let mut out = SubOutcome::default();
        if open.is_empty() && self.tracks.key_drag.is_none() && self.tracks.caption_drag.is_none() {
            return out;
        }
        let x_of = |t: Time| ox + t.secs() as f32 * pps;
        if open.iter().any(|(_, rows)| rows.contains(&SubRow::Captions)) {
            self.refresh_captions();
        }
        let sel = self.selected;
        let playhead_x = x_of(self.playhead);
        let mut hits: Vec<(Rect, Hit)> = Vec::new();
        // Empty Motion rows a click at the playhead adds a keyframe on: (row, clip).
        let mut key_rows: Vec<(Rect, OnTrack)> = Vec::new();
        for (track, rows) in open {
            let clips = self.clips_on(*track);
            let locked = self.track_locked(*track);
            for (i, sub) in rows.iter().enumerate() {
                let Some((top, h)) = layout.sub_span(*track, i, rows_top) else { continue };
                let row = Rect::from_min_max(Pos2::new(ox, top), Pos2::new(rows_view.right().max(ox), top + h));
                if !row.intersects(rows_view) {
                    continue;
                }
                let cy = row.center().y;
                match sub {
                    SubRow::Audio => {
                        let track_muted = mixer_lane(*track).is_some_and(|l| self.project.timeline.mix.muted.contains(&l));
                        for c in &clips {
                            let has_audio = self.project.media(c.media).is_some_and(|m| m.has_audio);
                            if !has_audio {
                                continue;
                            }
                            let (source_in, clip_muted, detached, _sound) = if let Some(sc) = self.project.timeline.clip(c.id) {
                                (sc.source_in, sc.sound.mute, sc.audio_detached, sc.sound.clone())
                            } else if let Some(cc) = self.project.timeline.connected.iter().find(|x| x.id == c.id) {
                                (cc.source_in, cc.sound.mute, false, cc.sound.clone())
                            } else {
                                continue;
                            };
                            if detached {
                                continue;
                            }
                            let bar = Rect::from_min_max(Pos2::new(x_of(c.start), top + 2.0), Pos2::new(x_of(c.start + c.len), top + h - 2.0)).shrink2(Vec2::new(0.5, 0.0));
                            let muted = clip_muted || track_muted;
                            let fill = CLIP_AUDIO.linear_multiply(if muted { 0.35 } else { 0.85 });
                            p.rect_filled(bar, 3.0, fill);
                            if sel == Some(c.id) {
                                p.rect_stroke(bar, 3.0, Stroke::new(1.5_f32, accent()), StrokeKind::Inside);
                            }
                            if !muted {
                                if let Some(peaks) = self.waves.get(&c.media) {
                                    crate::paint_wave(p, bar, rows_view, peaks, source_in.secs(), pps, crate::WAVE, None);
                                }
                            }
                            hits.push((bar, Hit::Effects(c.id)));

                        }
                    }
                    SubRow::Keys(prop) => {
                        for c in &clips {
                            let Some(m) = self.project.timeline.motion(c.id) else { continue };
                            let span = Rect::from_min_max(Pos2::new(x_of(c.start), top + 3.0), Pos2::new(x_of(c.start + c.len), top + h - 3.0));
                            p.rect_filled(span, 2.0, Color32::from_white_alpha(if sel == Some(c.id) { 14 } else { 6 }));
                            key_rows.push((span, *c));
                            let shown: Vec<usize> = (0..m.keys.len()).filter(|k| prop.is_none_or(|pr| key_touches(m, *k, pr))).filter(|k| m.keys[*k].at <= c.len).collect();
                            // A faint line where the property is moving between keys.
                            for w in shown.windows(2) {
                                let (a, b) = (x_of(c.start + m.keys[w[0]].at), x_of(c.start + m.keys[w[1]].at));
                                p.line_segment([Pos2::new(a, cy), Pos2::new(b, cy)], Stroke::new(1.0_f32, Color32::from_white_alpha(50)));
                            }
                            for k in shown {
                                let at = m.keys[k].at;
                                let x = x_of(c.start + at);
                                let moving = self.tracks.key_drag.as_ref().is_some_and(|d| d.clip == c.id && (d.now - at).secs().abs() < SAME);
                                let fill = if locked {
                                    Color32::from_gray(110)
                                } else if moving || sel == Some(c.id) {
                                    accent()
                                } else {
                                    Color32::WHITE
                                };
                                let size = if m.keys[k].ease == Ease::Hold { 4.0 } else { 5.0 };
                                if self.key_picked(c.id, None, at) {
                                    diamond(p, Pos2::new(x, cy), size + 3.0, Color32::WHITE);
                                    diamond(p, Pos2::new(x, cy), size + 1.0, accent());
                                } else {
                                    diamond(p, Pos2::new(x, cy), size, fill);
                                }
                                hits.push((Rect::from_center_size(Pos2::new(x, cy), Vec2::new(12.0, h)), Hit::Key(c.id, at, c.start, None)));
                            }
                        }
                    }
                    SubRow::Effects => {
                        for c in &clips {
                            let fx_layer = self.project.media(c.media).is_some_and(|m| retrocut_core::effects::is_layer(&m.path));
                            let effects = self.project.timeline.clip(c.id).map(|x| &x.effects).or_else(|| self.project.timeline.connected.iter().find(|x| x.id == c.id).map(|x| &x.effects));
                            let Some(effects) = effects.filter(|e| !e.is_empty() || fx_layer).cloned() else { continue };
                            let names: Vec<&str> = effects.iter().map(|e| retrocut_core::effects::name(&e.kind)).filter(|n| !n.is_empty()).collect();
                            let on = effects.iter().any(|e| e.on);
                            let label = match (fx_layer, names.is_empty()) {
                                (true, true) => "FX layer".to_string(),
                                (true, false) => format!("FX layer · {}", names.join(" · ")),
                                (false, _) => names.join(" · "),
                            };
                            let bar = Rect::from_min_max(Pos2::new(x_of(c.start), top + 3.0), Pos2::new(x_of(c.start + c.len), top + h - 3.0)).shrink2(Vec2::new(0.5, 0.0));
                            let fill = if fx_layer { crate::fx_ui::FX_LAYER } else { Color32::from_rgb(70, 70, 92) };
                            p.rect_filled(bar, 3.0, if on { fill } else { fill.linear_multiply(0.45) });
                            if sel == Some(c.id) {
                                p.rect_stroke(bar, 3.0, Stroke::new(1.5_f32, accent()), StrokeKind::Inside);
                            }
                            p.with_clip_rect(bar.shrink2(Vec2::new(4.0, 0.0)).intersect(rows_view)).text(
                                bar.left_center() + Vec2::new(6.0, 0.0),
                                Align2::LEFT_CENTER,
                                label,
                                FontId::proportional(10.0),
                                if on { Color32::WHITE } else { Color32::from_gray(150) },
                            );
                            hits.push((bar, Hit::Effects(c.id)));
                            if bar.width() >= 4.0 {
                                for (index, effect) in effects.iter().enumerate() {
                                    let cy = bar.top() + (index as f32+1.0)*bar.height()/(effects.len() as f32+1.0);
                                    for key in &effect.keys {
                                        if key.at < Time::ZERO || key.at > c.len { continue; }
                                        let centre = Pos2::new(x_of(c.start+key.at),cy);
                                        let dp = p.with_clip_rect(bar.intersect(rows_view));
                                        if self.key_picked(c.id, Some(index), key.at) {
                                            diamond(&dp, centre, 7.0, Color32::WHITE);
                                            diamond(&dp, centre, 5.0, accent());
                                        } else {
                                            diamond(&dp, centre, 4.0, accent());
                                        }
                                        let hit = Rect::from_center_size(centre,Vec2::new(12.0,h)).intersect(bar);
                                        hits.push((hit,Hit::Key(c.id,key.at,c.start,Some(index))));
                                    }
                                }
                            }
                        }
                    }
                    SubRow::Captions => {
                        let lines = self.caption_lines();
                        for (n, line) in lines.iter().enumerate() {
                            let Some(first) = line.words.first() else { continue };
                            // Shown on the track whose clip is speaking it. Judged
                            // by the first word, which is always inside its clip:
                            // the line's own start is rounded to a frame and can
                            // land a hair before a clip that isn't on one.
                            let here = clips.iter().any(|c| c.media == first.media && c.start.secs() <= first.start + 1e-6 && first.start < (c.start + c.len).secs());
                            if !here {
                                continue;
                            }
                            let block = Rect::from_min_max(Pos2::new(x_of(line.start), top + 3.0), Pos2::new(x_of(line.end), top + h - 3.0)).shrink2(Vec2::new(0.5, 0.0));
                            let now = self.playhead >= line.start && self.playhead < line.end;
                            p.rect_filled(block, 3.0, if now { CAPTION_FILL.linear_multiply(1.5) } else { CAPTION_FILL });
                            // Whole words only: as many as fit, then "…", so a
                            // block never shows half a word ("be even fa").
                            let room = block.width() - 8.0;
                            let font = FontId::proportional(10.0);
                            let words: Vec<&str> = line.words.iter().map(|w| w.text.as_str()).collect();
                            let fits = |t: &str| p.layout_no_wrap(t.to_string(), font.clone(), Color32::WHITE).size().x <= room;
                            let shown = (0..=words.len()).rev().map(|k| if k == words.len() { retrocut_core::captions::join_words(words.iter().copied()) } else { format!("{}…", retrocut_core::captions::join_words(words[..k].iter().copied())) }).find(|t| fits(t)).filter(|t| t != "…");
                            if let Some(shown) = shown {
                                p.with_clip_rect(block.intersect(rows_view)).text(block.left_center() + Vec2::new(5.0, 0.0), Align2::LEFT_CENTER, shown, font, Color32::WHITE);
                            }
                            hits.push((block, Hit::Caption(n)));
                            // Its edges, on top: drag to bring the line in
                            // earlier or later, or keep it up longer.
                            if block.width() >= 10.0 {
                                let edge = |x: f32| Rect::from_min_max(Pos2::new(x - 4.0, block.top()), Pos2::new(x + 4.0, block.bottom()));
                                hits.push((edge(block.left()), Hit::CaptionEdge(n, true)));
                                hits.push((edge(block.right()), Hit::CaptionEdge(n, false)));
                            }
                        }
                    }
                }
            }
        }

        // ---- the pointer ----
        let hit_at = |pos: Pos2| hits.iter().rev().find(|(r, _)| r.contains(pos) && rows_view.contains(pos)).map(|(_, h)| h);
        if let Some(Hit::Key(id,at,_,effect)) = ui.ctx().pointer_hover_pos().and_then(hit_at) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            if let Some(index) = effect {
                if let Some(fx) = self.project.timeline.effects(*id).and_then(|fx| fx.get(*index)) {
                    if let Some(key) = fx.keys.iter().find(|k| k.at == *at) {
                        resp.clone().on_hover_text(format!("{} · {:.0}% · {}\n{:.2}s · Drag to retime; right-click for easing or delete",fx.name(),key.amount*100.0,key.ease.name(),at.secs()));
                    }
                }
            }
        }
        if let Some(Hit::CaptionEdge(_, start)) = ui.ctx().pointer_hover_pos().and_then(hit_at) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            let tip = if *start { "Drag to bring this caption in earlier or later" } else { "Drag to keep this caption up longer or shorter" };
            resp.clone().on_hover_text(format!("{tip}. The words keep their timing. Double-click the edge to put it back."));
        }
        if resp.drag_started_by(egui::PointerButton::Primary) {
            let from = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
            if let Some(pos) = from.filter(|p| rows_view.contains(*p)) {
                if let Some(Hit::CaptionEdge(n, start)) = hit_at(pos) {
                    out.claimed = true;
                    if let Some((word, start, from)) = self.caption_edge(*n, *start) {
                        let base = captions::nudge_of(&self.project.timeline.caption_nudges, &word, start);
                        self.tracks.caption_drag = Some(CaptionDrag { word, start, from, base, start_x: pos.x, snapshot: self.project.timeline.clone() });
                    }
                } else if let Some(Hit::Key(id, at, start, effect)) = hit_at(pos) {
                    out.claimed = true;
                    if self.clip_locked(*id) {
                        self.status = "That clip's track is locked. Unlock it on its header to change it.".into();
                    } else if let Some(track) = self.clip_track(*id) {
                        let len = self.clips_on(track).iter().find(|c| c.id == *id).map_or(Time::ZERO, |c| c.len);
                        self.tracks.key_drag = Some(KeyDrag { clip: *id, effect:*effect, track, from: *at, now: *at, clip_start: *start, clip_len: len, start_x: pos.x, snapshot: self.project.timeline.clone() });
                        self.click_clip(Some(*id), false);
                    }
                } else if layout.sub_at(pos.y - rows_top).is_some() {
                    // A drag that starts on a sub-layer row moves nothing else.
                    out.claimed = true;
                }
            }
        }
        if let Some(mut drag) = self.tracks.key_drag.take() {
            out.claimed = true;
            if resp.dragged() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let raw = drag.clip_start + drag.from + Time::from_secs(((pos.x - drag.start_x) / pps) as f64);
                    let mut at = raw.secs();
                    if snapping {
                        let mut points = tracks::snap_points(&drag.snapshot, Some(self.playhead), None);
                        for c in self.clips_on(drag.track) {
                            if let Some(fx) = drag.snapshot.effects(c.id) {
                                for (index,effect) in fx.iter().enumerate() {
                                    points.extend(effect.keys.iter().filter(|k| c.id != drag.clip || Some(index) != drag.effect || k.at != drag.from).map(|k| (c.start+k.at).secs()));
                                }
                            }
                        }
                        // Other diamonds on the same track.
                        for c in self.clips_on(drag.track) {
                            if let Some(m) = drag.snapshot.motion(c.id) {
                                points.extend(m.keys.iter().filter(|k| c.id != drag.clip || (k.at - drag.from).secs().abs() >= SAME).map(|k| (c.start + k.at).secs()));
                            }
                        }
                        if let Some(s) = tracks::snap(at, &points, pps, tracks::SNAP_PX) {
                            at = s;
                            out.guide = Some(s);
                        }
                    }
                    let local = Time::from_secs(at - drag.clip_start.secs()).max(Time::ZERO).min(drag.clip_len);
                    let mut next = drag.snapshot.clone();
                    let moved = if let Some(index) = drag.effect {
                        next.effects_mut(drag.clip).and_then(|fx| fx.get_mut(index)).is_some_and(|effect| {
                            let key = effect.keys.iter().find(|k| k.at == drag.from).copied();
                            let collision = effect.keys.iter().any(|k| k.at != drag.from && (k.at-local).secs().abs()<SAME);
                            if let Some(key) = key.filter(|_| !collision) {
                                effect.keys.retain(|k| k.at != drag.from);
                                effect.set_key(local,key.amount,key.ease);
                                true
                            } else { false }
                        })
                    } else if let Some(m) = drag.snapshot.motion(drag.clip).and_then(|m| retime_key(m, drag.from, local)) {
                        *next.motion_mut(drag.clip).unwrap() = m;
                        true
                    } else { false };
                    if moved {
                        self.project.timeline = next;
                        self.rev += 1;
                        self.status = format!("Keyframe {:+.2}s", (local - drag.from).secs());
                        drag.now = local;
                    }
                }
                self.tracks.key_drag = Some(drag);
            } else if self.project.timeline != drag.snapshot {
                self.history.record_named(drag.snapshot, "Moved a keyframe");
                self.dirty = true;
                self.rev += 1;
                self.status = "Moved a keyframe".into();
            }
        }

        if let Some(drag) = self.tracks.caption_drag.take() {
            out.claimed = true;
            if resp.dragged() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let mut at = (drag.from + ((pos.x - drag.start_x) / pps) as f64).max(0.0);
                    if snapping {
                        let points = tracks::snap_points(&drag.snapshot, Some(self.playhead), None);
                        if let Some(s) = tracks::snap(at, &points, pps, tracks::SNAP_PX) {
                            at = s;
                            out.guide = Some(s);
                        }
                    }
                    let mut next = drag.snapshot.clone();
                    captions::set_nudge(&mut next.caption_nudges, &drag.word, drag.start, drag.base + at - drag.from);
                    if next != self.project.timeline {
                        self.project.timeline = next;
                        self.rev += 1;
                    }
                    let what = if drag.start { "Caption in" } else { "Caption out" };
                    self.status = format!("{what} {:+.2}s", at - drag.from);
                }
                self.tracks.caption_drag = Some(drag);
            } else if self.project.timeline != drag.snapshot {
                self.history.record_named(drag.snapshot, "Moved a caption edge");
                self.dirty = true;
                self.rev += 1;
                self.status = "Moved a caption edge (Ctrl+Z undoes it)".into();
            }
        }

        // Clicks.
        let clicked = resp.interact_pointer_pos().filter(|_| resp.clicked() || resp.double_clicked()).filter(|p| rows_view.contains(*p));
        if let Some(pos) = clicked {
            match hit_at(pos) {
                Some(Hit::Key(id, at, start, effect)) => {
                    out.claimed = true;
                    let key = retrocut_core::ease_keys::KeyRef { clip: *id, effect: *effect, at: *at };
                    if ui.input(|i| i.modifiers.command || i.modifiers.shift) {
                        // Ctrl or Shift+click: add it to the picked keyframes, or take it out.
                        match self.tracks.key_sel.iter().position(|k| *k == key) {
                            Some(i) => drop(self.tracks.key_sel.remove(i)),
                            None => self.tracks.key_sel.push(key),
                        }
                        let n = self.tracks.key_sel.len();
                        self.status = format!("{n} keyframe(s) picked. Ease (E) smooths them.");
                    } else {
                        self.tracks.key_sel = vec![key];
                        self.click_clip(Some(*id), false);
                        self.t.selected = None;
                        self.ti.selected = None;
                        self.seek(*start + *at);
                    }
                }
                Some(Hit::Effects(id)) => {
                    out.claimed = true;
                    self.click_clip(Some(*id), false);
                    self.t.selected = None;
                    self.ti.selected = None;
                    if self.selected == Some(*id) {
                        let kind = self.inspector_kind(*id);
                        inspector_ui::remember_tab(ui.ctx(), kind, inspector_ui::Tab::Effects);
                    }
                }
                Some(Hit::CaptionEdge(n, start)) => {
                    out.claimed = true;
                    // Double-click an edge: back to where the rules put it.
                    if resp.double_clicked() {
                        if let Some((word, start, _)) = self.caption_edge(*n, *start) {
                            let before = self.project.timeline.clone();
                            captions::set_nudge(&mut self.project.timeline.caption_nudges, &word, start, 0.0);
                            if self.project.timeline != before {
                                self.history.record_named(before, "Put a caption edge back");
                                self.dirty = true;
                                self.rev += 1;
                                self.status = "Caption edge put back".into();
                            }
                        }
                    } else if let Some(line) = self.caption_lines().get(*n) {
                        self.seek(if *start { line.start } else { line.end });
                    }
                }
                Some(Hit::Caption(n)) => {
                    out.claimed = true;
                    if let Some(line) = self.caption_lines().get(*n).cloned() {
                        if resp.double_clicked() {
                            let text = line.text();
                            self.tracks.caption_edit = Some((line, text));
                        } else {
                            self.seek(line.start);
                        }
                    }
                }
                None => {
                    // A click on a Motion row at the playhead adds a keyframe there.
                    let near = (pos.x - playhead_x).abs() <= 6.0;
                    let row = key_rows.iter().find(|(r, c)| near && r.top() <= pos.y && pos.y <= r.bottom() && c.start <= self.playhead && self.playhead <= c.start + c.len);
                    if let Some((_, c)) = row.copied() {
                        out.claimed = true;
                        self.add_key_at_playhead(c);
                    }
                }
            }
        }
        if let Some(pos) = resp.interact_pointer_pos().filter(|_| resp.secondary_clicked()).filter(|p| rows_view.contains(*p)) {
            if let Some(Hit::Key(id, at, _, effect)) = hit_at(pos) {
                out.menu = Some(match effect { Some(index) => MenuTarget::EffectKeyframe(*id,*index,*at), None => MenuTarget::Keyframe(*id,*at) });
            }
        }

        // Retyping a caption, in place over its block.
        if let Some((line, text)) = self.tracks.caption_edit.as_mut() {
            let block = open.iter().find_map(|(track, rows)| {
                let i = rows.iter().position(|r| *r == SubRow::Captions)?;
                let (top, h) = layout.sub_span(*track, i, rows_top)?;
                Some(Rect::from_min_size(Pos2::new(x_of(line.start), top + 1.0), Vec2::new((x_of(line.end) - x_of(line.start)).max(220.0), h - 2.0)))
            });
            match block {
                Some(r) => {
                    let edit = ui.put(r, egui::TextEdit::singleline(text).font(FontId::proportional(11.0)));
                    if !edit.has_focus() && !edit.lost_focus() {
                        edit.request_focus();
                    }
                    if edit.lost_focus() {
                        let cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
                        let (line, text) = (line.clone(), text.trim().to_string());
                        self.tracks.caption_edit = None;
                        if !cancel && line.text() != text {
                            self.retype_caption(&line, &text);
                        }
                    }
                }
                None => self.tracks.caption_edit = None,
            }
        }
        out
    }

    /// The track a clip is drawn on (its picture's for a clip with one).
    fn clip_track(&self, id: ClipId) -> Option<Track> {
        if self.project.timeline.index_of(id).is_ok() {
            return Some(Track::V1);
        }
        self.connected_lane(id).map(|(lane, _)| Track::from_lane(lane))
    }

    /// The Inspector's kind for a clip, to open its Effects tab.
    fn inspector_kind(&self, id: ClipId) -> inspector_ui::Kind {
        let tl = &self.project.timeline;
        let media = tl.clip(id).map(|c| c.media).or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| c.media));
        match media.and_then(|m| self.project.media(m)) {
            Some(m) if retrocut_core::effects::is_layer(&m.path) => inspector_ui::Kind::FxLayer,
            Some(m) => inspector_ui::clip_kind(m.has_video, m.still, true),
            None => inspector_ui::Kind::VideoClip,
        }
    }

    /// Add a keyframe at the playhead to a clip, holding its picture there.
    fn add_key_at_playhead(&mut self, c: OnTrack) {
        if self.clip_locked(c.id) {
            self.status = "That clip's track is locked. Unlock it on its header to change it.".into();
            return;
        }
        let local = (self.playhead - c.start).max(Time::ZERO).min(c.len);
        let Some(m) = self.project.timeline.motion(c.id).cloned() else { return };
        match key_at(&m, local) {
            Some(next) => {
                self.edit("Added a keyframe", |t| {
                    let slot = t.motion_mut(c.id).ok_or(EditError::NoSuchClip(c.id))?;
                    *slot = next;
                    Ok(())
                });
                self.click_clip(Some(c.id), false);
            }
            None => self.status = "There is already a keyframe at the playhead.".into(),
        }
    }

    fn retype_caption(&mut self, line: &Line, text: &str) {
        match captions::retext(&mut self.project, line, text) {
            Ok(()) => {
                self.rev += 1;
                self.dirty = true;
                self.status = "Caption changed".into();
            }
            Err(why) => self.status = format!("Caption not changed: {why}"),
        }
    }

    /// Whether this keyframe is one of the picked ones.
    fn key_picked(&self, clip: ClipId, effect: Option<usize>, at: Time) -> bool {
        self.tracks.key_sel.iter().any(|k| k.clip == clip && k.effect == effect && (k.at - at).secs().abs() < SAME)
    }

    /// The Ease button (E): the picked keyframes, or with none picked every
    /// keyframe on the selected clips, get the Smooth ease (a soft start
    /// and a soft landing). One undo step.
    pub(crate) fn ease_keyframes(&mut self) {
        let keys = if self.tracks.key_sel.is_empty() { self.project.timeline.keys_of(&self.selection()) } else { self.tracks.key_sel.clone() };
        if keys.is_empty() {
            self.status = "Nothing to ease: click a keyframe diamond (Ctrl+click for more), or select a clip that has keyframes, then press Ease (E).".into();
            return;
        }
        if keys.iter().any(|k| self.clip_locked(k.clip)) {
            self.status = "Some of those keyframes are on a locked track. Unlock it on its header first.".into();
            return;
        }
        let n = keys.len();
        if let Some(changed) = self.edit("Smoothed keyframes", |t| t.ease_keys(&keys, Ease::SMOOTH)) {
            self.status = if changed == 0 { format!("Those {n} keyframe(s) are already smooth.") } else { format!("Smoothed {changed} keyframe(s): each now eases in and out.") };
        }
    }

    /// The right-click menu on a keyframe diamond: its ease, go there, delete.
    pub(crate) fn keyframe_menu(&mut self, ui: &mut egui::Ui, id: ClipId, at: Time) -> bool {
        let Some(key) = self.project.timeline.motion(id).and_then(|m| m.keys.iter().find(|k| (k.at - at).secs().abs() < SAME)).cloned() else {
            ui.label(egui::RichText::new("That keyframe has gone.").color(DIM));
            return false;
        };
        let locked = self.clip_locked(id);
        let mut done = false;
        let picked = self.tracks.key_sel.len();
        let smooth_label = if picked > 1 { format!("Smooth the {picked} picked keyframes (E)") } else { "Smooth every keyframe on this clip (E)".to_string() };
        if ui.add_enabled(!locked, egui::Button::new(smooth_label)).on_hover_text("A soft start and a soft landing between each keyframe and the next").clicked() {
            if picked <= 1 {
                self.tracks.key_sel.clear();
                self.selected = Some(id);
                self.tracks.multi.clear();
            }
            self.ease_keyframes();
            done = true;
        }
        ui.separator();
        ui.label(egui::RichText::new("Ease to the next keyframe").color(DIM).small());
        for (ease, name) in Ease::PRESETS {
            if ui.add_enabled(!locked, egui::SelectableLabel::new(key.ease == ease, name)).clicked() {
                self.edit(&format!("Ease: {name}"), |t| {
                    let m = t.motion_mut(id).ok_or(EditError::NoSuchClip(id))?;
                    let k = m.keys.iter_mut().find(|k| (k.at - at).secs().abs() < SAME).ok_or(EditError::NothingThere)?;
                    k.ease = ease;
                    Ok(())
                });
                done = true;
            }
        }
        if matches!(key.ease, Ease::Bezier(_)) {
            ui.label(egui::RichText::new("Now: a custom curve (Inspector › Video)").color(DIM).small());
        }
        ui.separator();
        if ui.button("Go to this keyframe").clicked() {
            if let Some(start) = self.clips_on(self.clip_track(id).unwrap_or(Track::V1)).iter().find(|c| c.id == id).map(|c| c.start) {
                self.seek(start + at);
            }
            done = true;
        }
        if ui.add_enabled(!locked, egui::Button::new("Delete keyframe")).clicked() {
            self.edit("Deleted a keyframe", |t| {
                let m = t.motion_mut(id).ok_or(EditError::NoSuchClip(id))?;
                m.remove_key(at);
                Ok(())
            });
            done = true;
        }
        if locked {
            ui.label(egui::RichText::new("Its track is locked.").color(DIM).small());
        }
        done
    }
}

/// A small padlock.
fn paint_lock(p: &egui::Painter, r: Rect, c: Color32) {
    let body = Rect::from_min_max(Pos2::new(r.left(), r.center().y - 0.5), r.right_bottom());
    p.rect_filled(body, 1.5, c);
    let arch = Rect::from_min_max(Pos2::new(r.left() + r.width() * 0.22, r.top()), Pos2::new(r.right() - r.width() * 0.22, body.top() + 2.0));
    p.rect_stroke(arch, 3.0, Stroke::new(1.3_f32, c), StrokeKind::Inside);
}

/// A small eye; struck through while the track is hidden.
fn paint_eye(p: &egui::Painter, r: Rect, c: Color32, hidden: bool) {
    let (l, rt, cy) = (r.left(), r.right(), r.center().y);
    let h = r.height() * 0.38;
    let pts: Vec<Pos2> = (0..=16)
        .map(|i| {
            let t = i as f32 / 16.0;
            let x = l + (rt - l) * t;
            let y = (t * std::f32::consts::PI).sin() * h;
            Pos2::new(x, cy - y)
        })
        .chain((0..=16).map(|i| {
            let t = 1.0 - i as f32 / 16.0;
            let x = l + (rt - l) * t;
            let y = (t * std::f32::consts::PI).sin() * h;
            Pos2::new(x, cy + y)
        }))
        .collect();
    p.add(egui::Shape::closed_line(pts, Stroke::new(1.2_f32, c)));
    p.circle_filled(r.center(), h * 0.55, c);
    if hidden {
        p.line_segment([r.left_bottom(), r.right_top()], Stroke::new(1.5_f32, c));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use retrocut_core::Keyframe;

    fn s(x: f64) -> Time {
        Time::from_secs(x)
    }

    fn keys(values: &[(f64, Transform)]) -> Motion {
        Motion { base: Transform::default(), keys: values.iter().map(|(at, v)| Keyframe { at: s(*at), value: *v, ease: Ease::Linear }).collect() }
    }

    #[test]
    fn only_the_properties_that_change_between_keyframes_get_a_row() {
        let id = Transform::default();
        let m = keys(&[(0.0, id), (1.0, Transform { scale: 1.5, ..id }), (2.0, Transform { scale: 1.5, opacity: 0.2, ..id })]);
        assert_eq!(animated_props(&m), vec![Prop::Size, Prop::Opacity]);
        // A single keyframe animates nothing.
        assert!(animated_props(&keys(&[(0.0, Transform { scale: 3.0, ..id })])).is_empty());
        // A flip counts as turning; uneven zoom as size.
        let flip = keys(&[(0.0, id), (1.0, Transform { flip: [true, false], stretch: 2.0, ..id })]);
        assert_eq!(animated_props(&flip), vec![Prop::Size, Prop::Turn]);
    }

    #[test]
    fn a_keyframe_shows_on_a_row_only_when_that_property_moves_through_it() {
        let id = Transform::default();
        let m = keys(&[(0.0, id), (1.0, Transform { scale: 1.5, ..id }), (2.0, Transform { scale: 1.5, opacity: 0.2, ..id })]);
        assert!(key_touches(&m, 0, Prop::Size) && key_touches(&m, 1, Prop::Size));
        assert!(!key_touches(&m, 2, Prop::Size));
        assert!(!key_touches(&m, 0, Prop::Opacity) && key_touches(&m, 1, Prop::Opacity) && key_touches(&m, 2, Prop::Opacity));
        assert!(!key_touches(&m, 9, Prop::Size));
    }

    #[test]
    fn picture_tracks_open_motion_and_effects_and_voice_tracks_open_captions() {
        assert_eq!(sub_rows(true, &[], false), vec![SubRow::Audio, SubRow::Keys(None), SubRow::Effects]);
        assert_eq!(sub_rows(true, &[Prop::Crop, Prop::Size, Prop::Crop], false), vec![SubRow::Audio, SubRow::Keys(Some(Prop::Size)), SubRow::Keys(Some(Prop::Crop)), SubRow::Effects]);
        assert_eq!(sub_rows(false, &[], true), vec![SubRow::Captions]);
        // A sound track with no voice has nothing to open.
        assert!(sub_rows(false, &[], false).is_empty());
    }

    #[test]
    fn retiming_a_keyframe_keeps_them_in_order_and_never_stacks_two() {
        let id = Transform::default();
        let m = keys(&[(0.0, id), (1.0, Transform { scale: 2.0, ..id }), (2.0, id)]);
        let moved = retime_key(&m, s(1.0), s(2.5)).unwrap();
        assert_eq!(moved.keys.iter().map(|k| k.at).collect::<Vec<_>>(), vec![s(0.0), s(2.0), s(2.5)]);
        assert_eq!(moved.keys[2].value.scale, 2.0);
        // Onto another keyframe: refused. No keyframe there: refused.
        assert!(retime_key(&m, s(1.0), s(2.0)).is_none());
        assert!(retime_key(&m, s(1.5), s(1.7)).is_none());
        // Never before the clip's start.
        assert_eq!(retime_key(&m, s(1.0), s(-1.0)).map(|m| m.keys[0].at), None);
    }

    #[test]
    fn adding_a_keyframe_holds_the_picture_and_pins_the_start() {
        let id = Transform::default();
        let still = Motion { base: Transform { scale: 0.5, ..id }, keys: Vec::new() };
        let m = key_at(&still, s(2.0)).unwrap();
        assert_eq!(m.keys.len(), 2);
        assert_eq!((m.keys[0].at, m.keys[1].at), (s(0.0), s(2.0)));
        assert!(m.keys.iter().all(|k| k.value.scale == 0.5));
        // At a time between two keyframes it takes the value there.
        let anim = keys(&[(0.0, Transform { opacity: 0.0, ..id }), (2.0, id)]);
        let m = key_at(&anim, s(1.0)).unwrap();
        assert!((m.keys[1].value.opacity - 0.5).abs() < 1e-4);
        // Already one there.
        assert!(key_at(&anim, s(2.0)).is_none());
    }

    #[test]
    fn header_buttons_sit_right_of_the_name_inside_the_row() {
        let row = Rect::from_min_size(Pos2::new(0.0, 100.0), Vec2::new(160.0, 32.0));
        let parts = header_parts(row, toggles_for(Track::A1));
        assert_eq!(parts.buttons.iter().map(|b| b.0).collect::<Vec<_>>(), vec![Toggle::Mute, Toggle::Solo, Toggle::Lock, Toggle::Props]);
        for (_, b) in &parts.buttons {
            assert!(row.contains_rect(*b));
            assert!(b.left() >= parts.name.right());
        }
        assert!(parts.badge.left() >= parts.arrow.right() - 4.0);
        assert!(parts.name.left() > parts.badge.right());
        // Each button stands alone.
        let b = &parts.buttons;
        assert!(b[0].1.right() < b[1].1.left() && b[1].1.right() < b[2].1.left());
    }

    #[test]
    fn mute_and_solo_use_the_mixer_lanes_and_picture_rows_can_be_muted_too() {
        assert_eq!(mixer_lane(Track::A1), Some(0));
        assert_eq!(mixer_lane(Track::Connected(-2)), Some(-2));
        assert_eq!(mixer_lane(Track::V1), Some(0));
        // V2's own sound (a phone clip's microphone) is mixer lane 1.
        assert_eq!(mixer_lane(Track::Connected(1)), Some(1));
        assert_eq!(mixer_lane(Track::Title(1)), None);
        assert_eq!(toggles_for(Track::Connected(2)), &[Toggle::Mute, Toggle::Hide, Toggle::Lock, Toggle::Props]);
        assert_eq!(toggles_for(Track::V1), &[Toggle::Mute, Toggle::Lock, Toggle::Props]);
    }

    #[test]
    fn a_track_colour_mostly_replaces_the_clip_colour() {
        let c = tint(Color32::from_rgb(100, 100, 100), [200, 0, 0]);
        assert_eq!((c.r(), c.g(), c.b()), (170, 30, 30));
    }
}
