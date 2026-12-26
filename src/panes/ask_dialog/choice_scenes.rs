//! Pictures of a Fonso's own request for a secret whose permissions count on
//! all of the person's computers, which the vault files as a permission card
//! that offers a choice of records. `choice-today` is the same request filed
//! as a secret-use card, as a worker's is, so the two can be laid side by
//! side: only "Issued by" and the longer durations may differ.
//!
//! What the app would know by asking the vault here and by checking its
//! approval key stands in, so that Allow is drawn. A scene has no connection
//! and its window's gate only looks, so nothing drawn here can be answered.

use alfonso_core::wire::computers::{Candidate, Candidates};
use alfonso_core::wire::consent::{self, Update};
use alfonso_core::wire::vault_approval::Duration;
use alfonso_core::wire::vault_cards::home;
use serde_json::{Value, json};
use subc_client_rs::ConnectionState;

use super::{Dialog, open};
use crate::source::approval_key::grant::{Drawn, Status};
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("choice-today", |s| show(s, Picture::Today)),
    ("choice-once", |s| show(s, Picture::Picked(Duration::Once))),
    ("choice-hour", |s| show(s, Picture::Picked(Duration::Hour))),
    ("choice-day", |s| {
        show(s, Picture::Picked(Duration::Session))
    }),
    ("choice-lasting", |s| {
        show(s, Picture::Picked(Duration::Permanent))
    }),
    ("choice-workers", |s| show(s, Picture::Workers)),
    ("choice-paired", |s| show(s, Picture::Paired)),
    ("choice-unreadable", |s| show(s, Picture::Unreadable)),
];

#[derive(Clone, Copy, PartialEq)]
enum Picture {
    Today,
    Picked(Duration),
    /// "Until you revoke it", for the Fonso's workers, too.
    Workers,
    /// For an hour, on a paired computer's list.
    Paired,
    Unreadable,
}

/// The computer the recorded card holds on, which filed it.
const COMPUTER: &str = "10000000000000000000000000000000";
const FONSO: &str = "agent-A";
/// The connection the card came over.
const EPOCH: u64 = 1;

fn record(picture: Picture) -> Value {
    let suite: Value = serde_json::from_str(include_str!(
        "../../../fixtures/grant-card-alternatives-v1.1/cases.json"
    ))
    .expect("the served recordings");
    let mut card = suite["served"]["get"]["reply"]["result"].clone();
    if picture == Picture::Unreadable {
        card["options"][0]["id"] = json!("week");
    }
    if picture != Picture::Today {
        return card;
    }
    let served: Value = serde_json::from_str(include_str!(
        "../../../fixtures/secret-use-fleet-statements-v1.9/local-desktop-v4-get.json"
    ))
    .expect("a served recording");
    let mut today = served["reply"]["result"].clone();
    for member in ["createdAtMs", "expiresAtMs"] {
        today[member] = card[member].clone();
    }
    today["secretUse"]["items"] = json!([{
        "request_id": "01HF7YAT000000000000000001",
        "statement_b64url": card["grant"]["local_statement_b64url"],
    }]);
    today["secretUse"]["computer"]["member_id"] = json!(format!("fed-computer:{COMPUTER}"));
    today["secretUse"]["computer"]["machine_id"] = json!(COMPUTER);
    today["secretUse"]["computer"]["short_id"] = json!(COMPUTER[..8]);
    today
}

/// The Fonso as the fleet lists it.
fn fonso() -> cortexkit_agent_identity::FleetAgentIdentity {
    serde_json::from_value(json!({
        "agentId": FONSO, "displayName": "Cedar", "tag": "CDR", "labels": [], "role": "head",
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
    s.data.fleet.agents.insert(FONSO.into(), fonso());
    crate::source::connection::connection_changed(
        &mut s.data,
        ConnectionState::Restored { epoch: EPOCH },
    );
    s.data
        .approval_keys
        .shared_description(Some((EPOCH, COMPUTER.to_owned())));
    let bytes = serde_json::to_vec(&record(picture)).expect("a served card");
    let card = consent::card_from_bytes(&bytes).expect("a served card");
    // A minute after it was filed.
    s.model.now = 1_800_000_060_000;
    let id = card.id.clone();
    let update = Update::All(vec![card]);
    if picture == Picture::Paired {
        s.data.scene_paired(COMPUTER);
        s.data.computers.read = Some(Ok(Candidates {
            registry: "synced".into(),
            devices: vec![Candidate {
                fingerprint: COMPUTER.into(),
                name: "Study computer".into(),
                platform: "macos".into(),
                state: "paired".into(),
                online: None,
                last_seen_ms: None,
            }],
            automatic_shares: None,
        }));
        let binding = s.data.computer_bindings.get(COMPUTER);
        let binding = binding.map(|binding| binding.number);
        s.data
            .approvals
            .apply_served(Some(COMPUTER), binding, update);
    } else {
        s.data.approvals.apply_served(None, Some(EPOCH), update);
    }
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    let first = s.windows.first_id();
    assert!(open(s, crate::dialog::one_holder::By::Itself(first), &id));
    let home = home::decode(
        format!(
            r#"{{"result":{{"mode":"fleet","home":true,"home_member_id":null,"desktop_approval":{{"mode":"confirm","device_fingerprint":"{COMPUTER}"}}}}}}"#
        )
        .as_bytes(),
    );
    let now = s.model.now;
    let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(first).dialog else {
        return;
    };
    super::vault_home::picture(opened, EPOCH, home);
    let duration = match picture {
        Picture::Picked(duration) => Some(duration),
        Picture::Workers => Some(Duration::Permanent),
        Picture::Paired => Some(Duration::Hour),
        Picture::Today | Picture::Unreadable => None,
    };
    if let Some(duration) = duration {
        opened.vault.choose_duration(duration);
    }
    if picture == Picture::Workers {
        opened
            .vault
            .toggle_workers(opened.taken.vault.as_ref(), now);
    }
    let unreadable = picture == Picture::Unreadable;
    let drawn = Drawn {
        serial: opened.serial(),
        record: opened
            .vault
            .record_at(opened.taken.vault.as_ref(), now)
            .map(|record| record.grant_id.clone()),
        allow: (!unreadable).then_some(1),
        decline: unreadable.then_some(2),
        status: unreadable.then_some(Status::DeclineOnly),
        preparing: false,
        vault_hold: None,
        check_again: None,
        setup: None,
        setup_again: false,
        setup_binding: None,
        first: None,
    };
    let window = s.windows.number(first);
    s.data.approval_keys.scene_grant(window, drawn);
}
