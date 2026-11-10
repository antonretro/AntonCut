//! The mixer on real files: fades, ducking music under a voice, track
//! faders, and an export brought to a loudness target. Skipped without ffmpeg.

use retrocut_core::{Loudness, MediaItem, Project, Time};
use retrocut_playback::audio::mix_all;
use retrocut_playback::export::{export, measure_loudness, Encoder, ExportJob, AUDIO_RATE};
use retrocut_playback::plan;
use std::path::Path;
use std::process::Stdio;

fn have_ffmpeg() -> bool {
    retrocut_media::command("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn make(path: &Path, input: &str) {
    let ok = retrocut_media::command("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", input]).arg(path).status().unwrap();
    assert!(ok.success());
}

fn item(path: &Path, secs: f64, video: bool) -> MediaItem {
    MediaItem {
        id: 0,
        path: path.into(),
        name: path.file_name().unwrap().to_string_lossy().into_owned(),
        duration: Time::from_secs(secs),
        width: if video { 160 } else { 0 },
        height: if video { 90 } else { 0 },
        fps: 30.0,
        has_video: video,
        has_audio: true,
        vfr: false,
        still: false,
        codec: String::new(),
    }
}

/// RMS of the mix between two times.
fn rms(mix: &[f32], a: f64, b: f64) -> f32 {
    let (i, j) = ((a * AUDIO_RATE as f64) as usize * 2, (b * AUDIO_RATE as f64) as usize * 2);
    let s = &mix[i..j];
    (s.iter().map(|v| v * v).sum::<f32>() / s.len() as f32).sqrt()
}

#[test]
fn fades_ducking_faders_and_loudness() {
    if !have_ffmpeg() {
        eprintln!("skipped: ffmpeg not found");
        return;
    }
    let dir = std::env::temp_dir().join(format!("retrocut-sound-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // A silent 6 s picture, a 2 s "voice" and 6 s of "music".
    let (pic, voice, music) = (dir.join("pic.mp4"), dir.join("voice.wav"), dir.join("music.wav"));
    let ok = retrocut_media::command("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=gray:s=160x90:r=30:d=6", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "6", "-c:v", "mpeg4", "-c:a", "aac"])
        .arg(&pic)
        .status()
        .unwrap();
    assert!(ok.success());
    make(&voice, "sine=f=440:d=2,volume=0.5");
    make(&music, "sine=f=220:d=6,volume=0.3");

    let mut p = Project::default();
    p.set_fps(30, 1);
    let pic_id = p.add_media(item(&pic, 6.0, true));
    let v_id = p.add_media(item(&voice, 2.0, false));
    let m_id = p.add_media(item(&music, 6.0, false));
    let clip = p.timeline.append(pic_id, "pic", Time::ZERO, Time::from_secs(6.0), Time::from_secs(6.0)).unwrap();
    // Voice from 2 s to 4 s on lane -2; music the whole way on lane -1.
    p.timeline.connect(clip, Time::from_secs(2.0), v_id, "voice", Time::ZERO, Time::from_secs(2.0), -2).unwrap();
    let m = p.timeline.connect(clip, Time::ZERO, m_id, "music", Time::ZERO, Time::from_secs(6.0), -1).unwrap();

    let render = |p: &Project| {
        let mut all = Vec::new();
        mix_all(&plan(p), AUDIO_RATE, |b, _| {
            all.extend_from_slice(b);
            true
        });
        all
    };

    // No settings: music and voice simply add up.
    let plain = render(&p);
    assert_eq!(plain.len(), 6 * AUDIO_RATE as usize * 2);
    let music_alone = rms(&plain, 0.5, 1.5);
    assert!(music_alone > 0.01, "{music_alone}");

    // Fade the music in over a second, and duck it under the voice.
    {
        let s = p.timeline.sound_mut(m).unwrap();
        s.fade_in = 1.0;
        s.duck = true;
    }
    let ducked = render(&p);
    assert!(rms(&ducked, 0.0, 0.2) < music_alone * 0.25, "fade in");
    assert!((rms(&ducked, 1.2, 1.8) / music_alone - 1.0).abs() < 0.03, "full after the fade");
    // While the voice plays the total is lower than voice + full music...
    assert!(rms(&ducked, 2.6, 3.8) < rms(&plain, 2.6, 3.8) * 0.95);
    // ...just after it the music is still coming back up, and later it's full again.
    assert!(rms(&ducked, 4.05, 4.15) < music_alone * 0.8);
    assert!((rms(&ducked, 5.4, 5.95) / music_alone - 1.0).abs() < 0.03);

    // A track fader: music track down 6 dB.
    p.timeline.mix.tracks.insert(-1, -6.0);
    let quieter = render(&p);
    assert!((rms(&quieter, 5.4, 5.95) / music_alone - 0.501).abs() < 0.02);
    p.timeline.mix.tracks.clear();

    // Loudness: an export set to YouTube loudness measures about -14 LUFS.
    p.timeline.mix.loudness = Loudness::Web;
    let out = dir.join("loud.mp4");
    let job = ExportJob { plan: plan(&p), size: (160, 90), backdrop: None, captions: None, overlay_from: Time::ZERO, out: out.clone(), encoder: Encoder::X264 };
    export(&job, |_, _| true).unwrap();
    let probe = retrocut_media::command("ffmpeg")
        .args(["-v", "info", "-nostdin", "-hide_banner", "-i"])
        .arg(&out)
        .args(["-af", "loudnorm=print_format=json", "-f", "null", "-"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&probe.stderr);
    let json = &text[text.rfind('{').unwrap()..=text.rfind('}').unwrap()];
    let v: serde_json::Value = serde_json::from_str(json).unwrap();
    let i: f32 = v["input_i"].as_str().unwrap().parse().unwrap();
    let tp: f32 = v["input_tp"].as_str().unwrap().parse().unwrap();
    assert!((i + 14.0).abs() < 1.0, "exported loudness {i} LUFS");
    assert!(tp < -0.5, "true peak {tp}");
    // The measurement agrees with the mixer.
    let (before, _) = measure_loudness(&plan(&p), |_| true).unwrap().unwrap();
    assert!(before < -14.0);
    std::fs::remove_dir_all(&dir).ok();
}
