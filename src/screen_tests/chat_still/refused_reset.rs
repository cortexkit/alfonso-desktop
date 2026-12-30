use super::{listed::Played, *};
use crate::screen_tests::gpu::Pictures;
use alfonso_chat::list::shared::Answer;
use alfonso_core::wire::outbox::{SendState, new_sent};
use std::time::Duration;

const AT: i64 = 1_900_000_000_000;
const RESET: i64 = AT + 300_000;
const SOON: &str = "Next account reset in under a minute.";
const PAST: &str = "Next account reset was at";
const KNOWN: &str =
    include_str!("../../../fixtures/chat-list-pool-reset-v1/first_known_reset.json");

pub(super) fn opened(page: &Value) -> Played {
    let answer: Answer = serde_json::from_value(page.clone()).unwrap();
    let mut played = Played::sized(&answer, Level::Everything, (1280., 860.));
    played.rt.update(|s, _| s.chat_sends = Some(Vec::new()));
    played
}

pub(super) fn words(played: &Played) -> String {
    played
        .rt
        .elements()
        .into_iter()
        .filter(|el| !el.exiting)
        .filter_map(|el| el.text)
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn show_at(played: &mut Played, at: i64) -> Option<Duration> {
    let mut due = None;
    played.rt.update(|s, _| {
        s.clock.pin_sample_at(at);
        // The shared list remembers when its next wall-clock change is due
        // on the monotonic clock that drives the window.
        if let Some(reveal) = &mut s.test_reveal_at {
            *reveal += Duration::from_millis(5);
        }
        due = s.draw_chat_lists().1;
    });
    settle(&mut played.rt, 5);
    due
}

pub(super) fn picture(played: &mut Played, name: &str, pictures: &mut Option<Pictures>) {
    if let Some(folder) = std::env::var_os("CHAT_REFUSAL_PICTURES") {
        let rgba = pictures
            .get_or_insert_with(|| Pictures::sized(1280, 860))
            .capture(&mut played.rt);
        let path = std::path::Path::new(&folder).join(name);
        rune::render::write_png(&path, 1280, 860, &rgba).unwrap();
    }
}

pub(super) fn nothing_sent(played: &Played) {
    let s = &played.rt.state;
    assert!(s.chat_send_operations.is_empty());
    assert!(s.chat_sends.as_ref().unwrap().is_empty());
    assert!(crate::gate::take_attempted().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

pub(super) fn retry_actions(played: &Played) -> Vec<String> {
    words(played)
        .lines()
        .filter(|line| matches!(*line, "Send again" | "Try now"))
        .map(str::to_owned)
        .collect()
}

fn without_run(page: &Value) -> Value {
    // The failed turn has its own caption; isolate the message's caption.
    let mut page = page.clone();
    for row in page["entries"].as_array_mut().unwrap() {
        if row["kind"] == "chat" {
            row["content"].as_object_mut().unwrap().remove("lastRun");
        }
    }
    page
}

#[test]
fn refused_reset_counts_down_once_for_a_message_this_app_sent() {
    let pair: Value = serde_json::from_str(KNOWN).unwrap();
    let page = without_run(&pair["ended"]);
    let mut played = opened(&page);
    let entry = page["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "c-1")
        .unwrap();
    let mut body = entry["content"].clone();
    body["clientMessageId"] = "c-1".into();
    let entry = serde_json::from_value(body).unwrap();
    let (agent, chat) = (&played.agent, &played.chat);
    played.rt.update(|s, _| {
        let mut sent = new_sent(
            agent,
            chat,
            "Please check the logs.".into(),
            vec![],
            AT,
            false,
            None,
        );
        sent.id = "c-1".into();
        sent.state = SendState::Taken;
        s.data.outbox.sent.push(sent);
        s.data.outbox.apply_queue_entry("c-1", &entry, AT);
    });

    assert_eq!(
        show_at(&mut played, RESET - 1),
        Some(Duration::from_millis(1))
    );
    assert!(words(&played).contains(SOON), "{}", words(&played));
    let mut pictures = None;
    picture(&mut played, "account-reset-countdown.png", &mut pictures);
    let before = played.rt.state.data.outbox.get("c-1").unwrap();
    assert_eq!(show_at(&mut played, RESET), None);
    let after = words(&played);
    assert!(after.contains(PAST) && !after.contains(SOON), "{after}");
    assert_eq!(show_at(&mut played, RESET + 1), None);
    assert_eq!(words(&played), after);
    picture(&mut played, "account-reset-elapsed.png", &mut pictures);
    assert_eq!(played.rt.state.data.outbox.get("c-1"), Some(before));
    assert!(retry_actions(&played).is_empty());
    nothing_sent(&played);
}

#[test]
fn refused_reset_comes_from_the_message_and_not_the_next_retry() {
    for (recording, dated) in [
        (KNOWN, true),
        (
            include_str!(
                "../../../fixtures/chat-list-pool-reset-v1/multiple_accounts_no_time.json"
            ),
            false,
        ),
        (
            include_str!("../../../fixtures/chat-list-pool-reset-v1/one_account_no_time.json"),
            false,
        ),
        (
            include_str!("../../../fixtures/chat-list-pool-reset-v1/no_snapshot.json"),
            false,
        ),
    ] {
        let pair: Value = serde_json::from_str(recording).unwrap();
        for state in ["waiting", "ended"] {
            let mut played = opened(&without_run(&pair[state]));
            show_at(&mut played, RESET - 1);
            let shown = words(&played);
            assert!(shown.contains("Please check the logs."), "{state}: {shown}");
            assert_eq!(shown.contains(SOON), dated, "{state}: {shown}");
            let actions = retry_actions(&played);
            show_at(&mut played, RESET + 1);
            let shown = words(&played);
            assert_eq!(shown.contains(PAST), dated, "{state}: {shown}");
            assert!(!shown.contains(SOON));
            assert_eq!(retry_actions(&played), actions, "{state}: {shown}");
            nothing_sent(&played);
        }
    }
}

#[test]
fn refused_reset_is_not_shown_if_the_message_is_accepted() {
    let pair: Value = serde_json::from_str(KNOWN).unwrap();
    let mut page = without_run(&pair["ended"]);
    let row = page["entries"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["id"] == "c-1")
        .unwrap();
    // Another account served the model, so this is an ordinary person row.
    // A snapshot left in its content cannot turn it back into a refusal.
    row.as_object_mut().unwrap().remove("state");
    row["content"].as_object_mut().unwrap().remove("state");
    let mut played = opened(&page);
    show_at(&mut played, RESET - 1);
    let shown = words(&played);
    assert!(shown.contains("Please check the logs."), "{shown}");
    assert!(!shown.contains("Next account reset"), "{shown}");
    assert!(retry_actions(&played).is_empty());
    nothing_sent(&played);
}

#[test]
fn refused_reset_is_drawn_for_a_direct_account_refusal() {
    let pair: Value = serde_json::from_str(KNOWN).unwrap();
    let mut page = without_run(&pair["waiting"]);
    page["entries"]
        .as_array_mut()
        .unwrap()
        .retain(|row| row["id"] != "c-1");
    let mut played = opened(&page);
    let (agent, chat) = (&played.agent, &played.chat);
    let mark = alfonso_core::wire::unsent::MARK_AFTER;
    let marked_at = AT + mark.as_millis() as i64;
    played.rt.update(|s, _| {
        let mut sent = new_sent(
            agent,
            chat,
            "Please check the logs.".into(),
            vec![],
            AT,
            false,
            None,
        );
        sent.id = "c-1".into();
        let error = subc_client_rs::CallError::Module(
            serde_json::from_value(pair["direct"].clone()).unwrap(),
        );
        let reply = sent.recorded_delivery(Err(error));
        s.data.outbox.sent.push(sent);
        s.data.outbox.apply_delivery_at("c-1", reply, AT);
        assert!(s.data.outbox.due_retries_at(0., AT).due.is_empty());
        let tick = s.data.outbox.due_retries_at(mark.as_secs_f64(), marked_at);
        assert!(tick.marked && tick.due.is_empty());
    });
    show_at(&mut played, marked_at);
    let shown = words(&played);
    assert!(shown.contains("Next account reset in 4 min."), "{shown}");
    assert!(retry_actions(&played).is_empty());
    nothing_sent(&played);
}
