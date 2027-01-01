//! The rules every paired action shares: approval readiness, the review a
//! press is checked against, the typed outcome of a change, and the keys
//! that keep two attempts from making one change twice.

use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::super::*;
use crate::approval_registration::{Busy, ConnectedDevices};
use crate::panes::approval_key::{Remote, System};
use crate::panes::details_dialog::shown_source::{Holder, ShownSource, Unavailable};
use crate::wire::conn::{DetailsUnavailable, PairedError, PairedFailure};
use Action::*;

fn facts() -> Facts<'static> {
    Facts {
        other: "Studio",
        here: "Laptop",
        app: None,
        system: System::Linux,
        key: KeyState::Found {
            password_only: false,
        },
        remote: Remote::Registered { ours: true },
        devices: Some(ConnectedDevices::Registered),
        vault: None,
        busy: None,
        setup_failure: None,
        turn_off_failure: None,
        typed: None,
        typed_expired: false,
    }
}

#[test]
fn approval_is_ready_only_when_set_up_over_the_current_link_with_its_watch_open() {
    assert_eq!(Approval::of(&facts(), true, true), Approval::Ready);
    // Set up, but read over an earlier link or with no watch open on this
    // one: it can't answer a request now, and it isn't missing either.
    assert_eq!(Approval::of(&facts(), false, true), Approval::Unknown);
    assert_eq!(Approval::of(&facts(), true, false), Approval::Unknown);
}

#[test]
fn checking_or_a_setup_in_flight_is_unknown_and_never_missing() {
    let unknown = [
        Facts {
            busy: Some(Busy::Checking),
            ..facts()
        },
        Facts {
            busy: Some(Busy::SettingUp),
            devices: Some(ConnectedDevices::NotRegistered),
            ..facts()
        },
        Facts {
            typed: Some("Confirm on Studio"),
            ..facts()
        },
        Facts {
            devices: Some(ConnectedDevices::Unknown),
            ..facts()
        },
        Facts {
            devices: Some(ConnectedDevices::ConfirmOutcomeUnknown),
            ..facts()
        },
        Facts {
            devices: Some(ConnectedDevices::Confirming),
            ..facts()
        },
        // A key registered there while this computer's store is unread.
        Facts {
            key: KeyState::Unknown,
            ..facts()
        },
        // Nothing read yet.
        Facts {
            devices: None,
            remote: Remote::Unknown,
            key: KeyState::Unknown,
            ..facts()
        },
    ];
    for facts in &unknown {
        assert_eq!(
            Approval::of(facts, true, true),
            Approval::Unknown,
            "{:?} {:?} {:?}",
            facts.devices,
            facts.busy,
            facts.key
        );
    }
}

#[test]
fn missing_is_said_only_from_facts_read_over_the_current_link() {
    let missing = [
        Facts {
            devices: Some(ConnectedDevices::NotRegistered),
            remote: Remote::None,
            key: KeyState::Missing,
            ..facts()
        },
        Facts {
            devices: Some(ConnectedDevices::RegisteredElsewhere("other".into())),
            ..facts()
        },
        // Registered there, but this computer's key is gone.
        Facts {
            key: KeyState::Missing,
            ..facts()
        },
    ];
    for facts in &missing {
        assert_eq!(Approval::of(facts, true, false), Approval::Missing);
        assert_eq!(Approval::of(facts, false, false), Approval::Unknown);
    }
}

fn holder(binding: u64) -> ShownSource {
    ShownSource::Paired(Holder {
        member: "0123456789abcdef0123456789abcdef".into(),
        fingerprint: "studio".into(),
        pairing_id: Some("pairing-1".into()),
        agent_binding: binding,
        name: Some("Studio".into()),
    })
}

fn review() -> Review<u8> {
    Review {
        window: 1,
        opening: "opening-1".into(),
        phase: 2,
        epoch: 0,
        agent: "alba".into(),
        source: holder(7),
        project: Some("pj-atlas".into()),
    }
}

#[test]
fn a_review_holds_only_while_the_dialog_shows_what_was_reviewed() {
    let reviewed = review();
    assert_eq!(reviewed.lapse(Some(&review())), None);
    assert_eq!(reviewed.lapse(None), Some(Lapse::Closed));
    let changed = |change: fn(&mut Review<u8>)| {
        let mut now = review();
        change(&mut now);
        reviewed.lapse(Some(&now))
    };
    assert_eq!(changed(|now| now.window = 2), Some(Lapse::Closed));
    assert_eq!(
        changed(|now| now.opening = "opening-2".into()),
        Some(Lapse::Closed)
    );
    assert_eq!(changed(|now| now.phase = 3), Some(Lapse::Page));
    assert_eq!(changed(|now| now.epoch = 1), Some(Lapse::Rebound));
    assert_eq!(
        changed(|now| now.agent = "brio".into()),
        Some(Lapse::Alfonso)
    );
    // A to B to A: the same computer through a new agent binding.
    assert_eq!(changed(|now| now.source = holder(9)), Some(Lapse::Holder));
    assert_eq!(
        changed(|now| now.source = ShownSource::Local),
        Some(Lapse::Holder)
    );
    assert_eq!(
        changed(|now| now.project = Some("pj-other".into())),
        Some(Lapse::Project)
    );

    // A holder that can't be named doesn't end a review by itself: a stop
    // goes to the computer the operation started on, and the destinations
    // that need a holder refuse one they can't name.
    let nowhere = Review {
        source: ShownSource::Unavailable(Unavailable::Waiting),
        ..review()
    };
    assert_eq!(nowhere.lapse(Some(&nowhere.clone())), None);
    assert_eq!(nowhere.lapse(Some(&review())), Some(Lapse::Holder));
}

fn refusal(code: &str) -> CallError {
    CallError::Module(ErrorBody {
        code: code.into(),
        message: "refused".into(),
        detail: None,
    })
}

#[test]
fn a_paired_change_is_unsent_only_with_proof_and_a_lost_answer_stays_uncertain() {
    let paired = |error: PairedError| Outcome::paired(Err(error.into()));
    assert_eq!(
        Outcome::paired(Ok(b"{}".to_vec())),
        Outcome::Done(b"{}".to_vec())
    );
    // Withdrawn before dispatch, or a late refusal saying so.
    assert_eq!(
        paired(PairedError::OperationNotShared),
        Outcome::Unsent(Unsent::NotShared)
    );
    assert_eq!(
        Outcome::paired(Err(CallError::NotSent(Box::new(DetailsUnavailable)))),
        Outcome::Unsent(Unsent::NotShared)
    );
    assert_eq!(
        Outcome::paired(Err(refusal("fed_not_exposed"))),
        Outcome::Unsent(Unsent::NotShared)
    );
    // The paired transport's own proof of non-delivery.
    assert_eq!(
        paired(PairedError::NotSent(PairedFailure::CannotBeReached)),
        Outcome::Unsent(Unsent::NotSent)
    );
    // Sent, and the answer was lost.
    assert_eq!(
        paired(PairedError::Failed(PairedFailure::TimedOut)),
        Outcome::Uncertain
    );
    assert_eq!(
        paired(PairedError::Failed(PairedFailure::CannotBeReached)),
        Outcome::Uncertain
    );
    // The module's own refusal stays its own.
    let Outcome::Refused(body) = Outcome::paired(Err(refusal("busy"))) else {
        panic!("a module refusal");
    };
    assert_eq!(body.code, "busy");
}

#[test]
fn a_local_change_is_unsent_only_when_never_forwarded() {
    // A transport error with no proof it stayed here may have been sent.
    let unproven = CallError::NotSent(Box::new(std::io::Error::other("no proof")));
    assert_eq!(unproven.never_forwarded(), None);
    assert_eq!(Outcome::local(Err(unproven)), Outcome::Uncertain);
    // The app stopped the change itself before it reached the client.
    assert_eq!(
        Outcome::local(Err(
            PairedError::NotSent(PairedFailure::CannotBeReached).into()
        )),
        Outcome::Unsent(Unsent::NotSent)
    );
    assert_eq!(
        Outcome::local(Err(CallError::OutcomeUnknown(Box::new(
            std::io::Error::other("lost")
        )))),
        Outcome::Uncertain
    );
    assert!(matches!(
        Outcome::local(Err(refusal("unknown_agent"))),
        Outcome::Refused(_)
    ));
}

/// The recorded case `index` of a paired-app-actions set: its operation's
/// request parameters and its reply's bytes.
fn recorded(set: &str, index: usize) -> (serde_json::Value, Vec<u8>) {
    let cases: serde_json::Value = serde_json::from_str(set).unwrap();
    let case = &cases[index];
    (
        case["request"].clone(),
        serde_json::to_vec(&case["reply"]).unwrap(),
    )
}

const MOVES: &str = include_str!("../../../../../../../fixtures/paired-app-actions-v1/move.json");
const ARCHIVES: &str =
    include_str!("../../../../../../../fixtures/paired-app-actions-v1/archive.json");
const FOLDERS: &str =
    include_str!("../../../../../../../fixtures/paired-app-actions-v1/folders.json");
const ADMISSION: &str =
    include_str!("../../../../../../../fixtures/agent-archive-v1/admission.json");
const WRITES: &str =
    include_str!("../../../../../../../fixtures/projects-place-v1/alfonso-writes.json");

fn read(op: Op, (params, bytes): (serde_json::Value, Vec<u8>)) -> Outcome<Done> {
    Outcome::Done(bytes).read(op, &params)
}

/// A lost connection is not a missing approval key. Preserve the reason
/// through the same refusal path as a peer that gives no reason.
#[test]
fn paired_confirmation_refusals_keep_the_recorded_reason() {
    let rows: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/paired-app-actions-v1/presence.json"
    ))
    .unwrap();
    let reasons = ["no_key", "not_connected", "withdrawn"];
    assert_eq!(rows.len(), reasons.len());
    for (row, reason) in rows.iter().zip(reasons) {
        assert_eq!(row["op"], Op::ProjectAddRoot.name());
        let body = serde_json::from_value(row["reply"].clone()).unwrap();
        let outcome =
            Outcome::paired(Err(CallError::Module(body))).read(Op::ProjectAddRoot, &row["request"]);
        assert_eq!(
            outcome,
            Outcome::Refused(Refusal {
                code: "operator_presence_unavailable".into(),
                detail: Some(serde_json::json!({"reason": reason})),
            })
        );
    }
}

#[test]
fn each_change_reads_its_recorded_success_with_its_own_decoder() {
    let Outcome::Done(Done::Moved(started)) = read(Op::AgentMove, recorded(MOVES, 4)) else {
        panic!("the recorded move start reads");
    };
    assert_eq!(started.step, "preparing");
    assert!(matches!(
        read(Op::AgentMoveAbort, recorded(MOVES, 8)),
        Outcome::Done(Done::Stopped(moved)) if moved.cut_id == "22222222222222222222222222222222"
    ));
    assert!(matches!(
        read(Op::AgentArchive, recorded(ARCHIVES, 8)),
        Outcome::Done(Done::Archiving(started)) if started.cut_id == "11111111111111111111111111111111"
    ));
    // Agent Archive's recording: the request goes in the case's params.
    let cases: serde_json::Value = serde_json::from_str(ADMISSION).unwrap();
    let cancel = cases
        .as_array()
        .unwrap()
        .iter()
        .find(|case| {
            case["op"] == "agent.archive_cancel"
                && case["reply"]["result"]["state"]["kind"] == "cancelling"
        })
        .unwrap();
    assert!(matches!(
        Outcome::Done(serde_json::to_vec(&cancel["reply"]).unwrap())
            .read(Op::AgentArchiveCancel, &cancel["request"]),
        Outcome::Done(Done::Cancelling(_))
    ));
    assert!(matches!(
        read(Op::ProjectRemoveRoot, recorded(FOLDERS, 5)),
        Outcome::Done(Done::RootRemoved(removed)) if removed.root == "/holder/second"
    ));
    assert!(matches!(
        read(Op::ProjectAddRoot, recorded(FOLDERS, 2)),
        Outcome::Done(Done::RootAdded(added))
            if added.change.root == "/holder/second" && added.change.project_id == "pj-paired"
    ));
    let cases: serde_json::Value = serde_json::from_str(WRITES).unwrap();
    let dispose = &cases[13];
    assert!(matches!(
        Outcome::Done(serde_json::to_vec(&dispose["reply"]).unwrap())
            .read(Op::AgentDispose, &dispose["request"]["params"]),
        Outcome::Done(Done::Disposed(_))
    ));
}

#[test]
fn an_unreadable_mismatched_or_unknown_success_is_uncertain() {
    let unreadable = |op| {
        Outcome::Done(br#"{"result":{"surprise":true}}"#.to_vec()).read(op, &serde_json::json!({}))
    };
    for op in [
        Op::AgentMove,
        Op::AgentMoveAbort,
        Op::AgentArchive,
        Op::AgentArchiveCancel,
        Op::ProjectRemoveRoot,
        Op::ProjectAddRoot,
        Op::AgentDispose,
    ] {
        assert_eq!(unreadable(op), Outcome::Uncertain, "{}", op.name());
    }
    assert_eq!(
        Outcome::Done(b"not json".to_vec()).read(Op::AgentDispose, &serde_json::json!({})),
        Outcome::Uncertain
    );
    // A success that names another change: another cut, another root.
    let (mut params, bytes) = recorded(MOVES, 8);
    params["cut_id"] = "33333333333333333333333333333333".into();
    assert_eq!(
        read(Op::AgentMoveAbort, (params, bytes)),
        Outcome::Uncertain
    );
    let (mut params, bytes) = recorded(FOLDERS, 5);
    params["root"] = "/holder/first".into();
    assert_eq!(
        read(Op::ProjectRemoveRoot, (params, bytes)),
        Outcome::Uncertain
    );
    // An addition answered for another project.
    let (mut params, bytes) = recorded(FOLDERS, 2);
    params["projectId"] = "pj-other".into();
    assert_eq!(
        read(Op::ProjectAddRoot, (params, bytes)),
        Outcome::Uncertain
    );
    // A success for an operation that isn't one of the confirmed changes.
    assert_eq!(
        read(Op::AgentRename, recorded(MOVES, 4)),
        Outcome::Uncertain
    );
}

#[test]
fn a_refusal_stays_a_refusal_and_is_no_malformed_success() {
    // Agent Archive's reader takes a frame that carries a code as the
    // module's refusal, not as an unreadable success.
    let (params, _) = recorded(ARCHIVES, 8);
    let (_, declined) = recorded(ARCHIVES, 9);
    assert_eq!(
        read(Op::AgentArchive, (params, declined)),
        Outcome::Refused(Refusal {
            code: "operator_declined".into(),
            detail: None
        })
    );
    // A module refusal passes through reading untouched.
    let refused = Outcome::paired(Err(refusal("operator_declined")));
    assert_eq!(
        refused.read(Op::AgentMove, &serde_json::json!({})),
        Outcome::Refused(Refusal {
            code: "operator_declined".into(),
            detail: None
        })
    );
    assert_eq!(
        Outcome::<()>::Unsent(Unsent::Reads).lock(),
        LockResult::Unsent
    );
    assert_eq!(Outcome::<()>::Uncertain.lock(), LockResult::Uncertain);
    assert_eq!(
        Outcome::<()>::Refused(Refusal {
            code: "busy".into(),
            detail: None
        })
        .lock(),
        LockResult::Verdict
    );
}

fn pair(fingerprint: &str) -> Pair {
    Pair {
        member: format!("{fingerprint}-box"),
        fingerprint: fingerprint.into(),
        pairing_id: None,
    }
}

fn agent_key(agent: &str) -> ConflictKey {
    Action::ConfirmMove
        .conflict_key(&pair("studio"), agent, None)
        .unwrap()
}

#[test]
fn each_action_names_the_key_it_must_not_share() {
    let studio = pair("studio");
    for action in [
        OpenMove,
        ConfirmMove,
        Stop,
        OpenArchive,
        ConfirmArchive,
        Cancel,
        ArchiveInstead,
        OpenRetire,
        RetireHold,
    ] {
        assert_eq!(
            action.conflict_key(&studio, "alba", None),
            Some(ConflictKey::Agent {
                origin: studio.clone(),
                agent: "alba".into()
            }),
            "{action:?}"
        );
    }
    assert_eq!(Remove.conflict_key(&studio, "alba", None), None);
    assert_eq!(
        Remove.conflict_key(&studio, "alba", Some(("pj-atlas", "/home/ada/Atlas"))),
        Some(ConflictKey::Root {
            holder: studio.clone(),
            project: "pj-atlas".into(),
            root: "/home/ada/Atlas".into()
        })
    );
    assert_eq!(AddFolder.conflict_key(&studio, "alba", None), None);
    // Adding and removing the same folder of the same project on the same
    // computer share one key; any other folder, project or pair doesn't.
    let atlas = Some(("pj-atlas", "/home/ada/Atlas"));
    assert_eq!(
        AddFolder.conflict_key(&studio, "alba", atlas),
        Remove.conflict_key(&studio, "other-alfonso", atlas)
    );
    assert_ne!(
        AddFolder.conflict_key(&studio, "alba", Some(("pj-atlas", "/home/ada/Atlas-art"))),
        Remove.conflict_key(&studio, "alba", atlas)
    );
    assert_ne!(
        AddFolder.conflict_key(&pair("office"), "alba", atlas),
        Remove.conflict_key(&studio, "alba", atlas)
    );
    assert_eq!(
        CheckAgain(Check::Folders).conflict_key(&studio, "alba", None),
        None
    );
}

#[test]
fn one_attempt_holds_a_key_until_a_verdict_or_an_unsent_result() {
    let mut in_flight = InFlight::default();
    let key = agent_key("alba");
    let lock = in_flight.lock(key.clone(), "move-1", ConfirmMove).unwrap();
    assert_eq!(lock.key(), &key);
    // Another attempt, from any window, is refused while it is held.
    assert_eq!(
        in_flight
            .lock(key.clone(), "move-2", ConfirmMove)
            .unwrap_err(),
        Conflict::OtherAttempt
    );
    // The same attempt is not sent twice while in flight.
    assert_eq!(
        in_flight
            .lock(key.clone(), "move-1", ConfirmMove)
            .unwrap_err(),
        Conflict::OwnProgress
    );
    assert_eq!(in_flight.conflict(&key, None), Conflict::OtherAttempt);
    assert_eq!(
        in_flight.conflict(&key, Some("move-1")),
        Conflict::OwnProgress
    );
    // Another Alfonso on the same pair is not held up.
    let other = agent_key("brio");
    let brio = in_flight
        .lock(other.clone(), "move-3", ConfirmMove)
        .unwrap();
    in_flight.settle(brio, LockResult::Verdict);
    assert_eq!(in_flight.conflict(&other, None), Conflict::Clear);

    in_flight.settle(lock, LockResult::Verdict);
    assert_eq!(in_flight.conflict(&key, None), Conflict::Clear);
    let unsent = in_flight.lock(key.clone(), "move-2", ConfirmMove).unwrap();
    in_flight.settle(unsent, LockResult::Unsent);
    assert_eq!(in_flight.conflict(&key, None), Conflict::Clear);
}

#[test]
fn an_uncertain_attempt_keeps_its_key_until_a_read_settles_it() {
    let mut in_flight = InFlight::default();
    let key = agent_key("alba");
    let lock = in_flight.lock(key.clone(), "move-1", ConfirmMove).unwrap();
    let first = lock.sending();
    in_flight.settle(lock, LockResult::Uncertain);
    assert_eq!(in_flight.conflict(&key, None), Conflict::OtherAttempt);
    assert_eq!(
        in_flight.conflict(&key, Some("move-1")),
        Conflict::SameUnansweredRequest
    );
    assert_eq!(
        in_flight
            .lock(key.clone(), "move-2", ConfirmMove)
            .unwrap_err(),
        Conflict::OtherAttempt
    );
    // Only that attempt's settling read releases it.
    assert_eq!(in_flight.sending(&key, "move-2"), None);
    in_flight.reconciled(&key, "move-2", first);
    assert_eq!(in_flight.conflict(&key, None), Conflict::OtherAttempt);
    assert_eq!(in_flight.sending(&key, "move-1"), Some(first));
    in_flight.reconciled(&key, "move-1", first);
    assert_eq!(in_flight.conflict(&key, None), Conflict::Clear);
}

#[test]
fn an_unsent_retry_of_an_unanswered_request_keeps_the_original_key() {
    let mut in_flight = InFlight::default();
    let key = agent_key("alba");
    let lock = in_flight.lock(key.clone(), "move-1", ConfirmMove).unwrap();
    in_flight.settle(lock, LockResult::Uncertain);
    // The explicit retry of the same request never leaves this computer:
    // that says nothing of whether the first one landed.
    let retry = in_flight.lock(key.clone(), "move-1", ConfirmMove).unwrap();
    assert_eq!(
        in_flight.conflict(&key, Some("move-1")),
        Conflict::OwnProgress
    );
    in_flight.settle(retry, LockResult::Unsent);
    assert_eq!(in_flight.conflict(&key, None), Conflict::OtherAttempt);
    assert_eq!(
        in_flight.conflict(&key, Some("move-1")),
        Conflict::SameUnansweredRequest
    );
    // A retry with a verdict settles it.
    let retry = in_flight.lock(key.clone(), "move-1", ConfirmMove).unwrap();
    in_flight.settle(retry, LockResult::Verdict);
    assert_eq!(in_flight.conflict(&key, None), Conflict::Clear);
}

#[test]
fn a_read_from_before_a_retry_never_settles_the_retry() {
    let mut in_flight = InFlight::default();
    let key = agent_key("alba");
    let lock = in_flight.lock(key.clone(), "move-1", ConfirmMove).unwrap();
    in_flight.settle(lock, LockResult::Uncertain);
    // A read goes out about the lost sending, and the person retries.
    let asked = in_flight.sending(&key, "move-1").unwrap();
    let retry = in_flight.lock(key.clone(), "move-1", ConfirmMove).unwrap();
    assert_ne!(retry.sending(), asked);
    // The read's answer lands while the retry is in flight, then after it
    // too was lost: neither time does it settle the retry.
    in_flight.reconciled(&key, "move-1", asked);
    assert_eq!(
        in_flight.conflict(&key, Some("move-1")),
        Conflict::OwnProgress
    );
    let latest = retry.sending();
    in_flight.settle(retry, LockResult::Uncertain);
    in_flight.reconciled(&key, "move-1", asked);
    assert_eq!(in_flight.conflict(&key, None), Conflict::OtherAttempt);
    // Only a read about the latest sending, made after it ended, settles
    // the key.
    let stale = in_flight.lock(key.clone(), "move-1", ConfirmMove).unwrap();
    let newest = stale.sending();
    assert!(newest > latest);
    in_flight.settle(stale, LockResult::Uncertain);
    in_flight.reconciled(&key, "move-1", latest);
    assert_eq!(in_flight.conflict(&key, None), Conflict::OtherAttempt);
    in_flight.reconciled(&key, "move-1", newest);
    assert_eq!(in_flight.conflict(&key, None), Conflict::Clear);
}

#[test]
fn stop_of_the_attempt_holding_the_key_goes_ahead_and_leaves_the_key_with_it() {
    let mut in_flight = InFlight::default();
    let key = agent_key("alba");
    let started = in_flight.lock(key.clone(), "move-1", ConfirmMove).unwrap();
    let stop = in_flight.lock(key.clone(), "move-1", Stop).unwrap();
    in_flight.settle(stop, LockResult::Verdict);
    assert_eq!(
        in_flight.conflict(&key, Some("move-1")),
        Conflict::OwnProgress
    );
    // A stop of another attempt is refused.
    assert_eq!(
        in_flight.lock(key.clone(), "move-9", Stop).unwrap_err(),
        Conflict::OtherAttempt
    );
    in_flight.settle(started, LockResult::Verdict);
    assert_eq!(in_flight.conflict(&key, None), Conflict::Clear);
}

#[test]
fn a_lost_stop_sent_again_under_its_own_key_owns_a_new_sending_and_its_verdict_releases_it() {
    let mut in_flight = InFlight::default();
    let key = agent_key("alba");
    let first = in_flight.lock(key.clone(), "stop-1", Stop).unwrap();
    let lost = first.sending();
    in_flight.settle(first, LockResult::Uncertain);
    assert_eq!(
        in_flight.conflict(&key, Some("stop-1")),
        Conflict::SameUnansweredRequest
    );
    let again = in_flight.lock(key.clone(), "stop-1", Stop).unwrap();
    assert!(again.sending() > lost, "a new sending of the same stop");
    // The same stop isn't sent twice at once.
    assert_eq!(
        in_flight.lock(key.clone(), "stop-1", Stop).unwrap_err(),
        Conflict::OwnProgress
    );
    // A read asked before the second sending settles nothing.
    assert!(!in_flight.settles(&key, "stop-1", lost));
    in_flight.reconciled(&key, "stop-1", lost);
    assert_eq!(in_flight.conflict(&key, None), Conflict::OtherAttempt);
    // Its verdict releases the key.
    in_flight.settle(again, LockResult::Verdict);
    assert_eq!(in_flight.conflict(&key, None), Conflict::Clear);
}

#[test]
fn a_stop_or_a_cancel_sent_again_settles_by_its_own_last_sending() {
    let mut in_flight = InFlight::default();
    let key = agent_key("alba");
    // Stop lost, then sent again under the same key: lost too, then unsent.
    let stop = in_flight.lock(key.clone(), "stop-1", Stop).unwrap();
    in_flight.settle(stop, LockResult::Uncertain);
    let retry = in_flight.lock(key.clone(), "stop-1", Stop).unwrap();
    let tried = retry.sending();
    in_flight.settle(retry, LockResult::Uncertain);
    let unsent = in_flight.lock(key.clone(), "stop-1", Stop).unwrap();
    in_flight.settle(unsent, LockResult::Unsent);
    assert_eq!(
        in_flight.conflict(&key, Some("stop-1")),
        Conflict::SameUnansweredRequest,
        "an unsent try is no proof the earlier ones didn't land"
    );
    assert!(!in_flight.settles(&key, "stop-1", tried));
    let last = in_flight.sending(&key, "stop-1").unwrap();
    in_flight.reconciled(&key, "stop-1", last);
    assert_eq!(in_flight.conflict(&key, None), Conflict::Clear);

    // A cancel sent again is the same cancel; a refusal releases it.
    let cancel = in_flight.lock(key.clone(), "cancel-1", Cancel).unwrap();
    in_flight.settle(cancel, LockResult::Uncertain);
    let again = in_flight.lock(key.clone(), "cancel-1", Cancel).unwrap();
    assert_eq!(
        in_flight.lock(key.clone(), "cancel-1", Cancel).unwrap_err(),
        Conflict::OwnProgress
    );
    in_flight.settle(again, LockResult::Verdict);
    assert_eq!(in_flight.conflict(&key, None), Conflict::Clear);
}

#[test]
fn a_stop_or_a_cancel_of_a_lost_start_still_follows_it_without_finishing_it() {
    let mut in_flight = InFlight::default();
    let key = agent_key("alba");
    for (parent, child) in [(ConfirmMove, Stop), (ConfirmArchive, Cancel)] {
        let started = in_flight.lock(key.clone(), "start-1", parent).unwrap();
        in_flight.settle(started, LockResult::Uncertain);
        let sending = in_flight.sending(&key, "start-1").unwrap();
        let follow = in_flight.lock(key.clone(), "start-1", child).unwrap();
        in_flight.settle(follow, LockResult::Verdict);
        assert_eq!(
            in_flight.conflict(&key, Some("start-1")),
            Conflict::SameUnansweredRequest,
            "{child:?} leaves {parent:?}'s key with it"
        );
        assert_eq!(in_flight.sending(&key, "start-1"), Some(sending));
        in_flight.reconciled(&key, "start-1", sending);
        assert_eq!(in_flight.conflict(&key, None), Conflict::Clear);
    }
}

#[test]
fn overlapping_removals_of_one_root_take_one_key_and_other_roots_proceed() {
    let mut in_flight = InFlight::default();
    let studio = pair("studio");
    let root = |root| {
        Remove
            .conflict_key(&studio, "alba", Some(("pj-atlas", root)))
            .unwrap()
    };
    let first = in_flight.lock(root("/home/ada/Atlas"), "remove-1", Remove);
    assert!(first.is_ok());
    assert_eq!(
        in_flight
            .lock(root("/home/ada/Atlas"), "remove-2", Remove)
            .unwrap_err(),
        Conflict::OtherAttempt
    );
    assert!(
        in_flight
            .lock(root("/home/ada/Atlas-notes"), "remove-3", Remove)
            .is_ok()
    );
    // A move of the same Alfonso on the same pair is independent.
    assert!(
        in_flight
            .lock(agent_key("alba"), "move-1", ConfirmMove)
            .is_ok()
    );
}
