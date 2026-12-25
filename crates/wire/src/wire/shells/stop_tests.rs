//! `shells.stop` against AFT's tagged samples
//! (`fixtures/shells-v1-samples-3/stop.json`).

use serde_json::json;

use super::*;
use crate::wire::{Reach, request};

const STOP: &str = include_str!("../../../../../fixtures/shells-v1-samples-3/stop.json");
const LIST: &str = include_str!("../../../../../fixtures/shells-v1-samples-3/list.json");

/// The tagged exchanges as AFT recorded them.
fn exchanges() -> Vec<Value> {
    serde_json::from_str(STOP).expect("stop samples decode")
}

/// The bare answer of the exchange whose outcome is `result`.
fn reply(result: &str) -> Value {
    exchanges()
        .into_iter()
        .find_map(|exchange| {
            (exchange["reply"]["result"] == result).then(|| exchange["reply"].clone())
        })
        .unwrap_or_else(|| panic!("no stop sample with result {result}"))
}

/// The method and request of the exchange whose outcome is `result`.
fn recorded(result: &str) -> (Value, Value) {
    exchanges()
        .into_iter()
        .find_map(|exchange| {
            (exchange["reply"]["result"] == result)
                .then(|| (exchange["method"].clone(), exchange["request"].clone()))
        })
        .unwrap_or_else(|| panic!("no stop sample with result {result}"))
}

/// The sample as the management route sends it, wrapped in its success
/// body.
fn wrapped(reply: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": reply})).unwrap()
}

#[test]
fn the_stop_goes_to_afts_local_route_with_only_the_task_id() {
    let task = "bash-3f2a9c1d0e4b7a65";
    let (target, _, body) = request(Op::ShellsStop, &stop_params(task));
    let subc_protocol::RouteTarget::ManagementSurface { module_id } = target else {
        panic!("expected the management route")
    };
    assert_eq!(module_id, "aft");
    assert_eq!(Op::ShellsStop.reach(), Reach::ThisComputer);
    let (method, request) = recorded("stopped");
    assert_eq!(method.as_str(), Some("shells.stop"));
    assert_eq!(request["task_id"].as_str(), Some(task));
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({"method": method, "params": {"task_id": request["task_id"]}})
    );
}

/// Each answer decodes from the route's wrapped body and from the bare
/// answer the samples write. Only `not_found` carries no row.
#[test]
fn every_contract_answer_decodes_wrapped_or_bare() {
    for (result, whole_row) in [
        (Stopped::Stopped, true),
        (Stopped::AlreadyFinished, true),
        (Stopped::Pending, true),
        (Stopped::Unconfirmed, true),
        (Stopped::NotFound, false),
    ] {
        let answer = reply(match result {
            Stopped::Stopped => "stopped",
            Stopped::AlreadyFinished => "already_finished",
            Stopped::Pending => "stop_pending",
            Stopped::Unconfirmed => "stop_unconfirmed",
            Stopped::NotFound => "not_found",
        });
        for body in [wrapped(&answer), serde_json::to_vec(&answer).unwrap()] {
            let decoded = stop_answer(&body);
            assert!(decoded.is_ok(), "{answer} did not decode: {decoded:?}");
            let decoded = decoded.unwrap();
            assert_eq!(decoded.result, result, "{answer}");
            assert_eq!(decoded.row.is_some(), whole_row, "{answer}");
        }
    }
}

#[test]
fn a_stopped_row_says_a_person_stopped_it() {
    let row = stop_answer(&wrapped(&reply("stopped")))
        .unwrap()
        .row
        .unwrap();
    assert_eq!(row.task_id, "bash-3f2a9c1d0e4b7a65");
    assert_eq!(row.revision, 2);
    assert_eq!(row.stopped_by.as_deref(), Some("person"));
    assert!(row.stopped_by_person());
    assert_eq!(row.end_reason.as_deref(), Some("killed"));
    assert_eq!(row.ending(), Some(Ending::Code(137)));
    assert!(!row.stop_unconfirmed());
}

#[test]
fn a_lost_row_a_person_stopped_is_an_unconfirmed_stop() {
    let row = stop_answer(&wrapped(&reply("stop_unconfirmed")))
        .unwrap()
        .row
        .unwrap();
    assert!(row.stop_unconfirmed());
    assert_eq!(row.ending(), Some(Ending::Unknown));
    let mut killed = (*row).clone();
    killed.end_reason = Some("killed".into());
    assert!(!killed.stop_unconfirmed());
}

/// Rows from before Stop carry no `stopped_by`, and read as no one's stop.
#[test]
fn rows_without_stopped_by_are_no_ones_stop() {
    let list: Value = serde_json::from_str(LIST).unwrap();
    let rows: Vec<Row> = serde_json::from_value(list["reply"]["rows"].clone()).unwrap();
    assert!(!rows.is_empty());
    assert!(rows.iter().all(|row| row.stopped_by.is_none()));
    assert!(rows.iter().all(|row| !row.stopped_by_person()));
}

#[test]
fn an_answer_row_is_taken_in_only_when_newer() {
    let mut listed = Listed::default();
    let row = *stop_answer(&wrapped(&reply("stopped")))
        .unwrap()
        .row
        .unwrap();
    let mut older = row.clone();
    older.revision = 1;
    older.state = "running".into();
    assert!(listed.upsert(older.clone()));
    assert!(listed.upsert(row.clone()));
    assert!(!listed.upsert(older));
    assert_eq!(listed.rows().to_vec(), vec![row]);
}
