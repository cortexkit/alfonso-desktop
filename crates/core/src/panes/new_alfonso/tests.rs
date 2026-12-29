use std::cell::RefCell;

use cortexkit_agent_identity::{AgentFleetIdentityReply, Presence};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::wire::projects::{Listing, Pending};

const LIST: &str = include_str!("../../../../../fixtures/projects-place-v1/list.json");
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

/// The fleet of the pinned Projects sample: Mira heads Atlas, Neri works
/// under her, and Morgan heads the Studio workspace.
fn fleet() -> Fleet {
    let records: Vec<Value> = serde_json::from_str(LIST).unwrap();
    let body = serde_json::to_vec(&records[1]["reply"]).unwrap();
    let identities: AgentFleetIdentityReply = crate::wire::decode(&body).unwrap();
    let Presence::Present(agents) = identities.agents else {
        panic!("the sample has a full fleet")
    };
    let mut fleet = Fleet::default();
    fleet.replace(agents);
    fleet
}

/// Studio, whose folder is set and approved, with Atlas (headed by Mira)
/// and Sketches (no head yet); Beehives, with no folder, with beehives-web; and
/// Field Notes in no workspace.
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

fn words(sections: &[Section<Row<Pick>>]) -> Vec<(Option<&str>, String, Option<String>)> {
    sections
        .iter()
        .flat_map(|section| {
            section
                .entries
                .iter()
                .map(|row| (section.title, row.label.clone(), row.detail.clone()))
        })
        .collect()
}

fn workspace_rows(fleet: &Fleet, typed: &str) -> Vec<Section<Row<Pick>>> {
    let choices = Choices::Workspaces(workspaces(&listing(), fleet));
    rows(&Step::Workspace, &choices, typed)
}

#[test]
fn the_workspace_step_lists_each_workspace_with_its_counts_then_new_workspace() {
    assert_eq!(
        words(&workspace_rows(&fleet(), "")),
        [
            (
                None,
                "Beehives".into(),
                Some("1 project \u{b7} 0 Fonsos".into())
            ),
            (
                None,
                "Studio".into(),
                Some("2 projects \u{b7} 2 Fonsos".into())
            ),
            (
                None,
                "No workspace".into(),
                Some("1 project · 0 Fonsos".into())
            ),
            (None, NEW_WORKSPACE.into(), Some(TYPE_ITS_NAME.into())),
        ],
        "Studio's Fonsos are Mira and Neri in its projects"
    );
    // Before the fleet is read, how many Alfonsos is unknown, not none.
    let unread = workspace_rows(&Fleet::default(), "");
    assert_eq!(unread[0].entries[0].detail.as_deref(), Some("1 project"));
    // A workspace the registry lists picks that workspace.
    assert_eq!(unread[0].entries[1].action, Pick::Space(studio()));
}

#[test]
fn a_name_no_workspace_has_gives_one_row_that_makes_it() {
    let typed = workspace_rows(&fleet(), "Research");
    assert_eq!(
        words(&typed),
        [(
            None,
            "Create workspace \u{201c}Research\u{201d}".into(),
            Some(FIRST_PROJECT.into())
        )]
    );
    assert_eq!(
        typed[0].entries[0].action,
        Pick::Space(Space::New {
            name: "Research".into()
        })
    );
    // A part of a name shows the workspaces it matches, then the new one.
    let part: Vec<_> = words(&workspace_rows(&fleet(), "stu"))
        .into_iter()
        .map(|(_, label, _)| label)
        .collect();
    assert_eq!(part, ["Studio", "Create workspace \u{201c}stu\u{201d}"]);
    // A workspace's own name, in any case, offers no second one of it.
    let same: Vec<_> = words(&workspace_rows(&fleet(), " studio "))
        .into_iter()
        .map(|(_, label, _)| label)
        .collect();
    assert_eq!(same, ["Studio"]);
}

#[test]
fn unassigned_projects_are_searchable_without_any_create_or_head_actions() {
    let fleet = fleet();
    let mut list = listing();
    let mut project = list.projects.as_ref().unwrap().last().unwrap().clone();
    project.workspace_id = Some(String::new());
    project.name = "Loose project".into();
    list.projects.as_mut().unwrap().push(project);
    let spaces = Choices::Workspaces(workspaces(&list, &fleet));
    let matched = rows(&Step::Workspace, &spaces, "no workspace");
    assert_eq!(matched[0].entries[0].action, Pick::Space(Space::Unassigned));
    assert_eq!(
        matched[0].entries[0].detail.as_deref(),
        Some("2 projects · 0 Fonsos")
    );

    let step = Step::Project(Space::Unassigned);
    let choices = projects(&list, &fleet, &Space::Unassigned);
    let labels: Vec<_> = words(&rows(&step, &choices, ""))
        .into_iter()
        .map(|(_, label, _)| label)
        .collect();
    assert_eq!(labels, ["Field Notes", "Loose project"]);
    assert!(rows(&step, &choices, "Brand new project").is_empty());

    list.projects.as_mut().unwrap().retain(|project| {
        project
            .workspace_id
            .as_deref()
            .is_some_and(|id| !id.is_empty())
    });
    let spaces = Choices::Workspaces(workspaces(&list, &fleet));
    assert!(
        !rows(&Step::Workspace, &spaces, "")
            .iter()
            .flat_map(|section| &section.entries)
            .any(|row| row.action == Pick::Space(Space::Unassigned))
    );
}

#[test]
fn each_project_says_what_the_new_alfonso_becomes_there() {
    let step = Step::Project(studio());
    let choices = projects(&listing(), &fleet(), &studio());
    assert_eq!(
        words(&rows(&step, &choices, "")),
        [
            (
                Some(PROJECTS),
                "Atlas".into(),
                Some("Has a head: the new Fonso joins under Mira".into())
            ),
            (
                Some(PROJECTS),
                "Sketches".into(),
                Some("No head yet: the new Fonso becomes its head".into())
            ),
            (
                Some(PROJECTS),
                FROM_FOLDER.into(),
                Some(OPENS_PICKER.into())
            ),
            (Some(PROJECTS), NO_FOLDER.into(), Some(TYPE_ITS_NAME.into())),
            (
                Some(WORKSPACE),
                "Head of Studio".into(),
                Some("Leads every project in Studio, reports to you".into())
            ),
        ]
    );
    // Before the fleet is read, nobody can say whether a project has a
    // head, so no project says what the new Alfonso becomes there.
    let unread = projects(&listing(), &Fleet::default(), &studio());
    let unread = rows(&step, &unread, "");
    assert!(
        unread[0].entries[..2]
            .iter()
            .all(|row| row.detail.is_none())
    );
    // Typing narrows the rows, and a name no project has can make one.
    let typed: Vec<_> = words(&rows(&step, &choices, "sket"))
        .into_iter()
        .map(|(_, label, _)| label)
        .collect();
    assert_eq!(typed, ["Sketches", "Create project \u{201c}sket\u{201d}"]);
}

#[test]
fn a_name_no_project_has_gives_one_row_that_makes_it_with_no_folder() {
    let step = Step::Project(studio());
    let choices = projects(&listing(), &fleet(), &studio());
    let typed = rows(&step, &choices, " Hiring plan ");
    assert_eq!(
        words(&typed),
        [(
            Some(PROJECTS),
            "Create project \u{201c}Hiring plan\u{201d}".into(),
            Some(NO_FOLDER_DETAIL.into())
        )]
    );
    assert_eq!(
        typed[0].entries[0].action,
        Pick::WithoutFolder {
            name: "Hiring plan".into()
        }
    );
    // A project's own name, in any case, offers no second one of it.
    let same: Vec<_> = words(&rows(&step, &choices, "atlas"))
        .into_iter()
        .map(|(_, label, _)| label)
        .collect();
    assert_eq!(same, ["Atlas"]);
    // A new workspace's project step offers both ways to make its first
    // project, and with a name typed, the one without a folder.
    let new = Step::Project(garden());
    let none = projects(&listing(), &fleet(), &garden());
    assert_eq!(
        words(&rows(&new, &none, "")),
        [
            (
                Some(PROJECTS),
                FROM_FOLDER.into(),
                Some(OPENS_PICKER.into())
            ),
            (Some(PROJECTS), NO_FOLDER.into(), Some(TYPE_ITS_NAME.into())),
        ]
    );
    assert_eq!(
        words(&rows(&new, &none, "Personal")),
        [(
            Some(PROJECTS),
            "Create project \u{201c}Personal\u{201d}".into(),
            Some(NO_FOLDER_DETAIL.into())
        )]
    );
}

/// A project with no folder is registered with no roots, by the id the
/// hire names, and then its new workspace is made as for any project.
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
fn head_of_shows_only_for_a_workspace_whose_folder_is_set_and_approved() {
    let titles = |space: &Space, list: &Listing, fleet: &Fleet| -> Vec<Option<&'static str>> {
        let choices = projects(list, fleet, space);
        rows(&Step::Project(space.clone()), &choices, "")
            .iter()
            .map(|section| section.title)
            .collect()
    };
    assert_eq!(
        titles(&studio(), &listing(), &fleet()),
        [Some(PROJECTS), Some(WORKSPACE)]
    );
    // Beehives has no folder.
    let beehives = Space::Listed {
        id: "wk-beehives".into(),
        name: "Beehives".into(),
    };
    assert_eq!(titles(&beehives, &listing(), &fleet()), [Some(PROJECTS)]);
    // Studio's folder, set but not approved.
    let mut unapproved = listing();
    unapproved.workspaces.as_mut().unwrap()[0]
        .approval
        .as_mut()
        .unwrap()
        .state = ApprovalState::Unapproved;
    assert_eq!(titles(&studio(), &unapproved, &fleet()), [Some(PROJECTS)]);
    // A workspace still to be made has no folder and no project yet: only
    // the two ways to make its first project.
    let new = Space::New {
        name: "Research".into(),
    };
    let choices = projects(&listing(), &fleet(), &new);
    assert_eq!(
        words(&rows(&Step::Project(new.clone()), &choices, "")),
        [
            (
                Some(PROJECTS),
                FROM_FOLDER.into(),
                Some(OPENS_PICKER.into())
            ),
            (Some(PROJECTS), NO_FOLDER.into(), Some(TYPE_ITS_NAME.into())),
        ]
    );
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
    assert_eq!(flow.placeholder(), PICK_WORKSPACE);
    flow.enter_project(
        Space::New {
            name: "Research".into(),
        },
        "Research",
    );
    assert_eq!(flow.crumbs(), [CRUMB, "Research (new)"]);
    assert_eq!(flow.placeholder(), PICK_PROJECT);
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
        "planting wasn't added. This folder already belongs to another project. No Fonso \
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
        "planting was added, but workspace Garden wasn't created. A Fonso's name is \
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
fn the_question_lists_the_workspaces_without_no_workspace_and_makes_the_one_typed() {
    let flow = asking();
    assert_eq!(
        flow.question().as_deref(),
        Some("Which workspace should Field Notes go into?")
    );
    assert_eq!(flow.placeholder(), PICK_WORKSPACE);
    assert_eq!(flow.crumbs(), [CRUMB, "Field Notes"]);
    let choices = Choices::Workspaces(workspaces(&listing(), &fleet()));
    let shown = rows(flow.step(), &choices, "");
    let labels: Vec<_> = words(&shown)
        .into_iter()
        .map(|(_, label, _)| label)
        .collect();
    assert_eq!(labels, ["Beehives", "Studio", NEW_WORKSPACE]);
    assert_eq!(shown[0].entries[1].action, Pick::Space(studio()));

    let typed = rows(flow.step(), &choices, "Garden");
    assert_eq!(
        words(&typed),
        [(
            None,
            "Create workspace \u{201c}Garden\u{201d}".into(),
            Some("Its first project is Field Notes".into())
        )]
    );
    assert_eq!(typed[0].entries[0].action, Pick::Space(garden()));
    // Neither a workspace's own name nor the words for having none makes one.
    assert_eq!(rows(flow.step(), &choices, "studio")[0].entries.len(), 1);
    assert!(rows(flow.step(), &choices, "no workspace").is_empty());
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
        "Field Notes wasn't moved to Studio. Verifying it’s you didn’t complete, so nothing was \
         changed. No Fonso was hired."
    );
    assert_eq!(
        said(&garden(), &refused),
        "Workspace Garden wasn't created. Verifying it’s you didn’t complete, so nothing was \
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
fn rows(step: &Step, choices: &Choices, typed: &str) -> Vec<Section<Row<Pick>>> {
    super::rows(step, choices, typed, &[])
}

#[test]
fn another_computer_matches_each_name_without_interrupting_project_matches() {
    let step = Step::Project(Space::Listed {
        id: "studio".into(),
        name: "Studio".into(),
    });
    let choices = Choices::Projects {
        projects: ["Harbor", "Harbor notes"]
            .into_iter()
            .map(|name| ListedProject {
                id: name.into(),
                name: name.into(),
                head: None,
            })
            .collect(),
        head_of: false,
    };
    let computers = ["Harbor".into(), "Shed".into()];
    for query in ["harbor", "SHED", "computer", "server"] {
        let rows: Vec<_> = super::rows(&step, &choices, query, &computers)
            .into_iter()
            .flat_map(|section| section.entries)
            .collect();
        assert_eq!(rows.last().unwrap().action, Pick::AnotherComputer);
        if query == "harbor" {
            assert_eq!(rows.len(), 3);
            assert!(
                rows[..2]
                    .iter()
                    .all(|row| matches!(row.action, Pick::Project { .. }))
            );
        }
    }
    assert!(
        super::rows(&step, &choices, "unrelated", &computers)
            .iter()
            .flat_map(|section| &section.entries)
            .all(|row| row.action != Pick::AnotherComputer)
    );
}
