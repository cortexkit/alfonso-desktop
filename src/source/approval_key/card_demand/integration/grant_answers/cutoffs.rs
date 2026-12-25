//! Where a press on a permission review is cut off, at each barrier it
//! passes: before its computer check is asked, while its Allow is being
//! signed, and once its answer is with the connection. And the person's
//! own keyboard, which needs no computer check for Decline. And the app's
//! clock passing a moment the review depends on: the card's deadline
//! between a press and the connection starting its answer, or Allow's
//! expiry while the window rests with nothing else changing.

use std::cell::RefCell;

use alfonso_approval_key::CheckOutcome;
use alfonso_core::gate::Press;
use alfonso_core::grant_review::edit_fixture;
use rune::{Key, PhysicalKeyCode};

use super::super::super::super::grant::{self, GrantPress};
use super::assisted::{answer, assisted, checking, confirmed, recorder, waits_with};
use super::served::{
    Case, closes, idle, list_of, review_of, unknown_payload, unreadable_record, writes,
};
use super::signing::{allow_offered, approved_here, prompt, status_is};
use super::*;
use crate::panes::permissions::tests::hardware_key;
use crate::scene_clock::Clock;

/// The window the dialog moves to in [`Window::open_other`].
const OTHER: &str = "second-review-window";

#[test]
fn the_persons_own_number_key_declines_with_no_computer_check() {
    let (mut w, a) = reviewing();
    checking(&mut w, None);
    a.reply_when(ANSWER, json!({}), declined_here());
    hardware_key(&mut w.rt, Key::Text("2".into()), PhysicalKeyCode::Digit2);
    idle(&mut w);
    assert!(recorder(&w).asks.is_empty(), "no computer check");
    closes(&mut w, "the accepted answer closes the review");
    idle(&mut w);
    assert_eq!(answers(&a), vec![decline_params()]);
    assert!(recorder(&w).asks.is_empty(), "no computer check");
    assert_eq!(crate::gate::take_authorized().len(), 1, "one press spent");
}

#[test]
fn a_card_changed_before_an_assisted_press_asks_no_check_and_sends_nothing() {
    let (mut w, a) = reviewing();
    checking(&mut w, None);
    a.reply_when(ANSWER, json!({}), declined_here());
    // The card changes, and the screen reader's press comes before the
    // window has drawn again.
    w.rt.update(|s, _| {
        Shown::apply(&mut s.data.approvals, |approvals| {
            approvals.cards.get_mut(ID).unwrap().state = "answered".into();
            true
        });
    });
    // The press reaches the Decline still drawn from before the change.
    assert!(
        w.rt.accessibility_action("permission-answer-2", rune::accesskit::Action::Click, None),
        "permission-answer-2 takes a screen reader's press"
    );
    idle(&mut w);
    assert!(recorder(&w).asks.is_empty(), "no check asked");
    assert!(recorder(&w).admitted.is_empty());
    assert!(answers(&a).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn a_status_read_starting_while_an_assisted_allow_is_checked_ends_it_unsent() {
    let (mut w, a) = allow_offered();
    let prompt = prompt(&mut w);
    checking(&mut w, None);
    a.reply_when(ANSWER, json!({}), approved_here());
    let before = drawn(w.state()).unwrap();
    assisted(&mut w, "permission-answer-1");
    waits_with(&mut w, &before);
    // A read of computer A's registration starts: until it answers, what
    // the press was reviewed under is not known to hold.
    w.rt.update(|s, _| {
        let link = number(s, A);
        s.data
            .approval_keys
            .registration
            .observe_status_read(A, link);
        s.screen_reader.arrived(&s.data, &s.model);
    });
    w.rt.frame(0.);
    assert!(!answer(&mut w, 0, confirmed()), "the check had ended");
    idle(&mut w);
    assert_eq!(prompt.asked(), 0, "never signed");
    assert!(answers(&a).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn an_assisted_decline_on_a_card_that_cannot_be_read_asks_its_check_without_a_count() {
    let mut record = Case::Proposal.record();
    unreadable_record(&mut record);
    let (mut w, a, id) = review_of(Case::Proposal.at(), &list_of(&record));
    w.until("Decline alone", |s| {
        drawn(s).is_some_and(|d| d.decline.is_some())
    });
    checking(&mut w, None);
    a.reply_when(
        ANSWER,
        json!({}),
        super::served::answered_here(&record, "decline", Case::Proposal.at()),
    );
    let before = drawn(w.state()).unwrap();
    assisted(&mut w, "permission-answer-2");
    waits_with(&mut w, &before);
    let summary = recorder(&w).asks[0].summary.clone();
    assert!(summary.starts_with("Decline"), "{summary}");
    assert!(
        !summary.chars().any(|c| c.is_ascii_digit()),
        "no count for a card that can't be read: {summary}"
    );
    assert!(answers(&a).is_empty());
    assert!(answer(&mut w, 0, confirmed()));
    // The reply can't be matched to a card whose record can't be read, so
    // the answer is followed by its one card read, unanswered here.
    w.until("the Decline sent and unconfirmed", |s| {
        drawn(s).is_some_and(|d| d.status == Some(Status::Unconfirmed))
    });
    idle(&mut w);
    assert_eq!(answers(&a), vec![super::served::decline_of(&id)]);
    assert_eq!(writes(&a), [ANSWER]);
    assert_eq!(recorder(&w).asks.len(), 1, "one check");
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

#[test]
fn hiding_the_window_while_signing_discards_the_signature() {
    let (mut w, a) = allow_offered();
    let prompt = prompt(&mut w);
    a.reply_when(ANSWER, json!({}), approved_here());
    let before = drawn(w.state()).unwrap();
    press(&mut w, "permission-answer-1");
    w.until("the key store's check", |_| prompt.asked() == 1);
    status_is(&mut w, Status::Waiting);
    // Headless frames report the window as visible, so the poll that a
    // native hide event leads to runs here, with the window as that event
    // leaves it.
    w.rt.update(|s, _| {
        s.windows.first_mut().on_screen = false;
        let now = s.app_clock_ms();
        super::super::super::poll(s, now);
        assert!(drawn(s).is_none(), "the hidden window holds no review");
    });
    prompt.answer(CheckOutcome::Approved);
    // Shown again, the review offers rows of its own.
    w.until("fresh rows once shown again", |s| {
        drawn(s).is_some_and(|d| {
            d.allow.is_some_and(|b| Some(b) != before.allow)
                && d.decline.is_some_and(|b| Some(b) != before.decline)
        })
    });
    idle(&mut w);
    assert!(answers(&a).is_empty(), "nothing sent");
    assert_eq!(prompt.asked(), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1, "one press spent");
}

#[test]
fn a_new_link_to_the_filing_computer_while_signing_discards_the_signature() {
    let (mut w, a) = allow_offered();
    let prompt = prompt(&mut w);
    a.reply_when(ANSWER, json!({}), approved_here());
    press(&mut w, "permission-answer-1");
    w.until("the key store's check", |_| prompt.asked() == 1);
    status_is(&mut w, Status::Waiting);
    let before = number(w.state(), A);
    let b = paired(&w.approval);
    b.reply_when(ANSWER, json!({}), approved_here());
    w.rt.update(|s, _| links(s, &b, None));
    w.until("the new link", |s| number(s, A) != before);
    prompt.answer(CheckOutcome::Approved);
    idle(&mut w);
    assert!(answers(&a).is_empty(), "nothing sent on the old link");
    assert!(answers(&b).is_empty(), "nothing sent on the new link");
    assert!(writes(&a).is_empty() && writes(&b).is_empty());
    assert_eq!(prompt.asked(), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1, "one press spent");
}

/// An ask's dialog is held by one window at a time, so a second window
/// shows the review only once the first no longer does. Moving the review
/// there while its Allow is being signed ends that Allow: its signature is
/// never sent, and the second window's rows are its own.
#[test]
fn moving_the_review_to_another_window_while_signing_sends_nothing_from_either() {
    let (mut w, a) = allow_offered();
    let prompt = prompt(&mut w);
    a.reply_when(ANSWER, json!({}), approved_here());
    let before = drawn(w.state()).unwrap();
    press(&mut w, "permission-answer-1");
    w.until("the key store's check", |_| prompt.asked() == 1);
    status_is(&mut w, Status::Waiting);
    w.close();
    w.open_other(ID);
    let other = |s: &App| {
        let which = s.windows.id_of(Some(OTHER));
        let serial = match Shown::peek(&s.windows.get(which).dialog) {
            Some(Dialog::Ask(opened)) => opened.serial(),
            _ => return None,
        };
        s.data
            .approval_keys
            .grant_drawn(s.windows.number(which), serial)
            .cloned()
    };
    w.until("the second window's review", |s| other(s).is_some());
    let shown = other(w.state()).unwrap();
    assert_ne!(shown.status, Some(Status::Sending), "never sending");
    prompt.answer(CheckOutcome::Approved);
    idle(&mut w);
    assert!(answers(&a).is_empty(), "the moved Allow is never sent");
    let after = other(w.state()).unwrap();
    assert!(
        after.allow.is_some_and(|b| Some(b) != before.allow)
            && after.decline.is_some_and(|b| Some(b) != before.decline),
        "the second window's own rows: {after:?}"
    );
    assert_eq!(prompt.asked(), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1, "one press spent");
}

#[test]
fn closing_the_review_after_its_answer_went_attributes_the_reply_to_no_later_review() {
    let (mut w, a) = reviewing();
    a.reply_when(ANSWER, json!({}), declined_here());
    let release = a.pause_reply(ANSWER);
    press(&mut w, "permission-answer-2");
    w.until("the answer on its way", |s| {
        drawn(s).is_some_and(|d| d.status == Some(Status::Sending))
    });
    w.close();
    w.open(ID);
    // The reopened review shares the card's answer, which is still out.
    w.until("the reopened review sending", |s| {
        drawn(s).is_some_and(|d| d.status == Some(Status::Sending) && d.decline.is_none())
    });
    let reopened = opened_serial(w.state());
    release.send(()).unwrap();
    idle(&mut w);
    assert_eq!(
        opened_serial(w.state()),
        reopened,
        "the reply closes no later review"
    );
    assert_eq!(answers(&a), vec![decline_params()], "one write");
    assert_eq!(writes(&a), [ANSWER]);
}

#[test]
fn a_sole_decline_sends_once_and_keeps_its_number_key() {
    let mut record = Case::Migration.record();
    unknown_payload(&mut record);
    let (mut w, a, id) = review_of(Case::Migration.at(), &list_of(&record));
    w.until("Decline alone", |s| {
        drawn(s).is_some_and(|d| d.decline.is_some())
    });
    idle(&mut w);
    assert_eq!(drawn(w.state()).unwrap().allow, None);
    a.reply_when(
        ANSWER,
        json!({}),
        super::served::answered_here(&record, "decline", Case::Migration.at()),
    );
    let _ = crate::gate::take_authorized();
    hardware_key(&mut w.rt, Key::Text("2".into()), PhysicalKeyCode::Digit2);
    closes(&mut w, "the accepted answer closes the review");
    assert_eq!(answers(&a), vec![super::served::decline_of(&id)]);
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

/// The card's answer deadline, as the window holds the card.
fn deadline(w: &Window) -> i64 {
    w.state().data.approvals.cards[ID].expires_at.unwrap()
}

thread_local! {
    /// What the app's clock reads while [`declined_at`] spends a press: one
    /// time for each read in turn, the last one again for every read after
    /// it, and how many reads there were.
    static READS: RefCell<(Vec<i64>, usize)> = const { RefCell::new((Vec::new(), 0)) };
}

/// The app's clock while [`declined_at`] spends a press, read from [`READS`].
fn scripted() -> i64 {
    READS.with_borrow_mut(|(times, read)| {
        let at = times[(*read).min(times.len() - 1)];
        *read += 1;
        at
    })
}

/// Spends a press on the Decline the first window draws, with the app's
/// clock reading `times` one after another from the moment the press is
/// spent, then staying at the last of them. The press goes through the
/// steps the window takes once the gate admits the person's own pointer:
/// the row is checked, authorized at the gate and handed to the driver,
/// called here directly so that the first scripted reading is the one the
/// press is spent at. Returns how many times the clock was read until the
/// answer was handed on or refused.
fn declined_at(w: &mut Window, times: &[i64]) -> usize {
    let mut reads = 0;
    w.rt.update(|s, _| {
        let window = s.windows.first_id();
        let press = GrantPress {
            window: s.windows.number(window),
            binding: drawn(s).and_then(|d| d.decline).expect("Decline is drawn"),
        };
        let operation = grant::operation(s, window, &press).expect("Decline would start");
        assert!(grant::ready(s, window, &press, &operation));
        let at = crate::gate::now(s);
        s.windows
            .get_mut(window)
            .gate
            .authorize(operation.clone(), Press::Direct, at)
            .unwrap();
        // The scripted clock reads in the computer's own calendar where the
        // window's reads in UTC. A Decline doesn't depend on the calendar,
        // and the window's own clock is back before its next poll.
        let test_clock = s.test_clock.take();
        let clock = std::mem::replace(&mut s.clock, Clock::new(false, scripted));
        READS.set((times.to_vec(), 0));
        grant::start(s, window, press, &operation, at);
        reads = READS.with_borrow(|(_, read)| *read);
        s.clock = clock;
        s.test_clock = test_clock;
        s.test_clock.as_ref().unwrap().set(*times.last().unwrap());
        assert!(
            !Shown::peek(&s.windows.get(window).gate).authorized(&operation, at),
            "the press was spent"
        );
    });
    reads
}

/// A Decline pressed in time whose card's deadline passes as the answer is
/// handed on: before the rules bind it to the connection (`late_at` 1), or
/// after that and before the connection starts it (`late_at` 2). The rules
/// read the clock afresh at each step, so the connection never starts it.
#[track_caller]
fn sends_nothing_once_the_deadline_passes_at(late_at: usize) {
    let (mut w, a) = reviewing();
    a.reply_when(ANSWER, json!({}), declined_here());
    let mut times = vec![NOW; late_at];
    times.push(deadline(&w));
    let reads = declined_at(&mut w, &times);
    idle(&mut w);
    assert!(
        answers(&a).is_empty(),
        "no answer reaches the connection past the deadline"
    );
    assert!(writes(&a).is_empty());
    // Once as the press is spent, then once at each step the answer passed.
    assert_eq!(reads, late_at + 1, "the clock read at each step");
}

#[test]
fn a_decline_pressed_in_time_is_not_bound_to_the_connection_past_the_deadline() {
    sends_nothing_once_the_deadline_passes_at(1);
}

#[test]
fn a_decline_bound_in_time_is_not_started_by_the_connection_past_the_deadline() {
    sends_nothing_once_the_deadline_passes_at(2);
}

#[test]
fn a_decline_in_time_at_every_step_sends_once() {
    let (mut w, a) = reviewing();
    a.reply_when(ANSWER, json!({}), declined_here());
    let reads = declined_at(&mut w, &[NOW]);
    closes(&mut w, "the accepted answer closes the review");
    idle(&mut w);
    assert_eq!(answers(&a), vec![decline_params()], "one answer");
    assert_eq!(writes(&a), [ANSWER]);
    assert_eq!(reads, 3, "the press, the binding and the start");
}

/// Let signing finish in the test store before advancing the clock. The
/// next poll can then cross the deadline at one precise handoff step,
/// without making the result depend on the speed of the signing thread.
#[test]
fn a_signed_allow_must_still_be_current_when_it_leaves() {
    for late_at in [None, Some(1), Some(2)] {
        let (mut w, a, _) = Window::paired(false);
        // Keep the calendar the same from the first draw through the write.
        READS.set((vec![NOW], 0));
        w.rt.update(|s, _| s.clock = Clock::new(false, scripted));
        let (mut w, a) = reviewing_over(w, a);
        let prompt = prompt(&mut w);
        a.reply_when(ANSWER, json!({}), approved_here());
        press(&mut w, "permission-answer-1");
        w.until("the key store's check", |_| prompt.asked() == 1);
        status_is(&mut w, Status::Waiting);
        prompt.answer(CheckOutcome::Approved);
        let until = Instant::now() + Duration::from_secs(8);
        while !w.state().data.approval_keys.grant_signature_arrived() {
            assert!(Instant::now() < until, "signature not returned");
            w.rt.update(|s, _| {
                s.live
                    .as_ref()
                    .unwrap()
                    .take(&mut s.data, &mut s.chat_files);
            });
            thread::yield_now();
        }
        let mut times = vec![NOW; late_at.unwrap_or(3)];
        if late_at.is_some() {
            times.push(deadline(&w));
        }
        w.rt.update(|s, _| {
            let clock = s.test_clock.take().unwrap();
            READS.set((times.clone(), 0));
            grant::Driver::poll(s, false);
            let count = READS.with_borrow(|(_, count)| *count);
            assert_eq!(count, times.len(), "steps reached for {late_at:?}");
            clock.set(*times.last().unwrap());
            s.test_clock = Some(clock);
        });
        if late_at.is_none() {
            closes(&mut w, "the timely Allow closes the review");
            assert_eq!(writes(&a), [ANSWER]);
            let sent = answers(&a);
            assert_eq!(sent.len(), 1);
            assert_eq!(sent[0]["choiceId"], "approve");
            assert!(sent[0].get("grantSignature").is_some());
        } else {
            idle(&mut w);
            assert!(writes(&a).is_empty(), "late signed answer at {late_at:?}");
        }
        assert_eq!(prompt.asked(), 1);
    }
}

/// The migration, with permissions that expire at `expiry`, before its
/// deadline.
fn expiring(expiry: i64) -> Value {
    let mut record = Case::Migration.record();
    edit_fixture(&mut record, |payload, card, _| {
        payload["expires_at_ms"] = json!(expiry);
        card["expires_at_ms"] = json!(expiry);
    });
    record
}

fn projections(w: &Window) -> usize {
    w.state().data.approval_keys.grant.projections
}

/// A window reviewing the card the list reply `body` holds on this
/// computer's own list, read over the offline daemon's connection, with its
/// clock standing at `at` and both answers offered. The daemon's runtime
/// and the daemon come with it, and are dropped in this order after it.
fn own_review(at: i64, body: &[u8]) -> (tokio::runtime::Runtime, Window, StatusService) {
    let runtime = daemon_runtime();
    let mut w = Window::new();
    let daemon = StatusService::with_gets(
        &runtime,
        json!({"registered": true, "fingerprint": w.approval, "registered_at_ms": 100}),
        vec![],
    );
    let epoch = daemon.consumer.current_epoch();
    w.rt.update(|s, _| {
        install_local(s, &daemon);
        report(s, epoch);
    });
    w.await_proof(None);
    w.rt.update(|s, _| s.test_clock.as_ref().unwrap().set(at));
    let mut id = String::new();
    w.rt.update(|s, _| id = super::served::list_reply(s, None, body));
    w.open(&id);
    super::settle_gate(&mut w);
    w.until("both answers", |s| {
        drawn(s).is_some_and(|d| d.allow.is_some() && d.decline.is_some())
    });
    idle(&mut w);
    (runtime, w, daemon)
}

/// The app's clock can jump ahead while the window rests, as it does when
/// the computer wakes from sleep, past the moment the driver's timer still
/// sleeps toward on the computer's steady clock. On this computer's own
/// list nothing else the driver looks at changes with the clock alone. The
/// first wake after the jump takes away the Allow whose permissions
/// expired, once; a jump that passes no such moment works nothing out.
#[test]
fn a_wake_after_the_clock_jumps_past_the_permissions_expiry_takes_allow_away_once() {
    let expiry = Case::Migration.deadline() - 300_000;
    let (_runtime, mut w, daemon) = own_review(expiry - 60_000, &list_of(&expiring(expiry)));
    let before = drawn(w.state()).unwrap();
    assert_eq!(
        w.state().data.approval_keys.grant_timer(),
        Some(expiry),
        "the timer is set for the expiry, a minute away on the steady clock"
    );
    let projected = projections(&w);
    let original = w.state().data.approval_keys.grant_sleep().unwrap();
    // The clock moves without the window being told; frames then wake it.
    let clock = w.state().test_clock.clone().unwrap();
    clock.set(expiry - 55_000);
    w.rt.frame(0.);
    let moved = w.state().data.approval_keys.grant_sleep().unwrap();
    assert_ne!(
        original, moved,
        "a shorter remaining wait replaces the old sleep"
    );
    for _ in 0..10 {
        w.rt.frame(0.);
    }
    assert_eq!(w.state().data.approval_keys.grant_sleep(), Some(moved));
    assert_eq!(
        projections(&w),
        projected,
        "a clock change that passes no moment works no rows out"
    );
    clock.set(expiry + 1);
    w.until("Allow gone after the jump", |s| {
        drawn(s).is_some_and(|d| d.allow.is_none())
    });
    let after = drawn(w.state()).unwrap();
    assert_eq!(after.decline, before.decline, "Decline keeps its press");
    assert_eq!(after.status, Some(Status::DeclineOnly));
    assert_eq!(projections(&w), projected + 1, "worked out once");
    assert_eq!(
        w.state().data.approval_keys.grant_timer(),
        Some(Case::Migration.deadline()),
        "the timer is set for the next moment ahead"
    );
    for _ in 0..10 {
        w.rt.frame(0.);
    }
    assert_eq!(
        projections(&w),
        projected + 1,
        "quiet frames after it work nothing out"
    );
    assert!(daemon.params(ANSWER).is_empty(), "nothing sent");
}

/// A failed presence watch retries on the app clock and can itself refresh
/// the review. Keep it open here so only the permission's expiry can do so.
#[test]
fn a_paired_review_expires_on_wake_without_a_presence_retry() {
    let mut w = Window::new();
    let link = paired(&w.approval);
    let _events = link.live_events(WATCH);
    let expiry = Case::Migration.deadline() - 300_000;
    let clock = w.state().test_clock.clone().unwrap();
    clock.set(expiry - 60_000);
    w.rt.update(|s, _| links(s, &link, None));
    w.until("a live paired watch", |s| {
        settled(s, A) && link.watching_method(WATCH)
    });
    let mut id = String::new();
    w.rt.update(|s, _| id = super::served::list_reply(s, Some(A), &list_of(&expiring(expiry))));
    w.open(&id);
    settle_gate(&mut w);
    w.until("both answers and the expiry timer", |s| {
        s.data.approval_keys.grant_timer() == Some(expiry)
            && drawn(s).is_some_and(|d| d.allow.is_some() && d.decline.is_some())
    });
    let before = drawn(w.state()).unwrap();
    let watches = || {
        link.asked()
            .iter()
            .filter(|call| call.method == WATCH)
            .count()
    };
    assert_eq!(watches(), 1);
    let projected = projections(&w);
    clock.set(expiry - 55_000);
    w.rt.frame(0.);
    assert_eq!(projections(&w), projected);
    clock.set(expiry + 1);
    w.rt.frame(0.);
    let after = drawn(w.state()).unwrap();
    assert_eq!(after.allow, None);
    assert_eq!(after.decline, before.decline);
    assert_eq!(after.status, Some(Status::DeclineOnly));
    assert_eq!(projections(&w), projected + 1);
    assert!(link.watching_method(WATCH));
    assert_eq!(watches(), 1);
    assert!(writes(&link).is_empty());
}
