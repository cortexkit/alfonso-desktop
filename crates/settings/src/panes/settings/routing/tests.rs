//! Routing's rules over the producer's own schemas: the read-only capture
//! of the live Routing schema (`fixtures/route-settings-schema-v1.2/served.json`,
//! with its published choices and `x-ck-inherits`), and the older census
//! capture (`fixtures/settings-census/striatum.schema.json`), whose global
//! fallback switch and choice-less account settings are the cases the
//! guards exist for.

use serde_json::{Value, json};

use super::*;
use crate::panes::settings::form_sections;
use crate::wire::settings::{Level, decode_schema};

fn schema_of(raw: &str) -> Schema {
    let raw: Value = serde_json::from_str(raw).unwrap();
    decode_schema(
        json!({"module_id":"striatum", "schema_digest":"d", "schema":raw})
            .to_string()
            .as_bytes(),
    )
    .unwrap()
}

/// The schema Routing serves now: no global fallback, titled account
/// choices and the provider settings that follow the defaults.
fn served() -> Schema {
    schema_of(include_str!(
        "../../../../../../fixtures/route-settings-schema-v1.2/served.json"
    ))
}

/// The older schema, with a global fallback switch and account choices
/// written only in prose.
fn census() -> Schema {
    schema_of(include_str!(
        "../../../../../../fixtures/settings-census/striatum.schema.json"
    ))
}

fn names(modules: Value) -> ModuleNames {
    let catalog = serde_json::from_value(json!({"generation": 1, "modules": modules})).unwrap();
    ModuleNames::from_catalog(&catalog)
}

fn module(id: &str, label: &str, provides: &[&str]) -> Value {
    json!({
        "module_id": id, "display_name": label, "ready": true, "roles": [],
        "control_ops": [], "nonce_verified": true,
        "capabilities": {"provides": provides, "requires": [], "must_never_reach": []},
    })
}

const PROVIDER: Role = Role {
    provider: true,
    resolved: true,
    declares: true,
};
const UNRESOLVED: Role = Role {
    provider: false,
    resolved: false,
    declares: false,
};
const DECLARES: Role = Role {
    provider: false,
    resolved: true,
    declares: true,
};
const OTHER: Role = Role {
    provider: false,
    resolved: true,
    declares: false,
};

fn set(value: Value) -> EditAction {
    EditAction::Set(value)
}

#[test]
fn the_provider_is_the_one_running_verified_claimant_never_a_label() {
    let one = names(json!([
        module("router", "Spending", &["routing/v1"]),
        module("other", "AI Model Routing", &[]),
    ]));
    assert_eq!(Role::of(&one, "router"), PROVIDER);
    assert!(Role::of(&one, "router").page());
    // A module named like Routing is any other module.
    assert_eq!(Role::of(&one, "other"), OTHER);
    assert!(!Role::of(&one, "other").guards_fallback());

    // Two claimants: no provider, so no Routing page and every module's
    // fallback is read-only.
    let two = names(json!([
        module("router", "AI Model Routing", &["routing/v1"]),
        module("second", "AI Model Routing", &["routing/v1"]),
        module("other", "Other", &[]),
    ]));
    for id in ["router", "second", "other"] {
        assert!(!Role::of(&two, id).page(), "{id}");
        assert!(Role::of(&two, id).guards_fallback(), "{id}");
    }

    // Before any catalog read nothing is known, and nothing is unlocked.
    let cold = ModuleNames::default();
    assert_eq!(Role::of(&cold, "router"), UNRESOLVED);
    assert!(Role::of(&cold, "router").guards_fallback());

    // The provider lost on a catalog advance: its marks stay, the role
    // doesn't.
    let mut lost = names(json!([module(
        "router",
        "AI Model Routing",
        &["routing/v1"]
    )]));
    lost.forget_providers();
    let role = Role::of(&lost, "router");
    assert!(!role.page());
    assert!(role.guards_fallback());
    // The page is drawn as it was until the modules are listed again, however
    // often that starts over.
    assert_eq!(Role::drawn(&lost, "router"), PROVIDER);
    lost.forget_providers();
    assert_eq!(Role::drawn(&lost, "router"), PROVIDER);
    let gone = names(json!([module("router", "AI Model Routing", &[])]));
    assert!(!Role::drawn(&gone, "router").page());

    // A stopped claimant beside the running provider still declares it.
    let mut stopped = module("old", "Old routing", &["routing/v1"]);
    stopped["state"] = json!("stopped");
    stopped["ready"] = json!(false);
    let beside = names(json!([
        module("router", "AI Model Routing", &["routing/v1"]),
        stopped
    ]));
    assert_eq!(Role::of(&beside, "old"), DECLARES);
}

#[test]
fn the_global_fallback_is_never_set_and_only_the_provider_removes_it() {
    let layer = json!({"accounts": {"metered_fallback": true, "order": ["a"]}});
    for role in [PROVIDER, UNRESOLVED, DECLARES] {
        for value in [json!(true), json!(false)] {
            assert_eq!(
                refusal(role, Some(&layer), GLOBAL_FALLBACK, &set(value)),
                Some(FALLBACK_READ_ONLY),
                "{role:?}"
            );
        }
        assert!(locked(role, GLOBAL_FALLBACK));
    }
    assert_eq!(
        refusal(PROVIDER, Some(&layer), GLOBAL_FALLBACK, &EditAction::Remove),
        None
    );
    for role in [UNRESOLVED, DECLARES] {
        assert_eq!(
            refusal(role, Some(&layer), GLOBAL_FALLBACK, &EditAction::Remove),
            Some(FALLBACK_READ_ONLY),
            "{role:?}"
        );
    }
    // Once a provider is known, a module that doesn't declare routing
    // keeps the setting it has at the same pointer.
    assert_eq!(
        refusal(OTHER, Some(&layer), GLOBAL_FALLBACK, &set(json!(true))),
        None
    );
    assert!(!locked(OTHER, GLOBAL_FALLBACK));
    // Each provider's own switch is the supported control.
    for role in [PROVIDER, UNRESOLVED, DECLARES] {
        assert_eq!(
            refusal(
                role,
                Some(&layer),
                "/providers/anthropic/accounts/metered_fallback",
                &set(json!(true))
            ),
            None
        );
        assert!(!locked(
            role,
            "/providers/anthropic/accounts/metered_fallback"
        ));
    }
}

#[test]
fn a_parent_object_may_change_siblings_but_never_the_fallback() {
    let stored = json!({"accounts": {"metered_fallback": true, "order": ["a"]}});
    let layer = Some(&stored);
    for role in [PROVIDER, UNRESOLVED, DECLARES] {
        // The order changes and the fallback stays as stored.
        let sibling = set(json!({"metered_fallback": true, "order": ["b", "a"]}));
        assert_eq!(refusal(role, layer, "/accounts", &sibling), None);
        assert_eq!(
            refusal(role, layer, "/accounts/order", &set(json!(["b"]))),
            None
        );
        // Turned off, dropped, or the whole group taken out.
        for changed in [
            set(json!({"metered_fallback": false, "order": ["a"]})),
            set(json!({"order": ["a"]})),
            EditAction::Remove,
        ] {
            assert_eq!(
                refusal(role, layer, "/accounts", &changed),
                Some(FALLBACK_READ_ONLY),
                "{role:?} {changed:?}"
            );
        }
        // The whole document carries it too.
        assert_eq!(
            refusal(
                role,
                layer,
                "",
                &set(json!({"accounts": {"metered_fallback": false}}))
            ),
            Some(FALLBACK_READ_ONLY)
        );
        // Nothing stored: a group that doesn't carry the fallback is free,
        // one that does is refused.
        let empty = json!({});
        assert_eq!(
            refusal(role, Some(&empty), "/accounts", &set(json!({"order": []}))),
            None
        );
        assert_eq!(
            refusal(role, Some(&empty), "/accounts", &EditAction::Remove),
            None
        );
        assert_eq!(
            refusal(
                role,
                Some(&empty),
                "/accounts",
                &set(json!({"metered_fallback": true}))
            ),
            Some(FALLBACK_READ_ONLY)
        );
    }
}

#[test]
fn a_plan_never_carries_a_refused_edit() {
    let key = crate::wire::settings::DraftKey::new("striatum", Level::User);
    let order = key.edit("/accounts/order".into(), set(json!(["b"])));
    let on = key.edit(GLOBAL_FALLBACK.into(), set(json!(true)));
    let remove = key.edit(GLOBAL_FALLBACK.into(), EditAction::Remove);
    let layer = json!({"accounts": {"metered_fallback": true}});
    let layer = Some(&layer);
    assert_eq!(
        plan_refusal(UNRESOLVED, layer, std::slice::from_ref(&order)),
        None
    );
    assert_eq!(
        plan_refusal(UNRESOLVED, layer, &[order.clone(), on.clone()]),
        Some(FALLBACK_READ_ONLY)
    );
    assert_eq!(
        plan_refusal(PROVIDER, layer, &[on]),
        Some(FALLBACK_READ_ONLY)
    );
    assert_eq!(
        plan_refusal(PROVIDER, layer, &[order.clone(), remove.clone()]),
        None
    );
    // The provider's removal waits while the provider isn't known.
    assert_eq!(
        plan_refusal(UNRESOLVED, layer, &[order, remove]),
        Some(FALLBACK_READ_ONLY)
    );
}

#[test]
fn only_a_stored_global_fallback_other_than_its_default_is_named() {
    let census = census();
    let stored = |value: Value| json!({"accounts": {"metered_fallback": value}});
    assert_eq!(
        stored_fallback(&census, Some(&stored(json!(true)))),
        Some(json!(true))
    );
    assert_eq!(stored_fallback(&census, Some(&stored(json!(false)))), None);
    assert_eq!(
        stored_fallback(&census, Some(&json!({"accounts": {}}))),
        None
    );
    assert_eq!(stored_fallback(&census, None), None);
    // The served schema has no global switch, so no default: whatever is
    // still stored is named, never assumed to be the default.
    let served = served();
    assert!(crate::panes::settings::editing::known_field(&served, GLOBAL_FALLBACK).is_none());
    assert_eq!(
        stored_fallback(&served, Some(&stored(json!(false)))),
        Some(json!(false))
    );
}

#[test]
fn the_routing_page_starts_with_defaults_then_tasks_providers_models_runners_and_limits() {
    for schema in [served(), census()] {
        let mut sections = form_sections(&schema.fields);
        let before: usize = sections.iter().map(|section| section.fields.len()).sum();
        arrange(&mut sections);
        let keys: Vec<&str> = sections
            .iter()
            .map(|section| section.key.as_str())
            .collect();
        assert_eq!(keys[..3], ["/accounts", "", "/concurrency"]);
        let rules: Vec<&str> = sections[1]
            .fields
            .iter()
            .map(|field| field.pointer.as_str())
            .collect();
        assert_eq!(
            rules[..4],
            ["/consumers", "/providers", "/models", "/runners"]
        );
        assert_eq!(sections[1].title, RULES_HEADING);
        assert_eq!(sections[2].title, "Limits");
        // No setting is lost: the Expert ones stay after these.
        let after: usize = sections.iter().map(|section| section.fields.len()).sum();
        assert_eq!(before, after);
        assert!(keys.contains(&"/overqualification"));
        assert!(rules.contains(&"/demand_exponent"));
    }
    let served = served();
    // Account selection leads the account defaults, then the order that
    // breaks its ties, whatever order the schema lists them in.
    let mut sections = form_sections(&served.fields);
    arrange(&mut sections);
    let accounts: Vec<&str> = sections[0]
        .fields
        .iter()
        .map(|field| field.pointer.as_str())
        .collect();
    assert_eq!(accounts[..2], ["/accounts/strategy", ORDER]);
    let consumers = served
        .fields
        .iter()
        .find(|field| field.pointer == "/consumers")
        .unwrap();
    assert_eq!(row_title(consumers), "Tasks");
    assert!(links(Depth::Simple));
    assert!(!links(Depth::Advanced) && !links(Depth::Expert));
}

#[test]
fn account_choices_come_only_from_the_choices_the_schema_lists() {
    let known = |schema: &Schema, path: &str| {
        crate::panes::settings::editing::known_field(schema, path)
            .unwrap()
            .clone()
    };
    let served = served();
    for path in [
        "/accounts/strategy",
        "/providers/anthropic/accounts/strategy",
    ] {
        let strategy = known(&served, path);
        assert_eq!(
            strategy.choices,
            [
                json!("sticky"),
                json!("hybrid"),
                json!("round_robin"),
                json!("ordered")
            ]
        );
        assert!(strategy.choice_titles.iter().all(Option::is_some));
        assert!(!unlisted_choices(PROVIDER, &strategy, path));
    }
    // The older schema names its choices only in prose: no control, and
    // never a text box.
    let census = census();
    for path in ["/accounts/strategy", "/accounts/ordered"] {
        let field = known(&census, path);
        assert!(field.choices.is_empty());
        assert!(unlisted_choices(PROVIDER, &field, path), "{path}");
        assert!(unlisted_choices(DECLARES, &field, path), "{path}");
        assert!(!unlisted_choices(OTHER, &field, path), "{path}");
    }
}

#[test]
fn a_provider_setting_follows_only_what_its_schema_declares() {
    let served = served();
    let field = |path: &str| crate::panes::settings::editing::known_field(&served, path).unwrap();
    for name in ["strategy", "ordered", "paid_credits", "order", "max_hold"] {
        assert_eq!(
            inherits(field(&format!("/providers/anthropic/accounts/{name}"))),
            Some(format!("/accounts/{name}").as_str())
        );
    }
    // The provider's fallback follows nothing: its default is its own.
    assert_eq!(
        inherits(field("/providers/anthropic/accounts/metered_fallback")),
        None
    );
    assert_eq!(inherits(field("/accounts/strategy")), None);
    // The older schema declares no inheritance at all.
    let census = census();
    let old = crate::panes::settings::editing::known_field(
        &census,
        "/providers/anthropic/accounts/strategy",
    )
    .unwrap();
    assert_eq!(inherits(old), None);
}

#[test]
fn known_tasks_have_names_and_every_other_keeps_its_exact_name() {
    assert_eq!(task_name("prefrontal.mason"), Some("Delegated work"));
    assert_eq!(task_name("prefrontal.sidekick"), Some("Research"));
    assert_eq!(task_name("prefrontal.mason.review"), None);
    assert_eq!(task_name("fixture-standalone"), None);
    assert_eq!(
        task_label("prefrontal.mason"),
        "Delegated work (prefrontal.mason)"
    );
    assert_eq!(task_label("fixture-beta.job"), "fixture-beta.job");
}

/// Settings as the level reads them, keyed by pointer.
fn values(document: Value) -> impl Fn(&str) -> Option<Value> {
    move |path: &str| document.pointer(path).cloned()
}

const MODEL_TASKS: &str = "/models/anthropic~1claude~0opus/only_for";

/// The route key `openai/gpt/xhigh`, under two shorter model keys and its
/// provider.
const XHIGH_TASKS: &str = "/models/openai~1gpt~1xhigh/only_for";
const XHIGH_BLOCKS: &str = "/models/openai~1gpt~1xhigh/not_for";

fn only(names: &[&str]) -> Reach {
    Reach::Only(names.iter().map(|name| (*name).to_owned()).collect())
}

#[test]
fn a_model_without_its_own_task_list_follows_its_providers() {
    let read = values(json!({
        "providers": {"anthropic": {"only_for": ["prefrontal.mason", "chat"]}},
        "models": {"anthropic/claude~opus": {"elo": 1}}
    }));
    let rule = list_rule(MODEL_TASKS, &read).unwrap();
    assert_eq!(rule.provider, "anthropic");
    assert!(rule.at_model);
    assert_eq!(rule.local, Local::Unset);
    assert_eq!(rule.effect, only(&["prefrontal.mason", "chat"]));
    assert_eq!(rule.without, None);
    assert_eq!(
        rule.local_words(),
        "Not set for this model, so the anthropic rule applies."
    );
    // What the list does, never a promise that a task may use the model:
    // another list can still exclude it.
    assert_eq!(
        rule.effect_words(),
        "This list allows only Delegated work (prefrontal.mason), chat."
    );
}

#[test]
fn an_empty_task_list_allows_no_task_even_under_a_providers_list() {
    let read = values(json!({
        "providers": {"anthropic": {"only_for": ["chat"]}},
        "models": {"anthropic/claude~opus": {"only_for": []}}
    }));
    let rule = list_rule(MODEL_TASKS, &read).unwrap();
    assert_eq!(rule.local, Local::Empty);
    assert_eq!(rule.effect, Reach::Nothing);
    assert_eq!(rule.local_words(), "Set to an empty list.");
    assert_eq!(
        rule.effect_words(),
        "This list allows no task, even one that asks for it by name."
    );
    // Taking it out gives the provider's list back, as said before the
    // person clears it.
    assert_eq!(rule.without, Some(only(&["chat"])));
    assert_eq!(
        rule.without_words().unwrap(),
        "Without this list, the anthropic rule applies: it allows only chat."
    );
}

#[test]
fn resetting_a_models_task_list_leaves_its_providers_nonempty_list() {
    let set_here = json!({
        "providers": {"anthropic": {"only_for": ["chat", "review"]}},
        "models": {"anthropic/claude~opus": {"only_for": ["prefrontal.sidekick"]}}
    });
    let rule = list_rule(MODEL_TASKS, &values(set_here.clone())).unwrap();
    // A model's list replaces its provider's.
    assert_eq!(rule.effect, only(&["prefrontal.sidekick"]));
    assert_eq!(rule.without, Some(only(&["chat", "review"])));
    // Once the reset is staged the row reads the draft's value: the model's
    // own list is gone and the provider's applies, as promised.
    let mut reset = set_here;
    reset["models"]["anthropic/claude~opus"]
        .as_object_mut()
        .unwrap()
        .remove("only_for");
    let after = list_rule(MODEL_TASKS, &values(reset)).unwrap();
    assert_eq!(after.local, Local::Unset);
    assert_eq!(Some(after.effect), rule.without);
}

#[test]
fn a_providers_model_list_absent_allows_every_offered_model_and_empty_none() {
    let path = "/providers/anthropic/models";
    let absent = list_rule(path, &values(json!({"providers": {"anthropic": {}}}))).unwrap();
    assert_eq!(absent.kind, ListKind::AllowedModels);
    assert_eq!(absent.effect, Reach::Every);
    assert_eq!(
        absent.effect_words(),
        "In effect: every model the provider offers."
    );
    let empty = list_rule(
        path,
        &values(json!({"providers": {"anthropic": {"models": []}}})),
    )
    .unwrap();
    assert_eq!(empty.effect, Reach::Nothing);
    assert_eq!(empty.without, Some(Reach::Every));
    // A model's own `models` is no list of this kind.
    assert_eq!(
        list_rule("/models/anthropic~1x/models", &values(json!({}))),
        None
    );
}

/// With no list of its own, a route key follows the nearest shorter model
/// key that sets the same list, then its provider. A shorter key setting
/// only the other list is passed over, and a one-segment model key counts.
#[test]
fn a_model_follows_the_nearest_shorter_model_key_that_sets_the_same_list() {
    let read = values(json!({
        "providers": {"openai": {"only_for": ["chat"]}},
        "models": {
            "openai/gpt": {"only_for": ["prefrontal.sidekick"]},
            "openai/gpt/xhigh": {"elo": 1}
        }
    }));
    let rule = list_rule(XHIGH_TASKS, &read).unwrap();
    assert_eq!(rule.provider, "openai");
    assert_eq!(rule.local, Local::Unset);
    assert_eq!(rule.effect, only(&["prefrontal.sidekick"]));
    assert_eq!(
        rule.local_words(),
        "Not set for this model, so the openai/gpt rule applies."
    );
    assert_eq!(
        rule.effect_words(),
        "This list allows only Research (prefrontal.sidekick)."
    );

    let other_list = values(json!({
        "providers": {"openai": {"only_for": ["chat"]}},
        "models": {"openai/gpt": {"not_for": ["review"]}}
    }));
    let rule = list_rule(XHIGH_TASKS, &other_list).unwrap();
    assert_eq!(rule.effect, only(&["chat"]));
    assert_eq!(
        rule.local_words(),
        "Not set for this model, so the openai rule applies."
    );

    let one_segment = values(json!({
        "providers": {"openai": {"only_for": ["chat"]}},
        "models": {"openai": {"only_for": ["review"]}}
    }));
    assert_eq!(
        list_rule(XHIGH_TASKS, &one_segment).unwrap().effect,
        only(&["review"])
    );
}

/// Only whole slash-separated segments, exactly as written, make a shorter
/// key: never a near prefix, another case or a key with a trailing space.
#[test]
fn a_near_prefix_is_no_shorter_model_key() {
    let read = values(json!({
        "providers": {"openai": {"only_for": ["chat"]}},
        "models": {
            "openai/gp": {"only_for": ["near"]},
            "OpenAI/gpt": {"only_for": ["case"]},
            "openai/gpt ": {"only_for": ["space"]}
        }
    }));
    let rule = list_rule(XHIGH_TASKS, &read).unwrap();
    assert_eq!(rule.effect, only(&["chat"]));
    assert_eq!(
        rule.local_words(),
        "Not set for this model, so the openai rule applies."
    );
}

/// An explicit empty block list clears every exclusion it would inherit.
#[test]
fn an_empty_block_list_clears_every_inherited_exclusion() {
    let read = values(json!({
        "providers": {"openai": {"not_for": ["chat"]}},
        "models": {
            "openai/gpt": {"not_for": ["review"]},
            "openai/gpt/xhigh": {"not_for": []}
        }
    }));
    let rule = list_rule(XHIGH_BLOCKS, &read).unwrap();
    assert_eq!(rule.local, Local::Empty);
    assert_eq!(rule.effect, Reach::Nothing);
    assert_eq!(rule.effect_words(), "This list blocks no tasks.");
    assert_eq!(rule.without, Some(only(&["review"])));
    assert_eq!(
        rule.without_words().unwrap(),
        "Without this list, the openai/gpt rule applies: it blocks review."
    );
}

/// A nonempty list replaces the one it would inherit, a block list as an
/// allow list does.
#[test]
fn a_nonempty_list_replaces_the_one_it_would_inherit() {
    let read = values(json!({
        "providers": {"openai": {"not_for": ["chat"], "only_for": ["chat"]}},
        "models": {"openai/gpt/xhigh": {
            "not_for": ["prefrontal.mason"], "only_for": ["review"]
        }}
    }));
    let blocks = list_rule(XHIGH_BLOCKS, &read).unwrap();
    assert_eq!(blocks.effect, only(&["prefrontal.mason"]));
    assert_eq!(
        blocks.effect_words(),
        "This list blocks Delegated work (prefrontal.mason)."
    );
    assert_eq!(blocks.without, Some(only(&["chat"])));
    let allows = list_rule(XHIGH_TASKS, &read).unwrap();
    assert_eq!(allows.effect, only(&["review"]));
    assert_eq!(allows.without, Some(only(&["chat"])));
}

/// Removing a route key's own list restores the intermediate model key's,
/// not the provider's, as the row says before the removal.
#[test]
fn removing_a_narrower_list_restores_the_intermediate_one() {
    let mut document = json!({
        "providers": {"openai": {"only_for": ["chat"]}},
        "models": {
            "openai/gpt": {"only_for": ["prefrontal.sidekick"]},
            "openai/gpt/xhigh": {"only_for": ["prefrontal.mason"]}
        }
    });
    let rule = list_rule(XHIGH_TASKS, &values(document.clone())).unwrap();
    assert_eq!(rule.effect, only(&["prefrontal.mason"]));
    assert_eq!(rule.without, Some(only(&["prefrontal.sidekick"])));
    assert_eq!(
        rule.without_words().unwrap(),
        "Without this list, the openai/gpt rule applies: it allows only Research (prefrontal.sidekick)."
    );
    document["models"]["openai/gpt/xhigh"]
        .as_object_mut()
        .unwrap()
        .remove("only_for");
    let after = list_rule(XHIGH_TASKS, &values(document)).unwrap();
    assert_eq!(after.local, Local::Unset);
    assert_eq!(Some(after.effect), rule.without);
}

/// The list a place would follow, unreadable, leaves the result unknown,
/// unless the place sets its own list; and a provider's list with no list
/// of names is no rule at all.
#[test]
fn an_unreadable_inherited_list_is_unknown_unless_overridden() {
    let path = "/providers/anthropic/only_for";
    assert_eq!(
        list_rule(
            path,
            &values(json!({"providers": {"anthropic": {"only_for": "chat"}}}))
        ),
        None
    );
    let broken = values(json!({
        "providers": {"anthropic": {"only_for": [1]}},
        "models": {"anthropic/claude~opus": {}}
    }));
    assert_eq!(
        list_rule(MODEL_TASKS, &broken).unwrap().effect,
        Reach::Unknown
    );
    let nearer = |own: Option<Value>| {
        let mut document = json!({
            "providers": {"openai": {"only_for": ["chat"]}},
            "models": {"openai/gpt": {"only_for": "chat"}, "openai/gpt/xhigh": {}}
        });
        if let Some(own) = own {
            document["models"]["openai/gpt/xhigh"]["only_for"] = own;
        }
        list_rule(XHIGH_TASKS, &values(document)).unwrap()
    };
    let unknown = nearer(None);
    assert_eq!(unknown.effect, Reach::Unknown);
    assert_eq!(
        unknown.effect_words(),
        "This list’s effect is unknown: the openai/gpt rule couldn’t be read."
    );
    let own = nearer(Some(json!(["review"])));
    assert_eq!(own.effect, only(&["review"]));
    assert_eq!(own.without, Some(Reach::Unknown));
    assert_eq!(
        own.without_words().unwrap(),
        "Without this list, the openai/gpt rule applies, but it couldn’t be read."
    );
}
