//! Registration reads for ordinary approval cards with lasting choices.

use alfonso_approval_key::CheckOutcome;
use alfonso_core::{approval_registration::Permission, permission_sign::samples::cards};

use super::{signing::prompt, *};

const LASTING_ID: &str = "el_1";

fn show(w: &mut Window, origin: Option<&str>) {
    let record = cards::served(&cards::recorded("option"));
    let card = decode(&record);
    assert!(matches!(card.lasting, Some(Ok(_))));
    w.linked();
    w.rt.update(move |s, _| {
        s.test_clock.as_ref().unwrap().set(cards::NOW);
        s.model.now = cards::NOW;
        display(s, origin, vec![card]);
    });
}

fn open(w: &mut Window) {
    w.open(LASTING_ID);
    assert_ne!(opened_serial(w.state()), 0);
}

fn permission(s: &App) -> Option<Permission> {
    keys(s).registration.permission(A)
}

fn advance(w: &mut Window, elapsed: i64) {
    w.rt.update(|s, _| s.test_clock.as_ref().unwrap().set(cards::NOW + elapsed));
    w.rt.frame(0.);
}

fn await_read(w: &mut Window, link: &Recorder, count: usize) {
    w.until("the bound status request", |s| {
        reads(link) == count && keys(s).card_read_out(A)
    });
}

fn ready(w: &mut Window, link: &Recorder, count: usize) {
    w.await_proof(Some(A));
    w.no_card_read(link, count);
}

#[test]
fn after_ordinary_status_a_lasting_answer_can_be_pressed_and_signed_once() {
    let (mut w, a, _) = Window::paired(false);
    // The setup settlement leaves a bound read. Reproduce that starting
    // state, then let an ordinary row read take the proof away.
    w.list(Some(A), &[ID]);
    w.open(ID);
    ready(&mut w, &a, 2);
    w.close();
    w.want_row();
    w.until("the ordinary status after setup", |s| {
        reads(&a) == 3 && settled(s, A)
    });
    assert_eq!(permission(w.state()), Some(Permission::Eligible));
    assert_eq!(proof(w.state(), Some(A)), None);
    show(&mut w, Some(A));
    let prompt = prompt(&mut w);
    let mut answered = cards::served(&cards::recorded("option"));
    answered["state"] = json!("answered");
    answered["answeredChoiceId"] = json!(cards::ALWAYS);
    answered["answeredAtMs"] = json!(cards::NOW);
    a.reply(
        ANSWER,
        serde_json::to_vec(&json!({"result": {"ok": true, "elicitation": answered}})).unwrap(),
    );
    let _ = crate::gate::take_authorized();

    open(&mut w);
    ready(&mut w, &a, 4);
    crate::screen_tests::read_card(&mut w.rt);
    settle_gate(&mut w);
    let always =
        w.rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("option-2"))
            .expect("the Always allow row");
    assert!(
        always.focusable,
        "Always allow is unavailable: {:?}",
        always.label
    );
    assert!(answers(&a).is_empty());
    assert_eq!(prompt.asked(), 0);
    assert!(crate::gate::take_authorized().is_empty());
    super::keys::physical_number(&mut w, '2');
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, "lasting_card.allow");
    w.until("the approval key asks the person", |_| prompt.asked() == 1);
    assert!(answers(&a).is_empty());
    prompt.answer(CheckOutcome::Approved);
    w.until("the signed answer reaches the paired computer", |s| {
        answers(&a).len() == 1 && opened_serial(s) == 0
    });
    w.no_card_read(&a, 4);
    let sent = answers(&a);
    let [signature] = sent[0]["grantSignatures"].as_array().unwrap().as_slice() else {
        panic!("the answer carries one signature")
    };
    assert_eq!(sent[0]["elicitationId"], LASTING_ID);
    assert_eq!(sent[0]["choiceId"], cards::ALWAYS);
    assert_eq!(signature["signer"], w.approval.as_str());
    assert_eq!(prompt.asked(), 1);
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn a_card_opened_with_an_unread_registration_asks_for_bound_status() {
    let (mut w, a, _) = Window::paired(false);
    show(&mut w, Some(A));
    w.rt.update(|s, _| {
        // Keep the pairing known but forget the status, as after losing
        // the connection. No ordinary read is outstanding for this case.
        let link = number(s, A);
        s.data.approval_keys.registration_changed(|rules| {
            rules.observe_links([]);
            rules.observe_links([(A, link)]);
        });
    });
    assert_eq!(permission(w.state()), Some(Permission::Reading));
    open(&mut w);
    ready(&mut w, &a, 2);
}

#[test]
fn background_status_takes_the_binding_once_while_a_lasting_card_is_open() {
    let (mut w, a, _) = Window::paired(false);
    show(&mut w, Some(A));
    open(&mut w);
    ready(&mut w, &a, 2);
    let opening = opened_serial(w.state());
    let release = a.pause_reply(PAIRED);
    w.want_row();
    w.until("the ordinary status read is out", |s| {
        keys(s).background_read_out(A) && reads(&a) == 3
    });
    assert_eq!(proof(w.state(), Some(A)), None);
    w.no_card_read(&a, 3);
    release.send(()).unwrap();
    ready(&mut w, &a, 4);
    assert_eq!(opened_serial(w.state()), opening);
    advance(&mut w, 60_000);
    w.no_card_read(&a, 4);
}

fn failed(w: &mut Window, link: &Recorder, count: usize) {
    w.until("the failing bound read settles", |s| {
        reads(link) == count
            && !keys(s).card_read_out(A)
            && permission(s) == Some(Permission::CheckFailed)
    });
}

#[test]
fn a_failed_lasting_read_retries_after_growing_pauses() {
    let (mut w, a, _) = Window::paired(false);
    show(&mut w, Some(A));
    a.replace_with_refusal(PAIRED, json!({}), REFUSAL);
    open(&mut w);
    failed(&mut w, &a, 2);

    advance(&mut w, 4_999);
    w.no_card_read(&a, 2);
    advance(&mut w, 5_000);
    failed(&mut w, &a, 3);

    a.replace_reply_when(PAIRED, json!({}), &positive(&w.approval));
    advance(&mut w, 14_999);
    w.no_card_read(&a, 3);
    advance(&mut w, 15_000);
    ready(&mut w, &a, 4);
}

#[test]
fn a_new_link_reads_without_waiting_out_the_old_links_pause() {
    let (mut w, old, _) = Window::paired(false);
    show(&mut w, Some(A));
    old.replace_with_refusal(PAIRED, json!({}), REFUSAL);
    open(&mut w);
    failed(&mut w, &old, 2);
    let opening = opened_serial(w.state());

    let new = paired(&w.approval);
    w.rt.update(|s, _| links(s, &new, None));
    w.until("the new link's ordinary read", |s| {
        reads(&new) >= 1 && settled(s, A)
    });
    ready(&mut w, &new, 2);
    assert_eq!(opened_serial(w.state()), opening);
    assert_eq!(reads(&old), 2);
    assert_eq!(w.state().app_clock_ms(), cards::NOW);
}

#[test]
fn two_windows_showing_the_same_lasting_card_share_one_read() {
    let (mut w, a, _) = Window::paired(false);
    show(&mut w, Some(A));
    let release = a.pause_reply(PAIRED);
    open(&mut w);
    await_read(&mut w, &a, 2);

    // The usual open command brings the window that holds a card forward.
    // Let the second window open a copy to test simultaneous demand.
    let mut first = None;
    w.rt.update(|s, _| first = s.windows.first_mut().dialog.take());
    w.open_other(LASTING_ID);
    w.rt.update(|s, _| *s.windows.first_mut().dialog = first.take());
    let shown = w
        .state()
        .windows
        .numbered()
        .filter(|(_, window)| matches!(&*window.dialog, Some(Dialog::Ask(opened)) if opened.id == LASTING_ID))
        .count();
    assert_eq!(shown, 2);
    assert_eq!(reads(&a), 2);
    release.send(()).unwrap();
    ready(&mut w, &a, 2);
}

#[test]
fn only_the_paired_lasting_card_demands_a_paired_status_read() {
    let (mut w, a, _) = Window::paired(false);
    show(&mut w, None);
    open(&mut w);
    w.no_card_read(&a, 1);
    w.close();
    w.rt.update(|s, _| display(s, None, Vec::new()));

    show(&mut w, Some(A));
    open(&mut w);
    ready(&mut w, &a, 2);
}

#[test]
fn closing_a_lasting_card_stops_retrying_until_it_is_shown_again() {
    let (mut w, a, _) = Window::paired(false);
    show(&mut w, Some(A));
    a.replace_with_refusal(PAIRED, json!({}), REFUSAL);
    open(&mut w);
    failed(&mut w, &a, 2);

    w.cover();
    advance(&mut w, 5_000);
    w.no_card_read(&a, 2);
    w.rt.update(|s, _| {
        let window = s.windows.first_id();
        s.close_dialog(window);
        assert_ne!(opened_serial(s), 0, "uncovered the lasting card");
        s.close_dialog(window);
    });
    a.replace_reply_when(PAIRED, json!({}), &positive(&w.approval));
    advance(&mut w, 60_000);
    w.no_card_read(&a, 2);
    open(&mut w);
    ready(&mut w, &a, 3);
}
