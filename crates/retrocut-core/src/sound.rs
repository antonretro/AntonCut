//! Sound settings (the Sound page): per clip, per track and for the whole
//! mix.
//!
//! The preview and the export use the same mixer, so what you hear while
//! editing is what ships. Clip effects (noise removal, voice clean-up, bass
//! and treble) are an ffmpeg filter chain run as each clip is read; volume,
//! fades and ducking are worked out by the mixer.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound {
    /// Volume change in dB (-60 to +12).
    pub gain_db: f32,
    pub mute: bool,
    /// Fade in and out, in seconds.
    pub fade_in: f32,
    pub fade_out: f32,
    /// Background noise removal, 0 (off) to 1 (strong).
    pub denoise: f32,
    /// Voice clean-up: cuts rumble and evens out loud and quiet words.
    pub voice: bool,
    /// Bass and treble in dB (-12 to +12).
    pub bass: f32,
    pub treble: f32,
    /// Duck: turn this clip down while other sound (a voice) plays. For
    /// music.
    pub duck: bool,
}

impl Sound {
    pub fn is_neutral(&self) -> bool {
        *self == Sound::default()
    }

    /// Linear volume.
    pub fn gain(&self) -> f32 {
        if self.mute { 0.0 } else { db(self.gain_db.clamp(-60.0, 12.0)) }
    }

    /// ffmpeg audio filters for the clip's effects, or `None`.
    pub fn filter(&self) -> Option<String> {
        self.filter_with(true)
    }

    /// The filters, leaving noise removal out when `denoise` is false (the
    /// sound is already a cleaned copy).
    pub fn filter_with(&self, denoise: bool) -> Option<String> {
        let mut f = Vec::new();
        if denoise && self.denoise > 0.0 {
            f.push(format!("afftdn=nr={:.1}:nf=-40", 6.0 + self.denoise.clamp(0.0, 1.0) * 30.0));
        }
        if self.voice {
            f.push("highpass=f=80".to_string());
            f.push("acompressor=threshold=0.125:ratio=3:attack=10:release=250:makeup=2".to_string());
        }
        if self.bass.abs() > 0.05 {
            f.push(format!("bass=g={:.1}:f=110", self.bass.clamp(-12.0, 12.0)));
        }
        if self.treble.abs() > 0.05 {
            f.push(format!("treble=g={:.1}:f=4000", self.treble.clamp(-12.0, 12.0)));
        }
        (!f.is_empty()).then(|| f.join(","))
    }
}

pub fn db(x: f32) -> f32 {
    10f32.powf(x / 20.0)
}

/// Loudness target for the export.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Loudness {
    #[default]
    Off,
    /// -14 LUFS: YouTube, Spotify, most platforms.
    Web,
    /// -16 LUFS: podcasts and Apple.
    Podcast,
    /// -23 LUFS: TV (EBU R128).
    Broadcast,
}

impl Loudness {
    pub const ALL: [(Loudness, &'static str); 4] = [
        (Loudness::Off, "Off (as mixed)"),
        (Loudness::Web, "YouTube / web (-14 LUFS)"),
        (Loudness::Podcast, "Podcast (-16 LUFS)"),
        (Loudness::Broadcast, "TV (-23 LUFS)"),
    ];

    pub fn lufs(self) -> Option<f32> {
        match self {
            Loudness::Off => None,
            Loudness::Web => Some(-14.0),
            Loudness::Podcast => Some(-16.0),
            Loudness::Broadcast => Some(-23.0),
        }
    }

    pub fn name(self) -> &'static str {
        Loudness::ALL.iter().find(|(l, _)| *l == self).map_or("", |(_, n)| n)
    }
}

/// The mixer: track faders, mute and solo, ducking depth and the master.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mix {
    /// Track volume in dB, by lane (0 = main, -1, -2 ... below, 1 ... above).
    pub tracks: BTreeMap<i32, f32>,
    pub muted: Vec<i32>,
    pub solo: Vec<i32>,
    /// How far ducked clips go down under a voice, in dB (positive).
    pub duck_db: f32,
    pub master_db: f32,
    pub loudness: Loudness,
    /// Gain the last loudness measurement asked for, in dB, so the preview
    /// sounds like the export. The export always measures again.
    pub measured_db: Option<f32>,
    /// EQ and compressor by lane (see [`TrackFx`]); lanes without are flat.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub track_fx: BTreeMap<i32, TrackFx>,
}

impl Default for Mix {
    fn default() -> Mix {
        Mix { tracks: BTreeMap::new(), muted: Vec::new(), solo: Vec::new(), duck_db: 12.0, master_db: 0.0, loudness: Loudness::Off, measured_db: None, track_fx: BTreeMap::new() }
    }
}

/// A track's own EQ and compressor, on every clip in it (the mixer strip's
/// FX button). Applied clip by clip, after the clip's own sound settings:
/// on a track that plays one clip at a time (a voice, a song) that is the
/// same as a bus; where clips overlap each is shaped on its own.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TrackFx {
    /// dB, -12..12: a shelf below 120 Hz, a bell at 1 kHz, a shelf above 6 kHz.
    pub low: f32,
    pub mid: f32,
    pub high: f32,
    /// Compressor, 0 (off) .. 1 (strong): evens out loud and quiet parts.
    pub comp: f32,
}

impl TrackFx {
    /// Ready-made settings, by name.
    pub const PRESETS: [(&'static str, TrackFx, &'static str); 4] = [
        ("Flat", TrackFx { low: 0.0, mid: 0.0, high: 0.0, comp: 0.0 }, "No EQ, no compressor"),
        ("Voice", TrackFx { low: -4.0, mid: 1.5, high: 3.0, comp: 0.5 }, "Less rumble, clearer words, steadier level"),
        ("Music under voice", TrackFx { low: 0.0, mid: -4.0, high: -1.0, comp: 0.25 }, "Room in the middle for the voice"),
        ("Game sound", TrackFx { low: -2.0, mid: 0.0, high: 1.0, comp: 0.35 }, "Tames loud explosions and menus"),
    ];

    pub fn is_flat(&self) -> bool {
        self.low.abs() < 0.05 && self.mid.abs() < 0.05 && self.high.abs() < 0.05 && self.comp <= 0.001
    }

    /// ffmpeg audio filters, or `None` when flat.
    pub fn filter(&self) -> Option<String> {
        let mut f = Vec::new();
        let g = |x: f32| x.clamp(-12.0, 12.0);
        if self.low.abs() >= 0.05 {
            f.push(format!("bass=g={:.1}:f=120", g(self.low)));
        }
        if self.mid.abs() >= 0.05 {
            f.push(format!("equalizer=f=1000:t=o:w=1.2:g={:.1}", g(self.mid)));
        }
        if self.high.abs() >= 0.05 {
            f.push(format!("treble=g={:.1}:f=6000", g(self.high)));
        }
        if self.comp > 0.001 {
            let c = self.comp.clamp(0.0, 1.0);
            // Stronger = lower threshold, higher ratio; makeup brings back
            // about half of what was taken off the loud parts.
            let threshold_db = -10.0 - 20.0 * c;
            let ratio = 2.0 + 4.0 * c;
            let makeup_db = (-threshold_db * (1.0 - 1.0 / ratio) * 0.5).min(12.0);
            f.push(format!(
                "acompressor=threshold={:.4}:ratio={ratio:.1}:attack=8:release=200:makeup={:.3}",
                db(threshold_db),
                db(makeup_db).max(1.0)
            ));
        }
        (!f.is_empty()).then(|| f.join(","))
    }
}

impl Mix {
    pub fn is_default(&self) -> bool {
        *self == Mix::default()
    }

    /// The track's EQ and compressor filters, if any.
    pub fn track_filter(&self, lane: i32) -> Option<String> {
        self.track_fx.get(&lane).and_then(TrackFx::filter)
    }

    /// Linear volume of a track, counting mute and solo.
    pub fn track_gain(&self, lane: i32) -> f32 {
        if self.muted.contains(&lane) || (!self.solo.is_empty() && !self.solo.contains(&lane)) {
            return 0.0;
        }
        db(self.tracks.get(&lane).copied().unwrap_or(0.0).clamp(-60.0, 12.0))
    }

    /// Master volume including the loudness correction, as heard in the preview.
    pub fn master_gain(&self) -> f32 {
        let correction = if self.loudness == Loudness::Off { 0.0 } else { self.measured_db.unwrap_or(0.0) };
        db((self.master_db + correction).clamp(-60.0, 24.0))
    }
}

/// Emotive Mix mood/energy profiles that shape voice EQ, compression, noise
/// cleanup, and music ducking across a timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmotivePreset {
    WarmStoryteller,
    EnergeticGaming,
    CrispCommentary,
    LoFiChill,
    CinematicTrailer,
}

impl EmotivePreset {
    pub const ALL: [(EmotivePreset, &'static str); 5] = [
        (EmotivePreset::EnergeticGaming, "Energetic Gaming / Top 10"),
        (EmotivePreset::WarmStoryteller, "Warm Storyteller"),
        (EmotivePreset::CrispCommentary, "Crisp Commentary"),
        (EmotivePreset::LoFiChill, "Lo-Fi Chill"),
        (EmotivePreset::CinematicTrailer, "Cinematic Trailer"),
    ];

    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|(p, _)| *p == self).map_or("", |(_, n)| n)
    }

    pub fn apply(self, timeline: &mut crate::Timeline) {
        let (bass, treble, denoise, voice, duck_db) = match self {
            EmotivePreset::EnergeticGaming => (2.0, 3.0, 0.25, true, 14.0),
            EmotivePreset::WarmStoryteller => (3.0, 1.0, 0.30, true, 12.0),
            EmotivePreset::CrispCommentary => (-1.0, 4.0, 0.35, true, 15.0),
            EmotivePreset::LoFiChill => (2.5, -2.5, 0.15, true, 9.0),
            EmotivePreset::CinematicTrailer => (4.0, 2.0, 0.20, true, 10.0),
        };
        timeline.mix.duck_db = f32::max(duck_db, 18.0);
        timeline.mix.loudness = Loudness::Web;
        let has_linked_voice = timeline.connected.iter().any(|c| c.linked && crate::timeline::lane_is_sound(c.lane));
        for c in &mut timeline.connected {
            if crate::timeline::lane_is_sound(c.lane) {
                if c.linked || !has_linked_voice && c.duration.secs() < 30.0 {
                    c.sound.voice = voice;
                    c.sound.denoise = denoise;
                    c.sound.bass = bass;
                    c.sound.treble = treble;
                    c.sound.duck = false;
                    c.sound.gain_db = c.sound.gain_db.max(0.0);
                } else {
                    c.sound.duck = true;
                    c.sound.gain_db = c.sound.gain_db.min(-20.0);
                }
            }
        }
        if !has_linked_voice {
            for c in &mut timeline.clips {
                c.sound.voice = voice;
                c.sound.denoise = denoise;
                c.sound.bass = bass;
                c.sound.treble = treble;
                c.sound.gain_db = c.sound.gain_db.max(0.0);
            }
        }
    }
}

/// Drops music clips to -20 dB or lower, ducks them under speech, and keeps
/// voice clips louder so dialogue always sits cleanly on top of music.
pub fn balance_music_and_voice(timeline: &mut crate::Timeline) {
    timeline.mix.duck_db = timeline.mix.duck_db.max(20.0);
    let has_linked_voice = timeline.connected.iter().any(|c| c.linked && crate::timeline::lane_is_sound(c.lane));
    for c in &mut timeline.connected {
        if crate::timeline::lane_is_sound(c.lane) {
            if c.linked || (!has_linked_voice && c.duration.secs() < 30.0 && c.sound.voice) {
                c.sound.voice = true;
                c.sound.duck = false;
                c.sound.gain_db = c.sound.gain_db.max(0.0);
            } else {
                c.sound.duck = true;
                c.sound.gain_db = c.sound.gain_db.min(-20.0);
            }
        }
    }
    for c in &mut timeline.clips {
        c.sound.voice = true;
        c.sound.duck = false;
        c.sound.gain_db = c.sound.gain_db.max(0.0);
    }
}

/// One-click Auto YouTube Mastering: targets -14 LUFS, enables voice clarity
/// and gentle denoise on speech, and ducks background music tracks (-12 dB).
pub fn auto_youtube_master(timeline: &mut crate::Timeline) {
    EmotivePreset::EnergeticGaming.apply(timeline);
    timeline.mix.master_db = 0.0;
    timeline.mix.loudness = Loudness::Web;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_sound_adds_no_filters_and_full_volume() {
        let s = Sound::default();
        assert!(s.is_neutral());
        assert_eq!(s.filter(), None);
        assert_eq!(s.gain(), 1.0);
        assert_eq!(Sound { mute: true, ..s.clone() }.gain(), 0.0);
        assert!((Sound { gain_db: -6.0, ..s }.gain() - 0.501).abs() < 0.001);
    }

    #[test]
    fn effects_become_ffmpeg_filters() {
        let s = Sound { denoise: 0.5, voice: true, bass: 3.0, ..Sound::default() };
        assert_eq!(s.filter().unwrap(), "afftdn=nr=21.0:nf=-40,highpass=f=80,acompressor=threshold=0.125:ratio=3:attack=10:release=250:makeup=2,bass=g=3.0:f=110");
    }

    #[test]
    fn solo_silences_the_other_tracks() {
        let mut m = Mix::default();
        m.tracks.insert(-1, -6.0);
        assert!((m.track_gain(-1) - 0.501).abs() < 0.001);
        m.solo.push(0);
        assert_eq!(m.track_gain(-1), 0.0);
        assert_eq!(m.track_gain(0), 1.0);
        m.muted.push(0);
        assert_eq!(m.track_gain(0), 0.0);
    }

    #[test]
    fn track_fx_make_filters_only_when_set() {
        assert_eq!(TrackFx::default().filter(), None);
        let v = TrackFx::PRESETS[1].1;
        let f = v.filter().unwrap();
        assert!(f.contains("bass=g=-4.0") && f.contains("equalizer=f=1000") && f.contains("treble=g=3.0") && f.contains("acompressor=threshold="), "{f}");
        let mut m = Mix::default();
        assert_eq!(m.track_filter(-1), None);
        m.track_fx.insert(-1, v);
        assert_eq!(m.track_filter(-1), Some(f));
        assert!(!m.is_default());
    }

    #[test]
    fn an_old_project_without_track_fx_still_loads() {
        let m: Mix = serde_json::from_str(r#"{"tracks":{},"muted":[],"solo":[],"duck_db":12.0,"master_db":0.0}"#).unwrap();
        assert!(m.track_fx.is_empty());
        assert!(!serde_json::to_string(&Mix::default()).unwrap().contains("track_fx"));
    }
}
