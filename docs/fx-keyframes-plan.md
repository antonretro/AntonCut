# FX Keyframes & Opacity-Only Native Zoomed Crop — Design Plan

> Target repo: `C:\Users\Anthony\Documents\Projects\AntonRetro-Editor`  
> Authoring date: 2026-11-19

---

## 1. Overview & Goal

Right now, every effect on a clip in AntonCut holds one static `amount: f32` for the entire duration of the clip (`crates/retrocut-core/src/effects.rs`). To make an effect like **Gaussian blur** ramp up smoothly before a title appears (e.g., 4 keyframes: `0% → 0% → 22% → 22%`), users currently have to split the clip into sharp/blurred halves with a Cross Dissolve or stack duplicate clips.

This plan adds:
1. **FX Amount Keyframes (`Effect::keys`)** across the entire stack (`retrocut-core`, `retrocut-playback`, `retrocut-app`, and `antoncut` MCP) so any effect slider (`blur`, `box_blur`, `lens_blur`, `directional_blur`, `surface_blur`, `glow`, `vignette`, `crt`, etc.) can be keyframed directly on a single clip and edited interactively in the Inspector and Timeline.
2. **Opacity-Only Native Zoomed Crop (`crates/retrocut-playback/src/decode.rs`)** so zoomed overlays (`> 100%`, e.g., `200%`/`210%`) that animate **only opacity** (for instance, fading in a blurred stacked copy) still keep the full native-resolution crop path instead of falling back to the low-res preview scaler.

---

## 2. Core Data Model (`crates/retrocut-core`)

### 2.1 `crates/retrocut-core/src/effects.rs`
Reuse `crate::motion::Ease` and `crate::time::Time` (same easing curves as Motion keyframes: `Linear`, `EaseIn`, `EaseOut`, `EaseInOut`, `Hold`, `Bezier([f32; 4])`):

```rust
/// One timed strength point on an effect.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EffectKey {
    /// Time from the start of the clip.
    pub at: Time,
    /// Effect amount at `at` (0.0 ..= 1.0).
    pub amount: f32,
    /// Curve from this keyframe to the next.
    pub ease: Ease,
}
```

Extend `Effect` backwards-compatibly (existing `.acproj` / `.rcproj` files load with `keys: Vec::new()`):

```rust
pub struct Effect {
    pub kind: String,
    pub amount: f32,
    pub on: bool,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub dials: BTreeMap<String, f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colour: Option<[u8; 3]>,
    /// Optional timed keyframes for `amount`. Empty = constant `self.amount`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<EffectKey>,
}
```

Add helper methods on `Effect` (mirroring `Motion`):
- `is_animated(&self) -> bool` — `self.keys.len() >= 2` (or `self.keys.windows(2).any(|w| (w[0].amount - w[1].amount).abs() > 1e-4)`).
- `amount_at(&self, at: Time) -> f32` — returns `self.amount` when `keys` is empty, clamps before first / after last keyframe, and evaluates easing (`Ease`) between adjacent keyframes.
- `set_key(&mut self, at: Time, amount: f32, ease: Ease)` — updates an existing keyframe within `<= 0.04s` or inserts sorted by `at`.
- `remove_key_near(&mut self, at: Time) -> bool` — removes a keyframe within `<= 0.04s` of `at`.
- `clear_keys(&mut self)` — removes all keyframes (`amount` becomes static again).
- `amount_expr(&self, offset: f64, var: &str) -> String` — builds an FFmpeg expression (`lerp` / cubic / `between(T,...)`) matching `Motion::expr(offset, "T", ...)`, usable directly in FFmpeg `blend` / `geq` filters so preview and export stay identical frame-for-frame.

### 2.2 `crates/retrocut-core/src/timeline.rs`
Keep FX keyframes synced on clip edits just like `Motion::keys`:
- **`split_at`**: keep `keys` with `k.at <= split_offset` on the left clip (inserting a boundary keyframe at `amount_at(split_offset)` if needed), and shift right-clip keys by `-split_offset` (`>= 0`).
- **`trim_start` / `trim_connected_start`**: shift `Effect::keys` by `-delta` cleanly so keyframes stay pinned to the media content (clamping or inserting a boundary keyframe at `0.0` when trimming inward past an earlier key).
- **`playback/src/plan.rs`**: add `fx_offset: f64` (or keep `clip_offset` matching `Overlay::offset` so segmented renders evaluate `T + offset` seamlessly across transition boundaries and trimmed segments).

---

## 3. FFmpeg Playback & Export Pipeline (`retrocut-core` + `retrocut-playback`)

### Milestone 1 — Universal Wet / Dry Keyframe Blend (`filter_at` / `effects.rs`)
Works identically for **all 50+ effects** (every blur type, CRT, VHS, glow, color wash, vignette, etc.) with one shared implementation in `retrocut-core/src/effects.rs`:

1. When `!e.on`, skip as today.
2. When `!e.is_animated()`, run the exact single-pass filter string from `one(e, ...)` (zero overhead for unkeyframed effects).
3. When `e.is_animated()` is `true`:
   - Compute `peak = e.keys.iter().map(|k| k.amount).fold(e.amount, f32::max).clamp(0.0, 1.0)`. If `peak < 0.005`, skip (all-zero curve).
   - Split the stream: `split[{tag}dry][{tag}wet_in]`.
   - Build the wet branch by calling `one(&Effect { amount: peak, ..e.clone() }, ...)` on `[{tag}wet_in] -> [{tag}wet]`.
   - Compute normalized wet weight `W(t) = clip((amount_expr / peak), 0, 1)`:
     - **Fast path** (monotonic single ramp from `0 -> 1` or `1 -> 0` using linear fade): convert `[{tag}wet]` to `format=rgba`, apply `fade=t=in:st=...:d=...:alpha=1` (or `t=out`), and `[{tag}dry][{tag}wet]overlay=format=auto` — hardware-fast, zero per-pixel scripting!
     - **General path** (4-point curves like hold-then-ramp, bumps, oscillations, custom Bézier): blend dry & wet with FFmpeg `blend=all_expr='A*(1-K)+B*K'` (or RGBA `geq` / `overlay` when alpha matters so transparent overlays keep clean alpha).
4. Because preview and export both share `retrocut_core::effects::filter_at`, a 4-point curve (`0% → 0% → 22% → 22%`) renders identically in the live viewer, `--picture`, `render_frame`, and final export.

### Optional Milestone 2 — True Variable-Radius Blur
For blurs (`blur` / `box_blur` / `lens_blur`), FFmpeg `gblur` supports `sendcmd` for runtime `sigma` updates:
- Adding `sendcmd` updates `sigma` dynamically per frame (useful if the user wants the blur kernel radius itself to expand from `0 → 12px` rather than a crisp-to-blurred dissolve).
- Keep Milestone 1 as the universal default for all FX and add true radius animation later as a fast upgrade only for `blur` if needed.

### Companion Fix — Opacity-Only Native Zoomed Crop (`crates/retrocut-playback/src/decode.rs`)
Currently `decode.rs:375` sets:
```rust
let moves = animated || now.rotation.abs() > 1e-3 || o.src.effects.iter().any(|e| e.on && e.moves_overlay());
```
Because `animated` is `true` whenever `m.keys.len() >= 2`, even an **opacity-only fade** on a `200%+` zoomed overlay sets `moves = true` and bypasses the native-resolution crop path.

**Fix:** Split `moves` into geometric motion vs. opacity animation:
- `let moves_geom = now.rotation.abs() > 1e-3 || o.src.effects.iter().any(|e| e.on && e.moves_overlay()) || (animated && m.keys.iter().any(|k| k.value.pos != m.keys[0].value.pos || k.value.scale != m.keys[0].value.scale || k.value.stretch != m.keys[0].value.stretch || k.value.rotation != m.keys[0].value.rotation || k.value.crop != m.keys[0].value.crop || k.value.flip != m.keys[0].value.flip));`
- Keep the native-res `iw`/`ih` crop check (`!moves_geom && !shadowed && (cw * sx > w as f32 + 1.0 || ch * sy > h as f32 + 1.0)`).
- In that native-crop branch, if opacity is animated (`m.keys.iter().any(|k| k.value.opacity != m.keys[0].value.opacity)`), append `whole_fades(m, o.offset)` or the `geq` alpha multiplier right after `format=rgba` instead of only checking static `now.opacity < 0.999`.

---

## 4. Editor UI & Timeline Integration (`crates/retrocut-app`)

### 4.1 FX Inspector (`crates/retrocut-app/src/fx_ui.rs`)
Next to each effect's `Amount` slider in the Inspector:
- **Keyframe diamond button (`◆` / `◇`)**:
  - Lit accent (`◆`) when playhead sits within `0.04s` of a keyframe; outline (`◇`) otherwise; subtle dot/count badge when the effect is animated elsewhere on the clip.
  - Clicking toggles/adds/removes an `EffectKey` at `playhead - clip_start` (converting the first keyframe automatically from the current static `amount` + placing the clicked value so a 1-click keyframe never surprises).
- **`<` / `>` jump buttons** to step the playhead to the previous/next FX keyframe on that clip.
- **Easing dropdown** (`Linear`, `Ease In`, `Ease Out`, `Ease In & Out`, `Hold`, `Custom Curve`) shown when on/near a keyframe.
- **Live slider editing**: when an effect already has `keys`, dragging its `Amount` slider at the playhead updates or inserts the keyframe at that time in a single undo step (matching the Motion Inspector pattern).

### 4.2 Timeline Sub-Layers & Clip Diamonds (`crates/retrocut-app/src/sublayers.rs`, `timeline_ui.rs`)
- **`sublayers.rs`**: `SubRow::Effects` already exists on every video track (`V1`, `V2`, ...)! Paint interactive FX keyframe diamonds along `SubRow::Effects` inside each clip's span:
  - Hover tooltip: e.g., `Gaussian blur · 22% (EaseInOut)`.
  - Horizontal drag: moves the `EffectKey::at` timestamp with snapping to playhead, clip edges, and titles (`undoable`).
  - Right-click context menu: `Delete keyframe`, `Clear all keyframes on effect`, `Easing → Linear / Ease In & Out / Hold`.
- **`timeline_ui.rs`**: Draw small indicator diamonds along the bottom/FX strip of collapsed clips (`if r.width() < 4.0 { return; }` narrow-clip safety guard matching our `keys` fix!) so animated FX clips are immediately recognizable even when sub-layers are closed.

---

## 5. MCP Tool Support (`crates/retrocut-app/src/mcp.rs`)

Extend `edit_effect` cleanly (mirroring `set_motion`) with optional parameters:
- `key_at?: number` — seconds from clip start to add/update an `EffectKey` at `amount`.
- `ease?: string` — `"linear" | "ease in" | "ease out" | "ease in & out" | "hold"`.
- `remove_key_at?: number` — delete the FX keyframe nearest `remove_key_at`.
- `clear_keys?: boolean` — drop all FX keyframes on that effect (keeping static `amount`).

Example usage for a 4-point blur ramp on a single clip (`IMG_7583.MOV`):
```json
{ "clip_id": 125, "effect": "blur", "key_at": 0.0,  "amount": 0.0,  "ease": "hold" }
{ "clip_id": 125, "effect": "blur", "key_at": 0.96, "amount": 0.0,  "ease": "ease in & out" }
{ "clip_id": 125, "effect": "blur", "key_at": 1.36, "amount": 0.22, "ease": "hold" }
{ "clip_id": 125, "effect": "blur", "key_at": 5.28, "amount": 0.22 }
```

Also expose `keys` in `list_timeline` / `project_info` effect entries so MCP sessions can inspect existing FX curves directly.

---

## 6. Verification Plan

1. **Core unit & serde tests (`cargo test -p retrocut-core effects`, `timeline`)**:
   - Loading legacy `.acproj` JSON without `"keys"` produces empty `keys` and unchanged behavior.
   - `amount_at` / `amount_expr` handle 0, 1, and multi-point (e.g. 4-point `0 -> 0 -> 0.22 -> 0.22`) curves with clamping outside key bounds.
   - `split_at`, `trim_start`, and `trim_connected_start` shift/preserve FX keyframes accurately.
2. **FFmpeg playback & zoom render tests (`cargo test -p retrocut-playback decode`)**:
   - Single `1920x1080` clip zoomed to `210%` with a 4-point `Gaussian blur` curve renders sharp at `t = 0.5s`, mid-blur at `t = 1.16s`, and full smooth blur at `t = 2.0s` — using the native crop path without preview-size downscaling.
   - Opacity-only Motion fade (`0.0 -> 1.0`) on a `210%` zoomed overlay still takes the native crop path (`scale` + `crop` at source res before blur) and outputs exact blended RGBA frames.
3. **UI & MCP checks (`cargo test -p retrocut-app`, `--picture` screenshots, `--cli` / `--mcp`)**:
   - Zoomed-out narrow clips with FX keyframes never panic (`r.width() < 4.0` guard).
   - Windowless screenshot of Inspector **FX** tab shows keyframe diamond, `<` / `>` navigation, and easing controls.
   - Windowless screenshot of Timeline with `V2` / `V3` sub-layer expanded shows draggable FX diamonds on the `Effects` row.
   - End-to-end release build installed safely into `C:\Users\Anthony\Downloads\AntonCut.exe` and verified on `Top 10 Nintendo Switch Games - Quick Fade.acproj`.
