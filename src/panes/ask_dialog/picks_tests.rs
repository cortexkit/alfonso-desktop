//! Window tests of approval cards with lists to choose from, with
//! Cingulate replaced by a wire that records each answer's bytes: Allow
//! waits, greyed with the list it needs named, until every list has its
//! fewest; then two presses send the card's picks digest and the picks, in
//! the order picked; lists that change while the person chooses keep what
//! they still offer and say what is gone.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use alfonso_core::gate::Gate;
use alfonso_core::model::Source;
use alfonso_core::panes::computer_check;
use alfonso_core::wire::consent::{self, AnswerRequest, Update};
use rune::Runtime;
use serde_json::{Value, json};

use super::{Dialog, picks_scenes};
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use crate::state::App;

type Wire = Rc<RefCell<Vec<Arc<AnswerRequest>>>>;

fn window(record: fn(&str, &str, i64) -> Value) -> (Runtime<App>, Wire) {
    let mut rt = window_of((1200., 1000.));
    let wire = Wire::default();
    let output = wire.clone();
    rt.update(move |s, _| {
        // The card's deadline counts from the model's clock, which the
        // dialog reads; nothing here reads the wall clock.
        let now = s.model.now;
        let agent = s
            .model
            .agents
            .first()
            .map(|a| (a.id.clone(), a.name.clone()));
        let (agent, label) = agent.unwrap_or_else(|| ("agent-alf".into(), "Alma".into()));
        picks_scenes::install(s, &record(&agent, &label, now));
        s.model.source = Source::Live;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
            output.borrow_mut().push(request.clone());
            None
        }));
    });
    settle(&mut rt, 3);
    assert!(rect_of(&rt, "approval-picks").is_some(), "the lists show");
    let _ = crate::gate::take_attempted();
    let _ = crate::gate::take_authorized();
    (rt, wire)
}

fn hit(rt: &mut Runtime<App>, key: &str, dx: f32) {
    let [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("{key} not drawn"));
    click(rt, [x + dx, y, w, h]);
    settle(rt, 2);
}

/// Two presses on Allow: the first readies it, the second answers.
fn allow(rt: &mut Runtime<App>) {
    hit(rt, "option-1", 0.);
    hit(rt, "option-1", 14.);
}

fn params(request: &AnswerRequest) -> Value {
    let body: Value = serde_json::from_slice(request.body()).unwrap();
    body["params"].clone()
}

#[test]
fn allow_waits_for_a_pick_then_sends_the_digest_and_the_picks_in_order() {
    let (mut rt, wire) = window(picks_scenes::garden_record);
    let waits = "Choose in \u{201c}Calendars for River Example\u{201d} first.";
    assert!(
        top_of(&rt, waits).is_some(),
        "Allow names the list it waits for"
    );
    assert!(top_of(&rt, "Choose 1 or 2").is_some());
    assert!(
        top_of(&rt, "Approve").is_some() && top_of(&rt, computer_check::badge()).is_some(),
        "Allow keeps its words and carries the check as a badge"
    );
    allow(&mut rt);
    assert!(wire.borrow().is_empty(), "a greyed Allow sends nothing");
    assert!(crate::gate::take_attempted().is_empty());

    hit(&mut rt, "approval-pick-calendars-volunteers", 0.);
    hit(&mut rt, "approval-pick-calendars-orchard", 0.);
    assert!(top_of(&rt, waits).is_none());
    allow(&mut rt);
    let requests = wire.borrow();
    assert_eq!(requests.len(), 1, "two presses send one answer");
    let sent = params(&requests[0]);
    assert_eq!(sent["choiceId"], "approve");
    assert_eq!(sent["picksDigest"], "garden-planner example v1");
    assert_eq!(
        sent["selections"],
        json!({"calendars": ["volunteers", "orchard"], "chats": []})
    );
    // The answer waits for this computer's check, which can take its whole
    // deadline.
    assert_eq!(requests[0].timeout(), Duration::from_secs(300));
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert!(
        authorized[0].choice.contains("garden-planner example v1")
            && authorized[0].choice.contains("orchard"),
        "the press authorized exactly these picks: {:?}",
        authorized[0]
    );
}

#[test]
fn a_changed_card_shows_the_band_and_keeps_the_picks_it_still_offers() {
    let (mut rt, wire) = window(picks_scenes::garden_record);
    hit(&mut rt, "approval-pick-calendars-orchard", 0.);
    hit(&mut rt, "approval-pick-calendars-volunteers", 0.);
    hit(&mut rt, "option-1", 0.);
    rt.update(|s, _| {
        let Some(Dialog::Ask(opened)) = &*s.windows.first().dialog else {
            panic!("the card is open");
        };
        let id = opened.id.clone();
        let mut newer = picks_scenes::garden_cases()["answer_refusals"]["stale-digest"]["reply"]
            ["body"]["result"]["elicitation"]
            .clone();
        let held = &s.data.approvals.cards[&id];
        newer["createdAtMs"] = json!(held.created_at);
        newer["expiresAtMs"] = json!(held.expires_at);
        newer["subject"] =
            json!({"agentId": held.agent, "headAgentId": held.agent, "label": held.subject});
        let card = consent::card(&newer).unwrap();
        s.data.approvals.apply(Update::Changed(Box::new(card)));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    settle(&mut rt, 3);
    assert!(
        top_of(
            &rt,
            "This request changed while you were choosing. \u{201c}Orchard shifts\u{201d} is gone; your other choices are kept."
        )
        .is_some()
    );
    assert!(rect_of(&rt, "approval-pick-calendars-orchard").is_none());
    // The Allow readied on the old lists is readied no more: two presses.
    hit(&mut rt, "option-1", 0.);
    assert!(wire.borrow().is_empty());
    hit(&mut rt, "option-1", 14.);
    let sent = params(&wire.borrow()[0]);
    assert_eq!(sent["picksDigest"], "garden-planner example v2");
    assert_eq!(
        sent["selections"],
        json!({"calendars": ["volunteers"], "chats": []})
    );
}

#[test]
fn the_ability_card_asks_its_title_and_answers_with_its_calendar() {
    let (mut rt, wire) = window(picks_scenes::ability_record);
    assert!(top_of(&rt, "Allow Calendar?").is_some());
    assert!(top_of(&rt, "Calendars it may read").is_some());
    assert!(top_of(&rt, "Choose up to 1").is_some());
    // The check is a badge at Allow's end; Allow keeps its own word.
    assert!(top_of(&rt, "Allow").is_some());
    assert!(top_of(&rt, computer_check::badge()).is_some());
    hit(
        &mut rt,
        "approval-pick-calendar-s898b9c42b6ecab7008ef9553",
        0.,
    );
    allow(&mut rt);
    let sent = params(&wire.borrow()[0]);
    assert_eq!(sent["choiceId"], "allow");
    assert_eq!(
        sent["picksDigest"],
        "sha256:6063b4b8472e9b7363793c8895aa0ff08122facaf712523acddb2b74e30a182b"
    );
    assert_eq!(
        sent["selections"],
        json!({"calendar": ["s898b9c42b6ecab7008ef9553"]})
    );
}

#[test]
fn declining_a_picks_card_sends_no_picks() {
    let (mut rt, wire) = window(picks_scenes::garden_record);
    hit(&mut rt, "approval-pick-calendars-orchard", 0.);
    hit(&mut rt, "option-2", 0.);
    hit(&mut rt, "option-2", 14.);
    let sent = params(&wire.borrow()[0]);
    assert_eq!(sent["choiceId"], "decline");
    assert!(sent.get("picksDigest").is_none() && sent.get("selections").is_none());
}
