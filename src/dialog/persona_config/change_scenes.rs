//! Pictures of the Abilities tab on a computer where a Fonso can be let make
//! changes, one per state: Calendar on for reading alone, with the tick for
//! changes empty; the tick just set, so Save names this computer's check; the
//! tick just taken away, so Save doesn't; Reminders with changes on; the
//! access saved without the changes asked for; and a long name in every place
//! one goes. The lists are Browser and Computer Use's recorded
//! `ability-changes-v1-1223d` samples; what each ability may reach is its
//! pinned `ability-access-v8` sample with other lists written over it. Nothing
//! is read or sent.

use std::collections::BTreeMap;

use alfonso_core::panes::persona_config::abilities::{Abilities, ChoicesRead};
use alfonso_core::wire::ability_access::{self, Ability, Choices, State};
use serde_json::{Value, json};

use super::ability_scenes::{CALENDAR, over, page_with, reply};
use super::scenes::opened;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("persona-config-changes-off", off),
    ("persona-config-changes-set", set),
    ("persona-config-changes-taken", taken),
    ("persona-config-changes-reminders", reminders),
    ("persona-config-changes-only-reading", only_reading),
    ("persona-config-changes-long", long),
];

pub(crate) const REMINDERS: &str = "@cortexkit/ability-reminders";

/// The recorded reply `case` of `settings-list.json`.
pub(crate) fn list_reply(case: &str) -> Value {
    recorded(
        include_str!("../../../fixtures/ability-changes-v1-1223d-pretag/settings-list.json"),
        case,
    )
}

/// The recorded reply `case` of `settings-save.json`.
pub(crate) fn save_reply(case: &str) -> Value {
    recorded(
        include_str!("../../../fixtures/ability-changes-v1-1223d-pretag/settings-save.json"),
        case,
    )
}

fn recorded(file: &str, case: &str) -> Value {
    let all: Vec<Value> = serde_json::from_str(file).expect("the recorded samples are JSON");
    all.into_iter()
        .find(|sample| sample["case"] == case)
        .unwrap_or_else(|| panic!("no recorded sample {case}"))["reply"]
        .take()
}

fn abilities(reply: &Value) -> Vec<Ability> {
    ability_access::listed(reply.to_string().as_bytes()).expect("the recorded list decodes")
}

/// Choices with one list `key` called `label`, of `options`, each with its
/// account, of which the ones marked are saved.
fn choices(key: &str, label: &str, noun: &str, options: &[(&str, &str, bool)]) -> Choices {
    let mut read: Value = serde_json::from_str(reply("choices.granted")).unwrap();
    let result = &mut read["result"];
    let section = &mut result["sections"][0];
    section["key"] = json!(key);
    section["label"] = json!(label);
    section["item_noun"] = json!(noun);
    (section["min"], section["max"]) = (json!(1), json!(64));
    section["options"] = options
        .iter()
        .map(|(name, account, _)| json!({"id": name, "label": name, "detail": account}))
        .collect();
    let picked: Vec<&str> = options
        .iter()
        .filter(|(_, _, picked)| *picked)
        .map(|(name, _, _)| *name)
        .collect();
    result["picks"] = json!({ key: picked });
    ability_access::chosen(read.to_string().as_bytes()).expect("the choices decode")
}

fn calendars() -> Choices {
    choices(
        "calendar",
        "Calendars",
        "calendar",
        &[
            ("Private", "iCloud", true),
            ("Team", "iCloud", true),
            ("Holidays", "Subscribed", false),
        ],
    )
}

/// The page over `list`, with `ability` on and its lists open. The Fonso is
/// called `name`.
fn page(s: &mut App, name: &str, list: &[Ability], ability: &str, choices: Choices) {
    let held = BTreeMap::from([(ability.to_owned(), ChoicesRead::Read(choices))]);
    page_with(s, list.to_vec(), held);
    let id = opened(s).agent.clone().expect("the page is a Fonso's");
    if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
        agent.name = name.to_owned();
    }
    super::ability_scenes::open_row(s, list, ability);
}

fn draft(s: &mut App) -> &mut Abilities {
    &mut opened(s).abilities
}

fn calendar(s: &mut App, case: &str) -> Vec<Ability> {
    let list = abilities(&list_reply(case));
    page(s, "Ada", &list, CALENDAR, calendars());
    list
}

fn off(s: &mut App) {
    calendar(s, "reading only");
}

fn set(s: &mut App) {
    let list = calendar(s, "reading only");
    draft(s).toggle_changes(&list, CALENDAR);
}

fn taken(s: &mut App) {
    let list = calendar(s, "changes on");
    draft(s).toggle_changes(&list, CALENDAR);
}

fn reminders(s: &mut App) {
    let mut list = abilities(&list_reply("supported without a grant"));
    let row = list
        .iter_mut()
        .find(|row| row.ability == REMINDERS)
        .expect("the recorded list has Reminders");
    (row.state, row.changes) = (State::Granted, Some(true));
    let lists = choices(
        "list",
        "Lists",
        "list",
        &[
            ("Groceries", "iCloud", true),
            ("Home", "iCloud", true),
            ("Work", "Exchange", false),
        ],
    );
    page(s, "Ada", &list, REMINDERS, lists);
}

/// Saved with changes asked for, and only the access could be.
fn only_reading(s: &mut App) {
    let list = calendar(s, "reading only");
    let held = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(calendars()))]);
    let draft = draft(s);
    draft.toggle_changes(&list, CALENDAR);
    let changes = draft.changes(&over(&list, &held));
    draft.start(&changes);
    let answer = save_reply("the access is saved but changes stay off");
    let may = answer["result"]["changes"].as_bool();
    draft.granted_after(&changes[0], may, 0);
}

fn long(s: &mut App) {
    let list = abilities(&list_reply("changes on"));
    let word = "AdaOfTheNorthernFieldStation".repeat(5);
    page(s, &word, &list, CALENDAR, calendars());
}
