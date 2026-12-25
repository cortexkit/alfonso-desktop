//! What a screen reader hears when a computer check ends, where, and when:
//! once, politely, in the window that was pressed, or not at all.

use alfonso_core::wire::Link;
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

use super::checks::{
    CANCELLED, SUMMARY, UNAVAILABLE, answer, asks, assistive, away, back, checked_window,
    confirmed, declined, first, open_check, recorder, spoken, summaries, uninstalled,
};
use super::{Folder, Recorded, settle, wait};

// A press that can't ask a check (no link, a dropped connection, or a
// connection the app doesn't hold now) says so where it was pressed, and
// asks and sends nothing.
#[test]
fn a_press_that_cannot_ask_a_check_says_so_in_its_window() {
    for case in ["no link", "dropped connection", "another connection"] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let mut rt = checked_window(&folder, &calls);
        rt.update(|s, _| match case {
            "no link" => *s.data.link = Link::Connecting,
            "dropped connection" => s.data.sign_ins_transport_epoch = Some(0),
            _ => s.screen_reader.recorded.as_mut().unwrap().epoch = 9,
        });
        assistive(&mut rt);
        assistive(&mut rt);
        assert_eq!(asks(&mut rt).len(), 0, "{case}");
        assert_eq!(spoken(&mut rt), [(first(&rt), UNAVAILABLE)], "{case}");
        assert_eq!(crate::gate::take_attempted(), [], "{case}");
        settle(&mut rt, 4);
        assert_eq!(spoken(&mut rt).len(), 1, "{case}: said again");
        assert!(calls.requests().is_empty(), "{case}");
    }
}

// Each way a check ends: a decline, a bad or missing answer, or no answer
// within the wait is said once by the window that was pressed; a check
// that something else ended says nothing.
#[test]
fn each_end_of_a_check_is_said_once_in_its_window_or_not_at_all() {
    for (case, line) in [
        ("declined", Some(CANCELLED)),
        ("unavailable", Some(UNAVAILABLE)),
        ("lost", Some(UNAVAILABLE)),
        ("reusable", Some(UNAVAILABLE)),
        ("no answer within the wait", Some(UNAVAILABLE)),
        ("another flow", None),
        ("another page", None),
        ("connection replaced", None),
        ("scripted", None),
    ] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let mut rt = checked_window(&folder, &calls);
        open_check(&mut rt);
        match case {
            "declined" => assert!(answer(&mut rt, 0, declined())),
            "unavailable" => assert!(answer(
                &mut rt,
                0,
                Outcome::Unavailable {
                    reason: "busy".into()
                }
            )),
            "lost" => asks(&mut rt)[0].lose(),
            "reusable" => assert!(answer(
                &mut rt,
                0,
                Outcome::Confirmed { window_ms: 900_000 }
            )),
            "no answer within the wait" => {
                rt.frame(291.);
            }
            "another flow" => rt.update(|s, _| {
                alfonso_core::panes::flows::pick(&mut s.data.flows, "flow-phone-other".into());
            }),
            "another page" => rt.update(|s, _| s.show_view_keyed("Rooms")),
            "connection replaced" => rt.update(|s, _| {
                s.data.sign_ins_transport_epoch = Some(9);
                s.screen_reader.recorded.as_mut().unwrap().epoch = 9;
            }),
            _ => rt.update(|s, _| s.windows.first_mut().gate.look_only()),
        }
        rt.frame(0.);
        let expected: Vec<_> = line.map(|line| (first(&rt), line)).into_iter().collect();
        assert_eq!(spoken(&mut rt), expected, "{case}");
        // An answer still to come is too late.
        if !asks(&mut rt)[0].closed() {
            panic!("{case}: the window still waits for the answer");
        }
        settle(&mut rt, 6);
        wait(&mut rt, 1.);
        assert_eq!(spoken(&mut rt), expected, "{case}: said again");
        assert!(calls.requests().is_empty(), "{case} sent");
        assert_eq!(crate::gate::take_authorized(), [], "{case}");
    }
}

// A confirmed answer counts for the gate's expiry from when it arrived,
// and never past the end of the wait. One that came at 12 seconds and is
// first taken at 23, or one that came at 289 and is taken at 291, sends
// nothing and is said once; neither the window coming back nor later
// polls send it.
#[test]
fn a_confirmation_taken_too_late_sends_nothing_and_is_said_once() {
    for (arrives, taken) in [(12., 23.), (289., 291.)] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let mut rt = checked_window(&folder, &calls);
        open_check(&mut rt);
        away(&mut rt);
        rt.frame(arrives);
        assert!(answer(&mut rt, 0, confirmed()), "{arrives}");
        rt.frame(taken - arrives);
        assert_eq!(
            spoken(&mut rt),
            [(first(&rt), UNAVAILABLE)],
            "arrived at {arrives}"
        );
        back(&mut rt);
        wait(&mut rt, 1.);
        settle(&mut rt, 4);
        assert_eq!(spoken(&mut rt).len(), 1, "arrived at {arrives}: said again");
        assert!(calls.requests().is_empty(), "arrived at {arrives}: sent");
        assert_eq!(crate::gate::take_authorized(), []);
        assert_eq!(recorder(&mut rt).dwell_wakes, 0, "a dwell timer while away");
    }
}

// A check the computer is slow to confirm still holds within the wait:
// confirmed after 289 seconds in a settled window, it writes.
#[test]
fn a_slow_confirmation_within_the_wait_still_writes() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = checked_window(&folder, &calls);
    open_check(&mut rt);
    rt.frame(289.);
    assert!(calls.requests().is_empty());
    assert!(answer(&mut rt, 0, confirmed()));
    rt.frame(0.);
    assert_eq!(calls.requests(), uninstalled());
    assert_eq!(spoken(&mut rt), []);
    assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)]);
}

// While the window is away at the computer check it sets no timer for the
// gate's dwell, even with the confirmation taken; coming back sets one,
// and the write goes when it fires.
#[test]
fn no_dwell_timer_runs_while_the_window_is_away() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = checked_window(&folder, &calls);
    open_check(&mut rt);
    away(&mut rt);
    rt.frame(2.);
    assert!(answer(&mut rt, 0, confirmed()));
    for _ in 0..5 {
        rt.frame(0.5);
    }
    assert_eq!(recorder(&mut rt).dwell_wakes, 0);
    assert!(calls.requests().is_empty(), "sent while away");
    back(&mut rt);
    assert_eq!(recorder(&mut rt).dwell_wakes, 1);
    rt.frame(0.2);
    rt.frame(0.1);
    assert!(calls.requests().is_empty(), "sent inside the dwell");
    assert_eq!(recorder(&mut rt).dwell_wakes, 1, "the dwell timer moved");
    rt.frame(0.3);
    assert_eq!(calls.requests(), uninstalled());
    assert_eq!(spoken(&mut rt), []);
}
