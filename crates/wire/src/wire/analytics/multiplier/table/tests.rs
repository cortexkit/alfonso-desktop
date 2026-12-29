use super::*;
use serde_json::json;
use std::future::ready;

fn exchange(bytes: &[u8]) -> (Request, Vec<u8>) {
    let pair: Value = serde_json::from_slice(bytes).unwrap();
    let params = &pair["request"]["params"];
    let ask = Request::new(
        params["from_ms"].as_i64().unwrap(),
        params["to_ms"].as_i64().unwrap(),
    );
    let actual = if params.get("view").is_some() {
        ask.table_params()
    } else {
        ask.params()
    };
    assert_eq!(
        json!({"method":super::Op::SpendMultiplierReport.name(),"params":actual}),
        pair["request"]
    );
    (ask, serde_json::to_vec(&pair["reply"]).unwrap())
}

#[test]
fn both_reports_have_the_same_heads_days_nulls_and_pool_identities() {
    let (ask, compact) = exchange(fixture_bytes!("plans-table-v1/table.json"));
    let (range, full) = exchange(fixture_bytes!("plans-table-v1/full-omitted-view.json"));
    let (one, narrow) = exchange(fixture_bytes!("plans-table-v1/table-narrow-range.json"));
    assert_eq!(ask, range);
    let got = table(&compact).unwrap();
    assert_eq!(got, full_table(&full).unwrap());
    assert_eq!(got.latest.len(), 6);
    assert!(got.latest.iter().any(|head| head.multiplier.is_none()));
    assert!(got.series.iter().any(|point| point.plan.is_none()));
    let narrow = table(&narrow).unwrap();
    assert_eq!(one.to_ms - one.from_ms, 1);
    assert_eq!(narrow.latest, got.latest);
    assert!(!narrow.series.is_empty() && narrow.series.len() < got.series.len());
    assert!(narrow.series.iter().all(|point| got.series.contains(point)));
}

#[tokio::test]
async fn the_month_fits_in_one_read_without_changing_the_dates() {
    let (ask, body) = exchange(fixture_bytes!("plans-table-v1/plans-table-244.json"));
    assert!(body.len() < 60_000);
    let mut calls = Vec::new();
    let got = load(ask, |params| {
        calls.push(params);
        ready(Ok(body.clone()))
    })
    .await
    .unwrap();
    assert_eq!(calls, [ask.table_params()]);
    assert_eq!((got.latest.len(), got.series.len()), (9, 244));
}

#[tokio::test]
async fn only_a_refused_parameter_retries_once_without_view() {
    let (ask, full) = exchange(fixture_bytes!("plans-table-v1/full-omitted-view.json"));
    let failures: Value =
        serde_json::from_slice(fixture_bytes!("plans-table-v1/refusals.json")).unwrap();
    for case in failures["cases"].as_array().unwrap() {
        let error = &case["error"];
        let mut calls = Vec::new();
        let got = load(ask, |params| {
            calls.push(params);
            ready(Ok(if calls.len() == 1 {
                serde_json::to_vec(&json!({"error":error})).unwrap()
            } else {
                full.clone()
            }))
        })
        .await;
        if error["code"] == "malformed" {
            assert_eq!(calls, [ask.table_params(), ask.params()]);
            assert_eq!(got.unwrap(), full_table(&full).unwrap());
        } else {
            assert_eq!(calls, [ask.table_params()]);
            assert!(matches!(got, Err(Failure::Refused { code, .. }) if code == "invalid_range"));
        }
    }
    for code in ["malformed", "denied", "reply_too_large"] {
        let mut sent = Vec::new();
        let result = load(ask, |params| {
            sent.push(params);
            ready(Err(Failure::Refused {
                code: code.into(),
                message: String::new(),
                detail: None,
            }))
        })
        .await;
        assert!(result.is_err());
        assert_eq!(sent.len(), if code == "malformed" { 2 } else { 1 });
    }
    let mut reads = 0;
    let result = load(ask, |_| {
        reads += 1;
        ready(Ok(b"{}".to_vec()))
    })
    .await;
    assert!(matches!(result, Err(Failure::Unreadable(_))));
    assert_eq!(reads, 1);
}

#[test]
fn a_renamed_required_field_neither_invents_a_value_nor_loses_its_neighbours() {
    let (_, bytes) = exchange(fixture_bytes!("plans-table-v1/table.json"));
    let original: Value = serde_json::from_slice(&bytes).unwrap();
    for array in ["latest", "series"] {
        let fields = original["result"][array][0].as_object().unwrap();
        for field in fields.keys() {
            let mut changed = original.clone();
            let rows = changed["result"][array].as_array_mut().unwrap();
            rows[0].as_object_mut().unwrap().remove(field);
            let count = rows.len();
            let got = table(&serde_json::to_vec(&changed).unwrap()).unwrap();
            let kept = if array == "latest" {
                got.latest.len()
            } else {
                got.series.len()
            };
            assert_eq!(kept, count - 1, "{array}.{field}");
            changed["result"][array].as_array_mut().unwrap().truncate(1);
            assert!(matches!(
                table(&serde_json::to_vec(&changed).unwrap()),
                Err(Failure::Unreadable(_))
            ));
        }
    }
}
