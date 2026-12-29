use super::*;

#[test]
fn every_simulation_sample_decodes_bare_and_wrapped() {
    let served = sample(SIMULATE);
    let normal = both(SIMULATE, simulation_reply).unwrap();
    let saved = both(PAGE, page_reply).unwrap();
    assert_eq!(
        (&normal.base, &normal.catalog),
        (&saved.base, &saved.catalog)
    );
    assert_eq!(normal.applies, Applies { iq: true, eq: true });
    let pick = normal.pick.as_ref().unwrap();
    assert_eq!(pick.model, served["pick"]["model"].as_str().unwrap());
    assert_eq!(pick.why, Why::CheapestGoodEnough);
    assert_eq!(pick.billing, Billing::Subscription);
    assert!(pick.account.as_ref().unwrap().label.is_some());
    assert_eq!(normal.refused, None);
    assert!(!normal.next.is_empty());
    assert_eq!(normal.if_plan_runs_out, Added::Absent);
    assert_eq!(
        normal.candidates.len(),
        served["candidates"].as_array().unwrap().len()
    );

    // Every cell of the map is where the reply has it: a row for each `eq`,
    // a column for each `iq`.
    let map = normal.map.as_ref().unwrap();
    assert_eq!((map.iq().len(), map.eq().len()), (21, 21));
    assert_eq!(map.iq()[1], number(5));
    for row in 0..21 {
        for column in 0..21 {
            let cell = served["map"]["cells"][row][column].as_u64();
            assert_eq!(map.at(row, column), cell.map(|cell| cell as usize));
        }
    }
    assert_eq!((map.at(21, 0), map.at(0, 21)), (None, None));

    let out = both(SIMULATE_OUT, simulation_reply).unwrap();
    assert_eq!(out.pick, None);
    assert_eq!(out.refused.unwrap().code, NoPick::OutOfQuota);
    assert_eq!(out.next, []);
    let simulated = out
        .candidates
        .iter()
        .find(|row| row.quota.reason == Some(QuotaReason::Simulated))
        .unwrap();
    assert!(!simulated.quota.ok);
    assert_eq!(simulated.model, "anthropic/claude-opus-5-6");
}

/// Null beside a pick means that nobody takes the job over, so it may never
/// stand for a module that doesn't answer the question yet.
#[test]
fn who_takes_over_reads_absent_null_and_given_apart() {
    let reply = sample(SIMULATE);
    let over = |value: Value| {
        simulation(&with(&reply, "/if_plan_runs_out", value))
            .unwrap()
            .if_plan_runs_out
    };
    assert_eq!(simulation(&reply).unwrap().if_plan_runs_out, Added::Absent);
    assert_eq!(over(Value::Null), Added::Null);
    let given =
        json!({"model": "openai/gpt-6.2-sol", "variant": "xhigh", "plan": "openai-platform"});
    assert_eq!(
        over(given),
        Added::Given(RunsOut {
            model: "openai/gpt-6.2-sol".into(),
            variant: Some("xhigh".into()),
            plan: "openai-platform".into(),
        })
    );
}

#[test]
fn a_simulations_nulls_and_needed_members_are_told_apart() {
    let reply = sample(SIMULATE);
    for pointer in [
        "/refused",
        "/map",
        "/pick/variant",
        "/pick/account",
        "/pick/account/label",
        "/candidates/0/cost_share",
        "/candidates/0/quota/reason",
        "/candidates/0/iq/reach",
    ] {
        let null = simulation(&with(&reply, pointer, Value::Null));
        assert!(null.is_ok(), "{pointer}: {null:?}");
        assert_eq!(null, simulation(&without(&reply, pointer)), "{pointer}");
    }
    assert!(simulation(&with(&reply, "/pick", Value::Null)).is_ok());
    for pointer in [
        "/base",
        "/catalog",
        "/applies",
        "/pick",
        "/pick/model",
        "/pick/why",
        "/next",
        "/candidates",
        "/candidates/0/quota",
    ] {
        assert_eq!(
            simulation(&without(&reply, pointer)),
            unreadable(),
            "{pointer}"
        );
    }
    let mut later = reply.clone();
    with_later_members(&mut later, "simulation");
    later["seats"] = json!([{"model": "openai/gpt-6.2-sol", "variant": null}]);
    assert_eq!(simulation(&later), simulation(&reply));
}

/// The time quota comes back is absent on an older routing's reply and on
/// null, and a whole number of milliseconds where given.
#[test]
fn a_refusal_names_when_quota_is_back_only_where_given() {
    let reply = sample(SIMULATE_OUT);
    let read = simulation(&reply).unwrap();
    let refused = read.refused.as_ref().unwrap();
    assert_eq!(
        (&refused.code, refused.resets_at_ms),
        (&NoPick::OutOfQuota, None)
    );
    let null = simulation(&with(&reply, "/refused/resets_at_ms", Value::Null));
    assert_eq!(null.as_ref().ok(), Some(&read));

    let with_time = with(
        &reply,
        "/refused/resets_at_ms",
        json!(1_800_259_200_000_i64),
    );
    let until = simulation(&with_time).unwrap();
    assert_eq!(
        until.refused.as_ref().unwrap().resets_at_ms,
        Some(1_800_259_200_000)
    );
    assert_eq!(
        simulation(&without(&with_time, "/refused/resets_at_ms")).unwrap(),
        read
    );
}

/// The map is drawn cell by cell, so one that would point past its scales or
/// its models is no map.
#[test]
fn a_map_that_does_not_fit_its_scales_fails_the_reply() {
    let reply = sample(SIMULATE);
    let models = reply["map"]["models"].as_array().unwrap().len();
    for (pointer, value) in [
        ("/map/cells/0/0", json!(models)),
        ("/map/cells/0/0", json!(-1)),
        ("/map/cells/0", json!([0, 0])),
        ("/map/cells", json!([])),
        ("/map/iq", json!([0, 5])),
        ("/map/eq", json!([])),
    ] {
        assert_eq!(
            simulation(&with(&reply, pointer, value)),
            unreadable(),
            "{pointer}"
        );
    }
}
