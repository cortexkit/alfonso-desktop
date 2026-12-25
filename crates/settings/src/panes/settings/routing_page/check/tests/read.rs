//! What the check read and, after a lost answer, the module's settings say
//! about a save.

use super::*;
use crate::wire::routing_page::Malformed;

const TASK: &str = "/changes/tasks/0";

fn pressed() -> Press {
    Settings::read().press(&page(&sample(PAGE_CHANGE)))
}

/// What the check read comes to when it answers with the sample's page and
/// `value` at `pointer`.
fn answered(pointer: &str, value: Value) -> CheckRead {
    pressed().check_read(Ok(&page(&with(&sample(PAGE_CHANGE), pointer, value))))
}

fn at(member: &str) -> String {
    format!("{TASK}/{member}")
}

#[test]
fn another_base_is_stale_whatever_else_differs() {
    let press = pressed();
    let sample = sample(PAGE_CHANGE);
    for (pointer, value) in [
        ("/base/generation", json!(18)),
        ("/base/digest", json!("sha256:2222")),
    ] {
        let moved = with(&sample, pointer, value);
        assert_eq!(press.check_read(Ok(&page(&moved))), CheckRead::Stale);
        let withdrawn = with(&moved, "/catalog/state", json!("withdrawn"));
        assert_eq!(press.check_read(Ok(&page(&withdrawn))), CheckRead::Stale);
    }
    for base in [None, Some(press.draft().base.clone())] {
        assert_eq!(
            press.check_read(Err(&Failure::SettingsChanged(base))),
            CheckRead::Stale
        );
    }
}

#[test]
fn an_answer_the_app_cannot_use_says_nothing_of_the_effect() {
    for failure in [
        Failure::Unreachable,
        Failure::Refused("busy".into()),
        Failure::InvalidChange(None),
        Failure::Malformed(Malformed::NoChanges),
    ] {
        assert_eq!(pressed().check_read(Err(&failure)), CheckRead::Failed);
    }
}

#[test]
fn the_same_effect_passes_while_counts_and_limits_move() {
    let press = pressed();
    let sample = sample(PAGE_CHANGE);
    assert_eq!(press.check_read(Ok(&page(&sample))), CheckRead::Same);
    let mut moved = sample.clone();
    for (pointer, value) in [
        (at("before/mix/0/jobs"), json!(471)),
        (at("before/mix/2/percent"), json!(4.4)),
        (at("after/mix/1/jobs"), json!(29)),
        (at("after/mix/1/percent"), json!(3.4)),
        (at("before/refused/percent"), json!(0.1)),
        (at("before/ranges/0/to_iq"), json!(48)),
        (at("before/ranges/1/from_iq"), json!(49)),
        (at("after/ranges/0/to_iq"), json!(84)),
        (at("after/ranges/1/from_iq"), json!(85)),
        // What the page shows outside of the draft's effect.
        ("/tasks/2/jobs/total".into(), json!(853)),
        ("/tasks/2/title".into(), json!("Another title")),
        ("/plans/0/accounts/0/used_percent".into(), json!(23)),
        ("/models/0/scores/iq".into(), json!(2301)),
        ("/quality_scale/strongest_score".into(), json!(2301)),
        ("/notices".into(), json!([])),
        ("/changes/unknown".into(), json!(["price_unknown"])),
    ] {
        moved = with(&moved, &pointer, value);
        assert_eq!(
            press.check_read(Ok(&page(&moved))),
            CheckRead::Same,
            "{pointer}"
        );
    }
    // The order in which a mix lists its models carries no fact either.
    let mix = sample.pointer(&at("before/mix")).unwrap();
    let mut turned = mix.as_array().unwrap().clone();
    turned.reverse();
    assert_eq!(answered(&at("before/mix"), json!(turned)), CheckRead::Same);
}

#[test]
fn another_draft_catalog_or_effect_is_not_what_the_person_saw() {
    let account_days = json!({"path": "/retention/account_observation_days"});
    for (pointer, value) in [
        ("/edits/0/set", json!(2190)),
        ("/edits", json!([set(SCALE, json!(2189))])),
        ("/changes/complete", json!(false)),
        ("/catalog/state", json!("withdrawn")),
        ("/catalog/id", json!("catalog-example-2")),
        ("/catalog/version", json!("1041")),
        ("/changes/warnings", json!([])),
        ("/changes/warnings/0/code", json!("no_model_left")),
        ("/changes/warnings/0/task", json!("prefrontal.sidekick")),
        ("/changes/warnings/0/from_iq", json!(85)),
        (
            "/changes/panels",
            json!([{"task": "prefrontal.athena", "class": "audit", "before": [], "after": ["xai/grok-4.7"]}]),
        ),
        ("/changes/chat/added", json!(["xai/grok-4.7"])),
        ("/changes/chat/removed", json!(["xai/grok-4.7"])),
        ("/changes/rules/1/after", json!("named")),
        ("/changes/rules", json!([])),
        ("/changes/other", json!([account_days])),
    ] {
        assert_eq!(
            answered(pointer, value.clone()),
            CheckRead::OtherEffect,
            "{pointer}: {value}"
        );
    }
}

/// The draft samples come from before routing named the page's own settings.
#[test]
fn another_changed_setting_is_another_effect() {
    let mut changes = sample(PAGE_CHANGE)["changes"].clone();
    changes["settings"] =
        json!([{"kind": "keep_free", "plan": "openai", "before": 20, "after": 30}]);
    assert_eq!(answered("/changes", changes), CheckRead::OtherEffect);
}

#[test]
fn other_takers_of_a_tasks_jobs_are_another_effect() {
    let task = sample(PAGE_CHANGE).pointer(TASK).unwrap().clone();
    let mut second = task.clone();
    second["id"] = json!("prefrontal.sidekick");
    assert_eq!(
        answered("/changes/tasks", json!([task, second])),
        CheckRead::OtherEffect
    );
    assert_eq!(
        answered("/changes/tasks", json!([])),
        CheckRead::OtherEffect
    );
    assert_eq!(
        answered(&at("id"), json!("prefrontal.sidekick")),
        CheckRead::OtherEffect
    );
    for side in ["before", "after"] {
        let ranges = task.pointer(&format!("/{side}/ranges")).unwrap();
        let mut turned = ranges.as_array().unwrap().clone();
        turned.reverse();
        for (member, value) in [
            ("mix/1/model", json!("openai/gpt-6.3-astra")),
            ("mix", json!([])),
            ("mix", Value::Null),
            ("refused/jobs", json!(1)),
            ("refused", Value::Null),
            ("ranges/1/model", json!("openai/gpt-6.3-astra")),
            ("ranges/1/model", Value::Null),
            ("ranges", json!(turned)),
            ("ranges", Value::Null),
        ] {
            let pointer = at(&format!("{side}/{member}"));
            assert_eq!(
                answered(&pointer, value.clone()),
                CheckRead::OtherEffect,
                "{pointer}: {value}"
            );
        }
    }
}

/// Unknown at the press and unknown again is the same; becoming known isn't.
#[test]
fn unknown_counts_are_compared_as_unknown() {
    let mut unknown = sample(PAGE_CHANGE);
    for side in ["before", "after"] {
        for member in ["mix", "refused"] {
            unknown = with(&unknown, &at(&format!("{side}/{member}")), Value::Null);
        }
    }
    let press = Settings::read().press(&page(&unknown));
    assert_eq!(press.check_read(Ok(&page(&unknown))), CheckRead::Same);
    assert_eq!(
        press.check_read(Ok(&page(&sample(PAGE_CHANGE)))),
        CheckRead::OtherEffect
    );
}

/// `config.show` of the module after a lost apply: this computer's own
/// document, beside the values in effect.
fn show(own: Option<Value>, effective: Value) -> Show {
    let layers: Vec<_> = [
        Some(("default", effective.clone())),
        own.map(|own| ("user", own)),
    ]
    .into_iter()
    .flatten()
    .map(|(layer, document)| json!({"layer": layer, "document": document}))
    .collect();
    serde_json::from_value(json!({
        "module_id": "striatum", "base_generation": 18, "stamped": true,
        "effective": effective, "sources": {}, "layers": layers
    }))
    .unwrap()
}

#[test]
fn after_a_lost_apply_only_this_computers_own_document_counts() {
    let press = Settings::read().press(&drafted(json!([
        set(TERRA, json!(["prefrontal.mason", "head"])),
        remove(STRATEGY),
    ])));
    let own = |not_for: Value, strategy: Option<&str>| {
        let mut own = json!({"models": {"openai/gpt-6.1-terra": {"not_for": not_for}}});
        if let Some(strategy) = strategy {
            own["accounts"] = json!({"strategy": strategy});
        }
        own
    };
    let wanted = json!(["prefrontal.mason", "head"]);
    // The default in effect once the own strategy is gone is no sign that
    // it still stands.
    let landed = json!({
        "accounts": {"strategy": "sticky"},
        "models": {"openai/gpt-6.1-terra": {"not_for": wanted}}
    });
    let held = |own: Value| press.held(&show(Some(own), landed.clone()));
    assert_eq!(held(own(wanted.clone(), None)), Some(Held::All));
    assert_eq!(held(own(json!([]), Some("hybrid"))), Some(Held::Nothing));
    assert_eq!(
        held(json!({"accounts": {"strategy": "sticky"}})),
        Some(Held::Nothing),
        "the values in effect are the wanted ones, and none is this computer's own"
    );
    assert_eq!(held(own(wanted.clone(), Some("hybrid"))), Some(Held::Part));
    assert_eq!(held(json!({})), Some(Held::Part));
    assert_eq!(
        held(own(json!(["head", "prefrontal.mason"]), None)),
        Some(Held::Part),
        "a list in another order is another value"
    );

    assert_eq!(press.held(&show(None, landed.clone())), None);
    let mut other = show(Some(own(wanted, None)), landed);
    other.module_id = "daemon".into();
    assert_eq!(press.held(&other), None);
}
