//! The scale fence: sizes in the window, under `src/` and `crates/ui-*/src/`,
//! come from `src/ui/scale.rs`, as
//! colours come from the palette. A numeric literal written as a font size
//! (`TextStyle::new`'s size, or a size handed to a text helper such as
//! `label`, `words` or `line`), as a gap or padding (`.gap`, `.padding`,
//! `.px`, `.py`, `.pt`, `.pb`, `.pl`, `.pr`), as a corner radius
//! (`.radius`, `pill`) or as a height (`.h`) is a literal site. `0` and `1`
//! (nothing, and a hairline) are not sizes the scale names, so they are
//! allowed.
//!
//! Sites written before the fence are counted per file in [`BASELINE`]. A
//! new site must use a named value instead: a type style, spacing step,
//! radius or control height from the scale, or a constant named for what
//! it measures where the scale has no such value. The test fails when a
//! file has more sites than its count, and also when it has fewer, so a
//! change that moves sites to named values lowers the file's count in the
//! same change (and removes the entry at zero). The list only ever shrinks:
//! never raise a count or add a file.
//!
//! A text helper is any function that passes one of its parameters as
//! `TextStyle::new`'s size, found by name across all of them; the names in
//! [`TEXT_HELPERS`] always count, whatever their files hold.
//!
//! Tests, scenes, the scale itself and generated files are not scanned.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use crate::palette::fence::{
    Token, end_of_group, end_of_test_item, name_in, place, test_only, tokens, window_sources,
};

/// Literal sites per file, path under `src/` or, for an area's crate, from the
/// repository's root, from before the fence. Lower a count when its file loses sites; never raise one.
const BASELINE: &[(&str, usize)] = &[
    ("crates/ui-backup/src/boxes/draw.rs", 24),
    ("crates/ui-backup/src/dialog.rs", 7),
    ("crates/ui-backup/src/draw.rs", 80),
    ("approvals_panel.rs", 14),
    ("changes.rs", 15),
    ("chat/detail.rs", 22),
    ("chat/draw.rs", 43),
    ("chat/files.rs", 15),
    ("chat/pane.rs", 17),
    ("chat/slash.rs", 11),
    ("composer_mentions.rs", 10),
    ("dialog.rs", 13),
    ("dialog/call/draw.rs", 64),
    ("dialog/call/parts.rs", 69),
    ("dialog/call/parts/diff.rs", 22),
    ("dialog/call/view.rs", 43),
    ("dialog/call/view/reading.rs", 22),
    ("dialog/command_sheet/draw.rs", 42),
    ("dialog/context_part/draw.rs", 13),
    ("dialog/context_part/draw/body.rs", 16),
    ("dialog/conversation/draw.rs", 16),
    ("dialog/details/archive/draw.rs", 7),
    ("dialog/details/archive/work.rs", 3),
    ("dialog/details/draw.rs", 21),
    ("dialog/details/folders.rs", 5),
    ("dialog/details/harness.rs", 24),
    ("dialog/details/place.rs", 4),
    ("dialog/doctor.rs", 8),
    ("dialog/doctor/findings.rs", 71),
    ("dialog/doctor/talk.rs", 11),
    ("dialog/doctor/talk/cards.rs", 16),
    ("dialog/doctor/talk/fields.rs", 4),
    ("dialog/hire/draw.rs", 28),
    ("dialog/import049/art.rs", 1),
    ("dialog/import049/draw.rs", 65),
    ("dialog/new_room.rs", 8),
    ("dialog/note.rs", 5),
    ("dialog/persona_config/draw.rs", 36),
    ("dialog/plan_change/draw.rs", 22),
    ("dialog/rename_page.rs", 2),
    ("dialog/restore/draw.rs", 24),
    ("dialog/room.rs", 5),
    ("dialog/setup/draw.rs", 34),
    ("dialog/step.rs", 7),
    ("dialog/stop_everything.rs", 5),
    ("dialog/usage_account.rs", 16),
    ("dialog/words.rs", 8),
    ("dialog/work.rs", 3),
    ("holder.rs", 25),
    ("magic_context/dreamer.rs", 8),
    ("magic_context/memories.rs", 15),
    ("magic_context/mod.rs", 1),
    ("magic_context/notes.rs", 5),
    ("magic_context/notes/dialog.rs", 8),
    ("magic_context/notes/preview.rs", 4),
    ("magic_context/panes.rs", 20),
    ("notices_panel.rs", 34),
    ("panes/alfonso.rs", 8),
    ("panes/analytics.rs", 17),
    ("panes/analytics/explore.rs", 9),
    ("panes/analytics/overview.rs", 45),
    ("panes/analytics/plans.rs", 26),
    ("panes/analytics/range.rs", 12),
    ("panes/analytics/scores.rs", 23),
    ("panes/artifacts.rs", 8),
    ("panes/ask_dialog.rs", 2),
    ("panes/ask_dialog/approval_view.rs", 9),
    ("panes/ask_dialog/approval_view/access.rs", 6),
    ("panes/ask_dialog/approval_view/sandbox.rs", 3),
    ("panes/ask_dialog/approval_view/sections.rs", 7),
    ("panes/ask_dialog/keep.rs", 2),
    ("panes/ask_dialog/parts.rs", 54),
    ("panes/ask_dialog/photos.rs", 1),
    ("panes/ask_dialog/proposal.rs", 32),
    ("panes/ask_dialog/thread_photos.rs", 1),
    ("panes/asks.rs", 17),
    ("panes/board.rs", 28),
    ("panes/breakdown.rs", 11),
    ("panes/cache.rs", 3),
    ("panes/cache/chart.rs", 10),
    ("panes/cache/table.rs", 7),
    ("panes/catalog.rs", 23),
    ("panes/catalog/install.rs", 1),
    ("panes/catalog/manage.rs", 11),
    ("panes/catalog/side.rs", 10),
    ("panes/commands.rs", 7),
    ("panes/computers.rs", 13),
    ("panes/computers/desktop.rs", 15),
    ("panes/computers/device_access.rs", 29),
    ("panes/computers/hub.rs", 6),
    ("panes/computers/list.rs", 7),
    ("panes/computers/one_step.rs", 18),
    ("panes/computers/pairing.rs", 7),
    ("panes/computers/remote.rs", 11),
    ("panes/computers/rename.rs", 9),
    ("panes/context.rs", 9),
    ("panes/context/live.rs", 8),
    ("panes/context_map/draw.rs", 20),
    ("panes/device_approvals.rs", 15),
    ("panes/device_approvals/code_entry.rs", 4),
    ("panes/device_approvals/dialog.rs", 2),
    ("panes/document/changes_view.rs", 7),
    ("panes/document/comparison.rs", 15),
    ("panes/document/draw.rs", 27),
    ("panes/document/find.rs", 2),
    ("panes/document/folder/draw.rs", 28),
    ("panes/document/front_matter.rs", 3),
    ("panes/document/listed.rs", 4),
    ("panes/document/native_page.rs", 7),
    ("panes/document/notes/draw.rs", 47),
    ("panes/fleet.rs", 19),
    ("panes/fleet/archived.rs", 6),
    ("panes/flow_details.rs", 25),
    ("panes/flows.rs", 2),
    ("panes/flows/controls.rs", 3),
    ("panes/flows/rows.rs", 16),
    ("panes/flows/templates.rs", 13),
    ("panes/mod.rs", 5),
    ("panes/needs.rs", 8),
    ("panes/permissions.rs", 11),
    ("panes/projects/cards.rs", 22),
    ("panes/projects/changes.rs", 5),
    ("panes/projects/draw.rs", 31),
    ("panes/projects/forms.rs", 8),
    ("panes/projects/heads.rs", 3),
    ("panes/projects/packs.rs", 10),
    ("panes/quotas.rs", 24),
    ("panes/reader.rs", 29),
    ("panes/reader/drafts.rs", 33),
    ("panes/room_list.rs", 10),
    ("panes/room_members.rs", 12),
    ("panes/room_posts/draw.rs", 55),
    ("panes/room_posts/shared.rs", 7),
    ("panes/run_chart.rs", 13),
    ("panes/run_chart/map.rs", 1),
    ("panes/settings.rs", 2),
    ("panes/settings/appearance.rs", 8),
    ("panes/settings/editor.rs", 3),
    ("panes/settings/fields.rs", 17),
    ("panes/settings/fields/paths.rs", 1),
    ("panes/settings/fields/table.rs", 3),
    ("panes/settings/fields/values.rs", 5),
    ("panes/settings/file_change.rs", 20),
    ("panes/settings/input.rs", 6),
    ("panes/settings/nav.rs", 3),
    ("panes/settings/pages.rs", 13),
    ("panes/settings/review.rs", 5),
    ("panes/settings/setup_page.rs", 3),
    ("panes/shells.rs", 3),
    ("panes/sign_ins/add.rs", 4),
    ("panes/sign_ins/connect/draw.rs", 4),
    ("panes/sign_ins/detail.rs", 15),
    ("panes/sign_ins/list.rs", 10),
    ("panes/sign_ins/mod.rs", 2),
    ("panes/sign_ins/secrets/detail.rs", 7),
    ("panes/sign_ins/secrets/draw.rs", 11),
    ("panes/sign_ins/secrets/form.rs", 5),
    ("panes/sign_ins/session.rs", 12),
    ("panes/status_page.rs", 31),
    ("panes/status_page/details.rs", 24),
    ("panes/status_page/list.rs", 8),
    ("panes/status_page/log.rs", 16),
    ("panes/status_page/processes.rs", 3),
    ("panes/status_page/strip.rs", 4),
    ("panes/step_log/draw.rs", 29),
    ("panes/step_log/preview.rs", 13),
    ("panes/timeline.rs", 7),
    ("panes/work.rs", 12),
    ("panes/work_side.rs", 16),
    ("quote_box.rs", 5),
    ("rail/split.rs", 6),
    ("shell.rs", 51),
    ("ui.rs", 9),
    ("ui/choice_card.rs", 5),
    ("ui/kit.rs", 3),
    ("ui/picker.rs", 6),
    ("ui/secret_words.rs", 4),
    ("ui/zoom.rs", 4),
    ("voice/strip.rs", 12),
];

/// Methods whose arguments are spacing, a radius or a height.
const METHODS: &[&str] = &[
    "gap", "padding", "px", "py", "pt", "pb", "pl", "pr", "radius", "h",
];

/// Functions whose arguments are a type size or a radius, besides the text
/// helpers found in the source.
const TEXT_HELPERS: &[&str] = &["label", "words", "line", "pill"];

/// Files that carry no layout of their own: generated code.
const GENERATED: &[&str] = &["icons.rs", "provider_marks.rs"];

fn text<'a>(tokens: &[Token<'a>], at: usize) -> &'a str {
    tokens.get(at).map_or("", |token| token.text)
}

fn starts_with_digit(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_digit())
}

/// The numeric literal that starts at `at`: its value and how many tokens
/// it spans. The tokenizer splits `12.5` into `12`, `.` and `5`.
fn number(source: &str, tokens: &[Token<'_>], at: usize) -> Option<(f64, usize)> {
    let first = text(tokens, at);
    if !starts_with_digit(first) || (at > 0 && tokens[at - 1].text == ".") {
        return None;
    }
    let len = match (text(tokens, at + 1), text(tokens, at + 2)) {
        (".", fraction) if starts_with_digit(fraction) => 3,
        // `12.` ends the literal unless a method or field follows the dot.
        (".", next) if !next.starts_with(|c: char| c.is_alphanumeric() || c == '_') => 2,
        _ => 1,
    };
    let last = &tokens[at + len - 1];
    let literal = &source[tokens[at].at..last.at + last.text.len()];
    // Drop a type suffix (`12f32`) and digit separators.
    let digits: String = literal
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '_'))
        .filter(|&c| c != '_')
        .collect();
    Some((digits.parse().ok()?, len))
}

/// The tokens a literal can follow to be a whole value: an argument's
/// start, a block's last value, a match arm's value.
fn opens_value(text: &str) -> bool {
    matches!(text, "(" | "," | "{" | "=>")
}

fn closes_value(text: &str) -> bool {
    matches!(text, ")" | "," | "}")
}

/// The literal sites among the arguments of the call whose `(` is at
/// `open`: a literal that is a whole argument, or the whole value of a
/// branch (`if wide { 12. } else { 8. }`). A literal inside a nested call
/// or as part of arithmetic (`size / 2.`) is not one. With `first_only`,
/// only the first argument is read.
fn literal_sites(
    source: &str,
    tokens: &[Token<'_>],
    open: usize,
    first_only: bool,
    out: &mut BTreeSet<usize>,
) {
    let close = end_of_group(tokens, open, "(", ")") - 1;
    let mut depth = 0;
    let mut at = open + 1;
    while at < close {
        match tokens[at].text {
            "(" | "[" => depth += 1,
            ")" | "]" => depth -= 1,
            "," if depth == 0 && first_only => return,
            _ => {}
        }
        if depth == 0
            && let Some((value, len)) = number(source, tokens, at)
        {
            let mut before = at - 1;
            if tokens[before].text == "-" && opens_value(text(tokens, before.wrapping_sub(1))) {
                before -= 1;
            }
            if opens_value(tokens[before].text)
                && closes_value(text(tokens, at + len))
                && value != 0.
                && value != 1.
            {
                out.insert(at);
            }
            at += len;
            continue;
        }
        at += 1;
    }
}

fn is_test_attribute(tokens: &[Token<'_>], at: usize) -> bool {
    ["#", "[", "cfg", "(", "test", ")", "]"]
        .iter()
        .enumerate()
        .all(|(i, &expected)| text(tokens, at + i) == expected)
}

/// The functions in `source` that pass one of their parameters as
/// `TextStyle::new`'s size.
fn text_helpers(source: &str, helpers: &mut BTreeSet<String>) {
    let tokens = tokens(source);
    let mut at = 0;
    while at < tokens.len() {
        if is_test_attribute(&tokens, at) {
            at = end_of_test_item(&tokens, at + 7);
            continue;
        }
        let name = text(&tokens, at + 1);
        // A function's name, not a function pointer's type (`fn(f32)`).
        if tokens[at].text != "fn" || !name.starts_with(|c: char| c.is_alphabetic() || c == '_') {
            at += 1;
            continue;
        }
        let mut open = at + 2;
        if text(&tokens, open) == "<" {
            let mut depth = 0;
            while open < tokens.len() {
                match tokens[open].text {
                    "<" => depth += 1,
                    ">" => depth -= 1,
                    _ => {}
                }
                open += 1;
                if depth == 0 {
                    break;
                }
            }
        }
        if text(&tokens, open) != "(" {
            at += 1;
            continue;
        }
        let params_end = end_of_group(&tokens, open, "(", ")");
        let mut params = BTreeSet::new();
        let mut depth = 0;
        for i in open + 1..params_end - 1 {
            match tokens[i].text {
                "(" | "[" | "<" => depth += 1,
                ")" | "]" | ">" => depth -= 1,
                ":" if depth == 0 => {
                    params.insert(tokens[i - 1].text);
                }
                _ => {}
            }
        }
        let Some(body) = (params_end..tokens.len()).find(|&i| matches!(tokens[i].text, "{" | ";"))
        else {
            break;
        };
        if tokens[body].text == "{" {
            let body_end = end_of_group(&tokens, body, "{", "}");
            let forwards = (body..body_end).any(|i| {
                ["TextStyle", "::", "new", "("]
                    .iter()
                    .enumerate()
                    .all(|(k, &expected)| text(&tokens, i + k) == expected)
                    && params.contains(text(&tokens, i + 4))
            });
            if forwards {
                helpers.insert(name.to_owned());
            }
        }
        at = params_end;
    }
}

/// The line of each literal site in `source`, with what it sets.
fn scan(source: &str, helpers: &BTreeSet<String>) -> Vec<(usize, &'static str)> {
    let tokens = tokens(source);
    let mut sites = BTreeMap::new();
    let mut at = 0;
    while at < tokens.len() {
        if is_test_attribute(&tokens, at) {
            at = end_of_test_item(&tokens, at + 7);
            continue;
        }
        let name = tokens[at].text;
        let before = text(&tokens, at.wrapping_sub(1));
        let mut found = BTreeSet::new();
        let what = if METHODS.contains(&name) && before == "." && text(&tokens, at + 1) == "(" {
            literal_sites(source, &tokens, at + 1, false, &mut found);
            match name {
                "radius" => "a radius",
                "h" => "a height",
                _ => "spacing",
            }
        } else if name == "TextStyle"
            && text(&tokens, at + 1) == "::"
            && text(&tokens, at + 2) == "new"
            && text(&tokens, at + 3) == "("
        {
            literal_sites(source, &tokens, at + 3, true, &mut found);
            "a type size"
        } else if (TEXT_HELPERS.contains(&name) || helpers.contains(name))
            && text(&tokens, at + 1) == "("
            && !matches!(before, "." | "fn")
        {
            literal_sites(source, &tokens, at + 1, false, &mut found);
            if name == "pill" {
                "a radius"
            } else {
                "a type size"
            }
        } else {
            ""
        };
        for site in found {
            sites.entry(site).or_insert(what);
        }
        at += 1;
    }
    sites
        .into_iter()
        .map(|(at, what)| {
            let line = source[..tokens[at].at]
                .bytes()
                .filter(|&b| b == b'\n')
                .count()
                + 1;
            (line, what)
        })
        .collect()
}

/// Files in the folder `root` that hold the app's drawing, each by its name.
fn sources(root: &(String, PathBuf), dir: &Path, out: &mut Vec<(String, String)>) {
    for entry in fs::read_dir(dir).expect("source directory") {
        let entry = entry.expect("source entry");
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_str().expect("source names are UTF-8");
        // Scenes draw samples for pictures, not the app's own screens.
        if test_only(name) || name.contains("scene") || name == "icons" {
            continue;
        }
        if path.is_dir() {
            sources(root, &path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let file = name_in(root, &path);
            if file == "ui/scale.rs"
                || file.starts_with("ui/scale/")
                || GENERATED.contains(&file.as_str())
            {
                continue;
            }
            out.push((file, fs::read_to_string(&path).expect("Rust source")));
        }
    }
}

#[test]
fn app_sizes_come_from_the_scale() {
    let mut files = Vec::new();
    for root in window_sources(Path::new(env!("CARGO_MANIFEST_DIR"))) {
        sources(&root, &root.1, &mut files);
    }
    let mut helpers = BTreeSet::new();
    for (_, source) in &files {
        text_helpers(source, &mut helpers);
    }
    let baseline: BTreeMap<&str, usize> = BASELINE.iter().copied().collect();
    assert_eq!(
        baseline.len(),
        BASELINE.len(),
        "the baseline names a file twice"
    );
    let mut errors = Vec::new();
    let mut counted = BTreeSet::new();
    for (file, source) in &files {
        let sites = scan(source, &helpers);
        let allowed = baseline.get(file.as_str()).copied().unwrap_or(0);
        counted.insert(file.as_str());
        if sites.len() > allowed {
            errors.push(format!(
                "{}: {} literal sizes where {allowed} are listed; use a named value from \
                 src/ui/scale.rs:",
                place(file),
                sites.len()
            ));
            errors.extend(
                sites
                    .iter()
                    .map(|(line, what)| format!("    {}:{line}: {what}", place(file))),
            );
        } else if sites.len() < allowed {
            errors.push(format!(
                "{}: {} literal sizes where {allowed} are listed; lower its count in \
                 BASELINE to {}",
                place(file),
                sites.len(),
                sites.len()
            ));
        }
    }
    for (file, allowed) in BASELINE {
        if !counted.contains(file) {
            errors.push(format!(
                "{}: listed with {allowed} literal sizes but not scanned; remove it from BASELINE",
                place(file)
            ));
        }
    }
    assert!(errors.is_empty(), "the scale fence:\n{}", errors.join("\n"));
}

#[test]
fn finds_literal_sizes_and_passes_named_ones() {
    let source = r###"
fn words(value: &str, size: f32, weight: f32) -> El {
    text(value).font(TextStyle::new(size, weight))
}
fn draw(p: &Palette) -> El {
    // .gap(8.) in a comment is not code.
    let _ = ".px(12.)";
    row()
        .gap(S8)
        .px(12.)
        .py(if wide { 10. } else { S6 })
        .radius(size / 2.)
        .border(1., p.rule)
        .h(0.)
        .pt(-4.)
        .child(words("Title", 13.5, SEMIBOLD))
        .child(label("Note", 12., REGULAR, p.ink))
        .child(text("Code").font(TextStyle::new(11., REGULAR).lh(16.)))
        .child(text("Mono").font(scale::CODE))
        .pl(x.max(4.))
        .radius(pill(24.))
}
#[cfg(test)]
mod checks {
    fn sample() -> El {
        row().gap(5.)
    }
}
fn later() -> El {
    row().pb(match level { 1 => 6., _ => 9. })
}
"###;
    let mut helpers = BTreeSet::new();
    text_helpers(source, &mut helpers);
    assert_eq!(helpers, BTreeSet::from(["words".to_owned()]));
    let lines: Vec<usize> = scan(source, &helpers)
        .into_iter()
        .map(|(line, _)| line)
        .collect();
    assert_eq!(lines, [10, 11, 15, 16, 17, 18, 21, 30, 30]);
}
