//! Every frame of engram's pinned `engram-backup-app-v1` sample set, decoded
//! as the place reads it, and the `backup.computers` frames of the pinned
//! `engram-backup-app-v5` set, which names each computer.

use std::{collections::BTreeSet, fs, path::PathBuf};

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;

const SET: &str = "engram-backup-app-v1";
/// The newer set, read only for `backup.computers`: since v3 it names each computer.
const COMPUTERS_SET: &str = "engram-backup-app-v5";

fn set_path(set: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(set)
        .join("replies.json")
}

fn replies_path() -> PathBuf {
    set_path(SET)
}

fn samples() -> Value {
    serde_json::from_slice(&fs::read(replies_path()).unwrap()).unwrap()
}

/// The recorded frame `name`: its method, frame type and reply.
fn sample(name: &str) -> (String, String, Value) {
    sample_of(SET, name)
}

fn sample_of(set: &str, name: &str) -> (String, String, Value) {
    let all: Value = serde_json::from_slice(&fs::read(set_path(set)).unwrap()).unwrap();
    let record = &all["samples"][name];
    assert!(record.is_object(), "no sample {name}");
    (
        record["method"].as_str().unwrap().into(),
        record["frame"].as_str().unwrap().into(),
        record["reply"].clone(),
    )
}

/// A recorded response as the transport hands it over.
fn response(name: &str) -> Result<Vec<u8>, CallError> {
    response_of(SET, name)
}

fn response_of(set: &str, name: &str) -> Result<Vec<u8>, CallError> {
    let (_, frame, reply) = sample_of(set, name);
    assert_eq!(frame, "response", "{name}");
    Ok(serde_json::to_vec(&reply).unwrap())
}

/// The newer set's recorded `backup.computers` response `name`.
fn computers_response(name: &str) -> Result<Vec<u8>, CallError> {
    response_of(COMPUTERS_SET, name)
}

/// A recorded error frame as the transport hands it over: a module refusal.
fn error(name: &str) -> Result<Vec<u8>, CallError> {
    let (_, frame, reply) = sample(name);
    assert_eq!(frame, "error", "{name}");
    Err(CallError::Module(subc_protocol::ErrorBody {
        code: reply["code"].as_str().unwrap().into(),
        message: reply["message"].as_str().unwrap().into(),
        detail: Some(reply["detail"].clone()),
    }))
}

/// A recorded watch event's bytes.
fn event(name: &str) -> Vec<u8> {
    let (_, frame, reply) = sample(name);
    assert_eq!(frame, "stream_data", "{name}");
    serde_json::to_vec(&reply).unwrap()
}

fn refused<T: std::fmt::Debug>(result: Result<T, Failure>) -> Refusal {
    match result {
        Err(Failure::Refused(refusal)) => refusal,
        other => panic!("not a refusal: {other:?}"),
    }
}

#[test]
fn backup_samples_match_the_pinned_checksum() {
    use sha2::{Digest as _, Sha256};
    let sums = fs::read_to_string(replies_path().with_file_name("SHA256SUMS")).unwrap();
    let (sum, file) = sums.trim().split_once("  ").unwrap();
    assert_eq!(file, "replies.json");
    let bytes = fs::read(replies_path()).unwrap();
    assert_eq!(format!("{:x}", Sha256::digest(&bytes)), sum);
    assert_eq!(samples()["contract"], SET);
}

/// Every recorded frame is decoded by a test below, and each names an
/// operation the app has.
#[test]
fn backup_every_sample_is_decoded_and_names_an_operation_the_app_has() {
    let decoded: BTreeSet<&str> = [
        "browse-children",
        "browse-children-next",
        "browse-entries",
        "browse-missing-path",
        "computers",
        "export-cancel",
        "export-start",
        "export-start-for-cancel",
        "export-start-with-missing-copy",
        "export-status",
        "export-status-cancelled",
        "export-status-failed",
        "history",
        "history-invalid-cursor",
        "job-watch-end",
        "job-watch-terminal",
        "job-watch-unknown",
        "overview",
        "overview-watch",
        "pause",
        "pause-key-reused",
        "restore-busy",
        "restore-cancel-after-finish",
        "restore-points",
        "restore-start",
        "restore-status",
        "resume",
        "usage",
    ]
    .into();
    let all = samples();
    let recorded: BTreeSet<&str> = all["samples"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(recorded, decoded);
    assert_eq!(recorded.len(), 28);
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
    ];
    for op in ops {
        assert_eq!(op.module(), "engram");
    }
    for name in recorded {
        let (method, ..) = sample(name);
        assert!(
            ops.iter().any(|op| op.name() == method),
            "{name}: {method} is not an operation the app has"
        );
    }
}

#[test]
fn backup_overview_keeps_absent_members_apart_from_known_ones() {
    let overview: Overview = answer(response("overview"), "overview").unwrap();
    assert_eq!(
        overview,
        Overview {
            state: State::UpToDate,
            code: None,
            sentence: None,
            last_saved_at: None,
            paused: None,
            running: None,
            last_backup_at: Some(1_800_000_000_000),
            next_backup_at: Some(1_800_086_400_000),
            used_bytes: Some(12_615),
            limit_bytes: Some(1_000_000_000),
            full_by: None,
            // v1 carried the old `recoveryCode`, which the app no longer
            // reads; the members that replaced it came later.
            recovery_key: None,
            recovery_move: None,
            credit: None,
            setup: None,
        }
    );
}

#[test]
fn backup_overview_and_watch_keep_changes_to_when_a_folder_was_saved() {
    let all: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/engram-folder-did-not-fit-1230-pretag/replies.json"
    ))
    .unwrap();
    let first = &all["overview-project-folder-did-not-fit"]["reply"];
    let last = &all["overview-project-folder-never-saved"]["reply"];
    let before: Overview = answer(Ok(first.to_string().into_bytes()), "overview").unwrap();
    let removed: Overview = body(last["result"].to_string().as_bytes(), "watch").unwrap();
    assert_eq!(before.last_saved_at, Some(1_799_913_600_000));
    assert_eq!(removed.last_saved_at, None);
    assert_eq!(before.sentence, removed.sentence);
    assert_ne!(before, removed);
}

#[test]
fn backup_module_copy_sends_all_exact_paths_without_an_entry() {
    let place = Place {
        computer: "cedar".into(),
        generation: 42,
        manifest_id: Some("manifest-42".into()),
        ..Place::default()
    };
    let paths = ["occipital/folder/a", "occipital/数据库"];
    let copy = Restore::module_copy(&place, "occipital", paths, "/chosen/out".into()).unwrap();
    assert_eq!(
        copy.start("key"),
        (
            Op::BackupRestoreStart,
            json!({
                "device": "cedar", "generation": 42, "manifestId": "manifest-42", "paths": paths,
                "targetRoot": "/chosen/out", "requestKey": "key"
            })
        )
    );
    let other = Restore::module_copy(&place, "occipital", paths, "/chosen/other".into()).unwrap();
    assert_ne!(copy.operation(), other.operation());
    assert_ne!(copy.retry_identity(), other.retry_identity());
    assert!(
        Restore::module_copy(
            &place.down("occipital"),
            "occipital",
            paths,
            "/chosen/out".into()
        )
        .is_none()
    );
}

#[test]
fn backup_usage_decodes_the_account_maximum_from_its_recorded_reply() {
    let all: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/engram-account-limit-1230-pretag/samples.json"
    ))
    .unwrap();
    let bytes = all["/samples/usage"]["reply"].to_string().into_bytes();
    let usage: Usage = answer(Ok(bytes), "usage").unwrap();
    assert_eq!(usage.max_quota_bytes, Some(100_000_000_000));
    assert_eq!(usage.limit_bytes, Some(1_000_000_000));
    let earlier: Usage = answer(response("usage"), "usage").unwrap();
    assert_eq!(earlier.max_quota_bytes, None);
}

#[test]
fn backup_overview_watch_event_is_bare_and_its_health_code_is_not_a_refusal() {
    let overview: Overview = body(&event("overview-watch"), "overview").unwrap();
    assert_eq!(overview.state, State::Paused);
    assert_eq!(overview.code.as_deref(), Some("paused"));
    assert_eq!(
        overview.sentence.as_deref(),
        Some("Backups are paused until you resume them.")
    );
    assert_eq!(overview.paused, Some(Paused { until: None }));
    // Paused, engram projects no next backup: absent, not a time.
    assert_eq!(overview.next_backup_at, None);
    assert_eq!(overview.last_backup_at, Some(1_800_000_000_000));
}

#[test]
fn backup_replies_decode_wrapped_or_bare() {
    let (_, _, reply) = sample("overview");
    let bare = serde_json::to_vec(&reply["result"]).unwrap();
    let wrapped: Overview = answer(response("overview"), "overview").unwrap();
    assert_eq!(body::<Overview>(&bare, "overview").unwrap(), wrapped);
    // A watch event wrapped as a reply is read the same.
    let (_, _, event) = sample("overview-watch");
    let wrapped = serde_json::to_vec(&json!({ "result": event })).unwrap();
    assert_eq!(
        body::<Overview>(&wrapped, "overview").unwrap().state,
        State::Paused
    );
    // A job's status has a `result` of its own beside its phase, which is
    // not an envelope.
    let (_, _, status) = sample("restore-status");
    let bare = serde_json::to_vec(&status["result"]).unwrap();
    let status = frame(&bare).unwrap();
    assert_eq!(status.phase, Phase::Done);
    assert_eq!(status.files_restored(), Some(2));
}

#[test]
fn backup_an_unknown_state_is_read_and_left_to_engrams_sentence() {
    let overview: Overview = body(
        br#"{"state":"migrating","sentence":"Moving your backups."}"#,
        "overview",
    )
    .unwrap();
    assert_eq!(overview.state, State::Unknown);
    assert_eq!(overview.sentence.as_deref(), Some("Moving your backups."));
}

#[test]
fn backup_usage_keeps_a_zero_part_apart_from_a_missing_forecast() {
    let usage: Usage = answer(response("usage"), "usage").unwrap();
    assert_eq!(usage.used_bytes, Some(12_615));
    assert_eq!(usage.limit_bytes, Some(1_000_000_000));
    assert_eq!(usage.live_bytes, Some(12_417));
    assert_eq!(usage.deleting_bytes, Some(0));
    assert_eq!(usage.claimed_bytes, Some(0));
    assert_eq!(usage.abandoned_kept_bytes, Some(0));
    assert_eq!(usage.recovery_copy_bytes, Some(198));
    assert_eq!(usage.forecast, None);
    assert_eq!(
        usage.forecast_unavailable.as_deref(),
        Some("too_few_samples")
    );
    // An unreadable keystore answers an empty object: everything unknown.
    let empty: Usage = body(br#"{"result":{}}"#, "usage").unwrap();
    assert_eq!(empty.used_bytes, None);
    assert_eq!(empty.live_bytes, None);
}

#[test]
fn backup_restore_points_decode_row_by_row() {
    let read: Page<RestorePoint> = page(response("restore-points"), "restore point").unwrap();
    assert_eq!(read.next, None);
    assert_eq!(
        read.items,
        vec![RestorePoint {
            computer: "00000000000000000000000000000001".into(),
            this_computer: true,
            generation: 1,
            manifest_id: None,
            captured_at: 1_800_000_000_000,
            state: PointState::Kept,
            restorable_until: None,
            objects: Some(3),
            new_bytes: Some(12_417),
            entries: Some(1),
            kind: Some(PointKind::Manual),
            // v1's engram could not yet tell whether a point can go.
            deletable: Some(false),
            deletable_reason: Some("not_available".into()),
        }]
    );
    // A row this app can't read is left out, and the rest show.
    let (_, _, mut reply) = sample("restore-points");
    let mut good = reply["result"]["items"][0].clone();
    good["manifestId"] = json!("manifest-example");
    reply["result"]["items"] = json!([{"computer": 7}, good]);
    let read: Page<RestorePoint> =
        page(Ok(serde_json::to_vec(&reply).unwrap()), "restore point").unwrap();
    assert_eq!(read.items.len(), 1);
    assert_eq!(read.items[0].generation, 1);
    assert_eq!(
        read.items[0].manifest_id.as_deref(),
        Some("manifest-example")
    );
    // A list engram answered empty is an empty list, not a failure.
    let read: Page<RestorePoint> =
        page(Ok(br#"{"result":{"items":[]}}"#.to_vec()), "restore point").unwrap();
    assert!(read.items.is_empty());
}

#[test]
fn backup_a_point_past_its_kept_days_says_until_when() {
    let point: RestorePoint = body(
        br#"{"computer":"c","thisComputer":false,"generation":4,"capturedAt":1,
            "state":"restorable_until","restorableUntil":99}"#,
        "restore point",
    )
    .unwrap();
    assert_eq!(point.state, PointState::RestorableUntil);
    assert_eq!(point.restorable_until, Some(99));
    // Another computer's point leaves out what only local data knows.
    assert_eq!(
        (point.entries, point.kind, point.new_bytes),
        (None, None, None)
    );
}

#[test]
fn backup_browse_entries_carry_their_to_folder_recipe() {
    let read: Page<Entry> = page(response("browse-entries"), "part").unwrap();
    assert_eq!(read.next, None);
    let entry = &read.items[0];
    assert_eq!(entry.entry, "configs/tree");
    assert_eq!(entry.kind, EntryKind::Folder);
    assert_eq!(entry.size, Some(96_014));
    assert_eq!(entry.items, Some(2));
    let points: Page<RestorePoint> = page(response("restore-points"), "point").unwrap();
    let place = Place::of(&points.items[0]);
    let restore = entry
        .to_folder(&place)
        .unwrap()
        .into_restore("/home/example".into());
    let (op, params) = restore.start("k");
    assert_eq!(
        params.to_string(),
        r#"{"requestKey":"k","device":"00000000000000000000000000000001","generation":1,"paths":["configs/tree"],"targetRoot":"/home/example"}"#
    );
    assert_eq!(op, Op::BackupRestoreStart);
}

#[test]
fn backup_browse_children_page_with_a_cursor() {
    let first: Page<Child> = page(response("browse-children"), "file").unwrap();
    assert_eq!(
        first.items,
        vec![Child {
            name: "data.bin".into(),
            kind: ChildKind::File,
            size: Some(96_000),
            // v1's engram restored only whole parts.
            restore_options: Vec::new(),
        }]
    );
    assert_eq!(first.next.as_deref(), Some("<opaque-cursor>"));
    let next: Page<Child> = page(response("browse-children-next"), "file").unwrap();
    assert_eq!(next.items[0].name, "notes.txt");
    assert_eq!(next.items[0].size, Some(14));
    assert_eq!(next.next, None);
    // A child folder has no size: absent, not zero.
    let folder: Child = body(br#"{"kind":"folder","name":"2026"}"#, "file").unwrap();
    assert_eq!(folder.size, None);
}

#[test]
fn backup_browse_missing_path_is_a_refusal() {
    let refusal = refused(page::<Child>(error("browse-missing-path"), "file"));
    assert_eq!(refusal.code, "browse_path_not_found");
    assert_eq!(refusal.message, "No backup directory matches this path.");
}

#[test]
fn backup_browse_requests_name_the_point_the_part_and_the_path() {
    let place = Place {
        computer: "c1".into(),
        generation: 3,
        manifest_id: Some("manifest-example".into()),
        entry: None,
        path: Vec::new(),
    };
    assert_eq!(
        browse(&place, None),
        (
            Op::BackupBrowse,
            json!({"computer": "c1", "generation": 3, "limit": PAGE})
        )
    );
    let inside = place.down("configs/tree").down("2026");
    assert_eq!(
        browse(&inside, Some("next")),
        (
            Op::BackupBrowse,
            json!({"computer": "c1", "generation": 3, "entry": "configs/tree",
                   "path": "2026", "cursor": "next", "limit": PAGE})
        )
    );
    assert_eq!(inside.up().unwrap(), place.down("configs/tree"));
    assert_eq!(inside.up().unwrap().up().unwrap(), place);
    assert_eq!(place.up(), None);
}

#[test]
fn backup_computers_decode() {
    let read: Page<Computer> = page(computers_response("computers"), "computer").unwrap();
    assert_eq!(
        read.items,
        vec![Computer {
            computer: "00000000000000000000000000000001".into(),
            this_computer: true,
            added_at: Some(1_799_999_940_000),
            name: Some("Example computer".into()),
            last_backup_at: Some(1_800_000_000_000),
            last_generation: Some(1),
            restore_points: Some(1),
            state: Some(ComputerState::UpToDate),
            // Recorded as null: engram can't tie the computer to the fleet.
            machine: None,
            leaves_with_account: None,
            fingerprint: None,
            removed: false,
            key_change_owed: false,
            replaced_by: None,
        }]
    );
}

#[test]
fn backup_computers_decode_account_removal_members() {
    // The pinned v5 reply predates these two members; add the members that
    // engram 0.1.6 sends to its existing computer row.
    let (_, _, mut reply) = sample_of(COMPUTERS_SET, "computers");
    let row = &mut reply["result"]["items"][0];
    row["leavesWithAccount"] = json!(true);
    row["fingerprint"] = json!("0123456789abcdef0123456789abcdef");
    for wrapped in [true, false] {
        let body = if wrapped {
            reply.clone()
        } else {
            reply["result"].clone()
        };
        let read: Page<Computer> =
            page(Ok(serde_json::to_vec(&body).unwrap()), "computer").unwrap();
        assert_eq!(read.items[0].leaves_with_account, Some(true));
        assert_eq!(
            read.items[0].fingerprint.as_deref(),
            Some("0123456789abcdef0123456789abcdef")
        );
    }
    for invalid in [
        "abc",
        "0123456789abcdef0123456789abcdeg",
        "0123456789abcdef0123456789abcdef0",
    ] {
        reply["result"]["items"][0]["fingerprint"] = json!(invalid);
        let read: Page<Computer> =
            page(Ok(serde_json::to_vec(&reply).unwrap()), "computer").unwrap();
        assert_eq!(read.items[0].fingerprint, None);
    }
}

#[test]
fn backup_computers_preserve_both_rows_with_a_machine_or_null() {
    let set = "engram-project-files-v1";
    let (method, _, reply) = sample_of(set, "computers");
    assert_eq!(method, "backup.computers");
    let items = &reply["result"]["items"];
    assert_eq!(items[0]["machine"], "0123456789abcdef0123456789abcdef");
    assert_eq!(items[1].get("machine"), Some(&Value::Null));
    let read: Page<Computer> = page(response_of(set, "computers"), "computer").unwrap();
    let [here, peer] = &read.items[..] else {
        panic!("expected two backup rows")
    };
    assert_eq!(read.next, None);
    assert!(here.this_computer && !peer.this_computer);
    assert_eq!(here.computer, "00000000000000000000000000000001");
    assert_eq!(peer.computer, "00000000000000000000000000000002");
    assert_eq!(here.name.as_deref(), Some("Example computer"));
    assert_eq!(peer.name.as_deref(), Some("Example peer"));
    assert_eq!(
        (here.last_generation, peer.last_generation),
        (Some(2), None)
    );
    assert_eq!(
        (here.restore_points, peer.restore_points),
        (Some(2), Some(0))
    );
    assert_eq!(here.state, Some(ComputerState::UpToDate));
    assert_eq!(peer.state, Some(ComputerState::Behind));
    // A known fleet computer is named; null is read as unknown, as absent is.
    assert_eq!(
        here.machine.as_deref(),
        Some("0123456789abcdef0123456789abcdef")
    );
    assert_eq!(peer.machine, None);
}

#[test]
fn backup_computers_with_names_decode() {
    let read: Page<Computer> =
        page(computers_response("computers-with-names"), "computer").unwrap();
    assert_eq!(read.next, None);
    assert_eq!(
        read.items,
        vec![
            Computer {
                computer: "00000000000000000000000000000001".into(),
                this_computer: true,
                added_at: Some(1_799_999_940_000),
                name: Some("Example computer".into()),
                last_backup_at: Some(1_800_000_000_000),
                last_generation: Some(2),
                restore_points: Some(2),
                state: Some(ComputerState::UpToDate),
                machine: None,
                leaves_with_account: None,
                fingerprint: None,
                removed: false,
                key_change_owed: false,
                replaced_by: None,
            },
            Computer {
                computer: "22222222222222222222222222222222".into(),
                this_computer: false,
                added_at: Some(1_799_999_940_000),
                name: Some("Example peer".into()),
                last_backup_at: None,
                last_generation: None,
                restore_points: Some(0),
                state: Some(ComputerState::Behind),
                machine: Some("0123456789abcdef0123456789abcdef".into()),
                leaves_with_account: None,
                fingerprint: None,
                removed: false,
                key_change_owed: false,
                replaced_by: None,
            },
        ]
    );
    // A row without a name still decodes: the name is unknown, and the row
    // shows the added-date fallback instead of dropping out.
    let (_, _, mut reply) = sample_of(COMPUTERS_SET, "computers-with-names");
    reply["result"]["items"][0]
        .as_object_mut()
        .unwrap()
        .remove("name");
    let read: Page<Computer> = page(Ok(serde_json::to_vec(&reply).unwrap()), "computer").unwrap();
    assert_eq!(read.items.len(), 2);
    assert_eq!(read.items[0].name, None);
    assert_eq!(read.items[1].name.as_deref(), Some("Example peer"));
}

#[test]
fn backup_computers_samples_match_the_pinned_checksum() {
    use sha2::{Digest as _, Sha256};
    let path = set_path(COMPUTERS_SET);
    let sums = fs::read_to_string(path.with_file_name("SHA256SUMS")).unwrap();
    let (sum, file) = sums.trim().split_once("  ").unwrap();
    assert_eq!(file, "replies.json");
    let bytes = fs::read(&path).unwrap();
    assert_eq!(format!("{:x}", Sha256::digest(&bytes)), sum);
    let contract: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(contract["contract"], COMPUTERS_SET);
}

#[test]
fn backup_history_decodes_and_an_invalid_cursor_is_refused() {
    let read: Page<Run> = page(response("history"), "run").unwrap();
    assert_eq!(
        read.items,
        vec![Run {
            started_at: 1_800_000_000_000,
            ended_at: Some(1_800_000_001_000),
            trigger: Trigger::Manual,
            outcome: Outcome::Published,
            bytes_uploaded: Some(12_417),
            objects_uploaded: Some(3),
            generation: Some(1),
            code: None,
            reason: None,
        }]
    );
    let refusal = refused(page::<Run>(error("history-invalid-cursor"), "run"));
    assert_eq!(refusal.code, "invalid_cursor");
}

#[test]
fn backup_pause_and_resume_decode_and_a_reused_key_is_refused() {
    let paused: PauseAnswer = answer(response("pause"), "pause").unwrap();
    assert_eq!(paused.paused, Paused { until: None });
    let _: ResumeAnswer = answer(response("resume"), "resume").unwrap();
    let refusal = refused(answer::<PauseAnswer>(error("pause-key-reused"), "pause"));
    assert_eq!(refusal.code, "request_key_reused");
    assert_eq!(
        refusal.detail_message(),
        Some("requestKey was already used with different parameters")
    );
}

#[test]
fn backup_starts_answer_a_job_id_and_busy_names_the_job_holding_the_slot() {
    for name in [
        "restore-start",
        "export-start",
        "export-start-for-cancel",
        "export-start-with-missing-copy",
    ] {
        let started: Started = answer(response(name), "start").unwrap();
        assert_eq!(started.job_id.len(), 32, "{name}");
    }
    let refusal = refused(answer::<Started>(error("restore-busy"), "start"));
    assert_eq!(refusal.code, "busy");
    assert_eq!(refusal.job_id(), Some("00000000000000000000000000000005"));
    assert_eq!(refusal.busy_kind(), JobKind::Restore);
    let mut export = refusal.clone();
    export.detail = Some(json!({"message": "another engram run is already active: export"}));
    assert_eq!(export.busy_kind(), JobKind::Export);
}

#[test]
fn backup_job_statuses_decode_with_their_endings() {
    let done = answer::<Status>(response("restore-status"), "status").unwrap();
    assert_eq!(done.phase, Phase::Done);
    assert!(done.phase.ended());
    assert_eq!(
        (done.bytes_done, done.bytes_total),
        (Some(12_417), Some(12_417))
    );
    assert_eq!(done.files_restored(), Some(2));
    assert!(!done.recovered);
    // A cancel after the job finished answers its status unchanged.
    let after = answer::<Status>(response("restore-cancel-after-finish"), "status").unwrap();
    assert_eq!(after, done);

    let exported = answer::<Status>(response("export-status"), "status").unwrap();
    assert_eq!(exported.phase, Phase::Done);
    assert_eq!(exported.objects_exported(), Some(3));

    let cancelled = answer::<Status>(response("export-status-cancelled"), "status").unwrap();
    assert_eq!(cancelled.phase, Phase::Cancelled);
    assert_eq!(
        cancelled.message(),
        Some("Export cancelled; no export was left behind.")
    );
    // Before planning, no totals are known: absent, not zero.
    assert_eq!(cancelled.bytes_total, None);
    assert_eq!(cancelled.bytes_done, Some(0));

    let failed = answer::<Status>(response("export-status-failed"), "status").unwrap();
    assert_eq!(failed.phase, Phase::Failed);
    let refusal = failed.refusal.unwrap();
    assert_eq!(refusal.code, "export_failed");
    assert!(refusal.message().unwrap().contains("recovery wrapper"));

    let early = answer::<Status>(response("export-cancel"), "status").unwrap();
    assert_eq!(early.phase, Phase::Planning);
    assert!(!early.phase.ended());
}

#[test]
fn backup_job_watch_events_are_bare_and_an_unknown_job_is_refused() {
    let terminal = frame(&event("job-watch-terminal")).unwrap();
    assert_eq!(terminal.phase, Phase::Cancelled);
    assert!(terminal.phase.ended());
    let (_, end, reply) = sample("job-watch-end");
    assert_eq!(end, "stream_end");
    assert_eq!(reply, json!({}));
    let refusal = refused(answer::<Status>(error("job-watch-unknown"), "status"));
    assert_eq!(refusal.code, "unknown_job");
}

#[test]
fn backup_writes_carry_their_request_key_and_name_their_operation() {
    assert_eq!(pause("k1"), (Op::BackupPause, json!({"requestKey": "k1"})));
    assert_eq!(
        resume("k2"),
        (Op::BackupResume, json!({"requestKey": "k2"}))
    );
    let place = Place {
        computer: "c1".into(),
        generation: 2,
        ..Default::default()
    };
    let entry: Entry = serde_json::from_value(json!({
        "entry": "configs/tree", "kind": "folder",
        "restoreOptions": [{"kind": "to_folder", "params": {"paths": ["configs/tree"]}}]
    }))
    .unwrap();
    let restore = entry
        .to_folder(&place)
        .unwrap()
        .into_restore("/home/example/Restored/tree".into());
    assert_eq!(
        restore.start("k3"),
        (
            Op::BackupRestoreStart,
            json!({"requestKey": "k3", "device": "c1", "generation": 2,
                   "paths": ["configs/tree"],
                   "targetRoot": "/home/example/Restored/tree"})
        )
    );
    assert_eq!(restore.operation().kind, "restore.start");
    assert_eq!(restore.operation().choice, restore.target);
    assert_eq!(
        JobKind::Export.cancel("j", "k4"),
        (
            Op::BackupExportCancel,
            json!({"jobId": "j", "requestKey": "k4"})
        )
    );
    assert_eq!(
        JobKind::Restore.status("j"),
        (Op::BackupRestoreStatus, json!({"jobId": "j"}))
    );
    assert_eq!(job_watch("j"), (Op::BackupJobWatch, json!({"jobId": "j"})));
    assert_eq!(history(None), (Op::BackupHistory, json!({"limit": PAGE})));
    assert_eq!(
        list(Some("c")),
        (Op::BackupList, json!({"limit": PAGE, "cursor": "c"}))
    );
}

#[test]
fn backup_a_lost_answer_may_have_landed_and_a_refusal_did_not() {
    let lost = failure_of(CallError::OutcomeUnknown(Box::new(std::io::Error::other(
        "lost",
    ))));
    assert!(lost.may_have_landed());
    let refusal = refused(answer::<Started>(error("restore-busy"), "start"));
    assert!(!Failure::Refused(refusal).may_have_landed());
}

/// The project-files set, whose `backup.computers` reply names each
/// computer's fleet machine, or null where engram doesn't know it.
const PROJECT_FILES_SET: &str = "engram-project-files-v1";

fn bytes(value: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(value).unwrap())
}

#[test]
fn backup_roster_of_a_reply_with_no_further_page_is_complete() {
    // The recorded `computers` frame of the project-files set.
    let (_, _, reply) = sample_of(PROJECT_FILES_SET, "computers");
    let Roster::Complete(rows) = roster(response_of(PROJECT_FILES_SET, "computers")).unwrap()
    else {
        panic!("the recorded list has no further page")
    };
    let shown: Page<Computer> =
        page(response_of(PROJECT_FILES_SET, "computers"), "computer").unwrap();
    assert_eq!(rows, shown.items);
    assert_eq!(rows.len(), 2);
    // Bare, as a module that drops the envelope sends it.
    assert_eq!(
        roster(bytes(&reply["result"])).unwrap(),
        Roster::Complete(rows.clone())
    );
    // Hand-built from the recording: a null cursor names no further page.
    for key in ["next", "nextCursor"] {
        let mut ended = reply.clone();
        ended["result"][key] = Value::Null;
        assert_eq!(
            roster(bytes(&ended)).unwrap(),
            Roster::Complete(rows.clone()),
            "{key}"
        );
    }
    // The older v5 sample set's recorded reply reads whole, with its null
    // machine as unknown.
    let Roster::Complete(older) = roster(computers_response("computers-with-names")).unwrap()
    else {
        panic!("the v5 list has no further page")
    };
    let machines: Vec<_> = older.iter().map(|row| row.machine.as_deref()).collect();
    assert_eq!(machines, [None, Some("0123456789abcdef0123456789abcdef")]);
    // Hand-built from it: a reply from an engram older than the member
    // leaves it out, and reads as unknown too.
    let (_, _, mut absent) = sample_of(COMPUTERS_SET, "computers-with-names");
    for row in absent["result"]["items"].as_array_mut().unwrap() {
        row.as_object_mut().unwrap().remove("machine");
    }
    let Roster::Complete(oldest) = roster(bytes(&absent)).unwrap() else {
        panic!("the list has no further page")
    };
    assert_eq!(oldest.len(), 2);
    assert!(oldest.iter().all(|row| row.machine.is_none()));
}

/// A page that names another is incomplete before its rows are looked at:
/// one that lacks this computer's row, or holds a row this app can't read,
/// is still only incomplete.
#[test]
fn backup_roster_with_a_further_page_is_incomplete_whatever_its_rows() {
    // Hand-built from the recorded `computers` frame of the project-files set.
    let (_, _, reply) = sample_of(PROJECT_FILES_SET, "computers");
    let mut without_here = reply.clone();
    without_here["result"]["items"]
        .as_array_mut()
        .unwrap()
        .retain(|row| row["thisComputer"] != true);
    assert_eq!(without_here["result"]["items"].as_array().unwrap().len(), 1);
    let mut unreadable = reply.clone();
    unreadable["result"]["items"] = json!([{"computer": 7}]);
    for base in [reply, without_here, unreadable] {
        for key in ["next", "nextCursor"] {
            let mut paged = base.clone();
            paged["result"][key] = json!("page-2");
            assert_eq!(
                roster(bytes(&paged)).unwrap(),
                Roster::Incomplete,
                "{key}: {paged}"
            );
        }
    }
}

#[test]
fn backup_roster_fails_whole_on_a_row_it_cannot_read() {
    // Hand-built from the recorded `computers` frame: its second row's id
    // is not text.
    let (_, _, mut reply) = sample_of(PROJECT_FILES_SET, "computers");
    reply["result"]["items"][1]["computer"] = json!(7);
    assert_eq!(roster(bytes(&reply)), Err(Failure::Unreadable));
    // The place's own reader shows the row it can read; a roster never
    // stands for the account with a row left out.
    let shown: Page<Computer> = page(bytes(&reply), "computer").unwrap();
    assert_eq!(shown.items.len(), 1);
    // Malformed frames.
    for frame in [
        br#"{"result":{}}"#.as_slice(),
        br#"{"result":{"items":null}}"#.as_slice(),
        b"not json".as_slice(),
    ] {
        assert_eq!(roster(Ok(frame.to_vec())), Err(Failure::Unreadable));
    }
    // A refusal stays a refusal (hand-built from the recorded
    // `not_enrolled` refusal of the project-files set).
    let (_, _, refusal) = sample_of(PROJECT_FILES_SET, "project-run-not-enrolled");
    let refusal = refused(roster(Err(CallError::Module(subc_protocol::ErrorBody {
        code: refusal["code"].as_str().unwrap().into(),
        message: refusal["message"].as_str().unwrap().into(),
        detail: refusal.get("detail").cloned(),
    }))));
    assert_eq!(refusal.code, "not_enrolled");
}
