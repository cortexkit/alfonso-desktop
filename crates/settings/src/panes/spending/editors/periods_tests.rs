//! Rows whose daily and monthly limits the settings schema shares one by
//! one: each period the person changes is its own edit, the other period
//! stays shared or local as it is, emptying a period never means Use
//! shared, and Use shared is an explicit action that first previews the
//! shared amount it brings back.

use serde_json::{Map, Value, json};

use crate::panes::settings::state::SettingsState;
use crate::panes::settings::words::PLAN_BASE_CHANGED;
use crate::panes::spending::draft::{self, NOT_ADDED};
use crate::panes::spending::editors::{Editors, OPEN_ELSEWHERE, Refusal, Unresolved};
use crate::panes::spending::media::test_data;
use crate::panes::spending::review::{self, Field};
use crate::panes::spending::{Scope, Span, money, settings};
use crate::wire::settings::{EditAction, Schema, ShowPair, decode_show};

const A: u64 = 1;
const B: u64 = 2;

/// The two rows whose periods can be shared one by one, with their object's
/// name under `/spend_limits`.
fn rows() -> [(Scope, &'static str); 2] {
    [
        (Scope::Overall, "overall"),
        (Scope::EveryAlfonso, "alfonso_default"),
    ]
}

fn name(span: Span) -> &'static str {
    match span {
        Span::Day => settings::DAY,
        Span::Month => settings::MONTH,
    }
}

fn other(span: Span) -> Span {
    match span {
        Span::Day => Span::Month,
        Span::Month => Span::Day,
    }
}

/// The Spending Tracker's published schema, changed by `change` under
/// `/spend_limits`.
fn schema_with(change: impl Fn(&mut Value)) -> Schema {
    let mut schema = test_data::declared();
    change(&mut schema["properties"]["spend_limits"]);
    test_data::schema_of(schema, "test-periods")
}

fn mark(limits: &mut Value, row: &str, period: &str) {
    let leaf = &mut limits["properties"][row]["properties"][period];
    assert_eq!(leaf["x-ck-required"], false);
    leaf["x-ck-fleet"] = json!(true);
}

/// Both periods of both rows marked as shared, one by one.
fn split() -> Schema {
    schema_with(|limits| {
        for (_, row) in rows() {
            for period in [settings::DAY, settings::MONTH] {
                mark(limits, row, period);
            }
        }
    })
}

fn merge(into: &mut Value, from: &Value) {
    match (into, from) {
        (Value::Object(into), Value::Object(from)) => {
            for (name, value) in from {
                merge(into.entry(name.clone()).or_insert(json!({})), value);
            }
        }
        (into, from) => *into = from.clone(),
    }
}

/// Each leaf of `value` attributed to `source`. An empty object gets no
/// source, as the daemon reads one under a shared object.
fn attribute(at: &str, value: &Value, source: &str, into: &mut Map<String, Value>) {
    match value {
        Value::Object(members) => {
            for (name, member) in members {
                attribute(&format!("{at}/{name}"), member, source, into);
            }
        }
        _ => {
            into.insert(at.into(), json!(source));
        }
    }
}

/// The accepted pair of reads: `user` over `shared`, the upper half read
/// through the shared settings, every limit attributed to its layer.
fn pair(generation: u64, user: &Value, shared: &Value) -> ShowPair {
    let mut effective = shared.clone();
    merge(&mut effective, user);
    let (mut sources, mut upper) = (Map::new(), Map::new());
    attribute("", shared, "fleet", &mut upper);
    attribute("", shared, "fleet", &mut sources);
    attribute("", user, "user", &mut sources);
    let default = json!({"layer": "default", "document":
        {"spend_limits": {"overall": {}, "alfonso_default": {}}}});
    let fleet = json!({"layer": "fleet", "document": shared});
    let show = |effective: &Value, sources: Map<String, Value>, layers: Value, through: Value| {
        decode_show(
            &serde_json::to_vec(&json!({
                "module_id": settings::MODULE, "base_generation": generation,
                "effective": effective, "sources": sources, "layers": layers,
                "stamped": true, "through": through
            }))
            .unwrap(),
        )
        .unwrap()
    };
    ShowPair {
        shown: show(
            &effective,
            sources,
            json!([default, fleet, {"layer": "user", "document": user}]),
            Value::Null,
        ),
        above: show(shared, upper, json!([default, fleet]), json!("fleet")),
    }
}

fn state_with(schema: Schema, user: &Value, shared: &Value) -> SettingsState {
    let mut state = SettingsState::default();
    crate::panes::settings::state::take_schema(&mut state, settings::MODULE.into(), Ok(schema));
    assert!(state.accept_shows(settings::key(), pair(1, user, shared)));
    state
}

fn limits(row: &str, day: Option<u64>, month: Option<u64>) -> Value {
    let mut members = Map::new();
    for (period, value) in [(settings::DAY, day), (settings::MONTH, month)] {
        if let Some(value) = value {
            members.insert(period.into(), json!(value));
        }
    }
    json!({"spend_limits": {row: members}})
}

/// What the draft would send: each path with its value, none for a removal.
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

fn typed(span: Span, text: &str) -> [Option<&str>; 2] {
    match span {
        Span::Day => [Some(text), None],
        Span::Month => [None, Some(text)],
    }
}

fn unresolved(editors: &Editors<u64>, scope: &Scope) -> Option<Unresolved> {
    editors
        .editor(scope)
        .and_then(|editor| editor.unresolved.clone())
}

#[test]
fn only_both_periods_marked_alone_share_a_row_one_period_at_a_time() {
    type Change = fn(&mut Value, &str);
    let both: Change = |limits, row| {
        mark(limits, row, settings::DAY);
        mark(limits, row, settings::MONTH);
    };
    let inconsistent: [(&str, Change); 6] = [
        ("one period only", |limits, row| {
            mark(limits, row, settings::DAY)
        }),
        ("the row as well", |limits, row| {
            mark(limits, row, settings::DAY);
            mark(limits, row, settings::MONTH);
            limits["properties"][row]["x-ck-fleet"] = json!(true);
        }),
        ("the enclosing group as well", |limits, row| {
            mark(limits, row, settings::DAY);
            mark(limits, row, settings::MONTH);
            limits["x-ck-fleet"] = json!(true);
        }),
        ("a required period", |limits, row| {
            mark(limits, row, settings::DAY);
            mark(limits, row, settings::MONTH);
            limits["properties"][row]["properties"]["day_usd"]["x-ck-required"] = json!(true);
        }),
        ("a period with a default", |limits, row| {
            mark(limits, row, settings::DAY);
            mark(limits, row, settings::MONTH);
            limits["properties"][row]["properties"]["day_usd"]["default"] = json!(5);
        }),
        ("a period that isn't a number", |limits, row| {
            mark(limits, row, settings::DAY);
            mark(limits, row, settings::MONTH);
            limits["properties"][row]["properties"]["day_usd"]["type"] = json!("string");
        }),
    ];
    for (scope, row) in rows() {
        assert_eq!(
            draft::shared_periods(&schema_with(|_| {}), &scope),
            Ok(false)
        );
        assert_eq!(
            draft::shared_periods(&schema_with(|limits| both(limits, row)), &scope),
            Ok(true)
        );
        for (why, change) in inconsistent {
            let schema = schema_with(|limits| change(limits, row));
            assert_eq!(
                draft::shared_periods(&schema, &scope),
                Err(NOT_ADDED),
                "{why}"
            );
            // The row is written neither whole nor one period at a time.
            let mut state = state_with(schema, &json!({}), &json!({}));
            let mut editors = Editors::default();
            let ticket = editors.open(A, &scope, &state).unwrap();
            assert_eq!(
                editors.type_row(A, ticket, &mut state, [Some("75"), None]),
                Ok(false),
                "{why}"
            );
            assert_eq!(
                unresolved(&editors, &scope),
                Some(Unresolved::Unstaged(NOT_ADDED.into())),
                "{why}"
            );
            assert!(state.drafts.is_empty(), "{why}");
            assert!(editors.review_blocked().is_some(), "{why}");
        }
    }
    // The named maps keep their own rules.
    assert_eq!(
        draft::shared_periods(&split(), &Scope::Project("billing".into())),
        Ok(false)
    );
}

#[test]
fn each_typed_period_is_its_own_edit_and_the_other_stays_as_it_is() {
    check_typed_period(split());
    check_typed_period(test_data::schema_of(
        test_data::json_of(test_data::SHARED, "schema.json"),
        "shared-v4",
    ));
}

fn check_typed_period(schema: Schema) {
    for (scope, row) in rows() {
        for span in [Span::Day, Span::Month] {
            let (leaf, sibling) = (name(span), name(other(span)));
            // The other period: absent, shared, or this computer's own over
            // a shared one.
            for (case, user, shared, kept) in [
                ("absent", json!({}), json!({row: {leaf: 100}}), None),
                (
                    "shared",
                    json!({}),
                    json!({row: {leaf: 100, sibling: 1000}}),
                    Some(100_000),
                ),
                (
                    "overridden",
                    json!({row: {sibling: 500}}),
                    json!({row: {leaf: 100, sibling: 1000}}),
                    Some(50_000),
                ),
            ] {
                let user = json!({"spend_limits": user});
                let shared = json!({"spend_limits": shared});
                let mut state = state_with(schema.clone(), &user, &shared);
                let mut editors = Editors::default();
                let ticket = editors.open(A, &scope, &state).unwrap();
                assert_eq!(
                    editors.type_row(A, ticket, &mut state, typed(span, "75")),
                    Ok(true),
                    "{case}"
                );
                // Typing the other period's own amount back changes nothing.
                let again = kept.map_or(String::new(), money::typed);
                let both = match span {
                    Span::Day => [Some("75"), Some(again.as_str())],
                    Span::Month => [Some(again.as_str()), Some("75")],
                };
                assert_eq!(
                    editors.type_row(A, ticket, &mut state, both),
                    Ok(false),
                    "{case}"
                );
                editors.done(A, ticket).unwrap();
                let path = draft::period_path(&scope, span);
                assert_eq!(held(&state), [(path, Some(json!(75)))], "{case}");
                assert_eq!(editors.change_count(&state), 1, "{case}");
                assert!(editors.revisions(&state).is_empty(), "{case}");
                let seed = editors.seed(&state, &scope).unwrap();
                let (mine, theirs) = match span {
                    Span::Day => seed,
                    Span::Month => (seed.1, seed.0),
                };
                assert_eq!((mine, theirs), (Some(7_500), kept), "{case}");
                let changes = review::changes(&state, &editors);
                assert_eq!(changes.len(), 1, "{case}");
                assert_eq!(changes[0].scope, Some(scope.clone()));
                assert_eq!(changes[0].field, Field::Period(span));
                assert_eq!(
                    (changes[0].current.as_str(), changes[0].new.as_str()),
                    ("$100.00", "$75.00"),
                    "{case}"
                );
            }
        }
    }
}

#[test]
fn emptying_a_period_is_never_use_shared() {
    for (scope, row) in rows() {
        let shared = json!({"spend_limits": {row: {"day_usd": 100}}});
        // A local daily limit over a shared one, and a shared one alone.
        for user in [json!({"spend_limits": {row: {"day_usd": 75}}}), json!({})] {
            let mut state = state_with(split(), &user, &shared);
            let mut editors = Editors::default();
            let ticket = editors.open(A, &scope, &state).unwrap();
            assert_eq!(
                editors.type_row(A, ticket, &mut state, [Some(""), None]),
                Ok(false)
            );
            assert_eq!(
                unresolved(&editors, &scope),
                Some(Unresolved::Unstaged(NOT_ADDED.into()))
            );
            assert!(state.drafts.is_empty());
        }
        // With nothing shared to take its place, emptying a local period
        // takes it out, and the shared monthly limit stays shared.
        let shared = json!({"spend_limits": {row: {"month_usd": 1000}}});
        let user = json!({"spend_limits": {row: {"day_usd": 75}}});
        let mut state = state_with(split(), &user, &shared);
        let mut editors = Editors::default();
        let ticket = editors.open(A, &scope, &state).unwrap();
        assert_eq!(
            editors.type_row(A, ticket, &mut state, [Some(""), None]),
            Ok(true)
        );
        assert_eq!(
            held(&state),
            [(draft::period_path(&scope, Span::Day), None)]
        );
        assert_eq!(editors.seed(&state, &scope), Some((None, Some(100_000))));
    }
}

#[test]
fn use_shared_previews_the_shared_amount_and_removes_only_that_local_period() {
    for (scope, row) in rows() {
        let user = limits(row, Some(75), Some(500));
        let shared = limits(row, Some(100), Some(1000));
        let mut state = state_with(split(), &user, &shared);
        assert_eq!(draft::shared_period(&state, &scope, Span::Day), Ok(10_000));
        assert_eq!(
            draft::shared_period(&state, &scope, Span::Month),
            Ok(100_000)
        );
        let mut editors = Editors::default();
        let ticket = editors.open(A, &scope, &state).unwrap();
        // A preview the settings no longer give changes nothing.
        assert_eq!(
            editors.use_shared(A, ticket, &mut state, Span::Day, 9_000),
            Err(Refusal::Blocked(PLAN_BASE_CHANGED.into()))
        );
        assert!(state.drafts.is_empty());
        assert_eq!(
            editors.use_shared(A, ticket, &mut state, Span::Day, 10_000),
            Ok(true)
        );
        let day = draft::period_path(&scope, Span::Day);
        assert_eq!(held(&state), [(day.clone(), None)]);
        assert_eq!(
            editors.seed(&state, &scope),
            Some((Some(10_000), Some(50_000)))
        );
        assert_eq!(editors.change_count(&state), 1);
        let changes = review::changes(&state, &editors);
        assert_eq!(
            changes
                .iter()
                .map(|change| (change.field, change.current.as_str(), change.new.as_str()))
                .collect::<Vec<_>>(),
            [(Field::Period(Span::Day), "$75.00", "$100.00")]
        );
        // The other period is typed afterwards; the daily one stays shared.
        assert_eq!(
            editors.type_row(A, ticket, &mut state, [None, Some("600")]),
            Ok(true)
        );
        editors.done(A, ticket).unwrap();
        assert_eq!(
            held(&state),
            [
                (day, None),
                (draft::period_path(&scope, Span::Month), Some(json!(600)))
            ]
        );
        assert_eq!(editors.change_count(&state), 2);

        // A period this computer doesn't hold has nothing to take out.
        let mut state = state_with(split(), &json!({}), &shared);
        assert_eq!(
            draft::shared_period(&state, &scope, Span::Day),
            Err(NOT_ADDED)
        );
        let mut editors = Editors::default();
        let ticket = editors.open(A, &scope, &state).unwrap();
        assert_eq!(
            editors.use_shared(A, ticket, &mut state, Span::Day, 10_000),
            Err(Refusal::Blocked(NOT_ADDED.into()))
        );
        assert!(state.drafts.is_empty());

        // A row written whole has no Use shared.
        let mut state = state_with(schema_with(|_| {}), &user, &shared);
        let mut editors = Editors::default();
        let ticket = editors.open(A, &scope, &state).unwrap();
        assert_eq!(
            editors.use_shared(A, ticket, &mut state, Span::Day, 10_000),
            Err(Refusal::Stale)
        );
        assert!(state.drafts.is_empty());
    }
}

#[test]
fn an_editor_on_a_shared_period_row_keeps_the_editor_rules() {
    let shared = limits("overall", Some(100), Some(1000));
    let scope = Scope::Overall;
    let day = draft::period_path(&scope, Span::Day);
    let month = draft::period_path(&scope, Span::Month);
    let mut state = state_with(split(), &json!({}), &shared);
    let mut editors = Editors::default();

    // Another window can't open the row.
    let ticket = editors.open(A, &scope, &state).unwrap();
    assert_eq!(
        editors.open(B, &scope, &state),
        Err(Refusal::Blocked(OPEN_ELSEWHERE.into()))
    );

    // Escape with unfinished input puts the row back as the editor found it.
    assert_eq!(
        editors.type_row(A, ticket, &mut state, [Some("75"), None]),
        Ok(true)
    );
    assert_eq!(
        editors.type_row(A, ticket, &mut state, [Some("x"), None]),
        Ok(false)
    );
    assert_eq!(editors.discard_blocked(B), Some(super::FINISH_ELSEWHERE));
    assert_eq!(editors.close(A, ticket, &mut state), Ok(true));
    assert!(state.drafts.is_empty());

    // Something else changing the row makes the editor stale.
    let ticket = editors.open(A, &scope, &state).unwrap();
    assert_eq!(
        draft::stage_all(
            &mut state,
            &[(month.clone(), Some(EditAction::Set(json!(900))))]
        ),
        Ok(true)
    );
    assert_eq!(
        editors.type_row(A, ticket, &mut state, [Some("75"), None]),
        Err(Refusal::Stale)
    );
    assert_eq!(held(&state), [(month.clone(), Some(json!(900)))]);

    // A discard closes the editor; its queued input does nothing.
    let ticket = editors.open(A, &scope, &state).unwrap();
    state.drafts.clear();
    editors.discarded();
    assert_eq!(
        editors.type_row(A, ticket, &mut state, [Some("75"), None]),
        Err(Refusal::Stale)
    );
    assert!(state.drafts.is_empty());

    // A reload that moves the shared amount under a held period asks for a
    // revision of that row.
    let ticket = editors.open(A, &scope, &state).unwrap();
    assert_eq!(
        editors.type_row(A, ticket, &mut state, [Some("75"), None]),
        Ok(true)
    );
    editors.done(A, ticket).unwrap();
    assert!(editors.revisions(&state).is_empty());
    assert!(state.accept_shows(
        settings::key(),
        pair(2, &json!({}), &limits("overall", Some(75), Some(1000)))
    ));
    assert_eq!(held(&state), [(day.clone(), Some(json!(75)))]);
    assert_eq!(editors.revisions(&state), std::slice::from_ref(&scope));

    // A schema that no longer shares the periods one by one makes an open
    // editor stale, and the held period waits for a revision.
    assert!(state.accept_shows(settings::key(), pair(3, &json!({}), &shared)));
    let ticket = editors.open(A, &scope, &state).unwrap();
    crate::panes::settings::state::take_schema(
        &mut state,
        settings::MODULE.into(),
        Ok(schema_with(|_| {})),
    );
    assert_eq!(
        editors.type_row(A, ticket, &mut state, [None, Some("5")]),
        Err(Refusal::Stale)
    );
    assert_eq!(editors.revisions(&state), [scope]);
}

#[test]
fn rows_without_marked_periods_are_still_written_whole() {
    for (scope, row) in rows() {
        let mut state = test_data::state(json!({"spend_limits": {row: {"month_usd": 500}}}));
        let mut editors = Editors::default();
        let ticket = editors.open(A, &scope, &state).unwrap();
        assert_eq!(
            editors.type_row(A, ticket, &mut state, [Some("75"), None]),
            Ok(true)
        );
        assert_eq!(
            held(&state),
            [(
                settings::object(&scope),
                Some(json!({"month_usd": 500, "day_usd": 75}))
            )]
        );
        assert_eq!(editors.change_count(&state), 1);
    }
}
