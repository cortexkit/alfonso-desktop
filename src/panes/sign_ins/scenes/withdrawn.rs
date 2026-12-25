//! Pictures of Sign-ins & keys after Model Catalog has withdrawn its list of
//! AI models and prices, read from the catalog's recorded refusal. No scene
//! installs a route, and the window only looks.

use alfonso_core::sign_ins::state::{ReadKind, State as Vault};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{Preview, providers, read, reply, rows, show};
use crate::state::App;

/// The refusal Model Catalog gives every read while its list is withdrawn.
pub(in crate::panes::sign_ins) fn refusal() -> CallError {
    CallError::Module(
        serde_json::from_str(include_str!(
            "../../../../fixtures/fusiform-plan-prices-trust-v1/withdrawn.json"
        ))
        .expect("the recorded refusal"),
    )
}

/// The connection comes back to a vault that lists `rows`, and Model Catalog
/// refuses the reads that follow.
pub(super) fn withdraw(vault: &mut Vault, rows: Vec<Value>) {
    let mut asked = Vec::new();
    for read in vault.reconnect().iter().filter_map(read) {
        let list = read.kind == ReadKind::List;
        let body = if list {
            json!({"result":{"rows":rows}})
        } else {
            json!({"result":{"providers":providers()}})
        };
        asked.extend(reply(vault, read, body));
    }
    for read in asked.iter().filter_map(read) {
        vault.read_reply(read, Err(&refusal()));
    }
    assert!(vault.model_list_withdrawn());
}

/// Claude's plan panel, opened while the list is withdrawn.
pub(super) fn plan(s: &mut App) {
    show(s, Preview::Plan);
    let vault = &mut s.panes.sign_ins.vault;
    withdraw(vault, rows(Preview::Plan, 0));
    let key = vault.row_key("claude").expect("Claude is listed");
    assert!(vault.open_plan_picker(&key));
}
