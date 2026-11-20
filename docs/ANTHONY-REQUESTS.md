# Everything Anthony has asked for (AntonCut), Nov 17-19 2026

Kept up to date so every session (and any AI agent) works from the same list.
Status: **Done** (built, tested, committed), **Partly**, **To do**, **Waiting on Anthony**.

## Top priority now
| # | Request | Status | Notes |
|---|---|---|---|
| 1 | **Fix everything that's broken, highest quality.** A full audit of the editor, then fix issue by issue, each tested in the real app. | To do | Start with the items below; keep a found-and-fixed list here. |
| 2 | Titles and clips **snap back** after being dragged to a new spot (lining clips up with the playhead or with titles). | To do | Likely cause found: another AI (Google Antigravity / Gemini) was connected to AntonCut and editing at the same time (`AntonCut.exe --mcp`, started 18:49 on Nov 19). Confirm with Anthony, then make AntonCut show clearly when an AI is editing and never let it silently undo a hand edit. |
| 3 | **Rebuild the Top 10 timeline** to look like his previous DaVinci Resolve Top 10 (2023 video, 22:08): real structure, not generic clips. **Songs must match their games.** Footage: his own captures first (E:\01 Footage Library), ZebraGamer for gaps, never Nintendo trailers. | To do | Find the old Resolve project; AntonCut can import Resolve projects (`retrocut-import`). |
| 4 | **Double-click a clip** to see the whole source footage and slide which part it uses (for long recordings). | Done (Nov 19) | Footage picker: strip, sound, preview frame; pan (drag the box or click) and trim (drag either end, start stays put); nudges; Use this part (one undo). Pan and trim both tested in the app. | Also fixes **Luigi's Mansion 3_3.mp4** in the Top 10, which shows the menu, not gameplay. |
| 5 | **Hold the 0.3.2 beta** until the editor is in good shape. | Waiting | Version is 0.3.2, What's new is written, notes are in `docs/release-0.3.2-beta.md`, release exe was built Nov 19 00:42. Not published. |

## The editor
| # | Request | Status | Notes |
|---|---|---|---|
| 6 | **Refactor** so the code is easier to edit (and for any agent to work on). | To do | Biggest files: `main.rs` 4,488 lines, `timeline_ui.rs` 2,557, `mcp.rs` 2,257, `tracks.rs` 1,897, `ai_fx.rs` 1,565. Propose a plan first. |
| 7 | **Improve MCP and CLI** so any AI agent (Claude, ChatGPT/Codex, Gemini) can drive and improve AntonCut. | Partly | Live edits into the open window work. To do: an agent guide (what each tool does, examples), more tool coverage, a Gemini Connect button (started, stopped by the spend limit). |
| 8 | **Avatars:** optional (added only with the + button, never by default), redesigned (they look weird), and properly on the timeline. | To do | |
| 9 | The **gear for the game and audio recorder** is confusing: what is it for? Make it clear or redesign it. | To do | |
| 10 | **Documentation** as a whole screen (the current one feels poor). | To do | Learn page (`learn_ui.rs`). |
| 11 | Every animation should have **settings**: editable, dynamic, cool (ease, hit, bounce). | Partly | Impact entrance has Distance, Duration and Bounce. Extend to the other title animations. |
| 12 | **Logo in place of a word** in captions (e.g. the word "AntonCut" shows the logo). | To do | |
| 13 | **Faster rendering**: still pictures and shadows made once. | To do (optional) | Exports are already ~15x faster (343 s to 23 s). |
| 14 | An old automatic test fails (main sound row off screen at 1600x1100). | To do | `windowless.rs` |

## Voice and recording
| # | Request | Status | Notes |
|---|---|---|---|
| 15 | **Prompter** (teleprompter recording): no false check marks, Enter must never change the script, arrow keys mark each line. | Partly | Rebuilt as arrow-key marking. Needs testing with **his real voice**. |
| 16 | **Mic check before recording:** background noise test, level check, tips. | Waiting | Sent to the Prompter session; not confirmed built. |
| 17 | Tell him which **lines are missing** from his recording. | Partly | Built with the Top 10 template and the Prompter; check it works for him. |
| 18 | Voice cuts never clip words; Voice Editor with snap to silence, joins, best take, pauses, undo, drafts. | Done | |
| 19 | Precise word timing (WhisperX method) on the GPU; captions keep edge words; capitals after a full stop. | Done | The word-timing pack (PyTorch, ~5 GB) isn't installed for other users yet. |

## AI showcase
| # | Request | Status | Notes |
|---|---|---|---|
| 20 | AI icon, panel, per-AI glow (Claude orange, ChatGPT teal, Gemini blue/purple), ghost cursor replaying AI edits. | Done | Gemini **Connect** button not yet. |
| 21 | **Discord demo clip:** empty project, a prompt, AI builds the video live. | Done | `D:\antoncut-launch\render\AntonCut-AI-builds-Top5-discord.mp4`, music only. |
| 22 | **Launch / showcase video:** start on the timeline, press the AI button, the edit builds itself, then show the features. | Waiting | Shot list approved; film once the features are solid. |

## Videos
| # | Request | Status | Notes |
|---|---|---|---|
| 23 | AntonCut **intro video**. | Done | `D:\AntonCut Exports\AntonCut Intro (editorial v4).mp4` (and v5 with smooth zooms). |
| 24 | **Top 10 Nintendo Switch games** video. | Partly | List and script final; voiceover being recorded; see #3 and #4. |
| 27 | **Change many clips at once:** volume, mute, look, speed for all selected clips (or "all the game footage"), by hand and through the AI tools, so nothing has to be done clip by clip. | Partly | Sound: done by hand (Sound panel edits every selected clip) and AI (`set_sound` clip_ids / all). Look and speed: check. |
| 39 | **More cool AI animations and interactive features**, building on the glow and ghost cursor (e.g. AI suggestions you can click to accept, live previews of what an AI change will do before it happens). | To do | |
| 38 | **Right-click menu is overloaded:** group it into clear sections (Edit, Clip, Sound, Look, Arrange, AI), rarely used items under "More". | To do | Part of less clutter (#29). |
| 37 | **Pacing script ("breathing room"):** at each section change the voice ends, ~1 s of footage plays alone, the transition, then ~1 s of the next game before the voice starts. Gap adjustable; works by hand and through the AI. Use it in the Top 10. | To do | |
| 36 | **Gaussian blur looks weird:** compare with Resolve, After Effects and others; check half-resolution blurs (shadows are blurred at half size and scaled up), dark halos at see-through edges (blur without premultiplied alpha), and edges darkening at the frame border. Fix so it matches a proper Gaussian. | To do | |
| 35 | **Segments as blocks (compound clips):** each Top 10 entry is one collapsible block on the main timeline; double-click opens it in its own tab to edit alone; back on the main timeline the blocks show transitions between them, and edges follow changes to the first or last clip. Make it easy to use. Inside a block: two lines (start and end) to drag, so the block plays more or less of its contents and the main timeline makes room, changing an entry's length without rebuilding it. | To do | AntonCut has groups, compound clips and tabs already; join them up. Use it for the Top 10 rebuild: he wants the Top 10 built as one block per entry ("let me edit this one, then this one"). |
| 34 | **Imported footage sometimes gets cut oddly** on import. | To do | Ask him for a file where it happens; trace it. |
| 33 | **More Scripts**, all callable by AI agents through the MCP (`run_script` exists). Everything functional and easy. | To do | |
| 32 | **Smart defaults, not option overload (applies everywhere):** one clear button that picks the best option itself (e.g. listens first and picks the noise engine), says in plain words what it chose, keeps choices under "Advanced". AI agents use the same automatic choice. | Rule | |
| 29 | **Less clutter:** no buttons everywhere; each page shows what its job needs and more appears as you open or select things (progressive disclosure). | To do | Pairs with the refactor (#6). |
| 30 | **Audio page = all sound work:** a real mixer (faders per row), the Voice Editor, Make my voice sound good, ducking, bulk volume. | To do | Like Resolve's Fairlight page. |
| 31 | **AI audio:** DeepFilterNet (noise removal), Demucs (split voice / music / game sound, e.g. remove his commentary from captures but keep game audio), an Auphonic-style auto-mix (level voice, duck music, YouTube loudness), maybe Matchering and Pedalboard. One clear button with settings underneath, on the Audio page. Engines are options he can switch: DeepFilterNet (default), RNNoise (light), Resemble Enhance (strongest). He confirmed: rebuild the Auphonic approach and use Pedalboard. | To do | Run locally on his GPU; ask before downloads. |
| 28 | **Clean up and organise the PC and hard drives** (C: is nearly full again: 6.3 GB free on Nov 19). Sort into safe to delete / your call / keep; delete nothing without his OK (the AntonClean idea). | To do | Separate task. |
| 26 | **Source code package for his cousin**, once the new version is in good shape: a clean zip (no build files, nothing private) with a short "how to build" readme. | To do | |
| 25 | **3DS phone Short.** | Waiting on Anthony | What is the 3DS phone, and is there footage or photos? |

## Done (for the record)
Faster exports (geq fades, NVENC default); smooth slow zooms; no cropping of growing pictures; trim no longer drags the neighbouring clip; one window per project; live AI edits; Impact titles, Slide down, Top 10 Must Have preset; Scripts tab with Intro fade and Impact entrance; title drop shadows match the export; footage audio muted in the Top 10; C: cleaned (builds now on the SSD); everything committed (latest `83e190b`).
