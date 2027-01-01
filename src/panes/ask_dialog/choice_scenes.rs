//! Pictures of a Fonso's own request for a secret whose permissions count on
//! all of the person's computers, which the vault files as a permission card
//! that offers a choice of records. `choice-today` is the same request filed
//! as a secret-use card, as a worker's is, so the two can be laid side by
//! side: only "Issued by" and the longer durations may differ.
//!
//! The `sign-in-` pictures are of a saved login whose yes also covers pressing
//! the website's sign-in button: a Fonso's own request with each kind of
//! choice, a worker's, and one whose permission and statement disagree.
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
    ("choice-waiting", |s| show(s, Picture::Waiting)),
    ("choice-workers", |s| show(s, Picture::Workers)),
    ("choice-paired", |s| show(s, Picture::Paired)),
    ("choice-unreadable", |s| show(s, Picture::Unreadable)),
    ("sign-in-once", |s| {
        sign_in(s, "permission", Look::Picked(Duration::Once))
    }),
    ("sign-in-lasting", |s| {
        sign_in(s, "permission", Look::Picked(Duration::Permanent))
    }),
    ("sign-in-worker", |s| {
        sign_in(s, "worker", Look::Picked(Duration::Once))
    }),
    ("sign-in-unreadable", |s| {
        sign_in(s, "permission", Look::Unreadable)
    }),
];

#[derive(Clone, Copy, PartialEq)]
enum Picture {
    Today,
    Picked(Duration),
    Waiting,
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
pub(super) fn fonso() -> cortexkit_agent_identity::FleetAgentIdentity {
    serde_json::from_value(json!({
        "agentId": FONSO, "displayName": "Cedar", "tag": "CDR", "labels": [], "role": "head",
        "workspace": {"id": "wk-orchard", "name": "Orchard"},
        "project": {"id": "pj-release", "name": "release-notes",
                    "canonicalRoot": "/Users/ada/release-notes"},
    }))
    .expect("the Fonso's identity")
}

fn show(s: &mut App, picture: Picture) {
    let card = Filed {
        record: record(picture),
        machine: COMPUTER,
        member: COMPUTER,
    };
    let look = match picture {
        Picture::Today => Look::AsOpened,
        Picture::Picked(duration) => Look::Picked(duration),
        Picture::Waiting => Look::Waiting,
        Picture::Workers => Look::Workers,
        Picture::Paired => Look::Paired(Duration::Hour),
        Picture::Unreadable => Look::Unreadable,
    };
    draw(s, &card, look);
}

/// The recorded card about a saved login of the `kind` "permission" or
/// "worker". The unreadable one's statement says nothing of signing in.
fn sign_in(s: &mut App, kind: &str, look: Look) {
    const MACHINE: &str = "22222222222222222222222222222222";
    const MEMBER: &str = "11111111111111111111111111111111";
    if !s.sample() {
        return;
    }
    let suite: Value = serde_json::from_str(match kind {
        "worker" => include_str!("../../../fixtures/secret-sign-in-v1/worker-card.json"),
        _ => include_str!("../../../fixtures/secret-sign-in-v1/permission-card.json"),
    })
    .expect("the served recordings");
    let mut record = suite["local-desktop"]["get"]["reply"]["result"].clone();
    if look == Look::Unreadable {
        let refusals: Value = serde_json::from_str(include_str!(
            "../../../fixtures/secret-sign-in-v1/refusals.json"
        ))
        .expect("the recorded refusals");
        let filed = &refusals["only-the-row-signs-in"]["params"]["grant"];
        record["grant"]["local_statement_b64url"] = filed["local_statement_b64url"].clone();
    }
    let card = Filed {
        record,
        machine: MACHINE,
        member: MEMBER,
    };
    draw(s, &card, look);
}

/// A served card, and the computer whose list holds it: the machine and the
/// name its vault goes by.
struct Filed {
    record: Value,
    machine: &'static str,
    member: &'static str,
}

/// What is picked on a card, and where it is listed.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    AsOpened,
    Picked(Duration),
    Waiting,
    /// "Until you revoke it", for the Fonso's workers, too.
    Workers,
    /// A duration on a paired computer's list.
    Paired(Duration),
    /// Only Decline can be drawn.
    Unreadable,
}

fn draw(s: &mut App, filed: &Filed, look: Look) {
    if !s.sample() {
        return;
    }
    let paired = matches!(look, Look::Paired(_));
    s.windows.scene_mut().gate.look_only();
    s.data.fleet.agents.insert(FONSO.into(), fonso());
    crate::source::connection::connection_changed(
        &mut s.data,
        ConnectionState::Restored { epoch: EPOCH },
    );
    s.data
        .approval_keys
        .shared_description(Some((EPOCH, filed.machine.to_owned())));
    let bytes = serde_json::to_vec(&filed.record).expect("a served card");
    let card = consent::card_from_bytes(&bytes).expect("a served card");
    // A minute after it was filed.
    s.model.now = card.created_at + 60_000;
    let id = card.id.clone();
    let update = Update::All(vec![card]);
    if paired {
        s.data.scene_paired(filed.machine);
        s.data.computers.read = Some(Ok(Candidates {
            registry: "synced".into(),
            devices: vec![Candidate {
                fingerprint: filed.machine.into(),
                name: "Study computer".into(),
                platform: "macos".into(),
                state: "paired".into(),
                online: None,
                last_seen_ms: None,
            }],
            automatic_shares: None,
        }));
        let binding = s.data.computer_bindings.get(filed.machine);
        let binding = binding.map(|binding| binding.number);
        s.data
            .approvals
            .apply_served(Some(filed.machine), binding, update);
    } else {
        s.data.approvals.apply_served(None, Some(EPOCH), update);
    }
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    let first = s.windows.first_id();
    assert!(open(s, crate::dialog::one_holder::By::Itself(first), &id));
    let home = home::decode(
        format!(
            r#"{{"result":{{"mode":"fleet","home":true,"home_member_id":null,"desktop_approval":{{"mode":"confirm","device_fingerprint":"{}"}}}}}}"#,
            filed.member
        )
        .as_bytes(),
    );
    let now = s.model.now;
    let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(first).dialog else {
        return;
    };
    super::vault_home::picture(opened, EPOCH, home);
    let duration = match look {
        Look::Picked(duration) | Look::Paired(duration) => Some(duration),
        Look::Workers | Look::Waiting => Some(Duration::Permanent),
        Look::AsOpened | Look::Unreadable => None,
    };
    if let Some(duration) = duration {
        opened.vault.choose_duration(duration);
    }
    if look == Look::Workers {
        opened
            .vault
            .toggle_workers(opened.taken.vault.as_ref(), now);
    }
    let unreadable = look == Look::Unreadable;
    let drawn = Drawn {
        serial: opened.serial(),
        record: opened
            .vault
            .record_at(opened.taken.vault.as_ref(), now)
            .map(|record| record.grant_id.clone()),
        allow: (!unreadable && look != Look::Waiting).then_some(1),
        decline: unreadable.then_some(2),
        status: if look == Look::Waiting {
            Some(Status::Waiting)
        } else {
            unreadable.then_some(Status::DeclineOnly)
        },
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

#[cfg(test)]
tests_in! { ask_dialog:
    mod checking_tests {
        use super::*;
        use crate::screen_tests::{rect_of, settle, window_of};

        #[test]
        fn choice_keeps_every_answer_in_its_place_until_the_answer_is_out() {
            for size in [(1440., 900.), (780., 740.)] {
                let mut rt = window_of(size);
                rt.update(|s, _| show(s, Picture::Picked(Duration::Permanent)));
                settle(&mut rt, 5);
                let keys = ["option-1", "option-2", "approval-no-answer"];
                let before = keys.map(|key| rect_of(&rt, key).expect(key));
                assert!(rect_of(&rt, "permission-status").is_none());
                for status in [
                    Status::Waiting,
                    Status::Verifying,
                    Status::Sending,
                    Status::Checking,
                ] {
                    rt.update(|s, _| {
                        let id = s.windows.first_id();
                        let window = s.windows.number(id);
                        let Some(Dialog::Ask(opened)) = &*s.windows.get(id).dialog else {
                            panic!("card open")
                        };
                        let mut drawn = s
                            .data
                            .approval_keys
                            .grant_drawn(window, opened.serial())
                            .unwrap()
                            .clone();
                        drawn.allow = None;
                        drawn.status = Some(status);
                        s.data.approval_keys.scene_grant(window, drawn);
                    });
                    for _ in 0..10 {
                        rt.frame(1. / 60.);
                        assert_eq!(
                            keys.map(|key| rect_of(&rt, key).expect(key)),
                            before,
                            "{status:?}"
                        );
                        let line = rt
                            .elements()
                            .into_iter()
                            .find(|element| {
                                !element.exiting
                                    && element.key.as_deref() == Some("permission-status")
                            })
                            .expect("the status starts with its step");
                        assert_eq!(line.label.as_deref(), Some(status.words()));
                    }
                }
            }
        }
    }
}
