//! Quiet mode: while a voice recording runs, background work steps aside so
//! the processor, the graphics card and their fans stay calm (and quiet in
//! the mic). The app turns it on and off; workers check it between jobs.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

static ON: AtomicBool = AtomicBool::new(false);

/// Whether quiet mode is on.
pub fn on() -> bool {
    ON.load(Relaxed)
}

/// Turns quiet mode on or off. Returns true when that changed it. Helper
/// programs already running (ffmpeg and the like) drop to the lowest
/// priority while it is on, and go back to normal after.
pub fn set(quiet: bool) -> bool {
    if ON.swap(quiet, Relaxed) == quiet {
        return false;
    }
    set_children_priority(quiet);
    true
}

/// Call often while quiet mode is on: about every two seconds it lowers
/// helper programs started since (ones not made through `command`).
pub fn keep_low() {
    use std::sync::atomic::AtomicU64;
    use std::time::{SystemTime, UNIX_EPOCH};
    static LAST: AtomicU64 = AtomicU64::new(0);
    if !on() {
        return;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    if now.saturating_sub(LAST.load(Relaxed)) >= 2000 {
        LAST.store(now, Relaxed);
        set_children_priority(true);
    }
}

/// Blocks a background worker while quiet mode is on. Call it between jobs,
/// never while holding something the window needs.
pub fn wait() {
    while on() {
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[cfg(windows)]
fn set_children_priority(low: bool) {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcessId, OpenProcess, SetPriorityClass, IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
        PROCESS_SET_INFORMATION,
    };
    // SAFETY: plain Win32 calls on handles opened and closed here.
    unsafe {
        let me = GetCurrentProcessId();
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut entry) != 0;
        while more {
            if entry.th32ParentProcessID == me {
                let h = OpenProcess(PROCESS_SET_INFORMATION, 0, entry.th32ProcessID);
                if !h.is_null() {
                    SetPriorityClass(h, if low { IDLE_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS });
                    CloseHandle(h);
                }
            }
            more = Process32NextW(snap, &mut entry) != 0;
        }
        CloseHandle(snap);
    }
}

#[cfg(not(windows))]
fn set_children_priority(_low: bool) {}

#[cfg(test)]
mod tests {
    #[test]
    fn set_says_when_it_changed() {
        assert!(super::set(true));
        assert!(!super::set(true));
        assert!(super::on());
        assert!(super::set(false));
        assert!(!super::on());
    }
}
