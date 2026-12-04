//! Smart disk cache management & 720p all-intra proxies.
//!
//! Unlike traditional NLEs that let render/proxy caches silently grow to tens
//! of gigabytes, AntonCut enforces a bounded LRU budget on disk and cleans
//! orphaned `.part` files automatically on startup.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, SystemTime};

/// Default disk cache cap (512 MB).
pub const DEFAULT_CACHE_CAP_BYTES: u64 = 512 * 1024 * 1024;

pub fn root_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("RetroCut")
}

pub fn proxies_dir() -> PathBuf {
    root_dir().join("proxies")
}

/// The drive a path is on (`D:`), if it has one.
fn drive_of(p: &Path) -> Option<std::ffi::OsString> {
    match p.components().next()? {
        std::path::Component::Prefix(pre) => Some(pre.as_os_str().to_os_string()),
        _ => None,
    }
}

/// Where editing copies of `src` are kept: on the same drive as the footage,
/// in `<drive>\AntonCut cache\proxies`, so a big drive of footage gets its
/// copies there and not on a full C:. Footage on the same drive as the app's
/// own cache keeps them in the cache (so no new folder appears on C:\).
pub fn proxies_dir_for(src: &Path) -> PathBuf {
    match (drive_of(src), drive_of(&root_dir())) {
        (Some(d), home) if Some(&d) != home.as_ref() => {
            let mut dir = PathBuf::from(d);
            dir.push("\\");
            dir.join("AntonCut cache").join("proxies")
        }
        _ => proxies_dir(),
    }
}

/// Every folder editing copies may be in: the app's cache, and the
/// `AntonCut cache` folder on each drive that has one.
pub fn all_proxy_dirs() -> Vec<PathBuf> {
    let mut out = vec![proxies_dir()];
    for letter in b'A'..=b'Z' {
        let dir = PathBuf::from(format!("{}:\\AntonCut cache\\proxies", letter as char));
        if dir.is_dir() {
            out.push(dir);
        }
    }
    out
}

/// How many bytes the editing copies take, everywhere.
pub fn proxies_size() -> u64 {
    all_proxy_dirs()
        .iter()
        .flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten())
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

/// Delete every editing copy; they are made again when needed. Returns the
/// bytes freed. Only `.mp4` files in the proxy folders are touched.
pub fn delete_proxies() -> u64 {
    *LOOKUPS.lock().unwrap() = None;
    let mut freed = 0;
    for dir in all_proxy_dirs() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "mp4") {
                let len = e.metadata().map(|m| m.len()).unwrap_or(0);
                if std::fs::remove_file(&p).is_ok() {
                    freed += len;
                }
            }
        }
    }
    freed
}

/// Deterministic proxy path keyed by source path, size, and mtime so edited
/// source files never reuse a stale proxy.
pub fn proxy_path(src: &Path) -> Option<PathBuf> {
    Some(proxies_dir_for(src).join(format!("{}.mp4", asset_key(src)?)))
}

/// A name for things worked out from a file (its editing copy, its
/// waveform): changes when the file is replaced or edited.
pub fn asset_key(src: &Path) -> Option<String> {
    let meta = std::fs::metadata(src).ok()?;
    let mut h = DefaultHasher::new();
    src.hash(&mut h);
    meta.len().hash(&mut h);
    if let Ok(mt) = meta.modified() {
        if let Ok(d) = mt.duration_since(SystemTime::UNIX_EPOCH) {
            d.as_secs().hash(&mut h);
        }
    }
    Some(format!("{:016x}", h.finish()))
}

/// Where a file's saved waveform goes (small: 2 bytes per 1/50 s). ".wave2":
/// read at 24 kHz so the hiss of an S counts; old ".wave" files were 8 kHz.
pub fn waveform_path(src: &Path) -> Option<PathBuf> {
    Some(root_dir().join("waves").join(format!("{}.wave2", asset_key(src)?)))
}

/// Returns the ready 720p all-intra proxy path if one has been generated
/// (in its folder now, or in the app's cache where older ones were made).
pub fn existing_proxy(src: &Path) -> Option<PathBuf> {
    remembered(src, WHOLE, || look_for_proxy(src))
}

/// The viewer asks for every clip's editing copy each time it refreshes.
/// Each look is a read of the footage's details and up to two file checks,
/// often on a slow USB drive: 0.5 s to 7 s a refresh on a 500-clip project.
/// So answers are kept for a while; making or deleting copies updates them.
const WHOLE: u32 = u32::MAX;
/// Cleaned voice copies are kept under `CLEANED + limit`.
pub(crate) const CLEANED: u32 = 0xF000_0000;
const KEEP_FOUND: Duration = Duration::from_secs(300);
const KEEP_MISSING: Duration = Duration::from_secs(120);

type Lookups = std::collections::HashMap<(PathBuf, u32), (Option<PathBuf>, std::time::Instant)>;
static LOOKUPS: std::sync::Mutex<Option<Lookups>> = std::sync::Mutex::new(None);

pub(crate) fn remembered(src: &Path, k: u32, look: impl FnOnce() -> Option<PathBuf>) -> Option<PathBuf> {
    let key = (src.to_path_buf(), k);
    if let Some((found, at)) = LOOKUPS.lock().unwrap().as_ref().and_then(|m| m.get(&key)) {
        let keep = if found.is_some() { KEEP_FOUND } else { KEEP_MISSING };
        if at.elapsed() < keep {
            return found.clone();
        }
    }
    let found = look();
    note_lookup(key, found.clone());
    found
}

pub(crate) fn note_lookup(key: (PathBuf, u32), found: Option<PathBuf>) {
    LOOKUPS.lock().unwrap().get_or_insert_with(Default::default).insert(key, (found, std::time::Instant::now()));
}

fn look_for_proxy(src: &Path) -> Option<PathBuf> {
    let p = proxy_path(src)?;
    if p.is_file() {
        return Some(p);
    }
    let old = proxies_dir().join(p.file_name()?);
    old.is_file().then_some(old)
}

/// Transcodes `src` into a fast-seek 720p all-intra (`-g 1`) H.264 proxy.
/// Measured on 1080p60 footage: half the size of the old ultrafast/crf 18
/// copies (37 MB against 75 MB for 30 s), and quicker to jump into (96 ms
/// against 134 ms; 575 ms from the original).
pub fn make_proxy(src: &Path) -> Result<PathBuf, String> {
    if let Some(ready) = existing_proxy(src) {
        return Ok(ready);
    }
    let dst = proxy_path(src).ok_or_else(|| "Source file not found".to_string())?;
    let made = encode_proxy(src, &dst, None)?;
    note_lookup((src.to_path_buf(), WHOLE), Some(made.clone()));
    Ok(made)
}

/// Long captures (a 50-minute 1080p60 recording would make a 2 GB copy) get
/// short copies of just the parts the timeline uses: chunk `k` covers
/// `k * CHUNK_STEP` to `k * CHUNK_STEP + CHUNK_LEN` seconds of the file.
/// Chunks overlap by half, so any stretch up to `CHUNK_LEN - CHUNK_STEP`
/// long lies wholly inside one of them.
pub const CHUNK_STEP: f64 = 10.0;
pub const CHUNK_LEN: f64 = 20.0;

/// The chunk that holds `start..end` seconds of a file, if one can.
pub fn chunk_for(start: f64, end: f64) -> Option<u32> {
    (start >= 0.0 && end >= start && end - start <= CHUNK_LEN - CHUNK_STEP).then(|| (start / CHUNK_STEP).floor() as u32)
}

/// Where chunk `k` of `src`'s editing copy goes.
pub fn chunk_proxy_path(src: &Path, k: u32) -> Option<PathBuf> {
    let whole = proxy_path(src)?;
    let stem = whole.file_stem()?.to_string_lossy().to_string();
    Some(whole.with_file_name(format!("{stem}_c{k}.mp4")))
}

/// Chunk `k` of `src`'s editing copy, if it has been made.
pub fn existing_chunk_proxy(src: &Path, k: u32) -> Option<PathBuf> {
    remembered(src, k, || chunk_proxy_path(src, k).filter(|p| p.is_file()))
}

/// Make chunk `k` of `src`'s editing copy.
pub fn make_chunk_proxy(src: &Path, k: u32) -> Result<PathBuf, String> {
    if let Some(ready) = existing_chunk_proxy(src, k) {
        return Ok(ready);
    }
    let dst = chunk_proxy_path(src, k).ok_or_else(|| "Source file not found".to_string())?;
    let made = encode_proxy(src, &dst, Some((k as f64 * CHUNK_STEP, CHUNK_LEN)))?;
    note_lookup((src.to_path_buf(), k), Some(made.clone()));
    Ok(made)
}

/// Encode an editing copy of `src` (or of `from` seconds for `len` seconds).
/// The input seek is exact when encoding, so the copy's 0:00 is `from`.
fn encode_proxy(src: &Path, dst: &Path, range: Option<(f64, f64)>) -> Result<PathBuf, String> {
    if let Some(dir) = dst.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    // A half-made copy left by an AntonCut that closed mid-way is useless:
    // clear it before starting again.
    if let (Some(dir), Some(stem)) = (dst.parent(), dst.file_stem().map(|s| format!("{}.", s.to_string_lossy()))) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with(&stem) && name.ends_with(".part.mp4") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }
    let part = dst.with_extension(format!("{}.part.mp4", std::process::id()));
    let mut cmd = crate::command("ffmpeg");
    cmd.args(["-v", "error", "-nostdin", "-y", "-hwaccel", "auto"]);
    if let Some((from, _)) = range {
        cmd.args(["-ss", &format!("{from:.3}")]);
    }
    cmd.arg("-i").arg(src);
    if let Some((_, len)) = range {
        cmd.args(["-t", &format!("{len:.3}")]);
    }
    cmd.args(["-vf", "scale=-2:720", "-c:v", "libx264", "-preset", "veryfast", "-tune", "fastdecode", "-crf", "23", "-g", "1", "-threads", "2", "-an"])
        .arg(&part)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Below normal priority, so editing stays smooth while it works.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000 | 0x0000_4000);
    }
    let status = cmd.status().map_err(|e| e.to_string())?;
    if !status.success() {
        let _ = std::fs::remove_file(&part);
        return Err("ffmpeg failed to build proxy".into());
    }
    std::fs::rename(&part, dst).map_err(|e| e.to_string())?;
    Ok(dst.to_path_buf())
}

#[derive(Default, Debug, Clone, Copy)]
pub struct CompactStats {
    pub deleted_files: usize,
    pub freed_bytes: u64,
    pub remaining_bytes: u64,
}

fn collect_files(dir: &Path, out: &mut Vec<(PathBuf, u64, SystemTime, bool)>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let p = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            collect_files(&p, out);
        } else if meta.is_file() {
            let is_part = p.to_string_lossy().contains(".part");
            let mt = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            out.push((p, meta.len(), mt, is_part));
        }
    }
}

/// Removes stale `.part` leftovers and evicts oldest-modified cache files if
/// total cache size exceeds `max_bytes`, compacting down to 80% of `max_bytes`.
pub fn compact_cache(max_bytes: u64) -> CompactStats {
    let mut files = Vec::new();
    collect_files(&root_dir(), &mut files);
    let now = SystemTime::now();
    let mut stats = CompactStats::default();
    let mut kept = Vec::new();
    for (p, len, mt, is_part) in files {
        let stale_part = is_part && now.duration_since(mt).unwrap_or_default() > Duration::from_secs(3600);
        if stale_part {
            if std::fs::remove_file(&p).is_ok() {
                stats.deleted_files += 1;
                stats.freed_bytes += len;
            }
        } else {
            stats.remaining_bytes += len;
            kept.push((p, len, mt));
        }
    }
    if stats.remaining_bytes > max_bytes {
        let target = (max_bytes as f64 * 0.8) as u64;
        kept.sort_by_key(|(_, _, mt)| *mt);
        for (p, len, _) in kept {
            if stats.remaining_bytes <= target {
                break;
            }
            if std::fs::remove_file(&p).is_ok() {
                // An editing copy may be among them: look again next time.
                *LOOKUPS.lock().unwrap() = None;
                stats.deleted_files += 1;
                stats.freed_bytes += len;
                stats.remaining_bytes = stats.remaining_bytes.saturating_sub(len);
            }
        }
    }
    stats
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_shot_up_to_ten_seconds_fits_in_one_chunk() {
        use super::chunk_for;
        // Chunk 24 covers 240-260 s.
        assert_eq!(chunk_for(248.0, 255.0), Some(24));
        assert_eq!(chunk_for(249.9, 259.9), Some(24));
        assert_eq!(chunk_for(250.0, 255.0), Some(25));
        assert_eq!(chunk_for(0.0, 3.0), Some(0));
        // Longer than ten seconds: no single chunk holds it.
        assert_eq!(chunk_for(248.0, 260.5), None);
        assert_eq!(chunk_for(-1.0, 2.0), None);
    }

    #[test]
    #[cfg(windows)]
    fn editing_copies_go_on_the_footages_drive() {
        use std::path::{Path, PathBuf};
        let home = drive_of(&root_dir());
        // Footage on another drive: copies beside it, in "AntonCut cache".
        let other = if home.as_deref() == Some(std::ffi::OsStr::new("D:")) { "E:" } else { "D:" };
        let dir = proxies_dir_for(Path::new(&format!(r"{other}\Videos\clip.mp4")));
        assert_eq!(dir, PathBuf::from(format!(r"{other}\AntonCut cache\proxies")));
        // Footage on the app cache's own drive: in the cache, not at its root.
        if let Some(home) = home {
            let same = PathBuf::from(format!(r"{}\Videos\clip.mp4", home.to_string_lossy()));
            assert_eq!(proxies_dir_for(&same), proxies_dir());
        }
    }

    use super::*;

    #[test]
    fn compact_stats_default_is_zero() {
        let s = CompactStats::default();
        assert_eq!(s.deleted_files, 0);
        assert_eq!(s.freed_bytes, 0);
    }
}
