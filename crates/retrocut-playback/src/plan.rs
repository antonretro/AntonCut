//! Turns a project's timeline into a flat playback plan.
//!
//! Picture: at each moment the highest connected video clip wins, otherwise
//! the storyline clip (real compositing comes with the Look page).
//! Sound: every clip with audio plays, mixed together.

use retrocut_core::{MediaItem, Project, Time};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct VideoSource {
    pub path: PathBuf,
    /// Source time shown at the segment's start.
    pub source_in: Time,
    pub still: bool,
    pub width: u32,
    pub height: u32,
}

/// One stretch of the timeline with a single picture source (or none).
#[derive(Clone, Debug, PartialEq)]
pub struct VideoSeg {
    pub start: Time,
    pub end: Time,
    pub source: Option<VideoSource>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioSeg {
    pub start: Time,
    pub end: Time,
    pub path: PathBuf,
    /// Source time heard at the segment's start.
    pub source_in: Time,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub video: Vec<VideoSeg>,
    pub audio: Vec<AudioSeg>,
    pub duration: Time,
    pub fps: (u32, u32),
}

impl Plan {
    pub fn frame(&self) -> Time {
        Time::from_frames(1, self.fps.0 as i64, self.fps.1 as i64)
    }

    pub fn video_at(&self, t: Time) -> Option<&VideoSeg> {
        self.video.iter().find(|s| t >= s.start && t < s.end)
    }
}

struct Layer<'a> {
    start: Time,
    end: Time,
    lane: i32,
    media: &'a MediaItem,
    source_in: Time,
}

pub fn plan(project: &Project) -> Plan {
    let tl = &project.timeline;
    let duration = tl.duration();
    let f = project.format();

    let mut layers = Vec::new();
    for s in tl.spans() {
        let c = &tl.clips[s.index];
        if let Some(media) = project.media(c.media) {
            layers.push(Layer { start: s.start, end: s.end, lane: 0, media, source_in: c.source_in });
        }
    }
    for c in &tl.connected {
        let (Some(media), Some(start)) = (project.media(c.media), tl.connected_start(c)) else { continue };
        let mut l = Layer { start, end: start + c.duration, lane: c.lane, media, source_in: c.source_in };
        // Keep connected clips inside the timeline.
        if l.start < Time::ZERO {
            let cut = -l.start;
            l.source_in += cut;
            l.start = Time::ZERO;
        }
        l.end = l.end.min(duration);
        if l.start < l.end {
            layers.push(l);
        }
    }

    let audio = layers
        .iter()
        .filter(|l| l.media.has_audio)
        .map(|l| AudioSeg { start: l.start, end: l.end, path: l.media.path.clone(), source_in: l.source_in })
        .collect();

    let is_video = |l: &Layer| l.media.has_video && l.lane >= 0;
    let mut bounds = vec![Time::ZERO, duration];
    for l in layers.iter().filter(|l| is_video(l)) {
        bounds.extend([l.start, l.end]);
    }
    bounds.sort();
    bounds.dedup();

    let mut video: Vec<VideoSeg> = Vec::new();
    let mut last: Option<Option<usize>> = None;
    for w in bounds.windows(2) {
        let (a, b) = (w[0], w[1]);
        let top = layers
            .iter()
            .enumerate()
            .filter(|(_, l)| is_video(l) && l.start <= a && a < l.end)
            .max_by_key(|(i, l)| (l.lane, *i))
            .map(|(i, _)| i);
        // Same source carrying on: one segment, so the decoder isn't restarted.
        if last == Some(top) {
            video.last_mut().unwrap().end = b;
            continue;
        }
        last = Some(top);
        let source = top.map(|i| {
            let l = &layers[i];
            VideoSource {
                path: l.media.path.clone(),
                source_in: l.source_in + (a - l.start),
                still: l.media.still,
                width: l.media.width,
                height: l.media.height,
            }
        });
        video.push(VideoSeg { start: a, end: b, source });
    }

    Plan { video, audio, duration, fps: (f.fps_num.max(1), f.fps_den.max(1)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(x: f64) -> Time {
        Time::from_secs(x)
    }

    fn media(p: &mut Project, name: &str, video: bool, audio: bool) -> u64 {
        p.add_media(MediaItem {
            id: 0,
            path: name.into(),
            name: name.into(),
            duration: s(10.0),
            width: if video { 400 } else { 0 },
            height: if video { 240 } else { 0 },
            fps: 60.0,
            has_video: video,
            has_audio: audio,
            vfr: false,
            still: false,
            codec: String::new(),
        })
    }

    #[test]
    fn storyline_becomes_back_to_back_segments() {
        let mut p = Project::default();
        let (a, b) = (media(&mut p, "a.mp4", true, true), media(&mut p, "b.mp4", true, false));
        p.timeline.append(a, "a", s(1.0), s(2.0), s(10.0)).unwrap();
        p.timeline.append(b, "b", s(0.0), s(3.0), s(10.0)).unwrap();
        let plan = plan(&p);
        assert_eq!(plan.duration, s(5.0));
        assert_eq!(plan.video.len(), 2);
        assert_eq!((plan.video[0].start, plan.video[0].end), (s(0.0), s(2.0)));
        assert_eq!(plan.video[0].source.as_ref().unwrap().source_in, s(1.0));
        assert_eq!((plan.video[1].start, plan.video[1].end), (s(2.0), s(5.0)));
        // Only a.mp4 has sound.
        assert_eq!(plan.audio.len(), 1);
        assert_eq!((plan.audio[0].start, plan.audio[0].end, plan.audio[0].source_in), (s(0.0), s(2.0), s(1.0)));
    }

    #[test]
    fn connected_video_covers_the_storyline_then_hands_back() {
        let mut p = Project::default();
        let (a, b) = (media(&mut p, "a.mp4", true, true), media(&mut p, "broll.mp4", true, false));
        let clip = p.timeline.append(a, "a", s(0.0), s(6.0), s(10.0)).unwrap();
        p.timeline.connect(clip, s(2.0), b, "broll", s(0.5), s(1.0), 1).unwrap();
        let plan = plan(&p);
        let got: Vec<_> = plan
            .video
            .iter()
            .map(|v| (v.start, v.end, v.source.as_ref().map(|x| (x.path.to_string_lossy().into_owned(), x.source_in))))
            .collect();
        assert_eq!(
            got,
            vec![
                (s(0.0), s(2.0), Some(("a.mp4".into(), s(0.0)))),
                (s(2.0), s(3.0), Some(("broll.mp4".into(), s(0.5)))),
                // Back on a.mp4, 3 s into it.
                (s(3.0), s(6.0), Some(("a.mp4".into(), s(3.0)))),
            ]
        );
    }

    #[test]
    fn audio_only_storyline_clip_has_no_picture_and_music_mixes_in() {
        let mut p = Project::default();
        let (vo, music) = (media(&mut p, "vo.wav", false, true), media(&mut p, "music.mp3", false, true));
        let clip = p.timeline.append(vo, "vo", s(0.0), s(4.0), s(10.0)).unwrap();
        // Music runs past the end of the timeline and must be cut off there.
        p.timeline.connect(clip, s(1.0), music, "music", s(0.0), s(9.0), -1).unwrap();
        let plan = plan(&p);
        assert_eq!(plan.video, vec![VideoSeg { start: s(0.0), end: s(4.0), source: None }]);
        assert_eq!(plan.audio.len(), 2);
        assert_eq!((plan.audio[1].start, plan.audio[1].end), (s(1.0), s(4.0)));
    }

    #[test]
    fn split_clip_plays_as_one_unbroken_segment() {
        let mut p = Project::default();
        let a = media(&mut p, "a.mp4", true, true);
        p.timeline.append(a, "a", s(0.0), s(6.0), s(10.0)).unwrap();
        p.timeline.split_at(s(2.0)).unwrap();
        // Two clips, but they are different layers, so two segments that line
        // up exactly in source time.
        let plan = plan(&p);
        assert_eq!(plan.video.len(), 2);
        assert_eq!(plan.video[1].source.as_ref().unwrap().source_in, s(2.0));
    }

    #[test]
    fn empty_timeline_is_an_empty_plan() {
        let plan = plan(&Project::default());
        assert!(plan.video.is_empty() && plan.audio.is_empty());
        assert_eq!(plan.duration, Time::ZERO);
    }
}
