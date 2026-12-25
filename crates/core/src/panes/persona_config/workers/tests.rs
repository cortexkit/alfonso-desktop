use serde_json::{Value, json};

use super::*;
use crate::wire::worker_roles::roles;

/// A pinned `worker.roles` sample's answer, as Prefrontal's route sends it.
fn sample(text: &str) -> Vec<Contract> {
    let sample: Value = serde_json::from_str(text).unwrap();
    let body = serde_json::to_vec(&json!({"result": sample["result"]})).unwrap();
    roles(&body).unwrap()
}

fn computer_pin() -> Vec<Contract> {
    sample(include_str!(
        "../../../../../../fixtures/worker-roles-v1/computer-pin.json"
    ))
}

/// What each row shows on its right: the role, and where it was picked.
fn sides(rows: &[WorkerRow]) -> Vec<(&str, &str, Option<&str>)> {
    rows.iter()
        .map(|row| (row.title, row.role.as_str(), row.source))
        .collect()
}

/// Before the read answers, every kind is listed, none with a role.
#[test]
fn before_a_read_every_kind_is_not_read_yet() {
    let rows = worker_rows(None, false);
    assert_eq!(
        sides(&rows),
        [
            ("Masons", NOT_READ_YET, None),
            ("Sidekicks", NOT_READ_YET, None),
            ("Athena panel", NOT_READ_YET, None),
        ]
    );
    assert_eq!(
        rows[1].summary,
        "Readers that look things up and review comments. They can\u{2019}t change files."
    );
    assert!(rows.iter().all(|row| row.failed.is_none()));
}

/// A role picked for this computer is named as the Catalog names its
/// package, with its version; a built-in one says so and nothing more.
#[test]
fn a_computer_pick_is_named_with_its_version() {
    assert_eq!(
        sides(&worker_rows(Some(&computer_pin()), false)),
        [
            ("Masons", BUILT_IN, None),
            ("Sidekicks", "computer-reader 1.0.0", Some(FROM_COMPUTER)),
            ("Athena panel", BUILT_IN, None),
        ]
    );
}

#[test]
fn a_persona_pick_says_so() {
    let read = sample(include_str!(
        "../../../../../../fixtures/worker-roles-v1/persona-delegate.json"
    ));
    let rows = worker_rows(Some(&read), false);
    assert_eq!(
        sides(&rows)[1],
        ("Sidekicks", "persona-reader 1.0.0", Some(FROM_PERSONA))
    );
}

/// A role that failed its check is still named, with the line that says no
/// worker of its kind starts.
#[test]
fn a_role_that_failed_its_check_says_none_start() {
    let read = sample(include_str!(
        "../../../../../../fixtures/worker-roles-v1/invalid-pin.json"
    ));
    let rows = worker_rows(Some(&read), false);
    assert_eq!(
        sides(&rows)[0],
        ("Masons", "invalid-mason 1.0.0", Some(FROM_COMPUTER))
    );
    assert_eq!(
        rows[0].failed.as_deref(),
        Some("This role failed its check, so no mason starts. Pick another role in the Catalog.")
    );
    assert_eq!(rows[1].failed, None);
    let mut both = read.clone();
    for contract in &mut both[1..] {
        contract.state = State::Invalid;
    }
    let rows = worker_rows(Some(&both), false);
    assert_eq!(
        rows[1].failed.as_deref(),
        Some(
            "This role failed its check, so no sidekick starts. Pick another role in the Catalog."
        )
    );
    assert_eq!(
        rows[2].failed.as_deref(),
        Some(
            "This role failed its check, so no Athena panel member starts. Pick another role in the Catalog."
        )
    );
}

/// Prefrontal hasn't read the picks yet: every row says so.
#[test]
fn an_unknown_state_is_not_read_yet() {
    let read = sample(include_str!(
        "../../../../../../fixtures/worker-roles-v1/before-first-read.json"
    ));
    let rows = worker_rows(Some(&read), false);
    assert_eq!(rows, worker_rows(None, false));
}

/// An Alfonso read from another computer starts its workers there: what
/// this computer last answered isn't shown for it.
#[test]
fn an_alfonso_elsewhere_is_not_read_yet() {
    let read = computer_pin();
    assert_eq!(worker_rows(Some(&read), true), worker_rows(None, false));
}

/// A kind the answer leaves out, as a contract the app couldn't read, is
/// left out of the section; a contract this app doesn't know shows nothing.
#[test]
fn a_kind_the_answer_leaves_out_is_left_out() {
    let mut read = computer_pin();
    read.remove(1);
    let mut stranger = read[0].clone();
    stranger.contract = "prefrontal/tester@1".into();
    read.push(stranger);
    let titles: Vec<&str> = worker_rows(Some(&read), false)
        .iter()
        .map(|row| row.title)
        .collect();
    assert_eq!(titles, ["Masons", "Athena panel"]);
}

/// A package with no scope is named whole.
#[test]
fn a_package_with_no_scope_is_named_whole() {
    let mut read = computer_pin();
    read[1].role = Some(Role::Catalog {
        package: "local-reader".into(),
        version: "2.1.0".into(),
    });
    assert_eq!(
        worker_rows(Some(&read), false)[1].role,
        "local-reader 2.1.0"
    );
}
