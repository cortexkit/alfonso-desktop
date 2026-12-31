//! The Backup & Restore place's rules, against engram's pinned samples
//! and its figures.

use serde_json::{Value, json};

use super::jobs::{self, Action, Button, Job, Look};
use super::*;
use crate::clock::Zone;
use crate::wire::backup::{
    Child, Damaged, Failure, Forecast, JobKind, Page, Paused, Refusal, Status, answer, body, page,
};

/// The samples' own instant: Fri 15 Jan 2027, 08:00 UTC.
const AT: i64 = 1_800_000_000_000;
const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;
const UTC: Zone = Zone::Utc;

fn samples() -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/engram-backup-app-v1/replies.json");
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn reply(name: &str) -> Vec<u8> {
    serde_json::to_vec(&samples()["samples"][name]["reply"]).unwrap()
}

fn sample<T: serde::de::DeserializeOwned>(name: &str) -> T {
    body(&reply(name), name).unwrap()
}

fn refusal_of(name: &str) -> Refusal {
    serde_json::from_value(samples()["samples"][name]["reply"].clone()).unwrap()
}

/// The newer set's reply `name`.
fn newer_reply(name: &str) -> Vec<u8> {
    reply_in("engram-backup-app-v5", name)
}

fn reply_in(set: &str, name: &str) -> Vec<u8> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(set)
        .join("replies.json");
    let all: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    serde_json::to_vec(&all["samples"][name]["reply"]).unwrap()
}

fn overview(state: &str) -> Overview {
    body(
        &serde_json::to_vec(&json!({"state": state, "lastBackupAt": AT})).unwrap(),
        "overview",
    )
    .unwrap()
}

#[test]
fn backup_notice_only_names_when_the_folder_was_saved_if_known() {
    let all: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/engram-folder-did-not-fit-1230-pretag/replies.json"
    ))
    .unwrap();
    let make_head = |name| {
        let reply = &all[name]["reply"]["result"];
        let overview = body(reply.to_string().as_bytes(), "overview").unwrap();
        head(&overview, AT, UTC)
    };
    let known = make_head("overview-project-folder-did-not-fit");
    assert_eq!(
        known.last_saved.as_deref(),
        Some("Last saved Thursday 08:00")
    );
    let missing = make_head("overview-project-folder-never-saved");
    assert!(known.notice.is_some());
    assert_eq!(known.notice, missing.notice);
    assert_eq!(missing.last_saved, None);
}

#[test]
fn backup_head_says_up_to_date_with_the_last_and_next_backup() {
    let head = head(&sample("overview"), AT + HOUR, UTC);
    assert_eq!(
        head.line,
        "Up to date · last backup today at 08:00 · next tomorrow at 08:00"
    );
    assert_eq!(head.tone, Tone::Ok);
    assert!(!head.paused);
    assert_eq!(head.notice, None);
    // Sample times: a backup at 03:12 this morning and the next at 03:00
    // in the coming night.
    let morning = AT - 5 * HOUR + 12 * 60_000;
    let mut overview = overview("up_to_date");
    overview.last_backup_at = Some(morning);
    overview.next_backup_at = Some(AT + 19 * HOUR);
    assert_eq!(
        super::head(&overview, AT + 6 * HOUR, UTC).line,
        "Up to date · last backup today at 03:12 · next tonight at 03:00"
    );
}

#[test]
fn backup_head_paused_says_so_with_engrams_sentence_and_resumes() {
    let paused = sample("overview-watch");
    let head = head(&paused, AT + HOUR, UTC);
    assert_eq!(head.line, "Paused · last backup today at 08:00");
    assert_eq!(head.tone, Tone::Warn);
    assert!(head.paused);
    assert_eq!(
        head.notice.as_deref(),
        Some("Backups are paused until you resume them.")
    );
    assert_eq!(
        hints(false, Some(&paused), UTC),
        crate::pane_keys::BACKUP_PAUSED
    );
    assert_eq!(hints(false, None, UTC), crate::pane_keys::BACKUP);
    assert_eq!(
        hints(true, Some(&paused), UTC),
        crate::pane_keys::BACKUP_OPENED
    );
}

#[test]
fn backup_a_pause_says_that_the_upload_is_stopping_until_it_has() {
    let read = |name: &str| -> Head {
        let overview: Overview = body(&newer_reply(name), name).unwrap();
        head(&overview, AT + HOUR, UTC)
    };
    let ending = read("overview-paused-upload-ending");
    let waits = read("overview-paused-upload-waits");
    assert_eq!(ending.stopping, Some("Stopping the upload…"));
    assert_eq!(waits.stopping, None);
    for head in [ending, waits] {
        assert_eq!(head.line, "Paused · last backup today at 08:00");
        assert!(head.paused);
        assert_eq!(
            head.notice.as_deref(),
            Some(
                "Backups are paused until you resume them. The backup that was uploading goes on after that."
            )
        );
    }
    // A backup somebody started during the pause isn't stopped by it.
    let started: Overview = body(
        br#"{"state": "backing_up", "paused": {}, "progress": {"phase": "uploading"}}"#,
        "overview",
    )
    .unwrap();
    assert_eq!(head(&started, AT, UTC).stopping, None);
}

#[test]
fn backup_can_be_paused_only_while_it_is_on() {
    use crate::wire::backup::setup::{Setup, State};
    let with = |state| Overview {
        setup: Some(Setup {
            state,
            ..Setup::default()
        }),
        ..overview("up_to_date")
    };
    for on in [
        with(State::On),
        with(State::Unknown),
        overview("up_to_date"),
    ] {
        assert!(is_on(&on));
        assert_eq!(hints(false, Some(&on), UTC), crate::pane_keys::BACKUP);
    }
    for state in [
        State::Off,
        State::NeedsAccount,
        State::NeedsCredit,
        State::NeedsRecoveryKey,
        State::WaitingForPerson,
        State::SettingUp,
        State::NeedsApproval,
        State::Removed,
        State::KeysLost,
        State::Copied,
        State::Failed,
    ] {
        let off = with(state);
        assert!(!is_on(&off), "{state:?}");
        assert_eq!(hints(false, Some(&off), UTC), crate::pane_keys::BACKUP_OFF);
    }
}

#[test]
fn backup_head_words_every_state() {
    let line = |overview: &Overview| head(overview, AT + 2 * DAY, UTC);
    let behind = line(&overview("behind"));
    assert_eq!(
        (behind.line.as_str(), behind.tone),
        ("Behind · last backup 2 days ago", Tone::Warn)
    );
    let busy = line(&overview("backing_up"));
    assert_eq!(busy.line, "Backing up now · last backup 2 days ago");
    assert_eq!(busy.tone, Tone::Ok);
    let mut failing = overview("failing");
    failing.sentence = Some("Cloud backup can't be reached.".into());
    let failing = line(&failing);
    assert_eq!(failing.line, "Not backing up · last backup 2 days ago");
    assert_eq!(failing.tone, Tone::Danger);
    assert_eq!(
        failing.notice.as_deref(),
        Some("Cloud backup can't be reached.")
    );
    assert!(!failing.paused);
    // A pause can stand beside another state: the button still resumes.
    let mut long_pause = overview("failing");
    long_pause.paused = Some(Paused { until: None });
    assert!(line(&long_pause).paused);
    let mut never = overview("behind");
    never.last_backup_at = None;
    assert_eq!(line(&never).line, "Behind · no backup yet");
    let mut unknown = overview("migrating");
    assert_eq!(line(&unknown).line, "Last backup 2 days ago");
    assert_eq!(line(&unknown).tone, Tone::Quiet);
    unknown.sentence = Some("Moving your backups.".into());
    assert_eq!(line(&unknown).line, "Moving your backups.");
}

/// One module that can't be read doesn't make "Not backing up" true, and a
/// full disk does.
#[test]
fn backup_head_tells_a_backup_with_a_gap_from_none_at_all() {
    let newer = |name: &str| -> Overview { body(&newer_reply(name), name).unwrap() };
    for name in [
        "overview-module-left-out",
        "overview-module-never-backed-up",
        "overview-project-git-refused",
        "overview-project-git-unavailable",
        "overview-project-untracked-list",
        "overview-projects-not-listed",
    ] {
        let overview = newer(name);
        let head = head(&overview, AT + HOUR, UTC);
        assert_eq!(
            head.line, "Backed up, but not everything · last backup today at 08:00",
            "{name}"
        );
        assert_eq!(head.tone, Tone::Warn, "{name}");
        assert!(head.notice.is_some(), "{name}");
        assert_eq!(head.notice, overview.sentence, "{name}");
    }
    let full = head(&newer("overview-not-enough-disk-space"), AT + HOUR, UTC);
    assert_eq!(full.line, "Not backing up · last backup today at 08:00");
    assert_eq!(full.tone, Tone::Danger);
    assert_eq!(
        full.notice.as_deref(),
        Some(
            "Not enough free disk space for the next backup: it needs about 3.4 GB, and 1.2 GB is free."
        )
    );
    // Nothing has been backed up at all yet, so nothing is "but".
    let mut never = newer("overview-module-left-out");
    never.last_backup_at = None;
    let never = head(&never, AT, UTC);
    assert_eq!(never.line, "Not backing up · no backup yet");
    assert_eq!(never.tone, Tone::Danger);
}

#[test]
fn backup_runs_say_when_the_disk_was_full_and_when_an_upload_steps_aside() {
    let row = |name: &str| {
        let runs: Page<Run> = page(Ok(newer_reply(name)), "run").unwrap();
        run_rows(&runs.items, AT + HOUR, UTC).remove(0)
    };
    let full = row("history-not-enough-disk-space");
    assert!(full.failed);
    assert_eq!(
        full.reason.as_deref(),
        Some("There wasn't enough free disk space for this backup.")
    );
    // The backup itself is made: its upload goes on by itself.
    let aside = row("history-upload-stepped-aside");
    assert!(!aside.failed);
    assert_eq!(aside.when, "Today 08:00 · saved here, upload waiting");
    assert_eq!(
        aside.reason.as_deref(),
        Some("The upload paused for something you asked for. It continues by itself.")
    );
    let paused = row("history-upload-paused");
    assert!(!paused.failed);
    assert_eq!(paused.when, aside.when);
    assert_eq!(
        paused.reason.as_deref(),
        Some("The upload stopped because you paused backups. It goes on when the pause ends.")
    );
}

#[test]
fn counts_and_lengths_of_time_read_in_short_words() {
    assert_eq!(of(2_500_000_000, 6_100_000_000), "2.5 of 6.1 GB");
    assert_eq!(count(2_930), "2,930");
    assert_eq!(count(1_204_000), "1,204,000");
    assert_eq!(duration(100_000), "1 min 40 s");
    assert_eq!(duration(45_000), "45 s");
    assert_eq!(duration(3_720_000), "1 h 2 min");
}

#[test]
fn backup_storage_splits_the_bar_into_the_four_parts_of_the_limit() {
    let usage: Usage = body(
        &serde_json::to_vec(&json!({
            "usedBytes": 38_400_000_000u64,
            "limitBytes": 100_000_000_000u64,
            "liveBytes": 31_200_000_000u64,
            "abandonedKeptBytes": 6_400_000_000u64,
            "deletingBytes": 700_000_000u64,
            "claimedBytes": 5_000_000u64,
            "recoveryCopyBytes": 100_000_000u64,
            "forecast": {"bytesPerDay": 400_000_000, "fullBy": AT + 150 * DAY},
        }))
        .unwrap(),
        "usage",
    )
    .unwrap();
    let storage = storage(Some(&usage), None, AT);
    assert_eq!(storage.big, "38.4 GB of 100 GB");
    let parts: Vec<_> = storage
        .slices
        .iter()
        .map(|slice| (slice.part.name(), slice.size.as_str(), slice.share))
        .collect();
    assert_eq!(
        parts,
        [
            ("Current backups", "31.2 GB", Some(31.2)),
            ("Older restore points", "6.4 GB", Some(6.4)),
            ("Freed within 2 days", "0.7 GB", Some(0.7)),
            ("Recovery copy", "0.1 GB", Some(0.1)),
        ]
    );
    assert_eq!(
        storage.forecast,
        Some((
            "At the last week\u{2019}s pace, full in about 5 months.".into(),
            false
        ))
    );
}

#[test]
fn backup_storage_keeps_unknown_parts_apart_from_empty_ones() {
    let usage: Usage = sample("usage");
    let storage = storage(Some(&usage), None, AT);
    assert_eq!(storage.big, "13 KB of 1 GB");
    let sizes: Vec<_> = storage
        .slices
        .iter()
        .map(|slice| slice.size.as_str())
        .collect();
    assert_eq!(sizes, ["12.4 KB", "0 KB", "0 KB", "0.2 KB"]);
    assert_eq!(
        storage.forecast,
        Some(("Too early to say when it fills.".into(), false))
    );
    // An unreadable keystore answers nothing: dashes, no bar.
    let empty: Usage = body(b"{}", "usage").unwrap();
    let storage = super::storage(Some(&empty), None, AT);
    assert_eq!(storage.big, "\u{2014}");
    assert!(
        storage
            .slices
            .iter()
            .all(|slice| slice.size == "\u{2014}" && slice.share.is_none())
    );
    assert_eq!(storage.forecast, None);
    // Before usage is read, the overview's figures stand in.
    let storage = super::storage(None, Some(&sample("overview")), AT);
    assert_eq!(storage.big, "13 KB of 1 GB");
    assert!(storage.slices.iter().all(|slice| slice.share.is_none()));
}

#[test]
fn backup_forecast_falls_back_to_the_whole_english_sentence() {
    use crate::words::storage as words;
    use sentences::Language;
    for language in Language::ALL {
        for (n, span) in [
            (0, "0 days"),
            (1, "1 day"),
            (2, "2 days"),
            (1200, "1,200 days"),
        ] {
            let line = words::days(language, n);
            assert_eq!(line.language, Language::English);
            let expected = format!("At the last week’s pace, full in about {span}.");
            assert_eq!(forecast_text(line), Some(expected));
        }
    }
}

#[test]
fn backup_forecast_words_soon_full_and_still() {
    let usage = |forecast: Option<Forecast>| Usage {
        max_quota_bytes: None,
        used_bytes: Some(1),
        limit_bytes: Some(2),
        live_bytes: None,
        deleting_bytes: None,
        claimed_bytes: None,
        abandoned_kept_bytes: None,
        recovery_copy_bytes: None,
        forecast,
        forecast_unavailable: None,
    };
    let words = |forecast| {
        storage(Some(&usage(Some(forecast))), None, AT)
            .forecast
            .unwrap()
    };
    assert_eq!(
        words(Forecast {
            bytes_per_day: 5,
            full_by: Some(AT + 9 * DAY)
        }),
        (
            "At the last week\u{2019}s pace, full in about 9 days.".into(),
            true
        )
    );
    assert_eq!(
        words(Forecast {
            bytes_per_day: 5,
            full_by: Some(AT + 21 * DAY)
        }),
        (
            "At the last week\u{2019}s pace, full in about 3 weeks.".into(),
            false
        )
    );
    assert_eq!(
        words(Forecast {
            bytes_per_day: 5,
            full_by: Some(AT)
        }),
        ("The storage is full.".into(), true)
    );
    assert_eq!(
        words(Forecast {
            bytes_per_day: 0,
            full_by: None
        }),
        (
            "At the last week\u{2019}s pace, it isn\u{2019}t filling up.".into(),
            false
        )
    );
}

#[test]
fn backup_restore_point_rows_say_when_what_and_how_long_kept() {
    let points: Page<RestorePoint> = page(Ok(reply("restore-points")), "restore point").unwrap();
    let row = point_row(&points.items[0], AT + HOUR, UTC);
    assert_eq!(
        row,
        PointRow {
            when: "Today 08:00".into(),
            kind: "Manual",
            holds: "1 item · 12 KB new".into(),
            state: None,
        }
    );
    let mut old = points.items[0].clone();
    old.captured_at = AT - 6 * DAY;
    old.kind = Some(PointKind::Scheduled);
    old.state = PointState::RestorableUntil;
    old.restorable_until = Some(AT + 3 * DAY);
    old.entries = None;
    let row = point_row(&old, AT, UTC);
    assert_eq!(row.when, "Sat 9 Jan 08:00");
    assert_eq!(row.kind, "Daily");
    assert_eq!(row.holds, "12 KB new");
    assert_eq!(row.state.as_deref(), Some("Kept until 18 Jan"));
    old.new_bytes = None;
    assert_eq!(point_row(&old, AT, UTC).holds, "\u{2014}");
    old.state = PointState::Removing;
    assert_eq!(
        point_row(&old, AT, UTC).state.as_deref(),
        Some("Being removed")
    );
    assert_eq!(
        point_row(&old, AT + 400 * DAY, UTC).when,
        "Sat 9 Jan 2027 08:00"
    );
}

fn point(computer: &str, here: bool, generation: u64) -> RestorePoint {
    RestorePoint {
        computer: computer.into(),
        this_computer: here,
        generation,
        manifest_id: None,
        captured_at: AT - generation as i64 * DAY,
        state: PointState::Kept,
        restorable_until: None,
        objects: None,
        new_bytes: None,
        entries: None,
        kind: None,
        deletable: None,
        deletable_reason: None,
    }
}

#[test]
fn backup_groups_put_this_computer_first_and_each_newest_first() {
    // engram lists by computer, then generation ascending.
    let points = [
        point("aa", false, 1),
        point("aa", false, 2),
        point("bb", true, 1),
        point("bb", true, 2),
        point("bb", true, 3),
    ];
    let computers: Page<Computer> = page(Ok(newer_reply("computers")), "computer").unwrap();
    let mut here = computers.items[0].clone();
    here.computer = "bb".into();
    here.restore_points = Some(3);
    let other = Computer {
        computer: "aa".into(),
        this_computer: false,
        added_at: Some(AT - 40 * DAY),
        name: None,
        last_backup_at: Some(AT - 2 * DAY),
        last_generation: Some(2),
        restore_points: Some(9),
        state: None,
        machine: None,
        leaves_with_account: None,
        fingerprint: None,
        removed: false,
        key_change_owed: false,
        replaced_by: None,
    };
    let computers = [other, here];
    let groups = groups(&points, Some(&computers), AT, UTC);
    let shape: Vec<_> = groups
        .iter()
        .map(|group| {
            (
                group.name.as_str(),
                group.note,
                group
                    .points
                    .iter()
                    .map(|point| point.generation)
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    assert_eq!(
        shape,
        [
            ("Example computer", Some("This computer"), vec![3, 2, 1]),
            ("Computer added 6 Dec 2026", None, vec![2, 1]),
        ]
    );
    let order: Vec<_> = order(&groups)
        .iter()
        .map(|point| (point.computer.as_str(), point.generation))
        .collect();
    assert_eq!(
        order,
        [("bb", 3), ("bb", 2), ("bb", 1), ("aa", 2), ("aa", 1)]
    );
    // Each computer's own count when all give one, as the list is paged.
    assert_eq!(
        kept_line(&points, Some(&computers)),
        "12 kept · the newest 7 of each computer stay, older ones 7 days"
    );
    assert_eq!(
        kept_line(&points, None),
        "5 kept · the newest 7 of each computer stay, older ones 7 days"
    );
    // A computer that left the backup isn't among the computers, and its
    // points still are.
    let listed = &computers[..1];
    let own = listed[0].restore_points.unwrap();
    let left = points
        .iter()
        .filter(|point| point.computer != listed[0].computer)
        .count() as u64;
    assert!(left > 0);
    assert!(kept_line(&points, Some(listed)).starts_with(&format!("{} kept", own + left)));
    // Before the computers are read, a group is named by whose it is.
    let unnamed = super::groups(&points, None, AT, UTC);
    assert_eq!(
        (unnamed[0].name.as_str(), unnamed[0].note),
        ("This computer", None)
    );
    assert_eq!(unnamed[1].name, "Another computer");
}

#[test]
fn backup_computers_card_names_each_with_its_last_backup() {
    let computers: Page<Computer> = page(Ok(newer_reply("computers")), "computer").unwrap();
    let mut other = computers.items[0].clone();
    other.this_computer = false;
    other.name = None;
    other.added_at = Some(AT - 43 * DAY);
    other.last_backup_at = Some(AT - 2 * DAY);
    other.restore_points = Some(3);
    let mut unknown = other.clone();
    unknown.added_at = None;
    unknown.last_backup_at = None;
    unknown.restore_points = None;
    unknown.state = None;
    let rows = computer_rows(
        &[other, computers.items[0].clone(), unknown],
        AT + HOUR,
        UTC,
    );
    assert_eq!(
        rows,
        [
            ComputerRow {
                id: computers.items[0].computer.clone(),
                name: "Example computer".into(),
                here: true,
                line: "Last backup today at 08:00 · 1 restore point".into(),
                finish_removal: false,
            },
            ComputerRow {
                id: computers.items[0].computer.clone(),
                name: "Computer added 3 Dec 2026".into(),
                here: false,
                line: "Last backup 2 days ago · 3 restore points".into(),
                finish_removal: false,
            },
            ComputerRow {
                id: computers.items[0].computer.clone(),
                name: "Another computer".into(),
                here: false,
                line: "\u{2014}".into(),
                finish_removal: false,
            },
        ]
    );
}

#[test]
fn backup_computers_show_each_name_or_todays_fallback() {
    // The newer set names a peer beside this computer: a name is text from
    // another computer, shown as it comes.
    let named: Page<Computer> = page(Ok(newer_reply("computers-with-names")), "computer").unwrap();
    let mut unnamed = named.items[1].clone();
    unnamed.name = None;
    let mut unknown = unnamed.clone();
    unknown.added_at = None;
    let computers = [
        named.items[0].clone(),
        named.items[1].clone(),
        unnamed,
        unknown,
    ];
    let rows = computer_rows(&computers, AT + HOUR, UTC);
    let names: Vec<_> = rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Example computer",
            "Example peer",
            "Computer added 15 Jan",
            "Another computer",
        ]
    );
    assert_eq!(
        rows[0].line,
        "Last backup today at 08:00 · 2 restore points"
    );
    assert_eq!(rows[1].line, "No backup yet · 0 restore points");
    // A restore point from the named peer is grouped under its name.
    let points = [
        point("00000000000000000000000000000001", true, 1),
        point("22222222222222222222222222222222", false, 3),
    ];
    let groups = groups(&points, Some(&computers[..2]), AT + HOUR, UTC);
    let shape: Vec<_> = groups
        .iter()
        .map(|group| (group.name.as_str(), group.note))
        .collect();
    assert_eq!(
        shape,
        [
            ("Example computer", Some("This computer")),
            ("Example peer", None),
        ]
    );
}

/// The account of engram's recorded reply with a computer that was removed.
fn with_a_removed_computer() -> Vec<Computer> {
    let set = "engram-backup-app-v5";
    let reply = reply_in(set, "computers-removed-computer");
    page(Ok(reply), "computer").unwrap().items
}

#[test]
fn backup_a_removed_computer_stands_last_and_says_what_it_left() {
    let mut computers = with_a_removed_computer();
    let removed = computers.pop().unwrap();
    let mut other = computers[0].clone();
    other.computer = "other".into();
    other.this_computer = false;
    other.name = Some("Other".into());
    let left = |points: Option<u64>, name: Option<&str>| Computer {
        restore_points: points,
        name: name.map(str::to_owned),
        ..removed.clone()
    };
    let rows = |removed: Computer| {
        let listed = [removed, other.clone(), computers[0].clone()];
        computer_rows(&listed, AT + HOUR, UTC)
    };
    let shown = rows(left(Some(6), Some("Example peer")));
    let names: Vec<_> = shown.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["Example computer", "Other", "Example peer"]);
    assert_eq!(shown[2].line, "Removed \u{b7} 6 restore points");
    assert!(!shown[2].finish_removal && !shown[2].here);
    // Nothing is known of the day it was added, so no name is made of one.
    let shown = rows(left(Some(1), None));
    assert_eq!(shown[2].name, "Another computer");
    assert_eq!(shown[2].line, "Removed \u{b7} 1 restore point");
    assert_eq!(rows(left(None, None))[2].line, "Removed");
}

/// This computer's old entry says what it is, whether engram calls it removed
/// or not.
#[test]
fn backup_this_computers_old_entry_says_that_it_goes_by_itself() {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/engram-backup-app-v5/replies.json");
    let samples: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let reply =
        serde_json::to_vec(&samples["samples"]["computers-own-old-entry"]["reply"]).unwrap();
    let mut computers = page::<Computer>(Ok(reply), "computer").unwrap().items;
    let points = [
        point(&computers[1].computer.clone(), false, 1),
        point(&computers[0].computer.clone(), true, 1),
    ];
    // The recording has no `removed` member; also check it when true.
    for removed in [false, true] {
        computers[1].removed = removed;
        let rows = computer_rows(&computers, AT + HOUR, UTC);
        assert!(rows[0].here);
        assert_eq!(rows[1].name, "Example peer");
        assert_eq!(
            rows[1].line,
            "Old entry of this computer, goes away by itself"
        );
        let groups = groups(&points, Some(&computers), AT, UTC);
        let notes: Vec<_> = groups.iter().map(|group| group.note.unwrap()).collect();
        assert_eq!(notes, ["This computer", "Old entry of this computer"]);
    }
}

/// The restore points a removed computer left stand under its own name after
/// everyone else's, and each is counted once, whether engram counts them, the
/// list has them, or both.
#[test]
fn backup_a_removed_computers_points_stand_last_and_count_once() {
    let mut computers = with_a_removed_computer();
    computers[0].restore_points = Some(2);
    computers[1].restore_points = Some(3);
    let (here, removed) = (computers[0].computer.clone(), computers[1].computer.clone());
    let points = [
        point(&removed, false, 1),
        point(&removed, false, 2),
        point(&here, true, 1),
    ];
    let shape: Vec<_> = groups(&points, Some(&computers), AT, UTC)
        .iter()
        .map(|group| (group.name.clone(), group.note))
        .collect();
    assert_eq!(
        shape,
        [
            ("Example computer".into(), Some("This computer")),
            ("Example peer".into(), Some("Removed")),
        ]
    );
    let kept = |computers: &[Computer]| {
        let line = kept_line(&points, Some(computers));
        line.split(' ').next().unwrap().to_owned()
    };
    assert_eq!(kept(&computers), "5");
    // Without its own count, those of the list count.
    computers[1].restore_points = None;
    assert_eq!(kept(&computers), "4");
    // An engram that doesn't list it.
    assert_eq!(kept(&computers[..1]), "4");
    // One in the backup without a count leaves the list alone to count.
    computers[1].restore_points = Some(3);
    computers[0].restore_points = None;
    assert_eq!(kept(&computers), "3");
}

#[test]
fn backup_recent_runs_give_size_and_time_and_a_failures_reason() {
    let runs: Page<Run> = page(Ok(reply("history")), "run").unwrap();
    let mut failed = runs.items[0].clone();
    failed.outcome = Outcome::Failed;
    failed.reason = Some("The computer was asleep; it ran again at 07:41.".into());
    let mut bare_failure = failed.clone();
    bare_failure.reason = None;
    let mut skipped = runs.items[0].clone();
    skipped.trigger = Trigger::Skipped;
    skipped.outcome = Outcome::Skipped;
    let mut staged = runs.items[0].clone();
    staged.outcome = Outcome::Staged;
    let rows = run_rows(
        &[runs.items[0].clone(), failed, bare_failure, skipped, staged],
        AT + HOUR,
        UTC,
    );
    assert_eq!(rows.len(), RECENT);
    assert_eq!(
        rows[0],
        RunRow {
            when: "Today 08:00 · 1 s".into(),
            size: Some("12 KB".into()),
            failed: false,
            reason: None,
        }
    );
    assert_eq!(
        rows[1],
        RunRow {
            when: "Today 08:00".into(),
            size: None,
            failed: true,
            reason: Some("The computer was asleep; it ran again at 07:41.".into()),
        }
    );
    assert_eq!(
        rows[2].reason.as_deref(),
        Some("This backup didn\u{2019}t finish.")
    );
    assert_eq!(rows[3].reason.as_deref(), Some("This backup was skipped."));
    assert!(rows[3].failed);
    let staged = &run_rows(
        &runs
            .items
            .iter()
            .cloned()
            .map(|mut run| {
                run.outcome = Outcome::Staged;
                run
            })
            .collect::<Vec<_>>(),
        AT,
        UTC,
    )[0];
    assert_eq!(staged.when, "Today 08:00 · saved here, upload waiting");
}

#[test]
fn backup_opened_parts_are_named_plainly() {
    let entries: Page<Entry> = page(Ok(reply("browse-entries")), "part").unwrap();
    let names = |_: &str| None;
    let folder = &entries.items[0];
    assert_eq!(
        entry_name(folder, names),
        ("tree".into(), Some("configs/tree".into()))
    );
    assert_eq!(entry_items(folder).as_deref(), Some("2 items"));
    assert!(opens(folder.kind));
    let mut module = folder.clone();
    module.kind = EntryKind::ModuleDatabase;
    module.entry = "magic-context".into();
    let known = |id: &str| (id == "magic-context").then(|| "Context and Memory Manager".to_owned());
    assert_eq!(
        entry_name(&module, known),
        (
            "Context and Memory Manager".into(),
            Some("magic-context".into())
        )
    );
    assert_eq!(entry_name(&module, names), ("magic-context".into(), None));
    assert!(!opens(module.kind));
    let mut repo = folder.clone();
    repo.kind = EntryKind::Repo;
    assert_eq!(entry_items(&repo).as_deref(), Some("repository"));
    let child: Child = body(br#"{"kind":"folder","name":"2026"}"#, "file").unwrap();
    assert!(child_opens(child.kind));
    assert_eq!(
        more_line(5, Some(214)),
        "Showing 5 of 214 · more load as you scroll"
    );
    assert_eq!(more_line(50, None), "Showing 50 · more load as you scroll");
}

#[test]
fn backup_restore_dialog_names_the_part_the_point_and_its_folder() {
    let points: Page<RestorePoint> = page(Ok(reply("restore-points")), "restore point").unwrap();
    let point = &points.items[0];
    assert_eq!(dialog_title("tree"), "Restore tree");
    assert_eq!(
        dialog_sub(point, "mac-garden", Some(6_100_000_000), AT + HOUR, UTC),
        "From today 08:00 · mac-garden · 6.1 GB"
    );
    assert_eq!(
        opened_sub(point, "mac-garden", true),
        "mac-garden · manual backup · 1 item"
    );
    assert_eq!(
        opened_sub(point, "mac-garden", false),
        "mac-garden · manual backup"
    );
    let restored = std::path::Path::new("Restored");
    assert_eq!(
        default_folder("Context and Memory Manager", AT, UTC),
        restored.join("Context and Memory Manager 2027-01-15")
    );
    assert_eq!(
        default_folder("a/b", AT, UTC),
        restored.join("a-b 2027-01-15")
    );
    assert_eq!(
        shown_path("/home/me/Restored/tree 2027-01-15", Some("/home/me")),
        "~/Restored/tree 2027-01-15"
    );
    assert_eq!(shown_path("/srv/x", Some("/home/me")), "/srv/x");
    assert_eq!(
        shown_path("/home/adaline/x", Some("/home/ada")),
        "/home/adaline/x"
    );
}

fn running(bytes: (u64, u64), objects: (u64, u64)) -> Status {
    body(
        &serde_json::to_vec(&json!({
            "phase": "downloading", "startedAt": AT,
            "bytesDone": bytes.0, "bytesTotal": bytes.1,
            "objectsDone": objects.0, "objectsTotal": objects.1,
        }))
        .unwrap(),
        "status",
    )
    .unwrap()
}

#[test]
fn backup_running_job_shows_how_far_it_is_with_cancel() {
    let mut job = Job::new(
        "j".into(),
        JobKind::Restore,
        Some("Context and Memory Manager".into()),
        Some("/home/me/Restored/Context and Memory Manager 2026-12-07".into()),
    );
    let before = jobs::line(&job, Some("/home/me"));
    assert_eq!(before.title, "Restoring Context and Memory Manager");
    assert_eq!((before.progress, before.figures), (None, None));
    assert_eq!(before.buttons, [Button::Cancel]);
    assert!(job.apply(running((2_501_000_000, 6_100_000_000), (1_204, 2_930))));
    let line = jobs::line(&job, Some("/home/me"));
    assert_eq!(line.look, Look::Running);
    assert_eq!(line.progress.map(f32::round), Some(41.));
    assert_eq!(
        line.figures.as_deref(),
        Some("2.5 of 6.1 GB · 1,204 of 2,930 items")
    );
    assert_eq!(line.buttons, [Button::Cancel]);
    // The same status again changes nothing.
    assert!(!job.apply(running((2_501_000_000, 6_100_000_000), (1_204, 2_930))));
}

#[test]
fn backup_ended_restore_says_what_came_back_and_where() {
    let mut job = Job::new(
        "j".into(),
        JobKind::Restore,
        Some("tree".into()),
        Some("/home/me/Restored/tree 2027-01-15".into()),
    );
    assert!(job.apply(sample("restore-status")));
    let line = jobs::line(&job, Some("/home/me"));
    assert_eq!(line.look, Look::Done);
    assert_eq!(line.title, "Restored tree");
    assert_eq!(line.lines, ["2 files into ~/Restored/tree 2027-01-15."]);
    assert_eq!(line.buttons, [Button::Show, Button::Done]);
    // "Copy to a folder…" never says that something was restored.
    let mut copied = job.clone();
    copied.copy = true;
    let copied = jobs::line(&copied, Some("/home/me"));
    assert_eq!(copied.title, "Copied tree");
    assert_eq!((copied.look, copied.lines), (Look::Done, line.lines));
    // An ending holds: a late answer to an earlier read can't undo it.
    assert!(!job.apply(running((1, 2), (1, 2))));
    assert!(!job.lose());
    assert_eq!(jobs::line(&job, Some("/home/me")).look, Look::Done);
}

#[test]
fn backup_a_restored_database_that_was_damaged_is_named_and_is_no_plain_success() {
    let status: Status = body(&newer_reply("restore-status-damaged-database"), "status").unwrap();
    let ended = |status: &Status| {
        let mut job = Job::new("j".into(), JobKind::Restore, Some("tree".into()), None);
        assert!(job.apply(status.clone()));
        jobs::line(&job, None)
    };
    let line = ended(&status);
    assert_eq!(line.look, Look::Attention);
    assert_eq!(line.title, "Restored, with one file to look at");
    assert_eq!(line.lines, ["2 files."]);
    assert_eq!(line.failure, None);
    assert_eq!(line.buttons, [Button::Done]);
    let file = &line.damaged[0];
    assert_eq!(
        file.sentence,
        "The database of Approvals was already damaged when it was backed up. It was restored as it is."
    );
    assert_eq!(file.name.as_deref(), Some("approvals.db"));
    assert_eq!(file.path, None, "the name is the whole path");
    assert_eq!(
        file.detail.as_deref(),
        Some("row 1 missing from index by_a")
    );

    // Three of them, one in a folder and one this app can read nothing of.
    let mut three = status.clone();
    let mut nested = three.damaged[0].clone();
    nested.path = Some("vault/secrets.db".into());
    three.damaged.extend([nested, Damaged::default()]);
    let line = ended(&three);
    assert_eq!(line.title, "Restored, with 3 files to look at");
    assert_eq!(line.damaged[1].name.as_deref(), Some("secrets.db"));
    assert_eq!(line.damaged[1].path.as_deref(), Some("vault/secrets.db"));
    assert_eq!(
        line.damaged[2],
        jobs::DamagedFile {
            sentence: "One of the restored files may be damaged.".into(),
            name: None,
            path: None,
            detail: None,
        }
    );
}

#[test]
fn backup_failed_and_cancelled_exports_say_so_in_plain_words() {
    let mut failed = Job::new("j".into(), JobKind::Export, None, None);
    failed.apply(sample("export-status-failed"));
    let line = jobs::line(&failed, None);
    assert_eq!(line.look, Look::Failed);
    assert_eq!(line.title, "Export didn\u{2019}t finish");
    assert_eq!(
        line.failure.as_deref(),
        Some(
            "This restore point can\u{2019}t be opened: its recovery copy isn\u{2019}t stored. Nothing was written to the disk."
        )
    );
    assert_eq!(line.buttons, [Button::Close]);

    let mut cancelled = Job::new("j".into(), JobKind::Export, None, None);
    cancelled.apply(sample("export-status-cancelled"));
    let line = jobs::line(&cancelled, None);
    assert_eq!(line.look, Look::Stopped);
    assert_eq!(line.title, "Export cancelled");
    assert_eq!(line.lines, ["Export cancelled; no export was left behind."]);

    let mut exported = Job::new("j".into(), JobKind::Export, None, None);
    exported.apply(sample("export-status"));
    let line = jobs::line(&exported, None);
    assert_eq!(line.title, "Exported a restore point");
    assert_eq!(line.lines, ["3 items."]);
    assert_eq!(line.buttons, [Button::Done]);

    let mut lost = Job::new("j".into(), JobKind::Restore, None, None);
    assert!(lost.lose());
    let line = jobs::line(&lost, None);
    assert_eq!(line.title, "Restore ended");
    assert_eq!(
        line.failure.as_deref(),
        Some(
            "Backup and Restore no longer knows this restore, so how it ended can\u{2019}t be shown."
        )
    );
}

#[test]
fn backup_refusals_read_plainly() {
    let refusal = |code: &str| Refusal {
        code: code.into(),
        message: String::new(),
        detail: None,
    };
    let words = |action, code: &str| jobs::refusal(action, &refusal(code));
    assert_eq!(
        words(Action::Restore, "restore_point_changed"),
        "This backup was made anew since the list was read, so nothing was restored."
    );
    assert_eq!(
        words(Action::Export, "restore_point_changed"),
        "This backup was made anew since the list was read, so nothing was exported."
    );
    let conflict = Refusal {
        code: "restore_point_conflict".into(),
        message: "Two backups share this number. Choose another backup.".into(),
        detail: Some(json!({"message": "Not the sentence for the person."})),
    };
    assert_eq!(jobs::refusal(Action::Restore, &conflict), conflict.message);
    assert_eq!(jobs::refusal(Action::Export, &conflict), conflict.message);
    assert_eq!(
        jobs::read_failure("point", &Failure::Refused(conflict.clone())),
        conflict.message
    );
    assert_eq!(
        words(Action::Restore, "operator_declined"),
        "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was restored."
    );
    assert_eq!(
        words(Action::Restore, "operator_presence_unavailable"),
        "Verify it\u{2019}s you couldn\u{2019}t be shown, so nothing was restored."
    );
    assert_eq!(
        words(Action::Pause, "operator_confirm_failed"),
        "Verifying it\u{2019}s you didn\u{2019}t complete, so backups weren\u{2019}t paused."
    );
    assert_eq!(
        DIALOG_SAYS,
        "The files go into this folder. Nothing outside it changes, and CortexKit goes on with the data it has. This computer asks you to verify it\u{2019}s you first."
    );
    assert_eq!(
        jobs::refusal(Action::Restore, &refusal_of("restore-busy")),
        "Another restore or export is running. It shows above; try again when it ends."
    );
    assert_eq!(
        jobs::refusal(Action::Pause, &refusal_of("pause-key-reused")),
        "Backup and Restore took this for an earlier request with other details, so backups weren\u{2019}t paused. Press again to send it anew."
    );
    assert_eq!(
        jobs::refusal(Action::Cancel, &refusal_of("job-watch-unknown")),
        "Backup and Restore no longer knows this job, so it wasn\u{2019}t cancelled."
    );
    assert_eq!(
        words(Action::Cancel, "restore_installing"),
        "The files are already being put in place, so it can\u{2019}t be stopped now."
    );
    assert_eq!(
        jobs::read_failure(
            "this folder",
            &Failure::Refused(refusal_of("browse-missing-path"))
        ),
        "This folder isn\u{2019}t in the restore point."
    );
    assert_eq!(
        jobs::read_failure(
            "past backups",
            &Failure::Refused(refusal_of("history-invalid-cursor"))
        ),
        "The list changed while it was being read. Open it again to read it afresh."
    );
    // Words never name engram's codes or its internal sentence.
    for code in [
        "operator_declined",
        "busy",
        "export_failed",
        "internal_error",
        "made_up",
    ] {
        let said = words(Action::Restore, code);
        assert!(!said.contains('_'), "{code}: {said}");
    }
}

#[test]
fn backup_a_cancel_after_the_job_finished_shows_its_ending() {
    // A cancel on a job already over answers its status unchanged, which the
    // line takes as the ending it is.
    let status: Status = answer(Ok(reply("restore-cancel-after-finish")), "status").unwrap();
    let mut job = Job::new("j".into(), JobKind::Restore, Some("tree".into()), None);
    job.apply(status);
    let line = jobs::line(&job, None);
    assert_eq!(line.look, Look::Done);
    assert_eq!(line.lines, ["2 files."]);
}

#[test]
fn backup_a_lost_write_says_it_may_still_happen() {
    let lost = Failure::Unanswered {
        maybe_sent: true,
        words: "Backup and Restore didn\u{2019}t answer in time.".into(),
    };
    assert_eq!(
        jobs::failure(Action::Pause, &lost),
        "Backup and Restore didn\u{2019}t answer in time. It may still happen; press again to check, and it won\u{2019}t happen twice."
    );
}
