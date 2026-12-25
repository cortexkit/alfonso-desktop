//! The first Allow on a card with five signed records: the question about the
//! key, then one for the whole card, as on any other card, and one answer
//! with one signature for all of them or none at all.

use alfonso_core::panes::ask_dialog::approval::permission::NOTHING_APPROVED;

use super::super::super::super::bundle::recorded;
use super::*;

fn first_of_five() -> First {
    first_over(input::window(), recorded(), |_| {})
}

#[test]
fn one_press_asks_twice_and_signs_once_for_every_record() {
    let mut f = first_of_five();
    assert_eq!(f.line().as_deref(), Some(TWICE));
    let registration = f.service.holds(REGISTER);
    f.press();
    f.asked_for(REGISTER, 1);
    f.says(KEY_LINE);
    let _ = registration.send(Say::Usual);
    f.asks_the_person();
    f.says(REQUEST_LINE);
    assert_eq!(f.service.count(ANSWER), 0);
    f.prompt.answer(CheckOutcome::Approved);
    f.w.until("the accepted answer closes the review", |s| {
        opened_serial(s) == 0
    });
    f.left(&[REGISTER, LOCAL, TOLD, LIST, GET, ANSWER]);
    assert_eq!(f.prompt.asked(), 1, "one check for all five");
    let sent = &f.service.params(ANSWER)[0];
    assert_eq!(sent["choiceId"], "approve");
    let digests = sent["grantListSignature"]["digests"].as_array();
    assert_eq!(digests.map(Vec::len), Some(5));
    let used = crate::gate::take_authorized();
    assert_eq!(used.len(), 1, "one press: {used:?}");
    assert_eq!(used[0].kind, "approval_key.first_allow");
}

#[test]
fn saying_no_approves_none_of_the_records() {
    let mut f = first_of_five();
    f.press();
    f.asks_the_person();
    f.prompt.answer(CheckOutcome::CancelledOrDeclined);
    f.w.until("the ordinary answers", |s| {
        drawn(s).is_some_and(|drawn| drawn.allow.is_some() && drawn.decline.is_some())
    });
    // The card was read once more before the question.
    f.left(&[REGISTER, LOCAL, TOLD, LIST, GET]);
    assert!(f.service.registered());
    assert_eq!(f.prompt.asked(), 1);
    assert_eq!(status(&f.w).as_deref(), Some(NOTHING_APPROVED));
    assert!(f.line().is_none(), "no first-time line any more");
    f.press();
    let prompt = &f.prompt;
    f.w.until("asked again", |_| prompt.asked() == 2);
    assert_eq!(f.service.count(REGISTER), 1);
}

#[test]
fn leaving_during_the_check_sends_nothing() {
    type Does = fn(&mut First);
    let ways: [(&str, Does); 3] = [
        ("closed", |f| f.w.close()),
        ("covered", |f| f.w.cover()),
        ("the link lost", |f| f.service.drops(&mut f.w)),
    ];
    for (way, does) in ways {
        let mut f = first_of_five();
        f.press();
        f.asks_the_person();
        does(&mut f);
        f.w.rt.frame(0.);
        f.prompt.answer(CheckOutcome::Approved);
        f.rest();
        assert_eq!(f.service.count(ANSWER), 0, "{way}");
        assert_eq!(f.prompt.asked(), 1, "{way}: asked once");
        assert_eq!(f.service.count(REGISTER), 1, "{way}");
    }
}
