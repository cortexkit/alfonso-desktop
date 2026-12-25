//! Pictures of the card that asks to send one email, with the answer that
//! also allows later ones to the same address, beside the card for an app
//! with the same kind of answer. The cards are Approvals' recorded ones;
//! only the third answer is added, as the services will send it, and their
//! times, address and Fonso are the sample's.

use alfonso_core::wire::consent;
use serde_json::{Value, json};

use super::{connect_scenes, preview};
use crate::panes::catalog::sample_logos;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("approval-email-always-gmail", |s| {
        email(s, GMAIL, "zoe@example.com", (ASKER, ASKER))
    }),
    ("approval-email-always-mail", |s| {
        email(s, APPLE_MAIL, "zoe@example.com", (ASKER, ASKER))
    }),
    ("approval-email-always-long", |s| {
        let to = "zoe.at.the.willow.street.studio.and.printmaking.workshop@example.com";
        email(s, GMAIL, to, (ASKER, ASKER))
    }),
    ("approval-app-always", app),
];

pub(super) const GMAIL: &str = include_str!(
    "../../../fixtures/gmail-send-card-served-v1/single-recipient-local-desktop-get.json"
);
const APPLE_MAIL: &str =
    include_str!("../../../fixtures/apple-mail-send-card-served-v1.1/local-desktop-get.json");
const PREVIEW: &str =
    include_str!("../../../fixtures/apple-mail-send-card-served-v1.1/phone-preview-open.json");
pub(super) const APP: &str =
    include_str!("../../../fixtures/danger-option-group-v1/list-pending-declared.json");

/// The sample Fonso that asks.
const ASKER: &str = "Celia";

/// `card` as the Fonso with this id and name asks it now.
pub(super) fn asked_now(card: &mut Value, now: i64, (id, name): (&str, &str)) {
    card["subject"] = json!({"agentId": id, "headAgentId": id, "label": name});
    card["createdAtMs"] = json!(now);
    card["expiresAtMs"] = json!(now + 10 * 60_000);
}

/// The card with which `asker` asks to send an email to `to`, the answer
/// that also allows later ones the second of three.
pub(super) fn email(s: &mut App, card: &str, to: &str, asker: (&str, &str)) {
    if !s.sample() {
        return;
    }
    s.windows.scene_mut().gate.look_only();
    let text = format!(
        "From: ada@example.com\nTo: {to}\nSubject: Friday's studio visit\n\nHi \
         Zoe,\n\nWe\u{2019}re all set for Friday at ten. The entrance is on Willow Street.\n\nSee \
         you then,\nAda"
    );
    let mut card =
        serde_json::from_str::<Value>(card).expect("pinned card")["reply"]["result"].take();
    asked_now(&mut card, s.model.now, asker);
    // Service Connections words a Gmail send as Apple Mail's card is worded
    // from its next version on.
    if card["prompt"] != "Send this email with Apple Mail?" {
        card["title"] = json!("Send email with Gmail");
        card["prompt"] = json!("Send this email with Gmail?");
        card["facts"] = json!([]);
        card["target"]["id"] = json!(sample_logos::GMAIL);
    }
    card["transientPreview"] = json!({"label": "Email", "bytes": text.len(), "complete": true});
    let always = json!({
        "id": "always_exact", "effect": "grant", "label": format!("Always allow emails to {to}"),
        "require_presence": true,
    });
    let options = card["options"].as_array_mut().expect("pinned options");
    options.insert(1, always);
    let mut reply = serde_json::from_str::<Value>(PREVIEW).expect("pinned reply")["reply"].take();
    reply["result"]["label"] = json!("Email");
    reply["result"]["text"] = json!(text);
    let reply = serde_json::to_vec(&reply).expect("example reply");
    connect_scenes::install(s, consent::card(&card).expect("example card"));
    let which = s.windows.first_id();
    preview::picture(s, which, preview::Picture::Text(&reply));
}

fn app(s: &mut App) {
    if !s.sample() {
        return;
    }
    s.windows.scene_mut().gate.look_only();
    let list = serde_json::from_str::<Value>(APP).expect("pinned list");
    let mut card = list["reply"]["records"][0].clone();
    asked_now(&mut card, s.model.now, (ASKER, ASKER));
    card["prompt"] = json!(format!("{ASKER} wants to use TextEdit."));
    connect_scenes::install(s, consent::card(&card).expect("example card"));
}
