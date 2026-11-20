//! Shared avatar poses and sprite composition for the viewer and exports.

use retrocut_core::avatars::{AvatarClip, Design, Expression, Eyes, Look};
use retrocut_core::{Project, Time};
use std::io::{self, Cursor};
use std::sync::OnceLock;

pub const SIDE: usize = 306;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Pose {
    pub mouth: usize,
    pub blink: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct Word {
    start: Time,
    end: Time,
    shapes: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub start: Time,
    pub clip: AvatarClip,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub clips: Vec<Placed>,
    words: Vec<Word>,
    pub origin: Time,
}

impl Track {
    pub fn new(project: &Project) -> Self {
        let clips: Vec<_> = project
            .timeline
            .avatars
            .iter()
            .filter_map(|clip| {
                Some(Placed {
                    start: project.timeline.avatar_start(clip)?,
                    clip: clip.clone(),
                })
            })
            .collect();
        if clips.is_empty() {
            return Self::default();
        }
        let (words, _) = retrocut_core::captions::spoken(project);
        Self {
            origin: Time::ZERO,
            clips,
            words: words
                .into_iter()
                .filter_map(|word| {
                    let shapes = word_shapes(&word.text);
                    let start = Time::from_secs(word.start);
                    let end = Time::from_secs(word.end);
                    (!shapes.is_empty() && end > start).then_some(Word { start, end, shapes })
                })
                .collect(),
        }
    }

    pub fn pose(&self, placed: &Placed, time: Time) -> Pose {
        let local = (time - placed.start).secs().max(0.0);
        let eyes = placed
            .clip
            .custom
            .as_ref()
            .map_or(placed.clip.eyes, |design| design.eyes);
        let can_blink = eyes != Eyes::CreepyStare
            && (placed.clip.custom.is_some() || placed.clip.look.has_eye_styles());
        let blink = can_blink && (local + (placed.clip.id % 9) as f64 * 0.31) % 3.67 > 3.53;
        let resting = if placed.clip.expression == Expression::Smile {
            0
        } else {
            1
        };
        let relative_time = time - placed.start;
        let on_cue = placed.clip.speech_windows.is_empty()
            || placed
                .clip
                .speech_windows
                .iter()
                .any(|[start, end]| *start <= relative_time && relative_time < *end);
        let mouth = if placed.clip.speak && on_cue {
            let next = self.words.partition_point(|word| word.start <= time);
            self.words
                .get(next.wrapping_sub(1))
                .filter(|word| time < word.end)
                .map_or(resting, |word| {
                    let elapsed = (time - word.start).secs();
                    let length = (word.end - word.start).secs();
                    let phase = elapsed / length;
                    let index =
                        ((word.shapes.len() as f64 * phase) as usize).min(word.shapes.len() - 1);
                    word.shapes[index]
                })
        } else {
            resting
        };
        Pose { mouth, blink }
    }
}

fn word_shapes(text: &str) -> Vec<usize> {
    let mut letters = text
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphabetic())
        .collect::<Vec<_>>()
        .into_iter()
        .peekable();
    let mut shapes = Vec::new();
    while let Some(letter) = letters.next() {
        let next = letters.peek().copied().unwrap_or(' ');
        let pose = match (letter, next) {
            ('o', 'o' | 'u' | 'w') | ('a', 'u' | 'w') => {
                letters.next();
                4
            }
            ('e', 'e' | 'a') | ('a', 'i' | 'y') => {
                letters.next();
                5
            }
            ('s' | 'c' | 't', 'h') => {
                letters.next();
                2
            }
            ('p' | 'b' | 'm', _) => 1,
            ('o' | 'u' | 'w', _) => 4,
            ('a', _) => 3,
            ('e' | 'i' | 'y' | 's' | 'z', _) => 5,
            _ => 2,
        };
        if shapes.last() != Some(&pose) {
            shapes.push(pose);
        }
    }
    shapes
}

impl Placed {
    pub fn end(&self) -> Time {
        self.start + self.clip.duration
    }

    pub fn scale(&self) -> f32 {
        self.clip.scale.clamp(0.08, 1.25)
    }

    pub fn position(&self) -> [f32; 2] {
        self.clip.position.map(|v| v.clamp(0.0, 1.0))
    }

    pub fn bob(&self, time: Time) -> f64 {
        let local = (time - self.start).secs().max(0.0);
        let (phase, rise) = (local * 3.2, (1.0 - local / 0.20).max(0.0));
        phase.sin() * 0.004 + rise * rise * 0.035
    }

    pub fn bob_filter(&self, origin: Time) -> String {
        let local = format!("max(0,t-({:.9}))", (self.start - origin).secs());
        format!("(sin({local}*3.2)*0.004+pow(max(0,1-{local}/0.20),2)*0.035)")
    }
}

macro_rules! art {
    ($name:literal) => {
        include_bytes!(concat!("../assets/avatars/", $name, ".png")).as_slice()
    };
}

fn artwork(look: Look, eyes: Eyes) -> &'static [u8] {
    match (look, eyes) {
        (Look::Anton, Eyes::Friendly) => art!("anton_friendly"),
        (Look::Anton, Eyes::Relaxed) => art!("anton_relaxed"),
        (Look::Anton, Eyes::CreepyStare) => art!("anton_stare"),
        (Look::Arlo, Eyes::Friendly) => art!("arlo_friendly"),
        (Look::Arlo, Eyes::Relaxed) => art!("arlo_relaxed"),
        (Look::Arlo, Eyes::CreepyStare) => art!("arlo_stare"),
        (Look::Matthew, _) => art!("matthew"),
        (Look::Derek, _) => art!("derek"),
        (Look::Najeet, _) => art!("najeet"),
        (Look::Jack, _) => art!("jack"),
        (Look::Pablo, _) => art!("pablo"),
        (Look::StarEyes, _) => art!("juan"),
        (Look::Kyle, _) => art!("kyle"),
        (Look::KyleAfro, _) => art!("kyle_afro"),
        _ => unreachable!("original designs use the parts sheet"),
    }
}

struct Sheet {
    pixels: Vec<u8>,
    width: usize,
    height: usize,
}

impl Sheet {
    fn decode(bytes: &[u8]) -> io::Result<Self> {
        let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info()?;
        let mut pixels = vec![
            0;
            reader
                .output_buffer_size()
                .ok_or(io::ErrorKind::InvalidData)?
        ];
        let info = reader.next_frame(&mut pixels)?;
        if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Self {
            pixels,
            width: info.width as usize,
            height: info.height as usize,
        })
    }

    fn rows(&self, x: usize, y: usize) -> impl Iterator<Item = &[u8]> {
        (y..y + SIDE).map(move |row| {
            let start = (row * self.width + x) * 4;
            &self.pixels[start..start + SIDE * 4]
        })
    }

    fn draw_part(&self, pixels: &mut [u8], index: usize, tint: Option<[u8; 3]>) {
        let columns = self.width / SIDE;
        let rows = self.rows((index % columns) * SIDE, (index / columns) * SIDE);
        for (src, dst) in rows.zip(pixels.chunks_exact_mut(SIDE * 4)) {
            for (src, dst) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
                let alpha = u32::from(src[3]);
                if alpha == 0 {
                    continue;
                }
                let below = u32::from(dst[3]) * (255 - alpha) / 255;
                let total = alpha + below;
                for channel in 0..3 {
                    let color = tint.map_or(u32::from(src[channel]), |c| {
                        u32::from(src[channel]) * u32::from(c[channel]) / 255
                    });
                    dst[channel] =
                        ((color * alpha + u32::from(dst[channel]) * below) / total) as u8;
                }
                dst[3] = total as u8;
            }
        }
    }
}

fn compose(design: &Design, pose: Pose) -> Vec<u8> {
    static PARTS: OnceLock<Sheet> = OnceLock::new();
    let sheet =
        PARTS.get_or_init(|| Sheet::decode(art!("parts")).expect("bundled avatar parts are RGBA"));
    let mut pixels = vec![0; SIDE * SIDE * 4];
    // Index order mirrors the art in make_parts.py.
    let hair = design.hair.min(7);
    let eyes = match (design.eyes, pose.blink) {
        (_, true) => 3,
        (Eyes::Friendly, _) => 0,
        (Eyes::Relaxed, _) => 1,
        (Eyes::CreepyStare, _) => 2,
    };
    let mouth = design.mouth.min(2) * 6 + pose.mouth;
    for (index, color) in [
        (hair, Some(design.hair_color)),
        (8, Some(design.shirt)),
        (9, Some(design.skin)),
        (10 + design.face.min(2), Some(design.skin)),
        (13 + hair, Some(design.hair_color)),
        (21 + design.nose.min(3), Some(design.skin)),
        (25 + design.brows.min(3), Some(design.hair_color)),
        (29 + eyes, None),
    ] {
        sheet.draw_part(&mut pixels, index, color);
    }
    if eyes < 2 {
        sheet.draw_part(&mut pixels, 33 + eyes, Some(design.eye_color));
    }
    sheet.draw_part(&mut pixels, 35 + mouth, Some(design.mouth_color));
    sheet.draw_part(&mut pixels, 53 + mouth, None);
    sheet.draw_part(
        &mut pixels,
        71 + design.accessory.min(5),
        Some(design.accessory_color),
    );
    pixels
}

pub fn pixels(look: Look, eyes: Eyes, custom: Option<&Design>, pose: Pose) -> io::Result<Vec<u8>> {
    if let Some(design) = custom {
        return Ok(compose(design, pose));
    }
    if !look.uses_artwork() {
        let mut design = look.design();
        design.eyes = eyes;
        return Ok(compose(&design, pose));
    }
    let sheet = Sheet::decode(artwork(look, eyes))?;
    let y = if pose.blink && sheet.height >= SIDE * 2 {
        SIDE
    } else {
        0
    };
    Ok(sheet
        .rows(pose.mouth * SIDE, y)
        .flatten()
        .copied()
        .collect())
}

/// A sparse sequence of PNG poses, prepared only for export. Frame timestamps
/// remain on the project's frame grid, including fractional frame rates.
pub(crate) struct Input {
    pub path: std::path::PathBuf,
    pub start: Time,
    pub end: Time,
    pub placed: Placed,
}

pub(crate) fn prepare(
    plan: &crate::Plan,
    folder: &std::path::Path,
    mut progress: impl FnMut() -> bool,
) -> Result<Vec<Input>, String> {
    use std::collections::HashSet;
    use std::fmt::Write as _;

    let track = &plan.avatars;
    let origin = track.origin;
    let (num, den) = (i64::from(plan.fps.0), i64::from(plan.fps.1));
    let at_frame = |index| Time::from_frames(index, num, den);
    let ceil_frame = |time: Time| {
        let ticks = i128::from(time.0.max(0)) * i128::from(num);
        let rate = i128::from(Time::PER_SEC) * i128::from(den);
        ((ticks + rate - 1) / rate) as i64
    };
    let mut inputs = Vec::new();
    for placed in &track.clips {
        if !progress() {
            return Err("cancelled".into());
        }
        let first = ceil_frame(placed.start - origin);
        let end = ceil_frame((placed.end() - origin).min(plan.duration));
        if end <= first {
            continue;
        }
        let mut saved = HashSet::new();
        let mut script = String::from("ffconcat version 1.0\n");
        let written = |script: &mut String, pose: Pose| {
            writeln!(
                script,
                "file a{}-{}-{}.png\noption framerate {num}/{den}",
                placed.clip.id,
                pose.mouth,
                u8::from(pose.blink)
            )
            .unwrap();
        };
        let mut frame = first;
        while frame < end {
            let pose = track.pose(placed, origin + at_frame(frame));
            if saved.insert(pose) {
                if !progress() {
                    return Err("cancelled".into());
                }
                let result = (|| -> io::Result<()> {
                    let image = pixels(
                        placed.clip.look,
                        placed.clip.eyes,
                        placed.clip.custom.as_ref(),
                        pose,
                    )?;
                    let path = folder.join(format!(
                        "a{}-{}-{}.png",
                        placed.clip.id,
                        pose.mouth,
                        u8::from(pose.blink)
                    ));
                    let mut encoder =
                        png::Encoder::new(std::fs::File::create(path)?, SIDE as u32, SIDE as u32);
                    encoder.set_color(png::ColorType::Rgba);
                    encoder.set_depth(png::BitDepth::Eight);
                    encoder.write_header()?.write_image_data(&image)?;
                    Ok(())
                })();
                result
                    .map_err(|error| format!("could not render {}: {error}", placed.clip.name()))?;
            }
            let mut next = frame + 1;
            while next < end && track.pose(placed, origin + at_frame(next)) == pose {
                if next % (num / den).max(1) == 0 && !progress() {
                    return Err("cancelled".into());
                }
                next += 1;
            }
            written(&mut script, pose);
            // Compute the difference of rounded absolute microseconds so
            // individual manifest entries never accumulate timing drift.
            let micros = |index| (at_frame(index).secs() * 1e6).round() as i64;
            writeln!(
                script,
                "duration {:.6}",
                (micros(next) - micros(frame)) as f64 / 1e6
            )
            .unwrap();
            if next == end {
                written(&mut script, pose);
            }
            frame = next;
        }
        let path = folder.join(format!("a{}.ffconcat", placed.clip.id));
        std::fs::write(&path, script)
            .map_err(|error| format!("could not schedule {}: {error}", placed.clip.name()))?;
        inputs.push(Input {
            path,
            start: at_frame(first),
            end: at_frame(end),
            placed: placed.clone(),
        });
    }
    Ok(inputs)
}
