//! The approval cards waiting on a paired computer, listed and answered here
//! as a paired phone lists and answers them: in the title bar's list beside
//! this computer's, named with that computer, and answered over the pairing.

use alfonso_core::gate::Gate;
use alfonso_core::wire::computers::{Candidate, Candidates};
use alfonso_core::wire::consent::Update;

use super::*;
use crate::dialog::Dialog;
use crate::screen_tests::{click, rect_of};

mod clocks;
mod fleet_cards;
mod key_writes;
mod recovery_passkey;
mod vault_writes;

/// The paired computer's name, as the Computers list shows it.
pub(super) const TEST_VM: &str = "Test VM";
/// The card's id on the paired computer.
pub(super) const CARD: &str = "vm-el_1";

pub(super) fn cases() -> Value {
    json_of(include_str!(
        "../../../fixtures/consent-card-picks-v1.1/cases.json"
    ))
}

/// The flow runner's install card as the paired computer lists it: the
/// first card of Cingulate's served paired-phone list, saying it needs the
/// person's check when `check`.
pub(super) fn listing(check: bool) -> Vec<u8> {
    let mut list = json_of(include_str!(
        "../../../fixtures/basal-flow-install-cards-served-v1.2/phone-list-pending.json"
    ));
    let records = list["result"]["records"].as_array_mut().unwrap();
    records.truncate(1);
    records[0]["elicitationId"] = json!(CARD);
    if check {
        records[0]["requirePresence"] = json!(true);
    }
    bytes(&list)
}

/// A paired computer listing the Basal install card as the one card waiting
/// there, which takes a decline as Cingulate's recorded one, and answers an
/// Allow with `allow`.
fn test_vm(allow: &Value) -> Arc<Recorder> {
    test_vm_listing(allow, false)
}

/// The same, its card saying it needs the person's check when `check`.
pub(super) fn test_vm_listing(allow: &Value, check: bool) -> Arc<Recorder> {
    let recorder = Recorder::new();
    recorder
        .events(
            "consent.watch_pending",
            vec![bytes(&json!({"type": "reread"}))],
        )
        .reply("consent.list_pending", listing(check))
        .reply_when(
            "consent.answer",
            json!({"choiceId": "approve"}),
            bytes(allow),
        )
        .reply(
            "consent.answer",
            bytes(&cases()["decline"]["reply"]["body"]),
        );
    recorder
}

/// A window paired with `computer`, which the Computers list calls Test VM,
/// whose card has arrived, with its gate settled so a press can answer.
pub(super) fn window_paired_with(computer: &Arc<Recorder>) -> Paired {
    let link = computer.link();
    let mut w = window_with(move |s, _| {
        s.data.links.stand_in(
            &[(WORKSHOP, WORKSHOP_BOX)],
            [(WORKSHOP.to_owned(), Some(link))],
        );
        s.data.computers.read = Some(Ok(Candidates {
            registry: "synced".into(),
            devices: vec![Candidate {
                fingerprint: WORKSHOP.into(),
                name: TEST_VM.into(),
                platform: "macos".into(),
                state: "paired".into(),
                online: None,
                last_seen_ms: None,
            }],
            automatic_shares: None,
        }));
    });
    w.until("Test VM's card among the approvals", |rt| {
        rt.state.model.asks.iter().any(|ask| ask.id == CARD)
    });
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    w
}

/// Clicks `key`, `dx` points in from its left edge, then draws a few frames.
pub(super) fn hit(w: &mut Paired, key: &str, dx: f32) {
    let [x, y, width, height] = rect_of(&w.rt, key).unwrap_or_else(|| panic!("{key} not drawn"));
    click(&mut w.rt, [x + dx, y, width, height]);
    w.idle();
}

/// Opens the card from the title bar's list of approvals.
pub(super) fn open_from_the_bar(w: &mut Paired) {
    hit(w, crate::approvals_panel::TRIGGER, 0.);
    hit(w, &format!("approval-ask-{CARD}"), 0.);
    w.until("the card's dialog", |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Ask(opened)) if opened.id == CARD)
    });
}

/// Whether Allow is there to be pressed. One that can't be given here may
/// keep its place, but takes no press.
pub(super) fn allow_offered(rt: &Runtime<App>) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some("option-1") && !e.disabled)
}

/// Presses option `index` of the open card twice: the first press readies
/// it, the second answers.
pub(super) fn answer(w: &mut Paired, index: usize) {
    let key = format!("option-{}", index + 1);
    hit(w, &key, 0.);
    hit(w, &key, 14.);
}

/// The answers the paired computer was sent, each as its choice.
pub(super) fn answers(computer: &Recorder) -> Vec<(String, String)> {
    computer
        .asked()
        .into_iter()
        .filter(|asked| asked.write && asked.method == "consent.answer")
        .map(|asked| {
            (
                asked.params["elicitationId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                asked.params["choiceId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
            )
        })
        .collect()
}

#[test]
fn a_paired_computers_basal_card_names_that_computer_and_its_decline_goes_there() {
    let vm = test_vm(&cases()["decline"]["reply"]["body"]);
    let mut w = window_paired_with(&vm);
    assert_eq!(w.rt.state.data.approvals.computer_of(CARD), Some(WORKSHOP));
    hit(&mut w, crate::approvals_panel::TRIGGER, 0.);
    // Who asks is the module by its plain name, as its dialog and its
    // notification name it, with the computer it waits on.
    w.until("the bar's row naming Test VM", |rt| {
        drawn(rt, "Automations on Test VM")
    });
    hit(&mut w, &format!("approval-ask-{CARD}"), 0.);
    w.until("the card's dialog naming Test VM", |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Ask(_)))
            && drawn(rt, "Automations on Test VM asks")
    });
    // Decline is the card's second option.
    answer(&mut w, 1);
    w.until("the decline sent to Test VM", |_| !answers(&vm).is_empty());
    assert_eq!(answers(&vm), [(CARD.to_owned(), "decline".to_owned())]);
    assert!(
        w.here
            .asked()
            .iter()
            .all(|asked| asked.method != "consent.answer"),
        "an answer to Test VM's card went to this computer"
    );
    w.until("the card settled", |rt| {
        !rt.state.data.approvals.cards.contains_key(CARD)
    });
}

#[test]
fn an_allow_test_vm_refuses_for_the_persons_check_says_where_to_approve_until_the_card_changes() {
    let refused = cases()["answer_refusals"]["missing-phone-mark"]["reply"]["body"].clone();
    let vm = test_vm(&refused);
    let mut w = window_paired_with(&vm);
    open_from_the_bar(&mut w);
    answer(&mut w, 0);
    let line = "Approve this on your phone or on Test VM.";
    w.until("the line saying where to approve", |rt| drawn(rt, line));
    assert_eq!(answers(&vm), [(CARD.to_owned(), "approve".to_owned())]);
    assert!(w.rt.state.data.approvals.cards.contains_key(CARD));
    assert!(!allow_offered(&w.rt), "Allow is offered again");
    assert!(rect_of(&w.rt, "option-2").is_some(), "Decline went too");
    // Closed and opened again, the card still says so.
    w.rt.update(|s, _| s.close_dialog(s.windows.first_id()));
    w.idle();
    open_from_the_bar(&mut w);
    assert!(drawn(&w.rt, line));
    assert!(!allow_offered(&w.rt));
    // The requester changes the card: Allow is offered again.
    w.rt.update(|s, _| {
        let mut changed = s.data.approvals.cards[CARD].clone();
        changed.round += 1;
        s.data
            .approvals
            .apply_there(WORKSHOP, Update::Changed(Box::new(changed)));
    });
    w.until("Allow offered on the changed card", allow_offered);
    assert!(!drawn(&w.rt, line));
    assert_eq!(answers(&vm).len(), 1, "an answer went again by itself");
}

#[test]
fn a_test_vm_card_that_needs_the_persons_check_offers_only_decline_from_the_start() {
    let vm = test_vm_listing(&cases()["decline"]["reply"]["body"], true);
    let mut w = window_paired_with(&vm);
    open_from_the_bar(&mut w);
    w.until("the line saying where to approve", |rt| {
        drawn(rt, "Approve this on your phone or on Test VM.")
    });
    assert!(!allow_offered(&w.rt), "Allow is offered");
    // Decline still goes to Test VM.
    answer(&mut w, 1);
    w.until("the decline sent to Test VM", |_| !answers(&vm).is_empty());
    assert_eq!(answers(&vm), [(CARD.to_owned(), "decline".to_owned())]);
}
