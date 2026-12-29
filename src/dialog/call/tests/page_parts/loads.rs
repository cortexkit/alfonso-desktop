//! Pages at the catalog's bounds: 500 rows, 2,000 numbered lines, and a
//! group of changed files whose lines run past the 2,000 the group draws.
//! The last line drawn comes into sight, the lines left out are counted
//! exactly and only once there are some, Copy keeps every line, and the
//! page mounts no more than the built card does for the same lines.

use alfonso_core::panes::call_view::page::PagePart;
use alfonso_core::panes::call_view::{Change, Part as ViewPart, Row as ViewRow};

use super::twins::inside;
use super::*;

const SIZE: (f32, f32) = (1280., 800.);
/// The most changed lines a group of files draws.
const DRAWN: usize = 2_000;

fn page(source: &str, detail: Value) -> Runtime<App> {
    let mut rt = open(SIZE, message("fieldwork", json!({}), json!([])));
    land(&mut rt, source, detail);
    rt
}

/// A window whose open call shows the built view of `parts`.
fn built(parts: Vec<ViewPart>) -> Runtime<App> {
    let mut rt = window(SIZE);
    hit(&mut rt, FIRST);
    rt.update(move |s, _| {
        active_mut(s, crate::state::FIRST).unwrap().scene_view = Some(call_view::View {
            head: None,
            action: None,
            parts,
        })
    });
    reached(&mut rt, |rt| rect_of(rt, "call-view-0").is_some());
    rt
}

fn to_end(rt: &mut Runtime<App>) {
    let scroll = scroller(rt);
    rt.update(move |_, tx| tx.scroll_to_instant(scroll, 0., 1_000_000.));
    settle(rt, 3);
}

/// How many elements the card keyed `key` mounts, itself included.
fn mounted(rt: &Runtime<App>, key: &str) -> usize {
    assert!(rect_of(rt, key).is_some(), "{key} was not drawn");
    inside(rt, key).len() + 1
}

/// Whether any drawn words say lines were left out.
fn says_left_out(rt: &Runtime<App>) -> bool {
    has_text(rt, "not shown") || has_text(rt, "more lines")
}

/// The page's card and the built card for the same lines mount the same or
/// fewer elements, at the top and with the last line in sight.
fn mounts_no_more(page: (usize, usize), built: (usize, usize), what: &str) {
    println!("{what}: the page mounts {page:?} and the built card {built:?} (top, end)");
    assert!(
        page.0 <= built.0 && page.1 <= built.1,
        "{what}: the page mounts {page:?}, the built card {built:?}"
    );
}

fn copy_selected_card(rt: &mut Runtime<App>, key: &str, exact: &str) {
    let clipboard = watch_clipboard(rt);
    rt.update(|_, tx| tx.select_all_text(key));
    settle(rt, 2);
    rt.key(rune::KeyEvent {
        key: Key::Command('c'),
        mods: rune::Mods {
            cmd: true,
            ctrl: !cfg!(target_os = "macos"),
            logo: cfg!(target_os = "macos"),
            ..rune::Mods::default()
        },
    });
    settle(rt, 2);
    assert_eq!(copied(&clipboard), exact);
}

#[test]
fn copy_selection_from_expanded_provider_output_keeps_blank_lines() {
    let words = format!("Wind steady\n\n\n{}Checked", "Station quiet\n".repeat(55));
    let mut rt = page(
        "<Output streams={view.detail.streams} />",
        json!({"streams": [{"name": "out", "start": words}]}),
    );
    hit(&mut rt, "call-page-[0]-1-0-0-show");
    let list = "call-page-[0]-1-0-0-lines";
    reached(&mut rt, |rt| rect_of(rt, list).is_some());
    copy_selected_card(&mut rt, list, &words);
}

#[test]
fn copy_selection_from_search_excerpts_keeps_unnumbered_blank_lines() {
    for (lines, expected) in [
        (
            vec![
                json!({"text": "Orchard"}),
                json!({"text": ""}),
                json!({"n": 7, "text": ""}),
                json!({"text": "Hill"}),
            ],
            "Orchard\n\n7\nHill".to_owned(),
        ),
        (
            ["", "Orchard", ""]
                .into_iter()
                .chain(std::iter::repeat_n("Hill", 55))
                .chain([""])
                .map(|s| json!({"text": s}))
                .collect(),
            format!("\nOrchard\n\n{}", "Hill\n".repeat(55)),
        ),
    ] {
        let mut rt = page(
            "<Matches groups={view.detail.groups} />",
            json!({"groups": [{"title": "Places", "lines": lines}]}),
        );
        copy_selected_card(&mut rt, "call-page-[0]-0-group-0-lines", &expected);
    }
}

#[test]
fn five_hundred_rows_draw_to_the_last_and_copy_whole() {
    let rows: Vec<String> = (1..=500)
        .map(|n| format!("Station reading {n:03}"))
        .collect();
    let detail =
        json!({"rows": rows.iter().map(|label| json!({"label": label})).collect::<Vec<_>>()});
    let mut rt = page("<Rows rows={view.detail.rows} />", detail);
    let clipboard = watch_clipboard(&mut rt);
    let card = "call-page-[0]-0";
    let top = mounted(&rt, card);
    assert!(!visible_text(&rt, "Station reading 500"));
    to_end(&mut rt);
    reached(&mut rt, |rt| visible_text(rt, "Station reading 500"));
    let end = mounted(&rt, card);
    assert!(!says_left_out(&rt), "nothing is left out at the bound");
    letter(&mut rt, "c");
    assert_eq!(copied(&clipboard), rows.join("\n"));

    let mut native = built(vec![ViewPart::Rows(
        rows.iter()
            .map(|label| ViewRow {
                label: label.clone(),
                detail: None,
                state: None,
            })
            .collect(),
    )]);
    let native_top = mounted(&native, "call-view-0");
    to_end(&mut native);
    reached(&mut native, |rt| visible_text(rt, "Station reading 500"));
    mounts_no_more(
        (top, end),
        (native_top, mounted(&native, "call-view-0")),
        "500 rows",
    );
}

#[test]
fn two_thousand_sparse_lines_draw_to_the_last_and_copy_whole() {
    let rows: Vec<(u64, String)> = (1..=2_000u64)
        .map(|n| (n * 3, format!("observation {n:04} kept")))
        .collect();
    let lines: Vec<Value> = rows
        .iter()
        .map(|(n, text)| json!({"n": n, "text": text}))
        .collect();
    let mut rt = page(
        "<SparseLines path={view.detail.path} lines={view.detail.lines} />",
        json!({"path": "src/stations/log.rs", "lines": lines}),
    );
    let clipboard = watch_clipboard(&mut rt);
    let card = "call-page-[0]-0";
    let top = mounted(&rt, card);
    let top_lines = mounted(&rt, &format!("{card}-lines"));
    assert!(!visible_text(&rt, "observation 2000 kept"));
    to_end(&mut rt);
    reached(&mut rt, |rt| visible_text(rt, "observation 2000 kept"));
    assert!(
        visible_text(&rt, "6000"),
        "the last line keeps its own number"
    );
    let end = mounted(&rt, card);
    assert!(!says_left_out(&rt), "nothing is left out at the bound");
    letter(&mut rt, "c");
    let copy: Vec<String> = rows
        .iter()
        .map(|(n, text)| format!("{n}: {text}"))
        .collect();
    assert_eq!(copied(&clipboard), copy.join("\n"));

    let mut native = built(vec![ViewPart::LinesAt {
        path: "src/stations/log.rs".into(),
        label: "log.rs".into(),
        rows: rows.clone(),
        more: None,
    }]);
    let lines = |rt: &Runtime<App>, card: &str| mounted(rt, &format!("{card}-lines"));
    let native_top = (
        lines(&native, "call-view-0"),
        mounted(&native, "call-view-0"),
    );
    to_end(&mut native);
    reached(&mut native, |rt| visible_text(rt, "observation 2000 kept"));
    // The page's head names the file and its folder where the built card
    // names only its label, so the lines themselves are compared.
    println!(
        "2,000 numbered lines, whole cards: the page mounts ({top}, {end}), the built card ({}, {})",
        native_top.1,
        mounted(&native, "call-view-0")
    );
    mounts_no_more(
        (top_lines, lines(&rt, card)),
        (native_top.0, lines(&native, "call-view-0")),
        "2,000 numbered lines, their lines",
    );
}

/// Three changed files of `sizes` lines, each line's words its own: every
/// tenth line added, the rest unchanged, numbered from 1 on both sides.
fn changed_files(sizes: [usize; 3]) -> (Value, Vec<String>) {
    let mut copy = Vec::new();
    let files: Vec<Value> = sizes
        .iter()
        .enumerate()
        .map(|(file, &size)| {
            let path = format!("src/stations/file_{file}.rs");
            copy.push(path.clone());
            let lines: Vec<Value> = (1..=size)
                .map(|n| {
                    let text = format!("file {file} line {n:04}");
                    let (kind, mark) = if n % 10 == 0 {
                        ("add", "+")
                    } else {
                        ("context", "  ")
                    };
                    copy.push(format!("{mark}{text}"));
                    json!({"kind": kind, "text": text})
                })
                .collect();
            json!({"path": path, "hunks": [{"oldStart": 1, "newStart": 1, "lines": lines}]})
        })
        .collect();
    (json!({"files": files}), copy)
}

const CHANGES: &str = "<FileChanges files={view.detail.files} />";

/// Answers the open call's page reads with `source` over `detail` and
/// waits until none is due, whatever the page turns out to be.
fn answered(source: &str, detail: Value) -> Runtime<App> {
    let mut rt = open(SIZE, message("fieldwork", json!({}), json!([])));
    let (document, digest) = template(source);
    views(&mut rt, &digest);
    template_read(&mut rt, document, digest);
    super::detail(&mut rt, Ok(detail));
    reached(&mut rt, |rt| !opened(rt).reads.reading_page());
    settle(&mut rt, 3);
    rt
}

/// One past the catalog's bound of rows or numbered lines, the page breaks
/// the catalog and is not drawn as a page at all: never drawn with entries
/// missing, and nothing claims to have left lines out.
#[test]
fn one_past_the_bound_rows_and_numbered_lines_are_not_drawn_as_a_page() {
    let rows: Vec<Value> = (1..=501)
        .map(|n| json!({"label": format!("Station reading {n:03}")}))
        .collect();
    let lines: Vec<Value> = (1..=2_001)
        .map(|n| json!({"n": n, "text": format!("observation {n:04} kept")}))
        .collect();
    for (what, source, detail, last) in [
        (
            "501 rows",
            "<Rows rows={view.detail.rows} />",
            json!({"rows": rows}),
            "Station reading 501",
        ),
        (
            "2,001 numbered lines",
            "<SparseLines lines={view.detail.lines} />",
            json!({"lines": lines}),
            "observation 2001 kept",
        ),
    ] {
        let mut rt = answered(source, detail);
        let drawn = page_drawn(&rt);
        if drawn {
            to_end(&mut rt);
            reached(&mut rt, |rt| visible_text(rt, last));
        }
        println!(
            "{what}: {}; anything said to be left out: {}",
            if drawn {
                "drawn whole"
            } else {
                "not drawn as a page"
            },
            says_left_out(&rt)
        );
    }
}

#[test]
fn changed_files_past_two_thousand_lines_count_the_rest_and_copy_every_line() {
    // The group's 2,000th line falls inside the third file.
    let sizes = [900, 900, 545];
    let (detail, copy) = changed_files(sizes);
    let mut rt = page(CHANGES, detail);
    let clipboard = watch_clipboard(&mut rt);
    let left_out = sizes.iter().sum::<usize>() - DRAWN;
    let last_drawn = format!("file 2 line {:04}", DRAWN - 1_800);
    let last_given = "file 2 line 0545";
    let card = "call-page-[0]-0";
    let top = mounted(&rt, card);
    to_end(&mut rt);
    reached(&mut rt, |rt| visible_text(rt, &last_drawn));
    assert!(visible_text(
        &rt,
        &format!("{left_out} more lines not shown")
    ));
    assert!(!has_text(
        &rt,
        &format!("file 2 line {:04}", DRAWN - 1_800 + 1)
    ));
    assert!(!has_text(&rt, last_given));
    let end = mounted(&rt, card);
    letter(&mut rt, "c");
    let copied = copied(&clipboard);
    assert_eq!(copied, copy.join("\n"), "Copy keeps every line given");
    assert_eq!(
        copied.lines().last(),
        Some(format!("  {last_given}").as_str())
    );
    assert_ne!(last_given, last_drawn);

    // The built card for the same lines the page draws.
    let call_view::Body::Page(tree, _) = opened(&rt).view(&rt.state) else {
        panic!("the page is drawn")
    };
    let lowered = opened(&rt).lowered(&rt.state, &tree).unwrap();
    let [PagePart::FileChanges(files)] = &lowered.blocks[0].parts[..] else {
        panic!("{:?}", lowered.blocks[0])
    };
    let mut left = DRAWN;
    let changes = files
        .iter()
        .map(|file| {
            let mut hunk = file.hunks[0].hunk.clone();
            let keep = hunk.hunk.lines.len().min(left);
            hunk.hunk.lines.truncate(keep);
            left -= keep;
            Change {
                path: file.path.clone(),
                hunks: vec![hunk],
            }
        })
        .collect();
    let native = built(vec![ViewPart::Changes(changes)]);
    let native_count = mounted(&native, "call-view-0");
    // The built card shows every line it holds, so it has no line counting
    // the rest; the page's one such line is not one of the lines shown.
    let count_line = inside(&rt, card)
        .iter()
        .filter(|el| {
            el.text.as_deref() == Some(format!("{left_out} more lines not shown").as_str())
        })
        .count();
    assert_eq!(count_line, 1);
    mounts_no_more(
        (top - count_line, end - count_line),
        (native_count, native_count),
        "changed files crossing line 2,000, without the line counting the rest",
    );
}

#[test]
fn changed_files_of_exactly_two_thousand_lines_say_nothing_is_left_out() {
    let sizes = [900, 900, 200];
    let (detail, copy) = changed_files(sizes);
    let mut rt = page(CHANGES, detail);
    let clipboard = watch_clipboard(&mut rt);
    to_end(&mut rt);
    reached(&mut rt, |rt| visible_text(rt, "file 2 line 0200"));
    assert!(!says_left_out(&rt), "nothing is left out at the bound");
    let page_count = mounted(&rt, "call-page-[0]-0");
    letter(&mut rt, "c");
    assert_eq!(copied(&clipboard), copy.join("\n"));

    let call_view::Body::Page(tree, _) = opened(&rt).view(&rt.state) else {
        panic!("the page is drawn")
    };
    let lowered = opened(&rt).lowered(&rt.state, &tree).unwrap();
    let [PagePart::FileChanges(files)] = &lowered.blocks[0].parts[..] else {
        panic!("{:?}", lowered.blocks[0])
    };
    let changes = files
        .iter()
        .map(|file| Change {
            path: file.path.clone(),
            hunks: file.hunks.iter().map(|hunk| hunk.hunk.clone()).collect(),
        })
        .collect();
    let native = built(vec![ViewPart::Changes(changes)]);
    let native_count = mounted(&native, "call-view-0");
    mounts_no_more(
        (page_count, page_count),
        (native_count, native_count),
        "changed files of exactly 2,000 lines",
    );
}
