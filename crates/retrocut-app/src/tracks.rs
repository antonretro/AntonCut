//! The timeline's tracks: how many rows it shows, which lane each row is,
//! and the right-click menus on clips, transitions and empty space.
//!
//! A connected clip keeps a lane number: 1, 2, ... sit above the storyline
//! (V2, V3, ...) and -1, -2, ... below it (A2, A3, ...). The rows are worked
//! out from the lanes in use every frame, with one empty row past the
//! outermost one on each side, so there is always somewhere to drag a clip
//! to start a new track. "Add a video track" and "Add an audio track" show
//! more empty rows until the project is closed; they are not saved.

use crate::App;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke};
use retrocut_core::transitions::DEFAULT_KIND;
use retrocut_core::{ClipId, MediaId, Time, Timeline, TransitionId};
use std::path::{Path, PathBuf};

/// The furthest lane a clip can be moved or an empty row added to, on each
/// side (V9 and A9). Rows that clips already sit on always show.
pub const CAP: i32 = 8;

/// Background rows always shown under V1.
pub const MIN_BG_ROWS: i32 = 2;

/// Row heights: uniform height across all video and audio tracks.
const V1_HEIGHT: f32 = 40.0;
const A1_HEIGHT: f32 = 40.0;
const CONNECTED_HEIGHT: f32 = 40.0;

/// One row of the timeline.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Track {
    /// The storyline's picture.
    V1,
    /// The storyline's sound.
    A1,
    /// Connected clips on this lane (never 0).
    Connected(i32),
    /// A background row under V1: 1 = BG1 (right under V1), 2 = BG2, ...
    Bg(i32),
    /// A title lane above the tracks: 1 = T1, 2 = T2, ...
    Title(i32),
}

impl Track {
    pub fn height(self) -> f32 {
        match self {
            Track::V1 => V1_HEIGHT,
            Track::A1 => A1_HEIGHT,
            Track::Title(_) => 24.0,
            Track::Connected(_) | Track::Bg(_) => CONNECTED_HEIGHT,
        }
    }

    pub fn is_video(self) -> bool {
        match self {
            Track::V1 | Track::Bg(_) | Track::Title(_) => true,
            Track::A1 => false,
            Track::Connected(l) => l > 0,
        }
    }

    /// The clip lane this row holds clips on (`None` for V1, A1, and Title).
    pub fn lane(self) -> Option<i32> {
        match self {
            Track::Connected(l) => Some(l),
            Track::Bg(n) => Some(retrocut_core::timeline::bg_lane(n)),
            Track::V1 | Track::A1 | Track::Title(_) => None,
        }
    }

    /// The row a clip lane is drawn on.
    pub fn from_lane(lane: i32) -> Track {
        match retrocut_core::timeline::bg_row(lane) {
            Some(n) => Track::Bg(n),
            None => Track::Connected(lane),
        }
    }

    /// The badge on the track header: "V1", "V3", "A2", ...
    pub fn short_name(self) -> String {
        match self {
            Track::V1 => "V1".into(),
            Track::A1 => "A1".into(),
            Track::Connected(l) if l > 0 => format!("V{}", l + 1),
            Track::Connected(l) => format!("A{}", 1 - l),
            Track::Bg(n) => format!("BG{n}"),
            Track::Title(n) => format!("T{n}"),
        }
    }

    /// The name beside the badge. Sound lanes use the mixer's names.
    pub fn long_name(self) -> String {
        match self {
            Track::V1 => "Main".into(),
            Track::A1 => "Main audio".into(),
            Track::Connected(1) => "Overlay".into(),
            Track::Connected(l) if l > 0 => format!("Overlay {l}"),
            Track::Connected(l) => crate::sound_ui::lane_name(l),
            Track::Bg(n) => format!("Background {n}"),
            Track::Title(n) => format!("Title {n}"),
        }
    }
}

/// The height of one sub-layer row (keyframes, effects, captions) opened
/// under a track. Shorter than a track so an open track still reads as one.
pub const SUB_HEIGHT: f32 = 22.0;

/// Track rows that can open sub-layers. Far more than the timeline shows
/// (`CAP` each side); kept fixed so `Layout` stays a small `Copy` value.
const MAX_TRACK_ROWS: usize = 40;

/// How many connected-clip rows sit above V1 and below A1, and how many
/// sub-layer rows are open under each track row.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Layout {
    pub above: i32,
    pub below: i32,
    /// Background rows between V1 and A1 (BG1, BG2, ...). Always at least 2.
    pub bg: i32,
    /// Open sub-layer rows, by track row.
    subs: [u8; MAX_TRACK_ROWS],
    /// Vertical height multiplier (default 1.0; adjustable via the timeline Height slider).
    pub scale: f32,
    /// When true (FCPX-style integrated audio sublayer), `A1` is collapsed to 0 height.
    pub hide_a1: bool,
}

/// The rows needed for these lanes (as drawn, see `shown_lane`), plus one
/// empty row past the outermost on each side and any extra rows asked for.
/// Empty rows stop at `CAP`; rows with clips on them always show.
pub fn layout(lanes: impl IntoIterator<Item = i32>, extra_video: i32, extra_audio: i32) -> Layout {
    let (mut top, mut bottom) = (1, -1);
    for l in lanes {
        top = top.max(l);
        bottom = bottom.min(l);
    }
    let above = top.max((top + 1 + extra_video.max(0)).min(CAP));
    let below = (-bottom).max((-bottom + 1 + extra_audio.max(0)).min(CAP));
    Layout { above, below, bg: 0, subs: [0; MAX_TRACK_ROWS], scale: 1.0, hide_a1: false }
}

impl Layout {
    /// Track rows from top to bottom: V(n) ... V2, V1, A1, A2 ... A(n).
    /// Sub-layer rows aren't counted: they belong to the track above them.
    pub fn rows(self) -> usize {
        (self.above + self.bg + self.below + 2) as usize
    }

    /// The same rows with `n` background rows (never fewer than `MIN_BG_ROWS`).
    pub fn with_bg(mut self, n: i32) -> Layout {
        self.bg = n.clamp(0, CAP);
        self
    }

    /// The same rows with `n` sub-layer rows open under `track`.
    pub fn with_subs(mut self, track: Track, n: usize) -> Layout {
        if let Some(slot) = self.row_of(track).and_then(|row| self.subs.get_mut(row)) {
            *slot = n.min(u8::MAX as usize) as u8;
        }
        self
    }

    /// How many sub-layer rows are open under `track`.
    pub fn subs(self, track: Track) -> usize {
        self.row_of(track).map_or(0, |row| self.subs_at(row))
    }

    fn subs_at(self, row: usize) -> usize {
        self.subs.get(row).copied().unwrap_or(0) as usize
    }

    /// Scales all track and sub-layer heights by `scale`.
    pub fn with_scale(mut self, scale: f32) -> Layout {
        self.scale = scale.clamp(0.6, 2.5);
        self
    }

    /// Hides the separate `A1` row when integrated FCPX-style clip audio sublayers are used.
    pub fn with_hide_a1(mut self, hide: bool) -> Layout {
        self.hide_a1 = hide;
        self
    }

    pub fn track_height(self, track: Track) -> f32 {
        if self.hide_a1 && track == Track::A1 {
            return 0.0;
        }
        if self.hide_a1 && track == Track::V1 {
            return 56.0 * self.scale;
        }
        track.height() * self.scale
    }

    pub fn sub_height(self) -> f32 {
        SUB_HEIGHT * self.scale
    }

    /// A track row and its open sub-layers, top to bottom.
    fn block(self, row: usize) -> f32 {
        self.track(row).map_or(0.0, |t| self.track_height(t) + self.subs_at(row) as f32 * self.sub_height())
    }

    pub fn track(self, row: usize) -> Option<Track> {
        let row = row as i32;
        let above = self.above;
        let a1 = above + self.bg + 1;
        match row {
            r if r < 0 => None,
            r if r < above => Some(Track::Connected(above - r)),
            r if r == above => Some(Track::V1),
            r if r <= above + self.bg => Some(Track::Bg(r - above)),
            r if r == a1 => Some(Track::A1),
            r if r < a1 + 1 + self.below => Some(Track::Connected(a1 - r)),
            _ => None,
        }
    }

    pub fn row_of(self, track: Track) -> Option<usize> {
        let row = match track {
            Track::V1 => self.above,
            Track::Bg(n) if n >= 1 && n <= self.bg => self.above + n,
            Track::Bg(_) => return None,
            Track::A1 => self.above + self.bg + 1,
            Track::Connected(l) if l > 0 && l <= self.above => self.above - l,
            Track::Connected(l) if l < 0 && -l <= self.below => self.above + self.bg + 1 - l,
            Track::Connected(_) | Track::Title(_) => return None,
        };
        Some(row as usize)
    }

    /// Distance from the top of the first row to the top of `row`, counting
    /// the sub-layers open under the tracks above it.
    pub fn top_of(self, row: usize) -> f32 {
        (0..row).map(|r| self.block(r)).sum()
    }

    pub fn height(self) -> f32 {
        self.top_of(self.rows())
    }

    /// The track row at `dy` below the top of the first row, if any. Over a
    /// sub-layer row there is none: clips can't be dropped there.
    pub fn row_at(self, dy: f32) -> Option<usize> {
        if dy < 0.0 {
            return None;
        }
        let mut top = 0.0;
        for row in 0..self.rows() {
            let h = self.track_height(self.track(row)?);
            if dy < top + h {
                return Some(row);
            }
            top += self.block(row);
            if dy < top {
                return None;
            }
        }
        None
    }

    /// The sub-layer row at `dy`: its track and its place under it (0 first).
    pub fn sub_at(self, dy: f32) -> Option<(Track, usize)> {
        if dy < 0.0 {
            return None;
        }
        let mut top = 0.0;
        let sub_h = self.sub_height();
        for row in 0..self.rows() {
            let track = self.track(row)?;
            let below = dy - (top + self.track_height(track));
            let n = self.subs_at(row);
            if below >= 0.0 && below < n as f32 * sub_h {
                return Some((track, (below / sub_h) as usize));
            }
            top += self.block(row);
        }
        None
    }

    /// The (top, height) of a track's row, with the rows starting at `top`.
    /// Only the track itself, not the sub-layers under it.
    pub fn span(self, track: Track, top: f32) -> Option<(f32, f32)> {
        self.row_of(track).map(|row| (top + self.top_of(row), self.track_height(track)))
    }

    /// The (top, height) of sub-layer row `i` under `track`.
    pub fn sub_span(self, track: Track, i: usize, top: f32) -> Option<(f32, f32)> {
        let row = self.row_of(track)?;
        let sub_h = self.sub_height();
        (i < self.subs_at(row)).then(|| (top + self.top_of(row) + self.track_height(track) + i as f32 * sub_h, sub_h))
    }

    /// The (top, height) of a track with its open sub-layers: what its
    /// header covers.
    pub fn block_span(self, track: Track, top: f32) -> Option<(f32, f32)> {
        self.row_of(track).map(|row| (top + self.top_of(row), self.block(row)))
    }
}

/// The lane a connected clip is drawn on. Sound-only clips always sit below
/// the storyline, mirrored if they were saved above it, so they never land
/// on a picture row; lane 0 (which should not happen) goes next to V1 / A1.
pub fn shown_lane(lane: i32, video: bool) -> i32 {
    match lane {
        l if retrocut_core::timeline::bg_row(l).is_some() => l,
        0 if video => 1,
        0 => -1,
        l if l > 0 && !video => -l,
        l => l,
    }
}

/// Where a connected clip on lane `from` may go when asked for `to`: it
/// stays on its own side of the storyline (picture above, sound below), a
/// clip with no picture is never put above, and lanes stop at `CAP`.
pub fn lane_move(from: i32, to: i32, video: bool) -> Option<i32> {
    use retrocut_core::timeline::{bg_row, lane_is_picture};
    // A picture may go between the background rows and V2+ (the rows are
    // laid out from the lanes in use, so there is always one to go to).
    if video && to != 0 && lane_is_picture(to) && lane_is_picture(from) && from != 0 && to != from {
        let ok = |l: i32| bg_row(l).map_or(l.abs() <= CAP, |n| n <= CAP);
        return ok(to).then_some(to);
    }
    if bg_row(to).is_some() || bg_row(from).is_some() {
        return None;
    }
    if from == 0 {
        return (to < 0 && to.abs() <= CAP).then_some(to);
    }
    let same_side = to.signum() == from.signum();
    (to != 0 && to != from && same_side && (to < 0 || video) && to.abs() <= CAP).then_some(to)
}

/// The lane a dragged clip would drop on with the pointer `dy` below the
/// first row, or `None` when it would stay where it is.
pub fn drop_lane(layout: Layout, dy: f32, from: i32, video: bool) -> Option<i32> {
    match layout.row_at(dy).and_then(|row| layout.track(row))? {
        Track::Connected(l) => lane_move(from, l, video),
        Track::Bg(n) => lane_move(from, retrocut_core::timeline::bg_lane(n), video),
        _ => None,
    }
}

/// A connected clip (or detached A1 audio) being dragged in time and/or to another row.
#[derive(Clone, Copy)]
pub struct LaneDrag {
    pub id: ClipId,
    /// The lane it is drawn on now (0 if dragging A1 down to A2+).
    pub from: i32,
    pub video: bool,
    pub from_a1: bool,
    pub start_x: f32,
    pub orig_start: Time,
    pub duration: Time,
    pub target_time: Time,
    /// The lane it would drop on, if it can move there.
    pub to: Option<i32>,
    /// Dragged by the sound of a clip above the main track (drawn on the
    /// matching row below), so a sound row it lands on means the matching
    /// picture row.
    pub sound_part: bool,
    /// Dropped onto the main track: the storyline position it would go to.
    pub to_main: Option<usize>,
    /// Dropped onto `Main aud (A1)` to re-attach detached audio to its storyline clip.
    pub to_a1: Option<ClipId>,
}

/// Where the sound of each clip above the main track is drawn: on the
/// matching row below (V2's sound on A2, V3's on A3), or the next free row
/// down if a sound clip is already there at that time.
///
/// `pictures` are clips above with sound to show, as (id, lane, start, end);
/// `sounds` are the sound clips already below, as (lane, start, end).
pub fn sound_rows(pictures: &[(ClipId, i32, f64, f64)], sounds: &[(i32, f64, f64)]) -> Vec<(ClipId, i32)> {
    let mut taken: Vec<(i32, f64, f64)> = sounds.to_vec();
    let mut order: Vec<&(ClipId, i32, f64, f64)> = pictures.iter().collect();
    order.sort_by(|a, b| a.2.total_cmp(&b.2));
    let mut out = Vec::new();
    for &&(id, lane, start, end) in &order {
        let mut row = -lane.abs().max(1);
        while row > -CAP && taken.iter().any(|(l, a, b)| *l == row && *a < end && start < *b) {
            row -= 1;
        }
        taken.push((row, start, end));
        out.push((id, row));
    }
    out
}

/// A media bin item being dragged onto the timeline.
#[derive(Clone, Copy)]
pub struct MediaDrag(pub MediaId);

/// What dropping a file onto the main track (V1) does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MainDrop {
    /// Slide it in between clips at the nearest cut; later clips move along.
    Insert,
    /// Lay it over the clip there, on the given track above the main one.
    /// The clip underneath keeps playing, sound and all.
    Cover(i32),
}

/// Decides what a drop on the main track does.
///
/// `under` is the main-track clip at the drop point: `Some(true)` when it has
/// a picture, `Some(false)` when it is sound only (a voiceover), `None` when
/// there is nothing there. `lane` is the free track above (see `free_lane`).
///
/// Anything without sound of its own (a picture, a silent clip) covers the
/// clip it lands on, because inserting it would push that clip along and
/// leave silence under the picture. A picture dropped on a voiceover covers
/// it for the same reason. Footage with its own sound still slides in.
pub fn main_drop(dropped_has_video: bool, dropped_has_audio: bool, under: Option<bool>, lane: i32) -> MainDrop {
    match under {
        None => MainDrop::Insert,
        Some(false) if dropped_has_video => MainDrop::Cover(lane),
        Some(true) if dropped_has_video && !dropped_has_audio => MainDrop::Cover(lane),
        _ => MainDrop::Insert,
    }
}

/// What letting go of a dragged file over the timeline does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MediaDrop {
    /// Into the Gap clip under the pointer; nothing else moves.
    FillGap,
    /// A background, onto a free BG row under the main track.
    Background,
    /// Over the main-track clip there, on this lane above it.
    Cover(i32),
    /// Attached at the drop time on this lane (above for a picture, below for
    /// sound). `snap` is whether it lines up with nearby cuts and the playhead.
    Connect { lane: i32, snap: bool },
    /// Slid in between main-track clips at the nearest cut.
    Insert,
}

/// What matters about the dragged file.
#[derive(Clone, Copy, Debug)]
pub struct Dropped {
    pub has_video: bool,
    /// One of the built-in backgrounds.
    pub is_background: bool,
}

/// Decides what a file dropped on the timeline does. The outline shown while
/// dragging and the drop itself both ask this, so they can never disagree.
///
/// `track` is the row under the pointer (`None` off the rows), `on_title_row`
/// whether the pointer is on the title strip, `over_gap` whether the
/// main-track clip at the drop time is a Gap, and `main` what `main_drop`
/// said for the main track there.
///
/// In order: a picture on a Gap fills it. On the main track or the title
/// strip, away from a cut, a background goes to a BG row and anything else
/// covers the clip there, so nothing behind is ever cut or pushed. On another
/// row it is attached to that row, moved to the picture or sound side it
/// belongs on. Sound dropped on the main track's sound row goes underneath as
/// music or voiceover. Everything else slides in at the nearest cut.
pub fn media_drop(track: Option<Track>, on_title_row: bool, over_gap: bool, main: MainDrop, dropped: Dropped) -> MediaDrop {
    let on_main = track == Some(Track::V1);
    if on_main && over_gap && dropped.has_video {
        return MediaDrop::FillGap;
    }
    if let (MainDrop::Cover(lane), true) = (main, on_main || on_title_row) {
        return if dropped.is_background { MediaDrop::Background } else { MediaDrop::Cover(lane) };
    }
    match track {
        Some(Track::Connected(lane)) => MediaDrop::Connect { lane: if dropped.has_video { lane.max(1) } else { lane.min(-1) }, snap: true },
        Some(Track::Bg(row)) => MediaDrop::Connect { lane: if dropped.has_video { retrocut_core::timeline::bg_lane(row) } else { -1 }, snap: true },
        Some(Track::A1) if !dropped.has_video => MediaDrop::Connect { lane: -1, snap: false },
        _ => MediaDrop::Insert,
    }
}

/// How close (in seconds) to a cut a drop counts as an insert spot on the
/// main track: a quarter of the clip, but never less than 24 or more than
/// 90 pixels, so a cut is easy to hit and the middle of a clip still stacks.
pub fn insert_margin(span_secs: f64, pps: f32) -> f64 {
    let pps = f64::from(pps.max(0.01));
    (span_secs * 0.25).clamp(24.0 / pps, 90.0 / pps)
}

/// The lowest track above the main one (1 = V2, 2 = V3...) with nothing on it
/// between `start` and `end`, so a new clip doesn't land on top of another.
/// `taken` is every clip above the main track as (track, start, end).
pub fn free_lane(taken: &[(i32, f64, f64)], start: f64, end: f64) -> i32 {
    (1..).find(|lane| !taken.iter().any(|(l, a, b)| l == lane && *a < end && start < *b)).unwrap_or(1)
}

/// A storyline clip being dragged to a new order index or up onto V2+.
#[derive(Clone, Copy)]
pub struct StoryDrag {
    pub id: ClipId,
    pub orig_index: usize,
    pub target_index: usize,
    pub duration: Time,
    pub start_x: f32,
    pub orig_start: Time,
    pub target_lane: Option<(i32, Time)>,
    pub target_pos_time: Option<Time>,
}

/// Where the timeline's rows were drawn last frame, kept in egui's memory
/// under "timeline-spots" so windowless tests can aim drags at a row and time.
#[derive(Clone, Copy, Debug)]
pub struct Spots {
    /// Screen x of time zero.
    pub origin_x: f32,
    pub pps: f32,
    /// Screen y where the first row starts.
    pub rows_top: f32,
    pub layout: Layout,
    /// The title strip, pinned at the top.
    pub title_row: Rect,
    /// The part of the rows that can be seen (they scroll under the bands).
    pub rows_view: Rect,
}

impl Spots {
    /// The middle of `track`'s row at time `secs`, if the row exists.
    pub fn at(&self, track: Track, secs: f64) -> Option<Pos2> {
        let (top, h) = self.layout.span(track, self.rows_top)?;
        Some(Pos2::new(self.origin_x + secs as f32 * self.pps, top + h / 2.0))
    }
}

/// What was right-clicked on the timeline.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MenuTarget {
    Title(ClipId),
    /// A storyline clip, and the time clicked.
    Storyline(ClipId, Time),
    Connected(ClipId),
    Transition(TransitionId),
    /// A keyframe on a Motion sub-layer: the clip and the key's time in the clip.
    Keyframe(ClipId, Time),
    EffectKeyframe(ClipId, usize, Time),
    /// Nothing there: the time clicked.
    Empty(Time),
}

pub struct State {
    /// Empty rows added from the Edit menu, for this project only.
    pub extra_video: i32,
    pub extra_audio: i32,
    /// Empty background rows added from the Edit menu (BG3, BG4...).
    pub extra_bg: i32,
    /// Show BG1 and BG2 even with nothing on them (View menu). Off by
    /// default: unused background rows only take space.
    pub show_bg: bool,
    /// Empty title layers added from the + menu.
    pub extra_title: i32,
    /// The red playhead is being dragged (grabbed on its line or the ruler).
    pub playhead_drag: bool,
    /// A clip's fade handle being dragged: (clip, fade out (not in), where
    /// it was grabbed on screen, the fade then, the timeline before).
    pub fade_drag: Option<(retrocut_core::ClipId, bool, f32, f32, retrocut_core::Timeline)>,
    /// A trim drag is stopped at the end of a clip's footage (a red marker shows).
    pub trim_limit: bool,
    /// Vertical scale for all track and sub-layer heights (default 1.0).
    pub height_scale: f32,
    /// The project those rows were added to: (load count, file).
    owner: Option<(u64, Option<PathBuf>)>,
    pub drag: Option<LaneDrag>,
    pub story_drag: Option<StoryDrag>,
    pub menu: Option<MenuTarget>,
    /// Snapping is on unless this is set (`N` toggles it).
    pub snap_off: bool,
    /// FCPX-style Range Selection (`R` tool): `[start, end]` on the timeline.
    pub range: Option<(Time, Time)>,
    /// Where a Range drag started.
    pub range_anchor: Option<Time>,
    /// Active marquee / box selection rectangle `(start_pos, cur_pos)`.
    pub box_select: Option<(Pos2, Pos2)>,
    /// Multi-clip selection across any track (`V1`, `V2+`, `A1`, `A2+`).
    pub multi: Vec<ClipId>,
    /// Selected timeline markers (click, Shift/Ctrl-click or box select;
    /// Delete removes them).
    pub markers: Vec<ClipId>,
    /// How far the lanes are scrolled sideways, in pixels, and where they
    /// were on screen last frame: zooming keeps a point in place with these.
    pub scroll_x: f32,
    /// While playing, scrolling the timeline yourself stops it following the
    /// playhead until "Follow playhead" (or play) turns following back on.
    pub follow_off: bool,
    /// Smooth zoom: the zoom being eased towards, and the point (pixels from
    /// the left of the lanes) kept still while it happens.
    pub zoom_goal: Option<(f32, f32)>,
    pub lanes_view: Option<Rect>,
    /// A keyframe diamond being dragged along a Motion sub-layer.
    pub key_drag: Option<crate::sublayers::KeyDrag>,
    /// A caption line's edge being dragged on the Captions row.
    pub caption_drag: Option<crate::sublayers::CaptionDrag>,
    /// Keyframes picked on the Motion and Effects rows (click a diamond,
    /// Ctrl or Shift+click for more), for the Ease button.
    pub key_sel: Vec<retrocut_core::ease_keys::KeyRef>,
    /// A track name being retyped on its header: (short name, text so far).
    pub renaming: Option<(String, String)>,
    /// FCPX-style integrated audio sublayer at the bottom of video clips (default true).
    pub integrated_audio: bool,
    /// Track whose Layer Properties popover/window is open.
    pub layer_props: Option<Track>,
    /// A caption being retyped on the Captions sub-layer: (its line, text so far).
    pub caption_edit: Option<(retrocut_core::captions::Line, String)>,
    /// A title pill being dragged on the Titles rows: `(id, start_x, orig_start, target_time, from_lane, target_lane)`
    /// where lanes are 0-based (`0 = T1`, `1 = T2`...).
    pub title_drag: Option<(u64, f32, Time, Time, usize, usize)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            extra_video: 0,
            extra_audio: 0,
            extra_bg: 0,
            show_bg: false,
            extra_title: 0,
            playhead_drag: false,
            fade_drag: None,
            trim_limit: false,
            height_scale: 1.0,
            owner: None,
            drag: None,
            story_drag: None,
            menu: None,
            snap_off: false,
            range: None,
            range_anchor: None,
            box_select: None,
            multi: Vec::new(),
            markers: Vec::new(),
            scroll_x: 0.0,
            follow_off: false,
            zoom_goal: None,
            lanes_view: None,
            key_drag: None,
            caption_drag: None,
            key_sel: Vec::new(),
            renaming: None,
            integrated_audio: true,
            layer_props: None,
            caption_edit: None,
            title_drag: None,
        }
    }
}

impl App {
    /// Whether a media file has a picture. Missing media counts as sound,
    /// the way the timeline has always drawn it.
    pub(crate) fn has_picture(&self, media: MediaId) -> bool {
        self.project.media(media).is_some_and(|m| m.has_video)
    }

    /// The lane a connected clip is drawn on and whether it has a picture.
    pub(crate) fn connected_lane(&self, id: ClipId) -> Option<(i32, bool)> {
        let c = self.project.timeline.connected.iter().find(|c| c.id == id)?;
        let video = self.has_picture(c.media) && retrocut_core::timeline::lane_is_picture(c.lane);
        Some((shown_lane(c.lane, video), video))
    }

    /// This frame's rows. Extra rows are forgotten when another project opens.
    pub(crate) fn track_layout(&mut self) -> Layout {
        let owner = Some((self.epoch, self.path.clone()));
        if self.tracks.owner != owner {
            self.tracks.owner = owner;
            self.tracks.extra_video = 0;
            self.tracks.extra_audio = 0;
            self.tracks.extra_bg = 0;
            self.tracks.extra_title = 0;
        }
        let bg_used = self.project.timeline.connected.iter().filter_map(|c| retrocut_core::timeline::bg_row(c.lane)).max().unwrap_or(0);
        // No background rows until something is on one (a blurred
        // background, a backdrop picture) or they are asked for.
        let bg_rows = if bg_used == 0 && self.tracks.extra_bg == 0 && !self.tracks.show_bg {
            0
        } else {
            (bg_used + 1 + self.tracks.extra_bg).max(MIN_BG_ROWS)
        };
        let mut lanes: Vec<i32> = self
            .project
            .timeline
            .connected
            .iter()
            .filter(|c| retrocut_core::timeline::bg_row(c.lane).is_none())
            .map(|c| shown_lane(c.lane, self.has_picture(c.media)))
            .collect();
        lanes.extend(self.sound_parts().into_iter().map(|(_, lane)| lane));
        let has_audio_only_story = self.project.timeline.clips.iter().any(|c| {
            self.project.media(c.media).is_some_and(|m| !m.has_video && m.has_audio)
        });
        let base = layout(lanes, self.tracks.extra_video, self.tracks.extra_audio)
            .with_bg(bg_rows.max(bg_used))
            .with_scale(self.tracks.height_scale)
            .with_hide_a1(self.tracks.integrated_audio && !has_audio_only_story);
        // Open sub-layers add their rows under their tracks.
        self.open_sublayers(base).iter().fold(base, |l, (track, rows)| l.with_subs(*track, rows.len()))
    }

    /// The row each clip above the main track shows its sound on (see
    /// `sound_rows`). Only clips whose file has sound that isn't muted.
    pub(crate) fn sound_parts(&self) -> Vec<(ClipId, i32)> {
        if self.tracks.integrated_audio {
            return Vec::new();
        }
        let tl = &self.project.timeline;
        let mut pictures = Vec::new();
        let mut sounds = Vec::new();
        for c in &tl.connected {
            let Some(start) = tl.connected_start(c) else { continue };
            let (a, b) = (start.secs(), (start + c.duration).secs());
            if retrocut_core::timeline::bg_row(c.lane).is_some() {
                continue;
            }
            let lane = shown_lane(c.lane, self.has_picture(c.media));
            if lane < 0 {
                sounds.push((lane, a, b));
            } else if !c.sound.mute && self.project.media(c.media).is_some_and(|m| m.has_audio) {
                pictures.push((c.id, lane, a, b));
            }
        }
        sound_rows(&pictures, &sounds)
    }

    /// Edit menu: show one more empty video or audio row.
    /// The background lane (BG1 first) with nothing on it from `at` for `dur`.
    pub(crate) fn free_bg_lane(&self, at: Time, dur: Time) -> i32 {
        let tl = &self.project.timeline;
        let n = (1..CAP + 1)
            .find(|n| {
                let lane = retrocut_core::timeline::bg_lane(*n);
                !tl.connected.iter().filter(|c| c.lane == lane).any(|c| tl.connected_start(c).is_some_and(|s| s < at + dur && at < s + c.duration))
            })
            .unwrap_or(1);
        retrocut_core::timeline::bg_lane(n)
    }

    /// Compute the cover scale for a clip's blurred background on `BG`.
    pub(crate) fn blurred_bg_scale(&self, id: ClipId) -> Option<f32> {
        let clip = self.project.timeline.clip(id).filter(|c| c.name != "Gap")?;
        let media = self.project.media(clip.media).filter(|m| m.has_video)?;
        let format = self.project.format();
        let frame = (format.width, format.height);
        let (w, h) = retrocut_playback::decode::fit_inside(media.width, media.height, frame);
        Some((frame.0 as f32 / w.max(1) as f32).max(frame.1 as f32 / h.max(1) as f32))
    }

    /// Add a linked blurred background clip on `BG` for one storyline clip, optionally adding a Drop shadow.
    pub(crate) fn add_linked_blurred_background(&mut self, id: ClipId, with_shadow: bool) -> Option<ClipId> {
        let scale = self.blurred_bg_scale(id)?;
        let span = self.project.timeline.span_of(id).ok()?;
        let lane = self.free_bg_lane(span.start, span.end - span.start);
        let label = if with_shadow { "Added linked blurred background + drop shadow" } else { "Added linked blurred background" };
        self.edit(label, |t| {
            let bg = t.connect_blurred_background(id, lane, scale)?;
            if with_shadow {
                ensure_drop_shadow(t, id);
            }
            Ok(bg)
        })
    }

    /// Add linked blurred background clips on `BG` for all storyline video clips, optionally adding a Drop shadow.
    pub(crate) fn add_all_linked_blurred_backgrounds(&mut self, with_shadow: bool) -> usize {
        let targets: Vec<(ClipId, f32)> = self.project.timeline.clips
            .iter()
            .filter_map(|c| self.blurred_bg_scale(c.id).map(|s| (c.id, s)))
            .collect();
        if targets.is_empty() {
            return 0;
        }
        let before = self.project.timeline.connected.len();
        let label = if with_shadow { "Added linked blurred backgrounds + drop shadow" } else { "Added linked blurred backgrounds" };
        self.edit(label, |t| {
            for (id, scale) in targets {
                let Ok(span) = t.span_of(id) else { continue };
                let lane = (1..CAP + 1)
                    .map(retrocut_core::timeline::bg_lane)
                    .find(|&lane| {
                        !t.connected
                            .iter()
                            .filter(|c| c.lane == lane)
                            .any(|c| t.connected_start(c).is_some_and(|s| s < span.end && span.start < s + c.duration))
                    })
                    .unwrap_or_else(|| retrocut_core::timeline::bg_lane(1));
                let _ = t.connect_blurred_background(id, lane, scale)?;
                if with_shadow {
                    ensure_drop_shadow(t, id);
                }
            }
            Ok(())
        });
        self.project.timeline.connected.len().saturating_sub(before)
    }

    /// Ctrl+A: select every clip and title that isn't on a locked track.
    pub(crate) fn select_all_clips(&mut self) {
        let tl = &self.project.timeline;
        let mut ids: Vec<ClipId> = tl.clips.iter().map(|c| c.id).collect();
        ids.extend(tl.connected.iter().map(|c| c.id));
        ids.extend(tl.titles.iter().map(|t| t.id));
        ids.retain(|id| !self.clip_locked(*id));
        if ids.is_empty() {
            self.status = "Nothing to select.".into();
            return;
        }
        self.status = format!("Selected all {} items. Press Delete to remove them, or click to deselect.", ids.len());
        self.selected = ids.first().copied();
        self.tracks.multi = ids;
    }

    /// One more title layer row (T2, T3...) above the tracks.
    pub(crate) fn add_title_layer(&mut self) {
        let (rows, _) = self.title_lane_layout();
        self.tracks.extra_title = (rows as i32).max(self.tracks.extra_title + 1);
        let (rows, _) = self.title_lane_layout();
        self.status = format!("Added title layer T{rows}. Drag any title onto T1..T{rows} to place it on that row.");
    }

    pub(crate) fn add_bg_track(&mut self) {
        let before = self.track_layout();
        if before.bg >= CAP {
            self.status = format!("The timeline shows up to {CAP} background tracks.");
            return;
        }
        self.tracks.extra_bg += 1;
        let after = self.track_layout();
        self.status = format!("Added BG{}. Drop a background or any clip on it to put it under the main track.", after.bg);
    }

    pub(crate) fn add_track(&mut self, video: bool) {
        let before = self.track_layout();
        let at_cap = if video { before.above >= CAP } else { before.below >= CAP };
        if at_cap {
            self.status = format!("The timeline shows up to {} {} tracks.", CAP + 1, if video { "video" } else { "audio" });
            return;
        }
        if video {
            self.tracks.extra_video += 1;
        } else {
            self.tracks.extra_audio += 1;
        }
        let after = self.track_layout();
        let track = if video { Track::Connected(after.above) } else { Track::Connected(-after.below) };
        self.status = format!("Added {}. Drag a connected clip onto it to use it.", track.short_name());
    }

    /// Delete a connected-clip track: every clip on that lane goes in one
    /// undo step. An empty row that "Add a track" made is simply taken away.
    pub(crate) fn delete_track(&mut self, lane: i32) {
        if lane == 0 {
            return;
        }
        let name = Track::Connected(lane).short_name();
        let ids: Vec<ClipId> = self.project.timeline.connected.iter().filter(|c| shown_lane(c.lane, self.has_picture(c.media)) == lane).map(|c| c.id).collect();
        if ids.is_empty() {
            let layout = self.track_layout();
            let extra = if lane > 0 { &mut self.tracks.extra_video } else { &mut self.tracks.extra_audio };
            let in_range = if lane > 0 { lane <= layout.above } else { -lane <= layout.below };
            let removed_row = in_range && *extra > 0;
            if removed_row {
                *extra -= 1;
            }
            self.status = delete_track_status(&name, 0, removed_row);
            return;
        }
        let count = ids.len();
        let done = self.edit("Deleted track", |t| ids.iter().try_for_each(|id| t.remove_connected(*id).map(|_| ())));
        if done.is_some() {
            if self.selected.is_some_and(|s| ids.contains(&s)) {
                self.selected = None;
            }
            self.tracks.multi.retain(|id| !ids.contains(id));
            self.status = delete_track_status(&name, count, false);
        }
    }

    /// Delete a background track (`BG1`, `BG2`, ...): every clip on it goes in
    /// one undo step, and empty added background rows collapse.
    pub(crate) fn delete_bg_track(&mut self, row: i32) {
        if row < 1 {
            return;
        }
        let lane = retrocut_core::timeline::bg_lane(row);
        let name = Track::Bg(row).short_name();
        let ids: Vec<ClipId> = self.project.timeline.connected.iter().filter(|c| c.lane == lane).map(|c| c.id).collect();
        let collapse_empty_bg = |this: &mut Self| {
            if this.tracks.extra_bg > 0 {
                this.tracks.extra_bg -= 1;
            }
            let any_bg = this.project.timeline.connected.iter().any(|c| retrocut_core::timeline::bg_row(c.lane).is_some());
            if !any_bg && this.tracks.extra_bg == 0 {
                this.tracks.show_bg = false;
            }
        };
        if ids.is_empty() {
            let before = self.track_layout().bg;
            collapse_empty_bg(self);
            let after = self.track_layout().bg;
            self.status = delete_track_status(&name, 0, after < before);
            return;
        }
        let count = ids.len();
        let done = self.edit("Deleted background track", |t| ids.iter().try_for_each(|id| t.remove_connected(*id).map(|_| ())));
        if done.is_some() {
            if self.selected.is_some_and(|s| ids.contains(&s)) {
                self.selected = None;
            }
            self.tracks.multi.retain(|id| !ids.contains(id));
            collapse_empty_bg(self);
            self.status = delete_track_status(&name, count, false);
        }
    }

    /// Delete a title layer (`T1`, `T2`, ...): every title on that row goes in
    /// one undo step, higher explicit lanes shift down, and empty extra layers
    /// collapse.
    pub(crate) fn delete_title_layer(&mut self, row: i32) {
        if row < 1 {
            return;
        }
        let (rows, placed) = self.title_lane_layout();
        let name = Track::Title(row).short_name();
        let target = (row - 1) as usize;
        let ids: Vec<retrocut_core::TitleId> = placed.into_iter().filter_map(|(id, lane)| (lane == target).then_some(id)).collect();
        if ids.is_empty() {
            let has_above = self.project.timeline.titles.iter().any(|t| t.lane.is_some_and(|l| l > row as usize));
            if has_above {
                self.edit("Removed title layer", |t| {
                    for ti in &mut t.titles {
                        if let Some(l) = &mut ti.lane {
                            if *l > row as usize {
                                *l -= 1;
                            }
                        }
                    }
                    Ok(())
                });
            }
            if rows > 1 {
                self.tracks.extra_title = (rows as i32 - 2).max(0).min(self.tracks.extra_title.saturating_sub(1));
            }
            let (after_rows, _) = self.title_lane_layout();
            self.status = delete_title_layer_status(&name, 0, after_rows < rows);
            return;
        }
        let count = ids.len();
        let done = self.edit("Deleted title layer", |t| {
            for &id in &ids {
                t.remove_title(id)?;
            }
            for ti in &mut t.titles {
                if let Some(l) = &mut ti.lane {
                    if *l > row as usize {
                        *l -= 1;
                    }
                }
            }
            Ok(())
        });
        if done.is_some() {
            if self.ti.selected.is_some_and(|s| ids.contains(&s)) {
                self.ti.selected = None;
            }
            self.tracks.multi.retain(|id| !ids.contains(id));
            if rows > 1 {
                self.tracks.extra_title = (rows as i32 - 2).max(0).min(self.tracks.extra_title.saturating_sub(1));
            }
            self.status = delete_title_layer_status(&name, count, false);
        }
    }

    /// Move a connected clip to another lane, as one undo step.
    pub(crate) fn move_to_lane(&mut self, id: ClipId, lane: i32) {
        let name = Track::Connected(lane).short_name();
        self.edit(&format!("Moved to {name}"), |t| t.set_lane(id, lane));
    }

    /// Move a connected clip one row up or down the screen, if it can go.
    fn step_track(&mut self, id: ClipId, up: bool) {
        let Some((from, video)) = self.connected_lane(id) else { return };
        let to = if up { from + 1 } else { from - 1 };
        match lane_move(from, to, video) {
            Some(lane) => self.move_to_lane(id, lane),
            None => self.status = "It can't go further that way: pictures stay above the main track, sound below.".into(),
        }
    }

    /// Select what was right-clicked, like other editors, so the menu acts
    /// on it. A clip already in a Shift+click range keeps the range.
    pub(crate) fn open_timeline_menu(&mut self, target: MenuTarget) {
        self.tracks.menu = Some(target);
        match target {
            MenuTarget::Title(id) => {
                if !self.tracks.multi.contains(&id) {
                    self.tracks.multi.clear();
                    self.tracks.multi.push(id);
                }
                self.select_title(id, false);
            }
            MenuTarget::Storyline(id, _) if self.selection().contains(&id) => {}
            // Right-clicking one of several selected clips keeps them all selected.
            MenuTarget::Connected(id) if self.tracks.multi.len() > 1 && self.tracks.multi.contains(&id) => {}
            MenuTarget::Storyline(id, _) | MenuTarget::Connected(id) | MenuTarget::Keyframe(id, _) | MenuTarget::EffectKeyframe(id, _, _) => {
                self.click_clip(Some(id), false);
                self.t.selected = None;
                self.ti.selected = None;
            }
            MenuTarget::Transition(id) => {
                self.t.selected = Some(id);
                self.ti.selected = None;
                self.selected = None;
            }
            MenuTarget::Empty(_) => {}
        }
    }

    /// The right-click menu: only the items that apply to what was clicked.
    /// Every item calls the same action as the menus and shortcuts.
    /// "Fill this section with footage from" a pool folder, when `at` is in
    /// a section.
    fn fill_section_menu(&mut self, ui: &mut egui::Ui, at: Time) -> bool {
        let tl = &self.project.timeline;
        let Some((gid, name)) = tl.groups_in_order().iter().find(|(_, s)| s.start <= at && at < s.end).map(|(g, _)| (g.id, g.name.clone())) else {
            return false;
        };
        let folders = self.video_folders();
        let mut done = false;
        let busy = self.broll.job.is_some();
        ui.add_enabled_ui(!busy && !folders.is_empty(), |ui| {
            ui.menu_button(format!("Fill \"{name}\" with footage from"), |ui| {
                ui.set_min_width(220.0);
                for (f, count) in folders {
                    if ui.button(format!("{f} ({count})")).on_hover_text("Picks good moments from these videos, about a shot every 3 s, and puts them on V2 over this section, replacing what is there. One undo step.").clicked() {
                        let ctx = ui.ctx().clone();
                        self.start_broll_fill(gid, &f, &ctx);
                        ui.close_menu();
                        done = true;
                    }
                }
            });
        });
        ui.separator();
        done
    }

    /// "Speed & Footage" in a clip's right-click menu: the things done most
    /// often to a clip without opening the Inspector.
    fn speed_footage_menu(&mut self, ui: &mut egui::Ui, id: ClipId, has_video: bool) -> bool {
        let mut done = false;
        let speed = self
            .project
            .timeline
            .effects(id)
            .and_then(|fx| fx.iter().find(|e| e.on && e.kind == "speed"))
            .map_or(1.0_f32, |e| e.amount);
        ui.menu_button("Speed & Footage", |ui| {
            ui.set_min_width(220.0);
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            if has_video && ui.button("Pick another part of the footage…").on_hover_text("Same as double-clicking the clip: slide or trim to another moment").clicked() {
                self.open_footage_picker(ui.ctx(), id);
                done = true;
            }
            if has_video {
                // Another video from the pool, same place and length; then
                // the picker opens to choose the moment.
                ui.menu_button("Replace with", |ui| {
                    ui.set_min_width(240.0);
                    let mut by_folder: Vec<(String, Vec<(retrocut_core::MediaId, String)>)> = Vec::new();
                    for m in self.project.media.iter().filter(|m| m.has_video && !m.still && pool_group(m.still, m.has_video, &m.path) == PoolGroup::Videos) {
                        let folder = self.project.media_folders.get(&m.id).cloned().unwrap_or_else(|| auto_folder(PoolGroup::Videos, &m.path).1);
                        match by_folder.iter_mut().find(|(f, _)| *f == folder) {
                            Some((_, v)) => v.push((m.id, m.name.clone())),
                            None => by_folder.push((folder, vec![(m.id, m.name.clone())])),
                        }
                    }
                    by_folder.sort_by_key(|(f, _)| f.to_lowercase());
                    if by_folder.is_empty() {
                        ui.label("Import a video first");
                    }
                    for (folder, items) in by_folder {
                        ui.menu_button(format!("{folder} ({})", items.len()), |ui| {
                            ui.set_min_width(240.0);
                            for (mid, name) in items {
                                if ui.button(&name).clicked() {
                                    if self.replace_clip_media(id, mid) {
                                        self.open_footage_picker(ui.ctx(), id);
                                    }
                                    ui.close_menu();
                                    done = true;
                                }
                            }
                        });
                    }
                });
                if ui
                    .button("Cut to the beat")
                    .on_hover_text("Move the cuts between the selected main track clips (or all of them) onto the beats of the music under them")
                    .clicked()
                {
                    self.cut_selection_to_beat();
                    done = true;
                }
                if ui
                    .button("Make a Short")
                    .on_hover_text("The liveliest 45 s of this clip (found by its sound), as a new 9:16 project in its own tab, the picture filling the tall frame, captions on if it's transcribed. This project stays as it is.")
                    .clicked()
                {
                    self.make_short(id);
                    done = true;
                }
                ui.menu_button("3DS screens", |ui| {
                    let two = crate::split_screen_ui::picture_size(&self.project, id).and_then(retrocut_core::three_ds::screens).is_some();
                    ui.label(egui::RichText::new(if two { "A recording with both 3DS screens." } else { "Needs a recording with both 3DS screens (stacked or side by side)." }).small().color(crate::DIM));
                    for (layout, name, _) in retrocut_core::three_ds::Layout::ALL {
                        if ui.add_enabled(two, egui::Button::new(name)).clicked() {
                            self.make_three_ds(id, layout);
                            ui.close_menu();
                        }
                    }
                });
                ui.menu_button("Split screen", |ui| {
                    ui.label(egui::RichText::new("This clip and the video stacked above it, side by side. Missing pieces are copied from later in this footage.").small().color(crate::DIM));
                    for (layout, name, _) in retrocut_core::split_screen::Layout::ALL {
                        if ui.button(name).clicked() {
                            self.make_split_screen(id, layout);
                            ui.close_menu();
                        }
                    }
                });
                if ui
                    .button("Track a point…")
                    .on_hover_text("Follow one point of this clip (a car, a face, a sign) from the playhead on, then make a title or an overlay move with it. Click the point in the viewer.")
                    .clicked()
                {
                    self.start_track_pick(id);
                    done = true;
                }
                if ui
                    .button("Show as a 4:3 game (true shape on blur)")
                    .on_hover_text("For an old console captured stretched to 16:9 (GameCube, Wii, N64, SNES...): crops the black border, brings the picture back to 4:3, and fills the sides with the same footage blurred. One undo step.")
                    .clicked()
                {
                    self.make_43_shot(id);
                    done = true;
                }
                ui.separator();
            }
            if self.can_sync_by_sound(id) {
                if ui
                    .button("Line up by sound")
                    .on_hover_text("Slides this clip (a face cam, a second recording) until its sound matches the main track clip under it. With several clips selected, they line up to the main track one. Then Cams on the toolbar cuts between them with 1, 2, 3.")
                    .clicked()
                {
                    self.sync_by_sound(id);
                    done = true;
                }
                ui.separator();
            }
            let ids: Vec<ClipId> = if self.tracks.multi.len() > 1 && self.tracks.multi.contains(&id) { self.tracks.multi.clone() } else { vec![id] };
            for (label, mult) in [("Half speed (0.5×)", 0.5_f32), ("Normal speed (1×)", 1.0), ("Double speed (2×)", 2.0), ("Fast-forward (4×)", 4.0)] {
                let now = (speed.abs() - mult).abs() < 0.03;
                if ui.selectable_label(now, label).clicked() {
                    let signed = if speed < 0.0 && mult != 1.0 { -mult } else { mult };
                    self.set_speed_of(&ids, signed);
                    done = true;
                }
            }
            let reversed = speed < 0.0;
            if ui.selectable_label(reversed, "Play backwards").clicked() {
                self.set_speed_of(&ids, -speed);
                done = true;
            }
        });
        done
    }

    /// An old console's 4:3 picture captured stretched to fill 16:9: the
    /// clip itself becomes the blurred, zoomed background, and a copy on the
    /// row above shows the picture cropped and squeezed back to 4:3, filling
    /// the height. One undo step; both stay ordinary clips to adjust.
    pub(crate) fn make_43_shot(&mut self, id: ClipId) {
        let Some(job) = game_43_job(&self.project, id) else { return };
        let done = self.edit("Showed it as a 4:3 game on blur", |t| apply_game_43(t, id, &job));
        if let Some(copy) = done {
            self.status = "Shown as a 4:3 game: the sharp picture is the copy on the row above, the blurred background is the clip itself.".into();
            self.click_clip(Some(copy), false);
        }
    }

    /// Swap a clip's footage for another video, keeping its place and length
    /// (and its look, motion and effects). It takes the middle of the new
    /// file; the footage picker then lets the moment be chosen. One undo step.
    pub(crate) fn replace_clip_media(&mut self, id: ClipId, media: retrocut_core::MediaId) -> bool {
        let Some(m) = self.project.media(media).cloned() else { return false };
        let done = self.edit(&format!("Replaced with {}", m.name), |t| {
            let fit = |len: Time| {
                let spare = (m.duration - len).secs().max(0.0);
                Time::from_secs(spare / 2.0)
            };
            if let Some(c) = t.clips.iter_mut().find(|c| c.id == id) {
                if m.duration < c.duration {
                    return Err(retrocut_core::EditError::OutOfMedia);
                }
                c.source_in = fit(c.duration);
                c.media = m.id;
                c.name = m.name.clone();
                c.media_duration = m.duration;
                return Ok(());
            }
            if let Some(c) = t.connected.iter_mut().find(|c| c.id == id) {
                if m.duration < c.duration {
                    return Err(retrocut_core::EditError::OutOfMedia);
                }
                c.source_in = fit(c.duration);
                c.media = m.id;
                c.name = m.name.clone();
                return Ok(());
            }
            Err(retrocut_core::EditError::NoSuchClip(id))
        });
        if done.is_none() {
            self.status = format!("{} is shorter than this clip; pick a longer video or shorten the clip first.", m.name);
        }
        done.is_some()
    }

    /// Set the speed of clips as one undo step (1× removes the speed effect).
    pub(crate) fn set_speed_of(&mut self, ids: &[ClipId], speed: f32) {
        let ids = ids.to_vec();
        let what = if speed < 0.0 { "Played backwards".to_string() } else { format!("Speed {}×", speed) };
        self.edit(&what, |t| {
            for cid in ids {
                if let Some(fx) = t.effects_mut(cid) {
                    if (speed - 1.0).abs() < 0.01 {
                        fx.retain(|e| e.kind != "speed");
                    } else if let Some(e) = fx.iter_mut().find(|e| e.kind == "speed") {
                        e.amount = speed;
                        e.on = true;
                    } else {
                        fx.push(retrocut_core::Effect { kind: "speed".into(), amount: speed, on: true, ..Default::default() });
                    }
                }
            }
            Ok(())
        });
    }

    pub(crate) fn timeline_menu(&mut self, ui: &mut egui::Ui) {
        let Some(target) = self.tracks.menu else {
            ui.close_menu();
            return;
        };
        ui.set_min_width(235.0);
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        let mut done = false;
        match target {
            MenuTarget::Storyline(id, at) => {
                let has_video = self.project.timeline.clip(id)
                    .filter(|clip| clip.name != "Gap")
                    .and_then(|clip| self.project.media(clip.media))
                    .is_some_and(|media| media.has_video);
                let has_audio = self.project.timeline.clip(id)
                    .and_then(|clip| self.project.media(clip.media))
                    .is_some_and(|media| media.has_audio);
                if has_video && ui.button("Edit animation…").on_hover_text("Open this clip in the Motion & FX Keyframe Dope Sheet").clicked() {
                    self.click_clip(Some(id), false);
                    self.t.selected = None;
                    self.ti.selected = None;
                    self.page = crate::Page::Motion;
                    done = true;
                }
                if ui.button("Show in the Inspector").clicked() {
                    self.click_clip(Some(id), false);
                    self.t.selected = None;
                    self.ti.selected = None;
                    done = true;
                }
                ui.separator();
                let over = self.project.timeline.span_of(id).is_ok_and(|s| s.start < self.playhead && self.playhead < s.end);
                let split = ui.add_enabled(over, crate::theme::menu_button("Split at playhead   Ctrl+B")).on_disabled_hover_text("Put the playhead over this clip first");
                if split.clicked() {
                    self.split();
                    done = true;
                }
                if ui.add(crate::theme::menu_button("Freeze frame (2s)   F")).on_hover_text("Inserts a 2-second freeze-frame hold of the current frame").clicked() {
                    self.freeze_frame_for_clip(Some(id), self.playhead, 2.0);
                    done = true;
                }
                ui.menu_button("Move it", |ui| {
                    if ui.button("Punch in at the playhead").on_hover_text("Zooms in fast at the playhead and stays in").clicked() {
                        self.selected = Some(id);
                        self.punch_in_at_playhead();
                        ui.close_menu();
                    }
                    if ui.button("Pulse on the beat").on_hover_text("A small zoom on every beat of the music under it").clicked() {
                        self.selected = Some(id);
                        self.move_on_beats(crate::dynamic_ui::BeatMove::Pulse);
                        ui.close_menu();
                    }
                    if ui.button("Shake on the beat").on_hover_text("A quick jolt on every beat of the music under it").clicked() {
                        self.selected = Some(id);
                        self.move_on_beats(crate::dynamic_ui::BeatMove::Shake);
                        ui.close_menu();
                    }
                    if ui.button("✨ Auto colour").on_hover_text("Fixes light and contrast by itself, following the video (the selected clips)").clicked() {
                        if self.selection().is_empty() {
                            self.selected = Some(id);
                        }
                        self.auto_colour();
                        ui.close_menu();
                    }
                    ui.separator();
                    for name in ["Bounce in", "Whip in", "Glitch in", "Zoom punch", "Pop in", "Slide in from left"] {
                        if ui.button(name).clicked() {
                            if let Some((_, len)) = crate::tracking_ui::span(&self.project, id) {
                                if let Some(m) = retrocut_core::motion::Motion::preset(name, len) {
                                    self.edit(name, |t| {
                                        *t.motion_mut(id).ok_or(retrocut_core::EditError::NoSuchClip(id))? = m;
                                        Ok(())
                                    });
                                    self.status = format!("{name} on the clip.");
                                }
                            }
                            ui.close_menu();
                        }
                    }
                });
                let is_freeze = self.project.timeline.clip(id).is_some_and(|c| c.name.starts_with("❄ "));
                if is_freeze {
                    ui.menu_button("Adjust freeze duration", |ui| {
                        ui.set_min_width(150.0);
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        for secs in [1.0_f64, 2.0, 3.0, 5.0, 10.0] {
                            if ui.button(format!("{secs:.0}s")).clicked() {
                                self.edit(&format!("Freeze duration {secs:.0}s"), |t| {
                                    let i = t.index_of(id)?;
                                    let delta = Time::from_secs(secs) - t.clips[i].duration;
                                    t.trim_end(id, delta)
                                });
                                done = true;
                            }
                        }
                        ui.separator();
                        if ui.button("+1.0s longer").clicked() {
                            self.edit("Extended freeze (+1s)", |t| t.trim_end(id, Time::from_secs(1.0)));
                            done = true;
                        }
                        if ui.button("-0.5s shorter").clicked() {
                            self.edit("Shortened freeze (-0.5s)", |t| t.trim_end(id, Time::from_secs(-0.5)));
                            done = true;
                        }
                    });
                }
                if ui.add(crate::theme::menu_button("Delete   Del")).clicked() {
                    self.delete_selected();
                    done = true;
                }
                ui.separator();
                done |= self.speed_footage_menu(ui, id, has_video);
                if has_video {
                    ui.menu_button("Background", |ui| {
                        ui.set_min_width(240.0);
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        if ui.button("Add linked blurred background").clicked() {
                            if let Some(background) = self.add_linked_blurred_background(id, false) {
                                self.click_clip(Some(background), false);
                            }
                            done = true;
                        }
                        if ui
                            .button("Add linked blurred background + drop shadow")
                            .on_hover_text("Adds a blurred background on BG1 and a Drop shadow on this clip")
                            .clicked()
                        {
                            if let Some(background) = self.add_linked_blurred_background(id, true) {
                                self.click_clip(Some(background), false);
                            }
                            done = true;
                        }
                    });
                }
                let cut = self.project.timeline.cut_near(at).map(|(clip, _)| clip);
                if let Some(clip) = cut {
                    ui.menu_button("Transitions", |ui| {
                        ui.set_min_width(180.0);
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        for &(kind, label) in [
                            ("fade", "Cross Dissolve"),
                            ("fadeblack", "Dip to Black"),
                            ("fadewhite", "Dip to White"),
                            ("wipeleft", "Wipe Left"),
                            ("wiperight", "Wipe Right"),
                            ("slideleft", "Slide Left"),
                            ("zoomin", "Zoom In"),
                            ("pixelize", "Pixelize"),
                        ].iter() {
                            if ui.button(label).clicked() {
                                self.apply_transition(clip, kind);
                                done = true;
                            }
                        }
                    });
                }
                ui.menu_button("Copy & Paste", |ui| {
                    ui.set_min_width(230.0);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    let has_copied = self.lk.copied_attrs.is_some();
                    let paste_attr_label = match &self.lk.copied_attrs {
                        Some(a) => format!("Paste Attributes (from \"{}\")   Ctrl+Alt+V", a.from_name),
                        None => "Paste Attributes   Ctrl+Alt+V".into(),
                    };
                    if ui.add(crate::theme::menu_button("Copy Clip & Attributes   Ctrl+C")).clicked() {
                        self.copy_clips(ui.ctx());
                        done = true;
                    }
                    if ui.add(crate::theme::menu_button("Copy Attributes Only   Ctrl+Alt+C")).clicked() {
                        self.copy_attributes(id);
                        done = true;
                    }
                    if ui.add_enabled(has_copied, egui::Button::new(paste_attr_label)).clicked() {
                        self.paste_attributes(Some(id));
                        done = true;
                    }
                    ui.separator();
                    if ui.button("★ Save as Element Preset…").clicked() {
                        self.open_save_preset_modal(id);
                        done = true;
                    }
                    if let Some(pid) = self.project.timeline.preset_links.get(&id).cloned() {
                        if ui.button("Edit Linked Preset (Sync All)").clicked() {
                            self.enter_preset_editor(&pid);
                            done = true;
                        }
                    }
                });
                ui.menu_button("Group & Link", |ui| {
                    ui.set_min_width(230.0);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    let several = self.selection().len() > 1;
                    let group = if several { "Group selected clips   G" } else { "Group into a section   G" };
                    if ui.button(group).on_hover_text("Shift+click clips first to group several").clicked() {
                        self.group_selection();
                        done = true;
                    }
                    if ui.add(crate::theme::menu_button("Group into Compound Clip   Alt+G")).clicked() {
                        self.compound_selection();
                        done = true;
                    }
                    ui.separator();
                    done |= self.link_and_preset_menu(ui, id);
                });
                let sel_count = self.tracks.multi.len();
                let multi_audio = self.tracks.multi.contains(&id) && sel_count > 1;
                let can_detach = self
                    .project
                    .timeline
                    .clip(id)
                    .is_some_and(|c| !c.audio_detached && !c.sound.mute && self.project.media(c.media).is_some_and(|m| m.has_audio));
                if has_audio || can_detach || multi_audio {
                    ui.menu_button("Audio & Voice", |ui| {
                        ui.set_min_width(230.0);
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        done |= self.caption_clip_menu(ui, id);
                        if can_detach || multi_audio {
                            ui.separator();
                        }
                        // A sound-only clip on the main track (a voice): its sound moves
                        // down to the Voice row and a black placeholder keeps the time.
                        let sound_only = |a: &App, cid: ClipId| a.project.timeline.clip(cid).and_then(|c| a.project.media(c.media)).is_some_and(|m| m.has_audio && !m.has_video);
                        if sound_only(self, id) {
                            let picked: Vec<ClipId> = if self.tracks.multi.contains(&id) { self.tracks.multi.iter().copied().filter(|c| sound_only(self, *c)).collect() } else { vec![id] };
                            let label = if picked.len() > 1 { format!("Move to the Voice row ({} clips)", picked.len()) } else { "Move to the Voice row".to_string() };
                            if ui.button(label).on_hover_text("Its sound goes down to A2 (Voice) at the same time; a black placeholder keeps its place on the main track, so nothing shifts").clicked() {
                                self.sound_to_voice_row(&picked);
                                done = true;
                            }
                        }
                        if can_detach {
                            if ui.button("Detach audio to A2").on_hover_text("Moves this clip's sound to A2 so you can edit or delete video and audio separately").clicked() {
                                self.detach_audio_to_lane(id, -1);
                                done = true;
                            }
                        }
                        if can_detach || multi_audio {
                            let label = if multi_audio {
                                format!("Delete audio only ({sel_count} selected)")
                            } else {
                                "Delete audio only (keep video)".to_string()
                            };
                            if ui.button(label).on_hover_text("Removes sound from the selected clip(s) without deleting their video").clicked() {
                                self.delete_audio_only(id);
                                done = true;
                            }
                        }
                    });
                }
            }
            MenuTarget::Connected(id) => {
                let has_video = self.project.timeline.connected.iter().find(|c| c.id == id)
                    .is_some_and(|c| retrocut_core::timeline::is_picture_lane(c.lane) && self.project.media(c.media).is_some_and(|m| m.has_video));
                let has_audio = self.project.timeline.connected.iter().find(|c| c.id == id)
                    .and_then(|c| self.project.media(c.media))
                    .is_some_and(|m| m.has_audio);
                if has_video && ui.button("Edit animation…").on_hover_text("Open this clip in the Motion & FX Keyframe Dope Sheet").clicked() {
                    self.click_clip(Some(id), false);
                    self.t.selected = None;
                    self.ti.selected = None;
                    self.page = crate::Page::Motion;
                    done = true;
                }
                if ui.button("Show in the Inspector").clicked() {
                    self.click_clip(Some(id), false);
                    self.t.selected = None;
                    self.ti.selected = None;
                    done = true;
                }
                ui.separator();
                let can_split = self
                    .project
                    .timeline
                    .connected
                    .iter()
                    .find(|c| c.id == id)
                    .and_then(|c| {
                        self.project
                            .timeline
                            .connected_start(c)
                            .map(|s| s < self.playhead && self.playhead < s + c.duration)
                    })
                    .unwrap_or(false);
                if ui
                    .add_enabled(can_split, crate::theme::menu_button("Split at playhead   Ctrl+B"))
                    .clicked()
                {
                    self.split_clip_or_playhead(Some(id), self.playhead);
                    done = true;
                }
                if ui.add(crate::theme::menu_button("Freeze frame (2s)   F")).on_hover_text("Inserts a 2-second freeze-frame hold of the current frame").clicked() {
                    self.freeze_frame_for_clip(Some(id), self.playhead, 2.0);
                    done = true;
                }
                ui.menu_button("Move it", |ui| {
                    if ui.button("Punch in at the playhead").on_hover_text("Zooms in fast at the playhead and stays in").clicked() {
                        self.selected = Some(id);
                        self.punch_in_at_playhead();
                        ui.close_menu();
                    }
                    if ui.button("Pulse on the beat").on_hover_text("A small zoom on every beat of the music under it").clicked() {
                        self.selected = Some(id);
                        self.move_on_beats(crate::dynamic_ui::BeatMove::Pulse);
                        ui.close_menu();
                    }
                    if ui.button("Shake on the beat").on_hover_text("A quick jolt on every beat of the music under it").clicked() {
                        self.selected = Some(id);
                        self.move_on_beats(crate::dynamic_ui::BeatMove::Shake);
                        ui.close_menu();
                    }
                    if ui.button("✨ Auto colour").on_hover_text("Fixes light and contrast by itself, following the video (the selected clips)").clicked() {
                        if self.selection().is_empty() {
                            self.selected = Some(id);
                        }
                        self.auto_colour();
                        ui.close_menu();
                    }
                    ui.separator();
                    for name in ["Bounce in", "Whip in", "Glitch in", "Zoom punch", "Pop in", "Slide in from left"] {
                        if ui.button(name).clicked() {
                            if let Some((_, len)) = crate::tracking_ui::span(&self.project, id) {
                                if let Some(m) = retrocut_core::motion::Motion::preset(name, len) {
                                    self.edit(name, |t| {
                                        *t.motion_mut(id).ok_or(retrocut_core::EditError::NoSuchClip(id))? = m;
                                        Ok(())
                                    });
                                    self.status = format!("{name} on the clip.");
                                }
                            }
                            ui.close_menu();
                        }
                    }
                });
                let is_conn_freeze = self.project.timeline.connected.iter().find(|c| c.id == id).is_some_and(|c| c.name.starts_with("❄ "));
                if is_conn_freeze {
                    ui.menu_button("Adjust freeze duration", |ui| {
                        ui.set_min_width(150.0);
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        let max_len = Time::from_secs(24.0 * 3600.0);
                        for secs in [1.0_f64, 2.0, 3.0, 5.0, 10.0] {
                            if ui.button(format!("{secs:.0}s")).clicked() {
                                self.edit(&format!("Freeze duration {secs:.0}s"), |t| {
                                    let cur = t.connected.iter().find(|c| c.id == id).map(|c| c.duration).unwrap_or(Time::ZERO);
                                    t.trim_connected_end(id, Time::from_secs(secs) - cur, max_len)
                                });
                                done = true;
                            }
                        }
                        ui.separator();
                        if ui.button("+1.0s longer").clicked() {
                            self.edit("Extended freeze (+1s)", |t| t.trim_connected_end(id, Time::from_secs(1.0), max_len));
                            done = true;
                        }
                        if ui.button("-0.5s shorter").clicked() {
                            self.edit("Shortened freeze (-0.5s)", |t| t.trim_connected_end(id, Time::from_secs(-0.5), max_len));
                            done = true;
                        }
                    });
                }
                if ui.add(crate::theme::menu_button("Delete   Del")).clicked() {
                    self.delete_selected();
                    done = true;
                }
                ui.separator();
                done |= self.speed_footage_menu(ui, id, has_video);
                ui.menu_button("Copy & Paste", |ui| {
                    ui.set_min_width(230.0);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    let has_copied = self.lk.copied_attrs.is_some();
                    let paste_attr_label = match &self.lk.copied_attrs {
                        Some(a) => format!("Paste Attributes (from \"{}\")   Ctrl+Alt+V", a.from_name),
                        None => "Paste Attributes   Ctrl+Alt+V".into(),
                    };
                    if ui.add(crate::theme::menu_button("Copy Clip & Attributes   Ctrl+C")).clicked() {
                        self.copy_clips(ui.ctx());
                        done = true;
                    }
                    if ui.add(crate::theme::menu_button("Copy Attributes Only   Ctrl+Alt+C")).clicked() {
                        self.copy_attributes(id);
                        done = true;
                    }
                    if ui.add_enabled(has_copied, egui::Button::new(paste_attr_label)).clicked() {
                        self.paste_attributes(Some(id));
                        done = true;
                    }
                    ui.separator();
                    if ui.button("★ Save as Element Preset…").clicked() {
                        self.open_save_preset_modal(id);
                        done = true;
                    }
                    if let Some(pid) = self.project.timeline.preset_links.get(&id).cloned() {
                        if ui.button("Edit Linked Preset (Sync All)").clicked() {
                            self.enter_preset_editor(&pid);
                            done = true;
                        }
                    }
                });
                let sel_count = self.tracks.multi.len();
                // Tighten to sound: trim a sound clip's ends in to where its sound starts and stops.
                if self.project.timeline.connected.iter().any(|c| c.id == id && self.project.media(c.media).is_some_and(|m| m.has_audio)) {
                    if ui.button("✂ Tighten to sound").on_hover_text("Trims the ends in to where the sound starts and stops (the waveform), leaving a little room at each end. Works on every selected sound clip").clicked() {
                        self.tightan(id);
                        done = true;
                    }
                    if ui.button("✂ Tighten & close up").on_hover_text("Takes the silence at the ends of the selected voice clips, and the gaps between them, out of the whole video: the gameplay above moves up with the voice, so everything stays lined up. Music stays whole and just ends with its section").clicked() {
                        self.tighten_close_up(id);
                        done = true;
                    }
                }
                // Several clips selected: pulling them together is one click away.
                if self.tracks.multi.len() > 1 && self.tracks.multi.contains(&id) {
                    if ui.button("\u{E680} Magnet together").on_hover_text("The selected clips slide back to meet each other on their rows, keeping their order: no gaps between them").clicked() {
                        let ids = self.tracks.multi.clone();
                        let mut n = 0;
                        self.edit("Magnet together", |t| {
                            n = t.magnet_together(&ids);
                            Ok(())
                        });
                        self.status = if n == 0 { "Already touching: no gaps between the selected clips.".into() } else { format!("Pulled {n} clip{} together. Undo puts them back.", if n == 1 { "" } else { "s" }) };
                        done = true;
                    }
                    if ui.button("🔗 Merge").on_hover_text("Pieces of one recording that touch become one clip again, with no cut in the middle. Clips from different recordings can't be one clip, so they are glued to move as one instead").clicked() {
                        let ids = self.tracks.multi.clone();
                        let mut result = (0, false);
                        self.edit("Merge", |t| {
                            result = t.merge(&ids);
                            if result.1 {
                                // What couldn't join moves as one block instead.
                                let left: Vec<u64> = ids.iter().copied().filter(|id| t.clips.iter().any(|c| c.id == *id) || t.connected.iter().any(|c| c.id == *id)).collect();
                                t.glue(&left);
                            }
                            Ok(())
                        });
                        let (n, glued) = result;
                        self.tracks.multi.retain(|id| self.project.timeline.clips.iter().any(|c| c.id == *id) || self.project.timeline.connected.iter().any(|c| c.id == *id));
                        self.status = match (n, glued) {
                            (0, _) => "Those aren't pieces of one recording, so they were glued to move as one instead.".into(),
                            (n, false) => format!("Merged {n} cut{} away: one clip again.", if n == 1 { "" } else { "s" }),
                            (n, true) => format!("Merged {n} cut{}; the clips from other recordings were glued to move as one.", if n == 1 { "" } else { "s" }),
                        };
                        done = true;
                    }
                    ui.separator();
                }
                ui.menu_button("Track & Link", |ui| {
                    ui.set_min_width(230.0);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    if let Some((from, video)) = self.connected_lane(id) {
                        if ui.add_enabled(lane_move(from, from + 1, video).is_some(), egui::Button::new("Move up a track")).clicked() {
                            self.step_track(id, true);
                            done = true;
                        }
                        if ui.add_enabled(lane_move(from, from - 1, video).is_some(), egui::Button::new("Move down a track")).clicked() {
                            self.step_track(id, false);
                            done = true;
                        }
                        ui.separator();
                    }
                    let linked = self.project.timeline.connected.iter().any(|c| c.id == id && c.linked);
                    let link = if linked { "Unlink from main track   Ctrl+Alt+L" } else { "Link to main track   Ctrl+Alt+L" };
                    if ui.button(link).on_hover_text("A linked clip is trimmed and split with its storyline anchor clip").clicked() {
                        if let Some(now) = self.project.timeline.connected.iter().find(|c| c.id == id).map(|c| c.linked) {
                            let what = if now { "Unlinked from its clip" } else { "Linked to its clip: it trims and splits with it now" };
                            self.edit(what, |t| t.set_linked(id, !now));
                        }
                        done = true;
                    }
                    done |= self.link_and_preset_menu(ui, id);
                    if sel_count > 1 {
                        ui.separator();
                        if ui
                            .button("Bake to one row")
                            .on_hover_text("Cuts the selected clips wherever one covers another, removes the hidden parts and puts what is left on one row.")
                            .clicked()
                        {
                            let ids = self.tracks.multi.clone();
                            match self.edit("Baked to one row", |t| t.bake_to_one_row(&ids)) {
                                Some((pieces, lane)) => {
                                    self.tracks.multi.clear();
                                    self.selected = None;
                                    let row = match retrocut_core::timeline::bg_row(lane) {
                                        Some(n) => format!("BG{n}"),
                                        None => format!("V{}", lane + 1),
                                    };
                                    self.status = format!("Baked into {pieces} clips on {row}.");
                                }
                                None => self.status = "Bake needs two or more clips selected on the rows above (pictures) or below (sound) the main track.".into(),
                            }
                            done = true;
                        }
                    }
                });
                let multi_audio = self.tracks.multi.contains(&id) && sel_count > 1;
                let can_detach_conn = self
                    .project
                    .timeline
                    .connected
                    .iter()
                    .find(|c| c.id == id)
                    .is_some_and(|c| c.lane > 0 && !c.sound.mute && self.project.media(c.media).is_some_and(|m| m.has_video && m.has_audio));
                let reattach = self.reattach_target_for(id);
                if has_audio || can_detach_conn || multi_audio || reattach.is_some() {
                    ui.menu_button("Audio & Voice", |ui| {
                        ui.set_min_width(230.0);
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        done |= self.caption_clip_menu(ui, id);
                        if can_detach_conn || multi_audio || reattach.is_some() {
                            ui.separator();
                        }
                        if can_detach_conn {
                            if ui.button("Unlink / Detach audio").on_hover_text("Separates this video's sound into an independent audio clip").clicked() {
                                self.detach_connected_audio(id, None, None);
                                done = true;
                            }
                        }
                        if can_detach_conn || multi_audio {
                            let label = if multi_audio {
                                format!("Delete audio only ({sel_count} selected)")
                            } else {
                                "Delete audio only (keep video)".to_string()
                            };
                            if ui.button(label).on_hover_text("Removes the audio from the selected video clip(s) while keeping the video").clicked() {
                                self.delete_audio_only(id);
                                done = true;
                            }
                        }
                        if let Some(parent_id) = reattach {
                            if ui.button("Re-attach audio to Main (A1)").on_hover_text("Moves this detached audio clip back onto Main audio (A1)").clicked() {
                                self.reattach_audio_to_main(id, parent_id);
                                done = true;
                            }
                        }
                    });
                }
            }
            MenuTarget::Title(id) => {
                let ids = self.tracks.multi.clone();
                let change = self.project.timeline.titles.iter()
                    .any(|title| ids.contains(&title.id) && !title.is_caption);
                if change && ui.button("Convert to Captions").clicked() {
                    self.edit("Converted titles to captions", |timeline| {
                        for title in &mut timeline.titles {
                            if ids.contains(&title.id) {
                                title.is_caption = true;
                            }
                        }
                        Ok(())
                    });
                    self.project.captions.show = true;
                    done = true;
                }
                if ui.button("Edit Text").clicked() {
                    self.select_title(id, true);
                    done = true;
                }
                if ui.button("Delete").clicked() {
                    self.delete_selected();
                    done = true;
                }
            }
            MenuTarget::Keyframe(id, at) => done = self.keyframe_menu(ui, id, at),
            MenuTarget::EffectKeyframe(id, index, at) => done = self.effect_keyframe_menu(ui,id,index,at),
            MenuTarget::Transition(id) => {
                if ui.add(crate::theme::menu_button("Remove   Del")).clicked() {
                    self.t.selected = Some(id);
                    self.delete_selected_transition();
                    done = true;
                }
            }
            MenuTarget::Empty(at) => {
                done |= self.fill_section_menu(ui, at);
                if ui.button("Add a marker here").on_hover_text("A marker is also a YouTube chapter").clicked() {
                    self.seek(at);
                    self.add_marker_at_playhead();
                    done = true;
                }
                ui.separator();
                if ui.button("Add a video track").clicked() {
                    self.add_track(true);
                    done = true;
                }
                if ui.button("Add a background track").on_hover_text("One more row under the main track for backgrounds or any clip").clicked() {
                    self.add_bg_track();
                }
                if ui.button("Add an audio track").clicked() {
                    self.add_track(false);
                    done = true;
                }
                if ui.add_enabled(!self.project.timeline.clips.is_empty(), egui::Button::new("Add FX layer"))
                    .on_disabled_hover_text("Put a clip on the timeline first")
                    .clicked()
                {
                    let id = self.add_fx_layer_media();
                    self.connect_media_at(id, at, 1);
                    done = true;
                }
            }
        }
        if done {
            self.tracks.menu = None;
            ui.close_menu();
        }
    }

    fn link_and_preset_menu(&mut self, ui: &mut egui::Ui, id: ClipId) -> bool {
        let mut done = false;
        let sel_count = self.tracks.multi.len();
        let in_link = !self.project.timeline.link_peers(id).is_empty()
            || self.project.timeline.connected.iter().any(|c| c.id == id && c.linked);
        if ui
            .add_enabled(sel_count >= 2, egui::Button::new(format!("🔗 Link / Glue Selected ({sel_count})   Ctrl+Alt+L")))
            .on_disabled_hover_text("Select 2 or more clips/titles (Box select or Shift+Click) to glue them together")
            .clicked()
        {
            let ids = self.tracks.multi.clone();
            self.edit("Linked selected clips", |t| {
                t.link_selection(&ids);
                Ok(())
            });
            self.status = format!("Linked {} items — moving any of them moves them together", ids.len());
            done = true;
        }
        if in_link && ui.button("Unlink / Unglue").clicked() {
            let mut ids = self.tracks.multi.clone();
            if !ids.contains(&id) {
                ids.push(id);
            }
            self.edit("Unlinked clips", |t| {
                t.unlink_selection(&ids);
                Ok(())
            });
            done = true;
        }
        done
    }
}

/// What the status bar says after "Delete this track", with `clips` the number
/// of clips that were on it and `removed_row` whether an empty extra row was
/// taken away instead.
fn delete_track_status(name: &str, clips: usize, removed_row: bool) -> String {
    match (clips, removed_row) {
        (0, true) => format!("Removed the empty track {name}."),
        (0, false) => format!("{name} has no clips, so there is nothing to delete."),
        (1, _) => format!("Deleted {name} and its 1 clip. Ctrl+Z brings it back."),
        (n, _) => format!("Deleted {name} and its {n} clips. Ctrl+Z brings them back."),
    }
}

fn delete_title_layer_status(name: &str, titles: usize, removed_row: bool) -> String {
    match (titles, removed_row) {
        (0, true) => format!("Removed the empty title layer {name}."),
        (0, false) => format!("{name} has no titles, so there is nothing to delete."),
        (1, _) => format!("Deleted {name} and its 1 title. Ctrl+Z brings it back."),
        (n, _) => format!("Deleted {name} and its {n} titles. Ctrl+Z brings them back."),
    }
}

/// The row backgrounds behind the clips. The storyline's picture row is a
/// little lighter so the main track stands out; sub-layer rows are shorter
/// and darker, so they read as part of the track above them.
pub fn paint_rows(p: &egui::Painter, layout: Layout, top: f32, x0: f32, x1: f32) {
    let edge = Stroke::new(1.0_f32, Color32::from_rgb(38, 38, 43));
    let mut y = top;
    let sub_h = layout.sub_height();
    for row in 0..layout.rows() {
        let Some(track) = layout.track(row) else { continue };
        let th = layout.track_height(track);
        let fill = match track {
            Track::V1 => Color32::from_rgb(25, 25, 29),
            Track::Connected(l) if l < 0 => Color32::from_rgb(19, 19, 22),
            _ => Color32::from_rgb(21, 21, 24),
        };
        let r = Rect::from_min_max(Pos2::new(x0, y), Pos2::new(x1, y + th));
        p.rect_filled(r, 0.0, fill);
        p.line_segment([r.left_top(), r.right_top()], edge);
        y += th;
        for _ in 0..layout.subs(track) {
            let r = Rect::from_min_max(Pos2::new(x0, y), Pos2::new(x1, y + sub_h));
            p.rect_filled(r, 0.0, SUB_FILL);
            p.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0_f32, Color32::from_rgb(28, 28, 32)));
            y += sub_h;
        }
    }
    p.line_segment([Pos2::new(x0, y), Pos2::new(x1, y)], edge);
}

/// The background of a sub-layer row, darker than any track.
pub const SUB_FILL: Color32 = Color32::from_rgb(15, 15, 18);

// ---- snapping and zoom ----------------------------------------------------

/// How close, on screen, a dragged edge has to come to a point to snap to it.
pub const SNAP_PX: f32 = 5.0;
/// However far out the timeline is zoomed, a snap never moves something
/// more than this (zoomed out, a few pixels can be seconds).
pub const SNAP_MAX_SECS: f64 = 0.5;

/// The point in `candidates` nearest to `t` (all in seconds), if one is
/// within `tolerance_px` on screen at this zoom. Measuring in pixels keeps
/// the pull feeling the same however far the timeline is zoomed.
pub fn snap(t: f64, candidates: &[f64], pixels_per_second: f32, tolerance_px: f32) -> Option<f64> {
    if pixels_per_second <= 0.0 {
        return None;
    }
    let reach = ((tolerance_px / pixels_per_second) as f64).min(SNAP_MAX_SECS);
    candidates
        .iter()
        .copied()
        .filter(|c| (c - t).abs() <= reach)
        .min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()))
}

/// Snaps a clip `len` long starting at `start` by whichever of its ends is
/// nearer a point. Returns the new start and the point it lined up with.
/// A clip is never pulled to start before zero.
pub fn snap_span(start: f64, len: f64, candidates: &[f64], pixels_per_second: f32, tolerance_px: f32) -> Option<(f64, f64)> {
    let by_start = snap(start, candidates, pixels_per_second, tolerance_px).map(|p| (p, p));
    let by_end = snap(start + len, candidates, pixels_per_second, tolerance_px).map(|p| (p - len, p)).filter(|(s, _)| *s >= 0.0);
    match (by_start, by_end) {
        (Some(a), Some(b)) => Some(if (a.0 - start).abs() <= (b.0 - start).abs() { a } else { b }),
        (a, b) => a.or(b),
    }
}

/// Every point worth snapping to, in seconds: the playhead (when given),
/// the start and end of every clip on every track, markers, and the start
/// and end of every title. `skip` leaves out the clip being dragged, so it
/// doesn't stick to where it already is.
pub fn snap_points(tl: &Timeline, playhead: Option<Time>, skip: Option<ClipId>) -> Vec<f64> {
    snap_points_skipping(tl, playhead, skip.as_slice())
}

/// `snap_points` leaving out every clip in `skip` (all the clips being
/// dragged together).
pub fn snap_points_skipping(tl: &Timeline, playhead: Option<Time>, skip: &[ClipId]) -> Vec<f64> {
    let mut out: Vec<f64> = playhead.map(|t| t.secs()).into_iter().collect();
    for s in tl.spans().into_iter().filter(|s| !skip.contains(&s.id)) {
        out.extend([s.start.secs(), s.end.secs()]);
    }
    for c in tl.connected.iter().filter(|c| !skip.contains(&c.id)) {
        if let Some(start) = tl.connected_start(c) {
            out.extend([start.secs(), (start + c.duration).secs()]);
        }
    }
    out.extend(tl.markers.iter().map(|m| m.at.secs()));
    for t in &tl.titles {
        if let Some(start) = tl.title_start(t) {
            out.extend([start.secs(), (start + t.duration).secs()]);
        }
    }
    out
}

impl crate::App {
    /// Tighten to sound on `id`, or on every selected sound clip when `id` is one of them.
    pub(crate) fn tightan(&mut self, id: ClipId) {
        const PAD: f64 = 0.15;
        let ids: Vec<ClipId> = if self.tracks.multi.contains(&id) { self.tracks.multi.clone() } else { vec![id] };
        let rate = retrocut_media::thumbs::WAVE_RATE as f64;
        // (clip, trim at the start, trim at the end) in seconds.
        let mut plan: Vec<(ClipId, f64, f64)> = Vec::new();
        let mut waiting = false;
        for c in self.project.timeline.connected.iter().filter(|c| ids.contains(&c.id)) {
            let Some(peaks) = self.waves.get(&c.media) else {
                waiting |= self.project.media(c.media).is_some_and(|m| m.has_audio);
                continue;
            };
            let (from, to) = (c.source_in.secs(), (c.source_in + c.duration).secs());
            if let Some((a, b)) = retrocut_core::timeline::sound_span(peaks, rate, from, to, PAD) {
                if a - from > 0.01 || to - b > 0.01 {
                    plan.push((c.id, a - from, b - to));
                }
            }
        }
        if plan.is_empty() {
            self.status = if waiting { "Still reading that clip's sound; try Tighten again in a moment.".into() } else { "Already tight: the sound fills the clip.".into() };
            return;
        }
        let n = plan.len();
        self.edit("Tighten to sound", |t| {
            for &(cid, start, end) in &plan {
                if let Some(c) = t.connected.iter().find(|c| c.id == cid) {
                    let keep = c.source_in + c.duration;
                    if end < 0.0 {
                        t.trim_connected_end(cid, Time::from_secs(end), keep)?;
                    }
                }
                if start > 0.0 {
                    t.trim_connected_start(cid, Time::from_secs(start))?;
                }
            }
            Ok(())
        });
        self.status = format!("Tightened {n} clip{} to the sound, with a little room at each end.", if n == 1 { "" } else { "s" });
    }
}

impl crate::App {
    /// Tighten & close up on `id`, or on every selected sound clip when `id`
    /// is one of them: the silence at their ends and the gaps between them
    /// come out of the whole video.
    pub(crate) fn tighten_close_up(&mut self, id: ClipId) {
        const PAD: f64 = 0.15;
        let ids: Vec<ClipId> = if self.tracks.multi.contains(&id) { self.tracks.multi.clone() } else { vec![id] };
        let rate = retrocut_media::thumbs::WAVE_RATE as f64;
        let tl = &self.project.timeline;
        // The voice clips, in order on the timeline: (lane, start, end, sound start, sound end).
        let mut voice: Vec<(i32, f64, f64, f64, f64)> = Vec::new();
        for c in tl.connected.iter().filter(|c| ids.contains(&c.id) && retrocut_core::timeline::lane_is_sound(c.lane)) {
            let Some(start) = tl.connected_start(c) else { continue };
            let Some(peaks) = self.waves.get(&c.media) else {
                self.status = "Still reading that clip's sound; try again in a moment.".into();
                return;
            };
            let (from, to) = (c.source_in.secs(), (c.source_in + c.duration).secs());
            let (s, e) = (start.secs(), (start + c.duration).secs());
            let (a, b) = retrocut_core::timeline::sound_span(peaks, rate, from, to, PAD).unwrap_or((from, to));
            voice.push((c.lane, s, e, s + (a - from), e - (to - b)));
        }
        if voice.is_empty() {
            self.status = "Pick the voice clips to tighten (right-click one of them).".into();
            return;
        }
        voice.sort_by(|x, y| x.1.total_cmp(&y.1));
        let lanes: Vec<i32> = voice.iter().map(|v| v.0).collect();
        // The stretches to take out: before each clip's sound, after it, and
        // the gap up to the next selected clip.
        let mut ranges: Vec<(f64, f64)> = Vec::new();
        for (i, v) in voice.iter().enumerate() {
            ranges.push((v.1, v.3));
            let next = voice.get(i + 1).map_or(v.2, |n| n.1.max(v.2));
            ranges.push((v.4, next));
        }
        // Touching stretches become one; tiny ones are left.
        ranges.retain(|r| r.1 - r.0 > 0.02);
        ranges.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut merged: Vec<(f64, f64)> = Vec::new();
        for r in ranges {
            match merged.last_mut() {
                Some(m) if r.0 <= m.1 + 0.001 => m.1 = m.1.max(r.1),
                _ => merged.push(r),
            }
        }
        if merged.is_empty() {
            self.status = "Already tight: no silence to take out.".into();
            return;
        }
        let saved: f64 = merged.iter().map(|r| r.1 - r.0).sum();
        let n = merged.len();
        self.edit("Tighten & close up", |t| {
            // Last first, so the earlier ones stay where they are.
            for &(a, b) in merged.iter().rev() {
                t.close_up(Time::from_secs(a), Time::from_secs(b), |c| {
                    lanes.contains(&c.lane) || c.linked || !retrocut_core::timeline::lane_is_sound(c.lane)
                })?;
            }
            Ok(())
        });
        self.status = format!("Tightened and closed up {n} gap{} ({saved:.1} s shorter). The gameplay moved with the voice. Undo puts it back.", if n == 1 { "" } else { "s" });
    }
}

/// What a snap point at `at` seconds is, for the label on the guide line.
pub fn snap_kind(tl: &Timeline, playhead: Time, at: f64) -> &'static str {
    let near = |t: Time| (t.secs() - at).abs() < 1e-3;
    if near(playhead) {
        return "Playhead";
    }
    if tl.markers.iter().any(|m| near(m.at)) {
        return "Marker";
    }
    if tl.spans().iter().any(|s| near(s.start) || near(s.end)) {
        return "Clip edge";
    }
    if tl.connected.iter().any(|c| tl.connected_start(c).is_some_and(|t| near(t) || near(t + c.duration))) {
        return "Clip edge";
    }
    if tl.titles.iter().any(|t| tl.title_start(t).is_some_and(|s| near(s) || near(s + t.duration))) {
        return "Title edge";
    }
    "Snap"
}

/// The sideways scroll that keeps the point `anchor_px` from the left of
/// the view in the same place on screen when zooming from `old_pps` to
/// `new_pps` pixels per second. `offset` is the scroll before zooming.
pub fn zoom_offset(offset: f32, anchor_px: f32, old_pps: f32, new_pps: f32) -> f32 {
    if old_pps <= 0.0 {
        return offset.max(0.0);
    }
    ((offset + anchor_px) / old_pps * new_pps - anchor_px).max(0.0)
}

// ---- clip labels ---------------------------------------------------------------

/// A clip's name as the timeline shows it: the file name without its
/// extension, a leading date, a trailing take number (_3, 01) or the
/// "Music Extended" kind of tail; for a video shot, where in the file it
/// comes from ("Metroid Dread · 4:12"). The full name is in the Inspector.
pub fn clip_label(name: &str, from: Option<Time>) -> String {
    let mut s = name.to_string();
    if let Some((stem, ext)) = s.rsplit_once('.') {
        if (2..=4).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()) {
            s = stem.to_string();
        }
    }
    // "2023-11-13 Super Mario Odyssey 01" -> "Super Mario Odyssey 01"
    let bytes: Vec<char> = s.chars().collect();
    if bytes.len() > 11 && bytes[..10].iter().enumerate().all(|(i, c)| if i == 4 || i == 7 { *c == '-' } else { c.is_ascii_digit() }) && bytes[10] == ' ' {
        s = bytes[11..].iter().collect();
    }
    for tail in [" Music Extended", " (Extended)", " [Extended]", " Extended", " OST", " Soundtrack"] {
        if let Some(i) = s.find(tail) {
            s = format!("{}{}", &s[..i], &s[i + tail.len()..]);
        }
    }
    // A take number at the end: "Metroid Dread_3", "Smash Ultimate 01".
    let trimmed = s.trim_end_matches(|c: char| c.is_ascii_digit());
    // A lone digit after a space is part of the name ("Pikmin 4", "Mario Kart 8").
    let digits = s.len() - trimmed.len();
    if digits > 0 && (trimmed.ends_with('_') || (trimmed.ends_with(' ') && digits >= 2)) && trimmed.trim_end_matches(['_', ' ']).len() >= 3 {
        s = trimmed.trim_end_matches(['_', ' ']).to_string();
    }
    let s = s.trim().trim_end_matches(['-', ' ']).to_string();
    match from {
        Some(t) => {
            let secs = t.secs().max(0.0) as u64;
            let at = if secs >= 3600 { format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60) } else { format!("{}:{:02}", secs / 60, secs % 60) };
            format!("{s} · {at}")
        }
        None => s,
    }
}

#[cfg(test)]
mod clip_label_tests {
    use super::*;

    #[test]
    fn labels_read_like_the_game_and_the_moment() {
        let t = Time::from_secs;
        assert_eq!(clip_label("Metroid Dread_3.mp4", Some(t(252.4))), "Metroid Dread · 4:12");
        assert_eq!(clip_label("2023-11-13 Super Smash Bros Ultimate 01.mp4", Some(t(75.0))), "Super Smash Bros Ultimate · 1:15");
        assert_eq!(clip_label("Playing SMB Wonder LIVE.mp4", Some(t(3725.0))), "Playing SMB Wonder LIVE · 1:02:05");
        assert_eq!(clip_label("Burenia - Metroid Dread Music Extended.mp3", None), "Burenia - Metroid Dread");
        assert_eq!(clip_label("Pikmin 4 OST - Dandori Practice Theme.mp3", None), "Pikmin 4 - Dandori Practice Theme");
        assert_eq!(clip_label("Pikmin 4", None), "Pikmin 4");
        assert_eq!(clip_label("Mario Kart 8 Deluxe_2.mp4", Some(t(5.0))), "Mario Kart 8 Deluxe · 0:05");
        assert_eq!(clip_label("Card #10 Metroid Dread", None), "Card #10 Metroid Dread");
    }
}

// ---- 4:3 game shot -----------------------------------------------------------

/// What `apply_game_43` needs, worked out (border found) before the edit.
pub(crate) struct Game43 {
    media: retrocut_core::MediaId,
    name: String,
    source_in: Time,
    duration: Time,
    anchor: ClipId,
    offset: Time,
    lane: i32,
    crop: [f32; 4],
    fill: f32,
}

/// Look at a clip for the 4:3 game treatment: its black border (plus a few
/// pixels, so no edge line shows) and how much to zoom to fill the height.
pub(crate) fn game_43_job(project: &retrocut_core::Project, id: ClipId) -> Option<Game43> {
    let tl = &project.timeline;
    let (media, name, source_in, duration, anchor, offset, lane) = if let Some(c) = tl.clips.iter().find(|c| c.id == id) {
        (c.media, c.name.clone(), c.source_in, c.duration, id, Time::ZERO, 1)
    } else {
        let c = tl.connected.iter().find(|c| c.id == id)?;
        (c.media, c.name.clone(), c.source_in, c.duration, c.anchor, c.offset, c.lane + 1)
    };
    let m = project.media(media)?;
    let mut crop = retrocut_media::detect_borders(&m.path, source_in.secs(), duration.secs().min(4.0), (m.width, m.height)).unwrap_or([0.0; 4]);
    let (px_w, px_h) = (6.0 / m.width.max(1) as f32, 6.0 / m.height.max(1) as f32);
    crop = [crop[0] + px_w, crop[1] + px_h, crop[2] + px_w, crop[3] + px_h];
    let fill = 1.0 / (1.0 - crop[1] - crop[3]).max(0.3);
    Some(Game43 { media, name, source_in, duration, anchor, offset, lane, crop, fill })
}

/// An old console's 4:3 picture captured stretched to 16:9: the clip itself
/// becomes the blurred, zoomed background, and a copy on the row above shows
/// the picture cropped and squeezed back to 4:3, filling the height.
/// Returns the copy's id.
pub(crate) fn apply_game_43(t: &mut retrocut_core::Timeline, id: ClipId, j: &Game43) -> Result<ClipId, retrocut_core::EditError> {
    let copy = t.connect(j.anchor, j.offset, j.media, &j.name, j.source_in, j.duration, j.lane)?;
    let (grade, effects) = match (t.clips.iter().find(|c| c.id == id), t.connected.iter().find(|c| c.id == id)) {
        (Some(c), _) => (c.grade.clone(), c.effects.clone()),
        (_, Some(c)) => (c.grade.clone(), c.effects.clone()),
        _ => return Err(retrocut_core::EditError::NoSuchClip(id)),
    };
    if let Some(c) = t.connected.iter_mut().find(|c| c.id == copy) {
        c.grade = grade;
        c.effects = effects;
        c.sound.mute = true;
        c.motion.base.crop = j.crop;
        c.motion.base.scale = 0.75 * j.fill;
        c.motion.base.stretch = 1.0 / 0.75;
    }
    let blur = || retrocut_core::Effect { kind: "blur".into(), amount: 0.9, on: true, ..Default::default() };
    if let Some(c) = t.clips.iter_mut().find(|c| c.id == id) {
        c.effects.push(blur());
        c.motion.base.crop = j.crop;
        c.motion.base.scale = j.fill * 1.35;
    } else if let Some(c) = t.connected.iter_mut().find(|c| c.id == id) {
        c.effects.push(blur());
        c.motion.base.crop = j.crop;
        c.motion.base.scale = j.fill * 1.35;
    }
    Ok(copy)
}

// ---- media pool groups ------------------------------------------------------

/// The groups the media pool sorts its tiles into, in the order shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PoolGroup {
    Videos,
    Pictures,
    Sound,
    Backgrounds,
}

impl PoolGroup {
    pub const ALL: [PoolGroup; 4] = [PoolGroup::Videos, PoolGroup::Pictures, PoolGroup::Sound, PoolGroup::Backgrounds];

    pub fn label(self) -> &'static str {
        match self {
            PoolGroup::Videos => "Videos",
            PoolGroup::Pictures => "Pictures",
            PoolGroup::Sound => "Sound",
            PoolGroup::Backgrounds => "Backgrounds",
        }
    }
}

/// Which group a media file goes under. Generated backgrounds (their path
/// starts with `antoncut-bg:`) get their own group whatever they look like.
pub fn pool_group(still: bool, has_video: bool, path: &Path) -> PoolGroup {
    if path.to_string_lossy().starts_with("antoncut-bg:") || retrocut_core::effects::is_layer(path) {
        PoolGroup::Backgrounds
    } else if still {
        PoolGroup::Pictures
    } else if has_video {
        PoolGroup::Videos
    } else {
        PoolGroup::Sound
    }
}

/// The automatic media pool folder for a file the user hasn't put in one:
/// videos go by the folder they are in on disk (a footage library sorted
/// by game gives "Metroid Dread", "Super Mario Odyssey"...), unless that is
/// a date or a catch-all like "Downloads"; everything else by kind.
/// Returns (sort rank, name): rank keeps game folders before the rest.
pub fn auto_folder(group: PoolGroup, path: &Path) -> (u8, String) {
    match group {
        PoolGroup::Videos => {
            let parent = path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let generic = ["videos", "downloads", "desktop", "documents", "outputs", "captures", "recordings", "footage", "temp", "tmp"];
            let lower = parent.to_lowercase();
            let date_like = !parent.is_empty() && parent.chars().all(|c| c.is_ascii_digit() || "-_ .".contains(c));
            if parent.is_empty() || date_like || generic.contains(&lower.as_str()) || lower.starts_with('_') {
                (2, "Videos".into())
            } else {
                (1, parent)
            }
        }
        PoolGroup::Pictures => (3, "Pictures".into()),
        PoolGroup::Sound => (4, "Sound".into()),
        PoolGroup::Backgrounds => (5, "Backgrounds".into()),
    }
}

/// Add a default Drop shadow to a storyline clip if it doesn't already have one.
fn ensure_drop_shadow(t: &mut retrocut_core::Timeline, id: ClipId) {
    if let Some(clip) = t.clips.iter_mut().find(|c| c.id == id) {
        if !clip.effects.iter().any(|e| e.kind == "shadow") {
            clip.effects.push(retrocut_core::effects::Effect::new("shadow"));
        }
    }
}

#[cfg(test)]
mod pool_folder_tests {
    use super::*;

    #[test]
    fn videos_go_by_their_game_folder_unless_it_is_generic() {
        let f = |p: &str| auto_folder(PoolGroup::Videos, Path::new(p)).1;
        assert_eq!(f("E:/01 Footage Library/Nintendo Switch/Metroid Dread/Metroid Dread_3.mp4"), "Metroid Dread");
        assert_eq!(f("E:/01 Footage Library/_By Date/_ORGANIZE_VIDEOS_BY_DATE/2023-10-15/Playing SMB Wonder LIVE.mp4"), "Videos");
        assert_eq!(f("C:/Users/Anthony/Downloads/clip.mp4"), "Videos");
        assert_eq!(f("clip.mp4"), "Videos");
        assert_eq!(auto_folder(PoolGroup::Sound, Path::new("E:/Music/song.mp3")).1, "Sound");
        // Game folders sort before the catch-alls.
        assert!(auto_folder(PoolGroup::Videos, Path::new("E:/x/Pikmin 4/a.mp4")).0 < auto_folder(PoolGroup::Sound, Path::new("a.mp3")).0);
    }
}

#[cfg(test)]
mod snap_tests {
    use super::*;

    fn near(points: &[f64], want: f64) -> bool {
        points.iter().any(|p| (p - want).abs() < 1e-6)
    }

    #[test]
    fn snaps_to_the_nearest_point_within_eight_pixels() {
        // At 100 px a second, 8 px is 0.08 s.
        assert_eq!(snap(1.05, &[1.0, 2.0], 100.0, 8.0), Some(1.0));
        assert_eq!(snap(1.95, &[1.0, 2.0], 100.0, 8.0), Some(2.0));
        // Two in reach: the closer one wins.
        assert_eq!(snap(1.04, &[1.0, 1.07], 100.0, 8.0), Some(1.07));
    }

    #[test]
    fn does_not_snap_when_every_point_is_too_far_on_screen() {
        assert_eq!(snap(1.1, &[1.0], 100.0, 8.0), None);
        assert_eq!(snap(1.0, &[], 100.0, 8.0), None);
        assert_eq!(snap(1.0, &[1.0], 0.0, 8.0), None);
    }

    #[test]
    fn zoomed_out_a_snap_never_reaches_more_than_half_a_second() {
        // At 4 px a second, 8 px would be two whole seconds: capped at 0.5 s.
        assert_eq!(snap(3.5, &[2.0], 4.0, 8.0), None);
        assert_eq!(snap(2.4, &[2.0], 4.0, 8.0), Some(2.0));
        // Zoomed in, the pixels are what count.
        assert_eq!(snap(2.05, &[2.0], 100.0, 8.0), Some(2.0));
        assert_eq!(snap(2.2, &[2.0], 100.0, 8.0), None);
    }

    #[test]
    fn a_moved_clip_snaps_by_whichever_end_is_closer() {
        // Its end (5.02) is 0.02 s from 5.0; its start 0.05 s from 1.0.
        let (start, point) = snap_span(1.05, 3.97, &[1.0, 5.0], 100.0, 8.0).unwrap();
        assert!((start - 1.03).abs() < 1e-9);
        assert_eq!(point, 5.0);
        // Only the start is near something.
        assert_eq!(snap_span(1.05, 2.0, &[1.0], 100.0, 8.0), Some((1.0, 1.0)));
        assert_eq!(snap_span(9.0, 2.0, &[1.0], 100.0, 8.0), None);
    }

    #[test]
    fn a_clip_is_never_snapped_to_start_before_zero() {
        // Its end is near 1.98, but lining that up would start it at -0.02.
        assert_eq!(snap_span(0.04, 2.0, &[1.98], 100.0, 8.0), None);
        assert_eq!(snap_span(0.3, 2.0, &[2.25], 100.0, 8.0), Some((0.25, 2.25)));
    }

    #[test]
    fn snap_points_cover_clips_markers_and_the_playhead_but_not_the_dragged_clip() {
        let mut tl = Timeline::default();
        tl.append(1, "a", Time::ZERO, Time::from_secs(2.0), Time::from_secs(10.0)).unwrap();
        let b = tl.append(1, "b", Time::ZERO, Time::from_secs(3.0), Time::from_secs(10.0)).unwrap();
        tl.add_marker(Time::from_secs(4.5), "", 0);
        let all = snap_points(&tl, Some(Time::from_secs(1.25)), None);
        for want in [1.25, 0.0, 2.0, 5.0, 4.5] {
            assert!(near(&all, want), "missing {want}");
        }
        let without_b = snap_points(&tl, None, Some(b));
        assert!(!near(&without_b, 5.0));
        assert!(near(&without_b, 2.0));
        assert!(!near(&without_b, 1.25));
    }

    #[test]
    fn zooming_keeps_the_anchor_point_still_on_screen() {
        // A point 200 px into a view scrolled 100 px is at 300 px = 3 s at 100 px/s.
        // At 200 px/s it is at 600 px, so the view must scroll to 400 px.
        assert_eq!(zoom_offset(100.0, 200.0, 100.0, 200.0), 400.0);
        // Zooming out near the start can't scroll before the beginning.
        assert_eq!(zoom_offset(0.0, 50.0, 100.0, 10.0), 0.0);
    }

    #[test]
    fn media_goes_under_videos_pictures_sound_or_backgrounds() {
        assert_eq!(pool_group(false, true, Path::new("C:/a.mp4")), PoolGroup::Videos);
        assert_eq!(pool_group(true, true, Path::new("C:/a.png")), PoolGroup::Pictures);
        assert_eq!(pool_group(false, false, Path::new("C:/a.wav")), PoolGroup::Sound);
        assert_eq!(pool_group(false, true, Path::new("antoncut-bg:waves")), PoolGroup::Backgrounds);
    }
}

#[cfg(test)]
mod drop_tests {
    use super::*;

    const PICTURE: Dropped = Dropped { has_video: true, is_background: false };
    const SOUND: Dropped = Dropped { has_video: false, is_background: false };
    const BACKGROUND: Dropped = Dropped { has_video: true, is_background: true };

    #[test]
    fn a_picture_on_a_gap_fills_it_and_nothing_else_does() {
        assert_eq!(media_drop(Some(Track::V1), false, true, MainDrop::Cover(1), PICTURE), MediaDrop::FillGap);
        assert_eq!(media_drop(Some(Track::V1), false, true, MainDrop::Insert, PICTURE), MediaDrop::FillGap);
        // Sound has no picture to put in the gap.
        assert_eq!(media_drop(Some(Track::V1), false, true, MainDrop::Insert, SOUND), MediaDrop::Insert);
        // The gap only counts when the pointer is on the main track itself.
        assert_eq!(media_drop(Some(Track::Connected(2)), false, true, MainDrop::Insert, PICTURE), MediaDrop::Connect { lane: 2, snap: true });
    }

    #[test]
    fn away_from_a_cut_a_drop_on_the_main_track_never_cuts_what_is_there() {
        // Over the middle of a clip: lay it on top, on the free lane.
        assert_eq!(media_drop(Some(Track::V1), false, false, MainDrop::Cover(3), PICTURE), MediaDrop::Cover(3));
        // The title strip above the main track behaves like the main track.
        assert_eq!(media_drop(None, true, false, MainDrop::Cover(1), PICTURE), MediaDrop::Cover(1));
        // A background goes underneath instead, from either place.
        assert_eq!(media_drop(Some(Track::V1), false, false, MainDrop::Cover(1), BACKGROUND), MediaDrop::Background);
        assert_eq!(media_drop(None, true, false, MainDrop::Cover(1), BACKGROUND), MediaDrop::Background);
        // Near a cut the main track takes it in between clips.
        assert_eq!(media_drop(Some(Track::V1), false, false, MainDrop::Insert, PICTURE), MediaDrop::Insert);
    }

    #[test]
    fn a_drop_on_another_row_lands_on_the_side_it_belongs() {
        // A picture stays above the main track, sound below, whatever row was hit.
        assert_eq!(media_drop(Some(Track::Connected(2)), false, false, MainDrop::Insert, PICTURE), MediaDrop::Connect { lane: 2, snap: true });
        assert_eq!(media_drop(Some(Track::Connected(-2)), false, false, MainDrop::Insert, PICTURE), MediaDrop::Connect { lane: 1, snap: true });
        assert_eq!(media_drop(Some(Track::Connected(2)), false, false, MainDrop::Insert, SOUND), MediaDrop::Connect { lane: -1, snap: true });
        assert_eq!(media_drop(Some(Track::Connected(-3)), false, false, MainDrop::Insert, SOUND), MediaDrop::Connect { lane: -3, snap: true });
        // A BG row takes a picture; sound dropped there goes under as sound.
        assert_eq!(media_drop(Some(Track::Bg(2)), false, false, MainDrop::Insert, BACKGROUND), MediaDrop::Connect { lane: retrocut_core::timeline::bg_lane(2), snap: true });
        assert_eq!(media_drop(Some(Track::Bg(1)), false, false, MainDrop::Insert, SOUND), MediaDrop::Connect { lane: -1, snap: true });
        // Being over a clip on the main track does not turn a drop on another row into a cover.
        assert_eq!(media_drop(Some(Track::Connected(1)), false, false, MainDrop::Cover(2), PICTURE), MediaDrop::Connect { lane: 1, snap: true });
    }

    #[test]
    fn sound_on_the_main_sound_row_goes_underneath() {
        assert_eq!(media_drop(Some(Track::A1), false, false, MainDrop::Insert, SOUND), MediaDrop::Connect { lane: -1, snap: false });
        // Footage dropped there still joins the main track.
        assert_eq!(media_drop(Some(Track::A1), false, false, MainDrop::Insert, PICTURE), MediaDrop::Insert);
        // Off the rows altogether, and on a title lane: the main track.
        assert_eq!(media_drop(None, false, false, MainDrop::Insert, PICTURE), MediaDrop::Insert);
        assert_eq!(media_drop(Some(Track::Title(1)), false, false, MainDrop::Insert, SOUND), MediaDrop::Insert);
    }

    #[test]
    fn the_insert_margin_makes_cuts_easy_to_hit_and_leaves_the_middle_for_stacking() {
        // A quarter of the clip, measured in seconds at this zoom...
        assert!((insert_margin(8.0, 20.0) - 2.0).abs() < 1e-9);
        // ...but never under 24 pixels (a short clip still has insert spots)...
        assert!((insert_margin(1.0, 20.0) - 24.0 / 20.0).abs() < 1e-9);
        // ...and never over 90 pixels (a long clip is mostly for stacking).
        assert!((insert_margin(600.0, 20.0) - 90.0 / 20.0).abs() < 1e-9);
    }

    #[test]
    fn a_picture_dropped_on_a_clip_covers_it_and_keeps_its_sound() {
        // Picture (no sound) onto gameplay: lay it over; the gameplay keeps playing.
        assert_eq!(main_drop(true, false, Some(true), 1), MainDrop::Cover(1));
        // Onto a voiceover on the main track: cover it too.
        assert_eq!(main_drop(true, false, Some(false), 2), MainDrop::Cover(2));
        assert_eq!(main_drop(true, true, Some(false), 1), MainDrop::Cover(1));
        // Footage with its own sound still slides in between clips.
        assert_eq!(main_drop(true, true, Some(true), 1), MainDrop::Insert);
        // Past the end, or onto an empty timeline: added to the main track.
        assert_eq!(main_drop(true, false, None, 1), MainDrop::Insert);
        // A sound file dropped on the main track is not laid over a picture.
        assert_eq!(main_drop(false, true, Some(true), 1), MainDrop::Insert);
    }

    #[test]
    fn the_sound_of_a_clip_above_sits_on_the_matching_row_below() {
        // V2's sound on A2, V3's on A3.
        assert_eq!(sound_rows(&[(7, 1, 0.0, 4.0), (8, 2, 0.0, 4.0)], &[]), vec![(7, -1), (8, -2)]);
        // A2 already has a voiceover then: the next row down.
        assert_eq!(sound_rows(&[(7, 1, 2.0, 4.0)], &[(-1, 0.0, 3.0)]), vec![(7, -2)]);
        // ...but not when they don't overlap in time.
        assert_eq!(sound_rows(&[(7, 1, 5.0, 6.0)], &[(-1, 0.0, 3.0)]), vec![(7, -1)]);
        // Two pictures on V2 at once: the second sound goes one row lower.
        assert_eq!(sound_rows(&[(7, 1, 0.0, 4.0), (9, 1, 1.0, 2.0)], &[]), vec![(7, -1), (9, -2)]);
    }

    #[test]
    fn a_covering_clip_goes_on_the_lowest_free_track() {
        assert_eq!(free_lane(&[], 2.0, 4.0), 1);
        // V2 is busy there, so V3.
        assert_eq!(free_lane(&[(1, 1.0, 3.0)], 2.0, 4.0), 2);
        // V2 is busy, but not at that time.
        assert_eq!(free_lane(&[(1, 0.0, 2.0)], 2.0, 4.0), 1);
        assert_eq!(free_lane(&[(1, 0.0, 9.0), (2, 3.0, 5.0)], 2.0, 4.0), 3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(l: Layout) -> Vec<String> {
        (0..l.rows()).filter_map(|r| l.track(r)).map(Track::short_name).collect()
    }

    #[test]
    fn only_v2_and_a2_in_use_shows_them_plus_one_empty_row_each_side() {
        let l = layout([1, -1], 0, 0);
        assert_eq!((l.above, l.below), (2, 2));
        assert_eq!(order(l), ["V3", "V2", "V1", "A1", "A2", "A3"]);
    }

    #[test]
    fn an_empty_timeline_still_shows_v2_and_a2_and_the_spare_rows() {
        assert_eq!((layout([], 0, 0).above, layout([], 0, 0).below), (2, 2));
    }

    #[test]
    fn rows_grow_to_the_outermost_lane_in_use() {
        let l = layout([1, 3, -2], 0, 0);
        assert_eq!((l.above, l.below), (4, 3));
        assert_eq!(order(l), ["V5", "V4", "V3", "V2", "V1", "A1", "A2", "A3", "A4"]);
    }

    #[test]
    fn extra_rows_add_up_but_stop_at_the_cap() {
        assert_eq!((layout([], 2, 1).above, layout([], 2, 1).below), (4, 3));
        assert_eq!((layout([], 50, 50).above, layout([], 50, 50).below), (CAP, CAP));
    }

    #[test]
    fn a_clip_past_the_cap_still_gets_its_row() {
        assert_eq!(layout([12], 0, 0).above, 12);
    }

    #[test]
    fn row_of_and_track_are_inverses() {
        let l = layout([2, -3], 1, 0);
        for row in 0..l.rows() {
            let t = l.track(row).unwrap();
            assert_eq!(l.row_of(t), Some(row));
        }
        assert_eq!(l.track(l.rows()), None);
        assert_eq!(l.row_of(Track::Connected(l.above + 1)), None);
        assert_eq!(l.row_of(Track::Connected(0)), None);
    }

    #[test]
    fn row_at_finds_the_row_under_the_pointer() {
        let l = layout([1, -1], 0, 0);
        // All 6 rows (V3, V2, V1, A1, A2, A3) are 40 px each.
        assert_eq!(l.row_at(-1.0), None);
        assert_eq!(l.row_at(0.0), Some(0));
        assert_eq!(l.row_at(39.9), Some(0));
        assert_eq!(l.row_at(40.0), Some(1));
        assert_eq!(l.row_at(80.0 + 39.0), Some(2));
        assert_eq!(l.row_at(80.0 + 40.0), Some(3));
        assert_eq!(l.row_at(l.height() - 0.1), Some(l.rows() - 1));
        assert_eq!(l.row_at(l.height()), None);
        assert_eq!(l.height(), 40.0 * 6.0);
    }

    #[test]
    fn span_puts_each_track_below_the_one_above_it() {
        let l = layout([1, -1], 0, 0);
        assert_eq!(l.span(Track::Connected(2), 100.0), Some((100.0, 40.0)));
        assert_eq!(l.span(Track::V1, 100.0), Some((180.0, 40.0)));
        assert_eq!(l.span(Track::A1, 100.0), Some((220.0, 40.0)));
        assert_eq!(l.span(Track::Connected(-2), 100.0), Some((300.0, 40.0)));
    }

    #[test]
    fn open_sub_layers_push_the_tracks_below_them_down() {
        // V3 40, V2 40 + two sub rows, V1 40, A1 40 + one sub row, A2 40, A3 40.
        let l = layout([1, -1], 0, 0).with_subs(Track::Connected(1), 2).with_subs(Track::A1, 1);
        assert_eq!(l.subs(Track::Connected(1)), 2);
        assert_eq!(l.subs(Track::V1), 0);
        assert_eq!(l.span(Track::Connected(1), 0.0), Some((40.0, 40.0)));
        assert_eq!(l.sub_span(Track::Connected(1), 0, 0.0), Some((80.0, SUB_HEIGHT)));
        assert_eq!(l.sub_span(Track::Connected(1), 1, 0.0), Some((80.0 + SUB_HEIGHT, SUB_HEIGHT)));
        assert_eq!(l.sub_span(Track::Connected(1), 2, 0.0), None);
        let v1 = 80.0 + 2.0 * SUB_HEIGHT;
        assert_eq!(l.span(Track::V1, 0.0), Some((v1, 40.0)));
        assert_eq!(l.block_span(Track::Connected(1), 0.0), Some((40.0, 40.0 + 2.0 * SUB_HEIGHT)));
        assert_eq!(l.span(Track::Connected(-1), 0.0), Some((v1 + 40.0 + 40.0 + SUB_HEIGHT, 40.0)));
        assert_eq!(l.height(), 40.0 * 6.0 + 3.0 * SUB_HEIGHT);
    }

    #[test]
    fn the_pointer_over_a_sub_layer_finds_it_and_no_track() {
        let l = layout([1, -1], 0, 0).with_subs(Track::Connected(1), 2);
        // Over V2 itself, then its two sub rows, then V1.
        assert_eq!(l.row_at(45.0).and_then(|r| l.track(r)), Some(Track::Connected(1)));
        assert_eq!(l.row_at(85.0), None);
        assert_eq!(l.sub_at(85.0), Some((Track::Connected(1), 0)));
        assert_eq!(l.sub_at(80.0 + SUB_HEIGHT + 1.0), Some((Track::Connected(1), 1)));
        assert_eq!(l.sub_at(45.0), None);
        let v1 = 80.0 + 2.0 * SUB_HEIGHT;
        assert_eq!(l.row_at(v1 + 1.0).and_then(|r| l.track(r)), Some(Track::V1));
        // Dropping a clip on a sub row doesn't move it to another lane.
        assert_eq!(drop_lane(l, 85.0, 1, true), None);
    }

    #[test]
    fn sub_layers_on_a_track_that_isnt_shown_are_ignored() {
        let l = layout([], 0, 0).with_subs(Track::Connected(7), 3);
        assert_eq!(l.height(), layout([], 0, 0).height());
    }

    #[test]
    fn track_names_match_the_lane_numbers() {
        assert_eq!(Track::Connected(1).short_name(), "V2");
        assert_eq!(Track::Connected(2).short_name(), "V3");
        assert_eq!(Track::Connected(-1).short_name(), "A2");
        assert_eq!(Track::Connected(-2).short_name(), "A3");
        assert_eq!(Track::Connected(1).long_name(), "Overlay");
        assert_eq!(Track::Connected(-1).long_name(), "Voice");
        assert_eq!(Track::Connected(-2).long_name(), "Music");
    }

    #[test]
    fn deleting_a_track_says_what_went_and_how_to_get_it_back() {
        assert_eq!(delete_track_status("V3", 4, false), "Deleted V3 and its 4 clips. Ctrl+Z brings them back.");
        assert_eq!(delete_track_status("A2", 1, false), "Deleted A2 and its 1 clip. Ctrl+Z brings it back.");
        assert_eq!(delete_track_status("A3", 0, true), "Removed the empty track A3.");
        assert_eq!(delete_track_status("V2", 0, false), "V2 has no clips, so there is nothing to delete.");
        assert_eq!(delete_title_layer_status("T2", 2, false), "Deleted T2 and its 2 titles. Ctrl+Z brings them back.");
        assert_eq!(delete_title_layer_status("T2", 0, true), "Removed the empty title layer T2.");
        assert_eq!(delete_title_layer_status("T1", 0, false), "T1 has no titles, so there is nothing to delete.");
    }

    #[test]
    fn deleting_bg_and_title_tracks_removes_clips_and_collapses_empty_rows() {
        crate::settings::read_only();
        let ctx = eframe::egui::Context::default();
        let mut app = crate::App::new(&ctx);
        let m = app.project.add_media(retrocut_core::MediaItem {
            id: 0,
            path: std::path::PathBuf::from("a.mp4"),
            name: "a.mp4".into(),
            duration: Time::from_secs(10.0),
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_video: true,
            has_audio: false,
            vfr: false,
            still: false,
            codec: "h264".into(),
        });
        let anchor = app.project.timeline.append(m, "a", Time::ZERO, Time::from_secs(10.0), Time::from_secs(10.0)).unwrap();
        let bg = app.project.timeline.connect(anchor, Time::ZERO, m, "bg", Time::ZERO, Time::from_secs(4.0), retrocut_core::timeline::bg_lane(1)).unwrap();
        app.selected = Some(bg);
        assert!(app.track_layout().bg >= MIN_BG_ROWS);
        app.delete_bg_track(1);
        assert!(app.project.timeline.connected.is_empty());
        assert_eq!(app.selected, None);
        assert_eq!(app.track_layout().bg, 0);

        app.add_title_layer();
        assert_eq!(app.title_lane_layout().0, 2);
        app.delete_title_layer(2);
        assert_eq!(app.title_lane_layout().0, 1);

        let t1 = app.project.timeline.add_title(Time::ZERO, Time::from_secs(2.0), "One", retrocut_core::titles::TitleLook::default()).unwrap();
        let t2 = app.project.timeline.add_title(Time::ZERO, Time::from_secs(2.0), "Two", retrocut_core::titles::TitleLook::default()).unwrap();
        app.project.timeline.update_title(t2, |t| t.lane = Some(2)).unwrap();
        app.ti.selected = Some(t2);
        app.delete_title_layer(2);
        assert_eq!(app.project.timeline.titles.len(), 1);
        assert_eq!(app.project.timeline.titles[0].id, t1);
        assert_eq!(app.ti.selected, None);
    }

    #[test]
    fn sound_saved_above_the_storyline_is_drawn_below_it() {
        assert_eq!(shown_lane(1, true), 1);
        assert_eq!(shown_lane(2, false), -2);
        assert_eq!(shown_lane(-1, true), -1);
        assert_eq!(shown_lane(0, false), -1);
    }

    #[test]
    fn clips_stay_on_their_own_side_of_the_storyline() {
        assert_eq!(lane_move(1, 2, true), Some(2));
        assert_eq!(lane_move(-1, -3, false), Some(-3));
        // Not onto the storyline, not across it, not nowhere.
        assert_eq!(lane_move(1, 0, true), None);
        assert_eq!(lane_move(1, -1, true), None);
        assert_eq!(lane_move(-1, 1, true), None);
        assert_eq!(lane_move(2, 2, true), None);
        // Sound never goes above, and lanes stop at the cap.
        assert_eq!(lane_move(-1, 1, false), None);
        assert_eq!(lane_move(CAP, CAP + 1, true), None);
    }

    #[test]
    fn dropping_on_a_row_picks_its_lane_only_when_the_clip_may_go_there() {
        let l = layout([1, -1], 0, 0);
        // Top row is V3: a picture on V2 can go there, sound cannot.
        assert_eq!(drop_lane(l, 5.0, 1, true), Some(2));
        assert_eq!(drop_lane(l, 5.0, -1, false), None);
        // Over V1 nothing moves.
        assert_eq!(drop_lane(l, 70.0, 1, true), None);
        // The bottom row is A3.
        assert_eq!(drop_lane(l, l.height() - 1.0, -1, false), Some(-2));
    }
}
