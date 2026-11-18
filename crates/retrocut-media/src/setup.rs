//! Getting the tools AntonCut leans on onto a PC that doesn't have them:
//! ffmpeg (reads and exports video, needed) and Python with the
//! faster-whisper package (speech to text for captions, optional).
//!
//! Installing goes through winget, Windows' own installer, so the files come
//! from the same place a person would get them from by hand. Everything
//! here blocks: run it on a thread of its own.

use crate::command;
use std::process::{Command, Stdio};

/// Whether `name args...` runs and ends well, with nothing shown.
fn runs(name: &str, args: &[&str]) -> bool {
    command(name).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// ffmpeg and ffprobe are both there.
pub fn ffmpeg_ready() -> bool {
    runs("ffmpeg", &["-version"]) && runs("ffprobe", &["-version"])
}

/// A working Python (not the Store's stand-in, which fails to run code).
pub fn python_ready() -> bool {
    runs("python", &["-c", "import sys"])
}

/// Python can load faster-whisper, so captions can be made.
pub fn captions_ready() -> bool {
    runs("python", &["-c", "import faster_whisper"])
}

/// Install a winget package for this user. Its own exit code isn't trusted
/// (it reports "already installed" as a failure); the caller checks again.
fn winget(id: &str, extra: &[&str]) -> Result<(), String> {
    let mut cmd = Command::new("winget");
    cmd.args(["install", "--id", id, "-e", "--silent", "--disable-interactivity", "--accept-package-agreements", "--accept-source-agreements"])
        .args(extra)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.status().map(|_| ()).map_err(|_| "winget, Windows' installer, isn't on this PC.".to_string())
}

/// Install ffmpeg if it's missing. `Ok` once it runs.
pub fn install_ffmpeg() -> Result<(), String> {
    if !ffmpeg_ready() {
        winget("Gyan.FFmpeg", &[])?;
    }
    if ffmpeg_ready() {
        Ok(())
    } else {
        Err("ffmpeg didn't install. Restart AntonCut and try again, or install it yourself.".into())
    }
}

/// Install Python (for this user only) if it's missing, then faster-whisper.
/// `Ok` once captions can be made. Takes a few minutes: the package and the
/// libraries it needs are a couple of hundred megabytes.
pub fn install_captions() -> Result<(), String> {
    if !python_ready() {
        winget("Python.Python.3.12", &["--scope", "user"])?;
        if !python_ready() {
            return Err("Python didn't install. Restart AntonCut and try again, or install it from python.org.".into());
        }
    }
    if !captions_ready() {
        let out = command("python")
            .args(["-m", "pip", "install", "--disable-pip-version-check", "faster-whisper"])
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("Python couldn't be started: {e}"))?;
        if !captions_ready() {
            let why = String::from_utf8_lossy(&out.stderr);
            let last = why.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("no reason given").trim().to_string();
            return Err(format!("faster-whisper didn't install: {last}"));
        }
    }
    Ok(())
}
