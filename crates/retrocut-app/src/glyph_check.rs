//! Fails when a label uses a symbol none of AntonCut's fonts can draw, so it
//! would show as an empty box. Swap it for an `anton_ui` icon or plain text.

use ab_glyph::{Font, FontRef};
use eframe::egui::{FontDefinitions, FontFamily};

/// Every non-ASCII character in the string literals of `src`, with where it is.
/// Reads `\u{..}` escapes too; skips comment lines.
fn literal_chars(src: &str) -> Vec<(char, usize)> {
    let mut out = Vec::new();
    for (n, line) in src.lines().enumerate() {
        if line.trim_start().starts_with("//") {
            continue;
        }
        let mut chars = line.chars().peekable();
        let mut in_str = false;
        while let Some(c) = chars.next() {
            if !in_str {
                if c == '"' {
                    in_str = true;
                } else if c == '\'' {
                    // Skip a char literal such as '"' so it does not open a string.
                    let rest: String = chars.clone().take(3).collect();
                    if rest.starts_with("\"'") {
                        chars.next();
                        chars.next();
                    }
                }
                continue;
            }
            match c {
                '"' => in_str = false,
                '\\' => match chars.next() {
                    Some('u') => {
                        let hex: String = chars.by_ref().skip(1).take_while(|&h| h != '}').collect();
                        if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                            out.push((ch, n + 1));
                        }
                    }
                    _ => {}
                },
                c if (c as u32) > 127 => out.push((c, n + 1)),
                _ => {}
            }
        }
    }
    out
}

/// Every Phosphor icon must be drawn by Phosphor itself, not by a backup
/// font that has its own picture on the same private code (Segoe UI Symbol
/// does), in ordinary text and in titles.
#[test]
fn icons_are_drawn_by_phosphor() {
    let mut defs = FontDefinitions::default();
    anton_ui::theme::install_fonts(&mut defs);
    for family in [
        FontFamily::Proportional,
        FontFamily::Name(anton_ui::theme::STRONG.into()),
        FontFamily::Name(anton_ui::theme::BOLD.into()),
    ] {
        let chain = &defs.families[&family];
        for icon in anton_ui::icons::Icon::ALL {
            let ch = icon.outline().chars().next().unwrap();
            let first = chain.iter().find(|name| {
                let d = &defs.font_data[*name];
                FontRef::try_from_slice_and_index(&d.font, d.index).is_ok_and(|f| f.glyph_id(ch).0 != 0)
            });
            assert_eq!(first.map(String::as_str), Some("phosphor"), "{icon:?} in {family:?}");
        }
    }
}

#[test]
fn every_label_symbol_has_a_glyph() {
    let mut defs = FontDefinitions::default();
    anton_ui::theme::install_fonts(&mut defs);
    let chain = defs.families[&FontFamily::Proportional].clone();
    let fonts: Vec<FontRef> = chain
        .iter()
        .filter_map(|name| defs.font_data.get(name))
        .filter_map(|d| FontRef::try_from_slice_and_index(&d.font, d.index).ok())
        .collect();
    assert!(fonts.len() >= 3, "fonts did not load");

    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut missing = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let src = std::fs::read_to_string(&path).unwrap();
        for (ch, line) in literal_chars(&src) {
            // Joiners and the emoji selector draw nothing on purpose.
            if matches!(ch, '\u{FE0F}' | '\u{200D}') {
                continue;
            }
            if fonts.iter().all(|f| f.glyph_id(ch).0 == 0) {
                let name = path.file_name().unwrap().to_string_lossy();
                missing.push(format!("{name}:{line} U+{:04X} {ch}", ch as u32));
            }
        }
    }
    assert!(missing.is_empty(), "symbols that would show as boxes:\n{}", missing.join("\n"));
}
