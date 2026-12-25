use serde_json::json;
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::super::tests::{FLEET_A, FLEET_B, STUDIO, at, in_fleet, never_set, route, showing};
use super::*;
use crate::panes::catalog::update::auto_updates::NoticeSerial;
use crate::wire::Op;

/// A read sent now and accepted over `route`, carrying `setting`.
fn read(state: &mut AutoUpdates, route: &RouteFacts, setting: &Setting) {
    super::super::tests::read(state, route, Some(setting));
}

fn key() -> String {
    "key".to_owned()
}

/// The change from `token`, prepared and sent over `route`.
fn send(state: &mut AutoUpdates, token: &Token, route: &RouteFacts) -> Command {
    let prepared = state.prepare(token, route, &mut key).expect("allowed");
    state.consume(prepared, route).expect("sent")
}

/// The request parameters a press was authorised for.
fn params(operation: &crate::gate::Operation) -> serde_json::Value {
    serde_json::from_str(&operation.choice).expect("the choice is the request's parameters")
}

fn refusal(code: &str) -> CallError {
    CallError::Module(ErrorBody::new(code, "refused"))
}

#[test]
fn a_change_sends_one_request_and_only_a_later_read_shows_its_result() {
    let link = route(1, 1);
    let (mut state, token) = showing(&never_set(), &link);
    let mut calls = 0;
    let mut keys = || {
        calls += 1;
        format!("key-{calls}")
    };

    let before = state.clone();
    let prepared = state.prepare(&token, &link, &mut keys).expect("allowed");
    assert_eq!(state, before, "preparing reserves nothing");
    assert_eq!(prepared.key, "key-1");
    assert_eq!(prepared.route, link);
    // The press is authorised for exactly the request it sends: the
    // opposite of the value shown, at the position shown.
    let operation = prepared.operation();
    assert_eq!(operation.kind, "catalog.auto_updates_set");
    assert_eq!(operation.target, "local:1");
    let wire = json!({"expect_log_position": 0, "on": true, "request_key": "key-1"});
    assert_eq!(params(&operation), wire);

    let command = state.consume(prepared, &link).expect("sent");
    assert_eq!(command.request.op(), Op::CatalogAutoUpdatesSet);
    assert_eq!(command.request.params(), &wire);
    assert_eq!(command.based_on, never_set());
    assert_eq!(
        command.attempt,
        AttemptId {
            key: "key-1".to_owned(),
            connection: 1,
            epoch: 1,
        }
    );
    assert_eq!(
        state.prepare(&token, &link, &mut keys).unwrap_err(),
        Refusal::Busy
    );

    let reply = command
        .based_on
        .answer(Ok(serde_json::to_vec(&json!({"result": {
            "changed_at_ms": 100,
            "changed_on": STUDIO,
            "log_position": 7,
            "on": true,
        }}))
        .unwrap()));
    assert_eq!(reply, Answer::Recorded(at(7, true)));
    assert_eq!(
        state.outcome(&command.attempt, &reply, Some(&link)),
        Some(ReadDemand)
    );
    assert_eq!(state.mark(None), Some(&at(7, true)));
    assert_eq!(state.token(&link), None, "the reply itself shows nothing");
    assert_eq!(
        state.outcome(&command.attempt, &reply, Some(&link)),
        None,
        "a second answer for the same change does nothing"
    );

    read(&mut state, &link, &at(7, true));
    let seven = state.token(&link).expect("the read shows the change");
    let next = state.prepare(&seven, &link, &mut keys).expect("allowed");
    assert_eq!(
        params(&next.operation()),
        json!({"expect_log_position": 7, "on": false, "request_key": "key-2"})
    );
    assert_eq!(calls, 2, "a key is drawn only for a prepared change");
}

#[test]
fn a_stale_token_sends_nothing() {
    let link = route(1, 1);
    let (mut state, seven) = showing(&at(7, true), &link);
    read(&mut state, &link, &at(8, false));
    assert_eq!(
        state.prepare(&seven, &link, &mut key).unwrap_err(),
        Refusal::Stale
    );

    // Prepared on a current token that a failed read then withdraws.
    let eight = state.token(&link).expect("8 is shown");
    let prepared = state.prepare(&eight, &link, &mut key).expect("allowed");
    state.failed();
    assert_eq!(
        state.prepare(&eight, &link, &mut key).unwrap_err(),
        Refusal::Unavailable
    );
    read(&mut state, &link, &at(8, false));
    assert_eq!(
        state.consume(prepared, &link).unwrap_err(),
        Refusal::Stale,
        "the value is back, under a new token"
    );
    assert_eq!(state.sent, None);
}

#[test]
fn a_change_dropped_unsent_needs_no_cancel() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(7, true), &link);
    let unsent = state.prepare(&token, &link, &mut key).expect("allowed");
    drop(unsent);

    let command = send(&mut state, &token, &link);
    assert_eq!(
        state.outcome(
            &command.attempt,
            &Answer::Recorded(at(8, false)),
            Some(&link)
        ),
        Some(ReadDemand)
    );
    assert_eq!(state.mark(None), Some(&at(8, false)));
}

#[test]
fn two_windows_racing_send_one_request() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(7, true), &link);
    let first = state.prepare(&token, &link, &mut key).expect("allowed");
    let second = state.prepare(&token, &link, &mut key).expect("allowed");

    let sent = [state.consume(first, &link), state.consume(second, &link)];
    assert!(sent[0].is_ok());
    assert_eq!(sent[1], Err(Refusal::Busy));
}

#[test]
fn a_notice_handled_between_preparing_and_sending_refuses_the_change() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(7, true), &link);
    let pending = RouteFacts {
        notice_pending: true,
        ..link.clone()
    };
    assert_eq!(
        state.prepare(&token, &pending, &mut key).unwrap_err(),
        Refusal::NoticePending
    );

    let prepared = state.prepare(&token, &link, &mut key).expect("allowed");
    // The notice came and its read was handled: nothing is pending, the
    // value is unchanged, but the switch may have moved and back.
    let handled = RouteFacts {
        notices: NoticeSerial { visit: 1, seen: 1 },
        ..link
    };
    assert!(state.is_current(&token, &handled));
    assert_eq!(
        state.consume(prepared, &handled).unwrap_err(),
        Refusal::Moved
    );
    assert_eq!(state.sent, None);
    assert!(
        state.prepare(&token, &handled, &mut key).is_ok(),
        "a change prepared afresh is allowed"
    );
}

#[test]
fn a_replaced_link_that_keeps_its_epoch_refuses_the_change() {
    let before = route(1, 5);
    let (mut state, token) = showing(&at(7, true), &before);
    let prepared = state.prepare(&token, &before, &mut key).expect("allowed");

    let after = route(2, 5);
    assert!(!state.is_current(&token, &after));
    assert_eq!(
        state.prepare(&token, &after, &mut key).unwrap_err(),
        Refusal::OtherLink
    );
    assert_eq!(
        state.consume(prepared, &after).unwrap_err(),
        Refusal::OtherLink
    );
    assert_eq!(state.sent, None);
}

#[test]
fn a_watch_gap_refuses_the_change() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(7, true), &link);
    let gap = RouteFacts {
        service: None,
        ..link.clone()
    };
    assert_eq!(
        state.prepare(&token, &gap, &mut key).unwrap_err(),
        Refusal::WatchGap
    );
    let prepared = state.prepare(&token, &link, &mut key).expect("allowed");
    assert_eq!(
        state.consume(prepared, &gap).unwrap_err(),
        Refusal::WatchGap
    );
}

#[test]
fn a_request_never_sent_frees_the_slot_and_waits_for_a_read() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(7, true), &link);
    let command = send(&mut state, &token, &link);
    // Whoever sends it could not, and reports so at once.
    assert_eq!(
        state.outcome(&command.attempt, &Answer::NotSent, Some(&link)),
        Some(ReadDemand)
    );
    assert_eq!(state.sent, None);
    assert_eq!(state.mark(None), Some(&at(7, true)));
    assert_eq!(
        state.prepare(&token, &link, &mut key).unwrap_err(),
        Refusal::Verifying
    );

    read(&mut state, &link, &at(7, true));
    assert!(state.prepare(&token, &link, &mut key).is_ok());
}

#[test]
fn a_read_sent_before_the_answer_keeps_the_barrier() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(7, true), &link);
    let command = send(&mut state, &token, &link);
    let early = state.issue();
    let _ = state.outcome(&command.attempt, &Answer::Unknown, Some(&link));

    state.accepted(early, &link, Some(&at(8, false)));
    let eight = state
        .token(&link)
        .expect("the read still updates the value");
    assert_eq!(eight.setting(), &at(8, false));
    assert_eq!(
        state.prepare(&eight, &link, &mut key).unwrap_err(),
        Refusal::Verifying,
        "but it may predate the change"
    );
}

#[test]
fn a_read_sent_after_the_answer_lifts_the_barrier() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(7, true), &link);
    let command = send(&mut state, &token, &link);
    let _ = state.outcome(&command.attempt, &Answer::Unknown, Some(&link));

    // The read the answer asks for joins one already due: it is sent after
    // the answer, so it is the one that counts.
    let later = state.issue();
    state.failed();
    assert_eq!(
        state.prepare(&token, &link, &mut key).unwrap_err(),
        Refusal::Verifying,
        "a failed read proves nothing"
    );
    state.accepted(later, &link, Some(&at(8, false)));
    let eight = state.token(&link).expect("shown");
    assert!(state.prepare(&eight, &link, &mut key).is_ok());
}

#[test]
fn every_unclear_answer_asks_for_a_read_and_moves_nothing() {
    let link = route(1, 1);
    let unclear = [
        // The change asked for Off above 7.
        Answer::Recorded(at(8, true)),
        Answer::Recorded(at(7, false)),
        // A record from another fleet's log is not this change.
        Answer::Recorded(in_fleet(FLEET_A, 8, false)),
        Answer::Changed(None),
        // Nor is another fleet's current value this fleet's.
        Answer::Changed(Some(in_fleet(FLEET_A, 9, true))),
        Answer::KeyConflict,
        Answer::Declined,
        Answer::TimedOut,
        Answer::Unavailable,
        Answer::NotReady,
        Answer::NotSent,
        Answer::Unknown,
    ];
    for reply in unclear {
        let (mut state, token) = showing(&at(7, true), &link);
        let command = send(&mut state, &token, &link);
        assert_eq!(
            state.outcome(&command.attempt, &reply, Some(&link)),
            Some(ReadDemand),
            "{reply:?}"
        );
        assert_eq!(state.mark(None), Some(&at(7, true)), "{reply:?}");
        assert_eq!(state.mark(Some(FLEET_A)), None, "{reply:?}");
        assert_eq!(state.sent, None, "{reply:?}");
        assert!(state.is_current(&token, &link), "{reply:?}");
        assert_eq!(
            state.prepare(&token, &link, &mut key).unwrap_err(),
            Refusal::Verifying,
            "{reply:?}"
        );
        read(&mut state, &link, &at(7, true));
        assert!(
            state.prepare(&token, &link, &mut key).is_ok(),
            "{reply:?}: the read sent after it lifts the barrier"
        );
    }
}

#[test]
fn a_reused_request_key_is_never_a_success() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(7, true), &link);
    let command = send(&mut state, &token, &link);
    let reply = command
        .based_on
        .answer(Err(refusal("request_key_conflict")));
    assert_eq!(reply, Answer::KeyConflict);
    assert_eq!(
        state.outcome(&command.attempt, &reply, Some(&link)),
        Some(ReadDemand)
    );
    assert_eq!(state.mark(None), Some(&at(7, true)));
    assert!(state.is_current(&token, &link));
}

#[test]
fn a_refusal_naming_the_current_value_raises_the_mark() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(7, true), &link);
    let command = send(&mut state, &token, &link);
    let _ = state.outcome(
        &command.attempt,
        &Answer::Changed(Some(at(9, false))),
        Some(&link),
    );
    assert_eq!(state.mark(None), Some(&at(9, false)));
    assert_eq!(state.token(&link), None);

    read(&mut state, &link, &at(7, true));
    assert_eq!(state.token(&link), None, "an older read never shows again");
    read(&mut state, &link, &at(9, false));
    assert!(state.token(&link).is_some_and(|nine| nine != token));
}

#[test]
fn a_refusal_naming_the_value_already_held_still_ends_the_token() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(7, true), &link);
    let command = send(&mut state, &token, &link);
    let _ = state.outcome(
        &command.attempt,
        &Answer::Changed(Some(at(7, true))),
        Some(&link),
    );
    assert_eq!(state.mark(None), Some(&at(7, true)));
    assert!(!state.is_current(&token, &link));
    read(&mut state, &link, &at(7, true));
    let again = state.token(&link).expect("shown again");
    assert_ne!(again, token);
}

#[test]
fn a_late_success_below_a_newer_read_has_no_effect() {
    let link = route(1, 1);
    let (mut state, token) = showing(&never_set(), &link);
    let command = send(&mut state, &token, &link);
    // A read at a newer position, written by another computer, arrives
    // before the reply to this computer's own change.
    read(&mut state, &link, &at(8, false));
    let eight = state.token(&link).expect("8 is shown");

    let reply = Answer::Recorded(at(7, true));
    assert_eq!(
        state.outcome(&command.attempt, &reply, Some(&link)),
        Some(ReadDemand)
    );
    assert_eq!(state.mark(None), Some(&at(8, false)));
    assert!(state.is_current(&eight, &link));

    let answered = state.clone();
    assert_eq!(state.outcome(&command.attempt, &reply, Some(&link)), None);
    assert_eq!(state, answered, "a replayed answer changes nothing");
}

#[test]
fn an_answer_for_a_change_not_in_flight_does_nothing() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(7, true), &link);
    let command = send(&mut state, &token, &link);
    let other = AttemptId {
        key: "other".to_owned(),
        ..command.attempt.clone()
    };
    let before = state.clone();
    assert_eq!(
        state.outcome(&other, &Answer::Recorded(at(8, false)), Some(&link)),
        None
    );
    assert_eq!(state, before);
}

/// A change sent over one link whose answer drains after the link was
/// replaced: the slot is held until then, and the answer changes nothing
/// the new link shows.
fn an_answer_from_a_replaced_link(reply: Answer) {
    let old = route(1, 1);
    let (mut state, token) = showing(&at(7, true), &old);
    let command = send(&mut state, &token, &old);

    let new = route(2, 2);
    read(&mut state, &new, &at(7, true));
    let fresh = state.token(&new).expect("the new link shows its own read");
    assert_eq!(
        state.prepare(&fresh, &new, &mut key).unwrap_err(),
        Refusal::Busy,
        "the old call has not drained"
    );

    assert_eq!(
        state.outcome(&command.attempt, &reply, Some(&new)),
        Some(ReadDemand)
    );
    assert_eq!(state.mark(None), Some(&at(7, true)));
    assert!(state.is_current(&fresh, &new));
    assert_eq!(
        state.prepare(&fresh, &new, &mut key).unwrap_err(),
        Refusal::Verifying,
        "a new change waits for a read sent after the drain"
    );
    read(&mut state, &new, &at(7, true));
    assert!(state.prepare(&fresh, &new, &mut key).is_ok());
}

#[test]
fn a_success_from_a_replaced_link_changes_nothing() {
    an_answer_from_a_replaced_link(Answer::Recorded(at(8, false)));
}

#[test]
fn a_refusal_from_a_replaced_link_changes_nothing() {
    an_answer_from_a_replaced_link(Answer::Changed(Some(at(9, false))));
}

#[test]
fn the_timeout_of_a_call_from_a_replaced_link_frees_the_slot() {
    an_answer_from_a_replaced_link(Answer::Unknown);
}

#[test]
fn an_answer_from_a_replaced_link_that_kept_its_epoch_changes_nothing() {
    let replies = [
        Answer::Recorded(at(8, false)),
        Answer::Changed(Some(at(9, false))),
    ];
    for reply in replies {
        let old = route(1, 5);
        let (mut state, token) = showing(&at(7, true), &old);
        let command = send(&mut state, &token, &old);

        // The link is replaced by one that reuses the epoch value; only the
        // connection counter tells them apart.
        let new = route(2, 5);
        read(&mut state, &new, &at(7, true));
        let fresh = state.token(&new).expect("the new link shows its own read");

        assert_eq!(
            state.outcome(&command.attempt, &reply, Some(&new)),
            Some(ReadDemand),
            "{reply:?}"
        );
        assert_eq!(state.mark(None), Some(&at(7, true)), "{reply:?}");
        assert!(state.is_current(&fresh, &new), "{reply:?}");
    }
}

#[test]
fn a_success_with_no_live_link_changes_nothing() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(7, true), &link);
    let command = send(&mut state, &token, &link);
    assert_eq!(
        state.outcome(&command.attempt, &Answer::Recorded(at(8, false)), None),
        Some(ReadDemand)
    );
    assert_eq!(state.mark(None), Some(&at(7, true)));
    assert_eq!(state.sent, None);
}

#[test]
fn a_change_names_the_fleet_its_token_was_read_for() {
    let link = route(1, 1);
    let (mut state, token) = showing(&in_fleet(FLEET_A, 7, true), &link);
    let prepared = state.prepare(&token, &link, &mut key).expect("allowed");
    let wire = json!({
        "expect_fleet": FLEET_A, "expect_log_position": 7, "on": false, "request_key": "key",
    });
    assert_eq!(params(&prepared.operation()), wire);
    let command = state.consume(prepared, &link).expect("sent");
    assert_eq!(command.request.params(), &wire);
    assert_eq!(command.based_on, in_fleet(FLEET_A, 7, true));
}

#[test]
fn a_token_read_for_one_fleet_refuses_a_press_after_the_fleet_changed() {
    let link = route(1, 1);
    let (mut state, a) = showing(&in_fleet(FLEET_A, 0, false), &link);
    let prepared = state.prepare(&a, &link, &mut key).expect("allowed");
    // The same position and value, but in another fleet's log.
    read(&mut state, &link, &in_fleet(FLEET_B, 0, false));
    assert_eq!(
        state.prepare(&a, &link, &mut key).unwrap_err(),
        Refusal::Stale
    );
    assert_eq!(state.consume(prepared, &link).unwrap_err(), Refusal::Stale);
    assert_eq!(state.sent, None);
    let b = state.token(&link).expect("b is shown");
    let command = send(&mut state, &b, &link);
    assert_eq!(command.request.params()["expect_fleet"], FLEET_B);
}

#[test]
fn an_answer_for_one_fleet_changes_nothing_about_another() {
    let replies = [
        Answer::Recorded(in_fleet(FLEET_A, 8, false)),
        Answer::Changed(Some(in_fleet(FLEET_A, 9, false))),
    ];
    for reply in replies {
        let link = route(1, 1);
        let (mut state, a) = showing(&in_fleet(FLEET_A, 7, true), &link);
        let command = send(&mut state, &a, &link);
        // The computer moved to another fleet while the change was out.
        read(&mut state, &link, &in_fleet(FLEET_B, 3, false));
        let b = state.token(&link).expect("b is shown");

        assert_eq!(
            state.outcome(&command.attempt, &reply, Some(&link)),
            Some(ReadDemand),
            "{reply:?}"
        );
        assert!(state.is_current(&b, &link), "{reply:?}");
        assert_eq!(
            state.mark(Some(FLEET_B)),
            Some(&in_fleet(FLEET_B, 3, false)),
            "{reply:?}"
        );
        assert!(
            state
                .mark(Some(FLEET_A))
                .is_some_and(|mark| mark.position() > 7),
            "{reply:?}: only a's own mark rises"
        );
        // The answer still asks for a read before the next change.
        assert_eq!(
            state.prepare(&b, &link, &mut key).unwrap_err(),
            Refusal::Verifying,
            "{reply:?}"
        );
        read(&mut state, &link, &in_fleet(FLEET_B, 3, false));
        assert!(state.prepare(&b, &link, &mut key).is_ok(), "{reply:?}");
    }
}

/// After an answer the app waits for a read sent after it. A read sent
/// before the answer, however late it arrives, doesn't end the wait; a read
/// sent after it ends the wait whether it is accepted or fails, though only
/// an accepted one permits the next change.
#[test]
fn only_a_read_sent_after_the_answer_ends_the_wait_for_it() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(7, true), &link);
    let command = send(&mut state, &token, &link);
    assert!(!state.awaiting_read(), "the change is out, not answered");
    let early = state.issue();
    let _ = state.outcome(&command.attempt, &Answer::Unknown, Some(&link));
    assert!(state.awaiting_read());
    state.accepted(early, &link, Some(&at(7, true)));
    assert!(state.awaiting_read(), "sent before the answer");
    state.read_failed(early);
    assert!(state.awaiting_read(), "sent before the answer");

    let later = state.issue();
    state.read_failed(later);
    assert!(
        !state.awaiting_read(),
        "a failed read after the answer ends it"
    );
    assert_eq!(state.token(&link), None);
    read(&mut state, &link, &at(7, true));
    let shown = state.token(&link).expect("shown again");
    assert!(state.prepare(&shown, &link, &mut key).is_ok());

    // When no read can confirm the switch any more, the wait ends too.
    let command = send(&mut state, &shown, &link);
    let _ = state.outcome(&command.attempt, &Answer::Unknown, Some(&link));
    assert!(state.awaiting_read());
    state.failed();
    assert!(!state.awaiting_read());
}
