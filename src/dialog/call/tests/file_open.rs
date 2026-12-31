use super::super::scenes::{self, file_open as sample};
use super::*;
use alfonso_core::{
    history::Document,
    panes::call_dialog::page::{DisplayText, Tree, TreeNode, TreeValue},
};

const HEAD: &str = "call-view-3-file-0-open";
const FIRST_LINE: &str = "call-view-3-file-0-line-0";
const FOUND_LINE: &str = "call-view-3-file-0-line-1";

fn search(bytes: Option<Vec<u8>>) -> Runtime<App> {
    let mut rt = window_of((1440., 900.));
    rt.update(move |s, _| {
        sample::search(s);
        // Spelled as the app does it, with the system's own separator.
        let below: std::path::PathBuf = sample::RAW.split('/').collect();
        let path = std::path::Path::new(sample::ROOT).join(below);
        let path = path.to_str().unwrap();
        if let Some(bytes) = bytes {
            crate::panes::document::scenes::sample_call_file(s, path, bytes);
        } else {
            crate::panes::document::scenes::sample_call_file_missing(s, path);
        }
    });
    reached(&mut rt, |rt| rect_of(rt, HEAD).is_some());
    rt
}

#[test]
fn call_file_open_finds_the_original_moved_and_missing_lines() {
    for (at, named, changed) in [
        (Some(555), 555, false),
        (Some(605), 605, false),
        (None, 555, true),
    ] {
        let mut rt = search(Some(sample::source(at).into_bytes()));
        hit(&mut rt, FOUND_LINE);
        reached(&mut rt, |rt| {
            rect_of(rt, &format!("source-line-{named}")).is_some()
        });
        assert_eq!(
            rect_of(&rt, "document-call-line-changed").is_some(),
            changed
        );
        assert!(matches!(
            rt.state.documents.reads.as_slice(),
            [Document::File {
                line: Some(555),
                from: None,
                ..
            }]
        ));
        press(&mut rt, Key::Escape);
        reached(&mut rt, |rt| rect_of(rt, FOUND_LINE).is_some());
    }
}

#[test]
fn call_file_open_uses_the_viewers_missing_file_answer() {
    let mut rt = search(None);
    hit(&mut rt, HEAD);
    let (words, _) =
        alfonso_core::panes::document::file_failure(alfonso_core::wire::files::Failure::Missing);
    reached(&mut rt, |rt| has_text(rt, &words));
}

#[test]
fn call_file_open_keeps_a_selection_drag_but_opens_on_a_click() {
    let mut rt = search(Some(sample::source(Some(555)).into_bytes()));
    let [x, y, _, h] = rect_of(&rt, FIRST_LINE).unwrap();
    let [_, y2, _, h2] = rect_of(&rt, FOUND_LINE).unwrap();
    let a = (x + 73., y + h / 2.);
    let b = (x + 220., y2 + h2 / 2.);
    rt.pointer_move(a.0, a.1);
    rt.pointer_down(a.0, a.1);
    rt.frame(0.);
    rt.pointer_move(b.0, b.1);
    rt.frame(0.);
    rt.pointer_up(b.0, b.1);
    settle(&mut rt, 3);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::Call(_))
    ));
    rt.update(|_, tx| {
        let selection = tx
            .text_selection()
            .expect("drag across two lines selects text");
        assert!(
            selection.text().contains("\npub fn") || selection.text().contains("\n555"),
            "{}",
            selection.text()
        );
    });
    hit(&mut rt, FOUND_LINE);
    reached(&mut rt, |rt| rect_of(rt, "source-line-555").is_some());
}

#[test]
fn call_file_open_shows_a_line_arrow_without_moving_the_text_or_rows() {
    let mut rt = search(Some(sample::source(Some(555)).into_bytes()));
    let arrow = format!("{FOUND_LINE}-arrow");
    let bounds = |rt: &Runtime<App>| {
        [
            rect_of(rt, FIRST_LINE).unwrap(),
            rect_of(rt, FOUND_LINE).unwrap(),
            rect_of(rt, "call-view-3-file-0-line-2").unwrap(),
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.text.as_deref() == Some(sample::LINE))
                .expect("the source line is drawn")
                .rect,
        ]
    };
    assert!(rect_of(&rt, &arrow).is_none());
    let before = bounds(&rt);
    let [x, y, w, h] = before[1];
    rt.pointer_move(x + w / 2., y + h / 2.);
    reached(&mut rt, |rt| rect_of(rt, &arrow).is_some());
    assert_eq!(bounds(&rt), before);
    let [left, _, width, _] = rect_of(&rt, &arrow).unwrap();
    assert!(
        (left + width - x - w).abs() < 1.,
        "the arrow ends at the row's right edge"
    );
    rt.pointer_move(1., 1.);
    reached(&mut rt, |rt| rect_of(rt, &arrow).is_none());
    for _ in 0..24 {
        if focus(&rt).as_deref() == Some(HEAD) {
            break;
        }
        press(&mut rt, Key::Tab);
    }
    assert_eq!(focus(&rt).as_deref(), Some(HEAD));
    press(&mut rt, Key::Down);
    reached(&mut rt, |rt| rect_of(rt, &arrow).is_some());
    assert_eq!(bounds(&rt), before);
}

#[test]
fn call_file_open_takes_tab_arrows_return_and_restores_scroll() {
    let mut rt = search(Some(sample::source(Some(555)).into_bytes()));
    for _ in 0..24 {
        if focus(&rt).as_deref() == Some(HEAD) {
            break;
        }
        press(&mut rt, Key::Tab);
    }
    assert_eq!(focus(&rt).as_deref(), Some(HEAD));
    press(&mut rt, Key::Down);
    assert!(rt.elements().iter().any(
        |e| e.focused && e.label.as_deref() == Some("Open claude_code_persona.rs at line 555")
    ));
    press_return(&mut rt, false);
    reached(&mut rt, |rt| rect_of(rt, "source-line-555").is_some());
    press(&mut rt, Key::Escape);
    reached(&mut rt, |rt| rect_of(rt, HEAD).is_some());

    // A long call needs an actual restored offset, not just the same page.
    rt.update(|s, _| {
        let window = s.windows.first_id();
        let opened = active_mut(s, window).unwrap();
        let view = opened.scene_view.as_mut().unwrap();
        for at in 0..64 {
            view.parts.insert(
                0,
                call_view::Part::Caption {
                    label: format!("Section {at}"),
                    facts: Vec::new(),
                    copies: None,
                },
            );
        }
    });
    settle(&mut rt, 3);
    let row = "call-view-67-file-0-line-1";
    rt.update(|_, tx| tx.scroll_key_to(row, 100.));
    reached(&mut rt, |rt| {
        rect_of(rt, row).is_some() && opened(rt).view_scroll.get() > 0.
    });
    let before = opened(&rt).view_scroll.get();
    hit(&mut rt, row);
    reached(&mut rt, |rt| rect_of(rt, "source-line-555").is_some());
    press(&mut rt, Key::Escape);
    reached(&mut rt, |rt| rect_of(rt, row).is_some());
    assert!((opened(&rt).view_scroll.get() - before).abs() < 1.);
}

#[test]
fn call_file_open_keeps_other_computers_and_unsafe_paths_plain() {
    for (path, computer) in [
        (sample::RAW, "elsewhere"),
        ("../outside.rs", sample::HERE),
        ("..", sample::HERE),
        ("//server/share/file.rs", sample::HERE),
        ("https://example.com/file.rs", sample::HERE),
    ] {
        let mut rt = window_of((1440., 900.));
        rt.update(move |s, _| {
            sample::search(s);
            sample::computer(s, computer);
            let window = s.windows.first_id();
            let opened = active_mut(s, window).unwrap();
            let call_view::Part::Matches(files) = &mut opened.scene_view.as_mut().unwrap().parts[3]
            else {
                panic!("the scene has matches")
            };
            files[0].path = path.into();
        });
        reached(&mut rt, |rt| has_text(rt, sample::LINE));
        assert!(rect_of(&rt, HEAD).is_none(), "{path} from {computer}");
        assert!(!rt.elements().iter().any(|e| {
            e.label
                .as_deref()
                .is_some_and(|label| label.starts_with("Open ") && label.contains("at line"))
        }));
    }
}

#[test]
fn call_file_open_distinguishes_two_groups_with_the_same_basename() {
    let mut rt = search(Some(sample::source(Some(555)).into_bytes()));
    rt.update(|s, _| {
        let window = s.windows.first_id();
        let opened = active_mut(s, window).unwrap();
        let call_view::Part::Matches(files) = &mut opened.scene_view.as_mut().unwrap().parts[3]
        else {
            panic!("the scene has matches")
        };
        let mut other = files[0].clone();
        other.path = "elsewhere/claude_code_persona.rs".into();
        other.lines.truncate(1);
        files.push(other);
    });
    let other = "call-view-3-file-1-open";
    reached(&mut rt, |rt| rect_of(rt, other).is_some());
    hit(&mut rt, other);
    reached(&mut rt, |rt| !rt.state.documents.reads.is_empty());
    let [
        Document::File {
            path,
            line: Some(506),
            ..
        },
    ] = rt.state.documents.reads.as_slice()
    else {
        panic!("the second group opens its first line")
    };
    assert!(std::path::Path::new(path).ends_with("elsewhere/claude_code_persona.rs"));
}

macro_rules! fixture {
    ($path:literal) => {
        serde_json::from_str::<Value>(include_str!(concat!("../../../../fixtures/", $path)))
            .unwrap()
    };
}

#[test]
fn call_file_open_replays_every_released_page_at_its_published_location() {
    type Open = (&'static str, &'static str, Option<u32>);
    let display = "src/display.rs";
    let change = ("Open sample.txt at line 1", "src/sample.txt", Some(1));
    let cases: [(_, &[Open]); 13] = [
        (
            fixture!("file-pages-v1-pretag/v0.83.0/search.json"),
            &[("Open display.rs at line 3", display, Some(3))],
        ),
        (
            fixture!("file-pages-v1-pretag/v0.83.0/grep.json"),
            &[("Open display.rs at line 1", display, Some(1))],
        ),
        (
            fixture!("file-pages-v1-pretag/v0.83.0/grep-three-files.json"),
            &[
                (
                    "Open cypress.txt at line 1",
                    "field-notes/cypress.txt",
                    Some(1),
                ),
                ("Open alder.txt at line 1", "field-notes/alder.txt", Some(1)),
                ("Open birch.txt at line 1", "field-notes/birch.txt", Some(1)),
            ],
        ),
        (
            fixture!("file-pages-v1-pretag/v0.83.0/grep-cut-detail.json"),
            &[("Open alder.txt at line 1", "flood-log/alder.txt", Some(1))],
        ),
        (
            fixture!("file-pages-v1-pretag/v0.83.0/outline.json"),
            &[("Open display.rs at line 1", display, Some(1))],
        ),
        (
            fixture!("file-pages-v1-pretag/v0.83.0/outline-folder.json"),
            &[
                ("Open display.rs", display, None),
                ("Open notes.txt", "src/notes.txt", None),
            ],
        ),
        (
            fixture!("file-pages-v1-pretag/v0.83.0/glob.json"),
            &[("Open display.rs", display, None)],
        ),
        (
            fixture!("file-pages-v1-pretag/v0.83.0/zoom.json"),
            &[
                ("Open display.rs", display, None),
                ("Open display.rs at line 3", display, Some(3)),
            ],
        ),
        (
            fixture!("file-pages-v1-pretag/v0.83.0/edit.json"),
            &[change],
        ),
        (
            fixture!("file-pages-v1-pretag/v0.83.0/apply_patch.json"),
            &[change],
        ),
        (
            fixture!("file-pages-v1-pretag/v0.83.0/write.json"),
            &[("Open new.txt at line 1", "src/new.txt", Some(1))],
        ),
        // The service could not name its computer; the neighboring read can.
        (fixture!("file-pages-v1-pretag/v0.83.0/read.json"), &[]),
        (
            fixture!("file-pages-v1-pretag/v0.83.0/read-outside-project.json"),
            &[(
                "Open field note # %:copy.txt at line 1",
                "/sample/shared/field note # %:copy.txt",
                Some(1),
            )],
        ),
    ];
    for (capture, expected) in cases {
        let tool = capture["tool"].as_str().unwrap().to_owned();
        let tree = evaluated_tree(&capture["page"]);
        let mut rt = replay_page(capture, tool.clone(), tree);
        // A Unix root is not absolute on Windows. Do not reinterpret it as
        // a path on whatever drive happens to be current.
        let expected = if cfg!(unix) { expected } else { &[] };
        let visible: Vec<_> = heads(&rt)
            .into_iter()
            .filter(|label| label.starts_with("Open ") && !label.starts_with("Open in"))
            .collect();
        assert_eq!(
            visible,
            expected
                .iter()
                .map(|(label, ..)| *label)
                .collect::<Vec<_>>(),
            "{tool}"
        );
        for &(label, path, line) in expected {
            let rect = rt
                .elements()
                .into_iter()
                .find(|e| e.focusable && e.label.as_deref() == Some(label))
                .unwrap()
                .rect;
            let before = rt.state.documents.reads.len();
            click(&mut rt, rect);
            reached(&mut rt, |rt| rt.state.documents.reads.len() > before);
            let expected_path = std::path::Path::new("/sample/marsh-survey").join(path);
            assert!(
                matches!(rt.state.documents.reads.last(), Some(Document::File { path, line: got, from: None, .. }) if std::path::Path::new(path) == expected_path && *got == line),
                "{tool} {label}: {:?}",
                rt.state.documents.reads
            );
            press(&mut rt, Key::Escape);
            reached(&mut rt, |rt| rect_of(rt, "call-dialog-body").is_some());
        }
    }
}

fn replay_page(capture: Value, tool: String, tree: Tree) -> Runtime<App> {
    let mut rt = window_of((1440., 900.));
    rt.update(move |s, _| {
        sample::computer(s, sample::HERE);
        let mut opened = scenes::built::make(
            &tool,
            &tool,
            capture["input"].clone(),
            capture["output"].as_str(),
            "completed",
        );
        sample::publications(&mut opened, capture["detail"].clone());
        let chat = opened.chat.as_ref().unwrap();
        opened.reads.display.land_entry(
            chat,
            "ck_file_page",
            (
                alfonso_core::wire::tool_display::Record {
                    record: Some(capture["record"].clone()),
                    completion: capture
                        .get("completion")
                        .filter(|value| !value.is_null())
                        .cloned(),
                    detail: true,
                },
                None,
            ),
        );
        opened.test_page = Some(tree);
        s.open_dialog(s.windows.first_id(), Dialog::Call(Box::new(opened)));
    });
    reached(&mut rt, |rt| rect_of(rt, "call-dialog-body").is_some());
    rt
}

#[test]
fn call_file_open_keeps_revision_and_non_file_rows_plain() {
    let read = fixture!(
        "file-pages-v1-pretag/v0.83.0/tool-views-check/tp2_read_0da9a959f3b60fb7c692d98564ebf8b4733370abdf713150f07b46afecca2cfe_1.json"
    );
    let outline = fixture!(
        "file-pages-v1-pretag/v0.83.0/tool-views-check/tp2_outline_264536293f3baca10d5e6b695baf9a29f71ea74b7e4241ceaed26e3b46e165cf_1.json"
    );
    for (export, tool, index, revision) in [
        (&read, "read", 16, false),
        (&read, "read", 22, false),
        (&read, "read", 14, true),
        (&outline, "outline", 3, false),
    ] {
        let mut capture = export["samples"][index].clone();
        capture["record"]["root"] = json!(sample::ROOT);
        capture["record"]["root_computer"] = json!(sample::HERE);
        if revision {
            capture["record"]["revision"] = json!("HEAD~1");
            capture["detail"] = json!({"path":"src/display.rs","isRevision":true});
        }
        let source = export["view"]["template"]["page"]["source"]
            .as_str()
            .unwrap();
        let tree = scenes::evaluate(
            source,
            capture["input"].clone(),
            json!({
                "record":capture["record"],"completion":capture["completion"],"detail":capture["detail"],
                "call":{"phase":"answered","isError":false,"output":capture["output"]},
            }),
        );
        let rt = replay_page(capture, tool.into(), tree);
        assert!(
            heads(&rt)
                .iter()
                .all(|label| !label.starts_with("Open ") || label.starts_with("Open in")),
            "{tool} reply {index}"
        );
        assert!(rt.state.documents.reads.is_empty());
    }
}

#[cfg(unix)]
#[test]
fn call_file_open_does_not_compare_cut_grep_lines_or_search_snippets() {
    for (tool, capture, line, should_warn) in [
        (
            "grep",
            fixture!("file-pages-v1-pretag/v0.83.0/grep.json"),
            1,
            true,
        ),
        (
            "grep",
            fixture!("file-pages-v1-pretag/v0.83.0/grep.json"),
            1,
            false,
        ),
        (
            "search",
            fixture!("file-pages-v1-pretag/v0.83.0/search.json"),
            3,
            false,
        ),
    ] {
        let mut capture = capture;
        if tool == "grep" && !should_warn {
            capture["page"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|value| value["component"] == "Matches")
                .unwrap()["props"]["groups"][0]["lines"][0]["cut"] = json!(true);
        }
        let tree = evaluated_tree(&capture["page"]);
        let mut rt = replay_page(capture, tool.into(), tree);
        rt.update(move |s, _| {
            let source = if line == 1 {
                format!("fn publish() {{}}{}\n", "x".repeat(600))
            } else {
                "actual line one\nactual line two\nactual line three\n".into()
            };
            crate::panes::document::scenes::sample_call_file(
                s,
                "/sample/marsh-survey/src/display.rs",
                source.into_bytes(),
            );
        });
        let label = format!("Open display.rs at line {line}");
        let head = rt
            .elements()
            .into_iter()
            .find(|e| e.focusable && e.label.as_deref() == Some(label.as_str()))
            .unwrap();
        click(&mut rt, head.rect);
        reached(&mut rt, |rt| {
            rect_of(rt, &format!("source-line-{line}")).is_some()
        });
        assert_eq!(
            rect_of(&rt, "document-call-line-changed").is_some(),
            should_warn,
            "{tool}"
        );
    }
}

#[test]
fn call_file_open_replays_todays_pages_in_the_current_project() {
    for (tool, capture, index, built, label) in [
        (
            "grep",
            fixture!("file-pages-v1-pretag/today/grep.json"),
            7,
            true,
            "Open display.rs at line 1",
        ),
        (
            "search",
            fixture!("file-pages-v1-pretag/today/search.json"),
            7,
            true,
            "Open display.rs at line 3",
        ),
        (
            "read",
            fixture!("file-pages-v1-pretag/today/read.json"),
            14,
            true,
            "Open display.rs at line 1",
        ),
        (
            "outline",
            fixture!("file-pages-v1-pretag/today/outline.json"),
            7,
            true,
            "Open display.rs at line 1",
        ),
        (
            "zoom",
            fixture!("file-pages-v1-pretag/today/zoom.json"),
            4,
            true,
            "Open display.rs at line 1",
        ),
        (
            "edit",
            fixture!("file-pages-v1-pretag/today/edit.json"),
            0,
            false,
            "Open main.rs at line 1",
        ),
        (
            "patch",
            fixture!("file-pages-v1-pretag/today/patch.json"),
            0,
            false,
            "Open a.rs at line 1",
        ),
        (
            "write",
            fixture!("file-pages-v1-pretag/today/write.json"),
            0,
            false,
            "Open a.rs at line 1",
        ),
    ] {
        let data = capture["samples"][index].clone();
        let page = (!built).then(|| {
            let source = capture["view"]["template"]["page"]["source"]
                .as_str()
                .unwrap();
            scenes::evaluate(
                source,
                data["input"].clone(),
                json!({
                    "record":data["record"],"completion":data["completion"],"detail":data["detail"],
                    "call":{"phase":"answered","isError":false},
                }),
            )
        });
        let message: Message = serde_json::from_value(json!({
            "messageId":"dialog-step","ordinal":7,"role":"assistant","parts":[{
                "type":"tool","tool":tool,"status":"completed","callKey":"ck_file_page",
                "input":data["input"],"content":data["output"],
            }],
        }))
        .unwrap();
        let mut rt = window_with_message((1440., 900.), message.clone());
        rt.update(|s, _| {
            let agent = crate::rail::order(&s.model, None)[0].id.clone();
            s.data.places.by_agent.insert(agent.clone(), alfonso_core::model::Place {
                agent_id: agent.clone(), status: "held_here".into(), holder_name: None, holder_box: None,
                archive_id: None, archived_on: None, archived_on_name: None, stale: false, moving: None,
            });
            s.data.residences.rows.get_mut(&agent).unwrap().project = Some(serde_json::from_value(json!({"id":"sample-files"})).unwrap());
            s.data.projects.registry = Some(serde_json::from_value(json!({
                "projects":[{"projectId":"sample-files","name":"File pages","roots":[sample::ROOT]}],
            })).unwrap());
        });
        record(
            &mut rt,
            "ck_file_page",
            json!({"record":data["record"],"completion":data["completion"],"detail":false}),
        );
        hit(&mut rt, FIRST);
        if reads(&rt)
            .iter()
            .any(|read| matches!(read, Recorded::Exact(..)))
        {
            land_whole(
                &mut rt,
                Ok(ExactMessage {
                    message,
                    unavailable: None,
                }),
            );
        }
        if let Some(tree) = page {
            rt.update(move |s, _| {
                let window = s.windows.first_id();
                let opened = active_mut(s, window).unwrap();
                let chat = opened.chat.clone().unwrap();
                let reply =
                    serde_json::to_vec(&json!({"result":{"detail":data["detail"]}})).unwrap();
                opened.reads.display.land_bytes(
                    &Read::Detail(chat.clone(), "ck_file_page".into()),
                    Ok(&reply),
                );
                opened.reads.display.land_entry(
                    &chat,
                    "ck_file_page",
                    (
                        alfonso_core::wire::tool_display::Record {
                            record: Some(data["record"].clone()),
                            completion: data.get("completion").cloned(),
                            detail: true,
                        },
                        None,
                    ),
                );
                opened.test_page = Some(tree);
            });
        }
        assert!(
            super::super::file_open::Scope::new(&rt.state, opened(&rt))
                .and_then(|scope| scope.path("src/known.rs"))
                .is_some(),
            "{tool}: the call should use the current local project"
        );
        let end = Instant::now() + Duration::from_secs(2);
        while !heads(&rt).iter().any(|got| got == label) {
            assert!(
                Instant::now() < end,
                "{tool}: expected {label}; heads = {:?}; view = {:?}",
                heads(&rt),
                opened(&rt).view(&rt.state)
            );
            settle(&mut rt, 1);
            std::thread::sleep(Duration::from_millis(3));
        }
    }
}

fn heads(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.focusable && e.role == "button")
        .filter_map(|e| e.label)
        .collect()
}

fn evaluated_tree(blocks: &Value) -> Tree {
    fn value(raw: &Value) -> TreeValue {
        match raw {
            Value::Null => TreeValue::Null,
            Value::Bool(flag) => TreeValue::Boolean(*flag),
            Value::String(words) => TreeValue::String(DisplayText::new(words)),
            Value::Number(number) => TreeValue::Number(
                alfonso_core::panes::call_dialog::page::Decimal::from_coefficient(
                    i128::from(number.as_i64().unwrap()) * 10_i128.pow(18),
                )
                .unwrap(),
            ),
            Value::Array(values) => TreeValue::List(values.iter().map(value).collect()),
            Value::Object(props) => TreeValue::Record(
                props
                    .iter()
                    .map(|(key, entry)| (DisplayText::new(key), value(entry)))
                    .collect(),
            ),
        }
    }
    Tree {
        blocks: blocks
            .as_array()
            .unwrap()
            .iter()
            .map(|item| {
                let TreeValue::Record(props) = value(&item["props"]) else {
                    panic!("component properties are an object")
                };
                TreeNode::Component {
                    name: DisplayText::new(item["component"].as_str().unwrap()),
                    props,
                    children: Vec::new(),
                    streaming: None,
                }
            })
            .collect(),
    }
}
