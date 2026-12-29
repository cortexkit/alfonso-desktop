//! Pictures of the approval sheet built from the same cards the server returns.

use alfonso_core::vault_access_view as access;
use alfonso_core::wire::computers::{Candidate, Candidates};
use alfonso_core::wire::consent::{self, Card, Update};
use alfonso_core::wire::health::ModuleNames;
use alfonso_core::wire::vault_answer::Stopped;
use alfonso_core::wire::vault_cards::{AccessKind, ConfirmationRefusal, VaultCard, home};
use serde_json::Value;

use super::{Dialog, open, picture_vault};
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("vault-access-rest", |s| show(s, Picture::Rest)),
    ("vault-access-grant", |s| show(s, Picture::Grant)),
    ("vault-access-zero", |s| show(s, Picture::Zero)),
    ("vault-access-done", |s| show(s, Picture::Done)),
    ("vault-access-lost", |s| show(s, Picture::Lost)),
    ("vault-access-expired", |s| show(s, Picture::RefusedExpired)),
    ("vault-access-clock-expired", |s| {
        show(s, Picture::ClockExpired)
    }),
    ("vault-access-unreadable", |s| show(s, Picture::Unreadable)),
    ("vault-access-long", |s| show(s, Picture::Long)),
    ("vault-access-bidi-selector", |s| {
        show(s, Picture::BidiSelector)
    }),
    ("vault-access-long-selector", |s| {
        show(s, Picture::LongSelector)
    }),
    ("vault-access-home-refused", |s| {
        show(s, Picture::HomeRefused)
    }),
    ("vault-confirmation-waiting", |s| {
        show(s, Picture::Confirming)
    }),
    ("vault-confirmation-declined", |s| {
        show(s, Picture::ConfirmDeclined)
    }),
    ("vault-confirmation-unavailable", |s| {
        show(s, Picture::ConfirmUnavailable)
    }),
    ("vault-card-home", |s| show_card(s, Home::Confirms, false)),
    ("vault-card-off", |s| show_card(s, Home::Off, false)),
    ("vault-card-elsewhere", |s| {
        show_card(s, Home::Elsewhere, false)
    }),
    ("vault-card-elsewhere-long", |s| {
        show_card(s, Home::Elsewhere, true)
    }),
];

#[derive(Clone, Copy)]
enum Picture {
    Rest,
    Grant,
    Zero,
    Done,
    Lost,
    RefusedExpired,
    ClockExpired,
    Unreadable,
    Long,
    BidiSelector,
    LongSelector,
    HomeRefused,
    Confirming,
    ConfirmDeclined,
    ConfirmUnavailable,
}

/// This computer holds the vault, which asks the person here to confirm.
pub(crate) const CONFIRMED_HOME: &[u8] = br#"{"result":{"home":true,"home_member_id":"fed-computer:5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a","desktop_approval":{"mode":"confirm","device_fingerprint":"5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a"}}}"#;

/// This computer holds the vault, with approving here switched off.
pub(super) const OFF_HOME: &[u8] = br#"{"result":{"home":true,"home_member_id":null,"desktop_approval":{"mode":"off","device_fingerprint":null}}}"#;

/// Another computer, the one the scenes name, holds the vault.
pub(super) const OTHER_HOME: &[u8] = br#"{"result":{"home":false,"home_member_id":"fed-computer:5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a","desktop_approval":{"mode":"off","device_fingerprint":null}}}"#;

#[cfg(test)]
tests_in! { ask_dialog:
    #[path = "approval_view/confirmation_tests.rs"]
    mod confirmation_tests;
}

pub(super) fn home_reply(case: &str) -> Vec<u8> {
    let vectors: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/secret-home-vectors-v1/secret-home-v1.json"
    ))
    .unwrap();
    let row = vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["case"] == case)
        .unwrap();
    serde_json::to_vec(&row["reply"]).unwrap()
}

pub(crate) fn record(name: &str) -> Value {
    let raw = match name {
        "grant" => include_str!(
            "../../../fixtures/vault-access-cards-served-v1/grant-with-computer-get-reply.json"
        ),
        "zero" => include_str!(
            "../../../fixtures/vault-access-cards-served-v1/enroll-zero-grants-get-reply.json"
        ),
        "four" | "unreadable" => include_str!(
            "../../../fixtures/vault-access-cards-served-v1/enroll-four-grants-get-reply.json"
        ),
        _ => unreachable!("{name}"),
    };
    let mut record = serde_json::from_str::<Value>(raw).unwrap()["result"].clone();
    if name == "unreadable" {
        let decoder = serde_json::from_str::<Value>(include_str!(
            "../../../fixtures/vault-access-approval-vectors-v1.1/decoder-only.json"
        ))
        .unwrap();
        record["vaultAccess"]["statement_b64url"] = decoder["statement_b64url"].clone();
    }
    record
}

/// The recorded grant card as the vault would file it for the request to let
/// AI Model Routing see the keys of `group`. The statement asks for that; the
/// card around it, with its times and its choices, is the recording's.
pub(crate) fn routing_record(group: &str) -> Value {
    let mut record = record("grant");
    let ends = record["expiresAtMs"].as_i64().expect("the card's end");
    // The vault writes the members in this order, and a statement in any other
    // can't be read.
    let statement = serde_json::json!({
        "computer": format!("fed-computer:{}", "5a".repeat(16)),
        "expires_at_ms": ends,
        "grants": [{"operation": "list", "selector": group, "selector_kind": "category"}],
        "issued_at_ms": ends - 3_600_000,
        "kind": "grant",
        "op_sha256": "1b".repeat(32),
        "principal": "reserved:striatum",
        "request_id": "7c".repeat(32),
        "v": "ck-vault-access-statement/v1",
    });
    record["vaultAccess"]["statement_b64url"] =
        crate::panes::sign_ins::connect_samples::base64url(statement.to_string().as_bytes()).into();
    record
}

pub(super) fn install(s: &mut App, card: Card, expired: bool) -> String {
    let at = card.expires_at.expect("card expiry");
    s.model.now = if expired { at } else { at - 9 * 60_000 };
    let id = card.id.clone();
    s.data.approvals.apply(Update::All(vec![card]));
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    assert!(open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id
    ));
    id
}

fn show(s: &mut App, picture: Picture) {
    if !s.sample() {
        return;
    }
    s.windows.scene_mut().gate.look_only();
    let name = match picture {
        Picture::Grant
        | Picture::Confirming
        | Picture::ConfirmDeclined
        | Picture::ConfirmUnavailable => "grant",
        Picture::Zero => "zero",
        Picture::Unreadable => "unreadable",
        _ => "four",
    };
    let catalog = serde_json::from_str(r#"{"op":"catalog.list","generation":1,"modules":[
        {"module_id":"sample-module","display_name":"Context and Memory Manager","roles":[],"control_ops":[]}
    ]}"#).unwrap();
    s.data
        .apply_module_names(ModuleNames::from_catalog(&catalog));
    name_home(s, matches!(picture, Picture::Long));
    let mut card = consent::card(&record(name)).expect("served access card");
    // The sample window is look-only; give the layout long display values
    // without replacing the statement's recorded bytes.
    if matches!(picture, Picture::Long)
        && let Some(Ok(VaultCard::Access(access))) = &mut card.vault
    {
        access.kind = AccessKind::Enroll {
            display_name: Some("GardenAndOrchardInventoryAndDirectoryApp".into()),
            final_name: "garden-and-orchard-plugin-report".into(),
            proposed_name: "orchard-and-garden-plugin-report".into(),
        };
        access.grants[0].selector = "apikey:orchardDirectory".repeat(9);
    }
    if let Some(Ok(VaultCard::Access(access))) = &mut card.vault {
        match picture {
            Picture::BidiSelector => {
                access.grants[1].selector = "apikey:before\u{202e}after".into()
            }
            Picture::LongSelector => {
                access.grants[1].selector = format!("apikey:{}", &"orchard".repeat(28)[..193]);
            }
            _ => {}
        }
    }
    let id = install(s, card, matches!(picture, Picture::ClockExpired));
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog {
        let home = match picture {
            Picture::HomeRefused => home::decode(&home_reply("home.refused.not_phone_route")),
            _ => home::decode(CONFIRMED_HOME),
        };
        opened.vault_home = super::vault_home::Read::Settled(home);
    }
    if matches!(picture, Picture::Lost) {
        picture_vault(s, s.windows.first_id(), None, true);
        return;
    }
    let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog else {
        return;
    };
    let access = access::access(s.data.approvals.cards[&id].vault.as_ref());
    match (picture, access) {
        (Picture::Confirming, Some(_)) => {
            let card = &s.data.approvals.cards[&id];
            let option = opened
                .taken
                .options
                .iter()
                .find(|option| option.grant)
                .unwrap();
            let selection = opened
                .vault
                .selection(&opened.taken, option, true)
                .unwrap()
                .unwrap();
            // Freeze the displayed state without starting a call.
            s.panes
                .ask_dialog
                .vault_answers
                .begin(card, selection, s.model.now, opened.vault_home.authority())
                .unwrap();
        }
        (Picture::ConfirmDeclined, Some(_)) => {
            opened.vault.stopped = Some(Stopped::ConfirmationRefused(
                ConfirmationRefusal::Declined {
                    reason: "person",
                    retry_after_ms: None,
                },
            ));
        }
        (Picture::ConfirmUnavailable, Some(_)) => {
            opened.vault.stopped = Some(Stopped::ConfirmationRefused(
                ConfirmationRefusal::Unavailable {
                    reason: "no_presence",
                },
            ));
        }
        (Picture::Done, Some(access)) => {
            opened.exchange.over = Some(access::approval_done(&access.kind).into());
            s.data.approvals.cards.remove(&id);
            s.model.asks.retain(|ask| ask.id != id);
        }
        (Picture::RefusedExpired, Some(access)) => {
            opened.vault.stopped = Some(Stopped::AccessRefused(access::refusal(
                "expired",
                &access.kind,
            )));
        }
        _ => {}
    }
}

/// Names the computer the scenes' vault home is on, as this app's list of
/// paired computers would.
fn name_home(s: &mut App, long: bool) {
    s.data.computers.read = Some(Ok(Candidates {
        registry: "synced".into(),
        automatic_shares: None,
        devices: vec![Candidate {
            fingerprint: "5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a".into(),
            name: if long {
                "HomeComputerWithALongNameForTheGardenAndOrchard".repeat(3)
            } else {
                "home-mac".into()
            },
            platform: "macos".into(),
            state: "paired".into(),
            online: None,
            last_seen_ms: None,
        }],
    }));
}

/// What the vault says about its home in a secret-use card's picture.
#[derive(Clone, Copy)]
enum Home {
    Confirms,
    Off,
    Elsewhere,
}

/// A secret-use card as Cingulate serves it to the desktop, with the vault's
/// answer about its home already in: Allow on the home in confirm mode,
/// otherwise a line saying where to answer it.
fn show_card(s: &mut App, at: Home, long: bool) {
    if !s.sample() {
        return;
    }
    s.windows.scene_mut().gate.look_only();
    name_home(s, long);
    let served: Value = serde_json::from_str(include_str!(
        "../../../fixtures/desktop-vault-cards-v1/desktop-list-pending-reply.json"
    ))
    .unwrap();
    let mut card = consent::card(&served["result"]["records"][0]).expect("served secret-use card");
    // The sample's agent isn't in the sample fleet; ask for the first one.
    card.agent = crate::rail::order(&s.model, None)
        .first()
        .map(|agent| agent.id.clone());
    install(s, card, false);
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog {
        let home = match at {
            Home::Confirms => CONFIRMED_HOME,
            Home::Off => OFF_HOME,
            Home::Elsewhere => OTHER_HOME,
        };
        opened.vault_home = super::vault_home::Read::Settled(home::decode(home));
    }
}

/// Gives an open vault card in a picture the answer of a computer that holds
/// the vault in confirm mode, so it draws with Allow as on that computer. A
/// picture never reads the vault itself.
pub(crate) fn picture_confirming_home(s: &mut App) {
    if !s.sample() {
        return;
    }
    let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog else {
        return;
    };
    if s.data
        .approvals
        .cards
        .get(&opened.id)
        .is_some_and(|card| matches!(card.vault, Some(Ok(_))))
    {
        opened.vault_home = super::vault_home::Read::Settled(home::decode(CONFIRMED_HOME));
    }
}
