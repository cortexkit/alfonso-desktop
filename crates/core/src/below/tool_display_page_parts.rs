//! Tests of `crate::wire::tool_display::page_parts` that need a page: its words, rows or controls.

use super::tool_display::tree_json;
use crate::panes::call_dialog::page;
use crate::panes::call_view::CompletionMark;
use crate::panes::call_view::HintStyle;
use crate::panes::call_view::Part;
use crate::panes::call_view::Row;
use crate::panes::call_view::StateKind;
use crate::panes::call_view::TableRow;
use crate::panes::call_view::Tone;
use crate::panes::call_view::page as lowered;
use crate::panes::call_view::page::ChangeKind;
use crate::panes::call_view::page::FoundLine;
use crate::panes::call_view::page::MatchGroup;
use crate::panes::call_view::page::NumberedLines;
use crate::panes::call_view::page::OutputStream;
use crate::panes::call_view::page::Page;
use crate::panes::call_view::page::PagePart;
use crate::panes::call_view::page::PageParts;
use crate::wire::tool_display::*;
use crate::wire::transcript::Key;
use occipital_lang as lang;
use occipital_registry::canon::canonicalize;
use occipital_registry::digest::sha256_digest;
use serde_json::Value;
use serde_json::json;

fn sample(name: &str) -> Vec<u8> {
    std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/phone-reader-tool-display-v12")
            .join(format!("{name}.json")),
    )
    .unwrap()
}

fn value(name: &str) -> Value {
    serde_json::from_slice(&sample(name)).unwrap()
}

fn key() -> Key {
    ("opencode2".into(), "ses_head".into())
}

fn calls() -> Vec<Call> {
    crate::wire::transcript::page_messages(&sample("01-page-with-call-keys"))
        .iter()
        .flat_map(|m| m.parts.iter().filter_map(Call::of))
        .collect()
}

fn state() -> ToolDisplay {
    let mut state = ToolDisplay::default();
    let pins = calls().into_iter().map(|call| call.pin).collect();
    let request = Read::Views(pins, Default::default());
    assert!(state.landed(&request, Ok(sample("02-views"))).is_empty());
    state
}

fn digest() -> String {
    value("04-template.request")["params"]["digest"]
        .as_str()
        .unwrap()
        .into()
}

fn call() -> Call {
    calls().into_iter().find(|c| c.key == "ck_ls").unwrap()
}

/// The Facts of the more-parts vector as pinned at v25: one fact.
const V25_FACTS: &str = "App: Finder · com.apple.finder";

/// The same vector at v26 adds a list, a yes or no, a size in bytes, a
/// count and an empty value, which is left out.
const V26_FACTS: &str =
    "App: Finder · com.apple.finder\nFlows: nightly, weekly\nHeld: Yes\nSize: 2 KiB\nCalls: 3";

/// A half-open byte range, as a part's marks hold them.
fn span(start: usize, end: usize) -> std::ops::Range<usize> {
    start..end
}

fn source(vector: &Value) -> String {
    use base64::Engine;
    String::from_utf8(
        base64::engine::general_purpose::STANDARD
            .decode(vector["request"]["src"].as_str().unwrap())
            .unwrap(),
    )
    .unwrap()
}

/// A vector's template evaluated on its own input and view, and the tree
/// Occipital recorded for it.
fn evaluated(bytes: &[u8]) -> (lang::Tree, Value) {
    let vector: Value = serde_json::from_slice(bytes).unwrap();
    let context: Value =
        serde_json::from_str(vector["request"]["ctx_json"].as_str().unwrap()).unwrap();
    let tool = &context["context"]["tool"];
    let mut template = template(&sample("04-template"), &digest()).unwrap();
    template.source = source(&vector);
    template.profile = serde_json::from_value(context["context"]["profile"].clone()).unwrap();
    let tree = evaluate(
        &template,
        tool["input"]["value"].clone(),
        tool["view"]["value"].clone(),
        serde_json::from_value(tool["truncated_fields"].clone()).unwrap(),
        0,
        "UTC",
    )
    .unwrap();
    let expected: Value = serde_json::from_str(vector["response"].as_str().unwrap()).unwrap();
    (tree, expected["tree"].clone())
}

/// The dialog's reads for a call whose provider page is the vector's
/// template, with the vector's input and detail.
fn opened(bytes: &[u8]) -> (ToolDisplay, Call) {
    let vector: Value = serde_json::from_slice(bytes).unwrap();
    let context: Value =
        serde_json::from_str(vector["request"]["ctx_json"].as_str().unwrap()).unwrap();
    let tool = &context["context"]["tool"];
    let mut state = state();
    let mut document = value("04-template")["result"]["template"].clone();
    document["profile"] = json!("tool_page");
    document["source"] = json!(source(&vector));
    let digest = sha256_digest(&canonicalize(&serde_json::to_vec(&document).unwrap()).unwrap());
    let PinView::View(view) = state.views.get_mut(&call().pin).unwrap() else {
        panic!("the call's pin has a view")
    };
    view.page = Some(digest.clone());
    assert!(
        state
            .landed(
                &Read::Template(digest),
                Ok(serde_json::to_vec(&json!({"result": {"template": document}})).unwrap())
            )
            .is_empty()
    );
    let mut call = call();
    call.input = serde_json::from_value(tool["input"]["value"].clone()).unwrap();
    call.truncated_fields = Vec::new();
    let detail = json!({"result": {"detail": tool["view"]["value"]["detail"]}});
    state.landed(
        &Read::Detail(key(), call.key.clone()),
        Ok(serde_json::to_vec(&detail).unwrap()),
    );
    (state, call)
}

pub(super) fn check(name: &str, tree: &lang::Tree) {
    match name {
        "template-call-page-parts" => parts(tree),
        "template-call-page-more-parts" => more_parts(tree, V25_FACTS),
        other => panic!("no parts expected for {other}"),
    }
}

fn projected(tree: &lang::Tree) -> PageParts {
    let page = lowered::project(tree, &Page::detached()).unwrap();
    assert_eq!(
        page.blocks
            .iter()
            .map(|block| block.path.clone())
            .collect::<Vec<_>>(),
        (0..tree.blocks.len())
            .map(|at| vec![at])
            .collect::<Vec<_>>(),
        "every block is lowered, in reading order"
    );
    assert!(!page.nothing);
    page
}

fn fact(name: &str, text: &str) -> TableRow {
    TableRow {
        name: name.into(),
        text: text.into(),
        code: None,
    }
}

fn parts(tree: &lang::Tree) {
    let page = projected(tree);
    let streams = "running 210 tests\n190 lines · 18204 bytes omitted\ntest result: ok\n\
                   Standard error\nwarning: unused import\n";
    let expected = [
        vec![PagePart::Native(Part::state(
            StateKind::Ended(CompletionMark::Check),
            "Finished",
            None,
        ))],
        vec![PagePart::Native(Part::Table {
            rows: vec![
                fact("Folder", "crates/occipital-module"),
                fact("Exit code", "0"),
                fact("Tags", "slow, network"),
            ],
            refusal: None,
        })],
        vec![
            PagePart::Native(Part::Caption {
                label: "Output".into(),
                facts: vec!["194 lines".into(), "Exit 0".into()],
                copies: Some(streams.into()),
            }),
            PagePart::Output {
                streams: vec![
                    OutputStream {
                        error: false,
                        start: "running 210 tests\n".into(),
                        gap: Some("190 lines · 18204 bytes omitted".into()),
                        end: Some("test result: ok\n".into()),
                    },
                    OutputStream {
                        error: true,
                        start: "warning: unused import\n".into(),
                        gap: None,
                        end: None,
                    },
                ],
                running: false,
            },
        ],
        vec![PagePart::Matches {
            groups: vec![
                MatchGroup {
                    title: "src/send.rs".into(),
                    subtitle: None,
                    open: None,
                    lines: vec![FoundLine {
                        number: Some(12),
                        text: "café: send(sent).await;".into(),
                        spans: vec![span(7, 11)],
                        cut: false,
                    }],
                },
                // memory:42 is not an id the app can open: the group keeps
                // its words and offers nothing.
                MatchGroup {
                    title: "A memory".into(),
                    subtitle: None,
                    open: None,
                    lines: vec![FoundLine {
                        number: None,
                        text: "Sends are held while the runner restarts.".into(),
                        spans: Vec::new(),
                        cut: false,
                    }],
                },
            ],
            count: Some("1 of 4 matches shown".into()),
        }],
        vec![PagePart::Native(Part::Hint {
            text: "No pictures came back.".into(),
            style: HintStyle::Quiet,
        })],
    ];
    assert_eq!(
        page.blocks
            .iter()
            .map(|block| block.parts.clone())
            .collect::<Vec<_>>(),
        expected
    );
    assert!(page.controls.is_empty());
    assert_eq!(
        page.copy_text(tree, &[], 0).as_deref(),
        Some(
            "Finished\nFolder: crates/occipital-module\nExit code: 0\nTags: slow, network\n\
             Output · 194 lines · Exit 0\nrunning 210 tests\n190 lines · 18204 bytes omitted\n\
             test result: ok\nStandard error\nwarning: unused import\n\nsrc/send.rs\n\
             12 café: send(sent).await;\nA memory\nSends are held while the runner restarts.\n\
             1 of 4 matches shown\nNo pictures came back."
        )
    );
}

fn more_parts(tree: &lang::Tree, facts: &str) {
    let page = projected(tree);
    let parts: Vec<_> = page.blocks.iter().map(|block| &block.parts[..]).collect();

    let [PagePart::FileChanges(files)] = parts[0] else {
        panic!("{:?}", parts[0])
    };
    assert_eq!(
        files
            .iter()
            .map(|file| (file.path.as_str(), file.change.clone(), file.hunks.len()))
            .collect::<Vec<_>>(),
        [
            ("src/send.rs", ChangeKind::Edit, 1),
            ("docs/held.md", ChangeKind::New, 1),
            (
                "src/sending.rs",
                ChangeKind::Move(Some("src/send_old.rs".into())),
                0
            ),
        ]
    );
    let edit = &files[0].hunks[0];
    assert_eq!((edit.old_start, edit.new_start), (Some(12), Some(12)));
    assert_eq!(
        (0..2).map(|at| edit.numbers(at)).collect::<Vec<_>>(),
        [(Some(12), None), (None, Some(12))]
    );
    assert_eq!(edit.hunk.marks[&1], [span(10, 16)]);
    let new = &files[1].hunks[0];
    assert_eq!((new.old_start, new.new_start), (None, Some(1)));
    assert_eq!(new.numbers(0), (None, Some(1)));
    assert_eq!(
        files.iter().map(|file| file.head()).collect::<Vec<_>>(),
        [
            None,
            Some("New file".into()),
            Some("Moved from src/send_old.rs".into())
        ]
    );

    assert_eq!(
        parts[1],
        [PagePart::Lines(NumberedLines {
            path: "src/send.rs".into(),
            label: Some("Lines 40–42 of 212".into()),
            rows: vec![
                (40, "fn send(sent: Message) {".into()),
                (41, "    queue.push(sent);".into()),
                (42, "}".into()),
            ],
            copies: "fn send(sent: Message) {\n    queue.push(sent);\n}\n".into(),
        })]
    );
    assert_eq!(
        parts[2],
        [PagePart::Lines(NumberedLines {
            path: "src/send.rs".into(),
            label: None,
            rows: vec![
                (12, "fn send(sent: Message)".into()),
                (88, "fn hold(sent: Message)".into()),
            ],
            copies: "12: fn send(sent: Message)\n88: fn hold(sent: Message)".into(),
        })]
    );
    // "img_1" names no picture the call returned, so nothing is read.
    assert_eq!(
        parts[3],
        [PagePart::Native(Part::Hint {
            text: lowered::PICTURE_UNAVAILABLE.into(),
            style: HintStyle::Quiet,
        })]
    );
    assert_eq!(page.pictures(), lowered::PagePictures::default());
    assert_eq!(
        parts[4],
        [PagePart::Native(Part::words(
            "Check **every** held message, then restart the runner."
        ))]
    );
    // "wi_12ab" is shorter than a work item id the app opens, so the rows
    // are the dialog's own list, with nothing to open.
    assert_eq!(
        parts[5],
        [PagePart::Native(Part::Rows(vec![
            Row {
                label: "Write the release notes".into(),
                detail: None,
                state: Some((Tone::Muted, "Done".into())),
            },
            Row {
                label: "Check the held sends".into(),
                detail: Some("Two left".into()),
                state: Some((Tone::Muted, "Working".into())),
            },
        ]))]
    );
    assert_eq!(
        parts[6],
        [PagePart::Parties {
            from: "agent_a1".into(),
            to: vec!["agent_b2".into()],
            room: None,
            note: Some("Delivered".into()),
        }]
    );
    assert!(matches!(
        parts[7],
        [PagePart::Native(Part::Table { refusal: None, .. })]
    ));
    assert_eq!(parts[7][0].copy_text(), facts);
    assert!(page.controls.is_empty());
    assert_eq!(
        page.copy_text(tree, &[], 0),
        Some(format!(
            "src/send.rs\n-send(sent);\n+send(sent).await;\ndocs/held.md\nNew file\n+# Held messages\n\
             src/sending.rs\nMoved from src/send_old.rs\n\
             fn send(sent: Message) {{\n    queue.push(sent);\n}}\n\n\
             12: fn send(sent: Message)\n88: fn hold(sent: Message)\n\
             Picture unavailable.\nCheck **every** held message, then restart the runner.\n\
             Write the release notes · Done\nCheck the held sends · Two left · Working\n\
             agent_a1 to agent_b2\nDelivered\n{facts}"
        ))
    );
}

#[test]
fn a_page_with_newer_parts_is_evaluated_lowered_and_drawn() {
    for (name, bytes) in [
        (
            "v25 parts",
            &fixture_bytes!("occipital-template-rows-v25/template-call-page-parts.json")[..],
        ),
        (
            "v25 more parts",
            &fixture_bytes!("occipital-template-rows-v25/template-call-page-more-parts.json")[..],
        ),
        (
            "v26 more parts",
            &fixture_bytes!("occipital-template-rows-v26/template-call-page-more-parts.json")[..],
        ),
    ] {
        let (state, call) = opened(bytes);
        let Display::Rich { tree, .. } = state.page(&key(), &call, None, 0, "UTC") else {
            panic!("{name}: the page evaluates")
        };
        assert_eq!(tree_json(&tree), evaluated(bytes).1, "{name}");
        assert!(page::has_new_parts(&tree), "{name}");
        assert!(lowered::complete(&tree), "{name}");
        assert!(
            page::evaluated(&state, &key(), &call, None, 0, "UTC").is_some(),
            "{name}: the dialog draws a provider page whose newer parts all lower"
        );
    }
}

#[test]
fn a_ready_page_slot_keeps_the_hint_that_the_evaluator_serves() {
    let mut document = template(&sample("04-template"), &digest()).unwrap();
    document.profile = lang::Profile::ToolPage;
    document.source =
        "<Slot width=\"fill\" needs={view.record}>\n<Hint text=\"Ready\" />\n</Slot>\n".into();
    let render = |view| evaluate(&document, json!({}), view, vec![], 0, "UTC").unwrap();
    let waiting = render(json!({}));
    assert!(lowered::complete(&waiting));
    let ready = render(json!({"record": {"done": true}}));
    let page = lowered::project(&ready, &Page::detached())
        .expect("the ready page slot must still be representable");
    assert_eq!(page.blocks[0].path, [0, 0]);
    assert_eq!(page.speech(&ready, &[], 0), ["Ready"]);
    assert_eq!(page.copy_text(&ready, &[], 0).as_deref(), Some("Ready"));
}

#[test]
fn the_later_facts_vector_is_pinned_and_words_every_kind_of_fact() {
    let bytes = fixture_bytes!("occipital-template-rows-v26/template-call-page-more-parts.json");
    assert_eq!(sha256_digest(bytes), format!("sha256:{V26_SHA256}"));
    let (tree, expected) = evaluated(bytes);
    assert_eq!(tree_json(&tree), expected);
    more_parts(&tree, V26_FACTS);
}

const V26_SHA256: &str = "ca542a2baef2c59b0d101327ee4159e78d099974f545c2b384d21a983d40f801";
