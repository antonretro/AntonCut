//! Reads timelines out of a Resolve `Project.db` (SQLite), read-only.
//!
//! The database is opened with `mode=ro&immutable=1`, so nothing is ever
//! written and Resolve's own locks are left alone.

use crate::blob::{self, Val};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("could not open the Resolve project: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("{0}")]
    Other(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Video,
    Audio,
    Generator,
    Transition,
}

/// Media details Resolve keeps for a file (used when the file is offline).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaInfo {
    pub frames: Option<f64>,
    pub fps: Option<f64>,
    pub width: u32,
    pub height: u32,
    pub has_video: bool,
    pub has_audio: bool,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    /// Timeline frames (may have a fraction for audio).
    pub start: f64,
    pub duration: f64,
    /// Frames into the source, counted at the timeline's rate.
    pub source_in: f64,
    pub path: Option<String>,
    /// Resolve's own label: "Cross Dissolve", "Fusion Title", "Rich", ...
    pub pretty: String,
    /// Transitions: 0 = ends on the cut, 1 = starts on the cut, 2 = centred.
    pub alignment: i64,
    pub fields: Vec<u8>,
    pub effects: Vec<u8>,
    /// Fusion composition (Fusion titles, Fusion transitions, Fusion clips).
    pub comp: Option<Vec<u8>>,
    /// The nested timeline when this is a compound clip.
    pub compound: Option<Box<Sequence>>,
    pub media: MediaInfo,
    /// Has a colour grade (a version node graph) on the Color page.
    pub graded: bool,
    pub source_fps: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct Track {
    pub items: Vec<Item>,
    /// Resolve's track flags (raw).
    pub flags: i64,
}

#[derive(Clone, Debug, Default)]
pub struct Sequence {
    pub fps: f64,
    pub width: u32,
    pub height: u32,
    /// Timeline frame where the timeline starts (01:00:00:00 = 3600 × fps).
    pub start: f64,
    pub video: Vec<Track>,
    pub audio: Vec<Track>,
}

#[derive(Clone, Debug)]
pub struct TimelineInfo {
    pub id: String,
    pub name: String,
    pub sequence: String,
    pub items: i64,
}

pub fn open(db: &Path) -> Result<Connection, DbError> {
    let uri = format!("file:{}?mode=ro&immutable=1", db.to_string_lossy().replace('\\', "/").replace('?', "%3f").replace('#', "%23"));
    Ok(Connection::open_with_flags(uri, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX)?)
}

pub fn timelines(c: &Connection) -> Result<Vec<TimelineInfo>, DbError> {
    let mut st = c.prepare(
        "select t.Sm2Timeline_id, t.Name, t.Sequence,
           (select count(*) from Sm2SequenceContainer sc join Sm2SequenceContainer_Sm2TiTrack j on j.DbOwner = sc.Sm2SequenceContainer_id
              join Sm2TiItem_Sm2TiTrack ji on ji.DbOwner = j.DbAssociate where sc.Sm2Sequence_id = t.Sequence)
         from Sm2Timeline t where t.Sequence is not null",
    )?;
    let rows = st.query_map([], |r| Ok(TimelineInfo { id: r.get(0)?, name: r.get::<_, Option<String>>(1)?.unwrap_or_default(), sequence: r.get(2)?, items: r.get(3)? }))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// `"216079|00e0ed137b27a63f"`: whole frames, then a little-endian f64 fraction.
pub fn frames(s: &str) -> f64 {
    let (whole, frac) = s.split_once('|').unwrap_or((s, ""));
    let mut v: f64 = whole.trim().parse().unwrap_or(0.0);
    if frac.len() == 16 {
        let bytes: Vec<u8> = (0..8).filter_map(|i| u8::from_str_radix(&frac[i * 2..i * 2 + 2], 16).ok()).collect();
        if let Ok(b) = <[u8; 8]>::try_from(bytes.as_slice()) {
            let f = f64::from_le_bytes(b);
            if f.is_finite() && f.abs() < 1.0 {
                v += f;
            }
        }
    }
    v
}

fn le_f64(b: &[u8]) -> Option<f64> {
    Some(f64::from_le_bytes(b.get(0..8)?.try_into().ok()?)).filter(|f| f.is_finite())
}

/// `[u32 0][u32 w][u32 0][u32 h]`, big-endian.
fn resolution(b: &[u8]) -> Option<(u32, u32)> {
    let w = u32::from_be_bytes(b.get(4..8)?.try_into().ok()?);
    let h = u32::from_be_bytes(b.get(12..16)?.try_into().ok()?);
    Some((w, h))
}

pub struct Reader<'c> {
    c: &'c Connection,
    media: HashMap<String, MediaInfo>,
    graded: std::collections::HashSet<String>,
}

impl<'c> Reader<'c> {
    pub fn new(c: &'c Connection) -> Reader<'c> {
        // Clips with a colour version table that has more than the default.
        let graded = c
            .prepare("select distinct i.Sm2TiItem_id from Sm2TiItem i join \"ListMgt::LmVersionTable\" v on v.\"ListMgt::LmVersionTable_id\" = i.pLmVerTable")
            .and_then(|mut s| s.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<_, _>>())
            .unwrap_or_default();
        Reader { c, media: HashMap::new(), graded }
    }

    fn media_info(&mut self, media_ref: &str) -> MediaInfo {
        if let Some(m) = self.media.get(media_ref) {
            return m.clone();
        }
        let mut info = MediaInfo::default();
        let row: Option<(Option<String>, Option<String>, Option<Vec<u8>>)> = self
            .c
            .query_row("select Video, EmbeddedAudio, MediaExtents from Sm2MpMedia where Sm2MpMedia_id = ?", [media_ref], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()
            .ok()
            .flatten();
        if let Some((video, audio, extents)) = row {
            if let Some(v) = video {
                let r: Option<(Option<Vec<u8>>, Option<Vec<u8>>)> =
                    self.c.query_row("select Time, Geometry from BtVideoInfo where BtVideoInfo_id = ?", [&v], |r| Ok((r.get(0)?, r.get(1)?))).optional().ok().flatten();
                if let Some((time, geo)) = r {
                    info.has_video = true;
                    if let Some(t) = time.as_deref().and_then(blob::keyed_dict) {
                        if let Some(Val::Int(n)) = t.get("NumFrames") {
                            info.frames = Some(*n as f64);
                        }
                        if let Some(Val::Bytes(f)) = t.get("FrameRate") {
                            info.fps = le_f64(f);
                        }
                    }
                    if let Some(Val::Bytes(res)) = geo.as_deref().and_then(blob::keyed_dict).and_then(|g| g.get("Resolution").cloned()) {
                        if let Some((w, h)) = resolution(&res) {
                            (info.width, info.height) = (w, h);
                        }
                    }
                }
            }
            info.has_audio = audio.is_some();
            if let Some(e) = extents.filter(|e| e.len() >= 16) {
                // [f64 start secs][f64 duration secs], little-endian.
                if let (Some(d), None) = (le_f64(&e[8..16]), info.frames) {
                    info.frames = Some(d);
                    info.fps = Some(1.0);
                }
            }
        }
        self.media.insert(media_ref.to_string(), info.clone());
        info
    }

    /// Reads a whole sequence (timeline or compound clip), with nested
    /// compound clips read too (to a depth of 8).
    pub fn sequence(&mut self, seq: &str, depth: u32) -> Result<Sequence, DbError> {
        let (rate, res, extents): (Option<Vec<u8>>, Option<Vec<u8>>, Option<Vec<u8>>) =
            self.c.query_row("select FrameRate, Resolution, MediaExtents from Sm2Sequence where Sm2Sequence_id = ?", [seq], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        let fps = rate.as_deref().and_then(le_f64).filter(|f| *f > 1.0).unwrap_or(60.0);
        let (width, height) = res.as_deref().and_then(resolution).unwrap_or((1920, 1080));
        let start_secs = extents.as_deref().and_then(le_f64).unwrap_or(3600.0);
        let mut out = Sequence { fps, width, height, start: (start_secs * fps).round(), video: Vec::new(), audio: Vec::new() };

        let tracks: Vec<(String, String, i64)> = {
            let mut st = self.c.prepare(
                "select j.DbAssociate, j.DbPropertyName, coalesce(t.Flags, 0) from Sm2SequenceContainer sc
                   join Sm2SequenceContainer_Sm2TiTrack j on j.DbOwner = sc.Sm2SequenceContainer_id
                   join Sm2TiTrack t on t.Sm2TiTrack_id = j.DbAssociate
                  where sc.Sm2Sequence_id = ? order by j.DbPropertyName, j.DbIndex",
            )?;
            let rows = st.query_map([seq], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            rows.collect::<Result<_, _>>()?
        };
        for (track, prop, flags) in tracks {
            let mut t = Track { items: self.items(&track, depth)?, flags };
            t.items.sort_by(|a, b| a.start.total_cmp(&b.start));
            match prop.as_str() {
                "VideoTrackVec" => out.video.push(t),
                "AudioTrackVec" => out.audio.push(t),
                _ => {}
            }
        }
        Ok(out)
    }

    fn items(&mut self, track: &str, depth: u32) -> Result<Vec<Item>, DbError> {
        type Row = (String, String, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, Option<i64>, Option<Vec<u8>>, Option<Vec<u8>>, Option<Vec<u8>>, Option<String>, Option<Vec<u8>>);
        let rows: Vec<Row> = {
            let mut st = self.c.prepare(
                "select i.Sm2TiItem_id, i.DbType, i.Name, i.Start, i.Duration, i.\"In\", i.MediaFilePath, i.PrettyType, i.AlignmentType,
                        i.FieldsBlob, i.EffectFiltersBA, ct.CompositionBA, i.MediaRef, i.MediaFrameRate
                   from Sm2TiItem_Sm2TiTrack j join Sm2TiItem i on i.Sm2TiItem_id = j.DbAssociate
                   left join Sm2TiCompositionTable ct on ct.Sm2TiCompositionTable_id = i.CompositionTable
                  where j.DbOwner = ? order by j.DbIndex",
            )?;
            let rows = st.query_map([track], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?, r.get(13)?))
            })?;
            rows.collect::<Result<_, _>>()?
        };
        let mut out = Vec::new();
        for (id, db_type, name, start, dur, inn, path, pretty, align, fields, effects, comp, media_ref, mfr) in rows {
            let kind = match db_type.as_str() {
                "Sm2TiVideoClip" => Kind::Video,
                "Sm2TiAudioClip" => Kind::Audio,
                "Sm2TiGenerator" => Kind::Generator,
                "Sm2TiTransition" => Kind::Transition,
                _ => continue,
            };
            let media = media_ref.as_deref().map(|m| self.media_info(m)).unwrap_or_default();
            let mut compound = None;
            if let (Some(m), true) = (&media_ref, depth < 8) {
                let nested: Option<(String, Option<String>)> =
                    self.c.query_row("select DbType, Sequence from Sm2MpMedia where Sm2MpMedia_id = ?", [m], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
                if let Some((t, Some(s))) = nested {
                    if t == "Sm2MpCompoundClip" || t == "Sm2MpTimelineClip" {
                        compound = Some(Box::new(self.sequence(&s, depth + 1)?));
                    }
                }
            }
            out.push(Item {
                graded: self.graded.contains(&id),
                id,
                kind,
                name: name.unwrap_or_default(),
                start: frames(start.as_deref().unwrap_or("0")),
                duration: frames(dur.as_deref().unwrap_or("0")),
                source_in: inn.as_deref().map(frames).unwrap_or(0.0),
                path: path.filter(|p| !p.is_empty()),
                pretty: pretty.unwrap_or_default(),
                alignment: align.unwrap_or(2),
                fields: fields.unwrap_or_default(),
                effects: effects.unwrap_or_default(),
                comp,
                compound,
                media,
                source_fps: mfr.as_deref().and_then(le_f64).filter(|f| *f > 0.0),
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_strings() {
        assert_eq!(frames("216000"), 216000.0);
        let v = frames("216079|00e0ed137b27a63f");
        assert!((v - 216079.0432).abs() < 0.001, "{v}");
    }
}
