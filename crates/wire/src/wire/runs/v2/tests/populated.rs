//! Spending Tracker's priced dispatch replies include charges
//! and plan fees. The first recordings cover calls still waiting for prices.

use super::*;

macro_rules! recording {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/usage-runs-v2.2/",
            $name,
            ".json"
        ))
        .as_slice()
    };
}

/// A key with a free amount every month: Spending Tracker takes it off every
/// figure, and gives the free part beside the totals. A run costs here what it
/// costs in a report, on one computer and on all.
#[test]
fn a_run_with_a_free_amount_costs_what_is_billed() {
    macro_rules! free {
        ($name:literal) => {
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../fixtures/usage-runs-v2.5/",
                $name,
                ".json"
            ))
            .as_slice()
        };
    }
    let list = ListPage::decode(free!("list-allowance"), &two_days()).unwrap();
    let refresh = RowsReply::decode(free!("rows-allowance")).unwrap();
    assert_eq!((list.skipped, refresh.skipped), (0, 0));
    assert_eq!(list.totals.cost, [amount("USD", 2_000_001)]);
    assert_eq!(list.totals, refresh.totals);
    assert_eq!(list.rows, refresh.rows);
    // The one run; the rest of the total is a call that belongs to no run.
    assert_eq!(list.rows[0].whole.cost, [amount("USD", 1_250_001)]);
}

fn two_days() -> Query {
    Query {
        range: Range {
            from_ms: 0,
            to_ms: 172_800_000,
        },
        ..query()
    }
}

fn amount(currency: &str, nanos: i64) -> Money {
    Money {
        currency: currency.into(),
        nanos,
    }
}

#[test]
fn a_refresh_preserves_both_currencies_and_both_days_of_fees() {
    let list = ListPage::decode(recording!("list-money"), &two_days()).unwrap();
    let refresh = RowsReply::decode(recording!("rows-money")).unwrap();
    assert_eq!(
        (list.skipped, refresh.skipped, list.totals.skipped),
        (0, 0, 0)
    );
    assert_eq!(list.rows, refresh.rows);
    assert_eq!(list.totals, refresh.totals);
    let [single, paid] = &list.rows[..] else {
        panic!("expected a run and a job")
    };
    let detail = Detail::decode(
        recording!("detail-model-runner"),
        &broca("sample-multi-currency"),
        Some(two_days().range),
    )
    .unwrap();
    assert_eq!(detail.row, *single);
    assert_eq!((detail.items.len(), detail.skipped), (2, 0));
    assert_eq!(
        single.whole.cost,
        [amount("EUR", 75_000_000), amount("USD", 125_000_000)]
    );
    let Some(Transcript::Runs(runs)) = &single.transcript else {
        panic!("expected a standalone run")
    };
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].session.as_deref(), Some("sample-model-session"));

    let figures = paid.range.as_ref().unwrap();
    assert_eq!(figures.covered_by_plan_calls, 1);
    assert_eq!(figures.cost, [amount("USD", 250_000_000)]);
    assert_eq!(figures.fee_share, Some(amount("USD", 6_451_612_903)));
    assert_eq!(figures.deduced.as_ref().unwrap().nanos, 6_701_612_903);
    let tokens = figures.tokens;
    assert_eq!(
        (
            tokens.cache_write,
            tokens.cache_write_5m,
            tokens.cache_write_1h
        ),
        (Some(100_000), Some(30_000), Some(70_000))
    );
    assert_eq!(
        list.totals.unspread_fees,
        Some(amount("USD", 6_451_612_903))
    );
    assert_eq!(
        list.totals.cost,
        [amount("EUR", 75_000_000), amount("USD", 375_000_000)]
    );
    // Both releases speak v2. The newer total excludes the one fee day
    // that no call carried; the row prices and the separate fee stay put.
    let earlier = ListPage::decode(
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/usage-runs-v2.1/list-money.json"
        )),
        &two_days(),
    )
    .unwrap();
    assert_eq!(earlier.rows, list.rows);
    assert_eq!(earlier.totals.unspread_fees, list.totals.unspread_fees);
    assert_eq!(earlier.totals.deduced.unwrap().nanos, 13_278_225_806);
    let total = list.totals.deduced.unwrap();
    assert_eq!(total.nanos, 6_826_612_903);
    assert_eq!(
        total.nanos,
        375_000_000 + figures.fee_share.as_ref().unwrap().nanos
    );
}

#[test]
fn the_two_calls_of_a_job_page_separately_but_keep_the_same_job_and_both_runs() {
    let key = job(JobKind::Worker, "bg_sample_paid");
    let range = Some(two_days().range);
    let first = Detail::decode(recording!("detail-job-first"), &key, range).unwrap();
    let next = Detail::decode(recording!("detail-job-next"), &key, range).unwrap();
    assert_eq!(first.row.key, key);
    assert_eq!(first.row, next.row);
    assert_eq!((first.skipped, next.skipped), (0, 0));
    let request = DetailRequest {
        key,
        range,
        limit: 1,
        after: first.next,
    };
    let recorded: Value = serde_json::from_slice(recording!("detail-job-first")).unwrap();
    assert!(recorded["result"]["next"].is_string());
    assert_eq!(
        request.params().unwrap()["after"],
        recorded["result"]["next"]
    );
    assert!(next.next.is_none());
    assert_eq!((first.items.len(), next.items.len()), (1, 1));
    assert_eq!(
        first.items[0].segment_ref.as_deref(),
        Some("sample-covered")
    );
    assert_eq!(next.items[0].segment_ref.as_deref(), Some("sample-metered"));
    let Some(Transcript::Runs(runs)) = first.row.transcript else {
        panic!("expected the job’s member runs")
    };
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].run_id.as_deref(), Some("sample-covered-run"));
    assert_eq!(runs[1].run_id.as_deref(), Some("sample-metered-run"));
    assert_eq!(runs[0].session.as_deref(), Some("sample-job-session"));
    assert_eq!(runs[0].session, runs[1].session);
}

#[test]
fn only_the_payer_supplies_the_exact_thalamus_location() {
    let key = thalamus("sample-payer-turn");
    let before = Detail::decode(recording!("detail-thalamus-no-payer"), &key, None).unwrap();
    assert_eq!(before.row.key, key);
    assert_eq!(
        before.row.transcript, None,
        "a bound session reference alone cannot open a transcript"
    );
    let after = Detail::decode(recording!("detail-thalamus"), &key, None).unwrap();
    assert_eq!(after.row.key, key);
    assert_eq!(after.items.len(), 2);
    assert_eq!(after.items[0].step_ref.as_deref(), Some("sample-earliest"));
    assert_eq!(
        after.row.transcript,
        Some(Transcript::Runs(vec![Locator {
            runner: Some(RunnerKind::Thalamus),
            run_id: Some("sample-host-run".into()),
            session: None,
            host_harness: Some("Pi Native".into()),
            host_session: Some("sample-native-session".into()),
            chat: Reference::Absent,
            start_mid: Reference::Absent,
            first_reply_mid: Reference::Absent,
        }]))
    );
}

#[test]
fn a_missing_rate_does_not_hide_the_work_or_combine_the_two_earlier_groups() {
    let list = ListPage::decode(recording!("list-diagnostics"), &two_days()).unwrap();
    assert_eq!(
        (list.rows.len(), list.skipped, list.totals.skipped),
        (1, 0, 0)
    );
    let row = &list.rows[0];
    assert_eq!(
        row.attribution,
        Attribution {
            alfonso: Some("sample-alfonso".into()),
            parent_alfonso: None,
            project_id: Some("sample-project".into()),
            workspace: Some("sample-workspace".into()),
            workload: Some("mason".into()),
            task: Some("prefrontal.mason".into()),
        }
    );
    let value = &row.whole.list_value;
    assert_eq!(value.unvalued.by_reason["no_rate"], 1);
    assert_eq!(value.base_rate_tier_untested_tokens, 108);
    let groups = list.totals.earlier_calls.unwrap();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].reason, EarlierReason::NotARun);
    assert_eq!(groups[1].reason, EarlierReason::RecordedBeforeRunData);
    assert_eq!(
        list.totals.deduced_coverage,
        Some(DeducedCoverage {
            calls: 3,
            valued_calls: 2
        })
    );
}
