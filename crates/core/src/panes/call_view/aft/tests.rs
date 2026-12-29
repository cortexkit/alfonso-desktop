use serde_json::{Value, json};

use super::super::{Body, Call, Part, StateKind, Tone, View, choose};
use crate::{
    panes::call_dialog::{CallId, page::Tree, raw},
    wire::transcript,
};

mod readable;

const TASK: &str = "bash-0123456789abcdef";

fn call(tool: &str, input: Value, content: Option<&str>, state: &str) -> transcript::Part {
    serde_json::from_value(json!({
        "type": "tool", "tool": tool, "arguments": input, "content": content, "status": state,
        "startedAtMs": 2000, "finishedAtMs": (state != "running").then_some(5042),
    }))
    .unwrap()
}

fn selected(
    part: &transcript::Part,
    edit: impl FnOnce(&mut crate::panes::call_dialog::Raw),
) -> Body {
    let mut raw = raw(
        &CallId {
            message: "sample".into(),
            part: 0,
        },
        part,
        None,
    )
    .unwrap();
    edit(&mut raw);
    choose(
        &Call {
            zone: crate::clock::Zone::Local,
            part,
            author: None,
            raw: &raw,
            record: None,
            detail: None,
            now: 6000,
            reading_whole: false,
            runs: !crate::panes::call_dialog::has_ended(part),
            counted: false,
            page_reading: false,
            name_of: &|_| None,
        },
        || Some((Tree { blocks: Vec::new() }, Vec::new())),
    )
}

fn built(part: &transcript::Part) -> View {
    let Body::Built(view) = selected(part, |_| {}) else {
        panic!("Expected a tool-specific view")
    };
    assert!(view.head.is_some());
    assert!(view.action.is_none());
    super::super::tests::readable::check(part, &view);
    view
}

fn shows_request(view: &View, tool: &str, asked: &str) -> bool {
    view.copy_text().is_some_and(|copy| copy.contains(asked))
        || (tool == "aft_zoom" && view.head.as_ref().is_some_and(|head| head.title == asked))
}

fn output(view: &View) -> Option<&str> {
    view.parts.iter().find_map(|part| match part {
        Part::Output { text, .. } => Some(text.as_str()),
        _ => None,
    })
}

pub(in crate::panes::call_view) fn cases() -> [(&'static str, Value, &'static str); 18] {
    [
        ("bash_status", json!({"taskId":TASK}), TASK),
        ("bash_watch", json!({"taskId":TASK,"timeoutMs":4000}), TASK),
        ("bash_kill", json!({"taskId":TASK}), TASK),
        (
            "bash_write",
            json!({"taskId":TASK,"input":["Read station", {"key":"enter"}]}),
            "Read station",
        ),
        ("read", json!({"path":"src/station.rs"}), "src/station.rs"),
        ("grep", json!({"pattern":"weather","path":"src"}), "weather"),
        ("aft_search", json!({"pattern":"wind"}), "wind"),
        (
            "ast_grep_search",
            json!({"pattern":"struct $STATION { $$$ }","lang":"rust"}),
            "struct $STATION { $$$ }",
        ),
        ("glob", json!({"pattern":"station-*.csv"}), "station-*.csv"),
        (
            "aft_outline",
            json!({"target":"src/observations.rs"}),
            "src/observations.rs",
        ),
        (
            "aft_zoom",
            json!({"batch":[{"target":"src/observations.rs","symbols":["wind"]}]}),
            "wind",
        ),
        (
            "aft_callgraph",
            json!({"op":"trace_data","path":"src/observations.rs","symbol":"wind","expression":"speed"}),
            "speed",
        ),
        (
            "aft_inspect",
            json!({"scope":"src/weather","sections":["duplicates"]}),
            "src/weather",
        ),
        ("aft_conflicts", json!({"path":"/sample"}), "/sample"),
        (
            "aft_import",
            json!({"op":"add","path":"src/weather.rs","module":"observations","names":["WIND"]}),
            "observations",
        ),
        (
            "aft_safety",
            json!({"op":"checkpoint","name":"daily-readings"}),
            "daily-readings",
        ),
        (
            "aft_delete",
            json!({"files":["old-reading.csv"]}),
            "old-reading.csv",
        ),
        (
            "aft_move",
            json!({"path":"src/daily.rs","destination":"src/weather/daily.rs"}),
            "src/weather/daily.rs",
        ),
    ]
}

#[test]
fn each_tool_keeps_unknown_output_unchanged_and_shows_what_was_asked() {
    let words = "The station saw two gusts.\n1) North\n2) South\n";
    for (tool, input, asked) in cases() {
        let view = built(&call(tool, input, Some(words), "completed"));
        assert_eq!(output(&view), Some(words), "{tool}");
        let copy = view.copy_text().unwrap();
        assert!(
            shows_request(&view, tool, asked) && copy.ends_with(words),
            "{tool}: {copy}"
        );
    }
}

#[test]
fn each_tool_can_show_running_and_declines_cut_input() {
    for (tool, input, asked) in cases() {
        let part = call(tool, input, None, "running");
        let view = built(&part);
        assert!(
            matches!(
                view.parts.first(),
                Some(Part::State {
                    kind: StateKind::Running,
                    ..
                })
            ),
            "{tool}"
        );
        assert!(
            view.head
                .as_ref()
                .unwrap()
                .outcome
                .as_ref()
                .unwrap()
                .running,
            "{tool}"
        );
        assert!(
            matches!(
                selected(&part, |raw| raw.input.shortened = true),
                Body::Page(..)
            ),
            "{tool}"
        );
        assert!(
            matches!(
                selected(&part, |raw| raw.input.value = Some("{\"path\":".into())),
                Body::Page(..)
            ),
            "{tool}"
        );
        assert!(shows_request(&view, tool, asked), "{tool}");
    }
}

#[test]
fn a_failed_aft_call_puts_the_error_first() {
    let error = "The station is not readable.";
    for (tool, input, asked) in cases() {
        let view = built(&call(tool, input, Some(error), "error"));
        assert!(
            matches!(view.parts.first(), Some(Part::State { kind: StateKind::Failed, words, .. }) if words == error),
            "{tool}: expected refusal as the first part, got {:?}",
            view.parts.first()
        );
        assert_eq!(
            view.head.as_ref().unwrap().outcome.as_ref().unwrap().tone,
            Tone::Danger,
            "{tool}"
        );
        assert!(shows_request(&view, tool, asked), "{tool}");
    }
}

#[test]
fn another_modules_read_keeps_its_provider_page() {
    let part = call(
        "mcp__weather__read",
        json!({"path":"src/station.rs"}),
        Some("1: struct Station;"),
        "completed",
    );
    assert!(
        matches!(selected(&part, |_| {}), Body::Page(..)),
        "a tool from another provider should still show its provider page"
    );
}

#[test]
fn read_requires_the_whole_body_to_be_numbered() {
    let valid = "  8: struct Station;\n  9: \n 10: impl Station {}\n";
    let args = json!({"path":"src/station.rs","startLine":8,"endLine":10});
    let view = built(&call(
        "mcp__aft__read",
        args.clone(),
        Some(valid),
        "completed",
    ));
    assert!(
        matches!(&view.parts[..], [Part::Lines { first: 8, lines, .. }] if lines == &["struct Station;", "", "impl Station {}"])
    );
    assert_eq!(
        view.copy_text().as_deref(),
        Some("src/station.rs\n8 struct Station;\n9 \n10 impl Station {}")
    );
    let unknown = "  8: struct Station;\n  9: \nLine ten was removed for this export.\n";
    let view = built(&call("read", args, Some(unknown), "completed"));
    assert_eq!(output(&view), Some(unknown));
    assert!(
        !view
            .parts
            .iter()
            .any(|part| matches!(part, Part::Lines { .. }))
    );
}

#[test]
fn a_numbered_read_keeps_the_tool_cut_out_of_the_source() {
    let view = built(&call(
        "read",
        json!({"path":"station.rs"}),
        Some("1: … 17 lines not shown\n2: fn main() {}\n\n… 8 lines not shown\n"),
        "completed",
    ));
    assert!(
        matches!(view.parts.as_slice(), [Part::Lines { lines, more: Some(more), .. }]
        if lines == &["… 17 lines not shown", "fn main() {}"] && more == "… 8 lines not shown")
    );
}

#[test]
fn a_long_files_footer_goes_below_its_numbered_lines() {
    for (path, footer, note, some) in [
        (
            "src/station.rs",
            "(File is large; use startLine/endLine or offset/limit to read a section.)",
            "This is a long file. The tool may have shown only part of it.",
            false,
        ),
        (
            "docs/station.md",
            "(File is large; use startLine/endLine or offset/limit to read a section.)",
            "This is a long file. The tool may have shown only part of it.",
            false,
        ),
        (
            "docs/station.md",
            "(Showing lines 1-2 of 90. Use startLine/endLine or offset/limit to read other sections.)",
            "The tool showed lines 1 to 2 of 90.",
            true,
        ),
    ] {
        let answer = format!("1: # Station\n2: \n\n{footer}");
        let view = built(&call(
            "read",
            json!({"path":path}),
            Some(&answer),
            "completed",
        ));
        let [
            Part::Lines {
                lines,
                some_of_file,
                more,
                ..
            },
        ] = view.parts.as_slice()
        else {
            panic!("{path}: {:?}", view.parts);
        };
        assert_eq!(lines, &["# Station", ""], "{path}");
        assert_eq!(
            (more.as_deref(), *some_of_file),
            (Some(note), some),
            "{path}"
        );
        assert!(!view.copy_text().unwrap().contains("startLine"), "{path}");
    }
}

#[test]
fn a_read_says_every_fact_of_its_range_once() {
    let answer = "8: High water.\n9: Low water.\n";
    for (range, table) in [
        (json!({"startLine":8,"endLine":9}), None),
        // The file ended before the last line that was asked for.
        (
            json!({"startLine":8,"endLine":40}),
            Some(("Last line", "40")),
        ),
        (json!({"offset":8}), Some(("Start at", "8"))),
    ] {
        let mut input = range.clone();
        input["path"] = json!("docs/tides.md");
        let view = built(&call("read", input, Some(answer), "completed"));
        let Some(part @ Part::Lines { .. }) = view.parts.last() else {
            panic!("{range}: {:?}", view.parts);
        };
        assert_eq!(
            super::super::ReadMarkdown::of(part).unwrap().about,
            "Lines 8 to 9",
            "{range}"
        );
        let rows = super::super::tests::readable::rows(&view)
            .map(|row| (row.name.as_str(), row.text.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(rows, Vec::from_iter(table), "{range}");
    }
}

#[test]
fn a_read_without_its_middle_keeps_the_number_of_every_line() {
    for path in ["src/station.rs", "docs/station.md"] {
        let answer = "1: first\n2: second\n\n… 86 lines not shown\n\n89: next\n90: last\n";
        let view = built(&call(
            "read",
            json!({"path":path}),
            Some(answer),
            "completed",
        ));
        let [part] = view.parts.as_slice() else {
            panic!("{path}: {:?}", view.parts);
        };
        assert!(
            matches!(part, Part::LinesAt { label, rows, more: None, .. }
                if label == "Lines 1 to 2 and 89 to 90"
                    && rows.iter().map(|(number, _)| *number).eq([1, 2, 89, 90])),
            "{path}: {part:?}"
        );
        assert!(
            super::super::ReadMarkdown::of(part).is_none(),
            "lines on both sides of a gap can't be formatted as one text"
        );
    }
    // The call asked for fewer lines than the answer spans.
    let view = built(&call(
        "read",
        json!({"path":"station.rs","limit":50}),
        Some("1: first\n… 86 lines not shown\n88: last"),
        "completed",
    ));
    assert!(output(&view).is_some());
}

#[test]
fn read_keeps_a_known_cut_and_distinguishes_folder_picture_and_file() {
    let part = call(
        "read",
        json!({"path":"stations.rs"}),
        Some("1: struct Station;\n"),
        "completed",
    );
    let Body::Built(view) = selected(&part, |raw| raw.output.bytes = Some(100)) else {
        panic!("read")
    };
    assert!(matches!(
        &view.parts[..],
        [Part::Lines { more: Some(_), .. }]
    ));
    let view = built(&call(
        "read",
        json!({"path":"archive/"}),
        Some("daily.csv\nreadings/\n"),
        "completed",
    ));
    assert!(
        matches!(view.parts.last(), Some(Part::Rows(rows)) if rows.iter().map(|row| row.label.as_str()).eq(["daily.csv", "readings/"]))
    );
    let view = built(&call(
        "read",
        json!({"path":"captures/station.png"}),
        Some("An image of 600x540."),
        "completed",
    ));
    assert!(
        matches!(&view.parts[..], [Part::Picture(file)] if file.name == "station.png" && file.detail.as_deref() == Some("600 × 540") && file.bytes.is_none() && file.sha256.is_none() && file.width == Some(600) && file.height == Some(540))
    );
}

#[test]
fn a_picture_reference_keeps_its_digest_and_size() {
    let part: transcript::Part = serde_json::from_value(json!({
        "type":"tool", "tool":"read", "status":"completed",
        "input":{"path":"captures/wide.png"},
        "content":"An image of 640x160.",
        "media":[{
            "type":"file", "mime":"image/png", "byteCount":4800,
            "sha256":"a94a8fe5ccb19ba61c4c0873d391e987982fbbd3",
            "width":640, "height":160
        }]
    }))
    .unwrap();
    let view = built(&part);
    assert!(matches!(
        &view.parts[..],
        [Part::Picture(file)]
            if file.sha256.as_deref() == Some("a94a8fe5ccb19ba61c4c0873d391e987982fbbd3")
                && file.width == Some(640)
                && file.height == Some(160)
                && file.detail.as_deref() == Some("PNG · 640 × 160 · 5 KB")
    ));
}

fn matches(view: &View) -> &[super::super::FileMatches] {
    view.parts
        .iter()
        .find_map(|part| match part {
            Part::Matches(files) => Some(files.as_slice()),
            _ => None,
        })
        .expect("file matches")
}

#[test]
fn grep_marks_case_sensitive_regex_matches_on_utf8_boundaries() {
    let body = "north.rs\n7: rain angle\n\nsouth.rs\n12: é sleet, sleeting, sleet, SLEET\n\nFound 2 matches across 2 files";
    let view = built(&call(
        "grep",
        json!({"pattern":r"^rain|sleet\b","path":"src","include":"*.rs"}),
        Some(body),
        "completed",
    ));
    let files = matches(&view);
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].lines[0].spans, vec![0..4]);
    let line = &files[1].lines[0];
    assert_eq!(line.spans.len(), 2);
    assert!(
        line.spans
            .iter()
            .all(|span| line.text.get(span.clone()) == Some("sleet"))
    );
    assert!(view.copy_text().unwrap().contains(&line.text));
    let body = "station.rs\n7: rain angle\n\nFound 1 match in 1 file [index: fallback; searched all 7 files directly]";
    for pattern in ["(", "a*", "R[A-Z]+"] {
        let view = built(&call(
            "grep",
            json!({"pattern":pattern}),
            Some(body),
            "completed",
        ));
        assert!(matches(&view)[0].lines[0].spans.is_empty(), "{pattern}");
        assert!(view.copy_text().unwrap().contains("searched all 7 files"));
    }
}

#[test]
fn an_unknown_grep_result_is_not_read_as_matches() {
    let unknown = "station.rs\n7: wind\n\nFound 2 matches in 1 file";
    let view = built(&call(
        "grep",
        json!({"pattern":"wind"}),
        Some(unknown),
        "completed",
    ));
    assert_eq!(
        output(&view),
        Some(unknown),
        "unknown framing must remain literal"
    );
}

#[test]
fn grep_accepts_a_summary_first_page_without_inventing_missing_rows() {
    let body = "3 lines in 1 file match; the first page shows 2.\nLines per file:\nstation.rs 3\n\nstation.rs\n7: wind\n9: wind\n\nFound 3 matches in 1 file\n\n(More lines; continue with offset=2.)\n\nshown 2 of 3 rows (cap) · narrow: offset, path, include";
    let view = built(&call(
        "grep",
        json!({"pattern":"wind"}),
        Some(body),
        "completed",
    ));
    assert_eq!(matches(&view)[0].lines.len(), 2);
    assert!(view.copy_text().unwrap().contains("offset=2"));
}

#[test]
fn ranked_search_keeps_total_and_shown_separate_and_does_not_mark_query() {
    let full = "forecast.rs\n9: pub fn rain() {}\n\nwind.rs\n3: fn rain() {}\n\n2 files match (2 matching lines); one result per file, definitions first.\n[interpreted_as: regex]\ntrigram: ready\nsemantic: ready";
    let view = built(&call(
        "aft_search",
        json!({"query":"Where is rain estimated?"}),
        Some(full),
        "completed",
    ));
    assert_eq!(matches(&view).len(), 2);
    assert!(
        matches(&view)
            .iter()
            .all(|file| file.lines[0].spans.is_empty())
    );
    let page = "forecast.rs\n9: pub fn rain() {}\n\n2 files match (2 matching lines); one result per file, definitions first.\n[interpreted_as: regex]\ntrigram: ready\nsemantic: ready\n\nshown 1 of 2 results (cap) · narrow: offset, topK, path, includeTests";
    let view = built(&call(
        "aft_search",
        json!({"pattern":"rain","topK":1}),
        Some(page),
        "completed",
    ));
    assert_eq!(matches(&view)[0].lines[0].spans, vec![7..11]);
    assert!(view.copy_text().unwrap().contains("shown 1 of 2 results"));
}

#[test]
fn glob_plural_and_singular_keep_result_order() {
    for (text, want) in [
        (
            "2 files matching *.csv\n\n/sample/wind.csv\n/sample/rain.csv",
            vec!["/sample/wind.csv", "/sample/rain.csv"],
        ),
        (
            "1 file matching *.csv\n\n/sample/wind.csv",
            vec!["/sample/wind.csv"],
        ),
    ] {
        let view = built(&call(
            "glob",
            json!({"path":"/sample","pattern":"*.csv"}),
            Some(text),
            "completed",
        ));
        assert!(
            matches!(view.parts.last(), Some(Part::Rows(rows)) if rows.iter().map(|row| row.label.as_str()).eq(want))
        );
    }
}

#[test]
fn outline_preserves_nested_symbols_at_their_own_positions() {
    let text =
        "station.rs\n  struct Station 5:9\n  .fn record(rain: f64) 18:23\n  impl Station 11:24\n";
    let view = built(&call(
        "aft_outline",
        json!({"target":"src/station.rs"}),
        Some(text),
        "completed",
    ));
    assert!(
        matches!(&view.parts[..], [Part::LinesAt { rows, .. }] if rows.iter().map(|(n, _)| *n).eq([5, 18, 11]))
    );
    assert!(view.copy_text().unwrap().contains(".fn record(rain: f64)"));
}

#[test]
fn zoom_keeps_a_single_symbols_context_lines_and_graph() {
    let args = json!({"batch":[{"target":"src/station.rs","symbols":"record"}],"callgraph":true});
    let text = "src/station.rs:5-6 [function record]\n\n4: \n5: fn record() {\n6: }\n7: \n\n──── calls_out\n  store (line 5)";
    let view = built(&call("aft_zoom", args, Some(text), "completed"));
    let head = view.head.as_ref().unwrap();
    assert_eq!(head.title, "record");
    assert_eq!(head.beside.as_deref(), Some("src/station.rs"));
    assert_eq!(head.outcome.as_ref().unwrap().label.as_ref(), "4 lines");
    assert!(matches!(
        view.parts.as_slice(),
        [Part::Facts(options), Part::LinesAt { path, label, rows, more: None },
         Part::Caption { label: calls, .. }, Part::Output { text, .. }]
        if options.len() == 1 && path == "src/station.rs" && label == "function record · lines 5 to 6"
            && rows.iter().map(|(n, line)| (*n, line.as_str())).eq([(4, ""), (5, "fn record() {"), (6, "}"), (7, "")])
            && calls == "CALLS" && text == "──── calls_out\n  store (line 5)"
    ));
}

const ZOOM_FILES: &str = "/abs/crates/core/src/panes/call_view/aft/files.rs";
const ZOOM_WORDS: &str = "/abs/crates/core/src/panes/words.rs";
const ZOOM_SPAN: &str = "/abs/crates/core/src/panes/call_view/aft/files.rs:305-309 [function span]\n\n304: \n305: fn span(text: &str) -> Option<(u64, u64)> {\n306:     let (from, to) = text.split_once(':')?;\n307:     let (from, to) = (number(from)?, number(to)?);\n308:     (from > 0 && to >= from).then_some((from, to))\n309: }\n310: ";
const ZOOM_STRINGS: &str = "/abs/crates/core/src/panes/call_view/aft/files.rs:418-422 [function strings]\n\n417: \n418: fn strings(value: &Value) -> bool {\n419:     value.as_array().is_some_and(|items| {\n420:         items.iter().all(Value::is_string)\n421:     })\n422: }\n423: ";
const ZOOM_TITLED: &str = "/abs/crates/core/src/panes/words.rs:47-51 [method titled]\n\n46: \n47:     /// In a chat card, a sentence goes over the words rather than beside\n48:     /// them.\n49:     pub fn titled(&self) -> bool {\n50:         self.title.is_some()\n51:     }\n52: }";

fn zoom_batch(answer: &str) -> View {
    built(&call(
        "aft_zoom",
        json!({"batch":[{"target":ZOOM_FILES,"symbols":["span","strings"]},{"target":ZOOM_WORDS,"symbols":"titled"}],"contextLines":1,"callgraph":true}),
        Some(answer),
        "completed",
    ))
}

#[test]
fn zoom_reads_several_symbols_in_answer_order() {
    let answer = format!("{ZOOM_SPAN}\n\n\n{ZOOM_STRINGS}\n\n{ZOOM_TITLED}");
    let view = zoom_batch(&answer);
    let cards: Vec<_> = view
        .parts
        .iter()
        .filter_map(|part| match part {
            Part::LinesAt {
                path,
                label,
                rows,
                more: None,
            } => Some((
                path.as_str(),
                label.as_str(),
                rows.first().unwrap().0..=rows.last().unwrap().0,
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        cards,
        [
            (
                ZOOM_FILES,
                "files.rs · function span · lines 305 to 309",
                304..=310
            ),
            (
                ZOOM_FILES,
                "files.rs · function strings · lines 418 to 422",
                417..=423
            ),
            (
                ZOOM_WORDS,
                "words.rs · method titled · lines 47 to 51",
                46..=52
            ),
        ]
    );
    let head = view.head.as_ref().unwrap();
    assert_eq!(head.title, "Read symbols");
    assert_eq!(head.beside, None);
    assert_eq!(head.outcome.as_ref().unwrap().label.as_ref(), "3 symbols");
    assert_eq!(
        view.parts.len(),
        4,
        "only the options and source cards are shown"
    );
    assert!(matches!(view.parts.first(), Some(Part::Facts(options)) if options.len() == 2));
}

#[test]
fn zoom_does_not_show_half_an_answer() {
    for bad in [
        "src/report.rs:8-10 [function report]\n\n8: fn report() {\n10: }",
        "src/report.rs:8-10 [function report]\n\n8: fn report() {\n9:     done();",
    ] {
        let answer = format!("{ZOOM_SPAN}\n\n{bad}");
        let view = zoom_batch(&answer);
        assert_eq!(output(&view), Some(answer.as_str()));
        assert!(
            !view
                .parts
                .iter()
                .any(|part| matches!(part, Part::LinesAt { .. }))
        );
    }
}

#[test]
fn zoom_shows_missing_symbols_as_notices_alongside_any_found() {
    let prefix = "Incomplete zoom results: one or more symbols failed.";
    let missing = [
        "Symbol \"record\" not found in src/station.rs",
        "Symbol \"average\" not found in src/buoy.rs: symbol 'average' not found.",
    ];
    let answer = format!(
        "{prefix}\n\n{ZOOM_SPAN}\n\n{}\n\n{ZOOM_STRINGS}\n\n{}",
        missing[0], missing[1]
    );
    for (answer, count) in [
        (answer, 2),
        (format!("{prefix}\n\n{}", missing.join("\n")), 0),
    ] {
        let view = zoom_batch(&answer);
        assert_eq!(
            view.parts
                .iter()
                .filter(|part| matches!(part, Part::LinesAt { .. }))
                .count(),
            count
        );
        assert_eq!(
            view.parts
                .iter()
                .filter_map(|part| match part {
                    Part::Hint {
                        text,
                        style: super::super::HintStyle::Info,
                    } => Some(text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            missing
        );
        assert_eq!(output(&view), None);
    }
}

#[test]
fn zoom_places_each_graph_under_its_own_card() {
    let span_calls =
        "──── calls_out\n  number (line 307)\n\n──── called_by (this file)\n  outline (line 273)";
    let strings_calls = "──── calls_out\n  is_string (line 420)";
    let answer = format!("{ZOOM_SPAN}\n\n{span_calls}\n\n{ZOOM_STRINGS}\n\n{strings_calls}");
    let view = zoom_batch(&answer);
    assert!(matches!(view.parts.as_slice(), [Part::Facts(_),
        Part::LinesAt { label: span, .. }, Part::Caption { label: first_calls, .. }, Part::Output { text: first, .. },
        Part::LinesAt { label: strings, .. }, Part::Caption { label: second_calls, .. }, Part::Output { text: second, .. }]
        if span == "function span · lines 305 to 309" && first_calls == "CALLS" && first == span_calls
            && strings == "function strings · lines 418 to 422" && second_calls == "CALLS" && second == strings_calls));
}

#[test]
fn status_shows_queue_state_without_inventing_a_command_or_output() {
    for detail in [
        "The remote job is waiting for a free build host (2m 9s so far): waiting for a host with 4 free vCPUs.",
        "queued on the runner (6 s, position 2)",
    ] {
        let result = format!(
            "Task {TASK}: running · remote job 01234567-5678-9876-1234-012345678901 · {detail}\nA completion reminder will be delivered automatically; don't poll."
        );
        let view = built(&call(
            "bash_status",
            json!({"taskId":TASK}),
            Some(&result),
            "completed",
        ));
        assert!(
            matches!(view.parts.first(), Some(Part::State { beside: Some(id), words, .. }) if id == TASK && words.contains(detail))
        );
        assert_eq!(output(&view), None);
        assert!(view.copy_text().unwrap().contains(TASK));
    }
}

#[test]
fn wait_ended_and_command_ended_are_distinct() {
    let args = json!({"taskId":TASK,"timeoutMs":12000});
    let running = format!(
        "Task {TASK}: running\nWaited 8230ms (limit 12000ms); timeout reached without match. The command is still running; this is not a failure. Watch again, do other work, or end your turn: the completion reminder wakes you.\nAFT kills this task at 2026-12-01 10:03:00.000Z, when it has run 90s (the `timeout` you passed); about 1 minute remain."
    );
    let view = built(&call(
        "bash_watch",
        args.clone(),
        Some(&running),
        "completed",
    ));
    assert!(
        view.head
            .as_ref()
            .unwrap()
            .outcome
            .as_ref()
            .unwrap()
            .running
    );
    assert_eq!(output(&view), None);
    assert!(view.copy_text().unwrap().contains("about 1 minute remain"));
    let done = format!(
        "Task {TASK}: completed (exit 0) 15s\nWaited 5432ms (limit 12000ms); task exited (completed, exit 0).\nWeather read finished.\n"
    );
    let view = built(&call("bash_watch", args, Some(&done), "completed"));
    assert!(
        !view
            .head
            .as_ref()
            .unwrap()
            .outcome
            .as_ref()
            .unwrap()
            .running
    );
    assert_eq!(output(&view), Some("Weather read finished.\n"));
    assert!(view.copy_text().unwrap().contains("Command ran for: 15 s"));
}

#[test]
fn kill_shows_only_known_task_facts() {
    let result = format!("Task {TASK}: killed");
    let view = built(&call(
        "bash_kill",
        json!({"taskId":TASK}),
        Some(&result),
        "completed",
    ));
    assert!(
        matches!(&view.parts[..], [Part::Table { rows, .. }] if rows.len() == 2 && rows[0].name == "Task" && rows[0].text == TASK)
    );
    assert!(view.copy_text().unwrap().contains("Killed"));
}
