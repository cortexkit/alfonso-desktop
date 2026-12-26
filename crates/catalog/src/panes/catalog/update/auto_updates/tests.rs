use serde_json::{Value, json};

use super::*;

pub(super) const STUDIO: &str = "4f1c2a9be07d43e8a5b6c7d8e9f0a1b2";
const LAPTOP: &str = "9a8b7c6d5e4f30214365768798a9bacb";
/// Two fleets' registry ids.
pub(super) const FLEET_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
pub(super) const FLEET_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

/// The switch as the inventory spells it, read the way the inventory is:
/// None for one the service could not have reported.
pub(super) fn setting(value: Value) -> Option<Setting> {
    serde_json::from_value(value).ok()
}

/// The switch of a computer in no fleet as the service reports it after a
/// change at `position`.
pub(super) fn changed(on: bool, position: u64, at_ms: i64, by: &str) -> Setting {
    setting(json!({"on": on, "log_position": position, "changed_at_ms": at_ms, "changed_on": by}))
        .expect("a valid switch")
}

pub(super) fn at(position: u64, on: bool) -> Setting {
    changed(on, position, 100, STUDIO)
}

/// The switch of `fleet` at `position`: never set at 0, else set by the
/// studio computer.
pub(super) fn in_fleet(fleet: &str, position: u64, on: bool) -> Setting {
    let mut value = json!({"fleet": fleet, "on": on, "log_position": position});
    if position > 0 {
        value["changed_at_ms"] = json!(100);
        value["changed_on"] = json!(STUDIO);
    }
    setting(value).expect("a valid switch")
}

/// The switch before anyone has set it.
pub(super) fn never_set() -> Setting {
    setting(json!({"on": false, "log_position": 0})).expect("a valid switch")
}

pub(super) fn route(connection: u64, epoch: u64) -> RouteFacts {
    RouteFacts {
        connection,
        epoch,
        service: Some(ServiceContinuity {
            incarnation: "first".to_owned(),
            watch: 1,
        }),
        notice_pending: false,
        notices: NoticeSerial { visit: 1, seen: 0 },
    }
}

/// A read sent now and accepted over `route`.
pub(super) fn read(state: &mut AutoUpdates, route: &RouteFacts, setting: Option<&Setting>) {
    let issue = state.issue();
    state.accepted(issue, route, setting);
}

/// A state that has shown `setting` over `route`, with its token.
pub(super) fn showing(setting: &Setting, route: &RouteFacts) -> (AutoUpdates, Token) {
    let mut state = AutoUpdates::default();
    read(&mut state, route, Some(setting));
    let token = state.token(route).expect("a first read is shown");
    assert_eq!(token.setting(), setting);
    (state, token)
}

#[test]
fn issued_reads_are_numbered_in_increasing_order() {
    let mut state = AutoUpdates::default();
    let first = state.issue();
    let second = state.issue();
    let third = state.issue();
    assert!(first < second && second < third);
}

#[test]
fn a_replayed_older_read_never_brings_its_value_back() {
    let link = route(1, 1);
    let mut state = AutoUpdates::default();
    read(&mut state, &link, Some(&at(7, true)));
    let seven = state.token(&link).expect("7 is shown");
    // Both copies carry the same time: only the position says which is newer.
    read(&mut state, &link, Some(&at(8, false)));
    let eight = state.token(&link).expect("8 is shown");
    assert!(!eight.setting().on());
    assert_ne!(seven, eight);

    read(&mut state, &link, Some(&at(7, true)));
    assert_eq!(state.mark(None), Some(&at(8, false)));
    assert_eq!(state.token(&link), None);
    assert!(!state.is_current(&seven, &link));
    assert!(!state.is_current(&eight, &link));
}

/// Off 8 → On 8 → On 8 → Off 8 → 9, where the two copies at 8 differ only
/// as `other` does from `first`.
fn a_conflict_holds_until_a_higher_read(first: Setting, other: Setting) {
    assert_ne!(first, other);
    let link = route(1, 1);
    let (mut state, before) = showing(&first, &link);

    read(&mut state, &link, Some(&other));
    assert_eq!(state.token(&link), None, "two values at 8 conflict");
    read(&mut state, &link, Some(&other));
    assert_eq!(
        state.token(&link),
        None,
        "repeating the newcomer settles nothing"
    );
    read(&mut state, &link, Some(&first));
    assert_eq!(
        state.token(&link),
        None,
        "repeating the original settles nothing"
    );
    assert!(!state.is_current(&before, &link));

    read(&mut state, &link, Some(&at(9, true)));
    let after = state.token(&link).expect("a higher read ends the conflict");
    assert_eq!(after.setting(), &at(9, true));
    assert_ne!(after, before);
    assert!(!state.is_current(&before, &link));
}

#[test]
fn values_that_differ_at_one_position_conflict_until_a_higher_read() {
    a_conflict_holds_until_a_higher_read(at(8, false), at(8, true));
}

#[test]
fn a_different_time_alone_at_one_position_is_a_conflict() {
    a_conflict_holds_until_a_higher_read(
        changed(false, 8, 100, STUDIO),
        changed(false, 8, 101, STUDIO),
    );
}

#[test]
fn a_different_computer_alone_at_one_position_is_a_conflict() {
    a_conflict_holds_until_a_higher_read(
        changed(false, 8, 100, STUDIO),
        changed(false, 8, 100, LAPTOP),
    );
}

#[test]
fn a_lower_copy_after_a_reconnect_never_restores_the_setting() {
    let before = route(1, 1);
    let (mut state, old) = showing(&at(8, true), &before);

    let after = route(2, 2);
    read(&mut state, &after, Some(&at(7, false)));
    assert_eq!(state.token(&after), None);
    read(&mut state, &after, Some(&at(7, false)));
    assert_eq!(state.token(&after), None);
    assert_eq!(
        state.token(&before),
        None,
        "the old link's value was withdrawn"
    );
    assert!(!state.is_current(&old, &before));
    assert_eq!(state.mark(None), Some(&at(8, true)));

    read(&mut state, &after, Some(&at(8, true)));
    let new = state.token(&after).expect("the mark itself is shown again");
    assert_ne!(new, old);
}

#[test]
fn a_failed_read_keeps_the_mark() {
    let link = route(1, 1);
    let (mut state, _) = showing(&at(8, true), &link);
    state.failed();
    assert_eq!(state.token(&link), None);
    assert_eq!(state.mark(None), Some(&at(8, true)));
    read(&mut state, &link, Some(&at(7, true)));
    assert_eq!(state.token(&link), None);
}

#[test]
fn a_receipt_raises_the_mark_but_only_a_read_shows_it() {
    let link = route(1, 1);
    let (mut state, never) = showing(&never_set(), &link);

    state.receipt(&at(7, true));
    assert_eq!(state.mark(None), Some(&at(7, true)));
    assert_eq!(state.token(&link), None, "a receipt never shows a value");

    read(&mut state, &link, Some(&never_set()));
    assert_eq!(
        state.token(&link),
        None,
        "the read is older than the change"
    );
    read(&mut state, &link, Some(&at(7, true)));
    let seven = state.token(&link).expect("a read at the mark shows it");
    assert_eq!(seven.setting(), &at(7, true));
    assert!(!state.is_current(&never, &link));
}

#[test]
fn a_receipt_above_a_conflict_lets_a_matching_read_end_it() {
    let link = route(1, 1);
    let (mut state, _) = showing(&at(8, false), &link);
    read(&mut state, &link, Some(&at(8, true)));
    assert_eq!(state.token(&link), None);

    state.receipt(&at(9, true));
    assert_eq!(state.token(&link), None);
    read(&mut state, &link, Some(&at(9, true)));
    let nine = state
        .token(&link)
        .expect("a read above the conflict ends it");
    assert_eq!(nine.setting(), &at(9, true));
}

#[test]
fn a_receipt_that_contradicts_the_mark_is_a_conflict() {
    let link = route(1, 1);
    let (mut state, before) = showing(&at(8, true), &link);
    state.receipt(&changed(true, 8, 100, LAPTOP));
    assert_eq!(state.token(&link), None);
    read(&mut state, &link, Some(&at(8, true)));
    assert_eq!(state.token(&link), None, "the conflict holds at 8");
    assert!(!state.is_current(&before, &link));
}

#[test]
fn a_late_receipt_below_a_newer_read_changes_nothing() {
    let link = route(1, 1);
    let mut state = AutoUpdates::default();
    read(&mut state, &link, Some(&never_set()));
    // The watch reports a later change before the reply to this computer's
    // own change at 7 comes back.
    read(&mut state, &link, Some(&at(8, false)));
    let eight = state.token(&link).expect("8 is shown");
    let before = state.clone();

    state.receipt(&at(7, true));
    assert_eq!(state, before);
    assert_eq!(state.mark(None), Some(&at(8, false)));
    assert!(state.is_current(&eight, &link));
}

#[test]
fn a_receipt_equal_to_the_mark_changes_nothing() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(8, true), &link);
    state.receipt(&at(8, true));
    assert!(state.is_current(&token, &link));
}

#[test]
fn an_identical_read_leaves_the_state_as_it_was() {
    let link = route(1, 1);
    let (mut state, _) = showing(&at(8, true), &link);
    // Numbering a read is a change of its own, so it comes before the copy.
    let issue = state.issue();
    let before = state.clone();
    state.accepted(issue, &link, Some(&at(8, true)));
    assert_eq!(state, before);

    let issue = state.issue();
    state.failed();
    let failed = state.clone();
    state.failed();
    state.accepted(issue, &link, None);
    assert_eq!(state, failed, "repeating a withdrawal changes nothing more");
}

// One test per event the token must answer to: kept, or replaced by a new
// one that no earlier token equals.

#[test]
fn token_survives_an_identical_scheduled_read() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(8, true), &link);
    read(&mut state, &link, Some(&at(8, true)));
    assert_eq!(state.token(&link), Some(token));
}

#[test]
fn token_survives_a_notice_or_resync_then_an_identical_read() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(8, true), &link);

    let pending = RouteFacts {
        notice_pending: true,
        ..link.clone()
    };
    assert!(state.is_current(&token, &pending));
    let handled = RouteFacts {
        notices: NoticeSerial { visit: 1, seen: 1 },
        ..link.clone()
    };
    read(&mut state, &handled, Some(&at(8, true)));
    assert!(state.is_current(&token, &handled));

    // The watch is interrupted, then starts again over the same incarnation
    // of the service.
    let interrupted = RouteFacts {
        service: None,
        notice_pending: true,
        ..handled.clone()
    };
    assert!(state.is_current(&token, &interrupted));
    let resumed = RouteFacts {
        service: Some(ServiceContinuity {
            incarnation: "first".to_owned(),
            watch: 2,
        }),
        notices: NoticeSerial { visit: 1, seen: 2 },
        ..link
    };
    read(&mut state, &resumed, Some(&at(8, true)));
    assert_eq!(state.token(&resumed), Some(token));
}

#[test]
fn token_is_new_after_a_failed_read() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(8, true), &link);
    state.failed();
    assert_eq!(state.token(&link), None);
    read(&mut state, &link, Some(&at(8, true)));
    let new = state.token(&link).expect("shown again");
    assert_ne!(new, token);
    assert!(!state.is_current(&token, &link));
}

#[test]
fn token_is_new_after_a_read_without_the_switch() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(8, true), &link);
    read(&mut state, &link, None);
    assert_eq!(state.token(&link), None);
    read(&mut state, &link, Some(&at(8, true)));
    assert_ne!(state.token(&link).expect("shown again"), token);
}

#[test]
fn token_is_new_after_a_read_with_an_unreadable_switch() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(8, true), &link);
    // Switched on without ever having been set contradicts itself.
    let unreadable = setting(json!({"on": true, "log_position": 0}));
    assert_eq!(unreadable, None);
    read(&mut state, &link, unreadable.as_ref());
    assert_eq!(state.token(&link), None);
    read(&mut state, &link, Some(&at(8, true)));
    assert_ne!(state.token(&link).expect("shown again"), token);
}

#[test]
fn token_is_new_after_a_conflict_ends() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(8, true), &link);
    read(&mut state, &link, Some(&at(8, false)));
    read(&mut state, &link, Some(&at(9, true)));
    let new = state.token(&link).expect("shown after the conflict");
    assert_ne!(new, token);
    assert!(!state.is_current(&token, &link));
}

#[test]
fn token_is_new_after_a_reconnect() {
    let before = route(1, 1);
    let (mut state, token) = showing(&at(8, true), &before);
    let after = route(2, 2);
    assert_eq!(
        state.token(&after),
        None,
        "not before a read on the new link"
    );
    read(&mut state, &after, Some(&at(8, true)));
    let new = state.token(&after).expect("shown after a read");
    assert_ne!(new, token);
    assert!(!state.is_current(&token, &after));
    assert!(!state.is_current(&token, &before));
}

#[test]
fn token_is_new_after_a_link_replacement_that_keeps_the_epoch() {
    let before = route(1, 5);
    let (mut state, token) = showing(&at(8, true), &before);
    let after = route(2, 5);
    assert_eq!(
        state.token(&after),
        None,
        "not before a read on the new link"
    );
    read(&mut state, &after, Some(&at(8, true)));
    let new = state.token(&after).expect("shown after a read");
    assert_ne!(new, token);
    assert!(!state.is_current(&token, &after));
}

#[test]
fn token_survives_hiding_and_showing_the_page() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(8, true), &link);
    // Hiding the page stops the watch and showing it starts another on the
    // same link, over the same service.
    let shown = RouteFacts {
        service: Some(ServiceContinuity {
            incarnation: "first".to_owned(),
            watch: 2,
        }),
        notices: NoticeSerial { visit: 3, seen: 0 },
        ..link
    };
    assert!(state.is_current(&token, &shown));
    read(&mut state, &shown, Some(&at(8, true)));
    assert_eq!(state.token(&shown), Some(token));
}

#[test]
fn token_is_new_at_a_higher_position() {
    let link = route(1, 1);
    let (mut state, token) = showing(&at(8, true), &link);
    read(&mut state, &link, Some(&at(9, true)));
    let new = state.token(&link).expect("9 is shown");
    assert_eq!(new.setting(), &at(9, true));
    assert_ne!(new, token);
    assert!(!state.is_current(&token, &link));
}

// Each fleet, and a computer in no fleet, has its own log: positions are
// compared only within one.

#[test]
fn a_new_fleet_at_the_same_position_is_shown_under_a_new_token() {
    let link = route(1, 1);
    let (mut state, a) = showing(&in_fleet(FLEET_A, 0, false), &link);
    read(&mut state, &link, Some(&in_fleet(FLEET_B, 0, false)));
    let b = state
        .token(&link)
        .expect("the other fleet's value is shown");
    assert_eq!(b.setting(), &in_fleet(FLEET_B, 0, false));
    assert_ne!(b, a);
    assert!(!state.is_current(&a, &link));
    assert_eq!(
        state.mark(Some(FLEET_A)),
        Some(&in_fleet(FLEET_A, 0, false))
    );
    assert_eq!(
        state.mark(Some(FLEET_B)),
        Some(&in_fleet(FLEET_B, 0, false))
    );
}

#[test]
fn returning_to_a_fleet_never_goes_below_its_own_mark() {
    let link = route(1, 1);
    let (mut state, _) = showing(&in_fleet(FLEET_A, 8, true), &link);
    read(&mut state, &link, Some(&in_fleet(FLEET_B, 3, false)));
    let b = state.token(&link).expect("b's own log starts lower");
    assert_eq!(b.setting(), &in_fleet(FLEET_B, 3, false));

    read(&mut state, &link, Some(&in_fleet(FLEET_A, 5, false)));
    assert_eq!(state.token(&link), None, "5 is below a's mark of 8");
    assert!(!state.is_current(&b, &link));
    assert_eq!(state.mark(Some(FLEET_A)), Some(&in_fleet(FLEET_A, 8, true)));
    read(&mut state, &link, Some(&in_fleet(FLEET_A, 8, true)));
    assert!(
        state.token(&link).is_some(),
        "a's mark itself is shown again"
    );
}

#[test]
fn leaving_a_fleet_shows_the_computer_s_own_switch() {
    let link = route(1, 1);
    let (mut state, a) = showing(&in_fleet(FLEET_A, 8, true), &link);
    read(&mut state, &link, Some(&at(2, false)));
    let own = state.token(&link).expect("no fleet is a log of its own");
    assert_eq!(own.setting(), &at(2, false));
    assert_ne!(own, a);
    assert_eq!(state.mark(None), Some(&at(2, false)));
}

#[test]
fn a_conflict_in_one_fleet_holds_nothing_of_another() {
    let link = route(1, 1);
    let (mut state, _) = showing(&in_fleet(FLEET_A, 8, false), &link);
    read(&mut state, &link, Some(&in_fleet(FLEET_A, 8, true)));
    assert_eq!(state.token(&link), None);
    read(&mut state, &link, Some(&in_fleet(FLEET_B, 8, true)));
    assert!(state.token(&link).is_some(), "b's log has no conflict");
    read(&mut state, &link, Some(&in_fleet(FLEET_A, 8, false)));
    assert_eq!(state.token(&link), None, "a's conflict still holds at 8");
}

#[test]
fn a_receipt_for_one_fleet_changes_nothing_shown_of_another() {
    let link = route(1, 1);
    let (mut state, b) = showing(&in_fleet(FLEET_B, 3, false), &link);
    state.receipt(&in_fleet(FLEET_A, 9, true));
    assert!(state.is_current(&b, &link));
    assert_eq!(state.mark(Some(FLEET_A)), Some(&in_fleet(FLEET_A, 9, true)));
    assert_eq!(
        state.mark(Some(FLEET_B)),
        Some(&in_fleet(FLEET_B, 3, false))
    );
}

/// A new link and a read that failed leave the switch drawn as it was, with
/// nothing to base a change on. A read or an answer that left the value
/// unknown takes it away.
#[test]
fn a_switch_read_again_stays_drawn_until_something_is_known_of_it() {
    let link = route(1, 1);
    let new = route(2, 2);
    let (mut state, _) = showing(&at(8, true), &link);
    assert_eq!(state.drawn(), Some(&at(8, true)));
    assert_eq!(state.token(&new), None);
    assert_eq!(state.drawn(), Some(&at(8, true)), "over a new link");
    let issue = state.issue();
    state.read_failed(issue);
    assert_eq!(state.token(&link), None);
    assert_eq!(state.drawn(), Some(&at(8, true)), "after a failed read");
    let issue = state.issue();
    state.read_failed(issue);
    assert_eq!(state.drawn(), Some(&at(8, true)), "after another");
    read(&mut state, &new, Some(&at(8, true)));
    assert_eq!(state.drawn(), Some(&at(8, true)));

    let mut unread = state.clone();
    read(&mut unread, &new, None);
    assert_eq!(unread.drawn(), None, "a read without the switch");
    let mut refused = state.clone();
    refused.failed();
    assert_eq!(refused.drawn(), None, "no read can confirm it any more");
    let mut conflict = state.clone();
    read(&mut conflict, &new, Some(&at(8, false)));
    assert_eq!(conflict.drawn(), None, "two values at one position");
    state.receipt(&at(9, false));
    assert_eq!(state.drawn(), None, "a change moved it");
}
