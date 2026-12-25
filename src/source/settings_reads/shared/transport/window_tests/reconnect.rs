use subc_client_rs::ConnectionState;
use tokio::sync::mpsc::UnboundedReceiver;

use super::{retry::*, service::Reply, *};
use crate::source::connection;

fn next_state(w: &Window, events: &mut UnboundedReceiver<ConnectionState>) -> ConnectionState {
    w.rt.state.live.as_ref().unwrap().runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(8), events.recv())
            .await
            .expect("the test connection did not change state")
            .unwrap()
    })
}

fn interrupt_link(w: &Window) -> UnboundedReceiver<ConnectionState> {
    let mut events = connection::watch(&w.service.consumer);
    w.service.disconnect();
    while !matches!(next_state(w, &mut events), ConnectionState::Dropped) {}
    w.rt.state.live.as_ref().unwrap().queue_for_test(|data| {
        connection::connection_changed(data, ConnectionState::Dropped);
        let keys = &mut data.approval_keys;
        keys.registration.observe_local_target(None);
        keys.shared_reviews.observe_registration(&keys.registration);
    });
    events
}

fn drop_link(w: &mut Window) -> UnboundedReceiver<ConnectionState> {
    let events = interrupt_link(w);
    until(&mut w.rt, "a disconnected, unanswered publication", |rt| {
        rt.state.data.settings_reads.transport == Transport::Dropped
            && frame(&rt.state, Frame::Unknown)
    });
    no_retry(&w.rt);
    assert_eq!(calls(w, PUBLISH).len(), 1);
    events
}

#[test]
fn shared_budget_reconnect_link_replacement_after_apply_cannot_dispatch_the_old_check() {
    let mut w = Window::new(CheckOutcome::Approved);
    let apply = w.open_review();
    let release = super::races::pause_check(&mut w);
    super::races::start_check(&mut w, &apply);
    let events = interrupt_link(&w);
    w.rt.frame(0.);
    restore_link(&mut w, events, MACHINE);

    release.send(()).unwrap();
    collect_answers(&mut w.rt, 1);
    assert_eq!(
        w.rt.state.data.settings_reads.shared_answers[0].epoch,
        Some(w.epoch)
    );
    w.rt.frame(0.);
    assert!(calls(&w, PUBLISH).is_empty());
    assert!(
        calls(&w, "route.open").is_empty(),
        "the old check opened a route on the new link"
    );
    assert!(super::races::invalidated(&w.rt.state));
    w.check_prompt();
}

fn restore_link(w: &mut Window, mut events: UnboundedReceiver<ConnectionState>, machine: &str) {
    w.service.reconnect();
    let ConnectionState::Restored { epoch } = next_state(w, &mut events) else {
        panic!("the test consumer did not reconnect");
    };
    assert_ne!(epoch, w.epoch);
    assert_eq!(w.service.consumer.current_epoch(), epoch);
    let fingerprint = w.fingerprint.clone();
    let machine = machine.to_owned();
    w.rt.state
        .live
        .as_ref()
        .unwrap()
        .queue_for_test(move |data| {
            connection::connection_changed(data, ConnectionState::Restored { epoch });
            let keys = &mut data.approval_keys;
            keys.registration.observe_local_target(Some(LocalTarget {
                computer: LOCAL_TARGET.into(),
                epoch,
            }));
            keys.registration.observe_local_check(true);
            let Some(LocalAction::Status(ticket, _)) = keys.registration.read_local_status() else {
                panic!("expected a registration read on the replacement link");
            };
            keys.registration.local_status_finished(
                &ticket,
                Ok(LocalStatus::Registered(LocalRegistration {
                    fingerprint,
                    registered_at_ms: REGISTERED,
                    computer: None,
                })),
            );
            keys.shared_description(Some((epoch, machine)));
        });
    w.rt.frame(0.);
    assert_eq!(w.rt.state.data.sign_ins_transport_epoch, Some(epoch));
}

fn new_calls(w: &Window, after: usize, op: &str) -> Vec<usize> {
    calls(w, op).into_iter().filter(|i| *i >= after).collect()
}

fn refresh(w: &mut Window, after: usize) -> Vec<usize> {
    // One Observe and one independent status read for the page's results link.
    until(
        &mut w.rt,
        "observation and both halves of the pair on reconnect",
        |_| {
            w.service.calls()[after..]
                .iter()
                .filter(|r| r.operation() == STATUS)
                .count()
                >= 2
                && w.service.calls()[after..]
                    .iter()
                    .filter(|r| r.operation() == "config.show")
                    .count()
                    >= 2
        },
    );
    let statuses = new_calls(w, after, STATUS);
    assert_eq!(statuses.len(), 2);
    let mut halves = new_calls(w, after, "config.show");
    halves.extend(new_calls(w, after, "config.schema"));
    assert_eq!(halves.len(), 3);
    let transcript = w.service.calls();
    assert!(
        statuses
            .iter()
            .all(|i| transcript[*i].body == json!({"op":STATUS}))
    );
    no_retry(&w.rt);
    assert_eq!(calls(w, PUBLISH).len(), 1);
    w.service.hold_pair(false);
    for i in halves {
        w.service.reply(i, Reply::Sample);
    }
    statuses
}

#[test]
fn shared_budget_reconnect_during_dispatch_runs_observe_and_pair_refresh_then_requires_a_press() {
    let mut w = Window::new(CheckOutcome::Approved);
    let apply = w.open_review();
    Input::Assistive.press(&mut w.rt, &apply);
    wait_call(&mut w, PUBLISH, 1);
    assert!(frame(&w.rt.state, Frame::Saving));

    let events = drop_link(&mut w);
    let before = w.service.calls().len();
    w.service.hold_pair(true);
    restore_link(&mut w, events, MACHINE);
    let statuses = refresh(&mut w, before);
    for i in statuses {
        w.service.reply(i, Reply::Body(w.samples.status.clone()));
    }
    let retry = retry_button(&mut w);
    assert_eq!(
        calls(&w, PUBLISH).len(),
        1,
        "reconnect automatically resent the publication"
    );
    let count = calls(&w, STATUS).len();
    Input::Keyboard.press(&mut w.rt, &retry);
    let explicit = wait_call(&mut w, STATUS, count + 1);
    w.service
        .reply(explicit, Reply::Body(w.samples.status.clone()));
    wait_call(&mut w, PUBLISH, 2);
    assert_identical_resend(&w);
    w.service.answer_publish();
    wait_published(&mut w, 2);
}

#[test]
fn shared_budget_reconnect_during_observe_rejects_old_epoch_proof_but_accepts_current_proof() {
    let (mut w, observe) = lose_first(Window::new(CheckOutcome::Approved));
    w.service.reply(observe, Reply::Body(w.samples.proof()));
    collect_answers(&mut w.rt, 1);
    let mut old = None;
    w.rt.update(|s, _| {
        old = Shown::quiet(&mut s.data.settings_reads)
            .shared_answers
            .pop();
    });
    let old = old.unwrap();
    assert_eq!(old.epoch, Some(w.epoch));

    let events = drop_link(&mut w);
    let before = w.service.calls().len();
    w.service.hold_pair(true);
    restore_link(&mut w, events, MACHINE);
    let statuses = refresh(&mut w, before);
    w.rt.state
        .live
        .as_ref()
        .unwrap()
        .queue_for_test(move |data| {
            Shown::quiet(&mut data.settings_reads)
                .shared_answers
                .push(old);
        });
    w.rt.frame(0.);
    assert!(
        frame(&w.rt.state, Frame::Unknown),
        "an old epoch's proof settled the review"
    );
    for i in statuses {
        w.service.reply(i, Reply::Body(w.samples.proof()));
    }
    wait_published(&mut w, 1);
}

#[test]
fn shared_budget_reconnect_outstanding_observe_cannot_credit_another_computer() {
    let (mut w, _old_read) = lose_first(Window::new(CheckOutcome::Approved));
    let events = drop_link(&mut w);
    let before = w.service.calls().len();
    restore_link(&mut w, events, "11111111111111111111111111111111");
    // The client may reopen the unanswered status read on its own. Supply
    // a matching record on the new computer, both to that read (if any)
    // and to the results page. Neither belongs to the original review.
    let mut answered = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        for i in new_calls(&w, before, STATUS) {
            if !answered.contains(&i) {
                w.service.reply(i, Reply::Body(w.samples.proof()));
                answered.push(i);
            }
        }
        w.rt.frame(0.);
        assert!(frame(&w.rt.state, Frame::Unknown));
        no_retry(&w.rt);
        assert_eq!(calls(&w, PUBLISH).len(), 1);
        if super::super::super::delivery::page_link(&w.rt.state)
            == super::super::super::delivery::Link::Open
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the new computer's page never opened"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!answered.is_empty());
    assert!(new_calls(&w, before, "config.show").is_empty());
    assert!(published(&w.rt.state, owner(&w.rt.state).unwrap()).is_none());
}

#[test]
fn shared_budget_reconnect_wrong_computer_cannot_observe_the_review() {
    let (mut w, observe) = lose_first(Window::new(CheckOutcome::Approved));
    // Finish the old read so any status on the new connection comes from a new
    // request, not from the transport reopening the old read.
    w.service
        .reply(observe, Reply::Body(w.samples.status.clone()));
    collect_answers(&mut w.rt, 1);
    w.rt.frame(0.);
    assert!(frame(&w.rt.state, Frame::Unknown));
    let events = drop_link(&mut w);
    let before = w.service.calls().len();
    restore_link(&mut w, events, "11111111111111111111111111111111");
    let page = wait_call(&mut w, STATUS, 5);
    w.service.reply(page, Reply::Body(w.samples.proof()));
    use crate::source::settings_reads::shared::delivery;
    until(&mut w.rt, "delivery status from the other computer", |rt| {
        delivery::page_link(&rt.state) == delivery::Link::Open
    });
    assert_eq!(
        new_calls(&w, before, STATUS),
        [page],
        "the wrong computer got an Observe read"
    );
    assert!(new_calls(&w, before, "config.show").is_empty());
    assert!(frame(&w.rt.state, Frame::Unknown));
    no_retry(&w.rt);
    assert_eq!(calls(&w, PUBLISH).len(), 1);
}
