//! A chat during two kinds of wait, with no connection or writes.

use super::super::levels::Level;
use crate::state::App;
use serde_json::json;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("chat-reading-earlier", |s| set(s, false)),
    ("chat-changing-level", |s| set(s, true)),
];

fn set(s: &mut App, changing: bool) {
    let Some(agent) = super::show(s) else { return };
    s.pick_theme(alfonso_core::appearance::Theme::Light);
    let window = s.windows.first_id();
    let key = ("broca".into(), "sample-history-wait".into());
    let residence = json!({
        "agentId": agent, "activity": "idle",
        "residence": {"harness": "broca", "state": "active", "session": key.1}
    });
    s.data.residences.rows.insert(
        agent.clone(),
        serde_json::from_value(residence).expect("sample residence"),
    );
    let (first, last) = if changing {
        (
            "I found the footbridge on the earlier survey.",
            "The east approach is still marked as closed.",
        )
    } else {
        (
            "Does the new map include the footbridge?",
            "Yes, it is just past the bend by the old mill.",
        )
    };
    let opening = json!({
        "log": "sample", "asOf": 2, "view": if changing { "full" } else { "simple" },
        "stretches": [{"from": "1"}], "entries": [
            {"id": "m1", "place": "1", "rev": 1,
             "kind": if changing { "passage" } else { "person" }, "simple": !changing,
             "content": {"text": first}},
            {"id": "m2", "place": "2", "rev": 2, "kind": "passage", "simple": !changing,
             "content": {"text": last, "final": !changing}}
        ]
    });
    s.set_chat_level(
        window,
        2,
        Some(if changing {
            Level::Everything
        } else {
            Level::Conversation
        }),
    );
    s.data.hold_chat_as(
        &key,
        &serde_json::from_value(opening).expect("sample chat"),
        0,
    );
    s.project_recorded_chat();
    if changing {
        s.set_chat_level(window, 2, Some(Level::Conversation));
    } else {
        s.age_earlier_message_scene(2, &agent);
    }
}
