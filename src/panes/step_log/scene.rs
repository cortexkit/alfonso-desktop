//! A disconnected step log and readers drawn from pinned replies.

use alfonso_core::wire::{
    decode,
    steps::Event,
    transcript::{self, Key, Update},
};
use serde_json::{Value, json};

use crate::{dialog::step, rail, state::App, views::Component};

const PANE: u64 = 2;

pub(super) fn chat_key() -> Key {
    ("pi".into(), "ses_step_log_recorded".into())
}

pub(crate) fn preview(s: &mut App) {
    live_step_log_scene(s, None);
    stage_preview(s, PANE, &chat_key(), "a3");
}

pub(crate) fn stage_preview(s: &mut App, pane: u64, key: &Key, id: &str) {
    s.windows
        .scene_mut()
        .panes
        .step_log
        .stage(pane, key, id.into(), false);
    super::preview::stage(s, pane, &key.into(), id);
}

pub(crate) fn dialog(s: &mut App, id: &str, long: bool) {
    live_step_log_scene(s, None);
    let key = chat_key();
    let mut name = rail::order(&s.model, None)[0].name.clone();
    if long {
        name = "SessionNameWithoutABreak".repeat(15);
        let words = "MessageTitleWithoutABreak".repeat(40);
        let message = json!({
            "messageId": "long-words", "ordinal": 100, "role": "user",
            "parts": [{"type": "text", "text": words}],
        });
        let message = serde_json::from_value(message).expect("long step message");
        s.data
            .transcripts
            .apply_update(&key, 0, Update::Turns(vec![message]));
    }
    step::stage(s, s.windows.first_id(), PANE, key, id.into(), name);
}

/// Picks the first step of chat `key` in the step log of `pane` and opens
/// it over the dialog open now, as Down and then Return in that log do,
/// without asking for the step's whole message.
pub(crate) fn open_first(s: &mut App, pane: u64, key: &Key, name: &str) {
    let Some(id) = s.data.transcript(key).and_then(|chat| {
        alfonso_core::step_log::steps_of(&chat.messages)
            .next()
            .map(|(_, step)| step.message_id.clone())
    }) else {
        return;
    };
    s.windows
        .scene_mut()
        .panes
        .step_log
        .stage(pane, key, id.clone(), false);
    step::stage(s, s.windows.first_id(), pane, key.clone(), id, name.into());
}

/// Builds one transcript from recordings. Only the ordinals and usage join
/// keys are changed to put the recordings in a single session.
pub(crate) fn live_step_log_scene(s: &mut App, picked: Option<&str>) {
    chat_scene(s, picked, recorded_feed(&chat_key()));
}

/// The chat's steps that Spending Tracker's pinned stopped steps join, in
/// the feed's order: a step whose counts its provider reported, one whose
/// output was estimated, and one whose input was estimated and whose output
/// was never counted.
pub(crate) const ESTIMATED: [&str; 3] = ["a3", "entry-1", "a1"];

/// The same chat with the pinned stopped steps as its only usage, each
/// joined to its own step of [`ESTIMATED`].
pub(crate) fn estimated_step_log_scene(s: &mut App, picked: Option<&str>) {
    chat_scene(s, picked, estimated_feed(&chat_key()));
}

/// The step dialog over [`estimated_step_log_scene`], opened on the step
/// that the pinned stopped step `at` joins.
pub(crate) fn estimated_dialog(s: &mut App, at: usize) {
    estimated_step_log_scene(s, None);
    open_estimated_step(s, at);
}

fn open_estimated_step(s: &mut App, at: usize) {
    let name = rail::order(&s.model, None)[0].name.clone();
    step::stage(
        s,
        s.windows.first_id(),
        PANE,
        chat_key(),
        ESTIMATED[at].into(),
        name,
    );
}

pub(crate) fn step_speed(s: &mut App, opened: Option<usize>) {
    chat_scene(s, None, speed_feed());
    if let Some(at) = opened {
        open_estimated_step(s, at);
    }
}

pub(super) fn speed_feed() -> Value {
    let mut feed = estimated_feed(&chat_key());
    let rows = feed["result"]["rows"].as_array_mut().expect("three steps");
    for row in rows.iter_mut() {
        row["service_tier_applied"] = json!("fast");
    }
    rows[0]["service_tier_served"] = json!("fast");
    rows[1]["service_tier_served"] = json!("standard");
    feed
}

fn chat_scene(s: &mut App, picked: Option<&str>, feed: Value) {
    let Some(agent) = rail::order(&s.model, None)
        .first()
        .map(|agent| agent.id.clone())
    else {
        return;
    };
    let key = chat_key();
    let mut page = transcript::page(include_bytes!(
        "../../../fixtures/phone-reader-runner-entry-v1/01-newest-page.json"
    ))
    .expect("pinned runner entry page");
    for bytes in [
        include_bytes!("../../../fixtures/phone-reader-host-frames-v2/01-newest-page.json")
            .as_slice(),
        include_bytes!("../../../fixtures/phone-reader-live-ids-v3/09-page-run-ended.json")
            .as_slice(),
    ] {
        page.messages.extend(
            transcript::page(bytes)
                .expect("pinned transcript page")
                .messages,
        );
    }
    let exact = transcript::exact_message(
        include_bytes!("../../../fixtures/phone-reader-exact-reads-v1/03-pi-long-output.json"),
        "entry-1",
    )
    .expect("pinned full call");
    page.messages.push(exact.message);
    for (i, message) in page.messages.iter_mut().enumerate() {
        message.ordinal = Some(i as u64 + 1);
    }

    let reply = decode(feed.to_string().as_bytes()).expect("pinned usage reply");
    s.data.steps.apply(Event::Reply(reply));

    let row = serde_json::from_value(json!({
        "agentId": agent, "activity": "idle",
        "residence": {"harness": key.0, "session": key.1, "state": "active"},
    }))
    .expect("recorded home session");
    s.data.residences.rows.insert(agent.clone(), row);
    s.data.residences.read = true;
    s.data.transcripts.acquire(&key, false);
    // A disconnected transcript has no running follow and starts at generation zero.
    s.data.transcripts.apply_update(&key, 0, Update::Page(page));
    s.model.source = alfonso_core::model::Source::Live;
    s.show_pane_alone(agent, Component::StepLog);
    if let Some(id) = picked {
        let own = &mut s.windows.scene_mut().panes.step_log;
        own.stage(PANE, &key, id.into(), true);
    }
}

/// The recorded feed page and a Pi row, joined to the chat's steps.
fn recorded_feed(key: &Key) -> Value {
    let mut sample: Value = serde_json::from_str(include_str!(
        "../../../fixtures/usage-steps-v1/reply-page.json"
    ))
    .expect("pinned step feed page");
    let rows = sample["rows"].as_array_mut().expect("pinned step rows");
    let mut pi: Value = serde_json::from_str(include_str!(
        "../../../fixtures/usage-steps-v1/row-message-id.json"
    ))
    .expect("pinned Pi step row");
    pi["session"] = json!(key.1);
    pi["message_id"] = json!("a6");
    rows.push(pi);
    for (row, message) in rows.iter_mut().zip(["entry-1", "a3", "a1", "reply-dial"]) {
        row["harness"] = json!(key.0);
        row["session"] = json!(key.1);
        row["message_id"] = json!(message);
        // Keep the feed's unique cursors so one recording cannot replace another.
        row["step_ref"] = row["cursor"].clone();
    }
    sample
        .as_object_mut()
        .expect("pinned step feed object")
        .remove("next");
    json!({"result": sample})
}

/// Spending Tracker's pinned read of stopped steps, in its success
/// envelope, joined to the chat's steps in [`ESTIMATED`]. Each row keeps
/// its own step id and counts.
fn estimated_feed(key: &Key) -> Value {
    let mut read: Value = serde_json::from_str(include_str!(
        "../../../fixtures/usage-steps-estimated-v1/reply-feed-read.json"
    ))
    .expect("pinned stopped steps");
    let rows = read["result"]["rows"]
        .as_array_mut()
        .expect("pinned stopped step rows");
    for (row, message) in rows.iter_mut().zip(ESTIMATED) {
        row["harness"] = json!(key.0);
        row["session"] = json!(key.1);
        row["message_id"] = json!(message);
    }
    read
}
