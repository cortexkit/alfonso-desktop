use super::*;
use alfonso_chat::list::shared::Kind;
use alfonso_core::wire::map_states::{Holds, Revision};
use std::time::Instant;

pub(crate) fn marks_scene(s: &mut App, level: super::super::levels::Level) {
    marks_scene_with(s, level, marks_states());
}

/// The marks scene with its first call stored by the host but never sent to
/// the model, which Magic Context marks and counts as no tokens.
pub(crate) fn not_sent_scene(s: &mut App, level: super::super::levels::Level) {
    let mut states = marks_states();
    if let States::Ready { messages, .. } = &mut states
        && let Some(call) = messages
            .iter_mut()
            .filter_map(|m| m.items.as_mut())
            .flatten()
            .find(|item| item.kind == "tool")
    {
        call.not_sent = true;
        call.tokens = Some(0);
    }
    marks_scene_with(s, level, states);
}

fn marks_scene_with(s: &mut App, level: super::super::levels::Level, answer: States) {
    let Some(agent) = show(s) else { return };
    let now = Instant::now();
    let (_, session) = hold_chat(s, &agent, level, "chat-marks", now);
    s.data.map_states.show(std::slice::from_ref(&session));
    let page = marks_page();
    let messages = page["messages"].as_array().into_iter().flatten();
    let names: Vec<String> = messages
        .filter_map(|message| Some(message["messageId"].as_str()?.to_owned()))
        .collect();
    let held = Holds {
        names: &names,
        revision: Revision::Rows(1),
        older: false,
    };
    let request = s.data.map_states.request(&session, held, now).unwrap();
    s.data.map_states.begin(&request, now);
    s.data.apply_map_states(&session, &request, Ok(answer));
    s.project_recorded_chat();
    if level == super::super::levels::Level::Activity {
        // The run's folded line is named by its first call's row.
        let run = format!(
            "run:{}",
            alfonso_chat::list::thing::key("m2#cread-0", Kind::Call)
        );
        s.chat_toggle_stretch(s.windows.first_id(), 2, &agent, &run);
    }
}

pub(crate) fn hold_chat(
    s: &mut App,
    agent: &str,
    level: super::super::levels::Level,
    session: &str,
    now: Instant,
) -> (transcript::Key, SessionRef) {
    let key = ("opencode2".to_string(), session.to_string());
    s.data.residences.rows.insert(
        agent.into(),
        serde_json::from_value(serde_json::json!({
            "agentId": agent, "activity": "idle",
            "residence": {"harness": key.0, "session": key.1, "state": "active"},
        }))
        .unwrap(),
    );
    s.data
        .runners
        .answered(key.clone(), Ok(Some("thalamus-harness".into())), None, now);
    let session = s.data.runners.context_ref(key.clone()).unwrap();
    super::hold_page(s, &key, &marks_page());
    s.chat_pick(s.windows.first_id(), agent, level);
    (key, session)
}

/// The messages of the same page.
#[cfg(test)]
pub(crate) fn marks_messages() -> Vec<transcript::Message> {
    transcript::page_messages(marks_page().to_string().as_bytes())
}

fn marks_page() -> Value {
    use serde_json::json;

    let mut recording: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/phone-reader-say-v3/04-newest-page-without-say.json"
    ))
    .unwrap();
    let messages = recording["result"]["messages"].as_array_mut().unwrap();
    messages.truncate(3);
    let reply = &mut messages[1];
    // The replies were recorded separately. Match the read's part key to
    // the state recording and vary that call to exercise the other marks.
    let read = reply["parts"][1].clone();
    let call = |index, key, path: &str| {
        let mut call = read.clone();
        call["partIndex"] = json!(index);
        call["partKey"] = json!(key);
        call["callId"] = json!(format!("read-{index}"));
        call["arguments"] = json!(json!({"path":path}).to_string());
        call
    };
    reply["parts"] = json!([
        call(0, "tool", "logs/oven.log"),
        call(
            1,
            "p",
            "logs/pickup-calendar-on-older-phones-and-fallback-button-positions.log"
        ),
        call(2, "unlisted", "build/last-printed-order-slip.txt"),
    ]);
    messages[2]["role"] = json!("assistant");
    messages[2]["parts"] = json!([
        call(0, "q", "logs/previous-oven-output.log"),
        {"type":"reasoning", "partKey":"p", "text":"The previous list counts last week's cakes. I should use the newest order file and check the total printed under the pickup days before reporting how many are left."},
        {"type":"text", "text":"The latest build passed."},
    ]);
    recording["result"].take()
}

pub(crate) fn marks_states() -> States {
    let sample: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/mc-app-read-samples-v26/states.json"
    ))
    .unwrap();
    let reply = context::result_of(sample["response"].to_string().as_bytes()).unwrap();
    let mut states = context::states(&reply).unwrap();
    let States::Ready { messages, .. } = &mut states else {
        unreachable!()
    };
    // Keep the recorded runner count and drop; give the queued stamp an
    // estimate so its count can be distinguished from the runner's.
    messages.retain(|m| matches!(m.message_id.as_str(), "m1" | "m2" | "m3"));
    let stamp = &mut messages[1].items.as_mut().unwrap()[0];
    stamp.source = "estimate".into();
    stamp.tokens = Some(1_200);
    states
}
