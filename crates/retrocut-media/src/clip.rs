//! The CLIP model (openai clip-vit-base-patch32, quantized ONNX from
//! Xenova, MIT) in `<cache root>\models\clip-b32\`: the image half
//! describes a picture as 512 numbers, the text half a sentence, and the
//! closer the two, the better the picture fits the words. Used by footage
//! search and menu spotting; runs through `crate::onnx`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use crate::onnx::{Input, Model};

/// Pictures go in as 224x224 RGB.
pub const SIDE: usize = 224;
pub const DIM: usize = 512;
const MEAN: [f32; 3] = [0.481_454_66, 0.457_827_5, 0.408_210_73];
const STD: [f32; 3] = [0.268_629_54, 0.261_302_58, 0.275_777_11];

pub fn dir() -> PathBuf {
    crate::cache::root_dir().join("models").join("clip-b32")
}

pub fn vision_path() -> PathBuf {
    dir().join("vision_model_quantized.onnx")
}

fn vision() -> Option<&'static Model> {
    static M: OnceLock<Option<Model>> = OnceLock::new();
    M.get_or_init(|| Model::load(&vision_path(), 4)).as_ref()
}

fn text() -> Option<&'static Model> {
    static M: OnceLock<Option<Model>> = OnceLock::new();
    M.get_or_init(|| Model::load(&dir().join("text_model_quantized.onnx"), 2)).as_ref()
}

/// Whether the image half can run here.
pub fn can_see() -> bool {
    vision_path().is_file() && crate::onnx::available()
}

/// Whether the text half (and its word list) can run here too.
pub fn can_read() -> bool {
    can_see() && dir().join("text_model_quantized.onnx").is_file() && dir().join("tokenizer.json").is_file()
}

fn unit(v: &[f32]) -> Vec<f32> {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
    v.iter().map(|x| x / n).collect()
}

/// 512 numbers (length 1) for each 224x224 RGB picture.
pub fn embed_images(pictures: &[Vec<u8>]) -> Option<Vec<Vec<f32>>> {
    let model = vision()?;
    let mut out = Vec::new();
    for chunk in pictures.chunks(16) {
        let n = chunk.len();
        let mut x = vec![0.0f32; n * 3 * SIDE * SIDE];
        for (i, pic) in chunk.iter().enumerate() {
            if pic.len() < SIDE * SIDE * 3 {
                return None;
            }
            for p in 0..SIDE * SIDE {
                for c in 0..3 {
                    x[((i * 3 + c) * SIDE * SIDE) + p] = (pic[p * 3 + c] as f32 / 255.0 - MEAN[c]) / STD[c];
                }
            }
        }
        let r = model.run(vec![("pixel_values", Input::F32(vec![n as i64, 3, SIDE as i64, SIDE as i64], x))])?;
        let e = &r.first()?.1;
        out.extend(e.chunks_exact(DIM).map(unit));
    }
    Some(out)
}

/// 512 numbers (length 1) for a sentence.
pub fn embed_text(words: &str) -> Option<Vec<f32>> {
    let ids = tokenize(words)?;
    let r = text()?.run(vec![("input_ids", Input::I64(vec![1, ids.len() as i64], ids))])?;
    Some(unit(&r.first()?.1[..DIM]))
}

// ---- CLIP's word splitting (byte-level BPE) ----

struct Bpe {
    vocab: HashMap<String, i64>,
    ranks: HashMap<(String, String), usize>,
    byte_char: [char; 256],
}

fn bpe() -> Option<&'static Bpe> {
    static B: OnceLock<Option<Bpe>> = OnceLock::new();
    B.get_or_init(|| {
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir().join("tokenizer.json")).ok()?).ok()?;
        let vocab = v["model"]["vocab"].as_object()?.iter().filter_map(|(k, id)| Some((k.clone(), id.as_i64()?))).collect();
        let ranks = v["model"]["merges"]
            .as_array()?
            .iter()
            .enumerate()
            .filter_map(|(i, m)| {
                let (a, b) = match m {
                    serde_json::Value::String(s) => s.split_once(' ').map(|(a, b)| (a.to_string(), b.to_string()))?,
                    serde_json::Value::Array(p) => (p.first()?.as_str()?.to_string(), p.get(1)?.as_str()?.to_string()),
                    _ => return None,
                };
                Some(((a, b), i))
            })
            .collect();
        Some(Bpe { vocab, ranks, byte_char: byte_chars() })
    })
    .as_ref()
}

/// GPT-2's byte to printable-character table.
fn byte_chars() -> [char; 256] {
    let mut out = ['\0'; 256];
    let printable = |b: u32| (33..=126).contains(&b) || (161..=172).contains(&b) || (174..=255).contains(&b);
    let mut extra = 0;
    for b in 0..256u32 {
        out[b as usize] = if printable(b) {
            char::from_u32(b).unwrap_or('?')
        } else {
            extra += 1;
            char::from_u32(255 + extra).unwrap_or('?')
        };
    }
    out
}

/// Pieces as CLIP splits them: words of letters, single digits, 's 't 're
/// 've 'm 'll 'd, and runs of other marks. Spaces separate.
fn pieces(text: &str) -> Vec<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let other = |c: char| !c.is_whitespace() && !c.is_alphabetic() && !c.is_numeric();
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            let rest: String = chars[i + 1..chars.len().min(i + 3)].iter().collect();
            if let Some(s) = ["ll", "re", "ve"].iter().find(|s| rest.starts_with(**s)) {
                out.push(format!("'{s}"));
                i += 3;
                continue;
            }
            if let Some(s) = ["s", "t", "m", "d"].iter().find(|s| rest.starts_with(**s)) {
                out.push(format!("'{s}"));
                i += 2;
                continue;
            }
        }
        if c.is_alphabetic() {
            let j = (i..chars.len()).find(|k| !chars[*k].is_alphabetic()).unwrap_or(chars.len());
            out.push(chars[i..j].iter().collect());
            i = j;
        } else if c.is_numeric() {
            out.push(c.to_string());
            i += 1;
        } else if other(c) {
            let j = (i + 1..chars.len()).find(|k| !other(chars[*k])).unwrap_or(chars.len());
            out.push(chars[i..j].iter().collect());
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

fn encode_piece(b: &Bpe, piece: &str, out: &mut Vec<i64>) {
    let mut sym: Vec<String> = piece.bytes().map(|x| b.byte_char[x as usize].to_string()).collect();
    if let Some(last) = sym.last_mut() {
        last.push_str("</w>");
    }
    loop {
        let best = sym.windows(2).enumerate().filter_map(|(i, w)| b.ranks.get(&(w[0].clone(), w[1].clone())).map(|r| (*r, i))).min();
        let Some((rank, _)) = best else { break };
        let mut merged = Vec::with_capacity(sym.len());
        let mut i = 0;
        while i < sym.len() {
            if i + 1 < sym.len() && b.ranks.get(&(sym[i].clone(), sym[i + 1].clone())) == Some(&rank) {
                merged.push(format!("{}{}", sym[i], sym[i + 1]));
                i += 2;
            } else {
                merged.push(sym[i].clone());
                i += 1;
            }
        }
        sym = merged;
    }
    out.extend(sym.iter().filter_map(|s| b.vocab.get(s).copied()));
}

/// The model's word numbers for `text`, with start and end marks, at most 77.
pub fn tokenize(text: &str) -> Option<Vec<i64>> {
    let b = bpe()?;
    let mut ids = vec![49406];
    for p in pieces(text) {
        encode_piece(b, &p, &mut ids);
    }
    ids.truncate(76);
    ids.push(49407);
    Some(ids)
}

#[cfg(test)]
mod tests {
    use super::pieces;

    #[test]
    fn words_split_like_clip() {
        assert_eq!(pieces("A Menu-Screen!! 2x Mario's 64"), ["a", "menu", "-", "screen", "!!", "2", "x", "mario", "'s", "6", "4"]);
        assert_eq!(pieces("  racing   karts "), ["racing", "karts"]);
    }
}
