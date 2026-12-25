use super::*;

#[test]
fn the_computer_watch_uses_the_same_resync_as_the_installed_list() {
    use crate::wire::projects::installed_watch::{Cursor, Notice, notice};
    let rows: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../../../../fixtures/project-computers-v1/watch-v1.1.json"
    ))
    .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["op"], "project.computers_watch");
    assert_eq!(rows[0]["request"], serde_json::json!({}));
    let frames = rows[0]["frames"].as_array().unwrap();
    assert_eq!(frames.len(), 2);
    for (seq, event) in frames.iter().enumerate() {
        assert_eq!(event["type"], "StreamData");
        assert_eq!(
            notice(&serde_json::to_vec(&event["body"]).unwrap()).unwrap(),
            Notice::Resync {
                cursor: Cursor {
                    incarnation: "0123456789abcdef".to_owned(),
                    seq: seq as u64
                },
            }
        );
    }
}

fn read(file: &str) -> computers::Locations {
    let [row]: [Value; 1] = serde_json::from_str(file).unwrap();
    let request = computers();
    assert_eq!(request.op().name(), row["op"]);
    assert_eq!(request.op().module(), "entorhinal");
    assert_eq!(request.params(), &row["request"]);
    computers::locations(&response(&row).unwrap()).unwrap()
}

#[test]
fn adding_the_serving_computer_preserves_all_folder_groups() {
    for (old, new) in [
        (
            fixture!("project-computers-v1/fleet.json"),
            fixture!("project-computers-v1/fleet-v1.1.json"),
        ),
        (
            fixture!("project-computers-v1/old-member.json"),
            fixture!("project-computers-v1/old-member-v1.1.json"),
        ),
        (
            fixture!("project-computers-v1/sharing-disabled.json"),
            fixture!("project-computers-v1/sharing-disabled-v1.1.json"),
        ),
    ] {
        let before = read(old);
        let after = read(new);
        assert_eq!(before.this_computer, None);
        assert_eq!(
            after.this_computer.as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert_eq!(after.skipped, 0);
        assert_eq!(before.projects, after.projects);
        assert_eq!(before.workspaces, after.workspaces);
        assert_eq!(before.generation, after.generation);
    }
}

#[test]
fn a_bad_serving_id_never_makes_the_first_listed_machine_local() {
    let [row]: [Value; 1] =
        serde_json::from_str(fixture!("project-computers-v1/fleet-v1.1.json")).unwrap();
    let mut body = row["reply"].clone();
    let listed = computers::locations(&serde_json::to_vec(&body).unwrap()).unwrap();
    let rows = &listed.projects["pj-field"];
    assert_eq!(
        listed.this_computer.as_ref(),
        Some(&rows[0].computer.machine)
    );
    body["result"]["thisComputer"] = json!(rows[1].computer.machine);
    let changed = computers::locations(&serde_json::to_vec(&body).unwrap()).unwrap();
    assert_eq!(
        changed.this_computer.as_ref(),
        Some(&rows[1].computer.machine)
    );
    for bad in [
        json!("Studio Mac"),
        json!("A".repeat(32)),
        json!(0),
        json!(""),
    ] {
        body["result"]["thisComputer"] = bad;
        let changed = computers::locations(&serde_json::to_vec(&body).unwrap()).unwrap();
        assert_eq!(changed.this_computer, None);
        assert_eq!(changed.skipped, 1);
        assert_eq!(changed.projects, listed.projects);
    }
}

#[test]
fn folder_keys_and_unkeyed_folders_can_share_a_computer() {
    let listed = read(fixture!("project-computers-v1/fleet.json"));
    assert_eq!((listed.generation, listed.skipped), (31, 0));
    assert_eq!(listed.projects.len(), 2);
    let field = &listed.projects["pj-field"];
    assert_eq!(field.len(), 2);
    assert_eq!(field[0].computer.name.as_deref(), Some("Studio Mac"));
    assert_eq!(field[0].root_keys, ["alpha", "field"]);
    assert!(field[0].unkeyed);
    assert_eq!(field[1].computer.name, None);
    assert_eq!(
        field[1].computer.machine,
        "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
    );
    assert_eq!(field[1].root_keys, ["field"]);
    assert!(!field[1].unkeyed);
    let plain = &listed.projects["pj-plain"][0];
    assert!(plain.unkeyed && plain.root_keys.is_empty());
    assert_eq!(listed.workspaces["wk-solo"], [field[0].computer.clone()]);
    assert_eq!(
        listed.workspaces["wk-studio"],
        [field[0].computer.clone(), field[1].computer.clone()]
    );
}

#[test]
fn an_old_member_can_leave_the_directory_empty_and_sharing_off_keeps_local_facts() {
    let old = read(fixture!("project-computers-v1/old-member.json"));
    assert_eq!((old.generation, old.skipped), (24, 0));
    assert!(old.projects.is_empty() && old.workspaces.is_empty());
    let local = read(fixture!("project-computers-v1/sharing-disabled.json"));
    assert_eq!((local.generation, local.skipped), (3, 0));
    assert_eq!(local.projects.len(), 1);
    let here = &local.projects["pj-local"][0];
    assert!(here.unkeyed);
    assert_eq!(here.computer.name, None);
}

#[test]
fn a_damaged_computer_does_not_hide_its_neighbours_or_suggest_an_approval() {
    let [row]: [Value; 1] =
        serde_json::from_str(fixture!("project-computers-v1/fleet.json")).unwrap();
    let mut body = row["reply"].clone();
    body["result"]["projects"][0]["computers"][0]["machine"] = json!("Studio Mac");
    body["result"]["projects"][1]["computers"][0]
        .as_object_mut()
        .unwrap()
        .remove("unkeyed");
    let read = computers::locations(&serde_json::to_vec(&body).unwrap()).unwrap();
    assert_eq!(read.skipped, 2);
    assert_eq!(read.projects["pj-field"].len(), 1);
    assert_eq!(read.projects["pj-field"][0].computer.name, None);
    assert!(!read.projects.contains_key("pj-plain"));
    assert_eq!(read.workspaces.len(), 2);
    body["result"].as_object_mut().unwrap().remove("workspaces");
    assert!(computers::locations(&serde_json::to_vec(&body).unwrap()).is_err());
}

#[test]
fn paired_project_and_workspace_replies_identify_each_requested_change() {
    let rows: Vec<Value> = serde_json::from_str(fixture!(
        "paired-app-actions-v1/project-placement-v1.1.json"
    ))
    .unwrap();
    let mut generations = Vec::new();
    for row in rows {
        let req = &row["request"];
        let param = |name: &str| req[name].as_str();
        let key = param("requestKey");
        let project = || param("projectId").unwrap();
        let workspace = param("workspaceId");
        let write = match row["op"].as_str().unwrap() {
            "register" => Write::register(
                project(),
                param("name").unwrap(),
                req["roots"][0].as_str(),
                workspace,
                key.unwrap(),
            ),
            "assign_workspace" => {
                Write::assignment(project(), workspace, param("workspaceName"), key)
            }
            "set_workspace_root" => Write::workspace_root(workspace.unwrap(), param("root"), key),
            v => panic!("unexpected {v}"),
        };
        assert_eq!(write.request().op().name(), row["op"]);
        let mut expected = req.clone();
        if row["op"] == "register" {
            // The desktop spells an absent initial workspace as null.
            expected["workspaceId"] = Value::Null;
        }
        assert_eq!(write.request().params(), &expected);
        generations.push(match write.accept(response(&row)).unwrap() {
            Written::Registered(r) => {
                assert_eq!(serde_json::json!(r.roots), req["roots"]);
                r.generation
            }
            Written::Assigned(r) => {
                assert_eq!(r.workspace_id.as_deref(), workspace);
                r.generation
            }
            Written::WorkspaceRoot(r) => {
                assert_eq!(r.root.as_deref(), param("root"));
                r.generation
            }
            v => panic!("unexpected {v:?}"),
        });
    }
    assert_eq!(generations, [5, 7, 9, 11, 12, 14]);
}

#[test]
fn paired_placement_refusals_never_confirm_a_registration() {
    let rows: Vec<Value> = serde_json::from_str(fixture!(
        "paired-app-actions-v1/project-placement-refusals-v1.1.json"
    ))
    .unwrap();
    assert_eq!(rows.len(), 3);
    for (row, refused) in rows.iter().zip([
        Failure::Refusal("operator_declined".into()),
        // The recorded check got no answer in time.
        Failure::NotVerified,
        Failure::Refusal("write_not_permitted".into()),
    ]) {
        assert_eq!(row["op"], "register");
        assert_eq!(
            write_reply(Op::ProjectRegister, response(row)),
            Err(refused)
        );
    }
}
