//! Pictures of a fleet card on a paired computer's list, at the smallest
//! window. Each is drawn from a recording Approvals served, shown as the paired
//! computer's list holds it: the card's `Computer` row names that computer as
//! this desktop knows it, or says "another computer" while no name is known,
//! and its `Issued by` row keeps the name the card itself serves. The
//! long-names picture lengthens both names and the Fonso's in the scene only.
//! Drawn with no window, a scene reads and sends nothing: the paired link
//! answers nothing, so no Allow can pass its checks and each card shows its
//! facts and its one Decline.
//!
//! `fleet-paired-study` beside `fleet-local-study` shows the two routes with
//! identical names: the same served card, named after the Study computer, on
//! this computer's list and on a paired computer that is itself called Study
//! computer.

use alfonso_core::wire::computers::{Candidate, Candidates};
use alfonso_core::wire::consent::{self, Update};
use serde_json::{Value, json};

use super::open;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("fleet-paired-study", |s| show(s, Picture::Study)),
    ("fleet-paired-unknown", |s| show(s, Picture::Unknown)),
    ("fleet-paired-long", |s| show(s, Picture::Long)),
    ("fleet-paired-sudo", |s| show(s, Picture::Sudo)),
    ("fleet-paired-sudo-unknown", |s| {
        show(s, Picture::SudoUnknown)
    }),
];

#[derive(Clone, Copy, PartialEq)]
enum Picture {
    /// The served v4 card, for Cedar, on a paired computer called Study
    /// computer.
    Study,
    /// The same card on a paired computer whose name isn't known yet.
    Unknown,
    /// The vault's card for a worker, with long computer, Fonso and worker
    /// names, on a paired computer with a long name.
    Long,
    /// The served local-v2 card for the sudo password, on the paired
    /// computer called Study computer.
    Sudo,
    /// The same, on a paired computer whose name isn't known yet.
    SudoUnknown,
}

/// The paired computer, by the fingerprint that serves its list.
const COMPUTER: &str = "11111111111111111111111111111111";

/// The Fonso the served cards name.
const FONSO: &str = "agent-A";

fn record(picture: Picture) -> Value {
    let raw = match picture {
        Picture::Study | Picture::Unknown => {
            include_str!("../../../fixtures/secret-use-fleet-statements-v1.9/v4-get.json")
        }
        Picture::Long => {
            include_str!("../../../fixtures/secret-use-fleet-statements-v1.9/vault-worker-get.json")
        }
        Picture::Sudo | Picture::SudoUnknown => {
            include_str!("../../../fixtures/secret-use-fleet-statements-v1.9/local-v2-get.json")
        }
    };
    let frame: Value = serde_json::from_str(raw).expect("a served recording");
    frame["reply"]["result"].clone()
}

/// The Fonso as the fleet lists it, named `name`.
fn fonso(name: &str) -> cortexkit_agent_identity::FleetAgentIdentity {
    serde_json::from_value(json!({
        "agentId": FONSO, "displayName": name, "tag": "CDR", "labels": [], "role": "head",
        "workspace": {"id": "wk-orchard", "name": "Orchard"},
        "project": {"id": "pj-release", "name": "release-notes",
                    "canonicalRoot": "/Users/ada/release-notes"},
    }))
    .expect("the Fonso's identity")
}

/// The name this desktop knows the paired computer by, none while it
/// knows none.
fn paired_name(picture: Picture) -> Option<&'static str> {
    match picture {
        Picture::Study | Picture::Sudo => Some("Study computer"),
        Picture::Long => {
            Some("The long-named paired workstation in the east wing of the orchard house")
        }
        Picture::Unknown | Picture::SudoUnknown => None,
    }
}

fn show(s: &mut App, picture: Picture) {
    if !s.sample() {
        return;
    }
    s.windows.scene_mut().gate.look_only();
    let mut record = record(picture);
    let mut name = "Cedar";
    if picture == Picture::Long {
        record["secretUse"]["computer"]["name"] =
            json!("The long-named studio computer in the north wing of the orchard house");
        record["subject"]["workerTitle"] = json!(
            "Review the release notes for every package in the orchard and garden directories"
        );
        name = "Cedarwood-and-Juniper-Archive-Assistant";
        record["subject"]["label"] = json!(name);
    }
    s.data.fleet.agents.insert(FONSO.into(), fonso(name));
    // The paired computer's link answers nothing: a scene has no link to
    // read or send over.
    s.data.scene_paired(COMPUTER);
    if let Some(paired) = paired_name(picture) {
        s.data.computers.read = Some(Ok(Candidates {
            registry: "synced".into(),
            devices: vec![Candidate {
                fingerprint: COMPUTER.into(),
                name: paired.into(),
                platform: "macos".into(),
                state: "paired".into(),
                online: None,
                last_seen_ms: None,
            }],
            automatic_shares: None,
        }));
    }
    let card = consent::card(&record).expect("a served fleet card");
    s.model.now = card.created_at + 60_000;
    let id = card.id.clone();
    let binding = s
        .data
        .computer_bindings
        .get(COMPUTER)
        .map(|binding| binding.number);
    s.data
        .approvals
        .apply_served(Some(COMPUTER), binding, Update::All(vec![card]));
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    assert!(open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id
    ));
}
