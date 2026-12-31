use super::*;
use crate::wire::projects::removal::preview;
use serde_json::{Value, json};

fn project(effects: Value) -> Plan {
    let reply = json!({"result": {
        "project": {"project_id": "quincefold", "name": "quincefold"},
        "workspace": {"workspace_id": "home", "name": "Home"},
        "shared": true,
        "computers": [{"machine_id": "here", "folders": 1}],
        "effects": effects,
        "plan_digest": "a".repeat(64),
    }});
    preview(
        &Target::Project("quincefold".into()),
        Ok(reply.to_string().into_bytes()),
    )
    .unwrap()
}

#[test]
fn removal_names_up_to_three_computers_from_the_membership() {
    let plan = project(json!([
        {"code": "registration_removed"}, {"code": "folders_kept"}, {"code": "workspace_kept"}
    ]));
    let computers = ["Kitchen table", "Garden shed", "Attic", "Workshop"];
    for (count, place) in [
        (0, "all your computers"),
        (1, "Kitchen table"),
        (2, "Kitchen table and Garden shed"),
        (3, "Kitchen table, Garden shed and Attic"),
        (4, "all your computers"),
    ] {
        assert_eq!(
            named_consequences(&plan, &computers[..count])[0],
            format!(
                "This removes the project from CortexKit on {place}. Its folders and files stay on disk."
            )
        );
    }
}

#[test]
fn removal_lists_each_project_consequence_once_in_service_order() {
    let plan = project(json!([
        {"code": "registration_removed"},
        {"code": "folders_kept"},
        {"code": "workspace_kept"},
        {"code": "project_kind_cleared"},
        {"code": "memory_pack_cleared"},
        {"code": "catalog_uses_removed", "count": 2},
        {"code": "folder_approvals_removed", "count": 1},
        {"code": "project_expertise_cleared"},
        {"code": "retired_alfonsos_kept", "count": 1}
    ]));
    assert_eq!(
        consequences(&plan),
        [
            "This removes the project from CortexKit on all your computers. Its folders and files stay on disk.",
            "The workspace “Home” stays.",
            "The project’s kind is cleared.",
            "The project’s memory pack selection is cleared.",
            "Catalog stops listing this project as a user of 2 packages.",
            "One folder approval on this computer ends.",
            "Your expertise setting for this project is cleared.",
            "Future backups no longer include these folders as part of this project.",
        ]
    );
}

#[test]
fn removal_keeps_the_workspace_consequences() {
    let reply = json!({"result": {
        "workspace": {"workspace_id": "home", "name": "Home"},
        "projects": [{"project_id": "quincefold", "name": "quincefold"}],
        "projects_total": 1,
        "shared": false,
        "computers": [],
        "effects": [
            {"code": "workspace_removed"},
            {"code": "projects_unplaced", "count": 1},
            {"code": "workspace_folder_kept"},
            {"code": "workspace_folder_approval_removed"},
            {"code": "workspace_expertise_cleared"}
        ],
        "plan_digest": "a".repeat(64),
    }});
    let plan = preview(
        &Target::Workspace("home".into()),
        Ok(reply.to_string().into_bytes()),
    )
    .unwrap();
    assert_eq!(
        consequences(&plan),
        [
            "This removes the workspace from CortexKit on this computer only. All folders and files stay on disk.",
            "Its project stays in CortexKit under No workspace.",
            "The workspace folder’s approval is cleared.",
            "Your expertise setting for this workspace is cleared.",
        ]
    );
}
