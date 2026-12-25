//! Pictures of a card that asks for more access at a service: Cloudflare's,
//! as Approvals recorded it (`consent-sign-in-v1`), before the press and at
//! each step after it, closed once the access is there, and on a paired
//! computer; Google Workspace's, with the sign-in Approvals recorded
//! (`consent-sign-in-v2`) and words of its own; and long words in every
//! place. Nothing is sent.

use alfonso_core::wire::computers::{Candidate, Candidates};
use alfonso_core::wire::consent::{self, Card, Update};
use serde_json::{Value, json};

use super::open;
use crate::panes::sign_ins::more_access_samples::{self as samples, Look};
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("approval-access-cloudflare", |s| {
        show(s, cloudflare(), Look::Rest)
    }),
    ("approval-access-google", |s| show(s, google(), Look::Rest)),
    ("approval-access-gmail", |s| show(s, gmail(), Look::Rest)),
    ("approval-access-waiting", |s| {
        show(s, google(), Look::Waiting)
    }),
    ("approval-access-checking", |s| {
        show(s, google(), Look::Checking)
    }),
    ("approval-access-still-checking", |s| {
        show(s, google(), Look::StillChecking)
    }),
    ("approval-access-failed", |s| {
        show(s, google(), Look::Cancelled)
    }),
    ("approval-access-other-account", |s| {
        show(s, google(), Look::OtherAccount)
    }),
    ("approval-access-added", added),
    ("approval-access-paired", paired),
    ("approval-access-long", |s| show(s, long(), Look::Waiting)),
];

const FILED: &str = include_str!("../../../fixtures/consent-sign-in-v1/filed.json");
const ADDED: &str = include_str!("../../../fixtures/consent-sign-in-v1/closed-access-added.json");
const GOOGLE: &str = include_str!("../../../fixtures/consent-sign-in-v2/filed.json");
/// The paired computer, by the fingerprint that serves its list.
pub(crate) const COMPUTER: &str = "22222222222222222222222222222222";

/// Cloudflare's card, as this computer reads it.
pub(crate) fn cloudflare() -> Value {
    let filed: Value = serde_json::from_str(FILED).expect("a served recording");
    filed["apps"]["local_desktop"]["get"]["reply"]["result"].clone()
}

/// The sample Fonso whose call the sign-in stopped.
const ASKER: &str = "Clio";

/// Google Workspace's card, whose sign-in names no address, with the Fonso it
/// is about.
pub(crate) fn google() -> Value {
    let filed: Value = serde_json::from_str(GOOGLE).expect("a served recording");
    let mut record = filed["apps"]["local_desktop"]["get"]["reply"]["result"].clone();
    record["title"] = json!("Google Workspace needs more access");
    record["prompt"] = json!(format!(
        "{ASKER} wants to use “Send an email”. The sign-in at Google Workspace doesn't allow it yet."
    ));
    record["subject"] = json!({"agentId": ASKER, "label": ASKER});
    record["facts"] = json!([
        {"label": "Missing", "value": "Read, send and sort your email"},
        {"label": "Counts for", "value": "Every Fonso that may use Google Workspace"},
    ]);
    record["target"]["label"] = json!("Google Workspace");
    record
}

/// The card as Service Connections files it for one plugin: every missing
/// permission on a line of its own, and the other Fonsos that wait for it.
pub(crate) fn gmail() -> Value {
    let mut record = google();
    record["title"] = json!("Gmail needs permission at Google");
    record["prompt"] = json!(format!(
        "{ASKER} wants to use “Send message” in Gmail. Your Google sign-in doesn't allow that yet. You decide on Google's own page, and only there a permission is added."
    ));
    record["facts"] = json!([
        {"label": "Missing", "value": "Read and change your email, and send email\nSee and change your email settings and filters"},
        {"label": "Counts for", "value": "Every Fonso that may use Gmail"},
        {"label": "On that page", "value": "Tick the box for each permission; Google may not do it by itself"},
        {"label": "Also waiting", "value": "Juniper"},
    ]);
    record["target"] =
        json!({"id": "@cortexkit/plugin-google-gmail", "kind": "service", "label": "Gmail"});
    record
}

fn long() -> Value {
    let service = "WillowStreetGardenPlanningAndHarvestCalendar".repeat(2);
    let mut record = cloudflare();
    record["title"] = json!(format!("{service} needs more access"));
    record["prompt"] = json!(format!(
        "Cedar wants to use “Execute”. The sign-in at {service} doesn't allow it yet."
    ));
    record["facts"][0]["value"] = json!("harvest-calendar:write-every-shared-bed".repeat(3));
    record["target"]["label"] = json!(service);
    record
}

/// The card `record` describes, waiting since a minute.
pub(crate) fn card(s: &App, record: &Value) -> Card {
    let mut card = consent::card(record).expect("a card with its button");
    card.created_at = s.model.now - 60_000;
    card
}

fn open_card(s: &mut App, id: &str) {
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    assert!(open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        id
    ));
}

/// Lists the card `record` describes on this computer and opens it.
pub(crate) fn install(s: &mut App, record: &Value) -> String {
    let card = card(s, record);
    let id = card.id.clone();
    s.data.approvals.apply(Update::All(vec![card]));
    open_card(s, &id);
    id
}

fn show(s: &mut App, record: Value, look: Look) {
    if !s.sample() {
        return;
    }
    s.windows.scene_mut().gate.look_only();
    let id = install(s, &record);
    samples::picture(s, &id, look);
}

/// The card closed by the module that filed it, once the access is there,
/// while its dialog is open.
fn added(s: &mut App) {
    if !s.sample() {
        return;
    }
    show(s, google(), Look::Checking);
    let closed: Value = serde_json::from_str(ADDED).expect("a served recording");
    let left = consent::card(&closed["watch_item"]["card"]).expect("the closed card");
    s.data.approvals.apply(Update::Changed(Box::new(left)));
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
}

/// Lists the card `record` describes on the paired computer mac-garden and
/// opens it.
pub(crate) fn install_paired(s: &mut App, record: &Value) -> String {
    s.data.scene_paired(COMPUTER);
    s.data.computers.read = Some(Ok(Candidates {
        registry: "synced".into(),
        devices: vec![Candidate {
            fingerprint: COMPUTER.into(),
            name: "mac-garden".into(),
            platform: "macos".into(),
            state: "paired".into(),
            online: None,
            last_seen_ms: None,
        }],
        automatic_shares: None,
    }));
    let card = card(s, record);
    let id = card.id.clone();
    s.data
        .approvals
        .apply_there(COMPUTER, Update::All(vec![card]));
    open_card(s, &id);
    id
}

fn paired(s: &mut App) {
    if !s.sample() {
        return;
    }
    s.windows.scene_mut().gate.look_only();
    install_paired(s, &google());
}
