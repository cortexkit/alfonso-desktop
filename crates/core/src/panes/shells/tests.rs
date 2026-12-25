use serde_json::{Value, json};

use super::*;
use crate::wire::shells::{self, WatchFrame};

const LIST: &str = include_str!("../../../../../fixtures/shells-v1-samples-3/list.json");
const WATCH: &str = include_str!("../../../../../fixtures/shells-v1-samples-3/watch.json");

/// The pinned list's rows: three of the Alfonso's own (one a build queued
/// for a server with no host yet), three of its worker's (one on a named
/// server) and one process no agent started.
fn rows() -> Vec<Row> {
    let list: Value = serde_json::from_str(LIST).unwrap();
    serde_json::from_value(list["reply"]["rows"].clone()).unwrap()
}

fn row(id: &str) -> Row {
    rows().into_iter().find(|row| row.task_id == id).unwrap()
}

fn ended(mut row: Row, at: u64, exit: Option<i64>, reason: &str) -> Row {
    row.state = "ended".into();
    row.ended_at_ms = Some(at);
    row.exit = exit.map(|code| shells::Exit {
        code: Some(code),
        signal: None,
    });
    row.end_reason = Some(reason.into());
    row
}

fn ids(rows: &[&Row]) -> Vec<String> {
    rows.iter().map(|row| row.task_id.clone()).collect()
}

/// The worker in the pinned samples, as Prefrontal's delegated work lists
/// it: its run id is the worker rows' `execution_id`.
fn work() -> Vec<Work> {
    serde_json::from_value(json!([
        {"type": "mason", "title": "Kitchen list: old slips", "state": "running",
         "at": null, "model": null, "note": null,
         "executions": [{"session": "bg_worker_cedar", "executionId": "bg_worker_cedar",
                         "run_ids": [], "runner": "broca", "harness":"broca"}],
         "session":{"runner":"broca","harness":"broca","session":"bg_worker_cedar"}},
        {"type": "mason", "title": "Another worker", "state": "running",
         "at": null, "model": null, "note": null,
         "executions": [{"session": "bg_other", "executionId": "bg_other",
                         "run_ids": [], "runner": "broca", "harness":"broca"}],
         "session":{"runner":"broca","harness":"broca","session":"bg_other"}}
    ]))
    .unwrap()
}

#[test]
fn each_tab_lists_only_its_holders_commands() {
    let rows = rows();
    assert_eq!(
        ids(&shown(&rows, Tab::Own)),
        [
            "bash-0123456789abcdef",
            "bash-3123456789abcdef",
            "bash-4123456789abcdef"
        ]
    );
    assert_eq!(
        ids(&shown(&rows, Tab::Workers)),
        [
            "bash-1123456789abcdef",
            "bash-2123456789abcdef",
            "bash-6123456789abcdef"
        ]
    );
    assert!(
        Tab::ALL.iter().all(|tab| !shown(&rows, *tab)
            .iter()
            .any(|row| row.holder.kind == "unattributed")),
        "a process no Fonso started is in neither tab"
    );
}

#[test]
fn commands_still_going_come_first_then_the_finished_newest_first() {
    let mut rows = rows();
    let started = |rows: &mut [Row], id: &str, at: u64| {
        rows.iter_mut()
            .find(|row| row.task_id == id)
            .unwrap()
            .started_at_ms = at;
    };
    started(&mut rows, "bash-0123456789abcdef", 1_000);
    started(&mut rows, "bash-3123456789abcdef", 3_000);
    started(&mut rows, "bash-4123456789abcdef", 2_000);
    // Two finished: the one that ended last comes first, though it started
    // earlier.
    rows.push(ended(
        row("bash-0123456789abcdef"),
        9_000,
        Some(0),
        "exited",
    ));
    rows.last_mut().unwrap().task_id = "bash-a".into();
    rows.last_mut().unwrap().started_at_ms = 100;
    rows.push(ended(
        row("bash-0123456789abcdef"),
        8_000,
        Some(1),
        "exited",
    ));
    rows.last_mut().unwrap().task_id = "bash-b".into();
    rows.last_mut().unwrap().started_at_ms = 7_000;
    assert_eq!(
        ids(&shown(&rows, Tab::Own)),
        [
            "bash-3123456789abcdef",
            "bash-4123456789abcdef",
            "bash-0123456789abcdef",
            "bash-a",
            "bash-b"
        ]
    );
}

#[test]
fn the_head_counts_the_tabs_commands_still_going() {
    let rows = rows();
    // The queued build counts: it has not ended.
    assert_eq!(head(&shown(&rows, Tab::Own)).as_deref(), Some("3 running"));
    let finished = [ended(row("bash-0123456789abcdef"), 2, Some(0), "exited")];
    assert_eq!(head(&shown(&finished, Tab::Own)), None);
    assert_eq!(head(&shown(&finished, Tab::Workers)), None);
}

#[test]
fn where_it_runs_names_this_computer_the_build_server_or_its_host() {
    assert_eq!(place(&row("bash-0123456789abcdef")), "This computer");
    assert_eq!(place(&row("bash-6123456789abcdef")), "ovh-1");
    // A job still queued names no server yet.
    assert_eq!(place(&row("bash-3123456789abcdef")), "Build server");
    let mut blank = row("bash-6123456789abcdef");
    blank.remote.as_mut().unwrap().host = Some(" ".into());
    assert_eq!(place(&blank), "Build server");
}

#[test]
fn a_finished_command_says_how_it_ended_and_a_failure_reads_in_red() {
    let at = 1_800_000_009_000;
    let local = row("bash-0123456789abcdef");
    let server = row("bash-3123456789abcdef");
    let cases = [
        (
            ended(local.clone(), at, Some(0), "exited"),
            "This computer \u{b7} exit 0",
            State::Done,
        ),
        (
            ended(server.clone(), at, Some(101), "exited"),
            "Build server \u{b7} exit 101",
            State::Failed,
        ),
        (
            ended(local.clone(), at, None, "killed"),
            "This computer \u{b7} stopped",
            State::Failed,
        ),
        (
            ended(local.clone(), at, None, "timed_out"),
            "This computer \u{b7} timed out",
            State::Failed,
        ),
        (
            ended(server.clone(), at, None, "lost"),
            "Build server",
            State::Ended,
        ),
    ];
    for (row, words, state) in cases {
        let line = line(&row, at as i64, None, None);
        assert_eq!(line.place, words);
        assert_eq!(line.state, state, "{words}");
        assert_eq!(line.failed, state == State::Failed, "{words}");
    }
    let going = line(&local, at as i64, None, None);
    assert_eq!(going.state, State::Running);
    assert!(!going.failed);
}

#[test]
fn a_running_command_reads_its_age_and_a_finished_one_its_exact_run_time() {
    let start: u64 = 1_800_000_000_000;
    let running = row("bash-0123456789abcdef");
    assert_eq!(time(&running, (start + 30_000) as i64), "now");
    assert_eq!(time(&running, (start + 19 * 60_000 + 5_000) as i64), "19m");
    let after = |ms: u64| {
        time(
            &ended(running.clone(), start + ms, Some(0), "exited"),
            i64::MAX,
        )
    };
    assert_eq!(after(41_000), "41s");
    assert_eq!(after(6 * 60_000 + 59_000), "6m");
    assert_eq!(after(2 * 3_600_000 + 5 * 60_000), "2h 5m");
    assert_eq!(after(3_600_000), "1h");
}

#[test]
fn a_row_reads_its_description_or_its_command_on_one_line() {
    let row_words = line(&row("bash-0123456789abcdef"), 1_800_000_000_000, None, None);
    assert_eq!(row_words.description, "Run focused tests");
    assert_eq!(row_words.command, "TOKEN=<REDACTED_SECRET> cargo test");
    let mut bare = row("bash-0123456789abcdef");
    bare.title = None;
    bare.command = Some("for i in 1 2 3\ndo echo $i\ndone".into());
    let bare = line(&bare, 1_800_000_000_000, None, None);
    assert_eq!(bare.description, "for i in 1 2 3 do echo $i done");
    assert_eq!(bare.command, bare.description);
    assert_eq!(
        bare.label,
        "for i in 1 2 3 do echo $i done, running, now, This computer"
    );
}

#[test]
fn a_workers_row_names_its_delegated_work_only_when_held() {
    let worker = row("bash-6123456789abcdef");
    let work = work();
    let words = line(&worker, 1_800_000_000_000, Some(&work), None);
    assert_eq!(words.worker.as_deref(), Some("Kitchen list: old slips"));
    assert_eq!(
        words.label,
        "Run remote integration tests, Kitchen list: old slips, running, now, ovh-1"
    );
    assert_eq!(line(&worker, 0, None, None).worker, None);
    assert_eq!(line(&worker, 0, Some(&work[1..]), None).worker, None);
    // The Alfonso's own row names no worker.
    assert_eq!(
        line(&row("bash-0123456789abcdef"), 0, Some(&work), None).worker,
        None
    );
}

#[test]
fn a_workers_command_needs_its_own_registered_chat() {
    let rows = rows();
    let row = rows
        .iter()
        .find(|r| r.task_id == "bash-1123456789abcdef")
        .unwrap();
    let mut work = work();
    work[0].executions[0].runner = Some("thalamus-harness".into());
    work[0].executions[0].harness = Some("antigravity".into());
    let registered = work[0].session.as_mut().unwrap();
    registered.runner = "thalamus-harness".into();
    registered.harness = "antigravity".into();
    assert_eq!(
        chat(row, None, &work),
        Some(("antigravity".into(), "bg_worker_cedar".into()))
    );
    work[0].session.as_mut().unwrap().session = "new-session".into();
    assert_eq!(chat(row, None, &work), None);
    work[0].session = None;
    assert_eq!(chat(row, None, &work), None);
}

#[test]
fn a_rows_chat_is_its_alfonsos_own_or_its_workers_session() {
    let home = ("opencode".to_owned(), "session-alf".to_owned());
    let work = work();
    assert_eq!(
        chat(&row("bash-0123456789abcdef"), Some(&home), &work),
        Some(home.clone())
    );
    // A command from a session the Alfonso has since left can't be named.
    let other = ("opencode".to_owned(), "session-new".to_owned());
    assert_eq!(
        chat(&row("bash-0123456789abcdef"), Some(&other), &work),
        None
    );
    assert_eq!(
        chat(&row("bash-1123456789abcdef"), None, &work),
        Some(("broca".to_owned(), "bg_worker_cedar".to_owned()))
    );
    assert_eq!(chat(&row("bash-1123456789abcdef"), None, &work[1..]), None);
    assert_eq!(
        chat(&row("bash-5123456789abcdef"), Some(&home), &work),
        None
    );
}

#[test]
fn the_pane_waits_for_the_watch_and_says_why_it_cant_list() {
    let mut listed = Listed::default();
    assert_eq!(body(None, None, false, Tab::Own), Body::Line(READING));
    let sample: Value = serde_json::from_str(WATCH).unwrap();
    let frame = |at: usize| {
        shells::watch_frame(&serde_json::to_vec(&sample["reply"][at]).unwrap()).unwrap()
    };
    listed.apply(frame(0));
    assert_eq!(
        body(Some(&listed), None, false, Tab::Own),
        Body::Line(READING),
        "a list half read is not shown, nor taken for an empty one"
    );
    listed.apply(frame(1));
    assert!(
        matches!(body(Some(&listed), None, false, Tab::Own), Body::Rows(rows) if rows.len() == 2)
    );
    let unreachable = "Agent Foundational Toolkit can\u{2019}t be reached right now.";
    assert_eq!(
        body(Some(&listed), Some(unreachable), false, Tab::Own),
        Body::Line(unreachable)
    );
    assert_eq!(
        body(None, Some(unreachable), true, Tab::Own),
        Body::Line(ELSEWHERE)
    );
    // The last resync lists one of the Alfonso's own commands and none of
    // its workers'.
    listed.apply(frame(7));
    assert!(
        matches!(body(Some(&listed), None, false, Tab::Own), Body::Rows(rows) if rows.len() == 1)
    );
    assert_eq!(
        body(Some(&listed), None, false, Tab::Workers),
        Body::Empty(Tab::Workers.empty())
    );
    let unread = WatchFrame::Unreachable {
        reason: unreachable.into(),
    };
    assert!(!listed.apply(unread), "the note is not a row");
}

#[test]
fn the_empty_tab_says_no_commands_in_the_last_hour() {
    for tab in Tab::ALL {
        let empty = tab.empty();
        assert_eq!(empty.title, "No commands in the last hour");
        assert_eq!(empty.short, "No commands in the last hour.");
    }
    assert_eq!(
        Tab::Own.empty().line,
        "Commands this Fonso runs show here until an hour after they end."
    );
    assert_eq!(
        Tab::Workers.empty().line,
        "Commands its workers run show here until an hour after they end."
    );
}

#[test]
fn the_switch_names_its_tabs_in_order() {
    assert_eq!(Tab::ALL.map(Tab::words), ["Its own", "Its workers"]);
    for tab in Tab::ALL {
        assert_eq!(Tab::at(tab.index()), tab);
        assert_eq!(tab.other().other(), tab);
        assert_ne!(tab.other(), tab);
    }
    assert_eq!(Tab::default(), Tab::Own);
}

fn message(id: &str, at: Option<i64>, calls: &[&str]) -> Message {
    let parts: Vec<Value> = calls
        .iter()
        .map(|call| json!({"type": "tool", "tool": "bash", "status": "completed", "callId": call}))
        .collect();
    let mut message: Message = serde_json::from_value(json!({
        "messageId": id, "ordinal": 1, "role": "assistant", "parts": parts
    }))
    .unwrap();
    message.created_at_ms = at;
    message
}

/// AFT keeps a call's key as the bare tool call id, or, for an OpenCode
/// chat, as `<message id>/<tool call id>`; either finds the call, and only
/// in its own message.
#[test]
fn a_call_is_found_by_either_form_of_its_key() {
    let messages = [
        message("msg-a", Some(1), &["read-1"]),
        message("msg-b", Some(2), &["other", "toolu_1"]),
    ];
    let found =
        |key| find_call(&messages, key).map(|(message, at, _)| (message.message_id.clone(), at));
    assert_eq!(found("toolu_1"), Some(("msg-b".into(), 1)));
    assert_eq!(found("msg-b/toolu_1"), Some(("msg-b".into(), 1)));
    assert_eq!(found("msg-a/toolu_1"), None);
    assert_eq!(found("toolu_2"), None);
}

#[test]
fn a_call_not_found_reads_back_past_its_commands_start_then_is_gone() {
    use crate::wire::transcript::Before;
    let started = 5_000;
    let mut transcript = Transcript::default();
    transcript.messages = vec![message("msg-b", Some(9_000), &["other"])];
    transcript.older = Some(Before::Ordinal(1));
    // Until the newest page has arrived, nothing is decided.
    assert_eq!(seek(&transcript, started), Seek::Wait);
    transcript.readable = Readable::Ready;
    transcript.state = Reading::Live;
    assert_eq!(seek(&transcript, started), Seek::ReadOlder);
    transcript.reading_older = true;
    assert_eq!(seek(&transcript, started), Seek::Wait);
    transcript.reading_older = false;
    transcript.older_error = Some("Chat Views can\u{2019}t be reached right now.".into());
    assert_eq!(
        seek(&transcript, started),
        Seek::Wait,
        "a failed page is not read again round after round"
    );
    transcript.older_error = None;
    // A page reaching back before the command started ends the search.
    transcript
        .messages
        .insert(0, message("msg-a", Some(4_000), &["read-1"]));
    assert_eq!(seek(&transcript, started), Seek::Gone);
    // So does a chat with nothing older.
    transcript.messages.remove(0);
    transcript.older = None;
    assert_eq!(seek(&transcript, started), Seek::Gone);
}
