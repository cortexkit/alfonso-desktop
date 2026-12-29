//! A source fence for the app's colour sheet. Report the original source line,
//! even when the constructor or field write spans several lines.

use std::{
    fs,
    path::{Path, PathBuf},
};

const COLOUR_SOURCES: &[&str] = &[
    "palette.rs",       // The app's semantic colours, derived from its theme.
    "palette/kinds.rs", // Separate swatches for context, files, rooms, plots and code.
    "theme.rs",         // Maps the app's colours into Rune's kit.
];

// These files carry picture data, not swatches for the window's controls. Scan
// their Rust as usual; only allow colour strings inside their picture data.
const PICTURE_DATA: &[&str] = &[
    "creatures.rs",      // Pixels and colours come from the creature genome or SVG.
    "provider_marks.rs", // Provider marks carry their own SVG colours.
    "panes/document/native_page.rs", // The embedded page carries its own HTML and CSS.
    "chat/scenes.rs",    // Inline SVGs stand in for messages' attached pictures.
    "panes/ask_dialog/scenes.rs", // Inline SVGs stand in for asks' attached pictures.
];

const FAINT_WORDS: &str = "writes words in ink_4, too faint to read: take ink_3, or faint_words()";

/// The calls that draw words, from Rune and from the app's own helpers. A
/// colour given to one of them is the colour of its words. `color` is Rune's
/// for a text; an icon takes its colour with its picture.
const WORD_CALLS: &[&str] = &[
    "code",
    "color",
    "frame_text",
    "label",
    "line",
    "styled",
    "text",
    "words",
    "words_in",
    "work_text",
    "wrap",
    "wrapped",
];

#[derive(Clone, Copy)]
pub(crate) struct Token<'a> {
    pub(crate) at: usize,
    pub(crate) text: &'a str,
    string: bool,
}

// Comments and strings can contain braces and examples of constructor names.
// Keep strings whole, since a CSS-style hex colour can also be a literal.
pub(crate) fn tokens(source: &str) -> Vec<Token<'_>> {
    let mut at = 0;
    let mut out = Vec::new();
    while at < source.len() {
        let rest = &source[at..];
        let ch = rest.chars().next().unwrap();
        if ch.is_whitespace() {
            at += ch.len_utf8();
            continue;
        }
        if rest.starts_with("//") {
            at += rest.find('\n').unwrap_or(rest.len());
            continue;
        }
        if rest.starts_with("/*") {
            at += block_comment_len(rest);
            continue;
        }
        let quoted = string_len(rest);
        let len = quoted.unwrap_or_else(|| {
            if word(ch) {
                rest.find(|c| !word(c)).unwrap_or(rest.len())
            } else {
                ["::", "->", "..", "==", "=>"]
                    .into_iter()
                    .find(|punctuation| rest.starts_with(punctuation))
                    .map_or(ch.len_utf8(), str::len)
            }
        });
        out.push(Token {
            at,
            text: &rest[..len],
            string: quoted.is_some(),
        });
        at += len;
    }
    out
}

fn word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn block_comment_len(rest: &str) -> usize {
    let mut depth = 1;
    let mut at = 2;
    let bytes = rest.as_bytes();
    while at + 1 < bytes.len() {
        match &bytes[at..at + 2] {
            b"/*" => depth += 1,
            b"*/" => {
                depth -= 1;
                if depth == 0 {
                    return at + 2;
                }
            }
            _ => {
                at += 1;
                continue;
            }
        }
        at += 2;
    }
    rest.len()
}

fn string_len(rest: &str) -> Option<usize> {
    let text = rest.strip_prefix(['b', 'c']).unwrap_or(rest);
    let prefix = rest.len() - text.len();
    if let Some(raw) = text.strip_prefix('r') {
        let hashes = raw.as_bytes().iter().take_while(|&&b| b == b'#').count();
        let body = raw[hashes..].strip_prefix('"')?;
        let end = body.find(&format!("\"{}", "#".repeat(hashes)))?;
        return Some(prefix + 2 + end + 2 * hashes + 1);
    }
    if let Some(body) = text.strip_prefix('\'') {
        // A single character can also be a brace. A lifetime has no closing
        // apostrophe; leave it to the ordinary token loop.
        let first = body.chars().next()?;
        let rest = &body[first.len_utf8()..];
        let end = if first == '\\' {
            rest.find('\'')?
        } else if rest.starts_with('\'') {
            0
        } else {
            return None;
        };
        // The escaped apostrophe has one more closing apostrophe.
        let end = if first == '\\' && rest.starts_with("''") {
            end + 1
        } else {
            end
        };
        return Some(prefix + 1 + first.len_utf8() + end + 1);
    }
    let mut escaped = false;
    for (i, ch) in text.strip_prefix('"')?.char_indices() {
        if !escaped && ch == '"' {
            return Some(prefix + i + 2);
        }
        escaped = !escaped && ch == '\\';
    }
    None
}

fn token<'a>(tokens: &[Token<'a>], at: usize) -> &'a str {
    tokens.get(at).map_or("", |token| token.text)
}

pub(crate) fn end_of_group(tokens: &[Token<'_>], start: usize, open: &str, close: &str) -> usize {
    let mut depth = 1;
    for (at, part) in tokens.iter().enumerate().skip(start + 1) {
        if part.text == open {
            depth += 1;
        } else if part.text == close {
            depth -= 1;
            if depth == 0 {
                return at + 1;
            }
        }
    }
    tokens.len()
}

// Skip the attributed item or statement, not the rest of a file. Test modules
// can sit between production functions or contain strings with example code.
pub(crate) fn end_of_test_item(tokens: &[Token<'_>], mut at: usize) -> usize {
    while at < tokens.len() {
        match tokens[at].text {
            "{" => return end_of_group(tokens, at, "{", "}"),
            ";" | "," => return at + 1,
            "}" => return at,
            "(" => at = end_of_group(tokens, at, "(", ")"),
            "[" => at = end_of_group(tokens, at, "[", "]"),
            _ => at += 1,
        }
    }
    at
}

fn hex_number(text: &str) -> bool {
    let Some(text) = text.strip_prefix("0x") else {
        return false;
    };
    let len = text
        .bytes()
        .take_while(|&b| b.is_ascii_hexdigit() || b == b'_')
        .count();
    let digits = text[..len].bytes().filter(|&b| b != b'_').count();
    matches!(digits, 6 | 8)
}

fn hex_string(text: &str) -> bool {
    text.split('#').skip(1).any(|part| {
        let len = part.bytes().take_while(u8::is_ascii_hexdigit).count();
        matches!(len, 6 | 8) && !part[len..].starts_with(word)
    })
}

fn alpha_only(tokens: &[Token<'_>], start: usize) -> bool {
    let end = end_of_group(tokens, start, "{", "}");
    let mut at = start + 1;
    if token(tokens, at) != "a" {
        return false;
    }
    while at + 1 < end {
        match tokens[at].text {
            "," => return token(tokens, at + 1) == "..",
            "(" => at = end_of_group(tokens, at, "(", ")"),
            "[" => at = end_of_group(tokens, at, "[", "]"),
            "{" => at = end_of_group(tokens, at, "{", "}"),
            _ => at += 1,
        }
    }
    false
}

fn before_path<'a>(tokens: &[Token<'a>], mut at: usize) -> &'a str {
    while at >= 2 && tokens[at - 1].text == "::" {
        at -= 2;
    }
    at.checked_sub(1).map_or("", |i| tokens[i].text)
}

/// The function whose arguments hold the token at `at`, looking through the
/// `if`, `match` and tuple it may stand in. Empty where it stands in none.
fn call_around<'a>(tokens: &[Token<'a>], at: usize) -> &'a str {
    let mut closed = 0;
    for i in (0..at).rev() {
        match tokens[i].text {
            ")" | "]" | "}" => closed += 1,
            "(" | "[" | "{" if closed > 0 => closed -= 1,
            "(" => {
                let callee = i.checked_sub(1).map_or("", |i| tokens[i].text);
                if callee.starts_with(word) {
                    return callee;
                }
            }
            _ => {}
        }
    }
    ""
}

fn violation(tokens: &[Token<'_>], at: usize, picture_data: bool) -> Option<&'static str> {
    let Token {
        text: a, string, ..
    } = tokens[at];
    let (b, c, d) = (
        token(tokens, at + 1),
        token(tokens, at + 2),
        token(tokens, at + 3),
    );
    let before = before_path(tokens, at);
    if string {
        return (!picture_data && hex_string(a)).then_some("a hex colour string");
    }
    if a == "ink_4" && WORD_CALLS.contains(&call_around(tokens, at)) {
        return Some(FAINT_WORDS);
    }
    match (a, b, c) {
        ("mix", "(", _) => Some("mixes a colour"),
        ("Srgb", "::", "rgb" | "from_hsl" | "parse") => Some("makes an sRGB colour"),
        // TRANSPARENT asks Rune not to paint and has no hue. The remaining
        // methods inspect or encode an existing colour, or set only its alpha.
        (
            "Color",
            "::",
            "TRANSPARENT" | "alpha" | "hex" | "luminance" | "to_oklab" | "to_p3" | "premul"
            | "premul_srgb",
        ) => None,
        ("Color", "::", _) => Some("uses a Rune colour constructor or constant"),
        ("Color" | "Srgb", "{", _) if before != "->" => {
            (!(a == "Color" && alpha_only(tokens, at + 1))).then_some("writes a colour literal")
        }
        (
            "oklch" | "oklcha" | "oklch_wide" | "oklcha_wide" | "srgb_decode" | "srgb_encode",
            _,
            _,
        ) => Some("constructs or changes colour channels"),
        ("hex" | "rgb" | "rgba", "(", _) if before != "." => {
            Some("constructs a colour from a literal")
        }
        (".", "r" | "g" | "b", "=") => Some("writes an RGB channel"),
        (".", "r" | "g" | "b", "+" | "-" | "*" | "/" | "%" | "|" | "&" | "^") if d == "=" => {
            Some("writes an RGB channel")
        }
        _ if hex_number(a) => Some("a hex colour literal"),
        _ => None,
    }
}

fn scan(text: &str, picture_data: bool, mut report: impl FnMut(usize, &str)) {
    let tokens = tokens(text);
    let mut at = 0;
    while at < tokens.len() {
        if ["#", "[", "cfg", "(", "test", ")", "]"]
            .iter()
            .enumerate()
            .all(|(i, &expected)| token(&tokens, at + i) == expected)
        {
            at = end_of_test_item(&tokens, at + 7);
            continue;
        }
        if let Some(reason) = violation(&tokens, at, picture_data) {
            let line = text[..tokens[at].at]
                .bytes()
                .filter(|&b| b == b'\n')
                .count()
                + 1;
            report(line, reason);
        }
        at += 1;
    }
}

pub(crate) fn test_only(part: &str) -> bool {
    part == "tests"
        || part == "tests.rs"
        || part.ends_with("_tests")
        || part.ends_with("_tests.rs")
        || matches!(
            part,
            "shown_fields.rs" | "test_support" | "test_support.rs" | "wall_clock_sites.rs"
        )
}

/// The folders that hold what draws the window: the library's `src/`, and
/// `crates/ui-*/src/` of each area above it. With each stands what its files'
/// names begin with: nothing for the library's, whose names are relative to
/// `src/`, and the folder for an area's.
pub(crate) fn window_sources(repository: &Path) -> Vec<(String, PathBuf)> {
    let mut found = vec![(String::new(), repository.join("src"))];
    for entry in fs::read_dir(repository.join("crates")).expect("the crates") {
        let entry = entry.expect("a crate");
        let name = entry.file_name();
        let name = name.to_str().expect("crate names are UTF-8");
        if name.starts_with("ui-") {
            found.push((format!("crates/{name}/src/"), entry.path().join("src")));
        }
    }
    found.sort();
    found
}

/// The name of the file `path` in `folder`, one of [`window_sources`].
pub(crate) fn name_in((begins, folder): &(String, PathBuf), path: &Path) -> String {
    let path = path.strip_prefix(folder).expect("a file in the folder");
    let path = path.to_str().expect("source names are UTF-8");
    format!("{begins}{}", path.replace('\\', "/"))
}

/// Where the file called `name` by [`name_in`] is in the repository.
pub(crate) fn place(name: &str) -> String {
    if name.starts_with("crates/") {
        name.to_owned()
    } else {
        format!("src/{name}")
    }
}

fn walk(root: &(String, PathBuf), dir: &Path, errors: &mut Vec<String>) {
    for entry in fs::read_dir(dir).expect("source directory") {
        let entry = entry.expect("source entry");
        let path = entry.path();
        let name = entry.file_name();
        if name.to_str().is_some_and(test_only) {
            continue;
        }
        if path.is_dir() {
            walk(root, &path, errors);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let name = name_in(root, &path);
            // This module, including its example source, compiles only in tests.
            if name == "palette/fence.rs" || COLOUR_SOURCES.contains(&name.as_str()) {
                continue;
            }
            let text = fs::read_to_string(&path).expect("Rust source");
            scan(
                &text,
                PICTURE_DATA.contains(&name.as_str()),
                |line, reason| {
                    errors.push(format!("{}:{line}: {reason}", place(&name)));
                },
            );
        }
    }
}

#[test]
fn app_uses_only_palette_colours() {
    let mut errors = Vec::new();
    for root in window_sources(Path::new(env!("CARGO_MANIFEST_DIR"))) {
        walk(&root, &root.1, &mut errors);
    }
    errors.sort();
    assert!(
        errors.is_empty(),
        "use a named palette colour:\n{}",
        errors.join("\n")
    );
}

#[test]
fn finds_app_colours_on_either_side_of_an_inline_test_module() {
    let text = r###"
fn first(p: &Palette) -> Color {
    // rune::hex("#ffffff") in a comment is not code.
    crate::palette::mix
        (p.raw.sheet, p.raw.ink, 0.07).color()
}
#[cfg(test)]
mod checks {
    const BRACE: char = '}';
    const FIXTURE: &str = r#"{ mix(...) }"#;
    const WHITE: Color = Color::WHITE;
}
fn second(p: &Palette) -> rune::Color {
    let mut shade = Color { a: 0.5, ..p.ok };
    shade.r *= 0.9;
    shade.g = 0.25;
    let literal = Color { r: 1., g: 0., b: 0., a: 1. };
    let _ = Color::TRANSPARENT;
    let _ = 0x12_34_56;
    let _ = "#345678";
    let _ = rune::oklch_wide(0.4, 0.3, 55.);
    literal
}
"###;
    let mut lines = Vec::new();
    scan(text, false, |line, _| lines.push(line));
    assert_eq!(lines, [4, 15, 16, 17, 19, 20, 21]);
}

#[test]
fn finds_words_too_faint_to_read_and_leaves_icons_and_frames() {
    let text = r###"
fn head(p: &Palette, open: bool) -> El {
    row()
        .border(1., p.ink_4)
        .child(icon(&icons::CHECK, 12., if open { p.ink } else { p.ink_4 }))
        .child(label("4", 10.5, SEMIBOLD, p.ink_4))
        .child(text("22:13").font(META).color(if open {
            p.ink_3
        } else {
            p.ink_4
        }))
        .child(line("12", 11., REGULAR, p.faint_words()))
        .fill(p.ink_4)
}
"###;
    let mut lines = Vec::new();
    scan(text, false, |line, _| lines.push(line));
    assert_eq!(lines, [6, 10]);
}

#[test]
fn an_area_is_looked_at_wherever_its_crate_stands() {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR"));
    let sources = window_sources(repository);
    assert_eq!(sources[0], (String::new(), repository.join("src")));
    assert!(sources.len() > 1, "an area has a crate of its own");
    for source in &sources[1..] {
        let name = name_in(source, &source.1.join("lib.rs"));
        assert!(repository.join(place(&name)).is_file(), "{name}");
    }
}
