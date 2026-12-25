use std::{fs, path::Path};

use super::*;
use crate::wire::projects::removal::status::decode;
use Scope::{Local, Shared};
use State::{NotApplied, Reported, Unconfirmed, Waiting};

const RECORDED: &str = "0123456789abcdef0123456789abcdef";
const EARLIER: &str = "00000000000000000000000000000000";

#[test]
fn agent_coordination_status_only_reports_the_selected_chat_group() {
    use crate::wire::projects::removal::status;
    use crate::wire::{Op, Reach, request};
    use serde_json::Value;
    use subc_protocol::RouteTarget;
    const HERE: &str = "11111111111111111111111111111111";
    let quick = chosen("quick_sessions", Local, HERE, &[]);
    let worker = chosen("worker_chats", Local, HERE, &[]);
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/prefrontal-project-removal-v1.1");
    let read = |file: &str| {
        serde_json::from_slice::<Value>(
            &fs::read(root.join(format!("status-{file}.json"))).unwrap(),
        )
        .unwrap()
    };
    for (file, first, second) in [
        (
            "pending",
            Reported(Outcome::Pending),
            Reported(Outcome::Pending),
        ),
        ("no-receipt", Waiting, Waiting),
        ("other-computer", NotApplied, NotApplied),
        (
            "not-reviewed-here",
            Reported(Outcome::NotReviewed),
            Reported(Outcome::NotReviewed),
        ),
        ("review-expired", Reported(Outcome::Expired), NotApplied),
        ("review-mismatch", Reported(Outcome::Mismatch), NotApplied),
        (
            "done",
            Reported(local_done(1, 1)),
            Reported(local_done(1, 1)),
        ),
    ] {
        let pair = read(file);
        let id = pair["request"]["params"]["removal_id"].as_str().unwrap();
        let op = Op::CoreProjectRemovalStatus;
        let (target, _, body) = request(op, &status::params(id));
        assert!(
            matches!(target, RouteTarget::ManagementSurface { module_id } if crate::wire::is_prefrontal(&module_id))
        );
        assert_eq!(op.reach(), Reach::Holder);
        assert_eq!(op.far_module(), Some("prefrontal"));
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            pair["request"]
        );
        let answer = serde_json::to_vec(&pair["reply"]).unwrap();
        let status = decode(&answer, HERE, id).unwrap();
        assert!(decode(&answer, EARLIER, id).is_err());
        assert!(decode(&answer, HERE, "wrong-removal").is_err());
        let by_computer = BTreeMap::from([(HERE.to_owned(), status)]);
        for (one, expected) in [(&quick, first), (&worker, second)] {
            let rows = project(std::slice::from_ref(one), &by_computer).unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].group, one.group);
            assert_eq!(rows[0].issuer.state, expected, "{file}");
            assert!(rows[0].recipients.is_empty());
        }
    }
    let refused = read("refusals");
    let cases = refused.as_array().unwrap();
    assert_eq!(cases.len(), 2);
    for case in cases {
        let bytes = serde_json::to_vec(&case["reply"]).unwrap();
        assert!(decode(&bytes, HERE, "01010101010101010101010101010101").is_err());
    }
}

fn recording(name: &str, id: &str) -> Status {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
        "../../fixtures/mc-project-removal-v2/status-{name}.json"
    ));
    decode(&fs::read(path).unwrap(), RECORDED, id).unwrap()
}

fn chosen(group: &str, scope: Scope, issuer: &str, roster: &[&str]) -> SelectedGroup {
    SelectedGroup {
        group: group.into(),
        scope,
        issuer: issuer.into(),
        shared_with: roster.iter().map(|id| (*id).into()).collect(),
    }
}

fn group(group: &str, scope: Scope, outcome: Outcome) -> Group {
    Group {
        group: group.into(),
        scope,
        outcome,
    }
}

fn computer(computer: &str, state: State) -> ComputerResult {
    ComputerResult {
        computer: computer.into(),
        state,
    }
}

fn local_done(deleted: u64, kept_changed: u64) -> Outcome {
    Outcome::Done {
        deleted,
        kept_changed,
        not_sent: None,
        tombstones_sent: None,
    }
}

fn shared_done(not_sent: u64) -> Outcome {
    Outcome::Done {
        deleted: 9,
        kept_changed: 2,
        not_sent: Some(not_sent),
        tombstones_sent: Some(5),
    }
}

fn sending(not_sent: u64) -> Outcome {
    Outcome::Sending {
        deleted: 9,
        kept_changed: 2,
        tombstones_sent: 5,
        not_sent,
    }
}

#[test]
fn recorded_local_outcomes_remain_distinct() {
    for (name, id, label, expected) in [
        ("no-receipt", "sample-no-receipt", "memories_local", Waiting),
        (
            "pending",
            "sample-pending",
            "memories_local",
            Reported(Outcome::Pending),
        ),
        (
            "review-expired",
            "sample-pending",
            "memories_local",
            Reported(Outcome::Expired),
        ),
        (
            "not-reviewed-here",
            "sample-not-reviewed-here",
            "memories_local",
            Reported(Outcome::NotReviewed),
        ),
        (
            "mismatch",
            "33333333333333333333333333333333",
            "answers_local",
            Reported(Outcome::Mismatch),
        ),
        (
            "done",
            "11111111111111111111111111111111",
            "answers_local",
            Reported(local_done(1, 0)),
        ),
        (
            "partly-kept",
            "22222222222222222222222222222222",
            "memories_local",
            Reported(local_done(8, 1)),
        ),
    ] {
        let rows = project(
            &[chosen(label, Local, RECORDED, &[])],
            &BTreeMap::from([(RECORDED.into(), recording(name, id))]),
        )
        .unwrap();
        assert_eq!(rows.len(), 1, "{name}");
        let row = &rows[0];
        assert_eq!(row.issuer, computer(RECORDED, expected), "{name}");
        assert_eq!(
            row.issuer.state.is_in_progress(),
            name == "pending",
            "{name}"
        );
        assert_eq!(row.delivery_warning(), None, "{name}");
        assert!(row.recipients.is_empty(), "{name}");
    }
}

#[test]
fn recorded_delivery_failure_is_not_hidden_by_waiting_peer() {
    let rows = project(
        &[chosen(
            "memories_shared",
            Shared,
            RECORDED,
            &[RECORDED, "peer"],
        )],
        &BTreeMap::from([
            (
                RECORDED.into(),
                recording("not-sent", "44444444444444444444444444444444"),
            ),
            ("peer".into(), Status::NoReceipt),
        ]),
    )
    .unwrap();
    let row = &rows[0];
    assert_eq!(row.delivery_warning(), Some(1));
    assert!(!row.issuer.state.is_in_progress());
    assert_eq!(
        row.issuer.state,
        Reported(Outcome::Done {
            deleted: 2,
            kept_changed: 1,
            not_sent: Some(1),
            tombstones_sent: Some(1),
        })
    );
    assert_eq!(row.recipients, [computer("peer", Waiting)]);
}

#[test]
fn recorded_peer_only_reply_does_not_confirm_the_issuer() {
    let rows = project(
        &[chosen(
            "memories_shared",
            Shared,
            EARLIER,
            &[EARLIER, RECORDED],
        )],
        &BTreeMap::from([(
            RECORDED.into(),
            recording("received", "55555555555555555555555555555555"),
        )]),
    )
    .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].issuer, computer(EARLIER, Unconfirmed));
    assert_eq!(
        rows[0].recipients,
        [computer(
            RECORDED,
            Reported(Outcome::Received {
                deleted: 2,
                kept_changed: 1,
            })
        )]
    );
}

#[test]
fn shared_group_is_singular_and_counts_stay_with_each_computer_in_review_order() {
    let issuer = shared_done(4);
    let recipient = Outcome::Received {
        deleted: 3,
        kept_changed: 6,
    };
    let rows = project(
        &[
            chosen("z", Local, "b", &[]),
            chosen("z", Shared, "a", &["a", "b"]),
            chosen("z", Local, "a", &[]),
        ],
        &BTreeMap::from([
            (
                "a".into(),
                Status::Known(vec![
                    group("z", Shared, issuer.clone()),
                    group("z", Local, local_done(7, 0)),
                ]),
            ),
            (
                "b".into(),
                Status::Known(vec![
                    group("z", Shared, recipient.clone()),
                    group(
                        "unselected",
                        Shared,
                        Outcome::Received {
                            deleted: 100,
                            kept_changed: 99,
                        },
                    ),
                    group("z", Local, local_done(1, 8)),
                ]),
            ),
        ]),
    )
    .unwrap();
    assert_eq!(
        rows,
        [
            GroupResult {
                group: "z".into(),
                scope: Local,
                issuer: computer("b", Reported(local_done(1, 8))),
                recipients: vec![]
            },
            GroupResult {
                group: "z".into(),
                scope: Shared,
                issuer: computer("a", Reported(issuer)),
                recipients: vec![computer("b", Reported(recipient))]
            },
            GroupResult {
                group: "z".into(),
                scope: Local,
                issuer: computer("a", Reported(local_done(7, 0))),
                recipients: vec![]
            },
        ]
    );
    assert_eq!(rows[1].delivery_warning(), Some(4));
}

#[test]
fn known_receipts_without_an_exact_group_are_final_not_applied() {
    let rows = project(
        &[
            chosen("data", Local, "a", &[]),
            chosen("data", Shared, "a", &["a", "b"]),
        ],
        &BTreeMap::from([
            (
                "a".into(),
                Status::Known(vec![
                    group("data", Shared, shared_done(0)),
                    group("other", Local, local_done(2, 0)),
                ]),
            ),
            ("b".into(), Status::Known(vec![])),
            (
                "unrelated".into(),
                Status::Known(vec![group("data", Local, local_done(23, 0))]),
            ),
        ]),
    )
    .unwrap();
    assert_eq!(rows[0].issuer.state, NotApplied);
    assert!(!rows[0].issuer.state.is_in_progress());
    assert_eq!(rows[1].issuer.state, Reported(shared_done(0)));
    assert_eq!(rows[1].recipients, [computer("b", NotApplied)]);
}

#[test]
fn wrong_role_reports_are_unconfirmed_and_recipients_stay_in_roster_order() {
    let rows = project(
        &[chosen("data", Shared, "a", &["a", "b", "c", "d"])],
        &BTreeMap::from([
            (
                "a".into(),
                Status::Known(vec![group(
                    "data",
                    Shared,
                    Outcome::Received {
                        deleted: 3,
                        kept_changed: 1,
                    },
                )]),
            ),
            (
                "b".into(),
                Status::Known(vec![group("data", Shared, shared_done(4))]),
            ),
            (
                "c".into(),
                Status::Known(vec![group("data", Shared, Outcome::Pending)]),
            ),
            (
                "d".into(),
                Status::Known(vec![group("data", Shared, sending(4))]),
            ),
        ]),
    )
    .unwrap();
    assert_eq!(rows[0].issuer.state, Unconfirmed);
    assert_eq!(rows[0].delivery_warning(), None);
    assert_eq!(
        rows[0].recipients,
        [
            computer("b", Unconfirmed),
            computer("c", Reported(Outcome::Pending)),
            computer("d", Unconfirmed)
        ]
    );
}

#[test]
fn only_positive_dispatch_failures_warn_without_changing_issuer_progress() {
    for (outcome, warning, in_progress) in [
        (sending(0), None, true),
        (sending(4), Some(4), true),
        (shared_done(0), None, false),
        (shared_done(4), Some(4), false),
    ] {
        let rows = project(
            &[chosen("data", Shared, "a", &["a", "b"])],
            &BTreeMap::from([(
                "a".into(),
                Status::Known(vec![group("data", Shared, outcome.clone())]),
            )]),
        )
        .unwrap();
        assert_eq!(rows[0].issuer.state, Reported(outcome));
        assert_eq!(rows[0].delivery_warning(), warning);
        assert_eq!(rows[0].issuer.state.is_in_progress(), in_progress);
        assert_eq!(rows[0].recipients, [computer("b", Unconfirmed)]);
    }
}

#[test]
fn selection_rejects_empty_ids_duplicates_and_invalid_rosters() {
    use SelectionError::*;

    let local = chosen("data", Local, "a", &[]);
    let shared = chosen("data", Shared, "a", &["a", "b"]);
    for (selection, error) in [
        (vec![chosen("", Local, "a", &[])], EmptyGroup),
        (vec![chosen("data", Local, "", &[])], EmptyIssuer),
        (vec![local.clone(), local], DuplicateGroup),
        (vec![shared.clone(), shared.clone()], DuplicateGroup),
        (
            vec![chosen("data", Local, "a", &["a"])],
            LocalHasSharedRoster,
        ),
        (vec![chosen("data", Shared, "a", &[])], InvalidSharedRoster),
        (
            vec![chosen("data", Shared, "b", &["a", "b"])],
            InvalidSharedRoster,
        ),
        (
            vec![chosen("data", Shared, "a", &["a", "c", "b"])],
            InvalidSharedRoster,
        ),
        (
            vec![chosen("data", Shared, "a", &["a", "b", "b"])],
            InvalidSharedRoster,
        ),
        (
            vec![chosen("data", Shared, "a", &["a", ""])],
            InvalidSharedRoster,
        ),
        (
            vec![shared.clone(), chosen("data", Shared, "b", &["b", "c"])],
            InconsistentSharedRoster,
        ),
        (
            vec![shared, chosen("other", Shared, "a", &["a", "c"])],
            InconsistentSharedRoster,
        ),
    ] {
        assert_eq!(
            project(&selection, &BTreeMap::new()),
            Err(error),
            "{selection:?}"
        );
    }
}

#[test]
fn no_selection_returns_no_rows_even_with_recorded_outcomes() {
    let latest = BTreeMap::from([(
        "a".into(),
        Status::Known(vec![group("data", Shared, shared_done(4))]),
    )]);
    assert_eq!(project(&[], &latest), Ok(vec![]));
    let rows = project(&[chosen("data", Shared, "a", &["a"])], &latest).unwrap();
    assert_eq!(rows[0].issuer.state, Reported(shared_done(4)));
    assert!(rows[0].recipients.is_empty());
}
