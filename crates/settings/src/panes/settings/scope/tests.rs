use serde_json::{Value, json};

use super::*;

fn listing(value: Value) -> Listing {
    serde_json::from_value(value).expect("a registry listing")
}

fn levels_of(choices: &[Choice]) -> Vec<Option<Level>> {
    choices.iter().map(|choice| choice.level.clone()).collect()
}

/// Nine workspaces and fifty projects: Everywhere first, each workspace in
/// name order with its own projects right under it, then the projects no
/// listed workspace holds. Every project can be told from every other by
/// its full name, and every pick names one distinct level.
#[test]
fn nine_workspaces_and_fifty_projects_group_under_their_workspaces() {
    let names = [
        "Studio", "Research", "Archive", "Billing", "Website", "Notebook", "Design", "Ops", "Empty",
    ];
    let workspaces: Vec<Value> = names
        .iter()
        .enumerate()
        .map(|(i, name)| json!({"workspaceId": format!("w{i}"), "name": name}))
        .collect();
    // Six projects in each of the first eight workspaces, none in the
    // ninth, and two that no listed workspace holds: fifty in all. Every
    // workspace has a project called "Billing".
    let mut projects = Vec::new();
    for w in 0..8 {
        for p in 0..6 {
            let name = if p == 0 {
                "Billing".to_owned()
            } else {
                format!("Project {w}-{p}")
            };
            projects.push(json!({"projectId": format!("p{w}-{p}"), "workspaceId": format!("w{w}"), "name": name}));
        }
    }
    projects.push(json!({"projectId": "loose-a", "name": "Loose"}));
    projects.push(json!({"projectId": "loose-b", "workspaceId": "gone", "name": "Billing"}));
    assert_eq!(projects.len(), 50);
    let choices = choices(
        Some(&listing(
            json!({"workspaces": workspaces, "projects": projects}),
        )),
        false,
    );
    assert_eq!(
        choices.len(),
        1 + 9 + 50,
        "no notice once the registry lists scopes"
    );
    assert_eq!(choices[0].kind, Kind::Everywhere);
    assert_eq!(choices[0].level, Some(Level::User));
    let workspace_order: Vec<&str> = choices
        .iter()
        .filter(|choice| choice.kind == Kind::Workspace)
        .map(|choice| choice.label.as_str())
        .collect();
    let mut sorted = names.to_vec();
    sorted.sort_by_key(|name| name.to_lowercase());
    assert_eq!(workspace_order, sorted, "workspaces in readable-name order");
    // Each project sits under the workspace that holds it.
    let mut under = None;
    for choice in &choices[1..] {
        match choice.kind {
            Kind::Workspace => under = Some(choice.label.clone()),
            Kind::Project => {
                let Some(Level::Project(id)) = &choice.level else {
                    panic!("a project picks its own level");
                };
                if id.starts_with("loose") {
                    assert_eq!(choice.parent, None, "{id} has no listed workspace");
                } else {
                    assert_eq!(choice.parent, under, "{id} under its workspace");
                    let w: usize = id[1..2].parse().unwrap();
                    assert_eq!(choice.parent.as_deref(), Some(names[w]));
                }
            }
            kind => panic!("unexpected {kind:?}"),
        }
    }
    // The loose projects come last, after every workspace's own.
    let last: Vec<&str> = choices[choices.len() - 2..]
        .iter()
        .map(|choice| choice.label.as_str())
        .collect();
    assert_eq!(last, ["Billing", "Loose"]);
    // A project no workspace holds may share a workspace's name; its kind,
    // said beside it and spoken with it, tells them apart.
    let full: BTreeSet<String> = choices
        .iter()
        .map(|choice| format!("{:?}: {}", choice.kind, choice.full_name()))
        .collect();
    assert_eq!(full.len(), choices.len(), "no two choices read alike");
    let picks: Vec<Level> = levels_of(&choices).into_iter().flatten().collect();
    let distinct_picks: BTreeSet<String> = picks.iter().map(|level| format!("{level:?}")).collect();
    assert_eq!(
        picks.len(),
        1 + 8 + 50,
        "every scope but the empty workspace"
    );
    assert_eq!(distinct_picks.len(), picks.len());
    // The workspace with no project can't be read through one, so it says
    // how to change its settings instead of being picked.
    let empty = choices
        .iter()
        .find(|choice| choice.label == "Empty")
        .unwrap();
    assert_eq!(empty.level, None);
    assert_eq!(
        empty.why.as_deref(),
        Some(words::workspace_without_project("Empty").as_str())
    );
}

/// Equal names under one parent are numbered in the registry's order, a
/// number a real name already uses is skipped, and equal names under
/// different workspaces stay as they are, told apart by their workspace.
#[test]
fn equal_names_are_told_apart_under_the_same_parent() {
    let choices = choices(
        Some(&listing(json!({
            "workspaces": [
                {"workspaceId": "a", "name": "Studio"},
                {"workspaceId": "b", "name": "studio "},
                {"workspaceId": "c", "name": "Research"}
            ],
            "projects": [
                {"projectId": "1", "workspaceId": "a", "name": "Billing"},
                {"projectId": "2", "workspaceId": "a", "name": "Billing (2)"},
                {"projectId": "3", "workspaceId": "a", "name": "Billing"},
                {"projectId": "4", "workspaceId": "b", "name": "Billing"},
                {"projectId": "5", "workspaceId": "c", "name": "Billing"}
            ]
        }))),
        false,
    );
    let rows: Vec<(String, Option<Level>)> = choices
        .iter()
        .map(|choice| (choice.full_name(), choice.level.clone()))
        .collect();
    let project = |id: &str| Some(Level::Project(id.into()));
    let workspace = |id: &str| Some(Level::Workspace(id.into()));
    assert_eq!(
        rows,
        [
            ("Everywhere".into(), Some(Level::User)),
            ("Research".into(), workspace("c")),
            ("Research / Billing".into(), project("5")),
            ("Studio".into(), workspace("a")),
            ("Studio / Billing".into(), project("1")),
            ("Studio / Billing (2)".into(), project("2")),
            ("Studio / Billing (3)".into(), project("3")),
            ("studio (2)".into(), workspace("b")),
            ("studio (2) / Billing".into(), project("4")),
        ]
    );
    assert_eq!(
        button_label(&choices, &Level::Project("3".into()), None),
        "Studio / Billing (3)"
    );
    assert_eq!(
        spoken(&choices, &Level::Project("3".into()), None),
        "Project: Studio / Billing (3)"
    );
    assert_eq!(
        spoken(&choices, &Level::Workspace("b".into()), None),
        "Workspace: studio (2)"
    );
    assert_eq!(spoken(&choices, &Level::User, None), "Everywhere");
}

/// Until the registry is read, after it fails, or while it lists nothing,
/// Everywhere is the one pick and a line under it says why.
#[test]
fn without_a_listing_everywhere_stands_alone_with_the_reason() {
    for (registry, failed, why) in [
        (None, false, words::LEVELS_LOADING),
        (None, true, words::LEVELS_FAILED),
        (Some(listing(json!({}))), false, words::LEVELS_EMPTY),
    ] {
        let choices = choices(registry.as_ref(), failed);
        assert_eq!(choices.len(), 2);
        assert_eq!(choices[0].level, Some(Level::User));
        assert_eq!(choices[1].kind, Kind::Notice);
        assert_eq!(choices[1].level, None);
        assert_eq!(choices[1].why.as_deref(), Some(why));
    }
    // A project opened from a chat is named as it was opened until the
    // registry names it, and never by its id.
    let level = Level::Project("p-17".into());
    assert_eq!(
        button_label(&[], &level, Some(("p-17", "Billing"))),
        "Billing"
    );
    assert_eq!(
        button_label(&[], &level, Some(("other", "Billing"))),
        "Project"
    );
    assert_eq!(
        button_label(&[], &Level::Workspace("w".into()), None),
        "Workspace"
    );
}

fn label(registry: &Listing, project: &str) -> Option<String> {
    personal_label(Some(registry), false, project)
}

/// A project's personal settings are named for the project with its
/// workspace, as the picker names it, and a project the registry places in
/// no workspace by its own name. Only a listing read without failing that
/// lists the project can say it.
#[test]
fn a_personal_scope_is_the_project_with_its_workspace_as_the_picker_names_it() {
    let registry = listing(json!({
        "workspaces":[{"workspaceId":"w", "name":"Studio"}],
        "projects":[
            {"projectId":"pj-a", "workspaceId":"w", "name":"Atlas Web"},
            {"projectId":"pj-loose", "name":"Notebook"}
        ]
    }));
    assert_eq!(
        label(&registry, "pj-a").as_deref(),
        Some("Studio / Atlas Web")
    );
    assert_eq!(label(&registry, "pj-loose").as_deref(), Some("Notebook"));
    assert_eq!(personal_label(Some(&registry), true, "pj-a"), None);
    assert_eq!(personal_label(None, false, "pj-a"), None);
    assert_eq!(label(&registry, "pj-gone"), None);
}

/// A label that could be mistaken is no label: a scope without a name, a
/// workspace the listing leaves out, a project or workspace listed twice,
/// or any other choice in the picker that reads the same.
#[test]
fn a_personal_scope_needs_named_scopes_each_listed_once_and_read_unlike_any_other() {
    let studio = json!({"workspaceId":"w", "name":"Studio"});
    let atlas = json!({"projectId":"pj-a", "workspaceId":"w", "name":"Atlas Web"});
    for (why, registry, unnamed) in [
        (
            "a blank project name",
            json!({"workspaces":[studio], "projects":[
                {"projectId":"pj-a", "workspaceId":"w", "name":"  "}
            ]}),
            vec!["pj-a"],
        ),
        (
            "a blank workspace name",
            json!({"workspaces":[{"workspaceId":"w", "name":" "}], "projects":[atlas]}),
            vec!["pj-a"],
        ),
        (
            "a workspace the listing leaves out",
            json!({"workspaces":[], "projects":[atlas]}),
            vec!["pj-a"],
        ),
        (
            "a workspace listed twice",
            json!({"workspaces":[studio, studio], "projects":[atlas]}),
            vec!["pj-a"],
        ),
        (
            "a project listed twice",
            json!({"workspaces":[studio], "projects":[atlas, atlas]}),
            vec!["pj-a"],
        ),
        (
            "a loose project named as the other's full name",
            json!({"workspaces":[studio], "projects":[
                atlas,
                {"projectId":"pj-b", "name":"Studio / Atlas Web"}
            ]}),
            vec!["pj-a", "pj-b"],
        ),
        (
            "a loose project named as a workspace",
            json!({"workspaces":[studio], "projects":[
                atlas,
                {"projectId":"pj-b", "name":"studio"}
            ]}),
            vec!["pj-b"],
        ),
    ] {
        let registry = listing(registry);
        for project in unnamed {
            assert_eq!(label(&registry, project), None, "{why}: {project}");
        }
    }
}

/// Projects of one name in one workspace take the picker's numbers, in
/// the registry's order, so a reordered listing renames them; the id, not
/// the number, says which project is which. A name that already ends in a
/// number keeps it, and the repeat takes the next free one.
#[test]
fn same_named_projects_take_the_picker_s_numbers_in_the_registry_s_order() {
    let studio = |projects: Value| {
        listing(json!({
            "workspaces":[{"workspaceId":"w", "name":"Studio"}],
            "projects":projects
        }))
    };
    let first = json!({"projectId":"pj-a", "workspaceId":"w", "name":"Atlas Web"});
    let second = json!({"projectId":"pj-b", "workspaceId":"w", "name":"Atlas Web"});
    let numbered = studio(json!([first, second]));
    assert_eq!(
        label(&numbered, "pj-a").as_deref(),
        Some("Studio / Atlas Web")
    );
    assert_eq!(
        label(&numbered, "pj-b").as_deref(),
        Some("Studio / Atlas Web (2)")
    );
    let reordered = studio(json!([second, first]));
    assert_eq!(
        label(&reordered, "pj-b").as_deref(),
        Some("Studio / Atlas Web")
    );
    assert_eq!(
        label(&reordered, "pj-a").as_deref(),
        Some("Studio / Atlas Web (2)")
    );
    let suffixed = studio(json!([
        first,
        second,
        {"projectId":"pj-c", "workspaceId":"w", "name":"Atlas Web (2)"}
    ]));
    assert_eq!(
        [
            label(&suffixed, "pj-a"),
            label(&suffixed, "pj-b"),
            label(&suffixed, "pj-c")
        ],
        [
            Some("Studio / Atlas Web".to_owned()),
            Some("Studio / Atlas Web (3)".to_owned()),
            Some("Studio / Atlas Web (2)".to_owned()),
        ]
    );
}
