use crate::App;
use eframe::egui;
use std::collections::VecDeque;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{SystemTime, UNIX_EPOCH};

type DownloadResult = Result<(PathBuf, PathBuf), String>;

struct Queued {
    epoch: u64,
    download: Download,
}

struct Active {
    epoch: u64,
    label: String,
    result: Receiver<DownloadResult>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum MediaKind {
    #[default]
    Video,
    Audio,
}

impl MediaKind {
    fn label(self) -> &'static str {
        match self {
            Self::Video => "Video",
            Self::Audio => "Audio only",
        }
    }
}

#[derive(Default)]
pub(crate) struct State {
    open: bool,
    url: String,
    section: bool,
    start: String,
    end: String,
    kind: MediaKind,
    waiting: VecDeque<Queued>,
    active: Option<Active>,
    history: VecDeque<(String, String)>,
    message: String,
}

impl App {
    pub(crate) fn download_button(&mut self, ui: &mut egui::Ui) {
        let count = self.download.waiting.len() + usize::from(self.download.active.is_some());
        let label = if count > 0 {
            format!("Download queue ({count})…")
        } else {
            "Download from URL…".into()
        };
        if ui.button(label).clicked() {
            self.download.open = true;
        }
    }

    pub(crate) fn footage_download_window(&mut self, ctx: &egui::Context) {
        let state = &mut self.download;
        let mut open = state.open;
        egui::Window::new("Footage download queue")
            .open(&mut open)
            .collapsible(false)
            .default_width(500.0)
            .show(ctx, |ui| {
                let submit = ui.vertical(|ui| {
                    ui.label("Video URL");
                    ui.add(egui::TextEdit::singleline(&mut state.url)
                        .desired_width(f32::INFINITY)
                        .hint_text("YouTube, TikTok, or another supported video link"));
                    ui.horizontal(|ui| {
                        for kind in [MediaKind::Video, MediaKind::Audio] {
                            ui.radio_value(&mut state.kind, kind, kind.label());
                        }
                    });
                    ui.checkbox(&mut state.section, "Download a time range");
                    if state.section {
                        ui.horizontal(|ui| {
                            ui.label("Start");
                            ui.add(egui::TextEdit::singleline(&mut state.start).desired_width(96.0).hint_text("02:00"));
                            ui.label("End");
                            ui.add(egui::TextEdit::singleline(&mut state.end).desired_width(96.0).hint_text("12:00"));
                        });
                        ui.weak("Use seconds, M:SS, or H:MM:SS. End is the source timestamp.");
                    }
                    ui.button("Add to queue").clicked()
                }).inner;
                if submit {
                    match Download::from_form(state) {
                        Ok(download) => {
                            state.waiting.push_back(Queued { epoch: self.epoch, download });
                            state.url.clear();
                            state.message.clear();
                            ctx.request_repaint();
                        }
                        Err(error) => state.message = error,
                    }
                }
                if !state.message.is_empty() {
                    ui.label(&state.message);
                }
                ui.separator();
                ui.strong("Download queue");
                let mut remove = None;
                egui::ScrollArea::vertical().max_height(250.0).show(ui, |ui| {
                    if let Some(active) = &state.active {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.strong("Downloading");
                            ui.add(egui::Label::new(&active.label).truncate()).on_hover_text(&active.label);
                        });
                    }
                    for (index, item) in state.waiting.iter().enumerate() {
                        let label = item.download.label();
                        ui.horizontal(|ui| {
                            if ui.small_button("Remove").clicked() {
                                remove = Some(index);
                            }
                            ui.weak("Waiting");
                            ui.add(egui::Label::new(&label).truncate()).on_hover_text(label);
                        });
                    }
                    for (label, status) in state.history.iter().rev() {
                        ui.horizontal(|ui| {
                            ui.strong(status);
                            ui.add(egui::Label::new(label).truncate()).on_hover_text(label);
                        });
                    }
                    if state.active.is_none() && state.waiting.is_empty() && state.history.is_empty() {
                        ui.weak("Queued clips will appear here.");
                    }
                });
                if let Some(index) = remove {
                    state.waiting.remove(index);
                }
                if !state.history.is_empty() && ui.small_button("Clear finished").clicked() {
                    state.history.clear();
                }
            });
        self.download.open = open;
    }

    pub(crate) fn collect_footage_download(&mut self, ctx: &egui::Context) {
        if self.download.active.is_none() {
            if let Some(Queued { epoch, download }) = self.download.waiting.pop_front() {
                let label = download.label();
                let (tx, result) = mpsc::channel();
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(download.run());
                    ctx.request_repaint();
                });
                self.download.active = Some(Active { epoch, label, result });
            }
            return;
        }
        let active = self.download.active.as_ref().unwrap();
        let result = match active.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("The footage download stopped unexpectedly.".into()),
        };
        let active = self.download.active.take().unwrap();
        let (label, status) = match result {
            Ok((folder, path)) => {
                if self.x.settings.add_library(folder) {
                    self.x.settings.save();
                }
                self.rescan_library(ctx);
                let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
                if self.epoch == active.epoch {
                    self.import(vec![path], ctx);
                }
                self.status = format!("Downloaded {name} to the Web Footage library.");
                (name, "Downloaded".into())
            }
            Err(error) => {
                self.status = error.clone();
                (format!("{}\n{error}", active.label), "Failed".into())
            }
        };
        self.download.history.push_back((label, status));
        if self.download.history.len() > 50 {
            self.download.history.pop_front();
        }
        ctx.request_repaint();
    }
}

struct Download {
    url: String,
    range: Option<(f64, f64)>,
    kind: MediaKind,
}

impl Download {
    fn from_form(state: &State) -> Result<Self, String> {
        let url = state.url.trim();
        let host = url.split_once("://").and_then(|(scheme, rest)| {
            matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
                .then(|| rest.split(['/', '?', '#']).next().unwrap_or_default())
        });
        if host.is_none_or(str::is_empty) || url.chars().any(char::is_whitespace) {
            return Err("Paste one HTTP or HTTPS video URL.".into());
        }
        let range = if state.section {
            let start = seconds(&state.start).ok_or("Enter a valid start time.")?;
            let end = seconds(&state.end).ok_or("Enter a valid end time.")?;
            if end <= start {
                return Err("End time must be after start time.".into());
            }
            Some((start, end))
        } else {
            None
        };
        Ok(Self { url: url.into(), range, kind: state.kind })
    }

    fn label(&self) -> String {
        let range = self.range.map(|(start, end)| format!(" ({start}–{end} s)")).unwrap_or_default();
        format!("{} · {}{range}", self.kind.label(), self.url)
    }

    fn run(self) -> DownloadResult {
        let library = crate::autosave::projects_folder()
            .ok_or("Could not locate the AntonCut Projects folder.")?
            .join("Web Footage");
        std::fs::create_dir_all(&library).map_err(|e| format!("Could not create Web Footage: {e}"))?;
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let id = format!("{}-{timestamp}", std::process::id());
        let staging = library.join(format!(".download-{id}"));
        std::fs::create_dir(&staging).map_err(|e| format!("Could not start the download: {e}"))?;
        let result = self.fetch(&staging).and_then(|name| {
            let destination = library.join(id);
            std::fs::rename(&staging, &destination).map_err(|e| format!("Could not save downloaded footage: {e}"))?;
            Ok(destination.join(name))
        });
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&staging);
        }
        result.map(|path| (library, path))
    }

    fn fetch(&self, directory: &Path) -> Result<PathBuf, String> {
        let mut command = retrocut_media::command("yt-dlp");
        command.args([
            "--ignore-config", "--no-playlist", "--playlist-items", "1", "--no-simulate", "--no-progress",
            "--socket-timeout", "20", "--windows-filenames", "--trim-filenames", "100",
            "--print", "after_move:%(filepath)j",
            "-o", "%(title)s [%(id)s].%(ext)s",
        ]);
        match self.kind {
            MediaKind::Video => command.args(["-f", "bv*+ba/b", "--merge-output-format", "mp4/mkv"]),
            MediaKind::Audio => command.args(["-f", "ba/b", "--extract-audio", "--audio-format", "m4a"]),
        };
        command.arg("-P").arg(directory);
        let ffmpeg = retrocut_media::tool_path("ffmpeg");
        if ffmpeg.is_absolute() {
            command.arg("--ffmpeg-location").arg(ffmpeg);
        }
        if let Some((start, end)) = self.range {
            command.arg("--download-sections").arg(format!("*{start}-{end}"));
            if self.kind == MediaKind::Video {
                command.arg("--force-keyframes-at-cuts");
            }
        }
        let output = command.arg("--").arg(&self.url).output().map_err(|e| {
            if e.kind() == ErrorKind::NotFound {
                "yt-dlp was not found. Put yt-dlp next to AntonCut or add it to PATH.".into()
            } else {
                format!("Could not start yt-dlp: {e}")
            }
        })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let detail = stderr.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or("No details returned.");
            return Err(format!("Download failed: {detail}"));
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let downloaded = stdout.lines().rev().find_map(|line| serde_json::from_str::<PathBuf>(line).ok());
        let name = downloaded
            .as_deref()
            .and_then(Path::file_name)
            .filter(|name| directory.join(name).is_file())
            .ok_or("yt-dlp finished without a usable media file.")?;
        Ok(PathBuf::from(name))
    }
}

fn seconds(text: &str) -> Option<f64> {
    let mut fields = text.trim().rsplit(':');
    let seconds = fields.next()?.parse::<f64>().ok()?;
    if !seconds.is_finite() || seconds.is_sign_negative() {
        return None;
    }
    let Some(minutes) = fields.next() else { return Some(seconds) };
    let minutes = minutes.parse::<u32>().ok()?;
    if seconds >= 60.0 {
        return None;
    }
    let Some(hours) = fields.next() else { return Some(f64::from(minutes) * 60.0 + seconds) };
    let hours = hours.parse::<u32>().ok()?;
    if minutes >= 60 || fields.next().is_some() {
        return None;
    }
    Some(f64::from(hours) * 3600.0 + f64::from(minutes) * 60.0 + seconds)
}
