use super::*;
use crate::wire::analytics::{
    computers::{Computers, Status},
    report,
};
use crate::wire::{runs::v2, spend_limits};
use serde_json::json;

fn sample(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/paid-extras-v1-pretag")
        .join(format!("{name}.json"));
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn reply(name: &str) -> Vec<u8> {
    serde_json::to_vec(&sample(name)["reply"]).unwrap()
}

#[test]
fn refunds_do_not_reduce_the_reported_subset_and_currencies_do_not_mix() {
    for (prefix, scope, gross, net) in [
        ("", Computers::This, 179_000_000, 165_000_000),
        ("fleet-", Computers::All, 226_000_000, 212_000_000),
    ] {
        for name in ["spend-report", "attributed-report"] {
            let report = report::report_scoped(&reply(&format!("{prefix}{name}")), scope).unwrap();
            let r = report.report();
            assert_eq!(r.rows.len(), 4);
            assert_eq!(r.totals.len(), 3);
            let in_currency = |code| {
                r.totals
                    .iter()
                    .find(|t| t.currency.as_deref() == Some(code))
                    .unwrap()
            };
            let usd = in_currency("USD");
            assert_eq!(usd.total_nanos, net);
            let extra = usd.paid_extras.unwrap();
            assert_eq!((extra.nanos, extra.estimated_nanos), (gross, 102_000_000));
            let eur = in_currency("EUR").paid_extras.unwrap();
            assert_eq!((eur.nanos, eur.estimated_nanos), (43_000_000, 43_000_000));
            let adjusted = r.rows.iter().find(|r| r.amounts.total_nanos < 0).unwrap();
            assert_eq!(adjusted.amounts.paid_extras.unwrap().nanos, 41_000_000);
            if scope == Computers::All {
                let entries = report.coverage().unwrap().entries();
                assert_eq!(entries.len(), 2);
                assert!(entries.iter().all(|e| matches!(&e.status,Status::Included { detail,.. } if detail.totals.iter().any(|t| t.paid_extras.is_some()))));
            }
        }
    }
}

#[test]
fn the_budget_counts_paid_extras_once_and_unresolved_usage_separately() {
    for (name, priced, gross, count) in [
        ("budget-status", 197_000_000, 166_000_000, 1),
        ("fleet-budget-status", 244_000_000, 213_000_000, 2),
    ] {
        let (status, notes) = spend_limits::status_reply(&reply(name)).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        let day = status.overall.day.unwrap();
        let extra = day.paid_extras.unwrap();
        assert_eq!(
            (day.priced_nanos, day.estimated_nanos),
            (priced, 59_000_000)
        );
        assert_eq!(day.counted_nanos(), priced + 59_000_000);
        assert_eq!((extra.nanos, extra.estimated_nanos), (gross, 102_000_000));
        let spend_limits::Sent::Read(by) = status.fleet.day else {
            panic!("missing per-computer amounts")
        };
        assert_eq!(by.reports.len(), count);
        assert_eq!(
            by.reports
                .values()
                .map(|r| r.paid_extras.unwrap().nanos)
                .sum::<i64>(),
            gross
        );
        assert!(
            status.alfonso.unwrap()["example-writer"]
                .month
                .paid_extras
                .is_some()
        );
        assert!(
            status.project.unwrap()["example-project"]
                .day
                .paid_extras
                .is_some()
        );
    }
}

#[test]
fn run_costs_keep_the_range_models_and_each_calls_estimate_flags() {
    use v2::{Query, Range, ScopedListPage, ScopedListRequest};
    let range = Range {
        from_ms: 1_767_225_600_000,
        to_ms: 1_767_398_400_000,
    };
    let query = Query {
        range,
        filter: Default::default(),
        include_unmanaged: false,
    };
    let read = |name, scope| {
        ScopedListPage::decode(
            &reply(name),
            &ScopedListRequest::new(query.clone(), v2::PAGE, scope),
        )
        .unwrap()
    };
    let local = read("runs-list", Computers::This);
    let refresh = v2::RowsReply::decode(&reply("runs-rows")).unwrap();
    assert_eq!(local.rows(), refresh.rows);
    assert_eq!(local.totals(), &refresh.totals);
    assert_eq!(local.totals().paid_extras.unwrap().nanos, 179_000_000);
    let fleet = read("fleet-runs-list", Computers::All);
    assert_eq!(fleet.skipped(), 0);
    assert_eq!(fleet.totals().paid_extras.unwrap().nanos, 226_000_000);
    let earlier = &fleet.totals().earlier_calls.as_ref().unwrap()[0].figures;
    assert_eq!(earlier.paid_extras.unwrap().unpriced_calls, 1);
    let detail = v2::Detail::decode(
        &reply("runs-detail"),
        &local.rows()[0].key,
        Some(Range {
            from_ms: 1_767_312_000_000,
            ..range
        }),
    )
    .unwrap();
    assert_eq!(detail.skipped, 0);
    assert_eq!(detail.row.whole.paid_extras.unwrap().nanos, 179_000_000);
    assert_eq!(
        detail.row.range.unwrap().paid_extras.unwrap().nanos,
        166_000_000
    );
    assert!(
        detail
            .row
            .models
            .iter()
            .any(|m| m.whole.paid_extras.is_some())
    );
    let flags: Vec<_> = detail
        .items
        .iter()
        .filter_map(|i| i.paid_extra)
        .map(|p| (p.payer_is_estimated, p.price_is_estimated))
        .collect();
    assert_eq!(flags.len(), 10);
    assert_eq!(
        &flags[..4],
        [(false, false), (true, false), (false, true), (true, true)]
    );
}

#[test]
fn no_evidence_of_extras_is_not_evidence_of_zero_cost() {
    let mut sample = sample("spend-report");
    let row = &mut sample["reply"]["result"]["rows"][0];
    let original = row.as_object_mut().unwrap().remove("paid_extras").unwrap();
    let amounts = |v: &Value| report::Row::deserialize(v).unwrap().amounts;
    let older = amounts(row);
    assert!(older.paid_extras.is_none());
    for value in [Value::Null, json!({}), json!([1, 1, 1, 1, 1])] {
        row["paid_extras"] = value;
        assert_eq!(amounts(row), older);
    }
    for (key, n) in [
        ("estimated_calls", 2),
        ("unpriced_calls", 2),
        ("nanos", -1),
        ("estimated_nanos", 42_000_000),
    ] {
        row["paid_extras"] = original.clone();
        row["paid_extras"][key] = json!(n);
        assert_eq!(amounts(row), older);
    }
    row["paid_extras"] =
        json!({"calls":1,"nanos":0,"estimated_nanos":0,"estimated_calls":1,"unpriced_calls":1});
    assert_eq!(amounts(row).paid_extras.unwrap().unpriced_calls, 1);
}
