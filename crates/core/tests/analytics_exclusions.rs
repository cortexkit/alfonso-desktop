//! The older readers must still accept the rows on a partial report. The
//! scoped readers additionally have to preserve the reasons for exclusion.

use alfonso_core::wire::analytics::report::report;
use alfonso_core::wire::runs::v2::{ExecutionKey, Filter, ListPage, ListRequest, Query, Range};
use serde_json::Value;

#[test]
fn the_fleet_examples_keep_the_responders_rows_when_a_peer_drops() {
    let records: Value = serde_json::from_str(include_str!(
        "../../../fixtures/analytics-fleet-v1.1/cases.json"
    ))
    .unwrap();
    let cases = records["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 6);
    for (case, reason) in cases[..5]
        .iter()
        .zip(["not_shared", "busy", "timeout", "error", "busy"])
    {
        let [exchange] = case["exchanges"].as_array().unwrap().as_slice() else {
            panic!("expected one spend report");
        };
        assert_eq!(exchange["request"]["method"], "spend.report");
        let reply = &exchange["reply"];
        let peer = &reply["result"]["computers"][1];
        assert_eq!(peer["included"], false);
        assert_eq!(peer["reason"], reason);
        assert_eq!(
            peer.get("name") == Some(&Value::Null),
            case["name"] == "peer-unknown-name"
        );
        let report = report(&serde_json::to_vec(reply).unwrap()).unwrap();
        assert!(report.rows.is_empty() && report.totals.is_empty());
    }

    let pages = cases[5]["exchanges"].as_array().unwrap();
    assert_eq!(pages.len(), 2);
    let mut request = ListRequest {
        query: Query {
            range: Range {
                from_ms: 0,
                to_ms: 3_600_000,
            },
            filter: Filter::default(),
            include_unmanaged: false,
        },
        limit: 2,
        after: None,
    };
    for (i, exchange) in pages.iter().enumerate() {
        assert_eq!(exchange["request"]["method"], "usage.runs.list");
        let params = request.params().unwrap();
        assert_eq!(
            params.get("after"),
            exchange["request"]["params"].get("after")
        );
        let reply = &exchange["reply"];
        let page = ListPage::decode(&serde_json::to_vec(reply).unwrap(), &request.query).unwrap();
        assert_eq!(page.skipped, 0);
        assert_eq!(page.rows.len(), [2, 1][i]);
        assert_eq!(page.totals.executions, [4, 2][i]);
        for (j, row) in page.rows.iter().enumerate() {
            let key: ExecutionKey =
                serde_json::from_value(reply["result"]["rows"][j]["key"].clone()).unwrap();
            assert_eq!(row.key, key);
        }
        assert_eq!(page.next.is_some(), i == 0);
        request.after = page.next;
    }
}
