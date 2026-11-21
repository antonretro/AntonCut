# Refactor plan

Goal: the code is easier to change without breaking things. AntonCut works the same before and after each step.

Rules:
- Only start when no other agent is editing the repo. Commit everything first, so each step can be undone.
- Small steps. Each step builds, passes `cargo test`, and gets a windowless screenshot check, then its own commit.
- Move code, don't rewrite it. No feature changes mixed in.

## Biggest files (lines, Nov 19)

| File | Lines | Problem |
|---|---|---|
| retrocut-app/src/main.rs | 4507 | App state, menus, keys, windows, dev flags all in one |
| retrocut-app/src/timeline_ui.rs | 2630 | Drawing, hit-testing, drags, focus mode, tool strip |
| retrocut-app/src/mcp.rs | 2257 | One huge `match` over every AI tool |
| retrocut-core/src/timeline.rs | 2047 | Clip edits, connected clips, groups, markers |
| retrocut-app/src/tracks.rs | 1897 | Rows, headers, row menus |

## Progress
- ✅ Nov 20: the media pool (447 lines) moved to `media_pool_ui.rs`, the top menus (302 lines) to `menus_ui.rs`. `main.rs` went from 4866 to about 4110 lines. Each step: builds, 179 app tests pass, checked on screen.
- ✅ Nov 20: keyboard shortcuts (316 lines) to `keys_ui.rs`, top bar/page tabs/bottom bar (231) to `chrome_ui.rs`, viewer (362) to `viewer_ui.rs`. `main.rs` is now 3203 lines (from 4866).
- ✅ Nov 20: start-up, the command-line files, import, open and save (step 6) to `project_io.rs`. `main.rs` is now 2892 lines. The App struct stays in `main.rs` (moving it would open up every field).
- ✅ Nov 20: timeline markers and the range bar (220 lines) out of `timeline()` into `timeline_marks.rs`, with a small `Geo` (where things are this frame) to pass instead of a dozen locals.
- ✅ Nov 21: the ruler and the clip marks (name band, fades, keyframes, look dot, fx tag, freeze hatching) to `timeline_paint.rs` as plain drawing functions.
- Next: the rest of `timeline()` is one 2000-line function whose parts share many locals (clip rects, drag state). Each part moves out the same way, with `Geo`. Then `mcp.rs`, `timeline.rs`.

## Steps

1. **main.rs → split by job:**
   - `app_state.rs`: the struct and `new`;
   - `keys.rs`: shortcuts;
   - `menus.rs`: the top bar and right-click menus (also where the categorised right-click menu, #request, goes);
   - `dev_flags.rs`: `--picture`, `--footage-picker` and the like.
2. **timeline_ui.rs → split:**
   - `timeline_paint.rs`: drawing only;
   - `timeline_input.rs`: clicks and drags;
   - `timeline_focus.rs`: focus mode lines and header;
   - `timeline_tools.rs`: the tool strip.
3. **mcp.rs → one file per tool group:** clips, titles, sound, scripts, project. A table maps each tool name to its function, so the tool list and the code can't drift apart.
4. **timeline.rs → split:**
   - `storyline.rs`: main row edits;
   - `connected.rs`: clips on other rows, slips and trims;
   - `groups.rs`: sections.
   The public `Timeline` API stays the same, so the app doesn't change.
5. **One edit path.** Every change goes through `edit(name, |t| ...)`, which is one undo step. Find the places that change the timeline directly and route them through it. This fixes undo gaps and live-instance snap-back.
6. **Shared UI pieces** go into anton-ui (buttons, headers, the dim/line overlay), so other suite apps get the same look.

## Order and size

Steps 1–3 are only moves, so they're low risk: about one session each. Step 4 touches the core but is still only moves. Step 5 changes behaviour a little and needs the most testing. Step 6 last.

## Checks after every step

- `cargo test -p retrocut-core -p retrocut-playback`
- `cargo build -p retrocut-app --profile quick -j 4`
- Windowless shots of the main screen, the Top 10 project, focus mode and the footage picker, compared with the shots taken before.
- Open the Top 10 project, export 10 s, compare with the last export.
