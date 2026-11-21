//! Auto Top 10: the script, a voice recording and footage folders in, a
//! first cut out, in one go (Sections panel > Auto Top 10).
//!
//! 1. No sections yet: the Top 10 template is built from the script's #
//!    headings (number cards, chapter markers).
//! 2. A transcribed voice recording in the pool (sound only) is dropped in:
//!    each heading's part goes into its section and the sections fit it.
//! 3. Each section with no footage on V2 yet is filled from the media pool
//!    folder whose name matches its game ("#4 Paper Mario: TTYD" takes the
//!    "Paper Mario The Thousand-Year Door" folder), a shot every few
//!    seconds, picked for brightness, detail and movement. One section at a
//!    time in the background; sections that already have footage are left
//!    alone, so it never undoes an edit.

use crate::App;
use retrocut_core::{GroupId, MediaId};

/// Words that say nothing about which game it is.
const SKIP: [&str; 12] = ["the", "of", "a", "and", "super", "bros", "nintendo", "switch", "deluxe", "edition", "remastered", "hd"];

/// The words of a name, small, without punctuation or a leading "#4".
fn words(s: &str) -> Vec<String> {
    let s = s.trim_start_matches(|c: char| c == '#' || c.is_ascii_digit() || c == '.' || c.is_whitespace());
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.to_lowercase()).collect()
}

/// The folder (of `folders`) a section is about: the one sharing the most of
/// the section's telling words, if it shares at least half of them (and
/// two when there are two or more). Short forms count: "ttyd" matches
/// "Thousand-Year Door".
pub(crate) fn match_folder(section: &str, folders: &[String]) -> Option<String> {
    let mine: Vec<String> = words(section).into_iter().filter(|w| !SKIP.contains(&w.as_str())).collect();
    if mine.is_empty() {
        return None;
    }
    let score = |folder: &str| -> usize {
        let theirs = words(folder);
        let initials: String = theirs.iter().filter_map(|w| w.chars().next()).collect();
        mine.iter().filter(|w| theirs.contains(w) || (w.len() >= 3 && initials.contains(w.as_str()))).count()
    };
    let (best, n) = folders.iter().map(|f| (f, score(f))).max_by_key(|(f, n)| (*n, std::cmp::Reverse(f.len())))?;
    let need = mine.len().div_ceil(2).max(1).min(2);
    (n >= need).then(|| best.clone())
}

impl App {
    /// The Auto Top 10 button.
    pub(crate) fn auto_top10(&mut self, ctx: &eframe::egui::Context) {
        if retrocut_core::top10::entries(&self.project.script).is_empty() {
            self.status = "Write the list in the Script page first: one # heading per entry (# 10. Metroid Dread), then press Auto Top 10.".into();
            return;
        }
        if self.broll.job.is_some() {
            self.status = "Footage is still being picked for a section: wait for it to finish.".into();
            return;
        }
        let mut said = Vec::new();
        // 1. The sections.
        if self.project.timeline.groups.is_empty() {
            self.build_top10();
            said.push("made the sections".to_string());
        }
        // 2. The voice: the newest transcribed sound-only recording.
        let voice: Option<MediaId> = self
            .project
            .media
            .iter()
            .rev()
            .find(|m| !m.has_video && m.has_audio && self.project.transcripts.contains_key(&m.id))
            .map(|m| m.id);
        if let Some(id) = voice {
            let placed_before = self.project.timeline.connected.len();
            self.drop_in_voice(id);
            if self.project.timeline.connected.len() > placed_before {
                said.push("dropped in the voice".into());
            }
        }
        // 3. Footage, section by section.
        let folders: Vec<String> = self.video_folders().into_iter().map(|(n, _)| n).collect();
        let tl = &self.project.timeline;
        let mut queue: Vec<(GroupId, String)> = Vec::new();
        let mut no_folder = Vec::new();
        for g in &tl.groups {
            let Some(span) = tl.group_span(g.id) else { continue };
            let has_footage = tl.connected.iter().any(|c| {
                c.lane == 1 && self.project.media(c.media).is_some_and(|m| m.has_video && !m.still) && tl.connected_start(c).is_some_and(|s| s >= span.start && s < span.end)
            });
            if has_footage {
                continue;
            }
            match match_folder(&g.name, &folders) {
                Some(f) => queue.push((g.id, f)),
                None if g.name.trim_start().starts_with('#') => no_folder.push(g.name.clone()),
                None => {}
            }
        }
        let n = queue.len();
        if n > 0 {
            said.push(format!("filling {n} section(s) with footage, one at a time"));
        }
        let mut text = if said.is_empty() { "Auto Top 10: nothing to do; every section already has footage.".to_string() } else { format!("Auto Top 10: {}.", said.join(", ")) };
        if !no_folder.is_empty() {
            let note = format!(" No footage folder found for: {}. Name a pool folder after the game (right-click a video > Move to folder).", no_folder.join(", "));
            text += &note;
            if !queue.is_empty() {
                self.broll.note = Some(note);
            }
        }
        self.status = text.clone();
        self.broll.queue = queue;
        self.next_queued_fill(ctx);
        if !no_folder.is_empty() || n == 0 {
            self.status = text;
        }
    }

    /// Start the next section waiting for footage, if any.
    pub(crate) fn next_queued_fill(&mut self, ctx: &eframe::egui::Context) {
        if self.broll.job.is_some() {
            return;
        }
        if self.broll.queue.is_empty() {
            if let Some(note) = self.broll.note.take() {
                self.status += &note;
            }
            return;
        }
        let (gid, folder) = self.broll.queue.remove(0);
        self.start_broll_fill(gid, &folder, ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders() -> Vec<String> {
        ["Metroid Dread", "Super Mario Odyssey", "Paper Mario The Thousand-Year Door", "The Legend of Zelda Tears of the Kingdom", "The Legend of Zelda Breath of the Wild", "Mario Kart 8 Deluxe", "Super Mario Bros. Wonder", "Animal Crossing - New Horizons"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    #[test]
    fn sections_find_their_game_folder() {
        let f = folders();
        let m = |s: &str| match_folder(s, &f);
        assert_eq!(m("#10 Metroid Dread").as_deref(), Some("Metroid Dread"));
        assert_eq!(m("#4 Paper Mario: TTYD").as_deref(), Some("Paper Mario The Thousand-Year Door"));
        assert_eq!(m("#1 Zelda: Tears of the Kingdom").as_deref(), Some("The Legend of Zelda Tears of the Kingdom"));
        assert_eq!(m("#2 Zelda: Breath of the Wild").as_deref(), Some("The Legend of Zelda Breath of the Wild"));
        assert_eq!(m("#6 Mario Kart 8 Deluxe").as_deref(), Some("Mario Kart 8 Deluxe"));
        assert_eq!(m("#5 Super Mario Bros. Wonder").as_deref(), Some("Super Mario Bros. Wonder"));
        assert_eq!(m("Honourable: Animal Crossing: New Horizons").as_deref(), Some("Animal Crossing - New Horizons"));
    }

    #[test]
    fn sections_without_a_folder_get_none() {
        let f = folders();
        assert_eq!(match_folder("Intro", &f), None);
        assert_eq!(match_folder("#7 Super Smash Bros. Ultimate", &f), None);
        assert_eq!(match_folder("Sponsor: JPFans", &f), None);
    }
}
