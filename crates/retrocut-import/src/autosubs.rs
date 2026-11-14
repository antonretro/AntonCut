//! Captions made by the AutoSubs script: a Fusion title holding the
//! "AutoSubs" macro, whose Text+ is named "Template".
//!
//! The spoken word is coloured by a Character Level Styling spline: one
//! keyframe per word change, each giving every word's colour as
//! `{ 2401 | 2402 | 2403 (red, green, blue of element 1), first letter,
//! last letter, Index = 1, Value = v }` (a missing `Value` is 0). The word
//! whose colour differs from the rest is the one being spoken.
//!
//! Anthony's own style (`anton_captions.lua`, preset "outline") is used for
//! anything the comp doesn't store.

use crate::blob::{match_brace, Tool};

/// Whether a Fusion title's tool table is an AutoSubs caption.
pub fn is_caption(lua: &str) -> bool {
    lua.contains("AutoSubs = MacroOperator")
}

/// The "outline" preset of `anton_captions.lua`: white bold Open Sans,
/// size 0.07, black outline 0.07, shadow, spoken word #FFE14A, 15% up.
pub mod preset {
    pub const FONT: &str = "Open Sans Bold";
    pub const SIZE: f64 = 0.07;
    pub const FILL: [u8; 3] = [255, 255, 255];
    pub const OUTLINE: [u8; 3] = [0, 0, 0];
    pub const THICKNESS: f64 = 0.07;
    pub const HIGHLIGHT: [u8; 3] = [255, 225, 74];
    pub const CENTER: [f64; 2] = [0.5, 0.15];
    pub const ANIM_SECS: f32 = 0.08;
}

/// One keyframe's words: (first letter, colour).
type Words = Vec<(u32, [f32; 3])>;

fn words_of(array: &str) -> Words {
    let b = array.as_bytes();
    let mut by_start: std::collections::BTreeMap<u32, [f32; 3]> = Default::default();
    let mut i = 0;
    while let Some(o) = array[i..].find('{').map(|o| o + i) {
        let Some(c) = match_brace(b, o) else { break };
        let parts: Vec<&str> = array[o + 1..c].split(',').map(str::trim).collect();
        let (Some(code), Some(start)) = (parts.first().and_then(|s| s.parse::<u32>().ok()), parts.get(1).and_then(|s| s.parse::<u32>().ok())) else {
            i = c + 1;
            continue;
        };
        let value = parts.iter().find_map(|p| p.strip_prefix("Value = ")).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
        if (2401..=2403).contains(&code) {
            by_start.entry(start).or_insert([0.0; 3])[(code - 2401) as usize] = value;
        }
        i = c + 1;
    }
    by_start.into_iter().collect()
}

/// The spoken-word colour and when each word starts, in seconds from the
/// comp's frame `first` (the title's first frame). `None` when the comp has
/// no word colouring.
pub fn highlight(lua: &str, fps: f64, first: f64) -> Option<([u8; 3], Vec<f32>)> {
    let at = lua.find("AnimateCharacterLevelStyling = BezierSpline")?;
    let kf = lua[at..].find("KeyFrames = {")? + at + "KeyFrames = ".len();
    let end = match_brace(lua.as_bytes(), kf)?;
    let block = &lua[kf + 1..end];
    let mut keys: Vec<(f64, Words)> = Vec::new();
    let mut i = 0;
    while let Some(o) = block[i..].find("] = {").map(|o| o + i) {
        let frame = block[..o].rsplit('[').next().and_then(|f| f.trim().parse::<f64>().ok());
        let open = o + "] = ".len();
        let Some(close) = match_brace(block.as_bytes(), open) else { break };
        let body = &block[open..close];
        if let (Some(f), Some(a)) = (frame, body.find("Array = {")) {
            let ao = a + "Array = ".len();
            if let Some(ac) = match_brace(body.as_bytes(), ao) {
                keys.push((f, words_of(&body[ao + 1..ac])));
            }
        }
        i = close + 1;
    }
    let mut colour = None;
    let mut starts: Vec<Option<f32>> = Vec::new();
    for (f, words) in &keys {
        // The odd one out is the spoken word.
        let odd: Vec<usize> = (0..words.len()).filter(|&k| words.iter().filter(|w| w.1 == words[k].1).count() == 1).collect();
        let k = match (odd.as_slice(), words.len()) {
            ([k], n) if n >= 2 => *k,
            _ => continue,
        };
        colour.get_or_insert(words[k].1);
        if starts.len() < words.len() {
            starts.resize(words.len(), None);
        }
        if starts[k].is_none() {
            starts[k] = Some(((f - first) / fps).max(0.0) as f32);
        }
    }
    let colour = colour?;
    // Words never highlighted take the time of the one before.
    let mut out = Vec::with_capacity(starts.len());
    let mut last = 0.0f32;
    for s in starts {
        last = s.unwrap_or(last).max(last);
        out.push(last);
    }
    Some((colour.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8), out))
}

/// The in/out fade AutoSubs puts on (from its animation stretcher): the
/// length of the fade in (seconds) and whether it fades out too.
pub fn fade(lua: &str, fps: f64) -> Option<(f32, bool)> {
    let at = lua.find("AnimationKeyframeStretcher = KeyStretcherMod")?;
    let block = &lua[at..];
    let start = block.find("StretchStart = Input { Value = ").and_then(|k| {
        let v = &block[k + "StretchStart = Input { Value = ".len()..];
        v[..v.find(',')?].trim().parse::<f64>().ok()
    });
    let spline = lua.find("AnimationKeyframeStretcherKeyframes = BezierSpline").map(|k| &lua[k..]).unwrap_or("");
    let out = spline.find("[100] = { 0").is_some_and(|k| k < spline.find("} } }").unwrap_or(usize::MAX));
    Some(((start.unwrap_or(0.0) / fps) as f32, out))
}

/// The caption's Text+ tool ("Template").
pub fn template(tools: &[Tool]) -> Option<&Tool> {
    tools.iter().find(|t| t.kind == "TextPlus" && t.name == "Template")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cut down from an AutoSubs caption in the "AntonShorts_Test" project:
    /// three words, highlighted red at frames 0, 16 and 31.
    const CLS: &str = r#"CharacterLevelStyling1RightclickHeretoAnimateCharacterLevelStyling = BezierSpline { SplineColor = { Red = 240, Green = 105, Blue = 156 }, CtrlWZoom = false, KeyFrames = { [0] = { 0, RH = { 5, 0.333333333333333 }, Flags = { LockedY = true }, Value = StyledText { Array = { { 2401, 0, 7, Index = 1, Value = 1 }, { 2402, 0, 7, Index = 1 }, { 2403, 0, 7, Index = 1 }, { 2000, 0, 7, Index = 1, Value = 1 }, { 2401, 8, 15, Index = 1 }, { 2402, 8, 15, Index = 1, Value = 0.35 }, { 2403, 8, 15, Index = 1, Value = 1 }, { 2000, 8, 15, Index = 1, Value = 1 }, { 2401, 16, 20, Index = 1 }, { 2402, 16, 20, Index = 1, Value = 0.35 }, { 2403, 16, 20, Index = 1, Value = 1 }, { 2000, 16, 20, Index = 1, Value = 1 } }, Value = "" } }, [16] = { 2, LH = { 15.6666666666667, 1.66666666666667 }, Flags = { Linear = true, LockedY = true }, Value = StyledText { Array = { { 2401, 0, 7, Index = 1 }, { 2402, 0, 7, Index = 1, Value = 0.35 }, { 2403, 0, 7, Index = 1, Value = 1 }, { 2401, 8, 15, Index = 1, Value = 1 }, { 2402, 8, 15, Index = 1 }, { 2403, 8, 15, Index = 1 }, { 2401, 16, 20, Index = 1 }, { 2402, 16, 20, Index = 1, Value = 0.35 }, { 2403, 16, 20, Index = 1, Value = 1 } }, Value = "" } }, [31] = { 4, LH = { 30.6666666666667, 3.66666666666667 }, Flags = { Linear = true, LockedY = true }, Value = StyledText { Array = { { 2401, 0, 7, Index = 1 }, { 2402, 0, 7, Index = 1, Value = 0.35 }, { 2403, 0, 7, Index = 1, Value = 1 }, { 2401, 8, 15, Index = 1 }, { 2402, 8, 15, Index = 1, Value = 0.35 }, { 2403, 8, 15, Index = 1, Value = 1 }, { 2401, 16, 20, Index = 1, Value = 1 }, { 2402, 16, 20, Index = 1 }, { 2403, 16, 20, Index = 1 } }, Value = "" } } } }, AnimationKeyframeStretcher = KeyStretcherMod { CtrlWZoom = false, Inputs = { Keyframes = Input { SourceOp = "AnimationKeyframeStretcherKeyframes", Source = "Value", }, SourceEnd = Input { Value = 100, }, StretchStart = Input { Value = 15, }, StretchEnd = Input { Value = 85, } }, }, AnimationKeyframeStretcherKeyframes = BezierSpline { KeyFrames = { [0] = { 0, Flags = { Linear = true } }, [8] = { 1 }, [92] = { 1 }, [100] = { 0, Flags = { Linear = true } } } }, AutoSubs = MacroOperator { }"#;

    #[test]
    fn reads_the_spoken_word_colour_and_timing() {
        assert!(is_caption(CLS));
        let (colour, starts) = highlight(CLS, 60.0, 0.0).unwrap();
        assert_eq!(colour, [255, 0, 0]);
        assert_eq!(starts.len(), 3);
        assert!((starts[1] - 16.0 / 60.0).abs() < 1e-6 && (starts[2] - 31.0 / 60.0).abs() < 1e-6, "{starts:?}");
        let (secs, out) = fade(CLS, 60.0).unwrap();
        assert!((secs - 0.25).abs() < 1e-6 && out);
    }

    #[test]
    fn plain_titles_are_not_captions() {
        assert!(!is_caption("{ T = TextPlus { Inputs = { } } }"));
        assert_eq!(highlight("{ T = TextPlus { } }", 60.0, 0.0), None);
    }
}
