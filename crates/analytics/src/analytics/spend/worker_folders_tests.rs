use super::*;
use crate::wire::analytics::report::report_scoped;
use chrono::Utc;
use serde_json::{Value, json};

macro_rules! sample {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/astrocyte-report-worker-folders-v1-pretag/",
            $name,
            ".json"
        ))
    };
}

fn month() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2025, 2, 1, 12, 0, 0).unwrap()
}

fn analytics(computers: Computers, folds: bool) -> Analytics {
    let mut held = Analytics {
        tab: Tab::Explore,
        ..Analytics::default()
    };
    held.set_computers(computers);
    held.set_worker_folders(folds);
    held.set_span(Span::Custom {
        first: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
        last: NaiveDate::from_ymd_opt(2025, 1, 31).unwrap(),
    });
    held.set_dimension(true, Grouping::Project);
    held.set_dimension(false, Grouping::Model);
    held
}

fn recorded_params(recording: &[u8]) -> Value {
    serde_json::from_slice::<Value>(recording).unwrap()["params"].clone()
}

#[test]
fn worker_folders_exact_month_and_fleet_requests_depend_on_capability() {
    for (computers, folded_sample) in [
        (Computers::This, sample!("month-range").as_slice()),
        (Computers::All, sample!("fleet-older-peer").as_slice()),
    ] {
        let mut held = analytics(computers, false);
        let clock = Instant::now();
        let legacy = held.begin_reads(month(), "UTC", clock).reports;
        let [table] = legacy.as_slice() else {
            panic!("legacy table alone")
        };
        let mut expected = recorded_params(sample!("legacy-range"));
        expected["grouping"] = json!(["project", "model"]);
        if computers == Computers::All {
            expected["computers"] = json!("fleet");
        }
        assert_eq!(table.request.params(), expected);

        held.set_worker_folders(true);
        let folded = held.begin_reads(month(), "UTC", clock).reports;
        let [table, companion] = folded.as_slice() else {
            panic!("folded table and count")
        };
        expected["worker_folders"] = json!("in_repository");
        assert_eq!(table.request.params(), expected);
        assert_eq!(companion.request.params(), recorded_params(folded_sample));
        assert!(held.begin_reads(month(), "UTC", clock).reports.is_empty());

        held.set_dimension(false, Grouping::Provider);
        let next = held.begin_reads(month(), "UTC", clock).reports;
        let [table, companion] = next.as_slice() else {
            panic!("new table and count")
        };
        expected["grouping"] = json!(["project", "provider"]);
        assert_eq!(table.request.params(), expected);
        assert_eq!(companion.request.params(), recorded_params(folded_sample));
    }
}

#[test]
fn worker_folders_pressed_project_and_unknown_keep_the_filter_on_overview() {
    for folded in [false, true] {
        for (project, fixture) in [
            ("/example/project", sample!("pressed-repository").as_slice()),
            (
                UNKNOWN_WORKER_REPOSITORY,
                sample!("unknown-repository").as_slice(),
            ),
        ] {
            let mut held = analytics(Computers::This, folded);
            held.open(&Target {
                place: Place::Cell {
                    row: Key::Named(project.into()),
                    column: None,
                },
                steps: vec![(Grouping::Project, Key::Named(project.into()))],
            });
            assert_eq!(held.tab, Tab::Overview);
            let asks = held.begin_reads(month(), "UTC", Instant::now()).reports;
            assert!(
                asks.iter()
                    .all(|ask| ask.key.row_use != RowUse::WorkerCheckouts)
            );
            let mut expected = recorded_params(fixture);
            // Opening a row charts its work by model and day, rather than asking
            // again for the project range the person already saw.
            expected["grain"] = json!("day");
            expected["grouping"] = json!(["model"]);
            if !folded {
                expected.as_object_mut().unwrap().remove("worker_folders");
            }
            assert_eq!(asks[0].request.params(), expected);
            assert!(asks.iter().all(|ask| {
                let params = ask.request.params();
                params["where"]["project"] == json!([project])
                    && params.get("worker_folders").is_some() == folded
            }));
        }
    }
}

fn headings(held: &Analytics) -> BTreeMap<String, Option<String>> {
    explore(held, &Names::default(), &Machines::default(), false)
        .table
        .unwrap()
        .rows
        .into_iter()
        .map(|row| (row.heading.name, row.heading.worker_checkouts))
        .collect()
}

#[test]
fn worker_folders_table_does_not_wait_or_sum_days_and_keeps_legacy_rows() {
    let mut held = analytics(Computers::This, true);
    let at = month();
    let clock = Instant::now();
    let reads = held.begin_reads_on(at, "UTC", clock, 1).reports;
    let [table, companion] = reads.as_slice() else {
        panic!("two reads")
    };
    let by_day = report_scoped(sample!("month-by-day"), Computers::This).unwrap();
    assert!(held.apply_report_at(table, Ok(by_day.clone()), 1, at, "UTC"));
    assert!(held.advance_display(at, clock));
    assert!(
        held.can_act_on_content(),
        "the count does not hold back the table"
    );
    let missing = BTreeMap::from([
        ("/example/project".into(), None),
        ("No folder".into(), None),
        ("Worker checkouts of an unknown repository".into(), None),
    ]);
    assert_eq!(headings(&held), missing);

    assert!(held.apply_report_at(companion, Ok(by_day), 1, at, "UTC"));
    held.advance_display(at, clock);
    assert_eq!(
        headings(&held),
        missing,
        "even a bucketed companion cannot supply distinct counts"
    );

    let mut range: Value = serde_json::from_slice(sample!("month-range")).unwrap();
    let rows = range["result"]["rows"].as_array_mut().unwrap();
    let repo = rows
        .iter_mut()
        .find(|row| row["project"] == "/example/project")
        .unwrap();
    repo["worker_checkouts"] = json!(12);
    let mut one = repo.clone();
    one["project"] = json!("/example/one");
    one["worker_checkouts"] = json!(1);
    rows.push(one);
    let range = report_scoped(&serde_json::to_vec(&range).unwrap(), Computers::This).unwrap();
    held.reports.tracker_restarted();
    let refreshed = held.begin_reads_on(at, "UTC", clock, 1).reports;
    let [table, companion] = refreshed.as_slice() else {
        panic!("two refreshed reads")
    };
    assert!(held.apply_report_at(table, Ok(range.clone()), 1, at, "UTC"));
    assert!(held.apply_report_at(companion, Ok(range), 1, at, "UTC"));
    assert!(held.advance_display(at, clock));
    assert_eq!(
        headings(&held),
        BTreeMap::from([
            (
                "/example/project".into(),
                Some("12 worker checkouts".into())
            ),
            ("/example/one".into(), Some("1 worker checkout".into())),
            ("No folder".into(), None),
            ("Worker checkouts of an unknown repository".into(), None),
        ])
    );

    held.set_worker_folders(false);
    let old = held.begin_reads_on(at, "UTC", clock, 1).reports;
    let [table] = old.as_slice() else {
        panic!("legacy table only")
    };
    let legacy = report_scoped(sample!("legacy-range"), Computers::This).unwrap();
    assert!(held.apply_report_at(table, Ok(legacy), 1, at, "UTC"));
    assert!(held.advance_display(at, clock));
    assert_eq!(
        headings(&held),
        BTreeMap::from([
            ("Not known".into(), None),
            ("/example/project".into(), None),
            ("/example/worktrees/53c3dd65319e9709/bg_three".into(), None),
            ("/example/worktrees/b8c7d3b82ccbc8da/bg_one".into(), None),
            ("/example/worktrees/b8c7d3b82ccbc8da/bg_two".into(), None),
        ])
    );
}
