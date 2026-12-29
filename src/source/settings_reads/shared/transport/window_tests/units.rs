use alfonso_core::panes::spending::{Scope, Span, shared::Change};

use super::super::super::delivery::Saved;
use super::{races::notify, samples::DEFAULT_MONTH, service::Reply, *};

const CHANGED: &str = "Someone changed the shared budget.";

fn checked_pair_calls(w: &mut Window, after: usize) -> Vec<(usize, service::Request)> {
    let pairs = || {
        w.service
            .calls()
            .into_iter()
            .enumerate()
            .skip(after)
            .filter(|(_, req)| matches!(req.operation(), "config.schema" | "config.show"))
            .collect::<Vec<_>>()
    };
    until(&mut w.rt, "the held schema and both pair reads", |_| {
        pairs().len() == 3
    });
    pairs()
}

fn fresh_comparison(before_initial_reply: bool) {
    let mut w = Window::new(CheckOutcome::Approved);
    show_shared(&mut w.rt);
    w.capture_delivery_baseline(1);
    stage(&mut w.rt);
    text(&mut w.rt, "All paid usage · Daily limit: $12.00 → $20.00");
    let old_apply = if before_initial_reply {
        None
    } else {
        review(&mut w.rt);
        Some(ready(&mut w.rt, &w.service))
    };

    w.service.hold_pair(true);
    let before = w.service.calls().len();
    if before_initial_reply {
        review(&mut w.rt);
    } else {
        notify(&w, limits::MODULE);
    }
    let requests = checked_pair_calls(&mut w, before);
    assert!(frame(&w.rt.state, Frame::Checking));
    let mut fresh = w.samples.clone();
    fresh.day(3, 14, Some(15));
    w.service.replace_pair(&fresh);
    w.service.hold_pair(false);
    for (i, request) in requests {
        let body = match request.operation() {
            "config.schema" => fresh.schema.clone(),
            "config.show" if request.body["through"] == "fleet" => fresh.fleet.clone(),
            "config.show" => fresh.here.clone(),
            _ => unreachable!(),
        };
        w.service.reply(i, Reply::Body(body));
    }

    text(&mut w.rt, CHANGED);
    text(
        &mut w.rt,
        "Your draft is still here. Compare it with the latest limits before applying it.",
    );
    assert!(frame(&w.rt.state, Frame::Stale(CHANGED)));
    assert!(element(&w.rt, |e| e.label.as_deref() == Some("Apply")).is_none());
    assert_eq!(
        control(&mut w.rt, "budget-shared-back").label.as_deref(),
        Some("Back to editing")
    );
    let compare = control(&mut w.rt, "budget-shared-action-");
    assert_eq!(compare.label.as_deref(), Some("Compare changes"));
    w.no_confirmation();
    click(&mut w.rt, compare.rect);
    until(
        &mut w.rt,
        "the comparison against the newly read base",
        |rt| frame(&rt.state, Frame::Approvable),
    );
    let apply = ready(&mut w.rt, &w.service);
    assert_ne!(Some(&apply), old_apply.as_ref());
    comparison_text(&mut w.rt, &["$14.00", "$20.00"]);
    let own = owner(&w.rt.state).unwrap();
    let compared = view(&w.rt.state, own).unwrap().draft.limit().unwrap();
    assert_eq!(compared.amounts(Span::Day).shared, Some(1_400));
    assert_eq!(compared.change(), Change::Set(2_000));
    assert_eq!(
        w.service
            .calls()
            .into_iter()
            .rev()
            .find(|r| r.operation() == "config.plan")
            .unwrap()
            .body,
        json!({"op":"config.plan", "base_generations":{(limits::MODULE):3},
        "edits":[{"module_id":limits::MODULE, "path":DAY, "layer":"fleet", "set":20}]})
    );
    w.no_confirmation();
    Input::Assistive.press(&mut w.rt, &apply);
    w.await_publish("one publication after the new Apply press");
    w.check_prompt();
    w.samples
        .check_publish(&w.publishes()[0], &w.public, &w.fingerprint);
}

#[test]
fn shared_budget_units_open_review_goes_stale_and_compare_retains_the_edit() {
    fresh_comparison(false);
}

#[test]
fn shared_budget_units_initial_pair_can_prove_stale_and_compare_retains_the_edit() {
    fresh_comparison(true);
}

fn comparison_text(rt: &mut Runtime<App>, exact: &[&str]) {
    for words in exact {
        until(rt, words, |rt| dialog_words(rt, words));
    }
}

#[test]
fn shared_budget_units_first_current_pair_picks_equal_override_not_cached_inheritance() {
    use crate::panes::analytics::{budget_edit, budget_shared};

    let mut cached = Samples::new();
    cached.day(2, 12, None);
    let mut w = Window::with_cached_pair(CheckOutcome::Approved, cached.clone(), true);
    let window = w.rt.state.windows.first_id();
    let pane = budget_edit::pane_of(&w.rt.state, window).unwrap();
    let local = format!("budget-scope-{pane}-false");
    let shared = format!("budget-scope-{pane}-true");
    assert!(
        w.rt.state
            .data
            .settings
            .show_pairs
            .contains_key(&limits::key())
    );
    let data = &w.rt.state.data;
    let row = alfonso_core::panes::spending::shared::Row::read(
        &Scope::Overall,
        data.settings
            .schemas
            .get(limits::MODULE)
            .and_then(|schema| schema.as_ref().ok()),
        data.settings.show_pairs.get(&limits::key()),
    )
    .expect("the cached pair would pick All computers if it were current");
    assert_eq!(row.amounts(Span::Day).local_override, None);
    assert_eq!(row.amounts(Span::Month).local_override, None);
    assert!(super::super::super::current_pair(&w.rt.state.data, &limits::key()).is_none());
    assert!(
        rect_of(&w.rt, &shared).is_none(),
        "a cached pair already picked a scope"
    );

    let mut equal = cached.clone();
    equal.day(3, 12, Some(12));
    w.rt.update(|s, _| install_pair(s, w.epoch, &equal));
    control(&mut w.rt, &local);
    assert_eq!(
        budget_shared::result_override(&w.rt.state, &Scope::Overall, Span::Day),
        Some(1_200)
    );
    assert!(!budget_shared::selected(&w.rt.state, window, pane));
    control(&mut w.rt, "budget-restore-");

    button(&mut w.rt, &shared);
    assert!(budget_shared::selected(&w.rt.state, window, pane));
    equal.day(4, 13, Some(13));
    w.rt.update(|s, _| install_pair(s, w.epoch, &equal));
    text(
        &mut w.rt,
        "This computer uses its own daily limit of $13.00.",
    );
    assert!(
        budget_shared::selected(&w.rt.state, window, pane),
        "refresh replaced an explicit scope choice"
    );
    w.no_confirmation();
}

#[test]
fn shared_budget_units_first_set_uses_not_set_only_for_proven_absence() {
    let mut samples = Samples::new();
    samples.absent_day();
    let mut w = Window::with_reply(CheckOutcome::Approved, samples);
    pick_shared(&mut w.rt);
    stage(&mut w.rt);
    text(&mut w.rt, "1 unsaved change · All computers");
    text(&mut w.rt, "All paid usage · Daily limit: Not set → $20.00");
    review(&mut w.rt);
    ready(&mut w.rt, &w.service);
    comparison_text(
        &mut w.rt,
        &[
            "Review 1 change",
            "Daily limit",
            "All computers · All paid usage",
            "Current",
            "Not set",
            "New",
            "$20.00",
            "Verify it\u{2019}s you to save the shared limit.",
            "Computers that are offline can apply it when they reconnect.",
        ],
    );
    assert!(
        element(&w.rt, |e| e
            .text
            .as_deref()
            .is_some_and(|t| t.starts_with("This computer keeps its own")))
        .is_none()
    );
    w.no_confirmation();
}

#[test]
fn shared_budget_units_unreadable_pair_does_not_claim_not_set_or_offer_apply() {
    let mut w = Window::new(CheckOutcome::Approved);
    show_shared(&mut w.rt);
    stage(&mut w.rt);
    w.service.hold_pair(true);
    let before = w.service.calls().len();
    review(&mut w.rt);
    for (i, request) in checked_pair_calls(&mut w, before) {
        w.service.reply(
            i,
            if request.body["through"] == "fleet" {
                Reply::Lost
            } else {
                Reply::Sample
            },
        );
    }
    text(
        &mut w.rt,
        "Alfonso couldn’t check the current shared budget.",
    );
    assert!(
        dialog_elements(&w.rt)
            .iter()
            .all(|e| !e.text.as_deref().is_some_and(|t| t.contains("Not set")))
    );
    assert!(element(&w.rt, |e| e.label.as_deref() == Some("Apply")).is_none());
    w.no_confirmation();
}

/// A service that keeps no limits for all computers refuses the plan. That
/// isn't put right by another review, so none is offered; any other refusal
/// may be over the next time.
#[test]
fn a_limit_the_service_never_keeps_for_all_computers_offers_no_second_review() {
    for (code, says, again) in [
        (
            "unknown_module",
            "This limit can’t be saved for all computers yet.",
            false,
        ),
        ("store_busy", "Alfonso couldn’t prepare this change.", true),
    ] {
        let mut samples = Samples::new();
        samples.refuse_plan = Some((code, "the module has no admitted settings schema"));
        let mut w = Window::with_reply(CheckOutcome::Approved, samples);
        show_shared(&mut w.rt);
        stage(&mut w.rt);
        review(&mut w.rt);
        text(&mut w.rt, says);
        assert_eq!(
            dialog_elements(&w.rt)
                .iter()
                .any(|e| e.label.as_deref() == Some("Review again")),
            again,
            "{code}"
        );
        assert!(element(&w.rt, |e| e.label.as_deref() == Some("Apply")).is_none());
        w.no_confirmation();
    }
}

#[test]
fn shared_budget_units_default_alfonso_monthly_removal_has_exact_copy_and_handoff() {
    let mut samples = Samples::new();
    for show in [&mut samples.here, &mut samples.fleet] {
        show["effective"]["spend_limits"]["alfonso_default"] = json!({"month_usd":30});
        show["sources"][DEFAULT_MONTH] = json!("fleet");
        show["layers"][1]["document"]["spend_limits"]["alfonso_default"] = json!({"month_usd":30});
    }
    samples.here["effective"]["spend_limits"]["alfonso_default"]["month_usd"] = json!(35);
    samples.here["sources"][DEFAULT_MONTH] = json!("user");
    samples.here["layers"][2]["document"]["spend_limits"]["alfonso_default"] =
        json!({"month_usd":35});
    samples.operation(DEFAULT_MONTH, br#"{"clear":true}"#);
    let mut w = Window::with_reply(CheckOutcome::Approved, samples);
    show_shared(&mut w.rt);
    set_amount(&mut w.rt, "EveryAlfonso", "Monthly limit in dollars", "");
    text(
        &mut w.rt,
        "Each Fonso by default · Monthly limit: $30.00 → Remove shared limit",
    );
    review(&mut w.rt);
    let apply = approvable(&mut w.rt, &w.service, Change::Remove);
    comparison_text(
        &mut w.rt,
        &[
            "Review 1 change",
            "Monthly limit",
            "All computers · Each Fonso by default",
            "Remove shared limit",
            "Verify it\u{2019}s you to remove the shared limit.",
            "Computers that are offline can apply this change when they reconnect.",
            "This computer keeps its own monthly limit of $35.00.",
        ],
    );
    let own = owner(&w.rt.state).unwrap();
    let comparison = view(&w.rt.state, own).unwrap().draft.limit().unwrap();
    assert_eq!(comparison.scope(), &Scope::EveryAlfonso);
    assert_eq!(comparison.span(), Span::Month);
    assert_eq!(comparison.amounts(Span::Month).shared, Some(3_000));
    let plans: Vec<_> = w
        .service
        .calls()
        .into_iter()
        .filter(|r| r.operation() == "config.plan")
        .map(|r| r.body)
        .collect();
    assert_eq!(
        plans,
        [
            json!({"op":"config.plan", "base_generations":{(limits::MODULE):2},
        "edits":[{"module_id":limits::MODULE, "path":DEFAULT_MONTH, "layer":"fleet", "remove":true}]})
        ]
    );
    w.no_confirmation();
    Input::Assistive.press(&mut w.rt, &apply);
    w.await_publish("the monthly removal handoff");
    assert_eq!(
        *w.prompts.lock().unwrap(),
        [AppConfirmAction::ApproveGrant {
            targets: AppConfirmTargets::EveryComputer,
            summary: "Remove the shared monthly limit for each Fonso by default".into(),
        }]
    );
    w.samples
        .check_publish(&w.publishes()[0], &w.public, &w.fingerprint);
    w.service.answer_publish();
    text(&mut w.rt, "Shared limit removed");
    text(&mut w.rt, "Monthly limit · Each Fonso by default");
    let pin = published(&w.rt.state, own).unwrap();
    assert_eq!(
        (pin.unit, pin.value, pin.key),
        (
            super::super::super::delivery::Unit::DefaultMonth,
            Saved::Limit(Change::Remove),
            w.samples.key.clone()
        )
    );
    assert!(!dialog_words(&w.rt, "Not set"));
    assert!(!dialog_words(&w.rt, "No limit"));
    assert!(
        dialog_elements(&w.rt)
            .iter()
            .all(|e| !e.text.as_deref().is_some_and(|t| t.starts_with('$')))
    );
    assert_eq!(w.publishes().len(), 1);
}

#[test]
fn shared_budget_units_uncertain_removal_keeps_removal_terms_instead_of_guessing_a_default() {
    let mut samples = Samples::new();
    samples.operation(DAY, br#"{"clear":true}"#);
    let mut w = Window::with_reply(CheckOutcome::Approved, samples);
    show_shared(&mut w.rt);
    set_day(&mut w.rt, "");
    text(
        &mut w.rt,
        "All paid usage · Daily limit: $12.00 → Remove shared limit",
    );
    review(&mut w.rt);
    let apply = approvable(&mut w.rt, &w.service, Change::Remove);
    text(
        &mut w.rt,
        "This computer keeps its own daily limit of $15.00.",
    );
    Input::Assistive.press(&mut w.rt, &apply);
    w.await_publish("the removal handoff");
    let i = w
        .service
        .calls()
        .iter()
        .position(|r| r.operation() == "fleet.setting_publish")
        .unwrap();
    w.service.reply(i, Reply::Lost);
    text(
        &mut w.rt,
        "The shared daily limit may already have been removed. Try again sends the same change. It won’t replace a newer budget.",
    );
    assert_eq!(w.publishes().len(), 1);
}

#[test]
fn shared_budget_units_zero_is_a_set_in_the_comparison_plan_and_publication() {
    let mut samples = Samples::new();
    samples.operation(DAY, br#"{"set":0}"#);
    let mut w = Window::with_reply(CheckOutcome::Approved, samples);
    show_shared(&mut w.rt);
    set_day(&mut w.rt, "0");
    text(&mut w.rt, "All paid usage · Daily limit: $12.00 → $0.00");
    review(&mut w.rt);
    let apply = approvable(&mut w.rt, &w.service, Change::Set(0));
    let plan = w
        .service
        .calls()
        .into_iter()
        .find(|r| r.operation() == "config.plan")
        .unwrap();
    assert_eq!(
        plan.body["edits"],
        json!([{"module_id":limits::MODULE, "path":DAY, "layer":"fleet", "set":0}])
    );
    w.no_confirmation();
    Input::Assistive.press(&mut w.rt, &apply);
    w.await_publish("the zero-set handoff");
    assert_eq!(
        *w.prompts.lock().unwrap(),
        [AppConfirmAction::ApproveGrant {
            targets: AppConfirmTargets::EveryComputer,
            summary: "Set the shared daily limit for all paid usage to $0.00".into(),
        }]
    );
    w.samples
        .check_publish(&w.publishes()[0], &w.public, &w.fingerprint);
    w.service.answer_publish();
    let own = owner(&w.rt.state).unwrap();
    until(&mut w.rt, "a published zero", |rt| {
        published(&rt.state, own).is_some()
    });
    assert_eq!(
        published(&w.rt.state, own).unwrap().value,
        Saved::Limit(Change::Set(0))
    );
}
