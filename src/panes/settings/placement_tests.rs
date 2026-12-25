//! Where a setting's row stands on a module's page, in a window: a group
//! that holds one setting and adds nothing of its own is drawn as that
//! setting's row, changed at the setting's own pointer and reached by the
//! keyboard and a search under either pointer; a group that owns anything
//! keeps its heading; and a setting only a project can change has a row
//! only on a project's page, while a search under Everywhere leads to a
//! project through the scope picker. The groups are Spec campaigns'
//! Verification, Worker checkouts' Dependencies and Skill search, in Agent
//! Coordination's words.

use alfonso_core::gate::Gate;
use alfonso_core::panes::settings::depth::Depth;
use alfonso_core::panes::settings::levels::{Half, Read};
use alfonso_core::wire::settings::{EditAction, Schema, plan_request};
use serde_json::{Value, json};

use super::edits::{action_at, enter, focus, value, wait_for};
use super::nested::label_of;
use super::*;
use crate::source::settings_reads::{Driver, take_registry, take_schema, take_shows};

const MODULE: &str = sample::READER;
const PROJECT: &str = "p-reader";
const VERIFICATION: &str = "/athena/rigor";
const CEILING: &str = "/athena/rigor/user_ceiling";
const HYDRATE: &str = "/worktrees/hydrate";
const COPY: &str = "/worktrees/hydrate/enabled";
const SEMANTIC: &str = "/knowhow/semantic_ranking";
const RELEASE: &str = "/release_branches";

fn every() -> Value {
    json!(["user", "workspace", "project"])
}

/// Spec campaigns' Verification, Worker checkouts' Dependencies and Skill
/// search with the settings around them, and the
/// groups that keep their headings: one whose levels leave out projects,
/// one shown only while a switch is on, a deprecated one, and one of two.
fn schema() -> Schema {
    let properties = json!({
        "athena": {
            "type": "object", "title": "Spec campaigns", "x-ck-order": 60,
            "description": "Set the most verification a new campaign can require.",
            "x-ck-apply": "live", "x-ck-layers": every(), "x-ck-level": "advanced",
            "properties": {"rigor": {
                "type": "object", "title": "Verification", "x-ck-order": 10,
                "description": "A campaign can use fewer checks than this limit.",
                "default": {"user_ceiling": "r2"},
                "x-ck-apply": "live", "x-ck-layers": every(), "x-ck-level": "advanced",
                "properties": {"user_ceiling": {
                    "type": "string", "title": "Maximum verification", "default": "r2",
                    "description": "Check each part after it is merged, or also review the complete result before closing the campaign.",
                    "oneOf": [
                        {"const": "r1", "title": "No extra checks"},
                        {"const": "r2", "title": "Check each part"},
                        {"const": "r3", "title": "Check each part and the complete result"}
                    ],
                    "x-ck-apply": "live", "x-ck-layers": every(), "x-ck-level": "advanced",
                    "x-ck-order": 10
                }}
            }}
        },
        "worktrees": {
            "type": "object", "title": "Worker checkouts", "x-ck-order": 50,
            "description": "Each coding worker gets a separate copy of the repository.",
            "x-ck-apply": "live", "x-ck-layers": every(), "x-ck-level": "advanced",
            "properties": {
                "root": {
                    "type": "string", "title": "Checkout folder", "x-ck-order": 10,
                    "description": "Leave blank to use the default data folder on this computer.",
                    "x-ck-layers": ["user"], "x-ck-level": "advanced"
                },
                "hydrate": {
                    "type": "object", "title": "Dependencies", "x-ck-order": 20,
                    "description": "Reuse files from the original checkout.",
                    "x-ck-apply": "live", "x-ck-layers": every(), "x-ck-level": "expert",
                    "properties": {"enabled": {
                        "type": "boolean", "title": "Copy local dependencies", "default": true,
                        "description": "Copy dependencies and the files listed in .worktreeinclude so workers can skip reinstalling them.",
                        "x-ck-apply": "live", "x-ck-layers": every(), "x-ck-level": "expert",
                        "x-ck-order": 10, "x-ck-required": false
                    }}
                },
                "prepare": {
                    "type": "array", "title": "Setup commands", "x-ck-order": 30,
                    "items": {"type": "string"},
                    "x-ck-layers": every(), "x-ck-level": "expert"
                },
                "cleanup": {
                    "type": "object", "title": "Disk space", "x-ck-order": 60,
                    "x-ck-layers": ["user"], "x-ck-level": "expert",
                    "properties": {
                        "build_output": {
                            "type": "object", "title": "Generated files", "x-ck-order": 20,
                            "x-ck-layers": ["user"], "x-ck-level": "expert",
                            "properties": {"enabled": {
                                "type": "boolean", "x-ck-order": 10, "default": false,
                                "title": "Delete finished workers’ build output",
                                "x-ck-layers": ["user"], "x-ck-level": "expert"
                            }}
                        },
                        "inactive_minutes": {
                            "type": "number", "x-ck-order": 10,
                            "title": "Remove inactive checkouts after (minutes)",
                            "x-ck-layers": ["user"], "x-ck-level": "expert"
                        }
                    }
                }
            }
        },
        "knowhow": {
            "type": "object", "title": "Skill search", "x-ck-order": 80,
            "description": "Fonsos can find skills by matching words and meaning.",
            "x-ck-apply": "live", "x-ck-layers": ["user", "project"], "x-ck-level": "advanced",
            "properties": {
                "provider": {
                    "type": "string", "title": "Search by meaning", "x-ck-order": 10,
                    "default": "synapse",
                    "oneOf": [
                        {"const": "synapse", "title": "Local AI Engine (Synapse)"},
                        {"const": "off", "title": "Off"}
                    ],
                    "x-ck-layers": ["user"], "x-ck-level": "advanced"
                },
                "semantic_ranking": {
                    "type": "boolean", "title": "Use meaning-based search", "x-ck-order": 20,
                    "default": true,
                    "description": "Turn off to keep this project’s searches and skill text out of the embedding service.",
                    "x-ck-layers": ["project"], "x-ck-level": "advanced"
                }
            }
        },
        "kept": {
            "type": "object", "title": "Kept groups", "x-ck-order": 90,
            "x-ck-level": "advanced",
            "properties": {
                "on": {"type": "boolean", "title": "Hours on", "default": true, "x-ck-order": 5},
                "limit": {
                    "type": "object", "title": "Workspace limit", "x-ck-order": 10,
                    "x-ck-layers": ["user", "workspace"],
                    "properties": {"most": {"type": "integer", "title": "Most at once"}}
                },
                "when": {
                    "type": "object", "title": "Hours while on", "x-ck-order": 20,
                    "x-ck-shown-when": {"setting": "/kept/on", "equals": true},
                    "properties": {"hours": {"type": "integer", "title": "Hours"}}
                },
                "old": {
                    "type": "object", "title": "Old group", "x-ck-order": 30, "deprecated": true,
                    "properties": {"value": {"type": "integer", "title": "Old value"}}
                }
            }
        },
        "release_branches": {
            "type": "array", "title": "Release branches", "x-ck-order": 140,
            "items": {"type": "string"}, "default": ["main"],
            "x-ck-layers": ["project"], "x-ck-level": "advanced"
        }
    });
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": MODULE, "schema_digest": "placement",
            "schema": {"type": "object", "properties": properties}
        }))
        .unwrap(),
    )
    .unwrap()
}

fn project() -> Level {
    Level::Project(PROJECT.into())
}

fn at(level: Level) -> DraftKey {
    DraftKey::new(MODULE, level)
}

/// One project, in one workspace.
fn registry() -> Value {
    json!({
        "workspaces": [{"workspaceId": "w-reader", "name": "Workshop"}],
        "projects": [{"projectId": PROJECT, "workspaceId": "w-reader", "name": "Reader project"}]
    })
}

/// The module's settings as `make` declares them, as the project reads
/// them, with the workspace's above.
fn install_project(s: &mut App, make: fn() -> Schema) {
    let (schema, mut shown) = sample::with_defaults(make());
    shown.project_id = Some(PROJECT.into());
    shown.through = None;
    let mut above = shown.clone();
    above.through = Some("workspace".into());
    s.data.settings.schemas.insert(MODULE.into(), Ok(schema));
    Driver::sample_shows(&mut s.data, &at(project()), shown, above);
}

/// The settings `make` declares, read at Everywhere and, when `warm`, in
/// the project too.
fn install(s: &mut App, make: fn() -> Schema, warm: bool) {
    sample::install(s, sample::with_defaults(make()));
    if warm {
        install_project(s, make);
    }
}

/// The module's page at Everywhere, the switch at `depth`.
fn live(depth: Depth, warm: bool) -> Runtime<App> {
    live_with(schema, depth, warm)
}

/// The module's page at Everywhere with the settings `make` declares.
fn live_with(make: fn() -> Schema, depth: Depth, warm: bool) -> Runtime<App> {
    let mut rt = window();
    rt.update(|s, _| {
        linked(s);
        sample::setup(s, Page::Module(MODULE.into()));
        install(s, make, warm);
        s.panes.settings.depth = Some(depth);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        take_registry(
            &mut s.data,
            Some(serde_json::from_value(registry()).unwrap()),
        );
    });
    settle(&mut rt, 4);
    rt.update(|s, _| {
        install(s, make, warm);
        s.settings_reads.calls.as_mut().unwrap().clear();
    });
    settle(&mut rt, 4);
    rt
}

/// The window moves to `level` by the scope picker's own step, and the
/// settings it reads there arrive.
fn move_to(rt: &mut Runtime<App>, level: Level) {
    let pane = pane_id(&rt.state);
    rt.update(|s, tx| select_level(s, pane, level, tx));
    settle(rt, 4);
    rt.update(|s, _| install(s, schema, true));
    settle(rt, 4);
}

/// Whether the window draws exactly `words` somewhere.
fn says(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn drawn(rt: &Runtime<App>, key: &str) -> bool {
    rect_of(rt, key).is_some()
}

fn row(rt: &Runtime<App>, path: &str) -> String {
    fields::row_key(pane_id(&rt.state), path)
}

/// What the draft at `level` would send for review, as `config.plan`
/// writes its edits.
fn edits(rt: &Runtime<App>, level: Level) -> Value {
    rt.state
        .data
        .settings
        .drafts
        .get(&at(level))
        .map_or(Value::Null, |draft| {
            plan_request(draft.held(), std::collections::BTreeMap::new())["edits"].clone()
        })
}

/// Empties the search box and types `words` into it.
fn search_for(rt: &mut Runtime<App>, words: &str) {
    let search = search_key(pane_id(&rt.state));
    focus(rt, &search);
    press(
        rt,
        Key::Command('a'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    for letter in words.chars() {
        push(rt, Key::Text(letter.to_string()));
    }
    wait_for(rt, |rt| {
        drawn(
            rt,
            &crate::panes::settings::pages::list_key(pane_id(&rt.state), "search"),
        )
    });
}

/// Verification and Dependencies at Everywhere: each draws its one
/// setting's row with that setting's title, its words followed by the
/// group's, and its own control and source; the group's key stays around
/// the row. A group of two keeps its heading and draws its members, the
/// one of them that is a group of one as that setting's row. Changes act
/// at the setting's own pointer, and only there.
#[test]
fn settings_a_group_of_one_setting_is_that_setting_s_row() {
    let mut rt = live(Depth::Expert, true);
    let ceiling = value(&rt, CEILING);
    wait_for(&mut rt, |rt| drawn(rt, &ceiling));
    for path in [VERIFICATION, CEILING, HYDRATE, COPY] {
        assert!(drawn(&rt, &row(&rt, path)), "{path} has its row key");
    }
    for gone in ["Verification", "Dependencies", "Generated files"] {
        assert!(!says(&rt, gone), "{gone} still has a heading");
    }
    assert!(says(
        &rt,
        "Check each part after it is merged, or also review the complete result before \
         closing the campaign. A campaign can use fewer checks than this limit."
    ));
    assert!(says(
        &rt,
        "Copy dependencies and the files listed in .worktreeinclude so workers can skip \
         reinstalling them. Reuse files from the original checkout."
    ));
    assert_eq!(
        label_of(&rt, &row(&rt, CEILING)).as_deref(),
        Some("Maximum verification")
    );
    assert_eq!(
        label_of(&rt, &row(&rt, COPY)).as_deref(),
        Some("Copy local dependencies")
    );
    // Disk space holds two settings and keeps its heading; its group of one
    // is drawn as its setting inside it.
    assert!(says(&rt, "Disk space"));
    assert!(says(&rt, "Delete finished workers’ build output"));
    for path in [
        "/worktrees/cleanup/build_output",
        "/worktrees/cleanup/build_output/enabled",
    ] {
        assert!(drawn(&rt, &row(&rt, path)), "{path} has its row key");
    }
    assert!(drawn(
        &rt,
        &value(&rt, "/worktrees/cleanup/build_output/enabled")
    ));
    assert!(drawn(
        &rt,
        &value(&rt, "/worktrees/cleanup/inactive_minutes")
    ));

    // The menu and the switch change the setting itself.
    enter(&mut rt, &ceiling);
    wait_for(&mut rt, |rt| rt.state.windows.first().menu.is_some());
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    assert_eq!(action_at(&rt, CEILING), Some(EditAction::Set(json!("r3"))));
    let copy = value(&rt, COPY);
    enter(&mut rt, &copy);
    assert_eq!(action_at(&rt, COPY), Some(EditAction::Set(json!(false))));
    assert_eq!(
        edits(&rt, Level::User),
        json!([
            {"layer": "user", "module_id": MODULE, "path": CEILING, "set": "r3"},
            {"layer": "user", "module_id": MODULE, "path": COPY, "set": false}
        ])
    );
    // The changed setting's own arrow puts its default back.
    let pane = pane_id(&rt.state);
    let arrow = fields::ResetTarget {
        key: at(Level::User),
        pane,
        path: CEILING.into(),
    }
    .anchor();
    wait_for(&mut rt, |rt| drawn(rt, &arrow));
    assert!(
        label_of(&rt, &arrow).is_some_and(|label| label.starts_with("Maximum verification. ")),
        "{:?}",
        label_of(&rt, &arrow)
    );
    enter(&mut rt, &arrow);
    assert_ne!(action_at(&rt, CEILING), Some(EditAction::Set(json!("r3"))));
    assert_eq!(action_at(&rt, VERIFICATION), None);
}

/// The keyboard's pick and a search reach a group drawn as its one
/// setting's row under either pointer: Return on the picked row puts the
/// keyboard on the setting's control, and a search for the group's title
/// at Simple reveals the row with its control, as one for the setting's
/// title does.
#[test]
fn settings_the_keyboard_and_a_search_reach_a_group_of_one_under_either_pointer() {
    let mut rt = live(Depth::Expert, true);
    let pane = pane_id(&rt.state);
    let ceiling = value(&rt, CEILING);
    wait_for(&mut rt, |rt| drawn(rt, &ceiling));
    let picks: Vec<String> =
        crate::panes::settings::pages::pick_rows(&rt.state, crate::state::FIRST)
            .iter()
            .map(|row| row.path().to_owned())
            .collect();
    assert!(picks.iter().any(|path| path == VERIFICATION), "{picks:?}");
    assert!(!picks.iter().any(|path| path == CEILING), "{picks:?}");
    focus(&mut rt, &crate::holder::pane_key(pane));
    let at_row = |rt: &Runtime<App>| {
        rt.state
            .windows
            .first()
            .panes
            .settings
            .anchor
            .as_ref()
            .map(|anchor| anchor.path.clone())
    };
    for _ in 0..picks.len() {
        if at_row(&rt).as_deref() == Some(VERIFICATION) {
            break;
        }
        push(&mut rt, Key::Down);
    }
    assert_eq!(at_row(&rt).as_deref(), Some(VERIFICATION));
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| focused(rt, &ceiling));

    let mut rt = live(Depth::Simple, true);
    let ceiling = value(&rt, CEILING);
    assert!(!drawn(&rt, &ceiling), "Simple leaves Verification out");
    search_for(&mut rt, "verification");
    open_match(&mut rt, VERIFICATION);
    wait_for(&mut rt, |rt| drawn(rt, &ceiling));
    assert_eq!(page(&rt), Page::Module(MODULE.into()));
    assert_eq!(
        rt.state
            .windows
            .first()
            .panes
            .settings
            .reveal
            .as_ref()
            .map(|r| r.path.as_str()),
        Some(VERIFICATION),
        "the group's own match led here"
    );
    assert!(drawn(&rt, &row(&rt, VERIFICATION)));
    assert!(says(&rt, "Maximum verification"));
    assert!(!says(&rt, "Verification"));
    // The revealed setting takes a press at Simple.
    enter(&mut rt, &ceiling);
    wait_for(&mut rt, |rt| rt.state.windows.first().menu.is_some());
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    assert_eq!(action_at(&rt, CEILING), Some(EditAction::Set(json!("r3"))));

    let mut rt = live(Depth::Simple, true);
    let ceiling = value(&rt, CEILING);
    search_for(&mut rt, "maximum verification");
    open_match(&mut rt, CEILING);
    wait_for(&mut rt, |rt| focused(rt, &ceiling));
}

fn page(rt: &Runtime<App>) -> Page {
    rt.state.windows.first().panes.settings.page.clone()
}

/// Where the search's match of this module's setting at `path` stands
/// among its matches.
fn match_of(rt: &Runtime<App>, path: &str) -> usize {
    let window = rt.state.windows.id_of(crate::state::FIRST);
    let (results, _) = search_page::results(&rt.state, window).expect("the search shows");
    let goal = alfonso_core::panes::settings::search::Goal::Setting {
        module: MODULE.into(),
        path: path.into(),
    };
    results
        .found
        .iter()
        .position(|found| found.goal == goal)
        .unwrap_or_else(|| panic!("the search finds {path}"))
}

/// A press on the search's match of the setting at `path`.
fn open_match(rt: &mut Runtime<App>, path: &str) {
    let key = pick_key(pane_id(&rt.state), match_of(rt, path));
    wait_for(rt, |rt| drawn(rt, &key));
    let at = rect_of(rt, &key).unwrap();
    click(rt, at);
    settle(rt, 3);
}

/// A group that owns anything keeps its heading and inner card: one that
/// can't be changed at the level shown says why, one shown only while a
/// switch is on, a deprecated one, one that needs what this computer lacks,
/// and a group of two. The group of one beside them, which says nothing of
/// its own, is drawn as its setting.
#[test]
fn settings_a_group_that_owns_anything_keeps_its_heading() {
    let mut rt = live(Depth::Expert, true);
    wait_for(&mut rt, |rt| drawn(rt, &value(rt, "/kept/limit/most")));
    // At Everywhere the limit says nothing of its own.
    assert!(!says(&rt, "Workspace limit"));
    for kept in ["Hours while on", "Old group", "Disk space"] {
        assert!(says(&rt, kept), "{kept} lost its heading");
    }
    assert!(says(&rt, "Deprecated"));
    assert!(drawn(&rt, &value(&rt, "/kept/when/hours")));

    // In the project the limit can't be changed, and says so.
    move_to(&mut rt, project());
    wait_for(&mut rt, |rt| says(rt, "Workspace limit"));
    assert!(says(&rt, "Most at once"));
    assert!(says(&rt, words::EVERYWHERE_AND_WORKSPACE));

    // A group that needs what this computer lacks says so under its own
    // heading, over its setting.
    let mut rt = live(Depth::Expert, false);
    rt.update(|s, _| {
        let (schema, mut show) = sample::with_defaults(schema());
        show.dependencies.push(
            serde_json::from_value(json!({"path": VERIFICATION, "unmet_requires": ["checks/v1"]}))
                .unwrap(),
        );
        sample::install(s, (schema, show));
    });
    wait_for(&mut rt, |rt| says(rt, "Verification"));
    assert!(says(&rt, "Maximum verification"));
    assert!(
        !drawn(&rt, &value(&rt, CEILING)),
        "a setting in a group that needs something has no control"
    );
}

fn picks(rt: &Runtime<App>) -> Vec<String> {
    crate::panes::settings::pages::pick_rows(&rt.state, crate::state::FIRST)
        .iter()
        .map(|row| row.path().to_owned())
        .collect()
}

/// Everywhere's page has no row for a setting only a project can change,
/// at any depth: not in its section, which shows only its other settings,
/// not as a General section with nothing in it, not among the keyboard's
/// picks and not in the count of what other depths add. A project's page
/// has each, and the link to Everywhere for what only Everywhere changes.
#[test]
fn settings_a_setting_only_a_project_changes_has_a_row_only_there() {
    let advanced_expert = [Depth::Advanced.name(), Depth::Expert.name()];
    let mut rt = live(Depth::Simple, true);
    let everywhere = words::more_settings(10, &advanced_expert);
    wait_for(&mut rt, |rt| says(rt, &everywhere));
    move_to(&mut rt, project());
    let project_count = words::more_settings(9, &advanced_expert);
    wait_for(&mut rt, |rt| says(rt, &project_count));

    let mut rt = live(Depth::Expert, true);
    wait_for(&mut rt, |rt| drawn(rt, &value(rt, "/knowhow/provider")));
    for path in [SEMANTIC, RELEASE, ""] {
        assert!(
            !drawn(&rt, &row(&rt, path)),
            "{path:?} is drawn under Everywhere"
        );
    }
    assert!(!says(&rt, "Use meaning-based search"));
    assert!(!says(&rt, "Release branches"));
    assert!(says(&rt, "Skill search") && says(&rt, "Search by meaning"));
    let shown = picks(&rt);
    assert!(
        !shown.iter().any(|path| path == SEMANTIC || path == RELEASE),
        "{shown:?}"
    );
    assert!(!shown.is_empty());

    move_to(&mut rt, project());
    let semantic = value(&rt, SEMANTIC);
    wait_for(&mut rt, |rt| drawn(rt, &semantic));
    for path in [SEMANTIC, RELEASE, ""] {
        assert!(
            drawn(&rt, &row(&rt, path)),
            "{path:?} is missing in the project"
        );
    }
    assert!(says(&rt, "Use meaning-based search"));
    assert!(
        !says(&rt, "Search by meaning"),
        "only Everywhere changes it"
    );
    let pane = pane_id(&rt.state);
    assert!(drawn(
        &rt,
        &crate::panes::settings::pages::everywhere_key(pane)
    ));
    let shown = picks(&rt);
    assert!(shown.iter().any(|path| path == SEMANTIC), "{shown:?}");
    assert!(shown.iter().any(|path| path == RELEASE), "{shown:?}");
}

/// A press drawn in the project, arriving once the window is at
/// Everywhere, changes nothing; nor does one made for Everywhere itself.
/// Neither level's draft holds anything afterwards.
#[test]
fn settings_a_late_press_on_a_project_only_setting_changes_nothing_elsewhere() {
    let mut rt = live(Depth::Expert, true);
    move_to(&mut rt, project());
    let semantic = value(&rt, SEMANTIC);
    wait_for(&mut rt, |rt| drawn(rt, &semantic));
    let stale = fields::target(&rt.state, &at(project()), SEMANTIC);
    move_to(&mut rt, Level::User);
    wait_for(&mut rt, |rt| !drawn(rt, &semantic));
    let here = fields::target(&rt.state, &at(Level::User), SEMANTIC);
    let staged = std::rc::Rc::new(std::cell::Cell::new(false));
    let into = staged.clone();
    rt.update(move |s, tx| {
        let late = act_stage(s, tx.window_key(), &stale, EditAction::Set(json!(false)));
        let wrong = act_stage(s, tx.window_key(), &here, EditAction::Set(json!(false)));
        into.set(late || wrong);
    });
    settle(&mut rt, 3);
    assert!(
        !staged.get(),
        "a press on a setting the page doesn't draw staged"
    );
    assert_eq!(edits(&rt, Level::User), Value::Null);
    assert_eq!(edits(&rt, project()), Value::Null);
}

/// A setting's own page, open in the project, says only that a project
/// changes it once the window is at Everywhere: no values, controls or
/// anything to edit, while the scope button and the way back stay. Back in
/// the project, its values and controls return.
#[test]
fn settings_a_project_only_setting_s_own_page_shows_only_why_elsewhere() {
    let mut rt = live(Depth::Expert, true);
    move_to(&mut rt, project());
    let pane = pane_id(&rt.state);
    rt.update(|s, tx| go(s, pane, Page::Values(MODULE.into(), RELEASE.into()), tx));
    settle(&mut rt, 4);
    let item = row(&rt, "/release_branches/0");
    wait_for(&mut rt, |rt| drawn(rt, &item) && says(rt, "main"));
    move_to(&mut rt, Level::User);
    wait_for(&mut rt, |rt| says(rt, words::ONLY_PROJECT));
    assert_eq!(page(&rt), Page::Values(MODULE.into(), RELEASE.into()));
    assert!(!says(&rt, "main"));
    let editing: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key)
        .filter(|key| key.contains(RELEASE))
        .collect();
    assert!(editing.is_empty(), "{editing:?}");
    assert!(drawn(&rt, &super::edits::level_control(&rt)));
    assert!(drawn(
        &rt,
        &crate::panes::settings::pages::crumb_key(pane, 0)
    ));
    move_to(&mut rt, project());
    wait_for(&mut rt, |rt| drawn(rt, &item) && says(rt, "main"));
    assert!(!says(&rt, words::ONLY_PROJECT));
}

/// The latest read of `key`'s settings the driver asked for, as its
/// recorder kept the request.
fn read_of(rt: &mut Runtime<App>, key: &DraftKey) -> Read {
    let find = |rt: &Runtime<App>| {
        calls(rt).iter().rev().find_map(|call| match call {
            Request::Shows(read) if read.key() == key => Some(read.clone()),
            _ => None,
        })
    };
    wait_for(rt, |rt| find(rt).is_some());
    find(rt).unwrap()
}

/// Answers the driver's own `read` through its read path, with the
/// module's defaults at the level read, each half for the target the read
/// named.
fn answer(s: &mut App, read: &Read) {
    let (_, defaults) = sample::with_defaults(schema());
    let half = |half: Half| {
        let target = read.target(half);
        let mut show = defaults.clone();
        show.project_id = target.project_id.clone();
        show.through = target.through.map(str::to_owned);
        show
    };
    take_shows(
        &mut s.data,
        read,
        Some(half(Half::Shown)),
        Some(half(Half::Above)),
    );
}

/// The module's page at Everywhere at Simple, with no project read. Every
/// reply reaches the window through the settings driver's read path: the
/// schemas it asked for, then Everywhere's settings, each answering the
/// request the driver made, so no read it holds is left unanswered.
fn cold() -> Runtime<App> {
    let mut rt = window();
    rt.update(|s, _| {
        linked(s);
        sample::setup(s, Page::Module(MODULE.into()));
        s.data.settings.schemas.insert(MODULE.into(), Ok(schema()));
        s.panes.settings.depth = Some(Depth::Simple);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        take_registry(
            &mut s.data,
            Some(serde_json::from_value(registry()).unwrap()),
        );
    });
    settle(&mut rt, 4);
    rt.update(|s, _| {
        let asked: Vec<String> = s
            .settings_reads
            .calls
            .iter()
            .flatten()
            .filter_map(|call| match call {
                Request::Schema(id) => Some(id.clone()),
                _ => None,
            })
            .collect();
        for id in asked {
            let reply = s.data.settings.schemas[&id].clone();
            take_schema(&mut s.data, id, reply);
        }
    });
    let everywhere = read_of(&mut rt, &at(Level::User));
    rt.update(move |s, _| answer(s, &everywhere));
    settle(&mut rt, 4);
    rt
}

/// Under Everywhere, before the project's settings are read, a search
/// finds a setting only a project can change and says so; the keyboard
/// reaches its Choose scope… button, and picking the project in the
/// scope picker opens the module's page there. The page asks the driver
/// for that project's settings, and only the answer to that very request
/// draws the setting's control, at the row it picked. Nothing is changed
/// or written.
#[test]
fn settings_a_cold_search_leads_to_a_project_only_setting_through_the_scope_picker() {
    let mut rt = cold();
    let pane = pane_id(&rt.state);
    let semantic = value(&rt, SEMANTIC);
    let everywhere = words::more_settings(10, &[Depth::Advanced.name(), Depth::Expert.name()]);
    wait_for(&mut rt, |rt| says(rt, &everywhere));
    assert!(!drawn(&rt, &semantic));
    search_for(&mut rt, "meaning-based");
    wait_for(&mut rt, |rt| says(rt, words::ONLY_PROJECT));
    let found = match_of(&rt, SEMANTIC);
    let button = search_page::action_key(pane, found);
    let key = pick_key(pane, found);
    wait_for(&mut rt, |rt| drawn(rt, &key));
    let spot = rect_of(&rt, &key).unwrap();
    click(&mut rt, spot);
    settle(&mut rt, 3);
    assert_eq!(rt.state.windows.first().panes.settings.level, Level::User);
    wait_for(&mut rt, |rt| focused(rt, &button));
    let asked_before = calls(&rt).len();
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| drawn(rt, crate::ui::picker::PANEL));
    for letter in "Reader project".chars() {
        push(&mut rt, Key::Text(letter.to_string()));
    }
    push(&mut rt, Key::Enter);
    assert_eq!(rt.state.windows.first().panes.settings.level, project());
    assert_eq!(page(&rt), Page::Module(MODULE.into()));
    let read = read_of(&mut rt, &at(project()));
    let asked = calls(&rt)
        .iter()
        .skip(asked_before)
        .filter(|call| matches!(call, Request::Shows(read) if *read.key() == at(project())))
        .count();
    assert_eq!(
        asked, 1,
        "one read of the project, asked once it was picked"
    );
    assert_eq!(
        read.target(Half::Shown).project_id.as_deref(),
        Some(PROJECT),
        "the read is the project's own"
    );
    assert!(!drawn(&rt, &semantic), "nothing is drawn before the answer");
    rt.update(move |s, _| answer(s, &read));
    wait_for(&mut rt, |rt| drawn(rt, &semantic));
    assert_eq!(
        rt.state
            .windows
            .first()
            .panes
            .settings
            .anchor
            .as_ref()
            .map(|anchor| anchor.path.as_str()),
        Some(SEMANTIC)
    );
    assert_eq!(edits(&rt, Level::User), Value::Null);
    assert_eq!(edits(&rt, project()), Value::Null);
    assert!(
        !calls(&rt).iter().any(|call| matches!(
            call,
            Request::LevelPlan { .. } | Request::LevelApply { .. } | Request::Discard(_)
        )),
        "nothing was planned, applied or given back"
    );
}

/// A group whose settings only a project can change, one of them inside a
/// group of its own and one its module hides, beside a setting every level
/// shares and a group that also holds one no level can change.
fn grouped() -> Schema {
    let properties = json!({"tools": {
        "type": "object", "title": "Tools", "x-ck-level": "advanced",
        "properties": {
            "shared": {"type": "integer", "title": "Shared limit", "x-ck-order": 1},
            "only": {
                "type": "object", "title": "Only projects", "x-ck-order": 2,
                "properties": {
                    "first": {"type": "boolean", "title": "First pin", "default": true,
                        "x-ck-layers": ["project"], "x-ck-order": 1},
                    "inner": {
                        "type": "object", "title": "Inner projects", "x-ck-order": 2,
                        "properties": {"deep": {"type": "boolean", "title": "Deep pin",
                            "default": false, "x-ck-layers": ["project"]}}
                    },
                    "gone": {"type": "boolean", "title": "Gone pin", "x-ck-hidden": true}
                }
            },
            "fixed": {
                "type": "object", "title": "Fixed group", "x-ck-order": 3,
                "properties": {
                    "locked": {"type": "integer", "title": "Locked limit", "x-ck-layers": []},
                    "pinned": {"type": "boolean", "title": "Fixed pin", "x-ck-layers": ["project"]}
                }
            }
        }
    }});
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": MODULE, "schema_digest": "grouped",
            "schema": {"type": "object", "properties": properties}
        }))
        .unwrap(),
    )
    .unwrap()
}

/// Under Everywhere a group whose every setting only a project can change
/// has no row, while the group beside it that also holds a setting no
/// level can change keeps its row and that setting, without the project's.
/// A search for the first group by its own title offers Choose scope\u2026
/// as its settings do: a press puts the keyboard on that button and
/// changes nothing, the picker offers only the project, and picking it
/// opens the group's row there with its settings, the inner group drawn
/// as its one setting.
#[test]
fn settings_a_group_of_project_only_settings_is_found_with_choose_scope() {
    let mut rt = live_with(grouped, Depth::Expert, true);
    let pane = pane_id(&rt.state);
    wait_for(&mut rt, |rt| drawn(rt, &value(rt, "/tools/shared")));
    for path in ["/tools/only", "/tools/only/first", "/tools/only/inner"] {
        assert!(
            !drawn(&rt, &row(&rt, path)),
            "{path} is drawn under Everywhere"
        );
    }
    assert!(says(&rt, "Fixed group") && says(&rt, "Locked limit"));
    assert!(!says(&rt, "Fixed pin"));
    assert!(!says(&rt, "Gone pin"));

    search_for(&mut rt, "only projects");
    wait_for(&mut rt, |rt| says(rt, words::ONLY_PROJECT));
    let found = match_of(&rt, "/tools/only");
    let button = search_page::action_key(pane, found);
    let key = pick_key(pane, found);
    wait_for(&mut rt, |rt| drawn(rt, &key));
    let spot = rect_of(&rt, &key).unwrap();
    click(&mut rt, spot);
    settle(&mut rt, 3);
    assert_eq!(
        rt.state.windows.first().panes.settings.level,
        Level::User,
        "a press never opens it here"
    );
    wait_for(&mut rt, |rt| focused(rt, &button));
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| drawn(rt, crate::ui::picker::PANEL));
    let panel = rect_of(&rt, crate::ui::picker::PANEL).unwrap();
    let inside = |rect: [f32; 4]| {
        rect[0] >= panel[0] - 0.5
            && rect[0] + rect[2] <= panel[0] + panel[2] + 0.5
            && rect[1] >= panel[1] - 0.5
            && rect[1] + rect[3] <= panel[1] + panel[3] + 0.5
    };
    let options: Vec<(String, bool)> = rt
        .elements()
        .into_iter()
        .filter(|e| e.role == "option" && !e.exiting && inside(e.rect))
        .filter_map(|e| Some((e.label?, e.description.is_some())))
        .collect();
    assert!(options.len() >= 3, "{options:?}");
    for (label, marked) in &options {
        assert_eq!(
            *marked,
            !label.contains("Reader project"),
            "{label}: only the project can be picked"
        );
    }
    for letter in "Reader project".chars() {
        push(&mut rt, Key::Text(letter.to_string()));
    }
    push(&mut rt, Key::Enter);
    assert_eq!(rt.state.windows.first().panes.settings.level, project());
    assert_eq!(page(&rt), Page::Module(MODULE.into()));
    wait_for(&mut rt, |rt| drawn(rt, &row(rt, "/tools/only")));
    assert!(says(&rt, "Only projects"));
    for path in ["/tools/only/first", "/tools/only/inner/deep"] {
        assert!(drawn(&rt, &value(&rt, path)), "{path} has no control");
    }
    assert!(drawn(&rt, &row(&rt, "/tools/only/inner")));
    assert!(
        !says(&rt, "Inner projects"),
        "the inner group is its one setting"
    );
    assert_eq!(
        rt.state
            .windows
            .first()
            .panes
            .settings
            .anchor
            .as_ref()
            .map(|anchor| anchor.path.as_str()),
        Some("/tools/only")
    );
    assert_eq!(edits(&rt, Level::User), Value::Null);
    assert_eq!(edits(&rt, project()), Value::Null);
}
