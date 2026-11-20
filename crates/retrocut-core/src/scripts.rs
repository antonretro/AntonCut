//! Scripts: one-click routines that each do a few set edits for you.
//!
//! Each one is listed in [`BUILT_IN`] and run by [`Timeline::run_script`].
//!
//! The first one is "Intro fade", the way Anthony starts his videos (worked
//! out from his Top 10 Switch project, the "Quick Fade" version he kept):
//!
//! - half a second of black goes in at the very start, so everything,
//!   the voice included, starts half a second later;
//! - the first picture fades in from that black and is fully in at 0.38 s;
//! - music that started with the video comes in halfway through the black
//!   (0.25 s), a beat before the voice.
//!
//! A script is one undo step, so Ctrl+Z takes the whole thing back.

use crate::motion::{Ease, Keyframe, Motion};
use crate::time::Time;
use crate::timeline::{lane_is_sound, ClipId, Connected, EditError, MediaId, Timeline};

/// A script as the Scripts tab shows it.
pub struct ScriptInfo {
    pub id: &'static str,
    pub name: &'static str,
    /// One line on what it does.
    pub about: &'static str,
    /// What it changes, step by step, in plain words.
    pub steps: &'static [&'static str],
    /// What to say when there is nothing for it to work on.
    pub needs: &'static str,
}

/// The scripts that come with AntonCut, in the order the tab shows them.
pub const BUILT_IN: &[ScriptInfo] = &[
    ScriptInfo {
        id: "quantize",
        name: "Quantize",
        about: "Aligns overlay and title edges to whole project frames.",
        steps: &[
            "Rounds the edges of selected overlays and titles to the closest frame",
            "With no selection, lines up edges within one frame of the playhead",
            "Leaves main track and separate audio clips in place",
        ],
        needs: "Select an overlay or title, or put the playhead at the cut.",
    },
    ScriptInfo {
        id: "intro_fade",
        name: "Intro fade",
        about: "Starts the video from black: the picture fades in, the music comes in, then your voice.",
        steps: &[
            "Adds 0.5 s of black at the very start",
            "Fades the first picture in from black (fully in at 0.38 s)",
            "Brings the music in at 0.25 s, just before your voice",
        ],
        needs: "Put your voice or a clip on the timeline first.",
    },
    ScriptInfo {
        id: "impact_entrance",
        name: "Impact entrance",
        about: "Two titles crash into each other in the middle and bounce apart; one title drops in and bounces.",
        steps: &[
            "Uses the selected titles, or the titles at the playhead",
            "The upper title drops in from above, the lower one shoots up from below",
            "Same timing for both (0.7 s), so they hit in the middle and bounce",
        ],
        needs: "Select one or two titles, or put the playhead on them.",
    },
    ScriptInfo {
        id: "outro_fade",
        name: "Outro fade",
        about: "Ends the video on black: the last picture and the music fade out together.",
        steps: &["Fades the last picture out to black over the last second", "Fades out music that runs to the end over 2 s"],
        needs: "Put a clip on the timeline first.",
    },
    ScriptInfo {
        id: "short_loop",
        name: "Short infinite loop",
        about: "Makes a Short loop back into its start without a jump, so it plays round and round.",
        steps: &[
            "Adds the second before your first clip to the end, when the file has it",
            "Otherwise repeats the first second at the end",
        ],
        needs: "Put a clip on the timeline first.",
    },
    ScriptInfo {
        id: "music_under_voice",
        name: "Music under voice",
        about: "Keeps your voice clear: music goes down and dips further while you talk.",
        steps: &["Music to -20 dB or lower", "Music ducks under your voice", "Voice at full volume"],
        needs: "Put some sound on the timeline first.",
    },
    ScriptInfo {
        id: "youtube_sound",
        name: "YouTube sound",
        about: "Gets the sound ready for YouTube: clear voice, gentle clean-up, right loudness.",
        steps: &["Voice clarity and light noise removal", "Music ducked under speech", "Loudness set for the web (-14 LUFS)"],
        needs: "Put some sound on the timeline first.",
    },
    ScriptInfo {
        id: "soft_music",
        name: "Soft music edges",
        about: "No more music that starts or stops dead: each music clip fades in and out.",
        steps: &["Fades every music clip in over 1 s", "Fades every music clip out over 2 s"],
        needs: "There is no music on a sound row yet.",
    },
    ScriptInfo {
        id: "mute_broll",
        name: "Mute B-roll",
        about: "Silences every clip on the picture rows above, so only your voice and music play.",
        steps: &["Mutes the sound of all clips on V2 and up"],
        needs: "There are no clips on V2 or above.",
    },
    ScriptInfo {
        id: "chapters",
        name: "Chapters from sections",
        about: "Puts a marker at the start of each section, ready to export as YouTube chapters.",
        steps: &["One marker per section, named after it", "Skips places that already have a marker"],
        needs: "Make some sections first (Sections panel or Top 10 from script).",
    },
    ScriptInfo {
        id: "breathing_room",
        name: "Breathing room",
        about: "Gives each section change room to breathe: your voice ends, the footage plays on, a transition, then the next game shows before you talk.",
        steps: &[
            "At every section change, adds 2 s (1 s + 1 s) between your voice lines",
            "The footage from before keeps playing for the first second",
            "A cross dissolve into the next section's footage, which plays a second before your voice",
            "Markers after it move along; running it again changes nothing",
        ],
        needs: "Make at least two sections first (Sections panel or Top 10 from script).",
    },
];

/// The name of the room [`Timeline::breathing_room`] puts in, so a second
/// run can tell it is already there.
pub const BREATHING_CLIP: &str = "Breathing room";

/// The script with this id.
pub fn info(id: &str) -> Option<&'static ScriptInfo> {
    BUILT_IN.iter().find(|s| s.id == id)
}

/// The impact entrance the script gives titles.
pub const IMPACT: crate::titles::Impact = crate::titles::Impact { from_above: true, travel: 0.45, secs: 0.7, bounce: 0.8 };

/// Lengths used by the other scripts.
const OUTRO: f64 = 1.0;
const OUTRO_MUSIC: f32 = 2.0;
const LOOP: f64 = 1.0;

impl Timeline {
    /// Run a built-in script. `black` is a black background media item (for
    /// Intro fade); `is_picture` says whether a media item has a picture.
    /// Returns a line for the status bar. `NothingThere` means there was
    /// nothing for the script to work on (see [`ScriptInfo::needs`]).
    pub fn run_script(&mut self, id: &str, black: MediaId, is_picture: impl Fn(MediaId) -> bool) -> Result<String, EditError> {
        self.run_script_on(id, black, is_picture, &[], Time::ZERO)
    }

    /// [`Timeline::run_script`] for scripts that work on what is picked:
    /// `selected` ids (clips or titles) and the playhead.
    pub fn run_script_on(&mut self, id: &str, black: MediaId, is_picture: impl Fn(MediaId) -> bool, selected: &[u64], playhead: Time) -> Result<String, EditError> {
        let plural = |n: usize| if n == 1 { "" } else { "s" };
        match id {
            "intro_fade" => self.intro_fade(black, is_picture, &IntroFade::default()).map(|d| d.summary()),
            "impact_entrance" => self.impact_entrance(selected, playhead, &IMPACT),
            "outro_fade" => self.outro_fade(is_picture),
            "short_loop" => self.short_loop(),
            "music_under_voice" => {
                self.needs_sound()?;
                crate::sound::balance_music_and_voice(self);
                Ok("Music under voice: music down and ducking under your voice".into())
            }
            "youtube_sound" => {
                self.needs_sound()?;
                crate::sound::auto_youtube_master(self);
                Ok("YouTube sound: voice clarity, music ducked, loudness -14 LUFS".into())
            }
            "soft_music" => {
                let mut n = 0;
                for c in self.connected.iter_mut().filter(|c| lane_is_sound(c.lane) && !c.linked) {
                    c.sound.fade_in = c.sound.fade_in.max(1.0);
                    c.sound.fade_out = c.sound.fade_out.max(2.0);
                    n += 1;
                }
                if n == 0 {
                    return Err(EditError::NothingThere);
                }
                Ok(format!("Soft music edges: {n} music clip{} fade in and out", plural(n)))
            }
            "mute_broll" => {
                let mut n = 0;
                for c in self.connected.iter_mut().filter(|c| c.lane > 0) {
                    c.sound.mute = true;
                    n += 1;
                }
                if n == 0 {
                    return Err(EditError::NothingThere);
                }
                Ok(format!("Mute B-roll: {n} clip{} on V2 and up muted", plural(n)))
            }
            "breathing_room" => self.breathing_room(black, is_picture, Time::from_secs(1.0)),
            "chapters" => {
                let starts: Vec<(Time, String)> = self.groups_in_order().iter().map(|(g, span)| (span.start, g.name.clone())).collect();
                if starts.is_empty() {
                    return Err(EditError::NothingThere);
                }
                let mut n = 0;
                for (at, name) in starts {
                    if !self.markers.iter().any(|m| (m.at - at).secs().abs() < 0.1) {
                        self.add_marker(at, &name, 0);
                        n += 1;
                    }
                }
                Ok(format!("Chapters: {n} marker{} added", plural(n)))
            }
            _ => Err(EditError::NothingThere),
        }
    }

    /// Impact entrance on the selected titles, or else the ones showing at
    /// the playhead (captions left out). Upper titles drop in from above,
    /// lower ones shoot up from below, all with the same timing, so a pair
    /// meets in the middle and bounces apart. One title comes from above.
    pub fn impact_entrance(&mut self, selected: &[u64], playhead: Time, impact: &crate::titles::Impact) -> Result<String, EditError> {
        let mut ids: Vec<u64> = self.titles.iter().filter(|t| !t.is_caption && selected.contains(&t.id)).map(|t| t.id).collect();
        if ids.is_empty() {
            ids = self
                .titles
                .iter()
                .filter(|t| !t.is_caption)
                .filter(|t| self.title_start(t).is_some_and(|s| s <= playhead && playhead < s + t.duration))
                .map(|t| t.id)
                .collect();
        }
        if ids.is_empty() {
            return Err(EditError::NothingThere);
        }
        // Top of the frame first (y grows downwards).
        let y = |t: &Timeline, id: u64| t.titles.iter().find(|x| x.id == id).map_or(0.0, |x| x.look.pos[1]);
        ids.sort_by(|a, b| y(self, *a).total_cmp(&y(self, *b)));
        let n = ids.len();
        let above = n.div_ceil(2).max(1).min(if n == 1 { 1 } else { n - 1 });
        for (i, id) in ids.iter().enumerate() {
            let t = self.titles.iter_mut().find(|t| t.id == *id).expect("listed above");
            let i = crate::titles::Impact { from_above: i < above, ..*impact };
            t.look.keys = i.keys();
            t.look.impact = Some(i);
            t.look.anim = crate::titles::Anim::None;
        }
        Ok(match n {
            1 => "Impact entrance: the title drops in and bounces".to_string(),
            2 => "Impact entrance: the titles hit in the middle and bounce apart".to_string(),
            _ => format!("Impact entrance: {above} title(s) from above, {} from below", n - above),
        })
    }

    fn needs_sound(&self) -> Result<(), EditError> {
        if self.clips.is_empty() && !self.connected.iter().any(|c| lane_is_sound(c.lane)) {
            return Err(EditError::NothingThere);
        }
        Ok(())
    }

    /// Whether a Short loop tail is already on the end.
    pub fn has_short_loop(&self) -> bool {
        self.clips.last().is_some_and(|c| c.name.ends_with("(Loop Pre-Roll)") || c.name.ends_with("(Loop)"))
    }

    fn short_loop(&mut self) -> Result<String, EditError> {
        if self.clips.is_empty() {
            return Err(EditError::NothingThere);
        }
        if self.apply_preroll_loop(LOOP).is_ok() {
            return Ok("Short infinite loop: the second before your first clip now ends the video".into());
        }
        self.append_seamless_loop_tail(Time::from_secs(LOOP))?;
        Ok("Short infinite loop: the first second repeats at the end".into())
    }

    /// The last picture fades out to black over the last second; music
    /// still playing at the end fades out over two (music that ran on past
    /// the end is cut at the end first, so its fade is heard). The end is
    /// where the main row ends, or the End Line if that comes first.
    fn outro_fade(&mut self, is_picture: impl Fn(MediaId) -> bool) -> Result<String, EditError> {
        let mut end = self.storyline_duration();
        if let Some(e) = self.export_end.filter(|e| *e > Time::ZERO && *e < end) {
            end = e;
        }
        if end <= Time::ZERO {
            return Err(EditError::NothingThere);
        }
        // Clips playing at the end, with how far into them the end falls.
        let at_end = |t: &Timeline, c: &Connected| {
            let s = t.connected_start(c)?;
            (s < end - Time::from_secs(0.05) && s + c.duration >= end - Time::from_secs(0.1)).then(|| (end - s).min(c.duration))
        };
        let top = self.connected.iter().filter(|c| c.lane > 0 && is_picture(c.media)).filter_map(|c| Some((c.lane, c.id, at_end(self, c)?))).max_by_key(|x| x.0);
        let fade = Time::from_secs(OUTRO);
        let fade_out = |m: &mut Motion, len: Time| {
            let from = if len > fade { len - fade } else { Time::ZERO };
            let shown = m.at(from.secs());
            let gone = crate::motion::Transform { opacity: 0.0, ..m.at(len.secs()) };
            if m.keys.is_empty() {
                m.base = shown;
            }
            m.keys.retain(|k| k.at < from);
            m.keys.push(Keyframe { at: from, value: shown, ease: Ease::EaseInOut });
            m.keys.push(Keyframe { at: len, value: gone, ease: Ease::EaseInOut });
        };
        let mut picture = false;
        if let Some((_, id, len)) = top {
            let c = self.connected.iter_mut().find(|c| c.id == id).expect("found above");
            fade_out(&mut c.motion, len);
            picture = true;
        } else if let Some(c) = self.clips.last_mut().filter(|c| is_picture(c.media) && self.export_end.is_none()) {
            fade_out(&mut c.motion, c.duration);
            picture = true;
        }
        let music: Vec<(ClipId, Time)> = self.connected.iter().filter(|c| lane_is_sound(c.lane) && !c.linked).filter_map(|c| Some((c.id, at_end(self, c)?))).collect();
        for c in self.connected.iter_mut().filter_map(|c| music.iter().find(|m| m.0 == c.id).map(|m| (c, m.1))) {
            let (c, len) = c;
            c.duration = len;
            c.sound.fade_out = c.sound.fade_out.max(OUTRO_MUSIC);
        }
        if !picture && music.is_empty() {
            return Err(EditError::NothingThere);
        }
        Ok(match (picture, music.is_empty()) {
            (true, false) => "Outro fade: picture fades to black, music fades out",
            (true, true) => "Outro fade: picture fades to black",
            _ => "Outro fade: music fades out",
        }
        .into())
    }
}

/// The name the black clip gets, so the timeline shows what it is and a
/// second run can tell the intro is already there.
pub const INTRO_FADE_CLIP: &str = "Intro fade";

/// Timings for [`Timeline::intro_fade`].
#[derive(Clone, Copy, Debug)]
pub struct IntroFade {
    /// Length of the black at the start; the voice starts here.
    pub black: Time,
    /// When the picture starts to show.
    pub picture_from: Time,
    /// When the picture is fully in.
    pub picture_in: Time,
    /// When music that started with the video now comes in.
    pub music_at: Time,
}

impl Default for IntroFade {
    fn default() -> IntroFade {
        IntroFade {
            black: Time::from_secs(0.5),
            picture_from: Time::from_secs(1.0 / 60.0),
            picture_in: Time::from_secs(0.38),
            music_at: Time::from_secs(0.25),
        }
    }
}

/// What [`Timeline::intro_fade`] did, for the status line.
#[derive(Clone, Debug, PartialEq)]
pub struct IntroFadeDone {
    pub black_clip: ClipId,
    /// The clip that fades in, if there was a picture at the start.
    pub fade_clip: Option<ClipId>,
    /// How many music clips were moved to come in during the black.
    pub music_moved: usize,
}

impl IntroFadeDone {
    pub fn summary(&self) -> String {
        let mut s = String::from("Intro fade: 0.5 s of black at the start");
        if self.fade_clip.is_some() {
            s.push_str(", picture fades in");
        }
        if self.music_moved > 0 {
            s.push_str(", music comes in at 0.25 s");
        }
        s
    }
}

impl Timeline {
    /// Whether the video already starts with the Intro fade black.
    pub fn has_intro_fade(&self) -> bool {
        self.clips.first().is_some_and(|c| c.name == INTRO_FADE_CLIP)
    }

    /// Set the start of the video up like Anthony's intros (see the module
    /// notes). `black` is a black background media item; `is_picture` says
    /// whether a media item has a picture (a voice or music file has not).
    /// Nothing is deleted or trimmed: the black goes in front and the
    /// fade-in is a muted copy of the first picture's earlier frames.
    pub fn intro_fade(&mut self, black: MediaId, is_picture: impl Fn(MediaId) -> bool, o: &IntroFade) -> Result<IntroFadeDone, EditError> {
        let first = self.clips.first().ok_or(EditError::NothingThere)?.clone();
        let at_start = |t: &Timeline, c: &Connected| t.connected_start(c).is_some_and(|s| s.secs().abs() < 1e-4);

        // What starts with the video, looked at before anything moves.
        let music: Vec<ClipId> = self
            .connected
            .iter()
            .filter(|c| lane_is_sound(c.lane) && !c.linked && at_start(self, c))
            .map(|c| c.id)
            .collect();
        // The picture you see first: the top row's clip at 0:00, else the
        // main row's own clip when it has a picture.
        let top = self
            .connected
            .iter()
            .filter(|c| c.lane > 0 && is_picture(c.media) && at_start(self, c))
            .max_by_key(|c| c.lane)
            .cloned();
        let picture = match top {
            Some(c) => Some((c.media, c.name, c.source_in, c.lane, c.grade, c.motion, c.effects)),
            None if is_picture(first.media) => Some((first.media, first.name, first.source_in, 1, first.grade, first.motion, first.effects)),
            None => None,
        };

        // 1. Black at the very start. Everything after it moves later,
        // clips hanging off it included; markers and the end line follow.
        let forever = Time::from_secs(24.0 * 3600.0);
        let black_clip = self.insert(0, black, INTRO_FADE_CLIP, Time::ZERO, o.black, forever)?;
        for m in &mut self.markers {
            m.at += o.black;
        }
        if let Some(end) = &mut self.export_end {
            *end += o.black;
        }

        // 2. Music comes in partway through the black.
        for c in self.connected.iter_mut().filter(|c| music.contains(&c.id)) {
            c.anchor = black_clip;
            c.offset = o.music_at;
        }

        // 3. The first picture fades in from black: its frames from just
        // before, over the black, so it runs straight into the real clip.
        let fade_clip = match picture {
            Some((media, name, source_in, lane, grade, motion, effects)) => {
                let source_in = if source_in >= o.black { source_in - o.black } else { Time::ZERO };
                let id = self.connect(black_clip, Time::ZERO, media, &name, source_in, o.black, lane)?;
                let base = motion.at(0.0);
                let hidden = crate::motion::Transform { opacity: 0.0, ..base };
                let c = self.connected.iter_mut().find(|c| c.id == id).expect("just added");
                c.grade = grade;
                c.effects = effects;
                c.sound.mute = true;
                c.motion = Motion {
                    base,
                    keys: vec![
                        Keyframe { at: o.picture_from, value: hidden, ease: Ease::EaseInOut },
                        Keyframe { at: o.picture_in, value: base, ease: Ease::EaseInOut },
                    ],
                };
                Some(id)
            }
            None => None,
        };
        Ok(IntroFadeDone { black_clip, fade_clip, music_moved: music.len() })
    }
}

impl Timeline {
    /// Pacing at section changes (Anthony's Top 10 rule): the voice stops,
    /// `gap` of the old footage plays on, a dissolve, then `gap` of the
    /// next section's footage before the voice comes back. Puts `2 * gap`
    /// of room on the main row at each section start; nothing is deleted.
    pub fn breathing_room(&mut self, black: MediaId, is_picture: impl Fn(MediaId) -> bool, gap: Time) -> Result<String, EditError> {
        let starts: Vec<usize> = self.groups_in_order().iter().skip(1).map(|(_, span)| span.first).collect();
        if starts.is_empty() {
            return Err(EditError::NothingThere);
        }
        let forever = Time::from_secs(24.0 * 3600.0);
        let mut added = 0;
        // Last first, so the earlier places keep their index.
        for idx in starts.into_iter().rev() {
            if idx == 0 || self.clips.get(idx - 1).is_some_and(|c| c.name == BREATHING_CLIP) {
                continue;
            }
            let at = self.span_of(self.clips[idx].id)?.start;
            let near = |t: &Timeline, c: &Connected, x: Time, end: bool| {
                t.connected_start(c).is_some_and(|st| {
                    let edge = if end { st + c.duration } else { st };
                    (edge.secs() - x.secs()).abs() < 0.25
                })
            };
            // The picture showing as the voice stops, and the first one of the next section.
            let before = self.connected.iter().filter(|c| c.lane > 0 && is_picture(c.media) && near(self, c, at, true)).max_by_key(|c| c.lane).cloned();
            let after = self.connected.iter().filter(|c| c.lane > 0 && is_picture(c.media) && near(self, c, at, false)).max_by_key(|c| c.lane).cloned();
            let room = self.insert(idx, black, BREATHING_CLIP, Time::ZERO, gap + gap, forever)?;
            for m in self.markers.iter_mut().filter(|m| m.at >= at) {
                m.at += gap + gap;
            }
            if let Some(end) = &mut self.export_end {
                if *end >= at {
                    *end += gap + gap;
                }
            }
            // The old footage carries on where it left off...
            if let Some(c) = before {
                let id = self.connect(room, Time::ZERO, c.media, &c.name, c.source_in + c.duration, gap, c.lane)?;
                let n = self.connected.iter_mut().find(|x| x.id == id).expect("just added");
                n.grade = c.grade;
                n.effects = c.effects;
                n.motion = c.motion;
                n.sound.mute = true;
                let _ = self.set_transition(id, "fade", Time::from_secs(0.5));
            }
            // ...and the next game shows its frames from just before.
            if let Some(c) = after {
                let source_in = if c.source_in >= gap { c.source_in - gap } else { Time::ZERO };
                let id = self.connect(room, gap, c.media, &c.name, source_in, gap, c.lane)?;
                let n = self.connected.iter_mut().find(|x| x.id == id).expect("just added");
                n.grade = c.grade;
                n.effects = c.effects;
                n.motion = c.motion;
                n.sound.mute = true;
            }
            added += 1;
        }
        if added == 0 {
            return Ok("Breathing room: every section change already has it".into());
        }
        Ok(format!("Breathing room: {added} section change{} given {:.1} s + {:.1} s", if added == 1 { "" } else { "s" }, gap.secs(), gap.secs()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(x: f64) -> Time {
        Time::from_secs(x)
    }
    fn near(a: Time, b: f64) -> bool {
        (a.secs() - b).abs() < 1e-3
    }

    // Like his Top 10: voice on the main row, B-roll on V2, music on A2.
    fn top10() -> (Timeline, ClipId, ClipId, ClipId) {
        let mut t = Timeline::default();
        let voice = t.append(1, "voice.wav", s(17.0), s(6.0), s(500.0)).unwrap();
        t.append(1, "voice.wav", s(60.0), s(5.0), s(500.0)).unwrap();
        let broll = t.connect(voice, Time::ZERO, 4, "Paper Mario.mp4", s(55.0), s(3.0), 1).unwrap();
        let music = t.connect(voice, Time::ZERO, 3, "Petal Meadows.mp3", Time::ZERO, s(24.0), -1).unwrap();
        t.add_marker(s(6.0), "Number 10", 0);
        t.make_group("Intro", &[voice]).unwrap();
        (t, voice, broll, music)
    }
    fn picture(m: MediaId) -> bool {
        m == 4 || m == 9
    }

    #[test]
    fn sets_the_start_up_like_his_intro() {
        let (mut t, voice, broll, music) = top10();
        let done = t.intro_fade(11, picture, &IntroFade::default()).unwrap();
        assert!(t.has_intro_fade());
        assert_eq!(t.clips[0].id, done.black_clip);
        assert!(near(t.clips[0].duration, 0.5));
        // Voice and B-roll start after the black; nothing was trimmed.
        assert!(near(t.span_of(voice).unwrap().start, 0.5));
        let b = t.connected.iter().find(|c| c.id == broll).unwrap();
        assert!(near(t.connected_start(b).unwrap(), 0.5));
        assert!(near(b.duration, 3.0) && near(b.source_in, 55.0));
        // Music comes in at 0.25 s.
        let m = t.connected.iter().find(|c| c.id == music).unwrap();
        assert!(near(t.connected_start(m).unwrap(), 0.25));
        // The fade: Paper Mario's frames from 54.5 s, over the black, muted.
        let f = t.connected.iter().find(|c| Some(c.id) == done.fade_clip).unwrap();
        assert_eq!((f.media, f.lane), (4, 1));
        assert!(near(t.connected_start(f).unwrap(), 0.0) && near(f.duration, 0.5) && near(f.source_in, 54.5));
        assert!(f.sound.mute);
        assert!(f.motion.at(0.0).opacity < 0.01);
        assert!((f.motion.at(0.38).opacity - 1.0).abs() < 1e-4);
        assert!(f.motion.at(0.2).opacity > 0.1 && f.motion.at(0.2).opacity < 0.9);
        // The marker moved with the video.
        assert!(near(t.markers[0].at, 6.5));
        t.check().unwrap();
        assert_eq!(done.music_moved, 1);
    }

    #[test]
    fn video_on_the_main_row_fades_in_too() {
        let mut t = Timeline::default();
        let clip = t.append(9, "gameplay.mp4", s(2.0), s(10.0), s(100.0)).unwrap();
        let done = t.intro_fade(11, picture, &IntroFade::default()).unwrap();
        let f = t.connected.iter().find(|c| Some(c.id) == done.fade_clip).unwrap();
        assert_eq!(f.media, 9);
        assert!(near(f.source_in, 1.5));
        assert!(near(t.span_of(clip).unwrap().start, 0.5));
        assert_eq!(done.music_moved, 0);
    }

    #[test]
    fn short_source_starts_from_its_first_frame() {
        let mut t = Timeline::default();
        t.append(9, "gameplay.mp4", s(0.2), s(10.0), s(100.0)).unwrap();
        let done = t.intro_fade(11, picture, &IntroFade::default()).unwrap();
        let f = t.connected.iter().find(|c| Some(c.id) == done.fade_clip).unwrap();
        assert!(near(f.source_in, 0.0));
    }

    #[test]
    fn breathing_room_at_each_section_change() {
        let mut t = Timeline::default();
        let a = t.append(1, "voice.wav", s(0.0), s(10.0), s(100.0)).unwrap();
        let b = t.append(1, "voice.wav", s(20.0), s(10.0), s(100.0)).unwrap();
        t.connect(a, Time::ZERO, 4, "Dread.mp4", s(5.0), s(10.0), 1).unwrap();
        t.connect(b, Time::ZERO, 5, "Galaxy.mp4", s(30.0), s(10.0), 1).unwrap();
        t.make_group("#10", &[a]).unwrap();
        t.make_group("#9", &[b]).unwrap();
        t.add_marker(s(10.0), "#9", 0);
        let msg = t.breathing_room(9, |m| m != 9 && m != 1, s(1.0)).unwrap();
        assert!(msg.contains("1 section change"), "{msg}");
        // The next voice now starts 2 s later; the marker followed.
        assert!(near(t.span_of(b).unwrap().start, 12.0));
        assert!(near(t.markers[0].at, 12.0));
        // Dread plays on for 1 s, Galaxy shows 1 s before the voice.
        let dread = t.connected.iter().find(|c| c.media == 4 && c.source_in == s(15.0)).unwrap();
        assert!(near(t.connected_start(dread).unwrap(), 10.0));
        let galaxy = t.connected.iter().find(|c| c.media == 5 && c.source_in == s(29.0)).unwrap();
        assert!(near(t.connected_start(galaxy).unwrap(), 11.0));
        // Running it again changes nothing.
        let n = t.clips.len();
        t.breathing_room(9, |_| true, s(1.0)).unwrap();
        assert_eq!(t.clips.len(), n);
    }

    #[test]
    fn voice_only_just_gets_the_black() {
        let mut t = Timeline::default();
        t.append(1, "voice.wav", s(0.0), s(10.0), s(100.0)).unwrap();
        let done = t.intro_fade(11, picture, &IntroFade::default()).unwrap();
        assert_eq!(done.fade_clip, None);
        assert_eq!(t.clips.len(), 2);
    }

    #[test]
    fn outro_fades_the_last_picture_and_music() {
        let mut t = Timeline::default();
        let voice = t.append(1, "voice.wav", s(0.0), s(10.0), s(100.0)).unwrap();
        let broll = t.connect(voice, s(6.0), 4, "Dread.mp4", s(5.0), s(4.0), 1).unwrap();
        let music = t.connect(voice, Time::ZERO, 3, "music.mp3", Time::ZERO, s(10.0), -1).unwrap();
        t.run_script("outro_fade", 11, picture).unwrap();
        let b = t.connected.iter().find(|c| c.id == broll).unwrap();
        assert!((b.motion.at(2.9).opacity - 1.0).abs() < 1e-4);
        assert!(b.motion.at(4.0).opacity < 0.01);
        assert_eq!(t.connected.iter().find(|c| c.id == music).unwrap().sound.fade_out, 2.0);
    }

    #[test]
    fn short_loop_adds_a_tail() {
        let mut t = Timeline::default();
        t.append(9, "clip.mp4", s(5.0), s(10.0), s(100.0)).unwrap();
        t.run_script("short_loop", 11, picture).unwrap();
        assert!(t.has_short_loop());
        assert!(near(t.clips[1].source_in, 4.0) && near(t.clips[1].duration, 1.0));
    }

    #[test]
    fn chapters_mark_each_section_once() {
        let mut t = Timeline::default();
        let a = t.append(1, "voice.wav", s(0.0), s(5.0), s(100.0)).unwrap();
        let b = t.append(1, "voice.wav", s(5.0), s(5.0), s(100.0)).unwrap();
        t.make_group("Intro", &[a]).unwrap();
        t.make_group("Number 10", &[b]).unwrap();
        t.run_script("chapters", 11, picture).unwrap();
        t.run_script("chapters", 11, picture).unwrap();
        assert_eq!(t.markers.len(), 2);
        assert!(t.markers.iter().any(|m| near(m.at, 5.0) && m.name == "Number 10"));
    }

    #[test]
    fn every_listed_script_runs_or_says_what_it_needs() {
        for info in BUILT_IN {
            if info.id == "quantize" {
                continue;
            }
            let (mut t, ..) = top10();
            if info.id == "impact_entrance" {
                t.add_title(Time::ZERO, s(3.0), "TOP 10", crate::titles::TitleLook::default()).unwrap();
            }
            if info.id == "breathing_room" {
                let second = t.clips[1].id;
                t.make_group("#10", &[second]).unwrap();
            }
            let r = t.run_script(info.id, 11, picture);
            assert!(r.is_ok(), "{}: {r:?}", info.id);
            t.check().unwrap();
            let mut empty = Timeline::default();
            assert_eq!(empty.run_script(info.id, 11, picture), Err(EditError::NothingThere), "{}", info.id);
        }
    }

    #[test]
    fn impact_entrance_sends_two_titles_at_each_other() {
        let (mut t, ..) = top10();
        let look = |y: f32| crate::titles::TitleLook { pos: [0.5, y], ..crate::titles::TitleLook::default() };
        let low = t.add_title(s(1.0), s(3.0), "MUST HAVE", look(0.67)).unwrap();
        let top = t.add_title(s(1.0), s(3.0), "TOP 10", look(0.37)).unwrap();
        let other = t.add_title(s(8.0), s(2.0), "later", look(0.5)).unwrap();
        // Nothing selected: the titles at the playhead.
        t.run_script_on("impact_entrance", 11, picture, &[], s(2.0)).unwrap();
        let get = |t: &Timeline, id| t.titles.iter().find(|x| x.id == id).unwrap().look.clone();
        assert_eq!(get(&t, top).impact.map(|i| i.from_above), Some(true));
        assert_eq!(get(&t, low).impact.map(|i| i.from_above), Some(false));
        assert!(!get(&t, top).keys.is_empty() && get(&t, other).impact.is_none());
        // One selected title comes from above.
        t.run_script_on("impact_entrance", 11, picture, &[other], s(2.0)).unwrap();
        assert_eq!(get(&t, other).impact.map(|i| i.from_above), Some(true));
        assert_eq!(get(&t, other).impact.unwrap().secs, 0.7);
        // No titles anywhere near: says what it needs.
        assert_eq!(t.run_script_on("impact_entrance", 11, picture, &[], s(6.0)), Err(EditError::NothingThere));
    }

    #[test]
    fn empty_timeline_is_refused() {
        let mut t = Timeline::default();
        assert!(t.intro_fade(11, picture, &IntroFade::default()).is_err());
    }
}
