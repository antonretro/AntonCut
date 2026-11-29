//! Finds the footage in the linked library folders. Files are only listed,
//! never moved or copied.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Video,
    Audio,
    Picture,
}

#[derive(Clone, Debug)]
pub struct LibFile {
    pub path: PathBuf,
    pub name: String,
    /// Lower-case path, including game folders, for searching.
    pub key: String,
    /// Which linked folder it was found in.
    pub root: usize,
    pub size: u64,
    pub modified: SystemTime,
    pub kind: Kind,
}

const MAX_DEPTH: usize = 6;

pub fn kind_of(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "m4v" | "flv" | "wmv" | "ts" | "mts" | "m2ts" | "mpg" | "mpeg" => Kind::Video,
        "wav" | "mp3" | "flac" | "ogg" | "m4a" | "aac" | "opus" | "wma" => Kind::Audio,
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" => Kind::Picture,
        _ => return None,
    })
}

fn walk(dir: &Path, root: usize, depth: usize, out: &mut Vec<LibFile>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        // Hidden folders and editor caches hold nothing worth listing.
        if name.starts_with('.') || name.starts_with('$') || name == "CacheClip" {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            if depth < MAX_DEPTH {
                walk(&path, root, depth + 1, out);
            }
        } else if let Some(kind) = kind_of(&path) {
            out.push(LibFile {
                key: path.to_string_lossy().to_lowercase(),
                name,
                path,
                root,
                size: meta.len(),
                modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                kind,
            });
        }
    }
}

/// Every media file in the folders, newest first.
pub fn scan(folders: &[PathBuf]) -> Vec<LibFile> {
    let mut out = Vec::new();
    for (root, dir) in folders.iter().enumerate() {
        walk(dir, root, 0, &mut out);
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified));
    out
}

pub fn size_text(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else if mb >= 1.0 {
        format!("{mb:.0} MB")
    } else {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    }
}

/// "today", "3 days ago", or the date for anything older than a month.
pub fn age_text(modified: SystemTime, now: SystemTime) -> String {
    let days = now.duration_since(modified).unwrap_or(Duration::ZERO).as_secs() / 86_400;
    match days {
        0 => "today".into(),
        1 => "yesterday".into(),
        2..=30 => format!("{days} days ago"),
        _ => {
            let secs = modified.duration_since(SystemTime::UNIX_EPOCH).unwrap_or(Duration::ZERO).as_secs();
            let (y, m, d) = civil(secs as i64 / 86_400);
            format!("{y}-{m:02}-{d:02}")
        }
    }
}

/// Days since 1970-01-01 to (year, month, day).
pub(crate) fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_media_files_by_extension() {
        assert_eq!(kind_of(Path::new("a/2026-11-05 01-07-48.MP4")), Some(Kind::Video));
        assert_eq!(kind_of(Path::new("vo.wav")), Some(Kind::Audio));
        assert_eq!(kind_of(Path::new("banner.jpg")), Some(Kind::Picture));
        assert_eq!(kind_of(Path::new("notes.txt")), None);
        assert_eq!(kind_of(Path::new("noext")), None);
    }

    #[test]
    fn dates_and_sizes_read_well() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_766), (2026, 11, 9));
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(20_766 * 86_400);
        assert_eq!(age_text(now - Duration::from_secs(3 * 86_400 + 5), now), "3 days ago");
        assert_eq!(age_text(SystemTime::UNIX_EPOCH, now), "1970-01-01");
        assert_eq!(size_text(3 * 1_073_741_824), "3.0 GB");
        assert_eq!(size_text(52 * 1_048_576), "52 MB");
    }

    #[test]
    fn scan_finds_nested_media_and_skips_other_files() {
        let dir = std::env::temp_dir().join(format!("retrocut-lib-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        for f in ["a.mp4", "sub/b.wav", "notes.txt"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let found = scan(&[dir.clone()]);
        std::fs::remove_dir_all(&dir).ok();
        let mut names: Vec<_> = found.iter().map(|f| f.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["a.mp4", "b.wav"]);
    }
}

/// Local date and time now: (year, month, day, hour, minute).
fn local_now() -> (i64, i64, i64, i64, i64) {
    #[cfg(windows)]
    {
        #[repr(C)]
        #[derive(Default)]
        struct SystemTime {
            parts: [u16; 8], // year, month, day of week, day, hour, minute, second, ms
        }
        extern "system" {
            fn GetLocalTime(t: *mut SystemTime);
        }
        let mut t = SystemTime::default();
        // SAFETY: GetLocalTime fills the 16-byte SYSTEMTIME we hand it.
        unsafe { GetLocalTime(&mut t) };
        let p = t.parts;
        return (p[0] as i64, p[1] as i64, p[3] as i64, p[4] as i64, p[5] as i64);
    }
    #[allow(unreachable_code)]
    {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        let (y, m, d) = civil(secs.div_euclid(86_400));
        let r = secs.rem_euclid(86_400);
        (y, m, d, r / 3600, r % 3600 / 60)
    }
}

/// "Prompter 2026-11-27 14-05" style stem for a recording made now.
pub(crate) fn recording_stem(prefix: &str) -> String {
    let (y, mo, d, h, mi) = local_now();
    format!("{prefix} {y}-{mo:02}-{d:02} {h:02}-{mi:02}")
}

/// `dir/stem.ext`, or `dir/stem (2).ext`, `(3)`... when that name is taken.
pub(crate) fn unique_path(dir: &std::path::Path, stem: &str, ext: &str, taken: impl Fn(&std::path::Path) -> bool) -> std::path::PathBuf {
    let first = dir.join(format!("{stem}.{ext}"));
    if !taken(&first) {
        return first;
    }
    (2..).map(|n| dir.join(format!("{stem} ({n}).{ext}"))).find(|p| !taken(p)).unwrap()
}

/// Where a new recording named like "Voiceover 2026-11-27 14-05.wav" goes.
pub(crate) fn new_recording_path(dir: &std::path::Path, prefix: &str) -> std::path::PathBuf {
    unique_path(dir, &recording_stem(prefix), "wav", |p| p.exists())
}

#[cfg(test)]
mod recording_name_tests {
    use super::*;
    #[test]
    fn names_get_unique_suffix() {
        let dir = std::path::Path::new("d");
        let stem = "Prompter 2026-11-27 14-05";
        assert_eq!(unique_path(dir, stem, "wav", |_| false), dir.join("Prompter 2026-11-27 14-05.wav"));
        let one = dir.join("Prompter 2026-11-27 14-05.wav");
        assert_eq!(unique_path(dir, stem, "wav", |p| p == one), dir.join("Prompter 2026-11-27 14-05 (2).wav"));
        let two = dir.join("Prompter 2026-11-27 14-05 (2).wav");
        assert_eq!(unique_path(dir, stem, "wav", |p| p == one || p == two), dir.join("Prompter 2026-11-27 14-05 (3).wav"));
    }
    #[test]
    fn stem_has_date_and_time() {
        let s = recording_stem("Voiceover");
        let b = s.as_bytes();
        assert!(s.starts_with("Voiceover 20") && b.len() == "Voiceover 2026-11-27 14-05".len() && b[b.len() - 3] == b'-' && b[b.len() - 6] == b' ');
    }
}
