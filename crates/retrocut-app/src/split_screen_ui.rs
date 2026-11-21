//! Split screen in the editor (see `retrocut_core::split_screen`).
//!
//! Right-click a clip > Speed & Footage > Split screen > a layout. The
//! pieces are the main track clip there and the video clips stacked above
//! it on overlay rows (lowest row first); when there are fewer than the
//! layout needs, copies of the main clip from later in its footage fill the
//! rest (on new overlay rows, sound muted). One undo step; each piece's
//! size and place stay editable on the Motion page.

use crate::App;
use retrocut_core::split_screen::Layout;
use retrocut_core::{ClipId, MediaId, Project, Time, Timeline};

/// Thin black lines between the pieces, as a share of the frame's height.
pub(crate) const GAP: f32 = 0.008;

/// Everything a split needs, worked out from the project.
pub(crate) struct Split {
    main: ClipId,
    media: MediaId,
    media_len: Time,
    /// The pieces already there (main first), with their picture sizes.
    pieces: Vec<(ClipId, (u32, u32))>,
    main_size: (u32, u32),
    copies: usize,
    layout: Layout,
    frame: (u32, u32),
    gap: f32,
}

/// The main track clip a clicked clip belongs with.
fn main_clip(project: &Project, clicked: ClipId) -> Option<ClipId> {
    let tl = &project.timeline;
    if tl.clip(clicked).is_some() {
        return Some(clicked);
    }
    tl.connected.iter().find(|c| c.id == clicked).map(|c| c.anchor)
}

pub(crate) fn plan(project: &Project, clicked: ClipId, layout: Layout, gap: f32) -> Result<Split, String> {
    let main = main_clip(project, clicked).ok_or("that clip has gone")?;
    let tl = &project.timeline;
    let c = tl.clip(main).ok_or("the main track clip has gone")?;
    let m = project.media(c.media).filter(|m| m.has_video).ok_or("the main track clip has no picture")?;
    let span = tl.span_of(main).map_err(|e| e.to_string())?;
    // The video stacked over it at any point while it plays, lowest row first.
    let mut above: Vec<(i32, ClipId, (u32, u32))> = tl
        .connected
        .iter()
        .filter(|x| retrocut_core::timeline::is_picture_lane(x.lane))
        .filter_map(|x| {
            let om = project.media(x.media).filter(|om| om.has_video)?;
            let (s, len) = crate::tracking_ui::span(project, x.id)?;
            (s < span.end && s + len > span.start).then(|| (x.lane, x.id, (om.width.max(1), om.height.max(1))))
        })
        .collect();
    above.sort_by_key(|x| x.0);
    let mut pieces = vec![(main, (m.width.max(1), m.height.max(1)))];
    pieces.extend(above.into_iter().map(|(_, id, size)| (id, size)));
    pieces.truncate(layout.count());
    let f = project.format();
    Ok(Split {
        main,
        media: c.media,
        media_len: m.duration,
        main_size: pieces[0].1,
        copies: layout.count().saturating_sub(pieces.len()),
        pieces,
        layout,
        frame: (f.width, f.height),
        gap,
    })
}

impl Split {
    /// Make the copies that are missing, then lay every piece out.
    pub fn apply(self, tl: &mut Timeline) -> Result<usize, retrocut_core::EditError> {
        let mut pieces = self.pieces;
        if self.copies > 0 {
            for id in tl.copies_for_split(self.main, self.media, self.copies, self.media_len)? {
                pieces.push((id, self.main_size));
            }
        }
        tl.split_screen(&pieces, self.layout, self.frame, self.gap)
    }

    pub fn copies(&self) -> usize {
        self.copies
    }
}

impl App {
    /// The Split screen menu's choice.
    pub(crate) fn make_split_screen(&mut self, clicked: ClipId, layout: Layout) {
        let split = match plan(&self.project, clicked, layout, GAP) {
            Ok(s) => s,
            Err(e) => {
                self.status = format!("Can't split the screen: {e}.");
                return;
            }
        };
        let copies = split.copies();
        let name = Layout::ALL.iter().find(|(l, ..)| *l == layout).map_or("", |x| x.1);
        if self.edit(&format!("Split screen: {name}"), |t| split.apply(t)).is_some() {
            self.status = if copies > 0 {
                format!("Split screen ({name}): {copies} more piece(s) copied from later in the same footage, on new overlay rows. Swap any of them with right-click > Replace with.")
            } else {
                format!("Split screen ({name}). Each piece's size and place can be changed on the Motion page.")
            };
        }
    }
}
