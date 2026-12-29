//! The frames of engram's pinned `engram-backup-app-v5` sample set that the
//! place reads from it: whether a restore point can be deleted and why not,
//! the recipe that restores one file or folder, a deletion's preview, answer
//! and refusals, and the storage limit's answers. Every v5 frame but those
//! of turning cloud backup on names an operation the app has.

use std::{fs, path::PathBuf};

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;

const SET: &str = "engram-backup-app-v5";

fn replies_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(SET)
        .join("replies.json")
}

fn samples() -> Value {
    serde_json::from_slice(&fs::read(replies_path()).unwrap()).unwrap()
}

/// The recorded frame `name`: its frame type and reply.
fn sample(name: &str) -> (String, Value) {
    let all = samples();
    let record = &all["samples"][name];
    assert!(record.is_object(), "no v5 sample {name}");
    (
        record["frame"].as_str().unwrap().into(),
        record["reply"].clone(),
    )
}

fn response(name: &str) -> Result<Vec<u8>, CallError> {
    let (frame, reply) = sample(name);
    assert_eq!(frame, "response", "{name}");
    Ok(serde_json::to_vec(&reply).unwrap())
}

fn error(name: &str) -> Result<Vec<u8>, CallError> {
    let (frame, reply) = sample(name);
    assert_eq!(frame, "error", "{name}");
    Err(CallError::Module(subc_protocol::ErrorBody {
        code: reply["code"].as_str().unwrap().into(),
        message: reply["message"].as_str().unwrap().into(),
        detail: Some(reply["detail"].clone()),
    }))
}

fn refused<T: std::fmt::Debug>(result: Result<T, Failure>) -> Refusal {
    match result {
        Err(Failure::Refused(refusal)) => refusal,
        other => panic!("not a refusal: {other:?}"),
    }
}

fn kept(generation: u64, reason: &str) -> Kept {
    Kept {
        generation,
        reason: reason.into(),
    }
}

#[test]
fn backup_v5_samples_match_the_pinned_checksum_and_name_operations_the_app_has() {
    use sha2::{Digest as _, Sha256};
    let sums = fs::read_to_string(replies_path().with_file_name("SHA256SUMS")).unwrap();
    let (sum, file) = sums.trim().split_once("  ").unwrap();
    assert_eq!(file, "replies.json");
    let bytes = fs::read(replies_path()).unwrap();
    assert_eq!(format!("{:x}", Sha256::digest(&bytes)), sum);
    let all = samples();
    assert_eq!(all["contract"], SET);
    let ops = [
        Op::BackupOverview,
        Op::BackupOverviewWatch,
        Op::BackupUsage,
        Op::BackupList,
        Op::BackupBrowse,
        Op::BackupComputers,
        Op::BackupHistory,
        Op::BackupPause,
        Op::BackupResume,
        Op::BackupRestoreStart,
        Op::BackupRestoreStatus,
        Op::BackupRestoreCancel,
        Op::BackupExportStart,
        Op::BackupExportStatus,
        Op::BackupExportCancel,
        Op::BackupJobWatch,
        Op::BackupDeleteRestorePoints,
        Op::BackupQuotaSet,
        Op::BackupRevoke,
    ];
    for op in ops {
        assert_eq!(op.module(), "engram");
    }
    for (name, record) in all["samples"].as_object().unwrap() {
        let method = record["method"].as_str().unwrap();
        // A module's own restore into a private folder, which no app asks for.
        if method == "restore.run" {
            assert_eq!(name, "restore-private-damaged-database");
            continue;
        }
        // Turning cloud backup on (`backup.run`) is recorded for its credit
        // refusals; the app has no control that turns it on.
        if method == "backup.run" {
            assert!(name.starts_with("enable-"), "{name}");
            continue;
        }
        assert!(
            ops.iter().any(|op| op.name() == method),
            "{name}: {method} is not an operation the app has"
        );
    }
}

#[test]
fn backup_v5_restore_points_say_whether_each_can_be_deleted() {
    let read: Page<RestorePoint> = page(response("restore-points"), "restore point").unwrap();
    let only = &read.items[0];
    assert_eq!(only.deletable, Some(false));
    assert_eq!(only.deletable_reason.as_deref(), Some("newest"));
    let read: Page<RestorePoint> = page(
        response("restore-points-with-deletion-status"),
        "restore point",
    )
    .unwrap();
    let reasons: Vec<_> = read
        .items
        .iter()
        .map(|point| {
            (
                point.generation,
                point.deletable,
                point.deletable_reason.clone(),
            )
        })
        .collect();
    // A point that can go has `"deletableReason": null`: no reason, not a
    // reason this app can't read.
    assert_eq!(
        reasons,
        [
            (1, Some(true), None),
            (2, Some(false), Some("newest".into()))
        ]
    );
    let read: Page<RestorePoint> =
        page(response("restore-points-after-deletion"), "restore point").unwrap();
    assert_eq!(read.items[0].state, PointState::Removing);
    assert_eq!(read.items[0].deletable_reason.as_deref(), Some("removing"));
}

#[test]
fn backup_v5_files_and_folders_carry_the_path_that_restores_them_alone() {
    let place = Place {
        computer: "00000000000000000000000000000001".into(),
        generation: 1,
        entry: Some("configs/tree".into()),
        ..Default::default()
    };
    let first: Page<Child> = page(response("browse-children"), "file").unwrap();
    assert_eq!(first.items[0].name, "data.bin");
    let next: Page<Child> = page(response("browse-children-next"), "file").unwrap();
    assert_eq!(next.items[0].kind, ChildKind::Folder);
    for (child, path) in [
        (&first.items[0], "configs/tree/data.bin"),
        (&next.items[0], "configs/tree/notes"),
    ] {
        let restore = child
            .to_folder(&place)
            .unwrap()
            .into_restore("/home/example".into());
        assert_eq!(
            restore.start("k"),
            (
                Op::BackupRestoreStart,
                json!({
                    "device": "00000000000000000000000000000001", "generation": 1,
                    "entry": "configs/tree", "manifestId": "11111111111111111111111111111111",
                    "paths": [path], "requestKey": "k", "targetRoot": "/home/example"
                })
            )
        );
    }
    // A link comes back with its folder: engram offers it no recipe.
    let link: Child = body(
        br#"{"kind":"symlink","name":"latest","restoreOptions":[]}"#,
        "file",
    )
    .unwrap();
    assert_eq!(link.kind, ChildKind::Symlink);
    assert!(link.to_folder(&place).is_none());
}

#[test]
fn backup_v5_a_preview_names_what_goes_what_stays_and_its_digest() {
    let preview: Plan = answer(response("delete-preview"), "deletion").unwrap();
    assert_eq!(
        preview,
        Plan {
            delete: vec![Doomed {
                generation: 1,
                new_bytes: Some(12_417),
            }],
            keep: vec![kept(2, "newest")],
            remaining: Some(0),
            removes_last: false,
            frees_about_bytes: Some(12_417),
            view_digest: Some("a".repeat(64)),
            deleted: None,
        }
    );
    // The live reply may come bare as well as wrapped in `result`.
    let (_, wrapped) = sample("delete-preview");
    let bare = serde_json::to_vec(&wrapped["result"]).unwrap();
    assert_eq!(body::<Plan>(&bare, "deletion").unwrap(), preview);
    let done: Plan = answer(response("delete-committed"), "deletion").unwrap();
    assert_eq!(done.deleted, Some(true));
    assert_eq!(done.view_digest, None);
    let nothing: Plan = answer(response("delete-no-matches"), "deletion").unwrap();
    assert!(nothing.delete.is_empty());
    assert_eq!(nothing.deleted, Some(false));
    // A size engram gives as zero stays zero; one it leaves out is absent.
    assert_eq!(nothing.frees_about_bytes, Some(0));
    let sizeless: Plan = body(br#"{"delete":[{"generation":3}],"keep":[]}"#, "deletion").unwrap();
    assert_eq!(
        (
            sizeless.frees_about_bytes,
            sizeless.remaining,
            sizeless.delete[0].new_bytes
        ),
        (None, None, None)
    );
}

#[test]
fn backup_v5_the_last_point_of_a_removed_computer_can_go_and_is_said_to_be_the_last() {
    let read: Page<RestorePoint> =
        page(response("restore-points-removed-computer"), "restore point").unwrap();
    let last = &read.items[0];
    assert_eq!(
        (last.deletable, last.deletable_reason.as_deref()),
        (Some(true), None)
    );
    assert!(!last.this_computer);
    let preview: Plan = answer(response("delete-preview-removed-computer"), "deletion").unwrap();
    assert!(preview.removes_last);
    assert_eq!(preview.remaining, Some(0));
    assert_eq!(preview.delete[0].generation, last.generation);
    assert_eq!(preview.frees_about_bytes, None);
    assert!(preview.keep.is_empty());
}

#[test]
fn backup_v5_a_pause_keeps_the_running_backup_until_it_has_stopped() {
    let read = |name| -> Overview { answer(response(name), "overview").unwrap() };
    let ending = read("overview-paused-upload-ending");
    let waits = read("overview-paused-upload-waits");
    assert_eq!(ending.running, Some(Running::Uploading));
    assert_eq!(waits.running, None);
    for overview in [ending, waits] {
        assert_eq!(overview.state, State::Paused);
        assert_eq!(overview.paused, Some(Paused { until: None }));
    }
    let running = |progress: Value| {
        let reply = json!({"state": "paused", "progress": progress});
        let read: Overview = body(&serde_json::to_vec(&reply).unwrap(), "overview").unwrap();
        read.running
    };
    for progress in [
        json!({"phase": "reading"}),
        json!({"phase": "from tomorrow"}),
        json!("odd"),
    ] {
        assert_eq!(running(progress), Some(Running::Other));
    }
    assert_eq!(running(Value::Null), None);
    let runs: Page<Run> = page(response("history-upload-paused"), "run").unwrap();
    let run = &runs.items[0];
    assert_eq!(run.outcome, Outcome::Staged);
    assert_eq!(run.code.as_deref(), Some("upload_stepped_aside"));
    assert!(run.reason.is_some());
}

#[test]
fn backup_v5_a_restore_names_the_databases_that_were_damaged_in_the_backup() {
    let approvals = |path: &str, sentence: &str| Damaged {
        entry_id: Some("cingulate/approvals".into()),
        path: Some(path.into()),
        sentence: Some(format!(
            "The database of Approvals was already damaged when it was backed up. {sentence}"
        )),
        detail: Some("row 1 missing from index by_a".into()),
    };
    let mut status: Status =
        answer(response("restore-status-damaged-database"), "job status").unwrap();
    assert_eq!(status.phase, Phase::Done);
    let named = [approvals("approvals.db", "It was restored as it is.")];
    assert_eq!(status.damaged, named);
    // The result says so, too, and an answer with only that names them all the
    // same.
    status.damaged.clear();
    assert_eq!(status.damaged_databases(), named);
    status.result = None;
    assert!(status.damaged_databases().is_empty());

    // A row this app can't read still counts, and the rest of the status stays.
    let odd: Status = body(
        br#"{"phase": "done", "damaged": [7, {"path": "a.db", "detail": 1}]}"#,
        "job status",
    )
    .unwrap();
    assert_eq!(odd.damaged[0], Damaged::default());
    assert_eq!(odd.damaged[1].path.as_deref(), Some("a.db"));
    assert_eq!(odd.damaged[1].detail, None);
    let none: Status = body(br#"{"phase": "done", "damaged": null}"#, "job status").unwrap();
    assert!(none.damaged.is_empty());

    // The refusal a module gets that restores into a private folder.
    let refusal = refused(answer::<Value>(
        error("restore-private-damaged-database"),
        "restore",
    ));
    assert_eq!(refusal.code, "restored_database_damaged");
    let reply = json!({"phase": "failed", "damaged": refusal.detail.unwrap()["damaged"]});
    let read: Status = body(&serde_json::to_vec(&reply).unwrap(), "job status").unwrap();
    assert_eq!(
        read.damaged,
        [approvals("cingulate/approvals", "It was not restored.")]
    );
}

#[test]
fn backup_v5_a_refused_deletion_names_the_points_that_changed() {
    let changed = refused(answer::<Plan>(error("delete-changed"), "deletion"));
    assert_eq!(changed.code, "restore_point_changed");
    assert_eq!(changed.ranks(), [kept(2, "newest"), kept(3, "changed")]);
    for (name, code, reason) in [
        ("delete-newest", "restore_point_is_newest", "newest"),
        ("delete-in-use", "restore_point_in_use", "in_use"),
        (
            "delete-last-copy",
            "restore_point_holds_last_copy",
            "holds_last_copy",
        ),
        (
            "delete-already-removing",
            "restore_point_deleted",
            "removing",
        ),
    ] {
        let refusal = refused(answer::<Plan>(error(name), "deletion"));
        assert_eq!(refusal.code, code);
        assert_eq!(refusal.ranks()[0].reason, reason, "{name}");
    }
    let unsupported = refused(answer::<Plan>(
        error("delete-unsupported-computers"),
        "deletion",
    ));
    assert_eq!(unsupported.code, "delete_not_supported_by_all_computers");
    assert!(unsupported.ranks().is_empty());
}

#[test]
fn backup_v5_a_deletion_is_previewed_then_sent_with_the_digest_and_its_own_key() {
    let one = Deletion {
        computer: "c1".into(),
        selector: Selector::Generations(vec![4]),
    };
    assert_eq!(
        one.preview("k1"),
        (
            Op::BackupDeleteRestorePoints,
            json!({"computer": "c1", "generations": [4], "dryRun": true, "requestKey": "k1"})
        )
    );
    assert_eq!(
        one.delete("d1", "k2"),
        (
            Op::BackupDeleteRestorePoints,
            json!({"computer": "c1", "generations": [4], "dryRun": false,
                   "viewDigest": "d1", "requestKey": "k2"})
        )
    );
    let older = Deletion {
        computer: "c1".into(),
        selector: Selector::OlderThan(1_799_000_000_000),
    };
    assert_eq!(
        older.preview("k3").1,
        json!({"computer": "c1", "olderThan": 1_799_000_000_000_i64, "dryRun": true,
               "requestKey": "k3"})
    );
    let operation = older.operation("d2");
    assert_eq!(operation.kind, "backup.delete_restore_points");
    assert_eq!(operation.target, "c1/before 1799000000000");
    assert_eq!(operation.choice, "d2");
    // Another preview's digest is another operation.
    assert_ne!(one.operation("d1"), one.operation("d3"));
}

#[test]
fn backup_v5_the_storage_limit_is_set_in_bytes_and_a_limit_below_what_is_stored_is_refused() {
    assert_eq!(
        quota_set(5_000_000_000),
        (Op::BackupQuotaSet, json!({"quotaBytes": 5_000_000_000_u64}))
    );
    assert_eq!(quota_operation(5).choice, "5");
    for name in ["quota-raise", "quota-lower"] {
        let set: QuotaAnswer = answer(response(name), "limit").unwrap();
        assert!(set.quota_bytes.is_some(), "{name}");
    }
    let refusal = refused(answer::<QuotaAnswer>(error("quota-below-used"), "limit"));
    assert_eq!(refusal.code, "quota_below_used");
    assert_eq!(refusal.used_bytes(), Some(25_019));
}

#[test]
fn backup_restore_preserves_the_recipe_and_distinguishes_the_part_from_its_path() {
    let place = Place {
        computer: "example".into(),
        generation: 7,
        ..Place::default()
    };
    let child_place = place.down("m/docs");
    let offered = json!({
        "device": "example", "generation": 7, "entry": "m/docs",
        "manifestId": "example-backup", "paths": ["m/docs/index"],
        "futureOption": {"nested": [false, null, 2]},
        "requestKey": "not-the-app-key", "targetRoot": "/home/example/other"
    });
    let child: Child = serde_json::from_value(json!({
        "kind": "file", "name": "index",
        "restoreOptions": [{"kind": "to_folder", "params": offered}]
    }))
    .unwrap();
    let file = child
        .to_folder(&child_place)
        .unwrap()
        .into_restore("/home/example".into());
    let part: Entry = serde_json::from_value(json!({
        "entry": "m/docs/index", "kind": "folder",
        "restoreOptions": [{"kind": "to_folder", "params": {
            "paths": ["m/docs/index"], "entry": "m/docs/index", "manifestId": "example-backup"
        }}]
    }))
    .unwrap();
    let part = part
        .to_folder(&place)
        .unwrap()
        .into_restore("/home/example".into());
    assert_eq!(
        file.start("k"),
        (
            Op::BackupRestoreStart,
            json!({
                "device": "example", "generation": 7, "entry": "m/docs",
                "manifestId": "example-backup", "paths": ["m/docs/index"],
                "futureOption": {"nested": [false, null, 2]},
                "requestKey": "k", "targetRoot": "/home/example"
            })
        )
    );
    assert_eq!(part.start("k").1["entry"], "m/docs/index");
    assert_ne!(file.operation(), part.operation());
    assert_ne!(file.retry_identity(), part.retry_identity());

    let mut changed = child;
    changed.restore_options[0].params.as_mut().unwrap()["manifestId"] = json!("new-backup");
    let changed = changed
        .to_folder(&child_place)
        .unwrap()
        .into_restore("/home/example".into());
    assert_ne!(file.operation(), changed.operation());
    assert_ne!(file.retry_identity(), changed.retry_identity());
}

#[test]
fn backup_invalid_restore_options_do_not_offer_a_restore() {
    let point = Place {
        computer: "example".into(),
        generation: 7,
        ..Default::default()
    };
    for params in [
        json!({"paths": ["m/docs/other"]}),
        json!({"paths": ["m/docs/index", "m/docs/other"]}),
        json!({"paths": ["m/docs/index"], "device": "elsewhere"}),
        json!({"paths": ["m/docs/index"], "generation": 8}),
        json!(["m/docs/index"]),
    ] {
        let option = json!({"kind": "to_folder", "params": params});
        let part: Entry = serde_json::from_value(json!({
            "entry": "m/docs/index", "kind": "folder", "restoreOptions": [option]
        }))
        .unwrap();
        let child: Child = serde_json::from_value(json!({
            "name": "index", "kind": "file", "restoreOptions": [option]
        }))
        .unwrap();
        assert!(part.to_folder(&point).is_none(), "{params}");
        assert!(
            child.to_folder(&point.down("m").down("docs")).is_none(),
            "{params}"
        );
    }
}

#[test]
fn backup_v5_an_export_names_its_new_folder_and_checked_writes_wait_for_the_check() {
    assert_eq!(
        export_start("k", 3, None, "/home/me/Exports/mac 2027-01-15 08.00"),
        (
            Op::BackupExportStart,
            json!({"requestKey": "k", "generationSeq": 3,
                   "dir": "/home/me/Exports/mac 2027-01-15 08.00"})
        )
    );
    let operation = export_operation("c1", 3, None, "/x");
    assert_eq!(
        export_start("k", 3, Some("manifest-example"), "/home/example"),
        (
            Op::BackupExportStart,
            json!({"requestKey": "k", "generationSeq": 3,
            "manifestId": "manifest-example", "dir": "/home/example"})
        )
    );
    assert_ne!(
        operation,
        export_operation("c1", 3, Some("manifest-example"), "/x")
    );
    assert_eq!(
        (
            operation.kind,
            operation.target.as_str(),
            operation.choice.as_str()
        ),
        ("export.start", r#"["c1",3,null]"#, "/x")
    );
    // engram's check may take 290 s and engram asks callers for 300 s.
    assert!(checked_options().timeout >= std::time::Duration::from_secs(300));
}

#[test]
fn backup_v5_the_overview_says_the_recovery_key_seals_the_copy_wrapped_or_bare() {
    let overview: Overview = answer(response("overview"), "overview").unwrap();
    assert_eq!(
        overview.recovery_key,
        Some(RecoveryKey {
            set: true,
            id: Some("98eb754175c8f03265af4994858466a0".into()),
        })
    );
    assert_eq!(overview.recovery_move, None);
    assert_eq!(overview.credit, None);
    // The live reply may come bare as well as wrapped in `result`.
    let (_, wrapped) = sample("overview");
    let bare = serde_json::to_vec(&wrapped["result"]).unwrap();
    assert_eq!(body::<Overview>(&bare, "overview").unwrap(), overview);
    // The watch's events come bare and carry the same member.
    let (frame, event) = sample("overview-watch");
    assert_eq!(frame, "stream_data");
    let watched: Overview = body(&serde_json::to_vec(&event).unwrap(), "overview").unwrap();
    assert_eq!(watched.state, State::Paused);
    assert_eq!(watched.recovery_key, overview.recovery_key);
}

#[test]
fn backup_v5_an_account_still_on_the_old_code_can_move_or_waits_for_named_computers() {
    let ready: Overview = answer(response("overview-recovery-move-ready"), "overview").unwrap();
    assert_eq!(
        ready.recovery_key,
        Some(RecoveryKey {
            set: false,
            id: None
        })
    );
    assert_eq!(
        ready.recovery_move,
        Some(RecoveryMove {
            state: MoveState::Ready,
            waiting_for: Vec::new(),
        })
    );
    // engram names each computer it waits for, and sends `null` for one
    // whose name it can't read. No sample records this state.
    let waiting: Overview = body(
        br#"{"state":"up_to_date","recoveryKey":{"set":false,"id":null},
             "recoveryMove":{"state":"waiting","waitingFor":["ada-mini",null]}}"#,
        "overview",
    )
    .unwrap();
    assert_eq!(
        waiting.recovery_move.unwrap().waiting_for,
        [Some("ada-mini".into()), None]
    );
    let declined: Overview = body(
        br#"{"state":"up_to_date","recoveryMove":{"state":"declined"}}"#,
        "overview",
    )
    .unwrap();
    let declined = declined.recovery_move.unwrap();
    assert_eq!(declined.state, MoveState::Declined);
    assert!(declined.waiting_for.is_empty());
    // A computer that backs up only to itself has no move to make.
    let local: Overview = answer(response("overview-local-only"), "overview").unwrap();
    assert_eq!(local.state, State::Failing);
    assert_eq!(local.code.as_deref(), Some("publish_cloud_not_configured"));
    assert_eq!(local.recovery_key.map(|key| key.set), Some(false));
    assert_eq!(local.recovery_move, None);
    // An overview from before v5 decodes, saying nothing of either.
    let older: Overview = body(br#"{"state":"up_to_date"}"#, "overview").unwrap();
    assert_eq!((older.recovery_key, older.recovery_move), (None, None));
}

#[test]
fn backup_v5_an_account_out_of_credit_is_its_own_state_with_engrams_sentence() {
    for (name, deleted, never_funded) in [
        ("overview-out-of-credit", None, false),
        (
            "overview-deleted-for-credit",
            Some(1_897_819_200_000),
            false,
        ),
        ("overview-never-funded", None, true),
    ] {
        let overview: Overview = answer(response(name), "overview").unwrap();
        assert_eq!(overview.state, State::OutOfCredit, "{name}");
        assert_eq!(overview.code.as_deref(), Some("out_of_credit"), "{name}");
        assert!(overview.sentence.is_some(), "{name}");
        // engram projects no next backup while nothing uploads.
        assert_eq!(overview.next_backup_at, None, "{name}");
        let credit = overview.credit.unwrap();
        assert_eq!(
            (credit.mode, credit.state),
            (CreditMode::Prepaid, CreditState::OutOfCredit),
            "{name}"
        );
        assert_eq!(credit.since_ms, Some(1_895_227_200_000), "{name}");
        assert_eq!(credit.delete_after_ms, Some(1_897_819_200_000), "{name}");
        assert_eq!(credit.deleted_for_credit_at_ms, deleted, "{name}");
        assert_eq!(credit.never_funded, never_funded, "{name}");
    }
    let billed: Overview = answer(response("overview-not-billed"), "overview").unwrap();
    assert_eq!(billed.state, State::UpToDate);
    let credit = billed.credit.unwrap();
    assert_eq!(
        (credit.mode, credit.state),
        (CreditMode::NotBilled, CreditState::Ok)
    );
    // `null` dates while the account has credit: absent, not a time.
    assert_eq!((credit.since_ms, credit.delete_after_ms), (None, None));
}

#[test]
fn backup_v5_turning_cloud_backup_on_without_credit_is_refused() {
    let out = refused(answer::<Value>(error("enable-out-of-credit"), "backup"));
    assert_eq!(out.code, "credit_exhausted");
    let never = refused(answer::<Value>(error("enable-never-funded"), "backup"));
    assert_eq!(never.code, "credit_exhausted");
    assert_eq!(never.detail, Some(json!({"neverFunded": true})));
}

#[test]
fn backup_v5_the_move_asks_engram_alone_and_names_one_operation() {
    assert_eq!(recovery_move(), (Op::BackupRecoveryMove, json!({})));
    assert_eq!(Op::BackupRecoveryMove.module(), "engram");
    let operation = recovery_move_operation();
    assert_eq!(operation.kind, "engram.recovery_move");
    assert_eq!(operation, recovery_move_operation());
    let moved: Moved = body(br#"{"result":{"moved":true}}"#, "move").unwrap();
    assert!(moved.moved);
}

/// A computer was removed, but the backup keys haven't changed since: the
/// list has a row for it only while a person has to finish that.
#[test]
fn backup_an_unfinished_removal_has_a_row_and_an_operation() {
    let rows = page::<Computer>(response("computers-key-change-needs-person"), "computer")
        .unwrap()
        .items;
    let owed: Vec<_> = rows.iter().filter(|row| row.key_change_owed).collect();
    let [removed] = owed[..] else {
        panic!("one row is owed a key change");
    };
    assert!(removed.removed && !removed.this_computer);
    assert_eq!((&removed.name, removed.state), (&None, None));
    let id = removed.computer.as_str();
    assert_eq!(
        finish_removal(id),
        (Op::BackupRevoke, json!({"devicePseudonym": id}))
    );
    let operation = finish_removal_operation(id);
    assert_eq!(
        (operation.kind, operation.target.as_str()),
        ("engram.revoke", id)
    );
    for name in [
        "overview-key-change-owed",
        "overview-key-change-needs-person",
    ] {
        let overview: Overview = answer(response(name), "overview").unwrap();
        assert_eq!(overview.state, State::Failing, "{name}");
        assert_eq!(overview.code.as_deref(), Some("key_change_owed"), "{name}");
    }
}

fn sent(reply: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(reply).unwrap())
}

/// A computer that was removed is listed for as long as a backup of it exists,
/// to an app that asks for it, and has neither a state nor an added date.
#[test]
fn backup_a_removed_computer_is_asked_for_and_read_with_what_it_left() {
    let recorded = &samples()["samples"]["computers-removed-computer"];
    let (op, params) = computers();
    assert_eq!(recorded["method"], op.name());
    assert_eq!(recorded["request"], params);
    let reply = sample("computers-removed-computer").1;
    let rows = page::<Computer>(sent(&reply), "computer").unwrap().items;
    let [here, removed] = &rows[..] else {
        panic!("two computers are recorded")
    };
    assert!(here.this_computer && !here.only_points_left());
    assert!(removed.only_points_left() && !removed.this_computer);
    assert_eq!(removed.name.as_deref(), Some("Example peer"));
    assert_eq!(removed.restore_points, Some(1));
    assert_eq!((removed.state, removed.added_at), (None, None));
    assert_eq!(removed.machine, None);
    // One that a person still has to finish removing is another case.
    let owed = page::<Computer>(response("computers-key-change-needs-person"), "computer");
    assert!(
        owed.unwrap()
            .items
            .iter()
            .all(|row| !row.only_points_left())
    );

    let points = page::<RestorePoint>(response("restore-points-removed-computer"), "restore point");
    let points = points.unwrap().items;
    assert_eq!(points.len(), 1);
    assert_eq!(points[0].deletable, Some(true));
    assert!(points[0].manifest_id.is_some());
    let preview = response("delete-preview-removed-computer");
    let preview: Plan = answer(preview, "deletion").unwrap();
    assert!(preview.removes_last);
    assert_eq!(preview.delete[0].generation, points[0].generation);
}

/// A step that needs every computer of the account finds none that was
/// removed among them, not even one it couldn't read.
#[test]
fn backup_roster_leaves_out_computers_that_were_removed() {
    let mut reply = sample("computers-removed-computer").1;
    let whole = page::<Computer>(sent(&reply), "computer").unwrap().items;
    let members = Ok(Roster::Complete(whole[..1].to_vec()));
    assert_eq!(roster(sent(&reply)), members);
    reply["result"]["items"][1]["computer"] = json!(7);
    assert_eq!(roster(sent(&reply)), members);
    // Nor the old entry of a computer that has a new one.
    let replaced = sample("computers-own-old-entry").1;
    let own = page::<Computer>(sent(&replaced), "computer").unwrap().items;
    assert_eq!(
        roster(sent(&replaced)),
        Ok(Roster::Complete(own[..1].to_vec()))
    );
    let rows = page::<Computer>(sent(&replaced), "computer").unwrap().items;
    assert!(rows[1].only_points_left() && !rows[1].removed);
    // One whose removal isn't finished stays, as it did.
    let Ok(Roster::Complete(rows)) = roster(response("computers-key-change-needs-person")) else {
        panic!("the recorded list has no further page")
    };
    assert_eq!(rows.iter().filter(|row| row.key_change_owed).count(), 1);
}

#[test]
fn backup_recorded_computer_removal_reads_and_uses_its_request() {
    let record = &samples()["samples"]["computer-removal"];
    let finished: removal::Finished = answer(response("computer-removal"), "removal").unwrap();
    assert!(finished.revoked);
    let (op, request) =
        removal::finish_removal(record["request"]["devicePseudonym"].as_str().unwrap());
    assert_eq!(op, Op::BackupRevoke);
    assert_eq!(request, record["request"]);
}
