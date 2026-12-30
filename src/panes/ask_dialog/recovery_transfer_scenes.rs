//! Read-only studies of the giver’s approval from recorded cards.

use alfonso_core::{
    appearance::Theme,
    wire::consent::{self, Update},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::Value;

use super::{Dialog, open};
use crate::{dialog::one_holder::By, state::App};

pub(crate) const SCENES: &[crate::Scene] = &[
    ("recovery-giving-card", |s| {
        draw(s, Picture::Ready, Names::Recorded)
    }),
    ("recovery-giving-equal-suffixes", |s| {
        draw(s, Picture::Ready, Names::SameSuffix)
    }),
    ("recovery-giving-long-names", |s| {
        draw(s, Picture::Ready, Names::Long)
    }),
    ("recovery-giving-allowed", |s| {
        draw(s, Picture::Allowed, Names::Recorded)
    }),
    ("recovery-giving-delivered", |s| {
        draw(s, Picture::Delivered, Names::Recorded)
    }),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Picture {
    Ready,
    Allowed,
    Delivered,
}

enum Names {
    Recorded,
    SameSuffix,
    Long,
}

fn draw(s: &mut App, picture: Picture, names: Names) {
    if !s.sample() {
        return;
    }
    s.pick_theme(Theme::Light);
    s.windows.scene_mut().gate.look_only();
    let (vectors, name) = if matches!(names, Names::SameSuffix) {
        (
            include_str!("../../../fixtures/vault-recovery-transfer-served-v1/local-wins.json"),
            "get-pending-with-both-full-fingerprints",
        )
    } else {
        (
            include_str!("../../../fixtures/vault-recovery-transfer-served-v1/phone-wins.json"),
            "local-get",
        )
    };
    let data: Value = serde_json::from_str(vectors).expect("recorded transfer");
    let case = data["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["case"] == name)
        .expect("pending transfer");
    let mut reply = case["reply"].clone();
    if matches!(names, Names::Long) {
        lengthen_names(&mut reply["result"]);
    }
    let card = consent::card(&reply).expect("served card");
    let id = card.id.clone();
    s.model.now = card.created_at + 60_000;
    s.data.approvals.apply(Update::All(vec![card]));
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    let window = s.windows.first_id();
    assert!(open(s, By::Itself(window), &id));
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(window).dialog {
        opened.recovery_transfer_picture = Some(picture);
    }
}

fn lengthen_names(card: &mut Value) {
    let long = |text: &str| {
        text.replace(
            "Café Oak",
            "The photographer’s workstation beside the upstairs garden window",
        )
        .replace(
            "Lake Desk 🦆",
            "The blue computer in the reading room with the view of the lake",
        )
    };
    let carrier = &mut card["vaultRecoveryTransfer"]["statement_b64url"];
    let bytes = URL_SAFE_NO_PAD.decode(carrier.as_str().unwrap()).unwrap();
    let statement = String::from_utf8(bytes).unwrap();
    *carrier = URL_SAFE_NO_PAD.encode(long(&statement)).into();
    card["prompt"] = long(card["prompt"].as_str().unwrap()).into();
    for row in card["facts"].as_array_mut().unwrap() {
        row["value"] = long(row["value"].as_str().unwrap()).into();
    }
}
