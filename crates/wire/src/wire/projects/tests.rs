use std::cell::RefCell;

use super::*;

mod placement;
mod rootless;

const LIST: &str = include_str!("../../../../../fixtures/projects-place-v1/list.json");
const WRITES: &str = include_str!("../../../../../fixtures/projects-place-v1/project-writes.json");
const DOMAIN: &str = include_str!("../../../../../fixtures/projects-place-v1/domain-writes.json");
const CATALOG: &str =
    include_str!("../../../../../fixtures/projects-place-v1/catalog-defaults.json");
const PACK_KEYS: &str =
    include_str!("../../../../../fixtures/projects-place-v1/pack-request-keys.json");
const FOLDER_WRITES: &str =
    include_str!("../../../../../fixtures/projects-place-v1/folder-writes.json");
const SHARED_REMOVAL: &str =
    include_str!("../../../../../fixtures/projects-place-v1/shared-folder-removal.json");

fn samples(file: &str) -> impl Iterator<Item = (Value, &str)> {
    file.lines().filter_map(|line| {
        let (_, after) = line.split_once("\"request\":")?;
        let (exact, _) = after.split_once(",\"principal\":").unwrap();
        Some((
            serde_json::from_str(line.trim().trim_end_matches(',')).unwrap(),
            exact,
        ))
    })
}

fn response(record: &Value) -> Result<Vec<u8>, CallError> {
    let reply = &record["reply"];
    if reply.get("result").is_some() {
        Ok(serde_json::to_vec(reply).unwrap())
    } else {
        Err(CallError::Module(
            serde_json::from_value(reply.clone()).unwrap(),
        ))
    }
}

#[test]
fn listing_reads_each_root_identity_with_or_without_approval() {
    for (identity, expected) in [
        (Some("bound"), Some(RootIdentity::Bound)),
        (Some("unbound"), Some(RootIdentity::Unbound)),
        (Some("replaced"), Some(RootIdentity::Replaced)),
        (Some("retired"), Some(RootIdentity::Retired)),
        (Some("unverifiable"), Some(RootIdentity::Unverifiable)),
        (Some("later-value"), None),
        (None, None),
    ] {
        for (state, approval) in [
            (Some("approved"), Some(ApprovalState::Approved)),
            (Some("unapproved"), Some(ApprovalState::Unapproved)),
            (Some("later-value"), Some(ApprovalState::Unknown)),
            (None, None),
        ] {
            let mut root = json!({"root": "/fixture/a"});
            if let Some(identity) = identity {
                root["identity"] = json!(identity);
            }
            if let Some(state) = state {
                root["approval"] = json!({"state": state});
            }
            let body = json!({"result":{"projects":[{"projectId":"a", "name":"A",
                "roots":["/fixture/a"], "rootRecords":[root]}], "workspaces":[]}});
            let list = listing(&serde_json::to_vec(&body).unwrap()).unwrap();
            let record = &list.project("a").unwrap().root_records.as_ref().unwrap()[0];
            assert_eq!(record.identity, expected);
            assert_eq!(record.approval.as_ref().map(|one| one.state), approval);
        }
    }
}

#[test]
fn listing_keeps_paired_folder_identity_when_present_without_requiring_it() {
    let mut recorded = samples(fixture!("projects-place-v1/paired-folder-approval.json"))
        .find(|(row, _)| row["case"] == "desktop-check-lost-approval")
        .unwrap()
        .0["reply"]
        .clone();
    for (registration, file) in [
        (Some("00000000000000000000000000000001"), Some("unix:1:103")),
        (None, None),
    ] {
        let bytes = serde_json::to_vec(&recorded).unwrap();
        let list = paired_listing(&bytes).unwrap();
        let project = list.project("pj-single").unwrap();
        let project_root = &project.root_records.as_ref().unwrap()[0];
        let workspace = list.workspace("wk-studio").unwrap();
        assert_eq!(project_root.root, "/fixture/single");
        assert_eq!(project_root.registration_epoch.as_deref(), registration);
        assert_eq!(workspace.root, Some(Some("/fixture/studio".into())));
        assert_eq!(workspace.file_id.as_deref(), file);
        if registration.is_some() {
            recorded["result"]["projects"][2]["rootRecords"][0]
                .as_object_mut()
                .unwrap()
                .remove("registrationEpoch");
            recorded["result"]["workspaces"][0]
                .as_object_mut()
                .unwrap()
                .remove("fileId");
        }
    }
}

#[test]
fn projects_paired_folder_requests_and_replies_match_the_recording() {
    const PROJECT: &str = "pj-paired";
    const ROOT: &str = "/holder/second";
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("paired-app-actions-v1/folders.json")).unwrap();
    assert_eq!(rows.len(), 8);
    // The final pair attaches a named checkout. Desktop's add_root has no
    // label or request key, so these must not count as add_root receipts.
    for (row, device) in rows[6..].iter().zip(["app", "phone"]) {
        assert_eq!(row["op"], "attach_root");
        assert_eq!(
            row["bind_harness"],
            format!("fed-{device}:test-fingerprint")
        );
        assert_eq!(row["request"]["label"], "paired");
        assert_eq!(row["reply"]["result"]["root"], row["request"]["path"]);
    }
    let mut replies = Vec::new();
    for row in &rows[..6] {
        let add = match row["op"].as_str().unwrap() {
            "add_root" => true,
            "remove_root" => false,
            method => panic!("unaccounted paired folder operation: {method}"),
        };
        let write = if add {
            Write::add_root(PROJECT, ROOT)
        } else {
            Write::remove_root(PROJECT, ROOT)
        };
        assert_eq!(write.request().op().name(), row["op"]);
        assert_eq!(write.request().params(), &row["request"]);
        let verdict = match write.accept(response(row)) {
            Err(Failure::Refusal(code)) => code,
            Ok(Written::FolderAdded(added)) if add => {
                assert_eq!(added.change.generation, 8);
                assert!(!added.change.noop);
                assert_eq!(added.folder_approvals.len(), 1);
                assert_eq!(added.folder_approvals[0].root, ROOT);
                assert_eq!(added.folder_approvals[0].state, ApprovalState::Approved);
                "added".into()
            }
            Ok(Written::FolderRemoved(removed)) if !add => {
                assert_eq!(removed.generation, 9);
                assert!(!removed.noop);
                "removed".into()
            }
            other => panic!("unexpected paired folder reply: {other:?}"),
        };
        replies.push((add, verdict));
    }
    assert_eq!(
        replies
            .iter()
            .map(|(add, verdict)| (*add, verdict.as_str()))
            .collect::<Vec<_>>(),
        [
            (true, "operator_presence_unavailable"),
            (true, "operator_declined"),
            (true, "added"),
            (false, "operator_presence_unavailable"),
            (false, "operator_declined"),
            (false, "removed"),
        ]
    );
}

#[test]
fn paired_folder_approval_can_be_checked_against_the_targets_listing() {
    let mut replies = Vec::new();
    let mut lost = None;
    for (row, exact) in samples(fixture!("projects-place-v1/paired-folder-approval.json")) {
        let name = row["case"].as_str().unwrap();
        match row["request"]["method"].as_str().unwrap() {
            "approve_root" => {
                let write = Write::approve("/fixture/single");
                assert_eq!(write.request().body(), exact.as_bytes());
                let result = write.accept(response(&row));
                match name {
                    "desktop-refuses-changed-registration" => assert_eq!(
                        result,
                        Err(Failure::Refusal("operator_approval_stale".into()))
                    ),
                    "unpaired-refuses-root-approval" => {
                        assert_eq!(result, Err(Failure::Refusal("write_not_permitted".into())))
                    }
                    "desktop-approve-root"
                    | "phone-approve-root"
                    | "desktop-approve-root-reply-lost" => {
                        let Written::Approved(approval) = result.unwrap() else {
                            panic!("expected a folder approval")
                        };
                        assert_eq!(approval.canonical_root, "/fixture/single");
                        assert_eq!(
                            approval.registration_epoch,
                            "00000000000000000000000000000001"
                        );
                        assert!(!approval.noop);
                        if name == "desktop-approve-root-reply-lost" {
                            assert_eq!(approval.generation, 25);
                            lost = Some(approval);
                        }
                    }
                    _ => panic!("unexpected approval {name}"),
                }
                replies.push(name.to_owned());
            }
            "enumerate" => {
                assert_eq!(enumerate().body(), exact.as_bytes());
                let list = listing(&response(&row).unwrap()).unwrap();
                let approved = lost.take().expect("approval before the read");
                let records = list
                    .project("pj-single")
                    .unwrap()
                    .root_records
                    .as_deref()
                    .unwrap();
                assert_eq!(records.len(), 1);
                assert_eq!(records[0].root, approved.canonical_root);
                let marker = records[0].approval.as_ref().unwrap();
                assert_eq!(marker.state, ApprovalState::Approved);
                assert_eq!(marker.journal_seq, Some(approved.generation));
                let studio = &list.workspaces.unwrap()[0];
                assert_eq!(studio.workspace_id.as_deref(), Some("wk-studio"));
                assert_eq!(
                    studio.root.as_ref().unwrap().as_deref(),
                    Some("/fixture/studio")
                );
                assert_eq!(studio.approval.as_ref().unwrap().journal_seq, Some(23));
                replies.push(name.to_owned());
            }
            // These have their own request shapes, not a single project folder.
            "approve_workspace_root" | "approve_project" | "approve_projects" => (),
            other => panic!("unexpected paired operation {other}"),
        }
    }
    assert_eq!(
        replies,
        [
            "desktop-refuses-changed-registration",
            "desktop-approve-root",
            "phone-approve-root",
            "unpaired-refuses-root-approval",
            "desktop-approve-root-reply-lost",
            "desktop-check-lost-approval"
        ]
    );
}

#[test]
fn projects_read_requests_and_replies_match_the_pin() {
    for (record, exact) in samples(LIST).chain(samples(CATALOG)) {
        let bytes = response(&record).unwrap();
        let params = &record["request"]["params"];
        let request = match record["case"].as_str().unwrap() {
            "list" => {
                let reply = listing(&bytes).unwrap();
                let projects = reply.projects.unwrap();
                assert_eq!(projects[0].id(), Some("pj-atlas"));
                assert_eq!(projects[1].workspace_id, None);
                assert_eq!(
                    reply.workspaces.unwrap()[0].root,
                    Some(Some("/fixture/studio".into()))
                );
                enumerate()
            }
            "fleet" => {
                let reply: cortexkit_agent_identity::AgentFleetIdentityReply =
                    decode(&bytes).unwrap();
                assert!(
                    matches!(reply.agents, cortexkit_agent_identity::Presence::Present(agents) if agents.len() == 3)
                );
                Request::new(Op::AgentFleetIdentity, json!({}))
            }
            "domain" => {
                let reply = domain(&bytes).unwrap();
                assert_eq!(reply.project_id, "pj-atlas");
                assert_eq!(reply.domain, Some(Some("@example/atlas-domain".into())));
                context(params["folder"].as_str().unwrap())
            }
            "memory-pack" => {
                let reply = pack(&bytes).unwrap();
                assert_eq!(reply.pack.unwrap().version, "1.0.0");
                assert_eq!(reply.state, PackState::Set);
                assert_eq!(reply.local, Some(false));
                assert_eq!(reply.status, None);
                get_pack(params["project_id"].as_str().unwrap())
            }
            "no-held-defaults" => {
                assert_eq!(defaults(&bytes).unwrap(), []);
                catalog_defaults()
            }
            "verified-defaults" => {
                let rows = defaults(&bytes).unwrap();
                assert_eq!(rows.len(), 2);
                assert_eq!(rows[0].domain, "@cortexkit/domain-research");
                assert_eq!(rows[1].pack, "@cortexkit/memory-swe");
                catalog_defaults()
            }
            case => panic!("unhandled read sample {case}"),
        };
        assert_eq!(request.body(), exact.as_bytes(), "{}", record["case"]);
    }
}

#[test]
fn projects_pack_decoder_distinguishes_unset_missing_local_and_blocked() {
    macro_rules! pin {
        ($state:literal) => {
            include_str!(concat!(
                "../../../../../fixtures/memory-pack-v1/project-pack-",
                $state,
                ".json"
            ))
        };
    }
    for (fixture, state, local, blocked) in [
        (pin!("unset"), PackState::Unset, None, false),
        (pin!("set-missing"), PackState::Set, Some(false), false),
        (pin!("set-local"), PackState::Set, Some(true), false),
        (pin!("set-blocked"), PackState::Set, Some(true), true),
    ] {
        // These are session records; their project_pack member has the shape
        // of a project.get_pack result and can be decoded without alteration.
        let records: Vec<Value> = serde_json::from_str(fixture).unwrap();
        let bytes =
            serde_json::to_vec(&json!({"result": records[0]["reply"]["result"]["project_pack"]}))
                .unwrap();
        let read = pack(&bytes).unwrap();
        assert_eq!(read.state, state);
        assert_eq!(read.local, local);
        assert_eq!(read.status.is_some(), blocked);
        assert_eq!(
            read.pack.map(|p| p.name),
            local.map(|_| "@example/project-memory".into())
        );
    }
}

#[test]
fn projects_domain_read_distinguishes_null_from_absence() {
    let (mut record, _) = samples(LIST)
        .find(|(record, _)| record["case"] == "domain")
        .unwrap();
    // The pinned context.project read is set; change just the domain member to
    // exercise a cleared domain and a reply that never supplied the fact.
    record["reply"]["result"]["domain"] = Value::Null;
    assert_eq!(
        domain(&response(&record).unwrap()).unwrap().domain,
        Some(None)
    );
    record["reply"]["result"]
        .as_object_mut()
        .unwrap()
        .remove("domain");
    assert_eq!(domain(&response(&record).unwrap()).unwrap().domain, None);
}

/// The project's context names its memory pack beside its domain: Atlas set
/// one, Field Notes has none of its own. A pack member the app can't read
/// leaves the domain readable.
#[test]
fn projects_context_read_gives_the_projects_pack() {
    const FIELD_NOTES: &str =
        include_str!("../../../../../fixtures/projects-place-v1/field-notes.json");
    let (mut atlas, _) = samples(LIST)
        .find(|(record, _)| record["case"] == "domain")
        .unwrap();
    let read = domain(&response(&atlas).unwrap()).unwrap();
    let pack = read.project_pack.unwrap();
    assert_eq!(pack.project_id, "pj-atlas");
    assert_eq!(pack.state, PackState::Set);
    assert_eq!(pack.pack.unwrap().name, "@example/atlas-memory");
    let (notes, _) = samples(FIELD_NOTES)
        .find(|(record, _)| record["case"] == "field-notes-domain")
        .unwrap();
    let read = domain(&response(&notes).unwrap()).unwrap();
    assert_eq!(read.domain, Some(None));
    let pack = read.project_pack.unwrap();
    assert_eq!((pack.state, pack.pack), (PackState::Unset, None));
    atlas["reply"]["result"]["project_pack"] = json!({"state": 7});
    let read = domain(&response(&atlas).unwrap()).unwrap();
    assert_eq!(read.project_pack, None);
    assert_eq!(read.domain, Some(Some("@example/atlas-domain".into())));
    atlas["reply"]["result"]
        .as_object_mut()
        .unwrap()
        .remove("project_pack");
    assert_eq!(
        domain(&response(&atlas).unwrap()).unwrap().project_pack,
        None
    );
}

fn write_from_sample(record: &Value) -> Write {
    let p = &record["request"]["params"];
    let param = |name| p[name].as_str();
    let key = param("requestKey");
    match record["request"]["method"].as_str().unwrap() {
        "register" => match p["roots"][0].as_str() {
            Some(root) => Write::register(
                param("projectId").unwrap(),
                param("name").unwrap(),
                Some(root),
                param("workspaceId"),
                key.unwrap(),
            ),
            None => {
                let bytes = response(&samples(LIST).next().unwrap().0).unwrap();
                let list = listing(&bytes).unwrap();
                let project = list
                    .projects
                    .as_ref()
                    .unwrap()
                    .iter()
                    .find(|row| row.id() == param("projectId"))
                    .unwrap();
                project
                    .rename(param("name").unwrap(), key.unwrap())
                    .unwrap()
            }
        },
        "approve_root" => Write::approve(param("root").unwrap()),
        "add_root" => Write::add_root(param("projectId").unwrap(), param("root").unwrap()),
        "remove_root" => Write::remove_root(param("projectId").unwrap(), param("root").unwrap()),
        "assign_workspace" => match param("workspaceId") {
            Some(workspace) => Write::assign(param("projectId").unwrap(), workspace, key).unwrap(),
            // Only the negative sample can build a null destination.
            None => Write::assignment(param("projectId").unwrap(), None, None, key),
        },
        "set_workspace_root" => {
            Write::workspace_root(param("workspaceId").unwrap(), param("root"), key)
        }
        "project.set_domain" => Write::domain(
            param("project_id").unwrap(),
            param("domain"),
            param("request_key").unwrap(),
        ),
        "project.set_pack" => Write::set_pack(
            param("project_id").unwrap(),
            param("name").unwrap(),
            param("version").unwrap(),
            param("request_key").unwrap(),
        ),
        other => panic!("unhandled write {other}"),
    }
}

#[test]
fn projects_write_requests_and_replies_match_every_sample() {
    let mut count = 0;
    for (record, exact) in samples(WRITES)
        .chain(samples(DOMAIN))
        .chain(samples(PACK_KEYS))
    {
        count += 1;
        let case = record["case"].as_str().unwrap();
        let write = write_from_sample(&record);
        assert_eq!(write.request().body(), exact.as_bytes(), "{case}");
        let result = write_reply(write.request().op(), response(&record));
        let reply = &record["reply"];
        if let Some(code) = reply["code"].as_str() {
            let failure = match case {
                "register-root-conflict" => Failure::RootConflict(Some("pj-atlas".into())),
                // A name clash keeps who it names, so a move can say which
                // Alfonso can't go along and where.
                "assign-name-taken" => Failure::NameConflict(NameClash {
                    agent_id: Some("agent_0000000000000001".into()),
                    holder_agent_id: Some("agent_0000000000000012".into()),
                    workspace_id: Some("wk-annex".into()),
                }),
                _ => Failure::Refusal(code.into()),
            };
            assert_eq!(result, Err(failure), "{case}");
            continue;
        }
        let want = &reply["result"];
        match result.unwrap() {
            Written::Registered(got) => {
                assert_eq!(got.project_id, want["projectId"]);
                assert_eq!(
                    got.roots.unwrap().len(),
                    want["roots"].as_array().unwrap().len()
                );
                if case == "register-plain-folder" {
                    let approval = &got.folder_approvals.unwrap()[0];
                    assert_eq!(approval.root, "/fixture/plain");
                    assert_eq!(approval.state, ApprovalState::Approved);
                    assert_eq!(
                        approval.reason.as_deref(),
                        want["folderApprovals"][0]["reason"].as_str()
                    );
                }
            }
            Written::Approved(got) => {
                assert_eq!(got.canonical_root, want["canonicalRoot"]);
                assert_eq!(Some(got.noop), want["noop"].as_bool());
            }
            Written::Assigned(got) => assert_eq!(json!(got.workspace_id), want["workspaceId"]),
            Written::WorkspaceRoot(got) => assert_eq!(got.root.as_deref(), want["root"].as_str()),
            Written::Domain(got) => assert_eq!(got.domain.as_deref(), want["domain"].as_str()),
            _ => panic!("unexpected reply to {case}"),
        }
    }
    assert_eq!(count, 48);
}

#[test]
fn a_registered_folder_can_still_be_unapproved_with_a_reason() {
    let (mut row, _) = samples(WRITES)
        .find(|(row, _)| row["case"] == "register-plain-folder")
        .unwrap();
    let approval = &mut row["reply"]["result"]["folderApprovals"][0];
    approval["state"] = json!("unapproved");
    approval["reason"] = json!("The folder changed.");
    let Written::Registered(project) = write_from_sample(&row).accept(response(&row)).unwrap()
    else {
        panic!("expected a project registration")
    };
    let approvals = project.folder_approvals.unwrap();
    assert_eq!(approvals.len(), 1);
    assert_eq!(approvals[0].state, ApprovalState::Unapproved);
    assert_eq!(approvals[0].reason.as_deref(), Some("The folder changed."));
}

#[test]
fn plain_and_git_folders_use_the_same_approval_reader() {
    let (row, exact) = samples(fixture!("project-resolve-v1/enumerate-file-ids.json"))
        .next()
        .unwrap();
    assert_eq!(enumerate().body(), exact.as_bytes());
    let list = listing(&response(&row).unwrap()).unwrap();
    let records = list
        .project("pj-file-ids")
        .unwrap()
        .root_records
        .as_deref()
        .unwrap();
    assert_eq!(records.len(), 2);
    for (record, name, seq) in [
        (&records[0], "git-checkout", 5),
        (&records[1], "plain-folder", 7),
    ] {
        assert_eq!(record.root, format!("/fixture/workspace/{name}"));
        let approval = record.approval.as_ref().unwrap();
        assert_eq!(approval.state, ApprovalState::Approved);
        assert_eq!(approval.journal_seq, Some(seq));
    }

    // Desktop approves one folder, never a project or a batch.
    let mut cases = Vec::new();
    for (row, exact) in samples(fixture!("projects-place-v1/plain-folder-approval.json")) {
        if row["request"]["method"] != "approve_root" {
            continue;
        }
        let request = write_from_sample(&row);
        assert_eq!(request.request().body(), exact.as_bytes());
        let case = row["case"].as_str().unwrap();
        let result = request.accept(response(&row));
        match case {
            "approve-plain-root" => {
                let Written::Approved(approval) = result.unwrap() else {
                    panic!("expected a folder approval")
                };
                assert_eq!(approval.canonical_root, "/fixture/plain-single");
                assert_eq!(
                    approval.registration_epoch,
                    row["reply"]["result"]["registrationEpoch"]
                );
                assert!(!approval.noop);
            }
            "approve-missing-folder" | "approve-former-git-folder" => {
                let expected = if case == "approve-missing-folder" {
                    "The folder is missing. Nothing was approved."
                } else {
                    "This folder is no longer a Git checkout. Nothing was approved."
                };
                assert_eq!(result.unwrap_err().words(), expected);
            }
            _ => panic!("unexpected approval {case}"),
        }
        cases.push(case.to_owned());
    }
    assert_eq!(
        cases,
        [
            "approve-plain-root",
            "approve-missing-folder",
            "approve-former-git-folder"
        ]
    );
}

#[test]
fn the_folder_refusal_uses_only_a_known_reason_for_the_same_folder() {
    let (mut row, _) = samples(fixture!("projects-place-v1/plain-folder-approval.json"))
        .find(|(row, _)| row["case"] == "approve-missing-folder")
        .unwrap();
    let write = write_from_sample(&row);
    let generic = "This folder isn’t linked to the project and wasn’t approved.";
    for (reason, words) in [
        (
            "folder_unreadable",
            "This computer couldn’t read the folder. Nothing was approved.",
        ),
        (
            "folder_path_changed",
            "The folder’s path changed. Nothing was approved.",
        ),
        (
            "not_repository_root",
            "This folder is not the top folder of the Git repository. Nothing was approved.",
        ),
        (
            "git_identity_unavailable",
            "This computer couldn’t identify the Git repository. Nothing was approved.",
        ),
        ("unknown", generic),
    ] {
        row["reply"]["detail"]["reason"] = json!(reason);
        assert_eq!(write.accept(response(&row)).unwrap_err().words(), words);
    }
    row["reply"]["detail"] = json!({"reason":"folder_missing", "root":"/different"});
    assert_eq!(write.accept(response(&row)).unwrap_err().words(), generic);
    row["reply"]["detail"] = Value::Null;
    assert_eq!(write.accept(response(&row)).unwrap_err().words(), generic);
}

/// A name clash that names fewer of its Alfonsos, or none, is still a name
/// clash, worded without the names it lacks.
#[test]
fn projects_name_clash_with_a_partial_detail_is_still_a_name_clash() {
    let (mut record, _) = samples(WRITES)
        .find(|(record, _)| record["case"] == "assign-name-taken")
        .unwrap();
    let write = write_from_sample(&record);
    record["reply"]["detail"]
        .as_object_mut()
        .unwrap()
        .remove("agent_id");
    let Err(Failure::NameConflict(clash)) = write.accept(response(&record)) else {
        panic!("a detail without agent_id is no longer a name clash")
    };
    assert_eq!(clash.agent_id, None);
    assert_eq!(clash.workspace_id.as_deref(), Some("wk-annex"));
    record["reply"]["detail"] = Value::Null;
    let failure = write.accept(response(&record)).unwrap_err();
    assert_eq!(failure, Failure::NameConflict(NameClash::default()));
    assert_eq!(
        failure.words(),
        Failure::Refusal("name_conflict".into()).words()
    );
}

#[test]
fn projects_folder_requests_and_replies_match_every_sample() {
    let mut count = 0;
    for (record, exact) in samples(FOLDER_WRITES).chain(samples(SHARED_REMOVAL)) {
        count += 1;
        let case = record["case"].as_str().unwrap();
        let reply = &record["reply"];
        if record["request"]["method"] == "enumerate" {
            assert_eq!(enumerate().body(), exact.as_bytes(), "{case}");
            let list = listing(&response(&record).unwrap()).unwrap();
            for expected in reply["result"]["projects"].as_array().unwrap() {
                let project = list
                    .project(expected["projectId"].as_str().unwrap())
                    .unwrap();
                assert_eq!(json!(project.roots), expected["roots"], "{case}");
                let roots: Vec<_> = project
                    .root_records
                    .as_ref()
                    .unwrap()
                    .iter()
                    .map(|record| &record.root)
                    .collect();
                assert_eq!(json!(roots), expected["roots"], "{case}");
            }
            if case == "after-remove-last-local" {
                assert!(
                    list.project("pj-atlas")
                        .unwrap()
                        .roots
                        .as_ref()
                        .unwrap()
                        .is_empty()
                );
            }
            continue;
        }
        let write = write_from_sample(&record);
        assert_eq!(write.request().body(), exact.as_bytes(), "{case}");
        let result = write.accept(response(&record));
        if let Some(code) = reply["code"].as_str() {
            let want = if case == "add-root-owned-folder" {
                Failure::RootConflict(Some("pj-notes".into()))
            } else {
                Failure::Refusal(code.into())
            };
            assert_eq!(result, Err(want), "{case}");
            continue;
        }
        let change = match result.unwrap() {
            Written::FolderAdded(added) => {
                assert_eq!(added.folder_approvals.len(), 1);
                assert_eq!(added.folder_approvals[0].state, ApprovalState::Approved);
                assert_eq!(added.folder_approvals[0].root, "/fixture/a-atlas");
                added.change
            }
            Written::FolderRemoved(removed) => removed,
            _ => panic!("unexpected reply for {case}"),
        };
        assert_eq!(change.project_id, "pj-atlas");
        assert_eq!(json!(change.root), reply["result"]["root"], "{case}");
        assert_eq!(
            json!(change.generation),
            reply["result"]["generation"],
            "{case}"
        );
        assert!(!change.noop, "{case}");
    }
    assert_eq!(count, 18);
}

#[test]
fn projects_folder_conflict_with_live_null_detail_still_reports_conflict() {
    let mut row = samples(FOLDER_WRITES)
        .find(|(row, _)| row["case"] == "add-root-owned-folder")
        .unwrap()
        .0;
    row["reply"]["detail"] = Value::Null;
    assert_eq!(
        write_from_sample(&row).accept(response(&row)),
        Err(Failure::RootConflict(None))
    );
}

#[test]
fn operator_prompt_samples_explain_local_but_not_paired_refusals() {
    use subc_control::operator_prompt::ServerDescribeReply;
    let first = "This computer can’t ask you to verify it’s you, so nothing was changed.";
    let failure = Failure::Refusal(PRESENCE_UNAVAILABLE.into());
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/server-describe-operator-prompt-v1");
    for (name, explains) in [
        ("ready.json", false),
        ("legacy.json", false),
        ("setup-required.json", true),
        ("setup-required-old-rule.json", true),
        ("password-missing.json", true),
        ("not-possible-no-polkit.json", true),
        ("not-possible-root.json", true),
    ] {
        let bytes = std::fs::read(dir.join(name)).unwrap();
        let reply: ServerDescribeReply = serde_json::from_slice(&bytes).unwrap();
        let sample: Value = serde_json::from_slice(&bytes).unwrap();
        let expected = if explains {
            format!(
                "{first} {}",
                sample["operator_prompt"]["message"].as_str().unwrap()
            )
        } else {
            first.to_owned()
        };
        assert_eq!(
            failure.words_with_prompt(reply.operator_prompt.as_ref()),
            expected,
            "{name}"
        );
        assert_eq!(failure.paired_words(), first, "{name}");
    }
    for message in ["", "Ask an administrator about this new problem."] {
        let prompt =
            serde_json::from_value(json!({"state": "later_state", "message": message})).unwrap();
        let expected = if message.is_empty() {
            first.to_owned()
        } else {
            format!("{first} {message}")
        };
        assert_eq!(failure.words_with_prompt(Some(&prompt)), expected);
        assert_eq!(
            presence_refusal("operator_declined", Some(&prompt)).unwrap(),
            "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was changed."
        );
    }
    for reason in ["timeout", "queue_wait", "no_key"] {
        let detail = json!({"reason": reason});
        assert!(!cannot_ask(PRESENCE_UNAVAILABLE, Some(&detail)), "{reason}");
    }
}

#[test]
fn projects_every_sampled_refusal_has_its_own_sentence() {
    let codes = [
        (
            "operator_declined",
            "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was changed.",
        ),
        (
            "operator_presence_unavailable",
            "This computer can’t ask you to verify it’s you, so nothing was changed.",
        ),
        (
            "operator_confirmation_busy",
            "Verify it\u{2019}s you is already open for something else. Answer it, then try again.",
        ),
        (
            "operator_approval_stale",
            "Something changed in the meantime. Check it and try again.",
        ),
        (
            "root_conflict",
            "This folder already belongs to another project.",
        ),
        (
            "workspace_conflict",
            "This project already belongs to another workspace.",
        ),
        (
            "repository_owned",
            "Another project already uses this repository.",
        ),
        ("root_not_found", "This folder couldn’t be found."),
        (
            "write_not_permitted",
            "This change isn’t allowed from here.",
        ),
        (
            "root_not_bound",
            "This folder isn’t linked to the project and wasn’t approved.",
        ),
        (
            "root_replaced",
            "This folder was replaced or turned into a Git repository. It has to be approved again.",
        ),
        (
            "name_conflict",
            "A Fonso’s name is already in use in that workspace.",
        ),
        ("not_found", "The project or workspace couldn’t be found."),
        (
            "invalid_supervisor",
            "The project’s head reports to a workspace head here, so nothing was changed. \
             Change that first, at Place in the head’s details.",
        ),
        (
            "workspace_required",
            "Move or retire the project’s Fonsos first, so nothing was changed.",
        ),
        (
            "fleet_not_ready",
            "One of your computers runs an older CortexKit that can\u{2019}t do this yet, so nothing was changed. Update CortexKit there, then try again.",
        ),
        (
            "invalid_params",
            "The details of this change weren’t accepted.",
        ),
        (
            "not_absolute",
            "Choose a folder starting from the top of a drive.",
        ),
        ("not_a_directory", "Choose a folder, not a file."),
        ("project_unknown", "This project couldn’t be found."),
        ("invalid_domain", "This kind isn’t a valid choice."),
        (
            "request_key_conflict",
            "The earlier attempt had different details. Check the list.",
        ),
        (
            "request_key_reused_across_ops",
            "This attempt was already used for a different change.",
        ),
    ];
    for (record, _) in samples(WRITES)
        .chain(samples(DOMAIN))
        .chain(samples(PACK_KEYS))
    {
        if let Some(code) = record["reply"]["code"].as_str() {
            let (_, want) = codes.iter().find(|(held, _)| *held == code).unwrap();
            assert_eq!(Failure::Refusal(code.into()).words(), *want);
        }
    }
    assert_eq!(
        Failure::Unanswered.words(),
        "The change may not have been made. Check the list."
    );
    assert_eq!(
        Failure::Refusal("new_code".into()).words(),
        "Fonsos and Projects refused the change, so nothing was changed."
    );
}

#[test]
fn projects_each_single_step_names_the_exact_sampled_request() {
    for (record, exact) in samples(WRITES).chain(samples(DOMAIN)) {
        let write = write_from_sample(&record);
        let op = write.request().op();
        let p = &record["request"]["params"];
        let target = match op {
            Op::ProjectApproveRoot => &p["root"],
            Op::ProjectSetWorkspaceRoot => &p["workspaceId"],
            Op::ProjectSetDomain => &p["project_id"],
            _ => &p["projectId"],
        };
        let operation = Pending::one(write).operation().unwrap();
        assert_eq!(operation.kind, record["request"]["method"]);
        assert_eq!(operation.target, *target);
        assert_eq!(operation.choice, exact);
    }
}

fn garden(with_folder: bool) -> Pending {
    Pending::add_workspace(
        NewProject {
            id: "pj-plain",
            name: "Plain",
            folder: Some("/fixture/plain"),
            key: "pj-plain",
        },
        NewWorkspace {
            id: "wk-garden",
            name: "Garden",
            key: "garden",
            folder: with_folder.then_some(("/fixture/garden", "garden-folder")),
        },
    )
}

fn case_reply(case: &str) -> Result<Vec<u8>, CallError> {
    response(
        &samples(WRITES)
            .find(|(record, _)| record["case"] == case)
            .unwrap()
            .0,
    )
}

fn assigned_garden() -> Result<Vec<u8>, CallError> {
    Ok(br#"{"result":{"projectId":"pj-plain","workspaceId":"wk-garden","generation":12,"noop":false}}"#.to_vec())
}

#[tokio::test]
async fn project_and_detail_writes_keep_the_request_key_after_route_dead() {
    let writes = [
        Write::register(
            "pj-plain",
            "Plain",
            Some("/fixture/plain"),
            None,
            "register-key",
        ),
        Write::rename("pj-plain", "Renamed", "rename-key"),
        Write::assign("pj-plain", "wk-garden", Some("assign-key")).unwrap(),
        Write::workspace_root("wk-garden", Some("/fixture/garden"), Some("root-key")),
        Write::domain("pj-plain", Some("Example"), "domain-key"),
        Write::set_pack("pj-plain", "example", "1", "pack-key"),
        Write::clear_pack("pj-plain", "clear-key"),
    ];
    for write in writes {
        let op = write.request().op();
        let mut pending = Pending::one(write);
        let original = pending.operation().unwrap();
        let sent = RefCell::new(Vec::new());
        for attempts in 1..=2 {
            let result = pending
                .send_with(|request| {
                    sent.borrow_mut().push(request.body());
                    std::future::ready(Err(super::super::route_dead_for_test()))
                })
                .await;
            assert_eq!(
                result,
                Err(Failure::Unanswered),
                "{op:?} may already have arrived"
            );
            assert_eq!(
                sent.borrow().len(),
                attempts,
                "no automatic retry of {op:?}"
            );
            assert_eq!(pending.next_op(), Some(op));
            assert_eq!(pending.operation(), Some(original.clone()));
        }
        assert_eq!(
            sent.borrow()[0],
            sent.borrow()[1],
            "explicit retry kept the request key for {op:?}"
        );
    }
}

#[tokio::test]
async fn projects_workspace_requests_are_frozen_by_the_press() {
    for with_folder in [false, true] {
        let mut pending = garden(with_folder);
        let operation = pending.operation().unwrap();
        assert_eq!(operation.kind, "workspace.add");
        let held = RefCell::new(Vec::new());
        let result = pending.send_with(|request| {
            held.borrow_mut().push(request.body());
            std::future::ready(match request.op() {
                Op::ProjectRegister => case_reply("register-plain-folder"),
                Op::ProjectAssignWorkspace => assigned_garden(),
                Op::ProjectSetWorkspaceRoot => Ok(br#"{"result":{"workspaceId":"wk-garden","root":"/fixture/garden","generation":13,"noop":false}}"#.to_vec()),
                other => panic!("unexpected call {other:?}"),
            })
        }).await;
        assert_eq!(result, Ok(()));
        assert_eq!(pending.next_op(), None);
        assert_eq!(held.borrow().len(), if with_folder { 3 } else { 2 });
        let register = samples(WRITES)
            .find(|(r, _)| r["case"] == "register-plain-folder")
            .unwrap()
            .1;
        // Passing workspaceName creates Garden instead of naming it after its
        // id. The test below checks the same two requests against the bytes
        // the Entorhinal module's own tests recorded.
        let assign = r#"{"method":"assign_workspace","params":{"projectId":"pj-plain","requestKey":"garden","workspaceId":"wk-garden","workspaceName":"Garden"}}"#;
        let folder = r#"{"method":"set_workspace_root","params":{"requestKey":"garden-folder","root":"/fixture/garden","workspaceId":"wk-garden"}}"#;
        let exact: Vec<_> = [Some(register), Some(assign), with_folder.then_some(folder)]
            .into_iter()
            .flatten()
            .collect();
        assert_eq!(operation.choice, exact.join("\n"));
        assert_eq!(
            held.into_inner(),
            exact
                .iter()
                .map(|line| line.as_bytes().to_vec())
                .collect::<Vec<_>>(),
            "sent bytes must be the frozen form"
        );
    }
}

/// How a workspace is created, as recorded by the tests of Entorhinal, the
/// module that keeps projects and workspaces: the workspace's first project
/// is registered with no workspace, then assigned to a new workspace id
/// together with the workspace's name.
///
/// The assignment is checked byte for byte. The registration differs from
/// the record in one member: the record leaves `workspaceId` out, and the app
/// sends it as `null`, the form of Entorhinal's own `register-unplaced`
/// record. The two mean the same project in no workspace.
#[tokio::test]
async fn projects_a_new_workspace_sends_the_requests_entorhinal_recorded() {
    const CREATE: &str =
        include_str!("../../../../../fixtures/projects-place-v1/create-workspace.json");
    let step = |case: &str| {
        samples(CREATE)
            .find(|(record, _)| record["case"] == case)
            .unwrap()
    };
    let (registered, _) = step("register-first-project");
    let (created, assign) = step("create-workspace-with-first-project");
    let mut pending = Pending::add_workspace(
        NewProject {
            id: "pj-planting",
            name: "Planting Plan",
            folder: Some("/fixture/planting"),
            key: "pj-planting",
        },
        NewWorkspace {
            id: "wk-garden",
            name: "Garden",
            key: "create-garden",
            folder: None,
        },
    );
    let mut recorded_register = registered["request"].clone();
    recorded_register["params"]["workspaceId"] = Value::Null;
    let choice = pending.operation().unwrap().choice;
    let (frozen_register, frozen_assign) = choice.split_once('\n').unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(frozen_register).unwrap(),
        recorded_register
    );
    assert_eq!(frozen_assign, assign);
    let held = RefCell::new(Vec::new());
    let result = pending
        .send_with(|request| {
            held.borrow_mut().push(request.body());
            std::future::ready(match request.op() {
                Op::ProjectRegister => response(&registered),
                Op::ProjectAssignWorkspace => response(&created),
                other => panic!("unexpected call {other:?}"),
            })
        })
        .await;
    assert_eq!(result, Ok(()));
    assert_eq!(
        held.into_inner(),
        [
            frozen_register.as_bytes().to_vec(),
            assign.as_bytes().to_vec()
        ],
        "the sent bytes must be the frozen register and the recorded assignment"
    );
}

#[tokio::test]
async fn projects_workspace_stops_on_refusal_and_retries_only_the_remaining_steps() {
    let mut pending = garden(true);
    let held = RefCell::new(Vec::new());
    let result = pending
        .send_with(|request| {
            held.borrow_mut().push(request.op());
            std::future::ready(match request.op() {
                Op::ProjectRegister => case_reply("register-plain-folder"),
                _ => case_reply("assign-name-taken"),
            })
        })
        .await;
    assert_eq!(
        *held.borrow(),
        [Op::ProjectRegister, Op::ProjectAssignWorkspace],
        "a refused step must not send the next one"
    );
    // The refusal is a name clash, which keeps the ids it names.
    assert!(matches!(result, Err(Failure::NameConflict(_))));
    assert_eq!(pending.next_op(), Some(Op::ProjectAssignWorkspace));
    assert!(
        pending
            .operation()
            .unwrap()
            .choice
            .starts_with("{\"method\":\"assign_workspace\"")
    );
    held.borrow_mut().clear();
    let result = pending
        .send_with(|request| {
            held.borrow_mut().push(request.op());
            std::future::ready(match request.op() {
                Op::ProjectAssignWorkspace => assigned_garden(),
                _ => case_reply("register-cancel"),
            })
        })
        .await;
    assert_eq!(
        *held.borrow(),
        [Op::ProjectAssignWorkspace, Op::ProjectSetWorkspaceRoot]
    );
    assert_eq!(result, Err(Failure::Refusal("operator_declined".into())));
    assert_eq!(pending.next_op(), Some(Op::ProjectSetWorkspaceRoot));
}

macro_rules! memory_pack {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../../fixtures/memory-pack-v1/",
            $name,
            ".json"
        ))
    };
}

/// The request a memory-pack sample records holds only the parameters.
fn sent_as(record: &Value, params: &str) -> String {
    format!(r#"{{"method":{},"params":{params}}}"#, record["op"])
}

#[test]
fn projects_pack_change_preview_decodes_every_sample() {
    let house = Pack {
        name: "@example/project-memory".into(),
        version: "1.0.0".into(),
    };
    let mut count = 0;
    for file in [
        memory_pack!("pack-change-preview-absent"),
        memory_pack!("pack-change-preview-clear-old-module"),
        memory_pack!("pack-change-preview-clear"),
        memory_pack!("pack-change-preview-count"),
        memory_pack!("pack-change-preview-refusal"),
        memory_pack!("pack-change-preview-unknown-project"),
    ] {
        for (record, exact) in samples(file) {
            count += 1;
            let params = &record["request"];
            let project = params["project_id"].as_str().unwrap();
            if project == "absent" {
                // The app always names a version with a pack; this sample
                // names none, so only its refusal is checked.
                let Err(CallError::Module(refusal)) = response(&record) else {
                    panic!("an unknown project is refused");
                };
                assert_eq!(refusal.code, "project_unknown");
                continue;
            }
            let target = params["name"].as_str().map(|name| Pack {
                name: name.into(),
                version: params["version"].as_str().unwrap().into(),
            });
            let request = pack_change_preview(project, target.as_ref());
            assert_eq!(request.op(), Op::ProjectPackChangePreview);
            assert_eq!(request.body(), sent_as(&record, exact).as_bytes());
            let reply = pack_change(&response(&record).unwrap()).unwrap();
            assert_eq!(reply.project_id, "served-project");
            assert_eq!(reply.current_pack.as_ref(), Some(&house));
            assert_eq!(reply.target_pack, target);
            let missing = reply.count_unavailable.map(|missing| missing.reason);
            match record["reply"]["result"]["count_unavailable"]["reason"].as_str() {
                Some(reason) => {
                    assert_eq!(missing.as_deref(), Some(reason));
                    assert_eq!(reply.affected, None);
                    // Entorhinal names the fallback only with a count.
                    assert_eq!(reply.default, None);
                }
                None => {
                    assert_eq!(missing, None);
                    assert_eq!(reply.affected, Some(3));
                }
            }
            let want = (target.is_none() && reply.affected.is_some()).then(|| Fallback::Chosen {
                name: "@example/memory-clear".into(),
                version: "1.0.0".into(),
                selected_by: SelectedBy::DomainDefault,
            });
            assert_eq!(reply.default, want, "{exact}");
        }
    }
    assert_eq!(count, 6);
}

/// The shapes of a clear's fallback that the pinned samples don't show, as
/// Entorhinal's own preview fixtures write them.
#[test]
fn projects_pack_change_fallback_reads_every_state() {
    let fallback = |default: Value| {
        let body = json!({"result":{"project_id":"pj","current_pack":null,"target_pack":null,"affected":0,"default":default}});
        pack_change(&serde_json::to_vec(&body).unwrap())
            .unwrap()
            .default
    };
    assert_eq!(
        fallback(
            json!({"state":"chosen","name":"@cortexkit/memory-swe","version":"1.0.0","selected_by":"bundled_default"})
        ),
        Some(Fallback::Chosen {
            name: "@cortexkit/memory-swe".into(),
            version: "1.0.0".into(),
            selected_by: SelectedBy::BundledDefault,
        })
    );
    assert_eq!(
        fallback(json!({"state":"chosen","name":"a","version":"1"})),
        Some(Fallback::Chosen {
            name: "a".into(),
            version: "1".into(),
            selected_by: SelectedBy::DomainDefault,
        }),
        "a reply that doesn't say which rule chose the pack"
    );
    assert_eq!(
        fallback(json!({"state":"unresolved"})),
        Some(Fallback::Unresolved)
    );
    assert_eq!(
        fallback(json!({"state":"conflict","candidates":["@a/one","@b/two"]})),
        Some(Fallback::Conflict {
            candidates: vec!["@a/one".into(), "@b/two".into()]
        })
    );
    assert_eq!(
        fallback(json!({"state":"something_new"})),
        Some(Fallback::Unknown)
    );
    let bare = br#"{"result":{"project_id":"pj"}}"#;
    let reply = pack_change(bare).unwrap();
    assert_eq!(
        (reply.current_pack, reply.affected, reply.default),
        (None, None, None)
    );
}

#[test]
fn projects_pack_writes_match_every_sample() {
    // The confirmed clear.
    let (record, exact) = samples(memory_pack!("clear-pack-reply")).next().unwrap();
    let write = Write::clear_pack("served-project", "clear-pack");
    assert_eq!(write.request().body(), sent_as(&record, exact).as_bytes());
    let operation = Pending::one(write.clone()).operation().unwrap();
    assert_eq!(
        (operation.kind, operation.target.as_str()),
        ("project.clear_pack", "served-project")
    );
    let Ok(Written::Pack(cleared)) = write.accept(response(&record)) else {
        panic!("the confirmed clear is accepted");
    };
    assert_eq!((cleared.state, cleared.pack), (PackState::Unset, None));
    // A reply for another project is not this clear.
    assert_eq!(
        Write::clear_pack("pj-other", "clear-pack").accept(response(&record)),
        Err(Failure::Unanswered)
    );

    // The confirmed set. Its sample names no version; the app always does.
    let (record, _) = samples(memory_pack!("set-pack-reply")).next().unwrap();
    let write = Write::set_pack(
        "served-project",
        "@example/project-memory",
        "1.0.0",
        "set-pack",
    );
    assert_eq!(write.operation().kind, "project.set_pack");
    let Ok(Written::Pack(set)) = write.accept(response(&record)) else {
        panic!("the confirmed set is accepted");
    };
    assert_eq!(set.state, PackState::Set);
    assert_eq!(set.pack.unwrap().version, "1.0.0");
    let other = Write::set_pack("served-project", "@example/project-memory", "2.0.0", "k");
    assert_eq!(
        other.accept(response(&record)),
        Err(Failure::Unanswered),
        "a reply naming another version is not this change"
    );

    // Refusals before the confirmation.
    for file in [
        memory_pack!("set-pack-blocked-version"),
        memory_pack!("set-pack-not-project-pack"),
        memory_pack!("set-pack-untrusted-publisher"),
        memory_pack!("set-pack-unknown-project"),
    ] {
        let (record, exact) = samples(file).next().unwrap();
        let params = &record["request"];
        let code = record["reply"]["code"].as_str().unwrap();
        if let Some(version) = params["version"].as_str() {
            let write = Write::set_pack(
                params["project_id"].as_str().unwrap(),
                params["name"].as_str().unwrap(),
                version,
                params["request_key"].as_str().unwrap(),
            );
            assert_eq!(write.request().body(), sent_as(&record, exact).as_bytes());
        }
        assert_eq!(
            write_reply(Op::ProjectSetPack, response(&record)),
            Err(Failure::Refusal(code.into()))
        );
    }
}

fn domain_reply(case: &str) -> Result<Vec<u8>, CallError> {
    response(
        &samples(DOMAIN)
            .find(|(record, _)| record["case"] == case)
            .unwrap()
            .0,
    )
}

fn atlas(domain: Option<(&str, &str)>) -> Pending {
    Pending::add_project(
        NewProject {
            id: "pj-atlas",
            name: "Atlas",
            folder: Some("/fixture/atlas"),
            key: "pj-atlas",
        },
        "wk-studio",
        domain,
    )
}

/// A new project with a kind is one press for both writes: the gate is
/// shown both, and a refused kind leaves only the kind to send again.
#[tokio::test]
async fn a_new_project_and_its_kind_go_out_under_one_press() {
    let alone = atlas(None);
    assert_eq!(alone.operation().unwrap().kind, "register");
    let mut pending = atlas(Some(("@example/cartography", "set-domain")));
    let operation = pending.operation().unwrap();
    assert_eq!(operation.kind, "project.add");
    let (register, domain) = operation.choice.split_once('\n').unwrap();
    let recorded = |file: &str, case: &str| {
        samples(file)
            .find(|(record, _)| record["case"] == case)
            .unwrap()
            .0["request"]
            .clone()
    };
    assert_eq!(
        serde_json::from_str::<Value>(register).unwrap(),
        recorded(WRITES, "register-in-workspace")
    );
    assert_eq!(
        serde_json::from_str::<Value>(domain).unwrap(),
        recorded(DOMAIN, "set-domain")
    );
    let result = pending
        .send_with(|request| {
            std::future::ready(match request.op() {
                Op::ProjectRegister => case_reply("register-in-workspace"),
                _ => domain_reply("domain-cancel"),
            })
        })
        .await;
    assert_eq!(result, Err(Failure::Refusal("operator_declined".into())));
    assert_eq!(pending.registered().unwrap().project_id, "pj-atlas");
    assert_eq!(pending.next_op(), Some(Op::ProjectSetDomain));
    assert_eq!(pending.operation().unwrap().kind, "project.set_domain");
    let result = pending
        .send_with(|request| {
            assert_eq!(request.op(), Op::ProjectSetDomain);
            std::future::ready(domain_reply("set-domain"))
        })
        .await;
    assert_eq!(result, Ok(()));
}
