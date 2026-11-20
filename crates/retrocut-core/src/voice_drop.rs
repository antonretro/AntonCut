//! Voice drop-in: one long voiceover recording, cut into its script's
//! sections and put in the matching sections of the timeline.
//!
//! The recording's transcript (word times from the captions engine) is
//! searched, in order, for the first words of each section of the script
//! ("# 10. Metroid Dread" and what is read under it). Where a section's
//! opening is said, its part starts; it runs to the next section's start.
//! Retakes of a line stay inside the part (the take picker sorts those).
//! Each part goes on a voice row in its section, starting a breath in,
//! and every section is then made as long as its voice.

use crate::captions::Word;
use crate::time::Time;
use crate::timeline::{lane_is_sound, ClipId, EditError, GroupId, MediaId, Timeline};
use crate::top10::parse_heading;

/// How many of a section's first words are looked for, and how many of
/// them must be heard close together for it to count as found.
const OPENING: usize = 8;
const NEEDED: usize = 5;
/// The voice row the parts go on (A3; music is on A2).
pub const VOICE_LANE: i32 = -2;

/// Words compared plainly: lower case, letters and digits only.
fn norm(w: &str) -> String {
    w.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// A section of the script found in the recording.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// The script's heading, as written ("10. Metroid Dread").
    pub heading: String,
    /// Where it starts and ends in the recording.
    pub start: Time,
    pub end: Time,
}

/// Find each script section's start in the transcript `words`, in order.
/// Sections whose opening isn't heard are left out.
pub fn find_parts(words: &[Word], script: &str) -> Vec<Part> {
    let heard: Vec<String> = words.iter().map(|w| norm(&w.text)).collect();
    let mut found: Vec<(String, usize)> = Vec::new();
    let mut from = 0;
    for (heading, body) in crate::script::sections(script) {
        if heading.is_empty() {
            continue;
        }
        let opening: Vec<String> = body.iter().map(|w| norm(w)).filter(|w| !w.is_empty()).take(OPENING).collect();
        if opening.len() < 3 {
            continue;
        }
        let need = NEEDED.min(opening.len());
        // The first place where enough of the opening is heard within a
        // dozen words, in order.
        let hit = (from..heard.len()).find(|&p| {
            let window = &heard[p..(p + OPENING + 4).min(heard.len())];
            if window.first() != opening.first() && !opening.iter().take(2).any(|o| window.first() == Some(o)) {
                return false;
            }
            let mut k = 0;
            let mut got = 0;
            for w in window {
                if let Some(i) = opening[k..].iter().position(|o| o == w) {
                    k += i + 1;
                    got += 1;
                    if k >= opening.len() {
                        break;
                    }
                }
            }
            got >= need
        });
        if let Some(p) = hit {
            found.push((heading, p));
            from = p + 1;
        }
    }
    let end_all = words.last().map_or(Time::ZERO, |w| w.end);
    found
        .iter()
        .enumerate()
        .map(|(i, (heading, p))| {
            // A part ends where the last word before the next part ends.
            let end = match found.get(i + 1) {
                Some((_, next)) if *next > 0 => words[next - 1].end,
                _ => end_all,
            };
            Part { heading: heading.clone(), start: words[*p].start, end }
        })
        .collect()
}

/// Which timeline section a script heading belongs to: the same rank
/// ("10. Metroid Dread" goes in "#10 Metroid Dread"), or else the same name.
pub fn section_for(t: &Timeline, heading: &str) -> Option<GroupId> {
    let e = parse_heading(heading);
    let groups = t.groups_in_order();
    if let Some(rank) = e.rank {
        let want = format!("#{rank} ");
        if let Some((g, _)) = groups.iter().find(|(g, _)| g.name.starts_with(&want)) {
            return Some(g.id);
        }
    }
    let name = norm(&e.title);
    groups.iter().find(|(g, _)| norm(&g.name) == name || norm(&g.name).contains(&name) && name.len() >= 4).map(|(g, _)| g.id)
}

/// What `drop_in` did, for the status line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DropIn {
    /// (heading, section) for each part placed.
    pub placed: Vec<(String, GroupId)>,
    /// Headings found in the recording that have no section.
    pub no_section: Vec<String>,
    /// Sections skipped because they already have a voice.
    pub had_voice: Vec<String>,
}

impl Timeline {
    /// Whether a section already has a voice: a voice-row clip in it, or a
    /// sound-only clip on its main row (the intro, recorded in place).
    fn section_has_voice(&self, id: GroupId, sound_only: &dyn Fn(MediaId) -> bool) -> bool {
        let Some(span) = self.group_span(id) else { return false };
        let main = self.clips[span.first..=span.last].iter().any(|c| sound_only(c.media));
        let row = self.connected.iter().any(|c| {
            lane_is_sound(c.lane) && c.sound.voice && self.connected_start(c).is_some_and(|s| s >= span.start && s < span.end)
        });
        main || row
    }

    /// Put each part of recording `media` in its section (a breath, `lead`,
    /// after the section starts, on the voice row, marked as voice), then
    /// make every section as long as its voice plus `tail`.
    pub fn drop_in_voice(&mut self, media: MediaId, name: &str, parts: &[Part], lead: Time, tail: Time, sound_only: &dyn Fn(MediaId) -> bool) -> Result<DropIn, EditError> {
        let mut done = DropIn::default();
        for p in parts {
            let Some(gid) = section_for(self, &p.heading) else {
                done.no_section.push(p.heading.clone());
                continue;
            };
            let gname = self.group(gid).map(|g| g.name.clone()).unwrap_or_default();
            if self.section_has_voice(gid, sound_only) {
                done.had_voice.push(gname);
                continue;
            }
            let span = self.group_span(gid).ok_or(EditError::NothingThere)?;
            let anchor: ClipId = self.clips[span.first].id;
            // A little before the first word and after the last, so no word is clipped.
            let pad = Time::from_secs(0.15);
            let from = if p.start > pad { p.start - pad } else { Time::ZERO };
            let len = (p.end + pad) - from;
            let id = self.connect(anchor, lead, media, name, from, len, VOICE_LANE)?;
            if let Some(s) = self.sound_mut(id) {
                s.voice = true;
            }
            done.placed.push((p.heading.clone(), gid));
        }
        for (_, gid) in &done.placed {
            self.fit_section_to_voice(*gid, tail)?;
        }
        Ok(done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str, at: f64) -> Word {
        Word { text: text.into(), start: Time::from_secs(at), end: Time::from_secs(at + 0.3) }
    }

    fn said(text: &str, from: f64) -> Vec<Word> {
        text.split_whitespace().enumerate().map(|(i, t)| w(t, from + i as f64 * 0.4)).collect()
    }

    const SCRIPT: &str = "# Intro\nThe Nintendo Switch is now over eight years old and its library is complete.\n\n\
        # 10. Metroid Dread\n[On screen: Critics 88]\nStarting off the list is Metroid Dread, a 2D Metroid game that was long overdue.\n\n\
        # 9. Super Mario Galaxy\nNext up is Super Mario Galaxy one and two, the best 3D platformers ever made.";

    #[test]
    fn each_section_starts_where_its_opening_is_said_retakes_included() {
        let mut words = said("The Nintendo Switch is now over eight years old and its library is complete", 0.0);
        // A false start and a retake of #10's first line.
        words.extend(said("Starting off the list is uh", 10.0));
        words.extend(said("Starting off the list is Metroid Dread a 2D Metroid game that was long overdue", 14.0));
        words.extend(said("Next up is Super Mario Galaxy one and two the best 3D platformers", 30.0));
        let parts = find_parts(&words, SCRIPT);
        assert_eq!(parts.len(), 3, "{parts:?}");
        assert_eq!(parts[0].heading, "Intro");
        assert!((parts[0].start.secs() - 0.0).abs() < 1e-6);
        // #10 starts at the first take, and keeps the retake.
        assert_eq!(parts[1].heading, "10. Metroid Dread");
        assert!((parts[1].start.secs() - 10.0).abs() < 1e-6, "{:?}", parts[1]);
        assert!((parts[1].end.secs() - 19.9).abs() < 1e-6, "{:?}", parts[1]);
        assert!((parts[2].start.secs() - 30.0).abs() < 1e-6);
    }

    #[test]
    fn a_section_not_said_is_left_out() {
        let words = said("Next up is Super Mario Galaxy one and two the best 3D platformers", 5.0);
        let parts = find_parts(&words, SCRIPT);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].heading, "9. Super Mario Galaxy");
    }

    #[test]
    fn parts_go_in_their_sections_and_the_sections_fit() {
        let mut t = Timeline::default();
        let slot = |t: &mut Timeline, name: &str| {
            let id = t.append(1, "Footage slot", Time::ZERO, Time::from_secs(60.0), Time::from_secs(3600.0)).unwrap();
            t.make_group(name, &[id]).unwrap();
        };
        slot(&mut t, "Intro");
        slot(&mut t, "#10 Metroid Dread");
        slot(&mut t, "#9 Super Mario Galaxy 1 + 2");
        let parts = vec![
            Part { heading: "10. Metroid Dread".into(), start: Time::from_secs(10.0), end: Time::from_secs(25.0) },
            Part { heading: "9. Super Mario Galaxy".into(), start: Time::from_secs(30.0), end: Time::from_secs(52.0) },
            Part { heading: "Sponsor".into(), start: Time::from_secs(60.0), end: Time::from_secs(70.0) },
        ];
        let done = t.drop_in_voice(7, "voice.wav", &parts, Time::from_secs(1.0), Time::from_secs(1.0), &|_| false).unwrap();
        assert_eq!(done.placed.len(), 2);
        assert_eq!(done.no_section, vec!["Sponsor".to_string()]);
        let dread = t.groups_in_order().iter().find(|(g, _)| g.name.starts_with("#10")).map(|(_, s)| (s.end - s.start).secs()).unwrap();
        // 1 s lead + 15.3 s of voice + 1 s tail.
        assert!((dread - 17.3).abs() < 0.01, "{dread}");
        let voice = t.connected.iter().find(|c| c.lane == VOICE_LANE).unwrap();
        assert!(voice.sound.voice);
        assert!((voice.source_in.secs() - 9.85).abs() < 1e-6);
    }
}
