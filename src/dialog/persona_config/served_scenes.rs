//! Pictures of Code reading after the person picks another module under
//! Served by, over Agent Coordination's v1.12 `fresh` read, which
//! lists each candidate module's own tools. Code reading opened with
//! `fixture-conflict` picked: that module's one tool, `web`, listed on (it
//! clashes with Web search's `web`, as the read has it), and then
//! unchecked, as the recorded write sends it. And the same pick over the
//! read with Code reading's `candidate_tools` taken out, as an Agent
//! Coordination from before that member answers: the new module's tools
//! can't be read, so one line stands in their place. Nothing is read or sent.

use alfonso_core::panes::persona_config::Item;
use alfonso_core::wire::agent_configuration::{self as wire, Configuration};
use serde_json::Value;

use super::scenes::{opened, page_with};
use crate::state::App;

const SAMPLES: &str = include_str!("../../../fixtures/agent-configuration-v1.12/samples.json");

const READ: &str = "code.read/v1";

/// The v1.12 `fresh` read, as Prefrontal's route sends it, with
/// `candidate_tools` taken out of Code reading when `older`.
fn fresh(older: bool) -> Configuration {
    let samples: Value = serde_json::from_str(SAMPLES).expect("the pinned samples read");
    let mut reply = samples["fresh"]["reply"].clone();
    if older {
        let rows = reply["result"]["capabilities"]
            .as_array_mut()
            .expect("its capabilities");
        let row = rows
            .iter_mut()
            .find(|row| row["tag"] == READ)
            .expect("Code reading");
        row.as_object_mut()
            .expect("a capability row")
            .remove("candidate_tools");
    }
    wire::configuration(&serde_json::to_vec(&reply).unwrap()).expect("the pinned read decodes")
}

/// The page over `read` with Code reading opened and `fixture-conflict`
/// picked to serve it.
fn picked(s: &mut App, read: Configuration) {
    page_with(s, read, false);
    let opened = opened(s);
    opened.opened.insert(Item::capability(READ));
    let draft = opened.draft.as_mut().expect("the page holds a read");
    draft.pick_served_by(READ, "fixture-conflict");
}

/// Code reading served by `fixture-conflict`: its own tool, on.
pub(super) fn new_module(s: &mut App) {
    picked(s, fresh(false));
}

/// The same, with the new module's tool unchecked, as the recorded write
/// sends it.
pub(super) fn new_module_unchecked(s: &mut App) {
    picked(s, fresh(false));
    let draft = opened(s).draft.as_mut().expect("the page holds a read");
    draft.toggle_tool(READ, "web");
}

/// Code reading served by `fixture-conflict`, whose tools an older read
/// doesn't give.
pub(super) fn unread(s: &mut App) {
    picked(s, fresh(true));
}
