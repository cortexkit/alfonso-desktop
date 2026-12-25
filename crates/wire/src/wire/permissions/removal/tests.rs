use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::super::recorded::recording;
use super::super::shared::tests::{frozen, listed, row_of};
use super::super::{Grant, Removal, Removing};
use super::*;

const LOCAL: &str = "0000000000000000000000000000000a";
const JUNIPER: &str = "0000000000000000000000000000000b";

/// The one row of a list of `rows`, read.
fn one(row: Value) -> Grant {
    let (mut rows, _) = listed(vec![row]);
    rows.remove(0)
}

/// A row's removal on every computer.
fn everywhere(grant: &Grant) -> Removal {
    match grant.removing() {
        Some(Removing::AllComputers(removal)) => removal.clone(),
        other => panic!("not a removal on every computer: {other:?}"),
    }
}

/// A recording's removal and the computers its grant was sent to.
fn recorded(name: &str) -> (Removal, BTreeSet<String>) {
    let grant = one(row_of(name));
    (everywhere(&grant), frozen(&grant))
}

/// The removal of the in-progress recording with each computer's answer
/// set: `(machine, state, revision, result_at_ms)`, and `complete`.
fn answers(answered: &[(&str, &str, Option<u64>, Option<i64>)], complete: bool) -> Removal {
    let mut row = row_of("kept-removal-in-progress");
    let computers = row["revoke"]["computers"].as_array_mut().unwrap();
    computers.retain(|computer| {
        answered
            .iter()
            .any(|(machine, ..)| computer["machine_id"] == *machine)
    });
    for computer in computers.iter_mut() {
        let (_, state, revision, at) = answered
            .iter()
            .find(|(machine, ..)| computer["machine_id"] == *machine)
            .unwrap();
        computer["state"] = (*state).into();
        computer["revision"] = json!(revision);
        computer["result_at_ms"] = json!(at);
    }
    if complete {
        row["revoke"]["complete"] = true.into();
    }
    everywhere(&one(row))
}

fn both() -> BTreeSet<String> {
    [LOCAL, JUNIPER].map(String::from).into()
}

/// The recorded removal in progress, then the recorded completed removal
/// (revisions 1 and 2, `complete: true`), completes it; in the other order
/// the older read never undoes it. A completed removal's answers may be
/// older than the grant's own (1,059,998 against 1,700,000,000,012); only
/// each computer's own revision orders them.
#[test]
fn a_removal_completes_on_the_recorded_answers_in_either_order() {
    let (progress_read, frozen) = recorded("kept-removal-in-progress");
    let (applied_read, _) = recorded("removal-applied");
    assert_eq!(frozen, both());

    let mut forward = Progress::default();
    assert_eq!(forward.fold(&progress_read, &frozen), Ok(true));
    assert!(!forward.complete());
    assert_eq!(forward.word(LOCAL), RemovalWord::Pending);
    assert_eq!(forward.record(), progress_read.record.as_ref());
    assert_eq!(forward.fold(&applied_read, &frozen), Ok(true));
    assert!(forward.complete());
    assert_eq!(
        [forward.word(LOCAL), forward.word(JUNIPER)],
        [RemovalWord::Removed; 2]
    );
    assert_eq!(forward.answered_at(LOCAL), Some(1_059_998));
    assert_eq!(forward.answered_at(JUNIPER), Some(1_059_999));

    let mut backward = Progress::default();
    assert_eq!(backward.fold(&applied_read, &frozen), Ok(true));
    assert!(backward.complete());
    assert_eq!(backward.fold(&progress_read, &frozen), Ok(false));
    assert!(backward.complete(), "never regresses");
    assert_eq!(backward.word(JUNIPER), RemovalWord::Removed);
    assert_eq!(backward.answered_at(JUNIPER), Some(1_059_999));
}

/// A removal frozen for three computers isn't complete when the service
/// reports two complete.
#[test]
fn a_complete_report_for_other_computers_than_the_frozen_set_stays_unresolved() {
    let (applied, two) = recorded("removal-applied");
    let mut three = two.clone();
    three.insert("0000000000000000000000000000000c".into());
    let mut progress = Progress::default();
    progress.fold(&applied, &three).unwrap();
    assert!(!progress.complete());
    let mut one_less = Progress::default();
    let local_only: BTreeSet<String> = [LOCAL.to_string()].into();
    one_less.fold(&applied, &local_only).unwrap();
    assert!(!one_less.complete(), "the read lists more than the set");
}

/// A lower revision is older news, even when it says complete; an equal
/// revision that disagrees leaves the computer unresolved until a greater
/// one arrives; a missing revision after a numbered one changes nothing
/// and gives no new answer time; two missing revisions replace.
#[test]
fn each_computers_answers_are_ordered_by_its_own_revision() {
    let mut progress = Progress::default();
    let refused = answers(
        &[
            (LOCAL, "refused", Some(3), Some(30)),
            (JUNIPER, "applied", Some(5), Some(50)),
        ],
        false,
    );
    progress.fold(&refused, &both()).unwrap();
    let lower = answers(
        &[
            (LOCAL, "applied", Some(2), Some(20)),
            (JUNIPER, "applied", Some(5), Some(50)),
        ],
        true,
    );
    assert_eq!(progress.fold(&lower, &both()), Ok(false));
    assert_eq!(progress.word(LOCAL), RemovalWord::Refused);
    assert_eq!(progress.answered_at(LOCAL), Some(30));
    assert!(!progress.complete());

    let clash = answers(&[(LOCAL, "applied", Some(3), Some(31))], false);
    assert_eq!(progress.fold(&clash, &both()), Ok(true));
    assert_eq!(progress.word(LOCAL), RemovalWord::Pending);
    assert_eq!(progress.answered_at(LOCAL), None);
    let complete_clash = answers(
        &[
            (LOCAL, "applied", Some(3), Some(31)),
            (JUNIPER, "applied", Some(5), Some(50)),
        ],
        true,
    );
    progress.fold(&complete_clash, &both()).unwrap();
    assert!(!progress.complete(), "a disagreement keeps it unresolved");

    let newer = answers(&[(LOCAL, "applied", Some(4), Some(40))], false);
    assert_eq!(progress.fold(&newer, &both()), Ok(true));
    assert_eq!(progress.word(LOCAL), RemovalWord::Removed);
    assert_eq!(progress.answered_at(LOCAL), Some(40));

    let unnumbered = answers(&[(LOCAL, "queued", None, Some(99))], false);
    assert_eq!(progress.fold(&unnumbered, &both()), Ok(false));
    assert_eq!(progress.word(LOCAL), RemovalWord::Removed);
    assert_eq!(progress.answered_at(LOCAL), Some(40), "no new answer time");

    let mut fresh = Progress::default();
    fresh
        .fold(&answers(&[(JUNIPER, "queued", None, None)], false), &both())
        .unwrap();
    assert_eq!(
        fresh.fold(
            &answers(&[(JUNIPER, "refused", None, Some(7))], false),
            &both()
        ),
        Ok(true)
    );
    assert_eq!(fresh.word(JUNIPER), RemovalWord::Refused);
    assert_eq!(fresh.answered_at(JUNIPER), Some(7));
    assert_eq!(
        fresh.fold(
            &answers(&[(JUNIPER, "unconfirmed", None, None)], false),
            &both()
        ),
        Ok(true),
        "an unnumbered answer replaces an unnumbered one"
    );
    assert_eq!(fresh.word(JUNIPER), RemovalWord::Pending);
}

/// Answers read before the service wrote the removal's record carry into
/// the record when it appears; a read naming another record is another
/// removal and changes nothing here.
#[test]
fn answers_before_the_record_carry_into_it_and_another_record_inherits_nothing() {
    let mut row = row_of("kept-awaiting-removal-record");
    row["revoke"]["computers"][1]["state"] = "applied".into();
    row["revoke"]["computers"][1]["revision"] = 1.into();
    row["revoke"]["computers"][1]["result_at_ms"] = 1_059_000.into();
    let early = everywhere(&one(row));
    let mut progress = Progress::default();
    progress.fold(&early, &both()).unwrap();
    assert_eq!(progress.record(), None);
    assert_eq!(
        progress.word(JUNIPER),
        RemovalWord::Pending,
        "no record, nothing confirmed"
    );

    let (bound, _) = recorded("kept-removal-in-progress");
    assert_eq!(progress.fold(&bound, &both()), Ok(true));
    assert_eq!(progress.record(), bound.record.as_ref());
    assert_eq!(progress.word(JUNIPER), RemovalWord::Removed);
    assert_eq!(progress.answered_at(JUNIPER), Some(1_059_000));

    let mut other = recording("removal-applied")["reply"]["modules"][0]["grants"][0].clone();
    other["revoke"]["record"]["id"] = "000000000000000000000000000000dd".into();
    let other = everywhere(&one(other));
    let before = progress.clone();
    assert_eq!(progress.fold(&other, &both()), Err(OtherRecord));
    assert_eq!(progress, before);
}
