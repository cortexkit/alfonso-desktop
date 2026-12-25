//! A bash call's own command row, from the shell module (AFT), says how the
//! command went, whatever the runner says of the call; while that row is
//! still awaited, the call shows no ending of the runner's at all.

use super::*;

const SESSION: &str = "ses_ff62ce462ffe6w3gKG1wPcHK6N";
const MESSAGE: &str = "msg_Example000000000000000002";
const CALL: &str = "toolu_Example0000000000COUNTIN";
const COUNTING: &str = "bash-000000000000001c";
const COUNT: &str = r#"for i in $(seq 1 30); do echo "count $i"; sleep 1; done"#;
const STARTED: u64 = 1_796_748_465_401;
const ENDED: u64 = 1_796_748_495_982;
/// The hand-off AFT gives a foreground command that a person's message
/// detached, as the call's result.
const HANDED: &str = "Foreground bash is running in background as bash-000000000000001c. A completion reminder will be delivered automatically.\nDetached because a user message arrived.";

/// The call as the runner ended it: failed, with the hand-off as its result.
fn detached() -> transcript::Part {
    tool(json!({
        "arguments":{"command":COUNT,"description":"Count to thirty"},
        "callId":CALL, "status":"error", "isError":true, "content":HANDED,
        "startedAtMs":STARTED, "finishedAtMs":STARTED + 2_000,
    }))
}

/// The record AFT writes when a command starts. A hand-off adds its phase;
/// this one has none, as AFT left it when the person's message detached it.
fn started() -> Record {
    Record {
        record: Some(json!({"command":COUNT, "description":"Count to thirty", "workdir":"/work"})),
        completion: None,
        detail: false,
    }
}

/// The call's row as AFT lists it: the first row of AFT's recorded
/// `shells.watch` sample, with the ids, times and holder of the command
/// that counted to thirty.
fn row(state: &str) -> shells::Row {
    let capture: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/shells-v1-samples-3/running-watch.json"
    ))
    .unwrap();
    let mut row = capture["reply"][0]["rows"][0].clone();
    for (name, value) in [
        ("task_id", json!(COUNTING)),
        ("session", json!(SESSION)),
        ("call_id", json!(format!("{MESSAGE}/{CALL}"))),
        (
            "holder",
            json!({"kind":"agent","agent_id":"agent_0c1f7a52"}),
        ),
        ("title", json!("Count to thirty")),
        ("command", json!(COUNT)),
        ("state", json!(state)),
        ("started_at_ms", json!(STARTED)),
    ] {
        row[name] = value;
    }
    let row: shells::Row = serde_json::from_value(row).unwrap();
    assert!(
        row.matches(SESSION, MESSAGE, CALL),
        "the row is the call's own"
    );
    row
}

fn ended(exit: Option<i64>, reason: &str) -> shells::Row {
    let mut row = row("ended");
    row.ended_at_ms = Some(ENDED);
    row.exit = exit.map(|code| shells::Exit {
        code: Some(code),
        signal: None,
    });
    row.end_reason = Some(reason.into());
    row
}

fn view_of(part: &transcript::Part, shell: Option<aft::ShellRow<'_>>) -> View {
    let Body::Built(view) = choose_with_live(part, Some(&started()), None, shell, || None) else {
        panic!("a command did not build a view");
    };
    view
}

fn held<'a>(row: &'a shells::Row, printed: &'a str) -> Option<aft::ShellRow<'a>> {
    Some(aft::ShellRow::Held(aft::LiveShell { row, text: printed }))
}

fn says_failed(view: &View) -> bool {
    view.head
        .as_ref()
        .and_then(|head| head.outcome.as_ref())
        .is_some_and(|outcome| outcome.label == "Failed" || outcome.tone == Tone::Danger)
        || view.parts.iter().any(|part| {
            matches!(part, Part::State { kind: StateKind::Failed, .. })
                || matches!(part, Part::State { words, .. } if words.contains("failed") || words.contains("Failed"))
        })
}

#[test]
fn with_no_row_a_detached_call_keeps_what_the_runner_says() {
    let view = view_of(&detached(), None);
    assert_eq!(outcome(&view), ("Failed", Tone::Danger, false));
    assert!(says_failed(&view));
}

#[test]
fn while_its_row_is_awaited_a_call_says_neither_failed_nor_done() {
    let view = view_of(&detached(), Some(aft::ShellRow::Awaited));
    assert!(
        view.head.as_ref().unwrap().outcome.is_none(),
        "the head shows no ending until the row says one"
    );
    assert!(!says_failed(&view), "{view:?}");
    assert!(
        !view
            .parts
            .iter()
            .any(|part| matches!(part, Part::State { .. }))
    );
    assert_eq!(
        outputs(&view),
        [COUNT, HANDED],
        "the command and the result still show"
    );

    let running = tool(json!({
        "arguments":{"command":COUNT}, "callId":CALL, "status":"running", "startedAtMs":STARTED,
    }));
    let view = view_of(&running, Some(aft::ShellRow::Awaited));
    assert!(
        outcome(&view).2,
        "a running call still runs while its row is awaited"
    );
}

#[test]
fn the_row_of_the_calls_own_command_says_how_it_ended() {
    for (row, badge, tone) in [
        (ended(Some(0), "exited"), "Exit 0", Tone::Muted),
        (ended(Some(2), "exited"), "Exit 2", Tone::Danger),
        (ended(None, "killed"), "Stopped", Tone::Danger),
        (ended(None, "timed_out"), "Timed out", Tone::Danger),
    ] {
        let view = view_of(&detached(), held(&row, ""));
        assert_eq!(outcome(&view), (badge, tone, false), "{row:?}");
        assert_eq!(
            outputs(&view),
            [COUNT, HANDED],
            "an ended call's own result stays its output"
        );
    }
    let done = view_of(&detached(), held(&ended(Some(0), "exited"), ""));
    assert!(!says_failed(&done), "{done:?}");
}

#[test]
fn a_running_row_shows_what_the_command_printed_not_the_hand_off() {
    let row = row("running");
    let printed = "count 1\ncount 2\n";
    let view = view_of(&detached(), held(&row, printed));
    assert!(outcome(&view).2, "the command still runs");
    assert!(!says_failed(&view), "{view:?}");
    assert_eq!(outputs(&view), [COUNT, printed]);
    assert!(view.parts.iter().any(
        |part| matches!(part, Part::Caption { label, facts, .. } if label == "OUTPUT" && facts.iter().any(|fact| fact == "2 lines so far"))
    ));
}

#[test]
fn a_row_with_another_task_than_the_hand_off_named_does_not_decide() {
    // With no record, the hand-off's first line names the task the call
    // moved to; a row of another task is not that command's.
    let part = detached();
    let mut other = ended(Some(2), "exited");
    other.task_id = "bash-0000000000000001".into();
    let Body::Built(view) = choose_with_live(&part, None, None, held(&other, ""), || None) else {
        panic!("a command did not build a view");
    };
    assert_eq!(outcome(&view), ("Running", Tone::Muted, true));
}
