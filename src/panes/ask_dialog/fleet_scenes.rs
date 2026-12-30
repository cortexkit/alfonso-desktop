//! Pictures of a fleet card on this computer's own list, at the smallest
//! window. Each is drawn from a recording Approvals served; the long-names
//! picture lengthens the served computer's name, the worker's title and the
//! Fonso's name in the scene only. Drawn with no window, a scene reads and
//! sends nothing: the vault's home is never read, so no Allow can pass its
//! checks and each card shows its facts and its one Decline.

use alfonso_core::wire::consent::{self, Update};
use serde_json::{Value, json};
use subc_client_rs::ConnectionState;

use super::open;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("fleet-local-study", |s| show(s, Picture::Study)),
    ("fleet-local-worker", |s| show(s, Picture::Worker)),
    ("fleet-local-long", |s| show(s, Picture::Long)),
    ("fleet-local-null-agent", |s| show(s, Picture::NoFonso)),
    ("fleet-local-sudo", |s| show(s, Picture::Sudo)),
    ("fleet-local-login", |s| show(s, Picture::Login)),
    ("fleet-local-login-list", |s| {
        // The same request in the title bar's list.
        s.data.fleet.agents.insert(FONSO.into(), fonso("Cedar"));
        let card = consent::card(&record(Picture::Login)).expect("a served fleet card");
        s.model.now = card.created_at + 60_000;
        crate::approvals_panel::scenes::only(s, vec![card]);
    }),
];

#[derive(Clone, Copy)]
enum Picture {
    /// The served v4 card from the Study computer, for Cedar.
    Study,
    /// The vault's card for a worker of Cedar's.
    Worker,
    /// The worker's card with long computer, Fonso and worker names.
    Long,
    /// The vault's own request, naming no Fonso.
    NoFonso,
    /// The served local-v2 card for the sudo password.
    Sudo,
    /// The served card for a saved login.
    Login,
}

/// The Fonso the served cards name.
const FONSO: &str = "agent-A";

fn record(picture: Picture) -> Value {
    let raw = match picture {
        Picture::Study => include_str!(
            "../../../fixtures/secret-use-fleet-statements-v1.9/local-desktop-v4-get.json"
        ),
        Picture::Worker | Picture::Long => {
            include_str!("../../../fixtures/secret-use-fleet-statements-v1.9/vault-worker-get.json")
        }
        Picture::NoFonso => {
            include_str!(
                "../../../fixtures/secret-use-fleet-statements-v1.9/null-agent-v4-get.json"
            )
        }
        Picture::Login => include_str!(
            "../../../fixtures/secret-use-fleet-statements-v1.9/v4-flat-login-get.json"
        ),
        Picture::Sudo => include_str!(
            "../../../fixtures/secret-use-fleet-statements-v1.9/local-desktop-local-v2-get.json"
        ),
    };
    let frame: Value = serde_json::from_str(raw).expect("a served recording");
    frame["reply"]["result"].clone()
}

/// The Fonso as the fleet lists it, named `name`.
pub(super) fn fonso(name: &str) -> cortexkit_agent_identity::FleetAgentIdentity {
    serde_json::from_value(json!({
        "agentId": FONSO, "displayName": name, "tag": "CDR", "labels": [], "role": "head",
        "workspace": {"id": "wk-orchard", "name": "Orchard"},
        "project": {"id": "pj-release", "name": "release-notes",
                    "canonicalRoot": "/Users/ada/release-notes"},
    }))
    .expect("the Fonso's identity")
}

fn show(s: &mut App, picture: Picture) {
    if !s.sample() {
        return;
    }
    s.windows.scene_mut().gate.look_only();
    let mut record = record(picture);
    let mut name = "Cedar";
    if matches!(picture, Picture::Long) {
        record["secretUse"]["computer"]["name"] =
            json!("The long-named studio computer in the north wing of the orchard house");
        record["subject"]["workerTitle"] = json!(
            "Review the release notes for every package in the orchard and garden directories"
        );
        name = "Cedarwood-and-Juniper-Archive-Assistant";
        record["subject"]["label"] = json!(name);
    }
    s.data.fleet.agents.insert(FONSO.into(), fonso(name));
    // The card's watch serves it over this computer's connection; a scene
    // has none to read or send over.
    crate::source::connection::connection_changed(
        &mut s.data,
        ConnectionState::Restored { epoch: 1 },
    );
    let card = consent::card(&record).expect("a served fleet card");
    s.model.now = card.created_at + 60_000;
    let id = card.id.clone();
    s.data
        .approvals
        .apply_served(None, Some(1), Update::All(vec![card]));
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    assert!(open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id
    ));
}
