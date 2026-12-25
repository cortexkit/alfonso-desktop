use serde_json::{Value, json};

use super::draft::Changes;
use super::editors::{Editors, Refusal as EditorRefusal, Ticket};
use super::media::{self, test_data};
use super::named_maps::{self, Category, Intent, Kind, Refusal};
use super::review::named;
use super::settings;
use super::{Scope, Span};
use crate::panes::settings::levels::{Half, Reads, Status};
use crate::panes::settings::review::{LevelReview, Owner, Waiting};
use crate::panes::settings::state::SettingsState;
use crate::wire::settings::{DraftKey, EditAction, Level};

fn marked() -> Value {
    let mut schema = test_data::declared();
    let limits = &mut schema["properties"]["spend_limits"]["properties"];
    for name in ["project", "alfonso", "sign_in"] {
        // The published schema has the budget shapes but does not mark them as shared whole maps.
        limits[name]["x-ck-fleet"] = json!(true);
    }
    schema
}

fn state(user: Value, shown: Value) -> SettingsState {
    let mut state = test_data::state_with(test_data::schema_of(marked(), "marked"), user);
    state
        .show_pairs
        .get_mut(&settings::key())
        .unwrap()
        .shown
        .effective = shown;
    state
}

fn project(id: &str) -> Scope {
    Scope::Project(id.into())
}

fn daily(cents: u64) -> Changes {
    Changes {
        day: Some(Some(cents)),
        month: None,
    }
}

fn ticket(editors: &mut Editors<u64>) -> Ticket {
    editors.ticket()
}

fn stage(state: &mut SettingsState, scope: &Scope, changes: Changes) -> Result<bool, Refusal> {
    let ticket = ticket(&mut Editors::default());
    let mut proof = named_maps::open_row(state, scope, ticket)?;
    named_maps::stage_row(state, scope, ticket, &mut proof, changes)
}

fn held(state: &SettingsState, category: Category) -> &EditAction {
    &state.drafts[&settings::key()]
        .held()
        .iter()
        .find(|edit| edit.path == category.path())
        .unwrap()
        .action
}

fn intent(state: &SettingsState, category: Category) -> &Intent {
    state.drafts[&settings::key()]
        .named_map_intent(category)
        .unwrap()
}

fn begin_edit(
    editors: &mut Editors<u64>,
    state: &mut SettingsState,
    window: u64,
    row: &Scope,
    day: &str,
) -> Ticket {
    let ticket = editors.open(window, row, state).unwrap();
    assert_eq!(
        editors.type_row(window, ticket, state, [Some(day), None]),
        Ok(true)
    );
    ticket
}

// Models matching fleet and user reads in-process. The app still requests
// module defaults, not fleet settings, as the layer below the user file.
fn fleet_pair(generation: u64, user: &Value, shared: Value) -> crate::wire::settings::ShowPair {
    let mut pair = test_data::pair(generation, user);
    pair.above.through = Some("fleet".into());
    pair.above.effective = shared.clone();
    pair.shown.effective = shared;
    for category in Category::ALL {
        let path = category.path();
        let local = user.pointer(path);
        if let Some(local) = local {
            let key = path.rsplit('/').next().unwrap();
            pair.shown.effective["spend_limits"][key] = local.clone();
        }
        for (show, source) in [
            (
                &mut pair.shown,
                if local.is_some() { "user" } else { "fleet" },
            ),
            (&mut pair.above, "fleet"),
        ] {
            let Some(rows) = show.effective.pointer(path).and_then(Value::as_object) else {
                continue;
            };
            if rows.is_empty() {
                show.sources.insert(path.into(), source.into());
            }
            for (id, row) in rows {
                let path = crate::panes::settings::editing::join(path, id);
                let periods = row.as_object().unwrap();
                if periods.is_empty() {
                    show.sources.insert(path, source.into());
                    continue;
                }
                for period in periods.keys() {
                    show.sources
                        .insert(format!("{path}/{period}"), source.into());
                }
            }
        }
    }
    pair
}

#[test]
fn named_editors_keep_the_three_whole_maps_from_a_default_read() {
    for (name, category, row) in [
        ("project", Category::Project, project("billing/~")),
        (
            "alfonso",
            Category::Alfonso,
            Scope::Alfonso("billing/~".into()),
        ),
        (
            "sign_in",
            Category::SignIn,
            Scope::SignIn("billing/~".into()),
        ),
    ] {
        let mut state = state(
            json!({}),
            json!({"spend_limits": {(name): {
                "website":{"day_usd":5.125,"month_usd":0},
                "billing/~":{"month_usd":20.123,"day_usd":10},
                "design":{"day_usd":7,"month_usd":18}
            }}}),
        );
        state
            .show_pairs
            .get_mut(&settings::key())
            .unwrap()
            .above
            .through = Some("default".into());
        let mut editors = Editors::default();
        assert_eq!(editors.seed(&state, &row), Some((Some(1000), Some(2012))));
        let ticket = begin_edit(&mut editors, &mut state, 1, &row, "15");
        assert_eq!(editors.close(1, ticket, &mut state), Ok(false));
        let EditAction::Set(map) = held(&state, category) else {
            panic!("expected a whole-map Set")
        };
        assert_eq!(
            map.to_string(),
            r#"{"website":{"day_usd":5.125,"month_usd":0},"billing/~":{"month_usd":20.123,"day_usd":15},"design":{"day_usd":7,"month_usd":18}}"#
        );
        assert_eq!(
            intent(&state, category).rows(),
            &[("billing/~".into(), daily(1500))]
        );
        assert_eq!(editors.change_count(&state), 1);
        let preview = named::review_pair(
            &state.drafts[&settings::key()],
            category,
            state.schemas[settings::MODULE].as_ref().unwrap(),
            Ok(&state.show_pairs[&settings::key()]),
        )
        .unwrap();
        assert_eq!(preview.kind, Kind::SharedCopy);
        assert_eq!(preview.comparison, Err(Refusal::PreviewUnavailable));
    }
}

#[test]
fn review_reserves_valid_rows_and_cancelling_a_reopened_row_restores_only_its_intent() {
    let category = Category::Project;
    let billing = project("billing");
    let site = project("website");
    let sign_in = Scope::SignIn("one".into());
    let shared = json!({"spend_limits":{"project":{
        "billing":{"day_usd":10,"month_usd":20}, "website":{"day_usd":5,"month_usd":12}
    }}});
    let mut state = state(json!({}), shared);
    let mut editors = Editors::default();
    let separate = begin_edit(&mut editors, &mut state, 1, &sign_in, "2");
    editors.done(1, separate).unwrap();
    let a = begin_edit(&mut editors, &mut state, 1, &billing, "15");
    let b = begin_edit(&mut editors, &mut state, 2, &site, "6");
    assert_eq!(
        editors.type_row(2, a, &mut state, [Some("99"), None]),
        Err(EditorRefusal::Stale)
    );
    assert_eq!(editors.review_blocked(), None);
    assert!(editors.reserved());
    assert_eq!(editors.review_blocked(), None);
    assert_eq!(editors.close(1, a, &mut state), Err(EditorRefusal::Stale));
    assert_eq!(editors.done(2, b), Err(EditorRefusal::Stale));
    assert_eq!(editors.change_count(&state), 3);

    let a = begin_edit(&mut editors, &mut state, 1, &billing, "16");
    let b = begin_edit(&mut editors, &mut state, 2, &site, "7");
    assert_eq!(
        editors.type_row(1, a, &mut state, [Some("not money"), None]),
        Ok(false)
    );
    assert!(editors.review_blocked().is_some());
    assert!(!editors.reserved());
    assert!(editors.close_window(1, &mut state));
    assert_eq!(editors.review_blocked(), None);
    assert_eq!(editors.editor(&site).unwrap().ticket, b);
    assert_eq!(
        held(&state, category),
        &EditAction::Set(json!({
            "billing":{"day_usd":15,"month_usd":20}, "website":{"day_usd":7,"month_usd":12}
        }))
    );
    assert_eq!(
        held(&state, Category::SignIn),
        &EditAction::Set(json!({"one":{"day_usd":2}}))
    );
    assert_eq!(
        intent(&state, category).rows(),
        &[
            ("billing".into(), daily(1500)),
            ("website".into(), daily(700))
        ]
    );
    assert_eq!(editors.change_count(&state), 3);
}

#[test]
fn accepted_reads_replay_ordered_siblings_and_keep_an_equal_copy_until_undone() {
    let category = Category::Project;
    let scope = project("billing");
    let mut state = state(json!({}), json!({}));
    let frozen = fleet_pair(
        2,
        &json!({}),
        json!({"spend_limits":{"project":{
            "website":{"month_usd":12,"day_usd":5},
            "billing":{"month_usd":20.123,"day_usd":10},
            "design":{"day_usd":7,"month_usd":18},
            "old":{"month_usd":3}
        }}}),
    );
    assert!(state.accept_shows(settings::key(), frozen.clone()));
    let mut editors = Editors::default();
    let other = begin_edit(
        &mut editors,
        &mut state,
        2,
        &Scope::SignIn("one".into()),
        "2",
    );
    editors.done(2, other).unwrap();
    let ticket = begin_edit(&mut editors, &mut state, 1, &scope, "15");
    let fresh = fleet_pair(
        3,
        &json!({}),
        json!({"spend_limits":{"project":{
            "website":{"month_usd":12,"day_usd":6},
            "billing":{"month_usd":20.123,"day_usd":10},
            "design":{"day_usd":7,"month_usd":18},
            "new":{"day_usd":0}
        }}}),
    );
    assert!(state.accept_shows(settings::key(), fresh.clone()));
    let EditAction::Set(map) = held(&state, category) else {
        panic!("lost the replayed copy")
    };
    assert_eq!(
        map.to_string(),
        r#"{"website":{"month_usd":12,"day_usd":6},"billing":{"month_usd":20.123,"day_usd":15},"design":{"day_usd":7,"month_usd":18},"new":{"day_usd":0}}"#
    );
    assert_eq!(
        intent(&state, category).rows(),
        &[("billing".into(), daily(1500))]
    );
    assert_eq!(editors.change_count(&state), 2);
    assert_eq!(
        editors.type_row(1, ticket, &mut state, [Some("15"), None]),
        Ok(false)
    );
    let draft = &state.drafts[&settings::key()];
    let schema = state.schemas[settings::MODULE].as_ref().unwrap();
    let review = named::review_pair(draft, category, schema, Ok(&fresh))
        .unwrap()
        .comparison
        .unwrap();
    assert_eq!(
        review
            .rows
            .iter()
            .map(|row| row.id.as_str())
            .collect::<Vec<_>>(),
        ["website", "billing", "design", "new"]
    );
    let periods = |row: &named::Row| {
        row.periods
            .iter()
            .map(|p| {
                (
                    p.span,
                    p.before.clone(),
                    p.after.clone(),
                    p.edited,
                    p.changed,
                )
            })
            .collect::<Vec<_>>()
    };
    let amount = |span, before: Value, after: Value, edited| {
        let changed = before != after;
        (span, Some(before), Some(after), edited, changed)
    };
    assert_eq!(
        periods(&review.rows[0]),
        [
            amount(Span::Day, json!(6), json!(6), false),
            amount(Span::Month, json!(12), json!(12), false),
        ]
    );
    assert_eq!(
        periods(&review.rows[1]),
        [
            amount(Span::Day, json!(10), json!(15), true),
            amount(Span::Month, json!(20.123), json!(20.123), false),
        ]
    );
    assert_eq!(
        periods(&review.rows[2]),
        [
            amount(Span::Day, json!(7), json!(7), false),
            amount(Span::Month, json!(18), json!(18), false),
        ]
    );
    assert_eq!(
        periods(&review.rows[3]),
        [amount(Span::Day, json!(0), json!(0), false)]
    );
    let stale = named::stale_pair(draft, category, schema, &frozen, Ok(&fresh)).unwrap();
    assert_eq!(stale.kept, [("billing".into(), daily(1500))]);
    assert!(!stale.discard_only);
    let shared = stale.shared.unwrap();
    assert_eq!(
        shared
            .rows
            .iter()
            .map(|row| row.id.as_str())
            .collect::<Vec<_>>(),
        ["website", "old", "new"]
    );
    assert_eq!(shared.rows[0].periods[0].before, Some(json!(5)));
    assert_eq!(shared.rows[0].periods[0].after, Some(json!(6)));
    assert!(!shared.rows[1].has_entry);
    assert!(!shared.rows[2].had_entry);

    let mut equal = fresh;
    let billing_day = "/spend_limits/project/billing/day_usd";
    *equal.shown.effective.pointer_mut(billing_day).unwrap() = json!(15);
    *equal.above.effective.pointer_mut(billing_day).unwrap() = json!(15);
    assert!(state.accept_shows(settings::key(), equal.clone()));
    let draft = &state.drafts[&settings::key()];
    let schema = state.schemas[settings::MODULE].as_ref().unwrap();
    let copy = named::review_pair(draft, category, schema, Ok(&equal)).unwrap();
    assert_eq!(copy.kind, Kind::SharedCopy);
    let billing = &copy.comparison.unwrap().rows[1];
    assert!(billing.periods[0].edited);
    assert!(!billing.periods[0].changed);
    assert_eq!(billing.periods[1].after, Some(json!(20.123)));
    assert_eq!(
        held(&state, category),
        &EditAction::Set(
            equal
                .shown
                .effective
                .pointer(category.path())
                .unwrap()
                .clone()
        )
    );
    assert_eq!(editors.change_count(&state), 2);

    assert_eq!(
        editors.type_row(1, ticket, &mut state, [Some("10"), None]),
        Ok(true)
    );
    let draft = &state.drafts[&settings::key()];
    assert!(draft.named_map_intent(category).is_none());
    assert_eq!(
        draft
            .held()
            .iter()
            .map(|edit| edit.path.as_str())
            .collect::<Vec<_>>(),
        [Category::SignIn.path()]
    );
    assert_eq!(editors.change_count(&state), 1);
}

#[test]
fn the_current_pair_counts_changed_periods_even_when_the_local_generation_is_unchanged() {
    let category = Category::Project;
    let key = settings::key();
    let local = json!({"spend_limits":{"project":{
        "acme/~":{"day_usd":9,"month_usd":11.005}, "web":{"month_usd":7}
    }}});
    let mut state = state(local.clone(), local.clone());
    let mut reads = Reads::default();
    let editors = Editors::<u64>::default();
    let first = reads.begin(key.clone(), None, &[], 0).unwrap();
    let frozen = fleet_pair(8, &local, local.clone());
    assert!(reads.receive(&mut state, &first, Half::Above, Some(frozen.above.clone())));
    assert!(reads.receive(&mut state, &first, Half::Shown, Some(frozen.shown.clone())));
    assert_eq!(
        named_maps::stage_restore(&mut state, category.path()),
        Ok(true)
    );
    assert_eq!(editors.change_count_with_reads(&state, &reads), 1);
    let initial = named::review(&state, &reads, category)
        .unwrap()
        .comparison
        .unwrap();
    assert_eq!(
        (initial.unchanged_entries, initial.unchanged_periods),
        (2, 3)
    );
    assert!(initial.rows.is_empty());

    let dropped = reads.begin(key.clone(), None, &[], 0).unwrap();
    let latest = reads.begin(key.clone(), None, &[], 0).unwrap();
    let shared = json!({"spend_limits":{"project":{
        "acme/~":{"month_usd":11.005,"day_usd":10}, "new":{"day_usd":0, "month_usd":4.005}
    }}});
    let next = fleet_pair(8, &local, shared);
    assert!(reads.receive(&mut state, &latest, Half::Shown, Some(next.shown)));
    assert!(!reads.receive(
        &mut state,
        &dropped,
        Half::Above,
        Some(frozen.above.clone())
    ));
    assert_eq!(
        named::review(&state, &reads, category).unwrap().comparison,
        Err(Refusal::Unread)
    );
    assert!(reads.receive(&mut state, &latest, Half::Above, Some(next.above)));
    assert_eq!(editors.change_count_with_reads(&state, &reads), 4);
    let revised = named::review(&state, &reads, category)
        .unwrap()
        .comparison
        .unwrap();
    assert_eq!(
        (revised.unchanged_entries, revised.unchanged_periods),
        (0, 1)
    );
    assert_eq!(
        revised
            .rows
            .iter()
            .map(|r| r.id.as_str())
            .collect::<Vec<_>>(),
        ["acme/~", "web", "new"]
    );
    assert_eq!(revised.rows[2].periods[1].after, Some(json!(4.005)));
    let stale = named::stale(&state, &reads, category, &frozen).unwrap();
    assert_eq!(stale.shared.unwrap(), revised);
    assert!(!stale.discard_only);
    assert_eq!(held(&state, category), &EditAction::Remove);

    let interrupted = reads.begin(key.clone(), None, &[], 0).unwrap();
    assert!(reads.receive(&mut state, &interrupted, Half::Above, None));
    assert_eq!(editors.change_count_with_reads(&state, &reads), 1);
    assert_eq!(
        named::review(&state, &reads, category).unwrap().comparison,
        Err(Refusal::Unread)
    );
    assert_eq!(held(&state, category), &EditAction::Remove);
}

#[test]
fn restore_counts_changed_periods_but_always_counts_the_source_change() {
    let category = Category::Project;
    let local = json!({"spend_limits":{"project":{
        "billing":{"day_usd":15,"month_usd":20}, "website":{"day_usd":5}, "old":{"day_usd":2},
        "design":{"day_usd":7,"month_usd":18}, "empty-old":{}
    }}});
    let shared = json!({"spend_limits":{"project":{
        "billing":{"day_usd":10,"month_usd":20}, "website":{"day_usd":6}, "new":{"month_usd":3},
        "design":{"day_usd":7,"month_usd":18}, "empty-new":{}
    }}});
    let mut state = state(local.clone(), local.clone());
    let equal = fleet_pair(2, &local, local.clone());
    assert!(state.accept_shows(settings::key(), equal.clone()));
    let editors = Editors::<u64>::default();
    assert_eq!(editors.change_count(&state), 0);
    assert_eq!(
        named_maps::stage_restore(&mut state, category.path()),
        Ok(true)
    );
    assert_eq!(held(&state, category), &EditAction::Remove);
    assert_eq!(intent(&state, category).kind(), Kind::Restore);
    assert!(intent(&state, category).rows().is_empty());
    assert_eq!(editors.change_count(&state), 1);
    let preview = |state: &SettingsState| {
        named::review_pair(
            &state.drafts[&settings::key()],
            category,
            state.schemas[settings::MODULE].as_ref().unwrap(),
            Ok(&state.show_pairs[&settings::key()]),
        )
        .unwrap()
    };
    let reviewed = preview(&state).comparison.unwrap();
    assert!(reviewed.rows.is_empty());
    assert_eq!(
        (reviewed.unchanged_entries, reviewed.unchanged_periods),
        (5, 6)
    );
    let fresh = fleet_pair(2, &local, shared);
    assert!(state.accept_shows(settings::key(), fresh));
    assert_eq!(named::count(&state.drafts[&settings::key()], true), 4);
    let reviewed = preview(&state).comparison.unwrap();
    assert_eq!(
        (reviewed.unchanged_entries, reviewed.unchanged_periods),
        (1, 3)
    );
    assert_eq!(
        reviewed
            .rows
            .iter()
            .map(|row| row.id.as_str())
            .collect::<Vec<_>>(),
        ["billing", "website", "old", "empty-old", "new", "empty-new"]
    );
    assert_eq!(
        (reviewed.rows[2].had_entry, reviewed.rows[2].has_entry),
        (true, false)
    );
    assert_eq!(
        (reviewed.rows[4].had_entry, reviewed.rows[4].has_entry),
        (false, true)
    );
    let amounts = |row: &named::Row| {
        row.periods
            .iter()
            .map(|p| {
                assert!(p.changed);
                assert!(!p.edited);
                (p.span, p.before.clone(), p.after.clone())
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        amounts(&reviewed.rows[0]),
        [(Span::Day, Some(json!(15)), Some(json!(10)))]
    );
    assert_eq!(
        amounts(&reviewed.rows[1]),
        [(Span::Day, Some(json!(5)), Some(json!(6)))]
    );
    assert_eq!(
        amounts(&reviewed.rows[2]),
        [(Span::Day, Some(json!(2)), None)]
    );
    assert_eq!(
        amounts(&reviewed.rows[4]),
        [(Span::Month, None, Some(json!(3)))]
    );
    assert!(reviewed.rows[3].periods.is_empty());
    assert!(reviewed.rows[5].periods.is_empty());

    let mut legacy = equal;
    legacy.above.through = Some("default".into());
    assert!(state.accept_shows(settings::key(), legacy));
    assert_eq!(held(&state, category), &EditAction::Remove);
    assert_eq!(editors.change_count(&state), 1);
    assert_eq!(preview(&state).comparison, Err(Refusal::PreviewUnavailable));
}

#[test]
fn failed_and_mismatched_reads_keep_the_draft_without_a_preview_or_plan() {
    let key = settings::key();
    let category = Category::Project;
    let local = json!({"spend_limits":{"project":{"billing":{"day_usd":15,"month_usd":20}}}});
    let shared = json!({"spend_limits":{"project":{"website":{"day_usd":6}}}});
    let mut state = state(local.clone(), local.clone());
    let frozen = fleet_pair(2, &local, shared);
    assert!(state.accept_shows(key.clone(), frozen.clone()));
    assert_eq!(
        named_maps::stage_restore(&mut state, category.path()),
        Ok(true)
    );
    assert_eq!(
        stage(&mut state, &Scope::SignIn("one".into()), daily(200)),
        Ok(true)
    );
    let held_draft = state.drafts[&key].clone();
    assert_eq!(named::count(&held_draft, true), 4);
    let mut reads = Reads::default();
    let editors = Editors::<u64>::default();
    let mut review = LevelReview::default();
    let owner = Owner(1);
    for (status, refusal) in [
        (Status::Failed, Refusal::Unread),
        (Status::GenerationMismatch, Refusal::ChangedRead),
    ] {
        let read = reads.begin(key.clone(), None, &[], 0).unwrap();
        // A missing answer and a valid answer older than the held pair are
        // both unusable. Neither should install even half of a new pair.
        let mut above = test_data::pair(3, &local).above;
        above.through = Some("fleet".into());
        assert!(reads.receive(&mut state, &read, Half::Above, Some(above)));
        let shown =
            (status == Status::GenerationMismatch).then(|| test_data::pair(1, &local).shown);
        reads.receive(&mut state, &read, Half::Shown, shown);
        assert_eq!(reads.status(&key), status);
        assert!(reads.stale(&state, &key));
        assert_eq!(state.show_pairs[&key], frozen);
        assert_eq!(state.drafts[&key], held_draft);
        assert_eq!(editors.change_count_with_reads(&state, &reads), 2);
        let preview = named::review(&state, &reads, category).unwrap();
        assert_eq!(preview.kind, Kind::Restore);
        assert_eq!(preview.comparison, Err(refusal));
        assert_eq!(
            named::stale(&state, &reads, category, &frozen)
                .unwrap()
                .shared,
            Err(refusal)
        );
        assert!(matches!(
            review.begin(&state, &reads, &key, owner),
            Err(Waiting::Above)
        ));
        assert!(!review.planning(&key));
    }

    // A reply through defaults alone cannot answer a request through fleet,
    // even if its generation matches. The old draft stays out of the plan.
    let read = reads.begin(key.clone(), None, &[], 0).unwrap();
    let mut reply = test_data::pair(4, &local);
    reply.above.through = Some("default".into());
    assert!(reads.receive(&mut state, &read, Half::Shown, Some(reply.shown)));
    assert!(reads.receive(&mut state, &read, Half::Above, Some(reply.above)));
    assert_eq!(reads.status(&key), Status::Failed);
    // The local values did arrive. Only the inherited half is missing.
    assert!(!reads.stale(&state, &key));
    assert_eq!(reads.shown(&state, &key).unwrap().base_generation, 4);
    assert!(reads.pair(&state, &key).is_none());
    assert_eq!(state.show_pairs[&key], frozen);
    assert_eq!(editors.change_count_with_reads(&state, &reads), 2);
    assert_eq!(
        named::review(&state, &reads, category).unwrap().comparison,
        Err(Refusal::Unread)
    );
    assert_eq!(held(&state, category), &EditAction::Remove);
    assert!(review.begin(&state, &reads, &key, owner).is_err());
    assert!(!review.planning(&key));

    let read = reads.begin(key.clone(), None, &[], 0).unwrap();
    let next = fleet_pair(
        5,
        &local,
        json!({"spend_limits":{"project":{"website":{"day_usd":6}}}}),
    );
    assert!(reads.receive(&mut state, &read, Half::Above, Some(next.above)));
    assert!(reads.receive(&mut state, &read, Half::Shown, Some(next.shown)));
    assert_eq!(reads.status(&key), Status::Ready);
    assert!(!reads.stale(&state, &key));
    assert!(
        named::review(&state, &reads, category)
            .unwrap()
            .comparison
            .is_ok()
    );
}

#[test]
fn closing_invalid_input_during_an_unreadable_refresh_does_not_restore_its_intermediate_amount() {
    let shared = json!({"spend_limits":{"project":{
        "billing":{"day_usd":10,"month_usd":20.123}, "website":{"day_usd":5}
    }}});
    let mut state = state(json!({}), shared.clone());
    let empty = json!({});
    assert!(state.accept_shows(settings::key(), fleet_pair(2, &empty, shared.clone())));
    let mut editors = Editors::default();
    let billing = project("billing");
    let first = begin_edit(&mut editors, &mut state, 1, &billing, "15");
    editors.done(1, first).unwrap();
    let other = begin_edit(&mut editors, &mut state, 2, &project("website"), "8");
    let pending = begin_edit(&mut editors, &mut state, 1, &billing, "17");
    assert_eq!(
        editors.type_row(1, pending, &mut state, [Some("17.."), None]),
        Ok(false)
    );
    assert!(editors.review_blocked().is_some());
    let mut missing = fleet_pair(3, &empty, shared.clone());
    missing.shown.layers.retain(|layer| layer.layer != "user");
    assert!(state.accept_shows(settings::key(), missing));
    editors.close_window(1, &mut state);
    assert!(state.accept_shows(settings::key(), fleet_pair(4, &empty, shared)));
    editors.done(2, other).unwrap();
    assert_eq!(
        held(&state, Category::Project),
        &EditAction::Set(json!({
            "billing":{"day_usd":15,"month_usd":20.123}, "website":{"day_usd":8}
        }))
    );
    assert_eq!(editors.change_count(&state), 2);
}

fn unread_project(state: &mut SettingsState, shared: Value) {
    let mut unreadable = fleet_pair(3, &json!({}), shared);
    unreadable
        .shown
        .layers
        .retain(|layer| layer.layer != "user");
    assert!(state.accept_shows(settings::key(), unreadable));
}

#[test]
fn escape_during_an_unreadable_refresh_undoes_a_first_edit_without_holding_a_map() {
    for keep_sibling in [false, true] {
        let empty = json!({});
        let shared = json!({"spend_limits":{"project":{
            "billing":{"day_usd":10,"month_usd":20.123}, "website":{"day_usd":5,"month_usd":12.345}
        }}});
        let mut state = state(empty.clone(), shared.clone());
        assert!(state.accept_shows(settings::key(), fleet_pair(2, &empty, shared.clone())));
        let mut editors = Editors::default();
        let pending = begin_edit(&mut editors, &mut state, 1, &project("billing"), "17");
        if keep_sibling {
            let other = begin_edit(&mut editors, &mut state, 2, &project("website"), "8");
            editors.done(2, other).unwrap();
        }
        assert_eq!(
            editors.type_row(1, pending, &mut state, [Some("17.."), None]),
            Ok(false)
        );
        unread_project(&mut state, shared.clone());
        assert_eq!(editors.close(1, pending, &mut state), Ok(true));
        assert_eq!(editors.review_blocked(), None);
        if keep_sibling {
            assert!(state.drafts[&settings::key()].held().is_empty());
            assert_eq!(
                intent(&state, Category::Project).rows(),
                &[("website".into(), daily(800))]
            );
        } else {
            assert!(!state.drafts.contains_key(&settings::key()));
        }
        assert!(state.draft_plan_inputs(&settings::key()).is_none());
        assert!(state.accept_shows(settings::key(), fleet_pair(4, &empty, shared)));
        if keep_sibling {
            assert_eq!(
                held(&state, Category::Project),
                &EditAction::Set(json!({
                    "billing":{"day_usd":10,"month_usd":20.123}, "website":{"day_usd":8,"month_usd":12.345}
                }))
            );
        }
        assert_eq!(editors.change_count(&state), usize::from(keep_sibling));
    }
}

#[test]
fn unread_escape_cannot_undo_a_new_row_revision_or_a_replacement_draft() {
    for replaced in [false, true] {
        let empty = json!({});
        let shared = json!({"spend_limits":{"project":{"billing":{"day_usd":10}}}});
        let mut state = state(empty.clone(), shared.clone());
        assert!(state.accept_shows(settings::key(), fleet_pair(2, &empty, shared.clone())));
        let mut editors = Editors::default();
        let billing = project("billing");
        let pending = begin_edit(&mut editors, &mut state, 1, &billing, "17");
        assert_eq!(
            editors.type_row(1, pending, &mut state, [Some("17.."), None]),
            Ok(false)
        );
        if replaced {
            assert!(LevelReview::default().discard_draft(&mut state, &settings::key(), Owner(1)));
        }
        // A replacement may hold the same bytes and even have the same row
        // revision. It still belongs to a different draft.
        let amount = if replaced { 1700 } else { 1900 };
        assert_eq!(stage(&mut state, &billing, daily(amount)), Ok(true));
        unread_project(&mut state, shared.clone());
        assert_eq!(
            editors.close(1, pending, &mut state),
            Err(EditorRefusal::Stale)
        );
        assert!(state.drafts[&settings::key()].held().is_empty());
        assert_eq!(
            intent(&state, Category::Project).rows(),
            &[("billing".into(), daily(amount))]
        );
        assert!(state.accept_shows(settings::key(), fleet_pair(4, &empty, shared)));
        assert_eq!(
            held(&state, Category::Project),
            &EditAction::Set(json!({
                "billing":{"day_usd":amount / 100}
            }))
        );
    }
}

#[test]
fn an_unread_undo_keeps_the_snapshot_stale_if_a_local_map_appears_on_recovery() {
    let empty = json!({});
    let shared = json!({"spend_limits":{"project":{"billing":{"day_usd":10}}}});
    let mut state = state(empty.clone(), shared.clone());
    assert!(state.accept_shows(settings::key(), fleet_pair(2, &empty, shared.clone())));
    let mut editors = Editors::default();
    let billing = project("billing");
    let first = begin_edit(&mut editors, &mut state, 1, &billing, "15");
    editors.done(1, first).unwrap();
    let pending = begin_edit(&mut editors, &mut state, 1, &billing, "17");
    assert_eq!(
        editors.type_row(1, pending, &mut state, [Some("17.."), None]),
        Ok(false)
    );
    unread_project(&mut state, shared.clone());
    assert!(editors.close_window(1, &mut state));
    assert!(state.drafts[&settings::key()].held().is_empty());
    assert_eq!(
        intent(&state, Category::Project).rows(),
        &[("billing".into(), daily(1500))]
    );
    let local = json!({"spend_limits":{"project":{"billing":{"day_usd":11}}}});
    assert!(state.accept_shows(settings::key(), fleet_pair(4, &local, shared)));
    let kept = intent(&state, Category::Project);
    assert!(kept.is_stale());
    assert_eq!(kept.kind(), Kind::SharedCopy);
    assert_eq!(kept.rows(), &[("billing".into(), daily(1500))]);
    assert!(state.drafts[&settings::key()].held().is_empty());
    assert!(state.draft_plan_inputs(&settings::key()).is_none());
    assert_eq!(editors.open(1, &billing, &state), Err(EditorRefusal::Stale));
}

#[test]
fn accepted_unknown_and_stale_local_reads_never_rewrite_kept_row_intent() {
    let category = Category::Project;
    let scope = project("billing");
    let blank = json!({});
    let shared = json!({"spend_limits":{"project":{"billing":{"day_usd":10}}}});
    let mut state = state(blank.clone(), shared.clone());
    let mut editors = Editors::default();
    let ticket = begin_edit(&mut editors, &mut state, 1, &scope, "15");
    let mut unknown = fleet_pair(2, &blank, shared.clone());
    unknown.shown.layers.retain(|layer| layer.layer != "user");
    assert!(state.accept_shows(settings::key(), unknown));
    assert_eq!(editors.seed(&state, &scope), None);
    assert_eq!(
        editors.type_row(1, ticket, &mut state, [Some("99"), None]),
        Ok(false)
    );
    assert!(editors.review_blocked().is_some());
    assert_eq!(
        intent(&state, category).rows(),
        &[("billing".into(), daily(1500))]
    );
    assert!(!intent(&state, category).is_stale());
    assert!(state.drafts[&settings::key()].held().is_empty());

    let local = json!({"spend_limits":{"project":{"billing":{"day_usd":11}}}});
    assert!(state.accept_shows(settings::key(), fleet_pair(3, &local, shared.clone())));
    assert_eq!(
        editors.type_row(1, ticket, &mut state, [Some("99"), None]),
        Err(EditorRefusal::Stale)
    );
    assert_eq!(editors.review_blocked(), None);
    assert_eq!(editors.open(1, &scope, &state), Err(EditorRefusal::Stale));
    let stale = intent(&state, category);
    assert!(stale.is_stale());
    assert_eq!(stale.kind(), Kind::SharedCopy);
    assert_eq!(stale.rows(), &[("billing".into(), daily(1500))]);
    assert_eq!(editors.change_count(&state), 1);
    assert!(state.drafts[&settings::key()].held().is_empty());

    let sign_in = begin_edit(
        &mut editors,
        &mut state,
        2,
        &Scope::SignIn("one".into()),
        "2",
    );
    assert!(state.accept_shows(settings::key(), fleet_pair(4, &blank, shared)));
    assert_eq!(
        editors.type_row(1, ticket, &mut state, [Some("99"), None]),
        Err(EditorRefusal::Stale)
    );
    assert!(intent(&state, category).is_stale());
    assert_eq!(
        intent(&state, category).rows(),
        &[("billing".into(), daily(1500))]
    );
    assert_eq!(editors.done(2, sign_in), Ok(()));
    assert_eq!(
        held(&state, Category::SignIn),
        &EditAction::Set(json!({"one":{"day_usd":2}}))
    );
    assert!(state.draft_plan_inputs(&settings::key()).is_none());
}

#[test]
fn a_removed_local_map_voids_its_editors_even_if_the_next_read_is_unreadable() {
    let key = settings::key();
    let category = Category::Project;
    let local = json!({"spend_limits":{"project":{"billing":{"day_usd":9}}}});
    let shared = json!({"spend_limits":{"project":{"billing":{"day_usd":10}}}});
    let mut state = state(local.clone(), local.clone());
    assert!(state.accept_shows(key.clone(), fleet_pair(2, &local, shared.clone())));
    let mut editors = Editors::default();
    let billing = project("billing");
    let website = project("website");
    let ticket = begin_edit(&mut editors, &mut state, 1, &billing, "15");
    let sibling = editors.open(2, &website, &state).unwrap();
    let other = begin_edit(
        &mut editors,
        &mut state,
        3,
        &Scope::SignIn("one".into()),
        "2",
    );

    let removed = fleet_pair(2, &json!({}), shared.clone());
    assert!(state.accept_shows(key.clone(), removed));
    assert!(editors.outdated(&state));
    assert!(intent(&state, category).is_stale());
    assert_eq!(intent(&state, category).kind(), Kind::LocalEdit);
    assert_eq!(
        intent(&state, category).rows(),
        &[("billing".into(), daily(1500))]
    );
    assert!(
        state.drafts[&key]
            .held()
            .iter()
            .all(|edit| edit.path != category.path())
    );
    assert!(state.draft_plan_inputs(&key).is_none());
    assert_eq!(
        held(&state, Category::SignIn),
        &EditAction::Set(json!({"one":{"day_usd":2}}))
    );

    let mut unreadable = fleet_pair(3, &json!({}), shared.clone());
    unreadable
        .shown
        .layers
        .retain(|layer| layer.layer != "user");
    assert!(state.accept_shows(key.clone(), unreadable));
    assert_eq!(
        editors.close(1, ticket, &mut state),
        Err(EditorRefusal::Stale)
    );
    editors.prune(&state);
    assert!(editors.editor(&website).is_none());
    assert_eq!(editors.done(2, sibling), Err(EditorRefusal::Stale));
    assert_eq!(editors.done(3, other), Ok(()));
    assert!(state.accept_shows(key.clone(), fleet_pair(4, &local, shared)));
    assert_eq!(editors.open(1, &billing, &state), Err(EditorRefusal::Stale));
    state.draft_forms(&key).unwrap().revert(category.path());
    let reopened = begin_edit(&mut editors, &mut state, 1, &billing, "17");
    assert_ne!(reopened, ticket);
    assert_eq!(
        held(&state, category),
        &EditAction::Set(json!({"billing":{"day_usd":17}}))
    );
    assert_eq!(
        held(&state, Category::SignIn),
        &EditAction::Set(json!({"one":{"day_usd":2}}))
    );
}

#[test]
fn a_stale_restore_keeps_its_original_map_for_comparison_until_a_new_action() {
    let key = settings::key();
    let category = Category::Project;
    let local = json!({"spend_limits":{"project":{"billing":{"day_usd":15}}}});
    let replacement = json!({"spend_limits":{"project":{}}});
    let shared = json!({"spend_limits":{"project":{"website":{"day_usd":5}}}});
    let mut state = state(local.clone(), local.clone());
    let frozen = fleet_pair(2, &local, shared.clone());
    assert!(state.accept_shows(key.clone(), frozen.clone()));
    assert_eq!(
        named_maps::stage_restore(&mut state, category.path()),
        Ok(true)
    );
    let mut fresh_shared = shared;
    fresh_shared["spend_limits"]["project"]["website"]["day_usd"] = json!(6);
    let fresh = fleet_pair(2, &replacement, fresh_shared);
    assert!(state.accept_shows(key.clone(), fresh.clone()));
    let draft = &state.drafts[&key];
    let schema = state.schemas[settings::MODULE].as_ref().unwrap();
    assert_eq!(
        intent(&state, category).starting_user(),
        local.pointer(category.path())
    );
    assert!(draft.held().is_empty());
    assert!(state.draft_plan_inputs(&key).is_none());
    assert_eq!(
        named::review_pair(draft, category, schema, Ok(&fresh))
            .unwrap()
            .comparison,
        Err(Refusal::Stale)
    );
    let stale = named::stale_pair(draft, category, schema, &frozen, Ok(&fresh)).unwrap();
    assert!(stale.discard_only);
    assert_eq!(stale.kind, Kind::Restore);
    assert!(stale.kept.is_empty());
    let rows = stale.shared.unwrap().rows;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "website");
    assert_eq!(rows[0].periods[0].before, Some(json!(5)));
    assert_eq!(rows[0].periods[0].after, Some(json!(6)));
    assert!(state.drafts[&key].held().is_empty());

    assert_eq!(
        named_maps::stage_restore(&mut state, category.path()),
        Ok(true)
    );
    assert!(!intent(&state, category).is_stale());
    assert_eq!(
        intent(&state, category).starting_user(),
        replacement.pointer(category.path())
    );
    assert_eq!(held(&state, category), &EditAction::Remove);
}

#[test]
fn fleet_preview_requires_complete_local_leaf_sources_and_no_default_limits() {
    let category = Category::Project;
    let path = category.path();
    let local = json!({"spend_limits":{"project":{
        "billing/~":{"day_usd":15,"month_usd":20}, "empty":{}
    }}});
    let shared = json!({"spend_limits":{"project":{"billing/~":{"day_usd":10,"month_usd":20}}}});
    let state = state(local.clone(), local.clone());
    let schema = state.schemas[settings::MODULE].as_ref().unwrap();
    let known = fleet_pair(2, &local, shared.clone());
    assert_eq!(
        category.shared_preview(schema, &known),
        Ok(shared.pointer(path))
    );

    for (source, wrong) in [
        ("/spend_limits/project/billing~1~0/day_usd", None),
        ("/spend_limits/project/billing~1~0/month_usd", Some("fleet")),
        ("/spend_limits/project/empty", None),
        (path, Some("user")),
    ] {
        let mut bad = known.clone();
        match wrong {
            Some(layer) => {
                bad.shown.sources.insert(source.into(), layer.into());
            }
            None => {
                bad.shown.sources.remove(source);
            }
        }
        assert_eq!(
            category.shared_preview(schema, &bad),
            Err(Refusal::ContradictoryRead)
        );
    }
    let mut bad = known.clone();
    bad.shown.effective["spend_limits"]["project"]["billing/~"]["day_usd"] = json!(17);
    assert_eq!(
        category.shared_preview(schema, &bad),
        Err(Refusal::ContradictoryRead)
    );
    bad = known;
    bad.shown.layers.retain(|layer| layer.layer != "default");
    assert_eq!(
        category.shared_preview(schema, &bad),
        Err(Refusal::PreviewUnavailable)
    );

    let empty = json!({"spend_limits":{"project":{}}});
    let mut empty_pair = fleet_pair(2, &empty, shared.clone());
    assert_eq!(
        category.shared_preview(schema, &empty_pair),
        Ok(shared.pointer(path))
    );
    empty_pair.shown.sources.remove(path);
    assert_eq!(
        category.shared_preview(schema, &empty_pair),
        Err(Refusal::ContradictoryRead)
    );
    empty_pair.shown.sources.insert(path.into(), "user".into());
    empty_pair.shown.layers[0].document = empty.clone();
    assert_eq!(
        category.shared_preview(schema, &empty_pair),
        Ok(shared.pointer(path))
    );
    empty_pair.shown.layers[0].document =
        json!({"spend_limits":{"project":{"default":{"day_usd":1}}}});
    assert_eq!(
        category.shared_preview(schema, &empty_pair),
        Err(Refusal::PreviewUnavailable)
    );
    empty_pair.shown.effective = shared;
    assert_eq!(
        category.shared_preview(schema, &empty_pair),
        Err(Refusal::ContradictoryRead)
    );
}

#[test]
fn an_inherited_fleet_copy_requires_a_matched_and_complete_upper_read() {
    let category = Category::Project;
    let blank = json!({});
    let empty = json!({"spend_limits":{"project":{}}});
    let shared = json!({"spend_limits":{"project":{
        "billing":{"day_usd":10}, "sibling":{"day_usd":2}
    }}});
    let mut state = state(blank.clone(), blank.clone());
    let schema = state.schemas[settings::MODULE].as_ref().unwrap();
    let pair = fleet_pair(2, &blank, blank.clone());
    assert_eq!(category.shared_preview(schema, &pair), Ok(None));
    let mut pair = fleet_pair(2, &blank, empty);
    assert_eq!(category.shared_preview(schema, &pair), Ok(Some(&json!({}))));
    pair.above.effective = blank.clone();
    pair.above.sources.clear();
    assert_eq!(
        category.shared_preview(schema, &pair),
        Err(Refusal::ContradictoryRead)
    );
    let mut pair = fleet_pair(2, &blank, shared);
    pair.above.base_generation += 1;
    assert_eq!(
        category.shared_preview(schema, &pair),
        Err(Refusal::ChangedRead)
    );
    pair.above.base_generation -= 1;
    pair.above.module_id = "other".into();
    assert_eq!(
        category.shared_preview(schema, &pair),
        Err(Refusal::ChangedRead)
    );
    pair.above.module_id = settings::MODULE.into();
    pair.above.effective["spend_limits"]["project"]
        .as_object_mut()
        .unwrap()
        .remove("sibling");
    assert_eq!(
        category.shared_preview(schema, &pair),
        Err(Refusal::ContradictoryRead)
    );
    assert!(state.accept_shows(settings::key(), pair));
    assert!(
        Editors::<u64>::default()
            .open(1, &project("billing"), &state)
            .is_err()
    );
    assert!(state.drafts.is_empty());
}

#[test]
fn replay_keeps_a_siblings_edit_and_the_refreshed_unedited_periods_in_order() {
    let category = Category::Project;
    let mut state = state(
        json!({}),
        json!({"spend_limits":{"project":{
            "website":{"month_usd":12,"day_usd":5},
            "billing":{"month_usd":20.123,"day_usd":10},
            "design":{"day_usd":7,"month_usd":18}
        }}}),
    );
    let (a, b) = (project("billing"), project("website"));
    let mut editors = Editors::default();
    let (t1, t2) = (ticket(&mut editors), ticket(&mut editors));
    let mut billing = named_maps::open_row(&state, &a, t1).unwrap();
    let mut site = named_maps::open_row(&state, &b, t2).unwrap();
    assert_eq!(
        named_maps::stage_row(&mut state, &a, t1, &mut billing, daily(1500)),
        Ok(true)
    );
    assert_eq!(
        named_maps::stage_row(&mut state, &b, t2, &mut site, daily(600)),
        Ok(true)
    );
    let mut fresh = state.show_pairs[&settings::key()].clone();
    fresh.shown.effective["spend_limits"]["project"] = json!({
        "website":{"month_usd":12.345,"day_usd":5},
        "billing":{"month_usd":20.123,"day_usd":15},
        "design":{"day_usd":0,"month_usd":18},
        "new":{"day_usd":1}
    });
    let expected = r#"{"website":{"month_usd":12.345,"day_usd":6},"billing":{"month_usd":20.123,"day_usd":15},"design":{"day_usd":0,"month_usd":18},"new":{"day_usd":1}}"#;
    let schema = state.schemas[settings::MODULE].as_ref().unwrap();
    let EditAction::Set(map) = intent(&state, category).action(schema, &fresh).unwrap() else {
        panic!("lost the local copy")
    };
    assert_eq!(map.to_string(), expected);
    assert_eq!(
        named_maps::stage_row(&mut state, &b, t2, &mut site, Changes::default()),
        Ok(true)
    );
    assert_eq!(
        intent(&state, category).rows(),
        &[("billing".into(), daily(1500))]
    );
    assert_eq!(
        named_maps::stage_row(&mut state, &a, t1, &mut billing, Changes::default()),
        Ok(true)
    );
    assert!(!state.drafts.contains_key(&settings::key()));
}

#[test]
fn first_named_edit_keeps_the_entire_shared_map() {
    for (name, category, row) in [
        ("project", Category::Project, project("billing/~")),
        (
            "alfonso",
            Category::Alfonso,
            Scope::Alfonso("billing/~".into()),
        ),
        (
            "sign_in",
            Category::SignIn,
            Scope::SignIn("billing/~".into()),
        ),
    ] {
        let mut state = state(
            json!({}),
            json!({"spend_limits": {(name): {
                "website":{"day_usd":5.125,"month_usd":0},
                "billing/~":{"month_usd":20.123,"day_usd":10},
                "design":{"day_usd":7,"month_usd":18}
            }}}),
        );
        assert_eq!(named_maps::seed(&state, &row), Ok((Some(1000), Some(2012))));
        assert_eq!(stage(&mut state, &row, daily(1500)), Ok(true));
        let expected = json!({
            "website":{"day_usd":5.125,"month_usd":0},
            "billing/~":{"month_usd":20.123,"day_usd":15},
            "design":{"day_usd":7,"month_usd":18}
        });
        assert_eq!(held(&state, category), &EditAction::Set(expected.clone()));
        let EditAction::Set(value) = held(&state, category) else {
            panic!("the whole map is set")
        };
        assert_eq!(
            value.to_string(),
            expected.to_string(),
            "map and period order stay as read"
        );
        assert_eq!(state.drafts[&settings::key()].held().len(), 1);
        let intent = intent(&state, category);
        assert_eq!(intent.kind(), Kind::SharedCopy);
        assert_eq!(intent.starting_user(), None);
        assert_eq!(intent.rows(), &[("billing/~".into(), daily(1500))]);
    }
}

#[test]
fn unknown_never_uses_user_sources_as_a_document() {
    let category = Category::Project;
    let row = project("billing");
    let mut state = state(
        json!({}),
        json!({"spend_limits":{"project":{"billing":{"day_usd":9}}}}),
    );
    let show = &mut state.show_pairs.get_mut(&settings::key()).unwrap().shown;
    show.layers.retain(|layer| layer.layer != "user");
    show.sources.insert(
        format!("{}/billing/day_usd", category.path()),
        "user".into(),
    );
    assert_eq!(named_maps::seed(&state, &row), Err(Refusal::Unread));
    assert_eq!(stage(&mut state, &row, daily(1500)), Err(Refusal::Unread));
    assert_eq!(
        named_maps::stage_restore(&mut state, category.path()),
        Err(Refusal::Unread)
    );
    assert!(state.drafts.is_empty());

    state.show_pairs.clear();
    assert_eq!(named_maps::seed(&state, &row), Err(Refusal::Unread));
    assert_eq!(stage(&mut state, &row, daily(1500)), Err(Refusal::Unread));
    assert_eq!(
        named_maps::stage_restore(&mut state, category.path()),
        Err(Refusal::Unread)
    );
    assert!(state.drafts.is_empty());
}

#[test]
fn absent_map_allows_a_first_entry_but_not_restore() {
    let category = Category::Project;
    let row = project("billing");
    let mut state = state(json!({}), json!({}));
    assert_eq!(named_maps::seed(&state, &row), Ok((None, None)));
    assert_eq!(
        named_maps::stage_restore(&mut state, category.path()),
        Err(Refusal::NoLocalMap)
    );
    assert!(state.drafts.is_empty());
    assert_eq!(stage(&mut state, &row, daily(0)), Ok(true));
    assert_eq!(
        held(&state, category),
        &EditAction::Set(json!({"billing":{"day_usd":0}}))
    );
    assert_eq!(intent(&state, category).kind(), Kind::SharedCopy);
}

#[test]
fn empty_local_map_wins_over_the_shown_list_and_can_be_restored() {
    let category = Category::Project;
    let row = project("billing");
    let mut state = state(
        json!({"spend_limits":{"project":{}}}),
        json!({
            "spend_limits":{"project":{"billing":{"day_usd":14,"month_usd":20}, "website":{"day_usd":6}}}
        }),
    );
    assert_eq!(named_maps::seed(&state, &row), Ok((None, None)));
    assert_eq!(stage(&mut state, &row, daily(1500)), Ok(true));
    assert_eq!(
        held(&state, category),
        &EditAction::Set(json!({"billing":{"day_usd":15}}))
    );
    assert_eq!(intent(&state, category).kind(), Kind::LocalEdit);
    assert_eq!(intent(&state, category).starting_user(), Some(&json!({})));
    assert_eq!(
        named_maps::stage_restore(&mut state, category.path()),
        Ok(true)
    );
    assert_eq!(held(&state, category), &EditAction::Remove);
    assert_eq!(intent(&state, category).kind(), Kind::Restore);
    assert_eq!(intent(&state, category).starting_user(), Some(&json!({})));
}

#[test]
fn a_new_restore_uses_the_current_local_map_not_the_old_record() {
    let category = Category::Project;
    let original = json!({"spend_limits":{"project":{"billing":{"day_usd":9,"month_usd":11}}}});
    let reordered = json!({"spend_limits":{"project":{"billing":{"month_usd":11,"day_usd":9}}}});
    let mut state = state(original.clone(), original);
    assert_eq!(
        named_maps::stage_restore(&mut state, category.path()),
        Ok(true)
    );
    assert_eq!(
        named_maps::stage_restore(&mut state, category.path()),
        Ok(false)
    );
    test_data::resave(&mut state, 2, reordered.clone());
    assert_eq!(
        intent(&state, category).action(
            state.schemas[settings::MODULE].as_ref().unwrap(),
            &state.show_pairs[&settings::key()]
        ),
        Err(Refusal::Stale)
    );
    assert_eq!(
        named_maps::stage_restore(&mut state, category.path()),
        Ok(true)
    );
    assert_eq!(
        intent(&state, category)
            .starting_user()
            .unwrap()
            .to_string(),
        reordered.pointer(category.path()).unwrap().to_string()
    );
    assert_eq!(held(&state, category), &EditAction::Remove);
}

#[test]
fn malformed_input_is_refused_even_when_it_is_not_the_row_being_edited() {
    let row = project("billing");
    for map in [
        json!([]),
        json!({"sibling":[]}),
        json!({"sibling":{"day_usd":"4"}}),
        json!({"sibling":{"month_usd":-1}}),
        json!({"sibling":{"day_usd":1000001}}),
    ] {
        let settings = json!({"spend_limits":{"project":map}});
        for user in [settings.clone(), json!({})] {
            let mut state = state(user, settings.clone());
            assert_eq!(named_maps::seed(&state, &row), Err(Refusal::Malformed));
            assert_eq!(
                stage(&mut state, &row, daily(1500)),
                Err(Refusal::Malformed)
            );
            assert_eq!(
                named_maps::stage_restore(&mut state, Category::Project.path()),
                Err(Refusal::Malformed)
            );
            assert!(state.drafts.is_empty());
        }
    }
}

#[test]
fn clearing_changes_only_the_selected_period_then_keeps_an_explicit_empty_map() {
    let category = Category::Project;
    let row = project("billing");
    let local = json!({"spend_limits":{"project":{"billing":{"month_usd":7.123,"day_usd":9}}}});
    let mut state = state(local.clone(), local);
    assert_eq!(
        stage(
            &mut state,
            &row,
            Changes {
                day: Some(None),
                month: None
            }
        ),
        Ok(true)
    );
    assert_eq!(
        held(&state, category),
        &EditAction::Set(json!({"billing":{"month_usd":7.123}}))
    );
    assert_eq!(
        stage(
            &mut state,
            &row,
            Changes {
                day: Some(None),
                month: Some(None)
            }
        ),
        Ok(true)
    );
    assert_eq!(held(&state, category), &EditAction::Set(json!({})));
    assert_eq!(intent(&state, category).kind(), Kind::LocalEdit);
    assert_eq!(stage(&mut state, &row, Changes::default()), Ok(true));
    assert!(!state.drafts.contains_key(&settings::key()));
}

#[test]
fn staged_result_must_not_break_key_period_or_amount_rules() {
    let mut schema = marked();
    let field = &mut schema["properties"]["spend_limits"]["properties"]["project"];
    let pattern = field["patternProperties"][".*"].clone();
    field["patternProperties"] = json!({"^billing$":pattern});
    field["patternProperties"]["^billing$"]["required"] = json!(["day_usd"]);
    let mut state = test_data::state_with(test_data::schema_of(schema, "restricted"), json!({}));
    let row = project("billing");
    assert_eq!(
        stage(&mut state, &project("other"), daily(100)),
        Err(Refusal::NotRepresentable)
    );
    assert_eq!(
        stage(&mut state, &row, daily(100_000_001)),
        Err(Refusal::NotRepresentable)
    );
    assert_eq!(
        stage(
            &mut state,
            &row,
            Changes {
                day: None,
                month: Some(Some(340))
            }
        ),
        Err(Refusal::NotRepresentable)
    );
    assert!(state.drafts.is_empty());
    assert_eq!(stage(&mut state, &row, daily(340)), Ok(true));
    assert_eq!(
        held(&state, Category::Project),
        &EditAction::Set(json!({"billing":{"day_usd":3.4}}))
    );
}

#[test]
fn only_the_exact_three_marked_maps_take_the_named_map_operations() {
    let mut schema = test_data::declared();
    let spend = &mut schema["properties"]["spend_limits"];
    spend["x-ck-fleet"] = json!(true);
    spend["properties"]["project"]["patternProperties"][".*"]["x-ck-fleet"] = json!(true);
    for path in [
        media::PATH,
        "/spend_limits/overall",
        "/spend_limits/alfonso_default",
    ] {
        schema
            .pointer_mut(&format!(
                "/properties/spend_limits/properties/{}",
                path.rsplit('/').next().unwrap()
            ))
            .unwrap()["x-ck-fleet"] = json!(true);
    }
    let mut state = test_data::state_with(test_data::schema_of(schema, "other-marks"), json!({}));
    let project = Category::Project.path();
    assert_eq!(
        stage(&mut state, &self::project("billing"), daily(100)),
        Err(Refusal::Unmarked)
    );
    assert_eq!(
        named_maps::stage_restore(&mut state, project),
        Err(Refusal::Unmarked)
    );
    for path in [
        media::PATH,
        "/spend_limits/overall",
        "/spend_limits/alfonso_default",
        "/spend_limits/project/billing",
    ] {
        assert_eq!(Category::at(path), None, "no named-map copy at {path}");
        assert_eq!(
            named_maps::stage_restore(&mut state, path),
            Err(Refusal::UnsupportedUnit)
        );
    }
    for scope in [Scope::Overall, Scope::EveryAlfonso] {
        assert_eq!(
            stage(&mut state, &scope, daily(100)),
            Err(Refusal::UnsupportedUnit)
        );
    }
    assert!(state.drafts.is_empty());
}

#[test]
fn values_equal_to_the_shared_list_can_still_make_an_explicit_local_copy() {
    let category = Category::Project;
    let values = json!({"billing":{"day_usd":9}});
    let mut state = state(json!({}), json!({"spend_limits":{"project":values}}));
    assert_eq!(stage(&mut state, &project("billing"), daily(900)), Ok(true));
    assert_eq!(held(&state, category), &EditAction::Set(values));
    assert_eq!(
        intent(&state, category).rows(),
        &[("billing".into(), daily(900))]
    );
}

#[test]
fn ticket_identity_checks_the_exact_row_and_only_its_revision() {
    let mut state = state(json!({}), json!({}));
    let mut editors = Editors::default();
    let billing = project("billing");
    let website = project("website");
    let a = ticket(&mut editors);
    let b = ticket(&mut editors);
    let duplicate = ticket(&mut editors);
    let mut bill = named_maps::open_row(&state, &billing, a).unwrap();
    let mut web = named_maps::open_row(&state, &website, b).unwrap();
    let mut old = named_maps::open_row(&state, &billing, duplicate).unwrap();

    assert_eq!(
        named_maps::stage_row(&mut state, &billing, b, &mut bill, daily(100)),
        Err(Refusal::Stale)
    );
    assert_eq!(
        named_maps::stage_row(&mut state, &website, a, &mut bill, daily(100)),
        Err(Refusal::Stale)
    );
    assert_eq!(
        named_maps::stage_row(
            &mut state,
            &Scope::Alfonso("billing".into()),
            a,
            &mut bill,
            daily(100)
        ),
        Err(Refusal::Stale)
    );
    assert!(state.drafts.is_empty());
    assert_eq!(
        named_maps::stage_row(&mut state, &billing, a, &mut bill, daily(100)),
        Ok(true)
    );
    assert_eq!(
        named_maps::stage_row(&mut state, &website, b, &mut web, daily(200)),
        Ok(true)
    );
    assert_eq!(
        named_maps::stage_row(&mut state, &billing, duplicate, &mut old, daily(300)),
        Err(Refusal::Stale)
    );
    assert_eq!(
        named_maps::stage_row(&mut state, &billing, a, &mut bill, daily(400)),
        Ok(true)
    );
    assert_eq!(
        held(&state, Category::Project),
        &EditAction::Set(json!({"billing":{"day_usd":4},"website":{"day_usd":2}}))
    );
}

#[test]
fn a_restore_and_an_external_local_change_invalidate_row_proofs() {
    let category = Category::Project;
    let row = project("billing");
    let local = json!({"spend_limits":{"project":{"billing":{"day_usd":9}}}});
    let mut state = state(local.clone(), local);
    let ticket = ticket(&mut Editors::default());
    let mut proof = named_maps::open_row(&state, &row, ticket).unwrap();
    assert_eq!(
        named_maps::stage_restore(&mut state, category.path()),
        Ok(true)
    );
    assert_eq!(
        named_maps::stage_row(&mut state, &row, ticket, &mut proof, daily(1000)),
        Err(Refusal::ConflictingRestore)
    );
    assert_eq!(held(&state, category), &EditAction::Remove);

    state
        .draft_forms(&settings::key())
        .unwrap()
        .revert(category.path());
    proof = named_maps::open_row(&state, &row, ticket).unwrap();
    assert_eq!(
        named_maps::stage_row(&mut state, &row, ticket, &mut proof, daily(1200)),
        Ok(true)
    );
    let sign_in = Scope::SignIn("one".into());
    assert_eq!(stage(&mut state, &sign_in, daily(200)), Ok(true));
    test_data::resave(
        &mut state,
        2,
        json!({"spend_limits":{"project":{"billing":{"day_usd":11}}}}),
    );
    assert_eq!(
        named_maps::stage_row(&mut state, &row, ticket, &mut proof, daily(1000)),
        Err(Refusal::Stale)
    );
    let record = intent(&state, category);
    assert_eq!(
        record.starting_user(),
        Some(&json!({"billing":{"day_usd":9}}))
    );
    assert_eq!(record.row_changes("billing"), daily(1200));
    assert_eq!(
        record.action(
            state.schemas[settings::MODULE].as_ref().unwrap(),
            &state.show_pairs[&settings::key()]
        ),
        Err(Refusal::Stale)
    );
    assert_eq!(stage(&mut state, &sign_in, daily(300)), Ok(true));
    assert_eq!(
        held(&state, Category::SignIn),
        &EditAction::Set(json!({"one":{"day_usd":3}}))
    );
}

#[test]
fn a_discarded_or_replaced_draft_cannot_be_used_by_an_old_ticket() {
    let mut state = state(json!({}), json!({}));
    let mut editors = Editors::default();
    let row = project("billing");
    let category = Category::Project;
    let old = ticket(&mut editors);
    let mut proof = named_maps::open_row(&state, &row, old).unwrap();
    assert_eq!(
        named_maps::stage_row(&mut state, &row, old, &mut proof, daily(200)),
        Ok(true)
    );
    assert!(LevelReview::default().discard_draft(&mut state, &settings::key(), Owner(1)));
    assert!(state.drafts.is_empty());
    assert_eq!(
        named_maps::stage_row(&mut state, &row, old, &mut proof, daily(300)),
        Err(Refusal::Stale)
    );
    let new = ticket(&mut editors);
    let mut replacement = named_maps::open_row(&state, &row, new).unwrap();
    assert_eq!(
        named_maps::stage_row(&mut state, &row, new, &mut replacement, daily(200)),
        Ok(true)
    );
    assert_eq!(
        named_maps::stage_row(&mut state, &row, old, &mut proof, daily(300)),
        Err(Refusal::Stale)
    );
    assert_eq!(
        named_maps::stage_row(&mut state, &row, new, &mut replacement, daily(500)),
        Ok(true)
    );

    assert!(crate::panes::settings::state::take_schema(
        &mut state,
        settings::MODULE.into(),
        Ok(test_data::schema_of(marked(), "replacement"))
    ));
    let draft = &state.drafts[&settings::key()];
    assert!(draft.named_map_intent(category).is_none());
    assert!(draft.held().is_empty());
    assert_eq!(
        named_maps::stage_row(&mut state, &row, new, &mut replacement, daily(300)),
        Err(Refusal::Stale)
    );
    assert_eq!(stage(&mut state, &row, daily(600)), Ok(true));
    assert_eq!(
        held(&state, category),
        &EditAction::Set(json!({"billing":{"day_usd":6}}))
    );

    state.schemas.remove(settings::MODULE);
    assert_eq!(stage(&mut state, &row, daily(700)), Err(Refusal::Unread));
    assert!(state.draft_plan_inputs(&settings::key()).is_none());
}

#[test]
fn marked_maps_never_take_a_payload_without_a_typed_record() {
    let category = Category::Project;
    let row = project("billing");
    let key = settings::key();
    let mut state = test_data::state(json!({}));
    let payload = json!({"billing":{"day_usd":15}});
    let mut forms = state.draft_forms(&key).unwrap();
    assert!(!forms.stage(category.path(), EditAction::Set(payload.clone())));
    assert!(forms.draft().held().is_empty());
    // A schema change must still reject an old untyped payload even
    // though the public staging path can no longer introduce one.
    forms.seed_unrecorded_map(category, payload.clone());
    assert!(crate::panes::settings::state::take_schema(
        &mut state,
        settings::MODULE.into(),
        Ok(test_data::schema_of(marked(), "replacement"))
    ));
    assert!(state.draft_plan_inputs(&key).is_none());
    assert!(state.drafts[&key].held().is_empty());
    assert_eq!(
        stage(&mut state, &row, daily(1400)),
        Err(Refusal::UnrecordedEdit)
    );
    assert!(
        !state
            .draft_forms(&key)
            .unwrap()
            .stage(category.path(), EditAction::Set(payload))
    );

    let module = DraftKey::new(settings::MODULE, Level::User);
    assert!(state.accept_shows(module.clone(), test_data::pair(1, &json!({}))));
    let mut generic = state.draft_forms(&module).unwrap();
    assert!(!generic.stage(
        "/spend_limits/overall",
        EditAction::Set(json!({"day_usd":3}))
    ));
    assert!(generic.draft().held().is_empty());
    assert!(generic.stage("/harness_ingest/enabled", EditAction::Set(json!(false))));
    assert_eq!(generic.draft().held()[0].path, "/harness_ingest/enabled");
    assert_eq!(
        state.drafts[&module].held().len(),
        1,
        "the generic form's own admission rules still apply"
    );
}
