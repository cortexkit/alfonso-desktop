//! Only the Budgets view can stand in for the status shared by the pages.
//! The shorter replies must not turn omitted scopes into zero amounts.

use super::*;
use crate::wire::connectors::cost::{Allowance, Unit};

fn exchanges() -> [Value; 5] {
    serde_json::from_slice(&recording("budget-screen-v1-pretag", "exchanges.json")).unwrap()
}

fn reply(exchange: &Value) -> Vec<u8> {
    serde_json::to_vec(&exchange["reply"]).unwrap()
}

#[test]
fn the_compact_budget_view_preserves_every_displayed_value() {
    let [full, compact, ..] = exchanges();
    for (sample, params) in [(&full, json!({})), (&compact, json!({"view":"budgets"}))] {
        assert_eq!(sample["request"]["method"], Op::SpendLimitsStatus.name());
        assert_eq!(sample["request"]["params"], params);
    }
    let (reference, notes) = status_reply(&reply(&full)).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let (status, notes) = status_reply(&reply(&compact)).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(status, reference);
    assert_eq!(
        status.overall.day.as_ref().unwrap().counted_nanos(),
        3_000_000_000
    );
    assert_eq!(
        status.alfonso.as_ref().unwrap()["example-alfonso"]
            .month
            .limit_nanos,
        Some(8_000_000_000)
    );
    let Sent::Read(computers) = &status.fleet.computers else {
        panic!("missing coverage")
    };
    assert_eq!(computers.len(), 3);
    assert_eq!(computers[1].stale, Some(true));
    assert!(computers[2].time_zone.is_none());
    let Sent::Read(day) = &status.fleet.day else {
        panic!("no daily reports")
    };
    assert_eq!(day.reports[REMOTE].held_nanos, 1_000_000_000);
    assert_eq!(day.reports.len(), 2);
    assert!(matches!(status.media, Sent::Read(list) if list.items.len() == 1));
    assert!(matches!(status.unknown_payer, Sent::Read(list) if list.items.len() == 1));
    let mut expected = full["reply"].clone();
    for group in ["alfonso", "project", "sign_in"] {
        for owner in expected["result"][group]
            .as_object_mut()
            .unwrap()
            .values_mut()
        {
            for name in ["day", "month"] {
                assert!(
                    owner[name]
                        .as_object_mut()
                        .unwrap()
                        .remove("by_computer")
                        .is_some()
                );
            }
        }
    }
    assert_eq!(compact["reply"], expected);
}

#[test]
fn the_shorter_views_preserve_sign_in_months_and_the_actual_madrid_reset() {
    let [full, budgets, sign_ins, dates, _] = exchanges();
    let (status, _) = status_reply(&reply(&full)).unwrap();
    for (sample, name) in [(&sign_ins, "sign_ins"), (&dates, "period")] {
        assert_eq!(sample["request"]["method"], Op::SpendLimitsStatus.name());
        assert_eq!(sample["request"]["params"], json!({"view":name}));
        assert!(status_reply(&reply(sample)).is_err(), "not a full status");
    }
    let sign = &sign_ins["reply"]["result"];
    for key in [
        "status_revision",
        "computers",
        "overall",
        "time_zone",
        "unknown_payer",
        "synced_at_ms",
        "mirror_lag_ms",
        "unresolved_unmatched_metered_calls",
    ] {
        assert_eq!(sign.get(key).unwrap(), &full["reply"]["result"][key]);
    }
    let rows = sign["sign_in"].as_object().unwrap();
    assert_eq!(rows.len(), 1);
    for (key, row) in rows {
        assert!(row.get("day").is_none());
        let (month, note) = period(&row["month"]).unwrap();
        assert!(note.is_none());
        assert_eq!(month, status.sign_in.as_ref().unwrap()[key].month);
        let allowance = &row["allowance"];
        assert_eq!(
            allowance,
            &budgets["reply"]["result"]["sign_in"][key]["allowance"]
        );
        assert_eq!(Allowance::decode(allowance).unwrap().unit(), Unit::Request);
        assert_eq!(allowance["left"], "5");
    }
    let dates = &dates["reply"]["result"];
    assert_eq!(dates["time_zone"], "Europe/Madrid");
    let end = reset(dates["overall"]["month"].get("resets_at_ms")).unwrap();
    assert_eq!(end, 1_774_994_400_000);
    assert_eq!(Some(end), status.overall.month.unwrap().resets_at_ms);
}

#[test]
fn newest_events_keep_cursor_order_across_a_gap_and_a_reversed_clock() {
    let [.., last] = exchanges();
    assert_eq!(last["request"]["method"], Op::SpendLimitsEvents.name());
    assert_eq!(last["request"]["params"], json!({"newest":true,"limit":2}));
    let (rows, through, unreadable) = events_reply(&reply(&last)).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].cursor, "c2");
    assert_eq!(rows[1].cursor, "c4");
    assert!(rows[1].at_ms < rows[0].at_ms);
    assert_eq!(through, "c4");
    let after = EventsParams {
        after: Some(&through),
        limit: EVENTS_PAGE,
    };
    assert_eq!(
        serde_json::to_value(after).unwrap(),
        json!({"after":"c4","limit":1000})
    );
}
