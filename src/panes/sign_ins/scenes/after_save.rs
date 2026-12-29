//! Pictures of what the app asks after it saved a key, over the place the
//! key was saved from: whether Fonsos may use a key with a price per use by
//! themselves, and how a key is paid that the vault knows nothing about.
//! And the line that keeps the first question under the key's row. The rows
//! are made up for the pictures, and the windows only look.

use alfonso_core::wire::connectors::cost::Unit;
use serde_json::{Value, json};

use super::cost::{Limits, hold_limits, synced};
use super::{Preview, State, TITLE, connector, inventory};
use crate::dialog::paid_choice::scenes::{self as question, KEY, Keys};
use crate::panes::sign_ins::cost_edit::{self, Pick};
use crate::source::routing_page::paid::Stage;
use crate::state::{App, SCENE};

/// A key of a company the vault's catalog has no price of.
const NANOGPT: &str = "apikey:nanogpt";

pub(crate) const SCENES: &[crate::Scene] = &[
    ("paid-key", |s| asked(s, Keys::One, Stage::Asked)),
    ("paid-key-another", |s| {
        asked(s, Keys::Another, Stage::Asked)
    }),
    ("paid-key-saving", |s| {
        asked(s, Keys::One, Stage::Saving(true));
    }),
    ("paid-key-lost", |s| asked(s, Keys::One, Stage::Lost)),
    ("paid-key-allowed", |s| {
        place(s, vec![openai()]);
        question::last_page(s);
    }),
    ("paid-key-row", |s| {
        place(s, vec![openai(), exa()]);
        question::hold(s, Keys::One);
    }),
    ("key-paid-how", |s| how(s, false, false)),
    ("key-paid-how-picked", |s| how(s, true, false)),
    ("key-paid-how-shared", |s| how(s, false, true)),
];

fn openai() -> Value {
    let mut row = connector(KEY, "OpenAI", "ai_models", "ok", Some("openai"), true);
    row["groups"] = json!(["llm-provider"]);
    row["label"] = json!("Personal");
    row
}

fn exa() -> Value {
    let mut row = connector("apikey:exa", "Exa", "search", "ok", None, true);
    row["groups"] = json!(["web-search"]);
    row
}

fn asked(s: &mut App, keys: Keys, stage: Stage) {
    place(s, vec![openai()]);
    question::dialog(s, keys, stage);
}

/// Sign-ins & keys over a vault with `rows`.
fn place(s: &mut App, rows: Vec<Value>) {
    s.windows.scene_mut().gate.look_only();
    let place = s
        .views()
        .iter()
        .find(|view| view.template_name() == TITLE)
        .expect("Sign-ins & keys is a place")
        .id
        .clone();
    s.show_view(&place);
    *s.panes.sign_ins = State {
        vault: inventory(rows, false),
        preview: Some(Preview::Rest),
        ..State::default()
    };
    let state = &mut *s.panes.sign_ins;
    state.cost.accept_scene_list(&state.vault);
}

/// How a key is paid, right after it was saved, on this computer alone or
/// `shared` with the person's others.
fn how(s: &mut App, picked: bool, shared: bool) {
    let mut row = connector(NANOGPT, "NanoGPT", "ai_models", "ok", None, true);
    row["groups"] = json!(["llm-provider"]);
    row["incarnation"] = json!("00000000000000000000000000000001");
    if shared {
        row["sync"] = synced();
    }
    place(s, vec![row]);
    hold_limits(s, Limits::NotUsed);
    let window = s.windows.id_of(SCENE);
    cost_edit::ask(s, window, NANOGPT, "NanoGPT".into());
    if picked {
        cost_edit::scene_edit(s, Pick::PayPerUse, false, "", Unit::Usd);
    }
}
