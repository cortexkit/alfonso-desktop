use super::*;
use serde_json::Value;

fn success(body: Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(&json!({"result":body})).unwrap())
}

fn project() -> Value {
    json!({
        "project":{"project_id":"one","name":"Atlas"},
        "workspace":{"workspace_id":"space","name":"Studio"},
        "shared":true,
        "computers":[{"machine_id":"a".repeat(32),"name":"Studio","folders":1},
                     {"machine_id":"b".repeat(32),"folders":1}],
        "effects":[{"code":"registration_removed"},{"code":"folders_kept"},
                   {"code":"workspace_kept"},{"code":"project_kind_cleared"},
                   {"code":"memory_pack_cleared"},{"code":"catalog_uses_removed","count":3},
                   {"code":"folder_approvals_removed","count":1},
                   {"code":"project_expertise_cleared"},{"code":"retired_alfonsos_kept","count":2}],
        "plan_digest":"a6".repeat(32)
    })
}

fn workspace(n: usize) -> Value {
    let rows: Vec<_> = (0..n.min(200))
        .map(|i| json!({"project_id":format!("project-{i}"),"name":format!("Atlas {i:03}")}))
        .collect();
    let mut effects = vec![json!({"code":"workspace_removed"})];
    if n > 0 {
        effects.push(json!({"code":"projects_unplaced","count":n}));
    }
    json!({"workspace":{"workspace_id":"space","name":"Studio"},"shared":false,"computers":[],
        "projects":rows,"projects_total":n,"effects":effects,"plan_digest":"0f".repeat(32)})
}

#[test]
fn removal_binds_the_preview_to_the_id_and_opaque_digest() {
    let target = Target::Project("one".into());
    let request = target.preview();
    assert_eq!(request.op().name(), "project.remove_preview");
    assert_eq!(request.params(), &json!({"project_id":"one"}));
    let plan = preview(&target, success(project())).unwrap();
    assert_eq!(plan.effects.len(), 9);
    let (write, operation) = plan.removal("req");
    assert!(super::super::is_write(write.op()));
    assert!(!super::super::is_write(request.op()));
    assert_eq!(operation.kind, "project.remove");
    assert_eq!(operation.target, "one");
    assert_eq!(operation.choice.as_bytes(), write.body());
    assert_eq!(
        write.params(),
        &json!({"project_id":"one","plan_digest":"a6".repeat(32),"request_key":"req"})
    );
    assert_eq!(
        plan.receipt(success(
            json!({"project_id":"one","workspace_id":"space","generation":22})
        )),
        Ok(22)
    );
    for wrong in [
        json!({"project_id":"two","workspace_id":"space","generation":22}),
        json!({"project_id":"one","generation":22}),
        json!({"project_id":"one","workspace_id":"other","generation":22}),
    ] {
        assert_eq!(plan.receipt(success(wrong)), Err(Failure::Unreadable));
    }
}

#[test]
fn a_review_of_selected_groups_is_never_a_registration_only_preview() {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../../../fixtures/project-removal-v1/served.json"
    ))
    .unwrap();
    assert_eq!(rows.len(), 18);
    let recorded = |name| rows.iter().find(|row| row["case"] == name).unwrap();
    let read = |name| {
        let row = recorded(name);
        let target = Target::Project(row["request"]["project_id"].as_str().unwrap().into());
        preview(&target, success(row["reply"]["result"].clone()))
    };
    // Dropping `owners` from the request would change what the person reviewed.
    let reviewed = recorded("preview-reviewed-groups");
    assert_eq!(read("preview-reviewed-groups"), Err(Failure::Unreadable));
    let plan = read("legacy-preview").unwrap();
    let registration = recorded("remove-without-owners");
    let (request, _) = plan.removal(registration["request"]["request_key"].as_str().unwrap());
    assert_eq!(request.params(), &registration["request"]);
    assert_eq!(
        plan.receipt(success(registration["reply"]["result"].clone())),
        Ok(15)
    );
    let remove = recorded("remove-reviewed-groups");
    let owners = &reviewed["request"]["owners"];
    assert_eq!(owners.as_array().unwrap().len(), 3);
    assert_eq!(
        owners[0]["shared_with"],
        json!(["a".repeat(32), "b".repeat(32)])
    );
    assert_eq!(owners[2]["selected"], json!([]));
    assert_eq!(&remove["request"]["owners"], owners);
    assert_eq!(
        remove["request"]["plan_digest"],
        reviewed["reply"]["result"]["plan_digest"]
    );
    let repeat = recorded("identical-replay");
    assert_eq!(remove["request"], repeat["request"]);
    assert_eq!(remove["reply"], repeat["reply"]);
    let receipt = &recorded("get-receipt")["reply"]["result"];
    assert_eq!(&receipt["owners"], owners);
    assert_eq!(
        receipt["removal_id"],
        remove["reply"]["result"]["removal_id"]
    );
    let changed = recorded("same-key-different-shared-with");
    assert_eq!(
        changed["request"]["request_key"],
        remove["request"]["request_key"]
    );
    assert_ne!(
        changed["request"]["owners"][0]["shared_with"],
        owners[0]["shared_with"]
    );
    assert_eq!(changed["reply"]["code"], "request_key_conflict");
    for case in ["unnamed-computer", "overlong-prompt"] {
        assert_eq!(recorded(case)["reply"]["code"], "operator_summary_too_long");
    }
}

#[test]
fn the_workspace_count_includes_projects_past_the_preview_limit() {
    let target = Target::Workspace("space".into());
    assert_eq!(target.preview().op().name(), "workspace.remove_preview");
    for n in [0, 1, 200, 201] {
        let body = workspace(n);
        let plan = preview(&target, success(body.clone())).unwrap();
        let (write, operation) = plan.removal("req");
        assert_eq!(operation.kind, "workspace.remove");
        assert_eq!(operation.target, "space");
        assert!(super::super::is_write(write.op()));
        assert_eq!(operation.choice.as_bytes(), write.body());
        assert_eq!(
            write.params(),
            &json!({"workspace_id":"space","plan_digest":"0f".repeat(32),"request_key":"req"})
        );
        let receipt = |count| {
            success(json!({"workspace_id":"space","projects_unplaced":count,"generation":23}))
        };
        assert_eq!(plan.receipt(receipt(n)), Ok(23));
        assert_eq!(plan.receipt(receipt(n + 1)), Err(Failure::Unreadable));
        let mut wrong = body;
        wrong["projects_total"] = json!(n + 1);
        assert_eq!(preview(&target, success(wrong)), Err(Failure::Unreadable));
    }
}

#[test]
fn unfamiliar_incomplete_or_contradictory_previews_do_not_create_actions() {
    let target = Target::Project("one".into());
    for (field, wrong) in [
        ("/workspace", Value::Null),
        ("/project/name", json!("  ")),
        ("/project/project_id", json!("two")),
        ("/shared", json!(false)),
        ("/plan_digest", json!("AF".repeat(32))),
        ("/effects/2/code", json!("unknown")),
        ("/effects/5/count", json!(0)),
        (
            "/effects/0",
            json!({"code":"registration_removed","count":1}),
        ),
        ("/effects/5", json!({"code":"catalog_uses_removed"})),
        ("/effects/3/code", json!("workspace_kept")),
        ("/effects/8/code", json!("projects_unplaced")),
        ("/computers/1/machine_id", json!("a".repeat(32))),
    ] {
        let mut body = project();
        *body.pointer_mut(field).unwrap() = wrong;
        assert_eq!(
            preview(&target, success(body)),
            Err(Failure::Unreadable),
            "{field}"
        );
    }
    let mut body = project();
    body["effects"].as_array_mut().unwrap().swap(0, 1);
    assert_eq!(preview(&target, success(body)), Err(Failure::Unreadable));
    let mut body = workspace(2);
    body["projects"][1]["project_id"] = json!("project-0");
    assert_eq!(
        preview(&Target::Workspace("space".into()), success(body)),
        Err(Failure::Unreadable)
    );
}
