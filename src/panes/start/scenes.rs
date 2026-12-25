//! Pictures of the start page, from a computer that only ran setup: no Fonso,
//! the vault's recorded catalog, and Routing's answers as each scene needs
//! them. No scene reads or sends anything.

use alfonso_core::model::{Place, Source};
use alfonso_core::panes::start::First;
use alfonso_core::wire::Link;
use alfonso_core::wire::fleet::IdentityUpdate;
use rune::Tx;
use serde_json::{Value, json};

use crate::shown::{Change, ShownBy};
use crate::source::agent_dialogs::hire::Choices;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("start-nothing", nothing),
    ("start-connected", connected),
    ("start-checking", checking),
    ("start-no-model", no_model),
    ("start-archived", archived),
    ("start-hire", hire),
    ("start-reading", reading),
    ("start-broken", broken),
    ("start-long", long),
];

/// The vault's recorded catalog.
pub(super) fn catalog() -> Value {
    let sample: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/vault-safety-settings-v1/vault-safety-settings.json"
    ))
    .expect("the recorded catalog reads");
    sample["login.providers"]["ask"]["reply"]["body"].clone()
}

/// A row of the vault's list: an AI sign-in, or a key.
pub(super) fn held(id: &str, name: &str, who: Option<&str>, state: &str) -> Value {
    json!({
        "id": id, "incarnation": "one", "kind": if who.is_some() { "account" } else { "api_key" },
        "name": name, "category": "ai_models", "status": {"state": state}, "setup": [],
        "permissions": [], "identity": who, "groups": ["llm-provider"],
    })
}

fn chatgpt() -> Value {
    held("chatgpt:openai", "ChatGPT", Some("ada@example.com"), "ok")
}

fn choices(models: Value) -> Result<Choices, String> {
    let body = json!({"result": {
        "catalog_version": "1", "runner_module": "thalamus-harness", "models": models,
    }});
    alfonso_core::wire::head_model::choices(&body.to_string().into_bytes())
}

fn some() -> Result<Choices, String> {
    choices(json!([{"provider": "openai", "model": "gpt-5.6",
        "service_tiers": ["standard"], "billing": "subscription"}]))
}

fn none() -> Result<Choices, String> {
    choices(json!([]))
}

/// A connected computer with no Fonso and nothing in its vault.
pub(super) fn new_computer(s: &mut App) {
    s.model.source = Source::Live;
    s.model.agents.clear();
    s.model.asks.clear();
    *s.data.link = Link::Connected {
        modules: 25,
        ready: 25,
    };
    s.data.fleet.apply(IdentityUpdate::Listed(Vec::new()));
    s.data.projects.registry =
        serde_json::from_value(json!({"workspaces": [], "projects": []})).ok();
}

fn set(s: &mut App, rows: Vec<Value>, models: [Option<Result<Choices, String>>; 3]) {
    new_computer(s);
    s.windows.scene_mut().gate.look_only();
    super::sign_ins::stand_in(s, rows, catalog(), true);
    let scale = s.creatures.drawn_scale();
    s.data.start.answer_all(models);
    s.data.start.faces.picture(scale);
}

fn nothing(s: &mut App) {
    set(s, Vec::new(), [Some(none()), Some(none()), Some(none())]);
}

fn connected(s: &mut App) {
    set(
        s,
        vec![chatgpt()],
        [Some(some()), Some(none()), Some(none())],
    );
}

fn checking(s: &mut App) {
    set(s, vec![chatgpt()], [None, None, None]);
}

fn no_model(s: &mut App) {
    set(
        s,
        vec![chatgpt()],
        [Some(none()), Some(none()), Some(none())],
    );
}

fn broken(s: &mut App) {
    let row = held(
        "oauth:anthropic",
        "Claude",
        Some("ada@example.com"),
        "needs_sign_in",
    );
    set(s, vec![row], [Some(none()), Some(none()), Some(none())]);
}

/// The vault's list isn't here yet.
fn reading(s: &mut App) {
    set(s, Vec::new(), [None, None, None]);
    s.panes.sign_ins.vault = Default::default();
}

/// Long words wherever a name goes.
fn long(s: &mut App) {
    let who = "ada.lovelace.with.a.very.long.address@analytical-engines.example.com";
    let name = "A provider whose name is far longer than the row it stands in can show";
    let rows = vec![
        held("chatgpt:openai", "ChatGPT", Some(who), "ok"),
        held("oauth:anthropic", "Claude", Some(who), "needs_sign_in"),
        held("apikey:long", name, None, "ok"),
    ];
    set(s, rows, [Some(some()), Some(none()), Some(none())]);
}

pub(super) fn all_archived(s: &mut App) {
    let agent = serde_json::from_value(json!({
        "agentId": "ada", "displayName": "Ada", "tag": "", "labels": [], "role": "head",
    }))
    .expect("a Fonso's identity");
    s.data.fleet.apply(IdentityUpdate::Listed(vec![agent]));
    let place: Place = serde_json::from_value(json!({
        "agent_id": "ada", "status": "archived", "holder_name": null, "archive_id": "file",
        "archived_on": null, "archived_on_name": null, "stale": false, "moving": null,
    }))
    .expect("an archived Fonso's place");
    ShownBy::apply(&mut s.data.places, |places| {
        places.by_agent.insert("ada".into(), place);
        Change::All
    });
}

fn archived(s: &mut App) {
    connected(s);
    all_archived(s);
}

/// New Fonso open over the page, as Personal assistant opens it.
fn hire(s: &mut App) {
    connected(s);
    super::press_first(s, First::Assistant, &mut Tx::default());
    crate::dialog::hire::scenes::answered(s);
    if let Some(models) = s.data.start.choices(0) {
        let package = First::Assistant.persona().package;
        crate::dialog::hire::scenes::from_the_start_page(s, package, models);
    }
    // A picture is one of the first frames, before an entrance has played.
    if let Some(crate::dialog::Dialog::Hire(form)) = &mut *s.windows.scene_mut().dialog {
        form.stand_in_steps();
    }
}
