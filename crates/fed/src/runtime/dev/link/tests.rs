use std::{
    fmt::Debug,
    sync::{Arc, Mutex},
    time::Duration,
};

use cortexkit_fed_client::{
    AwayReason, LinkStatus, MutationVerdict, OriginCallError, Terminal, UnknownCause, WatchError,
};
use fed_core::{
    frame::{CallFrameKind, EffectRef},
    identity::PublicKey,
};
use tracing::{
    Event, Metadata, Subscriber,
    field::Field,
    span::{Attributes, Id, Record},
};

use super::{answers::*, is_removal, library_deadline_ms, session_cutoff_error};
use crate::LinkError;

fn peer() -> PublicKey {
    PublicKey::try_from_bytes([9; 32]).unwrap()
}

#[test]
fn library_deadline_rounds_up_so_it_never_fires_before_the_cutoff() {
    assert_eq!(library_deadline_ms(Duration::from_micros(1_500_200)), 1_501);
    assert_eq!(library_deadline_ms(Duration::from_nanos(1)), 1);
    assert_eq!(library_deadline_ms(Duration::from_millis(2_000)), 2_000);
    assert_eq!(library_deadline_ms(Duration::ZERO), 1);
    assert_eq!(
        library_deadline_ms(Duration::from_secs(10 * 3_600)),
        3_600_000
    );
}

#[test]
fn new_away_reasons_keep_the_unreachable_error_and_have_distinct_diagnostics() {
    assert_eq!(
        session_cutoff_error(LinkStatus::Away(AwayReason::RemovedByComputer)),
        (LinkError::CannotBeReached, Some("removed_by_computer"))
    );
    assert_eq!(
        session_cutoff_error(LinkStatus::Away(AwayReason::AccountUnreachable)),
        (LinkError::CannotBeReached, Some("account_unreachable"))
    );
}

#[test]
fn computers_only_a_proved_peer_removal_ends_the_link() {
    assert!(is_removal(&LinkStatus::Away(AwayReason::RemovedByComputer)));
    for reason in [
        AwayReason::NotAnswering,
        AwayReason::AccountUnreachable,
        AwayReason::NoNetwork,
        AwayReason::ClosedWithoutAnswer,
        AwayReason::NotPaired,
        AwayReason::Failed,
    ] {
        assert!(!is_removal(&LinkStatus::Away(reason)), "{reason:?}");
    }
    assert!(!is_removal(&LinkStatus::Stopped));
}

fn unknown(may_have_effects: bool) -> OriginCallError {
    OriginCallError::OutcomeUnknown {
        may_have_effects,
        effect: EffectRef {
            incarnation: "i".into(),
            seq: 1,
        },
        cause: UnknownCause::DeadlinePassed,
        reason: "call deadline elapsed".into(),
    }
}

#[test]
fn a_read_without_its_terminal_maps_as_the_cutoff_says() {
    let peer = peer();
    assert_eq!(
        call_error(peer, unknown(false), true, "m"),
        LinkError::TimedOut
    );
    assert_eq!(
        call_error(peer, unknown(false), false, "m"),
        LinkError::CannotBeReached
    );
    assert_eq!(
        call_error(peer, OriginCallError::Deadline, false, "m"),
        LinkError::TimedOut
    );
    for error in [
        OriginCallError::InvalidDeadline,
        OriginCallError::SessionClosed,
    ] {
        assert_eq!(
            call_error(peer, error, true, "m"),
            LinkError::CannotBeReached
        );
    }
}

#[test]
fn a_catalog_refusal_is_not_a_lost_paired_read() {
    for past_cutoff in [false, true] {
        assert_eq!(
            call_error(
                peer(),
                OriginCallError::MutationRequired,
                past_cutoff,
                "route.head_choices"
            ),
            LinkError::ReadNotShared,
        );
    }
}

fn reply(kind: CallFrameKind, binary: bool, body: &[u8]) -> Terminal {
    Terminal {
        kind,
        binary,
        body: body.to_vec(),
    }
}

#[test]
fn a_restore_hint_explains_a_proven_unsent_change_but_cannot_prove_it() {
    let bytes = br#"{"code":"fed_target_unavailable","message":"unavailable","detail":{"host_reason":"restoring"}}"#;
    let answer = |verdict| {
        change_answer(
            peer(),
            Ok((reply(CallFrameKind::Error, false, bytes), verdict)),
            false,
            "send",
        )
    };
    assert_eq!(
        answer(MutationVerdict::DidNotRun),
        Err(LinkError::NotSentRestoring)
    );
    assert_eq!(
        answer(MutationVerdict::Unknown),
        Err(LinkError::CannotBeReached)
    );
    assert!(matches!(
        answer(MutationVerdict::Ran),
        Err(LinkError::Refused { .. })
    ));
}

#[test]
fn the_dispatch_verdict_decides_whether_a_lost_reply_is_safe_to_retry() {
    let response = || reply(CallFrameKind::Response, false, b"receipt");
    assert_eq!(
        change_answer(
            peer(),
            Ok((response(), MutationVerdict::Ran)),
            false,
            "send"
        ),
        Ok(b"receipt".to_vec())
    );
    assert_eq!(
        change_answer(
            peer(),
            Ok((response(), MutationVerdict::DidNotRun)),
            false,
            "send"
        ),
        Err(LinkError::NotSent { timed_out: false })
    );
    assert_eq!(
        change_answer(
            peer(),
            Ok((response(), MutationVerdict::Unknown)),
            false,
            "send"
        ),
        Err(LinkError::CannotBeReached)
    );
    // A vault that holds this app back answers so, and nothing ran. Setting
    // up approvals says it; for any other change the verdict stands alone.
    let held = || {
        reply(
            CallFrameKind::Error,
            false,
            br#"{"code":"fed_not_exposed","message":"not exposed"}"#,
        )
    };
    let answer = |method| {
        change_answer(
            peer(),
            Ok((held(), MutationVerdict::DidNotRun)),
            false,
            method,
        )
    };
    assert!(matches!(
        answer("secret.phone_keys_register"),
        Err(LinkError::Refused { code, .. }) if code == "fed_not_exposed"
    ));
    assert_eq!(answer("send"), Err(LinkError::NotSent { timed_out: false }));
    assert_eq!(
        change_answer(peer(), Err(OriginCallError::NotSent), true, "send"),
        Err(LinkError::NotSent { timed_out: true })
    );
    assert_eq!(
        change_answer(peer(), Err(unknown(true)), true, "send"),
        Err(LinkError::TimedOut)
    );
}

/// Both refusals recorded with `detail.reason` `"vault_hold"`, replayed through
/// the link's terminal, change-verdict and catalog-offer readers, stay a
/// refusal carrying their detail and leave the catalog's offer standing.
#[test]
fn recorded_vault_hold_refusals_stay_refusals_with_their_reason_and_offer() {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::catalog;

    let approver: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/callosum-desktop-approver-v2.6/cases.json"
    )))
    .unwrap();
    let from_approver = approver["vault_hold"]["held"]["reply"]
        .as_str()
        .unwrap()
        .as_bytes()
        .to_vec();
    let ops: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/remote-pairing-ops-v2/ops.json"
    )))
    .unwrap();
    let from_ops = serde_json::to_vec(
        &ops["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["id"] == "vault-hold-dispatch-refused")
            .unwrap()["outcome"]["error"],
    )
    .unwrap();

    fn expect_refused(result: Result<Vec<u8>, LinkError>, detail_json: &serde_json::Value) {
        match result {
            Err(error @ LinkError::Refused { .. }) => {
                let LinkError::Refused { code, detail, .. } = error else {
                    unreachable!()
                };
                assert_eq!(code, "fed_not_exposed");
                let detail: serde_json::Value =
                    serde_json::from_slice(&detail.expect("refusal detail kept")).unwrap();
                assert_eq!(&detail, detail_json);
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    for body in [from_approver, from_ops] {
        let detail_json =
            serde_json::from_slice::<serde_json::Value>(&body).unwrap()["detail"].clone();
        let terminal_reply = || reply(CallFrameKind::Error, false, &body);
        assert!(catalog::vault_hold_reply(&terminal_reply()));
        expect_refused(terminal(peer(), terminal_reply()), &detail_json);
        for method in [
            "access.approve",
            "secret.approve",
            "secret.list",
            "secret.phone_keys_register",
        ] {
            for verdict in [MutationVerdict::DidNotRun, MutationVerdict::Ran] {
                expect_refused(
                    change_answer(peer(), Ok((terminal_reply(), verdict)), false, method),
                    &detail_json,
                );
            }
        }
        // Checked catalog calls keep the refusal and its offer token.
        let detail = detail_json.to_string().into_bytes();
        for source in [
            change_answer(
                peer(),
                Ok((terminal_reply(), MutationVerdict::DidNotRun)),
                false,
                "access.approve",
            )
            .unwrap_err(),
            LinkError::Refused {
                code: "fed_not_exposed".into(),
                message: String::new(),
                detail: Some(detail.clone()),
            },
        ] {
            let offer = Arc::new(AtomicBool::new(true));
            let checked = catalog::checked_error(source.clone(), Some(&offer));
            assert!(matches!(checked, LinkError::Refused { .. }), "{checked:?}");
            assert!(offer.load(Ordering::Acquire));
        }
    }
}

/// Plain `fed_not_exposed` with no `detail.reason` (an older computer, or a
/// store that couldn't be read) keeps the link's earlier reading: unsent for
/// other changes, `NotExposed` for phone-key registration, and `OperationNotShared`
/// (with its offer token spent) for checked calls.
#[test]
fn refusals_without_hold_reason_keep_their_earlier_link_reading() {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::catalog;

    let older_approver: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/callosum-desktop-approver-v2.1/cases.json"
    )))
    .unwrap();
    let from_approver = older_approver["vault_hold"]["held"]["reply"]
        .as_str()
        .unwrap()
        .as_bytes()
        .to_vec();
    let older_ops: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/remote-pairing-ops-v1/ops.json"
    )))
    .unwrap();
    let from_ops = serde_json::to_vec(
        &older_ops["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["id"] == "vault-hold-dispatch-refused")
            .unwrap()["outcome"]["error"],
    )
    .unwrap();

    for body in [
        from_approver,
        from_ops,
        br#"{"code":"fed_not_exposed","message":"busy","detail":{"reason":"module_warming"}}"#
            .to_vec(),
    ] {
        let terminal_reply = || reply(CallFrameKind::Error, false, &body);
        assert!(!catalog::vault_hold_reply(&terminal_reply()));
        assert!(!catalog::vault_hold("fed_not_exposed", None));
        assert_eq!(
            change_answer(
                peer(),
                Ok((terminal_reply(), MutationVerdict::DidNotRun)),
                false,
                "access.approve"
            ),
            Err(LinkError::NotSent { timed_out: false })
        );
        assert_eq!(
            change_answer(
                peer(),
                Ok((terminal_reply(), MutationVerdict::DidNotRun)),
                false,
                "secret.approve"
            ),
            Err(LinkError::NotSent { timed_out: false })
        );
        assert!(matches!(
            change_answer(
                peer(),
                Ok((terminal_reply(), MutationVerdict::DidNotRun)),
                false,
                "secret.phone_keys_register"
            ),
            Err(LinkError::Refused { code, .. }) if code == "fed_not_exposed"
        ));
        assert!(catalog::unexposed(&terminal_reply()));
        let offer = Arc::new(AtomicBool::new(true));
        assert_eq!(
            catalog::checked_error(
                terminal(peer(), terminal_reply()).unwrap_err(),
                Some(&offer)
            ),
            LinkError::OperationNotShared
        );
        assert!(!offer.load(Ordering::Acquire));
    }
}

/// The change ran, but its answer is missing here: the link says it ran and
/// its answer is missing, never that it wasn't sent, and the log says why.
#[test]
fn a_change_whose_answer_was_too_long_is_unknown_and_its_log_line_says_so() {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let left_out = || OriginCallError::OutcomeUnknown {
        may_have_effects: true,
        effect: EffectRef {
            incarnation: "i".into(),
            seq: 1,
        },
        cause: UnknownCause::AnswerLeftOut,
        reason: "its answer is longer than this device allows".into(),
    };
    // `tracing` asks once whether anybody listens to a line of the log. With
    // a listener for the whole process the answer is yes on every thread.
    let _ = tracing::subscriber::set_global_default(Lines(Arc::default()));
    tracing::subscriber::with_default(Lines(lines.clone()), || {
        for timed_out in [false, true] {
            assert_eq!(
                change_answer(peer(), Err(left_out()), timed_out, "send"),
                Err(LinkError::AnswerGone)
            );
        }
    });
    let lines = lines.lock().unwrap();
    assert_eq!(lines.len(), 2);
    for line in &*lines {
        assert!(line.contains("cause=AnswerLeftOut"), "{line}");
    }
}

/// Recovery's `AnswerGone` reaches a change's caller as `OutcomeUnknown` with
/// `UnknownCause::AnswerLeftOut`, whatever kind the saved row kept. The change
/// ran on the other computer, so none of them may read as unsent or unreachable.
#[test]
fn a_change_whose_stored_answer_is_gone_ran_and_is_never_not_sent() {
    for reason in [
        "the change ran and ended with an error, but this device doesn't keep its answer",
        "the change ran and ended without an error, but this device doesn't keep its answer",
        "the change ran, but this device doesn't keep its answer",
    ] {
        let answer_gone = || OriginCallError::OutcomeUnknown {
            may_have_effects: true,
            effect: EffectRef {
                incarnation: "i".into(),
                seq: 7,
            },
            cause: UnknownCause::AnswerLeftOut,
            reason: reason.to_owned(),
        };
        for timed_out in [false, true] {
            assert_eq!(
                change_answer(peer(), Err(answer_gone()), timed_out, "send"),
                Err(LinkError::AnswerGone),
                "{reason}"
            );
        }
    }
    let words = LinkError::AnswerGone.to_string();
    assert_eq!(
        words,
        "The change ran on the other computer, but its answer is missing."
    );

    // Outcomes where nobody knows whether the change ran keep their reading:
    // not `NotSent`, and not a claim that the change ran.
    let peer = peer();
    for cause in [
        UnknownCause::DeadlinePassed,
        UnknownCause::ConnectionEnded,
        UnknownCause::NobodyKnows,
        UnknownCause::Stopped,
        UnknownCause::DeviceFailed,
    ] {
        let lost = || OriginCallError::OutcomeUnknown {
            may_have_effects: true,
            effect: EffectRef {
                incarnation: "i".into(),
                seq: 8,
            },
            cause,
            reason: "no answer".into(),
        };
        assert_eq!(
            change_answer(peer, Err(lost()), false, "send"),
            Err(LinkError::CannotBeReached)
        );
        assert_eq!(
            change_answer(peer, Err(lost()), true, "send"),
            Err(LinkError::TimedOut)
        );
    }
    for error in [OriginCallError::Ambiguous, OriginCallError::BodyOmitted] {
        assert_eq!(
            change_answer(peer, Err(error), false, "send"),
            Err(LinkError::CannotBeReached)
        );
    }
}

struct Lines(Arc<Mutex<Vec<String>>>);

impl Subscriber for Lines {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.is_event()
    }
    fn event(&self, event: &Event<'_>) {
        let mut line = String::new();
        event.record(&mut |field: &Field, value: &dyn Debug| {
            line += &format!("{}={value:?} ", field.name());
        });
        self.0.lock().unwrap().push(line);
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

#[test]
fn an_error_terminal_is_a_refusal_only_when_it_reads() {
    let peer = peer();
    let readable = br#"{"code":"not_found","message":"No such agent","detail":{"agent":"a"}}"#;
    assert_eq!(
        terminal(peer, reply(CallFrameKind::Error, false, readable)),
        Err(LinkError::Refused {
            code: "not_found".into(),
            message: "No such agent".into(),
            detail: Some(br#"{"agent":"a"}"#.to_vec()),
        })
    );
    for (binary, body) in [
        (true, &readable[..]),
        (false, br#"{"code":"not_found"}"#),
        (false, b"not json"),
        (false, br#"{"code":"","message":"m"}"#),
    ] {
        assert_eq!(
            terminal(peer, reply(CallFrameKind::Error, binary, body)),
            Err(LinkError::CannotBeReached)
        );
    }
    assert_eq!(
        terminal(peer, reply(CallFrameKind::Response, true, b"\x00")),
        Ok(b"\x00".to_vec())
    );
}

#[test]
fn a_watch_module_error_without_a_message_is_a_refusal_with_an_empty_one() {
    let ended = |reason: &str, body: &[u8]| WatchError::Ended {
        reason: reason.into(),
        body: body.to_vec(),
    };
    assert_eq!(
        watch_error(peer(), ended("module_error", br#"{"code":"busy"}"#)),
        LinkError::Refused {
            code: "busy".into(),
            message: String::new(),
            detail: None,
        }
    );
    assert_eq!(
        watch_error(peer(), ended("revoked", b"")),
        LinkError::CannotBeReached
    );
    assert_eq!(
        watch_error(peer(), WatchError::WriteTimedOut),
        LinkError::TimedOut
    );
}
