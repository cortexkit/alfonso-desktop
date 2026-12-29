use super::{
    Message, Tab, has_text, hit, letter, opened, reached, selected, top_of, window_with_message,
};
use crate::dialog::call::scenes::aft::{Sample, sample};
use crate::source_syntax::HIGHLIGHT_RUNS;
use serde_json::json;

pub(super) fn message(call: Sample) -> Message {
    serde_json::from_value(json!({
        "messageId":"weather-call", "ordinal":1, "role":"assistant", "parts":[{
            "type":"tool", "tool":call.tool, "status":call.status, "input":call.input,
            "content":call.answer, "startedAtMs":3000, "finishedAtMs":3100,
        }],
    }))
    .unwrap()
}

#[test]
fn a_chat_call_draws_the_aft_adapter_parts_on_view() {
    for (scene, expected) in [
        (
            "aft-bash-status",
            "Running · remote job 01234567-0123-0123-0123-012345678901 · queued on the runner (9 s, position 2)",
        ),
        ("aft-bash-watch", "Weather archive is ready."),
        ("aft-bash-kill", "Killed"),
        ("aft-bash-write", "Rain gauge selected."),
        ("aft-read", "Lines 136 to 262"),
        ("aft-read-folder", "observations/"),
        ("aft-read-picture", "The picture is not held here."),
        ("aft-grep", "20 matches across 4 files"),
        ("aft-search", "7 matches across 3 files"),
        (
            "aft-ast-search",
            "src/station.rs:14: struct Station { id: String }",
        ),
        ("aft-glob", "src/stations/wind_tests.rs"),
        ("aft-outline", "Outline · 4 symbols"),
        ("aft-zoom", "function record · lines 42 to 46"),
        (
            "aft-zoom-two-files",
            "station.rs · method record · lines 42 to 44",
        ),
        ("aft-zoom-one-file", "method record · lines 42 to 44"),
        (
            "aft-zoom-incomplete",
            "Symbol \"median_rainfall_for_pre_dawn_observations\" not found in src/observations/station.rs",
        ),
        ("aft-zoom-calls", "CALLS"),
        ("aft-callgraph", "Callers"),
        ("aft-inspect", "Checked"),
        ("aft-conflicts", "Folder"),
        ("aft-import", "Added the Wind import."),
        ("aft-safety", "Checkpoint"),
        ("aft-delete", "Paths"),
        ("aft-move", "From"),
    ] {
        let mut rt = window_with_message((1180., 800.), message(sample(scene).unwrap()));
        hit(&mut rt, "row-weather-call#k0:call");
        reached(&mut rt, |rt| {
            rt.elements()
                .into_iter()
                .any(|el| !el.exiting && el.text.as_deref().is_some_and(|text| text == expected))
        });
        assert!(
            top_of(&rt, expected).is_some(),
            "{scene} did not draw {expected}"
        );
        assert_eq!(selected(&rt), Tab::View, "{scene}");
    }
}

#[test]
fn another_providers_call_still_draws_the_plain_view() {
    let mut rt = window_with_message(
        (1180., 800.),
        message(Sample {
            tool: "mcp__weather__read",
            input: json!({"path":"station.txt"}),
            answer: Some("1: Weather station report.".into()),
            status: "completed",
        }),
    );
    hit(&mut rt, "row-weather-call#k0:call");
    reached(&mut rt, |rt| {
        top_of(rt, "1: Weather station report.").is_some()
    });
    assert_eq!(selected(&rt), Tab::View);
    assert!(top_of(&rt, "Lines 1 to 1").is_none());
}

fn read_sample(answer: String) -> Message {
    message(Sample {
        tool: "read",
        input: json!({"path":"station.rs"}),
        answer: Some(answer),
        status: "completed",
    })
}

#[test]
fn call_highlights_a_2000_line_read_once_through_scroll_and_tab_changes() {
    let answer = (1..=2000).map(|n| format!("{n}: let n = {n};\n")).collect();
    let mut rt = window_with_message((1100., 800.), read_sample(answer));
    let before = HIGHLIGHT_RUNS.get();
    hit(&mut rt, "row-weather-call#k0:call");
    reached(&mut rt, |rt| has_text(rt, "let n = 1;"));
    assert!(!has_text(&rt, "let n = 2000;"));
    let scroller = format!("call-scroll-{:?}-View", opened(&rt).call);
    rt.update(|_, tx| tx.scroll_to_instant(scroller.clone(), 0., 1_000_000.));
    reached(&mut rt, |rt| has_text(rt, "let n = 2000;"));
    assert!(!has_text(&rt, "let n = 1;"));
    letter(&mut rt, "2");
    assert_eq!(selected(&rt), Tab::Raw);
    letter(&mut rt, "1");
    assert_eq!(selected(&rt), Tab::View);
    rt.update(|_, tx| tx.scroll_to_instant(scroller, 0., 0.));
    reached(&mut rt, |rt| has_text(rt, "let n = 1;"));
    assert_eq!(
        HIGHLIGHT_RUNS.get() - before,
        1,
        "file highlighting must not run while building visible rows"
    );
}

#[test]
fn call_copies_the_selected_coloured_source_without_line_numbers() {
    let mut rt = window_with_message(
        (1100., 800.),
        read_sample("1: let café = \"fog\";\n2: // quiet".into()),
    );
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s))
    });
    hit(&mut rt, "row-weather-call#k0:call");
    reached(&mut rt, |rt| has_text(rt, "let café = \"fog\";"));
    let node = rt
        .elements()
        .into_iter()
        .find(|el| el.text.as_deref() == Some("let café = \"fog\";"))
        .unwrap();
    rt.update(|_, tx| tx.select_text(node.path, 4..17));
    letter(&mut rt, "c");
    assert_eq!(
        clipboard.content().unwrap().text(),
        "café = \"fog\"",
        "copy must use the selection's original bytes instead of the numbered view"
    );
}
