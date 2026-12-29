use std::cell::Cell;

use serde_json::{Value, json};

use super::super::launch::{Served, launch};
use super::super::setup::Workspace;
use super::*;
use crate::wire::projects::Listing as Registry;

fn registry() -> Registry {
    serde_json::from_value(json!({
        "workspaces": [
            {"workspaceId": "wk-acme", "name": "Acme"},
            {"workspaceId": "wk-personal", "name": "Personal"}
        ],
        "projects": [
            {"projectId": "pj-billing", "name": "billing-api", "workspaceId": "wk-acme",
             "roots": ["/home/ada/Work/billing-api"]}
        ]
    }))
    .unwrap()
}

/// Request keys k1, k2, … in the order the launch asks for them.
fn keys() -> impl FnMut() -> String {
    let next = Cell::new(0);
    move || {
        next.set(next.get() + 1);
        format!("k{}", next.get())
    }
}

/// The method and params of each part of what one press authorises.
fn parts(choice: &str) -> Vec<(String, Value)> {
    choice
        .lines()
        .map(|line| {
            let body: Value = serde_json::from_str(line).unwrap();
            (
                body["method"].as_str().unwrap().to_owned(),
                body["params"].clone(),
            )
        })
        .collect()
}

/// A new project is registered into the workspace picked before the start,
/// an existing project already there needs nothing, and the start carries
/// every Alfonso under its project's id, the head first.
#[test]
fn import_registers_a_new_project_then_starts() {
    let (scan, known) = (scan(), known());
    let setup = set_up(&scan, &known);
    let groups = chats::groups(&scan, &known);
    let launch = launch(&setup, &groups, &registry(), &models(), keys(), "x").unwrap();
    let operation = launch.operation();
    assert_eq!(operation.kind, "import.start");
    assert_eq!(operation.target, "k1");
    let parts = parts(&operation.choice);
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].0, "register");
    assert_eq!(
        parts[0].1,
        json!({"name": "field-notes", "projectId": "pj-field-notes-x",
               "requestKey": "k2", "roots": ["/home/ada/Work/field-notes"],
               "workspaceId": "wk-personal"})
    );
    let (method, start) = &parts[1];
    assert_eq!(method, "import.start");
    assert_eq!(start["requestKey"], "k1");
    let projects = start["projects"].as_array().unwrap();
    assert_eq!(projects[0]["projectId"], "pj-billing");
    assert_eq!(projects[0]["head"]["name"], "Ledger");
    assert_eq!(projects[0]["head"]["tag"], "LEDGER");
    // Each Alfonso names its project's own folder, also the one whose chat
    // worked in a folder inside it: that one may be gone, and the whole start
    // would be refused for it.
    let load = &setup.projects[0].ordered()[2].chat;
    let worked_in = scan.chats.iter().find(|chat| chats::key(chat) == *load);
    assert_eq!(worked_in.unwrap().folder, "/home/ada/Work/billing-api/load");
    for pick in [&projects[0]["head"], &projects[0]["hires"][1]] {
        assert_eq!(pick["folder"], "/home/ada/Work/billing-api");
    }
    assert_eq!(projects[1]["head"]["folder"], "/home/ada/Work/field-notes");
    for project in start["projects"].as_array().unwrap() {
        let hires = project["hires"].as_array().unwrap();
        for pick in std::iter::once(&project["head"]).chain(hires) {
            let folder = pick["folder"].as_str().expect("a folder");
            assert!(folder.starts_with('/'), "{folder} is absolute");
        }
    }
    assert_eq!(projects[0]["head"]["model"]["model"], "claude-opus-4-7");
    assert_eq!(
        projects[0]["hires"]
            .as_array()
            .unwrap()
            .iter()
            .map(|hire| hire["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec!["Hook", "Load"]
    );
    assert_eq!(projects[0]["hires"][1]["model"]["model"], "gpt-6.2");
    assert_eq!(projects[1]["projectId"], "pj-field-notes-x");
    assert_eq!(
        projects[1]["head"]["chat"]["session"],
        "ses-Field notes app"
    );
    assert_eq!(launch.projects["pj-field-notes-x"], "field-notes");
    assert_eq!(launch.avatars.len(), 5);
}

/// The old store knows which of its projects each chat was in. Their ids go
/// with the new project that the chat goes to, so its memories come also where
/// the folder has become another project since. An import takes each once: one
/// whose chats go two ways goes where most of them go. Modules that don't take
/// the ids get none.
#[test]
fn the_picked_chats_bring_their_old_projects() {
    let (mut scan, known) = (scan(), known());
    let setup = set_up(&scan, &known);
    let first = setup.projects[0].ordered().len();
    assert_eq!((first, setup.projects[1].ordered().len()), (3, 2));
    let mut was_in = |project: usize, at: usize, olds: &[&str]| {
        let chat = &setup.projects[project].ordered()[at].chat;
        let chat = scan.chats.iter_mut().find(|one| chats::key(one) == *chat);
        chat.unwrap().old_projects = olds.iter().map(|&old| old.into()).collect();
    };
    was_in(0, 0, &["billing-before-git", "billing"]);
    was_in(0, 1, &["billing", "shared"]);
    was_in(1, 0, &["shared"]);
    was_in(1, 1, &["shared", "notes"]);
    let groups = chats::groups(&scan, &known);
    let named = |old_projects: bool| {
        let served = Served {
            old_projects,
            ..Served::default()
        };
        let launch = super::super::launch::Launch::from_review(
            &setup,
            &groups,
            &registry(),
            &models(),
            keys(),
            None,
            served,
        );
        let sent = parts(&launch.unwrap().operation().choice);
        let start = &sent.last().unwrap().1;
        [0, 1].map(|at| start["projects"][at]["oldProjects"].clone())
    };
    let mut both = named(true);
    for olds in &mut both {
        let olds = olds.as_array_mut().unwrap();
        olds.sort_by_key(|old| old.as_str().unwrap().to_owned());
    }
    assert_eq!(
        both,
        [
            json!(["billing", "billing-before-git"]),
            json!(["notes", "shared"])
        ]
    );
    assert_eq!(named(false), [Value::Null, Value::Null]);
}

/// A workspace the page makes is made by the move of its project into it,
/// as the Projects place makes one; two projects naming the same new
/// workspace share it; an existing project moved elsewhere is assigned.
#[test]
fn import_makes_or_moves_into_the_workspace_picked() {
    let (scan, known) = (scan(), known());
    let mut setup = set_up(&scan, &known);
    name_new(&mut setup, 0, "Clients");
    name_new(&mut setup, 1, " clients ");
    let groups = chats::groups(&scan, &known);
    let launch = launch(&setup, &groups, &registry(), &models(), keys(), "x").unwrap();
    let made = parts(&launch.operation().choice);
    let methods: Vec<_> = made.iter().map(|(method, _)| method.as_str()).collect();
    assert_eq!(
        methods,
        vec!["assign_workspace", "register", "import.start"]
    );
    assert_eq!(
        made[0].1,
        json!({"projectId": "pj-billing", "requestKey": "k2",
               "workspaceId": "wk-clients-x", "workspaceName": "Clients"})
    );
    assert_eq!(made[1].1["workspaceId"], "wk-clients-x");

    setup.projects[0].workspace = Workspace::Existing("wk-personal".into());
    name_new(&mut setup, 1, "Field");
    let launched =
        super::super::launch::launch(&setup, &groups, &registry(), &models(), keys(), "x").unwrap();
    let parts = parts(&launched.operation().choice);
    let methods: Vec<_> = parts.iter().map(|(method, _)| method.as_str()).collect();
    assert_eq!(
        methods,
        vec![
            "assign_workspace",
            "register",
            "assign_workspace",
            "import.start"
        ]
    );
    assert_eq!(
        parts[0].1,
        json!({"projectId": "pj-billing", "requestKey": "k2", "workspaceId": "wk-personal"})
    );
    assert_eq!(parts[2].1["workspaceName"], "Field");
}

/// Nothing launches while a page lacks its workspace or a model; a write
/// that went through is left out of the next press, which sends only what
/// remains.
#[test]
fn import_waits_for_every_choice_and_resumes_after_a_failure() {
    let (scan, known) = (scan(), known());
    let groups = chats::groups(&scan, &known);
    let mut setup = set_up(&scan, &known);
    setup.projects[1].workspace = Workspace::Unpicked;
    assert!(launch(&setup, &groups, &registry(), &models(), keys(), "x").is_none());
    setup.projects[1].workspace = Workspace::Existing("wk-personal".into());
    assert!(launch(&setup, &groups, &registry(), &Models::new(), keys(), "x").is_none());
    let mut launched = launch(&setup, &groups, &registry(), &models(), keys(), "x").unwrap();
    let registered = json!({"projectId": "pj-field-notes-x", "name": "field-notes",
        "roots": ["/home/ada/Work/field-notes"], "folderApprovals": null,
        "generation": 3, "noop": false});
    let sent = super::walk_tests::register(&mut launched, |_, _| Ok(registered.clone()));
    assert_eq!(sent, Ok(()));
    let remaining = parts(&launched.operation().choice);
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].0, "import.start");

    let review = |setup: &Setup, old, prefix: &str| {
        let mut next = keys();
        super::super::launch::Launch::from_review(
            setup,
            &groups,
            &registry(),
            &models(),
            || format!("{prefix}-{}", next()),
            Some(old),
            Served::default(),
        )
        .unwrap()
    };
    let retry = review(&setup, &launched, "retry");
    assert_eq!(
        retry.operation(),
        launched.operation(),
        "an unchanged retry recovers a lost reply"
    );

    // The list still shows field-notes as new. Its registration succeeded,
    // so a change of workspace now needs just an assignment, not a register.
    setup.projects[1].workspace = Workspace::Existing("wk-acme".into());
    let moved = review(&setup, &retry, "move");
    let steps = parts(&moved.operation().choice);
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].0, "assign_workspace");
    assert_eq!(steps[0].1["projectId"], "pj-field-notes-x");
    assert_eq!(steps[0].1["workspaceId"], "wk-acme");
    assert_eq!(steps[0].1["requestKey"], "move-k2");
    assert_eq!(steps[1], remaining[0], "the start body did not change");
    assert_eq!(
        review(&setup, &moved, "again").operation(),
        moved.operation()
    );

    setup.projects[0].alfonsos[0].name = "Revised".into();
    let renamed = review(&setup, &moved, "edit");
    let edited = parts(&renamed.operation().choice);
    assert_eq!(edited[0], steps[0], "the assignment keeps its key");
    assert_eq!(edited[1].1["projects"][0]["head"]["name"], "Revised");
    assert_eq!(edited[1].1["requestKey"], "edit-k1");
    assert_ne!(renamed.key, moved.key);
    assert_eq!(renamed.operation().target, renamed.key);
}

#[test]
fn a_revised_workspace_never_reuses_an_assignment_for_another_workspace() {
    let (scan, known) = (scan(), known());
    let groups = chats::groups(&scan, &known);
    let mut setup = set_up(&scan, &known);
    setup.projects[0].workspace = Workspace::Existing("wk-personal".into());
    let first = launch(&setup, &groups, &registry(), &models(), keys(), "x").unwrap();
    let initial = parts(&first.operation().choice);
    assert_eq!(initial[0].0, "assign_workspace");
    name_new(&mut setup, 0, "Studio");
    let mut next = keys();
    let revised = super::super::launch::Launch::from_review(
        &setup,
        &groups,
        &registry(),
        &models(),
        || format!("new-{}", next()),
        Some(&first),
        Served::default(),
    )
    .unwrap();
    let sent = parts(&revised.operation().choice);
    assert_eq!(sent.len(), 3);
    assert_eq!(sent[0].1["workspaceName"], "Studio");
    assert_ne!(sent[0].1["requestKey"], initial[0].1["requestKey"]);
    assert_eq!(sent[1..], initial[1..]);
}

/// Prefrontal's start refusals use the review's words; an unknown code or no
/// answer uses the fallback.
#[test]
fn a_refused_start_says_why_in_plain_words() {
    use super::super::launch::refusal;
    use crate::wire::import_run::{StartFailure, start_reply};
    let names = std::collections::BTreeMap::from([("pj-ada".to_owned(), "billing-api".to_owned())]);
    let says = |file: &str| {
        let body = recorded(file)["replies"][0].clone();
        let failure = start_reply(Err(subc_client_rs::CallError::Module(
            serde_json::from_value(body).unwrap(),
        )))
        .unwrap_err();
        refusal(&failure, &names)
    };
    assert_eq!(
        says("start-project-head-pending.json"),
        "An earlier import is still making a head for billing-api. Open it from Settings or Projects."
    );
    assert_eq!(
        says("start-import-in-progress.json"),
        "Another import is running. Open it from Settings or Projects."
    );
    assert_eq!(
        says("start-chat-already-imported.json"),
        "A chat you picked was imported meanwhile. Scan again."
    );
    assert_eq!(
        says("start-too-many-chats.json"),
        "Pick up to 21 chats per project and 50 in all."
    );
    assert_eq!(
        says("start-blank-tag.json"),
        "The import details weren't accepted."
    );
    assert_eq!(
        says("start-request-key-conflict.json"),
        "The earlier attempt had different details."
    );
    assert_eq!(
        says("start-projects-unavailable.json"),
        "The project list can't be read right now, so nothing was started. Try again in a moment."
    );
    assert_eq!(
        says("start-operator-required.json"),
        "Only the desktop app on this computer can import chats."
    );
    let again = "The import couldn't start. Try again in a moment.";
    let refused = |code: &str| {
        let failure = StartFailure::Refused {
            code: code.into(),
            message: "backend refusal".into(),
            project: None,
            import: None,
            cannot_ask: false,
        };
        refusal(&failure, &names)
    };
    for code in ["operator_declined", "operator_presence_unavailable"] {
        assert_eq!(
            refused(code),
            "Verifying it’s you didn’t complete, so nothing was imported. Try again."
        );
    }
    assert_eq!(
        refused("operator_confirmation_busy"),
        "Verify it\u{2019}s you is already open for something else. Answer it, then try again."
    );
    assert_eq!(refused("unknown"), again);
    assert_eq!(refusal(&StartFailure::Unanswered, &names), again);
}

/// The service accepts a `head` and up to 20 `hires` even when all 21
/// will report to the existing head. No slot is spent on that supervisor.
#[test]
fn all_twenty_one_chats_can_report_to_an_existing_head() {
    let (mut scan, mut known) = (scan(), known());
    known.projects[0].head = Some("Ada".into());
    scan.chats.extend((1..=18).map(|i| {
        chat(
            "pi",
            &format!("Task {i}"),
            "/home/ada/Work/billing-api",
            i * DAY,
        )
    }));
    let groups = chats::groups(&scan, &known);
    let mut setup = set_up(&scan, &known);
    setup.projects.truncate(1);
    let picks = &mut setup.projects[0].alfonsos;
    assert_eq!(picks.len(), 21);
    for (i, pick) in picks.iter_mut().enumerate() {
        pick.name = format!("Hire{i}");
    }
    let models = models();
    let names = crate::wire::model_names::Names::default();
    let cards = super::super::review::cards(&setup, &groups, &known, &models, &names);
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].lines.len(), 21);
    assert!(
        cards[0]
            .lines
            .iter()
            .all(|line| line.role == "Reports to Ada")
    );
    let launch = launch(&setup, &groups, &registry(), &models, keys(), "x").unwrap();
    let calls = parts(&launch.operation().choice);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "import.start");
    let project = &calls[0].1["projects"][0];
    let hires = project["hires"].as_array().unwrap();
    assert_eq!(hires.len(), 20);
    for (sent, shown) in std::iter::once(&project["head"])
        .chain(hires)
        .zip(&cards[0].lines)
    {
        assert_eq!(sent["chat"]["session"], shown.chat.session);
        assert_eq!(sent["name"], shown.name);
    }
}

/// A project that already has a head goes beside one without, in the
/// start's usual shape: the first chat its page lists as the head, the rest
/// as hires, in the order the review shows them. It keeps its workspace, so
/// it gets no registry change even when its page held another workspace
/// before the registry showed the head. Without a workspace it joins the
/// one picked, as any project does.
#[test]
fn a_project_with_a_head_keeps_its_workspace_and_sends_its_picks_in_page_order() {
    let (scan, mut known) = (scan(), known());
    known.projects[0].head = Some("Ada".into());
    let groups = chats::groups(&scan, &known);
    let mut setup = set_up(&scan, &known);
    let names = crate::wire::model_names::Names::default();
    let review = super::super::review::cards(&setup, &groups, &known, &models(), &names);
    let shown: Vec<Vec<&str>> = review
        .iter()
        .map(|card| card.lines.iter().map(|line| line.name.as_str()).collect())
        .collect();
    for held in [
        Workspace::Existing("wk-acme".into()),
        Workspace::Existing("wk-personal".into()),
        Workspace::New(GroupKey::Project("pj-billing".into())),
        Workspace::Unpicked,
    ] {
        setup.projects[0].workspace = held.clone();
        let launched = launch(&setup, &groups, &registry(), &models(), keys(), "x")
            .unwrap_or_else(|| panic!("{held:?} launches"));
        let parts = parts(&launched.operation().choice);
        let methods: Vec<_> = parts.iter().map(|(method, _)| method.as_str()).collect();
        assert_eq!(methods, vec!["register", "import.start"], "{held:?}");
        let projects = parts[1].1["projects"].as_array().unwrap();
        let sent: Vec<Vec<&str>> = projects
            .iter()
            .map(|project| {
                std::iter::once(&project["head"])
                    .chain(project["hires"].as_array().unwrap())
                    .map(|pick| pick["name"].as_str().unwrap())
                    .collect()
            })
            .collect();
        assert_eq!(
            sent, shown,
            "{held:?}: the request goes in the review's order"
        );
        assert_eq!(projects[0]["projectId"], "pj-billing");
        assert_eq!(projects[0]["head"]["name"], "Ledger");
        assert_eq!(projects[1]["head"]["name"], "Notes");
    }

    known.projects[0].workspace = None;
    let groups = chats::groups(&scan, &known);
    setup.projects[0].workspace = Workspace::Unpicked;
    assert!(launch(&setup, &groups, &registry(), &models(), keys(), "x").is_none());
    setup.projects[0].workspace = Workspace::Existing("wk-personal".into());
    let launched = launch(&setup, &groups, &registry(), &models(), keys(), "x").unwrap();
    let parts = parts(&launched.operation().choice);
    let methods: Vec<_> = parts.iter().map(|(method, _)| method.as_str()).collect();
    assert_eq!(
        methods,
        vec!["assign_workspace", "register", "import.start"]
    );
    assert_eq!(
        parts[0].1,
        json!({"projectId": "pj-billing", "requestKey": "k2", "workspaceId": "wk-personal"})
    );
}

/// A press that installs a program first names it before everything else,
/// and a run that made nothing is followed by a start under a new key.
#[test]
fn a_press_names_the_program_it_installs_before_the_import() {
    let (scan, known) = (scan(), known());
    let setup = set_up(&scan, &known);
    let groups = chats::groups(&scan, &known);
    let review = |key: &'static str, before: Option<&super::super::launch::Launch>| {
        super::super::launch::Launch::from_review(
            &setup,
            &groups,
            &registry(),
            &models(),
            || key.into(),
            before,
            Served::default(),
        )
        .unwrap()
    };
    let first = review("first", None);
    let named = parts(&first.operation_after(&["opencode"]).choice);
    assert_eq!(
        named[0],
        ("harness.install".to_owned(), json!({"harness": "opencode"}))
    );
    assert_eq!(named[1..], parts(&first.operation().choice)[..]);
    assert_eq!(review("second", Some(&first)).key, "first");
    assert_eq!(review("second", Some(&first.accepted())).key, "second");
}
