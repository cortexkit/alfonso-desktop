use rune::{Runtime, runtime::ElementInfo};
use serde_json::{Value, json};

use super::{SECOND, hit, land_diff_page, land_page_source, reached, window};
use crate::{screen_tests::gpu::Pictures, state::App};

fn page(size: (f32, f32), detail: Value) -> Runtime<App> {
    let mut rt = window(size);
    hit(&mut rt, SECOND);
    land_diff_page(&mut rt, detail);
    rt
}

fn text_nodes(rt: &Runtime<App>, words: &str) -> Vec<ElementInfo> {
    rt.elements()
        .into_iter()
        .filter(|node| {
            node.path.contains("/call-dialog-body/") && node.text.as_deref() == Some(words)
        })
        .collect()
}

fn y(rt: &Runtime<App>, words: &str) -> f32 {
    text_nodes(rt, words)
        .first()
        .unwrap_or_else(|| panic!("the diff did not draw {words:?}"))
        .rect[1]
}

#[test]
fn provider_diff_draws_each_hunk_title_above_its_lines() {
    let rt = page(
        (1180., 800.),
        json!({"hunks": [
            {"title":"Looked for", "lines":[{"kind":"plain","text":"an old exemplar"}]},
            {"title":"Closest text in the file · line 1", "lines":[{"kind":"plain","text":"an old example"}]}
        ]}),
    );
    assert_eq!(
        text_nodes(&rt, "Looked for").len(),
        1,
        "the titled hunk did not draw its Looked for band"
    );
    let positions = [
        "Looked for",
        "an old exemplar",
        "Closest text in the file · line 1",
        "an old example",
    ]
    .map(|words| y(&rt, words));
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn provider_diff_keeps_plain_lines_in_order_at_both_widths() {
    let detail = json!({"hunks": [{"lines": [
        {"kind":"plain","text":"@@ -1 +1 @@"},
        {"kind":"delete","text":"old one"},
        {"kind":"delete","text":"old two"},
        {"kind":"add","text":"new one"},
        {"kind":"add","text":"new two"},
        {"kind":"delete","text":"old three"},
        {"kind":"plain","text":"plain break"},
        {"kind":"add","text":"new three"}
    ]}]});
    for (width, wide) in [(880., false), (1180., true)] {
        let rt = page((width, 800.), detail.clone());
        let [first, a, b, c, d, e, plain, f] = [
            "@@ -1 +1 @@",
            "old one",
            "old two",
            "new one",
            "new two",
            "old three",
            "plain break",
            "new three",
        ]
        .map(|text| y(&rt, text));
        assert!(
            first < a,
            "plain first line did not precede the change at {width} points"
        );
        assert!(
            e < plain && plain < f,
            "plain line did not split the change at {width} points"
        );
        if wide {
            assert!(
                a == c && b == d && a < b,
                "wide diff did not pair adjacent runs"
            );
            assert!(
                text_nodes(&rt, "plain break")[0].rect[2] > text_nodes(&rt, "old three")[0].rect[2]
            );
        } else {
            assert!(
                a < b && b < c && c < d && d < e,
                "one-column changes are out of order"
            );
        }
    }
}

#[test]
fn provider_diff_without_a_path_has_no_file_head_in_several_cards() {
    // Older pages omit the file path; neither card can name its file.
    let hunk = |text: &str| json!([{"lines": [{"kind": "delete", "text": text}]}]);
    let mut rt = window((1180., 800.));
    hit(&mut rt, SECOND);
    land_page_source(
        &mut rt,
        r#"{Each(view.detail.files, "file", [<Diff hunks={file.hunks} />])}"#,
        json!({"files": [{"hunks": hunk("first file")}, {"hunks": hunk("second file")}]}),
    );
    reached(&mut rt, |rt| !text_nodes(rt, "second file").is_empty());
    let keys: Vec<_> = rt
        .elements()
        .into_iter()
        .filter_map(|node| node.key)
        .collect();
    assert_eq!(
        keys.iter()
            .filter(|key| key.starts_with("call-changes-"))
            .count(),
        2
    );
    assert!(
        !keys.iter().any(|key| key.starts_with("call-change-head-")),
        "a file card with no path drew an unnamed head"
    );
}

fn named_patch(files: Value) -> Runtime<App> {
    let mut rt = window((1180., 800.));
    hit(&mut rt, SECOND);
    land_page_source(
        &mut rt,
        r#"{Each(view.detail.files, "file", [<Diff path={file.path} hunks={file.hunks} />])}"#,
        json!({"files": files}),
    );
    rt
}

fn is_head(node: &ElementInfo) -> bool {
    node.key
        .as_deref()
        .is_some_and(|key| key.starts_with("call-change-head-"))
}

#[test]
fn provider_patch_names_each_file_in_its_own_card_head() {
    let hunk =
        |text| json!([{"lines":[{"kind":"delete","text":"old"},{"kind":"add","text":text}]}]);
    let rt = named_patch(json!([
        {"path":"/home/ada/work/src/first.rs","hunks":hunk("first line")},
        {"path":"docs/second.md","hunks":hunk("second line")},
        {"hunks":hunk("unnamed line")}
    ]));
    let elements = rt.elements();
    let heads: Vec<_> = elements.iter().filter(|node| is_head(node)).collect();
    assert_eq!(
        heads.len(),
        2,
        "one head per named change, none for the unnamed change"
    );
    for (head, (name, folder, line)) in heads.iter().zip([
        ("first.rs", "~/work/src", "first line"),
        ("second.md", "docs", "second line"),
    ]) {
        let under_head = |text| {
            elements
                .iter()
                .any(|node| node.path.starts_with(&head.path) && node.text.as_deref() == Some(text))
        };
        assert!(
            under_head(name) && under_head(folder),
            "the card head did not name {name} in {folder}"
        );
        assert!(
            under_head("+1") && under_head("−1"),
            "{name} does not show both line counts"
        );
        assert!(head.rect[1] < y(&rt, line));
    }
}

#[test]
fn provider_patch_with_only_one_named_diff_does_not_repeat_the_file_head() {
    let named =
        json!({"path":"src/one.rs", "hunks":[{"lines":[{"kind":"add","text":"named line"}]}]});
    let unnamed = json!({"hunks":[{"lines":[{"kind":"add","text":"unnamed line"}]}]});
    for files in [json!([named]), json!([named, unnamed])] {
        let rt = named_patch(files);
        assert_eq!(text_nodes(&rt, "named line").len(), 1);
        assert!(
            !rt.elements().iter().any(is_head),
            "a patch with only one named change repeated its file name in a card head"
        );
    }
}

#[test]
fn provider_diff_paints_marks_at_clamped_character_offsets() {
    const LINE: &str = "éééééééé            suffix";
    const SIZE: (u32, u32) = (880, 800);
    let mut rt = page(
        (SIZE.0 as f32, SIZE.1 as f32),
        json!({"hunks": [{"lines": [
            {"kind":"plain","text":LINE},
            {"kind":"plain","text":LINE,"marks":[{"start":8,"end":200}]},
            {"kind":"add","text":LINE},
            {"kind":"add","text":LINE,"marks":[{"start":8,"end":200}]}
        ]}]}),
    );
    let nodes = text_nodes(&rt, LINE);
    let pixels = Pictures::sized(SIZE.0, SIZE.1).capture(&mut rt);
    assert_eq!(nodes.len(), 4);
    let (pairs, _) = nodes.as_chunks::<2>();
    for (kind, rows) in ["plain", "added"].into_iter().zip(pairs) {
        let [x, y, _, h] = rows[1].rect;
        let bare_y = rows[0].rect[1];
        let [width, _] = rows[1].text_size.unwrap();
        let rgb = |x: usize, y: usize| {
            let at = (y * SIZE.0 as usize + x) * 4;
            &pixels[at..at + 3]
        };
        let (mut prefix, mut suffix) = (0, 0);
        for col in x.ceil() as usize..(x + width).floor() as usize {
            let Some(offset) = rt.text_offset_at(&rows[1].path, col as f32, y + h / 2.) else {
                continue;
            };
            for row in 0..h.floor() as usize {
                if rgb(col, y.round() as usize + row)
                    .iter()
                    .zip(rgb(col, bare_y.round() as usize + row))
                    .any(|(a, b)| a.abs_diff(*b) >= 16)
                {
                    // Skip the edge of the mark; text hit testing rounds to
                    // the nearest caret, which can be on either side of it.
                    if offset < 14 {
                        prefix += 1;
                    }
                    if offset >= 18 {
                        suffix += 1;
                    }
                }
            }
        }
        assert!(
            suffix >= 100,
            "{kind} diff mark was not visibly painted ({suffix} pixels)"
        );
        assert!(
            prefix < 10,
            "{kind} diff mark painted the unmarked Unicode prefix ({prefix} pixels)"
        );
    }
}
