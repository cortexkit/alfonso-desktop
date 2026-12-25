//! Magic Context's settings schema with per-project maintenance (the tag
//! `mc-settings-project-v1`, pinned in
//! `fixtures/settings-census/magic-context-project-v1`) drawn in a window
//! at Everywhere, the stack-wide level: the choice of which projects get
//! nightly maintenance, the page of each project's own settings, its Add,
//! and a saved file that still holds the two settings the schema dropped.
//! The words each check meets are printed as well as asserted, so a run
//! with `--nocapture` records exactly what the window shows.

use alfonso_core::gate::Gate;
use alfonso_core::panes::settings::editing;
use alfonso_core::wire::settings::{EditAction, Schema, Status};
use serde_json::{Value, json};

use super::edits::{
    action_at, enter, sheet_name, sheet_open, sheet_ready, type_over, value, wait_for,
};
use super::*;

const MODULE: &str = "magic-context";
const DEFAULT_CHOICE: &str = "/dreamer/maintenance_default";
const PROJECTS: &str = "/dreamer/project_settings";
const PROJECT: &str = "pj-0123456789abcdef";
const ENTRY: &str = "/dreamer/project_settings/pj-0123456789abcdef";
const MAINTENANCE: &str = "/dreamer/project_settings/pj-0123456789abcdef/maintenance";

fn schema() -> Schema {
    let raw: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/settings-census/magic-context-project-v1/settings-schema.json"
    ))
    .unwrap();
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": MODULE, "schema_digest": "mc-settings-project-v1", "schema": raw
        }))
        .unwrap(),
    )
    .unwrap()
}

/// The user file as saved before Magic Context's startup converter runs:
/// one project's maintenance on with its `main` branch, and the two
/// settings the schema no longer declares.
fn user_document() -> Value {
    json!({"dreamer": {
        "project_settings": {PROJECT: {"maintenance": "on", "branches": ["main"]}},
        "projects": {"kind": "listed", "projects": [PROJECT]},
        "branches": {PROJECT: ["main"]}
    }})
}

/// Magic Context's page at Everywhere, the module managed through
/// CortexKit's settings, read through `user` with each key of the map
/// sourced from the user file.
fn live(user: Value) -> Runtime<App> {
    let mut rt = window();
    let install = move |s: &mut App| {
        let (schema, mut show) = sample::with_user(schema(), user.clone());
        let names: Vec<String> = user
            .pointer(PROJECTS)
            .and_then(Value::as_object)
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        for name in names {
            show.sources
                .insert(editing::join(PROJECTS, &name), "user".into());
        }
        sample::install(s, (schema, show));
    };
    rt.update(|s, _| {
        linked(s);
        sample::setup(s, Page::Module(MODULE.into()));
        // The sample roster lists Magic Context as not yet on CortexKit's
        // settings, whose page shows only a note; these checks read the
        // page it has once it is.
        if let Some(Ok(modules)) = s.data.settings.modules.as_mut() {
            for row in modules
                .modules
                .iter_mut()
                .filter(|row| row.module_id == MODULE)
            {
                row.gated = true;
                row.status = Status::Adopted;
            }
        }
        install(s);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 4);
    rt.update(|s, _| {
        install(s);
        s.settings_reads.calls.as_mut().unwrap().clear();
    });
    settle(&mut rt, 4);
    rt
}

fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect()
}

fn shows_exactly(rt: &Runtime<App>, words: &str) -> bool {
    texts(rt).iter().any(|text| text == words)
}

fn label_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.label)
}

fn held(rt: &Runtime<App>) -> usize {
    rt.state
        .data
        .settings
        .drafts
        .get(&DraftKey::new(MODULE, Level::User))
        .map_or(0, |draft| draft.held().len())
}

/// The stack page shows which projects get maintenance under its title,
/// its value in the module's words, and a menu of the two choices.
#[test]
fn settings_mc_project_stack_choice_shows_its_titled_values() {
    let mut rt = live(user_document());
    let pane = pane_id(&rt.state);
    rt.update(|_, tx| {
        tx.scroll_into_view_in(scroll(pane, "page"), fields::row_key(pane, DEFAULT_CHOICE));
    });
    let control = value(&rt, DEFAULT_CHOICE);
    wait_for(&mut rt, |rt| rect_of(rt, &control).is_some());
    assert!(shows_exactly(&rt, "Nightly maintenance for projects"));
    assert!(shows_exactly(&rt, "Every project with chats"));
    eprintln!(
        "stack page: control label {:?}; the other choice shows before the menu opens: {}",
        label_of(&rt, &control),
        shows_exactly(&rt, "Only projects switched on")
    );
    enter(&mut rt, &control);
    wait_for(&mut rt, |rt| rt.state.windows.first().menu.is_some());
    assert!(shows_exactly(&rt, "Only projects switched on"));
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    assert_eq!(
        action_at(&rt, DEFAULT_CHOICE),
        Some(EditAction::Set(json!("listed")))
    );
}

/// The per-project map's page lists the saved project by its id; opened,
/// its maintenance reads On and its branches read main; the choice changes
/// and the entry comes out with its own button.
#[test]
fn settings_mc_project_entry_shows_changes_and_removes() {
    let mut rt = live(user_document());
    let pane = pane_id(&rt.state);
    rt.update(|s, tx| go(s, pane, Page::Values(MODULE.into(), PROJECTS.into()), tx));
    settle(&mut rt, 4);
    let entry = value(&rt, ENTRY);
    wait_for(&mut rt, |rt| rect_of(rt, &entry).is_some());
    assert!(shows_exactly(&rt, PROJECT));
    enter(&mut rt, &entry);
    let maintenance = value(&rt, MAINTENANCE);
    wait_for(&mut rt, |rt| rect_of(rt, &maintenance).is_some());
    assert!(shows_exactly(&rt, "Nightly maintenance"));
    assert!(shows_exactly(&rt, "On"));
    assert!(shows_exactly(&rt, "Other live branches"));
    assert!(shows_exactly(&rt, "main"));
    eprintln!(
        "map page: entry label {:?}, maintenance label {:?}, words {:?}",
        label_of(&rt, &entry),
        label_of(&rt, &maintenance),
        texts(&rt)
    );
    enter(&mut rt, &maintenance);
    wait_for(&mut rt, |rt| rt.state.windows.first().menu.is_some());
    assert!(shows_exactly(&rt, "Follow the stack setting"));
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    assert_eq!(
        action_at(&rt, MAINTENANCE),
        Some(EditAction::Set(json!("off")))
    );
    let remove = format!("settings-remove-{pane}-{ENTRY}");
    wait_for(&mut rt, |rt| rect_of(rt, &remove).is_some());
    eprintln!("remove button label {:?}", label_of(&rt, &remove));
    enter(&mut rt, &remove);
    wait_for(&mut rt, |rt| {
        action_at(rt, ENTRY) == Some(EditAction::Remove)
    });
    wait_for(&mut rt, |rt| rect_of(rt, &entry).is_none());
}

/// Add on the per-project map opens the Add sheet with a box for a name.
/// A name that isn't a project id is refused on the sheet, with nothing
/// held for the plan; a project id adds the entry.
#[test]
fn settings_mc_project_add_offers_a_name_box_and_refuses_other_names() {
    let mut rt = live(user_document());
    let pane = pane_id(&rt.state);
    rt.update(|s, tx| go(s, pane, Page::Values(MODULE.into(), PROJECTS.into()), tx));
    settle(&mut rt, 4);
    let add = value(&rt, PROJECTS);
    wait_for(&mut rt, |rt| rect_of(rt, &add).is_some());
    assert!(shows_exactly(&rt, editing::sheet_view::OPEN));
    eprintln!("add: control label {:?}", label_of(&rt, &add));
    enter(&mut rt, &add);
    let name = sheet_name(&mut rt);
    assert!(sheet_open(&rt), "Add opens the sheet");
    assert_eq!(held(&rt), 0, "opening the sheet holds nothing");
    type_over(&mut rt, &name, "my-project");
    push(&mut rt, Key::Enter);
    let refusal = "This setting doesn't take that name. Names look like pj-0123456789abcdef.";
    wait_for(&mut rt, |rt| shows_exactly(rt, refusal));
    assert!(sheet_open(&rt), "a refused name keeps the sheet open");
    assert_eq!(held(&rt), 0, "a refused name reaches no plan");
    type_over(&mut rt, &name, "pj-fedcba9876543210");
    wait_for(&mut rt, sheet_ready);
    push(&mut rt, Key::Enter);
    let added = "/dreamer/project_settings/pj-fedcba9876543210";
    wait_for(&mut rt, |rt| action_at(rt, added).is_some());
    assert!(!sheet_open(&rt), "Add closes the sheet");
    eprintln!(
        "add: refusal {refusal:?}; added {:?}",
        action_at(&rt, added)
    );
}
