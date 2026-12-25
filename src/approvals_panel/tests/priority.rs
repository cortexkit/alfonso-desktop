use super::*;
use crate::state::FIRST;
use alfonso_core::wire::consent::{self, Update};
use serde_json::json;

fn browser(agent: &str, now: i64) -> consent::Card {
    let mut record = json!({
        "elicitationId":"browser", "state":"pending", "kind":"consent",
        "title":"Allow access in your Chrome", "prompt":"Review this site.",
        "subject":{"headAgentId":agent, "agentId":"worker", "viaWorker":true},
        "target":{"kind":"website", "label":"console.example.org"},
        "requesterLabel":"reserved:cerebellum", "createdAtMs":now,
        "urgency":"high", "onExpiry":"deny", "default":"deny",
        "options":[{"id":"allow_30m","label":"Allow for 30 minutes","effect":"grant"},
                   {"id":"deny","label":"Don’t allow","effect":"decline"}]
    });
    record["expiresAtMs"] = serde_json::Value::Null;
    consent::card(&record).unwrap()
}

fn put(s: &mut App, cards: Vec<consent::Card>) {
    s.data.apply_approval(Update::All(cards));
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
}

fn first(rt: &Runtime<App>) -> Target {
    ordered(&rt.state)[0].target()
}

#[test]
fn a_high_priority_browser_approval_precedes_older_installs_and_tomorrows_deadlines() {
    let mut rt = window(87, false, false);
    rt.update(|s, _| {
        let agent = s.current_agent(FIRST).unwrap().to_owned();
        let now = s.model.now;
        let mut other = std::mem::take(&mut s.model.asks);
        other.retain(|ask| ask.kind == alfonso_core::model::AskKind::Approval);
        assert_eq!(other.len(), 87);
        for (i, ask) in other.iter_mut().enumerate() {
            ask.agent.clear();
            ask.expires = (i < 2).then_some(now + 23 * 3_600_000);
        }
        put(s, vec![browser(&agent, now)]);
        s.model.asks.extend(other);
    });
    settle(&mut rt, 3);
    assert_eq!(ordered(&rt.state).len(), 88);
    let target = Target::Ask("browser".into());
    assert_eq!(first(&rt), target);
    shortcut(&mut rt);
    assert_eq!(reached(&rt), Some(&target));
    assert!(top_of(&rt, "High priority").is_some());
    assert!(rect_of(&rt, "approval-ask-browser").is_some());
}

fn review(rt: &Runtime<App>) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("chat-approval-"))
        })
        .map(|e| e.rect)
}

#[test]
fn a_timed_approval_rolls_over_to_the_next_without_following_a_held_click() {
    let mut rt = window_of((980., 640.));
    rt.update(|s, _| scenes::chat(s, true));
    settle(&mut rt, 4);
    let [x, y, w, h] = review(&rt).unwrap();
    assert!(top_of(&rt, "2m left").is_some());
    assert!(top_of(&rt, "2 more approvals").is_some());
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.update(|s, _| s.model.now += 120_000);
    settle(&mut rt, 2);
    assert!(top_of(&rt, "1 more approval").is_some());
    assert_eq!(first(&rt), Target::Ask("browser".into()));
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().dialog.is_none());
    let key = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.focusable)
        .filter_map(|e| e.key)
        .find(|key| key.starts_with("chat-approval-"))
        .unwrap();
    rt.update(|_, tx| tx.focus(&key, true));
    settle(&mut rt, 2);
    assert_eq!(focused(&mut rt).as_deref(), Some(key.as_str()));
    crate::gate::take_attempted();
    press(&mut rt, Key::Enter, Mods::default());
    settle(&mut rt, 2);
    assert!(matches!(&*rt.state.windows.first().dialog, Some(Dialog::Ask(o)) if o.id == "browser"));
    assert!(crate::gate::take_attempted().is_empty());
}

#[test]
fn another_alfonsos_card_and_untimed_routine_approvals_do_not_add_a_header() {
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| {
        let agent = s.model.agents[0].id.clone();
        s.show_alone(agent.clone());
        let mut routine = browser(&agent, s.model.now);
        routine.high_priority = false;
        let mut other = browser(&s.model.agents[1].id, s.model.now);
        other.id = "another-agent".into();
        put(s, vec![routine, other]);
    });
    settle(&mut rt, 4);
    assert_eq!(ordered(&rt.state).len(), 2);
    assert!(review(&rt).is_none());
}

#[test]
fn a_header_is_bound_to_the_listing_computer_even_when_the_local_card_has_the_same_id() {
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| {
        let agent = s.model.agents[0].id.clone();
        s.show_alone(agent.clone());
        s.data.scene_paired("studio");
        let card = browser(&agent, s.model.now);
        s.data
            .test_approvals_there("studio", Update::All(vec![card]));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    settle(&mut rt, 4);
    let agent = rt.state.current_agent(FIRST).unwrap().to_owned();
    let original = rt
        .state
        .agent_model(&agent)
        .approval_header()
        .unwrap()
        .review;
    assert_eq!(original.computer.as_deref(), Some("studio"));
    let [x, y, w, h] = review(&rt).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.update(|s, _| put(s, vec![browser(&agent, s.model.now)]));
    settle(&mut rt, 2);
    assert!(!original.is_current(&rt.state.data.approvals, rt.state.model.now));
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().dialog.is_none());
    let replacement = review(&rt).unwrap();
    click(&mut rt, replacement);
    settle(&mut rt, 2);
    assert!(matches!(&*rt.state.windows.first().dialog,Some(Dialog::Ask(o)) if o.id=="browser"));
}

#[test]
fn a_high_priority_browser_request_opens_from_its_alfonsos_message_box_without_answering() {
    let mut rt = window_of((1280., 800.));
    let agent = rt.state.model.agents[0].id.clone();
    rt.update(|s, _| s.show_alone(agent.clone()));
    settle(&mut rt, 4);
    let label = format!("Message {}", rt.state.agent(&agent).unwrap().name);
    let field = labelled(&rt, &label).unwrap();
    click(&mut rt, field);
    press(
        &mut rt,
        Key::Text("Draft for later".into()),
        Mods::default(),
    );
    rt.update(|s, _| put(s, vec![browser(&agent, s.model.now)]));
    settle(&mut rt, 3);
    let header = review(&rt).expect("the browser approval above this Alfonso's draft");
    assert!(top_of(&rt, "console.example.org").is_some());
    assert_eq!(
        rt.state.composer(&agent).unwrap().draft.text,
        "Draft for later"
    );
    assert!((labelled(&rt, &label).unwrap()[1] - field[1]).abs() < 1.);
    crate::gate::take_attempted();
    click(&mut rt, header);
    settle(&mut rt, 3);
    assert!(matches!(&*rt.state.windows.first().dialog,Some(Dialog::Ask(o)) if o.id == "browser"));
    assert!(crate::gate::take_attempted().is_empty());
    assert_eq!(
        rt.state.composer(&agent).unwrap().draft.text,
        "Draft for later"
    );
}
