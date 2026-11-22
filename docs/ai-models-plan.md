# Small AI models plan (written Nov 21, 2026)

Anthony, Nov 21: "Let's see if we can add a lot of these tomorrow, even if
they're optional and downloadable. If they're small, we might as well just
include them."

Everything runs on this PC; nothing is uploaded. AntonCut quietly works
without any model that isn't there (like menu spotting does now).

## The rule

- **Small (about 20 MB or less): built in.** Shipped with AntonCut.
- **Bigger: optional packs.** A "Packs" list in Preferences shows each pack,
  what it does, its size and its source, and installs it with one click
  (Anthony approves each download). Packs live in
  `%LOCALAPPDATA%\RetroCut\models\<pack>`, like the CLIP model does now.
- One runner for all of them: ONNX Runtime inside AntonCut (the `ort`
  crate), no Python needed, so the packs work on any PC (done Nov 22; see
  Runner below).

## The models, in order of value

| # | Model | Size | Built in / pack | What it does in AntonCut |
|---|---|---|---|---|
| 1 ✅ | CLIP text encoder (clip-vit-base-patch32, quantized ONNX) | ~64 MB | pack (with the image model already downloaded) | **Search footage by describing it** ("coaster loop", "boss fight"); match B-roll to what each script line says; tag clips in the library. Done Nov 22: Library page "Describe a shot", AI tools `index_footage` / `find_shots` (`retrocut-media/src/clip_search.rs`); 4 videos looked at in 27 s, a search takes about 1 s |
| 2 ✅ | Silero VAD | ~2 MB | built in | Exact speech detection. Done Nov 22 (`retrocut-media/src/vad.rs`): Take Picker, Tighten pauses and the Voice Editor never treat heard talking as silence. Still to use it for: ducking |
| 3 ✅ | DeepFilterNet | ~10 MB | built in | Voice noise and echo removal, better than ffmpeg's afftdn. Done Nov 22 (`retrocut-media/src/voice_clean.rs`, `retrocut-app/src/clean_ui.rs`): the DSP ported to Rust; Noise removal uses a cleaned copy. Fan noise 5.0 -> 14.0 dB voice-to-noise, game sound 10.0 -> 15.8 dB (afftdn: -3.7 dB); 16x real time |
| 4 ✅ | Beat tracking: a DSP tracker in `retrocut-core/src/beats.rs` (onsets, tempo, Ellis dynamic programming, bars), no model needed. Checked on "Sunny Day Park" against its MIDI: 139.9 BPM (true 140), beats within ~20 ms | none | built in | Beat markers on music, and a "cut to the beat" button (the trailer's beats were worked out by hand) |
| 5 ✅ | YAMNet (sound events) | ~15 MB | built in | Hears laughs, cheers, explosions, crashes. Done Nov 22 (`retrocut-media/src/sound_events.rs`): Make a Short counts them; AI tool `hear_moments`. 10 min of sound in about 2 s |
| 6 | Demucs (htdemucs) | ~80 MB | pack | Separate voice from game music: remove game music under commentary, or keep only music |
| 7 | RIFE (frame interpolation) | ~10 MB | built in | Smooth slow motion from 60 fps, smoother speed ramps |
| 8 | Real-ESRGAN small / Anime4K shaders | 5-20 MB | built in | Upscale Wii / GameCube / N64 captures to crisp 1080p |
| 9 | Selfie segmentation (MediaPipe) | <1 MB | built in | Face cam without a green screen |
| 10 | YuNet face detection | 0.3 MB | built in | Smart 9:16 reframe keeping the face; auto PiP placement |
| 11 | TransNetV2 | ~10 MB | built in | Reliable cut detection in trailers and edited footage |
| 12 | PaddleOCR mobile | ~10 MB | built in | Read on-screen text: "MISSION FAILED", stage names, titles; auto chapters; helps menu spotting |
| 13 | Text-to-speech (Qwen3-TTS, already on this PC; or Piper ~60 MB) | pack | pack | A scratch voiceover from the script to time the edit before recording |

Each model: check its licence allows shipping it (Apache/MIT/BSD are fine;
note anything else and ask Anthony), measure speed on this PC, add a test
with a real clip, and an AI tool so Claude can use it too.

## Runner (done Nov 22)

All models run inside AntonCut through ONNX Runtime (`ort` crate,
`load-dynamic`): `retrocut-media/src/onnx.rs`. `onnxruntime.dll` (1.31, MIT)
is loaded from beside AntonCut.exe, else `<cache root>untime\` (copied
there from a Python onnxruntime install when one exists). The CLIP tokenizer,
YAMNet's log-mel, Silero's batching and DeepFilterNet's DSP are Rust; each
was checked against the Python version (same token ids, same menu odds, same
speech stretches, same sound events). Preferences > AI packs installs each
pack with one click (`retrocut-app/src/packs_ui.rs`). Ship `onnxruntime.dll`
beside AntonCut.exe in a release.

## Order for tomorrow

1. The wobbly slow-zoom fix (docs/gpu-preview-plan.md, top).
2. The runner (ort crate or keep Python) and the Packs list.
3. Models 1-5 (the biggest everyday wins).
4. GPU preview phase 1, then the remaining models as time allows.
