//! Every frame of engram's pinned `engram-project-files-v1` sample set that
//! answers a request this app sends, decoded as the app reads it, and the
//! requests the app sends. A case with no recording is built by hand from
//! a recorded shape, and says which.

use std::{collections::BTreeSet, fs, path::PathBuf};

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;

const SET: &str = "engram-project-files-v1";

fn replies_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(SET)
        .join("replies.json")
}

fn samples() -> Value {
    serde_json::from_slice(&fs::read(replies_path()).unwrap()).unwrap()
}

/// The recorded frame `name`: its method, frame type and reply.
fn sample(name: &str) -> (String, String, Value) {
    let all = samples();
    let record = &all["samples"][name];
    assert!(record.is_object(), "no sample {name}");
    (
        record["method"].as_str().unwrap().into(),
        record["frame"].as_str().unwrap().into(),
        record["reply"].clone(),
    )
}

/// The recorded reply `name`, checked to be a response.
fn reply(name: &str) -> Value {
    let (_, frame, reply) = sample(name);
    assert_eq!(frame, "response", "{name}");
    reply
}

/// The recorded response `name` as the transport hands it over.
fn response(name: &str) -> Result<Vec<u8>, CallError> {
    bytes(&reply(name))
}

fn bytes(value: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(value).unwrap())
}

/// A refusal as the transport hands it over.
fn module_error(reply: &Value) -> Result<Vec<u8>, CallError> {
    Err(CallError::Module(subc_protocol::ErrorBody {
        code: reply["code"].as_str().unwrap().into(),
        message: reply["message"].as_str().unwrap().into(),
        detail: reply.get("detail").cloned(),
    }))
}

/// The recorded error frame `name` as the transport hands it over.
fn error(name: &str) -> Result<Vec<u8>, CallError> {
    let (_, frame, reply) = sample(name);
    assert_eq!(frame, "error", "{name}");
    module_error(&reply)
}

fn refusal<T: std::fmt::Debug>(result: Result<T, Failure>) -> Refusal {
    match result {
        Err(Failure::Refused(refusal)) => refusal,
        other => panic!("not a refusal: {other:?}"),
    }
}

fn pair() -> Pair {
    Pair {
        project_id: "example-project".into(),
        from: Source {
            computer: "00000000000000000000000000000001".into(),
            path: "/example/source".into(),
        },
        target_root: "/example/target".into(),
    }
}

#[test]
fn project_files_samples_match_the_pinned_checksum() {
    use sha2::{Digest as _, Sha256};
    let sums = fs::read_to_string(replies_path().with_file_name("SHA256SUMS")).unwrap();
    let (sum, file) = sums.trim().split_once("  ").unwrap();
    assert_eq!(file, "replies.json");
    let bytes = fs::read(replies_path()).unwrap();
    assert_eq!(format!("{:x}", Sha256::digest(&bytes)), sum);
    assert_eq!(samples()["contract"], SET);
}

/// Every recorded reply to a request is decoded by a test here or in the
/// Backup & Restore decoders' tests, and names one of the five operations.
/// The watch's events, and engram's two recorded refusals to bind a route
/// to it (`route.bind`), answer no request the app sends.
#[test]
fn project_files_every_reply_names_an_operation_the_app_sends() {
    let replies: BTreeSet<&str> = [
        "bring",
        "bring-busy",
        "bring-generation-unavailable",
        "bring-keeps-local-deletion",
        "bring-no-operator-key",
        "bring-operator-declined",
        "bring-replay",
        "computers",
        "preview",
        "preview-list",
        "preview-list-next",
        "preview-source-not-backed-up",
        "preview-target-not-project-folder",
        "project-run",
        "project-run-busy",
        "project-run-not-enrolled",
        "project-run-nothing-listed",
        "project-run-paired-desktop",
        "project-run-project-not-here",
        "project-run-replay",
        "sources",
    ]
    .into();
    let not_replies: BTreeSet<&str> = [
        "project-run-claimed-route-bind-refused",
        "project-run-computer-peer-bind-refused",
        "watch-gap",
        "watch-open",
        "watch-pushed-row",
        "watch-reopen",
        "watch-replayed-row",
    ]
    .into();
    let all = samples();
    let recorded: BTreeSet<&str> = all["samples"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(recorded.len(), 28);
    assert_eq!(
        recorded,
        replies
            .union(&not_replies)
            .copied()
            .collect::<BTreeSet<_>>()
    );
    let ops = [
        Op::BackupComputers,
        Op::BackupProjectRun,
        Op::ProjectFilesSources,
        Op::ProjectFilesPreview,
        Op::ProjectFilesBring,
    ];
    for op in ops {
        assert_eq!(op.module(), "engram", "{op:?}");
    }
    for name in replies {
        let (method, ..) = sample(name);
        assert!(
            ops.iter().any(|op| op.name() == method),
            "{name}: {method} is not an operation the app sends"
        );
    }
    for name in not_replies {
        let (method, frame, _) = sample(name);
        let expected = if name.starts_with("watch-") {
            ("project_files.watch", "stream_data")
        } else {
            ("route.bind", "error")
        };
        assert_eq!((method.as_str(), frame.as_str()), expected, "{name}");
    }
}

#[test]
fn project_files_backup_receipts_decode_with_their_folders_and_skips() {
    let receipt = |generation, files, bytes| ProjectRun {
        computer: RunComputer {
            id: "00000000000000000000000000000001".into(),
            name: Some("Example computer".into()),
        },
        folders: vec![RunFolder {
            path: "/example/source".into(),
            files: Some(files),
            bytes: Some(bytes),
            skipped: Some(vec![Skip {
                path: "/example/source/docs".into(),
                reason: Some(
                    "non-regular filesystem entries have no restorable file content and were \
                     skipped: 'skip-link'"
                        .into(),
                ),
            }]),
        }],
        generation,
    };
    assert_eq!(run(response("project-run")).unwrap(), receipt(1, 6, 48));
    // The same request key answers the same receipt again.
    assert_eq!(
        run(response("project-run-replay")).unwrap(),
        receipt(1, 6, 48)
    );
    assert_eq!(
        run(response("project-run-paired-desktop")).unwrap(),
        receipt(2, 7, 56)
    );
    // Bare, as a module that drops the envelope sends it.
    assert_eq!(
        run(bytes(&reply("project-run")["result"])).unwrap(),
        receipt(1, 6, 48)
    );
}

#[test]
fn project_files_a_backup_receipt_needs_its_point_computer_and_folders() {
    // Hand-built from the recorded `project-run` receipt.
    let recorded = reply("project-run");
    for (pointer, key) in [
        ("/result", "generation"),
        ("/result", "computer"),
        ("/result", "folders"),
        ("/result/computer", "id"),
        ("/result/folders/0", "path"),
    ] {
        let mut missing = recorded.clone();
        let object = missing.pointer_mut(pointer).unwrap();
        object.as_object_mut().unwrap().remove(key);
        assert_eq!(
            run(bytes(&missing)),
            Err(Failure::Unreadable),
            "{pointer}/{key} missing"
        );
        let mut null = recorded.clone();
        null.pointer_mut(pointer).unwrap()[key] = Value::Null;
        assert_eq!(
            run(bytes(&null)),
            Err(Failure::Unreadable),
            "{pointer}/{key} null"
        );
    }
    // A folder's sizes and skips are engram's to leave out: absent, never
    // zero or an empty list.
    let mut sparse = recorded.clone();
    let folder = sparse.pointer_mut("/result/folders/0").unwrap();
    for key in ["files", "bytes", "skipped"] {
        folder.as_object_mut().unwrap().remove(key);
    }
    let read = run(bytes(&sparse)).unwrap();
    assert_eq!(
        read.folders,
        [RunFolder {
            path: "/example/source".into(),
            files: None,
            bytes: None,
            skipped: None,
        }]
    );
    assert_eq!(run(Ok(b"not json".to_vec())), Err(Failure::Unreadable));
}

#[test]
fn project_files_saved_pairs_decode_with_their_last_copy() {
    let expected = SavedPair {
        from: PairSource {
            computer: "00000000000000000000000000000001".into(),
            machine: Some("0123456789abcdef0123456789abcdef".into()),
            name: Some("Example computer".into()),
            path: "/example/source".into(),
        },
        target_root: "/example/target".into(),
        generation: Some(2),
        brought_at_ms: Some(1_800_000_001_000),
        last_bring: Some(LastBring {
            at: Some(1_800_000_001_000),
            new_files: Some(2),
            updated: Some(1),
            conflicts: Some(ConflictsBrought {
                count: 1,
                items: Some(vec![Conflict {
                    path: "docs/conflict".into(),
                    copy: "docs/conflict.from-Example computer".into(),
                }]),
            }),
        }),
    };
    assert_eq!(
        pairs(response("sources")).unwrap(),
        std::slice::from_ref(&expected)
    );
    // Bare, the answer is the list itself.
    assert_eq!(
        pairs(bytes(&reply("sources")["result"])).unwrap(),
        std::slice::from_ref(&expected)
    );
    // Hand-built: a destination that brought nothing answers an empty list.
    assert!(pairs(Ok(br#"{"result":[]}"#.to_vec())).unwrap().is_empty());
}

#[test]
fn project_files_a_saved_pair_keeps_unknown_apart_and_needs_its_paths() {
    // Hand-built from the recorded `sources` reply.
    let recorded = reply("sources");
    // A source engram can't tie to the fleet: null and absent read alike,
    // as unknown.
    let mut null = recorded.clone();
    null["result"][0]["from"]["machine"] = Value::Null;
    let mut absent = recorded.clone();
    absent["result"][0]["from"]
        .as_object_mut()
        .unwrap()
        .remove("machine");
    for reply in [null, absent] {
        assert_eq!(pairs(bytes(&reply)).unwrap()[0].from.machine, None);
    }
    // What the last copy did is engram's to leave out.
    let mut first = recorded.clone();
    for key in ["generation", "broughtAtMs", "lastBring"] {
        first["result"][0].as_object_mut().unwrap().remove(key);
    }
    let read = &pairs(bytes(&first)).unwrap()[0];
    assert_eq!(
        (read.generation, read.brought_at_ms, &read.last_bring),
        (None, None, &None)
    );
    // Without the source's id or either folder's path the pair names no
    // folder, and the whole read fails rather than drop it beside a pair it
    // can read.
    for (pointer, key) in [
        ("/result/0", "targetRoot"),
        ("/result/0/from", "computer"),
        ("/result/0/from", "path"),
    ] {
        let mut missing = recorded.clone();
        let mut readable = missing["result"][0].clone();
        readable["targetRoot"] = "/example/second".into();
        missing
            .pointer_mut(pointer)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(key);
        missing["result"].as_array_mut().unwrap().push(readable);
        assert_eq!(
            pairs(bytes(&missing)),
            Err(Failure::Unreadable),
            "{pointer}/{key}"
        );
    }
    assert_eq!(
        pairs(Ok(br#"{"result":{"items":[]}}"#.to_vec())),
        Err(Failure::Unreadable)
    );
}

fn recorded_changes() -> Changes {
    Changes {
        generation: 2,
        new_files: vec!["docs/new-a".into(), "docs/new-b".into()],
        new_files_count: 2,
        updated: vec!["docs/updated".into()],
        updated_count: 1,
        kept_local: vec!["docs/kept".into()],
        kept_local_count: 1,
        conflicts: vec![Conflict {
            path: "docs/conflict".into(),
            copy: "docs/conflict.from-Example computer".into(),
        }],
        conflicts_count: 1,
        removed_on_source: vec!["docs/removed".into()],
        removed_on_source_count: 1,
        skipped: Vec::new(),
        skipped_count: 0,
        unchanged_count: 2,
    }
}

#[test]
fn project_files_a_preview_decodes_every_list_and_count() {
    let preview = previewed(response("preview")).unwrap();
    assert_eq!(preview, recorded_changes());
    for list in List::ALL {
        assert!(!preview.partial(list), "{list:?}");
        assert_eq!(
            u64::try_from(preview.given(list)).unwrap(),
            preview.count(list)
        );
    }
    assert_eq!(
        previewed(bytes(&reply("preview")["result"])).unwrap(),
        preview
    );
}

#[test]
fn project_files_a_list_counting_more_than_it_gives_is_partial() {
    // Hand-built from the recorded `preview`: 150 new files, of which the
    // preview lists the first 100.
    let mut many = reply("preview");
    let names: Vec<String> = (0..100).map(|n| format!("docs/new-{n:03}")).collect();
    many["result"]["newFiles"] = json!(names);
    many["result"]["newFilesCount"] = json!(150);
    let preview = previewed(bytes(&many)).unwrap();
    assert_eq!(
        (preview.given(List::NewFiles), preview.count(List::NewFiles)),
        (100, 150)
    );
    assert!(preview.partial(List::NewFiles));
    for list in List::ALL.into_iter().filter(|list| *list != List::NewFiles) {
        assert!(!preview.partial(list), "{list:?}");
    }
}

#[test]
fn project_files_a_preview_missing_a_list_count_or_point_is_unreadable() {
    // Hand-built from the recorded `preview`.
    let recorded = reply("preview");
    let counts: Vec<String> = List::ALL
        .iter()
        .map(|list| format!("{}Count", list.key()))
        .collect();
    let mut required = vec!["generation", "unchangedCount"];
    required.extend(List::ALL.iter().map(|list| list.key()));
    required.extend(counts.iter().map(String::as_str));
    for key in required {
        let mut missing = recorded.clone();
        missing["result"].as_object_mut().unwrap().remove(key);
        assert_eq!(
            previewed(bytes(&missing)),
            Err(Failure::Unreadable),
            "{key} missing"
        );
        let mut null = recorded.clone();
        null["result"][key] = Value::Null;
        assert_eq!(
            previewed(bytes(&null)),
            Err(Failure::Unreadable),
            "{key} null"
        );
    }
    // Unchanged files are only counted.
    let mut counted = recorded.clone();
    counted["result"]
        .as_object_mut()
        .unwrap()
        .remove("unchanged");
    assert_eq!(previewed(bytes(&counted)).unwrap(), recorded_changes());
    // A conflict names both the file kept and the incoming copy.
    let mut half = recorded.clone();
    half["result"]["conflicts"][0]
        .as_object_mut()
        .unwrap()
        .remove("copy");
    assert_eq!(previewed(bytes(&half)), Err(Failure::Unreadable));
    assert_eq!(
        previewed(Ok(b"not json".to_vec())),
        Err(Failure::Unreadable)
    );
}

#[test]
fn project_files_a_copy_answers_its_own_values() {
    assert_eq!(brought(response("bring")).unwrap(), recorded_changes());
    // The same request key answers the same receipt again.
    assert_eq!(
        brought(response("bring-replay")).unwrap(),
        recorded_changes()
    );
    // Copied over the recorded `preview`, after a file was deleted here:
    // the copy keeps the deletion and says so in its own lists and counts.
    let kept = brought(response("bring-keeps-local-deletion")).unwrap();
    assert_eq!(kept.generation, 2);
    assert_eq!(kept.kept_local, ["docs/deleted-locally", "docs/kept"]);
    assert_eq!(kept.kept_local_count, 2);
    assert!(kept.new_files.is_empty());
    assert_eq!((kept.new_files_count, kept.updated_count), (0, 0));
    assert_eq!(kept.unchanged_count, 4);
    assert_eq!(kept.removed_on_source, ["docs/removed"]);
    assert_ne!(kept, previewed(response("preview")).unwrap());
}

#[test]
fn project_files_preview_pages_decode_and_end_at_a_null_next() {
    assert_eq!(
        page(response("preview-list"), List::NewFiles).unwrap(),
        PreviewPage {
            generation: 2,
            names: Names::Paths(vec!["docs/new-a".into()]),
            next: Some("docs/new-a".into()),
        }
    );
    assert_eq!(
        page(response("preview-list-next"), List::NewFiles).unwrap(),
        PreviewPage {
            generation: 2,
            names: Names::Paths(vec!["docs/new-b".into()]),
            next: None,
        }
    );
    // Hand-built from the recorded page's shape: a page of conflicts.
    let conflicts = json!({"result": {
        "generation": 2,
        "conflicts": [{"path": "docs/conflict", "copy": "docs/conflict.from-Example computer"}],
        "next": null,
    }});
    assert_eq!(
        page(bytes(&conflicts), List::Conflicts).unwrap().names,
        Names::Conflicts(vec![Conflict {
            path: "docs/conflict".into(),
            copy: "docs/conflict.from-Example computer".into(),
        }])
    );
}

#[test]
fn project_files_a_page_without_its_list_or_next_is_unreadable() {
    // Hand-built from the recorded `preview-list` page.
    let recorded = reply("preview-list");
    // Its list is `newFiles`, not the one asked for.
    assert_eq!(
        page(bytes(&recorded), List::Updated),
        Err(Failure::Unreadable)
    );
    for key in ["next", "generation", "newFiles"] {
        let mut missing = recorded.clone();
        missing["result"].as_object_mut().unwrap().remove(key);
        assert_eq!(
            page(bytes(&missing), List::NewFiles),
            Err(Failure::Unreadable),
            "{key}"
        );
    }
    for (key, value) in [("next", json!(7)), ("newFiles", Value::Null)] {
        let mut wrong = recorded.clone();
        wrong["result"][key] = value;
        assert_eq!(
            page(bytes(&wrong), List::NewFiles),
            Err(Failure::Unreadable),
            "{key}"
        );
    }
    let mut half = json!({"result": {"generation": 2, "conflicts": [{"path": "a"}], "next": null}});
    assert_eq!(
        page(bytes(&half), List::Conflicts),
        Err(Failure::Unreadable)
    );
    half["result"]["conflicts"] = json!(["a"]);
    assert_eq!(
        page(bytes(&half), List::Conflicts),
        Err(Failure::Unreadable)
    );
}

#[test]
fn project_files_every_recorded_refusal_has_its_class() {
    let cases = [
        ("project-run-busy", Refused::Busy),
        ("bring-busy", Refused::Busy),
        (
            "bring-generation-unavailable",
            Refused::GenerationUnavailable,
        ),
        ("bring-no-operator-key", Refused::NoApprovalKey),
        ("bring-operator-declined", Refused::NotConfirmed),
        ("preview-source-not-backed-up", Refused::NotBackedUp),
        (
            "preview-target-not-project-folder",
            Refused::NotProjectFolder,
        ),
        ("project-run-not-enrolled", Refused::NotEnrolled),
        ("project-run-nothing-listed", Refused::NotBackedUp),
        ("project-run-project-not-here", Refused::NotBackedUp),
    ];
    for (name, class) in cases {
        let (method, ..) = sample(name);
        let failure = match method.as_str() {
            "backup.project_run" => run(error(name)).unwrap_err(),
            "project_files.preview" => previewed(error(name)).unwrap_err(),
            "project_files.bring" => brought(error(name)).unwrap_err(),
            other => panic!("{name}: {other}"),
        };
        // An answered refusal says the request was not carried out.
        assert!(!failure.may_have_landed(), "{name}");
        let refusal = refusal(Err::<(), _>(failure));
        assert_eq!(Refused::of(&refusal), class, "{name}");
    }
}

#[test]
fn project_files_refusals_without_a_recording_have_their_class() {
    // Hand-built from the recorded `bring-no-operator-key` refusal.
    let (_, _, recorded) = sample("bring-no-operator-key");
    let mut other_reason = recorded.clone();
    other_reason["detail"]["reason"] = "not_connected".into();
    let mut no_reason = recorded.clone();
    no_reason["detail"]
        .as_object_mut()
        .unwrap()
        .remove("reason");
    let mut no_detail = recorded.clone();
    no_detail.as_object_mut().unwrap().remove("detail");
    for reply in [other_reason, no_reason, no_detail] {
        let refusal = refusal(brought(module_error(&reply)));
        assert_eq!(Refused::of(&refusal), Refused::NotConfirmed, "{reply}");
    }
    // An older engram, or a computer with none, and a code this app
    // doesn't know.
    for (code, class) in [
        ("unknown_method", Refused::Unsupported),
        ("method_not_found", Refused::Unsupported),
        ("unknown_module", Refused::Unsupported),
        ("module_removed", Refused::Unsupported),
        ("copy_interrupted", Refused::Unrecorded),
        ("request_key_reused", Refused::Unrecorded),
    ] {
        let mut reply = recorded.clone();
        reply["code"] = code.into();
        let refusal = refusal(previewed(module_error(&reply)));
        assert_eq!(Refused::of(&refusal), class, "{code}");
    }
}

#[test]
fn project_files_requests_carry_exactly_what_the_service_takes() {
    assert_eq!(
        project_run("example-project", "key-1"),
        (
            Op::BackupProjectRun,
            json!({"projectId": "example-project", "requestKey": "key-1"})
        )
    );
    assert_eq!(
        sources("example-project"),
        (
            Op::ProjectFilesSources,
            json!({"projectId": "example-project"})
        )
    );
    // Each computer's own path goes as it is, a Windows one included.
    let windows = Pair {
        from: Source {
            computer: "00000000000000000000000000000001".into(),
            path: r"C:\Users\Example\Source Folder".into(),
        },
        target_root: "/example/target".into(),
        ..pair()
    };
    let at = |pair: &Pair| {
        json!({
            "projectId": pair.project_id,
            "from": {"computer": pair.from.computer, "path": pair.from.path},
            "targetRoot": pair.target_root,
        })
    };
    for pair in [pair(), windows] {
        // The latest point: no generation at all.
        let (op, latest) = pair.preview(None);
        assert_eq!((op, &latest), (Op::ProjectFilesPreview, &at(&pair)));
        assert!(latest.get("generation").is_none());
        let mut pinned = at(&pair);
        pinned["generation"] = json!(1);
        assert_eq!(pair.preview(Some(1)), (Op::ProjectFilesPreview, pinned));

        let mut first = at(&pair);
        first["generation"] = json!(2);
        first["list"] = json!("conflicts");
        first["limit"] = json!(100);
        assert_eq!(
            pair.preview_page(2, List::Conflicts, None),
            (Op::ProjectFilesPreview, first.clone())
        );
        let mut further = first;
        further["after"] = json!("docs/conflict");
        assert_eq!(
            pair.preview_page(2, List::Conflicts, Some("docs/conflict")),
            (Op::ProjectFilesPreview, further)
        );

        let mut bring = at(&pair);
        bring["generation"] = json!(2);
        bring["requestKey"] = json!("key-2");
        assert_eq!(pair.bring(2, "key-2"), (Op::ProjectFilesBring, bring));
    }
    let keys: Vec<_> = List::ALL.iter().map(|list| list.key()).collect();
    assert_eq!(
        keys,
        [
            "newFiles",
            "updated",
            "keptLocal",
            "conflicts",
            "removedOnSource",
            "skipped"
        ]
    );
}
