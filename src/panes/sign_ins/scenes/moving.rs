//! Pictures of letting another computer keep a sign-in: the line of an open
//! row with "Move…", the dialog with one computer and with three, the move
//! under way, on its way, made and refused. The way the row says it is on its
//! way, and the vault's refusals, are its recorded ones; the computers are
//! made up. No scene installs a route, and the window only looks.

use alfonso_core::sign_ins::uses::{self, Listing};
use alfonso_core::wire::computers::{Device, DeviceEvent, Inventory};
use serde_json::{Value, json};

use super::{Preview, inventory};
use crate::panes::sign_ins::move_dialog;
use crate::state::App;

/// The sign-in the pictures move.
const CLAUDE: &str = "claude";
/// The computer the recorded move goes to, by its pairing's fingerprint.
const STUDIO: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const LAPTOP: &str = "cccccccccccccccccccccccccccccccc";
const WORKSHOP: &str = "dddddddddddddddddddddddddddddddd";
const LONG: &str = "The Windows computer in the workshop upstairs, beside the sewing machine";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    /// On its way, with every row closed.
    Closed,
    /// Open, with "Move…".
    Opened,
    /// The dialog with one computer to choose from.
    One,
    /// The dialog with three: one of them is off, and one has a long name.
    Three,
    /// The dialog while the vault makes the move.
    Moving,
    /// Open and on its way, with "Stop".
    OnItsWay,
    /// The same, to the computer with the long name.
    OnItsWayLong,
    Moved,
    /// Kept on another computer for a while already.
    Elsewhere,
    /// Refused, because the other computer's vault can't take it yet.
    OldVault,
    /// Refused, because the other computer isn't on.
    Away,
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("move-sign-in-closed", |s| show(s, Look::Closed)),
    ("move-sign-in-opened", |s| show(s, Look::Opened)),
    ("move-sign-in-one", |s| show(s, Look::One)),
    ("move-sign-in-three", |s| show(s, Look::Three)),
    ("move-sign-in-moving", |s| show(s, Look::Moving)),
    ("move-sign-in-on-its-way", |s| show(s, Look::OnItsWay)),
    ("move-sign-in-on-its-way-long", |s| {
        show(s, Look::OnItsWayLong)
    }),
    ("move-sign-in-moved", |s| show(s, Look::Moved)),
    ("move-sign-in-elsewhere", |s| show(s, Look::Elsewhere)),
    ("move-sign-in-old-vault", |s| show(s, Look::OldVault)),
    ("move-sign-in-away", |s| show(s, Look::Away)),
];

fn samples() -> Value {
    serde_json::from_slice(include_bytes!(
        "../../../../fixtures/login-move-v1-pretag/vectors.json"
    ))
    .expect("the recorded samples read")
}

/// The vault's recorded answer in the case `name`.
fn answer(name: &str) -> Vec<u8> {
    let samples = samples();
    let cases = samples["operator_op"].as_array().expect("the cases");
    let case = cases.iter().find(|case| case["name"] == name);
    serde_json::to_vec(&case.expect("a recorded case")["reply"]).expect("a reply encodes")
}

fn device(fingerprint: &str, name: &str, system: &str, tunnel: &str) -> Device {
    Device {
        fingerprint: fingerprint.into(),
        name: Some(name.into()),
        platform: Some(system.into()),
        class: "computer".into(),
        trust: Some("verified".into()),
        tunnel: tunnel.into(),
        ..Device::default()
    }
}

fn computers(look: Look) -> Vec<Device> {
    let mut devices = vec![device(STUDIO, "Mac Studio", "macos", "established")];
    if matches!(look, Look::Three | Look::OnItsWayLong) {
        devices.push(device(LAPTOP, "Laptop", "linux", "closed:not_running"));
        devices.push(device(WORKSHOP, LONG, "windows", "dormant"));
    }
    devices
}

fn show(s: &mut App, look: Look) {
    super::show(s, Preview::Rest);
    s.data
        .apply_computer_devices(DeviceEvent::Snapshot(Inventory {
            name: Some("Desk".into()),
            devices: computers(look),
            ..Inventory::default()
        }));
    let mut rows = super::rows(Preview::Rest, 0);
    let claude = &mut rows[0];
    match look {
        Look::Closed | Look::OnItsWay => {
            claude["moving"] = samples()["connectors_list_row"]["moving"].clone();
        }
        Look::OnItsWayLong => {
            claude["moving"] = json!({"to": format!("fed-computer:{WORKSHOP}"), "since_ms": 1});
        }
        Look::Moved | Look::Elsewhere => {
            claude["home_computer"] = json!(format!("fed-computer:{STUDIO}"));
            claude["setup"] = json!([{"step": "home", "state": "done"}]);
        }
        _ => {}
    }
    let mut vault = inventory(rows, false);
    if look != Look::Closed {
        assert!(vault.open_row(CLAUDE));
    }
    let to = format!("fed-computer:{STUDIO}");
    match look {
        Look::Moving => vault.picture_move_sent(CLAUDE, &to),
        Look::Moved => vault.picture_moved(CLAUDE),
        Look::OldVault => {
            assert!(vault.picture_move_answer(CLAUDE, &to, &answer("older_vault")));
        }
        Look::Away => {
            assert!(vault.picture_move_answer(CLAUDE, &to, &answer("computer_away")));
        }
        _ => {}
    }
    let state = &mut *s.panes.sign_ins;
    state.vault = vault;
    state.pictures_move = true;
    if matches!(
        look,
        Look::One | Look::Three | Look::Moving | Look::OldVault | Look::Away
    ) {
        let rows = state.vault.rows().expect("the scene has a list");
        let claude = rows.iter().find(|row| row.id == CLAUDE);
        let section = uses::sections(claude.expect("the scene lists it"))[0];
        move_dialog::open_in_scene(s, &Listing::new(section, CLAUDE));
    }
}
