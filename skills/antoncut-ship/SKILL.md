---
name: antoncut-ship
description: Check an AntonCut video for problems and export it - quality check, fix what it finds, loudness, subtitles file, final render. Use when the user says ship, export, render, finish, upload-ready, "is it ready", or asks for a quality check or review of an AntonCut edit.
---
Needs AntonCut's `retrocut` tools (see `antoncut-edit` for adding them). All times are seconds.

## Steps
1. `project_info`: confirm the format (16:9, 9:16...) and length are what the user wants. Wrong format: `set_format` first, then re-check framing with `render_frame`.
2. `relink_missing` if any media is reported missing. Do not export with offline clips.
3. `quality_check`. It returns a summary, counts by severity and a list of problems, each with its time and kind (black frames, frozen picture, silence, and more).
4. **Fix or report every problem**, worst first:
   - black or frozen stretch: `list_timeline` to find the clip at that time, then `trim_clip` or `delete_clip`, or tell the user if it looks intended (a deliberate freeze frame, a title card).
   - silence: trim it, or leave it and say so if a title or b-roll covers it.
   - Re-run `quality_check` after fixes. Stop when it is clean or when what is left is intended; list what you left and why.
5. Loudness: `set_mix` loudness "web" (-14 LUFS, YouTube). Music under speech should have `duck` on (`set_sound`).
6. Captions, if the video has speech: `list_captions`, read them through, fix names and mishearings with `edit_caption`. `export_subtitles` to a `.srt` beside the video for YouTube.
7. `render_frame` at three or four spread-out times (start, a title, the middle, the end) and look at each.
8. `export` to the path the user gave, or beside the project as `<name>.mp4`. encoder "x264" unless they ask for speed ("nvenc"). Export to a drive with space: this PC's C: is usually full, prefer D:.

## Report
Give: the file path and size, length, format, what the quality check found and what you did about each item, and anything still open. If the export failed, give the error line and do not offer a file that does not exist.
