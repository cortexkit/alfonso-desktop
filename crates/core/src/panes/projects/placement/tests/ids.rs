//! A new project's or workspace's id on the chosen computer.

use serde_json::{Value, json};

use super::*;

fn listing(projects: Value, workspaces: Value) -> Listing {
    serde_json::from_value(json!({"projects": projects, "workspaces": workspaces})).unwrap()
}

fn project(id: &str) -> Value {
    json!({"projectId": id, "name": id, "workspaceId": null, "roots": []})
}

fn workspace(id: &str) -> Value {
    json!({"workspaceId": id, "name": id})
}

#[test]
fn a_name_taken_here_or_in_the_directory_gets_another_id_on_the_chosen_computer() {
    let mut fleet = read(fixture!("project-computers-v1/fleet-v1.1.json"));
    // The directory's own ids, as this app would have made them.
    let field = fleet.projects["pj-field"].clone();
    fleet.projects.insert("pj-field-1f".into(), field);
    let studio = fleet.workspaces["wk-studio"].clone();
    fleet.workspaces.insert("wk-studio-1f".into(), studio);
    let on_b = listing(
        json!([project("pj-garden-1f")]),
        json!([workspace("wk-garden-1f")]),
    );
    let here = listing(
        json!([project("pj-notes-1f")]),
        json!([workspace("wk-notes-1f")]),
    );
    let new_project = |name, here, directory| new_project_id_on(&on_b, here, directory, name, "1f");
    let new_workspace =
        |name, here, directory| new_workspace_id_on(&on_b, here, directory, name, "1f");

    // Free everywhere.
    assert_eq!(
        new_project("Orchard", Some(&here), Some(&fleet)).as_deref(),
        Some("pj-orchard-1f")
    );
    assert_eq!(
        new_workspace("Orchard", Some(&here), Some(&fleet)).as_deref(),
        Some("wk-orchard-1f")
    );
    // Taken on the chosen computer, here, or in the directory alone.
    for (name, taken) in [
        ("Garden", "pj-garden-1f"),
        ("Notes", "pj-notes-1f"),
        ("Field", "pj-field-1f"),
    ] {
        let id = new_project(name, Some(&here), Some(&fleet)).unwrap();
        assert_eq!(id, format!("{taken}-2"));
        // The register body carries the id it was given.
        let register = Write::register(&id, name, None, None, "key");
        assert_eq!(register.request().params()["projectId"], json!(id));
        let body: Value = serde_json::from_slice(&register.request().body()).unwrap();
        assert_eq!(body["params"]["projectId"], json!(id));
    }
    for (name, taken) in [
        ("Garden", "wk-garden-1f"),
        ("Notes", "wk-notes-1f"),
        ("Studio", "wk-studio-1f"),
    ] {
        assert_eq!(
            new_workspace(name, Some(&here), Some(&fleet)),
            Some(format!("{taken}-2"))
        );
    }
    // Neither this computer's listing nor the directory is needed.
    assert_eq!(
        new_project("Notes", None, None).as_deref(),
        Some("pj-notes-1f")
    );
    assert_eq!(
        new_workspace("Studio", None, None).as_deref(),
        Some("wk-studio-1f")
    );
}

#[test]
fn no_id_is_made_until_the_chosen_computer_is_read() {
    let unread = Listing::default();
    let here = listing(json!([project("pj-notes")]), json!([]));
    assert_eq!(
        new_project_id_on(&unread, Some(&here), None, "Notes", "project"),
        None
    );
    assert_eq!(
        new_workspace_id_on(&unread, Some(&here), None, "Notes", "workspace"),
        None
    );
}
