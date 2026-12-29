use super::{amount, list};
use crate::analytics::runs::cost::{Cost, DASH, Pricing};
use crate::analytics::runs::detail::*;
use crate::clock::Zone;
use crate::wire::model_names::Names;
use crate::wire::runs::v2::{Detail, Range, Status};

const PERIOD: Range = Range {
    from_ms: 0,
    to_ms: 172_800_000,
};

fn paid() -> Detail {
    let listing = list(recording!("list-money"));
    Detail::decode(
        recording!("detail-job-first"),
        &listing.rows[1].key,
        Some(PERIOD),
    )
    .unwrap()
}

#[test]
fn the_detail_distinguishes_the_full_job_from_the_calls_in_view() {
    let names = Names::new();
    let mut row = paid().row;
    let normal = layout(&row, PERIOD, 200);
    assert_eq!(normal, Layout::Normal);
    assert_eq!(third_field(&row, normal, &names).0, "Harness");
    let rows = model_table(&row, &names, None);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].label, "Sample Model");
    assert!(!rows[0].total);
    assert!(rows[1].total);
    assert_eq!(rows[1].calls, "2");
    assert_eq!(rows[1].cost.lines()[0].words, "$0.25");
    assert_eq!(rows[1].deduced.words, "≈ $6.70");
    // Neither the cache nor the output was counted, so neither has a line.
    assert_eq!(lines(&row.whole), [(FEE_SHARE, "≈ $6.45".into())]);
    let mut counted = row.whole.clone();
    counted.tokens.output = Some(6_120);
    assert_eq!(
        lines(&counted),
        [
            (OUTPUT, "6,120 tokens".into()),
            (FEE_SHARE, "≈ $6.45".into())
        ]
    );
    assert!(
        explanation(&row, normal, PERIOD, Zone::Utc)
            .unwrap()
            .contains("$0.25 charge")
    );
    row.whole.cost.push(amount("EUR", 1_000_000));
    assert!(explanation(&row, normal, PERIOD, Zone::Utc).is_none());
    row.range.as_mut().unwrap().calls = 0;
    row.range.as_mut().unwrap().cost.clear();
    let continued = layout(&row, PERIOD, 200);
    assert_eq!(continued, Layout::Continued);
    assert_eq!(third_field(&row, continued, &names).1, ["Sample Model"]);
    assert!(full_run_by_model(&row, &names).is_none());
    let rows = period_table(&row, "Selected dates", None);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].calls, "0");
    assert_eq!(rows[0].cost, Cost::NoCallsInRange);
    assert_eq!(rows[0].deduced.words, DASH);
    assert_eq!(rows[1].cost.lines().len(), 2);
    row.models.push(row.models[0].clone());
    assert_eq!(third_field(&row, continued, &names).0, "Harness");
    assert_eq!(full_run_by_model(&row, &names).unwrap().len(), 2);
    row.models.clear();
    assert_eq!(model_table(&row, &names, None).len(), 1);
}

#[test]
fn the_end_date_is_exclusive_and_an_absent_period_is_not_zero() {
    let mut row = paid().row;
    row.started_at_ms = Some(0);
    row.ended_at_ms = Some(PERIOD.to_ms);
    assert_eq!(layout(&row, PERIOD, PERIOD.to_ms), Layout::Normal);
    row.ended_at_ms = Some(PERIOD.to_ms + 1);
    assert_eq!(layout(&row, PERIOD, 0), Layout::Continued);
    row.ended_at_ms = None;
    row.status = Status::Running;
    assert_eq!(layout(&row, PERIOD, PERIOD.to_ms - 1), Layout::Normal);
    assert_eq!(layout(&row, PERIOD, PERIOD.to_ms), Layout::Continued);
    row.started_at_ms = Some(-1);
    assert_eq!(layout(&row, PERIOD, 0), Layout::Continued);
    row.started_at_ms = None;
    row.range = None;
    assert_eq!(layout(&row, PERIOD, 0), Layout::Continued);
    let period = &period_table(&row, "Dates", None)[0];
    assert_eq!(period.calls, DASH);
    assert_eq!(period.cache, DASH);
    assert_eq!(period.cost, Cost::Unavailable);
    assert_eq!(period.deduced.words, DASH);
}

#[test]
fn the_last_page_alone_cannot_price_a_two_call_job() {
    let first = paid();
    let mut last =
        Detail::decode(recording!("detail-job-next"), &first.row.key, Some(PERIOD)).unwrap();
    assert_eq!(last.row.whole.calls, 2);
    assert_eq!(last.items.len(), 1);
    assert!(last.next.is_none());
    assert_eq!(whole_pricing(&last), None);
    last.items.insert(0, first.items[0].clone());
    assert_eq!(whole_pricing(&last), Some(Pricing::default()));
    last.items.push(first.items[0].clone());
    assert_eq!(whole_pricing(&last), None);
}

#[test]
fn missing_calls_never_establish_complete_pricing() {
    let mut detail = paid();
    assert!(offers_calls(&detail));
    assert_eq!(whole_pricing(&detail), None);
    let call = call_line(&detail.items[0], Zone::Utc, &Names::new());
    assert_eq!(call.provider, "Sample Provider");
    assert_eq!(call.model, "Sample Model");
    assert_eq!(call.time, "1 Jan, 00:00:00");
    detail.items.clear();
    assert!(
        offers_calls(&detail),
        "the cursor alone still offers Show calls"
    );
    detail.next = None;
    detail.skipped = 1;
    assert!(!offers_calls(&detail));
    assert_eq!(whole_pricing(&detail), None);
    let mut row = detail.row;
    row.whole.cost.clear();
    row.range = Some(row.whole.clone());
    row.models[0].whole = row.whole.clone();
    let prices = Some(Pricing {
        pending: 1,
        unpriced: 0,
    });
    for rows in [
        period_table(&row, "Dates", prices),
        model_table(&row, &Names::new(), prices),
    ] {
        assert_eq!(rows[0].cost, Cost::PartlyCovered);
        assert_eq!(rows[1].cost, Cost::Pricing);
    }
}
