//! Cases the recordings don't hold yet, built from them by changing one
//! member: attribution, list value, money, missing groups, and rows this app
//! can only partly read.

use crate::wire::analytics::report::{Deduced, ListValue, Unvalued};

use super::*;

const ATTRIBUTION: [&str; 6] = [
    "alfonso",
    "parent_alfonso",
    "task",
    "workload",
    "project_id",
    "workspace",
];

/// The recorded list with three rows: Gather's job, Mason's job and a Pi turn.
fn listed(edit: impl FnOnce(&mut Value)) -> ListPage {
    list(&edited(sample!("list-with-unmanaged"), edit))
}

fn row(frame: &mut Value, index: usize) -> &mut serde_json::Map<String, Value> {
    frame["result"]["rows"][index].as_object_mut().unwrap()
}

fn only(name: &str, value: &str) -> Attribution {
    let mut attribution = Attribution::default();
    let field = match name {
        "alfonso" => &mut attribution.alfonso,
        "parent_alfonso" => &mut attribution.parent_alfonso,
        "task" => &mut attribution.task,
        "workload" => &mut attribution.workload,
        "project_id" => &mut attribution.project_id,
        "workspace" => &mut attribution.workspace,
        other => panic!("no attribution {other}"),
    };
    *field = Some(value.into());
    attribution
}

#[test]
fn attribution_reads_each_name_on_its_own() {
    let bare = |frame: &mut Value| {
        let row = row(frame, 2);
        for name in ATTRIBUTION {
            row.remove(name);
        }
    };
    let page = listed(bare);
    assert_eq!(page.rows[2].attribution, Attribution::default());
    assert_eq!(page.rows[2].key, pi_turn());
    assert_eq!(page.skipped, 0);

    for name in ATTRIBUTION {
        let page = listed(|frame| {
            bare(frame);
            row(frame, 2).insert(name.into(), json!(format!("sample-{name}")));
        });
        assert_eq!(
            page.rows[2].attribution,
            only(name, &format!("sample-{name}")),
            "{name}"
        );
    }

    // Null is no name, as missing is.
    let page = listed(|frame| {
        bare(frame);
        for name in ATTRIBUTION {
            row(frame, 2).insert(name.into(), Value::Null);
        }
    });
    assert_eq!(page.rows[2].attribution, Attribution::default());
}

#[test]
fn list_value_keeps_unvalued_reasons_and_the_base_rate_counter() {
    let valued = json!({
        "currency": "USD",
        "nanos": 1_234,
        "unvalued": {
            "measurements": 3,
            "tokens": 120,
            "by_reason": {"no_rate": 2, "missing_model": 1},
        },
        "not_yet_valued_hours": 0,
        "base_rate_tier_untested_tokens": 5_000,
    });
    let expected = ListValue {
        currency: "USD".into(),
        nanos: 1_234,
        unvalued: Unvalued {
            measurements: 3,
            tokens: 120,
            by_reason: std::collections::BTreeMap::from([
                ("missing_model".to_string(), 1),
                ("no_rate".to_string(), 2),
            ]),
        },
        not_yet_valued_hours: 0,
        base_rate_tier_untested_tokens: 5_000,
    };
    let page = listed(|frame| {
        row(frame, 1)["whole"]["list_value"] = valued.clone();
        row(frame, 1)["models"][0]["range"]["list_value"] = valued.clone();
        let totals = &mut frame["result"]["totals"];
        totals["earlier_calls"][0]["list_value"] = valued.clone();
        totals["unmanaged"][0]["list_value"] = valued.clone();
    });
    let mason = &page.rows[1];
    assert_eq!(mason.whole.list_value, expected);
    assert_eq!(mason.models[0].range.as_ref().unwrap().list_value, expected);
    // The counter is left out when it is zero.
    assert_eq!(
        mason
            .range
            .as_ref()
            .unwrap()
            .list_value
            .base_rate_tier_untested_tokens,
        0
    );
    let totals = &page.totals;
    assert_eq!(
        totals.earlier_calls.as_ref().unwrap()[0].figures.list_value,
        expected
    );
    assert_eq!(
        totals.unmanaged.as_ref().unwrap()[0].figures.list_value,
        expected
    );

    // A figure without a list value is not one this app can read.
    let page = listed(|frame| {
        row(frame, 1)["range"]
            .as_object_mut()
            .unwrap()
            .remove("list_value");
    });
    assert_eq!(keys(&page.rows), vec![gather(), pi_turn()]);
    assert_eq!(page.skipped, 1);
}

#[test]
fn money_is_signed_nanos_kept_per_currency_in_the_services_order() {
    let page = listed(|frame| {
        let whole = &mut row(frame, 1)["whole"];
        whole["cost"] = json!([
            {"currency": "USD", "nanos": 1_500_000_000},
            {"currency": "EUR", "nanos": -20},
        ]);
        whole["fee_share"] = json!({"currency": "USD", "nanos": 7});
        whole["deduced"] = json!({"currency": "USD", "nanos": 1_500_000_007, "pending_days": 2});
        whole["tokens"] = json!({
            "input": 10, "output": 5, "reasoning": 2, "cache_read": 0,
            "cache_write": 12, "cache_write_5m": 4, "cache_write_1h": 8,
        });
        let totals = &mut frame["result"]["totals"];
        totals["cost"] = json!([{"currency": "USD", "nanos": -5}]);
        totals["deduced"] = json!({"currency": "USD", "nanos": 2, "pending_days": 0});
        totals["unspread_fees"] = json!({"currency": "USD", "nanos": 0});
    });
    let whole = &page.rows[1].whole;
    assert_eq!(
        whole.cost,
        vec![
            Money {
                currency: "USD".into(),
                nanos: 1_500_000_000,
            },
            Money {
                currency: "EUR".into(),
                nanos: -20,
            },
        ]
    );
    assert_eq!(
        whole.fee_share,
        Some(Money {
            currency: "USD".into(),
            nanos: 7,
        })
    );
    assert_eq!(
        whole.deduced,
        Some(Deduced {
            currency: "USD".into(),
            nanos: 1_500_000_007,
            pending_days: 2,
        })
    );
    // Cache write lifetimes are parts of the cache write, and reasoning is a
    // part of output: each is read as given, never added on.
    let tokens = whole.tokens;
    assert_eq!(
        (
            tokens.input,
            tokens.output,
            tokens.reasoning,
            tokens.cache_read
        ),
        (Some(10), Some(5), Some(2), Some(0))
    );
    assert_eq!(
        (
            tokens.cache_write,
            tokens.cache_write_5m,
            tokens.cache_write_1h
        ),
        (Some(12), Some(4), Some(8))
    );

    let totals = &page.totals;
    assert_eq!(
        totals.cost,
        vec![Money {
            currency: "USD".into(),
            nanos: -5,
        }]
    );
    assert_eq!(
        totals.deduced.as_ref().map(|deduced| deduced.nanos),
        Some(2)
    );
    // A fee of zero is a fee; null and missing are none.
    assert_eq!(
        totals.unspread_fees,
        Some(Money {
            currency: "USD".into(),
            nanos: 0,
        })
    );
    assert_eq!(
        list(sample!("list-with-unmanaged")).totals.unspread_fees,
        None
    );
    let page = listed(|frame| {
        frame["result"]["totals"]
            .as_object_mut()
            .unwrap()
            .remove("unspread_fees");
    });
    assert_eq!(page.totals.unspread_fees, None);
}

#[test]
fn totals_keep_missing_apart_from_empty_and_zero() {
    let page = listed(|frame| {
        frame["result"]["totals"]
            .as_object_mut()
            .unwrap()
            .remove("earlier_calls");
    });
    assert_eq!(page.totals.earlier_calls, None);

    for coverage in [
        None,
        Some(json!({"calls": 2, "valued_calls": 3})),
        Some(json!({"calls": "two", "valued_calls": 0})),
        Some(json!({"calls": 2})),
        Some(Value::Null),
    ] {
        let page = listed(|frame| {
            let totals = frame["result"]["totals"].as_object_mut().unwrap();
            match &coverage {
                Some(value) => totals.insert("deduced_coverage".into(), value.clone()),
                None => totals.remove("deduced_coverage"),
            };
        });
        assert_eq!(page.totals.deduced_coverage, None, "{coverage:?}");
        // Coverage alone never makes the rest unreadable.
        assert_eq!(page.totals.executions, 3);
    }
    let page = listed(|frame| {
        frame["result"]["totals"]["deduced_coverage"] = json!({"calls": 2, "valued_calls": 2});
    });
    assert_eq!(
        page.totals.deduced_coverage,
        Some(DeducedCoverage {
            calls: 2,
            valued_calls: 2,
        })
    );

    // A count the service didn't give is never read as zero.
    let body = edited(sample!("list-with-unmanaged"), |frame| {
        frame["result"]["totals"]
            .as_object_mut()
            .unwrap()
            .remove("executions");
    });
    assert!(matches!(
        ListPage::decode(&body, &query()),
        Err(Failure::Unreadable(_))
    ));
}

#[test]
fn a_group_entry_this_app_cannot_read_leaves_the_others() {
    let page = listed(|frame| {
        let totals = &mut frame["result"]["totals"];
        let mut other = totals["earlier_calls"][0].clone();
        other["reason"] = json!("recorded_before_run_data");
        let mut unknown = totals["earlier_calls"][0].clone();
        unknown["reason"] = json!("a_reason_added_later");
        totals["earlier_calls"].as_array_mut().unwrap().extend([
            json!({"reason": "not_a_run"}),
            other,
            unknown,
        ]);
        totals["unmanaged"][0]
            .as_object_mut()
            .unwrap()
            .remove("harness");
    });
    let earlier = page.totals.earlier_calls.as_ref().unwrap();
    assert_eq!(
        earlier.iter().map(|group| group.reason).collect::<Vec<_>>(),
        [
            EarlierReason::NotARun,
            EarlierReason::RecordedBeforeRunData,
            EarlierReason::Other,
        ]
    );
    assert_eq!(page.totals.skipped, 1);
    // Rows are whole even when a group is not.
    assert_eq!(page.skipped, 0);
    let unmanaged = page.totals.unmanaged.as_ref().unwrap();
    assert_eq!(unmanaged[0].harness, None);
    assert_eq!(unmanaged[0].figures.calls, 1);
}

#[test]
fn a_row_this_app_cannot_read_is_left_out_and_counted() {
    let breaks: [fn(&mut Value); 9] = [
        |frame| row(frame, 1)["key"]["id"]["job_kind"] = json!("robot"),
        |frame| row(frame, 1)["key"]["kind"] = json!("flow"),
        |frame| row(frame, 1)["key"]["computer"] = json!(""),
        |frame| row(frame, 1)["key"]["id"]["id"] = json!(""),
        |frame| row(frame, 1)["key"]["id"] = json!({"runner": "broca", "run_id": "x"}),
        |frame| {
            row(frame, 1).remove("whole");
        },
        |frame| {
            row(frame, 1).remove("sort_start_ms");
        },
        |frame| row(frame, 1)["models"][0]["whole"]["calls"] = json!(-1),
        |frame| row(frame, 1)["range"]["cost"] = json!([{"currency": "USD", "nanos": 1.5}]),
    ];
    for broken in breaks {
        let page = listed(broken);
        assert_eq!(keys(&page.rows), vec![gather(), pi_turn()]);
        assert_eq!(page.skipped, 1);
        assert_eq!(page.totals.executions, 3);
    }

    let unknown_runners: [fn(&mut Value); 2] = [
        |frame| row(frame, 2)["key"]["id"]["runner"] = json!("colliculus"),
        |frame| row(frame, 2)["key"]["id"]["turn_id"] = json!(""),
    ];
    for broken in unknown_runners {
        let page = listed(broken);
        assert_eq!(keys(&page.rows), vec![gather(), mason()]);
        assert_eq!(page.skipped, 1);
    }
}

#[test]
fn a_retirement_or_departure_this_app_cannot_read_is_counted() {
    let page = list(&edited(sample!("list-next-page-retired"), |frame| {
        let retired = &mut frame["result"]["retired"];
        retired[0]["replaced_by"]["id"]["job_kind"] = json!("robot");
        retired[1]["key"]["kind"] = json!("flow");
    }));
    // The retirement still stands, but its replacement can't be asked for.
    assert_eq!(
        page.retired,
        vec![Retirement {
            key: broca("paging-newer"),
            replaced_by: None,
        }]
    );
    assert_eq!(page.skipped, 2);
    assert_eq!(page.rows.len(), 2);

    let reply = RowsReply::decode(&edited(sample!("rows-work-left"), |frame| {
        frame["result"]["left"][0]["id"]["job_kind"] = json!("robot");
    }))
    .unwrap();
    assert!(reply.left.is_empty());
    assert_eq!(reply.skipped, 1);
    assert_eq!(keys(&reply.rows), vec![gather()]);
}

#[test]
fn unknown_words_never_cost_a_row_its_key() {
    let page = listed(|frame| {
        let gather = row(frame, 0);
        gather.remove("status");
        gather.remove("start_source");
        gather.insert("transcript".into(), json!(42));
        let mason = row(frame, 1);
        mason.insert(
            "transcript".into(),
            json!({"runs": [{"runner": "colliculus", "run_id": "sample-run", "session": "s"}]}),
        );
        mason.insert("terminal".into(), json!("a_word_added_later"));
        mason.insert(
            "replaces".into(),
            json!([{"computer": COMPUTER, "kind": "job", "id": {"job_kind": "robot", "id": "x"}}]),
        );
        let pi = row(frame, 2);
        pi.insert("status".into(), json!("paused"));
        pi.insert("start_source".into(), json!("guessed"));
        pi["runners"][0]["runner"] = json!("colliculus");
        pi.insert("transcript".into(), json!({"unavailable": "elsewhere"}));
    });
    assert_eq!(keys(&page.rows), vec![gather(), mason(), pi_turn()]);
    assert_eq!(page.skipped, 0);
    let [gather, mason, pi] = &page.rows[..] else {
        panic!("three rows");
    };
    assert_eq!(gather.status, Status::Unknown);
    assert_eq!(gather.start_source, StartSource::Unknown);
    assert_eq!(gather.transcript, None);
    assert_eq!(
        mason.transcript,
        Some(Transcript::Runs(vec![Locator {
            runner: None,
            run_id: Some("sample-run".into()),
            session: Some("s".into()),
            host_harness: None,
            host_session: None,
            chat: Reference::Absent,
            start_mid: Reference::Absent,
            first_reply_mid: Reference::Absent,
        }]))
    );
    assert_eq!(mason.terminal.as_deref(), Some("a_word_added_later"));
    assert!(mason.replaces.is_empty());
    assert_eq!(pi.status, Status::Unknown);
    assert_eq!(pi.start_source, StartSource::Unknown);
    assert_eq!(
        pi.runners,
        vec![Runner {
            runner: None,
            harness: Some("pi".into()),
        }]
    );
    assert_eq!(
        pi.transcript,
        Some(Transcript::Unavailable("elsewhere".into()))
    );
}

#[test]
fn a_thalamus_place_reads_its_hosting_program_when_given() {
    let page = listed(|frame| {
        row(frame, 2)["transcript"]["host_harness"] = json!("pi");
    });
    let Some(Transcript::Runs(runs)) = &page.rows[2].transcript else {
        panic!("one run");
    };
    assert_eq!(runs[0].host_harness.as_deref(), Some("pi"));
    assert_eq!(runs[0].host_session.as_deref(), Some("sample-session"));

    // An empty list of places is given, and is not a missing one.
    let page = listed(|frame| row(frame, 1)["transcript"] = json!({"runs": []}));
    assert_eq!(page.rows[1].transcript, Some(Transcript::Runs(vec![])));
}

#[test]
fn a_key_reads_only_in_the_shapes_the_contract_gives() {
    let read = |key: Value| serde_json::from_value::<ExecutionKey>(key).ok();
    let job = |job_kind: &str| json!({"computer": COMPUTER, "kind": "job", "id": {"job_kind": job_kind, "id": "j"}});
    assert_eq!(read(job("worker")), Some(super::job(JobKind::Worker, "j")));
    assert_eq!(read(job("seat")), Some(super::job(JobKind::Seat, "j")));
    assert_eq!(
        read(job("sidekick")),
        Some(super::job(JobKind::Sidekick, "j"))
    );
    assert_eq!(read(job("robot")), None);
    let run = |id: Value| json!({"computer": COMPUTER, "kind": "run", "id": id});
    assert_eq!(
        read(run(json!({"runner": "broca", "run_id": "r"}))),
        Some(broca("r"))
    );
    assert_eq!(
        read(run(json!({"runner": "thalamus", "turn_id": "t"}))),
        Some(thalamus("t"))
    );
    for wrong in [
        run(json!({"runner": "colliculus", "run_id": "r"})),
        run(json!({"runner": "thalamus", "run_id": "r"})),
        run(json!({"job_kind": "worker", "id": "j"})),
        json!({"computer": COMPUTER, "kind": "job", "id": {"runner": "broca", "run_id": "r"}}),
        json!({"kind": "run", "id": {"runner": "broca", "run_id": "r"}}),
        json!({"computer": COMPUTER, "kind": "run", "id": {"runner": "broca", "run_id": ""}}),
    ] {
        assert_eq!(read(wrong.clone()), None, "{wrong}");
    }
}
