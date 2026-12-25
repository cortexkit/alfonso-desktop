//! How a press travels: one request at a time, each on top of the reply
//! before, and a press that no longer fits dropped at its turn.

use super::order::{Edit, change as order_change};
use super::*;
use crate::wire::ladder_choices::Choice;

fn choice(value: &str) -> Choice {
    Choice {
        value: value.into(),
        variant: value.split_once(':').map(|(_, level)| level.into()),
    }
}

/// The summary task's order after `edit`, on the page shown.
fn order(rig: &Rig, edit: Edit) -> AskedChange {
    let page = rig.draft.page().unwrap();
    let task = page.tasks.iter().find(|task| task.id == SUMMARY).unwrap();
    order_change(SUMMARY, task.order.as_ref().unwrap(), edit).unwrap()
}

#[test]
fn presses_go_one_at_a_time_in_order_each_on_the_reply_before() {
    let mut rig = Rig::new();
    let presses = [below_bar(), speed(), never()];
    assert!(!rig.draft.holds_change());
    for press in &presses {
        rig.press(press);
        assert!(rig.draft.holds_change());
    }
    let first = rig.asks(change_on("", &presses[0]));
    // Each control shows what was asked for, and the page the last reply.
    for press in &presses {
        assert_eq!(rig.draft.pending(&Control::of(press)), Some(press));
    }
    assert_eq!(rig.shown(), json!([]));
    rig.answers(first, page_with("a"));
    assert_eq!(rig.draft.pending(&Control::of(&presses[0])), None);
    let second = rig.asks(change_on("a", &presses[1]));
    assert!(!rig.draft.settled());
    rig.answers(second, page_with("ab"));
    let third = rig.asks(change_on("ab", &presses[2]));
    rig.answers(third, page_with("abc"));
    rig.quiet();
    assert_eq!(rig.shown(), edits("abc"));
    assert!(rig.draft.settled() && rig.draft.holds_change());
    let draft = serde_json::to_value(rig.draft.draft().unwrap()).unwrap();
    assert_eq!(draft, draft_of("abc"));
}

#[test]
fn a_change_undone_by_hand_leaves_no_change_held() {
    let mut rig = Rig::changed();
    let back = own(Change::BelowBar {
        task: MASON.into(),
        action: BelowBar::Refuse,
    });
    rig.press(&back);
    let sent = rig.asks(change_on("a", &back));
    assert!(rig.draft.holds_change());
    rig.answers(sent, page_with(""));
    assert!(!rig.draft.holds_change() && !rig.draft.can_discard());
}

#[test]
fn a_control_waiting_for_its_reply_takes_no_second_press() {
    let mut rig = Rig::new();
    let automatic = rule(TERRA, MASON, RuleState::Named);
    rig.press(&never());
    // Not yet sent, then sent: the same either way.
    assert_eq!(rig.draft.takes(&automatic), Err(Shut::Waiting));
    let sent = rig.asks(change_on("", &never()));
    assert_eq!(
        rig.draft.press(&automatic, By::Press),
        Err(Shut::Waiting),
        "a press on the same cell"
    );
    // The same model for another task is another setting.
    rig.press(&rule(TERRA, "prefrontal.sidekick", RuleState::Never));
    rig.answers(sent, page_with("a"));
    assert_eq!(rig.draft.takes(&automatic), Ok(()));
}

#[test]
fn an_order_is_sent_whole_with_the_entries_that_cannot_run() {
    let without = "google/antigravity-claude-sonnet-5-5:high";
    let sol = "openai/gpt-6.2-sol:high";
    let retired = "example/retired-model:high";
    let low = choice("openai/gpt-6.2-sol:low");
    let terra = choice("openai/gpt-6.1-terra");
    for (edit, values) in [
        (Edit::Move { from: 2, to: 0 }, vec![retired, without, sol]),
        (Edit::Move { from: 0, to: 1 }, vec![sol, without, retired]),
        (Edit::Remove(1), vec![without, retired]),
        (
            Edit::Level {
                at: 1,
                choice: &low,
            },
            vec![without, "openai/gpt-6.2-sol:low", retired],
        ),
        (
            Edit::Add(&terra),
            vec![without, sol, retired, "openai/gpt-6.1-terra"],
        ),
    ] {
        let mut rig = Rig::new();
        let change = order(&rig, edit);
        rig.press(&change);
        rig.asks(json!({"base": base(), "edits": [], "change":
            {"kind": "task_order", "task": SUMMARY, "order": values}}));
    }
}

#[test]
fn a_tasks_whole_order_is_one_control() {
    let mut rig = Rig::new();
    let first = order(&rig, Edit::Move { from: 2, to: 0 });
    let terra = choice("openai/gpt-6.1-terra");
    let others = [
        order(&rig, Edit::Remove(0)),
        order(&rig, Edit::Move { from: 0, to: 1 }),
        order(&rig, Edit::Add(&terra)),
        order(
            &rig,
            Edit::Level {
                at: 0,
                choice: &terra,
            },
        ),
    ];
    rig.press(&speed());
    rig.press(&first);
    let sent = rig.asks(change_on("", &speed()));
    // While the first one is queued, and while it is out.
    for other in &others {
        assert_eq!(rig.draft.takes(other), Err(Shut::Waiting));
    }
    rig.answers(sent, page_with("a"));
    let sent = rig.asks(change_on("a", &first));
    for other in &others {
        assert_eq!(rig.draft.press(other, By::Press), Err(Shut::Waiting));
    }
    rig.answers(sent, page_with("ab"));
    assert_eq!(rig.draft.takes(&others[0]), Ok(()));
}

#[test]
fn a_queued_press_that_no_longer_fits_is_dropped_alone() {
    let summary_order = at_task(SUMMARY, "/order/entries");
    let shorter = {
        let page = sample(PAGE);
        let entries = page.pointer(&summary_order).unwrap().as_array().unwrap();
        json!(entries[1..])
    };
    let order_move = own(Change::TaskOrder {
        task: SUMMARY.into(),
        order: vec![
            "openai/gpt-6.2-sol:high".into(),
            "google/antigravity-claude-sonnet-5-5:high".into(),
            "example/retired-model:high".into(),
        ],
    });
    let fast = |id: &str| {
        own(Change::Speed {
            task: id.into(),
            speed: Speed::Fast,
        })
    };
    let to_order = own(Change::TaskChoice {
        task: MASON.into(),
        choice: TaskChoice::Order,
    });
    let seats = own(Change::PanelSeats {
        task: "prefrontal.athena".into(),
        class: "audit".into(),
        wanted: 6,
    });
    let locked = json!("set_for_all_computers");
    let cases = [
        // The model, setting or group of reviewers it is about is gone.
        (never(), at_cell(TERRA, "prefrontal.mason", ""), None),
        (fast(MASON), at_task(MASON, "/speed"), Some(Value::Null)),
        (
            keep_free("openai", 20),
            at_plan("openai", "/keep_free_percent"),
            Some(Value::Null),
        ),
        (
            seats.clone(),
            at_task("prefrontal.athena", "/panels/0/class"),
            Some(json!("review")),
        ),
        // It is locked now, or the model can't run.
        (
            never(),
            at_cell(TERRA, MASON, "/locked"),
            Some(locked.clone()),
        ),
        (
            never(),
            at_cell(TERRA, MASON, "/fixed"),
            Some(json!("no_sign_in")),
        ),
        (
            order_move.clone(),
            at_task(SUMMARY, "/order/locked"),
            Some(locked.clone()),
        ),
        (
            scale(Some(2000)),
            "/quality_scale/top_score/locked".into(),
            Some(locked),
        ),
        // Its value isn't offered any more.
        (
            fast(MASON),
            at_task(MASON, "/speed/options"),
            Some(json!(["standard"])),
        ),
        (
            to_order,
            at_task(MASON, "/choice/options"),
            Some(json!(["automatic"])),
        ),
        (
            keep_free("openai", 20),
            at_plan("openai", "/keep_free_percent/max"),
            Some(json!(15)),
        ),
        (
            seats,
            at_task("prefrontal.athena", "/panels/0/wanted/max"),
            Some(json!(5)),
        ),
        // The order was changed, or isn't followed any more.
        (order_move.clone(), summary_order, Some(shorter)),
        (
            order_move,
            at_task(SUMMARY, "/choice/value"),
            Some(json!("automatic")),
        ),
    ];
    for (press, pointer, value) in cases {
        let mut rig = Rig::new();
        rig.press(&below_bar());
        rig.press(&press);
        rig.press(&keep_free("anthropic", 45));
        let sent = rig.asks(change_on("", &below_bar()));
        let mut reply = page_with("a");
        match value {
            Some(value) => reply = with(reply, &[(&pointer, value)]),
            None => {
                let (cells, task) = pointer.rsplit_once('/').unwrap();
                let cells = reply.pointer_mut(cells).unwrap().as_object_mut();
                assert!(cells.unwrap().remove(task).is_some());
            }
        }
        rig.answers(sent, reply);
        assert_eq!(rig.draft.unused(), None);
        // The one behind it still goes, on the same reply.
        let sent = rig.asks(change_on("a", &keep_free("anthropic", 45)));
        assert_eq!(
            rig.draft.unused(),
            Some(Unused::SettingsChanged),
            "{pointer}"
        );
        assert_eq!(rig.draft.pending(&Control::of(&press)), None);
        rig.answers(sent, page_with("ab"));
        rig.quiet();
        // The page keeps saying so until the next press.
        assert_eq!(rig.draft.unused(), Some(Unused::SettingsChanged));
        rig.press(&speed());
        assert_eq!(rig.draft.unused(), None);
    }
}

#[test]
fn an_order_move_behind_a_change_to_automatic_is_dropped() {
    let mut rig = Rig::new();
    let automatic = own(Change::TaskChoice {
        task: SUMMARY.into(),
        choice: TaskChoice::Automatic,
    });
    let moved = order(&rig, Edit::Move { from: 1, to: 0 });
    rig.press(&automatic);
    rig.press(&moved);
    rig.press(&never());
    let sent = rig.asks(change_on("", &automatic));
    let value = at_task(SUMMARY, "/choice/value");
    let reply = with(page_with("a"), &[(&value, json!("automatic"))]);
    rig.answers(sent, reply);
    rig.asks(change_on("a", &never()));
    assert_eq!(rig.draft.unused(), Some(Unused::SettingsChanged));
}

#[test]
fn an_order_whose_entries_only_ran_out_of_quota_still_moves() {
    let mut rig = Rig::new();
    let moved = order(&rig, Edit::Move { from: 1, to: 0 });
    rig.press(&speed());
    rig.press(&moved);
    let sent = rig.asks(change_on("", &speed()));
    let state = at_task(SUMMARY, "/order/entries/1/state");
    rig.answers(
        sent,
        with(page_with("a"), &[(&state, json!("out_of_quota"))]),
    );
    rig.asks(change_on("a", &moved));
    assert_eq!(rig.draft.unused(), None);
}

#[test]
fn presses_behind_a_refresh_with_other_settings_are_dropped() {
    let mut rig = Rig::new();
    rig.draft.read_again();
    let refresh = rig.asks(json!({}));
    rig.press(&never());
    rig.press(&speed());
    rig.quiet();
    rig.answers(refresh, with(page_with(""), &[("/base", newer_base())]));
    let step = rig.draft.poll(rig.now);
    // Nothing is sent, and the window still has something new to say.
    assert_eq!((step.request, step.changed), (None, true));
    assert_eq!(rig.draft.unused(), Some(Unused::SettingsChanged));
    assert!(!rig.draft.holds_change() && rig.live());
    // Behind one that brings the same settings they go.
    let mut rig = Rig::new();
    rig.draft.read_again();
    let refresh = rig.asks(json!({}));
    rig.press(&never());
    rig.answers(refresh, page_with(""));
    rig.asks(change_on("", &never()));
}

#[test]
fn a_refused_change_returns_and_the_ones_behind_it_go() {
    let mut rig = Rig::changed();
    let reason = InvalidReason::ModelNotAvailableForTask;
    rig.press(&never());
    rig.press(&speed());
    let sent = rig.asks(change_on("a", &never()));
    rig.fails(sent, Failure::InvalidChange(Some(reason.clone())));
    let cell = Control::of(&never());
    assert_eq!(rig.draft.pending(&cell), None);
    assert_eq!(rig.shown(), edits("a"));
    assert_eq!(
        rig.draft.refusal(&cell),
        Some(&Refusal {
            control: cell.clone(),
            reason: Some(reason),
        })
    );
    // The control is live again, and the queue goes on with the same draft.
    let sent = rig.asks(change_on("a", &speed()));
    rig.answers(sent, page_with("ab"));
    assert!(rig.draft.refusal(&cell).is_some());
    rig.press(&never());
    assert_eq!(rig.draft.refusal(&cell), None);
}

#[test]
fn a_page_takes_only_what_it_offers() {
    let rig = Rig::new();
    let to_order = |task| Change::TaskChoice {
        task,
        choice: TaskChoice::Order,
    };
    let all = |strategy| {
        own(Change::Strategy {
            plan: None,
            strategy,
        })
    };
    for (change, taken) in [
        (to_order(MASON.into()), Ok(())),
        (to_order("nobody".into()), Err(Shut::Gone)),
        (to_order("prefrontal.athena".into()), Err(Shut::Locked)),
        (
            Change::TaskOrder {
                task: MASON.into(),
                order: vec![SOL.into()],
            },
            Err(Shut::Gone),
        ),
    ] {
        assert_eq!(rig.draft.takes(&own(change.clone())), taken, "{change:?}");
    }
    for (change, taken) in [
        (scale(None), Ok(())),
        (scale(Some(1500)), Ok(())),
        (scale(Some(1499)), Err(Shut::NotAllowed)),
        (scale(Some(2301)), Err(Shut::NotAllowed)),
        (keep_free("openai", 100), Ok(())),
        (keep_free("openai", 101), Err(Shut::NotAllowed)),
        (keep_free("openai-platform", 10), Err(Shut::Gone)),
        (all(Strategy::Hybrid), Ok(())),
        (
            all(Strategy::Unknown("later".into())),
            Err(Shut::NotAllowed),
        ),
        (
            rule("nobody/none", MASON, RuleState::Never),
            Err(Shut::Gone),
        ),
        // A model that can't run here says why, and takes no rule.
        (
            rule("example/retired-model", MASON, RuleState::Never),
            Err(Shut::Locked),
        ),
        // Only a model whose rule is its own can go back to its plan's.
        (rule("openai/gpt-6-luna", MASON, RuleState::Inherit), Ok(())),
        (
            rule(TERRA, MASON, RuleState::Inherit),
            Err(Shut::NotAllowed),
        ),
        // A chat lists a model or hides it, and never picks one itself.
        (rule(SOL, "head", RuleState::Never), Ok(())),
        (
            rule(SOL, "head", RuleState::Automatic),
            Err(Shut::NotAllowed),
        ),
        (
            own(Change::BelowBar {
                task: "head".into(),
                action: BelowBar::Refuse,
            }),
            Err(Shut::Gone),
        ),
        (
            own(Change::PaidAutomatic {
                plan: "openai-platform".into(),
                on: true,
            }),
            Ok(()),
        ),
        (
            own(Change::PaidAutomatic {
                plan: "openai".into(),
                on: true,
            }),
            Err(Shut::Gone),
        ),
        (
            own(Change::Rule {
                target: Target::Plan("openai".into()),
                task: MASON.into(),
                state: RuleState::Never,
            }),
            Ok(()),
        ),
        (
            own(Change::Rule {
                target: Target::Plan("openai".into()),
                task: MASON.into(),
                state: RuleState::Inherit,
            }),
            Err(Shut::NotAllowed),
        ),
        (
            own(Change::PanelSeats {
                task: "prefrontal.athena".into(),
                class: "audit".into(),
                wanted: 9,
            }),
            Err(Shut::NotAllowed),
        ),
    ] {
        assert_eq!(rig.draft.takes(&change), taken, "{change:?}");
    }
}

#[test]
fn a_locked_setting_takes_no_press() {
    let mut rig = Rig::on(sample(PAGE_WITHDRAWN));
    let press = rig.draft.press(&scale(Some(2000)), By::Keys);
    assert_eq!(press, Err(Shut::Locked));
    assert_eq!(rig.draft.start_drag(Slider::QualityScale), None);
    assert!(!rig.draft.holds_change());
    rig.quiet();
}

#[test]
fn the_way_to_use_several_sign_ins_follows_the_plans_without_their_own() {
    let change = |strategy| {
        own(Change::Strategy {
            plan: None,
            strategy,
        })
    };
    let ids = ["anthropic", "openai", "xai", "openai-platform"];
    let every = |member: &str, value: &Value| -> Vec<(String, Value)> {
        let member = format!("/strategy{member}");
        ids.iter()
            .map(|id| (at_plan(id, &member), value.clone()))
            .collect()
    };
    let page = |members: Vec<(String, Value)>| {
        let members: Vec<(&str, Value)> = members
            .iter()
            .map(|(pointer, value)| (pointer.as_str(), value.clone()))
            .collect();
        Rig::on(with(page_with(""), &members))
    };
    let takes = |rig: &Rig| rig.draft.takes(&change(Strategy::Ordered));
    let fewer = json!(["sticky", "hybrid"]);
    let own_way = json!({"from": "own"});
    let locked = json!("set_for_all_computers");
    // An option one of the plans it covers doesn't serve.
    let options = at_plan("xai", "/strategy/options");
    let rig = page(vec![(options.clone(), fewer.clone())]);
    assert_eq!(takes(&rig), Err(Shut::NotAllowed));
    assert_eq!(rig.draft.takes(&change(Strategy::Hybrid)), Ok(()));
    // A plan with a way of its own doesn't count, unless all have one.
    let rig = page(vec![
        (options.clone(), fewer.clone()),
        (at_plan("xai", "/strategy/source"), own_way.clone()),
    ]);
    assert_eq!(takes(&rig), Ok(()));
    let mut all_own = every("/source", &own_way);
    all_own.push((options, fewer));
    assert_eq!(takes(&page(all_own)), Err(Shut::NotAllowed));
    // Locked only when every plan it covers is.
    let rig = page(vec![(at_plan("xai", "/strategy/locked"), locked.clone())]);
    assert_eq!(takes(&rig), Ok(()));
    assert_eq!(takes(&page(every("/locked", &locked))), Err(Shut::Locked));
    // No plan has two sign-ins, so there is nothing to choose.
    let one = |id: &str| {
        let accounts = at_plan(id, "/accounts");
        let page = sample(PAGE);
        let first = page.pointer(&accounts).unwrap()[0].clone();
        (accounts, json!([first]))
    };
    let rig = page(vec![one("anthropic"), one("openai")]);
    assert_eq!(takes(&rig), Err(Shut::Gone));
}

#[test]
fn when_a_paid_key_is_used_is_one_control_that_checks_the_page() {
    use crate::wire::routing_page::PaidKey;

    let recorded: Value =
        serde_json::from_str(fixture!("route-settings-page-v1.2/page.json")).unwrap();
    let served = recorded["built-in"]["reply"]["result"].clone();
    let change = own(Change::PaidKeys {
        value: PaidKey::ByPrice,
    });
    assert_eq!(Control::of(&change), Control::PaidKeys);

    let mut rig = Rig::on(served.clone());
    assert_eq!(rig.draft.takes(&change), Ok(()));
    rig.press(&change);
    rig.asks(json!({
        "base": served["base"],
        "edits": [],
        "change": {"kind": "paid_keys", "value": "by_price"}
    }));
    assert_eq!(rig.draft.pending(&Control::PaidKeys), Some(&change));
    assert_eq!(rig.draft.takes(&change), Err(Shut::Waiting));

    // No setting on an older page, and no plan's switch where the card
    // wouldn't stand: the change isn't taken.
    assert_eq!(Rig::new().draft.takes(&change), Err(Shut::Gone));
    let no_switch = with(
        served.clone(),
        &[
            ("/plans/0/paid_automatic", Value::Null),
            ("/plans/1/paid_automatic", Value::Null),
        ],
    );
    assert_eq!(Rig::on(no_switch).draft.takes(&change), Err(Shut::Gone));

    let locked = with(
        served.clone(),
        &[("/paid_keys/locked", json!("set_for_all_computers"))],
    );
    assert_eq!(Rig::on(locked).draft.takes(&change), Err(Shut::Locked));
    let fewer = with(served, &[("/paid_keys/options", json!(["after_plans"]))]);
    assert_eq!(Rig::on(fewer).draft.takes(&change), Err(Shut::NotAllowed));
}

#[test]
fn a_part_of_a_task_takes_changes_under_its_own_id() {
    let child_id = "prefrontal.mason.review";
    let mut page = page_with("");
    let mason = at_task(MASON, "");
    let mut child = page.pointer(&mason).unwrap().clone();
    child["id"] = json!(child_id);
    page.pointer_mut(&mason).unwrap()["children"] = json!([child]);
    let cell = page.pointer(&at_cell(TERRA, MASON, "")).unwrap().clone();
    let cells = at_cell(TERRA, MASON, "");
    let cells = cells.rsplit_once('/').unwrap().0;
    page.pointer_mut(cells).unwrap()[child_id] = cell;
    let mut rig = Rig::on(page);
    let press = rule(TERRA, child_id, RuleState::Never);
    rig.press(&press);
    let speed = own(Change::Speed {
        task: child_id.into(),
        speed: Speed::Fast,
    });
    rig.press(&speed);
    rig.asks(change_on("", &press));
}

#[test]
fn a_suggestion_goes_back_as_it_came_and_writes_the_scale() {
    let mut rig = Rig::new();
    let page = rig.draft.page().unwrap().clone();
    let suggestion = page.notices[0].suggestion.as_ref().unwrap();
    let press = AskedChange::Suggested(suggestion.change.clone());
    assert_eq!(Control::of(&press), Control::QualityScale);
    rig.press(&press);
    rig.asks(json!({"base": base(), "edits": [],
        "change": {"kind": "quality_scale", "top_score": 2189}}));
    assert_eq!(rig.draft.pending(&Control::QualityScale), Some(&press));
    // One this app can't read goes back too, while a notice offers it.
    let later = json!({"kind": "later", "value": 1});
    let offered = with(
        page_with(""),
        &[("/notices/0/suggestion/change", later.clone())],
    );
    let mut rig = Rig::on(offered);
    let change = rig.draft.page().unwrap().notices[0]
        .suggestion
        .as_ref()
        .unwrap()
        .change
        .clone();
    let press = AskedChange::Suggested(change);
    rig.press(&press);
    assert_eq!(rig.draft.takes(&press), Err(Shut::Waiting));
    rig.asks(json!({"base": base(), "edits": [], "change": later}));
    assert_eq!(Rig::new().draft.takes(&press), Err(Shut::Gone));
}
