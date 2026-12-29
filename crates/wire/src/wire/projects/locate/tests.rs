use super::*;

fn recorded(name: &str) -> Vec<Value> {
    let path = format!(
        "{}/../../fixtures/project-relocate-v1/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn read_list(row: &Value) -> Listing {
    assert_eq!(row["method"], Op::ProjectsEnumerate.name());
    super::super::listing(&serde_json::to_vec(&row["reply"]).unwrap()).unwrap()
}

#[test]
fn chat_refusals_before_and_after_verification_never_confirm_a_move() {
    let mut rows = recorded("chats-cannot-follow");
    rows.extend(recorded("chats-cannot-follow-after-confirm"));
    let expected = [
        ("agent-coordination-too-old", 0),
        ("agent-coordination-not-running", 0),
        ("folder-check-runner-too-old", 0),
        ("folder-check-work-running", 0),
        ("folder-hold-turn-running", 1),
        ("folder-hold-fonso-turn-running", 1),
        ("folder-hold-chats-changed", 1),
    ];
    assert_eq!(rows.len(), expected.len());
    let before = read_list(&recorded("local-success")[0]);
    for (case, prompts) in expected {
        let row = rows.iter().find(|r| r["case"] == case).unwrap();
        let params = &row["request"];
        let change = Source::missing(
            &before,
            params["projectId"].as_str().unwrap(),
            params["fromRoot"].as_str().unwrap(),
        )
        .unwrap()
        .choose(params["toRoot"].as_str().unwrap().into())
        .unwrap();
        let request = change.request();
        assert_eq!(row["method"], request.op().name());
        for (field, value) in params.as_object().unwrap() {
            assert_eq!(request.params()[field], *value);
        }
        assert_eq!(row["prompts"].as_array().unwrap().len(), prompts);
        assert_eq!(row["reply"]["code"], "chats_cannot_follow");
        let error = serde_json::from_value(row["reply"].clone()).unwrap();
        let Answer::Blocked(block) = change.answer(Err(CallError::Module(error))) else {
            panic!("{case} was not blocked")
        };
        assert!(matches!(block, Block::Chats(_)), "{case}");
        assert!(!change.confirmed_by(&before));
    }
}

#[test]
fn a_reused_path_does_not_merge_two_projects_or_claim_a_lost_receipt() {
    let rows = recorded("reuse-old-path-same-name");
    let [first, moved, second, both] = rows.as_slice() else {
        panic!("expected four steps")
    };
    let register = |row: &Value| {
        assert_eq!(row["method"], "register");
        decode::<super::super::Registered>(&serde_json::to_vec(&row["reply"]).unwrap()).unwrap()
    };
    let (a, b) = (register(first), register(second));
    assert_eq!(a.name, b.name);
    assert_eq!(a.roots, b.roots);
    assert_ne!(a.project_id, b.project_id);
    let old = &a.roots.as_ref().unwrap()[0];
    let to = moved["request"]["toRoot"].as_str().unwrap();
    let before = read_list(&recorded("local-success")[0]);
    let change = Source::missing(&before, &a.project_id, old)
        .unwrap()
        .choose(to.into())
        .unwrap();
    assert!(matches!(
        change.answer(Ok(serde_json::to_vec(&moved["reply"]).unwrap())),
        Answer::Updated
    ));
    let list = read_list(both);
    assert_eq!(list.projects.as_ref().unwrap().len(), 2);
    let original = list.project(&a.project_id).unwrap();
    let new = list.project(&b.project_id).unwrap();
    let dest = declared(original, to).unwrap();
    let source = declared(new, old).unwrap();
    assert_ne!(
        dest.registration_epoch.as_ref().unwrap(),
        source.registration_epoch.as_ref().unwrap()
    );
    assert_eq!(
        change.destination(original),
        Some(std::slice::from_ref(old))
    );
    assert!(source.replaced_roots.is_none());
    assert!(!mentions(original, old) && !mentions(new, to));
    // The old folder has another owner now, so a list alone cannot certify
    // which request made the change. The direct answer above can.
    assert!(!change.confirmed_by(&list));
}

#[test]
fn project_relocation_recordings() {
    let default_list = read_list(&recorded("local-success")[0]);
    let mut counts = [0; 5];
    for file in [
        "binding-stale",
        "cached-replay",
        "different-repository",
        "local-success",
        "paired-success",
        "retry-refusals",
        "root-busy",
        "stale-target-now-matches",
        "stale-target-unproven",
        "two-step-unapproved",
        "unbound-source",
    ] {
        let rows = recorded(file);
        let mut list = default_list.clone();
        let mut confirmed: Option<Change> = None;
        let mut updated: Option<Change> = None;
        for row in &rows {
            let case = row["case"].as_str().unwrap();
            if row["method"] == Op::ProjectsEnumerate.name() {
                counts[0] += 1;
                list = read_list(row);
                if let Some(sent) = &updated {
                    assert!(sent.confirmed_by(&list), "{file}: {case}");
                }
                continue;
            }
            let q = &row["request"];
            let r = &row["reply"];
            let project = q["projectId"].as_str().unwrap();
            let source = q["fromRoot"].as_str().unwrap();
            let mut change = if let Some(second) = confirmed.take() {
                assert_eq!(
                    second.request().params()["confirmToken"],
                    q["confirmToken"],
                    "{case}"
                );
                second
            } else {
                let listed = Source::missing(&list, project, source);
                let source = if file == "binding-stale" {
                    // This control starts with a present, unbound directory. It
                    // tests the service refusal, not an offer on a missing row.
                    assert!(listed.is_none());
                    let project = list.project(project).unwrap();
                    Source {
                        project: project.id().unwrap().into(),
                        name: project.name.clone(),
                        from: source.into(),
                        revision: declared(project, source)
                            .unwrap()
                            .registration_revision
                            .clone()
                            .unwrap(),
                    }
                } else {
                    listed.expect(case)
                };
                source.choose(q["toRoot"].as_str().unwrap().into()).unwrap()
            };
            assert!(!change.confirmed_by(&list));
            if let Some(key) = q["requestKey"].as_str() {
                change.key = key.to_owned();
            }
            // This recording begins at the write, after a separate registration.
            // The other files share the original listing or include their own.
            if file == "cached-replay" {
                change.source.revision = "rev1:2:00000000000000000000000000000002".into();
            }
            let request = change.request();
            if q.get("requestKey").is_some() {
                assert_eq!(request.params(), q, "{file}: {case}");
            }
            assert_eq!(row["method"], request.op().name());
            for (field, value) in q.as_object().unwrap() {
                assert_eq!(request.params()[field], *value, "{case}: {field}");
            }
            let answer = match r["code"].as_str() {
                Some(code) => change.refused(code, r.get("detail")),
                None => change.receipt(&serde_json::to_vec(r).unwrap()),
            };
            match (r["code"].as_str(), answer) {
                (None, Answer::Updated) => {
                    counts[1] += 1;
                    updated = Some(change);
                }
                (Some("different_target"), Answer::Confirm(_, next)) => {
                    counts[2] += 1;
                    confirmed = Some(next);
                }
                (
                    Some("binding_stale" | "different_target_stale"),
                    Answer::Blocked(Block::Stale),
                )
                | (
                    Some("different_repository"),
                    Answer::Blocked(Block::DifferentRepository { .. }),
                ) => counts[3] += 1,
                (Some("root_busy"), Answer::Blocked(Block::Busy(agents))) => {
                    assert_eq!(agents.len(), 1);
                    assert_eq!(format!("{:?}", agents[0].state).to_lowercase(), case);
                    counts[3] += 1;
                }
                (
                    Some(
                        "request_key_conflict"
                        | "request_key_reused_across_ops"
                        | "root_not_registered",
                    ),
                    Answer::Unknown,
                ) => counts[4] += 1,
                _ => panic!("wrong outcome for {file}: {case}"),
            }
        }
        assert!(confirmed.is_none());
        if file == "cached-replay" {
            assert_eq!(rows[0]["request"], rows[1]["request"]);
            assert_eq!(rows[0]["reply"], rows[1]["reply"]);
            assert_eq!(rows[1]["prompts"], json!([]));
        }
    }
    assert_eq!(counts, [7, 6, 3, 8, 3]);
}

fn listing() -> Value {
    json!({"projects":[{"projectId":"atlas", "name":"Atlas", "roots":["/old"],
        "rootRecords":[{"root":"/old", "registrationRevision":"earlier", "registrationEpoch":null, "identity":"unverifiable", "approval":{"state":"unapproved"}}]}]})
}

fn change() -> Change {
    let rows = serde_json::from_value(listing()).unwrap();
    Source::missing(&rows, "atlas", "/old")
        .unwrap()
        .choose("/new".into())
        .unwrap()
}

fn moved() -> Value {
    json!({"projectId":"atlas", "name":"Atlas", "roots":["/new"],
        "rootRecords":[{"root":"/new", "registrationEpoch":"later", "identity":"bound", "approval":{"state":"approved"}, "replacedRoots":["/old"]}]})
}

#[test]
fn only_the_exact_uncertain_target_can_enable_a_second_press() {
    let first = change();
    let detail =
        json!({"which":"toRoot","root":"/new","reason":"different_folder","confirmToken":"opaque"});
    let Answer::Confirm(Reason::DifferentFolder, second) =
        first.refused("different_target", Some(&detail))
    else {
        panic!()
    };
    let request = first.request();
    assert_eq!(request.op().name(), "project.relocate_root");
    assert_eq!(request.route_parts().1.timeout, super::super::WRITE_WAIT);
    assert_eq!(request.params()["expectedRegistrationRevision"], "earlier");
    assert!(request.params().get("confirmToken").is_none());
    assert_eq!(second.request().params()["confirmToken"], "opaque");
    assert_ne!(second.key, first.key);
    assert_ne!(first.operation(1), second.operation(1));
    assert_ne!(second.operation(1), second.operation(2));
    assert!(!second.operation(1).choice.contains("opaque"));
    assert_eq!(second.request(), second.clone().request());
    for (field, wrong) in [
        ("which", "fromRoot"),
        ("root", "/another"),
        ("confirmToken", ""),
        ("reason", "unknown"),
    ] {
        let mut bad = detail.clone();
        bad[field] = json!(wrong);
        assert!(matches!(
            first.refused("different_target", Some(&bad)),
            Answer::Blocked(_)
        ));
    }
    let mut stale = detail.clone();
    stale["nowMatches"] = json!(true);
    for code in [
        "different_target_stale",
        "different_target",
        "different_repository",
        "repository_owned",
        "root_nested",
        "root_overlaps_container",
        "operator_declined",
    ] {
        assert!(
            matches!(second.refused(code, Some(&stale)), Answer::Blocked(_)),
            "{code}"
        );
    }
}

#[test]
fn a_missing_unbound_folder_has_no_invented_epoch_and_paths_are_not_rewritten() {
    let mut list = listing();
    list["projects"][0]["rootRecords"][0]
        .as_object_mut()
        .unwrap()
        .remove("registrationEpoch");
    let source = |list: &Value| {
        Source::missing(
            &serde_json::from_value(list.clone()).unwrap(),
            "atlas",
            "/old",
        )
    };
    let path = r"\\Workshop\Projects\Atlas";
    let request = source(&list)
        .unwrap()
        .choose(path.into())
        .unwrap()
        .request();
    assert_eq!(request.params()["toRoot"], path);
    assert!(request.params().get("expectedRegistrationEpoch").is_none());
    assert_eq!(request.params()["expectedRegistrationRevision"], "earlier");
    for invalid in [Value::Null, json!(" ")] {
        let mut other = list.clone();
        other["projects"][0]["rootRecords"][0]["registrationRevision"] = invalid;
        assert!(source(&other).is_none());
    }
    let mut again = list.clone();
    again["projects"][0]["rootRecords"][0]["registrationRevision"] = json!("later");
    assert_ne!(source(&list).unwrap(), source(&again).unwrap());
    for identity in ["unbound", "replaced", "bound", "retired", "newer"] {
        let mut other = list.clone();
        other["projects"][0]["rootRecords"][0]["identity"] = json!(identity);
        assert!(source(&other).is_none());
    }
    let duplicate = list["projects"][0].clone();
    list["projects"].as_array_mut().unwrap().push(duplicate);
    assert!(source(&list).is_none());
}

#[test]
fn only_a_unique_approved_replacement_can_confirm_a_lost_answer() {
    let change = change();
    let receipt = |project: &Value| {
        change.receipt(&serde_json::to_vec(&json!({"result":{"project":project,"fromRoot":"/old","toRoot":"/new","replacedRoots":["/old"],"affectedAgents":[]}})).unwrap())
    };
    let confirms = |projects: Value| {
        change.confirmed_by(&serde_json::from_value(json!({"projects":projects})).unwrap())
    };
    let ok = moved();
    assert!(matches!(receipt(&ok), Answer::Updated));
    assert!(confirms(json!([ok])));
    assert!(!confirms(json!([ok, ok])));
    assert!(!confirms(
        json!([ok,{"projectId":"another","name":"Other","roots":["/old"]}])
    ));
    for (key, bad) in [
        ("projectId", json!("other")),
        ("roots", json!(["/new", "/old"])),
        ("roots", json!(["/new", "/new"])),
        ("rootRecords", json!([])),
    ] {
        let mut project = ok.clone();
        project[key] = bad;
        assert!(matches!(receipt(&project), Answer::Unknown));
        assert!(!confirms(json!([project])));
    }
    for (key, bad) in [
        ("replacedRoots", json!(null)),
        ("replacedRoots", json!(["/old", "/later"])),
        ("replacedRoots", json!(["/old", "/old"])),
        ("approval", json!({"state":"unapproved"})),
        ("identity", json!("replaced")),
        ("registrationEpoch", json!("")),
    ] {
        let mut project = ok.clone();
        project["rootRecords"][0][key] = bad;
        assert!(matches!(receipt(&project), Answer::Unknown));
        assert!(!confirms(json!([project])));
    }
    assert!(matches!(
        change.refused("root_not_registered", None),
        Answer::Unknown
    ));
    assert!(matches!(change.answer(Ok(b"{}".to_vec())), Answer::Unknown));
}
