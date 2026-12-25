//! The key box fence: a shortcut key is drawn only by `crate::ui::key_cap`
//! and `key_cap_in`, so every place that names a key shows the same box.
//! A function named like a key box (`key_cap…` or `key_chip…`) defined
//! anywhere under `src/` other than `ui.rs` is another drawing of one, and
//! fails here; draw the key with `crate::ui::key_cap` instead.

use std::{fs, path::Path};

use crate::palette::fence::tokens;

/// The one file that draws a key box.
const HOME: &str = "ui.rs";

/// Whether a function named `name` would draw a key box.
fn key_box_name(name: &str) -> bool {
    name.starts_with("key_cap") || name.starts_with("key_chip")
}

/// The functions `source` defines whose names say they draw a key box, with
/// the line each starts on.
fn key_box_definitions(source: &str) -> Vec<(usize, &str)> {
    tokens(source)
        .windows(2)
        .filter(|pair| pair[0].text == "fn" && key_box_name(pair[1].text))
        .map(|pair| (source[..pair[1].at].matches('\n').count() + 1, pair[1].text))
        .collect()
}

fn walk(root: &Path, dir: &Path, errors: &mut Vec<String>) {
    for entry in fs::read_dir(dir).expect("source directory") {
        let path = entry.expect("source entry").path();
        if path.is_dir() {
            walk(root, &path, errors);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/");
            if name == HOME {
                continue;
            }
            let text = fs::read_to_string(&path).expect("Rust source");
            for (line, function) in key_box_definitions(&text) {
                errors.push(format!("src/{name}:{line}: fn {function}"));
            }
        }
    }
}

#[test]
fn only_the_shared_component_draws_a_key_box() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut errors = Vec::new();
    walk(&root, &root, &mut errors);
    errors.sort();
    assert!(
        errors.is_empty(),
        "draw a key with crate::ui::key_cap, not a box of its own:\n{}",
        errors.join("\n")
    );
}

#[test]
fn finds_key_box_functions_but_not_their_callers_comments_or_strings() {
    let source = r#"
// fn key_cap(key: &str) -> El, as a comment says.
const NOTE: &str = "fn key_chip";
fn draw(p: &Palette) -> El {
    row().child(crate::ui::key_cap("Esc", p))
}
pub(super) fn key_chip(key: &str) -> El {
    row()
}
fn key_cap_small(key: &str) -> El {
    row()
}
"#;
    assert_eq!(
        key_box_definitions(source),
        [(7, "key_chip"), (10, "key_cap_small")]
    );
}
