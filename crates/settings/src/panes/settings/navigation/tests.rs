use serde_json::json;

use super::*;
use crate::wire::settings::decode_schema;

const MODULE: &str = "routing";

/// A routing module's settings: providers keyed by name, each with its own
/// account order, and models keyed by names that hold `/` and `~`, each
/// with its own consumers.
fn schema() -> Schema {
    let order = json!({"type":"array", "title":"Preferred account order",
        "items":{"type":"string"}});
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": MODULE, "schema_digest": "trail",
            "schema": {"type": "object", "properties": {
                "accounts": {"type":"object", "title":"Accounts",
                    "properties":{"order": order.clone()}},
                "providers": {"type":"object", "title":"Providers",
                    "additionalProperties": {"type":"object", "properties": {
                        "accounts": {"type":"object", "title":"Accounts",
                            "properties":{"order": order}}
                    }}},
                "models": {"type":"object", "title":"Models", "x-ck-key-kind":"model_ref",
                    "additionalProperties": {"type":"object", "properties": {
                        "only_for": {"type":"array", "title":"Allowed consumers",
                            "items":{"type":"string"}}
                    }}}
            }}
        }))
        .unwrap(),
    )
    .unwrap()
}

fn values(path: &str) -> Page {
    Page::Values(MODULE.into(), path.into())
}

fn crumbs(page: &Page) -> Vec<(String, Page, Option<String>)> {
    trail(Some(&schema()), "AI Model Routing", page)
        .into_iter()
        .map(|crumb| (crumb.title, crumb.page, crumb.entry))
        .collect()
}

#[test]
fn a_providers_own_list_names_the_module_the_providers_page_and_the_provider() {
    let module = Page::Module(MODULE.into());
    assert_eq!(
        crumbs(&values("/providers/anthropic/accounts/order")),
        [
            ("AI Model Routing".into(), module, None),
            ("Providers".into(), values("/providers"), None),
            (
                "anthropic".into(),
                values("/providers"),
                Some("/providers/anthropic".into())
            ),
        ],
        "the provider opens in place on the Providers page"
    );
}

#[test]
fn a_model_whose_name_holds_a_slash_and_a_tilde_is_one_parent_named_as_written() {
    let entry = "/models/anthropic~1claude~0opus-5-5";
    let trail = crumbs(&values(&format!("{entry}/only_for")));
    assert_eq!(
        trail.last(),
        Some(&(
            "anthropic/claude~opus-5-5".into(),
            values("/models"),
            Some(entry.into())
        ))
    );
    assert_eq!(trail.len(), 3);
}

#[test]
fn a_top_level_page_has_only_its_module_and_other_pages_none() {
    assert_eq!(
        crumbs(&values("/accounts/order")),
        [("AI Model Routing".into(), Page::Module(MODULE.into()), None)]
    );
    assert!(crumbs(&Page::Module(MODULE.into())).is_empty());
    assert!(crumbs(&Page::Appearance).is_empty());
    assert_eq!(
        trail(
            None,
            "AI Model Routing",
            &values("/providers/a/accounts/order")
        )
        .len(),
        1,
        "without the schema only the module is a known parent"
    );
}

fn place(page: Page) -> Place {
    Place {
        page,
        level: Level::User,
        search: None,
        open: Vec::new(),
        anchor: None,
        reveal: None,
        routing: RoutingPlace::default(),
    }
}

#[test]
fn a_page_a_scope_an_entry_or_a_search_begun_or_ended_is_a_step() {
    let module = place(Page::Module(MODULE.into()));
    let providers = place(values("/providers"));
    assert!(module.stepped_to(&providers));
    let elsewhere = Place {
        level: Level::Project("P".into()),
        ..module.clone()
    };
    assert!(module.stepped_to(&elsewhere), "switching scope is a step");
    let opened = Place {
        open: vec!["/providers/anthropic".into()],
        ..providers.clone()
    };
    assert!(providers.stepped_to(&opened) && opened.stepped_to(&providers));
    let searching = Place {
        search: Some("o".into()),
        ..module.clone()
    };
    assert!(module.stepped_to(&searching) && searching.stepped_to(&module));
    assert!(searching.search_ended(&module));
    assert!(!searching.search_ended(&providers));
    let gone_to = Place {
        anchor: Some(Anchor {
            module: MODULE.into(),
            path: "/accounts/order".into(),
        }),
        ..module.clone()
    };
    assert!(
        !searching.search_ended(&gone_to),
        "going to a match on the page the search began on is a step of its own"
    );
}

#[test]
fn typing_more_moving_the_row_or_redrawing_is_no_step() {
    let searching = Place {
        search: Some("o".into()),
        ..place(Page::Module(MODULE.into()))
    };
    let typed = Place {
        search: Some("order".into()),
        anchor: Some(Anchor {
            module: MODULE.into(),
            path: "/accounts/order".into(),
        }),
        ..searching.clone()
    };
    assert!(!searching.stepped_to(&typed));
    assert!(!searching.stepped_to(&searching.clone()));
}

#[test]
fn another_tab_and_a_task_opened_or_closed_are_each_a_step() {
    let tasks = place(Page::Module("striatum".into()));
    let on = |routing| Place {
        routing,
        ..tasks.clone()
    };
    let models = on(RoutingPlace::on(Tab::Models));
    let task = on(RoutingPlace::task("prefrontal.mason"));
    let another = on(RoutingPlace::task("magic-context.summary"));
    for (from, to) in [(&tasks, &models), (&tasks, &task), (&models, &task)] {
        assert!(from.stepped_to(to) && to.stepped_to(from));
    }
    assert!(task.stepped_to(&another));
    assert!(!task.stepped_to(&task.clone()));
    let searching = Place {
        search: Some("o".into()),
        ..models.clone()
    };
    assert!(searching.search_ended(&models));
    assert!(
        !searching.search_ended(&tasks),
        "leaving the search for another tab is a step of its own"
    );
}

#[test]
fn the_arrow_keys_go_round_the_tabs_in_their_order() {
    let go = |from: Tab, by| from.moved(by);
    let mut tab = Tab::default();
    for next in Tab::ALL.into_iter().skip(1).chain([Tab::Tasks]) {
        assert_eq!(go(next, TabMove::Previous), tab);
        tab = go(tab, TabMove::Next);
        assert_eq!(tab, next);
    }
    assert_eq!(go(Tab::Models, TabMove::First), Tab::Tasks);
    assert_eq!(go(Tab::Models, TabMove::Last), Tab::Advanced);
}

const PROJECT: &str = "pj-0123456789abcdef";
const MANAGER: &str = "Context and Memory Manager";

/// A module whose settings hold maps keyed by project ids
/// (`x-ck-key-kind: project_ref`): one that qualifies inside Background
/// maintenance, one inside each entry of an ordinary map of profiles, and
/// one marked without the annotations that would let it qualify.
fn personal() -> Schema {
    let user_only = |mut declaration: serde_json::Value| {
        declaration["x-ck-layers"] = json!(["user"]);
        declaration["x-ck-apply"] = json!("live");
        declaration
    };
    let entry = user_only(json!({"type":"object", "properties":{
        "branches": user_only(json!({"type":"array", "title":"Other live branches",
            "items":{"type":"string"}}))
    }}));
    let map = user_only(json!({"type":"object", "title":"Project settings",
        "x-ck-key-kind":"project_ref", "additionalProperties":false,
        "patternProperties":{"^pj-[0-9a-f]{16}$": entry}}));
    let mut unqualified = map.clone();
    unqualified["x-ck-apply"] = json!("restart");
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": "memory", "schema_digest": "personal",
            "schema": {"type": "object", "properties": {
                "dreamer": user_only(json!({"type":"object", "title":"Background maintenance",
                    "properties":{"project_settings": map.clone()}})),
                "profiles": user_only(json!({"type":"object", "title":"Profiles",
                    "additionalProperties": user_only(json!({"type":"object",
                        "properties":{"projects": map}}))})),
                "unqualified": unqualified
            }}
        }))
        .unwrap(),
    )
    .unwrap()
}

fn personal_page(path: &str) -> Page {
    Page::Values("memory".into(), path.into())
}

/// The trail over `path` in [`personal`], as [`named_trail`] gives it for
/// `project`, or as [`trail`] does without one.
fn personal_crumbs(path: &str, project: Option<&str>) -> Vec<(String, Page, Option<String>)> {
    let schema = personal();
    let page = personal_page(path);
    match project {
        Some(project) => named_trail(Some(&schema), MANAGER, &page, project),
        None => trail(Some(&schema), MANAGER, &page),
    }
    .into_iter()
    .map(|crumb| (crumb.title, crumb.page, crumb.entry))
    .collect()
}

/// A member of a project's entry has no parent for the map or the entry:
/// the map has no page of its own and the entry's key is a project id.
/// Within the project, the project's own name stands for both and opens
/// the module's page, which holds the project's rows.
#[test]
fn a_personal_setting_s_trail_names_neither_the_map_nor_the_project_s_id() {
    let module = Page::Module("memory".into());
    let branches = format!("/dreamer/project_settings/{PROJECT}/branches");
    assert_eq!(
        personal_crumbs(&branches, None),
        [(MANAGER.into(), module.clone(), None)]
    );
    assert_eq!(
        personal_crumbs(&branches, Some("Atlas Web")),
        [
            (MANAGER.into(), module.clone(), None),
            ("Atlas Web".into(), module.clone(), None),
        ]
    );
    // The map's own path and an entry's have no map or key parent either.
    for path in [
        "/dreamer/project_settings".to_owned(),
        format!("/dreamer/project_settings/{PROJECT}"),
    ] {
        assert_eq!(
            personal_crumbs(&path, None),
            [(MANAGER.into(), module.clone(), None)],
            "{path}"
        );
    }
}

/// The settings above a map keyed by project ids stay parents, an ordinary
/// map's entry by its key as before; only the map and its entry go.
#[test]
fn the_settings_above_a_map_keyed_by_project_ids_stay_parents() {
    let module = Page::Module("memory".into());
    let profiles = personal_page("/profiles");
    let path = format!("/profiles/work/projects/{PROJECT}/branches");
    let above = vec![
        (MANAGER.to_owned(), module.clone(), None),
        ("Profiles".to_owned(), profiles.clone(), None),
        (
            "work".to_owned(),
            profiles.clone(),
            Some("/profiles/work".to_owned()),
        ),
    ];
    assert_eq!(personal_crumbs(&path, None), above);
    let mut named = above;
    named.push(("Atlas Web".into(), module, None));
    assert_eq!(personal_crumbs(&path, Some("Atlas Web")), named);
}

/// A marked map that doesn't qualify still has no parent of its own, and
/// a key typed into it, project id or not, is never a parent's name.
#[test]
fn a_marked_map_that_does_not_qualify_is_no_parent_either() {
    let module = Page::Module("memory".into());
    for key in [PROJECT, "typed-by-hand"] {
        let path = format!("/unqualified/{key}/branches");
        assert_eq!(
            personal_crumbs(&path, None),
            [(MANAGER.into(), module.clone(), None)],
            "{path}"
        );
    }
}

/// A module whose one setting has a page of its own opens on that page, which
/// has no parents, and the pages inside it have the module as their first.
#[test]
fn a_modules_only_page_stands_for_the_module() {
    let schema = |fields: serde_json::Value| {
        decode_schema(
            &serde_json::to_vec(&json!({
                "module_id": MODULE, "schema_digest": "only",
                "schema": {"type": "object", "properties": fields}
            }))
            .unwrap(),
        )
        .unwrap()
    };
    let servers = json!({"type": "object", "title": "Servers",
    "additionalProperties": {"type": "object", "properties": {
        "args": {"type": "array", "title": "Arguments", "items": {"type": "string"}}
    }}});
    let only = schema(json!({"servers": servers}));
    let everywhere = Level::User;
    assert_eq!(only_page(&only), Some("/servers"));
    assert_eq!(
        opens_on(&only, &everywhere, Depth::Expert),
        Some("/servers")
    );
    assert!(trail(Some(&only), "MCP Servers", &values("/servers")).is_empty());
    let inside: Vec<_> = trail(
        Some(&only),
        "MCP Servers",
        &values("/servers/notes-index/args"),
    )
    .into_iter()
    .map(|crumb| crumb.title)
    .collect();
    assert_eq!(inside, ["MCP Servers", "notes-index"]);

    // With another setting beside it, the module's page lists both.
    let two = schema(json!({"servers": servers, "timeout": {"type": "integer"}}));
    assert_eq!(only_page(&two), None);
    assert_eq!(
        trail(Some(&two), "MCP Servers", &values("/servers")).len(),
        1
    );
    // One setting whose value shows on its row needs the module's page.
    let row = schema(json!({"timeout": {"type": "integer"}}));
    assert_eq!(only_page(&row), None);
    // At a scope or a depth that doesn't show the setting, the module's page
    // says so.
    let mut personal = servers.clone();
    personal["x-ck-layers"] = json!(["user"]);
    let personal = schema(json!({"servers": personal}));
    let workspace = Level::Workspace("w1".into());
    assert_eq!(opens_on(&personal, &workspace, Depth::Expert), None);
    let mut expert = servers;
    expert["x-ck-level"] = json!("expert");
    let expert = schema(json!({"servers": expert}));
    assert_eq!(opens_on(&expert, &everywhere, Depth::Simple), None);
}
