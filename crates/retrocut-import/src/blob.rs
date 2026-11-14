//! Decoders for the binary columns in a Resolve `Project.db`.
//!
//! Everything here was worked out by reading Anthony's own project files
//! (see `docs/resolve-import.md`), never from Resolve's program code.
//!
//! Three wrappings show up:
//! - "keyed dict" (`[u32 1][u32 count]` then Qt-style key/value pairs, big-endian),
//!   used for media details like frame count and picture size;
//! - "fields" (`[u32 2][u32 len][flag]` then protobuf; flag 0x81 means the
//!   protobuf is zstd-compressed), used for effects, transitions and titles;
//! - zlib with a 4-byte length in front, used for Fusion compositions.

use std::collections::BTreeMap;
use std::io::Read;

fn be32(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

/// A value in a keyed dict.
#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Bool(bool),
    Int(i64),
    Double(f64),
    Str(String),
    Bytes(Vec<u8>),
    Null,
}

/// Reads a keyed dict (`[u32 1][u32 count]`, then per entry: UTF-16BE key
/// with a byte length, a u32 type id, a null flag byte and the value).
pub fn keyed_dict(b: &[u8]) -> Option<BTreeMap<String, Val>> {
    if be32(b, 0)? != 1 {
        return None;
    }
    let n = be32(b, 4)?;
    let mut i = 8;
    let mut out = BTreeMap::new();
    let utf16 = |raw: &[u8]| String::from_utf16_lossy(&raw.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>());
    for _ in 0..n {
        let kl = be32(b, i)? as usize;
        let key = utf16(b.get(i + 4..i + 4 + kl)?);
        i += 4 + kl;
        let ty = be32(b, i)?;
        i += 5;
        let fixed = |len: usize, i: &mut usize| -> Option<&[u8]> {
            let s = b.get(*i..*i + len)?;
            *i += len;
            Some(s)
        };
        let v = match ty {
            1 => Val::Bool(fixed(1, &mut i)?[0] != 0),
            2 => Val::Int(i32::from_be_bytes(fixed(4, &mut i)?.try_into().ok()?) as i64),
            3 => Val::Int(u32::from_be_bytes(fixed(4, &mut i)?.try_into().ok()?) as i64),
            4 | 5 => Val::Int(i64::from_be_bytes(fixed(8, &mut i)?.try_into().ok()?)),
            6 => Val::Double(f64::from_be_bytes(fixed(8, &mut i)?.try_into().ok()?)),
            0x0a | 0x0c => {
                let len = be32(b, i)?;
                i += 4;
                if len == u32::MAX {
                    Val::Null
                } else {
                    let raw = fixed(len as usize, &mut i)?;
                    if ty == 0x0a { Val::Str(utf16(raw)) } else { Val::Bytes(raw.to_vec()) }
                }
            }
            0x10 => {
                fixed(9, &mut i)?;
                Val::Null
            }
            _ => return Some(out), // unknown type: keep what was read so far
        };
        out.insert(key, v);
    }
    Some(out)
}

/// Undoes zlib with a 4-byte length in front (or bare zlib).
pub fn unzlib(b: &[u8]) -> Option<Vec<u8>> {
    let start = if b.get(4) == Some(&0x78) { 4 } else if b.first() == Some(&0x78) { 0 } else { return None };
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(&b[start..]).read_to_end(&mut out).ok()?;
    Some(out)
}

pub fn unzstd(b: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    ruzstd::StreamingDecoder::new(b).ok()?.read_to_end(&mut out).ok()?;
    Some(out)
}

/// The protobuf inside a "fields" blob (`[u32 2][u32 len][flag][...]`).
pub fn fields(b: &[u8]) -> Option<Vec<u8>> {
    if be32(b, 0)? != 2 {
        return None;
    }
    let len = be32(b, 4)? as usize;
    let body = b.get(9..(8 + len).min(b.len()))?;
    match *b.get(8)? {
        0x81 => unzstd(body),
        _ => Some(body.to_vec()),
    }
}

/// One protobuf field: number and value.
#[derive(Clone, Debug, PartialEq)]
pub enum Pv<'a> {
    Varint(u64),
    Fixed64([u8; 8]),
    Fixed32([u8; 4]),
    Bytes(&'a [u8]),
}

fn varint(b: &[u8], i: &mut usize) -> Option<u64> {
    let mut r = 0u64;
    for s in (0..64).step_by(7) {
        let x = *b.get(*i)?;
        *i += 1;
        r |= ((x & 0x7f) as u64) << s;
        if x < 0x80 {
            return Some(r);
        }
    }
    None
}

/// Parses a whole buffer as protobuf; `None` if it isn't one.
pub fn proto(b: &[u8]) -> Option<Vec<(u32, Pv<'_>)>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let key = varint(b, &mut i)?;
        let (f, wt) = ((key >> 3) as u32, key & 7);
        if f == 0 {
            return None;
        }
        let v = match wt {
            0 => Pv::Varint(varint(b, &mut i)?),
            1 => {
                let s = b.get(i..i + 8)?;
                i += 8;
                Pv::Fixed64(s.try_into().ok()?)
            }
            5 => {
                let s = b.get(i..i + 4)?;
                i += 4;
                Pv::Fixed32(s.try_into().ok()?)
            }
            2 => {
                let n = varint(b, &mut i)? as usize;
                let s = b.get(i..i.checked_add(n)?)?;
                i += n;
                Pv::Bytes(s)
            }
            _ => return None,
        };
        out.push((f, v));
    }
    Some(out)
}

/// One Edit-page effect on a clip: its type id and its numbered parameters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effect {
    pub kind: u64,
    /// Parameter id -> number, for the parameters stored as plain numbers.
    pub numbers: BTreeMap<u64, f64>,
    /// Parameter id -> raw bytes, for text and other packed values.
    pub raw: BTreeMap<u64, Vec<u8>>,
    /// Parameters with keyframes (field 10).
    pub animated: Vec<u64>,
    /// Their keyframes, when the record layout was understood.
    pub keys: BTreeMap<u64, Vec<Key>>,
    /// For a ResolveFX plug-in (effect 50): its id after
    /// `com.blackmagicdesign.resolvefx.`, e.g. "dropshadow", "ofx3dkeyer".
    pub plugin: Option<String>,
}

/// The effects in an `EffectFiltersBA` blob. Each top-level field 1 is one
/// effect: field 1 = effect type, repeated field 9 = parameters
/// (field 1 = parameter id, field 3 = value).
pub fn effects(blob: &[u8]) -> Vec<Effect> {
    let Some(body) = fields(blob) else { return Vec::new() };
    let Some(top) = proto(&body) else { return Vec::new() };
    let mut out = Vec::new();
    for (f, v) in top {
        let (1, Pv::Bytes(eff)) = (f, v) else { continue };
        let Some(eff) = proto(eff) else { continue };
        let mut e = Effect::default();
        for (f, v) in eff {
            match (f, v) {
                (1, Pv::Varint(k)) => e.kind = k,
                (9, Pv::Bytes(raw)) => {
                    if e.plugin.is_none() {
                        let tag = b"com.blackmagicdesign.resolvefx.";
                        if let Some(i) = raw.windows(tag.len()).position(|w| w == tag) {
                            let name: String = raw[i + tag.len()..].iter().take_while(|c| c.is_ascii_alphanumeric()).map(|&c| c as char).collect();
                            e.plugin = Some(name.strip_suffix("OfxImageEffectContext").unwrap_or(&name).to_string());
                        }
                    }
                    let Some(p) = proto(raw) else { continue };
                    let id = p.iter().find_map(|(f, v)| match (f, v) { (1, Pv::Varint(x)) => Some(*x), _ => None });
                    if let (Some(id), Some(kf)) = (id, p.iter().find_map(|(f, v)| match (f, v) { (10, Pv::Bytes(x)) => Some(*x), _ => None })) {
                        e.animated.push(id);
                        if let Some(k) = keyframes(kf) {
                            e.keys.insert(id, k);
                        }
                    }
                    let val = p.iter().find_map(|(f, v)| match (f, v) { (3, Pv::Bytes(x)) => Some(*x), _ => None });
                    // Field 4 holds a second value (the Text title's style).
                    if let (Some(id), Some(style)) = (id, p.iter().find_map(|(f, v)| match (f, v) { (4, Pv::Bytes(x)) => Some(*x), _ => None })) {
                        e.raw.insert(id + 1000, innermost(style).to_vec());
                    }
                    let (Some(id), Some(val)) = (id, val) else { continue };
                    match number(val) {
                        Some(n) => {
                            e.numbers.insert(id, n);
                        }
                        None => {
                            e.raw.insert(id, innermost(val).to_vec());
                        }
                    }
                }
                _ => {}
            }
        }
        out.push(e);
    }
    out
}

/// One Inspector keyframe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    /// Source frame (counted at the timeline's rate, like a clip's `In`).
    pub frame: f64,
    /// The value (the first number, for a point).
    pub value: f64,
    /// Has curve handles (a smooth keyframe) rather than a straight line.
    pub smooth: bool,
}

/// A keyframe list (field 10): `[i32 BE −(bytes after this)]`, then per
/// keyframe `[u32 LE source frame][u16 0][u16 LE kind][value]`. Kind 0x0c is
/// a number (f64 LE), 0x34 a point (two f64); bit 0 set means 48 more bytes
/// of curve handles follow. `None` if the layout doesn't fit.
pub fn keyframes(b: &[u8]) -> Option<Vec<Key>> {
    let len = i32::from_be_bytes(b.get(0..4)?.try_into().ok()?);
    if len >= 0 || (-len) as usize + 4 != b.len() {
        return None;
    }
    let mut out = Vec::new();
    let mut i = 4;
    while i < b.len() {
        let frame = u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?);
        let kind = u16::from_le_bytes(b.get(i + 6..i + 8)?.try_into().ok()?);
        let size = match kind & !1 {
            0x0c => 8,
            0x34 => 16,
            _ => return None,
        };
        let value = f64::from_le_bytes(b.get(i + 8..i + 16)?.try_into().ok()?);
        let smooth = kind & 1 == 1;
        out.push(Key { frame: frame as f64, value, smooth });
        i += 8 + size + if smooth { 48 } else { 0 };
    }
    (i == b.len()).then_some(out)
}

/// Follows protobuf messages that hold a single bytes field down to the
/// bytes inside.
fn innermost(mut b: &[u8]) -> &[u8] {
    for _ in 0..8 {
        match proto(b).as_deref() {
            Some([(_, Pv::Bytes(inner))]) => b = inner,
            _ => break,
        }
    }
    b
}

/// A parameter value of the form `{1: {2: f64}}` (or `{1: {4: int}}`).
fn number(val: &[u8]) -> Option<f64> {
    let outer = proto(val)?;
    let (1, Pv::Bytes(inner)) = outer.first()? else { return None };
    if outer.len() != 1 {
        return None;
    }
    let inner = proto(inner)?;
    match inner.first()? {
        (2, Pv::Fixed64(d)) => Some(f64::from_le_bytes(*d)),
        (4 | 5, Pv::Varint(x)) => Some(*x as i64 as f64),
        (_, Pv::Fixed32(f)) => Some(f32::from_le_bytes(*f) as f64),
        _ => None,
    }
}

/// Runs of UTF-16LE text (3+ characters, mostly plain letters) in a blob,
/// in order. Used for the Edit-page Text title's rich text, whose exact
/// record layout isn't needed to get the words out.
pub fn utf16le_strings(b: &[u8]) -> Vec<String> {
    let texty = |u: u16| (0x20..0xd800).contains(&u) || u == 0x2028 || u == 0x0a || (0xe000..0xfffe).contains(&u);
    let mut found: Vec<(usize, String)> = Vec::new();
    for parity in 0..2.min(b.len()) {
        let units: Vec<(usize, u16)> = b[parity..].chunks_exact(2).enumerate().map(|(k, c)| (parity + k * 2, u16::from_le_bytes([c[0], c[1]]))).collect();
        let mut k = 0;
        while k < units.len() {
            if !texty(units[k].1) {
                k += 1;
                continue;
            }
            let start = k;
            while k < units.len() && texty(units[k].1) {
                k += 1;
            }
            let run: Vec<u16> = units[start..k].iter().map(|u| u.1).collect();
            let ascii = run.iter().filter(|&&u| (0x20..0x7f).contains(&u) || u == 0x2028).count();
            if run.len() >= 3 && ascii * 10 >= run.len() * 6 {
                found.push((units[start].0, String::from_utf16_lossy(&run)));
            }
        }
    }
    found.sort_by_key(|f| f.0);
    // Drop runs that overlap an earlier one (the other byte parity).
    let mut out: Vec<(usize, usize, String)> = Vec::new();
    for (at, s) in found {
        let len = s.encode_utf16().count() * 2;
        if out.last().is_some_and(|l| at < l.1) {
            continue;
        }
        out.push((at, at + len, s));
    }
    out.into_iter().map(|o| o.2).collect()
}

/// The text of a Fusion composition (`CompositionBA`): the outer header
/// (which names the template) plus the inner tool table, both as Lua text.
pub fn composition(ba: &[u8]) -> Option<(String, String)> {
    let outer = unzlib(ba)?;
    let mark = b"Compressed = true";
    let pos = outer.windows(mark.len()).position(|w| w == mark);
    let header_end = pos.unwrap_or(outer.len());
    let header = lua_text(&outer[..header_end]);
    let inner = match pos {
        Some(p) => {
            // `... }` `\0` `[u32 LE length]` then zlib.
            let z = outer[p..].windows(2).position(|w| w[0] == 0x78 && matches!(w[1], 0x01 | 0x5e | 0x9c | 0xda))? + p;
            let mut out = Vec::new();
            flate2::read::ZlibDecoder::new(&outer[z..]).read_to_end(&mut out).ok()?;
            lua_text(&out)
        }
        None => header.clone(),
    };
    Some((header, inner))
}

/// Comp text is UTF-8 in newer projects and Windows-1252 in older ones.
fn lua_text(b: &[u8]) -> String {
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| cp1252(c)).collect(),
    }
}

fn cp1252(c: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜',
        '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    match c {
        0x80..=0x9f => HIGH[(c - 0x80) as usize],
        _ => c as char,
    }
}

/// One Text+ (or other) tool's inputs in a comp's tool table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tool {
    pub name: String,
    pub kind: String,
    /// Input name -> raw Lua value text (`"..."`, `0.5`, `{ 0.5, 0.1 }`).
    pub inputs: BTreeMap<String, String>,
}

impl Tool {
    pub fn text(&self, key: &str) -> Option<String> {
        lua_string(self.inputs.get(key)?)
    }
    pub fn num(&self, key: &str) -> Option<f64> {
        self.inputs.get(key)?.trim().parse().ok()
    }
    pub fn point(&self, key: &str) -> Option<[f64; 2]> {
        let v = self.inputs.get(key)?.trim().trim_start_matches('{').trim_end_matches('}').to_string();
        let mut it = v.split(',').map(|s| s.trim().parse::<f64>());
        Some([it.next()?.ok()?, it.next()?.ok()?])
    }
}

/// Finds every `Name = Kind { ... Inputs = { Key = Input { Value = X, }, ... } }`
/// in a comp's tool table. Only plain values are kept (not animated ones).
pub fn tools(lua: &str) -> Vec<Tool> {
    let b = lua.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(p) = lua[i..].find("Inputs = ") {
        let at = i + p;
        // The tool header is the last `Name = Kind {` before `Inputs`.
        let head = &lua[..at];
        let (name, kind) = head
            .rmatch_indices(" = ")
            .find_map(|(eq, _)| {
                let kind_end = lua[eq + 3..].find(" {").map(|k| eq + 3 + k)?;
                let kind = &lua[eq + 3..kind_end];
                if kind.is_empty() || !kind.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') || kind == "Input" || kind == "ordered" {
                    return None;
                }
                let name_start = head[..eq].rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).map_or(0, |s| s + 1);
                Some((head[name_start..eq].to_string(), kind.to_string()))
            })
            .unwrap_or_default();
        // Walk the Inputs block with brace matching.
        let Some(open) = lua[at..].find('{').map(|o| at + o) else { break };
        let close = match_brace(b, open).unwrap_or(b.len() - 1);
        let mut tool = Tool { name, kind, inputs: BTreeMap::new() };
        let block = &lua[open + 1..close];
        let mut j = 0;
        while let Some(q) = block[j..].find(" = Input {") {
            let key_end = j + q;
            let key_start = block[..key_end].rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '"' || c == '[' || c == ']')).map_or(0, |s| s + 1);
            let key = block[key_start..key_end].to_string();
            let body_open = key_end + " = Input ".len();
            let body_close = match_brace(block.as_bytes(), body_open).unwrap_or(block.len() - 1);
            let body = &block[body_open + 1..body_close];
            if let Some(v) = body.trim_start().strip_prefix("Value = ") {
                tool.inputs.insert(key, value_text(v).to_string());
            }
            j = body_close + 1;
        }
        out.push(tool);
        i = close + 1;
    }
    out
}

/// Index of the `}` matching the `{` at `open`, skipping strings.
pub(crate) fn match_brace(b: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0;
    let mut k = open;
    let mut in_str = false;
    while k < b.len() {
        let c = b[k];
        if in_str {
            if c == b'\\' {
                k += 1;
            } else if c == b'"' {
                in_str = false;
            }
        } else if c == b'"' {
            in_str = true;
        } else if c == b'{' {
            depth += 1;
        } else if c == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(k);
            }
        }
        k += 1;
    }
    None
}

/// The value at the start of `v`, up to its top-level comma.
fn value_text(v: &str) -> &str {
    let b = v.as_bytes();
    let end = match b.first() {
        Some(b'"') => {
            let mut k = 1;
            while k < b.len() && b[k] != b'"' {
                if b[k] == b'\\' {
                    k += 1;
                }
                k += 1;
            }
            k + 1
        }
        Some(b'{') => match_brace(b, 0).map_or(b.len(), |c| c + 1),
        _ => v.find(',').unwrap_or(v.len()),
    };
    &v[..end.min(v.len())]
}

/// A Lua string literal's text. `\ddd` escapes are bytes, and the bytes
/// are UTF-8 (or Windows-1252 in old projects). Stray C1 control characters
/// (text pasted as the wrong encoding, like U+0092 for ’) become the
/// Windows-1252 characters they were meant to be.
pub fn lua_string(v: &str) -> Option<String> {
    let s = v.trim().strip_prefix('"')?.strip_suffix('"')?;
    let mut bytes = Vec::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            let mut buf = [0u8; 4];
            bytes.extend(c.encode_utf8(&mut buf).as_bytes());
            continue;
        }
        match it.next() {
            Some('n') => bytes.push(b'\n'),
            Some('r') => {}
            Some('t') => bytes.push(b'\t'),
            Some(d) if d.is_ascii_digit() => {
                let mut n = d.to_digit(10).unwrap();
                for _ in 0..2 {
                    match it.peek().and_then(|x| x.to_digit(10)) {
                        Some(x) => {
                            n = n * 10 + x;
                            it.next();
                        }
                        None => break,
                    }
                }
                bytes.push(n as u8);
            }
            Some(o) => {
                let mut buf = [0u8; 4];
                bytes.extend(o.encode_utf8(&mut buf).as_bytes());
            }
            None => {}
        }
    }
    let text = match String::from_utf8(bytes) {
        Ok(t) => t,
        Err(e) => e.into_bytes().iter().map(|&c| cp1252(c)).collect(),
    };
    Some(text.chars().map(|c| if ('\u{80}'..='\u{9f}').contains(&c) { cp1252(c as u8) } else { c }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_text_plus_inputs() {
        let lua = r##"{ T = GroupOperator { Tools = ordered() { mainText = TextPlus { CtrlWShown = false, Inputs = { Center = Input { Value = { 0.022, 0.051 }, }, StyledText = Input { Value = "#1 | Zelda: \"TOTK\"", }, Font = Input { Value = "LEMON MILK", }, Size = Input { Value = 0.0472, }, Red1 = Input { SourceOp = "X", Source = "Value", }, }, ViewInfo = OperatorInfo { Pos = { 1, 2 } }, }, } } }"##;
        let t = tools(lua);
        let tp = t.iter().find(|t| t.kind == "TextPlus").unwrap();
        assert_eq!(tp.name, "mainText");
        assert_eq!(tp.text("StyledText").unwrap(), "#1 | Zelda: \"TOTK\"");
        assert_eq!(tp.text("Font").unwrap(), "LEMON MILK");
        assert_eq!(tp.num("Size"), Some(0.0472));
        assert_eq!(tp.point("Center"), Some([0.022, 0.051]));
        assert!(!tp.inputs.contains_key("Red1"));
    }

    #[test]
    fn lua_escapes() {
        assert_eq!(lua_string(r#""a\nb\146c""#).unwrap(), "a\nb’c");
        assert_eq!(lua_string(r#""Bowser\194\146s \226\128\153""#).unwrap(), "Bowser’s ’");
    }

    #[test]
    fn keyframe_lists() {
        // Zoom on a clip in the Shorts project: 14.04 held, then out to 1.71.
        let hex = "ffffffa0c93d000000000c00e17a140e7c142c40f23d000000000c00e17a140e7c142c40f63d000000000d005c8fc2f5285cfb3f000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000";
        let b: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
        let k = keyframes(&b).unwrap();
        assert_eq!(k.iter().map(|k| k.frame).collect::<Vec<_>>(), [15817.0, 15858.0, 15862.0]);
        assert!((k[0].value - 14.04).abs() < 1e-3 && (k[2].value - 1.71).abs() < 1e-3, "{k:?}");
        assert!(!k[0].smooth && k[2].smooth);
        // A point list (anchor-like setting): two keys of 24 bytes.
        let hex = "ffffffd0c93d00000000340000000000000000000000000000000000f23d00000000340000000000000000000000000000000000";
        let b: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
        assert_eq!(keyframes(&b).unwrap().len(), 2);
    }

    #[test]
    fn effect_numbers() {
        // {1: {1: 4, 9: {1: 42, 3: {1: {2: 0.5}}}}} wrapped as fields.
        let mut p = vec![0x08, 0x2a, 0x1a, 0x0b, 0x0a, 0x09, 0x11];
        p.extend(0.5f64.to_le_bytes());
        let mut param = vec![0x4a, p.len() as u8];
        param.extend(&p);
        let mut eff = vec![0x08, 0x04];
        eff.extend(&param);
        let mut top = vec![0x0a, eff.len() as u8];
        top.extend(&eff);
        let mut blob = 2u32.to_be_bytes().to_vec();
        blob.extend(((top.len() + 1) as u32).to_be_bytes());
        blob.push(0x80);
        blob.extend(&top);
        let e = effects(&blob);
        assert_eq!(e[0].kind, 4);
        assert_eq!(e[0].numbers[&42], 0.5);
    }
}
