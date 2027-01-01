//! Check a task in a window, over the schema Routing serves now and the
//! `route-settings-v1.3` recordings played through the app's own decoders.
//! The provider is stood in for: each read the page makes is kept, counted
//! and answered by the test, so these tests say exactly when the page
//! reads, and which answers it takes.

use alfonso_core::gate::Gate;
use alfonso_core::panes::settings::depth::Depth;
use alfonso_core::panes::settings::navigation::Anchor;
use alfonso_core::panes::settings::preview as rules;
use alfonso_core::wire::health::ModuleNames;
use alfonso_core::wire::settings::{Level, Schema};

use super::edits::wait_for;
use super::nested::{click_on, eventually, page, shows};
use super::*;
use crate::shown::Shown;
use crate::source::settings_check::{self as reads, Call};

const MODULE: &str = sample::READER;
const B: &str = "b";

fn schema_of(raw: Value) -> Schema {
    decode_schema(
        json!({"module_id": MODULE, "schema_digest": "routing", "schema": raw})
            .to_string()
            .as_bytes(),
    )
    .unwrap()
}

fn served_raw() -> Value {
    serde_json::from_str(include_str!(
        "../../../fixtures/route-settings-schema-v1.2/served.json"
    ))
    .unwrap()
}

/// The schema Routing serves now, with each model's blocked tasks moved to
/// Expert, so a rule there is hidden at Advanced.
fn expert_rules() -> Schema {
    let mut raw = served_raw();
    for entry in raw["properties"]["models"]["patternProperties"]
        .as_object_mut()
        .unwrap()
        .values_mut()
    {
        entry["properties"]["not_for"]["x-ck-level"] = json!("expert");
    }
    schema_of(raw)
}

/// A catalog in which the sample module is the running routing provider.
fn provider() -> ModuleNames {
    let list = serde_json::from_value(json!({"generation": 1, "modules": [{
        "module_id": MODULE, "display_name": "AI Model Routing", "ready": true, "roles": [],
        "control_ops": [], "nonce_verified": true,
        "capabilities": {"provides": ["routing/v1"], "requires": [], "must_never_reach": []}
    }]}))
    .unwrap();
    ModuleNames::from_catalog(&list)
}

/// The Routing page at Everywhere over `schema`, at `depth`, with Check a
/// task's reads kept for the test to answer.
fn routing_page(schema: Schema, depth: Depth) -> Runtime<App> {
    let mut rt = window();
    let install = move |s: &mut App| {
        sample::install(s, sample::with_user(schema.clone(), json!({})));
    };
    rt.update(|s, _| {
        linked(s);
        sample::setup(s, Page::Module(MODULE.into()));
        s.data.apply_module_names(provider());
        install(s);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.settings.depth = Some(depth);
        s.data.settings_check.calls = Some(Vec::new());
    });
    settle(&mut rt, 4);
    rt.update(|s, _| install(s));
    settle(&mut rt, 4);
    rt
}

fn served_page() -> Runtime<App> {
    routing_page(schema_of(served_raw()), Depth::Advanced)
}

/// Every read Check a task made, in order.
fn reads(rt: &Runtime<App>) -> Vec<Call> {
    rt.state.data.settings_check.calls.clone().unwrap()
}

fn last(rt: &Runtime<App>) -> Call {
    reads(rt).last().cloned().expect("a read")
}

/// Answers `call` as the provider would, with `bytes`, or with a failure.
fn answer(rt: &mut Runtime<App>, call: &Call, bytes: Result<Vec<u8>, &'static str>) {
    let call = call.clone();
    rt.update(move |s, _| reads::answer(&mut s.data, &call, bytes.as_deref().map_err(|e| *e)));
    settle(rt, 3);
}

/// Answers the latest read.
fn answer_last(rt: &mut Runtime<App>, bytes: Result<Vec<u8>, &'static str>) {
    let call = last(rt);
    answer(rt, &call, bytes);
}

/// The reply of a recorded pair.
fn recorded(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/route-settings-v1.3")
        .join(name);
    let pair: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    serde_json::to_vec(&pair["reply"]).unwrap()
}

/// A task list Routing could return.
fn listing(ids: &[&str]) -> Vec<u8> {
    let consumers: Vec<Value> = ids.iter().map(|id| json!({"id": id})).collect();
    serde_json::to_vec(&json!({"result": {"consumers": consumers}})).unwrap()
}

fn named_tasks() -> Vec<u8> {
    listing(&[
        "fixture-alpha.task",
        "prefrontal.mason",
        "prefrontal.sidekick",
    ])
}

/// Delegated work at reasoning 70 picks the subscription model, and a
/// saved provider rule excludes `excluded` metered models.
fn ruled(excluded: usize) -> Vec<u8> {
    let excluded: Vec<Value> = (0..excluded)
        .map(|i| {
            json!({"route": format!("fixture-metered/m{i}"), "reason": "a saved rule's prose",
            "setting": "/providers/fixture-metered/pin_only"})
        })
        .collect();
    serde_json::to_vec(&json!({"result": {"consumer": "prefrontal.mason", "results": [{
        "iq": 70,
        "pick": {"route": "fixture-subscription/standard", "billing": "subscription", "cost_usd": null},
        "adequate": [{"route": "fixture-subscription/standard", "billing": "subscription"}],
        "excluded": excluded
    }]}}))
    .unwrap()
}

fn query_of(call: &Call) -> Value {
    match call {
        Call::Check { query, .. } => serde_json::to_value(query).unwrap(),
        Call::Tasks { .. } => panic!("a list read, not a check"),
    }
}

fn own(rt: &Runtime<App>) -> &check::Check {
    &rt.state.windows.first().panes.settings.check
}

fn open_check(rt: &mut Runtime<App>) {
    let pane = pane_id(&rt.state);
    click_on(rt, &check::link_key(pane));
    assert_eq!(page(rt), Page::Check(MODULE.into()));
}

fn back(rt: &mut Runtime<App>) {
    rt.update(|s, tx| s.go(false, tx));
    settle(rt, 4);
}

/// Picks `level` in the menu whose button is keyed `key`, by typing it into
/// the menu's search field.
fn pick_level(rt: &mut Runtime<App>, key: &str, level: u8) {
    click_on(rt, key);
    assert!(eventually(rt, |rt| focused(rt, crate::ui::picker::FIELD)));
    for digit in level.to_string().chars() {
        push(rt, Key::Text(digit.to_string()));
    }
    push(rt, Key::Enter);
}

/// The link shows beside the Accounts heading at every depth, and opening
/// Settings reads nothing for it. Opening the page reads the list once,
/// then checks the window's task once; redrawing reads nothing more. The
/// result names the pick, its account line, the other model and the
/// estimate's note, from the recorded decision.
#[test]
fn check_a_task_opens_from_the_routing_page_and_reads_only_when_opened() {
    let mut rt = served_page();
    let pane = pane_id(&rt.state);
    for depth in [Depth::Simple, Depth::Advanced, Depth::Expert] {
        rt.update(move |s, tx| pick_depth(s, pane, depth, tx));
        settle(&mut rt, 3);
        assert!(
            eventually(&mut rt, |rt| rect_of(rt, &check::link_key(pane)).is_some()),
            "{depth:?}"
        );
    }
    assert!(
        reads(&rt).is_empty(),
        "Settings opening reads nothing for it"
    );
    open_check(&mut rt);
    assert!(shows(&rt, rules::TITLE) && shows(&rt, rules::CHECKING));
    assert!(matches!(reads(&rt)[..], [Call::Tasks { .. }]));
    settle(&mut rt, 10);
    assert_eq!(reads(&rt).len(), 1, "a redraw reads nothing");
    answer_last(&mut rt, Ok(named_tasks()));
    assert_eq!(reads(&rt).len(), 2);
    assert_eq!(
        query_of(&last(&rt)),
        json!({"consumer": "prefrontal.mason", "iqs": [70], "eq": 0}),
        "the judgment shown is sent, even zero"
    );
    answer_last(&mut rt, Ok(recorded("what-if-mason-70.json")));
    wait_for(&mut rt, |rt| shows(rt, rules::MODEL_CHOICE));
    for words in [
        "fixture-metered/strong",
        "Pay per use",
        rules::ACCOUNT_TITLE,
        rules::ACCOUNT,
        rules::NOT_PREDICTED,
        rules::OTHER_MODELS,
        "Below the task\u{2019}s requirements.",
        rules::PRICING,
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    settle(&mut rt, 10);
    assert_eq!(reads(&rt).len(), 2, "one list and one check for one visit");
}

/// A recorded list without Delegated work leaves the window's task as it
/// is, says to choose one and checks nothing; an empty list says none is
/// available. Coming back to the page reads the list again.
#[test]
fn a_task_the_list_lacks_is_never_replaced_and_an_empty_list_says_so() {
    let mut rt = served_page();
    let pane = pane_id(&rt.state);
    open_check(&mut rt);
    answer_last(&mut rt, Ok(recorded("role-describe-consumers.json")));
    wait_for(&mut rt, |rt| shows(rt, rules::CHOOSE_TASK));
    assert_eq!(own(&rt).selection().task, "prefrontal.mason");
    assert_eq!(
        nested::label_of(&rt, &check::task_key(pane)).as_deref(),
        Some(rules::TASK)
    );
    click_on(&mut rt, &check::check_key(pane));
    assert_eq!(reads(&rt).len(), 1, "Check again has nothing to check");

    back(&mut rt);
    assert_eq!(page(&rt), Page::Module(MODULE.into()));
    open_check(&mut rt);
    assert_eq!(reads(&rt).len(), 2, "a new visit reads the list again");
    answer_last(&mut rt, Ok(listing(&[])));
    wait_for(&mut rt, |rt| shows(rt, rules::NO_TASKS));
    assert_eq!(reads(&rt).len(), 2);
}

/// A list or a check that fails says which, never that no model meets the
/// requirements, and Try again reads exactly once more.
pub(super) fn observe_routing_list_retry() -> crate::test_support::waiting::Observation {
    let mut rt = served_page();
    let pane = pane_id(&rt.state);
    open_check(&mut rt);
    answer_last(&mut rt, Err("no route to the provider"));
    wait_for(&mut rt, |rt| shows(rt, rules::LIST_FAILED));
    let key = check::retry_key(pane);
    rt.update(|_, tx| crate::ui::focus(tx, key.clone()));
    settle(&mut rt, 2);
    let seen = crate::test_support::waiting::observe(
        &mut rt,
        &key,
        |rt| reads(rt).len() == 2,
        |rt| {
            let call = last(rt);
            rt.update(|s, _| reads::answer(&mut s.data, &call, Err("no route to the provider")));
        },
        |rt| {
            shows(rt, rules::LIST_FAILED)
                && rt
                    .elements()
                    .iter()
                    .any(|e| !e.exiting && !e.disabled && e.key.as_deref() == Some(&key))
        },
    );
    assert_eq!(reads(&rt).len(), 2);
    seen
}

pub(super) fn observe_routing_model_check(
    retry: bool,
) -> crate::test_support::waiting::Observation {
    let mut rt = served_page();
    let pane = pane_id(&rt.state);
    open_check(&mut rt);
    answer_last(&mut rt, Ok(named_tasks()));
    let key = if retry {
        answer_last(&mut rt, Err("the provider stopped"));
        wait_for(&mut rt, |rt| shows(rt, rules::CHECK_FAILED));
        check::retry_key(pane)
    } else {
        answer_last(&mut rt, Ok(recorded("what-if-mason-70.json")));
        wait_for(&mut rt, |rt| shows(rt, rules::MODEL_CHOICE));
        check::check_key(pane)
    };
    rt.update(|_, tx| crate::ui::focus(tx, key.clone()));
    settle(&mut rt, 3);
    let seen = crate::test_support::waiting::observe(
        &mut rt,
        &key,
        |rt| reads(rt).len() == 3 && matches!(last(rt), Call::Check { .. }),
        |rt| {
            let call = last(rt);
            let reply = ruled(2);
            rt.update(|s, _| reads::answer(&mut s.data, &call, Ok(&reply)));
        },
        |rt| shows(rt, "fixture-subscription/standard"),
    );
    assert_eq!(reads(&rt).len(), 3);
    seen
}

#[test]
fn a_failed_read_offers_try_again_and_is_not_a_refusal() {
    let mut rt = served_page();
    let pane = pane_id(&rt.state);
    open_check(&mut rt);
    answer_last(&mut rt, Err("no route to the provider"));
    wait_for(&mut rt, |rt| shows(rt, rules::LIST_FAILED));
    assert!(!shows(&rt, rules::NO_PICK));
    click_on(&mut rt, &check::retry_key(pane));
    assert!(matches!(last(&rt), Call::Tasks { .. }));
    assert_eq!(reads(&rt).len(), 2);
    answer_last(&mut rt, Ok(named_tasks()));
    answer_last(&mut rt, Err("the provider stopped"));
    wait_for(&mut rt, |rt| shows(rt, rules::CHECK_FAILED));
    assert!(!shows(&rt, rules::NO_PICK));
    click_on(&mut rt, &check::retry_key(pane));
    assert_eq!(reads(&rt).len(), 4);
    assert_eq!(
        query_of(&last(&rt)),
        json!({"consumer": "prefrontal.mason", "iqs": [70], "eq": 0})
    );
}

/// No model meets reasoning 100: the page says so and keeps both
/// exclusions, each offering View rule for its escaped model key. View
/// rule opens the Expert rule at Everywhere on the models' page, revealed
/// at Advanced, reading nothing. Back returns to the page with the same
/// choice, reads the list and checks again, and brings the row back into
/// sight.
#[test]
fn view_rule_opens_the_expert_rule_and_back_checks_the_same_choice_again() {
    let mut rt = routing_page(expert_rules(), Depth::Advanced);
    let pane = pane_id(&rt.state);
    open_check(&mut rt);
    answer_last(&mut rt, Ok(named_tasks()));
    answer_last(&mut rt, Ok(recorded("what-if-mason-70.json")));
    wait_for(&mut rt, |rt| shows(rt, rules::MODEL_CHOICE));
    let [reasoning, _] = check::level_keys(pane);
    pick_level(&mut rt, &reasoning, 100);
    assert_eq!(own(&rt).selection().reasoning, 100);
    wait_for(&mut rt, |rt| shows(rt, rules::CHANGED));
    assert_eq!(reads(&rt).len(), 2, "a new choice reads nothing");
    click_on(&mut rt, &check::check_key(pane));
    assert_eq!(
        query_of(&last(&rt)),
        json!({"consumer": "prefrontal.mason", "iqs": [100], "eq": 0})
    );
    answer_last(&mut rt, Ok(recorded("what-if-no-pick.json")));
    wait_for(&mut rt, |rt| shows(rt, rules::NO_PICK));
    assert!(shows(&rt, "Excluded by the saved rules."));
    for row in [0, 1] {
        assert!(rect_of(&rt, &check::rule_key(pane, row)).is_some());
    }

    click_on(&mut rt, &check::rule_key(pane, 0));
    // The list has a page of its own, which View rule opens with the rule
    // revealed whatever the depth switch shows.
    let rule = "/models/fixture-subscription~1standard/not_for";
    assert_eq!(page(&rt), Page::Values(MODULE.into(), rule.into()));
    let views = &rt.state.windows.first().panes.settings;
    assert_eq!(views.level, Level::User);
    assert_eq!(
        views.reveal,
        Some(Anchor {
            module: MODULE.into(),
            path: rule.into()
        })
    );
    assert_eq!(reads(&rt).len(), 3, "View rule reads nothing");

    back(&mut rt);
    assert_eq!(page(&rt), Page::Check(MODULE.into()));
    assert_eq!(own(&rt).selection().reasoning, 100);
    assert!(matches!(last(&rt), Call::Tasks { .. }), "a fresh visit");
    answer_last(&mut rt, Ok(named_tasks()));
    assert_eq!(
        query_of(&last(&rt)),
        json!({"consumer": "prefrontal.mason", "iqs": [100], "eq": 0})
    );
    answer_last(&mut rt, Ok(recorded("what-if-no-pick.json")));
    wait_for(&mut rt, |rt| {
        rect_of(rt, &check::rule_key(pane, 0)).is_some()
    });
    assert_eq!(reads(&rt).len(), 5);
}

/// Routing names the provider's pin-only rule for fixture-metered/strong.
/// View rule must bring that control into view, not just its tall parent.
#[test]
fn the_returned_provider_rule_wins_over_the_models_other_exclusion() {
    let mut rt = served_page();
    let pane = pane_id(&rt.state);
    let path = "/providers/fixture-metered/pin_only";
    rt.update(|s, _| {
        sample::install(s, sample::with_user(schema_of(served_raw()), json!({
            "providers": { "fixture-metered": {"pin_only":true}, "fixture-subscription": {"pin_only":false} }
        })));
    });
    settle(&mut rt, 3);
    open_check(&mut rt);
    answer_last(&mut rt, Ok(named_tasks()));
    let [reasoning, _] = check::level_keys(pane);
    pick_level(&mut rt, &reasoning, 50);
    click_on(&mut rt, &check::check_key(pane));
    assert_eq!(
        query_of(&last(&rt)),
        json!({"consumer":"prefrontal.mason", "iqs":[50], "eq":0})
    );
    answer_last(
        &mut rt,
        Ok(recorded("what-if-setting-overrides-decommissioned.json")),
    );
    let link = check::rule_key(pane, 0);
    wait_for(&mut rt, |rt| rect_of(rt, &link).is_some());
    let requests = reads(&rt).len();
    click_on(&mut rt, &link);
    let key = fields::control_key(pane, path);
    wait_for(&mut rt, |rt| {
        rt.elements().iter().any(|e| {
            !e.exiting
                && e.visible[3] >= e.rect[3]
                && e.rect[3] > 0.
                && e.key.as_deref() == Some(key.as_str())
        })
    });
    let own = &rt.state.windows.first().panes.settings;
    assert_eq!(
        own.reveal.as_ref().map(|anchor| anchor.path.as_str()),
        Some(path)
    );
    assert_eq!(own.level, Level::User);
    assert_eq!(reads(&rt).len(), requests);
    assert!(
        rt.state
            .data
            .settings
            .draft_plan_inputs(&DraftKey::new(MODULE, Level::User))
            .is_none()
    );
}

/// A check whose choice was changed and changed back, then checked again
/// with identical inputs, takes only the newer answer; and a View rule
/// press left over from an earlier result, or from before the provider was
/// lost, opens nothing.
#[test]
fn a_late_answer_or_a_stale_view_rule_press_never_replaces_the_newer_result() {
    let mut rt = served_page();
    let pane = pane_id(&rt.state);
    open_check(&mut rt);
    answer_last(&mut rt, Ok(named_tasks()));
    let first = last(&rt);
    let [_, judgment] = check::level_keys(pane);
    pick_level(&mut rt, &judgment, 40);
    wait_for(&mut rt, |rt| shows(rt, rules::CHANGED));
    pick_level(&mut rt, &judgment, 0);
    assert_eq!(own(&rt).selection().judgment, 0);
    click_on(&mut rt, &check::check_key(pane));
    let second = last(&rt);
    assert_eq!(query_of(&first), query_of(&second), "identical inputs");
    assert_ne!(first, second);
    answer(&mut rt, &first, Ok(ruled(1)));
    // The page keeps what it said before this check until its own answer.
    assert_eq!(
        own(&rt).showing(),
        rules::CHANGED,
        "the older answer is dropped"
    );
    answer(&mut rt, &second, Ok(ruled(1)));
    wait_for(&mut rt, |rt| shows(rt, rules::MODEL_CHOICE));
    let window = rt.state.windows.first_id();
    let held = check::hold_rule(&rt.state, window, 0).expect("View rule drawn");

    click_on(&mut rt, &check::check_key(pane));
    answer_last(&mut rt, Ok(ruled(1)));
    wait_for(&mut rt, |rt| shows(rt, rules::MODEL_CHOICE));
    rt.update(|s, tx| check::press_held(s, pane, &held, tx));
    settle(&mut rt, 3);
    assert_eq!(
        page(&rt),
        Page::Check(MODULE.into()),
        "an earlier result's press"
    );

    let held = check::hold_rule(&rt.state, window, 0).expect("View rule drawn");
    rt.update(|s, _| Shown::apply(&mut s.data.module_names, ModuleNames::forget_providers));
    rt.update(|s, tx| check::press_held(s, pane, &held, tx));
    settle(&mut rt, 3);
    assert_eq!(
        page(&rt),
        Page::Check(MODULE.into()),
        "no provider confirmed"
    );
    assert!(rect_of(&rt, &check::rule_key(pane, 0)).is_none());
}

/// A provider restart while the list is out refuses its answer, even after
/// the same module is back; Try again waits for the provider. A result
/// stays across an unrelated catalog change, a check out does not, and a
/// published list without the provider or another connection drops the
/// result.
#[test]
fn a_provider_restart_refuses_the_answer_out_and_try_again_waits_for_the_provider() {
    let mut rt = served_page();
    let pane = pane_id(&rt.state);
    open_check(&mut rt);
    let out = last(&rt);
    rt.update(|s, _| Shown::apply(&mut s.data.module_names, ModuleNames::forget_providers));
    settle(&mut rt, 3);
    wait_for(&mut rt, |rt| shows(rt, rules::LIST_FAILED));
    click_on(&mut rt, &check::retry_key(pane));
    assert_eq!(reads(&rt).len(), 1, "Try again waits for the provider");
    let published = |s: &mut App, names: ModuleNames| {
        s.data.apply_module_names(names);
        Shown::quiet(&mut s.data.settings_check).catalog_published();
    };
    rt.update(move |s, _| published(s, provider()));
    settle(&mut rt, 3);
    answer(&mut rt, &out, Ok(named_tasks()));
    assert_eq!(
        own(&rt).showing(),
        rules::LIST_FAILED,
        "the answer from before"
    );
    click_on(&mut rt, &check::retry_key(pane));
    assert_eq!(reads(&rt).len(), 2);
    answer_last(&mut rt, Ok(named_tasks()));
    let check = last(&rt);

    // A catalog change while the check is out: the same provider comes
    // back, but the answer out is refused and the list stays.
    rt.update(move |s, _| {
        Shown::apply(&mut s.data.module_names, ModuleNames::forget_providers);
        published(s, provider());
    });
    settle(&mut rt, 3);
    answer(&mut rt, &check, Ok(recorded("what-if-mason-70.json")));
    assert_eq!(own(&rt).showing(), rules::CHECK_FAILED);
    click_on(&mut rt, &check::retry_key(pane));
    answer_last(&mut rt, Ok(recorded("what-if-mason-70.json")));
    assert_eq!(own(&rt).showing(), rules::MODEL_CHOICE);

    rt.update(move |s, _| {
        Shown::apply(&mut s.data.module_names, ModuleNames::forget_providers);
        published(s, provider());
    });
    settle(&mut rt, 3);
    assert_eq!(
        own(&rt).showing(),
        rules::MODEL_CHOICE,
        "an unrelated change"
    );

    rt.update(|s, _| Shown::apply(&mut s.data.module_names, ModuleNames::forget_providers));
    settle(&mut rt, 3);
    assert_eq!(
        own(&rt).showing(),
        rules::MODEL_CHOICE,
        "not confirmed lost yet"
    );
    rt.update(|s, _| Shown::quiet(&mut s.data.settings_check).catalog_published());
    settle(&mut rt, 3);
    assert_eq!(own(&rt).showing(), rules::LIST_FAILED, "a list without it");

    rt.update(move |s, _| published(s, provider()));
    settle(&mut rt, 3);
    click_on(&mut rt, &check::retry_key(pane));
    answer_last(&mut rt, Ok(named_tasks()));
    answer_last(&mut rt, Ok(recorded("what-if-mason-70.json")));
    assert_eq!(own(&rt).showing(), rules::MODEL_CHOICE);
    rt.update(|s, _| s.data.sign_ins_transport_epoch = Some(9));
    settle(&mut rt, 3);
    assert_eq!(own(&rt).showing(), rules::LIST_FAILED, "another connection");
}

/// Each window keeps its own visit and answers: one window's list and
/// result never reach the other.
#[test]
fn two_windows_keep_their_own_visits() {
    let mut rt = served_page();
    open_check(&mut rt);
    rt.update(|s, _| s.open_test_window(B));
    rt.set_window_key(Some(B));
    rt.update(|s, tx| {
        let pane = settings_pane(s, Some(B)).expect("B shows Settings");
        go(s, pane, Page::Check(MODULE.into()), tx);
    });
    rt.set_window_key(None);
    settle(&mut rt, 3);
    let calls = reads(&rt);
    assert_eq!(calls.len(), 2, "one list per window");
    let b = rt.state.windows.id(Some(B)).unwrap();
    let mine = |call: &Call, window| matches!(call, Call::Tasks { window: w, .. } if *w == window);
    let (theirs, ours): (Vec<_>, Vec<_>) = calls.into_iter().partition(|call| mine(call, b));
    answer(&mut rt, &theirs[0], Ok(named_tasks()));
    let theirs = last(&rt);
    answer(&mut rt, &ours[0], Ok(listing(&[])));
    answer(&mut rt, &theirs, Ok(recorded("what-if-mason-70.json")));
    assert_eq!(own(&rt).showing(), rules::NO_TASKS);
    assert_eq!(
        views(&rt.state, Some(B)).check.showing(),
        rules::MODEL_CHOICE
    );
    assert_eq!(reads(&rt).len(), 3);
}

/// A window a script drives reads nothing for the page, and offers no Try
/// again.
#[test]
fn a_window_that_only_looks_reads_nothing() {
    let mut rt = served_page();
    let pane = pane_id(&rt.state);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    rt.update(|s, tx| go(s, pane, Page::Check(MODULE.into()), tx));
    settle(&mut rt, 4);
    wait_for(&mut rt, |rt| shows(rt, rules::LIST_FAILED));
    click_on(&mut rt, &check::retry_key(pane));
    assert!(reads(&rt).is_empty());
}

/// A result with fifteen hundred excluded models builds only the rows near
/// sight.
#[test]
fn a_long_result_builds_only_the_rows_in_sight() {
    let mut rt = served_page();
    open_check(&mut rt);
    answer_last(&mut rt, Ok(named_tasks()));
    answer_last(&mut rt, Ok(ruled(1500)));
    wait_for(&mut rt, |rt| shows(rt, rules::OTHER_MODELS));
    let mounted = rt
        .elements()
        .iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|key| key.starts_with("settings-check-other-"))
        })
        .count();
    assert!(mounted > 0 && mounted < 60, "{mounted} rows built");
}

/// The reply of a `route-consumer-titles-v1` recording: Routing's own
/// titles for the tasks a module declares.
fn titled(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/route-consumer-titles-v1")
        .join(name);
    let pair: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    serde_json::to_vec(&pair["reply"]).unwrap()
}

/// How many elements in sight show exactly `words`.
fn exactly(rt: &Runtime<App>, words: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
        .count()
}

/// Picks the first task the Task menu finds for `search`.
fn pick_task(rt: &mut Runtime<App>, pane: u64, search: &str) {
    click_on(rt, &check::task_key(pane));
    assert!(eventually(rt, |rt| focused(rt, crate::ui::picker::FIELD)));
    push(rt, Key::Text(search.into()));
    push(rt, Key::Enter);
}

/// Routing's recorded list titles `fixture-alpha.review` and its child
/// `fixture-alpha.review.quick`, but not the child
/// `fixture-alpha.review.deep` or the settings-only `fixture-standalone`.
/// The Task menu names a titled task by its title and an untitled one by
/// its exact id; the chosen task's spoken name keeps the exact id after
/// its title. The untitled child never shows its parent's title, before
/// or after its check.
#[test]
fn check_a_task_names_a_task_by_its_own_title_or_else_its_exact_id() {
    let mut rt = served_page();
    let pane = pane_id(&rt.state);
    open_check(&mut rt);
    answer_last(&mut rt, Ok(titled("role-describe.json")));
    wait_for(&mut rt, |rt| shows(rt, rules::CHOOSE_TASK));

    click_on(&mut rt, &check::task_key(pane));
    assert!(eventually(&mut rt, |rt| exactly(rt, "Code review") == 1));
    for words in [
        "Quick review",
        "fixture-alpha.review.deep",
        "fixture-standalone",
    ] {
        assert_eq!(exactly(&rt, words), 1, "{words}");
    }
    assert_eq!(
        exactly(&rt, "fixture-alpha.review"),
        0,
        "a titled task shows its title in place of its id"
    );
    push(&mut rt, Key::Escape);
    settle(&mut rt, 3);

    let [reasoning, _] = check::level_keys(pane);
    pick_level(&mut rt, &reasoning, 50);
    pick_task(&mut rt, pane, "Code review");
    assert_eq!(own(&rt).selection().task, "fixture-alpha.review");
    assert_eq!(
        nested::label_of(&rt, &check::task_key(pane)).as_deref(),
        Some("Task: Code review, fixture-alpha.review")
    );
    click_on(&mut rt, &check::check_key(pane));
    assert_eq!(
        query_of(&last(&rt)),
        json!({"consumer": "fixture-alpha.review", "iqs": [50], "eq": 0})
    );
    answer_last(&mut rt, Ok(titled("what-if-titled-parent.json")));
    wait_for(&mut rt, |rt| shows(rt, rules::MODEL_CHOICE));
    assert_eq!(exactly(&rt, "Code review"), 1, "the Task button");

    pick_task(&mut rt, pane, "deep");
    assert_eq!(own(&rt).selection().task, "fixture-alpha.review.deep");
    assert_eq!(
        nested::label_of(&rt, &check::task_key(pane)).as_deref(),
        Some("Task: fixture-alpha.review.deep")
    );
    click_on(&mut rt, &check::check_key(pane));
    answer_last(&mut rt, Ok(titled("what-if-untitled-child.json")));
    wait_for(&mut rt, |rt| shows(rt, rules::MODEL_CHOICE));
    assert_eq!(exactly(&rt, "fixture-alpha.review.deep"), 1);
    assert_eq!(exactly(&rt, "Code review"), 0, "never the parent's title");
}
