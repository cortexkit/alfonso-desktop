use serde_json::{Value, json};

use super::*;
use crate::{
    panes::call_dialog::{CallId, raw},
    step_log::ExactRead,
    wire::{notices, shells, wake},
};

pub(super) mod readable;

mod own_row;

const COMMAND: &str = "cd /workspace/demo && printf hello";
const TASK: &str = "bash-0123456789abcdef";
const LAUNCH: &str = "Background task started: bash-0123456789abcdef. A completion reminder will be delivered automatically; don’t poll bash_status.";

fn tool(extra: Value) -> transcript::Part {
    let mut base = json!({"type":"tool", "tool":"bash"});
    base.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    serde_json::from_value(base).unwrap()
}

/// Whether the call of this part runs, for the parts here, which say in one way
/// or another when it doesn't.
fn runs(part: &transcript::Part) -> bool {
    let has_result = matches!(
        part,
        transcript::Part::Tool {
            content: Some(_),
            ..
        }
    );
    !has_result && !crate::panes::call_dialog::has_ended(part)
}

fn choose_with(
    part: &transcript::Part,
    record: Option<&Record>,
    detail: Option<&Value>,
    page: impl FnOnce() -> Option<(Tree, Vec<Slot>)>,
) -> Body {
    choose_with_live(part, record, detail, None, page)
}

fn choose_with_live(
    part: &transcript::Part,
    record: Option<&Record>,
    detail: Option<&Value>,
    shell: Option<aft::ShellRow<'_>>,
    page: impl FnOnce() -> Option<(Tree, Vec<Slot>)>,
) -> Body {
    let raw = raw(
        &CallId {
            message: "m".into(),
            part: 0,
        },
        part,
        None,
    )
    .unwrap();
    choose_with_shell(
        &Call {
            zone: crate::clock::Zone::Local,
            part,
            author: None,
            raw: &raw,
            record,
            detail,
            now: 300_000,
            reading_whole: false,
            runs: runs(part),
            counted: false,
            page_reading: false,
            name_of: &|_| None,
        },
        shell,
        page,
    )
}

fn built(part: &transcript::Part, record: Option<&Record>, detail: Option<&Value>) -> View {
    let Body::Built(view) = choose_with(part, record, detail, || None) else {
        panic!("call did not build a view")
    };
    readable::check(part, &view);
    view
}

fn dummy_page() -> (Tree, Vec<Slot>) {
    (Tree { blocks: Vec::new() }, Vec::new())
}

fn outputs(view: &View) -> Vec<&str> {
    view.parts
        .iter()
        .filter_map(|part| match part {
            Part::Output { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn outcome(view: &View) -> (&str, Tone, bool) {
    let outcome = view.head.as_ref().unwrap().outcome.as_ref().unwrap();
    (&outcome.label, outcome.tone, outcome.running)
}

#[test]
fn codemode_adapts_shortened_page_input_and_prefers_exact_object_arguments() {
    const TITLE: &str = "Get the latest station reading";
    const PREVIEW: &str = "const station = 'north';\nconst reading =…";
    const WHOLE: &str =
        "const station = 'north';\nconst reading = 16;\nreturn { station, reading };";
    let reply = |part: Value, full_content| {
        serde_json::to_vec(&json!({"result": {
            "fullContent": full_content,
            "messages": [{"messageId":"m", "role":"assistant", "ordinal":7, "parts":[part]}]
        }}))
        .unwrap()
    };
    let messages = transcript::page_messages(&reply(
        json!({
            "type":"tool", "tool":"codemode", "callKey":"program",
            "schemaPin":"tp1:codemode:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa:1",
            "arguments":"{\"code\":\"const station =…", "argumentsTruncated":true,
            "input":{"code": PREVIEW, "description": TITLE}, "inputTruncatedFields":["/code"]
        }),
        false,
    ));
    let exact = transcript::exact_message(
        &reply(
            json!({
                "type":"tool", "tool":"codemode", "callKey":"program",
                "arguments":{"code": WHOLE, "description": TITLE}, "argumentsTruncated":false
            }),
            true,
        ),
        "m",
        sentences::Language::English,
    )
    .unwrap();
    let id = CallId {
        message: "m".into(),
        part: 0,
    };
    let part = &messages[0].parts[0];
    for (read, expected, line_count) in [
        (ExactRead::Reading, PREVIEW, "2 lines"),
        (ExactRead::answered(Ok(exact)), WHOLE, "3 lines"),
    ] {
        let raw = raw(&id, part, Some(&read)).unwrap();
        let body = choose(
            &Call {
                part,
                author: None,
                raw: &raw,
                record: None,
                detail: None,
                now: 0,
                zone: crate::clock::Zone::Local,
                reading_whole: false,
                // It has ended; its result is left out to look at the input alone.
                runs: false,
                counted: false,
                page_reading: false,
                name_of: &|_| None,
            },
            || Some(dummy_page()),
        );
        let Body::Built(view) = body else {
            panic!("a codemode call with shortened input fell through to the provider page");
        };
        assert_eq!(view.head.unwrap().title, TITLE);
        assert_eq!(
            view.parts,
            [
                Part::Caption {
                    label: "Program".into(),
                    facts: vec![line_count.into()],
                    copies: Some(expected.into())
                },
                Part::Output {
                    text: expected.into(),
                    fold: Fold::OUTPUT,
                    format: Format::Source("program.js")
                },
            ]
        );
    }
}

#[test]
fn shell_time_limit_does_not_claim_a_running_command_was_stopped() {
    for (status, expected) in [
        ("running", "Stops after 30 min at most"),
        ("completed", "Time limit: 30 min"),
    ] {
        let part = tool(
            json!({"arguments": {"command": COMMAND, "timeout": 1_800_000}, "status": status}),
        );
        let view = built(&part, None, None);
        assert!(view.parts.iter().any(|part| matches!(part, Part::Facts(facts) if facts.iter().any(|fact| fact.text == expected))), "expected the time limit to read {expected:?}; parts were {:?}", view.parts);
    }
}

#[test]
fn sparse_lines_copy_and_speak_the_original_positions() {
    let part = Part::LinesAt {
        path: "src/station.rs".into(),
        label: "Outline".into(),
        rows: vec![
            (4, "struct Station".into()),
            (200_012, "fn record()".into()),
        ],
        more: Some("More symbols were not shown.".into()),
    };
    let expected = "src/station.rs\nOutline\n4: struct Station\n200012: fn record()\nMore symbols were not shown.";
    assert_eq!(part.copy_text(), expected);
    assert_eq!(part.speak(), expected);
    assert_eq!(
        View {
            parts: vec![part],
            ..View::default()
        }
        .copy_text()
        .as_deref(),
        Some(expected)
    );
}

#[test]
fn adapter_wins_over_drawable_module_page_then_page_plain_and_nothing() {
    for name in [
        "bash",
        "mcp__aft__bash",
        "aft__bash",
        "aft_bash",
        "aft.bash",
        "functions.bash",
    ] {
        let bash = tool(json!({"tool":name,"arguments":{"command":COMMAND}}));
        assert!(
            matches!(choose_with(&bash, None, None, || Some(dummy_page())), Body::Built(view) if outputs(&view) == [COMMAND]),
            "adapter lost to a drawable module page for {name}"
        );
    }
    let other = tool(json!({"tool":"other", "arguments":{"name":"sample"}}));
    assert!(matches!(
        choose_with(&other, None, None, || Some(dummy_page())),
        Body::Page(_, _)
    ));
    assert!(matches!(
        choose_with(&other, None, None, || None),
        Body::Built(_)
    ));
    let empty = tool(json!({"tool":"other"}));
    assert_eq!(choose_with(&empty, None, None, || None), Body::Nothing);
}

/// A page holding one of the catalog's newer parts: a quiet hint.
fn newer_page() -> (Tree, Vec<Slot>) {
    use crate::panes::call_dialog::page::{DisplayText, TreeNode, TreeValue};
    let hint = TreeNode::Component {
        name: DisplayText::new("Hint"),
        props: vec![(
            DisplayText::new("text"),
            TreeValue::String(DisplayText::new("From the page")),
        )],
        children: Vec::new(),
        streaming: None,
    };
    (Tree { blocks: vec![hint] }, Vec::new())
}

#[test]
fn a_page_with_a_newer_part_wins_over_an_adapter_and_an_older_page_does_not() {
    let bash = tool(json!({"arguments":{"command":COMMAND}}));
    assert!(matches!(
        choose_with(&bash, None, None, || Some(newer_page())),
        Body::Page(tree, _) if tree == newer_page().0
    ));
    assert!(matches!(
        choose_with(&bash, None, None, || Some(dummy_page())),
        Body::Built(_)
    ));
    // A page that can't be drawn leaves the adapter's view.
    assert!(matches!(
        choose_with(&bash, None, None, || None),
        Body::Built(_)
    ));
}

#[test]
fn nothing_is_built_while_the_page_reads_are_due_even_with_an_adapter() {
    let bash = tool(json!({"arguments":{"command":COMMAND}}));
    let raw = raw(
        &CallId {
            message: "m".into(),
            part: 0,
        },
        &bash,
        None,
    )
    .unwrap();
    let mut evaluated = false;
    let body = choose(
        &Call {
            zone: crate::clock::Zone::Local,
            part: &bash,
            author: None,
            raw: &raw,
            record: None,
            detail: None,
            now: 300_000,
            reading_whole: false,
            runs: runs(&bash),
            counted: false,
            page_reading: true,
            name_of: &|_| None,
        },
        || {
            evaluated = true;
            Some(newer_page())
        },
    );
    assert_eq!(body, Body::Reading);
    assert!(!evaluated, "a page was evaluated before its reads answered");
}

#[test]
fn plain_short_scalars_long_fields_and_json_result_keep_their_own_places() {
    let result = "{\"words\":[1,2]}";
    let long = "p".repeat(44);
    let at_limit = "s".repeat(42);
    let view = built(
        &tool(
            json!({"tool":"another","arguments":{"filter":at_limit,"brief":"first\nsecond","large":long,"nested":[1]},"content":result}),
        ),
        None,
        None,
    );
    assert!(
        matches!(&view.parts[0], Part::Facts(items) if items.len() == 1 && items[0].words() == format!("filter: {at_limit}"))
    );
    assert!(matches!(&view.parts[1], Part::Caption { label, .. } if label == "brief"));
    assert_eq!(outputs(&view), ["first\nsecond", &long, "[1]", result]);
    assert!(
        matches!(&view.parts[7], Part::Caption { label, facts, .. } if label == "OUTPUT" && facts == &["6 lines"])
    );
    assert!(matches!(
        &view.parts[8],
        Part::Output {
            format: Format::Json,
            ..
        }
    ));
    assert_eq!(view.parts[7].copy_text(), result);
    assert_eq!(
        LaidOut::new(result).text,
        "{\n  \"words\": [\n    1,\n    2\n  ]\n}"
    );
}

fn record(fields: Value) -> Record {
    Record {
        record: Some(
            json!({"command":COMMAND, "description":"Print a greeting", "workdir":"/workspace/demo"}),
        ),
        completion: Some(fields),
        detail: true,
    }
}

fn launch_record(completion: Option<Value>) -> Record {
    // The pinned display samples lack a background launch. Use the fields AFT
    // writes when the foreground call returns the task ID.
    Record {
        record: Some(json!({"phase":"background_started", "outcome":"success", "taskId":TASK})),
        completion,
        detail: false,
    }
}

#[test]
fn command_finished_from_completion_and_from_task_trailer() {
    let held = record(json!({"exitCode":0, "outcome":"success", "durationMs":10}));
    let made = built(
        &tool(json!({"arguments":{"command":"fallback"}})),
        Some(&held),
        Some(&json!({"output":"hello"})),
    );
    let text = built(
        &tool(json!({"arguments":{"command":COMMAND}, "content":format!("hello\n[task {TASK}]")})),
        None,
        None,
    );
    for view in [made, text] {
        assert_eq!(outcome(&view), ("Exit 0", Tone::Muted, false));
        assert_eq!(outputs(&view), [COMMAND, "hello"]);
        assert!(
            view.parts
                .iter()
                .any(|p| matches!(p, Part::Facts(facts) if facts[0].text == "/workspace/demo"))
        );
    }
}

#[test]
fn command_failed_from_completion_and_from_exit_before_task() {
    let held = record(json!({"exitCode":7, "status":"failed", "output":"could not print\n"}));
    let made = built(&tool(json!({})), Some(&held), None);
    let text = built(
        &tool(
            json!({"arguments":{"command":COMMAND},"content":format!("could not print\n\n[exit code: 7]\n[task {TASK}]")}),
        ),
        None,
        None,
    );
    for view in [made, text] {
        assert_eq!(outcome(&view), ("Exit 7", Tone::Danger, false));
        assert_eq!(outputs(&view), [COMMAND, "could not print\n"]);
    }
}

#[test]
fn background_call_uses_completion_if_held_and_launch_text_if_that_is_all_it_has() {
    let held = launch_record(Some(json!({
        "phase":"background_finished", "outcome":"success", "endReason":"exited",
        "exitCode":0, "durationMs":1_080_000,
    })));
    let part = tool(json!({"arguments":{"command":COMMAND,"background":true},"content":LAUNCH}));
    let ended = built(&part, Some(&held), Some(&json!({"output":"hello"})));
    assert!(
        matches!(&ended.parts[3], Part::State { words, beside: Some(task), .. } if words == "Ran in the background and ended 18 minutes later." && task == TASK)
    );
    assert_eq!(outputs(&ended), [COMMAND, "hello"]);
    let launched = built(&part, None, None);
    assert!(
        matches!(&launched.parts[3], Part::State { words, beside: Some(task), .. } if words == "Running in the background." && task == TASK)
    );
    assert_eq!(outputs(&launched), [COMMAND]);
}

#[test]
fn a_foreground_command_moved_to_the_background_reads_as_running_there_not_failed() {
    let deadline = "AFT kills this task at 2026-12-07 16:10:00.000Z, when it has run 30 minutes (the `timeout` you passed); about 27 minutes remain.";
    let detached = format!(
        "Foreground bash is running in background as {TASK}. A completion reminder will be \
         delivered automatically; use bash_status({{ taskId: \"{TASK}\" }}) to inspect output \
         or bash_kill({{ taskId: \"{TASK}\" }}) to terminate.\n\
         Detached because a user message arrived.\n{deadline}"
    );
    let record = launch_record(None);
    for (record, status, is_error) in [
        (Some(&record), "failed", false),
        (Some(&record), "error", false),
        (None, "error", true),
    ] {
        let part = tool(json!({
            "arguments":{"command":COMMAND}, "content":detached, "status":status, "isError":is_error,
        }));
        let view = built(&part, record, None);
        assert!(
            view.parts.iter().any(|p| matches!(p, Part::State { kind: StateKind::Running, words, beside: Some(task) } if words == "Running in the background." && task == TASK)),
            "a detached command doesn't read as running in the background"
        );
        assert_eq!(outcome(&view), ("Running", Tone::Muted, true));
        assert!(view.parts.iter().any(|p| matches!(p, Part::Hint { text, .. } if text == &format!("Detached because a user message arrived.\n{deadline}"))));
    }
}

#[test]
fn a_background_launch_uses_its_record_even_if_aft_rewords_the_result() {
    let part =
        tool(json!({"arguments":{"command":COMMAND}, "content":"Handed off.", "status":"failed"}));
    let view = built(&part, Some(&launch_record(None)), None);
    assert_eq!(outcome(&view), ("Running", Tone::Muted, true));
    assert!(view.parts.iter().any(|p| matches!(p, Part::State { words, beside: Some(task), .. } if words == "Running in the background." && task == TASK)));
}

#[test]
fn background_completion_reports_failure_stop_and_timeout() {
    let part =
        tool(json!({"arguments":{"command":COMMAND}, "content":LAUNCH, "status":"completed"}));
    for (reason, exit, badge, state) in [
        (
            "exited",
            2,
            "Exit 2",
            "Ran in the background and failed 3 minutes later.",
        ),
        ("killed", 137, "Stopped", "Stopped."),
        ("timed_out", 124, "Timed out", "Timed out."),
    ] {
        let held = launch_record(Some(json!({
            "phase":"background_finished", "outcome":"error", "endReason":reason,
            "exitCode":exit, "durationMs":180_000,
        })));
        let view = built(&part, Some(&held), None);
        assert_eq!(outcome(&view), (badge, Tone::Danger, false));
        assert!(view.parts.iter().any(|p| matches!(p, Part::State { kind: StateKind::Failed, words, beside: Some(task) } if words == state && task == TASK)));
    }
}

#[test]
fn background_launch_framing_uses_only_the_first_line() {
    for text in [
        format!("PTY task started: {TASK}. Use bash_write to send input."),
        format!(
            "Foreground bash didn't finish within 10 seconds and was promoted to background: {TASK}"
        ),
        format!(
            "The command is still running after 30 minutes, the wait limit (bash.worker_wait_max_ms), so it now runs in the background as {TASK}."
        ),
        format!(
            "Foreground bash is running in background as {TASK}.\nDetached because AFT is restarting; the command keeps running."
        ),
    ] {
        let part = tool(json!({"content":text, "status":"error"}));
        let view = built(&part, None, None);
        assert_eq!(outcome(&view), ("Running", Tone::Muted, true), "{text}");
        let stdout = tool(json!({"content":format!("stdout:\n{text}"), "status":"error"}));
        assert_eq!(
            outcome(&built(&stdout, None, None)),
            ("Failed", Tone::Danger, false)
        );
    }
}

#[test]
fn matching_live_shell_overrides_background_completion_and_keeps_launch_text() {
    let part = tool(json!({"arguments":{"command":COMMAND}, "content":LAUNCH}));
    let held = launch_record(Some(json!({
        "phase":"background_finished", "outcome":"error", "endReason":"exited", "exitCode":2,
    })));
    let capture: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/shells-v1-samples-3/running-watch.json"
    ))
    .unwrap();
    let mut row: shells::Row =
        serde_json::from_value(capture["reply"][0]["rows"][0].clone()).unwrap();
    let live_view = |row: &shells::Row, held: &Record| {
        let shell = aft::LiveShell {
            row,
            text: "live output",
        };
        let Body::Built(view) = choose_with_live(
            &part,
            Some(held),
            None,
            Some(aft::ShellRow::Held(shell)),
            || None,
        ) else {
            panic!("a launch did not build a view");
        };
        view
    };
    assert_eq!(
        outcome(&live_view(&row, &held)),
        ("Exit 2", Tone::Danger, false),
        "a different task must not override this one"
    );
    row.task_id = TASK.into();
    let running = live_view(&row, &held);
    assert_eq!(outcome(&running), ("Running", Tone::Muted, true));
    assert_eq!(outputs(&running), [COMMAND, "live output"]);
    row.state = "ended".into();
    let ended = live_view(&row, &launch_record(None));
    assert_eq!(outcome(&ended), ("Ended", Tone::Muted, false));
    assert!(ended.parts.iter().any(
        |p| matches!(p, Part::State { kind: StateKind::Info, words, .. } if words == "Ended.")
    ));
}

/// A command AFT's record calls killed reads as the person's stop when its
/// row says the person stopped it, and as the record says once AFT no
/// longer lists the row.
#[test]
fn a_killed_record_reads_stopped_by_you_from_the_row_and_stopped_without_it() {
    let part =
        tool(json!({"arguments":{"command":COMMAND}, "content":LAUNCH, "status":"completed"}));
    let completion = json!({
        "phase":"background_finished", "outcome":"error", "endReason":"killed", "exitCode":137,
    });
    assert!(aft::row_tells_the_end(&completion));
    assert!(aft::row_tells_the_end(&json!({"reason": "killed"})));
    assert!(!aft::row_tells_the_end(
        &json!({"endReason": "exited", "exitCode": 2})
    ));
    let held = launch_record(Some(completion));
    let capture: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/shells-v1-samples-3/running-watch.json"
    ))
    .unwrap();
    let mut row: shells::Row =
        serde_json::from_value(capture["reply"][0]["rows"][0].clone()).unwrap();
    row.task_id = TASK.into();
    row.state = "ended".into();
    row.ended_at_ms = Some(row.started_at_ms + 12_000);
    row.exit = Some(shells::Exit {
        code: Some(137),
        signal: None,
    });
    row.end_reason = Some("killed".into());
    row.stopped_by = Some("person".into());
    let shell = aft::LiveShell {
        row: &row,
        text: "",
    };
    let Body::Built(followed) = choose_with_live(
        &part,
        Some(&held),
        None,
        Some(aft::ShellRow::Held(shell)),
        || None,
    ) else {
        panic!("a launch did not build a view");
    };
    assert_eq!(outcome(&followed), ("Stopped by you", Tone::Muted, false));
    assert!(followed.parts.iter().any(
        |p| matches!(p, Part::State { kind: StateKind::Info, words, .. } if words == "Stopped by you.")
    ));
    // The row is gone: the record says how it ended.
    let gone = built(&part, Some(&held), None);
    assert_eq!(outcome(&gone), ("Stopped", Tone::Danger, false));
}

#[test]
fn running_command_from_record_and_from_launch_shows_no_output() {
    let held =
        record(json!({"status":"running","elapsedMs":240_000,"taskId":TASK,"background":true}));
    let made = built(
        &tool(json!({"arguments":{"command":COMMAND,"runon":"linux,8c"}})),
        Some(&held),
        Some(&json!({"output":"partial"})),
    );
    let text = built(
        &tool(
            json!({"arguments":{"command":COMMAND,"runon":"linux,8c"},"startedAtMs":60_000,"content":LAUNCH}),
        ),
        None,
        None,
    );
    for view in [made, text] {
        assert_eq!(outcome(&view), ("4 m 00 s", Tone::Muted, true));
        assert_eq!(outputs(&view), [COMMAND]);
        assert!(view.parts.iter().any(|p| matches!(p, Part::State { words, .. } if words == "Running in the background on a build server.")));
    }
}

#[test]
fn refused_command_from_record_and_from_transport_text_starts_with_its_own_words() {
    let reason = "Command refused by the provider.";
    let held = record(json!({"status":"refused","reason":reason}));
    let made = built(&tool(json!({})), Some(&held), None);
    let framed = format!("{reason}\nmodule: aft\ncode: module_reloading\nnothing was sent");
    let text = built(
        &tool(json!({"arguments":{"command":COMMAND},"content":framed})),
        None,
        None,
    );
    for (view, message) in [(made, reason), (text, framed.as_str())] {
        assert_eq!(outcome(&view), ("Refused", Tone::Danger, false));
        assert_eq!(outputs(&view), [COMMAND]);
        assert!(matches!(&view.parts[0], Part::State { words, .. } if words == message));
    }
}

#[test]
fn unrecognised_result_is_whole_byte_for_byte() {
    let text = "\n café\r\n[exit code: seven]\n[task bash-not-a-key]\n";
    let view = built(
        &tool(json!({"arguments":{"command":COMMAND}, "content":text})),
        None,
        None,
    );
    assert_eq!(
        outputs(&view),
        [COMMAND, text],
        "unrecognised result bytes were lost"
    );
}

#[test]
fn framing_like_lines_in_the_middle_stay_output() {
    let kept = format!("first\n[exit code: 7]\n[task {TASK}]\n{LAUNCH}\nlast");
    let text = format!("{kept}\n[task {TASK}]");
    let view = built(
        &tool(json!({"arguments":{"command":COMMAND}, "content":text})),
        None,
        None,
    );
    assert_eq!(
        outputs(&view),
        [COMMAND, &kept],
        "interior framing-like output was removed"
    );
    assert_eq!(outcome(&view), ("Exit 0", Tone::Muted, false));
}

#[test]
fn fold_keeps_head_and_tail_and_counts_only_the_lines_between() {
    let text = (1..=194)
        .map(|n| format!("line {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    let pieces = Fold::OUTPUT.pieces(&text, false);
    assert!(
        matches!(pieces.as_slice(), [Piece::Text(_, first), Piece::Cut(170), Piece::Text(_, last)]
        if first.starts_with("line 1\n") && first.ends_with("\nline 17") && last.starts_with("line 188\n") && last.ends_with("\nline 194")),
        "fold did not keep the final seven lines and count the middle"
    );
    assert_eq!(
        Fold::OUTPUT.pieces(&text, true),
        [Piece::Text(0..text.len(), &text)]
    );
}

#[test]
fn reported_commands_draw_each_pinned_notice_and_call_out_a_cut_preview() {
    let cards = wake::decode_notices(include_bytes!("../../../../../fixtures/phone-reader-notice-records-aft-v6/02-wake-records-with-notices.json")).unwrap();
    for (id, label, tone) in [
        ("msg_2", "Exit 0", Tone::Muted),
        ("msg_3", "Exit 1", Tone::Danger),
        ("msg_4", "Stopped", Tone::Danger),
        ("msg_5", "Timed out", Tone::Danger),
        ("msg_6", "1 m 35 s", Tone::Muted),
        ("msg_7", "Exit 0", Tone::Muted),
    ] {
        let card = &cards[id];
        let view = aft::reported(card).unwrap();
        assert_eq!(outcome(&view), (label, tone, id == "msg_6"), "{id}");
        assert_eq!(
            outputs(&view),
            [
                card.data["command"].as_str().unwrap(),
                card.data["output_preview"].as_str().unwrap()
            ]
        );
        assert_eq!(
            view.parts.iter().any(
                |p| matches!(p, Part::Hint { text, .. } if text == "Only the end of the output was kept.")
            ),
            card.data["output_cut"].as_bool().unwrap()
        );
        if id == "msg_6" {
            assert!(view.parts.iter().any(|p| matches!(p, Part::State { words, .. } if words == "Watch matched: error: build failed")));
        }
    }
    let samples = notices::decode(include_bytes!(
        "../../../../../fixtures/phone-reader-notice-records-aft-v6/03-notices-riding.json"
    ))
    .unwrap();
    let card = samples["ck_one"][0].notice_record.as_ref().unwrap();
    let view = aft::reported(card).unwrap();
    assert_eq!(outcome(&view), ("20 m 00 s", Tone::Muted, true));
    assert_eq!(outputs(&view), [card.data["command"].as_str().unwrap()]);
}

#[test]
fn each_part_has_spoken_words_even_without_contents() {
    let parts = [
        Part::Caption {
            label: "".into(),
            facts: vec![],
            copies: None,
        },
        Part::Output {
            text: "".into(),
            fold: Fold::Whole,
            format: Format::Literal,
        },
        Part::Facts(vec![]),
        Part::State {
            kind: StateKind::Running,
            words: "".into(),
            beside: None,
        },
        Part::Hint {
            text: "".into(),
            style: HintStyle::Quiet,
        },
        Part::Lines {
            path: "".into(),
            first: 1,
            lines: vec![],
            some_of_file: false,
            more: None,
        },
        Part::Matches(vec![]),
        Part::SourceMatches(vec![]),
        Part::Table {
            rows: vec![],
            refusal: None,
        },
        Part::Changes(vec![]),
        Part::Picture(StoredFile {
            name: "".into(),
            detail: None,
            bytes: None,
            sha256: None,
            width: None,
            height: None,
        }),
        Part::words(""),
        Part::Parties {
            from: "".into(),
            to: vec![],
            note: None,
        },
        Part::Rows(vec![]),
    ];
    for part in parts {
        assert!(!part.speak().trim().is_empty(), "{part:?} is silent");
    }
}

#[test]
fn built_and_plain_views_insert_returned_pictures_without_changing_copy() {
    for (name, arguments) in [
        ("bash", r#"{"command":"printf done"}"#),
        ("unrecognized", r#"{"heading":{"topic":"station"}}"#),
    ] {
        let fields = json!({
            "tool":name, "arguments":arguments, "content":"done", "status":"completed"
        });
        let before = built(&tool(fields.clone()), None, None);
        let mut fields = fields;
        fields["media"] = json!([{
            "type":"file", "name":"station.png", "mime":"image/png", "sha256":"a".repeat(64),
            "width":640, "height":160
        }]);
        let view = built(&tool(fields), None, None);
        assert_eq!(view.copy_text(), before.copy_text());
        let [at] = picture_budget(&view).drawn[..] else {
            panic!("expected one picture in {name}")
        };
        assert!(
            at > 0,
            "the picture belongs below the input or facts in {name}"
        );
        assert_eq!(view.parts[at].speak(), "station.png");
        assert!(matches!(&view.parts[at+1], Part::Caption { label, .. } if label == "OUTPUT"));
        assert!(matches!(&view.parts[at+2], Part::Output { text, .. } if text == "done"));
    }
}

#[test]
fn a_plain_call_with_only_media_still_has_a_view() {
    let part = tool(
        json!({"tool":"unrecognized", "status":"completed", "media":[{
            "type":"file", "mime":"image/png", "sha256":"a".repeat(64)
        }]}),
    );
    let Body::Built(view) = choose_with(&part, None, None, || None) else {
        panic!("the returned picture is the output")
    };
    assert_eq!(picture_budget(&view).drawn, [0]);
    assert_eq!(view.copy_text(), None);
}

#[test]
fn a_call_reads_at_most_eight_pictures() {
    let view = |count| View {
        head: None,
        action: None,
        parts: (0..count)
            .map(|index| {
                Part::Picture(StoredFile {
                    name: format!("picture-{index}.png"),
                    detail: Some("PNG".into()),
                    bytes: None,
                    sha256: Some(format!("digest-{index}")),
                    width: Some(640),
                    height: Some(160),
                })
            })
            .collect(),
    };
    let budget = picture_budget(&view(10));
    assert_eq!(budget.drawn, (0..PICTURE_READ_LIMIT).collect::<Vec<_>>());
    assert_eq!(budget.not_shown, 2);
    assert_eq!(picture_budget(&view(8)).not_shown, 0);
}

#[test]
fn words_fold_above_800_characters_and_keep_the_whole_text() {
    assert!(matches!(
        Part::words("é".repeat(800)),
        Part::Words { fold: None, .. }
    ));
    let text = format!("{}the end", "é".repeat(1673));
    let words = Part::words(&text);
    assert!(
        matches!(&words, Part::Words { fold: Some(fold), .. } if fold.caption() == "1,680 characters")
    );
    assert_eq!(words.copy_text(), text);
    assert_eq!(words.speak(), text);
    assert!(matches!(
        Part::words("a".repeat(801)),
        Part::Words { fold: Some(_), .. }
    ));
}

#[test]
fn a_view_action_exists_only_for_a_supported_destination_with_an_id() {
    assert_eq!(
        Action::from_ref("Open the work", "work", "sample-item")
            .unwrap()
            .opens,
        Opens::Work("sample-item".into())
    );
    assert_eq!(
        Action::from_ref("Open the ask", "ask", "sample-ask")
            .unwrap()
            .opens,
        Opens::Ask("sample-ask".into())
    );
    assert_eq!(
        Action::from_ref("Open the link", "link", "https://example.test")
            .unwrap()
            .opens,
        Opens::Link("https://example.test".into())
    );
    for kind in ["room", "consult", "unknown"] {
        assert!(
            Action::from_ref("Open", kind, "sample").is_none(),
            "unsupported destination {kind} received an action"
        );
    }
    assert!(Action::from_ref("Open", "work", " ").is_none());
}

#[test]
fn a_table_speaks_the_refusal_before_the_rows_and_sources_keep_the_whole_excerpt() {
    let table = Part::Table {
        rows: vec![TableRow {
            name: "In".into(),
            text: "Sample app".into(),
            code: Some("test.sample".into()),
        }],
        refusal: Some(Refusal {
            title: "Refused".into(),
            detail: Some("The screen is locked.".into()),
        }),
    };
    assert_eq!(
        table.speak(),
        "Refused\nThe screen is locked.\nIn: Sample app · test.sample"
    );
    let sources = Part::SourceMatches(vec![SourceMatches {
        icon: Icon::Message,
        name: "Message".into(),
        detail: Some("FINCH".into()),
        lines: vec![MatchText {
            text: "The first line.\nAnd the end of the whole excerpt.".into(),
            spans: vec![],
        }],
    }]);
    assert_eq!(
        sources.copy_text(),
        "Message · FINCH\nThe first line.\nAnd the end of the whole excerpt."
    );
}
#[test]
fn source_runs_do_not_join_gaps_or_reordered_rows() {
    assert_eq!(source_runs([8, 9, 12, 13, 5, 5]), [0..2, 2..4, 4..5, 5..6]);
    assert!(source_runs([]).is_empty());
}

/// A call left running overnight says the day it started, not a bare time
/// that reads as today's.
#[test]
fn a_call_running_since_another_day_names_that_day() {
    let utc = |d, h| {
        chrono::NaiveDate::from_ymd_opt(2026, 12, d)
            .unwrap()
            .and_hms_opt(h, 26, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis() as u64
    };
    let (now, zone) = (utc(4, 18), crate::clock::Zone::Utc);
    assert_eq!(
        running_since(Some(utc(4, 17)), now, zone),
        "Running since 17:26."
    );
    assert_eq!(
        running_since(Some(utc(3, 23)), now, zone),
        "Running since 3 Dec 23:26."
    );
    assert_eq!(running_since(None, now, zone), "Running.");
}

/// What the dialog chooses for `part` while it reads the whole call or after.
fn choose_reading(part: &transcript::Part, reading_whole: bool) -> Body {
    let raw = raw(
        &CallId {
            message: "m".into(),
            part: 0,
        },
        part,
        None,
    )
    .unwrap();
    choose(
        &Call {
            zone: crate::clock::Zone::Local,
            part,
            author: Some("FINCH"),
            raw: &raw,
            record: None,
            detail: None,
            now: 300_000,
            reading_whole,
            runs: runs(part),
            counted: false,
            page_reading: false,
            name_of: &|_| None,
        },
        || Some(dummy_page()),
    )
}

/// A chat holds a shortened copy of a call, and the dialog reads the whole
/// call when it opens. A tool with a view of its own builds nothing from the
/// copy while that read runs: its plain fields or its provider's page would
/// be drawn first and then replaced by the view built from the whole call.
#[test]
fn a_tool_with_its_own_view_waits_while_the_whole_call_is_read() {
    let shortened: transcript::Part = serde_json::from_value(json!({
        "type":"tool", "tool":"peer_send", "status":"completed", "finishedAtMs":4000,
        "input":{"agent":"WREN", "message":"Is the gauge…"}, "inputTruncatedFields":["/message"],
        "content":"queued pmid=pm_1234567890abcdef",
    }))
    .unwrap();
    assert_eq!(choose_reading(&shortened, true), Body::Reading);
    // Once the read has answered, what is held is all there is.
    assert!(matches!(choose_reading(&shortened, false), Body::Page(..)));

    // A read whose result the chat left out, and a shell command alike.
    for tool in ["read", "bash"] {
        let unanswered: transcript::Part = serde_json::from_value(json!({
            "type":"tool", "tool":tool, "status":"completed", "finishedAtMs":4000,
            "arguments":{"path":"station.rs", "command":"date -u"}, "outputBytes":120,
        }))
        .unwrap();
        assert_eq!(choose_reading(&unanswered, true), Body::Reading, "{tool}");
        // A result cut short is as partial as a missing one.
        let mut cut = unanswered.clone();
        if let transcript::Part::Tool { content, .. } = &mut cut {
            *content = Some("1: fn main() {".into());
        }
        assert_eq!(choose_reading(&cut, true), Body::Reading, "{tool}");
    }

    // A call the chat holds whole is drawn at once.
    let whole: transcript::Part = serde_json::from_value(json!({
        "type":"tool", "tool":"peer_send", "status":"completed", "finishedAtMs":4000,
        "arguments":{"agent":"WREN", "message":"Is the gauge dry?"},
        "content":"queued pmid=pm_1234567890abcdef",
    }))
    .unwrap();
    assert!(matches!(choose_reading(&whole, true), Body::Built(_)));
    // So is a running call, which has no result yet to wait for.
    let running = tool(json!({"status":"running", "arguments":{"command":COMMAND}}));
    assert!(matches!(choose_reading(&running, true), Body::Built(_)));
    // A tool with no view of its own has nothing to wait for.
    let other: transcript::Part = serde_json::from_value(json!({
        "type":"tool", "tool":"mcp__weather__read", "status":"completed", "finishedAtMs":4000,
        "input":{"path":"station.txt"}, "inputTruncatedFields":["/path"],
    }))
    .unwrap();
    assert!(matches!(choose_reading(&other, true), Body::Page(..)));
}

/// A tool with no view of its own here may still have its provider's page.
/// Until the reads that decide the page have answered, neither the page nor
/// the call's plain fields is drawn, so the plain fields can't be drawn and
/// then replaced by the page.
#[test]
fn a_call_waits_for_its_provider_page_before_its_plain_fields() {
    let part: transcript::Part = serde_json::from_value(json!({
        "type":"tool", "tool":"edit", "status":"completed", "finishedAtMs":4000,
        "callKey":"ck_edit", "schemaPin":"tp1:edit:1", "input":{"path":"src/main.rs"},
    }))
    .unwrap();
    let raw = raw(
        &CallId {
            message: "m".into(),
            part: 0,
        },
        &part,
        None,
    )
    .unwrap();
    let choose_page = |page_reading: bool, page: Option<(Tree, Vec<Slot>)>| {
        choose(
            &Call {
                zone: crate::clock::Zone::Local,
                part: &part,
                author: None,
                raw: &raw,
                record: None,
                detail: None,
                now: 300_000,
                reading_whole: false,
                runs: runs(&part),
                counted: false,
                page_reading,
                name_of: &|_| None,
            },
            || page,
        )
    };
    assert_eq!(choose_page(true, None), Body::Reading);
    assert_eq!(choose_page(true, Some(dummy_page())), Body::Reading);
    assert!(matches!(
        choose_page(false, Some(dummy_page())),
        Body::Page(..)
    ));
    // Once the reads have answered without a page, the plain fields are the
    // call's view.
    assert!(matches!(choose_page(false, None), Body::Built(view) if view.head.is_none()));
}
