use super::*;
use alfonso_core::wire::consent::{self, Update};
use alfonso_core::wire::outbox::{self, SendState};
use serde_json::json;

fn file(s: &mut App, agent: &str, id: &str) {
    let mut card = consent::card(&json!({
        "elicitationId": id, "state": "pending", "kind": "consent",
        "title": "Allow access", "prompt": "Review this site.",
        "subject": {"headAgentId": agent, "agentId": "worker", "viaWorker": true},
        "target": {"kind": "website", "label": "console.example.org"},
        "requesterLabel": "reserved:cerebellum", "createdAtMs": s.model.now,
        "urgency": "high", "onExpiry": "deny", "default": "deny",
        "options": [{"id": "deny", "label": "Don’t allow", "effect": "decline"}]
    }))
    .expect("an approval card");
    card.expires_at = Some(s.app_clock_ms() + 600_000);
    s.data.apply_approval(Update::All(vec![card]));
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
}

fn announcements(rt: &Runtime<App>) -> &[String] {
    &rt.state.screen_reader.recorded.as_ref().unwrap().announced
}

fn record_new(rt: &Runtime<App>, heard: &mut Vec<(f64, String)>) {
    heard.extend(
        announcements(rt)[heard.len()..]
            .iter()
            .map(|words| (rt.clock(), words.clone())),
    );
}

#[test]
fn screen_reader_delivers_each_approval_and_the_message_receipt_in_order() {
    use crate::source::screen_reader::feedback;
    let mut rt = window_of((900., 700.));
    let mut agent = String::new();
    rt.update(|s, tx| {
        agent = crate::chat::scenes::show(s).expect("sample chat");
        s.model.source = Source::Live;
        crate::gate::focus(s, true, tx);
    });
    crate::source::screen_reader::played::begin(&mut rt);
    settle(&mut rt, 4);
    let pane = rt.state.shown_chat_panes(rt.state.windows.first_id())[0].0;
    let editor = crate::chat::composer::words_key(pane, &agent);
    let field = rect_of(&rt, "prompt-words").expect("chat editor");
    click(&mut rt, field);
    rt.update(|_, tx| assert!(tx.focus_within(&editor)));
    let name = &rt.state.model.agent(&agent).unwrap().name;
    let approval = format!(
        "{name}: approval needed. {} opens it.",
        crate::approvals_shortcut_label()
    );

    rt.update(|s, _| file(s, &agent, "first-approval"));
    let mut heard = Vec::new();
    for _ in 0..60 {
        rt.frame(1. / 60.);
        record_new(&rt, &mut heard);
        if !heard.is_empty() {
            break;
        }
    }
    assert_eq!(
        heard.first().map(|(_, words)| words.as_str()),
        Some(approval.as_str())
    );

    rt.update(|s, _| {
        let window = s.windows.first_id();
        let mut sent = outbox::new_sent(
            &agent,
            &("runner".into(), "chat".into()),
            "A message".into(),
            Vec::new(),
            s.model.now,
            false,
            None,
        );
        sent.state = SendState::Taken;
        feedback::follow_message(s, window, Some(sent.id.clone()));
        s.data.chat_arrived.push(sent);
        feedback::observe_messages(s);
        file(s, &agent, "second-approval");
    });
    for _ in 0..60 {
        rt.frame(1. / 60.);
        record_new(&rt, &mut heard);
    }
    assert_eq!(
        heard
            .iter()
            .map(|(_, words)| words.as_str())
            .collect::<Vec<_>>(),
        [approval.as_str(), feedback::SENT, approval.as_str()]
    );
    assert!(
        heard.windows(2).all(|pair| pair[1].0 - pair[0].0 >= 0.1),
        "{heard:?}"
    );
    rt.update(|_, tx| assert!(tx.focus_within(&editor)));
}
