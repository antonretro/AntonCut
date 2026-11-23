//! A saved sponsor block: the sponsor's name, the read, a logo, the link
//! and a lower third, saved once and dropped into any video as a section of
//! its own ("Sponsor: JPFans") with a chapter marker, the logo in the
//! corner and the lower third with the link. Its read goes into the script
//! under its own heading, ready for the Prompter.

use crate::motion::Transform;
use crate::time::Time;
use crate::timeline::{ClipId, EditError, GroupId, Timeline};
use crate::titles::TitleLook;
use crate::MediaId;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sponsor {
    pub name: String,
    /// What is said, for the script and the Prompter.
    pub read: String,
    /// A picture of the logo (a PNG with a see-through background is best).
    pub logo: Option<PathBuf>,
    pub link: String,
    /// One line for the description, e.g. "Buy from Japan with no hidden fees".
    pub line: String,
    /// The lower third's words; empty: the name over the link.
    pub lower: String,
}

/// Words a second when reading aloud, for the section's first length.
const READ_PACE: f64 = 2.6;

impl Sponsor {
    pub fn section_name(&self) -> String {
        format!("Sponsor: {}", self.name.trim())
    }

    /// The lower third's text: what was typed, or the name over the link.
    pub fn lower_text(&self) -> String {
        if !self.lower.trim().is_empty() {
            return self.lower.trim().to_string();
        }
        let link = self.link.trim().trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/');
        if link.is_empty() { self.name.trim().to_string() } else { format!("{}\n{link}", self.name.trim()) }
    }

    /// How long the read takes, roughly: the section's first length.
    pub fn read_len(&self) -> Time {
        let words = self.read.split_whitespace().count() as f64;
        Time::from_secs((words / READ_PACE + 2.0).max(10.0).round())
    }

    /// The script with this sponsor's read under its own heading, put just
    /// before the heading called `before` (the section after it), or at the
    /// end. Unchanged when the script already has this sponsor's heading.
    pub fn into_script(&self, script: &str, before: Option<&str>) -> String {
        let heading = format!("# {}", self.section_name());
        if script.lines().any(|l| l.trim().eq_ignore_ascii_case(&heading)) {
            return script.to_string();
        }
        let block = format!("{heading}\n{}", if self.read.trim().is_empty() { "[The sponsor read.]" } else { self.read.trim() });
        // "# 5. Wonder" in the script is the section "#5 Wonder".
        let plain = |s: &str| s.trim().trim_start_matches('#').trim_start().trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches(['.', ':', ')', '-', ' ']).trim().to_lowercase();
        let matches = |l: &str, name: &str| l.trim_start().starts_with('#') && plain(l) == plain(name) && crate::shorts::rank(l.trim_start_matches('#')) == crate::shorts::rank(name);
        if let Some(name) = before {
            let lines: Vec<&str> = script.lines().collect();
            if let Some(i) = lines.iter().position(|l| matches(l, name)) {
                let mut out = lines[..i].join("\n");
                if !out.is_empty() {
                    out.push_str("\n\n");
                }
                out.push_str(&block);
                out.push_str("\n\n");
                out.push_str(&lines[i..].join("\n"));
                return out;
            }
        }
        if script.trim().is_empty() { block } else { format!("{}\n\n{block}", script.trim_end()) }
    }
}

/// What the sponsor block is made of in a project.
#[derive(Clone, Debug)]
pub struct Parts {
    /// A placeholder that runs as long as needed (a generated background).
    pub slot_media: MediaId,
    pub logo_media: Option<MediaId>,
    pub lower_look: TitleLook,
}

/// What `insert_sponsor` made.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    pub group: GroupId,
    pub slot: ClipId,
    pub start: Time,
    pub len: Time,
}

/// Long enough to never run out when a placeholder grows.
const FOREVER: f64 = 24.0 * 3600.0;

/// The logo: small, in the top right corner.
pub fn logo_place() -> Transform {
    Transform { pos: [0.36, -0.36], scale: 0.18, ..Default::default() }
}

impl Timeline {
    /// Where a sponsor block goes for a playhead at `at`: the section edge
    /// nearest to it (or the clip edge, with no sections). A storyline index.
    pub fn sponsor_index(&self, at: Time) -> usize {
        let spans = self.spans();
        let mut edges: Vec<(Time, usize)> = if self.groups.is_empty() {
            spans.iter().map(|s| (s.start, s.index)).collect()
        } else {
            self.groups_in_order().into_iter().map(|(_, g)| (g.start, g.first)).collect()
        };
        edges.push((self.storyline_duration(), spans.len()));
        edges.into_iter().min_by_key(|(t, _)| if *t > at { *t - at } else { at - *t }).map_or(0, |(_, i)| i)
    }

    /// Put a sponsor section in at storyline `index`: a placeholder slot as
    /// long as the read, grouped as "Sponsor: Name", a chapter marker at its
    /// start, the logo in the corner and the lower third. What comes after
    /// moves later; nothing is cut or covered.
    pub fn insert_sponsor(&mut self, index: usize, s: &Sponsor, parts: &Parts) -> Result<Made, EditError> {
        let len = s.read_len();
        let index = index.min(self.clips.len());
        let start = self.spans().get(index).map_or(self.storyline_duration(), |sp| sp.start);
        let slot = self.insert(index, parts.slot_media, "Sponsor slot", Time::ZERO, len, Time::from_secs(FOREVER))?;
        let group = self.make_group(&s.section_name(), &[slot])?;
        self.add_marker(start, &s.section_name(), 3);
        if let Some(logo) = parts.logo_media {
            let name = s.logo.as_ref().and_then(|p| p.file_name()).map_or("Logo".into(), |n| n.to_string_lossy().into_owned());
            // Above any footage laid over the slot (V2), so it is never hidden.
            let id = self.connect(slot, Time::ZERO, logo, &name, Time::ZERO, len, 2)?;
            if let Some(c) = self.connected.iter_mut().find(|c| c.id == id) {
                c.motion.base = logo_place();
            }
        }
        let lower_at = Time::from_secs(1.0).min(len);
        let lower_len = Time::from_secs(6.0).min(len - lower_at);
        if lower_len > Time::ZERO {
            self.add_title(start + lower_at, lower_len, &s.lower_text(), parts.lower_look.clone())?;
        }
        Ok(Made { group, slot, start, len })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jp() -> Sponsor {
        Sponsor { name: "JPFans".into(), read: "word ".repeat(78), link: "https://jpfans.example/anton".into(), ..Default::default() }
    }

    #[test]
    fn lower_third_and_length() {
        let s = jp();
        assert_eq!(s.lower_text(), "JPFans\njpfans.example/anton");
        assert_eq!(s.read_len(), Time::from_secs(32.0));
        assert_eq!(Sponsor::default().read_len(), Time::from_secs(10.0));
    }

    #[test]
    fn the_read_goes_before_the_next_section_in_the_script() {
        let s = jp();
        let script = "# Intro\nHi.\n\n# 6. Mario Kart 8 Deluxe\nFast.\n\n# 5. Wonder\nFlowers.";
        let out = s.into_script(script, Some("#5 Wonder"));
        let at = out.find("# Sponsor: JPFans").unwrap();
        assert!(at > out.find("Fast.").unwrap() && at < out.find("# 5. Wonder").unwrap(), "{out}");
        // Only once.
        assert_eq!(s.into_script(&out, Some("#5 Wonder")), out);
        assert!(s.into_script("# Intro\nHi.", None).ends_with(&format!("\n\n# Sponsor: JPFans\n{}", s.read.trim())));
    }

    #[test]
    fn a_sponsor_section_goes_in_between_sections() {
        let s = Time::from_secs;
        let mut t = Timeline::default();
        let a = t.append(1, "a", s(0.0), s(30.0), s(30.0)).unwrap();
        let b = t.append(1, "b", s(0.0), s(30.0), s(30.0)).unwrap();
        t.make_group("#6 Mario Kart", &[a]).unwrap();
        t.make_group("#5 Wonder", &[b]).unwrap();
        // Playhead a little before the second section: the block goes there.
        let i = t.sponsor_index(s(27.0));
        assert_eq!(i, 1);
        let parts = Parts { slot_media: 9, logo_media: Some(8), lower_look: TitleLook::default() };
        let made = t.insert_sponsor(i, &jp(), &parts).unwrap();
        assert_eq!((made.start, made.len), (s(30.0), s(32.0)));
        let names: Vec<String> = t.groups_in_order().iter().map(|(g, _)| g.name.clone()).collect();
        assert_eq!(names, ["#6 Mario Kart", "Sponsor: JPFans", "#5 Wonder"]);
        // The next section moved later, untouched.
        assert_eq!(t.span_of(b).unwrap().start, s(62.0));
        assert_eq!(t.markers[0].at, s(30.0));
        assert_eq!(t.connected.len(), 1);
        assert_eq!(t.titles.len(), 1);
    }
}
