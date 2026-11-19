//! The Top 10 template: one section per entry, each with a number card,
//! a slot for its voiceover and a slot for its footage.
//!
//! The list comes from the script's `#` headings ("# 10. Metroid Dread",
//! "# #9 Smash", "# Intro"...). Every heading becomes a section on the
//! storyline holding one placeholder clip (the footage slot). Entries with a
//! rank get a number card title over their first seconds. Record each
//! section's voiceover at its start, then "Fit to voice" makes every section
//! as long as what was said in it, so the footage lines up with the voice.

use crate::time::Time;
use crate::timeline::{lane_is_sound, ClipId, EditError, GroupId, MediaId, Timeline};
use crate::titles::TitleLook;

/// One line of the countdown.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// 10 down to 1; `None` for the intro, sponsor, mentions, outro...
    pub rank: Option<u32>,
    pub title: String,
}

impl Entry {
    /// "#10 Metroid Dread", or just the title when it has no rank.
    pub fn section_name(&self) -> String {
        match self.rank {
            Some(n) => format!("#{n} {}", self.title),
            None => self.title.clone(),
        }
    }

    /// "#10\nMETROID DREAD" for the number card; `None` without a rank.
    pub fn card_text(&self) -> Option<String> {
        self.rank.map(|n| format!("#{n}\n{}", self.title.to_uppercase()))
    }
}

/// Read a heading as an entry: "10. Metroid Dread", "#10 Metroid Dread",
/// "No. 10 - Metroid Dread", "Number 10: X" have rank 10; anything else
/// ("Intro", "Honorable Mentions") has none.
pub fn parse_heading(heading: &str) -> Entry {
    let h = heading.trim();
    let lower = h.to_lowercase();
    let rest = ["number ", "no. ", "no ", "#"].iter().find_map(|p| lower.starts_with(p).then(|| &h[p.len()..])).unwrap_or(h).trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty() && digits.len() <= 3 {
        let after = rest[digits.len()..].trim_start_matches(|c: char| c == '.' || c == ':' || c == ')' || c == '-' || c == '–' || c.is_whitespace());
        if let Ok(n) = digits.parse::<u32>() {
            if !after.is_empty() {
                return Entry { rank: Some(n), title: after.trim().to_string() };
            }
        }
    }
    Entry { rank: None, title: h.to_string() }
}

/// The entries of a script, one per `#` heading, in script order.
pub fn entries(script: &str) -> Vec<Entry> {
    crate::script::sections(script).into_iter().map(|(h, _)| h).filter(|h| !h.is_empty()).map(|h| parse_heading(&h)).collect()
}

/// A starting script for `n` entries: Intro, #n down to #1, Outro.
pub fn skeleton(n: u32) -> String {
    let mut out = vec!["# Intro\n[Say what the list is about.]".to_string()];
    for k in (1..=n.max(1)).rev() {
        out.push(format!("# {k}. Entry {k}\n[What makes it great.]"));
    }
    out.push("# Outro\n[Thanks for watching.]".to_string());
    out.join("\n\n")
}

/// How the template lays out each section.
#[derive(Clone, Debug)]
pub struct Layout {
    /// The footage slot placeholder: any media that can run as long as
    /// needed (a generated background).
    pub slot_media: MediaId,
    pub slot_name: String,
    /// Starting length of each section, before any voice is recorded.
    pub slot_len: Time,
    /// The number card's look and how long it shows. `None` = no cards.
    pub card: Option<(TitleLook, Time)>,
}

/// What `build` made for one entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Built {
    pub group: GroupId,
    pub slot: ClipId,
    pub card: Option<crate::titles::TitleId>,
}

/// Long enough to never run out when a placeholder grows.
const FOREVER: f64 = 24.0 * 3600.0;

impl Timeline {
    /// Add one section per entry at the end of the storyline: a footage slot
    /// clip, grouped and named, a number card for ranked entries, and a
    /// chapter marker at its start. Nothing already there moves.
    pub fn build_top10(&mut self, list: &[Entry], layout: &Layout) -> Result<Vec<Built>, EditError> {
        if list.is_empty() {
            return Err(EditError::NothingThere);
        }
        let mut out = Vec::with_capacity(list.len());
        for e in list {
            let start = self.storyline_duration();
            let slot = self.append(layout.slot_media, &layout.slot_name, Time::ZERO, layout.slot_len, Time::from_secs(FOREVER))?;
            let name = e.section_name();
            let group = self.make_group(&name, &[slot])?;
            let card = match (&layout.card, e.card_text()) {
                (Some((look, len)), Some(text)) => Some(self.add_title(start, (*len).min(layout.slot_len), &text, look.clone())?),
                _ => None,
            };
            self.add_marker(start, &name, 0);
            out.push(Built { group, slot, card });
        }
        Ok(out)
    }

    /// Where the sound recorded in a section ends, measured from the
    /// section's start: the latest end of any sound-row clip that starts
    /// inside it. `None` if nothing was recorded there.
    pub fn section_voice_end(&self, id: GroupId) -> Option<Time> {
        let span = self.group_span(id)?;
        self.connected
            .iter()
            .filter(|c| lane_is_sound(c.lane))
            .filter_map(|c| Some((self.connected_start(c)?, c.duration)))
            .filter(|(at, _)| *at >= span.start && *at < span.end)
            .map(|(at, len)| at + len - span.start)
            .max()
    }

    /// Make a section exactly as long as its voice plus `tail`, by moving
    /// the end of its last clip. Later sections move with it; nothing is
    /// cut from them. Returns the section's new length, or `None` when no
    /// voice was recorded in it (it is left alone).
    pub fn fit_section_to_voice(&mut self, id: GroupId, tail: Time) -> Result<Option<Time>, EditError> {
        let Some(voice) = self.section_voice_end(id) else { return Ok(None) };
        let span = self.group_span(id).ok_or(EditError::NothingThere)?;
        let want = voice + tail;
        let delta = want - (span.end - span.start);
        if delta != Time::ZERO {
            let last = self.clips[span.last].id;
            self.trim_end(last, delta)?;
        }
        // The number card never outlasts its section.
        let ids: Vec<ClipId> = self.group(id).map(|g| g.clips.clone()).unwrap_or_default();
        let lens: std::collections::HashMap<ClipId, Time> = self.clips.iter().map(|c| (c.id, c.duration)).collect();
        for t in self.titles.iter_mut().filter(|t| ids.contains(&t.anchor)) {
            if let Some(len) = lens.get(&t.anchor) {
                if t.offset + t.duration > *len {
                    t.duration = (*len - t.offset).max(Time::from_secs(0.1));
                }
            }
        }
        Ok(Some(want))
    }

    /// Fit every section that has voice in it. Returns how many changed.
    pub fn fit_all_sections_to_voice(&mut self, tail: Time) -> Result<usize, EditError> {
        let ids: Vec<GroupId> = self.groups_in_order().into_iter().map(|(g, _)| g.id).collect();
        let mut n = 0;
        for id in ids {
            if self.fit_section_to_voice(id, tail)?.is_some() {
                n += 1;
            }
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(x: f64) -> Time {
        Time::from_secs(x)
    }

    #[test]
    fn headings_become_entries() {
        assert_eq!(parse_heading("10. Metroid Dread"), Entry { rank: Some(10), title: "Metroid Dread".into() });
        assert_eq!(parse_heading("#9 Super Smash Bros. Ultimate").rank, Some(9));
        assert_eq!(parse_heading("No. 3 - Super Mario Odyssey").title, "Super Mario Odyssey");
        assert_eq!(parse_heading("Number 1: Tears of the Kingdom").rank, Some(1));
        assert_eq!(parse_heading("Honorable Mentions").rank, None);
        assert_eq!(parse_heading("2026 Recap").rank, None, "a year is not a rank");
        let list = entries("intro text\n# Intro\nhi\n## 10. Metroid Dread\nwords\n# Outro\nbye");
        assert_eq!(list.iter().map(Entry::section_name).collect::<Vec<_>>(), ["Intro", "#10 Metroid Dread", "Outro"]);
        assert_eq!(entries(&skeleton(3)).len(), 5);
    }

    fn layout(card: bool) -> Layout {
        Layout { slot_media: 99, slot_name: "Footage slot".into(), slot_len: s(8.0), card: card.then(|| (TitleLook::default(), s(3.0))) }
    }

    #[test]
    fn builds_one_section_per_entry_after_what_is_there() {
        let mut t = Timeline::default();
        let keep = t.append(1, "old", Time::ZERO, s(5.0), s(5.0)).unwrap();
        let list = entries("# Intro\n# 2. B\n# 1. A");
        let built = t.build_top10(&list, &layout(true)).unwrap();
        assert_eq!(built.len(), 3);
        assert_eq!(t.clips[0].id, keep, "what was there stays first");
        let names: Vec<String> = t.groups_in_order().iter().map(|(g, _)| g.name.clone()).collect();
        assert_eq!(names, ["Intro", "#2 B", "#1 A"]);
        assert!(built[0].card.is_none() && built[1].card.is_some());
        assert_eq!(t.title(built[1].card.unwrap()).unwrap().text, "#2\nB");
        assert_eq!(t.markers.len(), 3);
        assert_eq!(t.group_span(built[1].group).unwrap().start, s(13.0));
        t.check().unwrap();
    }

    #[test]
    fn fit_to_voice_ripples_later_sections_without_cutting() {
        let mut t = Timeline::default();
        let built = t.build_top10(&entries("# 2. B\n# 1. A"), &layout(true)).unwrap();
        // 12.5 s of voice in the first section, 3 s in the second.
        t.connect(built[0].slot, Time::ZERO, 50, "vo1", Time::ZERO, s(12.5), -1).unwrap();
        t.connect(built[1].slot, s(0.2), 51, "vo2", Time::ZERO, s(3.0), -1).unwrap();
        // A picture over it is not voice.
        t.connect(built[0].slot, Time::ZERO, 52, "pic", Time::ZERO, s(20.0), 1).unwrap();
        assert_eq!(t.section_voice_end(built[0].group), Some(s(12.5)));
        assert_eq!(t.fit_all_sections_to_voice(s(0.5)).unwrap(), 2);
        let a = t.group_span(built[0].group).unwrap();
        let b = t.group_span(built[1].group).unwrap();
        assert_eq!(a.end - a.start, s(13.0));
        assert_eq!(b.start, s(13.0));
        assert_eq!(b.end - b.start, s(3.7));
        // The second voice moved with its section, untouched.
        let vo2 = t.connected.iter().find(|c| c.name == "vo2").unwrap();
        assert_eq!(t.connected_start(vo2), Some(s(13.2)));
        assert_eq!(vo2.duration, s(3.0));
        // The 3 s card still fits in the shortened second section.
        assert_eq!(t.title(built[1].card.unwrap()).unwrap().duration, s(3.0));
        t.check().unwrap();
    }

    #[test]
    fn a_section_without_voice_is_left_alone() {
        let mut t = Timeline::default();
        let built = t.build_top10(&entries("# 1. A"), &layout(false)).unwrap();
        assert_eq!(t.fit_section_to_voice(built[0].group, s(0.5)).unwrap(), None);
        assert_eq!(t.storyline_duration(), s(8.0));
    }
}
