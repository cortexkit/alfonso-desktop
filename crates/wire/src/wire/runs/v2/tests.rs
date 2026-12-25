//! The recorded v2 replies, read through the same decoders the app uses.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::wire::Reach;
use crate::wire::runs::Reference;

/// One of Spending Tracker's recorded v2 replies. The path starts at the
/// crate, because a relative one would be read from wherever the macro is
/// used.
macro_rules! sample {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/usage-runs-v2/",
            $name,
            ".json"
        ))
        .as_slice()
    };
}

mod constructed;
mod detail_pages;
mod listing;
mod populated;
mod references;
mod requests;

const COMPUTER: &str = "00000000000000000000000000000001";

/// The query the recordings were made with, unless a case says otherwise:
/// `[0, 250)`, no filter, managed usage only.
fn query() -> Query {
    Query {
        range: Range {
            from_ms: 0,
            to_ms: 250,
        },
        filter: Filter::default(),
        include_unmanaged: false,
    }
}

fn job(job_kind: JobKind, id: &str) -> ExecutionKey {
    ExecutionKey {
        computer: COMPUTER.into(),
        id: ExecutionId::Job {
            job_kind,
            id: id.into(),
        },
    }
}

fn broca(run_id: &str) -> ExecutionKey {
    ExecutionKey {
        computer: COMPUTER.into(),
        id: ExecutionId::Run(RunHandle::Broca {
            run_id: run_id.into(),
        }),
    }
}

fn thalamus(turn_id: &str) -> ExecutionKey {
    ExecutionKey {
        computer: COMPUTER.into(),
        id: ExecutionId::Run(RunHandle::Thalamus {
            turn_id: turn_id.into(),
        }),
    }
}

fn mason() -> ExecutionKey {
    job(JobKind::Worker, "bg_mason_sample")
}

fn gather() -> ExecutionKey {
    job(JobKind::Sidekick, "sk_sample_gather")
}

fn pi_turn() -> ExecutionKey {
    thalamus("sample-pi-turn")
}

fn list(body: &[u8]) -> ListPage {
    ListPage::decode(body, &query()).unwrap()
}

fn keys(rows: &[Execution]) -> Vec<ExecutionKey> {
    rows.iter().map(|row| row.key.clone()).collect()
}

/// A refusal body as the client hands it over: a module refusal, not bytes.
fn refused(body: &[u8]) -> Failure {
    let frame: Value = serde_json::from_slice(body).unwrap();
    Failure::of_call(&CallError::Module(
        serde_json::from_value(frame["error"].clone()).unwrap(),
    ))
}

fn edited(body: &[u8], edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut frame: Value = serde_json::from_slice(body).unwrap();
    edit(&mut frame);
    serde_json::to_vec(&frame).unwrap()
}

/// Mason's job as recorded: two calls, one of them covered by a plan, and
/// the other still awaiting a price, so there is no recorded cost.
fn assert_mason_whole(figures: &Figures) {
    assert_eq!(figures.calls, 2);
    assert_eq!(figures.covered_by_plan_calls, 1);
    assert_eq!(figures.tokens.input, Some(222));
    assert_eq!(figures.tokens.output, None);
    assert!(figures.cost.is_empty());
    assert_eq!(figures.deduced, None);
    assert_eq!(figures.fee_share, None);
    assert_eq!(figures.list_value.currency, "USD");
    assert_eq!(figures.list_value.nanos, 0);
    assert_eq!(figures.list_value.not_yet_valued_hours, 1);
}

#[test]
fn the_rows_read_routes_exactly_like_the_list() {
    assert_eq!(Op::UsageRunsRows.name(), "usage.runs.rows");
    assert_eq!(Op::UsageRunsRows.module(), "astrocyte");
    assert_eq!(Op::UsageRunsRows.target(), Op::UsageRunsList.target());
    assert_eq!(Op::UsageRunsRows.reach(), Reach::ThisComputer);
    assert_eq!(Op::UsageRunsRows.reach(), Op::UsageRunsList.reach());
    assert_eq!(
        Op::UsageRunsRows.far_module(),
        Op::UsageRunsList.far_module()
    );
}

#[test]
fn every_read_and_the_watch_ask_for_version_two_on_the_local_management_surface() {
    let list = ListRequest {
        query: query(),
        limit: PAGE,
        after: None,
    };
    let rows = RowsRequest {
        query: query(),
        keys: vec![mason()],
    };
    let detail = DetailRequest {
        key: mason(),
        range: None,
        limit: PAGE,
        after: None,
    };
    let sent = [
        (Op::UsageRunsList, list.params().unwrap(), "usage.runs.list"),
        (Op::UsageRunsRows, rows.params().unwrap(), "usage.runs.rows"),
        (
            Op::UsageRunsDetail,
            detail.params().unwrap(),
            "usage.runs.detail",
        ),
        (
            Op::UsageRunsSubscribe,
            subscribe_params(),
            "usage.runs.subscribe",
        ),
    ];
    for (op, params, method) in sent {
        let (target, _, body) = crate::wire::request(op, &params);
        assert!(matches!(
            target,
            subc_protocol::RouteTarget::ManagementSurface { ref module_id } if module_id == "astrocyte"
        ));
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["method"], method);
        assert_eq!(body["params"]["v"], 2, "{method}");
    }
    assert_eq!(subscribe_params(), json!({"v": 2}));
}

#[test]
fn unmanaged_usage_is_its_own_group_and_only_when_asked_for() {
    let with = list(sample!("list-with-unmanaged"));
    let without = list(sample!("list-without-unmanaged"));
    assert_eq!(with.rows, without.rows);
    assert_eq!(keys(&with.rows), vec![gather(), mason(), pi_turn()]);
    assert_eq!((with.skipped, with.totals.skipped), (0, 0));
    assert_eq!(with.revision, 7);
    assert!(with.retired.is_empty());
    assert_eq!(with.next, None);

    let totals = &with.totals;
    assert_eq!(
        (totals.executions, totals.running, totals.unknown),
        (3, 2, 1)
    );
    assert_eq!(
        (totals.pending_measurements, totals.unpriced_measurements),
        (4, 0)
    );
    assert_eq!(totals.covered_by_plan_calls, 1);
    assert!(totals.cost.is_empty());
    assert_eq!(totals.deduced, None);
    assert_eq!(
        totals.deduced_coverage,
        Some(DeducedCoverage {
            calls: 5,
            valued_calls: 0,
        })
    );
    assert_eq!(totals.unspread_fees, None);
    let earlier = totals.earlier_calls.as_ref().unwrap();
    assert_eq!(earlier.len(), 1);
    assert_eq!(earlier[0].reason, EarlierReason::NotARun);
    assert_eq!(earlier[0].figures.calls, 1);
    assert_eq!(earlier[0].figures.tokens.input, Some(95));
    assert_eq!(earlier[0].figures.list_value.not_yet_valued_hours, 1);
    let unmanaged = totals.unmanaged.as_ref().unwrap();
    assert_eq!(unmanaged.len(), 1);
    assert_eq!(unmanaged[0].harness.as_deref(), Some("codex"));
    assert_eq!(unmanaged[0].figures.calls, 1);
    assert_eq!(unmanaged[0].figures.tokens.input, Some(93));
    assert_eq!(unmanaged[0].figures.deduced, None);

    // Without unmanaged usage its group is absent, not empty, and the calls
    // it held leave the totals the service gives.
    let totals = &without.totals;
    assert_eq!(totals.unmanaged, None);
    assert_eq!(totals.earlier_calls, with.totals.earlier_calls);
    assert_eq!(totals.pending_measurements, 3);
    assert_eq!(
        totals.deduced_coverage,
        Some(DeducedCoverage {
            calls: 4,
            valued_calls: 0,
        })
    );
}

#[test]
fn each_row_reads_its_runners_attribution_status_and_transcript() {
    let page = list(sample!("list-with-unmanaged"));
    let [gather, mason, pi] = &page.rows[..] else {
        panic!("three rows");
    };

    // A sidekick job that has made no calls: not a recorded zero.
    assert!(gather.no_calls);
    assert_eq!(gather.status, Status::Running);
    assert_eq!(gather.start_source, StartSource::Job);
    assert_eq!(gather.started_at_ms, Some(130));
    assert_eq!(gather.ended_at_ms, None);
    assert_eq!(gather.title.as_deref(), Some("Gather context"));
    assert_eq!(gather.attribution.workload.as_deref(), Some("sidekick"));
    assert_eq!(
        gather.attribution.task.as_deref(),
        Some("prefrontal.sidekick.gather")
    );
    assert_eq!(gather.attribution.alfonso, None);
    assert!(gather.runners.is_empty());
    assert!(gather.models.is_empty());
    assert_eq!(gather.transcript, Some(Transcript::NoRuns));
    assert_eq!(gather.whole.calls, 0);
    assert_eq!(gather.range.as_ref().unwrap().calls, 0);

    // A worker job and its follow-up: one row, two runs of one session.
    assert!(!mason.no_calls);
    assert_eq!(mason.sort_start_ms, 100);
    assert_eq!(mason.attribution.workload.as_deref(), Some("mason"));
    assert_eq!(
        mason.runners,
        vec![Runner {
            runner: Some(RunnerKind::Broca),
            harness: Some("broca".into()),
        }]
    );
    assert_mason_whole(&mason.whole);
    assert_mason_whole(mason.range.as_ref().unwrap());
    assert_eq!(mason.models.len(), 1);
    assert_eq!(mason.models[0].provider.as_deref(), Some("sample-provider"));
    assert_eq!(mason.models[0].model.as_deref(), Some("sample-model"));
    assert_mason_whole(&mason.models[0].whole);
    let Some(Transcript::Runs(runs)) = &mason.transcript else {
        panic!("the job's runs");
    };
    assert_eq!(
        runs.iter()
            .map(|run| run.run_id.as_deref().expect("a billed run"))
            .collect::<Vec<_>>(),
        ["run_mason_follow_up", "run_mason_initial"]
    );
    assert!(runs.iter().all(|run| run.runner == Some(RunnerKind::Broca)
        && run.session.as_deref() == Some("alfonso:bg_mason_sample")));

    // A Pi turn Thalamus held, seen only through its payer's first call.
    assert_eq!(pi.status, Status::Unknown);
    assert_eq!(pi.start_source, StartSource::FirstCall);
    assert_eq!(pi.attribution.alfonso.as_deref(), Some("sample-head"));
    assert_eq!(pi.attribution.workload.as_deref(), Some("interactive"));
    assert_eq!(
        pi.runners,
        vec![Runner {
            runner: Some(RunnerKind::Thalamus),
            harness: Some("pi".into()),
        }]
    );
    // Its run id is the runner's own, not the turn id in its key, and this
    // recording predates the hosting program's name.
    assert_eq!(
        pi.transcript,
        Some(Transcript::Runs(vec![Locator {
            runner: Some(RunnerKind::Thalamus),
            run_id: Some("sample-pi-run".into()),
            session: None,
            host_harness: None,
            host_session: Some("sample-session".into()),
            chat: Reference::Absent,
            start_mid: Reference::Absent,
            first_reply_mid: Reference::Absent,
        }]))
    );
    assert_eq!(pi.whole.calls, 1);
    assert_eq!(pi.whole.tokens.input, Some(90));
}

#[test]
fn a_filtered_list_carries_its_own_totals() {
    let work = list(sample!("list-work-filter"));
    assert_eq!(keys(&work.rows), vec![gather(), mason()]);
    let totals = &work.totals;
    assert_eq!(
        (totals.executions, totals.running, totals.unknown),
        (2, 2, 0)
    );
    assert_eq!(totals.pending_measurements, 1);
    assert_eq!(totals.covered_by_plan_calls, 1);
    assert_eq!(
        totals.deduced_coverage,
        Some(DeducedCoverage {
            calls: 2,
            valued_calls: 0,
        })
    );
    // Given and empty, which is not the same as not given.
    assert_eq!(totals.earlier_calls, Some(vec![]));
    assert_eq!(totals.unmanaged, None);

    let runner = list(sample!("list-runner-filter"));
    assert_eq!(keys(&runner.rows), vec![mason(), pi_turn()]);
    let totals = &runner.totals;
    assert_eq!(
        (totals.executions, totals.running, totals.unknown),
        (2, 1, 1)
    );
    assert_eq!(totals.pending_measurements, 2);
    assert_eq!(
        totals.deduced_coverage,
        Some(DeducedCoverage {
            calls: 3,
            valued_calls: 0,
        })
    );
}

#[test]
fn a_retried_worker_is_a_second_job() {
    let page = list(sample!("list-worker-retry"));
    assert_eq!(
        keys(&page.rows),
        vec![
            job(JobKind::Worker, "bg_worker_retry"),
            job(JobKind::Worker, "bg_worker_first"),
        ]
    );
    let [retry, first] = &page.rows[..] else {
        panic!("two rows");
    };
    assert_eq!(
        (retry.status, retry.terminal.as_deref()),
        (Status::Succeeded, Some("succeeded"))
    );
    assert_eq!(
        (first.status, first.terminal.as_deref()),
        (Status::Failed, Some("failed"))
    );
    assert_eq!(
        (first.started_at_ms, first.ended_at_ms),
        (Some(100), Some(110))
    );
    assert!(retry.no_calls && first.no_calls);
    assert_eq!(page.totals.executions, 2);
}

#[test]
fn a_first_page_keeps_its_cursor_and_a_missing_start() {
    let page = list(sample!("list-first-page"));
    assert_eq!(page.revision, 4);
    assert_eq!(
        keys(&page.rows),
        vec![broca("paging-newer"), broca("end-first")]
    );
    let ended = &page.rows[1];
    assert_eq!(ended.started_at_ms, None);
    assert_eq!(ended.start_source, StartSource::Unknown);
    assert_eq!(ended.ended_at_ms, Some(140));
    assert_eq!(ended.sort_start_ms, 140);
    // The status names what is shown; the terminal word is detail only.
    assert_eq!(ended.status, Status::Succeeded);
    assert_eq!(ended.terminal.as_deref(), Some("completed"));
    // The whole query's totals, not this page's two rows.
    assert_eq!((page.totals.executions, page.totals.unknown), (4, 3));

    let raw: Value = serde_json::from_slice(sample!("list-first-page")).unwrap();
    let next = ListRequest {
        query: query(),
        limit: PAGE,
        after: page.next.clone(),
    };
    assert_eq!(next.params().unwrap()["after"], raw["result"]["next"]);
}

#[test]
fn a_late_link_retires_runs_from_both_sides_of_the_cursor() {
    let first = list(sample!("list-first-page"));
    let page = list(sample!("list-next-page-retired"));
    assert_eq!(page.revision, 6);
    assert_eq!(page.next, None);
    let group = job(JobKind::Worker, "bg_late_group");
    // One run was on the first page, the other would have followed it.
    assert_eq!(first.rows[0].key, broca("paging-newer"));
    assert_eq!(
        page.retired,
        vec![
            Retirement {
                key: broca("paging-newer"),
                replaced_by: Some(group.clone()),
            },
            Retirement {
                key: broca("paging-older"),
                replaced_by: Some(group.clone()),
            },
        ]
    );
    assert_eq!(keys(&page.rows), vec![group, broca("paging-tail")]);
    let replacement = &page.rows[0];
    assert_eq!(
        replacement.replaces,
        vec![broca("paging-newer"), broca("paging-older")]
    );
    assert_eq!(replacement.sort_start_ms, 110);
    let Some(Transcript::Runs(runs)) = &replacement.transcript else {
        panic!("both runs");
    };
    assert_eq!(runs.len(), 2);
    assert_eq!((page.totals.executions, page.totals.unknown), (3, 2));
}

#[test]
fn a_late_start_is_corrected_without_moving_the_row() {
    let first = list(sample!("list-first-page"));
    let reply = RowsReply::decode(sample!("rows-late-start")).unwrap();
    assert_eq!(reply.revision, 6);
    assert_eq!(keys(&reply.rows), vec![broca("end-first")]);
    let row = &reply.rows[0];
    // The start now known is later than the recorded end, and the row keeps
    // the sort time it had on the first page.
    assert_eq!((row.started_at_ms, row.ended_at_ms), (Some(145), Some(140)));
    assert_eq!(row.start_source, StartSource::Runner);
    assert_eq!(row.sort_start_ms, first.rows[1].sort_start_ms);
    assert_eq!(
        reply.retired,
        vec![Retirement {
            key: broca("paging-newer"),
            replaced_by: Some(job(JobKind::Worker, "bg_late_group")),
        }]
    );
    assert!(reply.left.is_empty());
    assert_eq!(reply.skipped, 0);
}

#[test]
fn a_refresh_names_the_rows_that_left_its_query() {
    let work = RowsReply::decode(sample!("rows-work-left")).unwrap();
    assert_eq!(keys(&work.rows), vec![gather()]);
    assert_eq!(work.left, vec![mason()]);
    assert_eq!(work.revision, 8);
    assert_eq!((work.totals.executions, work.totals.running), (1, 1));

    let runner = RowsReply::decode(sample!("rows-runner-left")).unwrap();
    assert_eq!(keys(&runner.rows), vec![mason()]);
    assert_eq!(runner.left, vec![pi_turn()]);
    let mason = &runner.rows[0];
    assert_eq!(mason.status, Status::Succeeded);
    assert_eq!(mason.ended_at_ms, Some(120));
    assert_eq!(
        (runner.totals.executions, runner.totals.pending_measurements),
        (1, 1)
    );
    assert_eq!((work.skipped, runner.skipped), (0, 0));
}

#[test]
fn a_detail_has_whole_figures_and_range_figures_only_when_asked() {
    let whole = Detail::decode(sample!("detail-whole"), &mason(), None).unwrap();
    assert_eq!(whole.row.key, mason());
    assert_eq!(whole.row.status, Status::Succeeded);
    assert_mason_whole(&whole.row.whole);
    assert_eq!(whole.row.range, None);
    assert_eq!(whole.row.models[0].range, None);
    assert_mason_whole(&whole.row.models[0].whole);
    assert_eq!((whole.next.clone(), whole.skipped), (None, 0));
    let segments: Vec<_> = whole
        .items
        .iter()
        .map(|item| {
            (
                item.segment_ref.as_deref(),
                item.occurred_at_ms,
                item.measurements[0].state.as_str(),
            )
        })
        .collect();
    assert_eq!(
        segments,
        [
            (Some("initial-call"), Some(108), "covered"),
            (Some("follow-up-call"), Some(114), "pending"),
        ]
    );
    let Some(Transcript::Runs(runs)) = &whole.row.transcript else {
        panic!("the job's runs");
    };
    assert_eq!(runs.len(), 2);

    let range = Range {
        from_ms: 112,
        to_ms: 125,
    };
    let ranged = Detail::decode(sample!("detail-range"), &mason(), Some(range)).unwrap();
    // The range holds only the follow-up call; the items are not narrowed.
    let figures = ranged.row.range.as_ref().unwrap();
    assert_eq!(figures.calls, 1);
    assert_eq!(figures.covered_by_plan_calls, 0);
    assert_eq!(figures.tokens.input, Some(114));
    assert_eq!(ranged.row.models[0].range.as_ref().unwrap().calls, 1);
    assert_mason_whole(&ranged.row.whole);
    assert_eq!(ranged.items, whole.items);
    assert_eq!(ranged.row.transcript, whole.row.transcript);
}

#[test]
fn refusals_keep_their_codes() {
    let recorded = [
        (sample!("list-range-too-large"), Refusal::RangeTooLarge),
        (sample!("list-mismatched-cursor"), Refusal::InvalidRequest),
        (sample!("rows-too-many-keys"), Refusal::InvalidRequest),
        (sample!("rows-malformed-key"), Refusal::InvalidRequest),
    ];
    for (body, expected) in recorded {
        let Failure::Refused { code, message } = refused(body) else {
            panic!("a refusal");
        };
        assert_eq!(code, expected);
        assert!(!message.is_empty());
    }
    assert_eq!(
        refused(sample!("rows-malformed-key")),
        Failure::Refused {
            code: Refusal::InvalidRequest,
            message: "runs rows params: empty execution key member".into(),
        }
    );
    for (code, expected) in [
        ("malformed", Refusal::Malformed),
        ("invalid_range", Refusal::InvalidRange),
        ("not_permitted", Refusal::NotPermitted),
        ("not_found", Refusal::NotFound),
        ("reply_too_large", Refusal::Other("reply_too_large".into())),
    ] {
        let body = json!({"error": {"code": code, "message": "refused"}}).to_string();
        assert_eq!(
            refused(body.as_bytes()),
            Failure::Refused {
                code: expected,
                message: "refused".into(),
            }
        );
    }
    let lost = crate::wire::route_dead_for_test();
    assert!(matches!(Failure::of_call(&lost), Failure::Transport(_)));
}

#[test]
fn scoped_fleet_module_refusals_keep_their_codes() {
    // Synthetic module refusals reach the shared sender before any body decoding.
    for (code, expected) in [
        (
            "fleet_unavailable",
            Refusal::Other("fleet_unavailable".into()),
        ),
        ("reply_too_large", Refusal::Other("reply_too_large".into())),
        ("not_permitted", Refusal::NotPermitted),
    ] {
        let error = CallError::Module(
            serde_json::from_value(json!({"code": code, "message": "refused"})).unwrap(),
        );
        assert_eq!(
            Failure::of_call(&error),
            Failure::Refused {
                code: expected,
                message: "refused".into(),
            }
        );
    }
}

#[test]
fn a_success_that_is_not_version_two_is_not_read() {
    let wrong_versions: [fn(&mut Value); 4] = [
        |frame| {
            frame["result"].as_object_mut().unwrap().remove("v");
        },
        |frame| frame["result"]["v"] = json!(1),
        |frame| frame["result"]["v"] = json!("2"),
        // A bare reply without the success wrapper.
        |frame| {
            let bare = frame["result"].take();
            *frame = bare;
        },
    ];
    for wrong in wrong_versions {
        let body = edited(sample!("list-first-page"), wrong);
        assert!(matches!(
            ListPage::decode(&body, &query()),
            Err(Failure::Unreadable(_))
        ));
        let body = edited(sample!("rows-late-start"), wrong);
        assert!(matches!(
            RowsReply::decode(&body),
            Err(Failure::Unreadable(_))
        ));
        let body = edited(sample!("detail-whole"), wrong);
        assert!(matches!(
            Detail::decode(&body, &mason(), None),
            Err(Failure::Unreadable(_))
        ));
    }
}

#[test]
fn the_v2_watch_needs_a_revision_beside_its_cursor() {
    assert_eq!(
        notice(br#"{"cursor":"runs2:opaque","revision":3}"#),
        Ok(Notice { revision: 3 })
    );
    let cursor_only =
        include_bytes!("../../../../../../fixtures/usage-runs-subscribe-v1/notice.json");
    assert!(notice(cursor_only).is_err());
    assert!(notice(br#"{"result":{"cursor":"runs2:opaque","revision":3}}"#).is_err());
    assert!(notice(br#"{"revision":3}"#).is_err());
}
