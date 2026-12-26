//! Board waits that say where their chain ends, drawn on the sample fleet:
//! the first Alfonso's board with chains ending at the person's answer, at
//! another Alfonso and at a question parked for later, and Prefrontal's own
//! sample waits (`board-wait-root-v1`) as a lane of it.
//! Both show the Focus page, so the Asks pane beside the board shows a
//! question parked for later too.

use alfonso_core::model::{KeptForLater, WaitEnd, WaitRoot};
use serde_json::Value;

use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("stuck-waits-focus", focus),
    ("stuck-waits-samples", samples),
];

/// The sample question the person keeps for later in these scenes, with
/// their note, and the items on the first Alfonso's board that wait at the
/// end of a chain.
const KEPT: &str = "ask_console";
const KEPT_NOTE: &str = "waits on the card payment fees";
const ENDS_IN_ANSWER: &str = "Take an order on every device, not only open the page";
const ENDS_AT_ALFONSO: &str = "Print order slips in the kitchen";
const WAITS_ON_KEPT: &str = "Card payment in advance for birthday cakes";
/// The question and the Alfonso those chains end at.
const ANSWER: &str = "ask_push";
const END_ALFONSO: &str = "Theodore";

const HOUR: i64 = 3_600_000;

/// The Alfonso whose board the Focus page shows first.
fn first_agent(s: &App) -> Option<String> {
    crate::rail::order(&s.model, None)
        .first()
        .map(|agent| agent.id.clone())
}

/// The person kept one of the sample's questions for later, with a note.
fn keep_one(s: &mut App) {
    if let Some(ask) = s.model.asks.iter_mut().find(|ask| ask.id == KEPT) {
        ask.kept = Some(KeptForLater {
            note: Some(KEPT_NOTE.into()),
            at: None,
        });
    }
}

/// The sample's board with one wait ending at the person's answer, one at
/// another Alfonso, and one on the question the person parked for later.
fn focus(s: &mut App) {
    if !s.sample() {
        return;
    }
    let Some(agent) = first_agent(s) else {
        return;
    };
    let now = s.model.now;
    let asked = s
        .model
        .asks
        .iter()
        .find(|ask| ask.id == ANSWER)
        .map(|ask| ask.at);
    let items = s
        .model
        .boards
        .get_mut(&agent)
        .into_iter()
        .flat_map(|lanes| lanes.iter_mut())
        .flat_map(|lane| &mut lane.items);
    for item in items {
        let text = item.text.clone();
        let Some(wait) = &mut item.wait else {
            continue;
        };
        match text.as_str() {
            ENDS_IN_ANSWER => {
                wait.root = Some(WaitRoot {
                    end: WaitEnd::Ask {
                        id: ANSWER.into(),
                        asker: Some(agent.clone()),
                        kept: false,
                    },
                    at: asked,
                });
            }
            ENDS_AT_ALFONSO => {
                wait.root = Some(WaitRoot {
                    end: WaitEnd::Peer {
                        agent: END_ALFONSO.into(),
                    },
                    at: Some(now - 3 * HOUR),
                });
            }
            WAITS_ON_KEPT => wait.reference = Some(format!("ask:{KEPT}")),
            _ => {}
        }
    }
    keep_one(s);
    s.model.mark_kept_waits();
}

/// Prefrontal's sample board, whose five waits are, in order: a chain that
/// ends at the person's answer, one that ends at an Alfonso, a removed
/// target, a target Prefrontal doesn't know, and a direct wait on something
/// outside. Its Alfonsos and its question are the sample fleet's, so they
/// have names, and its times are moved so its waits began a little over two
/// hours ago: the removed target, gone 25 ms after its wait began, reads as
/// two hours ago too.
pub(super) fn samples(s: &mut App) {
    if !s.sample() {
        return;
    }
    let Some(agent) = first_agent(s) else {
        return;
    };
    let mut text = include_str!("../../../fixtures/board-wait-root-v1/state.json").to_owned();
    for (from, to) in [
        ("ag_root_bridge", "Milo"),
        ("ag_root_leaf", END_ALFONSO),
        ("ask_board_root_sample", ANSWER),
    ] {
        text = text.replace(from, to);
    }
    let Ok(mut board) = serde_json::from_str::<Value>(&text) else {
        return;
    };
    // The sample's waits began at this time.
    const BEGAN: i64 = 1_700_000_000_000;
    shift_times(&mut board, s.model.now - 2 * HOUR - 60_000 - BEGAN);
    let body = serde_json::to_vec(&serde_json::json!({ "result": board })).unwrap_or_default();
    let Ok(alfonso_core::wire::board::Board::Ready { lanes, .. }) =
        alfonso_core::wire::board::board(&body)
    else {
        return;
    };
    let held = s.model.boards.entry(agent).or_default();
    for (at, lane) in lanes.into_iter().enumerate() {
        held.insert(at, lane);
    }
    s.model.mark_kept_waits();
}

/// Moves every time in `value`, each a number under a name ending in `_ms`,
/// by `by` milliseconds.
fn shift_times(value: &mut Value, by: i64) {
    match value {
        Value::Object(fields) => {
            for (name, field) in fields {
                match field.as_i64() {
                    Some(ms) if name.ends_with("_ms") => *field = Value::from(ms + by),
                    _ => shift_times(field, by),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| shift_times(item, by)),
        _ => {}
    }
}
