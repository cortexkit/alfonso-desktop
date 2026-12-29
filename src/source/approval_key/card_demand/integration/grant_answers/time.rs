//! What a permission review offers as time passes with nothing else
//! happening: Allow comes at its start, goes at the permission's own
//! expiry, a sole Decline goes at the card's deadline, and a change of the
//! calendar the dates are shown in takes Allow's press away. Nothing but
//! the driver's one timer, or the change of calendar, has the driver look
//! again, and frames with nothing new work no rows out. Once nothing is
//! left to answer, the footer says so, whatever an earlier press that sent
//! nothing left it saying.
//!
//! The moments are written down from the served migration sample, not read
//! from the rules under test.

use alfonso_approval_key::CheckOutcome;
use alfonso_core::clock::Zone;
use alfonso_core::grant_review::edit_fixture;
use alfonso_core::panes::ask_dialog::approval::permission::unavailable_status;
use chrono::{Offset, TimeZone};
use rune::{Key, PhysicalKeyCode};

use super::served::{Case, idle, list_of, review_of, unknown_payload, unreadable_record, writes};
use super::signing::prompt;
use super::*;
use crate::panes::permissions::tests::hardware_key;
use crate::scene_clock::Clock;

/// When the migration's grant was issued, from its signed record.
const ISSUED: i64 = 1_799_999_999_000;
/// How far ahead of the issue a press may come, for a clock that runs a
/// little behind the issuer's.
const SKEW: i64 = 300_000;
/// The migration's answer deadline, its delivery deadline.
const DEADLINE: i64 = 1_800_000_600_000;
/// How long before a moment the clock stands, so the timer set for it is
/// due soon but not before the test has looked at the idle frames.
const LEAD: i64 = 1_500;

fn projections(w: &Window) -> usize {
    w.state().data.approval_keys.grant.projections
}

/// With the clock standing [`LEAD`] before `moment`: the driver's one timer
/// is set for it, and idle frames work nothing out. Then the clock moves
/// just past it without telling the window, and only the timer firing has
/// the driver look again, until `ready`.
#[track_caller]
fn across(w: &mut Window, moment: i64, what: &str, ready: impl Fn(&App) -> bool) {
    w.until("the timer set for the moment", |s| {
        s.data.approval_keys.grant_timer() == Some(moment)
    });
    // An answer still on its way may have the rows worked out once more, so
    // ten frames in a row must leave them alone.
    let still = std::cell::Cell::new((projections(w), 0));
    w.until("idle frames that work no rows out", |s| {
        let now = s.data.approval_keys.grant.projections;
        let (before, frames) = still.get();
        still.set((now, if now == before { frames + 1 } else { 0 }));
        still.get().1 == 10
    });
    let before = projections(w);
    assert!(!ready(w.state()), "{what} before its moment");
    w.rt.update(|s, _| s.test_clock.as_ref().unwrap().set(moment + 1));
    w.until(what, ready);
    assert!(projections(w) > before);
    let after = projections(w);
    for _ in 0..10 {
        w.rt.frame(0.);
    }
    assert_eq!(
        projections(w),
        after,
        "idle frames after it work nothing out"
    );
}

#[test]
fn allow_comes_at_its_start_with_nothing_but_the_timer() {
    let start = ISSUED - SKEW;
    let (mut w, _a, _) = review_of(start - LEAD, &Case::Migration.list_body());
    w.until("Decline before Allow's start", |s| {
        drawn(s).is_some_and(|d| d.decline.is_some())
    });
    // Computers can check registration independently of a not-yet-timely
    // review. The binding is ready before the timer changes the choices.
    w.rt.update(|s, _| {
        s.data
            .approval_keys
            .planned
            .push(Planned::ReadStatus(A.into()));
    });
    w.await_proof(Some(A));
    idle(&mut w);
    let before = drawn(w.state()).unwrap();
    assert_eq!(before.allow, None, "no Allow before its start");
    assert_eq!(before.status, Some(Status::DeclineOnly));
    across(&mut w, start, "Allow at its start", |s| {
        drawn(s).is_some_and(|d| d.allow.is_some())
    });
    let after = drawn(w.state()).unwrap();
    assert_eq!(after.decline, before.decline, "Decline keeps its press");
    assert_eq!(after.status, None);
}

#[test]
fn a_future_review_alone_reads_registration_only_at_the_issue_skew_boundary() {
    let start = ISSUED - SKEW;
    let (mut w, a, _) = review_of(start - 1, &Case::Migration.list_body());
    let initial = drawn(w.state()).unwrap();
    assert!(initial.decline.is_some());
    assert_eq!(initial.allow, None);
    assert_eq!(initial.setup, None);
    assert_eq!(w.state().data.approval_keys.grant_timer(), Some(start));
    w.no_card_read(&a, 1);

    w.rt.update(|s, _| s.test_clock.as_ref().unwrap().set(start));
    w.until(
        "the one bound status read at the issue-skew boundary",
        |s| drawn(s).is_some_and(|d| d.allow.is_some()),
    );
    assert_eq!(drawn(w.state()).unwrap().decline, initial.decline);
    w.no_card_read(&a, 2);
    assert!(writes(&a).is_empty());
}

/// The migration, with permissions that expire before its deadline.
fn expiring(expiry: i64) -> Value {
    let mut record = Case::Migration.record();
    edit_fixture(&mut record, |payload, card, _| {
        payload["expires_at_ms"] = json!(expiry);
        card["expires_at_ms"] = json!(expiry);
    });
    record
}

#[test]
fn a_permission_expiry_before_the_deadline_takes_only_allow_away() {
    let expiry = DEADLINE - 300_000;
    let (mut w, a, _) = review_of(expiry - LEAD, &list_of(&expiring(expiry)));
    w.until("both answers before the expiry", |s| {
        drawn(s).is_some_and(|d| d.allow.is_some() && d.decline.is_some())
    });
    idle(&mut w);
    let before = drawn(w.state()).unwrap();
    across(&mut w, expiry, "Allow gone at the expiry", |s| {
        drawn(s).is_some_and(|d| d.allow.is_none())
    });
    let after = drawn(w.state()).unwrap();
    assert_eq!(after.decline, before.decline, "Decline keeps its press");
    assert_eq!(after.status, Some(Status::DeclineOnly));
    w.rt.frame(0.);
    assert!(rect_of(&w.rt, "permission-answer-1").is_none());
    assert!(rect_of(&w.rt, "permission-answer-2").is_some());
    assert!(writes(&a).is_empty());
}

#[test]
fn a_sole_decline_goes_at_the_cards_deadline() {
    let mut record = Case::Migration.record();
    unknown_payload(&mut record);
    let (mut w, a, _) = review_of(DEADLINE - LEAD, &list_of(&record));
    w.until("Decline alone", |s| {
        drawn(s).is_some_and(|d| d.decline.is_some())
    });
    idle(&mut w);
    assert_eq!(drawn(w.state()).unwrap().allow, None);
    across(&mut w, DEADLINE, "Decline gone at the deadline", |s| {
        drawn(s).is_none_or(|d| d.decline.is_none())
    });
    w.rt.frame(0.);
    assert!(rect_of(&w.rt, "permission-answer-2").is_none());
    let _ = crate::gate::take_authorized();
    hardware_key(&mut w.rt, Key::Text("2".into()), PhysicalKeyCode::Digit2);
    idle(&mut w);
    assert!(writes(&a).is_empty(), "nothing sent after the deadline");
    assert!(crate::gate::take_authorized().is_empty());
}

/// The footer's words take the model's clock, which a minute's tick moves
/// on a window at rest. The tests here move it with the app's clock.
fn model_clock_at(w: &mut Window, at: i64) {
    w.rt.update(|s, _| s.model.now = at);
    w.rt.frame(0.);
}

/// What the review's footer says for answering: the driver's status, if
/// the review is held at all.
fn drawn_status(s: &App) -> Option<Status> {
    drawn(s).and_then(|d| d.status)
}

/// Allow pressed, and the key store's check of the person cancelled:
/// nothing was sent, and the review says so beside the rows it offers
/// afresh.
fn cancel_allow(w: &mut Window) {
    w.until("both answers", |s| {
        drawn(s).is_some_and(|d| d.allow.is_some() && d.decline.is_some())
    });
    let prompt = prompt(w);
    let _ = crate::gate::take_authorized();
    read(w);
    press(w, "permission-answer-1");
    w.until("the key store's check", |_| prompt.asked() == 1);
    prompt.answer(CheckOutcome::CancelledOrDeclined);
    w.until("the unsent note beside fresh rows", |s| {
        drawn(s).is_some_and(|d| d.status == Some(Status::NotSent) && d.decline.is_some())
    });
    idle(w);
    assert_eq!(status(w).as_deref(), Some(Status::NotSent.words()));
    assert_eq!(crate::gate::take_authorized().len(), 1, "one press spent");
}

#[test]
fn a_cancelled_allow_gives_way_to_the_expiry_at_the_cards_deadline() {
    let (mut w, a, _) = review_of(DEADLINE - LEAD, &Case::Migration.list_body());
    cancel_allow(&mut w);
    across(&mut w, DEADLINE, "no rows at the deadline", |s| {
        drawn(s).is_none_or(|d| d.allow.is_none() && d.decline.is_none())
    });
    model_clock_at(&mut w, DEADLINE);
    assert_eq!(drawn_status(w.state()), None);
    assert_eq!(status(&w).as_deref(), Some(unavailable_status(true)));
    assert!(writes(&a).is_empty());
}

/// The app sets aside what proved where a card was filed when this
/// desktop's account key, or its pairing with the filing computer, changes.
/// The card stays listed and its review open, but nothing on it can be
/// answered here, and the footer says that rather than what became of the
/// cancelled press.
#[test]
fn a_cancelled_allow_gives_way_to_unavailable_once_the_card_cant_be_answered_here() {
    let (mut w, a, _) = review_of(Case::Migration.at(), &Case::Migration.list_body());
    cancel_allow(&mut w);
    w.rt.update(|s, _| {
        Shown::apply(&mut s.data.approvals, |approvals| {
            approvals.retire_grant_route(Some(A));
            true
        });
    });
    w.until("no rows", |s| {
        drawn(s).is_none_or(|d| d.allow.is_none() && d.decline.is_none())
    });
    idle(&mut w);
    assert_ne!(opened_serial(w.state()), 0, "the review stays open");
    assert_eq!(drawn_status(w.state()), None);
    assert_eq!(status(&w).as_deref(), Some(unavailable_status(false)));
    assert!(writes(&a).is_empty());
}

/// A card whose record can't be read can only be declined, under the answer
/// deadline core checked against its filing. Still listed once that has
/// passed, its review says the request has expired, as the review of a card
/// that can be read does.
#[test]
fn a_decline_only_card_still_listed_past_its_checked_deadline_says_it_has_expired() {
    for unreadable in [false, true] {
        let what = if unreadable {
            "an unreadable record"
        } else {
            "the served migration"
        };
        let mut record = Case::Migration.record();
        if unreadable {
            unreadable_record(&mut record);
        }
        let (mut w, a, id) = review_of(DEADLINE - LEAD, &list_of(&record));
        w.until(what, |s| {
            drawn(s).is_some_and(|d| d.decline.is_some() && d.allow.is_some() != unreadable)
        });
        idle(&mut w);
        across(&mut w, DEADLINE, "Decline gone at the deadline", |s| {
            drawn(s).is_none_or(|d| d.decline.is_none())
        });
        model_clock_at(&mut w, DEADLINE);
        assert_ne!(opened_serial(w.state()), 0, "{what}: still open");
        assert!(
            w.state().data.approvals.cards.contains_key(&id),
            "{what}: still listed"
        );
        assert_eq!(
            status(&w).as_deref(),
            Some(unavailable_status(true)),
            "{what}"
        );
        assert!(writes(&a).is_empty(), "{what}");
    }
}

fn wall() -> i64 {
    NOW
}

/// How far the computer's own calendar is from UTC at the migration's
/// filing. The deadline note reads the same in both when this is zero.
fn local_offset() -> i32 {
    Zone::Local
        .offset_from_utc_datetime(
            &chrono::DateTime::from_timestamp_millis(NOW)
                .unwrap()
                .naive_utc(),
        )
        .fix()
        .local_minus_utc()
}

/// The calendar changes from the computer's own to UTC with the review
/// open. When that moves the dates the review shows, Allow, which the
/// person reviews with those dates, takes a new press, and Decline keeps
/// its own. In UTC itself the dates stay and so do both presses.
///
/// The computer's own calendar comes from the process's `TZ`, and the
/// window has no other way to read in a zone away from UTC. So only a run
/// with a `TZ` other than UTC proves that Allow's press moves. This test
/// was run with `TZ=Europe/Madrid`, an hour from UTC, for that.
#[test]
fn a_change_of_calendar_that_moves_the_dates_takes_only_allows_press_away() {
    let (mut w, a, _) = review_of(Case::Migration.at(), &Case::Migration.list_body());
    w.rt.update(|s, _| s.clock = Clock::new(false, wall));
    w.until("both answers", |s| {
        drawn(s).is_some_and(|d| d.allow.is_some() && d.decline.is_some())
    });
    idle(&mut w);
    let before = drawn(w.state()).unwrap();
    let projected = projections(&w);
    // A pinned clock reads in UTC.
    w.rt.update(|s, _| s.clock = Clock::new(true, wall));
    w.until("the driver looking again", |s| {
        s.data.approval_keys.grant.projections > projected
    });
    idle(&mut w);
    let after = drawn(w.state()).unwrap();
    assert_eq!(after.decline, before.decline, "Decline keeps its press");
    assert!(after.allow.is_some());
    if local_offset() == 0 {
        assert_eq!(
            after.allow, before.allow,
            "the same dates keep Allow's press"
        );
    } else {
        assert_ne!(
            after.allow, before.allow,
            "moved dates take Allow's press away"
        );
    }
    assert!(writes(&a).is_empty());
}
