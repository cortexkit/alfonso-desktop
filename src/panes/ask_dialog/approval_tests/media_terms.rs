//! Changing a quote or its confirmation requirement must clear the choice
//! readied by the first press, even if the option labels did not change.

use super::*;
use crate::panes::ask_dialog::media_scenes::{self, Case};
use alfonso_core::wire::consent::Spending;

fn media() -> (Runtime<App>, Wire) {
    let (mut rt, _, wire) = window(ApprovalScene::Ordinary, true);
    rt.update(|s, _| {
        let mut reply = Case::DefaultAsk.reply();
        media_scenes::bind(s, &mut reply);
        let card = media_scenes::card(s, reply);
        assert!(card.can_grant());
        s.data.approvals.cards.clear();
        s.data.approvals.cards.insert(card.id.clone(), card);
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    open_in_dialog(&mut rt, "el_1");
    number(&mut rt, "1");
    assert!(opened(&rt).armed.is_some());
    assert!(wire.borrow().is_empty());
    (rt, wire)
}

#[test]
fn a_redrawn_model_needs_two_fresh_presses_at_the_same_price() {
    let (mut rt, wire) = media();
    rt.update(|s, _| {
        let card = s.data.approvals.cards.get_mut("el_1").unwrap();
        let Spending::Media(request) = &mut card.spend_scope.as_mut().unwrap().kind else {
            panic!("a media card")
        };
        request.media.model = "replacement-model".into();
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "replacement-model · example-provider").is_some());
    assert!(opened(&rt).armed.is_none());
    number(&mut rt, "1");
    assert!(wire.borrow().is_empty());
    number(&mut rt, "1");
    assert_eq!(sent(&wire)["params"]["choiceId"], "allow_once");
}

fn change_price(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let card = s.data.approvals.cards.get_mut("el_1").unwrap();
        let Spending::Media(request) = &mut card.spend_scope.as_mut().unwrap().kind else {
            panic!("a media card")
        };
        // Approvals normally replaces the whole card for a new price. Keep
        // even the id, round and prompt fixed to isolate the exact maximum.
        request.media.max_cost_nanos = Some(1_680_000_001);
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
}

#[test]
fn a_redrawn_quote_needs_two_fresh_presses_for_a_new_maximum() {
    let (mut rt, wire) = media();
    change_price(&mut rt);
    settle(&mut rt, 3);
    assert!(
        opened(&rt).armed.is_none(),
        "old press survived a change to the maximum"
    );
    number(&mut rt, "1");
    assert!(wire.borrow().is_empty());
    number(&mut rt, "1");
    assert_eq!(wire.borrow().len(), 1);
    assert_eq!(sent(&wire)["params"]["choiceId"], "allow_once");
}

#[test]
fn a_queued_press_for_an_old_quote_sends_no_answer() {
    let (mut rt, wire) = media();
    let [x, y, w, h] = rect_of(&rt, "option-1").unwrap();
    let at = (x + w / 2., y + h / 2.);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    change_price(&mut rt);
    rt.pointer_up(at.0, at.1);
    settle(&mut rt, 3);
    assert!(wire.borrow().is_empty(), "the new maximum was never shown");
    assert!(opened(&rt).armed.is_none());
    number(&mut rt, "1");
    assert!(wire.borrow().is_empty());
    number(&mut rt, "1");
    assert_eq!(wire.borrow().len(), 1);
}

fn require_check(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let card = s.data.approvals.cards.get_mut("el_1").unwrap();
        assert_ne!(card.require_presence, Some(true));
        card.require_presence = Some(true);
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    settle(rt, 3);
}

#[test]
fn a_new_computer_check_cancels_the_press_already_under_way() {
    let (mut rt, wire) = media();
    let [x, y, w, h] = rect_of(&rt, "option-1").unwrap();
    let at = (x + w / 2., y + h / 2.);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    require_check(&mut rt);
    rt.pointer_up(at.0, at.1);
    settle(&mut rt, 3);
    assert!(wire.borrow().is_empty());
    assert!(opened(&rt).armed.is_none());
    number(&mut rt, "1");
    assert!(wire.borrow().is_empty());
    number(&mut rt, "1");
    assert_eq!(wire.borrow().len(), 1);
    assert_eq!(wire.borrow()[0].timeout().as_secs(), 300);
}

#[test]
fn a_fresh_retry_keeps_the_answer_bytes_but_waits_for_the_new_check() {
    let (mut rt, wire) = media();
    number(&mut rt, "1");
    assert_eq!(wire.borrow().len(), 1);
    assert_ne!(wire.borrow()[0].timeout().as_secs(), 300);
    reply(&mut rt, &wire, Err("The answer timed out.".into()));
    require_check(&mut rt);
    number(&mut rt, "1");
    assert_eq!(wire.borrow().len(), 1);
    number(&mut rt, "1");
    let sent = wire.borrow();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].body(), sent[1].body());
    assert_eq!(sent[1].timeout().as_secs(), 300);
}
