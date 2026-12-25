//! Scenes of the first sign-in to Slack that a plugin under review in
//! Catalog needs, made with the person's own OAuth app: the setup step
//! its row's Sign in… shows in place of the review, empty, filled in,
//! refused and with long words; and the browser step its Continue leads
//! to. The review is Service Connections' published Slack example
//! (`fixtures/plugin-review-v2/slack-first-install.json`); the vault's
//! catalog and description are the recorded
//! ones that mark Slack as needing the person's own app
//! (`fixtures/login-providers-own-client-v1`, `fixtures/connect-flow-v1.5`),
//! and the vault's answer to the start is the recorded new Slack sign-in's
//! (`fixtures/own-client-start-v1`). No scene installs a route, and the
//! window only looks.

use alfonso_core::connect::Need;
use alfonso_core::sign_ins::state::ReviewRefusal;
use serde_json::{Value, json};

use super::super::card_setup;
use super::super::personal::Form;
use super::{connector, inventory_with_catalog};
use crate::panes::catalog::review_scenes::permissions;
use crate::state::App;

const DESCRIBE: &str = include_str!("../../../../fixtures/connect-flow-v1.5/connect-describe.json");
const CATALOG: &str =
    include_str!("../../../../fixtures/login-providers-own-client-v1/login-providers.json");
const STARTS: &str = include_str!("../../../../fixtures/own-client-start-v1/cases.json");
const TAIL: &str = "LongUnbrokenNameToCheckThatTheControlsStillHaveRoom";

/// What a scene shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    /// The setup as the row's Sign in… opens it.
    Setup,
    /// The same with made-up values typed, so Continue is on.
    Filled,
    /// The same after the vault said this sign-in is already saved.
    Refused,
    /// Long words in the title and in a typed value, with a refusal.
    Long,
    /// The step the vault's answer opens: finish in the browser.
    Browser,
}

/// The recorded catalog that marks Google Workspace and Slack as signing in
/// with the person's own app, as the desktop's route reads it, with
/// Slack's name lengthened for `Look::Long`.
fn catalog(look: Look) -> Value {
    let sample: Value = serde_json::from_str(CATALOG).expect("the own-client providers read");
    let mut catalog = sample["cases"]["desktop"]["body"].clone();
    if look == Look::Long
        && let Some(slack) = catalog["result"]["providers"]
            .as_array_mut()
            .and_then(|providers| {
                providers
                    .iter_mut()
                    .find(|entry| entry["provider"] == "slack")
            })
    {
        slack["display_name"] = json!(format!("Slack{TAIL}{TAIL}"));
    }
    catalog
}

/// The review's one need: Slack, under the reference the review lists it.
fn need() -> Need {
    let fact = permissions::fact(permissions::SLACK);
    Need {
        provider: fact["needs"][0]["provider"]
            .as_str()
            .expect("the example needs a sign-in")
            .into(),
        connect_ref: "<connect-ref-1>".into(),
        resource: None,
    }
}

pub(super) fn show(s: &mut App, look: Look) {
    s.windows.scene_mut().gate.look_only();
    permissions::show(s, permissions::SLACK);
    let rows = vec![connector(
        "claude",
        "Claude",
        "ai_models",
        "ok",
        Some("anthropic"),
        false,
    )];
    let (vault, _) = inventory_with_catalog(rows, catalog(look));
    let need = need();
    s.panes.sign_ins.vault = vault;
    let described: Value = serde_json::from_str(DESCRIBE).expect("the recorded describe reads");
    let body = serde_json::to_vec(&described["cases"]["desktop"]["body"]).expect("it encodes");
    crate::panes::sign_ins::connect_samples::described_as(s, std::slice::from_ref(&need), &body);
    let window = s.windows.id_of(crate::state::SCENE);
    if card_setup::open_for(s, window, &need).is_none() {
        return;
    }
    match look {
        Look::Setup => {}
        Look::Filled | Look::Refused => card_setup::fill_in_scene(s, |setup, opening| {
            Form::sample(setup, opening, "1234567890.1234567890", "example")
        }),
        Look::Long => card_setup::fill_in_scene(s, |setup, opening| {
            Form::sample(setup, opening, &format!("client-{TAIL}{TAIL}"), "example")
        }),
        Look::Browser => {
            card_setup::fill_in_scene(s, |setup, opening| {
                Form::sample(setup, opening, "1234567890.1234567890", "example")
            });
            let starts: Value = serde_json::from_str(STARTS).expect("the recorded starts read");
            let reply = serde_json::to_vec(&starts["cases"]["slack_new_id"]["reply"]["body"])
                .expect("the reply encodes");
            card_setup::start_in_scene(s, &reply);
        }
    }
    if matches!(look, Look::Refused | Look::Long) {
        card_setup::refuse_in_scene(s, ReviewRefusal::IdTaken);
    }
}
