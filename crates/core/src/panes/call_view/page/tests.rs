use serde_json::{Value, json};

use super::*;
use crate::panes::call_dialog::{
    hunk::read_hunk,
    page::{DisplayText, MarkdownKind, TreeNode, TreeValue, has_new_parts},
};
use crate::panes::call_view::{CompletionMark, HintStyle, StateKind, Tone};
use crate::unified_diff::DiffLine;

/// A tree written as the template vectors write one: a component as `c`,
/// `p` and `k`, a number as its decimal text under `number` (or a plain JSON
/// number), and a record as an object. A paragraph is `{"para": [...]}` and
/// a bare string is text.
fn tree(blocks: Value) -> Tree {
    Tree {
        blocks: blocks.as_array().unwrap().iter().map(node).collect(),
    }
}

fn node(value: &Value) -> TreeNode {
    if let Some(text) = value.as_str() {
        return TreeNode::Text(DisplayText::new(text));
    }
    if value.get("c").is_none() {
        return TreeNode::Markdown {
            kind: MarkdownKind::Paragraph,
            children: value["para"].as_array().unwrap().iter().map(node).collect(),
        };
    }
    TreeNode::Component {
        name: DisplayText::new(value["c"].as_str().unwrap()),
        props: value
            .get("p")
            .and_then(Value::as_object)
            .map(|props| {
                props
                    .iter()
                    .map(|(key, value)| (DisplayText::new(key), prop_value(value)))
                    .collect()
            })
            .unwrap_or_default(),
        children: value
            .get("k")
            .and_then(Value::as_array)
            .map(|children| children.iter().map(node).collect())
            .unwrap_or_default(),
        streaming: None,
    }
}

fn prop_value(value: &Value) -> TreeValue {
    match value {
        Value::Null => TreeValue::Null,
        Value::Bool(flag) => TreeValue::Boolean(*flag),
        Value::String(text) => TreeValue::String(DisplayText::new(text)),
        Value::Number(n) => number(&n.to_string()),
        Value::Array(items) => TreeValue::List(items.iter().map(prop_value).collect()),
        Value::Object(fields) => match fields.get("number") {
            Some(Value::String(n)) if fields.len() == 1 => number(n),
            _ => TreeValue::Record(
                fields
                    .iter()
                    .map(|(key, value)| (DisplayText::new(key), prop_value(value)))
                    .collect(),
            ),
        },
    }
}

/// The language's number for decimal text such as "-1.5".
fn number(text: &str) -> TreeValue {
    let (negative, digits) = text
        .strip_prefix('-')
        .map_or((false, text), |rest| (true, rest));
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let mut coefficient = whole.parse::<i128>().unwrap() * 10_i128.pow(18);
    if !fraction.is_empty() {
        coefficient += fraction.parse::<i128>().unwrap() * 10_i128.pow(18 - fraction.len() as u32);
    }
    if negative {
        coefficient = -coefficient;
    }
    TreeValue::Number(occipital_lang::Decimal::from_coefficient(coefficient).unwrap())
}

fn lowered(blocks: Value) -> PageParts {
    project(&tree(blocks), &Page::detached()).unwrap()
}

/// The parts of a page holding only `component`.
fn parts_of(component: Value) -> Vec<PagePart> {
    lowered(json!([component])).blocks.remove(0).parts
}

fn why(blocks: Value) -> Why {
    project(&tree(blocks), &Page::detached()).unwrap_err().why
}

fn copied(parts: &[PagePart]) -> String {
    parts
        .iter()
        .map(PagePart::copy_text)
        .collect::<Vec<_>>()
        .join("\n")
}

/// A half-open byte range, as a part's marks hold them.
fn span(start: usize, end: usize) -> std::ops::Range<usize> {
    start..end
}

fn sha(digit: char) -> String {
    digit.to_string().repeat(64)
}

fn png(digit: char) -> ToolFile {
    ToolFile {
        name: None,
        mime: Some("image/png".into()),
        bytes: None,
        sha256: Some(sha(digit)),
        width: Some(2),
        height: Some(1),
    }
}

#[test]
fn fact_rows_match_the_eight_published_mobile_examples() {
    for case in [
        "json-number",
        "list",
        "text",
        "title-left-out",
        "title-with-detail",
        "tree-number-bytes",
        "tree-number-count",
        "yes-no",
    ] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/occipital-template-rows-v28")
            .join(format!("format-page-fact-{case}.json"));
        let example: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(example["entry"], "occ_format_page_fact");
        assert_eq!(example["status"], 0);
        let request: Value =
            serde_json::from_str(example["request"]["request_json"].as_str().unwrap()).unwrap();
        let answer: Value = serde_json::from_str(example["response"].as_str().unwrap()).unwrap();
        // The mobile function formats a value. The desktop table also needs a label.
        let mut fact = request["fact"].clone();
        fact["label"] = "Test".into();
        let tree = tree(json!([{"c":"Facts","k":[{"c":"Fact","p":fact}]}]));
        let page = project(
            &tree,
            &Page {
                title: Some(request["title"].as_str().unwrap()),
                media: &[],
                shell: &|_| None,
            },
        )
        .unwrap();
        let actual = match page.blocks.as_slice() {
            [block] if page.nothing && block.parts.is_empty() => Value::Null,
            [block] => match block.parts.as_slice() {
                [
                    PagePart::Native(Part::Table {
                        rows,
                        refusal: None,
                    }),
                ] if rows.len() == 1 => json!(rows[0].text),
                other => panic!("{case}: expected one value, got {other:?}"),
            },
            _ => panic!("{case}: unexpected fact blocks"),
        };
        assert_eq!(actual, *answer.get("text").unwrap(), "{case}");
    }
}

#[test]
fn line_breaks_between_facts_separate_rows_but_never_hide_content() {
    let rows = |between| {
        let mut table = node(&json!({"c":"Facts","k":[
            {"c":"Fact","p":{"label":"Did","value":"Navigate"}},
            {"c":"Fact","p":{"label":"Ended","value":"Refused","detail":"consent_declined"}}
        ]}));
        let TreeNode::Component { children, .. } = &mut table else {
            unreachable!()
        };
        children.insert(1, between);
        let tree = Tree {
            blocks: vec![table],
        };
        project(&tree, &Page::detached()).map(|page| copied(&page.blocks[0].parts))
    };
    let newline = |children| TreeNode::Markdown {
        kind: MarkdownKind::SoftBreak,
        children,
    };
    assert_eq!(
        rows(newline(vec![])).unwrap(),
        "Did: Navigate\nEnded: Refused · consent_declined"
    );
    for between in [
        newline(vec![node(&json!("extra"))]),
        node(&json!({"para":["extra"]})),
        node(&json!("extra")),
    ] {
        assert_eq!(
            rows(between).unwrap_err().why,
            Why::UnexpectedChild("Facts".into())
        );
    }
}

#[test]
fn facts_are_worded_as_the_shared_fact_formatter_words_them() {
    let parts = parts_of(json!({"c": "Facts", "k": [
        {"c": "Fact", "p": {"label": "App", "value": "Finder", "detail": "com.apple.finder"}},
        {"c": "Fact", "p": {"label": "Flows", "value": ["nightly", "weekly"]}},
        {"c": "Fact", "p": {"label": "Held", "value": true}},
        {"c": "Fact", "p": {"label": "Paused", "value": false}},
        {"c": "Fact", "p": {"label": "Size", "value": 2048, "unit": "bytes"}},
        {"c": "Fact", "p": {"label": "Calls", "value": 2048, "unit": "count"}},
        {"c": "Fact", "p": {"label": "Steps", "value": 0}},
        {"c": "Fact", "p": {"label": "Note", "value": ""}},
        {"c": "Fact", "p": {"label": "Blank", "value": "  "}},
        {"c": "Fact", "p": {"label": "Tags", "value": []}},
        {"c": "Fact", "p": {"label": "Owner", "value": null}},
        {"c": "Fact", "p": {"label": "Unset"}},
    ]}));
    assert!(matches!(
        parts.as_slice(),
        [PagePart::Native(Part::Table { refusal: None, .. })]
    ));
    assert_eq!(
        copied(&parts),
        "App: Finder · com.apple.finder\nFlows: nightly, weekly\nHeld: Yes\nPaused: No\n\
         Size: 2 KiB\nCalls: 2,048\nSteps: 0"
    );
}

#[test]
fn a_fact_repeating_the_title_is_left_out_only_without_a_detail() {
    assert!(repeats_title(Some(" Station "), "Station  ", None));
    assert!(repeats_title(Some("Station"), "Station", Some("  ")));
    assert!(!repeats_title(Some("Station"), "station", None));
    assert!(!repeats_title(Some("Station"), "Stations", None));
    assert!(!repeats_title(Some("Station"), "Station", Some("st_1")));
    assert!(!repeats_title(Some("  "), "  ", None));
    assert!(!repeats_title(Some(""), "", None));
    assert!(!repeats_title(None, "Station", None));
    // The value is compared with the title passed in, never the label.
    let facts = tree(json!([{"c": "Facts", "k": [
        {"c": "Fact", "p": {"label": "Station", "value": "Kept"}},
        {"c": "Fact", "p": {"label": "Name", "value": " Station"}},
        {"c": "Fact", "p": {"label": "App", "value": "Station", "detail": "com.example.station"}},
    ]}]));
    let shown = |title| {
        let page = Page {
            title,
            media: &[],
            shell: &|_| None,
        };
        copied(&project(&facts, &page).unwrap().blocks[0].parts)
    };
    assert_eq!(
        shown(Some("Station")),
        "Station: Kept\nApp: Station · com.example.station"
    );
    let all = "Station: Kept\nName:  Station\nApp: Station · com.example.station";
    assert_eq!(shown(None), all);
    assert_eq!(shown(Some("   ")), all);
    assert_eq!(shown(Some("station")), all);
}

#[test]
fn a_block_left_empty_takes_no_room_and_a_page_of_nothing_says_so() {
    let empty = json!({"c": "Facts", "k": [
        {"c": "Fact", "p": {"label": "Name", "value": "Station"}},
        {"c": "Fact", "p": {"label": "Note", "value": ""}},
    ]});
    let nested = json!({"c": "Card", "k": [{"c": "Facts", "k": [
        {"c": "Fact", "p": {"label": "Tags", "value": []}},
    ]}]});
    let blocks = tree(json!([empty, nested]));
    let page = Page {
        title: Some("Station"),
        media: &[],
        shell: &|_| None,
    };
    let lowered = project(&blocks, &page).unwrap();
    assert_eq!(
        lowered.blocks,
        [
            PageBlock {
                path: vec![0],
                parts: Vec::new(),
            },
            PageBlock {
                path: vec![1, 0],
                parts: Vec::new(),
            },
        ]
    );
    assert!(lowered.nothing);
    assert_eq!(lowered.copy_text(&blocks, &[], 0), None);
    assert_eq!(lowered.speech(&blocks, &[], 0), [NO_DETAILS]);
    assert!(lowered.controls.is_empty());
    assert_eq!(lowered.pictures(), PagePictures::default());

    // Beside a block that shows, the empty one adds no entry of its own.
    let blocks = tree(json!([empty, {"c": "Hint", "p": {"text": "Nothing came back."}}]));
    let lowered = project(&blocks, &page).unwrap();
    assert!(!lowered.nothing);
    assert_eq!(
        lowered.copy_text(&blocks, &[], 0).as_deref(),
        Some("Nothing came back.")
    );
    assert_eq!(lowered.speech(&blocks, &[], 0), ["Nothing came back."]);
}

#[test]
fn zero_is_a_value_and_absent_is_left_out() {
    let caption = |props: Value| copied(&parts_of(json!({"c": "Output", "p": props}))[..1]);
    assert_eq!(
        caption(json!({"streams": [], "lines": 0, "bytes": 0, "exitCode": 0})),
        "Output · 0 lines · 0 bytes · Exit 0"
    );
    assert_eq!(caption(json!({"streams": []})), "Output");
    assert_eq!(
        caption(json!({"streams": [], "bytes": 0})),
        "Output · 0 bytes"
    );
    assert_eq!(words::gap(Some(0), Some(0)), None);
    assert_eq!(words::gap(Some(0), None), None);
    assert_eq!(words::gap(None, Some(0)), None);
    assert_eq!(words::gap(None, None).as_deref(), Some("Output omitted"));
    assert_eq!(
        words::gap(Some(0), Some(34)).as_deref(),
        Some("0 lines · 34 bytes omitted")
    );
    assert_eq!(
        words::match_count(Some(0), None).as_deref(),
        Some("0 matches shown")
    );
    assert_eq!(
        words::match_count(Some(0), Some(0)).as_deref(),
        Some("0 of 0 matches shown")
    );
    assert_eq!(words::match_count(None, None), None);
    assert_eq!(
        words::lines_label(0, 1, Some(0)).as_deref(),
        Some("Line 0 of 0")
    );
}

#[test]
fn output_words_follow_the_native_caption() {
    let parts = parts_of(json!({"c": "Output", "p": {
        "streams": [
            {"name": "err", "start": "warning: unused import\n"},
            {"name": "out", "start": "running 210 tests\n", "end": "test result: ok\n",
             "omittedLines": 190, "omittedBytes": 18204},
        ],
        "lines": 194, "bytes": 540, "exitCode": 0,
    }}));
    let streams = "running 210 tests\n190 lines · 18204 bytes omitted\ntest result: ok\n\
                   Standard error\nwarning: unused import\n";
    assert_eq!(
        parts[0],
        PagePart::Native(Part::Caption {
            label: "Output".into(),
            facts: vec!["194 lines".into(), "540 bytes".into(), "Exit 0".into()],
            copies: Some(streams.into()),
        })
    );
    let PagePart::Output {
        streams: held,
        running,
    } = &parts[1]
    else {
        panic!("{parts:?}")
    };
    assert!(!running);
    assert_eq!(
        held.iter().map(|stream| stream.error).collect::<Vec<_>>(),
        [false, true],
        "stdout comes before stderr"
    );
    assert_eq!(parts[1].copy_text(), streams);
    assert_eq!(parts[1].speak(), streams);

    let parts = parts_of(json!({"c": "Output", "p": {
        "streams": [{"name": "out", "start": "x", "end": "y", "omittedLines": 1, "omittedBytes": 1}],
        "lines": 1, "bytes": 1, "exitCode": -1, "running": true,
    }}));
    assert_eq!(
        parts[0].copy_text(),
        "Output · 1 line · 1 byte · Exit -1 · Running"
    );
    assert!(matches!(&parts[1], PagePart::Output { running: true, .. }));
    assert_eq!(parts[1].copy_text(), "x\n1 line · 1 byte omitted\ny");

    for streams in [
        json!([]),
        json!([{"name": "out", "start": ""}, {"name": "err", "start": ""}]),
    ] {
        let parts = parts_of(json!({"c": "Output", "p": {"streams": streams, "exitCode": 1}}));
        assert_eq!(
            parts,
            [
                PagePart::Native(Part::Caption {
                    label: "Output".into(),
                    facts: vec!["Exit 1".into()],
                    copies: None,
                }),
                PagePart::Native(Part::Hint {
                    text: NO_OUTPUT.into(),
                    style: HintStyle::Quiet,
                }),
            ]
        );
    }
}

#[test]
fn a_reported_gap_stays_between_its_start_and_end() {
    let stream = |extra: Value| {
        let mut stream = json!({"name": "out", "start": "head\n"});
        stream
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let parts = parts_of(json!({"c": "Output", "p": {"streams": [stream]}}));
        let PagePart::Output { streams, .. } = &parts[1] else {
            panic!("{parts:?}")
        };
        (streams[0].clone(), parts[1].copy_text())
    };
    let (held, copy) = stream(json!({"end": "tail\n", "omittedLines": 2, "omittedBytes": 34}));
    assert_eq!(held.gap.as_deref(), Some("2 lines · 34 bytes omitted"));
    assert_eq!(copy, "head\n2 lines · 34 bytes omitted\ntail\n");
    assert_eq!(
        stream(json!({"end": "tail\n", "omittedLines": 2}))
            .0
            .gap
            .as_deref(),
        Some("2 lines omitted")
    );
    assert_eq!(
        stream(json!({"end": "tail\n", "omittedBytes": 1}))
            .0
            .gap
            .as_deref(),
        Some("1 byte omitted")
    );
    let (held, copy) = stream(json!({"end": "tail\n"}));
    assert_eq!(held.gap.as_deref(), Some("Output omitted"));
    assert_eq!(copy, "head\nOutput omitted\ntail\n");
    // An explicit zero gap joins nothing: start and end stay separate.
    let (held, copy) = stream(json!({"end": "tail", "omittedLines": 0, "omittedBytes": 0}));
    assert_eq!((held.gap, held.end.as_deref()), (None, Some("tail")));
    assert_eq!(copy, "head\ntail");
    // Without an end the start is the whole stream; counts can't name a gap.
    let (held, copy) = stream(json!({"omittedLines": 2}));
    assert_eq!((held.gap, held.end), (None, None));
    assert_eq!(copy, "head\n");
}

#[test]
fn states_rows_parties_and_destinations_keep_the_app_s_own_marks() {
    let state = |kind: &str, delivery: bool| match &parts_of(
        json!({"c": "State", "p": {"kind": kind, "text": "Done", "delivery": delivery}}),
    )[0]
    {
        PagePart::Native(Part::State {
            kind,
            words,
            beside: None,
        }) if words == "Done" => *kind,
        other => panic!("{other:?}"),
    };
    assert_eq!(state("running", false), StateKind::Running);
    assert_eq!(
        state("ended", false),
        StateKind::Ended(CompletionMark::Check)
    );
    assert_eq!(
        state("ended", true),
        StateKind::Ended(CompletionMark::Package)
    );
    assert_eq!(
        state("accepted", true),
        StateKind::Accepted(CompletionMark::Package)
    );
    assert_eq!(state("failed", false), StateKind::Failed);
    assert_eq!(state("info", false), StateKind::Info);
    // A kind the app doesn't know is information, with no mark.
    assert_eq!(state("paused", false), StateKind::Info);

    let ask = || Destination::Ask("ask_0123abcd".into());
    assert_eq!(Destination::of("ask_0123abcd"), Some(ask()));
    assert_eq!(
        Destination::of("art_0123abcd"),
        Some(Destination::Artifact("art_0123abcd".into()))
    );
    assert_eq!(
        Destination::of("wi_0123abcd"),
        Some(Destination::Work("wi_0123abcd".into()))
    );
    assert_eq!(
        Destination::of("peer:agent_b2"),
        Some(Destination::Peer("agent_b2".into()))
    );
    assert_eq!(
        Destination::of("shell:bg_7f3a"),
        Some(Destination::Shell("bg_7f3a".into()))
    );
    for id in [
        "memory:42",
        "wi_12ab",
        "peer:bob",
        "peer:agent_",
        "shell:",
        "shell:a b",
        "https://example.com",
        "/tmp/notes.md",
        "",
    ] {
        assert_eq!(Destination::of(id), None, "{id}");
    }
    assert_eq!(Destination::Peer("agent_b2".into()).id(), "peer:agent_b2");
    assert_eq!(Destination::Shell("bg_7f3a".into()).id(), "shell:bg_7f3a");
    // Only an ask, an artifact or a work item has an opener in the app; an
    // agent's thread or a shell keeps its words and is no control.
    let page = lowered(json!([{"c": "Rows", "p": {"rows": [
        {"label": "The work", "open": "wi_0123abcd"},
        {"label": "The other Fonso", "open": "peer:agent_b2"},
        {"label": "The shell", "open": "shell:bg_7f3a"},
    ]}}]));
    assert_eq!(
        page.controls,
        [(
            vec![0],
            Control::Open(Destination::Work("wi_0123abcd".into()))
        )]
    );
    assert!(!Destination::Peer("agent_b2".into()).openable());
    assert!(!Destination::Shell("bg_7f3a".into()).openable());
    assert!(Destination::Artifact("art_0123abcd".into()).openable());

    let parts = parts_of(json!({"c": "Rows", "p": {"rows": [
        {"label": "Write the notes", "state": {"kind": "accepted", "text": "Approved"}},
        {"label": "Check the sends", "detail": "Two left", "open": "ask_0123abcd",
         "state": {"kind": "waiting", "text": "Odd"}},
        {"label": "A memory", "open": "memory:42"},
    ]}}));
    let PagePart::Rows(rows) = &parts[0] else {
        panic!("{parts:?}")
    };
    assert_eq!(rows[0].row.state, Some((Tone::Success, "Approved".into())));
    assert_eq!(rows[1].row.state, Some((Tone::Muted, "Odd".into())));
    assert_eq!(
        rows.iter().map(|row| row.open.clone()).collect::<Vec<_>>(),
        [None, Some(ask()), None]
    );
    assert_eq!(
        parts[0].copy_text(),
        "Write the notes · Approved\nCheck the sends · Two left · Odd\nA memory"
    );
    // Rows that open nothing are the dialog's own list.
    assert!(matches!(
        parts_of(json!({"c": "Rows", "p": {"rows": [{"label": "A memory", "open": "memory:42"}]}}))
            .as_slice(),
        [PagePart::Native(Part::Rows(rows))] if rows[0].label == "A memory"
    ));

    let parts = parts_of(
        json!({"c": "Parties", "p": {"from": "agent_a1", "room": "Release", "note": "Delivered"}}),
    );
    assert_eq!(
        parts,
        [PagePart::Parties {
            from: "agent_a1".into(),
            to: Vec::new(),
            room: Some("Release".into()),
            note: Some("Delivered".into()),
        }]
    );
    assert_eq!(parts[0].copy_text(), "agent_a1\nRoom: Release\nDelivered");
    let parts = parts_of(
        json!({"c": "Parties", "p": {"from": "agent_a1", "to": ["agent_b2", "agent_c3"]}}),
    );
    assert_eq!(parts[0].copy_text(), "agent_a1 to agent_b2, agent_c3");
}

#[test]
fn match_spans_count_bytes_and_change_marks_count_characters() {
    let parts = parts_of(
        json!({"c": "Matches", "p": {"groups": [{"title": "src/send.rs", "lines": [
            {"n": 12, "text": "café: send(sent).await;", "how": "words",
             "spans": [{"start": 7, "end": 11}, {"start": 20, "end": 99}, {"start": 9, "end": 8}, "7"]},
            {"text": "café", "spans": [{"start": 3, "end": 4}, {"start": 0, "end": 5}]},
            {"text": "café held", "how": "meaning", "spans": [{"start": 0, "end": 5}]},
        ]}]}}),
    );
    let PagePart::Matches { groups, .. } = &parts[0] else {
        panic!("{parts:?}")
    };
    let lines = &groups[0].lines;
    assert_eq!(lines[0].spans, [span(7, 11)]);
    assert_eq!(&lines[0].text[7..11], "send");
    // "é" takes two bytes: a span ending inside it is dropped.
    assert_eq!(lines[1].spans, [span(0, 5)]);
    // A line found by meaning alone marks nothing.
    assert!(lines[2].spans.is_empty());

    let hunks = json!([{"oldStart": 1, "newStart": 1, "lines": [
        {"kind": "add", "text": "café.await", "marks": [{"start": 4, "end": 10}]},
    ]}]);
    let parts = parts_of(
        json!({"c": "FileChanges", "p": {"files": [{"path": "src/café.rs", "hunks": hunks}]}}),
    );
    let PagePart::FileChanges(files) = &parts[0] else {
        panic!("{parts:?}")
    };
    let hunk = &files[0].hunks[0].hunk;
    let DiffLine::Added { text, .. } = &hunk.hunk.lines[0] else {
        panic!("{hunk:?}")
    };
    assert_eq!(hunk.marks[&0], [span(5, 11)]);
    assert_eq!(&text[5..11], ".await");
    // The page's Diff reads its hunks with the same reader.
    let TreeValue::List(values) = prop_value(&hunks) else {
        panic!()
    };
    assert_eq!(read_hunk(&values[0]).as_ref(), Some(hunk));
}

#[test]
fn moved_new_deleted_and_edited_files_keep_their_paths_without_a_made_up_hunk() {
    let parts = parts_of(json!({"c": "FileChanges", "p": {"files": [
        {"change": "move", "from": "src/send_old.rs", "path": "src/sending.rs", "hunks": []},
        {"change": "move", "path": "src/moved.rs", "hunks": []},
        {"change": "new", "path": "docs/held.md", "hunks": []},
        {"change": "delete", "path": "docs/old.md", "hunks": []},
        {"change": "edit", "path": "src/send.rs", "hunks": []},
        {"path": "src/plain.rs", "hunks": []},
        {"path": "src/lines.rs", "hunks": [{"lines": [{"kind": "context", "text": " x"}]}]},
    ]}}));
    let PagePart::FileChanges(files) = &parts[0] else {
        panic!("{parts:?}")
    };
    assert_eq!(
        files.iter().map(FileChange::head).collect::<Vec<_>>(),
        [
            Some("Moved from src/send_old.rs".into()),
            Some("Moved file".into()),
            Some("New file".into()),
            Some("Deleted file".into()),
            Some("Edited file".into()),
            Some("Edited file".into()),
            None,
        ]
    );
    assert!(files[..6].iter().all(|file| file.hunks.is_empty()));
    assert_eq!(
        files[0].change,
        ChangeKind::Move(Some("src/send_old.rs".into()))
    );
    assert_eq!(
        parts[0].copy_text(),
        "src/sending.rs\nMoved from src/send_old.rs\nsrc/moved.rs\nMoved file\ndocs/held.md\nNew file\n\
         docs/old.md\nDeleted file\nsrc/send.rs\nEdited file\nsrc/plain.rs\nEdited file\nsrc/lines.rs\n   x"
    );
}

#[test]
fn a_match_group_can_mix_numbered_and_unnumbered_lines() {
    let parts = parts_of(
        json!({"c": "Matches", "p": {"shown": 1, "total": 4, "groups": [
            {"title": "src/send.rs", "lines": [{"n": 12, "text": "send(sent)"}, {"text": "  held"}]},
            {"title": "A memory", "subtitle": "Saved Tuesday", "open": "memory:42", "lines": [{"text": "Sends wait."}]},
            {"title": "The ask", "open": "ask_0123abcd", "lines": []},
        ]}}),
    );
    let PagePart::Matches { groups, count } = &parts[0] else {
        panic!("{parts:?}")
    };
    assert_eq!(
        groups[0]
            .lines
            .iter()
            .map(|line| line.number)
            .collect::<Vec<_>>(),
        [Some(12), None]
    );
    assert_eq!(groups[1].subtitle.as_deref(), Some("Saved Tuesday"));
    assert_eq!(groups[1].open, None);
    assert_eq!(
        groups[2].open,
        Some(Destination::Ask("ask_0123abcd".into()))
    );
    assert_eq!(count.as_deref(), Some("1 of 4 matches shown"));
    assert_eq!(
        parts[0].copy_text(),
        "src/send.rs\n12 send(sent)\n  held\nA memory · Saved Tuesday\nSends wait.\nThe ask\n1 of 4 matches shown"
    );
    assert_eq!(
        words::match_count(Some(1), None).as_deref(),
        Some("1 match shown")
    );
    assert_eq!(
        words::match_count(None, Some(4)).as_deref(),
        Some("4 matches found")
    );
    assert_eq!(
        words::match_count(Some(1), Some(1)).as_deref(),
        Some("1 of 1 match shown")
    );
}

#[test]
fn only_a_supplied_hunk_start_is_ever_shown() {
    let hunk = |starts: Value| {
        let mut hunk = json!({"lines": [
            {"kind": "context", "text": "same"},
            {"kind": "delete", "text": "old"},
            {"kind": "add", "text": "new"},
        ]});
        hunk.as_object_mut()
            .unwrap()
            .extend(starts.as_object().unwrap().clone());
        let parts = parts_of(
            json!({"c": "FileChanges", "p": {"files": [{"path": "a.rs", "hunks": [hunk.clone()]}]}}),
        );
        let PagePart::FileChanges(files) = &parts[0] else {
            panic!("{parts:?}")
        };
        let read = files[0].hunks[0].clone();
        let numbers: Vec<_> = (0..3).map(|index| read.numbers(index)).collect();
        // The page's Diff numbers a hunk only when both starts are given.
        let legacy = read_hunk(&prop_value(&hunk)).unwrap();
        (numbers, read, legacy)
    };
    let (numbers, read, legacy) = hunk(json!({"oldStart": 10, "newStart": 20}));
    assert_eq!(
        numbers,
        [(Some(10), Some(20)), (Some(11), None), (None, Some(21))]
    );
    assert_eq!((read.old_start, read.new_start), (Some(10), Some(20)));
    assert!(legacy.numbered);

    let (numbers, read, legacy) = hunk(json!({"newStart": 5}));
    assert_eq!(numbers, [(None, Some(5)), (None, None), (None, Some(6))]);
    assert_eq!((read.old_start, read.new_start), (None, Some(5)));
    assert!(!legacy.numbered);
    assert_eq!(
        (legacy.hunk.old_start, legacy.hunk.new_start),
        (1, 5),
        "the missing side is laid out from 1 but never shown"
    );

    let (numbers, _, legacy) = hunk(json!({"oldStart": 7}));
    assert_eq!(numbers, [(Some(7), None), (Some(8), None), (None, None)]);
    assert!(!legacy.numbered);

    let (numbers, read, legacy) = hunk(json!({}));
    assert_eq!(numbers, [(None, None); 3]);
    assert_eq!((read.old_start, read.new_start), (None, None));
    assert!(!legacy.numbered);

    let (numbers, _, legacy) = hunk(json!({"oldStart": 1, "newStart": 1}));
    assert_eq!(
        numbers,
        [(Some(1), Some(1)), (Some(2), None), (None, Some(2))]
    );
    assert!(legacy.numbered);
}

#[test]
fn file_lines_copy_the_text_exactly_and_number_only_real_lines() {
    let parts = parts_of(
        json!({"c": "FileLines", "p": {"path": "src/send.rs", "start": 40, "text": "  indented\n\nlast \n", "total": 65}}),
    );
    assert_eq!(
        parts,
        [PagePart::Lines(NumberedLines {
            path: "src/send.rs".into(),
            label: Some("Lines 40–42 of 65".into()),
            rows: vec![
                (40, "  indented".into()),
                (41, String::new()),
                (42, "last ".into())
            ],
            copies: "  indented\n\nlast \n".into(),
        })]
    );
    assert_eq!(parts[0].copy_text(), "  indented\n\nlast \n");
    let label = |props: Value| match &parts_of(json!({"c": "FileLines", "p": props}))[0] {
        PagePart::Lines(lines) => (lines.label.clone(), lines.rows.len()),
        other => panic!("{other:?}"),
    };
    assert_eq!(
        label(json!({"start": 40, "text": "one"})),
        (Some("Line 40".into()), 1)
    );
    assert_eq!(
        label(json!({"start": 40, "text": "one\n", "total": 65})),
        (Some("Line 40 of 65".into()), 1)
    );
    assert_eq!(
        label(json!({"start": 40, "text": "", "total": 65})),
        (None, 0)
    );

    let parts = parts_of(
        json!({"c": "SparseLines", "p": {"path": "src/send.rs", "lines": [
            {"n": 12, "text": "fn send()"}, {"n": 88, "text": "  fn hold()"},
        ]}}),
    );
    assert_eq!(
        parts,
        [PagePart::Lines(NumberedLines {
            path: "src/send.rs".into(),
            label: None,
            rows: vec![(12, "fn send()".into()), (88, "  fn hold()".into())],
            copies: "12: fn send()\n88:   fn hold()".into(),
        })]
    );
}

#[test]
fn a_long_fold_starts_folded_whatever_its_format_and_copies_whole() {
    let long = "word ".repeat(200);
    let parts = parts_of(json!({"c": "Fold", "p": {"text": long, "markdown": true}}));
    assert!(matches!(
        &parts[0],
        PagePart::Native(Part::Words { text, fold: Some(fold) })
            if text == &long && fold.caption() == "1,000 characters"
    ));
    let parts = parts_of(json!({"c": "Fold", "p": {"text": long}}));
    assert!(matches!(&parts[0], PagePart::Text { fold: Some(_), .. }));
    assert_eq!(parts[0].copy_text(), long);
    assert_eq!(
        parts_of(json!({"c": "Fold", "p": {"text": "short"}})),
        [PagePart::Text {
            text: "short".into(),
            fold: None,
        }]
    );
    let page = lowered(json!([
        {"c": "Fold", "p": {"text": long, "markdown": true}},
        {"c": "Fold", "p": {"text": long}},
        {"c": "Fold", "p": {"text": "short"}},
    ]));
    assert_eq!(
        page.controls,
        [(vec![0], Control::ShowAll), (vec![1], Control::ShowAll)]
    );
}

#[test]
fn a_hint_is_quiet() {
    assert_eq!(
        parts_of(json!({"c": "Hint", "p": {"text": "No pictures came back."}})),
        [PagePart::Native(Part::Hint {
            text: "No pictures came back.".into(),
            style: HintStyle::Quiet,
        })]
    );
}

#[test]
fn an_unknown_component_rejects_the_page() {
    assert_eq!(
        why(json!([{"c": "Hint", "p": {"text": "a"}}, {"c": "Mystery"}])),
        Why::UnknownComponent("Mystery".into())
    );
    assert_eq!(
        why(json!([{"c": "Card", "k": [{"c": "AppPage", "p": {"id": "ask_0123abcd"}}]}])),
        Why::UnknownComponent("AppPage".into())
    );
}

#[test]
fn a_fact_outside_facts_rejects_the_page() {
    let fact = json!({"c": "Fact", "p": {"label": "App", "value": "Finder"}});
    assert_eq!(why(json!([fact])), Why::FactOutsideFacts);
    assert_eq!(
        why(json!([{"c": "Card", "k": [fact]}])),
        Why::FactOutsideFacts
    );
    assert_eq!(
        why(json!([{"c": "Facts", "k": [fact, {"c": "Hint", "p": {"text": "a"}}]}])),
        Why::UnexpectedChild("Hint".into())
    );
}

#[test]
fn a_hunk_that_is_not_a_record_of_lines_rejects_the_page() {
    for hunk in [
        json!("a hunk"),
        json!({"oldStart": 1}),
        json!({"lines": "a"}),
    ] {
        assert_eq!(
            why(json!([{"c": "FileChanges", "p": {"files": [{"path": "a.rs", "hunks": [hunk]}]}}])),
            Why::BadHunk
        );
    }
}

#[test]
fn a_change_outside_its_values_or_an_earlier_path_without_a_move_rejects_the_page() {
    let file = |file: Value| why(json!([{"c": "FileChanges", "p": {"files": [file]}}]));
    assert_eq!(
        file(json!({"path": "a.rs", "change": "rename", "hunks": []})),
        Why::BadChange
    );
    for change in [json!("edit"), json!("new"), json!("delete"), Value::Null] {
        assert_eq!(
            file(json!({"path": "a.rs", "change": change, "from": "b.rs", "hunks": []})),
            Why::FromWithoutMove
        );
    }
}

#[test]
fn a_negative_or_fractional_line_number_rejects_the_page() {
    let lines = |start: Value| why(json!([{"c": "FileLines", "p": {"start": start, "text": "a"}}]));
    assert_eq!(lines(json!(-1)), Why::BadNumber("start"));
    assert_eq!(lines(json!({"number": "1.5"})), Why::BadNumber("start"));
    assert_eq!(
        why(json!([{"c": "SparseLines", "p": {"lines": [{"n": -3, "text": "a"}]}}])),
        Why::BadNumber("n")
    );
    for (key, number) in [("oldStart", json!(-1)), ("newStart", json!(2.5))] {
        assert_eq!(
            why(
                json!([{"c": "FileChanges", "p": {"files": [{"path": "a.rs", "hunks": [{key: number, "lines": []}]}]}}])
            ),
            Why::BadNumber(key)
        );
    }
    assert_eq!(
        why(
            json!([{"c": "Matches", "p": {"groups": [{"title": "a", "lines": [{"n": 1.5, "text": "a"}]}]}}])
        ),
        Why::BadNumber("n")
    );
    assert_eq!(
        why(json!([{"c": "Output", "p": {"streams": [], "lines": -1}}])),
        Why::BadNumber("lines")
    );
    assert_eq!(
        why(json!([{"c": "Output", "p": {"streams": [], "exitCode": 1.5}}])),
        Why::BadNumber("exitCode")
    );
}

#[test]
fn an_output_stream_must_be_out_or_err_and_appear_once() {
    let output = |streams: Value| why(json!([{"c": "Output", "p": {"streams": streams}}]));
    assert_eq!(
        output(json!([{"name": "log", "start": "a"}])),
        Why::BadStream
    );
    for name in ["out", "err"] {
        assert_eq!(
            output(json!([{"name": name, "start": "a"}, {"name": name, "start": "b"}])),
            Why::DuplicateStream
        );
    }
}

#[test]
fn a_ready_slot_s_newer_blocks_are_lowered_once_at_their_paths() {
    let slot = |children: Value| json!({"c": "Slot", "p": {"width": "fill"}, "k": children});
    let hint = json!({"c": "Hint", "p": {"text": "Ready"}});
    let facts =
        json!({"c": "Facts", "k": [{"c": "Fact", "p": {"label": "App", "value": "Finder"}}]});
    let paths = |page: &PageParts| {
        page.blocks
            .iter()
            .map(|block| block.path.clone())
            .collect::<Vec<_>>()
    };
    // One directly in a Slot, one in a Card inside a Slot inside a Card.
    let ready = tree(json!([
        slot(json!([hint])),
        {"c": "Card", "k": [slot(json!([{"c": "Card", "k": [facts]}]))]},
    ]));
    let page = project(&ready, &Page::detached()).unwrap();
    assert_eq!(paths(&page), [vec![0, 0], vec![1, 0, 0, 0]]);
    assert_eq!(
        page.copy_text(&ready, &[], 0).as_deref(),
        Some("Ready\nApp: Finder")
    );
    assert_eq!(page.speech(&ready, &[], 0), ["Ready", "App: Finder"]);

    // A waiting Slot holds no content yet and says so, as it always has.
    let waiting = tree(json!([slot(json!([])), hint]));
    let page = project(&waiting, &Page::detached()).unwrap();
    assert_eq!(paths(&page), [vec![1]]);
    let slots = [crate::wire::tool_display::Slot {
        path: vec![0],
        state: crate::wire::tool_display::SlotState::Loading,
    }];
    assert_eq!(page.speech(&waiting, &slots, 0), ["loading", "Ready"]);

    // A Fact stands only directly in Facts, in a Slot as anywhere else.
    assert_eq!(
        why(json!([slot(
            json!([{"c": "Fact", "p": {"label": "App", "value": "Finder"}}])
        )])),
        Why::FactOutsideFacts
    );

    // A sibling Slot, older content in a Slot and a block in a Card are kept.
    let page = lowered(json!([
        slot(json!([{"c": "ToolText", "p": {"text": "kept"}}])),
        hint,
        {"c": "Card", "k": [hint]},
    ]));
    assert_eq!(paths(&page), [vec![1], vec![2, 0]]);
}

#[test]
fn a_property_of_the_wrong_type_rejects_the_page() {
    assert_eq!(why(json!([{"c": "Hint", "p": {}}])), Why::Missing("text"));
    assert_eq!(
        why(json!([{"c": "State", "p": {"kind": "ended", "text": 3}}])),
        Why::Invalid("text")
    );
    assert_eq!(
        why(
            json!([{"c": "Facts", "k": [{"c": "Fact", "p": {"label": "A", "value": {"x": "y"}}}]}])
        ),
        Why::Invalid("value")
    );
    assert_eq!(
        why(json!([{"c": "Facts", "k": [{"c": "Fact", "p": {"label": "A", "value": ["a", 1]}}]}])),
        Why::Invalid("value")
    );
    assert_eq!(
        why(
            json!([{"c": "Facts", "k": [{"c": "Fact", "p": {"label": "A", "value": 1, "unit": "tokens"}}]}])
        ),
        Why::Invalid("unit")
    );
    assert_eq!(
        why(
            json!([{"c": "Matches", "p": {"groups": [{"title": "a", "lines": [{"text": "a", "how": "guess"}]}]}}])
        ),
        Why::Invalid("how")
    );
    assert_eq!(
        why(json!([{"c": "Hint", "p": {"text": "a"}, "k": ["b"]}])),
        Why::UnexpectedChild("Hint".into())
    );
}

#[test]
fn only_the_documented_degradations_keep_a_page() {
    // An entry that isn't a line is skipped, and a line of an unknown kind
    // is plain.
    let lines =
        json!(["not a line", {"kind": "add", "text": "a"}, {"kind": "note", "text": " plain"}]);
    let parts = parts_of(
        json!({"c": "FileChanges", "p": {"files": [{"path": "a.rs", "hunks": [{"lines": lines}]}]}}),
    );
    let PagePart::FileChanges(files) = &parts[0] else {
        panic!("{parts:?}")
    };
    let hunk = &files[0].hunks[0].hunk;
    assert_eq!(hunk.hunk.lines.len(), 1);
    assert_eq!(hunk.plain[0].text, " plain");
    assert_eq!(parts[0].copy_text(), "a.rs\n+a\n plain");
    assert!(complete(&tree(
        json!([{"c": "Diff", "p": {"hunks": [{"lines": lines}]}}])
    )));
    // Unknown state kinds and dropped spans are covered above; each keeps
    // the rest of the page.
    assert!(complete(&tree(json!([
        {"c": "State", "p": {"kind": "paused", "text": "Held"}},
        {"c": "Rows", "p": {"rows": [{"label": "a", "state": {"kind": "odd", "text": "b"}}]}},
        {"c": "Matches", "p": {"groups": [{"title": "a", "lines": [{"text": "a", "spans": [{"start": 5, "end": 1}]}]}]}},
    ]))));
}

#[test]
fn a_header_and_diff_alone_copy_the_title_and_changed_lines_once() {
    let tree = tree(json!([
        {"c": "CardHeader", "p": {"title": "before.txt", "subtitle": "One change"}},
        {"c": "Diff", "p": {"path": "before.txt", "hunks": [{"lines": [
            {"kind": "delete", "text": "old synthetic line"},
            {"kind": "add", "text": " new synthetic line "},
        ]}]}},
    ]));
    assert!(!has_new_parts(&tree));
    assert_eq!(
        crate::panes::call_dialog::page::copy_text(&tree, &[], 0).as_deref(),
        Some("before.txt\nOne change\n-old synthetic line\n+ new synthetic line ")
    );
}

#[test]
fn a_mixed_page_copies_and_says_every_block_once_in_order() {
    let tree = tree(json!([
        {"c": "Diff", "p": {"hunks": [{"oldStart": 3, "newStart": 3, "lines": [
            {"kind": "context", "text": "  same"},
            {"kind": "delete", "text": "old"},
            {"kind": "add", "text": " new "},
        ]}]}},
        {"c": "CardHeader", "p": {"title": "Release notes", "subtitle": "docs/notes.md"}},
        {"c": "Card", "k": [
            {"c": "ToolText", "p": {"text": "Checked"}},
            {"c": "Facts", "k": [{"c": "Fact", "p": {"label": "App", "value": "Finder"}}]},
        ]},
        {"para": ["See ", {"c": "OpenItem", "p": {"id": "ask_0123abcd", "label": "the ask"}}, " first."]},
        {"c": "FileContent", "p": {"path": "notes.txt", "text": "  exact\n\npayload \n"}},
    ]));
    assert!(has_new_parts(&tree));
    let page = project(&tree, &Page::detached()).unwrap();
    assert!(!page.nothing);
    assert_eq!(
        page.copy_text(&tree, &[], 0).as_deref(),
        Some(
            "    same\n-old\n+ new \nRelease notes\ndocs/notes.md\nChecked\nApp: Finder\n\
             See the ask first.\n  exact\n\npayload \n"
        )
    );
    assert_eq!(
        page.speech(&tree, &[], 0),
        [
            "    same\n-old\n+ new ",
            "Release notes",
            "docs/notes.md",
            "Checked",
            "App: Finder",
            "See the ask first.",
            "File, 3 lines",
        ]
    );
    assert_eq!(
        page.controls,
        [(
            vec![3, 1],
            Control::Open(Destination::Ask("ask_0123abcd".into()))
        )]
    );
}

#[test]
fn only_the_branch_shown_counts_in_a_shell_s_fallback() {
    let media = [png('a'), png('b')];
    let tree = tree(json!([
        {"c": "ShellOutput", "k": [
            {"c": "Hint", "p": {"text": "Waiting for output."}},
            {"c": "Picture", "p": {"media": sha('a')}},
            {"c": "Rows", "p": {"rows": [{"label": "Open the ask", "open": "ask_0123abcd"}]}},
        ]},
        {"c": "Picture", "p": {"media": sha('b')}},
    ]));
    let read = |shell: &dyn Fn(ShellOutput<'_>) -> Option<String>| {
        project(
            &tree,
            &Page {
                title: None,
                media: &media,
                shell,
            },
        )
        .unwrap()
    };
    let picture = "Picture · PNG · 2 × 1";

    let fallback = read(&|_| None);
    assert_eq!(fallback.pictures().reads, [sha('a'), sha('b')]);
    assert_eq!(
        fallback.controls,
        [(
            vec![0, 2],
            Control::Open(Destination::Ask("ask_0123abcd".into()))
        )]
    );
    assert_eq!(
        fallback.copy_text(&tree, &[], 0),
        Some(format!(
            "Waiting for output.\n{picture}\nOpen the ask\n{picture}"
        ))
    );
    assert_eq!(
        fallback.speech(&tree, &[], 0),
        ["Waiting for output.", picture, "Open the ask", picture]
    );

    let live = read(&|_| Some("live output\n".into()));
    assert_eq!(live.pictures().reads, [sha('b'), sha('a')]);
    assert!(live.controls.is_empty());
    assert_eq!(
        live.blocks
            .iter()
            .map(|block| block.path.clone())
            .collect::<Vec<_>>(),
        [vec![1]]
    );
    assert_eq!(live.live, [(vec![0], "live output\n".to_string())]);
    assert_eq!(
        live.copy_text(&tree, &[], 0),
        Some(format!("live output\n\n{picture}"))
    );
    assert_eq!(
        live.speech(&tree, &[], 0),
        ["Picture", "live output\n", picture]
    );

    // Whether the page can be drawn never depends on the shell: content
    // the live output replaces is still checked.
    let broken = self::tree(json!([{"c": "ShellOutput", "k": [{"c": "Mystery"}]}]));
    let page = Page {
        title: None,
        media: &media,
        shell: &|_| Some("live".into()),
    };
    assert_eq!(
        project(&broken, &page).unwrap_err().why,
        Why::UnknownComponent("Mystery".into())
    );
}

#[test]
fn a_picture_shows_only_one_the_call_returned_by_its_exact_digest() {
    let mut text = png('c');
    text.mime = Some("text/plain".into());
    let media = [png('a'), text];
    let tree = tree(json!([
        {"c": "Picture", "p": {"media": sha('a')}},
        {"c": "Picture", "p": {"media": "img_1"}},
        {"c": "Picture", "p": {"media": sha('a').to_uppercase()}},
        {"c": "Picture", "p": {"media": sha('c')}},
        {"c": "Picture", "p": {"media": sha('d')}},
    ]));
    let page = project(
        &tree,
        &Page {
            title: None,
            media: &media,
            shell: &|_| None,
        },
    )
    .unwrap();
    assert_eq!(
        page.blocks[0].parts,
        [PagePart::Native(Part::Picture(StoredFile {
            name: "Picture".into(),
            detail: Some("PNG · 2 × 1".into()),
            bytes: None,
            sha256: Some(sha('a')),
            width: Some(2),
            height: Some(1),
        }))]
    );
    for block in &page.blocks[1..] {
        assert_eq!(
            block.parts,
            [PagePart::Native(Part::Hint {
                text: PICTURE_UNAVAILABLE.into(),
                style: HintStyle::Quiet,
            })]
        );
    }
    assert_eq!(page.pictures().reads, [sha('a')]);
    // The painter says these while a picture is read and when it can't be.
    assert_eq!(PICTURE_LOADING, "Loading picture…");
    assert_eq!(PICTURE_UNAVAILABLE, "Picture unavailable.");
    // Another call's picture, or no call's, is never read.
    assert_eq!(
        lowered(json!([{"c": "Picture", "p": {"media": sha('a')}}])).pictures(),
        PagePictures::default()
    );
}

#[test]
fn a_page_reads_each_picture_once_and_at_most_eight() {
    let digits: Vec<char> = "0123456789".chars().collect();
    let media: Vec<_> = digits.iter().copied().map(png).collect();
    let mut blocks: Vec<_> = digits
        .iter()
        .map(|digit| json!({"c": "Picture", "p": {"media": sha(*digit)}}))
        .collect();
    blocks.push(json!({"c": "Picture", "p": {"media": sha('0')}}));
    let page = project(
        &tree(Value::Array(blocks)),
        &Page {
            title: None,
            media: &media,
            shell: &|_| None,
        },
    )
    .unwrap();
    let pictures = page.pictures();
    assert_eq!(
        pictures.reads,
        digits[..8]
            .iter()
            .map(|digit| sha(*digit))
            .collect::<Vec<_>>()
    );
    assert_eq!(pictures.drawn, [0, 1, 2, 3, 4, 5, 6, 7].map(|at| (at, 0)));
    assert_eq!(pictures.hidden, [(10, 0)]);
    assert_eq!(pictures.not_shown, 2);
}

fn with_media(tree: &Tree, media: &[ToolFile]) -> PageParts {
    project(
        tree,
        &Page {
            media,
            ..Page::detached()
        },
    )
    .unwrap()
}

#[test]
fn a_returned_picture_follows_page_content_when_there_is_no_output() {
    let tree = tree(json!([{"c": "CardHeader", "p": {"title": "Read a file"}}]));
    let page = with_media(&tree, &[png('a')]);
    assert_eq!(page.attachments_before, None);
    assert_eq!(page.pictures().attached, [0]);
    assert_eq!(page.pictures().reads, [sha('a')]);
    assert_eq!(page.speech(&tree, &[], 0), ["Read a file", "Picture"]);
    assert_eq!(
        page.copy_text(&tree, &[], 0).as_deref(),
        Some("Read a file")
    );
}

#[test]
fn a_picture_named_by_the_page_is_not_inserted_above_its_output() {
    let tree = tree(json!([
        {"c": "CodeBlock", "p": {"codeString": "Output"}},
        {"c": "Picture", "p": {"media": sha('a')}},
    ]));
    let page = with_media(&tree, &[png('a')]);
    assert!(page.attachments.is_empty());
    assert_eq!(page.pictures().drawn, [(0, 0)]);
    assert_eq!(page.blocks[0].path, [1]);
    assert_eq!(page.pictures().reads, [sha('a')]);
    assert_eq!(
        page.speech(&tree, &[], 0),
        ["Code, 1 line", "Picture · PNG · 2 × 1"]
    );
}

#[test]
fn two_returned_pictures_go_above_the_first_text_output_in_media_order() {
    let tree = tree(json!([{"c": "Card", "k": [
        {"c": "CardHeader", "p": {"title": "Read a file"}},
        {"c": "ToolText", "p": {"text": "2 × 1", "tone": "muted"}},
        {"c": "TextContent", "p": {"text": "Attachment received."}}
    ]}]));
    let mut first = png('b');
    first.name = Some("second.png".into());
    let mut second = png('a');
    second.name = Some("first.png".into());
    let page = with_media(&tree, &[first, second]);
    assert_eq!(page.attachments_before.as_deref(), Some([0, 2].as_slice()));
    assert_eq!(page.pictures().reads, [sha('b'), sha('a')]);
    assert_eq!(page.pictures().attached, [0, 1]);
    assert_eq!(
        page.speech(&tree, &[], 0),
        [
            "Read a file",
            "2 × 1",
            "second.png",
            "first.png",
            "Attachment received."
        ]
    );
    assert_eq!(
        page.copy_text(&tree, &[], 0).as_deref(),
        Some("Read a file\n2 × 1\nAttachment received.")
    );
}

#[test]
fn nine_returned_pictures_share_the_limit_with_a_named_one() {
    let tree = tree(json!([
        {"c": "TextContent", "p": {"text": "Attachment received."}},
        {"c": "Picture", "p": {"media": sha('8')}},
    ]));
    let media: Vec<_> = "01234567877".chars().map(png).collect();
    let page = with_media(&tree, &media);
    assert_eq!(page.attachments_before.as_deref(), Some([0].as_slice()));
    let pictures = page.pictures();
    assert_eq!(pictures.drawn, [(0, 0)]);
    assert_eq!(pictures.attached, [0, 1, 2, 3, 4, 5, 6]);
    assert_eq!(
        pictures.reads,
        "80123456".chars().map(sha).collect::<Vec<_>>()
    );
    assert_eq!(pictures.not_shown, 1);
}

#[test]
fn a_non_image_and_a_picture_without_a_digest_do_not_change_the_page() {
    let tree = tree(json!([{"c": "TextContent", "p": {"text": "Attachment received."}}]));
    let mut text = png('a');
    text.mime = Some("text/plain".into());
    let mut picture = png('b');
    picture.sha256 = None;
    assert!(!needs_projection(&tree, &[text.clone(), picture.clone()]));
    assert_eq!(with_media(&tree, &[text, picture]), with_media(&tree, &[]));
}

#[test]
fn a_page_with_a_newer_component_is_known_by_its_nodes() {
    assert!(!has_new_parts(&tree(
        json!([{"c": "ToolHeader", "p": {"title": "a"}}])
    )));
    assert!(has_new_parts(&tree(
        json!([{"c": "Card", "k": [{"c": "Hint", "p": {"text": "a"}}]}])
    )));
    // A newer component counts even when it shows nothing.
    assert!(has_new_parts(&tree(json!([{"c": "Facts", "k": []}]))));
}
