//! Every place that draws a Fonso names a size its avatar is rendered at, so
//! no avatar is scaled. It only reads the source: `script/source-checks` runs
//! it without building the app.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::palette::fence::{Token, name_in, place, tokens, window_sources};

use super::POINT_SIZES;

#[test]
fn avatar_call_sites_use_native_sizes() {
    let mut errors = Vec::new();
    for root in window_sources(Path::new(env!("CARGO_MANIFEST_DIR"))) {
        walk(&root, &root.1, &mut errors);
    }
    errors.sort();
    assert!(
        errors.is_empty(),
        "avatar slots must be rendered natively:\n{}",
        errors.join("\n")
    );
}

fn walk(root: &(String, PathBuf), dir: &Path, errors: &mut Vec<String>) {
    for entry in fs::read_dir(dir).expect("source directory") {
        let path = entry.expect("source entry").path();
        if path.is_dir() {
            walk(root, &path, errors);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let file = name_in(root, &path);
            scan(
                &file,
                &fs::read_to_string(path).expect("Rust source"),
                errors,
            );
        }
    }
}

fn scan(file: &str, source: &str, errors: &mut Vec<String>) {
    let code = tokens(source);
    for (at, call) in code.iter().enumerate() {
        if text(&code, at + 1) != "("
            || text(&code, at.wrapping_sub(1)) == "fn"
            || text(&code, at.wrapping_sub(1)) == "."
        {
            continue;
        }
        let arg = match call.text {
            "avatar" => 2,
            "avatar_for" => 4,
            // These are the callers of the size-forwarding helpers below.
            "picture" if file == "panes/runs.rs" || text(&code, at.wrapping_sub(2)) == "runs" => 2,
            "creature" if file == "chat/draw.rs" => 1,
            _ => continue,
        };
        let prefix = &code[..at];
        let owner = prefix
            .windows(2)
            .rev()
            .find(|pair| pair[0].text == "fn")
            .map_or("", |pair| pair[1].text);
        let line = source.as_bytes()[..call.at]
            .iter()
            .filter(|&&b| b == b'\n')
            .count()
            + 1;
        let Some(arg) = argument(&code[at + 2..], arg) else {
            errors.push(format!(
                "{}:{line}: cannot read size of {}",
                place(file),
                call.text
            ));
            continue;
        };
        let expression = expression_text(source, arg);
        if forwarded(file, owner, call.text, expression) || from_native_sizes(prefix, expression) {
            continue;
        }
        let Some(sizes) = sizes(source, arg, &code, 0).or_else(|| in_the_scale(expression)) else {
            errors.push(format!(
                "{}:{line}: cannot resolve {} size `{expression}`",
                place(file),
                call.text
            ));
            continue;
        };
        for size in sizes {
            if !POINT_SIZES.iter().any(|&points| f32::from(points) == size) {
                errors.push(format!(
                    "{}:{line}: {} at {size} points has no native avatar size",
                    place(file),
                    call.text
                ));
            }
        }
    }
}

/// The size `name` stands for in the app's shared scale.
fn in_the_scale(name: &str) -> Option<Vec<f32>> {
    let source = format!("{name}\n{}", include_str!("../ui/scale.rs"));
    let code = tokens(&source);
    let (name, scale) = code.split_first()?;
    sizes(&source, std::slice::from_ref(name), scale, 0)
}

fn from_native_sizes(prefix: &[Token<'_>], arg: &str) -> bool {
    // A picture sheet can enumerate the set itself instead of naming a
    // separate size. Check the iterator and the value passed to the draw.
    let iter = [
        "POINT_SIZES",
        ".",
        "into_iter",
        "(",
        ")",
        ".",
        "map",
        "(",
        "|",
        "points",
        "|",
    ];
    arg == "f32::from(points)"
        && prefix
            .windows(iter.len())
            .any(|window| window.iter().map(|token| token.text).eq(iter))
}

fn forwarded(file: &str, owner: &str, callee: &str, arg: &str) -> bool {
    arg == "size"
        && matches!(
            (file, owner, callee),
            ("ui.rs", "avatar", "avatar_for")
                | ("panes/runs.rs", "picture", "avatar")
                | ("panes/flows/rows.rs", "avatar", "avatar")
                | ("chat/draw.rs", "creature", "avatar" | "picture")
        )
}

fn text<'a>(code: &[Token<'a>], index: usize) -> &'a str {
    code.get(index).map_or("", |token| token.text)
}

fn expression_text<'a>(source: &'a str, expression: &[Token<'_>]) -> &'a str {
    match (expression.first(), expression.last()) {
        (Some(first), Some(last)) => &source[first.at..last.at + last.text.len()],
        _ => "",
    }
}

fn argument<'s, 'a>(mut code: &'s [Token<'a>], mut index: usize) -> Option<&'s [Token<'a>]> {
    loop {
        let end = ungrouped(code, &[",", ")"])?;
        if index == 0 {
            return Some(&code[..end]);
        }
        if code[end].text != "," {
            return None;
        }
        code = &code[end + 1..];
        index -= 1;
    }
}

fn ungrouped(code: &[Token<'_>], expected: &[&str]) -> Option<usize> {
    let mut depth = 0;
    for (i, token) in code.iter().enumerate() {
        if depth == 0 && expected.contains(&token.text) {
            return Some(i);
        }
        match token.text {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth -= 1,
            _ => {}
        }
    }
    None
}

fn sizes(source: &str, expr: &[Token<'_>], file: &[Token<'_>], depth: usize) -> Option<Vec<f32>> {
    if depth > 8 {
        return None;
    }
    let literal = expression_text(source, expr);
    if let Ok(number) = literal.trim_end_matches("f32").parse() {
        return Some(vec![number]);
    }
    let nested = |tokens: &[Token<'_>]| sizes(source, tokens, file, depth + 1);
    if text(expr, 0) == "if" {
        let then = ungrouped(expr, &["{"])?;
        let end = then + 1 + ungrouped(&expr[then + 1..], &["}"])?;
        if text(expr, end + 1) != "else" {
            return None;
        }
        let mut both = nested(&expr[then + 1..end])?;
        both.extend(nested(&expr[end + 2..])?);
        return Some(both);
    }
    if matches!((text(expr, 0), expr.last()?.text), ("{", "}") | ("(", ")")) {
        return nested(&expr[1..expr.len() - 1]);
    }
    if expr.len() != 1 {
        return None;
    }
    let mut constants = Vec::new();
    for (at, pair) in file.windows(2).enumerate() {
        if pair[0].text != "const" || pair[1].text != literal {
            continue;
        }
        let tail = &file[at + 2..];
        let eq = ungrouped(tail, &["="])?;
        let value = &tail[eq + 1..];
        constants.extend(nested(&value[..ungrouped(value, &[";"])?])?);
    }
    (!constants.is_empty()).then_some(constants)
}

#[test]
fn size_fence_checks_nested_arguments_constants_and_both_conditional_arms() {
    let source = r#"
        const FACE: f32 = 19.;
        fn draw() {
            let _ = "avatar(s, agent, 21.)";
            // avatar(s, agent, 21.)
            avatar(s, lookup(s, agent), FACE);
            avatar_for(s, agent, mood, source, if small { 19. } else { 21. });
            avatar(s, agent, USED_BY_AVATAR);
            avatar(s, agent, NOT_IN_THE_SCALE);
        }
    "#;
    let mut errors = Vec::new();
    scan("sample.rs", source, &mut errors);
    assert_eq!(
        errors,
        [
            "src/sample.rs:7: avatar_for at 21 points has no native avatar size",
            "src/sample.rs:9: cannot resolve avatar size `NOT_IN_THE_SCALE`"
        ]
    );
}
