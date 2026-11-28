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
