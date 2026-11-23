//! Upload text for YouTube, made from the project: chapters from the
//! timeline's sections, a description draft with the sponsor line and link,
//! and tags. What the user types (title, summary, sponsor line, link, extra
//! tags) is kept in the project so it is there next time.

use crate::project::Project;
use crate::time::Time;
use crate::timeline::Timeline;
use serde::{Deserialize, Serialize};

/// YouTube ignores chapters shorter than this.
pub const MIN_CHAPTER: f64 = 10.0;
/// YouTube's limit for all tags together, in characters.
pub const TAGS_LIMIT: usize = 500;

/// What the user typed for the upload. Empty fields are filled from the project.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Upload {
    #[serde(default)]
    pub title: String,
    /// The first lines of the description (what the video is about).
    #[serde(default)]
    pub summary: String,
    /// The sponsor's own words for the description, e.g. "Buy from Japan with no fees".
    #[serde(default)]
    pub sponsor_line: String,
    #[serde(default)]
    pub sponsor_link: String,
    /// Extra tags, separated by commas.
    #[serde(default)]
    pub tags: String,
}

impl Upload {
    pub fn is_empty(&self) -> bool {
        *self == Upload::default()
    }
}

/// `M:SS`, or `H:MM:SS` past an hour, as YouTube wants chapter times.
pub fn stamp(t: Time) -> String {
    let s = t.secs().max(0.0).floor() as u64;
    let (h, m, s) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// The chapters: one per section in storyline order (markers when there are
/// no sections). The first is moved to 0:00, and a chapter shorter than ten
/// seconds hands its start to the one after it, so YouTube takes them all.
pub fn chapters(tl: &Timeline) -> Vec<(Time, String)> {
    let mut raw: Vec<(Time, String)> = tl
        .groups_in_order()
        .into_iter()
        .map(|(g, sp)| (sp.start, if g.name.trim().is_empty() { "Section".into() } else { g.name.trim().to_string() }))
        .collect();
    if raw.is_empty() {
        raw = tl.markers.iter().filter(|m| !m.name.starts_with("Beat ") && !m.name.trim().is_empty()).map(|m| (m.at, m.name.trim().to_string())).collect();
        raw.sort_by_key(|(t, _)| *t);
    }
    let end = tl.effective_duration();
    let mut out: Vec<(Time, String)> = Vec::new();
    for (at, name) in raw {
        if let Some(last) = out.last_mut() {
            if at.secs() - last.0.secs() < MIN_CHAPTER {
                // The one before is too short: this one takes over its start.
                last.1 = name;
                continue;
            }
        }
        out.push((at, name));
    }
    if let Some(first) = out.first_mut() {
        first.0 = Time::ZERO;
    }
    // The last one too short: it becomes part of the one before.
    if out.len() > 1 && out.last().is_some_and(|(at, _)| end.secs() - at.secs() < MIN_CHAPTER) {
        out.pop();
    }
    out
}

pub fn chapters_text(tl: &Timeline) -> String {
    chapters(tl).iter().map(|(at, name)| format!("{} {name}", stamp(*at))).collect::<Vec<_>>().join("\n")
}

/// The sponsor's name, from a section called "Sponsor: JPFans" (or "Sponsored by ...").
pub fn sponsor(tl: &Timeline) -> Option<String> {
    tl.groups_in_order().into_iter().find_map(|(g, _)| {
        let n = g.name.trim();
        let lower = n.to_lowercase();
        let rest = if lower.starts_with("sponsored by") {
            &n["sponsored by".len()..]
        } else if lower.starts_with("sponsor") {
            &n["sponsor".len()..]
        } else {
            return None;
        };
        let name = rest.trim_start_matches([':', '-', ' ', '–']).trim();
        Some(if name.is_empty() { "our sponsor".to_string() } else { name.to_string() })
    })
}

/// The title to use: what was typed, or the project name made readable.
pub fn title(p: &Project) -> String {
    if !p.upload.title.trim().is_empty() {
        return p.upload.title.trim().to_string();
    }
    // "Top10-Switch" reads as "Top10 Switch"; a name with spaces keeps its dashes.
    let n = p.name.replace('_', " ");
    let n = if n.contains(' ') { n } else { n.replace('-', " ") };
    n.trim().to_string()
}

/// A section name without its rank ("#10 Metroid Dread" -> "Metroid Dread").
fn without_rank(name: &str) -> &str {
    let n = name.trim();
    let n = n.strip_prefix('#').unwrap_or(n);
    let n = n.trim_start_matches(|c: char| c.is_ascii_digit());
    let n = n.trim_start_matches(['.', ':', ')', '-', ' ']);
    if n.len() < name.trim().len() { n.trim() } else { name.trim() }
}

const NOT_TAGS: &[&str] = &["intro", "outro", "section", "honorable mentions", "honourable mentions", "end", "ending", "conclusion"];

/// Tags: the title, every section's subject (games in a list video), the
/// extra tags typed, and the channel. Kept under YouTube's 500 characters.
pub fn tags(p: &Project) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    all.push(title(p));
    for t in p.upload.tags.split(',') {
        all.push(t.trim().to_string());
    }
    for (g, _) in p.timeline.groups_in_order() {
        let lower = g.name.trim().to_lowercase();
        if lower.starts_with("sponsor") || NOT_TAGS.contains(&lower.as_str()) {
            continue;
        }
        all.push(without_rank(&g.name).to_string());
    }
    all.push("Anton Retro".into());
    let mut out: Vec<String> = Vec::new();
    let mut used = 0;
    for t in all {
        let t = t.replace(['<', '>', ','], "").trim().to_string();
        if t.is_empty() || out.iter().any(|o| o.eq_ignore_ascii_case(&t)) {
            continue;
        }
        // YouTube counts the commas between tags.
        let cost = t.len() + usize::from(!out.is_empty());
        if used + cost > TAGS_LIMIT {
            continue;
        }
        used += cost;
        out.push(t);
    }
    out
}

/// The description draft: summary, sponsor line with its link, chapters.
pub fn description(p: &Project) -> String {
    let mut parts: Vec<String> = Vec::new();
    let summary = p.upload.summary.trim();
    parts.push(if summary.is_empty() { format!("{}. Which one is your favourite? Tell me in the comments!", title(p)) } else { summary.to_string() });
    let link = p.upload.sponsor_link.trim();
    let line = p.upload.sponsor_line.trim();
    if let Some(name) = sponsor(&p.timeline).or_else(|| (!link.is_empty()).then(|| "our sponsor".to_string())) {
        let mut s = format!("Thanks to {name} for sponsoring this video!");
        if !line.is_empty() {
            s += " ";
            s += line;
        }
        s += "\n";
        s += if link.is_empty() { "[sponsor link]" } else { link };
        parts.push(s);
    }
    let ch = chapters_text(&p.timeline);
    if !ch.is_empty() {
        parts.push(format!("Chapters:\n{ch}"));
    }
    parts.join("\n\n")
}

/// Title, description and tags in one block, ready to paste.
pub fn all_text(p: &Project) -> String {
    format!("TITLE\n{}\n\nDESCRIPTION\n{}\n\nTAGS\n{}", title(p), description(p), tags(p).join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::Timeline;

    fn timeline(sections: &[(&str, f64)]) -> Timeline {
        let mut tl = Timeline::default();
        for (name, len) in sections {
            let id = tl.append(1, name, Time::ZERO, Time::from_secs(*len), Time::from_secs(*len)).unwrap();
            tl.make_group(name, &[id]).unwrap();
        }
        tl
    }

    #[test]
    fn chapters_follow_sections() {
        let tl = timeline(&[("Intro", 40.0), ("#10 Metroid Dread", 95.0), ("Sponsor: JPFans", 60.0), ("#1 Breath of the Wild", 3700.0)]);
        assert_eq!(chapters_text(&tl), "0:00 Intro\n0:40 #10 Metroid Dread\n2:15 Sponsor: JPFans\n3:15 #1 Breath of the Wild");
        assert_eq!(sponsor(&tl).as_deref(), Some("JPFans"));
    }

    #[test]
    fn short_sections_join_the_next() {
        let tl = timeline(&[("Cold open", 4.0), ("Intro", 30.0), ("Main", 3600.0), ("End card", 5.0)]);
        let ch = chapters(&tl);
        assert_eq!(ch.iter().map(|c| c.1.as_str()).collect::<Vec<_>>(), ["Intro", "Main"]);
        assert_eq!(ch[0].0, Time::ZERO);
        assert_eq!(stamp(ch[1].0), "0:34");
        assert_eq!(stamp(Time::from_secs(3725.0)), "1:02:05");
    }

    #[test]
    fn description_and_tags() {
        let mut p = Project::default();
        p.name = "Top10-Switch".into();
        p.timeline = timeline(&[("Intro", 40.0), ("#10 Metroid Dread", 95.0), ("Sponsor: JPFans", 60.0), ("Honorable Mentions", 60.0), ("Outro", 20.0)]);
        p.upload.sponsor_link = "https://example.com/jp".into();
        let d = description(&p);
        assert!(d.contains("Thanks to JPFans for sponsoring this video!\nhttps://example.com/jp"), "{d}");
        assert!(d.contains("Chapters:\n0:00 Intro"));
        assert_eq!(tags(&p), ["Top10 Switch", "Metroid Dread", "Anton Retro"]);
    }
}
