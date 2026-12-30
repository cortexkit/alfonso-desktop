//! Read-only pictures of the statements and routes served for a listed program.

use alfonso_core::wire::computers::{Candidate, Candidates};
use alfonso_core::wire::consent::{self, Update};
use serde_json::{Value, json};
use subc_client_rs::ConnectionState;

use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("program-input-resolved", |s| {
        show(s, "fleet-resolved", false)
    }),
    ("program-input-no-arguments", |s| {
        show(s, "fleet-without-arguments", false)
    }),
    ("program-input-windows", |s| show(s, "home-windows", false)),
    ("program-input-paired", |s| show(s, "fleet-resolved", true)),
];

pub(crate) fn routes() -> Value {
    serde_json::from_str(include_str!(
        "../../../fixtures/secret-program-input-v1/routes.json"
    ))
    .expect("the recorded routes")
}

pub(super) fn record(case: &str, paired: bool) -> Value {
    let vectors: Vec<Value> = serde_json::from_str(include_str!(
        "../../../fixtures/secret-program-input-v1/statements.json"
    ))
    .expect("the recorded statements");
    let route = if paired {
        "paired-desktop"
    } else {
        "local-desktop"
    };
    let mut record = routes()[route]["get"]["reply"]["result"].clone();
    let vector = vectors
        .iter()
        .find(|vector| vector["case"] == case)
        .expect("a recorded case");
    let statement = &vector["statement"];
    record["secretUse"]["items"][0] = json!({
        "request_id": statement["request_id"],
        "statement_b64url": vector["b64url"],
    });
    record["expiresAtMs"] = statement["request_expires_at_ms"].clone();
    if statement["v"] == "ck-secret-local-use-statement/v1" {
        record["secretUse"]
            .as_object_mut()
            .unwrap()
            .remove("computer");
    }
    record
}

fn show(s: &mut App, case: &str, paired: bool) {
    if !s.sample() {
        return;
    }
    s.windows.scene_mut().gate.look_only();
    s.pick_theme(alfonso_core::appearance::Theme::Light);
    s.data
        .fleet
        .agents
        .insert("agent-A".into(), super::fleet_scenes::fonso("Cedar"));
    *s.data.this_computer = Some(if paired { "Desk" } else { "Studio" }.into());
    const COMPUTER: &str = "11111111111111111111111111111111";
    if paired {
        s.data.scene_paired(COMPUTER);
        s.data.computers.read = Some(Ok(Candidates {
            registry: "synced".into(),
            devices: vec![Candidate {
                fingerprint: COMPUTER.into(),
                name: "Studio".into(),
                platform: "macos".into(),
                state: "paired".into(),
                online: None,
                last_seen_ms: None,
            }],
            automatic_shares: None,
        }));
    } else {
        crate::source::connection::connection_changed(
            &mut s.data,
            ConnectionState::Restored { epoch: 1 },
        );
    }
    let card = consent::card(&record(case, paired)).expect("the served approval card");
    s.pin_sample_time(card.created_at + 60_000);
    let id = card.id.clone();
    let binding = if paired {
        s.data
            .computer_bindings
            .get(COMPUTER)
            .map(|bound| bound.number)
    } else {
        Some(1)
    };
    s.data
        .approvals
        .apply_served(paired.then_some(COMPUTER), binding, Update::All(vec![card]));
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    assert!(super::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id
    ));
}
