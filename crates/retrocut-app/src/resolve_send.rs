//! Send to DaVinci Resolve: a folder with the timeline as FCPXML (File >
//! Import > Timeline in Resolve), every title rendered as a see-through
//! QuickTime Animation clip laid on the top row so it looks exactly as it does
//! here, the captions as an .srt, and a note of what Resolve can't take.
//!
//! What goes across as editable Resolve settings: the cuts, every row of
//! clips, zoom / position / rotation / crop / opacity with keyframes,
//! volume and fades, constant speed changes, transitions and markers.

use retrocut_core::{Project, Time};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

/// What a send made, for the status line and the AI tool.
#[derive(Clone, Debug, Default)]
pub(crate) struct Sent {
    pub folder: PathBuf,
    pub timeline: PathBuf,
    pub titles: usize,
    pub notes: Vec<String>,
}

fn safe_name(s: &str) -> String {
    let s: String = s.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) || c.is_control() { ' ' } else { c }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s.chars().take(60).collect::<String>().trim().to_string()
}

/// Render one title to a see-through clip (QuickTime Animation with alpha).
fn render_title(project: &Project, title: &retrocut_core::titles::Title, out: &Path) -> Result<(), String> {
    let f = project.format();
    let size = (f.width, f.height);
    let script = retrocut_core::captions::title_script(project, title, size, &crate::fonts::ass_info);
    let ass = out.with_extension("ass");
    std::fs::write(&ass, script).map_err(|e| e.to_string())?;
    // The ass filter's own path syntax: forward slashes, the drive colon escaped.
    let ass_arg = ass.to_string_lossy().replace('\\', "/").replace(':', "\\:");
    let fps = format!("{}/{}", f.fps_num.max(1), f.fps_den.max(1));
    let status = retrocut_media::command("ffmpeg")
        .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
        .arg(format!("color=c=black@0.0:s={}x{}:r={fps}:d={:.3},format=rgba", f.width, f.height, title.duration.secs().max(0.1)))
        .arg("-vf")
        .arg(format!("ass='{ass_arg}':alpha=1{}", retrocut_playback::export::user_fonts()))
        // QuickTime Animation keeps the see-through part and is about ten
        // times smaller than ProRes 4444 for a mostly empty frame.
        .args(["-c:v", "qtrle", "-pix_fmt", "argb"])
        .arg(out)
        .status()
        .map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&ass);
    if status.success() && out.is_file() { Ok(()) } else { Err(format!("couldn't render the title \"{}\"", title.text.lines().next().unwrap_or(""))) }
}

/// Make the Resolve folder for `project` inside `parent`. `progress(done, of)`
/// is called after each title.
pub(crate) fn send(project: &Project, parent: &Path, mut progress: impl FnMut(usize, usize)) -> Result<Sent, String> {
    let name = safe_name(&project.name);
    let name = if name.is_empty() { "AntonCut timeline".to_string() } else { name };
    let folder = parent.join(format!("{name} (for DaVinci Resolve)"));
    let titles_dir = folder.join("Titles");
    std::fs::create_dir_all(&titles_dir).map_err(|e| e.to_string())?;
    let tl = &project.timeline;
    let mut extras = retrocut_import::interchange::FcpExtras::default();
    let mut notes = Vec::new();

    // Media Resolve can't open: made-up backgrounds and FX layers.
    for m in &project.media {
        if retrocut_media::background::is_generated(&m.path) || retrocut_core::effects::is_layer(&m.path) {
            extras.skip.insert(m.id);
            notes.push(format!("\"{}\" is made by AntonCut (a background or FX layer); it is left as a gap.", m.name));
        } else if !m.path.is_file() {
            notes.push(format!("\"{}\" was not found at {}; relink it in Resolve.", m.name, m.path.display()));
        }
    }
    // Things Resolve has no match for, by clip.
    // Grouped by what it is: "colour look: 25 clips, first at 0:00".
    let mut lost: Vec<(String, usize, Time)> = Vec::new();
    let mut note = |what: String, at: Time| match lost.iter_mut().find(|l| l.0 == what) {
        Some(l) => {
            l.1 += 1;
            l.2 = l.2.min(at);
        }
        None => lost.push((what, 1, at)),
    };
    let mut clip_note = |at: Time, fx: &[retrocut_core::Effect], grade: &retrocut_core::Grade| {
        for e in fx.iter().filter(|e| e.on && e.kind != "speed") {
            note(format!("the {} effect", e.kind.replace('_', " ")), at);
        }
        if !grade.is_neutral() {
            note("a colour look".into(), at);
        }
    };
    for s in tl.spans() {
        let c = &tl.clips[s.index];
        clip_note(s.start, &c.effects, &c.grade);
    }
    for c in &tl.connected {
        if let Some(at) = tl.connected_start(c) {
            clip_note(at, &c.effects, &c.grade);
        }
    }
    for (what, n, at) in lost {
        notes.push(format!("{what} on {n} clip{}, the first at {} (redo it in Resolve's Color or Effects page).", if n == 1 { "" } else { "s" }, at.timecode()));
    }

    // Titles, each rendered on its own.
    let shown: Vec<(Time, &retrocut_core::titles::Title)> = tl.titles.iter().filter(|t| !t.is_caption).filter_map(|t| Some((tl.title_start(t)?, t))).collect();
    let mut sorted = shown.clone();
    sorted.sort_by_key(|(at, _)| *at);
    for (i, (at, title)) in sorted.iter().enumerate() {
        let label = safe_name(title.text.lines().next().unwrap_or("Title"));
        let file = titles_dir.join(format!("{:02} {}.mov", i + 1, if label.is_empty() { "Title".into() } else { label.clone() }));
        if !file.is_file() {
            render_title(project, title, &file)?;
        }
        extras.overlays.push(retrocut_import::interchange::FcpOverlay { path: file, name: format!("Title: {label}"), start: *at, duration: title.duration });
        progress(i + 1, sorted.len());
    }

    let timeline = folder.join(format!("{name}.fcpxml"));
    std::fs::write(&timeline, retrocut_import::interchange::export_fcpxml_with(project, &extras)).map_err(|e| e.to_string())?;

    // Captions as subtitles Resolve can import onto a subtitle track.
    let f = project.format();
    let blocks = retrocut_core::captions::blocks(&retrocut_core::captions::spoken(project).0, (f.fps_num.max(1), f.fps_den.max(1)));
    if !blocks.is_empty() {
        std::fs::write(folder.join(format!("{name} captions.srt")), retrocut_core::captions::srt(&blocks)).map_err(|e| e.to_string())?;
    }

    let mut readme = format!(
        "{name}: from AntonCut for DaVinci Resolve\n\n\
         1. In Resolve: File > Import > Timeline..., pick \"{name}.fcpxml\".\n\
         2. Leave \"Automatically import source clips into media pool\" ticked.\n\
         3. The titles are see-through clips on the top video track (in the Titles folder).\n\
         {}\n\
         Carried over: cuts, all rows of clips, zoom / position / rotation / crop / opacity\n\
         (with keyframes), volume and fades, speed changes, transitions and markers.\n",
        if blocks.is_empty() { String::new() } else { format!("4. Captions: File > Import > Subtitle..., pick \"{name} captions.srt\".\n") }
    );
    if !notes.is_empty() {
        readme += "\nNot carried over (Resolve has no match):\n";
        for n in &notes {
            readme += &format!("- {n}\n");
        }
    }
    std::fs::write(folder.join("READ ME.txt"), readme).map_err(|e| e.to_string())?;
    Ok(Sent { folder, timeline, titles: sorted.len(), notes })
}

/// A send running in the background.
pub(crate) struct Running {
    pub rx: Receiver<Result<Sent, String>>,
    pub progress: Receiver<(usize, usize)>,
}

impl crate::App {
    /// File > Send to DaVinci Resolve...: pick a folder, then work in the background.
    pub(crate) fn send_to_resolve_dialog(&mut self) {
        let Some(parent) = rfd::FileDialog::new().set_title("Where should the DaVinci Resolve folder go?").pick_folder() else { return };
        let project = self.project.clone();
        let (tx, rx) = channel();
        let (ptx, prx) = channel();
        std::thread::spawn(move || {
            let r = send(&project, &parent, |a, b| {
                let _ = ptx.send((a, b));
            });
            let _ = tx.send(r);
        });
        self.resolve_send = Some(Running { rx, progress: prx });
        self.status = "Getting the DaVinci Resolve folder ready: rendering the titles...".into();
    }

    /// Once a frame: report progress and the result.
    pub(crate) fn collect_resolve_send(&mut self, ctx: &eframe::egui::Context) {
        let Some(run) = &self.resolve_send else { return };
        while let Ok((a, b)) = run.progress.try_recv() {
            self.status = format!("Getting the DaVinci Resolve folder ready: title {a} of {b}...");
        }
        match run.rx.try_recv() {
            Ok(Ok(sent)) => {
                self.status = format!(
                    "Ready for DaVinci Resolve: {} ({} titles{}). In Resolve: File > Import > Timeline.",
                    sent.folder.display(),
                    sent.titles,
                    if sent.notes.is_empty() { String::new() } else { format!(", {} note(s) in READ ME", sent.notes.len()) }
                );
                let _ = std::process::Command::new("explorer").arg(&sent.folder).spawn();
                self.resolve_send = None;
            }
            Ok(Err(e)) => {
                self.status = format!("Send to DaVinci Resolve failed: {e}");
                self.resolve_send = None;
            }
            Err(_) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
        }
    }
}
