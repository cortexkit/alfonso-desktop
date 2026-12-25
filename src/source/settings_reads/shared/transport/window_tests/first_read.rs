//! A review opened before this computer's approvals were read: it waits for
//! that first answer, and says what to do when this computer can't approve.

use alfonso_core::approval_registration::Failure;
use alfonso_core::model::Source;
use alfonso_core::wire::computers::Inventory;

use super::*;
use crate::source::{
    computer_reads::Demand,
    settings_reads::shared::{NOT_SET_UP, READY_NOW, READY_UNKNOWN},
};

/// A staged limit whose review opens while nothing has read this computer's
/// approvals yet, as after a start on the Analytics page.
fn reviewed_unread() -> Window {
    let mut w = Window::new(CheckOutcome::Approved);
    show_shared(&mut w.rt);
    w.capture_delivery_baseline(1);
    stage(&mut w.rt);
    w.rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        keys.registration.observe_local_target(None);
        keys.shared_description(None);
    });
    review(&mut w.rt);
    w
}

fn still_checking(w: &mut Window) {
    for _ in 0..5 {
        w.rt.frame(1. / 60.);
        assert!(frame(&w.rt.state, Frame::Checking));
    }
    assert_eq!(w.service.calls().len(), w.before_review, "asked too early");
}

#[test]
fn a_review_waits_for_the_first_read_of_this_computers_approvals() {
    let mut w = reviewed_unread();
    still_checking(&mut w);
    // The review itself is what makes the app read them.
    w.rt.update(|s, _| {
        s.model.source = Source::Live;
        assert!(Demand::in_sight(s) == Demand::Names);
        s.model.source = Source::Sample;
    });
    let epoch = w.epoch;
    w.rt.update(|s, _| {
        let _registered = registration(s, epoch, CheckOutcome::Approved);
    });
    ready(&mut w.rt, &w.service);
    w.no_confirmation();
}

#[test]
fn a_review_says_when_this_computers_approvals_stay_unread() {
    let mut w = reviewed_unread();
    still_checking(&mut w);
    for _ in 0..11 {
        w.rt.frame(1.);
    }
    assert!(frame(&w.rt.state, Frame::Offline(READY_UNKNOWN, true)));
    let again = control(&mut w.rt, "budget-shared-action-");
    assert_eq!(again.label.as_deref(), Some("Review again"));
    // The answer comes late: the same change can be reviewed again.
    let epoch = w.epoch;
    w.rt.update(|s, _| {
        let _registered = registration(s, epoch, CheckOutcome::Approved);
    });
    until(&mut w.rt, READY_NOW, |rt| {
        frame(&rt.state, Frame::Offline(READY_NOW, true))
    });
    // The button that goes with this answer is drawn a frame later. A press
    // on the one before it would be let go.
    w.rt.frame(1. / 60.);
    let again = control(&mut w.rt, "budget-shared-action-").key.unwrap();
    Input::Assistive.press(&mut w.rt, &again);
    until(&mut w.rt, "the new review", |rt| {
        !frame(&rt.state, Frame::Offline(READY_NOW, true))
    });
    ready(&mut w.rt, &w.service);
    w.no_confirmation();
}

/// A read that failed says nothing about this computer. The review goes on
/// checking while it is made again, and then opens as usual.
#[test]
fn a_review_waits_while_a_failed_read_is_made_again() {
    let mut w = reviewed_unread();
    let epoch = w.epoch;
    w.rt.update(|s, _| {
        let _registered = registration(s, epoch, CheckOutcome::Approved);
        let ticket = begin_registration_read(&mut s.data);
        let keys = &mut s.data.approval_keys;
        keys.registration
            .local_status_finished(&ticket, Err(Failure::Unreachable));
        keys.shared_reviews.observe_registration(&keys.registration);
    });
    still_checking(&mut w);
    w.rt.update(|s, _| {
        let _registered = registration(s, epoch, CheckOutcome::Approved);
    });
    ready(&mut w.rt, &w.service);
    w.no_confirmation();
}

#[test]
fn a_computer_without_approvals_is_led_to_its_row_and_keeps_the_draft() {
    let _apart = alfonso_core::approval_registration::first_allow::switch(false);
    let mut w = reviewed_unread();
    let epoch = w.epoch;
    w.rt.update(|s, _| {
        // Computers shows this computer's row once its own name was read.
        s.data.computers.inventory = Some(Inventory {
            fingerprint: Some(super::LOCAL_TARGET.into()),
            name: Some("studio".into()),
            devices: Vec::new(),
            unpaired_hub: None,
            local_network_refused: false,
            ..Inventory::default()
        });
        let _registered = registration(s, epoch, CheckOutcome::Approved);
        let ticket = begin_registration_read(&mut s.data);
        let keys = &mut s.data.approval_keys;
        keys.registration
            .local_status_finished(&ticket, Ok(LocalStatus::Absent { computer: None }));
        keys.shared_reviews.observe_registration(&keys.registration);
    });
    until(&mut w.rt, NOT_SET_UP, |rt| {
        frame(&rt.state, Frame::Offline(NOT_SET_UP, false))
    });
    assert!(dialog_words(&w.rt, NOT_SET_UP));
    button(&mut w.rt, "budget-shared-set-up");
    until(&mut w.rt, "this computer's row", |rt| {
        element(rt, |e| {
            e.key
                .as_deref()
                .is_some_and(|key| key.ends_with(alfonso_core::panes::computers::LOCAL_ROW))
        })
        .is_some()
    });
    assert!(w.rt.state.windows.get(crate::state::FIRST).dialog.is_none());
    assert!(
        w.rt.state.data.budget_shared.unapplied(),
        "the draft was dropped"
    );
    w.no_confirmation();
}
