//! "Get ready": whether ffmpeg (needed) and captions (Python with
//! faster-whisper, optional) are on this PC, with a button that installs
//! what's missing. Shown in first-run setup, on Home while ffmpeg is
//! missing, and on the Captions page while captions can't be made.
//!
//! Checks and installs run on threads of their own (see
//! `retrocut_media::setup`), so the window never stalls.

use crate::{App, DIM, TEXT};
use eframe::egui::{self, Color32, RichText};
use std::sync::mpsc::{channel, Receiver};

/// One tool's state.
pub(crate) enum Need {
    Checking(Receiver<bool>),
    Ready,
    Missing,
    Installing(Receiver<Result<(), String>>),
    Failed(String),
}

impl Need {
    fn check(test: fn() -> bool) -> Need {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(test());
        });
        Need::Checking(rx)
    }

    fn install(work: fn() -> Result<(), String>) -> Need {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(work());
        });
        Need::Installing(rx)
    }

    /// Take in a finished check or install.
    fn poll(&mut self) {
        let next = match self {
            Need::Checking(rx) => rx.try_recv().ok().map(|ok| if ok { Need::Ready } else { Need::Missing }),
            Need::Installing(rx) => rx.try_recv().ok().map(|r| match r {
                Ok(()) => Need::Ready,
                Err(why) => Need::Failed(why),
            }),
            _ => None,
        };
        if let Some(n) = next {
            *self = n;
        }
    }

    fn busy(&self) -> bool {
        matches!(self, Need::Checking(_) | Need::Installing(_))
    }

    pub(crate) fn missing(&self) -> bool {
        matches!(self, Need::Missing | Need::Failed(_))
    }
}

pub(crate) struct State {
    pub ffmpeg: Need,
    pub captions: Need,
}

impl Default for State {
    fn default() -> Self {
        State { ffmpeg: Need::check(retrocut_media::setup::ffmpeg_ready), captions: Need::check(retrocut_media::setup::captions_ready) }
    }
}

/// Which tool a row is about.
#[derive(Clone, Copy)]
enum Tool {
    Ffmpeg,
    Captions,
}

impl App {
    /// Whether ffmpeg is known to be missing (not while still checking).
    pub(crate) fn ffmpeg_missing(&mut self) -> bool {
        self.ready.ffmpeg.poll();
        self.ready.ffmpeg.missing()
    }

    /// Whether captions are known not to work yet.
    pub(crate) fn captions_missing(&mut self) -> bool {
        self.ready.captions.poll();
        self.ready.captions.missing()
    }

    /// The panel: one row per tool, with what's needed and a button.
    /// `only_missing` leaves out the tools that are ready.
    pub(crate) fn ready_panel(&mut self, ui: &mut egui::Ui, only_missing: bool) {
        self.ready.ffmpeg.poll();
        self.ready.captions.poll();
        if self.ready.ffmpeg.busy() || self.ready.captions.busy() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        }
        for tool in [Tool::Ffmpeg, Tool::Captions] {
            let need = match tool {
                Tool::Ffmpeg => &self.ready.ffmpeg,
                Tool::Captions => &self.ready.captions,
            };
            if only_missing && matches!(need, Need::Ready) {
                continue;
            }
            let (name, what, button, hint, by_hand) = match tool {
                Tool::Ffmpeg => (
                    "ffmpeg",
                    "Reads your videos and exports the finished one. AntonCut needs it.",
                    "Install ffmpeg",
                    "Installs the free ffmpeg with winget, Windows' own installer, and accepts its licence. Takes about a minute.",
                    "https://www.gyan.dev/ffmpeg/builds/",
                ),
                Tool::Captions => (
                    "Captions",
                    "Python and faster-whisper turn speech into captions, on this PC. Only needed for captions.",
                    "Install Python and faster-whisper",
                    "Installs Python 3.12 for you only (no administrator needed) with winget, then the faster-whisper package. About 200 MB; takes a few minutes.",
                    "https://www.python.org/downloads/",
                ),
            };
            let mut start = false;
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(name).strong().color(TEXT));
                match need {
                    Need::Checking(_) => {
                        ui.spinner();
                        ui.label(RichText::new("Checking…").color(DIM));
                    }
                    Need::Ready => {
                        ui.label(RichText::new("✔ Ready").color(Color32::from_rgb(110, 231, 160)));
                    }
                    Need::Installing(_) => {
                        ui.spinner();
                        ui.label(RichText::new("Installing… you can keep working").color(DIM));
                    }
                    Need::Missing | Need::Failed(_) => {
                        start = ui.button(button).on_hover_text(hint).clicked();
                    }
                }
            });
            match need {
                Need::Failed(why) => {
                    ui.label(RichText::new(why).color(Color32::from_rgb(255, 150, 150)).small());
                    ui.hyperlink_to(RichText::new("Install it yourself instead").small(), by_hand);
                }
                Need::Missing => {
                    ui.label(RichText::new(what).color(DIM).small());
                }
                _ => {}
            }
            ui.add_space(6.0);
            if start {
                match tool {
                    Tool::Ffmpeg => self.ready.ffmpeg = Need::install(retrocut_media::setup::install_ffmpeg),
                    Tool::Captions => self.ready.captions = Need::install(retrocut_media::setup::install_captions),
                }
            }
        }
    }
}
