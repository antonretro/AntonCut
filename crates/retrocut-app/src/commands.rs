//! Command search (Ctrl+K): every action the app offers in one list, found
//! by typing a few letters of its name.
//!
//! The list is plain data (name, shortcut, what to run), so the menus and
//! the button hover texts read their shortcuts from here too and never get
//! out of step with each other.

use crate::{App, Page, accent, BG2, DIM, TEXT};
use eframe::egui::{self, Color32, Key, Sense, Vec2};

/// Everything the command search can run.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Cmd {
    Go(Page),
    PunchIn,
    AutoColour,
    NumberCards,
    PulseOnBeat,
    ShakeOnBeat,
    NewProject,
    Open,
    OpenResolve,
    Save,
    SaveAs,
    ImportMedia,
    ImportTimeline,
    ExportTimeline,
    FindMissing,
    Versions,
    Undo,
    Redo,
    UndoHistory,
    Split,
    Delete,
    CrossDissolve,
    Marker,
    TitleAtPlayhead,
    VideoTrack,
    AudioTrack,
    BgTrack,
    Group,
    Link,
    Snapping,
    SelectTool,
    TrimTool,
    MarkIn,
    MarkOut,
    PlayPause,
    ToStart,
    ToEnd,
    ZoomFit,
    ZoomIn,
    ZoomOut,
    MediaPool,
    Sections,
    FullScreen,
    ExportVideo,
    Thumbnail,
    ThreeShorts,
    Sponsors,
    CloseGaps,
    EvenVoice,
    Record,
    Preferences,
    WhatsNew,
    CheckUpdates,
    Shortcuts,
    Tour,
    About,
}

/// One row of the command search.
pub(crate) struct Command {
    /// The name, as the menus write it.
    pub name: &'static str,
    /// The shortcut, as the menus write it ("Ctrl+Z"), or "" for none.
    pub keys: &'static str,
    /// Other words people might type for it.
    pub also: &'static str,
    pub cmd: Cmd,
}

const fn c(name: &'static str, keys: &'static str, also: &'static str, cmd: Cmd) -> Command {
    Command { name, keys, also, cmd }
}

/// Every action, roughly in menu order.
pub(crate) const COMMANDS: &[Command] = &[
    c("Play / pause", "Space", "playback start stop", Cmd::PlayPause),
    c("Go to start", "Home", "beginning playhead", Cmd::ToStart),
    c("Go to end", "End", "playhead", Cmd::ToEnd),
    c("Split at the playhead", "Ctrl+B", "cut blade razor", Cmd::Split),
    c("Delete the selected clip", "Del", "remove", Cmd::Delete),
    c("Undo", "Ctrl+Z", "back", Cmd::Undo),
    c("Redo", "Ctrl+Y", "again", Cmd::Redo),
    c("Undo history…", "", "steps list", Cmd::UndoHistory),
    c("Add a cross dissolve", "Ctrl+T", "transition fade", Cmd::CrossDissolve),
    c("Add a marker", "M", "chapter", Cmd::Marker),
    c("Add a title at the playhead", "", "text caption", Cmd::TitleAtPlayhead),
    c("Add a video track", "", "row lane", Cmd::VideoTrack),
    c("Add an audio track", "", "row lane sound", Cmd::AudioTrack),
    c("Add a background track", "", "row lane background", Cmd::BgTrack),
    c("Group into a section", "G", "sections", Cmd::Group),
    c("Link / unlink sound", "Ctrl+Alt+L", "audio", Cmd::Link),
    c("Snapping on / off", "N", "magnet snap", Cmd::Snapping),
    c("Select tool", "A", "arrow pointer", Cmd::SelectTool),
    c("Trim tool", "T", "ripple roll slip slide", Cmd::TrimTool),
    c("Mark in", "I", "in point", Cmd::MarkIn),
    c("Mark out", "O", "out point", Cmd::MarkOut),
    c("Zoom the timeline to fit", "Shift+Z", "whole", Cmd::ZoomFit),
    c("Zoom in", "Ctrl+=", "timeline bigger", Cmd::ZoomIn),
    c("Zoom out", "Ctrl+−", "timeline smaller", Cmd::ZoomOut),
    c("Export the video", "", "render ship mp4 save video", Cmd::ExportVideo),
    c("Make a thumbnail…", "", "youtube picture png cover frame text", Cmd::Thumbnail),
    c("Make 3 Shorts from this video", "", "vertical 9:16 reels tiktok clips drafts", Cmd::ThreeShorts),
    c("Sponsor block…", "", "sponsored ad read logo lower third chapter saved", Cmd::Sponsors),
    c("Close tiny gaps", "", "gap space snap tidy close up off slightly misplaced", Cmd::CloseGaps),
    c("Even out voice cuts", "", "voice cut breath even tidy clipped cut off word ending trim handles", Cmd::EvenVoice),
    c("New project", "", "start", Cmd::NewProject),
    c("Open…", "Ctrl+O", "open project file", Cmd::Open),
    c("Open DaVinci Resolve project…", "", "import", Cmd::OpenResolve),
    c("Save", "Ctrl+S", "project", Cmd::Save),
    c("Save as…", "Ctrl+Shift+S", "copy project", Cmd::SaveAs),
    c("Import media…", "", "add files footage", Cmd::ImportMedia),
    c("Import timeline (FCPXML / OTIO / EDL)…", "", "", Cmd::ImportTimeline),
    c("Export timeline (FCPXML / OTIO / EDL)…", "", "", Cmd::ExportTimeline),
    c("Find missing files", "", "relink offline", Cmd::FindMissing),
    c("Versions…", "", "backup restore older autosave", Cmd::Versions),
    c("Show / hide the Media Pool", "", "panel view", Cmd::MediaPool),
    c("Show / hide Sections", "", "panel view", Cmd::Sections),
    c("Fullscreen video on / off", "F12", "window", Cmd::FullScreen),
    c("Record game and mic", "F9", "capture recorder", Cmd::Record),
    c("Preferences…", "Ctrl+,", "settings options", Cmd::Preferences),
    c("What's new", "", "updates release notes", Cmd::WhatsNew),
    c("Check for updates", "", "new version update github", Cmd::CheckUpdates),
    c("Keyboard shortcuts", "", "keys help", Cmd::Shortcuts),
    c("Getting started tour", "", "help", Cmd::Tour),
    c("About AntonCut", "", "version credits", Cmd::About),
    c("Go to Home", "", "page projects", Cmd::Go(Page::Home)),
    c("Go to Ideas", "", "page board", Cmd::Go(Page::Ideas)),
    c("Go to Library", "", "page footage", Cmd::Go(Page::Library)),
    c("Go to Cutting Board", "", "page", Cmd::Go(Page::Cutting)),
    c("Go to Script", "", "page voice", Cmd::Go(Page::Script)),
    c("Go to Captions", "", "page subtitles", Cmd::Go(Page::Captions)),
    c("Number the rank cards (#10 to #1)", "", "top 10 rank badge hm honorable renumber", Cmd::NumberCards),
    c("Auto colour (selected clips, or the whole video)", "", "auto colour color correct fix lighting contrast enhance grade", Cmd::AutoColour),
    c("Punch in at the playhead", "", "zoom in punch-in youtube emphasis", Cmd::PunchIn),
    c("Pulse on the beat", "", "music beat zoom bump rhythm", Cmd::PulseOnBeat),
    c("Shake on the beat", "", "music beat camera shake rhythm", Cmd::ShakeOnBeat),
    c("Go to Edit", "", "page timeline", Cmd::Go(Page::Edit)),
    c("Go to Look", "", "page colour color grade", Cmd::Go(Page::Look)),
    c("Go to Motion", "", "page", Cmd::Go(Page::Motion)),
    c("Go to Sound", "", "page mixer audio", Cmd::Go(Page::Sound)),
    c("Go to Check", "", "page review", Cmd::Go(Page::Check)),
    c("Go to Ship", "", "page export", Cmd::Go(Page::Ship)),
];

/// The key that opens the command search itself.
pub(crate) const SEARCH_KEYS: &str = "Ctrl+K";

/// The command's row, if it is in the list.
fn find(cmd: Cmd) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.cmd == cmd)
}

/// The shortcut for `cmd` ("Ctrl+Z"), or "".
pub(crate) fn keys(cmd: Cmd) -> &'static str {
    find(cmd).map_or("", |c| c.keys)
}

/// `label` with the shortcut after it the way the menus write it
/// ("Split   B"), or just `label` when there is none.
pub(crate) fn with_keys(label: &str, cmd: Cmd) -> String {
    match keys(cmd) {
        "" => label.to_string(),
        k => format!("{label}   {k}"),
    }
}

/// A hover text written like "Undo (Ctrl+Z)" becomes "Undo   Ctrl+Z", the
/// way the menus show it. Anything else is left alone. This lets every icon
/// button's hover text follow the menus without each call site changing.
pub(crate) fn menu_style_tip(tip: &str) -> std::borrow::Cow<'_, str> {
    let Some(body) = tip.strip_suffix(')') else { return tip.into() };
    let Some(open) = body.rfind(" (") else { return tip.into() };
    let (text, inside) = (&body[..open], &body[open + 2..]);
    let squash = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>().replace("Left", "←").replace("Right", "→");
    let known = COMMANDS.iter().any(|c| !c.keys.is_empty() && squash(c.keys) == squash(inside)) || matches!(squash(inside).as_str(), "Alt+←" | "Alt+→");
    if known {
        format!("{text}   {inside}").into()
    } else {
        tip.into()
    }
}

// ---- matching --------------------------------------------------------------

/// Edits (insert, delete, change or swap two letters next to each other)
/// between two short words, stopping early past 1 because only "one letter
/// off" matters here.
fn one_letter_off(a: &[char], b: &[char]) -> bool {
    if a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let n = b.len();
    let mut prev2: Vec<usize> = vec![0; n + 1];
    let mut prev: Vec<usize> = (0..=n).collect();
    for i in 1..=a.len() {
        let mut row = vec![i; n + 1];
        for j in 1..=n {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            row[j] = (prev[j] + 1).min(row[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                row[j] = row[j].min(prev2[j - 2] + 1);
            }
        }
        prev2 = std::mem::replace(&mut prev, row);
    }
    prev[n] <= 1
}

/// How well one typed word fits one word of a name: a word that starts
/// with it is best, then one with it in the middle, then one a letter off.
fn word_score(typed: &str, word: &str) -> Option<i32> {
    if word.starts_with(typed) {
        // A closer length is a closer match ("go" fits "go" better than "good").
        return Some(100 - (word.len() as i32 - typed.len() as i32).min(20));
    }
    if word.contains(typed) {
        return Some(50);
    }
    let t: Vec<char> = typed.chars().collect();
    let w: Vec<char> = word.chars().collect();
    if t.len() >= 3 {
        // A typo, against the start of the word as long as what was typed
        // (give or take a letter), so "exprot" finds "export".
        let off = (t.len().saturating_sub(1)..=t.len() + 1).filter(|&n| n <= w.len()).any(|n| one_letter_off(&t, &w[..n]));
        if off {
            return Some(30);
        }
    }
    None
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// How well `query` fits a command's name (and its extra words); `None` when
/// some typed word fits nothing. Higher is better.
pub(crate) fn score(query: &str, name: &str, also: &str) -> Option<i32> {
    let typed = words(query);
    let named = words(name);
    let extra = words(also);
    let mut total = 0;
    for (i, t) in typed.iter().enumerate() {
        let in_name = named.iter().filter_map(|w| word_score(t, w)).max();
        // Extra words count a little less than the name itself.
        let in_also = extra.iter().filter_map(|w| word_score(t, w)).max().map(|s| s - 15);
        let best = in_name.max(in_also)?;
        total += best;
        // The first typed word fitting the first word of the name is the
        // strongest sign ("add" → "Add a marker").
        if i == 0 && named.first().is_some_and(|w| w.starts_with(t.as_str())) {
            total += 25;
        }
    }
    Some(total)
}

/// The commands that fit `query`, best first (list order breaks ties). An
/// empty query lists everything.
pub(crate) fn ranked(query: &str) -> Vec<usize> {
    let mut hits: Vec<(i32, usize)> = COMMANDS.iter().enumerate().filter_map(|(i, c)| score(query, c.name, c.also).map(|s| (s, i))).collect();
    hits.sort_by_key(|&(s, i)| (-s, i));
    hits.into_iter().map(|(_, i)| i).collect()
}

// ---- the box ---------------------------------------------------------------

#[derive(Default)]
pub struct State {
    pub open: bool,
    query: String,
    /// The highlighted row in the filtered list.
    cursor: usize,
    /// Focus the search field on the next frame (just opened).
    focus: bool,
    /// Dev flag `--commands`: a click outside doesn't close it, so a
    /// picture can be taken while someone uses the PC. Esc still does.
    pinned: bool,
}

impl State {
    pub fn show(&mut self) {
        self.open = true;
        self.query.clear();
        self.cursor = 0;
        self.focus = true;
        self.pinned = false;
    }

    /// Open with `query` typed already and kept open (dev flag).
    pub fn show_pinned(&mut self, query: &str) {
        self.show();
        self.query = query.to_string();
        self.pinned = true;
    }
}

impl App {
    /// Once a frame: Ctrl+K and the box itself.
    pub(crate) fn command_search(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::K)) {
            if self.cmds.open {
                self.cmds.open = false;
            } else {
                self.cmds.show();
            }
        }
        if !self.cmds.open {
            return;
        }
        let hits = ranked(&self.cmds.query);
        // Arrow keys move the highlight; taken before the text field sees them.
        let (down, up, enter) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, Key::Enter),
            )
        });
        let last = hits.len().saturating_sub(1);
        if down {
            self.cmds.cursor = (self.cmds.cursor + 1).min(last);
        }
        if up {
            self.cmds.cursor = self.cmds.cursor.saturating_sub(1);
        }
        self.cmds.cursor = self.cmds.cursor.min(last);
        let mut run = if enter { hits.get(self.cmds.cursor).copied() } else { None };

        let modal = egui::Modal::new(egui::Id::new("command-search"))
            .frame(egui::Frame::window(&ctx.style()).fill(crate::theme::WINDOW).inner_margin(10.0).corner_radius(crate::theme::RADIUS_WINDOW))
            .backdrop_color(Color32::from_black_alpha(110))
            .show(ctx, |ui| {
                ui.set_width(520.0);
                let field = ui.add(egui::TextEdit::singleline(&mut self.cmds.query).hint_text("Type a command… (Esc to close)").desired_width(f32::INFINITY).font(egui::TextStyle::Heading));
                if self.cmds.focus {
                    field.request_focus();
                    self.cmds.focus = false;
                }
                if field.changed() {
                    self.cmds.cursor = 0;
                }
                ui.add_space(6.0);
                if hits.is_empty() {
                    ui.label(egui::RichText::new("Nothing matches. Try another word.").color(DIM));
                }
                egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (row, &i) in hits.iter().enumerate() {
                        let c = &COMMANDS[i];
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::click());
                        let on = row == self.cmds.cursor;
                        let p = ui.painter();
                        if on {
                            p.rect_filled(rect, crate::theme::RADIUS_SMALL, accent().linear_multiply(0.30));
                        } else if resp.hovered() {
                            p.rect_filled(rect, crate::theme::RADIUS_SMALL, crate::theme::HOVER);
                        }
                        p.text(rect.left_center() + Vec2::new(10.0, 0.0), egui::Align2::LEFT_CENTER, c.name, egui::FontId::proportional(crate::theme::FONT_BODY + 0.5), if on { Color32::WHITE } else { TEXT });
                        if !c.keys.is_empty() {
                            let font = egui::FontId::proportional(crate::theme::FONT_SMALL);
                            let galley = p.layout_no_wrap(c.keys.to_string(), font, DIM);
                            let cap = egui::Rect::from_center_size(rect.right_center() - Vec2::new(10.0 + galley.size().x / 2.0 + 6.0, 0.0), galley.size() + Vec2::new(12.0, 4.0));
                            p.rect_filled(cap, crate::theme::RADIUS_SMALL, BG2);
                            p.galley(cap.center() - galley.size() / 2.0, galley, DIM);
                        }
                        if on && (down || up) {
                            resp.scroll_to_me(None);
                        }
                        if resp.clicked() {
                            run = Some(i);
                        }
                    }
                });
            });
        let escape = || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if if self.cmds.pinned { escape() } else { modal.should_close() } {
            self.cmds.open = false;
        }
        if let Some(i) = run {
            self.cmds.open = false;
            self.run_command(COMMANDS[i].cmd, ctx);
        }
    }

    /// Do what a command says, through the same functions the menus and
    /// keys use.
    pub(crate) fn run_command(&mut self, cmd: Cmd, ctx: &egui::Context) {
        match cmd {
            Cmd::Go(page) => self.page = page,
            Cmd::NewProject => {
                self.page = crate::Page::Home;
                self.status = "New project: pick a format on the left.".into();
            }
            Cmd::Open => self.open_dialog(),
            Cmd::OpenResolve => self.open_resolve_dialog(),
            Cmd::Save => self.save(false),
            Cmd::SaveAs => self.save(true),
            Cmd::ImportMedia => self.pick_files(ctx),
            Cmd::ImportTimeline => self.import_timeline_dialog(ctx),
            Cmd::ExportTimeline => self.export_timeline_dialog(),
            Cmd::FindMissing => self.start_relink(ctx),
            Cmd::Versions => self.versions_open = true,
            Cmd::Undo => self.undo(),
            Cmd::Redo => self.redo(),
            Cmd::UndoHistory => self.history_open = true,
            Cmd::Split => self.split(),
            Cmd::Delete => {
                if self.tracks.multi.len() > 1 {
                    self.delete_selected();
                } else if !self.delete_selected_title() && !self.delete_selected_transition() {
                    self.delete_selected();
                }
            }
            Cmd::CrossDissolve => self.add_default_transition(),
            Cmd::Marker => self.add_marker_at_playhead(),
            Cmd::TitleAtPlayhead => self.add_title_at("basic", self.playhead),
            Cmd::VideoTrack => self.add_track(true),
            Cmd::AudioTrack => self.add_track(false),
            Cmd::BgTrack => self.add_bg_track(),
            Cmd::Group => self.group_selection(),
            Cmd::Link => self.toggle_link(),
            Cmd::Snapping => self.toggle_snapping(),
            Cmd::SelectTool => {
                self.tool = crate::edit_tools::EditTool::Select;
                self.status = "Selection mode (A)".into();
            }
            Cmd::TrimTool => {
                self.tool = crate::edit_tools::EditTool::Trim;
                self.status = "Trim Edit mode (T)".into();
            }
            Cmd::MarkIn => {
                self.mark_in = Some(self.playhead);
                self.status = format!("Marked In at {}", self.playhead.timecode());
            }
            Cmd::MarkOut => {
                self.mark_out = Some(self.playhead);
                self.status = format!("Marked Out at {}", self.playhead.timecode());
            }
            Cmd::PlayPause => self.toggle_play(),
            Cmd::ToStart => self.seek(retrocut_core::Time::ZERO),
            Cmd::ToEnd => self.seek(self.project.timeline.duration()),
            Cmd::ZoomFit => self.zoom_to_fit(),
            Cmd::ZoomIn => self.zoom_timeline(1.25, None),
            Cmd::ZoomOut => self.zoom_timeline(1.0 / 1.25, None),
            Cmd::PunchIn => self.punch_in_at_playhead(),
            Cmd::AutoColour => self.auto_colour(),
            Cmd::NumberCards => self.number_rank_cards(),
            Cmd::PulseOnBeat => self.move_on_beats(crate::dynamic_ui::BeatMove::Pulse),
            Cmd::ShakeOnBeat => self.move_on_beats(crate::dynamic_ui::BeatMove::Shake),
            Cmd::MediaPool => self.show_pool = !self.show_pool,
            Cmd::Sections => self.s.show = !self.s.show,
            Cmd::FullScreen => {
                self.viewer_fullscreen = !self.viewer_fullscreen;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.viewer_fullscreen));
            }
            Cmd::ExportVideo => self.page = Page::Ship,
            Cmd::Thumbnail => self.open_thumbnail(),
            Cmd::ThreeShorts => self.make_three_shorts(),
            Cmd::Sponsors => self.open_sponsors(),
            Cmd::EvenVoice => self.even_voice_cuts(),
            Cmd::CloseGaps => {
                let mut n = 0;
                self.edit("Closed tiny gaps", |t| {
                    n = t.close_small_gaps(retrocut_core::Time::from_secs(0.5));
                    Ok(())
                });
                self.status = if n == 0 { "No tiny gaps to close (gaps over half a second are left as they are).".into() } else { format!("Closed {n} tiny gap{} (under half a second). Undo puts them back.", if n == 1 { "" } else { "s" }) };
            }
            Cmd::Record => self.toggle_game_recording(),
            Cmd::Preferences => self.h.prefs = true,
            Cmd::WhatsNew => self.show_whats_new(),
            Cmd::CheckUpdates => self.check_for_updates_now(),
            Cmd::Shortcuts => self.h.keys = true,
            Cmd::Tour => self.start_tour(),
            Cmd::About => self.h.about = true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn top(query: &str) -> &'static str {
        COMMANDS[ranked(query)[0]].name
    }

    #[test]
    fn word_starts_beat_middle_matches() {
        assert!(score("port", "Portrait", "") > score("port", "Import media", ""));
        assert!(score("tri", "Trim tool", "") > score("tri", "Matrix", ""));
        // On the real list, "split" finds the split first.
        assert_eq!(top("split"), "Split at the playhead");
    }

    #[test]
    fn a_typo_of_one_letter_still_finds_export() {
        for typo in ["export", "exprot", "exort", "exportt", "expert", "xport"] {
            let names: Vec<&str> = ranked(typo).into_iter().map(|i| COMMANDS[i].name).collect();
            assert!(names.iter().take(4).any(|n| n.starts_with("Export")), "{typo}: {names:?}");
        }
    }

    #[test]
    fn two_letters_off_is_not_a_match() {
        assert_eq!(score("exqqrt", "Export the video", ""), None);
    }

    #[test]
    fn every_typed_word_has_to_fit() {
        assert!(score("add title", "Add a title at the playhead", "").is_some());
        assert_eq!(score("add zebra", "Add a title at the playhead", ""), None);
    }

    #[test]
    fn an_empty_search_lists_everything_in_order() {
        assert_eq!(ranked(""), (0..COMMANDS.len()).collect::<Vec<_>>());
    }

    #[test]
    fn extra_words_find_a_command_by_another_name() {
        assert_eq!(top("razor"), "Split at the playhead");
        assert_eq!(top("settings"), "Preferences…");
    }

    #[test]
    fn hover_texts_are_written_like_the_menus() {
        assert_eq!(menu_style_tip("Split at the playhead (Ctrl+B)"), "Split at the playhead   Ctrl+B");
        assert_eq!(menu_style_tip("Undo (Ctrl+Z)"), "Undo   Ctrl+Z");
        assert_eq!(menu_style_tip("Move the clip earlier (Alt+Left)"), "Move the clip earlier   Alt+Left");
        // Not a shortcut: left as it was.
        assert_eq!(menu_style_tip("Media (the files)"), "Media (the files)");
        assert_eq!(menu_style_tip("Import media"), "Import media");
        assert_eq!(with_keys("Split", Cmd::Split), "Split   Ctrl+B");
        assert_eq!(with_keys("Versions…", Cmd::Versions), "Versions…");
    }

    #[test]
    fn every_command_is_listed_once() {
        for (i, a) in COMMANDS.iter().enumerate() {
            assert!(!COMMANDS[i + 1..].iter().any(|b| b.cmd == a.cmd), "{} twice", a.name);
        }
    }
}
