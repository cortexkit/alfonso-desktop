//! Pictures of the page a sign-in made again shows when the person used
//! another account than the saved one, asked by the vault's recorded
//! failure. The sign-in runs in core through a gate of its own; every
//! request it builds is dropped.

use alfonso_core::gate::{Gate, Press};
use alfonso_core::sign_ins::rows::RowAction;
use alfonso_core::sign_ins::state::{Effect, Input, State as Vault};
use serde_json::{Value, json};

use super::{Preview, inventory, rows, show as show_place};
use crate::state::App;

const SAMPLES: &str = include_str!("../../../../fixtures/login-account-change-v1/cases.json");

/// An address as long as a mailbox and a company's own domain may make it.
const LONG: &str = "anna.example.for.every.shared.delegated.and.archived.mailbox@accounting-and-payroll.workspace-of-the-whole-company.example";

/// The vault's recorded answers to a sign-in made with another account: the
/// reply to its start, and the events that follow it.
pub(in crate::panes::sign_ins) fn recorded() -> (Value, Vec<Value>) {
    let samples: Value = serde_json::from_str(SAMPLES).expect("the pinned samples read");
    let wire = &samples["other_account"]["wire"];
    let events = wire["watch"]
        .as_array()
        .expect("the watch has frames")
        .iter()
        .filter(|frame| frame["frame"] == "StreamData")
        .map(|frame| frame["body"].clone())
        .collect();
    (wire["start"]["body"].clone(), events)
}

/// Runs the sign-in `start` begins in `vault` to the page's question.
pub(in crate::panes::sign_ins) fn ask(
    vault: &mut Vault,
    start: impl FnOnce(&mut Vault, Input<'_>) -> Option<Effect>,
) {
    let began = std::time::Instant::now();
    let mut gate = Gate::default();
    gate.set_active(0, true, began);
    let effect = start(
        vault,
        Input {
            gate: &mut gate,
            press: Press::Direct,
            now: began + std::time::Duration::from_secs(5),
        },
    );
    let Some(Effect::Write { id, .. }) = effect else {
        panic!("the sample sign-in starts");
    };
    let bytes = |value: &Value| serde_json::to_vec(value).expect("a reply encodes");
    let (reply, events) = recorded();
    let watch = vault
        .start_reply(id, Ok(&bytes(&reply)))
        .into_iter()
        .find_map(|effect| match effect {
            Effect::WatchSession(watch) => Some(watch),
            _ => None,
        })
        .expect("the sample sign-in is watched");
    for event in &events {
        vault.session_reply(&watch, Ok(&bytes(event)));
    }
    assert!(
        vault
            .panel()
            .is_some_and(|p| p.account_question().is_some())
    );
}

/// The page under ChatGPT's row, whose saved sign-in is `identity`'s.
fn show(s: &mut App, identity: Option<&str>) {
    show_place(s, Preview::Rest);
    let mut sample = rows(Preview::Rest, 0);
    let row = sample
        .iter_mut()
        .find(|row| row["id"] == "chatgpt")
        .expect("ChatGPT is listed");
    row["identity"] = json!(identity);
    let vault = &mut s.panes.sign_ins.vault;
    *vault = inventory(sample, false);
    let key = vault.row_key("chatgpt").expect("ChatGPT is listed");
    ask(vault, |vault, input| {
        vault.start_row(&key, RowAction::SignInAgain, input)
    });
}

pub(super) fn short(s: &mut App) {
    show(s, Some("anna@example.com"));
}

pub(super) fn long(s: &mut App) {
    show(s, Some(LONG));
}

pub(super) fn unnamed(s: &mut App) {
    show(s, None);
}
