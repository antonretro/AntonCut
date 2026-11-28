//! AntonCut's log: what the window was doing, kept in a file. Everything
//! written to stderr goes there too, so the last words of a crash that skips
//! the crash report (an allocation that failed, a stack overflow) are kept.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

static FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);

/// Where the log goes.
pub fn path(dir: &Path) -> PathBuf {
    dir.join("AntonCut.log")
}

/// Starts the log in `dir` (a new file once the old one passes 4 MB) and
/// points stderr at it.
pub fn start(dir: &Path, first_line: &str) {
    let _ = std::fs::create_dir_all(dir);
    let p = path(dir);
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > 4_000_000) {
        let _ = std::fs::rename(&p, dir.join("AntonCut.old.log"));
    }
    let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) else { return };
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::Console::{SetStdHandle, STD_ERROR_HANDLE};
        if let Ok(dup) = f.try_clone() {
            // SAFETY: the handle stays open for the rest of the run (leaked on purpose).
            unsafe {
                SetStdHandle(STD_ERROR_HANDLE, dup.as_raw_handle() as _);
            }
            std::mem::forget(dup);
        }
    }
    *FILE.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    line(first_line);
}

/// One line in the log, with the time.
pub fn line(text: &str) {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (h, m, s) = ((secs / 3600) % 24, (secs / 60) % 60, secs % 60);
    if let Some(f) = FILE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        let _ = writeln!(f, "{h:02}:{m:02}:{s:02} UTC  {text}");
        let _ = f.flush();
    }
}

/// How much memory this program is using, in megabytes.
pub fn memory_mb() -> Option<u64> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        // SAFETY: a plain query into a struct we own.
        unsafe {
            let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
            c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) != 0 {
                return Some((c.WorkingSetSize / (1024 * 1024)) as u64);
            }
        }
    }
    None
}

/// Memory the whole computer has left for programs, in megabytes.
pub fn free_memory_mb() -> Option<u64> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        // SAFETY: a plain query into a struct we own.
        unsafe {
            let mut m: MEMORYSTATUSEX = std::mem::zeroed();
            m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut m) != 0 {
                // What can still be handed out, swap file included.
                return Some(m.ullAvailPageFile / (1024 * 1024));
            }
        }
    }
    None
}

/// Free space on the drive holding `path`, in megabytes.
pub fn free_disk_mb(path: &Path) -> Option<u64> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut free = 0u64;
        // SAFETY: a NUL-terminated path and an out value we own.
        if unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) } != 0 {
            return Some(free / (1024 * 1024));
        }
    }
    #[cfg(not(windows))]
    let _ = path;
    None
}

/// How loud a recording is: its integrated loudness (LUFS) and its true
/// peak (dBFS), measured with ffmpeg's EBU R128 meter.
pub fn loudness(path: &Path) -> Option<(f32, f32)> {
    let out = crate::command("ffmpeg")
        .args(["-hide_banner", "-nostats", "-i"])
        .arg(path)
        .args(["-vn", "-af", "ebur128=peak=true", "-f", "null", "-"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stderr);
    let summary = &text[text.rfind("Integrated loudness:")?..];
    let num = |key: &str| -> Option<f32> {
        let at = summary.find(key)? + key.len();
        summary[at..].split_whitespace().next()?.parse().ok()
    };
    Some((num("I:")?, num("Peak:")?))
}

/// The volume change that brings a recording to `target` LUFS without its
/// loudest moment passing -1 dBFS, within what a clip allows (-12..12 dB).
pub fn level_gain(lufs: f32, peak: f32, target: f32) -> f32 {
    (target - lufs).min(-1.0 - peak).clamp(-12.0, 12.0)
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn free_memory_and_disk_are_read() {
        assert!(super::free_memory_mb().is_some_and(|m| m > 0));
        assert!(super::free_disk_mb(std::path::Path::new("C:\\")).is_some_and(|m| m > 0));
    }

    #[test]
    fn a_quiet_recording_is_raised_but_never_past_its_peak() {
        // Quiet with room to spare: raised all the way to the target.
        assert_eq!(super::level_gain(-36.0, -20.0, -26.0), 10.0);
        // Quiet but with loud moments: only as far as the peaks allow.
        assert!((super::level_gain(-36.8, -6.0, -26.0) - 5.0).abs() < 1e-4);
        // Already loud: turned down.
        assert_eq!(super::level_gain(-18.0, -3.0, -26.0), -8.0);
    }
}
