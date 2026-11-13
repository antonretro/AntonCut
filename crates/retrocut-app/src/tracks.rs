//! The timeline's tracks: how many rows it shows, which lane each row is,
//! and the right-click menus on clips, transitions and empty space.
//!
//! A connected clip keeps a lane number: 1, 2, ... sit above the storyline
//! (V2, V3, ...) and -1, -2, ... below it (A2, A3, ...). The rows are worked
//! out from the lanes in use every frame, with one empty row past the
//! outermost one on each side, so there is always somewhere to drag a clip
//! to start a new track. "Add a video track" and "Add an audio track" show
//! more empty rows until the project is closed; they are not saved.

use crate::{App, BG2, CLIP_AUDIO, CLIP_VIDEO, LINE, TEXT};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke, Vec2};
use retrocut_core::transitions::DEFAULT_KIND;
use retrocut_core::{ClipId, MediaId, Time, TransitionId};
use std::path::PathBuf;

/// The furthest lane a clip can be moved or an empty row added to, on each
/// side (V9 and A9). Rows that clips already sit on always show.
pub const CAP: i32 = 8;

/// Row heights: the storyline's picture is tallest so its thumbnails read.
const V1_HEIGHT: f32 = 46.0;
const A1_HEIGHT: f32 = 40.0;
const CONNECTED_HEIGHT: f32 = 32.0;

/// One row of the timeline.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Track {
    /// The storyline's picture.
    V1,
    /// The storyline's sound.
    A1,
    /// Connected clips on this lane (never 0).
    Connected(i32),
}

impl Track {
    pub fn height(self) -> f32 {
        match self {
            Track::V1 => V1_HEIGHT,
            Track::A1 => A1_HEIGHT,
            Track::Connected(_) => CONNECTED_HEIGHT,
        }
    }

    pub fn is_video(self) -> bool {
        match self {
            Track::V1 => true,
            Track::A1 => false,
            Track::Connected(l) => l > 0,
        }
    }

    /// The badge on the track header: "V1", "V3", "A2", ...
    pub fn short_name(self) -> String {
        match self {
            Track::V1 => "V1".into(),
            Track::A1 => "A1".into(),
            Track::Connected(l) if l > 0 => format!("V{}", l + 1),
            Track::Connected(l) => format!("A{}", 1 - l),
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
        }
    }
}

/// How many connected-clip rows sit above V1 and below A1.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Layout {
    pub above: i32,
    pub below: i32,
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
    Layout { above, below }
}

impl Layout {
    /// Rows from top to bottom: V(n) ... V2, V1, A1, A2 ... A(n).
    pub fn rows(self) -> usize {
        (self.above + self.below + 2) as usize
    }

    pub fn track(self, row: usize) -> Option<Track> {
        let row = row as i32;
        let above = self.above;
        match row {
            r if r < 0 => None,
            r if r < above => Some(Track::Connected(above - r)),
            r if r == above => Some(Track::V1),
            r if r == above + 1 => Some(Track::A1),
            r if r < above + 2 + self.below => Some(Track::Connected(above + 1 - r)),
            _ => None,
        }
    }

    pub fn row_of(self, track: Track) -> Option<usize> {
        let row = match track {
            Track::V1 => self.above,
            Track::A1 => self.above + 1,
            Track::Connected(l) if l > 0 && l <= self.above => self.above - l,
            Track::Connected(l) if l < 0 && -l <= self.below => self.above + 1 - l,
            Track::Connected(_) => return None,
        };
        Some(row as usize)
    }

    /// Distance from the top of the first row to the top of `row`.
    pub fn top_of(self, row: usize) -> f32 {
        (0..row).filter_map(|r| self.track(r)).map(Track::height).sum()
    }

    pub fn height(self) -> f32 {
        self.top_of(self.rows())
    }

    /// The row at `dy` below the top of the first row, if any.
    pub fn row_at(self, dy: f32) -> Option<usize> {
        if dy < 0.0 {
            return None;
        }
        let mut top = 0.0;
        for row in 0..self.rows() {
            let h = self.track(row)?.height();
            if dy < top + h {
                return Some(row);
            }
            top += h;
        }
        None
    }

    /// The (top, height) of a track's row, with the rows starting at `top`.
    pub fn span(self, track: Track, top: f32) -> Option<(f32, f32)> {
        self.row_of(track).map(|row| (top + self.top_of(row), track.height()))
    }
}

/// The lane a connected clip is drawn on. Sound-only clips always sit below
/// the storyline, mirrored if they were saved above it, so they never land
/// on a picture row; lane 0 (which should not happen) goes next to V1 / A1.
pub fn shown_lane(lane: i32, video: bool) -> i32 {
    match lane {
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
    pub target_lane: Option<(i32, Time)>,
}

/// What was right-clicked on the timeline.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MenuTarget {
    /// A storyline clip, and the time clicked.
    Storyline(ClipId, Time),
    Connected(ClipId),
    Transition(TransitionId),
    /// Nothing there: the time clicked.
    Empty(Time),
}

#[derive(Default)]
pub struct State {
    /// Empty rows added from the Edit menu, for this project only.
    pub extra_video: i32,
    pub extra_audio: i32,
    /// The project those rows were added to: (load count, file).
    owner: Option<(u64, Option<PathBuf>)>,
    pub drag: Option<LaneDrag>,
    pub story_drag: Option<StoryDrag>,
    pub menu: Option<MenuTarget>,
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
        let video = self.has_picture(c.media);
        Some((shown_lane(c.lane, video), video))
    }

    /// This frame's rows. Extra rows are forgotten when another project opens.
    pub(crate) fn track_layout(&mut self) -> Layout {
        let owner = Some((self.epoch, self.path.clone()));
        if self.tracks.owner != owner {
            self.tracks.owner = owner;
            self.tracks.extra_video = 0;
            self.tracks.extra_audio = 0;
        }
        let mut lanes: Vec<i32> = self.project.timeline.connected.iter().map(|c| shown_lane(c.lane, self.has_picture(c.media))).collect();
        lanes.extend(self.sound_parts().into_iter().map(|(_, lane)| lane));
        layout(lanes, self.tracks.extra_video, self.tracks.extra_audio)
    }

    /// The row each clip above the main track shows its sound on (see
    /// `sound_rows`). Only clips whose file has sound that isn't muted.
    pub(crate) fn sound_parts(&self) -> Vec<(ClipId, i32)> {
        let tl = &self.project.timeline;
        let mut pictures = Vec::new();
        let mut sounds = Vec::new();
        for c in &tl.connected {
            let Some(start) = tl.connected_start(c) else { continue };
            let (a, b) = (start.secs(), (start + c.duration).secs());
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
            let (outermost, extra) = if lane > 0 { (lane == layout.above, &mut self.tracks.extra_video) } else { (-lane == layout.below, &mut self.tracks.extra_audio) };
            let removed_row = outermost && *extra > 0;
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
            self.status = delete_track_status(&name, count, false);
        }
    }

    /// Right-click menus on the track headers, and the "+" buttons that add
    /// a video track (top) or an audio track (bottom). `rows_top` is where the
    /// first row starts; `plus_top` is the button's place in the header above.
    /// Drawn with `interact` only, so the layout of the timeline is untouched.
    pub(crate) fn track_header_controls(&mut self, ui: &mut egui::Ui, layout: Layout, rows_top: Pos2, width: f32, plus_top: Rect) {
        for row in 0..layout.rows() {
            let Some(track @ Track::Connected(lane)) = layout.track(row) else { continue };
            let Some((top, height)) = layout.span(track, rows_top.y) else { continue };
            let rect = Rect::from_min_size(Pos2::new(rows_top.x, top), Vec2::new(width, height));
            let resp = ui.interact(rect, egui::Id::new(("track-header", lane)), egui::Sense::click());
            resp.context_menu(|ui| {
                if ui.button("Delete this track").on_hover_text("Removes every clip on it. Ctrl+Z brings them back.").clicked() {
                    self.delete_track(lane);
                    ui.close_menu();
                }
            });
        }
        let plus_bottom = Rect::from_min_size(Pos2::new(rows_top.x + width - 24.0, rows_top.y + layout.height() + 4.0), plus_top.size());
        for (rect, video, tip, id) in [(plus_top, true, "Add a video track", "add-video-track"), (plus_bottom, false, "Add an audio track", "add-audio-track")] {
            let resp = ui.interact(rect, egui::Id::new(id), egui::Sense::click()).on_hover_text(tip);
            let fill = if resp.hovered() { BG2.linear_multiply(1.6) } else { BG2 };
            ui.painter().rect_filled(rect, 3.0, fill);
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "+", FontId::proportional(14.0), TEXT);
            if resp.clicked() {
                self.add_track(video);
            }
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
            MenuTarget::Storyline(id, _) if self.selection().contains(&id) => {}
            MenuTarget::Storyline(id, _) | MenuTarget::Connected(id) => {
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
    pub(crate) fn timeline_menu(&mut self, ui: &mut egui::Ui) {
        let Some(target) = self.tracks.menu else {
            ui.close_menu();
            return;
        };
        let mut done = false;
        match target {
            MenuTarget::Storyline(id, at) => {
                let over = self.project.timeline.span_of(id).is_ok_and(|s| s.start < self.playhead && self.playhead < s.end);
                let split = ui.add_enabled(over, egui::Button::new("Split at the playhead   B")).on_disabled_hover_text("Put the playhead over this clip first");
                if split.clicked() {
                    self.split();
                    done = true;
                }
                if ui.button("Delete   Del").clicked() {
                    self.delete_selected();
                    done = true;
                }
                let can_detach = self
                    .project
                    .timeline
                    .clip(id)
                    .is_some_and(|c| !c.audio_detached && !c.sound.mute && self.project.media(c.media).is_some_and(|m| m.has_audio));
                if can_detach {
                    if ui.button("Detach audio to A2").on_hover_text("Moves this clip's sound to A2 so you can edit or delete video and audio separately").clicked() {
                        self.detach_audio_to_lane(id, -1);
                        done = true;
                    }
                    if ui.button("Delete audio only (keep video)").on_hover_text("Removes A1 sound from this clip without deleting its video").clicked() {
                        self.delete_storyline_audio(id);
                        done = true;
                    }
                }
                let cut = self.project.timeline.cut_near(at).map(|(clip, _)| clip);
                let dissolve = ui.add_enabled(cut.is_some(), egui::Button::new("Add a cross dissolve")).on_hover_text("On the cut nearest where you clicked");
                if dissolve.clicked() {
                    if let Some(clip) = cut {
                        self.apply_transition(clip, DEFAULT_KIND);
                    }
                    done = true;
                }
                let several = self.selection().len() > 1;
                let group = if several { "Group the selected clips   G" } else { "Group into a section   G" };
                if ui.button(group).on_hover_text("Shift+click clips first to group several").clicked() {
                    self.group_selection();
                    done = true;
                }
                if ui.button("Show in the Inspector").clicked() {
                    self.click_clip(Some(id), false);
                    self.t.selected = None;
                    self.ti.selected = None;
                    done = true;
                }
            }
            MenuTarget::Connected(id) => {
                if ui.button("Delete   Del").clicked() {
                    self.delete_selected();
                    done = true;
                }
                if let Some((from, video)) = self.connected_lane(id) {
                    if ui.add_enabled(lane_move(from, from + 1, video).is_some(), egui::Button::new("Move up a track")).clicked() {
                        self.step_track(id, true);
                        done = true;
                    }
                    if ui.add_enabled(lane_move(from, from - 1, video).is_some(), egui::Button::new("Move down a track")).clicked() {
                        self.step_track(id, false);
                        done = true;
                    }
                }
                let linked = self.project.timeline.connected.iter().any(|c| c.id == id && c.linked);
                let link = if linked { "Unlink from its clip   Ctrl+Alt+L" } else { "Link to its clip   Ctrl+Alt+L" };
                if ui.button(link).on_hover_text("A linked clip is trimmed and split with its clip's picture").clicked() {
                    self.toggle_link();
                    done = true;
                }
            }
            MenuTarget::Transition(id) => {
                if ui.button("Remove   Del").clicked() {
                    self.t.selected = Some(id);
                    self.delete_selected_transition();
                    done = true;
                }
            }
            MenuTarget::Empty(at) => {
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
                if ui.button("Add an audio track").clicked() {
                    self.add_track(false);
                    done = true;
                }
            }
        }
        if done {
            self.tracks.menu = None;
            ui.close_menu();
        }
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

/// Track headers down the left: a badge ("V3", "A2") and a name per row,
/// lined up with the rows drawn by `paint_rows`.
pub fn paint_headers(p: &egui::Painter, layout: Layout, left: f32, top: f32, width: f32) {
    let mut y = top;
    for row in 0..layout.rows() {
        let Some(track) = layout.track(row) else { continue };
        let r = Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, track.height()));
        p.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0_f32, LINE));
        let badge = Rect::from_center_size(Pos2::new(r.left() + 20.0, r.center().y), Vec2::new(26.0, 17.0));
        p.rect_filled(badge, 3.0, if track.is_video() { CLIP_VIDEO } else { CLIP_AUDIO }.linear_multiply(0.55));
        p.text(badge.center(), Align2::CENTER_CENTER, track.short_name(), FontId::proportional(10.5), Color32::WHITE);
        p.with_clip_rect(r).text(Pos2::new(r.left() + 40.0, r.center().y), Align2::LEFT_CENTER, track.long_name(), FontId::proportional(11.0), TEXT);
        y += track.height();
    }
    p.line_segment([Pos2::new(left, y), Pos2::new(left + width, y)], Stroke::new(1.0_f32, LINE));
}

/// The row backgrounds behind the clips. The storyline's picture row is a
/// little lighter so the main track stands out.
pub fn paint_rows(p: &egui::Painter, layout: Layout, top: f32, x0: f32, x1: f32) {
    let edge = Stroke::new(1.0_f32, Color32::from_rgb(38, 38, 43));
    let mut y = top;
    for row in 0..layout.rows() {
        let Some(track) = layout.track(row) else { continue };
        let fill = match track {
            Track::V1 => Color32::from_rgb(25, 25, 29),
            Track::Connected(l) if l < 0 => Color32::from_rgb(19, 19, 22),
            _ => Color32::from_rgb(21, 21, 24),
        };
        let r = Rect::from_min_max(Pos2::new(x0, y), Pos2::new(x1, y + track.height()));
        p.rect_filled(r, 0.0, fill);
        p.line_segment([r.left_top(), r.right_top()], edge);
        y += track.height();
    }
    p.line_segment([Pos2::new(x0, y), Pos2::new(x1, y)], edge);
}

#[cfg(test)]
mod drop_tests {
    use super::*;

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
        assert_eq!(l, Layout { above: 2, below: 2 });
        assert_eq!(order(l), ["V3", "V2", "V1", "A1", "A2", "A3"]);
    }

    #[test]
    fn an_empty_timeline_still_shows_v2_and_a2_and_the_spare_rows() {
        assert_eq!(layout([], 0, 0), Layout { above: 2, below: 2 });
    }

    #[test]
    fn rows_grow_to_the_outermost_lane_in_use() {
        let l = layout([1, 3, -2], 0, 0);
        assert_eq!(l, Layout { above: 4, below: 3 });
        assert_eq!(order(l), ["V5", "V4", "V3", "V2", "V1", "A1", "A2", "A3", "A4"]);
    }

    #[test]
    fn extra_rows_add_up_but_stop_at_the_cap() {
        assert_eq!(layout([], 2, 1), Layout { above: 4, below: 3 });
        assert_eq!(layout([], 50, 50), Layout { above: CAP, below: CAP });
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
        // V3 and V2 are 32 px each, then V1 46, A1 40.
        assert_eq!(l.row_at(-1.0), None);
        assert_eq!(l.row_at(0.0), Some(0));
        assert_eq!(l.row_at(31.9), Some(0));
        assert_eq!(l.row_at(32.0), Some(1));
        assert_eq!(l.row_at(64.0 + 45.0), Some(2));
        assert_eq!(l.row_at(64.0 + 46.0), Some(3));
        assert_eq!(l.row_at(l.height() - 0.1), Some(l.rows() - 1));
        assert_eq!(l.row_at(l.height()), None);
        assert_eq!(l.height(), 32.0 * 4.0 + 46.0 + 40.0);
    }

    #[test]
    fn span_puts_each_track_below_the_one_above_it() {
        let l = layout([1, -1], 0, 0);
        assert_eq!(l.span(Track::Connected(2), 100.0), Some((100.0, 32.0)));
        assert_eq!(l.span(Track::V1, 100.0), Some((164.0, 46.0)));
        assert_eq!(l.span(Track::A1, 100.0), Some((210.0, 40.0)));
        assert_eq!(l.span(Track::Connected(-2), 100.0), Some((282.0, 32.0)));
    }

    #[test]
    fn track_names_match_the_lane_numbers() {
        assert_eq!(Track::Connected(1).short_name(), "V2");
        assert_eq!(Track::Connected(2).short_name(), "V3");
        assert_eq!(Track::Connected(-1).short_name(), "A2");
        assert_eq!(Track::Connected(-2).short_name(), "A3");
        assert_eq!(Track::Connected(1).long_name(), "Overlay");
        assert_eq!(Track::Connected(-1).long_name(), "Music & VO");
    }

    #[test]
    fn deleting_a_track_says_what_went_and_how_to_get_it_back() {
        assert_eq!(delete_track_status("V3", 4, false), "Deleted V3 and its 4 clips. Ctrl+Z brings them back.");
        assert_eq!(delete_track_status("A2", 1, false), "Deleted A2 and its 1 clip. Ctrl+Z brings it back.");
        assert_eq!(delete_track_status("A3", 0, true), "Removed the empty track A3.");
        assert_eq!(delete_track_status("V2", 0, false), "V2 has no clips, so there is nothing to delete.");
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
