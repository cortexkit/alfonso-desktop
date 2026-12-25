//! Add a sign-in with the person's own OAuth app. These scenes show
//! Google Workspace's setup as the list's Continue opens it, filled
//! in, refused, and with long words; the browser step that follows; the
//! same setup body for Slack, which only these pictures show (Slack's first
//! sign-in is made from Catalog); and the list with Slack picked. The
//! vault's catalog is the recorded `login.providers` reply that marks the
//! two services as needing the person's own app; no scene installs a
//! route, and the window only looks.

use alfonso_core::sign_ins::state::ReviewRefusal;
use serde_json::{Value, json};

use super::super::add::setup::Setup as AddSetup;
use super::super::add::{Pick, Picker, open_in_scene};
use super::super::personal::{Form, Setup};
use super::{Preview, State, TITLE, inventory_with_catalog};
use crate::state::App;

const GOOGLE: &str = "oauth:google-workspace";
const SLACK: &str = "oauth:slack";
const TAIL: &str = "LongUnbrokenNameToCheckThatTheControlsStillHaveRoom";

/// What a scene shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    /// Google Workspace's setup as the list's Continue opens it.
    Google,
    /// The same with made-up values typed, so Continue is on.
    GoogleFilled,
    /// The same after the vault said this sign-in is already saved.
    GoogleRefused,
    /// Long words in the title and in a typed value, with a refusal.
    GoogleLong,
    /// The step the vault's answer opens: finish in the browser.
    GoogleBrowser,
    /// Slack's setup body, as only these pictures show it.
    Slack,
    /// The list with Slack picked, saying where its first sign-in is made.
    SlackPicked,
}

/// The recorded catalog that marks Google Workspace and Slack as signing in
/// with the person's own app, as the desktop's route reads it.
fn catalog(look: Look) -> Value {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/login-providers-own-client-v1/login-providers.json"
    ))
    .expect("the own-client providers sample reads");
    let mut catalog = sample["cases"]["desktop"]["body"].clone();
    if look == Look::GoogleLong
        && let Some(google) = catalog["result"]["providers"]
            .as_array_mut()
            .and_then(|providers| providers.iter_mut().find(|entry| entry["id"] == GOOGLE))
    {
        google["display_name"] = json!(format!("Google Workspace{TAIL}{TAIL}"));
    }
    catalog
}

pub(super) fn show(s: &mut App, look: Look) {
    s.windows.scene_mut().gate.look_only();
    let place = s
        .views()
        .iter()
        .find(|view| view.template_name() == TITLE)
        .expect("Sign-ins & keys is a place")
        .id
        .clone();
    s.show_view(&place);
    let (vault, _) =
        inventory_with_catalog(super::gateway::rows(Preview::AddDialog), catalog(look));
    let (query, id, setup) = match look {
        Look::Slack | Look::SlackPicked => ("Slack", SLACK, Setup::Slack),
        _ => ("Google", GOOGLE, Setup::Google),
    };
    let entry = vault
        .providers()
        .and_then(|providers| providers.iter().find(|entry| entry.id == id))
        .expect("the recorded catalog lists the entry")
        .clone();
    let mut picker = Picker::scene(query, Some(Pick::Provider(id.into())), false);
    // A scene's list never ends the flow by itself: the step pictured
    // stands in for a sign-in the vault isn't running.
    picker.continued = false;
    let mut form = match look {
        Look::GoogleFilled => Form::sample(setup, 1, "example-client.apps.example", "example"),
        Look::GoogleLong => Form::sample(setup, 1, &format!("client-{TAIL}{TAIL}"), "example"),
        _ => Form::new(setup, 1),
    };
    if matches!(look, Look::GoogleRefused | Look::GoogleLong) {
        form.refused(ReviewRefusal::IdTaken);
    }
    let shows_setup = !matches!(look, Look::GoogleBrowser | Look::SlackPicked);
    *s.panes.sign_ins = State {
        vault,
        add: Some(picker),
        setup: shows_setup.then_some(AddSetup {
            entry,
            label: None,
            form,
        }),
        preview: Some(if look == Look::GoogleBrowser {
            Preview::AddPersonalBrowserStep
        } else {
            Preview::AddDialog
        }),
        ..State::default()
    };
    open_in_scene(s);
}
