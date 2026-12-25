use std::{
    fmt::Debug,
    sync::{Arc, Mutex},
    time::Duration,
};

use cortexkit_fed_client::{MutationVerdict, OriginCallError, Terminal, UnknownCause, WatchError};
use fed_core::{
    frame::{CallFrameKind, EffectRef},
    identity::PublicKey,
};
use tracing::{
    Event, Metadata, Subscriber,
    field::Field,
    span::{Attributes, Id, Record},
};

use super::{answers::*, library_deadline_ms};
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

fn unknown() -> OriginCallError {
    OriginCallError::OutcomeUnknown {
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
    assert_eq!(call_error(peer, unknown(), true, "m"), LinkError::TimedOut);
    assert_eq!(
        call_error(peer, unknown(), false, "m"),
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
        change_answer(peer(), Err(unknown()), true, "send"),
        Err(LinkError::TimedOut)
    );
}

/// The change ran, but nobody here can read whether it succeeded, so it counts
/// as unknown and the log says why.
#[test]
fn a_change_whose_answer_was_too_long_is_unknown_and_its_log_line_says_so() {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let left_out = || OriginCallError::OutcomeUnknown {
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
        for (timed_out, expected) in [
            (false, LinkError::CannotBeReached),
            (true, LinkError::TimedOut),
        ] {
            assert_eq!(
                change_answer(peer(), Err(left_out()), timed_out, "send"),
                Err(expected)
            );
        }
    });
    let lines = lines.lock().unwrap();
    assert_eq!(lines.len(), 2);
    for line in &*lines {
        assert!(line.contains("cause=AnswerLeftOut"), "{line}");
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
