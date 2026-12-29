//! Pictures of the Secrets page with sudo passwords of the person's other
//! computers, drawn from the vault's recorded `secret.list`, and of an own
//! password that works on another computer alone.

use alfonso_core::wire::computer_ids::{Ids, Row};
use serde_json::{Value, json};

use super::scenes::{Preview, show_listing};
use super::there;
use crate::state::App;

const SAMPLES: &str =
    include_str!("../../../../fixtures/secret-list-other-computers-v1-pretag/samples.json");
/// The recording's other computer, which the pictures call Mac Studio.
pub(super) const STUDIO: &str = "fed-computer:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// A computer that no paired one matches.
pub(super) const GONE: &str = "fed-computer:dddddddddddddddddddddddddddddddd";
const LONG: &str = "WithAnExtremelyLongUnbrokenNameToCheckThatEveryLineStillHasRoom";

/// The recorded list before the switch to fleet permissions or, with `fleet`,
/// after it.
pub(super) fn recorded(fleet: bool) -> Value {
    let samples: Value = serde_json::from_str(SAMPLES).expect("the recorded lists");
    let name = if fleet {
        "fleet_permissions"
    } else {
        "before_the_switch_to_fleet_permissions"
    };
    samples["replies"][name].clone()
}

/// The recorded list with the password named `name` on Mac Studio, and one on
/// a computer that was removed.
pub(super) fn two_computers(fleet: bool, name: &str) -> Value {
    let mut reply = recorded(fleet);
    let mut gone = reply["programs_elsewhere"][0].clone();
    gone["computer"] = json!(GONE);
    reply["programs_elsewhere"][0]["secrets"][0]["name"] = json!(name);
    reply["programs_elsewhere"]
        .as_array_mut()
        .expect("the recorded computers")
        .push(gone);
    reply
}

/// Connected Devices knows Mac Studio, under `name`, as the one paired
/// computer.
pub(super) fn paired(s: &mut App, name: &str) {
    let id = STUDIO.trim_start_matches("fed-computer:");
    s.data.computers.ids = Some(Ids {
        here: None,
        paired: vec![Row {
            machine: "a paired machine".into(),
            fingerprint: id.into(),
            name: Some(name.into()),
        }],
    });
}

/// The list of a computer that has secrets of its own beside `reply`'s sudo.
fn with_own(mut reply: Value) -> Value {
    let own = reply["secrets"].as_array_mut().expect("the own secrets");
    let row = |name: &str, more: Value| {
        let mut row = json!({"name": name, "state": "active", "grants": [], "flow_grants": [],
            "incarnation": "0123456789abcdef0123456789abcdef"});
        for (member, value) in more.as_object().expect("members") {
            row[member] = value.clone();
        }
        row
    };
    own.push(row(
        "github",
        json!({"kind": "agent_api_key", "host": "api.github.com", "location": "authorization_bearer"}),
    ));
    own.push(row(
        "docs-login",
        json!({"kind": "site_login", "origin": "https://docs.example.com"}),
    ));
    reply
}

/// Own secrets, Mac Studio's password, opened with `opened`, and the one of a
/// computer that was removed.
pub(super) fn list(s: &mut App, opened: bool) {
    paired(s, "Mac Studio");
    let opened = opened.then(|| there::id(STUDIO, "sudo"));
    let reply = with_own(two_computers(false, "sudo"));
    show_listing(s, Preview::Rest, &reply, opened.as_deref());
}

/// Long words everywhere a name goes.
pub(super) fn long(s: &mut App) {
    paired(s, &format!("Studio{LONG}"));
    let name = format!("sudo{LONG}");
    let mut reply = two_computers(false, &name);
    let user = format!("root{LONG}");
    reply["programs_elsewhere"][0]["secrets"][0]["targets"] = json!([{"user": user}]);
    let opened = there::id(STUDIO, &name);
    show_listing(s, Preview::Rest, &reply, Some(&opened));
}

/// The pane narrow enough for its rows to stack.
pub(super) fn narrow(s: &mut App) {
    paired(s, "Mac Studio");
    let reply = two_computers(true, "sudo");
    let opened = there::id(STUDIO, "sudo");
    show_listing(s, Preview::FleetNarrow, &reply, Some(&opened));
}

/// This computer's vault came from another one, with a password that was kept
/// on that computer alone.
pub(super) fn restored(s: &mut App) {
    let mut reply = recorded(false);
    reply
        .as_object_mut()
        .expect("the recorded list")
        .remove("programs_elsewhere");
    let row = &mut reply["secrets"][0];
    row.as_object_mut()
        .expect("the recorded secret")
        .remove("sync");
    row["state"] = json!("corrupt");
    row["unusable_reason"] = json!("other_computer");
    row["this_computer_only"] = json!(true);
    show_listing(s, Preview::Rest, &with_own(reply), Some("sudo"));
}
