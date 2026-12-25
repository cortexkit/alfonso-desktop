//! Which drafts this page may save.

use super::*;

#[test]
fn the_samples_draft_passes_with_its_escaped_model_path() {
    let edits = Settings::read()
        .savable(&page(&sample(PAGE_CHANGE)))
        .unwrap();
    assert_eq!(
        edits,
        [
            key().edit(SCALE.into(), EditAction::Set(json!(2189))),
            key().edit(TERRA.into(), EditAction::Set(json!(["prefrontal.mason"]))),
        ]
    );
}

#[test]
fn an_edit_passes_only_as_one_that_this_page_saves() {
    let settings = Settings::read();
    let good = set(SCALE, json!(2189));
    for passes in [good.clone(), remove(STRATEGY), {
        let mut unscoped = good.clone();
        unscoped["project_id"] = Value::Null;
        unscoped
    }] {
        assert!(
            settings.savable(&drafted(json!([passes]))).is_ok(),
            "{passes}"
        );
    }
    let mut no_action = good.clone();
    no_action.as_object_mut().unwrap().shift_remove("set");
    let mut refused = vec![no_action];
    for (member, value) in [
        ("module_id", json!("daemon")),
        ("layer", json!("project")),
        ("layer", json!("fleet")),
        ("workspace_id", json!("W")),
        ("project_id", json!("A")),
        ("remove", json!(true)),
        ("remove", json!(false)),
        ("note", json!("a member Subconscious refuses too")),
        ("path", json!("")),
        ("path", json!("quality_at_100")),
        ("path", json!("/quality_at_10")),
        ("path", json!("/models/openai~1gpt-6.1-terra/later")),
        ("path", json!("/models/openai~2gpt-6.1-terra/not_for")),
        ("path", json!("/models/openai~1gpt-6.1-terra~/not_for")),
        ("path", json!("/models/no-slash/not_for")),
    ] {
        let mut edit = good.clone();
        edit[member] = value;
        refused.push(edit);
    }
    let mut not_removed = remove(STRATEGY);
    not_removed["remove"] = json!(false);
    refused.push(not_removed);
    for edit in refused {
        assert_eq!(
            settings.savable(&drafted(json!([remove(STRATEGY), edit]))),
            Err(Unsavable::NotHere),
            "{edit}"
        );
    }
}

#[test]
fn no_path_may_equal_or_contain_another() {
    let settings = Settings::read();
    let model = "/models/openai~1gpt-6.1-terra";
    let whole = set(model, json!({"not_for": []}));
    let inside = set(TERRA, json!([]));
    for overlapping in [
        json!([inside, inside]),
        json!([whole, inside]),
        json!([inside, set(SCALE, json!(2000)), whole]),
    ] {
        assert_eq!(
            settings.savable(&drafted(overlapping.clone())),
            Err(Unsavable::NotHere),
            "{overlapping}"
        );
    }
    // One path that only begins with the letters of the other is another
    // setting.
    let beside = json!([
        set("/accounts/order", json!([])),
        set("/accounts/ordered", json!("main-first")),
    ]);
    assert!(settings.savable(&drafted(beside)).is_ok());
}

/// The switch that lets every plan use a paid key at once. The schema here
/// still declares it, so nothing but the rule about it refuses it.
#[test]
fn the_global_pay_per_token_switch_is_refused_directly_and_through_its_parent() {
    let switch = routing::GLOBAL_FALLBACK;
    assert!(allowed_field(&schema(), &Level::User, switch).is_some());
    let mut settings = Settings::read();
    for refused in [
        set(switch, json!(true)),
        set(switch, json!(false)),
        set(
            "/accounts",
            json!({"strategy": "sticky", "metered_fallback": true}),
        ),
    ] {
        assert_eq!(
            settings.savable(&drafted(json!([refused]))),
            Err(Unsavable::NotHere),
            "{refused}"
        );
    }
    for passes in [
        set("/accounts", json!({"strategy": "sticky"})),
        set("/providers/openai/accounts/metered_fallback", json!(true)),
    ] {
        assert!(
            settings.savable(&drafted(json!([passes]))).is_ok(),
            "{passes}"
        );
    }

    // Once it is stored, a parent may keep it and not drop or change it.
    let mut stored = own();
    stored["accounts"]["metered_fallback"] = json!(true);
    settings.read_again(GENERATION, stored, |_| {});
    let parent = |accounts: Value| settings.savable(&drafted(json!([set("/accounts", accounts)])));
    assert!(parent(json!({"strategy": "sticky", "metered_fallback": true})).is_ok());
    for accounts in [
        json!({"strategy": "sticky"}),
        json!({"strategy": "sticky", "metered_fallback": false}),
    ] {
        assert_eq!(parent(accounts), Err(Unsavable::NotHere));
    }
}

#[test]
fn an_edit_made_elsewhere_and_an_empty_draft_fail() {
    let settings = Settings::read();
    let elsewhere = with(
        &sample(PAGE_CHANGE),
        "/changes/other",
        json!([{"path": "/retention/account_observation_days", "before": 30, "after": 14}]),
    );
    assert_eq!(settings.savable(&page(&elsewhere)), Err(Unsavable::NotHere));
    assert_eq!(
        settings.savable(&page(&sample(PAGE))),
        Err(Unsavable::NotHere)
    );
    assert_eq!(
        settings.savable(&drafted(json!([]))),
        Err(Unsavable::NotHere)
    );
}

#[test]
fn without_the_current_schema_and_user_layer_nothing_can_be_checked_yet() {
    let draft = page(&sample(PAGE_CHANGE));
    let unread = |settings: &Settings, why: &str| {
        assert_eq!(settings.savable(&draft), Err(Unsavable::Unread), "{why}");
        let press = Press::new(&draft, &settings.state, &settings.reads, &settings.names);
        assert_eq!(press.err(), Some(Unsavable::Unread), "{why}");
    };

    let mut settings = Settings::read();
    settings.state.schemas.clear();
    unread(&settings, "no schema");
    let failed = Err("unreadable".into());
    settings.state.schemas.insert("striatum".into(), failed);
    unread(&settings, "a schema that couldn't be read");
    settings
        .state
        .schemas
        .insert("striatum".into(), Ok(schema()));
    assert!(settings.savable(&draft).is_ok());
    settings.watch("newer", None);
    unread(&settings, "a schema the module has replaced");

    unread(&Settings::unread(), "settings never read");
    let mut settings = Settings::read();
    settings
        .reads
        .begin(key(), None, &test_data::registry(), 1)
        .unwrap();
    unread(&settings, "settings being read again");
    settings.read_again(GENERATION + 1, own(), |_| {});
    unread(&settings, "settings of another generation than the draft's");
    let mut settings = Settings::unread();
    settings.read_again(GENERATION, own(), |shown| shown.layers.clear());
    unread(&settings, "a read without this computer's own document");
}
