use super::*;
use serde_json::{Value, json};

fn key(n: u8) -> RecordKey {
    RecordKey::new(format!("{n:032x}"), format!("{n:064x}")).unwrap()
}

fn records(accepted: Option<u8>, pending: Option<u8>) -> Subject {
    Subject::Records(SettingRecords {
        accepted: accepted.map(key),
        pending: pending.map(key),
    })
}

/// What the service holds for the limits, with no zone shared.
fn limits_status([day, month, each_day, each_month]: [Subject; 4]) -> Status {
    let subjects = [day, month, each_day, each_month, Subject::Absent];
    Status::Ready(Box::new(subjects))
}

fn formed(subjects: [Subject; 4]) -> Reads {
    Reads {
        status: limits_status(subjects),
        epoch: Some(19),
        ..Default::default()
    }
}

#[test]
fn budget_delivery_cold_results_keep_periods_and_records_separate() {
    let reads = formed([
        records(Some(1), Some(2)),
        records(None, Some(3)),
        Subject::Absent,
        records(Some(4), None),
    ]);
    let got: Vec<_> = sections(&reads, None)
        .into_iter()
        .map(|section| {
            (
                section.unit,
                section.key.cloned().unwrap(),
                section.accepted,
                section.newer,
                section.value,
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            (Unit::OverallDay, key(1), true, false, None),
            (Unit::OverallDay, key(2), false, true, None),
            (Unit::OverallMonth, key(3), false, false, None),
            (Unit::DefaultMonth, key(4), true, false, None),
        ]
    );
    assert_eq!(reads.link(), Link::Open);
    assert_eq!(
        formed([
            Subject::Absent,
            Subject::Absent,
            Subject::Absent,
            Subject::Absent
        ])
        .link(),
        Link::Hidden
    );
    assert_eq!(
        Reads {
            status: Status::Failed,
            ..reads
        }
        .link(),
        Link::Retry
    );
}

#[test]
fn budget_delivery_keeps_a_newer_waiting_change_distinct_when_pinned() {
    let reads = formed([
        Subject::Absent,
        records(Some(1), Some(2)),
        Subject::Absent,
        Subject::Absent,
    ]);
    let pin = Published {
        unit: Unit::OverallMonth,
        key: key(2),
        value: Saved::Limit(Change::Set(2_000)),
    };
    let shown = sections(&reads, Some(&pin));
    assert_eq!(shown.len(), 2);
    assert_eq!(shown[0].key, Some(&key(2)));
    assert_eq!(shown[0].value, Some(&pin.value));
    assert!(!shown[0].accepted);
    assert_eq!(shown[1].key, Some(&key(1)));
    assert!(shown[1].accepted);
    assert_eq!(shown[1].value, None);
    assert!(
        shown[0].newer,
        "the pinned change is waiting alongside an accepted change of the same period"
    );
}

#[tokio::test]
async fn budget_delivery_retires_old_rows_when_the_period_changes_during_a_read() {
    let mut reads = formed([
        records(Some(1), None),
        Subject::Absent,
        Subject::Absent,
        Subject::Absent,
    ]);
    let old = keys(&reads.status, None);
    let first = reads.turn(19);
    reads.groups.insert(old.clone(), group(first));
    let before = snapshot(
        &old,
        &key(1),
        vec![json!({"machine_id":format!("{:032x}", 4), "state":"applied"})],
    );
    assert!(reads.record_answer(&old, first, Frame::Watch(before.clone())));
    let old_read = reads.turn(19);
    reads.status_read = Some(idle(old_read));
    assert!(reads.due);
    assert!(!reads.status_answer(old_read, Status::Failed));
    assert!(reads.due && reads.status_read.is_none());
    let latest = reads.turn(19);
    reads.status_read = Some(idle(latest));
    reads.due = false;
    let updated = formed([
        Subject::Absent,
        records(Some(2), None),
        Subject::Absent,
        Subject::Absent,
    ]);
    assert!(reads.status_answer(latest, updated.status));
    let window = App::default().windows.first_id();
    reads.views.insert(
        window,
        Viewing {
            visit: Visit {
                window,
                pane: 1,
                version: 1,
            },
            pin: None,
        },
    );
    assert!(reads.reconcile(19, |turn, keys, _| {
        assert_eq!(keys, [key(2)].into());
        group(turn)
    }));
    assert!(!reads.record_answer(&old, first, Frame::Watch(before)));
    let shown = sections(&reads, None);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].unit, Unit::OverallMonth);
    assert_eq!(shown[0].key, Some(&key(2)));
    assert!(shown[0].status.is_none());
    assert!(!reads.due);
}

#[test]
fn budget_delivery_published_removal_stays_first_even_after_replacement() {
    let mut reads = formed([
        records(Some(1), None),
        Subject::Absent,
        Subject::Absent,
        records(Some(2), None),
    ]);
    let pin = Published {
        unit: Unit::DefaultMonth,
        key: key(2),
        value: Saved::Limit(Change::Remove),
    };
    let pinned = sections(&reads, Some(&pin));
    assert_eq!(pinned.len(), 2);
    assert_eq!(pinned[0].key, Some(&pin.key));
    assert_eq!(pinned[0].value, Some(&pin.value));
    assert!(pinned[0].status.is_none());
    reads.status = limits_status([
        records(Some(2), None),
        Subject::Absent,
        Subject::Absent,
        records(Some(3), None),
    ]);
    let replaced = sections(&reads, Some(&pin));
    assert_eq!(replaced[0].key, Some(&key(2)));
    assert_eq!(replaced[0].unit, Unit::DefaultMonth);
    assert!(!replaced[0].accepted);
    assert_eq!(
        replaced[1].key, None,
        "a foreign section must not get the pinned record"
    );
    assert_eq!(replaced[2].key, Some(&key(3)));
    assert_eq!(replaced[2].value, None);
}

#[test]
fn budget_delivery_restore_rejects_a_stale_amount_or_accepted_key_and_pending_only() {
    let unit = Unit::OverallDay;
    let pin = Published {
        unit,
        key: key(1),
        value: Saved::Limit(Change::Set(2_000)),
    };
    let mut reads = formed([
        records(Some(1), Some(2)),
        Subject::Absent,
        Subject::Absent,
        Subject::Absent,
    ]);
    assert!(proven(&reads.status, Some(&pin), unit, &key(1), 2_000));
    assert!(!proven(&reads.status, Some(&pin), unit, &key(1), 2_001));
    let same_id = RecordKey::new(pin.key.id(), "b".repeat(64)).unwrap();
    assert!(!proven(&reads.status, Some(&pin), unit, &same_id, 2_000));
    assert!(!proven(&reads.status, None, unit, &key(1), 2_000));
    reads.status = limits_status([
        Subject::Records(SettingRecords {
            accepted: Some(same_id),
            pending: None,
        }),
        Subject::Absent,
        Subject::Absent,
        Subject::Absent,
    ]);
    assert!(!proven(&reads.status, Some(&pin), unit, &key(1), 2_000));
    reads.status = limits_status([
        records(Some(2), None),
        Subject::Absent,
        Subject::Absent,
        Subject::Absent,
    ]);
    assert!(!proven(&reads.status, Some(&pin), unit, &key(1), 2_000));
    reads.status = limits_status([
        records(None, Some(1)),
        Subject::Absent,
        Subject::Absent,
        Subject::Absent,
    ]);
    assert!(!proven(&reads.status, Some(&pin), unit, &key(1), 2_000));
}

fn idle(turn: Turn) -> Task {
    Task(
        turn,
        tokio::spawn(std::future::pending::<()>()).abort_handle(),
    )
}

fn group(turn: Turn) -> Group {
    Group {
        turn,
        _watch: idle(turn),
        read: Some(idle(turn)),
        snapshot: None,
        watched: false,
    }
}

#[tokio::test]
async fn budget_delivery_windows_share_a_single_group_until_the_last_closes() {
    use crate::state::window::{Opening, WindowState, Windows};

    let window = || {
        WindowState::new(Opening {
            view: alfonso_core::views::initial_views(None).remove(0),
            rail_open: false,
            rail_place_rows: None,
            rail_list: Default::default(),
            focus: String::new(),
            alone: None,
            looks_only: true,
        })
    };
    let mut windows = Windows::one(window());
    windows.add(window());
    let mut reads = formed([
        records(Some(1), None),
        Subject::Absent,
        Subject::Absent,
        Subject::Absent,
    ]);
    for window in windows.ids() {
        reads.views.insert(
            window,
            Viewing {
                visit: Visit {
                    window,
                    pane: 1,
                    version: 1,
                },
                pin: None,
            },
        );
    }
    let mut tasks = Vec::new();
    assert!(reads.reconcile(19, |turn, keys, _| {
        let watch = tokio::spawn(std::future::pending::<()>());
        let read = tokio::spawn(std::future::pending::<()>());
        let group = Group {
            turn,
            _watch: Task(turn, watch.abort_handle()),
            read: Some(Task(turn, read.abort_handle())),
            snapshot: None,
            watched: false,
        };
        tasks.push((watch, read));
        assert_eq!(keys, [key(1)].into());
        group
    }));
    assert_eq!(reads.groups.len(), 1);
    assert_eq!(tasks.len(), 1);
    assert!(!reads.reconcile(19, |_, _, _| panic!("unchanged keys started another group")));
    reads.views.remove(&windows.first_id());
    assert!(!reads.reconcile(19, |_, _, _| panic!("remaining window restarted the group")));
    assert_eq!(reads.groups.len(), 1);
    reads.views.clear();
    assert!(!reads.reconcile(19, |_, _, _| panic!("closed results started a group")));
    assert!(reads.groups.is_empty());
    let (watch, read) = tasks.pop().unwrap();
    assert!(watch.await.unwrap_err().is_cancelled());
    assert!(read.await.unwrap_err().is_cancelled());
}

fn snapshot(keys: &Keys, known: &RecordKey, targets: Vec<Value>) -> Snapshot {
    let records = keys.iter().map(|key| if key == known {
        json!({"id": key.id(), "digest": key.digest(), "known": true, "kind": "fleet-setting/v1", "targets_complete": false, "targets": targets})
    } else {
        json!({"id": key.id(), "digest": key.digest(), "known": false})
    }).collect::<Vec<_>>();
    RecordSet::new(keys.iter().cloned().collect())
        .unwrap()
        .decode(&serde_json::to_vec(&json!({"records": records})).unwrap())
        .unwrap()
}

#[tokio::test]
async fn budget_delivery_watch_replaces_the_snapshot_and_rejects_a_late_read() {
    let mut reads = formed([
        records(Some(1), Some(2)),
        Subject::Absent,
        Subject::Absent,
        Subject::Absent,
    ]);
    let keys = keys(&reads.status, None);
    let turn = reads.turn(19);
    reads.groups.insert(keys.clone(), group(turn));
    let target = |n: u8| json!({"machine_id": format!("{n:032x}"), "state": "pending"});
    let older = snapshot(&keys, &key(1), vec![target(3), target(4)]);
    assert!(reads.record_answer(&keys, turn, Frame::Watch(older.clone())));
    reads.due = false;
    let newer = snapshot(
        &keys,
        &key(1),
        vec![
            target(4),
            json!({"machine_id": "invalid", "state": "pending"}),
            target(5),
        ],
    );
    assert!(reads.record_answer(&keys, turn, Frame::Watch(newer.clone())));
    assert!(
        reads.due,
        "delivery changes must ask for fresh subject status"
    );
    reads.due = false;
    assert!(!reads.record_answer(&keys, turn, Frame::Watch(newer)));
    assert!(
        !reads.due,
        "unchanged snapshots must not start a status loop"
    );
    assert!(!reads.record_answer(&keys, turn, Frame::Read(Some(older))));
    let held = sections(&reads, None);
    let current = held[0].status.unwrap();
    assert_eq!(
        current.targets.keys().cloned().collect::<Vec<_>>(),
        [format!("{:032x}", 4), format!("{:032x}", 5)]
    );
    assert!(!current.targets_complete);
    assert!(
        held[1].status.is_none(),
        "unknown pending record inherits no targets"
    );
}

#[tokio::test]
async fn budget_delivery_initial_read_rechecks_subjects_but_an_equal_watch_does_not() {
    let mut reads = formed([
        records(Some(1), None),
        Subject::Absent,
        Subject::Absent,
        Subject::Absent,
    ]);
    let keys = keys(&reads.status, None);
    let turn = reads.turn(19);
    reads.groups.insert(keys.clone(), group(turn));
    let reply = snapshot(&keys, &key(1), Vec::new());
    assert!(reads.record_answer(&keys, turn, Frame::Read(Some(reply.clone()))));
    assert!(reads.due);
    reads.due = false;
    assert!(!reads.record_answer(&keys, turn, Frame::Watch(reply)));
    assert!(!reads.due);
}

#[tokio::test]
async fn budget_delivery_reconnect_retires_reads_and_watches_even_for_the_same_keys() {
    let mut reads = formed([
        records(Some(1), None),
        Subject::Absent,
        Subject::Absent,
        Subject::Absent,
    ]);
    let keys = keys(&reads.status, None);
    let turn = reads.turn(19);
    reads.status_read = Some(idle(turn));
    reads.groups.insert(keys.clone(), group(turn));
    assert!(reads.reset(Some(20)));
    assert!(reads.groups.is_empty());
    assert!(reads.status_read.is_none());
    assert!(reads.due);
    let new = reads.turn(20);
    reads.groups.insert(keys.clone(), group(new));
    reads.status_read = Some(idle(new));
    reads.due = false;
    assert!(!reads.status_answer(turn, Status::Failed));
    assert!(!reads.record_answer(
        &keys,
        turn,
        Frame::Watch(snapshot(&keys, &key(1), Vec::new()))
    ));
    assert!(reads.status_answer(new, Status::Failed));
    assert_eq!(reads.status, Status::Failed);
}

#[test]
fn budget_delivery_equal_generation_pending_is_not_accepted_or_redirected() {
    let row = json!({
        "module_id": "a", "pointer": "/limit", "subject_key": "46002466ced20c024f7a55f0e7fa06c6",
        "record_id": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "record_digest": "c".repeat(64),
        "state": "applied", "generation": 3, "overridden": [],
        "pending": {"record_id": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "record_digest": "d".repeat(64), "state": "waiting", "generation": 3}
    });
    let rows = [serde_json::from_value(row).unwrap()];
    let records = SettingRecords::from_status(&rows, "a", "/limit")
        .unwrap()
        .unwrap();
    assert_eq!(
        records.accepted.unwrap().id(),
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
    );
    assert_eq!(
        records.pending.unwrap().id(),
        "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
    );
    assert!(
        SettingRecords::from_status(&rows, "a", "/other")
            .unwrap()
            .is_none()
    );
}
