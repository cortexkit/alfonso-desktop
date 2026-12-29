//! Questions that a Fonso asked the one it reports to: in its chat, one that waits and
//! one that was answered, and both open in the dialog. They are Agent Coordination's
//! recordings (`fixtures/ask-recipient-v1`) between two Fonsos of the sample
//! fleet, with files and a thread's worth of words beside them.

use std::time::Instant;

use alfonso_core::model::{Ask, Closing};
use alfonso_core::wire::ask_calls::Standing;
use alfonso_core::wire::asks;
use serde_json::{Value, json};

use crate::chat::items::Opens;
use crate::chat::levels::Level;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("ask-to-fonso-chat", |s| {
        chat(s, "Should I continue?");
    }),
    ("ask-to-fonso-chat-long", |s| {
        long_names(s);
        chat(s, LONG);
    }),
    ("ask-to-fonso-open", |s| {
        let asker = chat(s, "Should I continue?");
        open(s, &asker, OPEN);
    }),
    ("ask-to-fonso-open-long", |s| {
        long_names(s);
        let asker = chat(s, LONG);
        open(s, &asker, OPEN);
    }),
    ("ask-to-fonso-answered", |s| {
        let asker = chat(s, "Should I continue?");
        open(s, &asker, ANSWERED);
    }),
];

const LONG: &str = "Should I continue with the rest of the measurements along the northern \
    ridge although NorthernRidgeSpectrophotometerCalibrationReference is still missing?";

/// The question that waits, and the one that was answered.
pub(super) const OPEN: &str = "ask_hire";
pub(super) const ANSWERED: &str = "ask_harbour";

/// The Fonso that asks and the one it reports to, by their ids.
pub(super) fn both(s: &App) -> (String, String) {
    let order = crate::rail::order(&s.model, None);
    (order[0].id.clone(), order[1].id.clone())
}

fn long_names(s: &mut App) {
    let (asker, fonso) = both(s);
    for agent in &mut s.model.agents {
        if agent.id == asker {
            agent.name = "Bartholomew of the Northern Ridge Observatory".into();
        } else if agent.id == fonso {
            agent.name = "Wilhelmina of the Harbour Master's Office".into();
        }
    }
}

/// `recorded`, a reply to `ask.get`, for question `id` between the sample's Fonsos.
pub(super) fn reply(s: &App, recorded: &str, id: &str) -> Value {
    let (asker, fonso) = both(s);
    let mut reply = serde_json::from_str::<Value>(recorded).expect("a recording")["reply"].clone();
    let ask = &mut reply["result"];
    ask["requestID"] = id.into();
    ask["askerAgentID"] = asker.into();
    ask["askedAt"] = (s.model.now - 12 * 60_000).into();
    for at in ["answeredAt", "answeredAtMs", "canceledAt"] {
        if ask.get(at).is_some() {
            ask[at] = (s.model.now - 4 * 60_000).into();
        }
    }
    if ask.get("recipient").is_some() {
        // The name in the recording stays: the fleet's own goes before it.
        ask["recipient"]["agentId"] = fonso.into();
    }
    ask["whyItMatters"] = "The next step takes the harbour's old chart away.".into();
    ask["defaultDecision"] = "Wait".into();
    ask["attachments"] = json!([
        {"kind": "file", "artifactId": "art_chart", "title": "harbour-chart.md",
         "mime": "text/markdown", "byteCount": 2_310},
        {"kind": "link", "title": "The checks", "url": "https://example.com/checks"},
    ]);
    reply
}

pub(super) fn read(s: &App, recorded: &str, id: &str) -> (Ask, Closing) {
    let body = serde_json::to_vec(&reply(s, recorded, id)).expect("a reply");
    let (mut ask, closing) = asks::closed(&body).expect("it reads").expect("it is kept");
    ask.agent = both(s).0;
    (ask, closing)
}

fn asks_call(s: &App, id: &str, question: &str, at: i64, done: bool) -> Value {
    let (_, fonso) = both(s);
    let mut call = json!({
        "type": "tool", "tool": "ask", "callKey": format!("ck_{id}"),
        "input": {"question": question, "options": ["Continue", "Wait"]},
        "record": {"action": "create", "askId": id, "durationMs": 0, "outcome": "success",
                   "recipientAgent": fonso},
        "startedAtMs": at, "finishedAtMs": at + 1_000,
    });
    if done {
        call["completion"] = json!({"answeredByAgent": fonso, "durationMs": 0, "option": 0,
            "outcome": "success", "state": "answered"});
    }
    call
}

/// The chat's page: a question to the other Fonso that was answered, and `question`,
/// which waits unless `done`.
pub(super) fn page(s: &App, question: &str, done: bool) -> Value {
    let at = s.model.now - 30 * 60_000;
    let text = |words: &str| json!({"type": "text", "text": words});
    json!({"messages": [
        {"messageId": "m1", "ordinal": 1, "role": "user", "at": at,
         "parts": [text("Please bring the harbour chart up to date.")]},
        {"messageId": "m2", "ordinal": 2, "role": "assistant", "at": at + 60_000,
         "parts": [
            text("I have compared both charts. The old one still names the east pier."),
            asks_call(s, ANSWERED, "May I mark the east pier as closed?", at + 60_000, true),
            text("The pier is marked. The checks are running now."),
            asks_call(s, OPEN, question, at + 18 * 60_000, done),
        ]},
    ]})
}

/// Shows the asking Fonso's chat with both questions, as read from their recordings.
/// Returns whose chat it is.
pub(super) fn chat(s: &mut App, question: &str) -> String {
    let (asker, _) = both(s);
    if !s.sample() {
        return asker;
    }
    let open = include_str!("../../../fixtures/ask-recipient-v1/get-open.json");
    let answered = include_str!("../../../fixtures/ask-recipient-v1/get-answered.json");
    let (mut waits, closing) = read(s, open, OPEN);
    waits.q = question.into();
    let (mut done, answer) = read(s, answered, ANSWERED);
    done.q = "May I mark the east pier as closed?".into();
    for (ask, closing) in [(waits, closing), (done, answer)] {
        let id = ask.id.clone();
        s.data.ask_calls.read_from(&ask, None);
        let calls = &mut s.data.ask_calls;
        calls.apply_ending(&id, Ok(Some((ask, closing))), Instant::now());
    }
    let page = page(s, question, false);
    s.show_alone(asker.clone());
    crate::chat::scenes::give_page(s, &asker, &page, Level::Activity);
    asker
}

/// Opens question `id` as a press on its card does.
pub(super) fn open(s: &mut App, asker: &str, id: &str) {
    let standing = s.data.ask_calls.standing(id).unwrap_or(Standing::Checking);
    let row = standing.closed_row(id, "Should I continue?");
    let opens = Opens {
        ask: row.id,
        outcome: row.outcome,
        answer: row.answer,
        closed_at: row.closed_at,
    };
    let by = crate::dialog::one_holder::By::Itself(s.windows.first_id());
    super::open_from_chat(s, by, asker, &opens, "Should I continue?");
    if id == ANSWERED {
        // The read that a live window makes once the dialog is open.
        let answered = include_str!("../../../fixtures/ask-recipient-v1/get-answered.json");
        let (mut ask, closing) = read(s, answered, id);
        ask.q = "May I mark the east pier as closed?".into();
        super::land_closed(s, id, Ok(Some((ask, closing))));
    }
}
