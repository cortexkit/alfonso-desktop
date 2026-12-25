use alfonso_core::{
    panes::spending::shared::{approve_shared_limit, shared_limit_summary},
    panes::{
        settings::shared::{admit_edit, admit_with_pair},
        spending::{
            Scope, Span, draft,
            money::NotAmount,
            settings as spend_settings,
            shared::{Amounts, Change, Input, InputError, ReadError, Row, StagedEdit},
        },
    },
};
use subc_control::AppConfirmRequest;

use super::*;

const APPROVED_REVISION: u64 = u64::MAX - 7;
const GENERATION: u64 = 41;

fn spending_schema(scope: &Scope, unmarked: &[Span]) -> Schema {
    // Vary the marks independently without changing the recorded schema.
    let period = |span| {
        let mut field = json!({
            "type":"number", "minimum":0, "maximum":1000000,
            "x-ck-layers":["user"], "x-ck-required":false,
        });
        if !unmarked.contains(&span) {
            field["x-ck-fleet"] = json!(true);
        }
        field
    };
    let row = spend_settings::object(scope);
    let name = row.rsplit('/').next().unwrap();
    schema(
        spend_settings::MODULE,
        json!({"type":"object", "properties":{
            "spend_limits":{"type":"object", "properties":{
                (name):{"type":"object", "properties":{
                    "day_usd":period(Span::Day), "month_usd":period(Span::Month),
                }},
            }},
        }}),
    )
}

fn sample(scope: &Scope, shared: [Option<u64>; 2], local: [Option<u64>; 2]) -> ShowPair {
    let shown =
        include_str!("../../../../fixtures/config-settings-v1/fleet-split-h-day-here-show.json");
    let above = include_str!(
        "../../../../fixtures/config-settings-v1/fleet-split-h-day-here-show-through-fleet.json"
    );
    let read = |fixture, here| {
        let mut sample: Value = serde_json::from_str(fixture).unwrap();
        let show = &mut sample["reply"];
        show["module_id"] = json!(spend_settings::MODULE);
        show["base_generation"] = json!(GENERATION);
        let row = spend_settings::object(scope);
        let later = if here { local } else { [None, None] };
        let [day, month] = [0, 1].map(|i| later[i].or(shared[i]));
        let limits = |day: Option<u64>, month: Option<u64>| {
            let mut limits = serde_json::Map::new();
            for (name, amount) in [(spend_settings::DAY, day), (spend_settings::MONTH, month)] {
                if let Some(amount) = amount {
                    limits.insert(name.into(), json!(amount));
                }
            }
            Value::Object(limits)
        };
        *show["effective"].pointer_mut(&row).unwrap() = limits(day, month);
        *show["layers"][1]["document"].pointer_mut(&row).unwrap() = limits(shared[0], shared[1]);
        if here {
            let name = row.rsplit('/').next().unwrap();
            show["layers"][2]["document"]["spend_limits"][name] = limits(local[0], local[1]);
        }
        let sources = show["sources"].as_object_mut().unwrap();
        for (i, span) in [Span::Day, Span::Month].into_iter().enumerate() {
            let leaf = draft::period_path(scope, span);
            match (later[i], shared[i]) {
                (Some(_), _) => sources.insert(leaf, json!("user")),
                (None, Some(_)) => sources.insert(leaf, json!("fleet")),
                (None, None) => sources.remove(&leaf),
            };
        }
        decode_show(&serde_json::to_vec(show).unwrap()).unwrap()
    };
    ShowPair {
        shown: read(shown, true),
        above: read(above, false),
    }
}

fn start(staged: &StagedEdit, rules: &Rules) -> (Pending, PairTicket) {
    Pending::begin(OWNER, staged.review_draft(), rules, Some(MACHINE))
        .unwrap_or_else(|review| panic!("expected a pending review, got {:?}", review.state()))
}

fn request(staged: &StagedEdit, rules: &Rules) -> (Pending, PlanRequest) {
    let (mut pending, ticket) = start(staged, rules);
    let draft = staged.review_draft();
    let base = status(pending.pair_finished(
        &ticket,
        staged.checked_reply(Some(pair_reply(&ticket, draft.schema, draft.reference))),
        rules,
        Some(MACHINE),
    ));
    let request = plan(pending.status_finished(&base, None, Some(&[]), rules, Some(MACHINE)));
    (pending, request)
}

fn prepare_spending(staged: &StagedEdit, rules: &Rules) -> Finished {
    let (mut pending, request) = request(staged, rules);
    let edit = staged.review_draft().edit;
    let payload = json!({"set": match &edit.action {
        EditAction::Set(value) => value,
        EditAction::Remove => panic!("expected a set in these reviews"),
    }});
    let reply = synthetic_plan(edit, 2, PREDECESSOR, &payload);
    let post = status(pending.plan_finished(request.ticket, Ok(reply), rules, Some(MACHINE)));
    let review = finished(pending.status_finished(&post, None, Some(&[]), rules, Some(MACHINE)));
    ready(&review);
    review
}

#[test]
fn shared_limit_confirmation_uses_checked_amount_and_every_computer() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/subc-app-confirm-v1.3/app-confirm-approve-grant-every-computer-request.json"
    ))
    .unwrap();
    for (scope, span, input, summary) in [
        (
            Scope::Overall,
            Span::Day,
            "20",
            "Set the shared daily limit for all paid usage to $20.00",
        ),
        (
            Scope::Overall,
            Span::Day,
            "",
            "Remove the shared daily limit for all paid usage",
        ),
        (
            Scope::EveryAlfonso,
            Span::Month,
            "1,234.579",
            "Set the shared monthly limit for each Fonso by default to $1,234.57",
        ),
        (
            Scope::EveryAlfonso,
            Span::Month,
            " ",
            "Remove the shared monthly limit for each Fonso by default",
        ),
        (
            Scope::Overall,
            Span::Month,
            "0",
            "Set the shared monthly limit for all paid usage to $0.00",
        ),
    ] {
        let schema = spending_schema(&scope, &[]);
        let pair = sample(&scope, [Some(12), Some(30)], [Some(15), None]);
        let row = Row::read(&scope, Some(&schema), Some(&pair)).unwrap();
        let [day, month] = [Span::Day, Span::Month].map(|period| {
            if period == span {
                Input::Typed(input)
            } else {
                Input::Unchanged
            }
        });
        let edit = row.stage(APPROVED_REVISION, day, month).unwrap().unwrap();
        assert_eq!(shared_limit_summary(&edit), summary);

        // The fixture approves a different operation. Only the summary can
        // differ; the action and its target must serialize identically.
        let mut expected = fixture.clone();
        expected["summary"] = json!(summary);
        let request = AppConfirmRequest::new(approve_shared_limit(&edit));
        assert_eq!(serde_json::to_value(request).unwrap(), expected);
    }
}

#[test]
fn approved_change_projects_one_leaf_and_keeps_override_month_and_revision() {
    let scope = Scope::Overall;
    let schema = spending_schema(&scope, &[]);
    let pair = sample(&scope, [Some(12), Some(30)], [Some(15), None]);
    let row = Row::read(&scope, Some(&schema), Some(&pair)).unwrap();
    let staged = row
        .stage(
            APPROVED_REVISION,
            Input::Typed("$20.00"),
            Input::Typed("30"),
        )
        .unwrap()
        .unwrap();
    assert_eq!(staged.scope(), &Scope::Overall);
    assert_eq!(staged.span(), Span::Day);
    assert_eq!(staged.change(), Change::Set(2_000));
    assert_eq!(
        staged.amounts(Span::Day),
        Amounts {
            shared: Some(1_200),
            local_override: Some(1_500),
        }
    );
    assert_eq!(staged.amounts(Span::Day).effective(), Some(1_500));
    assert_eq!(
        staged.amounts(Span::Month),
        Amounts {
            shared: Some(3_000),
            local_override: None,
        }
    );
    let draft = staged.review_draft();
    assert_eq!(draft.revision, APPROVED_REVISION);
    assert_eq!(draft.reference, &pair);
    assert_eq!(
        draft.reference.shown.value_at("/spend_limits/media"),
        Some(&json!(["images"]))
    );

    let (rules, _) = registered();
    let (_, plan) = request(&staged, &rules);
    assert_eq!(
        plan.base_generations,
        BTreeMap::from([("astrocyte".into(), GENERATION)])
    );
    assert_eq!(
        serde_json::to_value(plan.edit).unwrap(),
        json!({
            "module_id":"astrocyte", "layer":"fleet", "path":"/spend_limits/overall/day_usd",
            "set":20,
        })
    );

    let mut review = prepare_spending(&staged, &rules);
    let mut updated = pair;
    for half in [&mut updated.shown, &mut updated.above] {
        half.base_generation += 1;
        half.layers[1].document["spend_limits"]["media"] = json!([]);
        half.effective["spend_limits"]["media"] = json!([]);
    }
    refresh_spending(&mut review, &staged, &schema, &updated, &rules);
    ready(&review);
}

fn refresh_spending(
    review: &mut Finished,
    staged: &StagedEdit,
    schema: &Schema,
    pair: &ShowPair,
    rules: &Rules,
) {
    let ticket = review
        .request_pair_refresh(OWNER, rules, Some(MACHINE))
        .unwrap();
    review.pair_finished(
        &ticket,
        staged.checked_reply(Some(pair_reply(&ticket, schema, pair))),
        rules,
        Some(MACHINE),
    );
}

#[test]
fn zero_empty_unread_and_refused_are_distinct() {
    let scope = Scope::EveryAlfonso;
    let schema = spending_schema(&scope, &[]);
    let mut pair = sample(&scope, [None, Some(0)], [None, Some(0)]);
    assert_eq!(
        Row::read(&scope, Some(&schema), None).err(),
        Some(ReadError::Unread)
    );
    let row = Row::read(&scope, Some(&schema), Some(&pair)).unwrap();
    assert_eq!(row.amounts(Span::Day).effective(), None);
    assert_eq!(row.amounts(Span::Month).effective(), Some(0));
    assert_eq!(row.amounts(Span::Month).local_override, Some(0));
    assert!(
        row.stage(6, Input::Typed("  "), Input::Unchanged)
            .unwrap()
            .is_none()
    );

    let zero = row
        .stage(7, Input::Typed("0.009"), Input::Unchanged)
        .unwrap()
        .unwrap();
    assert_eq!(zero.change(), Change::Set(0));
    assert_eq!(zero.review_draft().edit.action, EditAction::Set(json!(0)));
    let removal = row
        .stage(8, Input::Unchanged, Input::Typed(" "))
        .unwrap()
        .unwrap();
    assert_eq!(removal.change(), Change::Remove);
    assert_eq!(
        removal.review_draft().edit.path,
        "/spend_limits/alfonso_default/month_usd"
    );
    assert_eq!(removal.review_draft().edit.action, EditAction::Remove);

    pair.shown.layers.pop();
    assert_eq!(
        Row::read(&scope, Some(&schema), Some(&pair)).err(),
        Some(ReadError::Refused)
    );
}

#[test]
fn two_changes_or_bad_money_cannot_stage_a_leaf() {
    let scope = Scope::Overall;
    let schema = spending_schema(&scope, &[]);
    let pair = sample(&scope, [Some(12), Some(30)], [None, None]);
    let row = Row::read(&scope, Some(&schema), Some(&pair)).unwrap();
    let two = row
        .stage(1, Input::Typed("20"), Input::Typed("0"))
        .err()
        .unwrap();
    assert_eq!(two, InputError::TwoPeriods);
    assert_eq!(two.words(), "Change one shared limit at a time.");
    for (text, why) in [
        ("$", NotAmount::Unreadable),
        ("1000000.01", NotAmount::TooLarge),
    ] {
        assert_eq!(
            row.stage(1, Input::Unchanged, Input::Typed(text)).err(),
            Some(InputError::Amount {
                span: Span::Month,
                why
            }),
        );
    }
}

#[test]
fn either_period_losing_its_mark_settles_the_other_periods_review_without_approval() {
    let (rules, _) = registered();
    for (scope, unmarked) in [
        (Scope::Overall, Span::Month),
        (Scope::EveryAlfonso, Span::Day),
    ] {
        let schema = spending_schema(&scope, &[]);
        let partial = spending_schema(&scope, &[unmarked]);
        let pair = sample(&scope, [Some(12), Some(30)], [Some(15), None]);
        assert_eq!(
            Row::read(&scope, Some(&partial), Some(&pair)).err(),
            Some(ReadError::Refused)
        );
        let row = Row::read(&scope, Some(&schema), Some(&pair)).unwrap();
        let (day, month) = if unmarked == Span::Month {
            (Input::Typed("20"), Input::Unchanged)
        } else {
            (Input::Unchanged, Input::Typed("40"))
        };
        let staged = row.stage(7, day, month).unwrap().unwrap();
        assert_ne!(staged.span(), unmarked);
        assert!(
            admit_with_pair(&partial, staged.review_draft().edit, &pair).is_some(),
            "the generic check of only the edited leaf still admits it"
        );

        let (mut pending, ticket) = start(&staged, &rules);
        let review = finished(pending.pair_finished(
            &ticket,
            staged.checked_reply(Some(pair_reply(&ticket, &partial, &pair))),
            &rules,
            Some(MACHINE),
        ));
        rejected(&review, Cause::CheckFailed);
        assert!(!review.initial_pair_changed());

        let mut review = prepare_spending(&staged, &rules);
        refresh_spending(&mut review, &staged, &partial, &pair, &rules);
        rejected(&review, Cause::Invalidated);
    }
}

#[test]
fn lost_declaration_wrong_project_or_incomplete_pair_cannot_open_a_shared_review() {
    let scope = Scope::Overall;
    let schema = spending_schema(&scope, &[]);
    let unmarked = spending_schema(&scope, &[Span::Day, Span::Month]);
    let pair = sample(&scope, [Some(12), Some(30)], [None, None]);
    assert_eq!(
        Row::read(&scope, Some(&unmarked), Some(&pair)).err(),
        Some(ReadError::LocalOnly)
    );
    assert_eq!(draft::shared_periods(&unmarked, &scope), Ok(false));
    let staged = Row::read(&scope, Some(&schema), Some(&pair))
        .unwrap()
        .stage(7, Input::Typed("20"), Input::Unchanged)
        .unwrap()
        .unwrap();
    let (rules, _) = registered();
    let mut wrong = pair.clone();
    wrong.shown.project_id = Some("wrong".into());
    let mut incomplete = pair.clone();
    incomplete.above.layers.pop();
    for (schema, pair) in [
        (&unmarked, &pair),
        (&schema, &wrong),
        (&schema, &incomplete),
    ] {
        let (mut pending, ticket) = start(&staged, &rules);
        assert!(Row::read(&scope, Some(schema), Some(pair)).is_err());
        let review = finished(pending.pair_finished(
            &ticket,
            staged.checked_reply(Some(pair_reply(&ticket, schema, pair))),
            &rules,
            Some(MACHINE),
        ));
        rejected(&review, Cause::CheckFailed);
        assert!(!review.initial_pair_changed());
    }
}

#[test]
fn pinned_lower_only_declaration_allows_review_but_cannot_replace_the_one_seen() {
    let raw: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/settings-declaration-v4/schema.json"
    ))
    .unwrap();
    let pinned = schema(spend_settings::MODULE, raw.clone());
    let (rules, _) = registered();
    for scope in [Scope::Overall, Scope::EveryAlfonso] {
        assert_eq!(draft::shared_periods(&pinned, &scope), Ok(true));
        let pair = sample(&scope, [Some(12), Some(30)], [None, None]);
        let offered = Row::read(&scope, Some(&pinned), Some(&pair)).unwrap();
        let synthetic = spending_schema(&scope, &[]);
        let row = Row::read(&scope, Some(&synthetic), Some(&pair)).unwrap();
        for (day, month, span) in [
            (Input::Typed("20"), Input::Unchanged, Span::Day),
            (Input::Unchanged, Input::Typed("40"), Span::Month),
        ] {
            let change = offered.stage(7, day, month).unwrap().unwrap();
            let path = draft::period_path(&scope, span);
            assert_eq!(change.review_draft().edit.path, path);
            assert_eq!(change.span(), span);
            let mut review = prepare_spending(&change, &rules);
            refresh_spending(&mut review, &change, &pinned, &pair, &rules);
            ready(&review);

            let mut malformed = raw.clone();
            let unit = format!(
                "/properties/spend_limits/properties/{}/properties/{}",
                path.split('/').nth(2).unwrap(),
                path.rsplit('/').next().unwrap()
            );
            let field = malformed.pointer_mut(&unit).unwrap();
            assert_eq!(field["x-ck-bound"], "lower_only");
            field["x-ck-bound"] = json!("unsupported");
            let malformed = schema(spend_settings::MODULE, malformed);
            assert_eq!(
                Row::read(&scope, Some(&malformed), Some(&pair)).err(),
                Some(ReadError::Refused)
            );
            assert!(admit_edit(&malformed, change.review_draft().edit).is_none());

            // Both the unbounded and bounded declarations are valid now.
            // Switching between them still invalidates an existing review.
            let staged = row.stage(7, day, month).unwrap().unwrap();
            let edit = staged.review_draft().edit;
            assert!(admit_edit(&synthetic, edit).is_some());
            assert!(admit_edit(&pinned, edit).is_some(), "{}", edit.path);

            let (mut pending, ticket) = start(&staged, &rules);
            let review = finished(pending.pair_finished(
                &ticket,
                staged.checked_reply(Some(pair_reply(&ticket, &pinned, &pair))),
                &rules,
                Some(MACHINE),
            ));
            rejected(&review, Cause::CheckFailed);
        }
    }
}

#[test]
fn an_equal_valued_override_is_still_an_override_and_its_loss_invalidates() {
    let scope = Scope::Overall;
    let schema = spending_schema(&scope, &[]);
    let with_override = sample(&scope, [Some(12), Some(30)], [Some(12), None]);
    let inherited = sample(&scope, [Some(12), Some(30)], [None, None]);
    let before = Row::read(&scope, Some(&schema), Some(&with_override)).unwrap();
    let after = Row::read(&scope, Some(&schema), Some(&inherited)).unwrap();
    assert_eq!(before.amounts(Span::Day).local_override, Some(1_200));
    assert_eq!(after.amounts(Span::Day).local_override, None);
    assert_eq!(
        before.amounts(Span::Day).effective(),
        after.amounts(Span::Day).effective()
    );
    let staged = before
        .stage(7, Input::Typed("20"), Input::Unchanged)
        .unwrap()
        .unwrap();
    let (rules, _) = registered();
    let mut review = prepare_spending(&staged, &rules);
    refresh_spending(&mut review, &staged, &schema, &inherited, &rules);
    rejected(&review, Cause::Invalidated);
}

#[test]
fn verified_stale_initial_pair_can_be_compared_again_without_retyping() {
    let scope = Scope::Overall;
    let schema = spending_schema(&scope, &[]);
    let old_pair = sample(&scope, [Some(12), Some(30)], [Some(15), None]);
    let new_pair = sample(&scope, [Some(14), Some(30)], [Some(15), None]);
    let staged = Row::read(&scope, Some(&schema), Some(&old_pair))
        .unwrap()
        .stage(APPROVED_REVISION, Input::Typed("20"), Input::Unchanged)
        .unwrap()
        .unwrap();
    let (rules, _) = registered();
    let (mut opening, ticket) = start(&staged, &rules);
    let stale = finished(opening.pair_finished(
        &ticket,
        staged.checked_reply(Some(pair_reply(&ticket, &schema, &new_pair))),
        &rules,
        Some(MACHINE),
    ));
    rejected(&stale, Cause::CheckFailed);
    assert!(stale.initial_pair_changed());
    assert_eq!(staged.amounts(Span::Day).shared, Some(1_200));

    let current = Row::read(&scope, Some(&schema), Some(&new_pair)).unwrap();
    let compared = staged.recompare(&current).unwrap().unwrap();
    assert_eq!(compared.amounts(Span::Day).shared, Some(1_400));
    assert_eq!(compared.change(), Change::Set(2_000));
    assert_eq!(compared.review_draft().revision, APPROVED_REVISION);
    let (_, new_ticket) = start(&compared, &rules);
    assert_ne!(ticket.id().review, new_ticket.id().review);
}
