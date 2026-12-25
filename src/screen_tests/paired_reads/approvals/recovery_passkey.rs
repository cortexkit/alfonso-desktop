//! The vault's recovery passkey card, as Cingulate serves it to this
//! computer's Desktop and to a paired one (the samples in
//! `fixtures/vault-recovery-passkey-served-v1.1`). Allowing it means making
//! the recovery file, which only the person's phone does, so the card offers
//! only Decline here and says to answer on the phone. Decline sends the
//! recorded choice-only answer once, through the input gate like any other
//! approval; an expired or withdrawn card shows that and sends nothing more.

use std::cell::Cell;
use std::rc::Rc;

use alfonso_core::gate::Gate;
use alfonso_core::panes::ask_dialog::approval::ON_YOUR_PHONE;
use alfonso_core::wire::computers::{Candidate, Candidates};
use alfonso_core::wire::consent::{self, Update};

use super::super::*;
use super::{TEST_VM, hit};
use crate::dialog::Dialog;
use crate::screen_tests::rect_of;

/// The card's id, on whichever computer lists it.
const CARD: &str = "el_1";
/// Allow is the card's first option and Decline its second.
const ALLOW: &str = "option-1";
const DECLINE: &str = "option-2";
/// A minute after the vault filed the card, well inside its ten minutes.
const NOW: i64 = 1_800_000_060_000;

macro_rules! sample {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../../fixtures/vault-recovery-passkey-served-v1.1/",
            $name
        ))
    };
}

/// The cards a recorded `consent.list_pending` reply lists.
fn cards(list: &[u8]) -> Vec<consent::Card> {
    let (cards, next, unreadable) = consent::page(list).unwrap();
    assert!(next.is_none() && unreadable.is_empty());
    cards
}

/// A recorded request's parameters.
fn params(request: &[u8]) -> Value {
    serde_json::from_slice::<Value>(request).unwrap()["params"].clone()
}

/// The answers `computer` was sent, as their parameters.
fn sent_answers(computer: &Recorder) -> Vec<Value> {
    computer
        .asked()
        .into_iter()
        .filter(|asked| asked.method == "consent.answer")
        .map(|asked| {
            assert!(asked.write, "an answer went as a read");
            asked.params
        })
        .collect()
}

fn pin_clock(s: &mut App) {
    s.test_clock = Some(Rc::new(Cell::new(NOW)));
    s.model.now = NOW;
}

/// A window whose own Cingulate lists `list` (as its watch hands over a
/// full read) and answers every answer with `answer`, a reply frame or,
/// with `refused`, a refusal.
fn local_window(list: &'static [u8], answer: &'static [u8], refused: bool) -> Paired {
    let mut w = window_with_recorder(move |s, _, here| {
        pin_clock(s);
        if refused {
            here.refuse_when("consent.answer", json!({}), answer);
        } else {
            here.reply("consent.answer", answer.to_vec());
        }
        s.data.apply_approval(Update::All(cards(list)));
    });
    w.idle();
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    w
}

/// A window paired with Test VM, whose Cingulate lists the card over its
/// watch and recorded list and answers with `answer`.
fn paired_window(answer: &'static [u8]) -> (Paired, Arc<Recorder>) {
    let vm = Recorder::new();
    vm.events(
        "consent.watch_pending",
        vec![bytes(&json!({"type": "reread"}))],
    )
    .reply(
        "consent.list_pending",
        sample!("desktop-list-reply.json").to_vec(),
    )
    .reply("consent.answer", answer.to_vec());
    let link = vm.link();
    let mut w = window_with(move |s, _| {
        pin_clock(s);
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
    (w, vm)
}

/// Opens the card from the title bar's list and checks it offers Decline
/// alone, saying to answer on the phone.
fn open_card(w: &mut Paired) {
    w.until("the card among the approvals", |rt| {
        rt.state.model.asks.iter().any(|ask| ask.id == CARD)
    });
    hit(w, crate::approvals_panel::TRIGGER, 0.);
    hit(w, &format!("approval-ask-{CARD}"), 0.);
    w.until("the card's dialog, saying to answer on the phone", |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Ask(opened)) if opened.id == CARD)
            && drawn(rt, ON_YOUR_PHONE)
    });
    assert!(rect_of(&w.rt, ALLOW).is_none(), "Allow is offered here");
    assert!(rect_of(&w.rt, DECLINE).is_some(), "Decline is not offered");
}

/// Presses Decline twice: the first press readies it, the second answers.
fn decline(w: &mut Paired) {
    hit(w, DECLINE, 0.);
    hit(w, DECLINE, 14.);
}

/// Presses Allow's number key twice, the only way left to reach it: Allow
/// is not drawn, so there is nothing to click.
fn try_allow(w: &mut Paired) {
    keys(w, "1");
}

/// Presses the number key `digit` twice.
fn keys(w: &mut Paired, digit: &str) {
    for _ in 0..2 {
        w.rt.key(rune::KeyEvent {
            key: rune::Key::Text(digit.into()),
            mods: rune::Mods::default(),
        });
        w.idle();
    }
}

#[test]
fn recovery_passkey_local_card_declines_once_with_the_recorded_answer() {
    let mut w = local_window(
        sample!("desktop-list-reply.json"),
        sample!("answer-desktop-decline-reply.json"),
        false,
    );
    open_card(&mut w);
    try_allow(&mut w);
    assert!(sent_answers(&w.here).is_empty(), "an Allow went");
    decline(&mut w);
    w.until("the decline taken and the card gone", |rt| {
        !rt.state.data.approvals.cards.contains_key(CARD)
    });
    w.idle();
    assert_eq!(
        sent_answers(&w.here),
        [params(sample!("answer-desktop-decline-request.json"))]
    );
}

#[test]
fn recovery_passkey_paired_card_declines_once_there_with_the_recorded_answer() {
    let (mut w, vm) = paired_window(sample!("answer-paired-desktop-decline-reply.json"));
    open_card(&mut w);
    try_allow(&mut w);
    assert!(sent_answers(&vm).is_empty(), "an Allow went");
    decline(&mut w);
    w.until("the decline taken and the card gone", |rt| {
        !rt.state.data.approvals.cards.contains_key(CARD)
    });
    w.idle();
    assert_eq!(
        sent_answers(&vm),
        [params(sample!(
            "answer-paired-desktop-decline-request.json"
        ))]
    );
    assert!(
        sent_answers(&w.here).is_empty(),
        "Test VM's answer went here"
    );
    // Test VM was asked for its cards with the card's feature.
    for method in ["consent.watch_pending", "consent.list_pending"] {
        let asked: Vec<_> = vm
            .asked()
            .into_iter()
            .filter(|a| a.method == method)
            .collect();
        assert!(!asked.is_empty(), "{method}");
        assert!(
            asked.iter().all(|a| a.params["clientFeatures"]
                .as_array()
                .unwrap()
                .contains(&json!(consent::RECOVERY_PASSKEY_FEATURE))),
            "{method} without the feature"
        );
    }
}

/// The card ended before the answer reached it: the dialog says how, the
/// way it does for any card, and nothing goes again.
fn ended(reply: &'static [u8], refused: bool, words: &str) {
    let mut w = local_window(sample!("desktop-list-reply.json"), reply, refused);
    open_card(&mut w);
    decline(&mut w);
    w.until(words, |rt| drawn(rt, words));
    assert!(!w.rt.state.model.asks.iter().any(|ask| ask.id == CARD));
    keys(&mut w, "2");
    try_allow(&mut w);
    w.idle();
    assert_eq!(
        sent_answers(&w.here),
        [params(sample!("answer-desktop-decline-request.json"))],
        "an answer went again"
    );
}

#[test]
fn recovery_passkey_expired_card_says_so_and_sends_nothing_more() {
    ended(
        sample!("answer-desktop-after-expired-allow-reply.json"),
        true,
        "This approval has expired.",
    );
}

#[test]
fn recovery_passkey_withdrawn_card_says_so_and_sends_nothing_more() {
    ended(
        sample!("answer-desktop-after-withdrawn-allow-reply.json"),
        false,
        "The Fonso withdrew this approval.",
    );
}

#[test]
fn recovery_passkey_list_without_the_feature_shows_no_card() {
    let mut w = local_window(
        sample!("desktop-no-feature-list-reply.json"),
        sample!("answer-refused-desktop-no-feature-reply.json"),
        true,
    );
    w.idle();
    assert!(w.rt.state.data.approvals.cards.is_empty());
    assert!(!w.rt.state.model.asks.iter().any(|ask| ask.id == CARD));
    // With no card waiting, the title bar offers no list of approvals.
    assert!(rect_of(&w.rt, crate::approvals_panel::TRIGGER).is_none());
    assert!(rect_of(&w.rt, &format!("approval-ask-{CARD}")).is_none());
    assert!(sent_answers(&w.here).is_empty());
}
