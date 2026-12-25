use super::*;

/// The body of a request, as the module gets it.
fn body(request: crate::wire::Request) -> Value {
    serde_json::from_slice(&request.2).unwrap()
}

fn change(change: Change) -> Value {
    let draft = page(&sample(PAGE)).unwrap().draft();
    let mut body = body(
        PageQuery::Change {
            draft,
            change: AskedChange::Own(change),
        }
        .request(),
    );
    assert_eq!(body["method"], "route.settings_page");
    let mut params = body["params"].take();
    let change = params["change"].take();
    let saved = sample(PAGE);
    assert_eq!(
        params,
        json!({"base": saved["base"], "edits": [], "change": null})
    );
    change
}

#[test]
fn the_requests_are_the_samples() {
    let saved = PageQuery::Saved {}.request();
    assert_eq!(
        body(saved),
        sample(fixture!("route-settings-draft-3/page.request.json"))
    );

    // The sample adds a second change to a draft that holds the first, so
    // the draft is the one the reply to the first change served.
    let mut before = sample(PAGE_CHANGE);
    before["edits"].as_array_mut().unwrap().truncate(1);
    let draft = page(&before).unwrap().draft();
    let second = PageQuery::Change {
        draft: draft.clone(),
        change: AskedChange::Own(Change::Rule {
            target: Target::Model("openai/gpt-6.1-terra".into()),
            task: "prefrontal.mason".into(),
            state: RuleState::Never,
        }),
    };
    let served = sample(fixture!("route-settings-draft-3/page-change.request.json"));
    assert_eq!(body(second.request()), served);

    // Asking for a draft again sends it as it is, with no change.
    assert_eq!(
        body(PageQuery::Draft(draft).request()),
        json!({
            "method": "route.settings_page",
            "params": {"base": before["base"], "edits": before["edits"]},
        })
    );

    let draft = page(&sample(PAGE)).unwrap().draft();
    let mut asked = SimulationQuery {
        draft,
        task: "prefrontal.mason".into(),
        iq: number(70),
        eq: number(20),
        out_of_quota: vec![],
    };
    assert_eq!(
        body(asked.request()),
        sample(fixture!("route-settings-draft-3/simulate.request.json"))
    );
    asked.iq = number(90);
    asked.out_of_quota = vec!["anthropic".into()];
    assert_eq!(
        body(asked.request()),
        sample(fixture!(
            "route-settings-draft-3/simulate-out-of-quota.request.json"
        ))
    );
}

/// The kind each change is sent as. A new change has to be named here, and
/// so in the list the test below checks.
fn kind(change: &Change) -> &'static str {
    match change {
        Change::QualityScale { .. } => "quality_scale",
        Change::Rule { .. } => "rule",
        Change::TaskChoice { .. } => "task_choice",
        Change::TaskOrder { .. } => "task_order",
        Change::BelowBar { .. } => "below_bar",
        Change::Speed { .. } => "speed",
        Change::KeepFree { .. } => "keep_free",
        Change::Strategy { .. } => "strategy",
        Change::PaidAutomatic { .. } => "paid_automatic",
        Change::PaidChoice { .. } => "paid_choice",
        Change::PaidKeys { .. } => "paid_keys",
        Change::PanelSeats { .. } => "panel_seats",
    }
}

#[test]
fn each_change_is_sent_as_its_whole_body() {
    let mason = || "prefrontal.mason".to_owned();
    let cases = [
        (
            Change::QualityScale {
                top_score: Some(number(2189)),
            },
            json!({"kind": "quality_scale", "top_score": 2189}),
        ),
        (
            Change::QualityScale { top_score: None },
            json!({"kind": "quality_scale", "top_score": null}),
        ),
        (
            Change::Rule {
                target: Target::Model("openai/gpt-6.1-terra".into()),
                task: mason(),
                state: RuleState::Never,
            },
            sample(fixture!("route-settings-draft-3/page-change.request.json"))["params"]["change"]
                .clone(),
        ),
        (
            Change::Rule {
                target: Target::Plan("openai".into()),
                task: mason(),
                state: RuleState::Automatic,
            },
            json!({"kind": "rule", "target": {"plan": "openai"}, "task": "prefrontal.mason", "state": "automatic"}),
        ),
        (
            Change::Rule {
                target: Target::Model("openai/gpt-6.1-terra".into()),
                task: "head".into(),
                state: RuleState::Named,
            },
            json!({"kind": "rule", "target": {"model": "openai/gpt-6.1-terra"}, "task": "head", "state": "named"}),
        ),
        (
            Change::Rule {
                target: Target::Model("openai/gpt-6.1-terra".into()),
                task: mason(),
                state: RuleState::Inherit,
            },
            json!({"kind": "rule", "target": {"model": "openai/gpt-6.1-terra"}, "task": "prefrontal.mason", "state": "inherit"}),
        ),
        (
            Change::TaskChoice {
                task: mason(),
                choice: TaskChoice::Order,
            },
            json!({"kind": "task_choice", "task": "prefrontal.mason", "choice": "order"}),
        ),
        (
            Change::TaskChoice {
                task: mason(),
                choice: TaskChoice::Automatic,
            },
            json!({"kind": "task_choice", "task": "prefrontal.mason", "choice": "automatic"}),
        ),
        (
            Change::TaskOrder {
                task: "magic-context.summary".into(),
                order: vec![
                    "openai/gpt-6.2-sol:high".into(),
                    "example/retired-model:high".into(),
                ],
            },
            json!({
                "kind": "task_order", "task": "magic-context.summary",
                "order": ["openai/gpt-6.2-sol:high", "example/retired-model:high"],
            }),
        ),
        (
            Change::BelowBar {
                task: mason(),
                action: BelowBar::BestEffort,
            },
            json!({"kind": "below_bar", "task": "prefrontal.mason", "action": "best_effort"}),
        ),
        (
            Change::Speed {
                task: mason(),
                speed: Speed::Fast,
            },
            json!({"kind": "speed", "task": "prefrontal.mason", "speed": "fast"}),
        ),
        (
            Change::KeepFree {
                plan: "anthropic".into(),
                percent: number(30),
            },
            json!({"kind": "keep_free", "plan": "anthropic", "percent": 30}),
        ),
        (
            Change::Strategy {
                plan: None,
                strategy: Strategy::RoundRobin,
            },
            json!({"kind": "strategy", "plan": null, "strategy": "round_robin"}),
        ),
        (
            Change::Strategy {
                plan: Some("anthropic".into()),
                strategy: Strategy::Ordered,
            },
            json!({"kind": "strategy", "plan": "anthropic", "strategy": "ordered"}),
        ),
        (
            Change::PaidAutomatic {
                plan: "openai-platform".into(),
                on: true,
            },
            json!({"kind": "paid_automatic", "plan": "openai-platform", "on": true}),
        ),
        (
            Change::PaidChoice {
                plan: "openai-platform".into(),
                on: false,
            },
            json!({"kind": "paid_choice", "plan": "openai-platform", "on": false}),
        ),
        (
            Change::PaidKeys {
                value: PaidKey::ByPrice,
            },
            json!({"kind": "paid_keys", "value": "by_price"}),
        ),
        (
            Change::PanelSeats {
                task: "prefrontal.athena".into(),
                class: "audit".into(),
                wanted: 4,
            },
            json!({"kind": "panel_seats", "task": "prefrontal.athena", "class": "audit", "wanted": 4}),
        ),
    ];
    let mut kinds = Vec::new();
    for (asked, wanted) in cases {
        let kind = kind(&asked);
        assert_eq!(wanted["kind"], kind);
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
        assert_eq!(change(asked), wanted);
    }
    // The contract also has `account_order`, `reset` and `quick_setup`. This
    // version sends none of them.
    assert_eq!(
        kinds,
        [
            "quality_scale",
            "rule",
            "task_choice",
            "task_order",
            "below_bar",
            "speed",
            "keep_free",
            "strategy",
            "paid_automatic",
            "paid_choice",
            "paid_keys",
            "panel_seats",
        ]
    );
}

/// The app never reads or rebuilds the change routing offers: a member it
/// doesn't know goes back too, and the bytes are the ones that came.
#[test]
fn a_suggested_change_goes_back_as_it_came() {
    let sent = |change: &str| {
        let mut reply = sample(PAGE);
        reply["notices"][0]["suggestion"]["change"] = sample(change);
        let page = page(&reply).unwrap();
        let change = page.notices[0].suggestion.as_ref().unwrap().change.clone();
        let score = change.top_score();
        let request = PageQuery::Change {
            draft: page.draft(),
            change: AskedChange::Suggested(change),
        }
        .request();
        (String::from_utf8(request.2).unwrap(), score)
    };
    for (change, score) in [
        (r#"{"kind":"quality_scale","top_score":2189}"#, Some(2189)),
        (
            r#"{"later":[1,null],"top_score":2189,"kind":"quality_scale"}"#,
            Some(2189),
        ),
        (r#"{"kind":"quality_scale","top_score":null}"#, None),
        (r#"{"kind":"later_kind","top_score":2189}"#, None),
    ] {
        let (body, read) = sent(change);
        assert!(body.contains(&format!(r#""change":{change}"#)), "{body}");
        assert_eq!(read, score.map(number), "{change}");
    }
}

/// A served number goes back as the number it was.
#[test]
fn a_whole_number_never_gains_decimals() {
    for (served, shown) in [
        ("2189", "2189"),
        ("2189.0", "2189"),
        ("20.5", "20.5"),
        ("0", "0"),
    ] {
        let number: Number = serde_json::from_str(served).unwrap();
        assert_eq!(serde_json::to_string(&number).unwrap(), shown);
        assert_eq!(number.to_string(), shown);
    }
}
