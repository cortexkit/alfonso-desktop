//! The pinned recordings of permissions shared across computers
//! (`fixtures/permissions-fleet-v1.7`), and rows built from them, for the
//! tests of this pane's rules. Recordings are read as served; a test that
//! needs another case changes a copy, never the recording.

use serde_json::{Value, json};

use crate::wire::permissions::{self, Grant, Inventory, InventoryRead, Permissions};

/// The reply as served, without the request and route in its recording.
pub(super) fn reply(name: &str) -> Value {
    permissions::recorded::recording(name)["reply"].clone()
}

/// The one row of a recording, to build other rows from.
pub(super) fn row(name: &str) -> Value {
    reply(name)["modules"][0]["grants"][0].clone()
}

/// A whole reply listing `rows` under `plexus`, with `version`.
pub(super) fn listing(rows: Vec<Value>, version: &str) -> Value {
    json!({
        "modules": [{"module": "plexus", "status": "ok", "grants": rows}],
        "version": version,
    })
}

/// The inventory a whole reply reads as.
pub(super) fn whole(reply: &Value) -> Inventory {
    match permissions::inventory(reply).unwrap() {
        (InventoryRead::Full(inventory), _) => inventory,
        (other, _) => panic!("not a whole inventory: {other:?}"),
    }
}

/// The list held after reading `reply`.
pub(super) fn held(reply: &Value) -> Permissions {
    let mut held = Permissions::default();
    held.begin_read();
    held.apply_read(permissions::inventory(reply));
    held
}

/// The first row `held` lists.
pub(super) fn first(held: &Permissions) -> Grant {
    held.inventory.as_ref().unwrap().grants[0].clone()
}

/// A shared row like the recorded one, under another approved grant and
/// provider id: a neighbour no removal of the recorded row may touch.
pub(super) fn neighbour() -> Value {
    let mut row = row("applied");
    row["id"] = "neighbour-row".into();
    row["fleet"]["grant_id"] = "000000000000000000000000000000ff".into();
    row
}

/// The machine id the recordings give the computer whose id ends in
/// `last`.
pub(super) fn machine(last: &str) -> String {
    format!("{:0>32}", last)
}
