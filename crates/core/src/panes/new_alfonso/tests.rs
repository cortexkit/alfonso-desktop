use std::cell::RefCell;

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::wire::fleet::Fleet;
use crate::wire::projects::{Listing, Pending};

const WRITES: &str = include_str!("../../../../../fixtures/projects-place-v1/project-writes.json");
const CREATE: &str =
    include_str!("../../../../../fixtures/projects-place-v1/create-workspace.json");

#[test]
fn wizard_personas_are_due_early_and_retry_once_only_in_hire() {
    let mut personas = Personas::default();
    assert!(
        personas.due(false),
        "the workspace step must start the read"
    );
    personas.start();
    assert!(!personas.due(true), "Hire uses the early read in flight");
    personas.finish(Err::<PersonaChoices, _>(()));
    assert!(!personas.due(false), "list steps must not retry");
    assert!(personas.due(true), "Hire retries a failed early read");
    personas.start();
    personas.finish(Err::<PersonaChoices, _>(()));
    assert!(
        !personas.due(true),
        "backtracking cannot schedule another retry"
    );

    let mut personas = Personas::default();
    personas.start();
    personas.finish(Ok::<_, ()>(PersonaChoices {
        choices: Vec::new(),
    }));
    assert!(!personas.due(true), "Hire uses a completed early read");
}

fn listing() -> Listing {
    serde_json::from_value(json!({
        "workspaces": [
            {"workspaceId": "wk-studio", "name": "Studio", "root": "/fixture/studio",
             "approval": {"state": "approved"}},
            {"workspaceId": "wk-beehives", "name": "Beehives", "root": null},
        ],
        "projects": [
            {"projectId": "pj-atlas", "name": "Atlas", "workspaceId": "wk-studio",
             "roots": ["/fixture/atlas"]},
            {"projectId": "pj-sketches", "name": "Sketches", "workspaceId": "wk-studio",
             "roots": ["/fixture/sketches"]},
            {"projectId": "pj-beehives-web", "name": "beehives-web", "workspaceId": "wk-beehives",
             "roots": ["/fixture/beehives-web"]},
            {"projectId": "pj-notes", "name": "Field Notes", "roots": ["/fixture/notes"]},
        ],
    }))
    .unwrap()
}

fn studio() -> Space {
    Space::Listed {
        id: "wk-studio".into(),
        name: "Studio".into(),
    }
}

/// Two workspaces may have the same name. The shared list tells them apart by
/// these names.
#[test]
fn a_workspace_is_known_by_its_fonsos_and_without_one_by_its_projects() {
    let known_by = |fleet: &Fleet| -> Vec<Vec<String>> {
        let picker::List::Read(spaces) = picker::workspaces(Some(&listing()), false, fleet) else {
            panic!("the list was read")
        };
        spaces.into_iter().map(|space| space.known_by).collect()
    };
    let mut fleet = Fleet::default();
    assert_eq!(known_by(&fleet), vec![Vec::<String>::new(); 3]);

    let fonso = |id: &str, name: &str, role: &str| {
        json!({"agentId": id, "displayName": name, "tag": "", "labels": [], "role": role,
            "workspace": {"id": "wk-studio", "name": "Studio"},
            "project": {"id": "pj-atlas", "name": "Atlas", "canonicalRoot": "/fixture/atlas"}})
    };
    let body = json!({"result": {"generation": 1, "incarnation": "test", "logPosition": 0,
        "token": "test:1", "unchanged": false,
        "agents": [fonso("a-clio", "Clio", "hiree"), fonso("a-reed", "Reedling", "head")]}});
    let reply: cortexkit_agent_identity::AgentFleetIdentityReply =
        crate::wire::decode(&serde_json::to_vec(&body).unwrap()).unwrap();
    let cortexkit_agent_identity::Presence::Present(agents) = reply.agents else {
        panic!("the fleet is complete")
    };
    fleet.replace(agents);
    assert_eq!(
        known_by(&fleet),
        [
            vec!["Reedling", "Clio"],
            vec!["beehives-web"],
            vec!["Field Notes"]
        ]
    );
}

#[test]
fn a_new_project_with_no_folder_is_registered_with_no_roots() {
    let spot = Spot::NewProject {
        name: "Personal".into(),
        folder: None,
    };
    let ids = new_ids(&listing(), &garden(), &spot, "x").unwrap();
    assert_eq!(ids.project, "pj-personal-x");
    let pending = place_writes(&garden(), &spot, &ids, keys()).unwrap();
    let choice = pending.operation().unwrap().choice;
    let register: serde_json::Value = serde_json::from_str(choice.lines().next().unwrap()).unwrap();
    assert_eq!(register["method"], "register");
    assert_eq!(register["params"]["projectId"], "pj-personal-x");
    assert_eq!(register["params"]["roots"], serde_json::json!([]));
    let ids = new_ids(&listing(), &studio(), &spot, "x").unwrap();
    let listed = place_writes(&studio(), &spot, &ids, keys())
        .unwrap()
        .operation()
        .unwrap()
        .choice;
    let register: serde_json::Value = serde_json::from_str(&listed).unwrap();
    assert_eq!(register["params"]["roots"], serde_json::json!([]));
    assert_eq!(register["params"]["workspaceId"], "wk-studio");
}

#[test]
fn esc_empties_the_search_then_goes_back_a_step_and_closes_at_the_list() {
    assert_eq!(escape_in_list("new"), Escape::Clear);
    assert_eq!(escape_in_list(""), Escape::Close);

    let mut flow = Flow::new("new");
    assert_eq!(flow.escape("Res"), Escape::Clear);
    assert_eq!(flow.escape(""), Escape::Back);
    flow.enter_project(studio(), "stu");
    assert_eq!(flow.escape("atl"), Escape::Clear);
    assert_eq!(flow.escape(""), Escape::Back);
    flow.enter_hire(
        Spot::Project {
            id: "pj-atlas".into(),
            name: "Atlas".into(),
        },
        "atl",
    );
    // In the form, Esc goes back to the projects whatever its fields hold.
    assert_eq!(flow.escape("anything"), Escape::Back);

    assert_eq!(flow.back(), Back::ToStep("atl".into()));
    assert_eq!(flow.step(), &Step::Project(studio()));
    assert!(flow.went_back());
    assert_eq!(flow.back(), Back::ToStep("stu".into()));
    assert_eq!(flow.step(), &Step::Workspace);
    // From the workspace step, back is the command list, as it was typed.
    assert_eq!(flow.back(), Back::ToList("new".into()));
}

#[test]
fn backspace_goes_back_only_from_an_empty_search() {
    let mut flow = Flow::new("");
    assert!(flow.backspace_goes_back(""));
    assert!(!flow.backspace_goes_back("R"));
    flow.enter_project(studio(), "");
    assert!(flow.backspace_goes_back(""));
    flow.enter_hire(Spot::WorkspaceHead, "");
    // The form's own fields take their Backspace.
    assert!(!flow.backspace_goes_back(""));
}

#[test]
fn each_change_of_step_is_counted_for_its_entrance() {
    let mut flow = Flow::new("");
    let first = flow.changes();
    flow.enter_project(studio(), "");
    assert_eq!(flow.changes(), first + 1);
    assert!(!flow.went_back());
    flow.back();
    assert_eq!(flow.changes(), first + 2);
    assert!(flow.went_back());
    // A pick that doesn't belong to the step changes nothing.
    flow.enter_hire(Spot::WorkspaceHead, "");
    assert_eq!(flow.step(), &Step::Workspace);
    assert_eq!(flow.changes(), first + 2);
}

#[test]
fn the_crumbs_mark_what_the_press_on_hire_makes() {
    let mut flow = Flow::new("");
    assert_eq!(flow.crumbs(), [CRUMB]);
    flow.enter_project(
        Space::New {
            name: "Research".into(),
        },
        "Research",
    );
    assert_eq!(flow.crumbs(), [CRUMB, "Research (new)"]);
    flow.enter_hire(
        Spot::NewProject {
            name: "phrasebook".into(),
            folder: Some("/work/phrasebook".into()),
        },
        "",
    );
    assert_eq!(flow.crumbs(), [CRUMB, "Research (new)", "phrasebook (new)"]);
    flow.made(Some("wk-research"), "pj-phrasebook");
    assert_eq!(flow.crumbs(), [CRUMB, "Research", "phrasebook"]);
    assert_eq!(
        flow.step(),
        &Step::Hire(
            Space::Listed {
                id: "wk-research".into(),
                name: "Research".into()
            },
            Spot::Project {
                id: "pj-phrasebook".into(),
                name: "phrasebook".into()
            }
        )
    );
    // A workspace head's place is the workspace alone.
    let mut head = Flow::new("");
    head.enter_project(studio(), "");
    head.enter_hire(Spot::WorkspaceHead, "");
    assert_eq!(head.crumbs(), [CRUMB, "Studio"]);
}

fn new_project() -> Spot {
    Spot::NewProject {
        name: "planting".into(),
        folder: Some("/fixture/planting".into()),
    }
}

fn garden() -> Space {
    Space::New {
        name: "Garden".into(),
    }
}

fn keys() -> Keys<'static> {
    Keys {
        project: "project-key",
        workspace: "workspace-key",
    }
}

fn hire() -> Operation {
    Operation {
        kind: "hire",
        target: "pj-planting".into(),
        choice: "{\"name\":\"planting\"}".into(),
    }
}

#[test]
fn new_ids_are_free_in_the_registry_and_none_for_a_place_already_made() {
    let ids = new_ids(&listing(), &garden(), &new_project(), "x").unwrap();
    assert_eq!(
        ids,
        NewIds {
            project: "pj-planting-x".into(),
            workspace: Some("wk-garden-x".into()),
        }
    );
    // A project named as one already listed gets an id of its own, too.
    let atlas = Spot::NewProject {
        name: "Atlas".into(),
        folder: Some("/elsewhere/atlas".into()),
    };
    assert_eq!(
        new_ids(&listing(), &studio(), &atlas, "x").unwrap(),
        NewIds {
            project: "pj-atlas-x".into(),
            workspace: None,
        }
    );
    let listed = Spot::Project {
        id: "pj-atlas".into(),
        name: "Atlas".into(),
    };
    assert_eq!(new_ids(&listing(), &studio(), &listed, "x"), None);
    assert_eq!(
        new_ids(&listing(), &studio(), &Spot::WorkspaceHead, "x"),
        None
    );
}

#[test]
fn one_press_authorises_the_place_writes_then_the_hire_in_that_order() {
    let ids = new_ids(&listing(), &garden(), &new_project(), "x").unwrap();
    let place = place_writes(&garden(), &new_project(), &ids, keys()).unwrap();
    assert_eq!(place.next_op(), Some(Op::ProjectRegister));
    let operation = operation(Some(&place), hire());
    assert_eq!(operation.kind, KIND);
    assert_eq!(operation.target, "pj-planting");
    let lines: Vec<&str> = operation.choice.lines().collect();
    let place_op = place.operation().unwrap();
    let (register, assign) = place_op.choice.split_once('\n').unwrap();
    assert_eq!(
        lines,
        [
            "workspace.add",
            register,
            assign,
            "hire",
            "{\"name\":\"planting\"}"
        ],
        "the press names every write, the place's first"
    );
    assert!(register.contains("\"method\":\"register\"") && register.contains("project-key"));
    assert!(assign.contains("\"workspaceName\":\"Garden\"") && assign.contains("workspace-key"));
    // Another hire is another operation.
    let other = Operation {
        choice: "{\"name\":\"other\"}".into(),
        ..hire()
    };
    assert_ne!(super::operation(Some(&place), other), operation);
    // A place that is already made leaves the hire alone.
    assert_eq!(super::operation(None, hire()), hire());
    // Into a listed workspace, the project alone is made.
    let ids = new_ids(&listing(), &studio(), &new_project(), "x").unwrap();
    let place = place_writes(&studio(), &new_project(), &ids, keys()).unwrap();
    let place_op = place.operation().unwrap();
    assert_eq!(place_op.kind, Op::ProjectRegister.name());
    assert!(place_op.choice.contains("\"workspaceId\":\"wk-studio\""));
    // A listed project, or the workspace's head, makes nothing first.
    let listed = Spot::Project {
        id: "pj-atlas".into(),
        name: "Atlas".into(),
    };
    assert_eq!(place_writes(&studio(), &listed, &ids, keys()), None);
    assert_eq!(
        place_steps(&garden(), &new_project()),
        ["Add project planting", "Make workspace Garden"]
    );
    assert!(place_steps(&studio(), &listed).is_empty());
}

fn reply(case: &str) -> Result<Vec<u8>, CallError> {
    let records: Vec<Value> = [WRITES, CREATE]
        .into_iter()
        .flat_map(|file| serde_json::from_str::<Vec<Value>>(file).unwrap())
        .collect();
    let reply = &records
        .iter()
        .find(|record| record["case"] == case)
        .unwrap()["reply"];
    if reply.get("result").is_some() {
        Ok(serde_json::to_vec(reply).unwrap())
    } else {
        Err(CallError::Module(
            serde_json::from_value(reply.clone()).unwrap(),
        ))
    }
}

/// Sends `place` with the replies the sample gives, in turn.
async fn send(place: &mut Pending, replies: &[&str]) -> Result<(), Failure> {
    let sent = RefCell::new(0);
    place
        .send_with(|_| {
            let at = *sent.borrow();
            *sent.borrow_mut() += 1;
            std::future::ready(reply(replies[at]))
        })
        .await
}

#[tokio::test]
async fn a_failed_place_write_says_what_was_made_and_that_nobody_was_hired() {
    // The ids that the recorded answers are for.
    let ids = NewIds {
        project: "pj-planting".into(),
        workspace: Some("wk-garden".into()),
    };
    let mut place = place_writes(&garden(), &new_project(), &ids, keys()).unwrap();
    let failure = send(&mut place, &["register-root-conflict"])
        .await
        .unwrap_err();
    assert_eq!(
        place_refused(&place, &failure, &garden(), &new_project()),
        "planting wasn’t added. This folder already belongs to another project. No Fonso \
         was hired."
    );
    let mut place = place_writes(&garden(), &new_project(), &ids, keys()).unwrap();
    let failure = send(&mut place, &["register-first-project", "assign-name-taken"])
        .await
        .unwrap_err();
    // The project was made; the workspace wasn't. The next press sends only
    // what is left.
    assert_eq!(place.next_op(), Some(Op::ProjectAssignWorkspace));
    assert_eq!(
        place_refused(&place, &failure, &garden(), &new_project()),
        "planting was added, but workspace Garden wasn’t created. A Fonso’s name is \
         already in use in that workspace. No Fonso was hired."
    );
    let lost = place_refused(&place, &Failure::Unanswered, &garden(), &new_project());
    assert_eq!(
        lost,
        "planting was added, but no answer came about making workspace Garden. The change may \
         not have been made. Check the list. No Fonso was hired."
    );
    let fresh = place_writes(&garden(), &new_project(), &ids, keys()).unwrap();
    assert_eq!(
        place_refused(&fresh, &Failure::Unanswered, &garden(), &new_project()),
        "No answer came about adding planting. The change may not have been made. Check the \
         list. No Fonso was hired."
    );
}

/// Steps opened at their last one go back through the ones before it.
#[test]
fn steps_opened_at_the_hire_form_go_back_to_the_project_and_the_workspace() {
    let space = Space::New {
        name: "Personal".into(),
    };
    let spot = Spot::NewProject {
        name: "Personal".into(),
        folder: None,
    };
    let mut flow = Flow::at_hire(space.clone(), spot.clone());
    assert_eq!(flow.crumbs(), [CRUMB, "Personal (new)", "Personal (new)"]);
    assert_eq!(flow.back(), Back::ToStep(String::new()));
    assert_eq!(flow.step(), &Step::Project(space));
    assert_eq!(flow.back(), Back::ToStep(String::new()));
    assert_eq!(flow.step(), &Step::Workspace);
}

fn unplaced_notes() -> Spot {
    Spot::Unplaced {
        id: "pj-notes".into(),
        name: "Field Notes".into(),
    }
}

/// The steps at the question of which workspace Field Notes goes into.
fn asking() -> Flow {
    Flow::asking_workspace("pj-notes", "Field Notes")
}

/// Only a listed project that belongs to no workspace needs one picked, and
/// only once the registry listed the workspaces there are.
#[test]
fn a_hire_asks_for_a_workspace_only_for_a_listed_project_in_none() {
    let mut list = listing();
    assert_eq!(unplaced(&list, "pj-notes"), Some("Field Notes"));
    assert_eq!(unplaced(&list, "pj-atlas"), None);
    assert_eq!(unplaced(&list, "pj-elsewhere"), None);
    let notes = list.projects.as_mut().unwrap().last_mut().unwrap();
    notes.workspace_id = Some(String::new());
    assert_eq!(unplaced(&list, "pj-notes"), Some("Field Notes"));
    list.workspaces = None;
    assert_eq!(unplaced(&list, "pj-notes"), None);
}

#[test]
fn a_project_in_no_workspace_goes_through_the_question_to_the_form_and_back() {
    let mut flow = Flow::new("new");
    flow.enter_project(Space::Unassigned, "no");
    flow.enter_workspace_for("pj-notes".into(), "Field Notes".into(), "field");
    assert_eq!(flow.step(), asking().step());
    // The workspaces are offered without "No workspace", so it leads nowhere.
    flow.enter_hire_into(Space::Unassigned, "");
    assert_eq!(flow.step(), asking().step());
    assert_eq!(flow.escape("gar"), Escape::Clear);
    assert_eq!(flow.escape(""), Escape::Back);
    assert!(flow.backspace_goes_back(""));

    flow.enter_hire_into(garden(), "Garden");
    assert_eq!(flow.crumbs(), [CRUMB, "Garden (new)", "Field Notes"]);
    assert_eq!(flow.back(), Back::ToStep("Garden".into()));
    assert_eq!(flow.step(), asking().step());
    flow.enter_hire_into(studio(), "stu");
    assert_eq!(flow.crumbs(), [CRUMB, "Studio", "Field Notes"]);
    assert_eq!(flow.back(), Back::ToStep("stu".into()));
    assert_eq!(flow.back(), Back::ToStep("field".into()));
    assert_eq!(flow.step(), &Step::Project(Space::Unassigned));
    assert_eq!(flow.back(), Back::ToStep("no".into()));
    assert_eq!(flow.back(), Back::ToList("new".into()));

    // Steps opened at the question go back through the ones before it.
    let mut opened = asking();
    assert_eq!(opened.back(), Back::ToStep(String::new()));
    assert_eq!(opened.step(), &Step::Project(Space::Unassigned));
    assert_eq!(opened.back(), Back::ToStep(String::new()));
    assert_eq!(opened.step(), &Step::Workspace);
}

/// Once the press moved the project, it is a listed one of its workspace,
/// and going back shows that workspace's projects.
#[test]
fn a_moved_project_belongs_to_its_workspace_from_then_on() {
    let mut flow = asking();
    flow.enter_hire_into(garden(), "Garden");
    flow.made(Some("wk-garden"), "pj-notes");
    let listed = Space::Listed {
        id: "wk-garden".into(),
        name: "Garden".into(),
    };
    assert_eq!(
        flow.step(),
        &Step::Hire(
            listed.clone(),
            Spot::Project {
                id: "pj-notes".into(),
                name: "Field Notes".into()
            }
        )
    );
    flow.back();
    assert_eq!(flow.step(), &Step::Project(listed));
}

#[test]
fn one_press_authorises_the_move_then_the_hire() {
    let spot = unplaced_notes();
    let ids = new_ids(&listing(), &studio(), &spot, "x").unwrap();
    assert_eq!(ids.project, "pj-notes", "a moved project keeps its id");
    assert_eq!(ids.workspace, None);
    let place = place_writes(&studio(), &spot, &ids, keys()).unwrap();
    assert_eq!(place.ops(), [Op::ProjectAssignWorkspace]);
    let assign = serde_json::json!({
        "projectId": "pj-notes", "workspaceId": "wk-studio", "requestKey": "workspace-key",
    });
    assert_eq!(
        place.params_of(Op::ProjectAssignWorkspace),
        Some(&assign),
        "the move the Projects place makes from its menu"
    );
    let pressed = operation(Some(&place), hire());
    assert_eq!(pressed.kind, KIND);
    let moved = place.operation().unwrap();
    assert_eq!(
        pressed.choice,
        [moved.kind, &moved.choice, "hire", &hire().choice].join("\n"),
        "the press names the move first, then the hire"
    );
    assert_eq!(
        place_steps(&studio(), &spot),
        ["Move Field Notes to Studio"]
    );

    let ids = new_ids(&listing(), &garden(), &spot, "x").unwrap();
    assert_eq!(ids.workspace.as_deref(), Some("wk-garden-x"));
    let place = place_writes(&garden(), &spot, &ids, keys()).unwrap();
    assert_eq!(place.ops(), [Op::ProjectAssignWorkspace]);
    let made = place.params_of(Op::ProjectAssignWorkspace).unwrap();
    assert_eq!(made["workspaceId"], "wk-garden-x");
    assert_eq!(made["workspaceName"], "Garden");
    assert_eq!(made["requestKey"], "workspace-key");
    assert_eq!(place_steps(&garden(), &spot), ["Make workspace Garden"]);
    assert_eq!(place_writes(&Space::Unassigned, &spot, &ids, keys()), None);
}

#[test]
fn a_failed_move_says_so_and_that_nobody_was_hired() {
    let spot = unplaced_notes();
    let ids = new_ids(&listing(), &garden(), &spot, "x").unwrap();
    let refused = Failure::Refusal("operator_declined".into());
    let said = |space: &Space, failure: &Failure| {
        let place = place_writes(space, &spot, &ids, keys()).unwrap();
        place_refused(&place, failure, space, &spot)
    };
    assert_eq!(
        said(&studio(), &refused),
        "Field Notes wasn’t moved to Studio. Verifying it’s you didn’t complete, so nothing was \
         changed. No Fonso was hired."
    );
    assert_eq!(
        said(&garden(), &refused),
        "Workspace Garden wasn’t created. Verifying it’s you didn’t complete, so nothing was \
         changed. No Fonso was hired."
    );
    assert_eq!(
        said(&studio(), &Failure::Unanswered),
        "No answer came about moving Field Notes to Studio. The change may not have been made. \
         Check the list. No Fonso was hired."
    );
    assert_eq!(
        said(&garden(), &Failure::Unanswered),
        "No answer came about making workspace Garden. The change may not have been made. Check \
         the list. No Fonso was hired."
    );
}
