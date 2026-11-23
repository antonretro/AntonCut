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
    /// Sound effects (Echo, Reverb, Chorus...), run in list order after the
    /// clean-up. Each can be switched off and stays in the list.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fx: Vec<AudioFx>,
}

/// One sound effect on a clip, from DaVinci Resolve's Fairlight FX list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioFx {
    /// Its id in [`AUDIO_FX`].
    pub kind: String,
    /// How strong, 0 to 1 (for Pitch, 0.5 is unchanged).
    pub amount: f32,
    pub on: bool,
}

impl Default for AudioFx {
    fn default() -> Self {
        AudioFx { kind: String::new(), amount: 0.5, on: true }
    }
}

/// Every sound effect: (id, name, group, what it does).
pub const AUDIO_FX: &[(&str, &str, &str, &str)] = &[
    ("reverb", "Reverb", "Space", "Room sound: the voice or sound rings on in a space"),
    ("echo", "Echo", "Space", "Repeats that fade away, like a canyon"),
    ("delay", "Delay", "Space", "One clear repeat a moment later"),
    ("chorus", "Chorus", "Modulation", "Thicker sound, as if several played at once"),
    ("flanger", "Flanger", "Modulation", "Sweeping jet-plane whoosh"),
    ("tremolo", "Tremolo", "Modulation", "The volume wobbles up and down"),
    ("vibrato", "Vibrato", "Modulation", "The pitch wobbles up and down"),
    ("pitch", "Pitch", "Modulation", "Higher or lower without changing the speed (middle = unchanged)"),
    ("distortion", "Distortion", "Colour", "Overdriven, crunchy sound"),
    ("soft_clip", "Soft clipper", "Colour", "Rounds off the loudest peaks warmly instead of crackling"),
    ("telephone", "Telephone", "Colour", "Thin, boxed-in sound, like a phone call or radio"),
    ("presence", "Presence", "EQ", "Lifts the 3-5 kHz range so a voice cuts through"),
    ("low_cut", "Low cut", "EQ", "Takes away rumble and boom below a frequency"),
    ("high_cut", "High cut", "EQ", "Takes away hiss and harshness above a frequency; muffled when strong"),
    ("lfe", "LFE filter", "EQ", "Keeps only the deep bass, for a sub-woofer track"),
    ("de_esser", "De-esser", "Voice", "Tames sharp S and SH sounds"),
    ("de_hum", "De-hummer", "Voice", "Takes out mains hum (50 Hz and its harmonics)"),
    ("de_hum60", "De-hummer (60 Hz)", "Voice", "Takes out American mains hum (60 Hz and its harmonics)"),
    ("gate", "Noise gate", "Voice", "Silences the quiet bits between words"),
    ("voice_polish", "Voice polish", "Voice", "Rumble cut, de-ess, presence and gentle compression: Resolve's Vocal Channel"),
    ("limiter", "Limiter", "Dynamics", "Nothing gets louder than a ceiling, so it never clips"),
    ("multiband", "Multiband compressor", "Dynamics", "Evens out lows, mids and highs separately"),
    ("stereo_width", "Stereo width", "Stereo", "Wider (or, low, narrower) stereo"),
    ("mono_fix", "Stereo fixer", "Stereo", "Sound on one side only: puts it in both ears"),
];

pub fn audio_fx_name(kind: &str) -> &'static str {
    AUDIO_FX.iter().find(|f| f.0 == kind).map_or("", |f| f.1)
}

impl AudioFx {
    pub fn new(kind: &str) -> AudioFx {
        AudioFx { kind: kind.to_string(), ..AudioFx::default() }
    }

    /// The semitones for Pitch (-12 to +12).
    pub fn semitones(&self) -> i32 {
        ((self.amount.clamp(0.0, 1.0) - 0.5) * 24.0).round() as i32
    }

    /// What the amount means, for the slider.
    pub fn amount_text(&self) -> String {
        let a = self.amount.clamp(0.0, 1.0);
        match self.kind.as_str() {
            "pitch" => format!("{:+} semitones", self.semitones()),
            "low_cut" => format!("{:.0} Hz", 40.0 + 260.0 * a),
            "high_cut" => format!("{:.0} Hz", 16000.0 - 13000.0 * a),
            "limiter" => format!("{:.1} dB", -1.0 - 8.0 * a),
            _ => format!("{:.0}%", a * 100.0),
        }
    }

    /// The ffmpeg audio filters, or `None` when off or doing nothing.
    pub fn filter(&self) -> Option<String> {
        if !self.on {
            return None;
        }
        let a = self.amount.clamp(0.0, 1.0);
        let f = |x: f32| format!("{x:.3}");
        let hum = |base: f32| (1..=4).map(|k| format!("bandreject=f={}:width_type=q:w={}:m={}", base * k as f32, 12.0 + 6.0 * k as f32, f(a))).collect::<Vec<_>>().join(",");
        Some(match self.kind.as_str() {
            "reverb" => {
                let taps = [29, 43, 61, 79, 97, 131, 167, 211];
                let ms: Vec<String> = taps.iter().map(|t| format!("{}", (*t as f32 * (1.0 + a)) as u32)).collect();
                let decays: Vec<String> = (0..taps.len()).map(|i| f((0.55 - 0.05 * i as f32) * (0.3 + 0.5 * a))).collect();
                format!("aecho=0.9:{}:{}:{}", f(0.85), ms.join("|"), decays.join("|"))
            }
            "echo" => format!("aecho=0.9:0.9:{}|{}|{}:{}|{}|{}", 350, 700, 1050, f(0.02 + 0.5 * a), f(0.02 + 0.3 * a), f(0.02 + 0.15 * a)),
            "delay" => format!("aecho=0.9:0.9:{}:{}", (180.0 + 220.0 * a) as u32, f(0.25 + 0.4 * a)),
            "chorus" => format!("chorus=0.7:0.9:45|55|65:{}|{}|{}:0.25|0.35|0.3:2|2.3|1.3", f(0.2 + 0.3 * a), f(0.18 + 0.25 * a), f(0.15 + 0.2 * a)),
            "flanger" => format!("flanger=delay=1:depth={}:regen={}:width=70:speed=0.4", f(1.0 + 7.0 * a), f(10.0 + 50.0 * a)),
            "tremolo" => format!("tremolo=f=6:d={}", f(0.05 + 0.9 * a)),
            "vibrato" => format!("vibrato=f=6:d={}", f(0.05 + 0.6 * a)),
            "pitch" => {
                let st = self.semitones();
                if st == 0 {
                    return None;
                }
                format!("rubberband=pitch={:.5}:formant=preserved", 2f32.powf(st as f32 / 12.0))
            }
            "distortion" => format!("volume={},asoftclip=type=atan,volume={}", f(1.0 + 15.0 * a), f(1.0 / (1.0 + 2.0 * a))),
            "soft_clip" => format!("asoftclip=type=tanh:threshold={}", f(1.0 - 0.6 * a)),
            "telephone" => format!("highpass=f=300:m={m},lowpass=f=3400:m={m},volume={}", f(1.0 + 0.6 * a), m = f(0.4 + 0.6 * a)),
            "presence" => format!("equalizer=f=4000:width_type=o:w=1.5:g={}", f(9.0 * a)),
            "low_cut" => format!("highpass=f={:.0}:poles=2", 40.0 + 260.0 * a),
            "high_cut" => format!("lowpass=f={:.0}:poles=2", 16000.0 - 13000.0 * a),
            "lfe" => format!("lowpass=f=120:m={}", f(a)),
            "de_esser" => format!("deesser=i={}:m=0.5:f=0.5", f(a)),
            "de_hum" => hum(50.0),
            "de_hum60" => hum(60.0),
            "gate" => format!("agate=threshold={}:ratio=4:attack=5:release=150:range={}", f(0.005 + 0.06 * a), f(0.06 - 0.05 * a)),
            "voice_polish" => format!(
                "highpass=f=90,deesser=i={},equalizer=f=3500:width_type=o:w=1.5:g={},acompressor=threshold={}:ratio={}:attack=10:release=200:makeup={}",
                f(0.3 * a), f(4.0 * a), f(0.25 - 0.15 * a), f(1.5 + 2.5 * a), f(1.0 + 1.5 * a)
            ),
            "limiter" => format!("alimiter=limit={}:level=false", f(db(-1.0 - 8.0 * a))),
            "multiband" => format!(
                "mcompand=args='0.005,0.1 6 -47/-40,-34/-34,-17/{k},0/{k} 250 | 0.003,0.05 6 -47/-40,-34/-34,-17/{k},0/{k} 4000 | 0.001,0.025 6 -47/-40,-34/-34,-15/{k},0/{k} 22000'",
                k = f(-17.0 + 8.0 * (1.0 - a))
            ),
            "stereo_width" => format!("extrastereo=m={}", f(0.2 + 2.3 * a)),
            "mono_fix" => {
                let k = 0.5 * a;
                format!("pan=stereo|c0={}*c0+{}*c1|c1={}*c0+{}*c1", f(1.0 - k), f(k), f(k), f(1.0 - k))
            }
            _ => return None,
        })
    }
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
        f.extend(self.fx.iter().filter_map(AudioFx::filter));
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
    fn sound_effects_join_the_chain_in_order_and_switch_off() {
        let mut s = Sound { fx: vec![AudioFx::new("echo"), AudioFx::new("limiter")], ..Sound::default() };
        let f = s.filter().unwrap();
        assert!(f.starts_with("aecho=") && f.contains(",alimiter="), "{f}");
        s.fx[0].on = false;
        assert!(s.filter().unwrap().starts_with("alimiter="));
        s.fx[1].on = false;
        assert_eq!(s.filter(), None);
        // Pitch in the middle is no change.
        assert_eq!(AudioFx::new("pitch").filter(), None);
        assert_eq!(Sound::default().fx, Vec::new());
    }

    /// Every sound effect runs in the real ffmpeg (when on the PATH) the
    /// way a clip is read: `-af` then stereo at the mixer's rate.
    #[test]
    fn every_sound_effect_runs_in_ffmpeg() {
        use std::process::{Command, Stdio};
        if Command::new("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_err() {
            return;
        }
        let mut failed = Vec::new();
        for (id, name, _, hint) in AUDIO_FX {
            assert!(!name.is_empty() && !hint.is_empty());
            for amount in [0.0, 0.8] {
                let fx = AudioFx { amount, ..AudioFx::new(id) };
                let Some(f) = fx.filter() else { continue };
                let out = Command::new("ffmpeg")
                    .args(["-v", "error", "-nostdin", "-f", "lavfi", "-i", "sine=f=440:d=0.5,aformat=channel_layouts=stereo", "-af", &f, "-ac", "2", "-ar", "48000", "-f", "f32le", "-"])
                    .stdin(Stdio::null()).output().expect("ffmpeg runs");
                if out.stdout.len() < 48000 * 2 * 4 * 4 / 10 {
                    failed.push(format!("{id} at {amount}: {} bytes: {}", out.stdout.len(), String::from_utf8_lossy(&out.stderr)));
                }
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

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
