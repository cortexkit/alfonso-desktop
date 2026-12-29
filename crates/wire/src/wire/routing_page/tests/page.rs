use super::*;

/// Routing says which groups of keys the vault keeps from it, also beside
/// plans that work, and leaves the member out while there are none. The
/// samples are from before it, as an older routing's replies are.
#[test]
fn a_page_names_the_groups_of_keys_kept_from_routing() {
    let older = sample(PAGE);
    assert!(page(&older).unwrap().keys_withheld.is_empty());
    for (sent, groups) in [
        (
            json!(["llm-gateway", "media-provider"]),
            &["llm-gateway", "media-provider"][..],
        ),
        (json!(["a-future-group"]), &["a-future-group"]),
        (json!([]), &[]),
        (json!(null), &[]),
    ] {
        let read = page(&with(&older, "/keys_withheld", sent)).unwrap();
        assert_eq!(read.keys_withheld, groups);
        assert!(!read.plans.is_empty());
    }
}

#[test]
fn every_page_sample_decodes_bare_and_wrapped() {
    let saved = both(PAGE, page_reply).unwrap();
    assert_eq!(saved.base.generation, 17);
    assert_eq!(
        saved.base.digest,
        Some(format!("sha256:{}", "1".repeat(64)))
    );
    assert!(saved.edits.is_empty());
    assert_eq!(saved.changes, None);
    assert_eq!(
        saved.catalog,
        Catalog {
            state: CatalogState::Ready,
            id: Some("catalog-example-1".into()),
            version: Some("1040".into()),
        }
    );
    let scale = &saved.quality_scale;
    assert_eq!(scale.top_score.value, None);
    assert_eq!(scale.top_score.min, Some(number(1500)));
    assert_eq!(scale.top_score.max, Some(number(2300)));
    assert_eq!(scale.strongest_score, Some(number(2300)));
    assert_eq!(scale.marks.len(), 6);

    let [head, untitled, mason, sidekick, athena, summary] = saved.tasks.as_slice() else {
        panic!("expected the sample's six tasks");
    };
    assert_eq!(head.choice.value, ChoiceKind::Chat);
    assert_eq!(head.choice.locked, Some(Locked::ChosenInChat));
    assert!(head.choice.options.is_empty());
    assert_eq!(
        (&head.jobs, &head.mix, &head.refused),
        (&None, &None, &None)
    );
    assert_eq!((&head.below_bar, &head.speed), (&None, &None));
    assert_eq!((&untitled.title, &untitled.description), (&None, &None));
    assert_eq!(mason.title.as_deref(), Some("Delegated work"));
    assert_eq!(
        mason.choice.options,
        [ChoiceKind::Automatic, ChoiceKind::Order]
    );
    assert_eq!(
        mason.jobs,
        Some(Jobs {
            days: 14,
            total: 852
        })
    );
    assert_eq!(
        mason.mix.as_ref().unwrap()[1],
        Share {
            model: "anthropic/claude-opus-5-6".into(),
            jobs: 344,
            percent: 40.4,
        }
    );
    assert_eq!(
        mason.ranges.as_ref().unwrap()[1],
        Range {
            from_iq: number(48),
            to_iq: number(74),
            model: Some("openai/gpt-6.2-sol".into()),
        }
    );
    let below_bar = mason.below_bar.as_ref().unwrap();
    assert_eq!(below_bar.value, BelowBar::Refuse);
    assert_eq!(below_bar.source.from, SourceKind::Own);
    assert_eq!(mason.speed.as_ref().unwrap().value, Speed::Standard);
    // No jobs is a count of its own, unlike jobs nobody could count.
    assert_eq!(sidekick.jobs.as_ref().unwrap().total, 0);
    assert_eq!(sidekick.mix, Some(vec![]));
    let panel = &athena.panels.as_ref().unwrap()[0];
    assert_eq!((panel.class.as_str(), panel.wanted.value), ("audit", 3));
    assert_eq!(panel.wanted.max, Some(number(8)));
    assert_eq!(panel.seats[1].model, "openai/gpt-6.3-astra");
    assert_eq!(panel.missing, Some(SeatMissing::NoOtherMaker));
    let entries = &summary.order.as_ref().unwrap().entries;
    assert_eq!(
        entries[0].value,
        "google/antigravity-claude-sonnet-5-5:high"
    );
    assert_eq!(entries[0].state, EntryState::Unavailable);
    assert_eq!(entries[0].reason, Some(Unavailable::NoSignIn));
    assert_eq!(entries[1].state, EntryState::Ready);
    assert_eq!(entries[2].reason, Some(Unavailable::Retired));

    let [claude, _, _, key] = saved.plans.as_slice() else {
        panic!("expected the sample's four plans");
    };
    assert_eq!(claude.billing, Billing::Subscription);
    let keep_free = claude.keep_free_percent.as_ref().unwrap();
    assert_eq!(keep_free.value, number(30));
    assert_eq!(
        (keep_free.min, keep_free.max),
        (Some(number(0)), Some(number(100)))
    );
    assert_eq!(claude.strategy.value, Strategy::Sticky);
    assert_eq!(claude.strategy.options.len(), 4);
    let order = claude.account_order.as_ref().unwrap();
    assert_eq!(order.source.from, SourceKind::BuiltIn);
    assert_eq!((&order.locked, order.account_ids.len()), (&None, 0));
    assert_eq!(claude.accounts[1].state, AccountState::OutOfQuota);
    assert_eq!(claude.accounts[1].used_percent, Some(100.));
    assert_eq!(claude.accounts[1].resets_at_ms, Some(1_798_200_000_000));
    assert_eq!(claude.paid_automatic, None);
    assert_eq!(key.billing, Billing::PayPerToken);
    assert_eq!(key.keep_free_percent, None);
    assert_eq!(key.accounts[0].used_percent, None);
    let paid = key.paid_automatic.as_ref().unwrap();
    assert_eq!(
        (paid.value, paid.options.as_slice()),
        (false, &[false, true][..])
    );

    let model = |id: &str| saved.models.iter().find(|model| model.id == id).unwrap();
    let opus = &model("anthropic/claude-opus-5-6").tasks["prefrontal.mason"];
    assert_eq!(opus.state, CellState::Automatic);
    assert_eq!(opus.source.from, SourceKind::Own);
    assert!(opus.reach.is_some());
    let astra = &model("openai/gpt-6.3-astra").tasks["prefrontal.sidekick"];
    assert_eq!(astra.state, CellState::Never);
    let new = model("example/new-model");
    assert_eq!(new.scores, None);
    assert_eq!(
        new.tasks["prefrontal.mason"].fixed,
        Some(Unavailable::NoScore)
    );
    assert_eq!(model("example/retired-model").name, None);

    let [notice] = saved.notices.as_slice() else {
        panic!("expected the sample's one notice");
    };
    assert_eq!(notice.code, NoticeCode::OneAccountLeft);
    assert_eq!((notice.jobs, notice.percent), (Some(344), Some(40.4)));
    let account = notice.account.as_ref().unwrap();
    assert_eq!(account.label.as_deref(), Some("Personal"));
    let suggestion = notice.suggestion.as_ref().unwrap();
    assert_eq!(suggestion.change.top_score(), Some(number(2189)));
    assert_eq!(suggestion.percent_after, Some(3.3));

    let withdrawn = both(PAGE_WITHDRAWN, page_reply).unwrap();
    assert_eq!(withdrawn.catalog.state, CatalogState::Withdrawn);
    // The id alone doesn't tell the two pages apart.
    assert_eq!(withdrawn.catalog.id, saved.catalog.id);
    assert_ne!(withdrawn.catalog, saved.catalog);
    let scale = &withdrawn.quality_scale;
    assert_eq!(scale.top_score.locked, Some(Locked::CatalogUnavailable));
    assert_eq!((scale.strongest_score, scale.marks.len()), (None, 0));
    assert_eq!(withdrawn.tasks[2].mix, None);
    assert_eq!(
        withdrawn.tasks[4].panels.as_ref().unwrap()[0].missing,
        Some(SeatMissing::CatalogWithdrawn)
    );
}

#[test]
fn a_page_with_edits_says_what_they_change() {
    let served = sample(PAGE_CHANGE);
    let draft = both(PAGE_CHANGE, page_reply).unwrap();
    assert_eq!(draft.edits.rows(), served["edits"].as_array().unwrap());
    assert_eq!(
        serde_json::to_value(draft.draft()).unwrap(),
        json!({"base": served["base"], "edits": served["edits"]})
    );
    assert_eq!(draft.quality_scale.top_score.value, Some(number(2189)));

    let changes = draft.changes.unwrap();
    assert!(changes.complete);
    assert_eq!(changes.unknown, []);
    let [task] = changes.tasks.as_slice() else {
        panic!("expected one task");
    };
    assert_eq!(task.id, "prefrontal.mason");
    assert_eq!(task.before.mix.as_ref().unwrap().len(), 3);
    assert_eq!(task.after.refused.as_ref().unwrap().jobs, 0);
    let after: Vec<_> = task.after.ranges.as_ref().unwrap().iter().collect();
    assert_eq!(after[0].model.as_deref(), Some("openai/gpt-6.2-sol"));
    let tasks: Vec<_> = changes.rules.iter().map(RuleChange::task).collect();
    assert_eq!(tasks, [None, Some("prefrontal.mason")]);
    let [warning] = changes.warnings.as_slice() else {
        panic!("expected one warning");
    };
    assert_eq!(warning.code, NoticeCode::OneAccountLeft);
    assert_eq!(warning.task.as_deref(), Some("prefrontal.mason"));
    assert!(warning.from_iq.is_some());
}

/// Two rules are the same only when every member of them is, one this app
/// doesn't read included, because a save compares the effect it checks with
/// the one the person saw.
#[test]
fn a_changed_rule_is_compared_whole() {
    let served = sample(PAGE_CHANGE);
    let shown = page(&served).unwrap().changes.unwrap();
    for (pointer, value) in [
        ("/changes/rules/1/after", json!("named")),
        ("/changes/rules/1/plan", json!("openai")),
        ("/changes/rules/0/before", json!(2300)),
    ] {
        let other = page(&with(&served, pointer, value)).unwrap();
        assert_ne!(other.changes.unwrap().rules, shown.rules, "{pointer}");
    }
}

/// A place the contract or a sample gives as null. What the reply says there
/// is absent either way, so leaving the member out reads the same.
#[test]
fn a_null_is_absent_wherever_one_may_stand() {
    let saved = with(
        &sample(PAGE),
        &format!("{MASON}/description"),
        json!("Coding and other jobs"),
    );
    assert!(page(&saved).unwrap().tasks[2].description.is_some());
    let change = sample(PAGE_CHANGE);
    let opus = "/models/0/tasks/prefrontal.mason";
    for pointer in [
        "/catalog/id",
        "/catalog/version",
        "/quality_scale/strongest_score",
        "/quality_scale/marks",
        "/quality_scale/top_score/min",
        "/quality_scale/top_score/max",
        "/quality_scale/top_score/locked",
        "/tasks/0/choice/locked",
        "/tasks/2/title",
        "/tasks/2/description",
        "/tasks/2/module",
        "/tasks/2/choice/options",
        "/tasks/2/jobs",
        "/tasks/2/mix",
        "/tasks/2/refused",
        "/tasks/2/ranges",
        "/tasks/2/order",
        "/tasks/2/below_bar",
        "/tasks/2/speed",
        "/tasks/2/children",
        "/tasks/4/panels",
        "/tasks/4/panels/0/missing",
        "/tasks/4/panels/0/seats/0/variant",
        "/tasks/5/order/locked",
        "/tasks/5/order/entries/0/variant",
        "/tasks/5/order/entries/0/reason",
        "/plans/0/keep_free_percent",
        "/plans/0/keep_free_percent/locked",
        "/plans/0/accounts/0/label",
        "/plans/0/accounts/0/used_percent",
        "/plans/0/accounts/0/window",
        "/plans/0/accounts/0/resets_at_ms",
        "/plans/0/tasks/head/locked",
        "/plans/3/paid_automatic",
        "/models/0/name",
        "/models/0/scores",
        &format!("{opus}/locked"),
        &format!("{opus}/reach"),
        &format!("{opus}/fixed"),
        "/notices/0/task",
        "/notices/0/from_iq",
        "/notices/0/jobs",
        "/notices/0/percent",
        "/notices/0/account",
        "/notices/0/account/label",
        "/notices/0/suggestion",
        "/notices/0/suggestion/percent_after",
        "/changes",
    ] {
        let null = page(&with(&saved, pointer, Value::Null));
        assert!(null.is_ok(), "{pointer}: {null:?}");
        assert_eq!(null, page(&without(&saved, pointer)), "{pointer}");
    }
    for pointer in [
        "/changes/tasks/0/before/mix",
        "/changes/tasks/0/before/refused",
        "/changes/tasks/0/after/ranges",
        "/changes/warnings/0/task",
        "/changes/warnings/0/from_iq",
    ] {
        let null = page(&with(&change, pointer, Value::Null));
        assert!(null.is_ok(), "{pointer}: {null:?}");
        assert_eq!(null, page(&without(&change, pointer)), "{pointer}");
    }
}

/// Here null says something of its own: the scale follows the strongest
/// model, or no model gets these jobs. A reply that leaves the member out
/// said no such thing, so it isn't read as if it had.
#[test]
fn a_null_with_a_meaning_must_be_in_the_reply() {
    let demand = json!([{"from_iq": 95, "to_iq": 100, "jobs": 12, "model": "openai/gpt-6.2-sol"}]);
    let reply = with(&sample(PAGE_CHANGE), &format!("{MASON}/demand"), demand);
    for pointer in [
        "/quality_scale/top_score/value",
        "/tasks/2/ranges/0/model",
        "/tasks/2/demand/0/model",
        "/changes/tasks/0/after/ranges/0/model",
    ] {
        assert!(
            page(&with(&reply, pointer, Value::Null)).is_ok(),
            "{pointer}"
        );
        assert_eq!(page(&without(&reply, pointer)), unreadable(), "{pointer}");
    }
}

#[test]
fn a_reply_without_a_needed_member_fails_as_a_whole() {
    let saved = sample(PAGE);
    let change = sample(PAGE_CHANGE);
    for pointer in [
        "/base",
        "/base/generation",
        "/edits",
        "/catalog",
        "/catalog/state",
        "/quality_scale",
        "/quality_scale/top_score",
        "/tasks",
        "/tasks/2/id",
        "/tasks/2/choice",
        "/tasks/2/choice/value",
        "/tasks/2/choice/source",
        "/tasks/5/order/entries",
        "/tasks/5/order/entries/0/value",
        "/plans",
        "/plans/0/accounts",
        "/plans/0/strategy",
        "/models",
        "/models/0/plan",
        "/models/0/tasks/prefrontal.mason/state",
        "/notices",
        "/notices/0/code",
    ] {
        assert_eq!(page(&without(&saved, pointer)), unreadable(), "{pointer}");
        let null = with(&saved, pointer, Value::Null);
        assert_eq!(page(&null), unreadable(), "{pointer}");
    }
    for pointer in [
        "/changes/complete",
        "/changes/unknown",
        "/changes/tasks",
        "/changes/panels",
        "/changes/chat",
        "/changes/rules",
        "/changes/other",
        "/changes/warnings",
    ] {
        assert_eq!(page(&without(&change, pointer)), unreadable(), "{pointer}");
    }
    let silent = Err(Failure::Malformed(Malformed::NoChanges));
    assert_eq!(page(&without(&change, "/changes")), silent);
    assert_eq!(page(&with(&change, "/changes", Value::Null)), silent);

    for (pointer, value) in [
        ("/tasks/2/jobs/total", json!("852")),
        ("/tasks/2/title", json!(7)),
        ("/plans/0/accounts/0/used_percent", json!("22")),
        ("/edits", json!({})),
    ] {
        assert_eq!(
            page(&with(&saved, pointer, value)),
            unreadable(),
            "{pointer}"
        );
    }
    for (broken, category) in [("{\"base\":", Category::Eof), ("{]", Category::Syntax)] {
        assert_eq!(
            page_reply(broken.as_bytes()),
            Err(Failure::Malformed(Malformed::Shape(category)))
        );
    }
    assert_eq!(page_reply(br#"{"result": null}"#), unreadable());
}

#[test]
fn members_this_app_does_not_know_change_nothing() {
    for text in [PAGE, PAGE_CHANGE, PAGE_WITHDRAWN] {
        let mut later = sample(text);
        with_later_members(&mut later, "page");
        assert_ne!(later, sample(text));
        assert_eq!(page(&later), page(&sample(text)));
    }
    // Quick setup is in the contract and not in the samples. This version
    // of the page doesn't use it, whatever it holds.
    for quick_setup in [
        Value::Null,
        json!({"plans": [], "level": {"value": null, "options": []}, "keep_free": 20}),
    ] {
        let reply = with(&sample(PAGE), "/quick_setup", quick_setup);
        assert_eq!(page(&reply), page(&sample(PAGE)));
    }
}

/// The samples give the scale's limits inside its setting, the contract
/// beside it. Both read the same.
#[test]
fn the_scales_limits_are_read_inside_the_setting_or_beside_it() {
    let inside = sample(PAGE);
    let mut beside = without(&inside, "/quality_scale/top_score/min");
    beside = without(&beside, "/quality_scale/top_score/max");
    let neither = page(&beside).unwrap().quality_scale.top_score;
    assert_eq!((neither.min, neither.max), (None, None));
    beside = with(&beside, "/quality_scale/min", json!(1500));
    beside = with(&beside, "/quality_scale/max", json!(2300));
    assert_eq!(page(&beside), page(&inside));
}

/// The parts of a task come inside it, in the task's own shape, and the
/// newer members with them.
#[test]
fn a_reply_with_children_and_the_newer_members_decodes() {
    let mut reply = sample(PAGE);
    let mut child = reply["tasks"][2].clone();
    child["id"] = json!("prefrontal.athena.synthesizer");
    child["title"] = json!("Research summaries");
    child["description"] = json!("Puts the reviewers’ answers together");
    child["choice"]["source"] = json!({"from": "task", "id": "prefrontal.athena"});
    child["typical_eq"] = json!(20);
    child["demand"] = json!([
        {"from_iq": 75, "to_iq": 79, "jobs": 33, "model": "openai/gpt-6.2-sol"},
        {"from_iq": 75, "to_iq": 79, "jobs": 4, "model": null},
        {"from_iq": 95, "to_iq": 100, "jobs": 12, "model": "anthropic/claude-opus-5-6"},
    ]);
    reply["tasks"][4]["children"] = json!([child]);

    let decoded = page(&reply).unwrap();
    let [child] = decoded.tasks[4].children.as_slice() else {
        panic!("expected one part of the task");
    };
    assert_eq!(child.id, "prefrontal.athena.synthesizer");
    assert_eq!(
        child.description.as_deref(),
        Some("Puts the reviewers’ answers together")
    );
    assert_eq!(
        child.choice.source,
        Source {
            from: SourceKind::Task,
            id: Some("prefrontal.athena".into()),
        }
    );
    assert_eq!(child.typical_eq, Some(number(20)));
    let demand = child.demand.given().unwrap();
    assert_eq!(demand.len(), 3);
    assert_eq!((demand[1].jobs, &demand[1].model), (4, &None));
    assert_eq!(
        (demand[2].from_iq, demand[2].to_iq),
        (number(95), number(100))
    );
    assert_eq!(child.children, []);
}

/// No demand served, demand nobody could count and no recent jobs are three
/// different answers.
#[test]
fn missing_uncounted_and_empty_demand_stay_apart() {
    let reply = sample(PAGE);
    let demand = |value: Value| {
        let reply = with(&reply, &format!("{MASON}/demand"), value);
        page(&reply).unwrap().tasks[2].demand.clone()
    };
    let absent = page(&reply).unwrap().tasks[2].clone();
    assert_eq!(absent.demand, Added::Absent);
    assert_eq!(absent.typical_eq, None);
    assert_eq!(demand(Value::Null), Added::Null);
    assert_eq!(demand(json!([])), Added::Given(vec![]));
}

/// The page's own settings that a draft changes come with the values from
/// before and after, in the form of the change that sets each.
#[test]
fn a_changed_setting_says_what_it_belongs_to_and_both_values() {
    let mut reply = sample(PAGE_CHANGE);
    assert_eq!(page(&reply).unwrap().changes.unwrap().settings, []);
    reply["changes"]["settings"] = json!([
        {"kind": "keep_free", "plan": "openai", "before": 20, "after": 30},
        {"kind": "panel_seats", "task": "prefrontal.athena", "class": "audit", "before": 4, "after": 5},
        {"kind": "quality_scale", "before": null, "after": 74},
        {"kind": "a_later_one", "before": [], "after": {}},
    ]);
    let read = page(&reply).unwrap().changes.unwrap().settings;
    let of: Vec<_> = read
        .iter()
        .map(|one| (one.kind().unwrap(), one.task(), one.plan()))
        .collect();
    assert_eq!(
        of,
        [
            ("keep_free", None, Some("openai")),
            ("panel_seats", Some("prefrontal.athena"), None),
            ("quality_scale", None, None),
            ("a_later_one", None, None),
        ]
    );
    let values = |at: usize| (read[at].before().unwrap(), read[at].after().unwrap());
    assert_eq!(values(0), (&json!(20), &json!(30)));
    assert_eq!(read[1].class(), Some("audit"));
    assert_eq!(values(2), (&json!(null), &json!(74)));
}
