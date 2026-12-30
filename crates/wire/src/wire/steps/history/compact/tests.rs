use super::*;

fn page(harness: &str, steps: &[(i64, u64)], earlier_steps: bool) -> CompactAnswer {
    let rows: Vec<_> = steps
        .iter()
        .map(|(cursor, ms)| {
            json!({
                "harness": harness, "cursor": cursor, "occurred_at_ms": ms,
                "step_ref": format!("{harness}-{cursor}"), "prompt": 200,
                "cache_read": 100, "verdict": "stable",
            })
        })
        .collect();
    CompactAnswer::Page(BarPage::read(
        json!({
            "harness": harness, "session": "chat", "steps": rows,
            "earlier_steps": earlier_steps, "undated_steps": 0,
        })
        .to_string()
        .as_bytes(),
    ))
}

#[test]
fn compact_steps_scroll_each_harness_only_when_its_frontier_is_next() {
    let session = Session {
        harness: "pi".into(),
        session: "chat".into(),
    };
    let mut history = super::super::History::default();
    let begin = |history: &mut super::super::History, at_edge| {
        history.begin_compact("agent".into(), session.clone(), at_edge)
    };
    let read = begin(&mut history, false).unwrap();
    assert!(matches!(read.kind, Kind::Hosts));
    assert!(begin(&mut history, true).is_none());
    let hosts =
        Hosts::read(br#"{"result":{"through":"c1","live":["pi"],"history":["broca","pi"]}}"#);
    assert!(history.finish_compact(read, CompactAnswer::Hosts(hosts)));
    assert!(begin(&mut history, false).is_none());

    let read = |history: &mut super::super::History, expected: &str, from, rows, more| {
        let read = begin(history, true).unwrap();
        let Kind::Page { harness, before } = &read.kind else {
            panic!("expected a page")
        };
        assert_eq!((harness.as_str(), *before), (expected, from));
        for _ in 0..5 {
            assert!(
                begin(history, true).is_none(),
                "fast scrolling cannot repeat an outstanding page"
            );
        }
        assert!(history.finish_compact(read, page(expected, rows, more)));
    };
    read(&mut history, "pi", None, &[(9, 70), (10, 90)], true);
    assert!(history.compact("agent").unwrap().is_empty());
    read(&mut history, "broca", None, &[(4, 40), (5, 80)], true);
    let times = |history: &super::super::History| {
        let held = history.compact("agent").unwrap();
        let mut times = held
            .newest()
            .iter()
            .chain(held.older().iter())
            .map(|bar| bar.at_ms)
            .collect::<Vec<_>>();
        times.sort_unstable();
        times
    };
    assert_eq!(times(&history), [70, 80, 90]);
    read(&mut history, "pi", Some(9), &[(6, 20), (8, 60)], false);
    assert_eq!(times(&history), [40, 60, 70, 80, 90]);
    read(&mut history, "broca", Some(4), &[(3, 10)], false);
    assert_eq!(times(&history), [10, 20, 40, 60, 70, 80, 90]);
    let held = history.compact("agent").unwrap();
    assert_eq!(
        held.newest()
            .iter()
            .map(|bar| bar.at_ms)
            .collect::<Vec<_>>(),
        [40, 70, 80, 90]
    );
    assert_eq!(
        held.older().iter().map(|bar| bar.at_ms).collect::<Vec<_>>(),
        [10, 20, 60]
    );
    assert_eq!(history.compact("agent").unwrap().edge(), Edge::First);
    assert!(begin(&mut history, true).is_none());
    assert!(history.read_over("agent"));
    assert!(matches!(
        begin(&mut history, false).unwrap().kind,
        Kind::Hosts
    ));
    assert_eq!(times(&history), [10, 20, 40, 60, 70, 80, 90]);
}
