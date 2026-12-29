//! Pictures of a message that Chat Views accepted and holds without an end, an hour
//! after it was written: its chat isn't back from the backup, the chat's last reply
//! is paused for a sign-in, or the Credential Vault is locked. The entries are
//! Chat Views' recordings (`fixtures/chat-list-holds-v1`), the chat over
//! them is made up. Nothing is sent.

use alfonso_core::wire::outbox::{self, SendState};
use alfonso_core::wire::transcript;
use serde_json::{Value, json};

use crate::state::App;

macro_rules! recorded {
    ($name:literal) => {
        include_bytes!(concat!("../../../fixtures/chat-list-holds-v1/", $name))
    };
}

/// Where the held messages were written.
enum By {
    /// In this app, which words them itself.
    ThisApp,
    /// On another device, so that only the list has them.
    AnotherDevice,
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("chat-held-from-the-backup", |s| {
        let words = ["And the hour before that?"];
        held(s, recorded!("from-the-backup.json"), &words, By::ThisApp);
    }),
    ("chat-held-by-a-pause", |s| {
        let words = ["And the hour before that?"];
        held(
            s,
            recorded!("paused-for-a-sign-in.json"),
            &words,
            By::ThisApp,
        );
    }),
    // Both wait for the same, so only the second says for what.
    ("chat-held-by-the-vault", |s| {
        let words = ["And the hour before that?", "Leave out the catering order."];
        held(s, recorded!("locked-vault.json"), &words, By::AnotherDevice);
    }),
];

/// A short chat, and under it a message for each of `words`, held like the
/// recorded one.
fn held(s: &mut App, recorded: &[u8], words: &[&str], by: By) {
    let Some(agent) = super::show(s) else { return };
    let entry = super::reply(recorded)["entries"][0].take();
    let written = entry["atMs"].as_i64().expect("the entry has its time");
    s.pin_sample_time(written + 60 * 60_000);

    let key: transcript::Key = ("broca".into(), "sample-held".into());
    let row = json!({
        "agentId": agent,
        "residence": {"harness": key.0, "state": "active", "session": key.1},
        "activity": "idle",
    });
    let row = serde_json::from_value(row).expect("a row of the fleet reads");
    s.data.residences.rows.insert(agent.clone(), row);

    let mut sample = super::hold_page(s, &key, &page(&entry, written));
    let entries: Vec<Value> = words
        .iter()
        .zip(1..)
        .map(|(words, nth)| {
            let mut entry = entry.clone();
            entry["id"] = format!("c-{nth}").into();
            entry["place"] = Value::Null;
            entry["content"]["text"] = (*words).into();
            entry
        })
        .collect();
    let _ = sample.waits(&entries);
    s.data.hold_chat_list(&key, &sample);
    if let By::ThisApp = by {
        for (entry, words) in entries.iter().zip(words) {
            let words = (*words).to_owned();
            let mut sent = outbox::new_sent(&agent, &key, words, Vec::new(), written, false, None);
            sent.id = entry["id"].as_str().expect("it has a name").into();
            sent.state = SendState::Held;
            s.data.outbox.sent.push(sent);
        }
    }
    s.project_recorded_chat();
}

/// What was said before the message, with the paused run where the message waits
/// for one.
fn page(entry: &Value, written: i64) -> Value {
    let said = |ordinal: i64, role: &str, words: &str| {
        json!({
            "messageId": format!("m-{ordinal}"), "ordinal": ordinal, "role": role,
            "createdAtMs": written - (3 - ordinal) * 60_000,
            "parts": [{"type": "text", "text": words}],
        })
    };
    let mut page = json!({
        "messages": [
            said(1, "user", "How many loaves went out between ten and eleven?"),
            said(2, "assistant", "**42**, six of them for the school."),
        ],
        "reachedStart": true,
    });
    let awaits = &entry["content"]["awaits"];
    if awaits["reason"] == transcript::RUN_PAUSED {
        page["lastRun"] = json!({
            "runId": "r-paused", "state": "paused", "reason": awaits["cause"],
        });
    }
    page
}
