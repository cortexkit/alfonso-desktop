use alfonso_chat::list::shared::State;

use super::*;

const RESTARTING: &str = "The runner is restarting. Your message will start when it’s ready.";
const WATCH: &str = "session.chat_watch";

#[test]
fn queued_restart_line_follows_the_waiting_message_in_the_same_bubble() {
    let workshop = computer(&[&focus_agent()]);
    workshop.reply(
        SEND,
        include_bytes!("../../../../fixtures/phone-reader-send-awaits-v2/01-send-restarting.json")
            .as_slice(),
    );
    let mut w = linked(&workshop);
    let agent = w.agent.clone();
    let home = remote_home(&agent);
    w.until("the chat followed at its holder", |_| {
        let asked = workshop.asked();
        asked
            .iter()
            .any(|asked| asked.watch && asked.method == WATCH)
    });
    draft(&mut w);
    press(&mut w, "send");
    w.until("the holder's accepted send", |rt| {
        rt.state
            .data
            .outbox
            .for_agent(&agent)
            .any(|sent| sent.state == SendState::Taken)
    });
    let request = assert_only_paired(&w, &workshop, SEND);
    let client = request["clientMessageId"].as_str().unwrap();
    let bubble = format!("user-{client}:person");
    w.rt.update(|s, tx| tx.scroll_to_bottom_instant(chat_area(s, 2)));
    w.until("the ordinary accepted bubble before queue evidence", |rt| {
        rect_of(rt, &bubble).is_some() && drawn(rt, "Sent ·")
    });
    assert!(!drawn(&w.rt, RESTARTING));

    // How Chat Views said that the message waits, on the entry of the message
    // this window sent.
    let waits = |page: &str| {
        let sample = json_of(page);
        let mut content = sample["result"]["queuedSends"][0].clone();
        content["clientMessageId"] = json!(client);
        content["text"] = json!(WORDS);
        let entry = json!({"id": client, "kind": "person", "simple": true,
            "state": "waiting", "content": content});
        workshop.chat_goes_on(&home.1, |chat| chat.waits(&[entry]));
    };
    waits(include_str!(
        "../../../../fixtures/phone-reader-send-awaits-v2/02-page-restarting.json"
    ));
    w.until(
        "the runner restart explanation on the accepted bubble",
        |rt| rect_of(rt, &bubble).is_some() && drawn(rt, RESTARTING),
    );
    let label = format!("{WORDS} {RESTARTING}");
    assert!(
        w.rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some(label.as_str()))
    );

    waits(include_str!(
        "../../../../fixtures/phone-reader-send-awaits-v2/03-page-started.json"
    ));
    w.until(
        "the same queued bubble back to ordinary accepted wording",
        |rt| {
            rt.state.data.held_chat_list(&home).is_some_and(|list| {
                let entry = list.held().entry(client);
                entry.is_some_and(|entry| {
                    entry.state == State::Waiting && !entry.content.contains_key("awaits")
                })
            }) && rect_of(rt, &bubble).is_some()
                && drawn(rt, "Sent ·")
                && !drawn(rt, RESTARTING)
        },
    );
    assert_eq!(
        w.rt.state.data.outbox.get(client).unwrap().state,
        SendState::Taken
    );
    assert!(
        !w.rt
            .accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some(label.as_str()))
    );
    assert_eq!(assert_only_paired(&w, &workshop, SEND), request);
    assert!(writes(&workshop, PROMOTE).is_empty());
}
