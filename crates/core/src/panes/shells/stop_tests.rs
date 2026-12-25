//! Stop on a Shells row: what each of AFT's answers to `shells.stop` leaves
//! the row showing, and the words of a stop that didn't go through.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::wire::shells::{self, StopAnswer, Stopped};

const LIST: &str = include_str!("../../../../../fixtures/shells-v1-samples-3/list.json");
const STOP: &str = include_str!("../../../../../fixtures/shells-v1-samples-3/stop.json");

/// The tagged answer whose outcome is `result`, as AFT writes it bare.
fn sample_reply(result: &str) -> Value {
    serde_json::from_str::<Vec<Value>>(STOP)
        .expect("stop samples decode")
        .into_iter()
        .find_map(|exchange| {
            (exchange["reply"]["result"] == result).then(|| exchange["reply"].clone())
        })
        .unwrap_or_else(|| panic!("no stop sample with result {result}"))
}

/// The tagged answer whose outcome is `result`, decoded as the app holds it.
fn sample_answer(result: &str) -> StopAnswer {
    let reply = sample_reply(result);
    shells::stop_answer(&serde_json::to_vec(&reply).unwrap()).unwrap()
}

/// The command's module as the person reads it in these tests.
const MODULE: &str = "Agent File Tools";

/// A pinned row: `bash-0…` runs on this computer, `bash-6…` on one named
/// build server, and `bash-3…` waits for a server that has no name yet.
fn row(id: &str) -> Row {
    let list: Value = serde_json::from_str(LIST).unwrap();
    serde_json::from_value::<Vec<Row>>(list["reply"]["rows"].clone())
        .unwrap()
        .into_iter()
        .find(|row| row.task_id == id)
        .unwrap()
}

/// `row` as AFT ends it after the person's stop: killed with `exit`, or
/// lost with no exit when `reason` is `lost`.
fn stopped(mut row: Row, reason: &str, exit: Option<i64>) -> Row {
    row.revision += 1;
    row.state = "ended".into();
    row.ended_at_ms = Some(row.started_at_ms + 12_000);
    row.exit = exit.map(|code| shells::Exit {
        code: Some(code),
        signal: None,
    });
    row.end_reason = Some(reason.into());
    row.stopped_by = Some("person".into());
    row
}

fn answer(result: &str, row: Option<&Row>) -> StopAnswer {
    let mut answer = json!({"result": result});
    if let Some(row) = row {
        answer["row"] = row_json(row);
    }
    shells::stop_answer(&serde_json::to_vec(&json!({"result": answer})).unwrap()).unwrap()
}

/// `row` as AFT's watch writes it.
fn row_json(row: &Row) -> Value {
    let list: Value = serde_json::from_str(LIST).unwrap();
    let mut written = list["reply"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|written| written["task_id"] == row.task_id.as_str())
        .unwrap()
        .clone();
    written["revision"] = json!(row.revision);
    written["state"] = json!(row.state);
    written["ended_at_ms"] = json!(row.ended_at_ms);
    written["exit"] = json!(row.exit.as_ref().map(|exit| json!({"code": exit.code})));
    written["end_reason"] = json!(row.end_reason);
    written["stopped_by"] = json!(row.stopped_by);
    written
}

fn refused(refusal: Value) -> Result<Vec<u8>, CallError> {
    Err(CallError::Module(serde_json::from_value(refusal).unwrap()))
}

#[test]
fn a_running_command_offers_stop_and_an_ended_one_none() {
    let running = row("bash-0123456789abcdef");
    let words = line(&running, 0, None, None);
    assert_eq!(words.stop, Some(StopControl::Ready));
    assert_eq!(words.under, None);
    assert!(Stops::default().offered(&running));
    let queued = row("bash-3123456789abcdef");
    assert_eq!(line(&queued, 0, None, None).stop, Some(StopControl::Ready));
    let mut ended = running.clone();
    ended.state = "ended".into();
    ended.exit = Some(shells::Exit {
        code: Some(0),
        signal: None,
    });
    assert_eq!(line(&ended, 0, None, None).stop, None);
    assert!(!Stops::default().offered(&ended));
}

#[test]
fn the_press_names_the_one_command_it_stops() {
    let operation = stop_operation("bash-0123456789abcdef");
    assert_eq!(operation.kind, "shells.stop");
    assert_eq!(operation.target, "bash-0123456789abcdef");
    assert_ne!(stop_operation("bash-1123456789abcdef"), operation);
    assert_ne!(
        stop_hold_key("bash-0123456789abcdef"),
        stop_hold_key("bash-1123456789abcdef")
    );
}

/// From the press until its answer, the square dims and takes no press,
/// and the place says the stop is on its way: on the build server by name
/// when it has one.
#[test]
fn a_stop_on_its_way_dims_stop_and_says_where_it_stops() {
    let mut stops = Stops::default();
    for (id, place) in [
        ("bash-0123456789abcdef", "Stopping\u{2026}"),
        ("bash-6123456789abcdef", "Stopping on ovh-1\u{2026}"),
        ("bash-3123456789abcdef", "Stopping\u{2026}"),
    ] {
        let running = row(id);
        stops.begin(id);
        assert!(!stops.offered(&running));
        let words = line(&running, 0, None, stops.of(id));
        assert_eq!(words.stop, Some(StopControl::Stopping), "{id}");
        assert!(!words.stop.unwrap().accepts_press());
        assert_eq!(words.place, place, "{id}");
        assert_eq!(words.state, State::Running);
        assert!(words.label.contains(place));
    }
}

#[test]
fn stopped_moves_the_row_to_the_ended_commands_stopped_by_you() {
    let mut stops = Stops::default();
    let running = row("bash-0123456789abcdef");
    let task = running.task_id.clone();
    stops.begin(&task);
    let ended = stopped(running.clone(), "killed", Some(137));
    let taken = stops
        .answer(&task, Ok(answer("stopped", Some(&ended))))
        .unwrap();
    assert_eq!(taken, ended);
    assert_eq!(stops.of(&task), None);
    let words = line(&taken, 0, None, stops.of(&task));
    assert_eq!(words.state, State::Ended);
    assert_eq!(words.place, STOPPED_BY_YOU);
    assert_eq!(words.place, "Stopped by you");
    assert!(!words.failed);
    assert_eq!(words.stop, None);
    assert_eq!(words.under, None);
    assert_eq!(words.time, "12s");
    let mut listed = shells::Listed::default();
    for row in [row("bash-0123456789abcdef"), ended.clone()] {
        listed.upsert(row);
    }
    assert_eq!(listed.rows(), std::slice::from_ref(&ended));
}

/// A row a person stopped reads "Stopped by you" whatever ended it: a
/// command that exited on its own just as the stop landed still carries
/// who stopped it.
#[test]
fn stopped_by_person_reads_stopped_by_you_whatever_ended_it() {
    for (reason, exit) in [("killed", Some(137)), ("exited", Some(0)), ("lost", None)] {
        let ended = stopped(row("bash-6123456789abcdef"), reason, exit);
        let words = line(&ended, 0, None, None);
        assert_eq!(words.place, "Stopped by you", "{reason}");
        assert_eq!(words.state, State::Ended, "{reason}");
        assert!(!words.failed, "{reason}");
    }
    // The tagged sample's own row runs a second before it ends.
    let sample = sample_answer("stopped");
    let words = line(sample.row.as_ref().unwrap(), 0, None, None);
    assert_eq!(words.place, "Stopped by you");
    assert_eq!(words.time, "1s");
}

#[test]
fn already_finished_shows_the_commands_own_end_and_no_error() {
    let mut stops = Stops::default();
    let task = "bash-0123456789abcdef";
    stops.begin(task);
    let mut ended = row(task);
    ended.revision += 1;
    ended.state = "ended".into();
    ended.ended_at_ms = Some(ended.started_at_ms + 3_000);
    ended.exit = Some(shells::Exit {
        code: Some(0),
        signal: None,
    });
    ended.end_reason = Some("exited".into());
    let taken = stops
        .answer(task, Ok(answer("already_finished", Some(&ended))))
        .unwrap();
    assert_eq!(stops.of(task), None);
    let words = line(&taken, 0, None, stops.of(task));
    assert_eq!(words.state, State::Done);
    assert_eq!(words.place, "This computer \u{b7} exit 0");
    assert_eq!(words.under, None);
    assert_eq!(words.stop, None);
}

/// A build server's job not confirmed stopped within AFT's wait stays
/// dimmed and says where it stops until the watch shows it ended.
#[test]
fn a_build_servers_pending_stop_waits_for_the_watch() {
    let mut stops = Stops::default();
    let running = row("bash-6123456789abcdef");
    let task = running.task_id.clone();
    stops.begin(&task);
    let mut still = running.clone();
    still.revision += 1;
    let taken = stops
        .answer(&task, Ok(answer("stop_pending", Some(&still))))
        .unwrap();
    assert!(taken.in_progress());
    assert_eq!(stops.of(&task), Some(&Asked::Stopping));
    let words = line(&taken, 0, None, stops.of(&task));
    assert_eq!(words.place, "Stopping on ovh-1\u{2026}");
    assert_eq!(words.stop, Some(StopControl::Stopping));
    // The tagged sample gives the full running row, which the list takes in
    // while the stop stays on its way.
    let mut other = Stops::default();
    other.begin("bash-6123456789abcdef");
    let sample = sample_answer("stop_pending");
    assert_eq!(sample.result, Stopped::Pending);
    let taken = other
        .answer("bash-6123456789abcdef", Ok(sample))
        .expect("the pending row is taken in");
    assert_eq!(taken.task_id, "bash-6123456789abcdef");
    assert!(taken.in_progress());
    assert_eq!(other.of("bash-6123456789abcdef"), Some(&Asked::Stopping));
    // The watch ends the row: its own words take over, and the stop goes.
    let ended = stopped(taken, "killed", None);
    assert!(stops.settle(|id| id == ended.task_id));
    assert_eq!(stops.of(&task), None);
    let words = line(&ended, 0, None, stops.of(&task));
    assert_eq!(words.place, "Stopped by you");
    assert_eq!(words.stop, None);
}

/// A command on this computer answers `stop_pending` when an earlier kill,
/// such as the agent's own, hasn't settled: plain "Stopping…", with no
/// machine named, until the watch ends the row.
#[test]
fn a_local_pending_stop_says_stopping_with_no_machine() {
    let mut stops = Stops::default();
    let running = row("bash-0123456789abcdef");
    let task = running.task_id.clone();
    stops.begin(&task);
    let taken = stops
        .answer(&task, Ok(answer("stop_pending", Some(&running))))
        .unwrap();
    let words = line(&taken, 0, None, stops.of(&task));
    assert_eq!(words.place, "Stopping\u{2026}");
    assert_eq!(words.stop, Some(StopControl::Stopping));
    assert!(!stops.offered(&taken));
    assert!(!stops.settle(|_| false));
    assert_eq!(stops.of(&task), Some(&Asked::Stopping));
}

/// AFT couldn't confirm the command stopped: it ends it as lost, the row
/// moves to the ended commands with a red line under it, and Stop isn't
/// offered again.
#[test]
fn an_unconfirmed_stop_ends_the_row_with_its_line_and_no_stop() {
    let mut stops = Stops::default();
    let running = row("bash-0123456789abcdef");
    let task = running.task_id.clone();
    stops.begin(&task);
    let lost = stopped(running, "lost", None);
    let taken = stops
        .answer(&task, Ok(answer("stop_unconfirmed", Some(&lost))))
        .unwrap();
    assert_eq!(stops.of(&task), None);
    let words = line(&taken, 0, None, stops.of(&task));
    assert_eq!(words.under, Some(Under::Unconfirmed));
    assert_eq!(
        words.under.as_ref().unwrap().words(),
        "Couldn\u{2019}t confirm it stopped. It may still be running."
    );
    assert_eq!(words.stop, None);
    assert!(!stops.offered(&taken));
    assert_eq!(words.state, State::Ended);
    assert_eq!(words.place, "Stopped by you");
    assert!(words.label.ends_with(UNCONFIRMED));
    let shown = shown(std::slice::from_ref(&taken), Tab::Own);
    assert!(!shown[0].in_progress());
}

/// AFT never signals a process it can't prove is its own, so `not_found`
/// can come for a row the watch still shows running: the row stays as the
/// watch shows it, Stop is still offered, and the reason shows under it.
#[test]
fn not_found_keeps_the_running_row_with_stop_and_says_why() {
    let mut stops = Stops::default();
    let running = row("bash-0123456789abcdef");
    let task = running.task_id.clone();
    stops.begin(&task);
    let sample = sample_answer("not_found");
    assert_eq!(sample.result, Stopped::NotFound);
    assert_eq!(stops.answer(&task, Ok(sample)), None);
    let words = line(&running, 0, None, stops.of(&task));
    assert_eq!(words.stop, Some(StopControl::Ready));
    assert!(stops.offered(&running));
    assert_eq!(words.place, "This computer");
    let under = words.under.unwrap();
    assert_eq!(
        under.words(),
        "Couldn\u{2019}t stop it. This computer doesn\u{2019}t hold this command any more."
    );
    // A second press clears the reason while that stop is on its way.
    stops.begin(&task);
    assert_eq!(line(&running, 0, None, stops.of(&task)).under, None);
}

#[test]
fn a_refused_stop_keeps_the_row_and_says_why_in_words() {
    let module = MODULE;
    for (refusal, words) in [
        (
            json!({"code": "operator_carrier_required", "message": "not the desktop"}),
            "Couldn\u{2019}t stop it. This computer didn\u{2019}t let this app stop commands."
                .to_owned(),
        ),
        (
            json!({"code": "shells_read_only", "message": "read only"}),
            "Couldn\u{2019}t stop it. This computer didn\u{2019}t let this app stop commands."
                .to_owned(),
        ),
        (
            json!({"code": "invalid_request", "message": "task_id is missing"}),
            format!("Couldn\u{2019}t stop it. {module} didn\u{2019}t understand the request."),
        ),
        (
            json!({"code": "unknown_method", "message": "no shells.stop"}),
            format!(
                "Couldn\u{2019}t stop it. {module} on this computer can\u{2019}t stop commands yet."
            ),
        ),
        (
            json!({"code": "something_else", "message": "no"}),
            format!("Couldn\u{2019}t stop it. {module} refused."),
        ),
        (
            json!({"code": "busy", "message": "busy", "detail": {"class": "transient"}}),
            crate::wire::BUSY_WRITE.to_owned(),
        ),
    ] {
        let mut stops = Stops::default();
        let running = row("bash-0123456789abcdef");
        stops.begin(&running.task_id);
        let outcome = stop_outcome(refused(refusal.clone()), module);
        assert_eq!(stops.answer(&running.task_id, outcome), None);
        let line = line(&running, 0, None, stops.of(&running.task_id));
        assert_eq!(line.under, Some(Under::Failed(words.clone())), "{refusal}");
        assert_eq!(line.stop, Some(StopControl::Ready));
        assert!(!words.contains("AFT"));
    }
}

#[test]
fn an_unanswered_or_unreadable_stop_says_so() {
    let unanswered = stop_outcome(
        Err(CallError::NotSent("reply channel closed".into())),
        MODULE,
    )
    .unwrap_err();
    assert!(unanswered.starts_with("Couldn\u{2019}t stop it. Agent File Tools "));
    let unreadable =
        stop_outcome(Ok(b"{\"result\": {\"result\": 7}}".to_vec()), MODULE).unwrap_err();
    assert_eq!(
        unreadable,
        "Couldn\u{2019}t stop it. Agent File Tools\u{2019}s answer couldn\u{2019}t be read."
    );
    let not_found = serde_json::to_vec(&sample_reply("not_found")).unwrap();
    let answered = stop_outcome(Ok(not_found), MODULE).unwrap();
    assert_eq!(answered.result, Stopped::NotFound);
}

/// The module is named as the catalog names it, never by its id.
#[test]
fn the_module_is_named_for_the_person() {
    let name = module_name(&crate::wire::health::ModuleNames::default());
    assert!(!name.is_empty());
    assert_ne!(name, "aft");
}
