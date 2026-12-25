//! When the dialog opens by itself after a key was saved, and when not.

use super::*;

/// The open page before routing's list of models is there.
fn not_ready() -> Page {
    let mut reply = reply("open");
    reply["catalog"]["state"] = json!("not_loaded");
    reply.as_object_mut().unwrap().remove("paid_choice");
    decoded(&reply)
}

/// The same before routing knows the new key.
fn without_the_key() -> Page {
    with("open", "/plans/0/accounts/0/account_id", json!("another"))
}

#[test]
fn the_dialog_opens_once_for_the_key_a_read_after_the_save_names() {
    let mut rig = Rig::on(saved_as("after-no"));
    rig.clock = 60.;
    rig.save_key();
    assert_eq!(rig.opens(), None, "no read answered yet");
    let id = rig.read();
    rig.clock = 60.3;
    assert!(rig.page(id, Ok(page("open"))));
    assert_eq!(rig.opens().as_deref(), Some(PLAN));
    assert_eq!(rig.opens(), None, "once");
    assert_eq!(rig.poll(), [], "that reply was final");
}

#[test]
fn the_page_is_read_at_once_and_after_one_and_three_seconds() {
    let mut rig = Rig::on(saved_as("after-no"));
    rig.clock = 60.;
    rig.save_key();
    for (at, next, page) in [
        (60., 1., not_ready()),
        (61., 2., without_the_key()),
        (63., 2., without_the_key()),
    ] {
        rig.clock = at;
        let turn = rig.turn();
        let [Request::Page { id, .. }] = turn.requests[..] else {
            panic!("a read at {at}: {turn:?}");
        };
        assert_eq!(turn.wake, Some(Duration::from_secs_f32(next)));
        assert!(rig.page(id, Ok(page)));
        assert_eq!(rig.poll(), [], "none between, after {at}");
        assert_eq!(rig.opens(), None);
    }
    // The places that wait to be looked at learn of the key later.
    rig.clock = 65.;
    assert_eq!(rig.poll(), []);
    assert!(!rig.question.may_open());
    rig.clock = 73.;
    let id = rig.read();
    assert!(rig.page(id, Ok(page("open"))));
    assert_eq!(rig.opens(), None, "but no dialog opens then");
    assert!(rig.question.open(PLAN));
}

/// The limit that keeps the dialog from coming up under a later press.
#[test]
fn nothing_opens_five_seconds_after_the_save() {
    for (answered, asked, opens) in [
        (4.9, 4.9, true),
        (5., 5., false),
        (6., 6., false),
        // The reply was in time, and the window took it too late.
        (4., 5., false),
    ] {
        let mut rig = Rig::on(saved_as("after-no"));
        rig.clock = 60.;
        rig.save_key();
        let id = rig.read();
        rig.clock = 60. + answered;
        rig.page(id, Ok(page("open")));
        rig.clock = 60. + asked;
        assert_eq!(rig.opens().is_some(), opens, "{answered} and {asked}");
    }
}

#[test]
fn a_reply_that_settles_it_without_a_question_opens_nothing() {
    let locked = with(
        "open",
        "/paid_choice/plans/0/locked",
        json!("set_for_all_computers"),
    );
    for settled in [saved_as("after-yes"), locked] {
        let mut rig = Rig::on(saved_as("after-no"));
        rig.clock = 60.;
        rig.save_key();
        let id = rig.read();
        assert!(rig.page(id, Ok(settled)));
        assert_eq!(rig.opens(), None);
        rig.clock = 61.;
        assert_eq!(rig.poll(), [], "that reply was final");
    }
}

#[test]
fn a_read_from_before_the_save_opens_nothing() {
    let mut rig = Rig::on(saved_as("after-no"));
    rig.clock = 60.;
    rig.question.read_again();
    let before = rig.read();
    rig.save_key();
    let after = rig.read();
    assert!(rig.page(before, Ok(page("open"))));
    assert_eq!(rig.opens(), None);
    assert!(rig.page(after, Ok(page("open"))));
    assert_eq!(rig.opens().as_deref(), Some(PLAN));
}

#[test]
fn nothing_opens_once_the_window_moved_on_or_the_connection_changed() {
    let mut rig = Rig::on(saved_as("after-no"));
    rig.clock = 60.;
    rig.save_key();
    let id = rig.read();
    rig.question.moved_on();
    rig.page(id, Ok(page("open")));
    assert_eq!(rig.opens(), None);

    let mut rig = Rig::on(saved_as("after-no"));
    rig.clock = 60.;
    rig.save_key();
    let id = rig.read();
    let now = rig.now();
    rig.question.poll(now, false, rig.question.link, Some(true));
    assert!(!rig.page(id, Ok(page("open"))), "that reply is lost");
    assert_eq!(rig.opens(), None);
}
