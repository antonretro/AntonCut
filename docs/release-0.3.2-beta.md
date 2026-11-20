Fifth beta of AntonCut, a free video editor for Windows built for fast YouTube videos and Shorts. Much of this was built in the last two days and has had little testing by hand, so expect rough edges and keep copies of anything important.

## New in this beta

**Much faster exports**
- Exports are about **15 times faster**. A 34-second 1080p video went from almost 6 minutes to about 23 seconds. Fades no longer work out every pixel one by one, and your graphics card (NVIDIA, Intel or AMD) now encodes the video when there is one.
- **Slow zooms are smooth.** They no longer grow in 2-pixel steps, and pictures that grow or pop in are never cut down to their first frame's size.

**Voice**
- **Voice Editor:** work on one recording at a time, with its waveform and every word under it. Drag where each cut goes (edges snap to real silence), hear each join, check every join in turn, pick the best take of a line you said twice, and apply. Closing it or switching recordings keeps your work as a draft.
- **Cuts never clip a word.** Cuts land in real silence after a word has ended, even in a slowly said word, and leave a natural pause between lines.
- **Prompter:** record your script line by line, teleprompter style, from the Script page. Press → to move on. Lines you haven't recorded yet are listed, so you can record in parts.
- **Make my voice sound good:** one click cleans up and levels every voice and lowers the music under it.

**Captions**
- **Exact word timing:** with the optional word-timing pack installed, Make captions pins every word to where it's really said (on the graphics card), and Whisper runs on the graphics card too.
- Words at the edge of a cut still show, a sentence after a full stop starts with a capital, timeline caption blocks show whole words only, and a caption line can gain a missing word.

**Titles and templates**
- **Impact entrance:** a title falls or shoots in, hits, bounces and settles. Give two titles opposite sides and they crash together in the middle. Distance, Duration and Bounce are adjustable, and it's made as keyframes so you can fine-tune it.
- **Top 10 Must Have** preset (one click places both lines), a **Slide down** animation, and title drop shadows that look the same in the viewer as in the export.
- **Top 10 template:** one section per entry from your script's # headings, each with a number card and slots for voiceover and footage.
- **Scripts tab:** one-click routines such as Intro fade and Impact entrance, plus your own (paste one from ChatGPT or Claude).

**Stabilization & FX Keyframes**
- **Video stabilization:** smooth out shaky footage in the Effects inspector (Quick single-pass or 2-pass with Shake sensitivity, Smoothing, Accuracy, and Auto-zoom). Runs in the background and keeps your original clip for Undo. Also available to AI tools (`stabilize_clip`).
- **Effect-strength keyframes:** animate any blendable effect slider (Gaussian blur, glow, vignette, CRT, VHS, etc.) over time with easing (`Linear`, `Ease in`, `Ease out`, `Ease in & out`, `Hold`, and custom Bézier curves). Works in both live preview and export, and keeps timing intact across splits and trims.
- **Motion & FX Keyframe Dope Sheet:** keyframeable effects now appear alongside Motion rows in the **Motion** tab (`All Keyframes`, `Position`, `Scale`, `Rotation`, `Opacity`, `Crop`, plus `FX · …` rows). Right-click any video/picture clip and pick **Edit animation…** to jump straight to it.
- **Cleaner right-click menu:** widened to single-line items and organized into compact submenus (**Background**, **Transitions**, **Copy & Paste**, **Group & Link**, **Audio & Voice**) with **Edit animation…** at the top.

**AI**
- **One window per project:** opening a project that's already open brings its window forward.
- **AI edits appear live** in the open window. An **AI button** shows what's connected (Claude, ChatGPT), with a glow and a ghost cursor that replay each change—including **opening the Inspector, switching to the edited tab/section, and sliding the changed sliders live**. Every AI change is one undo step.

**More**
- **Several projects open at once** as tabs, and clips can be copied between them.
- **Editing copies (proxies)** of camera and phone footage are made in the background, so the preview jumps to any spot about six times faster.
- **My elements:** your own reusable files (a green-screen explosion, a subscribe button) in the Elements tab, with AntonCut's theme music built in.
- **Get ready:** a check for ffmpeg and captions, with a button that installs what's missing.
- **Timeline fix:** dragging the edge of one selected clip no longer moves the clip next to it. Both change only when both are selected, or with the Trim tool.

## Use AntonCut with your AI
The easy way: in AntonCut, click the **AI button** in the top bar, then **Connect**.

Or paste this into your AI agent (Claude Code, Codex, Gemini CLI, or any agent that can use MCP tools):

> Connect to AntonCut: add an MCP server named "antoncut" that runs `C:\path\to\AntonCut.exe --mcp` (stdio), then list its tools and open my project.

Or run the one-line command for your agent (put in where your AntonCut.exe is):
- **Claude Code:** `claude mcp add --scope user antoncut -- "C:\path\to\AntonCut.exe" --mcp`
- **Gemini CLI:** `gemini mcp add antoncut "C:\path\to\AntonCut.exe" --mcp`
- **Codex:** add to `%USERPROFILE%\.codex\config.toml`:
  ```toml
  [mcp_servers.antoncut]
  command = 'C:\path\to\AntonCut.exe'
  args = ["--mcp"]
  ```

Then just ask, for example: *"Put my clips in order, add a Top 10 title, and mute the game audio."* Changes appear live in your open AntonCut window, and each one can be undone.

## Known limits
- The Prompter and the AI live-edit features are brand new and have mostly been tested with test voices and test projects.
- Exact word timing needs the optional word-timing pack (PyTorch, about 5 GB), which isn't installed for you yet. Without it, captions use Whisper's own timings as before.
- Verified with core, playback, render-matching, stabilization, FX keyframe drag, and AI Inspector animation tests plus visual screenshot checks.

## Download
`AntonCut.exe` below. No install needed: put it anywhere and run it. Captions need Python with faster-whisper; AntonCut offers to install it.
