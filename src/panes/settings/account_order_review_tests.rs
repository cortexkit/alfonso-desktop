//! The review of a preferred account order changed on the Routing page,
//! which is the ordinary settings review, with nothing of its own for
//! Routing: each side lists the
//! stored ids numbered in their order, never the names Routing gives them;
//! an empty list reads None and a side with no value Not set; the change
//! is named by the settings over it, down to the provider, under the
//! module and scope its draft is saved at. Reviewing reads none of
//! Routing's accounts. The playback plans below stand for Subconscious's
//! answer, laid out as its recorded Everywhere plan
//! (`fixtures/config-settings-v1/plan-edit.json`).

use alfonso_core::panes::settings::review::{PlanAnswer, PlanId};
use alfonso_core::panes::settings::routing as rules;

use super::super::nested::eventually;
use super::*;
use crate::dialog::settings_review as review_dialog;
use crate::source::settings_reads::{Driver, take_level_plan};

/// The module's page as `open` reads it, with the read naming this
/// computer's own settings as the source of each of `saved`, as a live
/// read does: the review checks Subconscious's plan against those sources.
fn open_saved(user: Value, saved: &[&str]) -> Runtime<App> {
    let saved: Vec<String> = saved.iter().map(|path| (*path).to_owned()).collect();
    let mut rt = open(user.clone(), Some(routing()));
    let schema = served();
    rt.update(move |s, _| {
        let (schema, mut show) = sample::with_user(schema, user);
        for path in saved {
            show.sources.insert(path, "user".into());
        }
        sample::install(s, (schema, show));
    });
    settle(&mut rt, 4);
    rt
}

fn reviewing(rt: &Runtime<App>) -> bool {
    matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(Dialog::SettingsReview(_))
    )
}

/// Every plan request the window sent: its id and its edits.
fn plans(rt: &Runtime<App>) -> Vec<(PlanId, Value)> {
    calls(rt)
        .iter()
        .filter_map(|call| match call {
            Request::LevelPlan { id, edits, .. } => {
                Some((id.clone(), serde_json::to_value(edits).unwrap()))
            }
            _ => None,
        })
        .collect()
}

/// What the review says of each change, as a screen reader hears it.
fn changes(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| e.role == "group" && !e.exiting)
        .filter_map(|e| e.label)
        .filter(|label| label.contains(&format!("{}:", words::YOUR_DRAFT)))
        .collect()
}

/// Presses Review…, answers its plan with `rows` as Subconscious would,
/// and waits for the review to show them; returns the edits the plan
/// request asked for.
fn review_with(rt: &mut Runtime<App>, rows: Value) -> Value {
    let before = plans(rt).len();
    enter(rt, review::REVIEW);
    wait_for(rt, |rt| reviewing(rt) && plans(rt).len() == before + 1);
    let (id, edits) = plans(rt).pop().unwrap();
    let plan = sample::everywhere_plan(MODULE, rows);
    rt.update(move |s, _| take_level_plan(&mut s.data, &id, PlanAnswer::Plan(plan)));
    if !eventually(rt, |rt| !changes(rt).is_empty()) {
        let review = Driver::level_review(&rt.state.data);
        panic!(
            "the review shows no change: set aside {:?}, notice {:?}",
            review.set_aside(&everywhere()),
            review.notice(&everywhere())
        );
    }
    edits
}

/// One row of the plan at `path`, each side stored ids with this
/// computer's own settings as their source, or, as null, no value.
fn row(path: &str, saved: Value, draft: Value) -> Value {
    let source = |value: &Value| if value.is_null() { "default" } else { "user" };
    let (old, new) = (source(&saved), source(&draft));
    sample::row(MODULE, path, (saved, old), (draft, new))
}

/// An account added to a provider's own order is reviewed as the stored
/// ids, numbered in order on both sides, under the provider and the scope;
/// never as the names the page shows. Back on the page, the provider goes
/// back to the default order and the default order loses its last
/// account: the review reads Not set for the one and None for the other.
/// Nothing reads Routing's accounts while reviewing.
#[test]
fn review_lists_stored_ids_under_the_provider_and_reads_no_accounts() {
    let mut rt = open_saved(
        json!({"accounts":{"order":["global-a"]},
               "providers":{"anthropic":{"accounts":{"strategy":"sticky", "order":["work", "personal"]}}}}),
        &[GLOBAL, ANTHROPIC],
    );
    visit(&mut rt, ANTHROPIC);
    answer(&mut rt, body("provider-filter.json"));
    open_sheet(&mut rt, ANTHROPIC);
    answer(&mut rt, body("provider-filter.json"));
    click_on(&mut rt, &account_pick::row_key(ACCOUNT_A));
    click_on(&mut rt, account_pick::ADD);
    wait_for(&mut rt, |rt| !sheet_open(rt));
    let ids = ["work", "personal", ACCOUNT_A];
    assert_eq!(plan(&rt), Some(set(ANTHROPIC, &ids)));
    let pane = pane_id(&rt.state);
    let named = order::saved_key(pane, ANTHROPIC, 2);
    wait_for(&mut rt, |rt| {
        label_of(rt, &named).is_some_and(|label| label.contains("Example Org"))
    });

    let reads = account_calls(&rt).len();
    let edits = review_with(
        &mut rt,
        json!([row(ANTHROPIC, json!(["work", "personal"]), json!(ids))]),
    );
    assert_eq!(edits, set(ANTHROPIC, &ids), "the stored ids, never names");
    let [change] = <[String; 1]>::try_from(changes(&rt)).expect("one change");
    let here = words::TAG_SET_HERE;
    for said in [
        format!("{}: 1. work, 2. personal, {here}", words::SAVED),
        format!(
            "{}: 1. work, 2. personal, 3. {ACCOUNT_A}, {here}",
            words::YOUR_DRAFT
        ),
    ] {
        assert!(change.contains(&said), "{said} in {change}");
    }
    assert!(change.to_lowercase().contains("anthropic"), "{change}");
    assert!(
        !change.contains("Example Org") && !change.contains("@example.com"),
        "no account names: {change}"
    );
    for line in ["1. work", "2. personal"] {
        assert_eq!(exactly(&rt, line), 2, "{line} on both sides");
    }
    assert_eq!(exactly(&rt, &format!("3. {ACCOUNT_A}")), 1);
    let target = review::target(&rt.state, crate::state::FIRST, &everywhere());
    assert!(target.ends_with(words::EVERYWHERE), "{target}");
    assert!(shows(&rt, &target), "the review names {target}");
    assert_eq!(account_calls(&rt).len(), reads, "reviewing reads nothing");

    click_on(&mut rt, review_dialog::BACK);
    wait_for(&mut rt, |rt| !reviewing(rt));
    click_on(&mut rt, &order::default_key(pane, ANTHROPIC));
    visit(&mut rt, GLOBAL);
    click_on(&mut rt, &order::remove_key(pane, GLOBAL, 0));
    let mut edits = plan(&rt).expect("two edits");
    edits
        .as_array_mut()
        .unwrap()
        .sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    assert_eq!(
        edits,
        json!([
            {"layer":"user", "module_id":MODULE, "path":GLOBAL, "set":[]},
            {"layer":"user", "module_id":MODULE, "path":ANTHROPIC, "remove":true}
        ])
    );
    let reads = account_calls(&rt).len();
    review_with(
        &mut rt,
        json!([
            row(GLOBAL, json!(["global-a"]), json!([])),
            row(ANTHROPIC, json!(["work", "personal"]), Value::Null),
        ]),
    );
    let shown = changes(&rt);
    assert_eq!(shown.len(), 2, "{shown:?}");
    let (provider, global): (Vec<&String>, Vec<&String>) = shown
        .iter()
        .partition(|change| change.to_lowercase().contains("anthropic"));
    let ([provider], [global]) = (&provider[..], &global[..]) else {
        panic!("one change under the provider and one above it: {shown:?}");
    };
    for (change, said) in [
        (global, format!("{}: 1. global-a, {here}", words::SAVED)),
        (
            global,
            format!("{}: {}, {here}", words::YOUR_DRAFT, words::EMPTY_MAP),
        ),
        (
            provider,
            format!("{}: 1. work, 2. personal, {here}", words::SAVED),
        ),
    ] {
        assert!(change.contains(&said), "{said} in {change}");
    }
    let not_set = format!("{}: Not set", words::YOUR_DRAFT);
    assert!(provider.contains(&not_set), "{not_set} in {provider}");
    assert!(!global.contains("Not set"), "{global}");
    assert_eq!(account_calls(&rt).len(), reads, "reviewing reads nothing");
}

/// An account added while the module provides routing stays in the draft
/// once it only declares routing, and goes to review as it was staged.
#[test]
fn an_order_staged_on_the_routing_page_is_reviewed_after_the_provider_goes() {
    let mut rt = open_saved(json!({"accounts":{"order":["work"]}}), &[GLOBAL]);
    visit(&mut rt, GLOBAL);
    answer(&mut rt, body("every-provider.json"));
    open_sheet(&mut rt, GLOBAL);
    answer(&mut rt, body("every-provider.json"));
    click_on(&mut rt, &account_pick::row_key(ACCOUNT_A));
    click_on(&mut rt, account_pick::ADD);
    wait_for(&mut rt, |rt| !sheet_open(rt));
    let staged = set(GLOBAL, &["work", ACCOUNT_A]);
    assert_eq!(plan(&rt), Some(staged.clone()));

    rt.update(|s, _| s.data.apply_module_names(two_claim()));
    let pane = pane_id(&rt.state);
    wait_for(&mut rt, |rt| {
        shows(rt, order::HEADING)
            && rect_of(rt, &order::remove_key(pane, GLOBAL, 0)).is_none()
            && rect_of(rt, &value(rt, GLOBAL)).is_none()
    });
    assert_eq!(plan(&rt), Some(staged.clone()), "the staged order stays");
    assert!(!shows(&rt, rules::FALLBACK_HELD));
    let reads = account_calls(&rt).len();
    let edits = review_with(
        &mut rt,
        json!([row(GLOBAL, json!(["work"]), json!(["work", ACCOUNT_A]))]),
    );
    assert_eq!(edits, staged, "planned as staged");
    let [change] = <[String; 1]>::try_from(changes(&rt)).expect("one change");
    let draft = format!(
        "{}: 1. work, 2. {ACCOUNT_A}, {}",
        words::YOUR_DRAFT,
        words::TAG_SET_HERE
    );
    assert!(change.contains(&draft), "{change}");
    assert_eq!(account_calls(&rt).len(), reads);
}
