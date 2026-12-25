//! Replay Spending Tracker's reports from two paired computers through
//! the desktop app's report, quota history and Runs readers.

use alfonso_core::wire::analytics::{history, report::report};
use alfonso_core::wire::runs::v2::{Detail, ExecutionKey, Filter, ListPage, Query, Range};
use serde_json::Value;

#[test]
fn the_fleet_examples_keep_every_amount_and_both_halves_of_the_tied_run() {
    let records: Value = serde_json::from_str(include_str!(
        "../../../fixtures/analytics-fleet-v1/cases.json"
    ))
    .unwrap();
    let cases = records["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 14);
    let mut keys = Vec::new();
    let mut detail = None;
    let mut totals = Vec::new();
    let mut history_count = 0;
    let mut refusals = 0;
    let mut local = Vec::new();
    for case in cases {
        let name = case["name"].as_str().unwrap();
        for exchange in case["exchanges"].as_array().unwrap() {
            let request = &exchange["request"];
            let params = &request["params"];
            let reply = &exchange["reply"];
            let bytes = serde_json::to_vec(reply).unwrap();
            let result = &reply["result"];
            match request["method"].as_str().unwrap() {
                "spend.report" if name == "discovery-refused" => {
                    assert_eq!(reply["code"], "fleet_unavailable");
                    assert!(report(&bytes).is_err());
                    refusals += 1;
                }
                "spend.report" => {
                    let read = report(&bytes).unwrap_or_else(|e| panic!("{name}: {e:?}"));
                    assert_eq!(
                        read.rows.len(),
                        result["rows"].as_array().unwrap().len(),
                        "{name}"
                    );
                    let sent = result["totals"].as_array().unwrap();
                    assert_eq!((read.totals.len(), sent.len()), (1, 1));
                    for (amount, row) in read.totals.iter().zip(sent) {
                        assert_eq!(
                            amount.total_nanos,
                            row["total_nanos"].as_i64().unwrap(),
                            "{name}"
                        );
                        let usd = amount.deduced.as_ref().unwrap();
                        assert_eq!(usd.currency, "USD");
                        let expected = match name {
                            "fractional-fee-two-days-two-computers" => 645_161,
                            "hand-plan-conflict" => {
                                assert_eq!(amount.deduced_conflict_plans, Some(1));
                                assert_eq!(amount.deduced_unspread_nanos, Some(1_000_000_000));
                                0
                            }
                            "hand-plan-shadows-vault" => 2_000_000_000,
                            "shared-vault-starts-on-different-days" => 1_750_000_000,
                            "peer-hour-pending" => 0,
                            "shared-vault-different-start-times"
                            | "this-is-the-local-reply"
                            | "peer-offline"
                            | "peer-older-build" => 750_000_000,
                            other => panic!("unexpected spend case {other}"),
                        };
                        assert_eq!(usd.nanos, expected, "{name}");
                        assert_eq!(
                            usd.pending_days,
                            u64::from(name == "peer-hour-pending"),
                            "{name}"
                        );
                    }
                    if name == "shared-vault-different-start-times" {
                        let mut shares: Vec<_> = read
                            .rows
                            .iter()
                            .map(|row| row.amounts.deduced.as_ref().unwrap().nanos)
                            .collect();
                        shares.sort_unstable();
                        assert_eq!(shares, [187_500_000, 562_500_000]);
                    }
                    totals.push(read.rows.len());
                    if name == "this-is-the-local-reply" {
                        local.push(bytes);
                    }
                }
                "spend.quota.history" => {
                    let read = history(&bytes).unwrap();
                    assert_eq!(read.windows.len(), 2);
                    history_count += 1;
                }
                "usage.runs.list" => {
                    let query = Query {
                        range: Range {
                            from_ms: 0,
                            to_ms: 3_600_000,
                        },
                        filter: Filter::default(),
                        include_unmanaged: false,
                    };
                    let page = ListPage::decode(&bytes, &query).unwrap();
                    assert_eq!(
                        (page.skipped, page.rows.len(), page.totals.executions),
                        (0, 3, 6)
                    );
                    assert_eq!(page.next.is_some(), keys.is_empty());
                    keys.extend(page.rows.into_iter().map(|row| row.key));
                }
                "usage.runs.detail" => {
                    let key: ExecutionKey = serde_json::from_value(params["key"].clone()).unwrap();
                    let read = Detail::decode(&bytes, &key, None).unwrap();
                    assert_eq!(read.row.key, key);
                    assert_eq!((read.skipped, read.items.len()), (0, 1));
                    detail = Some(key);
                }
                // This reply documents a service-to-service call. The app
                // receives the combined report, not this underlying read.
                "spend.share.read" => {
                    assert_eq!(reply["code"], "not_permitted");
                    refusals += 1;
                }
                other => panic!("unexpected method: {other}"),
            }
        }
    }
    assert_eq!((refusals, history_count), (2, 1));
    assert_eq!(totals, [2, 1, 1, 1, 1, 4, 2, 2, 2, 2, 2]);
    assert_eq!(local.len(), 2);
    assert_eq!(local[0], local[1]);
    assert_eq!(keys.len(), 6);
    assert_eq!(keys[2].id, keys[3].id);
    assert_ne!(keys[2].computer, keys[3].computer);
    assert_eq!(detail.as_ref(), Some(&keys[3]));
}
