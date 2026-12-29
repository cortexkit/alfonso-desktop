//! Pictures of start notices in the disconnected sample window.

use rune::Tx;
use serde_json::{Value, json};

use crate::chat::{levels::Level, pane::Chat};
use crate::state::App;

pub(crate) const FLEET: &str = include_str!(
    "../fixtures/fleet-start-status-1225-pretag/fleet-status-v1/response.start-failed.json"
);
pub(crate) const DETAILS: &str =
    include_str!("../fixtures/fleet-start-status-1225-pretag/agent-details-v1/start-failed.json");

pub(crate) fn permanent() -> Value {
    json!({
        "state": "failed", "code": "folder_missing", "retrying": false,
        "causes": [{"code":"hire_folder_missing", "group":"not_found", "values":{"again":"no"}}],
        "text": "Couldn't start its chat: the start folder no longer exists. Retire this Fonso and hire it again."
    })
}

pub(crate) fn pending() -> Value {
    json!({"state": "waiting", "text": "Waiting for its persona to be ready."})
}

pub(crate) fn admission(case: &str) -> Value {
    let samples: Value = serde_json::from_str(include_str!(
        "../fixtures/not-confirmed-here-v1/samples.json"
    ))
    .unwrap();
    samples[format!("details-{case}")]["reply"]["result"]["status"].clone()
}

/// Its persona needs a module, and the card that asks for it is open.
pub(crate) fn needs_permission(card: &str) -> Value {
    json!({
        "state": "waiting", "code": "waiting_for_permission", "card_id": card,
        "text": "This Fonso needs the module key-guard in its chat. Allow it on the card in Approvals."
    })
}

pub(crate) fn prepare(s: &mut App, name: &str) -> Option<String> {
    let id = crate::chat::scenes::show(s)?;
    s.model.agents.iter_mut().find(|agent| agent.id == id)?.name = name.into();
    s.put_chat(
        &id,
        Chat::new(Vec::new(), false, String::new(), Level::Everything),
    );
    Some(id)
}

/// Puts the Fonso `id` in a project that the sample's list of projects has, so
/// that another can be hired there.
pub(crate) fn in_a_project(s: &mut App, id: &str) {
    crate::panes::projects::fill_list(s);
    if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
        agent.project_id = Some("desktop".into());
    }
}

fn show(s: &mut App, name: &str, status: Option<Value>) -> Option<String> {
    let id = prepare(s, name)?;
    in_a_project(s, &id);
    let mut row = serde_json::from_str::<Value>(FLEET).unwrap()["agents"][0].clone();
    row["agentId"] = json!(id);
    if let Some(status) = status {
        row["status"] = status;
    }
    s.data
        .residences
        .rows
        .insert(id.clone(), serde_json::from_value(row).unwrap());
    Some(id)
}

pub(crate) fn failed(s: &mut App) {
    let id = show(s, "Cedar", Some(permanent()));
    // A Fonso whose chat never started has asked nothing.
    s.model.asks.retain(|ask| Some(&ask.agent) != id.as_ref());
}

pub(crate) fn retrying(s: &mut App) {
    show(s, "Cedar", None);
}

pub(crate) fn waiting(s: &mut App) {
    show(s, "Cedar", Some(pending()));
}

pub(crate) fn replaced(s: &mut App) {
    show(s, "Cedar", Some(admission("computer-replaced")));
}

pub(crate) fn admission_pending(s: &mut App) {
    show(s, "Cedar", Some(admission("residence-pending")));
}

pub(crate) fn permission(s: &mut App) {
    let Some(card) = s.model.asks.first().map(|ask| ask.id.clone()) else {
        return;
    };
    show(s, "Cedar", Some(needs_permission(&card)));
}

pub(crate) fn rail(s: &mut App) {
    failed(s);
    *s.windows.scene_mut().rail_open = true;
}

pub(crate) fn fleet(s: &mut App) {
    rail(s);
    s.open_view("Fleet", &mut Tx::default());
}

pub(crate) fn details(s: &mut App) {
    let Some(id) = prepare(s, "Cedar") else {
        return;
    };
    let record: Value = serde_json::from_str(DETAILS).unwrap();
    let (detail, _) =
        alfonso_core::wire::details::details(record["reply"].to_string().as_bytes()).unwrap();
    s.data.residences.rows.remove(&id);
    s.data.details.by_agent.insert(id.clone(), detail);
    crate::dialog::details::open(s, &id, &mut Tx::default());
}

pub(crate) fn long(s: &mut App) {
    let name = "CedarOfTheNorthObservatoryWithAnUnusuallyLongAndUnbrokenName";
    show(s, name, Some(permanent()));
    *s.windows.scene_mut().rail_open = true;
}
