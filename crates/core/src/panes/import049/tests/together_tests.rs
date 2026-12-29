//! Every new project of an import registered in one request, after one check.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::launch::{Launch, Refusal, Served};
use super::walk_tests::{
    in_home, nothing_known, one_reply, pages, refused, register, registry, walk_scan,
};
use super::*;
use crate::wire::Op;
use crate::wire::projects::Listing as Registry;

/// The launch of `setup`; `press` names the press in each of its keys.
fn press_with(
    setup: &Setup,
    groups: &[chats::Group],
    listing: &Registry,
    press: &str,
    before: Option<&Launch>,
) -> Launch {
    let mut n = 0;
    let key = || {
        n += 1;
        format!("{press}{n}")
    };
    let served = Served {
        together: true,
        old_projects: false,
    };
    Launch::from_review(setup, groups, listing, &models(), key, before, served).unwrap()
}

fn press(setup: &Setup, groups: &[chats::Group], key: &str, before: Option<&Launch>) -> Launch {
    press_with(setup, groups, &registry(), key, before)
}

/// What the press authorises, in order.
fn parts(launch: &Launch) -> Vec<(String, Value)> {
    launch
        .operation()
        .choice
        .lines()
        .map(|line| {
            let line: Value = serde_json::from_str(line).unwrap();
            (
                line["method"].as_str().unwrap().to_owned(),
                line["params"].clone(),
            )
        })
        .collect()
}

fn methods(launch: &Launch) -> Vec<String> {
    parts(launch)
        .into_iter()
        .map(|(method, _)| method)
        .collect()
}

fn names(params: &Value) -> Vec<&str> {
    params["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| one["name"].as_str().unwrap())
        .collect()
}

/// An answer that refuses the entries `stops` names, by project or workspace
/// name, each with its code.
fn batch_reply(params: &Value, stops: &[(&str, &str)]) -> Value {
    let stop = |name: &Value| {
        let (_, code) = stops.iter().find(|(one, _)| *name == json!(one))?;
        Some(json!({"code": code, "message": "not worded for people"}))
    };
    let each = |list: &str, answer: &dyn Fn(&Value) -> Value| -> Vec<Value> {
        params[list]
            .as_array()
            .unwrap()
            .iter()
            .map(answer)
            .collect()
    };
    json!({
        "workspaces": each("newWorkspaces", &|one| match stop(&one["name"]) {
            Some(error) => json!({
                "status": "refused", "workspaceId": one["workspaceId"], "error": error,
            }),
            None => json!({
                "status": "created", "workspaceId": one["workspaceId"], "name": one["name"],
            }),
        }),
        "projects": each("projects", &|one| match stop(&one["name"]) {
            Some(error) => json!({"status": "refused", "name": one["name"], "error": error}),
            None => json!({
                "status": "registered", "project": one_reply(Op::ProjectRegister, one),
            }),
        }),
    })
}

fn answered(launch: &mut Launch, stops: &[(&str, &str)]) -> Result<(), Refusal> {
    register(launch, |op, params| {
        Ok(match op {
            Op::ProjectRegisterMany => batch_reply(params, stops),
            _ => one_reply(op, params),
        })
    })
}

fn added(setup: &Setup, launch: &Launch) -> Vec<bool> {
    let keys = setup.projects.iter().map(|project| &project.key);
    keys.map(|key| launch.added(key)).collect()
}

fn cards(setup: &Setup, launch: &Launch, refusal: &Refusal) -> Vec<Option<String>> {
    setup
        .projects
        .iter()
        .map(|project| {
            let id = launch.id_of(&project.key);
            let words = refusal.on_card_of(project, id, None)?;
            Some(words.into_owned())
        })
        .collect()
}

#[test]
fn one_request_registers_every_new_project_and_its_workspace() {
    let (scan, known) = (walk_scan(), nothing_known());
    let groups = chats::groups(&scan, &known);
    let setup = in_home(&groups, &scan);

    let mut launch = press(&setup, &groups, "a", None);
    let sent = parts(&launch);
    assert_eq!(methods(&launch), ["project.register_many", "import.start"]);
    let home = &sent[0].1["newWorkspaces"];
    assert_eq!(home.as_array().unwrap().len(), 1);
    assert_eq!(home[0]["name"], "Home");
    assert_eq!(names(&sent[0].1), ["old-notes", "garden", "shop"]);
    for project in sent[0].1["projects"].as_array().unwrap() {
        assert_eq!(project["workspaceId"], home[0]["workspaceId"]);
    }
    let asked = std::cell::Cell::new(0);
    register(&mut launch, |op, params| {
        asked.set(asked.get() + 1);
        assert_eq!((op, params), (Op::ProjectRegisterMany, &sent[0].1));
        Ok(batch_reply(params, &[]))
    })
    .unwrap();
    assert_eq!(asked.get(), 1);
    assert_eq!(added(&setup, &launch), [true; 3]);
    assert_eq!(methods(&launch), ["import.start"], "only the start is left");
}

#[test]
fn refused_projects_say_why_on_their_cards_and_only_they_go_again() {
    let (scan, known) = (walk_scan(), nothing_known());
    let groups = chats::groups(&scan, &known);
    let mut setup = in_home(&groups, &scan);
    let mut first = press(&setup, &groups, "a", None);
    let start = parts(&first).pop().unwrap();
    let stops = [("garden", "repository_owned"), ("shop", "root_not_found")];
    let refusal = answered(&mut first, &stops).unwrap_err();
    assert_eq!(added(&setup, &first), [true, false, false]);
    assert_eq!(refusal.words, "2 projects weren’t added.");
    assert_eq!(refusal.over_cards(None), None);
    let garden = "garden wasn’t added. Another project already uses this repository.";
    assert_eq!(
        cards(&setup, &first, &refusal)[..2],
        [None, Some(garden.to_owned())]
    );
    let gone =
        |refusal: &Refusal, at: usize| refusal.folder_gone(first.id_of(&setup.projects[at].key));
    assert!(gone(&refusal, 2) && !gone(&refusal, 1));
    // The shop's folder is seen to; what the garden's card says stays.
    let left = refusal
        .without(first.id_of(&setup.projects[2].key))
        .unwrap();
    assert_eq!(left.words, garden);
    assert_eq!(left.without(first.id_of(&setup.projects[1].key)), None);

    let mut second = press(&setup, &groups, "b", Some(&first));
    let sent = parts(&second);
    assert_eq!(methods(&second), ["project.register_many", "import.start"]);
    assert_eq!(names(&sent[0].1), ["garden", "shop"]);
    assert_eq!(sent[0].1["newWorkspaces"], json!([]), "Home was made");
    let key = sent[0].1["requestKey"].as_str().unwrap();
    assert!(key.starts_with('b'), "a batch of its own: {key}");
    assert_eq!(sent[1], start, "the start didn't change");
    answered(&mut second, &[("shop", "root_not_found")]).unwrap_err();
    assert_eq!(added(&setup, &second), [true, true, false]);

    // One that was added and gets another workspace after all is only moved,
    // once the batch made that one.
    setup.projects[0].workspace = Workspace::Unpicked;
    setup.make_workspace(2);
    let studio = setup.named_here(2).cloned().unwrap();
    setup.name_workspace(&studio, "Studio".into());
    setup.projects[0].workspace = Workspace::New(studio);
    let mut third = press(&setup, &groups, "c", Some(&second));
    assert_eq!(
        methods(&third),
        ["assign_workspace", "project.register_many", "import.start"],
        "the first to pick the workspace makes it"
    );
    assert_eq!(parts(&third)[0].1["workspaceName"], "Studio");
    answered(&mut third, &[]).unwrap();
    assert_eq!(added(&setup, &third), [true; 3]);
}

#[test]
fn a_request_without_an_answer_goes_again_as_it_was() {
    let (scan, known) = (walk_scan(), nothing_known());
    let groups = chats::groups(&scan, &known);
    let mut setup = in_home(&groups, &scan);
    let mut first = press(&setup, &groups, "a", None);
    let sent = parts(&first);
    let listing: Registry = serde_json::from_value(json!({
        "workspaces": [{"workspaceId": sent[0].1["newWorkspaces"][0]["workspaceId"],
                        "name": "Home"}],
        "projects": sent[0].1["projects"],
    }))
    .unwrap();
    let garden = "/home/ada/Work/garden";
    let found = |launch: &Launch| {
        (
            launch.registered_id(&listing, garden).map(str::to_owned),
            launch.created_workspace_id(&listing, "Home").is_some(),
        )
    };
    assert_eq!(found(&first), (None, false), "it wasn't sent yet");

    let lost = register(&mut first, |_, _| {
        Err(CallError::OutcomeUnknown("cut off".into()))
    })
    .unwrap_err();
    assert_eq!(lost.words, "No answer came about adding the projects.");
    assert_eq!(
        lost.over_cards(None).as_deref(),
        Some(
            "No answer came about adding the projects. Press Import again to go on; it asks only \
             for what’s left."
        )
    );
    assert_eq!(cards(&setup, &first, &lost), [None, None, None]);
    assert_eq!(added(&setup, &first), [false; 3]);
    let again = press(&setup, &groups, "b", Some(&first));
    assert_eq!(parts(&again), sent);
    // The projects' list may show meanwhile that it went through.
    let (garden_id, home) = found(&again);
    assert!(garden_id.unwrap().starts_with("pj-garden-"));
    assert!(home);

    // A check that was declined asks again under the same key, and other
    // entries never go under it.
    let mut declined = again.clone();
    let stop = register(&mut declined, |_, _| {
        Err(refused("operator_declined", Value::Null))
    })
    .unwrap_err();
    assert_eq!(stop.words, "You declined “Verify it’s you”.");
    assert_eq!(found(&declined), (None, false));
    assert_eq!(parts(&press(&setup, &groups, "c", Some(&declined))), sent);
    let home = setup.named_here(0).cloned().unwrap();
    setup.name_workspace(&home, "House".into());
    let other = parts(&press(&setup, &groups, "d", Some(&declined)));
    assert_eq!(other[0].1["newWorkspaces"][0]["name"], "House");
    assert!(other[0].1["requestKey"].as_str().unwrap().starts_with('d'));
}

#[test]
fn a_check_that_cant_be_shown_is_said_over_the_cards() {
    let (scan, known) = (walk_scan(), nothing_known());
    let groups = chats::groups(&scan, &known);
    let setup = in_home(&groups, &scan);
    for (reason, foot, over, cannot_ask) in [
        (
            "timeout",
            "“Verify it’s you” wasn’t answered in time.",
            "“Verify it’s you” wasn’t answered in time. Press Import again to go on; it asks \
             only for what’s left.",
            false,
        ),
        (
            "queue_full",
            "The projects weren’t added.",
            "The projects weren’t added. Verify it’s you is already open for something else. Answer it, then try again.",
            false,
        ),
        (
            "no_session",
            "The projects weren’t added.",
            "The projects weren’t added. This computer can’t ask you to verify it’s you, so nothing \
             was changed.",
            true,
        ),
    ] {
        let mut launch = press(&setup, &groups, "a", None);
        let refusal = register(&mut launch, |_, _| {
            Err(refused(
                "operator_presence_unavailable",
                json!({"reason": reason}),
            ))
        })
        .unwrap_err();
        assert_eq!(refusal.words, foot, "{reason}");
        assert_eq!(refusal.over_cards(None).as_deref(), Some(over), "{reason}");
        assert_eq!(refusal.cannot_ask, cannot_ask, "{reason}");
    }
}

#[test]
fn a_workspace_that_wasnt_made_is_named_with_its_reason() {
    let (scan, known) = (walk_scan(), nothing_known());
    let groups = chats::groups(&scan, &known);
    let setup = in_home(&groups, &scan);
    let mut launch = press(&setup, &groups, "a", None);
    let refusal = answered(
        &mut launch,
        &[
            ("Home", "workspace_exists"),
            ("old-notes", "workspace_not_created"),
            ("garden", "workspace_not_created"),
            ("shop", "workspace_not_created"),
        ],
    )
    .unwrap_err();
    assert_eq!(refusal.words, "3 projects weren’t added.");
    assert_eq!(
        cards(&setup, &launch, &refusal)[1].as_deref(),
        Some("The workspace Home wasn’t made for garden. This workspace already exists.")
    );
    // Home is asked for again: nothing says that this import made it.
    let next = parts(&press(&setup, &groups, "b", Some(&launch)));
    assert_eq!(next[0].1["newWorkspaces"][0]["name"], "Home");
}

/// Moving a project that exists asks for nothing and is no part of the batch.
/// The workspace it makes is there before the new projects go into it, and it
/// is moved into theirs after they made it.
#[test]
fn a_move_goes_before_the_new_projects_only_when_it_makes_their_workspace() {
    let (scan, known) = (scan(), known());
    let groups = chats::groups(&scan, &known);
    let listing: Registry = serde_json::from_value(json!({
        "workspaces": [{"workspaceId": "wk-acme", "name": "Acme"},
                       {"workspaceId": "wk-personal", "name": "Personal"}],
        "projects": [{"projectId": "pj-billing", "name": "billing-api",
                      "workspaceId": "wk-acme", "roots": ["/home/ada/Work/billing-api"]}],
    }))
    .unwrap();
    let mut setup = set_up(&scan, &known);
    name_new(&mut setup, 0, "Clients");
    setup.start_with_the_last(1, &groups);
    setup.projects[1].workspace = setup.projects[0].workspace.clone();
    let launch = press_with(&setup, &groups, &listing, "a", None);
    let sent = parts(&launch);
    assert_eq!(
        methods(&launch),
        ["assign_workspace", "project.register_many", "import.start"]
    );
    assert_eq!(sent[0].1["workspaceName"], "Clients");
    assert_eq!(sent[1].1["newWorkspaces"], json!([]));
    assert_eq!(
        sent[1].1["projects"][0]["workspaceId"],
        sent[0].1["workspaceId"]
    );

    // The new project comes first now, and makes the workspace.
    setup.projects.swap(0, 1);
    let mut launch = press_with(&setup, &groups, &listing, "a", None);
    let sent = parts(&launch);
    assert_eq!(
        methods(&launch),
        ["project.register_many", "assign_workspace", "import.start"]
    );
    assert_eq!(sent[0].1["newWorkspaces"][0]["name"], "Clients");
    assert_eq!(sent[1].1.get("workspaceName"), None);
    // Its refusal keeps the move back, which then goes as it was.
    answered(&mut launch, &[("field-notes", "root_conflict")]).unwrap_err();
    let again = parts(&press_with(&setup, &groups, &listing, "b", Some(&launch)));
    assert_eq!(again[1], sent[1]);
    assert_eq!(again[0].1["newWorkspaces"], json!([]));
}

#[test]
fn more_new_projects_than_one_request_takes_go_one_by_one() {
    let known = nothing_known();
    for (projects, together) in [(200, true), (201, false)] {
        let scan = Scan {
            chats: (0..projects)
                .map(|n| chat("opencode2", "Chat", &format!("/home/ada/w/p{n}"), HOUR))
                .collect(),
            ..scan()
        };
        let groups = chats::groups(&scan, &known);
        let mut setup = pages(&groups, &scan);
        for project in &mut setup.projects {
            project.workspace = Workspace::Existing("wk-home".into());
        }
        let launch = press(&setup, &groups, "a", None);
        let sent = methods(&launch);
        assert_eq!(sent.len(), if together { 2 } else { projects + 1 });
        assert_eq!(sent[0] == "project.register_many", together);
    }
}
