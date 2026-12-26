use serde_json::Value;

use super::*;
use crate::wire::conn::PairedError;
use crate::wire::projects::{PairedStop, StepError};

const REFUSALS: &str = include_str!(
    "../../../../../../fixtures/paired-app-actions-v1/project-placement-refusals-v1.1.json"
);

/// Each recorded refusal of `register`, as a paired step's stop reads it.
fn recorded_refusals() -> Vec<PairedRefusal> {
    let rows: Vec<Value> = serde_json::from_str(REFUSALS).unwrap();
    rows.iter()
        .map(|row| {
            let reply = &row["reply"];
            let error = PairedError::Refused {
                code: reply["code"].as_str().unwrap().into(),
                message: reply["message"].as_str().unwrap().into(),
                detail: reply.get("detail").cloned(),
            };
            match error.stop(Op::ProjectRegister, None) {
                PairedStop::Refused(refusal) => refusal,
                other => panic!("a refusal, not {other:?}"),
            }
        })
        .collect()
}

fn offers(shared: &[Op], unknown: &[Op]) -> impl Fn(Op) -> Offer {
    let shared = shared.to_vec();
    let unknown = unknown.to_vec();
    move |op| {
        if unknown.contains(&op) {
            Offer::Unknown
        } else if shared.contains(&op) {
            Offer::Shared
        } else {
            Offer::Absent
        }
    }
}

const ALL: [Op; 4] = [
    Op::ProjectsEnumerate,
    Op::ProjectRegister,
    Op::ProjectAssignWorkspace,
    Op::ProjectSetWorkspaceRoot,
];

#[test]
fn the_computer_choice_takes_the_first_state_that_holds() {
    let every = offers(&ALL, &[]);
    assert_eq!(Entry::of(Link::None, &every, false), None);
    assert_eq!(Entry::of(Link::NotYet, &every, true), Some(Entry::Away));
    assert_eq!(
        Entry::of(Link::Ready, offers(&[], &ALL), false),
        Some(Entry::Checking)
    );
    // Not saying one operation yet outranks not sharing another.
    assert_eq!(
        Entry::of(Link::Ready, offers(&[], &[Op::ProjectRegister]), false),
        Some(Entry::Checking)
    );
    assert_eq!(
        Entry::of(Link::Ready, offers(&[Op::ProjectRegister], &[]), false),
        Some(Entry::NotShared)
    );
    assert_eq!(
        Entry::of(Link::Ready, offers(&[Op::ProjectsEnumerate], &[]), true),
        Some(Entry::NoProjects),
        "both writes missing say the first"
    );
    let no_assign = offers(&[Op::ProjectsEnumerate, Op::ProjectRegister], &[]);
    assert_eq!(
        Entry::of(Link::Ready, &no_assign, true),
        Some(Entry::NoWorkspaces)
    );
    assert_eq!(
        Entry::of(Link::Ready, &no_assign, false),
        Some(Entry::Ready),
        "a new project needs no workspace change"
    );
    // Neither the workspace folder nor browsing is needed to pick it.
    assert_eq!(
        Entry::of(
            Link::Ready,
            offers(
                &[
                    Op::ProjectsEnumerate,
                    Op::ProjectRegister,
                    Op::ProjectAssignWorkspace
                ],
                &[]
            ),
            true
        ),
        Some(Entry::Ready)
    );
}

#[test]
fn each_state_says_why_in_its_words() {
    let said: Vec<String> = [
        Entry::Away,
        Entry::Checking,
        Entry::NotShared,
        Entry::NoProjects,
        Entry::NoWorkspaces,
        Entry::Ready,
    ]
    .into_iter()
    .map(|entry| entry.words("Workshop"))
    .collect();
    assert_eq!(
        said,
        [
            "Workshop (away)",
            "Workshop · Checking…",
            "Workshop · Folders not shared",
            "Workshop · Can’t add projects",
            "Workshop · Can’t add workspaces",
            "Workshop",
        ]
    );
    assert_eq!(unavailable("Workshop"), "Workshop · Unavailable");
    assert_eq!(
        workspace_missing("Workshop"),
        "This workspace isn’t on Workshop."
    );
    assert_eq!(browse_title("Workshop"), "Choose a folder on Workshop");
}

#[test]
fn the_browser_says_what_the_folder_is_for_by_plain_names() {
    assert_eq!(
        Purpose::NewProject(Some("Bakehouse")).words(),
        "New project in Bakehouse"
    );
    assert_eq!(Purpose::NewProject(None).words(), "New project");
    assert_eq!(
        Purpose::NewWorkspace(Some("Garden")).words(),
        "Folder for Garden"
    );
    assert_eq!(
        Purpose::NewWorkspace(Some("  ")).words(),
        "Folder for the new workspace"
    );
    assert_eq!(
        Purpose::FirstProject(Some("Garden")).words(),
        "First project in Garden"
    );
    assert_eq!(
        Purpose::FirstProject(None).words(),
        "First project in the new workspace"
    );
    assert_eq!(
        Purpose::Workspace("Garden").words(),
        "Workspace folder for Garden"
    );
}

#[test]
fn a_whole_change_says_what_was_made_and_claims_no_approval() {
    let project = Change::Project { project: "Field" };
    let workspace = Change::Workspace {
        workspace: "Garden",
        project: "planner",
    };
    assert_eq!(project.done("Workshop", false), "Added Field on Workshop.");
    assert_eq!(
        workspace.done("Workshop", false),
        "Added workspace Garden with planner on Workshop."
    );
    assert_eq!(
        Change::Folder {
            workspace: "Garden",
            set: true
        }
        .done("Workshop", false),
        "Changed the folder for Garden on Workshop."
    );
    assert_eq!(
        Change::Folder {
            workspace: "Garden",
            set: false
        }
        .done("Workshop", false),
        "Cleared the folder for Garden on Workshop."
    );
    assert_eq!(
        project.done("Workshop", true),
        "Added Field on Workshop. The folder still needs approval on Workshop."
    );
}

#[test]
fn a_problem_follows_what_was_confirmed_once() {
    let workspace = Change::Workspace {
        workspace: "Garden",
        project: "planner",
    };
    assert_eq!(workspace.prefix(&[], "Workshop"), None);
    assert_eq!(
        workspace
            .prefix(&[Op::ProjectRegister], "Workshop")
            .as_deref(),
        Some("Added planner on Workshop.")
    );
    assert_eq!(
        workspace
            .prefix(
                &[Op::ProjectRegister, Op::ProjectAssignWorkspace],
                "Workshop"
            )
            .as_deref(),
        Some("Added workspace Garden with planner on Workshop.")
    );
    let folder = Change::Folder {
        workspace: "Garden",
        set: true,
    };
    assert_eq!(
        folder.prefix(&[Op::ProjectSetWorkspaceRoot], "Workshop"),
        None
    );
    assert_eq!(
        workspace.uncertain(Op::ProjectAssignWorkspace, "Workshop"),
        "Workshop didn’t confirm whether workspace Garden was created."
    );
    assert_eq!(
        workspace.uncertain(Op::ProjectRegister, "Workshop"),
        "Workshop didn’t confirm whether planner was added."
    );
    assert_eq!(
        workspace.uncertain(Op::ProjectSetWorkspaceRoot, "Workshop"),
        "Workshop didn’t confirm whether the folder for Garden changed."
    );
    assert_eq!(unsent("Workshop"), "Couldn’t send the change to Workshop.");
    assert_eq!(
        different_details("Workshop"),
        "This project has different details on Workshop. Cancel and check the project."
    );
    assert_eq!(
        cannot_continue("Workshop"),
        "This change can’t continue on Workshop. Cancel and check what was added."
    );
    assert_eq!(
        folder_changed("Workshop"),
        "The folder on Workshop changed. Review it again."
    );
}

#[test]
fn each_recorded_refusal_gives_its_reason_after_the_step_refused() {
    let refusals = recorded_refusals();
    let project = Change::Project { project: "Field" };
    let said: Vec<String> = refusals
        .iter()
        .map(|refusal| project.refused(Op::ProjectRegister, "Workshop", refusal))
        .collect();
    assert_eq!(
        said,
        [
            "Couldn’t add Field on Workshop. Verifying it\u{2019}s you didn\u{2019}t complete.",
            "Couldn’t add Field on Workshop. Set up approvals for Workshop in Computers.",
            "Couldn’t add Field on Workshop. This change isn’t allowed from here.",
        ]
    );
    let workspace = Change::Workspace {
        workspace: "Garden",
        project: "planner",
    };
    assert_eq!(
        workspace.refused(Op::ProjectAssignWorkspace, "Workshop", &refusals[0]),
        "Couldn’t create workspace Garden on Workshop. Verifying it\u{2019}s you didn\u{2019}t complete."
    );
    assert_eq!(
        workspace.refused(Op::ProjectSetWorkspaceRoot, "Workshop", &refusals[2]),
        "Couldn’t change the folder for Garden on Workshop. This change isn’t allowed from here."
    );
    // The same presence refusal with no reason given is not a missing key.
    let present = PairedRefusal {
        failure: Failure::Refusal("operator_presence_unavailable".into()),
        missing_key: false,
    };
    assert_eq!(
        project.refused(Op::ProjectRegister, "Workshop", &present),
        "Couldn’t add Field on Workshop. Workshop couldn’t verify it’s you."
    );
    let unknown = PairedRefusal {
        failure: Failure::Refusal("something_new".into()),
        missing_key: false,
    };
    assert_eq!(
        project.refused(Op::ProjectRegister, "Workshop", &unknown),
        "Couldn’t add Field on Workshop."
    );
    for said in &said {
        assert!(!said.contains("nothing was changed"), "{said}");
    }
}
