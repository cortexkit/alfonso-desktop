use super::*;

const RESTARTING: &str = "The runner is restarting. Your message will start when it’s ready.";
const WATCH: &str = "session.transcript_watch";

#[test]
fn queued_restart_line_follows_queue_only_notices_in_the_same_bubble() {
    let workshop = computer(&[&focus_agent()]);
    workshop.reply(
        SEND,
        include_bytes!("../../../../fixtures/phone-reader-send-awaits-v2/01-send-restarting.json")
            .as_slice(),
    );
    let notices = workshop.live_events(WATCH);
    let mut w = linked(&workshop);
    let agent = w.agent.clone();
    let home = remote_home(&agent);
    w.until("a transcript watch that asks for queue notices", |_| {
        workshop.asked().iter().any(|asked| {
            asked.watch && asked.method == WATCH && asked.params["acceptQueuedSends"] == true
        })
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
    let bubble = format!("user-{client}");
    w.rt.update(|_, tx| tx.scroll_to_bottom_instant("chat-2"));
    w.until("the ordinary accepted bubble before queue evidence", |rt| {
        rect_of(rt, &bubble).is_some() && drawn(rt, "Sent ·")
    });
    assert!(!drawn(&w.rt, RESTARTING));

    // The recorded pages carry the queue rows; the watch sends just those
    // rows. Use the id minted by the window's press in each notice.
    let queue_only = |page: &str| {
        let mut sample = json_of(page);
        sample["result"]["queuedSends"][0]["clientMessageId"] = json!(client);
        bytes(&json!({"queuedSends": sample["result"]["queuedSends"]}))
    };
    notices
        .send(queue_only(include_str!(
            "../../../../fixtures/phone-reader-send-awaits-v2/02-page-restarting.json"
        )))
        .unwrap();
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

    notices
        .send(queue_only(include_str!(
            "../../../../fixtures/phone-reader-send-awaits-v2/03-page-started.json"
        )))
        .unwrap();
    w.until(
        "the same queued bubble back to ordinary accepted wording",
        |rt| {
            rt.state.data.transcript(&home).is_some_and(|chat| {
                chat.queued.iter().any(|entry| {
                    entry.client_message_id == client
                        && entry.state == "queued"
                        && entry.awaits.is_none()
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
