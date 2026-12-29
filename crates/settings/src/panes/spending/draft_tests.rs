//! Budgets' draft and the editors open on it: rows are written from the
//! saved settings with only the person's periods changed, the two rules are
//! staged together or not at all, and every window sees which input isn't
//! finished.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::day_start::Zones;
use super::draft::{self, Changes, NOT_ADDED};
use super::editors::{Editors, FINISH_ELSEWHERE, OPEN_ELSEWHERE, Refusal, Unresolved};
use super::money::NotAmount;
use super::{Scope, Span, base, not_amount, settings};
use crate::panes::settings::state::SettingsState;
use crate::wire::settings::{
    EditAction, Schema, ShowPair, decode_schema, decode_show, plan_request,
};

/// Two windows, as the app might number them.
const A: u64 = 1;
const B: u64 = 2;

/// The sample Spending page has one rule for what happens at a limit, one
/// object per limit and a map for Alfonsos, projects and sign-ins. It has
/// no sync rule.
fn at_limit_only() -> Value {
    let amount = json!({
        "type": "number", "minimum": 0, "maximum": 1_000_000,
        "x-ck-apply": "live", "x-ck-layers": ["user"]
    });
    let limit = json!({
        "type": "object", "unevaluatedProperties": false,
        "x-ck-apply": "live", "x-ck-layers": ["user"],
        "properties": {"day_usd": amount, "month_usd": amount}
    });
    let map = |title: &str| {
        json!({
            "type": "object", "title": title, "additionalProperties": limit,
            "x-ck-apply": "live", "x-ck-layers": ["user"]
        })
    };
    json!({
        "module_id": settings::MODULE,
        "op": "config.schema",
        "schema_digest": "sha256:spending-scene",
        "schema": {
            "type": "object", "title": "Spending Tracker", "unevaluatedProperties": false,
            "x-ck-apply": "live", "x-ck-layers": ["user"],
            "properties": {
                "spend_limits": {
                    "type": "object", "title": "Spend limits", "unevaluatedProperties": false,
                    "x-ck-apply": "live", "x-ck-layers": ["user"],
                    "properties": {
                        "at_limit": {
                            "type": "string", "enum": ["refuse", "card"], "default": "refuse",
                            "x-ck-apply": "live", "x-ck-layers": ["user"]
                        },
                        "overall": limit,
                        "alfonso_default": limit,
                        "alfonso": map("Fonsos"),
                        "project": map("Projects"),
                        "sign_in": map("Sign-ins")
                    }
                }
            }
        }
    })
}

fn spend_limits(schema: &mut Value) -> &mut Value {
    &mut schema["schema"]["properties"]["spend_limits"]["properties"]
}

/// A synthetic variant with the sync rule declared beside what happens at
/// a limit, taking `choices`.
fn with_sync(mut schema: Value, choices: &[&str]) -> Value {
    schema["schema_digest"] = json!(format!("sha256:sync-{}", choices.join("-")));
    spend_limits(&mut schema)["when_unreachable"] = json!({
        "type": "string", "enum": choices, "default": "keep_going",
        "x-ck-apply": "live", "x-ck-layers": ["user"]
    });
    schema
}

/// A synthetic variant whose maps declare their keys by `pattern` instead
/// of taking any key.
fn with_pattern(mut schema: Value, pattern: &str) -> Value {
    schema["schema_digest"] = json!(format!("sha256:pattern-{pattern}"));
    for name in ["alfonso", "project", "sign_in"] {
        let map = spend_limits(&mut schema)[name].as_object_mut().unwrap();
        let entry = map.remove("additionalProperties").unwrap();
        map.insert("patternProperties".into(), json!({ pattern: entry }));
    }
    schema
}

fn decoded(schema: Value) -> Schema {
    decode_schema(&serde_json::to_vec(&schema).unwrap()).unwrap()
}

fn merge(into: &mut Value, from: &Value) {
    match (into, from) {
        (Value::Object(into), Value::Object(from)) => {
            for (name, value) in from {
                merge(into.entry(name.clone()).or_insert(Value::Null), value);
            }
        }
        (into, from) => *into = from.clone(),
    }
}

/// The user level's settings as read: `user` over the module's `defaults`.
fn pair(generation: u64, user: Value, defaults: Value) -> ShowPair {
    let show = |effective: &Value, layers: Value| {
        decode_show(
            &serde_json::to_vec(&json!({
                "module_id": settings::MODULE, "base_generation": generation,
                "effective": effective, "sources": {}, "layers": layers, "stamped": true
            }))
            .unwrap(),
        )
        .unwrap()
    };
    let mut effective = defaults.clone();
    merge(&mut effective, &user);
    let default_layer = json!({"layer": "default", "document": defaults});
    ShowPair {
        shown: show(
            &effective,
            json!([default_layer, {"layer": "user", "document": user}]),
        ),
        above: show(&defaults, json!([default_layer])),
    }
}

fn state(schema: Value, user: Value, defaults: Value) -> SettingsState {
    let mut state = SettingsState::default();
    crate::panes::settings::state::take_schema(
        &mut state,
        settings::MODULE.into(),
        Ok(decoded(schema)),
    );
    assert!(state.accept_shows(settings::key(), pair(1, user, defaults)));
    state
}

/// The saved settings change, as a newer read says.
fn saved(state: &mut SettingsState, generation: u64, user: Value) {
    assert!(state.accept_shows(settings::key(), pair(generation, user, json!({}))));
}

/// What the draft would send: each path with the object set, or none for a
/// removal.
fn held(state: &SettingsState) -> Vec<(String, Option<Value>)> {
    state
        .drafts
        .get(&settings::key())
        .map(|draft| {
            draft
                .held()
                .iter()
                .map(|edit| {
                    let value = match &edit.action {
                        EditAction::Set(value) => Some(value.clone()),
                        EditAction::Remove => None,
                    };
                    (edit.path.clone(), value)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn object(scope: &Scope) -> String {
    settings::object(scope)
}

fn alfonso(id: &str) -> Scope {
    Scope::Alfonso(id.into())
}

fn project(id: &str) -> Scope {
    Scope::Project(id.into())
}

/// Open a row in `window` and supply only the fields that received input.
fn edit(
    editors: &mut Editors<u64>,
    state: &mut SettingsState,
    window: u64,
    scope: &Scope,
    typed: [Option<&str>; 2],
) -> super::editors::Ticket {
    let ticket = editors.open(window, scope, state).unwrap();
    editors.type_row(window, ticket, state, typed).unwrap();
    ticket
}

fn unresolved(editors: &Editors<u64>, scope: &Scope) -> Option<Unresolved> {
    editors
        .editor(scope)
        .and_then(|editor| editor.unresolved.clone())
}

#[test]
fn first_local_project_change_retains_the_other_shared_limits() {
    let mut schema = at_limit_only();
    spend_limits(&mut schema)["project"]["x-ck-fleet"] = json!(true);
    check_project_change(schema);
    check_project_change(shared_declaration());
}

fn shared_declaration() -> Value {
    use super::media::test_data::{SHARED, json_of};
    json!({"module_id":settings::MODULE, "schema_digest":"sha256:shared", "schema":json_of(SHARED, "schema.json")})
}

fn check_project_change(schema: Value) {
    let mut state = state(schema, json!({}), json!({}));
    let pair = state.show_pairs.get_mut(&settings::key()).unwrap();
    let shared = json!({"spend_limits":{"project":{
        "billing":{"day_usd":10, "month_usd":20},
        "website":{"day_usd":5, "month_usd":12},
        "design":{"day_usd":7, "month_usd":18}
    }}});
    let source = json!({
        "/spend_limits/project/billing/day_usd":"fleet",
        "/spend_limits/project/billing/month_usd":"fleet",
        "/spend_limits/project/website/day_usd":"fleet",
        "/spend_limits/project/website/month_usd":"fleet",
        "/spend_limits/project/design/day_usd":"fleet",
        "/spend_limits/project/design/month_usd":"fleet"
    });
    pair.shown.layers.insert(
        1,
        serde_json::from_value(json!({"layer":"fleet", "document":shared})).unwrap(),
    );
    pair.shown.effective = shared;
    pair.shown.sources = serde_json::from_value(source).unwrap();
    let mut editors = Editors::default();
    assert_eq!(
        editors.seed(&state, &project("billing")),
        Some((Some(1000), Some(2000)))
    );
    let ticket = edit(
        &mut editors,
        &mut state,
        A,
        &project("billing"),
        [Some("15"), None],
    );
    editors.done(A, ticket).unwrap();
    assert_eq!(editors.change_count(&state), 1);
    assert_eq!(
        held(&state),
        [(
            "/spend_limits/project".to_owned(),
            Some(json!({
                "billing":{"day_usd":15, "month_usd":20},
                "website":{"day_usd":5, "month_usd":12},
                "design":{"day_usd":7, "month_usd":18}
            }))
        )]
    );
}

#[test]
fn a_row_keeps_its_other_members_and_never_copies_an_inherited_period() {
    let mut state = state(
        at_limit_only(),
        json!({"spend_limits": {
            "overall": {"day_usd": 10, "note": "kept", "month_usd": 30},
            "at_limit": "refuse"
        }}),
        json!({"spend_limits": {"alfonso_default": {"month_usd": 50}}}),
    );
    let mut editors = Editors::default();
    assert_eq!(
        editors.seed(&state, &Scope::Overall),
        Some((Some(1000), Some(3000)))
    );
    let ticket = edit(
        &mut editors,
        &mut state,
        A,
        &Scope::Overall,
        [Some("20"), Some("30.00")],
    );
    editors.done(A, ticket).unwrap();
    let rows = held(&state);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "/spend_limits/overall");
    // Byte for byte: the unknown member keeps its value and its place.
    assert_eq!(
        serde_json::to_string(rows[0].1.as_ref().unwrap()).unwrap(),
        r#"{"day_usd":20,"note":"kept","month_usd":30}"#
    );
    assert_eq!(editors.change_count(&state), 1);

    // The month every Alfonso takes comes from the module's defaults; a day
    // set beside it is the only member written.
    assert_eq!(
        editors.seed(&state, &Scope::EveryAlfonso),
        Some((None, Some(5000)))
    );
    edit(
        &mut editors,
        &mut state,
        A,
        &Scope::EveryAlfonso,
        [Some("5"), Some("50")],
    );
    assert_eq!(
        held(&state)[1],
        (object(&Scope::EveryAlfonso), Some(json!({"day_usd": 5})))
    );
    assert_eq!(editors.change_count(&state), 2);
    // Only Budgets' own draft holds them, and no map is written whole.
    assert!(state.drafts.keys().all(|key| *key == settings::key()));
    assert!(
        held(&state).iter().all(|(path, _)| [
            object(&Scope::Overall),
            object(&Scope::EveryAlfonso)
        ]
        .contains(path))
    );
}

/// The saved day is $10 and month $30; the person makes the day $20. The
/// saved month then becomes $40. Revising the day writes the new month,
/// never the $30 the draft held.
#[test]
fn an_untouched_period_takes_the_new_saved_value_when_the_row_is_revised() {
    let mut state = state(
        at_limit_only(),
        json!({"spend_limits": {"overall": {"day_usd": 10, "month_usd": 30}}}),
        json!({}),
    );
    let mut editors = Editors::default();
    let ticket = edit(
        &mut editors,
        &mut state,
        A,
        &Scope::Overall,
        [Some("20"), None],
    );
    editors.done(A, ticket).unwrap();
    assert_eq!(
        held(&state),
        [(
            object(&Scope::Overall),
            Some(json!({"day_usd": 20, "month_usd": 30}))
        )]
    );

    saved(
        &mut state,
        2,
        json!({"spend_limits": {"overall": {"day_usd": 10, "month_usd": 40}}}),
    );
    assert_eq!(editors.revisions(&state), [Scope::Overall]);
    assert_eq!(
        editors.changes(&state, &Scope::Overall),
        Some(Changes {
            day: Some(Some(2000)),
            month: None
        })
    );
    // Without the record of what the person changed, the draft's old month
    // would be all there is to open with.
    assert_eq!(
        Editors::<u64>::default().seed(&state, &Scope::Overall),
        Some((Some(2000), Some(3000)))
    );
    assert_eq!(
        editors.seed(&state, &Scope::Overall),
        Some((Some(2000), Some(4000)))
    );

    let ticket = edit(
        &mut editors,
        &mut state,
        A,
        &Scope::Overall,
        [Some("25"), None],
    );
    editors.done(A, ticket).unwrap();
    assert_eq!(
        held(&state),
        [(
            object(&Scope::Overall),
            Some(json!({"day_usd": 25, "month_usd": 40}))
        )]
    );
    assert_eq!(editors.change_count(&state), 1);
    assert!(editors.revisions(&state).is_empty());
}

#[test]
fn emptied_periods_go_back_to_the_default_and_count_each() {
    let mut state = state(
        at_limit_only(),
        json!({"spend_limits": {"alfonso": {
            "own": {"day_usd": 10, "month_usd": 20},
            "noted": {"day_usd": 3, "note": "kept"}
        }}}),
        json!({"spend_limits": {"overall": {"day_usd": 10}}}),
    );
    let mut editors = Editors::default();
    let own = alfonso("own");
    let ticket = edit(&mut editors, &mut state, A, &own, [Some(""), None]);
    assert_eq!(
        held(&state),
        [(object(&own), Some(json!({"month_usd": 20})))]
    );
    assert_eq!(
        editors.change_count(&state),
        1,
        "a return to the default counts"
    );

    editors
        .type_row(A, ticket, &mut state, [Some(""), Some("")])
        .unwrap();
    assert_eq!(held(&state), [(object(&own), None)]);
    assert_eq!(editors.change_count(&state), 2);

    // Emptying a row's only limit keeps the member this app doesn't know.
    let noted = alfonso("noted");
    edit(&mut editors, &mut state, B, &noted, [Some(""), None]);
    assert_eq!(
        held(&state)[1],
        (object(&noted), Some(json!({"note": "kept"})))
    );
    assert_eq!(editors.change_count(&state), 3);

    // A day the user settings only inherit from the module's defaults can't
    // be emptied by an edit to them.
    let before = state.drafts.clone();
    assert_eq!(
        editors.seed(&state, &Scope::Overall),
        Some((Some(1000), None))
    );
    let ticket = editors.open(A, &Scope::Overall, &state).unwrap();
    assert_eq!(
        editors.type_row(A, ticket, &mut state, [Some(""), Some("")]),
        Ok(false)
    );
    assert_eq!(
        unresolved(&editors, &Scope::Overall),
        Some(Unresolved::Unstaged(NOT_ADDED.into()))
    );
    assert_eq!(state.drafts, before);
}

#[test]
fn a_discarded_or_saved_change_is_not_taken_back_by_the_same_bytes() {
    let user = json!({"spend_limits": {"overall": {"day_usd": 10, "month_usd": 30}}});
    let mut state = state(at_limit_only(), user, json!({}));
    let mut editors = Editors::default();
    let key = settings::key();
    let path = object(&Scope::Overall);
    let entry = EditAction::Set(json!({"day_usd": 20, "month_usd": 30}));

    let ticket = edit(
        &mut editors,
        &mut state,
        A,
        &Scope::Overall,
        [Some("20"), None],
    );
    editors.done(A, ticket).unwrap();
    // Discarded: the draft goes, and `Editors::discarded` forgets the
    // person's change.
    state.drafts.remove(&key);
    editors.discarded();
    state.draft_forms(&key).unwrap().stage(&path, entry.clone());
    assert_eq!(held(&state), [(path.clone(), Some(entry_value(&entry)))]);
    assert_eq!(editors.changes(&state, &Scope::Overall), None);
    assert!(editors.revisions(&state).is_empty());

    // A fresh edit after a discard holds only its own period.
    state.drafts.remove(&key);
    let ticket = edit(
        &mut editors,
        &mut state,
        A,
        &Scope::Overall,
        [None, Some("35")],
    );
    editors.done(A, ticket).unwrap();
    assert_eq!(
        held(&state),
        [(path.clone(), Some(json!({"day_usd": 10, "month_usd": 35})))]
    );
    assert_eq!(
        editors.changes(&state, &Scope::Overall),
        Some(Changes {
            day: None,
            month: Some(Some(3500))
        })
    );

    // Saved: the draft no longer holds the entry, so pruning forgets it,
    // and the same bytes held again are not the person's change.
    let saved_entry = EditAction::Set(json!({"day_usd": 10, "month_usd": 35}));
    state.draft_forms(&key).unwrap().revert(&path);
    editors.prune(&state);
    state.draft_forms(&key).unwrap().stage(&path, saved_entry);
    assert_eq!(editors.changes(&state, &Scope::Overall), None);
}

fn entry_value(action: &EditAction) -> Value {
    match action {
        EditAction::Set(value) => value.clone(),
        EditAction::Remove => Value::Null,
    }
}

#[test]
fn an_escaped_id_under_a_key_pattern_is_written_at_its_own_object() {
    let scope = project("a/b~c");
    let user = json!({"spend_limits": {"project": {}}});
    let expected = json!([{
        "layer": "user", "module_id": settings::MODULE,
        "path": "/spend_limits/project/a~1b~0c", "set": {"day_usd": 5}
    }]);
    for schema in [with_pattern(at_limit_only(), "^[a-z/~]+$"), at_limit_only()] {
        let mut state = state(schema, user.clone(), json!({}));
        let mut editors = Editors::default();
        edit(&mut editors, &mut state, A, &scope, [Some("5"), None]);
        let draft = &state.drafts[&settings::key()];
        assert_eq!(
            plan_request(draft.held(), BTreeMap::new())["edits"],
            expected
        );
        assert_eq!(editors.change_count(&state), 1);
    }

    // A key pattern that doesn't take the id refuses the row and leaves no
    // draft behind.
    let mut state = state(with_pattern(at_limit_only(), "^[a-z]+$"), user, json!({}));
    let mut editors = Editors::default();
    edit(&mut editors, &mut state, A, &scope, [Some("5"), None]);
    assert_eq!(
        unresolved(&editors, &scope),
        Some(Unresolved::Unstaged(NOT_ADDED.into()))
    );
    assert!(state.drafts.is_empty());
}

#[test]
fn the_first_budget_under_an_empty_map_writes_only_its_own_row() {
    for user in [
        json!({"spend_limits": {"project": {}}}),
        json!({"spend_limits": {}}),
        json!({}),
    ] {
        let mut state = state(at_limit_only(), user, json!({}));
        let mut editors = Editors::default();
        let scope = project("p1");
        assert_eq!(editors.seed(&state, &scope), Some((None, None)));
        edit(&mut editors, &mut state, A, &scope, [None, Some("12.5")]);
        assert_eq!(
            held(&state),
            [(object(&scope), Some(json!({"month_usd": 12.5})))]
        );
        assert_eq!(editors.change_count(&state), 1);
    }
}

#[test]
fn a_saved_row_that_is_not_an_object_is_never_replaced() {
    let mut state = state(
        at_limit_only(),
        json!({"spend_limits": {"overall": "off"}}),
        json!({}),
    );
    let mut editors = Editors::default();
    edit(
        &mut editors,
        &mut state,
        A,
        &Scope::Overall,
        [Some("5"), None],
    );
    assert_eq!(
        unresolved(&editors, &Scope::Overall),
        Some(Unresolved::Unstaged(NOT_ADDED.into()))
    );
    assert!(state.drafts.is_empty());
}

#[test]
fn a_refused_amount_keeps_the_last_entry_out_of_review_until_fixed_or_put_back() {
    let mut schema = at_limit_only();
    spend_limits(&mut schema)["overall"]["properties"]["day_usd"]["maximum"] = json!(100);
    let mut state = state(schema, json!({}), json!({}));
    let mut editors = Editors::default();
    let ticket = edit(
        &mut editors,
        &mut state,
        A,
        &Scope::Overall,
        [Some("50"), None],
    );
    let fifty = held(&state);
    assert_eq!(
        fifty,
        [(object(&Scope::Overall), Some(json!({"day_usd": 50})))]
    );

    assert_eq!(
        editors.type_row(A, ticket, &mut state, [Some("150"), None]),
        Ok(false)
    );
    let Some(Unresolved::Unstaged(why)) = unresolved(&editors, &Scope::Overall) else {
        panic!("the refused amount is unresolved");
    };
    assert_ne!(why, NOT_ADDED, "the settings' own reason");
    assert_eq!(held(&state), fifty);
    assert_eq!(editors.review_blocked(), Some(why.clone()));
    assert_eq!(editors.done(A, ticket), Err(Refusal::Blocked(why)));

    // Escape puts back the row as the editor found it: nothing held.
    assert_eq!(editors.close(A, ticket, &mut state), Ok(true));
    assert!(held(&state).is_empty());
    assert_eq!(editors.review_blocked(), None);
}

#[test]
fn a_row_is_open_in_one_window_and_unfinished_input_holds_every_window() {
    let user = json!({"spend_limits": {"overall": {"day_usd": 10, "month_usd": 30}}});
    let mut state = state(at_limit_only(), user, json!({}));
    let mut editors = Editors::default();
    let a = editors.open(A, &Scope::Overall, &state).unwrap();
    assert_eq!(editors.open(A, &Scope::Overall, &state), Ok(a));
    assert_eq!(
        editors.open(B, &Scope::Overall, &state),
        Err(Refusal::Blocked(OPEN_ELSEWHERE.into()))
    );
    let b = editors.open(B, &project("p"), &state).unwrap();
    assert_eq!(
        editors.type_row(B, a, &mut state, [Some("1"), None]),
        Err(Refusal::Stale),
        "a ticket from another window"
    );

    editors
        .type_row(A, a, &mut state, [Some("20"), None])
        .unwrap();
    let twenty = held(&state);
    editors
        .type_row(A, a, &mut state, [Some("2x"), None])
        .unwrap();
    let malformed = Unresolved::Malformed {
        span: Span::Day,
        why: NotAmount::Unreadable,
    };
    assert_eq!(unresolved(&editors, &Scope::Overall), Some(malformed));
    assert_eq!(
        held(&state),
        twenty,
        "typing that isn't an amount writes nothing"
    );
    assert_eq!(
        editors.review_blocked(),
        Some(not_amount(NotAmount::Unreadable))
    );
    assert_eq!(editors.discard_blocked(B), Some(FINISH_ELSEWHERE));
    assert_eq!(editors.discard_blocked(A), None);
    assert!(!editors.reserved(), "no review while input is unfinished");
    assert!(editors.editor(&project("p")).is_some());

    // Another writer changes the row: Escape never puts back over it.
    let newer = EditAction::Set(json!({"day_usd": 25, "month_usd": 30}));
    state
        .draft_forms(&settings::key())
        .unwrap()
        .stage(&object(&Scope::Overall), newer.clone());
    assert_eq!(editors.close(A, a, &mut state), Ok(false));
    assert_eq!(
        held(&state),
        [(object(&Scope::Overall), Some(entry_value(&newer)))]
    );

    // Closing a window: its valid entry stays, its unfinished one is put
    // back, and its rules dialog closes without staging.
    editors
        .type_row(B, b, &mut state, [Some("7"), None])
        .unwrap();
    let a = editors.open(B, &Scope::Overall, &state).unwrap();
    editors
        .type_row(B, a, &mut state, [Some("x"), None])
        .unwrap();
    editors.open_rules(B, &state, false).unwrap();
    let rules = editors.rules().unwrap().ticket;
    editors.pick(B, rules, settings::AT_LIMIT, "card").unwrap();
    assert_eq!(editors.discard_blocked(A), Some(FINISH_ELSEWHERE));
    assert!(!editors.close_window(B, &mut state));
    assert_eq!(editors.editors().count(), 0);
    assert!(editors.rules().is_none());
    assert_eq!(
        held(&state),
        [
            (object(&Scope::Overall), Some(entry_value(&newer))),
            (object(&project("p")), Some(json!({"day_usd": 7})))
        ]
    );
}

#[test]
fn a_review_closes_valid_editors_and_escape_never_puts_back_what_it_replaced() {
    let user = json!({"spend_limits": {"overall": {"day_usd": 10, "month_usd": 30}}});
    let mut state = state(at_limit_only(), user, json!({}));
    let mut editors = Editors::default();
    let path = object(&Scope::Overall);
    let a = edit(
        &mut editors,
        &mut state,
        A,
        &Scope::Overall,
        [Some("20"), None],
    );
    let twenty = held(&state);
    assert!(editors.reserved());
    assert!(editors.editor(&Scope::Overall).is_none());
    assert_eq!(held(&state), twenty);
    assert_eq!(
        editors.close(A, a, &mut state),
        Err(Refusal::Stale),
        "the queued Escape"
    );

    // Back from the review: a fresh editor starts from $20, and Escape
    // after a typo leaves $20, never the $10 the first editor found.
    let a = edit(
        &mut editors,
        &mut state,
        A,
        &Scope::Overall,
        [Some("2x"), None],
    );
    assert_eq!(editors.close(A, a, &mut state), Ok(false));
    assert_eq!(held(&state), twenty);

    // Saved: the same steps put nothing back into the draft.
    state.draft_forms(&settings::key()).unwrap().revert(&path);
    state.drafts.clear();
    saved(
        &mut state,
        2,
        json!({"spend_limits": {"overall": {"day_usd": 20, "month_usd": 30}}}),
    );
    editors.prune(&state);
    assert_eq!(
        editors.seed(&state, &Scope::Overall),
        Some((Some(2000), Some(3000)))
    );
    let a = edit(
        &mut editors,
        &mut state,
        A,
        &Scope::Overall,
        [Some("2x"), None],
    );
    assert_eq!(editors.close(A, a, &mut state), Ok(false));
    assert!(state.drafts.is_empty());
}

fn two_rules() -> Value {
    with_sync(at_limit_only(), &["keep_going", "stop"])
}

#[test]
fn the_sync_rule_needs_another_computer_and_settings_that_take_both_choices() {
    let user = json!({"spend_limits": {"at_limit": "refuse"}});
    let offered = |schema: Value, second: bool| {
        let state = state(schema, user.clone(), json!({}));
        let mut editors = Editors::<u64>::default();
        editors.open_rules(A, &state, second).unwrap();
        let dialog = editors.rules().unwrap();
        (dialog.at_limit.editable, dialog.when_unreachable.is_some())
    };
    // The scenes' schema declares no sync rule, even with another computer.
    assert_eq!(offered(at_limit_only(), true), (true, false));
    assert_eq!(offered(two_rules(), false), (true, false));
    assert_eq!(offered(two_rules(), true), (true, true));
    assert_eq!(
        offered(with_sync(at_limit_only(), &["keep_going"]), true),
        (true, false)
    );

    // A schema without what happens at a limit permits no edit to it; the
    // saved choice still shows.
    let mut undeclared = two_rules();
    spend_limits(&mut undeclared)
        .as_object_mut()
        .unwrap()
        .remove("at_limit");
    let mut state = state(undeclared, user.clone(), json!({}));
    let mut editors = Editors::default();
    let ticket = editors.open_rules(A, &state, true).unwrap();
    let dialog = editors.rules().unwrap();
    assert!(!dialog.at_limit.editable);
    assert_eq!(dialog.at_limit.opened.as_deref(), Some("refuse"));
    assert_eq!(
        editors.pick(A, ticket, settings::AT_LIMIT, "card"),
        Err(Refusal::Blocked(NOT_ADDED.into()))
    );
    assert_eq!(
        editors.pick(A, ticket, settings::WHEN_UNREACHABLE, "later"),
        Err(Refusal::Blocked(NOT_ADDED.into()))
    );
    assert_eq!(editors.rules_done(A, ticket, &mut state), Ok(false));
    assert!(state.drafts.is_empty());

    // Unread settings open no dialog.
    let mut unread = SettingsState::default();
    crate::panes::settings::state::take_schema(
        &mut unread,
        settings::MODULE.into(),
        Ok(decoded(two_rules())),
    );
    assert_eq!(
        Editors::<u64>::default().open_rules(A, &unread, true),
        Err(Refusal::Blocked(base::BASE_UNREAD.into()))
    );
}

#[test]
fn rules_done_stages_only_the_changed_choices_all_or_none() {
    let user = json!({"spend_limits": {
        "at_limit": "maybe", "when_unreachable": "keep_going",
        "overall": {"day_usd": 10}
    }});
    let mut state = state(two_rules(), user, json!({}));
    let mut editors = Editors::default();
    let row = edit(
        &mut editors,
        &mut state,
        A,
        &Scope::Overall,
        [Some("20"), None],
    );

    // Accepted unchanged: no edit. An unknown saved word stays as written.
    let ticket = editors.open_rules(B, &state, true).unwrap();
    assert_eq!(
        editors.rules().unwrap().at_limit.opened.as_deref(),
        Some("maybe")
    );
    let before = state.drafts.clone();
    assert_eq!(editors.rules_done(B, ticket, &mut state), Ok(false));
    assert_eq!(state.drafts, before);
    assert_eq!(
        editors.rules_done(B, ticket, &mut state),
        Err(Refusal::Stale)
    );

    // Cancel leaves the draft.
    let ticket = editors.open_rules(B, &state, true).unwrap();
    assert_eq!(
        editors.open_rules(A, &state, true),
        Err(Refusal::Blocked(OPEN_ELSEWHERE.into()))
    );
    editors.pick(B, ticket, settings::AT_LIMIT, "card").unwrap();
    assert_eq!(editors.review_blocked(), Some(FINISH_ELSEWHERE.into()));
    editors.cancel_rules(B, ticket).unwrap();
    assert_eq!(state.drafts, before);

    // Only the sync rule changes: the unknown word is left alone, and the
    // other window's row and editor are untouched.
    let ticket = editors.open_rules(B, &state, true).unwrap();
    editors
        .pick(B, ticket, settings::WHEN_UNREACHABLE, "stop")
        .unwrap();
    assert_eq!(editors.rules_done(B, ticket, &mut state), Ok(true));
    assert_eq!(
        held(&state),
        [
            (object(&Scope::Overall), Some(json!({"day_usd": 20}))),
            (settings::WHEN_UNREACHABLE.into(), Some(json!("stop")))
        ]
    );
    assert_eq!(editors.editor(&Scope::Overall).unwrap().ticket, row);
    assert_eq!(editors.change_count(&state), 2);

    // The dialog opens with the draft's choice; going back to the saved
    // one takes the draft's change out.
    let ticket = editors.open_rules(B, &state, true).unwrap();
    let dialog = editors.rules().unwrap();
    assert_eq!(
        dialog.when_unreachable.as_ref().unwrap().opened.as_deref(),
        Some("stop")
    );
    editors
        .pick(B, ticket, settings::WHEN_UNREACHABLE, "keep_going")
        .unwrap();
    editors.pick(B, ticket, settings::AT_LIMIT, "card").unwrap();
    assert_eq!(editors.rules_done(B, ticket, &mut state), Ok(true));
    assert_eq!(
        held(&state),
        [
            (object(&Scope::Overall), Some(json!({"day_usd": 20}))),
            (settings::AT_LIMIT.into(), Some(json!("card")))
        ]
    );
    assert_eq!(editors.change_count(&state), 2);

    // The second of two changes fails: the settings stop taking "stop",
    // which the dialog finds before it stages anything. It stays open.
    let ticket = editors.open_rules(B, &state, true).unwrap();
    editors
        .pick(B, ticket, settings::AT_LIMIT, "refuse")
        .unwrap();
    editors
        .pick(B, ticket, settings::WHEN_UNREACHABLE, "stop")
        .unwrap();
    let mut narrower = with_sync(at_limit_only(), &["keep_going"]);
    spend_limits(&mut narrower)["when_unreachable"]["enum"] = json!(["keep_going", "later"]);
    crate::panes::settings::state::take_schema(
        &mut state,
        settings::MODULE.into(),
        Ok(decoded(narrower)),
    );
    let before = state.drafts.clone();
    assert!(matches!(
        editors.rules_done(B, ticket, &mut state),
        Err(Refusal::Blocked(_))
    ));
    assert_eq!(state.drafts, before);
    assert!(editors.rules().is_some());
    // Staging the pair itself is all or none too: the first change is
    // taken back when the second breaks a rule.
    let pair = [
        (
            settings::AT_LIMIT.to_owned(),
            Some(EditAction::Set(json!("refuse"))),
        ),
        (
            settings::WHEN_UNREACHABLE.to_owned(),
            Some(EditAction::Set(json!("stop"))),
        ),
    ];
    assert!(draft::stage_all(&mut state, &pair).is_err());
    assert_eq!(state.drafts, before);

    // A discard in another window makes the dialog's queued Done do nothing.
    editors.discarded();
    assert_eq!(
        editors.rules_done(B, ticket, &mut state),
        Err(Refusal::Stale)
    );
    assert_eq!(state.drafts, before);
}

/// The saved limits as reported by a settings refresh, in dollars.
fn overall(day: u64, month: u64) -> Value {
    json!({"spend_limits": {"overall": {"day_usd": day, "month_usd": month}}})
}

fn overall_state() -> SettingsState {
    state(at_limit_only(), overall(10, 30), json!({}))
}

#[test]
fn unmarked_time_zone_preserves_local_edits() {
    fn remove_marks(v: &mut Value) -> usize {
        match v {
            Value::Object(map) => {
                usize::from(map.remove("x-ck-fleet") == Some(json!(true)))
                    + map.values_mut().map(remove_marks).sum::<usize>()
            }
            Value::Array(values) => values.iter_mut().map(remove_marks).sum(),
            _ => 0,
        }
    }
    let mut declaration = shared_declaration();
    assert_eq!(remove_marks(&mut declaration["schema"]), 11);
    declaration["schema_digest"] = json!("sha256:unmarked");
    for zone in [None, Some("Europe/Madrid")] {
        let mut user = overall(10, 30);
        if let Some(zone) = zone {
            user["spend_limits"]["time_zone"] = json!(zone);
        }
        let mut s = state(declaration.clone(), user, json!({}));
        let mut ed = Editors::default();
        assert_eq!(ed.seed(&s, &Scope::Overall), Some((Some(1000), Some(3000))));
        let ticket = edit(&mut ed, &mut s, A, &Scope::Overall, [Some("25"), None]);
        ed.done(A, ticket).unwrap();
        assert_eq!(held(&s), overall_held(25, 30));
        assert_eq!(ed.change_count(&s), 1);
    }
}

#[test]
fn fleet_totals_keep_the_reported_period_and_time_zone_of_each_computer() {
    use super::media::test_data::published;
    use crate::wire::spend_limits::{Sent, status_reply};
    let pack = (
        "budget-fleet-v1.3",
        "252af76a0a7d427dee8119067274e3004d57c3155893b3cce092e585e66c8dee",
    );
    for (name, day, month) in [
        ("local", 7, 7),
        ("in-period", 11, 11),
        ("limits-differ", 11, 11),
        ("stale-rollover", 0, 9),
        ("shared-zone", 5, 5),
        ("zone-mismatch", 5, 5),
    ] {
        let bytes = published(pack, &format!("status-{name}.reply.json"));
        let (status, notes) = status_reply(&bytes).unwrap();
        assert!(notes.is_empty(), "{name} {notes:?}");
        assert_eq!(
            status.overall.day.unwrap().counted_nanos(),
            day * 1_000_000_000u64,
            "{name}"
        );
        assert_eq!(
            status.overall.month.unwrap().counted_nanos(),
            month * 1_000_000_000u64,
            "{name}"
        );
        if name == "zone-mismatch" {
            let Sent::Read(rows) = status.fleet.computers else {
                panic!("no computers")
            };
            assert_eq!(rows.len(), 3);
            assert_eq!(rows[2].limits_match, Some(false));
            assert_eq!(
                rows.iter()
                    .map(|r| r.time_zone.as_deref())
                    .collect::<Vec<_>>(),
                [
                    Some("Europe/Madrid"),
                    Some("Europe/Madrid"),
                    Some("America/New_York")
                ]
            );
            let Sent::Read(by_computer) = status.fleet.day else {
                panic!("no breakdown")
            };
            assert_eq!(by_computer.reports.len(), 2);
            assert!(
                !by_computer
                    .reports
                    .contains_key(rows[2].id.as_ref().unwrap())
            );
        }
    }
}

#[test]
fn a_refreshed_month_is_not_a_keystroke_when_the_next_day_edit_arrives() {
    let mut state = overall_state();
    let mut editors = Editors::default();
    let ticket = edit(
        &mut editors,
        &mut state,
        A,
        &Scope::Overall,
        [Some("20"), None],
    );
    saved(&mut state, 2, overall(10, 40));
    // The window redraws the untouched month. Another read arrives before
    // the next day keystroke. The month is still not part of this edit.
    assert_eq!(
        editors.seed(&state, &Scope::Overall),
        Some((Some(2000), Some(4000)))
    );
    saved(&mut state, 3, overall(10, 50));
    editors
        .type_row(A, ticket, &mut state, [Some("25"), None])
        .unwrap();
    assert_eq!(held(&state), overall_held(25, 50));
    assert_eq!(editors.change_count(&state), 1);
}

#[test]
fn typing_the_original_month_after_a_refresh_is_a_real_change() {
    let mut state = overall_state();
    let mut editors = Editors::default();
    let ticket = editors.open(A, &Scope::Overall, &state).unwrap();
    saved(&mut state, 2, overall(10, 40));
    assert_eq!(
        editors.seed(&state, &Scope::Overall),
        Some((Some(1000), Some(4000)))
    );
    editors
        .type_row(A, ticket, &mut state, [None, Some("3")])
        .unwrap();
    assert_eq!(held(&state), overall_held(10, 3));
    editors
        .type_row(A, ticket, &mut state, [None, Some("30")])
        .unwrap();
    assert_eq!(held(&state), overall_held(10, 30));
    assert_eq!(editors.change_count(&state), 1);
}

fn overall_held(day: u64, month: u64) -> Vec<(String, Option<Value>)> {
    vec![(
        object(&Scope::Overall),
        Some(json!({"day_usd": day, "month_usd": month})),
    )]
}

#[test]
fn an_open_editor_keeps_the_typed_period_and_takes_the_fresh_saved_one() {
    // The same read replaced in place, and a newer one.
    for generation in [1, 2] {
        let mut state = state(at_limit_only(), overall(10, 30), json!({}));
        let mut editors = Editors::default();
        let ticket = edit(
            &mut editors,
            &mut state,
            A,
            &Scope::Overall,
            [Some("20"), None],
        );
        assert_eq!(held(&state), overall_held(20, 30));
        saved(&mut state, generation, overall(10, 40));
        // The held row now needs revising, and only the day is the
        // person's.
        assert_eq!(editors.revisions(&state), [Scope::Overall]);
        assert_eq!(
            editors.change_count(&state),
            1,
            "the stale month isn't the person's"
        );
        // The month field still shows the $30 it opened with.
        editors
            .type_row(A, ticket, &mut state, [Some("25"), None])
            .unwrap();
        assert_eq!(
            held(&state),
            overall_held(25, 40),
            "generation {generation}"
        );
        assert!(editors.revisions(&state).is_empty());
        assert_eq!(editors.change_count(&state), 1);
    }
}

#[test]
fn an_open_editor_follows_any_period_it_left_alone() {
    // The other way round: the month typed, the day saved anew.
    let mut state = overall_state();
    let mut editors = Editors::default();
    let ticket = edit(
        &mut editors,
        &mut state,
        A,
        &Scope::Overall,
        [None, Some("35")],
    );
    saved(&mut state, 2, overall(15, 30));
    editors
        .type_row(A, ticket, &mut state, [None, Some("36")])
        .unwrap();
    assert_eq!(held(&state), overall_held(15, 36));

    // The first edit comes after the saved month changed.
    let mut state = overall_state();
    let mut editors = Editors::default();
    let ticket = editors.open(A, &Scope::Overall, &state).unwrap();
    saved(&mut state, 1, overall(10, 40));
    editors
        .type_row(A, ticket, &mut state, [Some("20"), None])
        .unwrap();
    assert_eq!(held(&state), overall_held(20, 40));

    // Text that isn't an amount in between changes nothing about which
    // period is the person's, and the existing draft waits for revising.
    let mut state = overall_state();
    let mut editors = Editors::default();
    let ticket = edit(
        &mut editors,
        &mut state,
        A,
        &Scope::Overall,
        [Some("20"), None],
    );
    saved(&mut state, 2, overall(10, 40));
    editors
        .type_row(A, ticket, &mut state, [Some("2x"), None])
        .unwrap();
    assert_eq!(held(&state), overall_held(20, 30));
    assert_eq!(editors.revisions(&state), [Scope::Overall]);
    editors
        .type_row(A, ticket, &mut state, [Some("25"), None])
        .unwrap();
    assert_eq!(held(&state), overall_held(25, 40));
    assert!(editors.revisions(&state).is_empty());

    // Both periods changed on purpose are both the person's; one typed to
    // the fresh saved value is no change.
    let mut state = overall_state();
    let mut editors = Editors::default();
    let ticket = editors.open(A, &Scope::Overall, &state).unwrap();
    saved(&mut state, 2, overall(10, 40));
    editors
        .type_row(A, ticket, &mut state, [Some("25"), Some("45")])
        .unwrap();
    assert_eq!(held(&state), overall_held(25, 45));
    assert_eq!(editors.change_count(&state), 2);
    editors
        .type_row(A, ticket, &mut state, [Some("25"), Some("40")])
        .unwrap();
    assert_eq!(held(&state), overall_held(25, 40));
    assert_eq!(editors.change_count(&state), 1);
}

#[test]
fn rules_done_stages_nothing_once_the_settings_stop_taking_both_choices() {
    let user = json!({"spend_limits": {"when_unreachable": "keep_going"}});
    let mut state = state(two_rules(), user, json!({}));
    let mut editors = Editors::default();
    edit(
        &mut editors,
        &mut state,
        A,
        &Scope::Overall,
        [Some("20"), None],
    );
    let ticket = editors.open_rules(B, &state, true).unwrap();
    editors.pick(B, ticket, settings::AT_LIMIT, "card").unwrap();
    editors
        .pick(B, ticket, settings::WHEN_UNREACHABLE, "stop")
        .unwrap();
    // "stop" still validates, but "keep_going" is gone.
    crate::panes::settings::state::take_schema(
        &mut state,
        settings::MODULE.into(),
        Ok(decoded(with_sync(at_limit_only(), &["later", "stop"]))),
    );
    let before = state.drafts.clone();
    assert_eq!(
        editors.rules_done(B, ticket, &mut state),
        Err(Refusal::Blocked(NOT_ADDED.into()))
    );
    assert_eq!(state.drafts, before);
    assert!(editors.rules().is_some());
}

/// $20 is typed, then "20x"; the settings then refuse $20 for a while, so
/// the draft holds it only as a candidate outside the plan. Closing the
/// window must drop the $20 even if the old rules return. The other
/// window's $5 entry must survive both changes.
#[test]
fn closing_puts_back_a_row_whose_entry_the_settings_refuse_for_now() {
    let mut state = state(at_limit_only(), json!({}), json!({}));
    let mut editors = Editors::default();
    let a = edit(
        &mut editors,
        &mut state,
        A,
        &Scope::Overall,
        [Some("20"), None],
    );
    edit(
        &mut editors,
        &mut state,
        B,
        &project("p"),
        [Some("5"), None],
    );
    editors
        .type_row(A, a, &mut state, [Some("20x"), None])
        .unwrap();

    let mut stricter = at_limit_only();
    stricter["schema_digest"] = json!("sha256:stricter");
    spend_limits(&mut stricter)["overall"]["properties"]["day_usd"]["maximum"] = json!(10);
    crate::panes::settings::state::take_schema(
        &mut state,
        settings::MODULE.into(),
        Ok(decoded(stricter)),
    );
    let five = vec![(object(&project("p")), Some(json!({"day_usd": 5})))];
    assert_eq!(held(&state), five, "$20 waits outside the plan");

    assert!(editors.close_window(A, &mut state));
    crate::panes::settings::state::take_schema(
        &mut state,
        settings::MODULE.into(),
        Ok(decoded(at_limit_only())),
    );
    assert_eq!(held(&state), five);
    assert_eq!(
        state.drafts[&settings::key()].issues().len(),
        0,
        "nothing of the row is left"
    );
}

/// A newer candidate at the row, even one outside the plan, is never
/// overwritten when an editor puts back the entry it found.
#[test]
fn closing_never_puts_back_over_a_newer_candidate() {
    let mut state = state(at_limit_only(), overall(10, 30), json!({}));
    let mut editors = Editors::default();
    let a = edit(
        &mut editors,
        &mut state,
        A,
        &Scope::Overall,
        [Some("20"), None],
    );
    editors
        .type_row(A, a, &mut state, [Some("20x"), Some("30")])
        .unwrap();
    let newer = json!({"day_usd": 2_000_000, "month_usd": 30});
    state
        .draft_forms(&settings::key())
        .unwrap()
        .stage(&object(&Scope::Overall), EditAction::Set(newer.clone()));
    assert!(held(&state).is_empty(), "the newer value breaks a rule");
    assert_eq!(editors.close(A, a, &mut state), Ok(false));
    let draft = &state.drafts[&settings::key()];
    assert!(draft.issues().contains_key(&object(&Scope::Overall)));
}

/// Review lists each value the draft changes on its own, from the saved
/// settings to the draft: both periods of a row, a period going back to the
/// default with what that is, and a rule by its choice's title. The bar
/// pinned under the list counts the same values.
#[test]
fn review_lists_each_changed_value_from_the_saved_settings() {
    use super::review::{self, Field};
    let mut state = state(
        with_sync(at_limit_only(), &["keep_going", "stop"]),
        json!({"spend_limits": {
            "overall": {"day_usd": 12, "month_usd": 30},
            "alfonso_default": {"day_usd": 8},
            "alfonso": {"own": {"day_usd": 5, "month_usd": 25}},
            "at_limit": "later"
        }}),
        json!({}),
    );
    let mut editors = Editors::default();
    edit(
        &mut editors,
        &mut state,
        A,
        &Scope::Overall,
        [Some("20"), Some("40")],
    );
    edit(
        &mut editors,
        &mut state,
        B,
        &alfonso("own"),
        [Some(""), None],
    );
    let rules = editors.open_rules(A, &state, true).unwrap();
    editors.pick(A, rules, settings::AT_LIMIT, "card").unwrap();
    editors
        .pick(A, rules, settings::WHEN_UNREACHABLE, "stop")
        .unwrap();
    assert_eq!(editors.rules_done(A, rules, &mut state), Ok(true));
    let listed: Vec<(Field, String, String)> = review::changes(&state, &editors)
        .into_iter()
        .map(|change| (change.field, change.current, change.new))
        .collect();
    let words = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    let expected = [
        (
            Field::AtLimit,
            words(review::UNRECOGNIZED, review::ASK_FIRST),
        ),
        (
            Field::WhenUnreachable,
            words(review::KEEP_GOING, review::STOP_PAID_WORK),
        ),
        (
            Field::Period(Span::Day),
            words("$5.00", "Use the default \u{b7} $8.00"),
        ),
        (Field::Period(Span::Day), words("$12.00", "$20.00")),
        (Field::Period(Span::Month), words("$30.00", "$40.00")),
    ];
    for (field, (current, new)) in expected {
        assert!(
            listed.contains(&(field, current.clone(), new.clone())),
            "{field:?} {current} -> {new} in {listed:?}"
        );
    }
    assert_eq!(listed.len(), 5);
    assert_eq!(editors.change_count(&state), listed.len());
    assert_eq!(review::title(listed.len()), "Review 5 changes");
    assert_eq!(review::unsaved(1), "1 unsaved change");
    let one = review::changes(&state, &editors)
        .into_iter()
        .find(|change| change.scope == Some(Scope::Overall))
        .unwrap();
    assert_eq!(
        one.line("All paid usage"),
        "All paid usage \u{b7} Daily limit: $12.00 \u{2192} $20.00"
    );
}

/// A removed limit with nothing to inherit is No limit, and an Alfonso's
/// period goes back to a default that has none.
#[test]
fn review_says_no_limit_and_a_default_with_none() {
    use super::review;
    let mut state = state(
        at_limit_only(),
        json!({"spend_limits": {
            "project": {"p": {"day_usd": 3}},
            "alfonso": {"own": {"month_usd": 25}}
        }}),
        json!({}),
    );
    let mut editors = Editors::default();
    edit(&mut editors, &mut state, A, &project("p"), [Some(""), None]);
    edit(
        &mut editors,
        &mut state,
        A,
        &alfonso("own"),
        [None, Some("")],
    );
    let news: Vec<String> = review::changes(&state, &editors)
        .into_iter()
        .map(|change| change.new)
        .collect();
    assert!(news.contains(&review::NO_LIMIT.to_owned()), "{news:?}");
    assert!(
        news.contains(&"Use the default \u{b7} No limit".to_owned()),
        "{news:?}"
    );
}

/// The settings of a computer that all computers' `shared` zone reaches, with
/// `own` in its own settings.
fn zoned(shared: Option<&str>, own: Option<&str>) -> SettingsState {
    let mut schema = at_limit_only();
    schema["schema_digest"] = json!("sha256:zone");
    spend_limits(&mut schema)["time_zone"] = json!({
        "type": "string", "x-ck-apply": "live", "x-ck-layers": ["user"],
        "x-ck-required": false, "x-ck-fleet": true
    });
    let document = |zone: Option<&str>| match zone {
        Some(zone) => json!({"spend_limits": {"time_zone": zone}}),
        None => json!({}),
    };
    let show = |counts: Option<&str>, source: &str, through: Value, user: Value| {
        let mut layers = vec![
            json!({"layer": "default", "document": {}}),
            json!({"layer": "fleet", "document": document(shared)}),
        ];
        layers.extend((!user.is_null()).then(|| json!({"layer": "user", "document": user})));
        let sources = match counts {
            Some(_) => json!({settings::TIME_ZONE: source}),
            None => json!({}),
        };
        let mut show = json!({
            "module_id": settings::MODULE, "base_generation": 1, "effective": document(counts),
            "sources": sources, "layers": layers, "stamped": true
        });
        if !through.is_null() {
            show["through"] = through;
        }
        decode_show(&serde_json::to_vec(&show).unwrap()).unwrap()
    };
    let here = if own.is_some() { "user" } else { "fleet" };
    let mut state = SettingsState::default();
    crate::panes::settings::state::take_schema(
        &mut state,
        settings::MODULE.into(),
        Ok(decoded(schema)),
    );
    let pair = ShowPair {
        shown: show(own.or(shared), here, Value::Null, document(own)),
        above: show(shared, "fleet", json!("fleet"), Value::Null),
    };
    assert!(state.accept_shows(settings::key(), pair));
    state
}

#[test]
fn a_zone_of_this_computers_own_is_only_taken_out_and_only_for_the_shared_one() {
    let (madrid, london) = (Some("Europe/Madrid"), Some("Europe/London"));
    let shown = Zones {
        shared: madrid.map(str::to_owned),
        local: london.map(str::to_owned),
    };
    let mut state = zoned(madrid, london);
    assert_eq!(draft::use_shared_zone(&mut state, &shown), Ok(true));
    assert_eq!(held(&state), [(settings::TIME_ZONE.to_owned(), None)]);

    // Another zone than the person saw, no zone of its own, and none shared.
    for (shared, own) in [(Some("Asia/Tokyo"), london), (madrid, None), (None, london)] {
        let mut state = zoned(shared, own);
        let now = Zones {
            shared: shared.map(str::to_owned),
            local: own.map(str::to_owned),
        };
        assert!(draft::use_shared_zone(&mut state, &shown).is_err());
        if now.own().is_none() {
            assert!(draft::use_shared_zone(&mut state, &now).is_err());
        }
        assert!(held(&state).is_empty());
    }

    // Budgets sets no zone for one computer alone.
    let mut state = zoned(madrid, None);
    let key = settings::key();
    let mut forms = state.draft_forms(&key).unwrap();
    assert!(!forms.stage(settings::TIME_ZONE, EditAction::Set(json!("Asia/Tokyo"))));
    assert!(held(&state).is_empty());
}
