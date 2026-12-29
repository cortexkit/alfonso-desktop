use serde_json::{Value, json};

use super::test_plans::{Synthetic, row};
use super::*;
use crate::panes::settings::editing::Draft;
use crate::panes::settings::levels::{Half, Read, Reads};
use crate::panes::spending::Scope;
use crate::panes::spending::editors::Editors;
use crate::panes::spending::media::test_data;
use crate::panes::spending::named_maps::{self, Category, Kind, Refusal};
use crate::panes::spending::review::named;
use crate::panes::spending::{Span, draft, settings};
use crate::wire::settings::{
    EditAction, Level, Schema, Show, ShowPair, decode_plan, decode_show, plan_request,
};

const HERE: Owner = Owner(1);
const DIGEST: &str = "sha256:named-review";
const PROJECT: &str = "/spend_limits/project";
const BILLING: &str = "/spend_limits/project/billing/day_usd";
const WEBSITE: &str = "/spend_limits/project/website/day_usd";

pub(super) fn marked_schema(extra: Option<&str>) -> Schema {
    let mut schema = test_data::declared();
    let limits = &mut schema["properties"]["spend_limits"]["properties"];
    for path in ["project", "alfonso", "sign_in"].into_iter().chain(extra) {
        limits[path]["x-ck-fleet"] = json!(true);
    }
    test_data::schema_of(schema, "test-marked")
}

// Models matching user and fleet replies without contacting the settings service.
pub(super) fn fleet_pair(user: &Value, shared: Value) -> ShowPair {
    fn add_sources(show: &mut Show, at: &str, value: &Value, source: &str) {
        match value {
            Value::Object(object) if !object.is_empty() => {
                for (id, value) in object {
                    add_sources(show, &super::super::editing::join(at, id), value, source);
                }
            }
            _ => {
                show.sources.insert(at.into(), source.into());
            }
        }
    }

    let mut pair = test_data::pair(1, user);
    pair.above.through = Some("fleet".into());
    pair.above.effective = shared;
    let upper = pair.above.effective.clone();
    for category in Category::ALL {
        let path = category.path();
        if let Some(value) = upper.pointer(path) {
            add_sources(&mut pair.above, path, value, "fleet");
            if user.pointer(path).is_none() {
                let name = path.rsplit('/').next().unwrap();
                pair.shown.effective["spend_limits"][name] = value.clone();
                add_sources(&mut pair.shown, path, value, "fleet");
            }
        }
    }
    for (name, value) in user["spend_limits"].as_object().into_iter().flatten() {
        add_sources(
            &mut pair.shown,
            &format!("/spend_limits/{name}"),
            value,
            "user",
        );
    }
    pair
}

fn shared(website: i32) -> Value {
    json!({"spend_limits":{"project":{"billing":{"day_usd":10},"website":{"day_usd":website}}}})
}

fn map(billing: i32, website: i32) -> Value {
    json!({"billing":{"day_usd":billing}, "website":{"day_usd":website}})
}

pub(super) fn deliver(state: &mut SettingsState, reads: &mut Reads, read: &Read, pair: ShowPair) {
    assert!(reads.receive(state, read, Half::Shown, Some(pair.shown)));
    assert!(reads.receive(state, read, Half::Above, Some(pair.above)));
}

struct Case {
    state: SettingsState,
    reads: Reads,
    key: DraftKey,
    review: LevelReview,
    requests: usize,
}

impl Case {
    fn new(pair: ShowPair) -> Self {
        let key = settings::key();
        let mut case = Self {
            state: SettingsState::default(),
            reads: Reads::default(),
            key,
            review: LevelReview::default(),
            requests: 0,
        };
        case.state
            .schemas
            .insert(settings::MODULE.into(), Ok(marked_schema(None)));
        case.read(pair);
        case
    }

    fn inherited() -> Self {
        Self::new(fleet_pair(&json!({}), shared(5)))
    }

    fn read(&mut self, pair: ShowPair) -> Read {
        let read = self.reads.begin(self.key.clone(), None, &[], 0).unwrap();
        assert_eq!(read.target(Half::Above).through, Some("fleet"));
        deliver(&mut self.state, &mut self.reads, &read, pair);
        read
    }

    fn stage(&mut self, day: &str) {
        let mut editors = Editors::default();
        stage_billing(&mut self.state, &mut editors, day);
    }

    fn begin(&mut self) -> Option<PlanRequest> {
        let plan = self
            .review
            .begin(&self.state, &self.reads, &self.key, HERE)
            .ok()?;
        self.requests += 1;
        Some(plan)
    }

    fn answer(&mut self, request: &PlanRequest, rows: Value) {
        let plan = Synthetic::for_key(&self.key).fields(rows).plan(DIGEST);
        assert!(
            self.review
                .receive_plan(
                    &self.state,
                    &self.reads,
                    &request.id,
                    PlanAnswer::Plan(plan)
                )
                .is_none()
        );
    }

    fn plan(&self) -> Option<&PlanView> {
        self.review
            .open_plan(&self.state, &self.reads, &self.key, HERE)
    }

    fn approve(&self) -> Option<Approve> {
        self.review
            .card(&self.state, &self.reads, &self.key, HERE)?
            .approve
    }

    fn press(&mut self, button: &Approve) -> Option<ApplyId> {
        self.review
            .apply_sent(&self.state, &self.reads, &button.plan, &button.operation)
    }

    fn refuse(&mut self, reason: &'static str) {
        self.assert_no_plan_request();
        assert_eq!(self.review.set_aside(&self.key), Some(reason));
    }

    fn assert_no_plan_request(&mut self) {
        assert!(self.begin().is_none());
        assert_eq!(self.requests, 0);
        assert!(self.plan().is_none());
        assert!(self.approve().is_none());
    }

    fn held(&mut self) -> &mut Vec<Edit> {
        self.state.drafts.get_mut(&self.key).unwrap().held_mut()
    }
}

pub(super) fn stage_billing(state: &mut SettingsState, editors: &mut Editors<u64>, day: &str) {
    let ticket = editors
        .open(1, &Scope::Project("billing".into()), state)
        .unwrap();
    assert_eq!(
        editors.type_row(1, ticket, state, [Some(day), None]),
        Ok(true)
    );
    editors.done(1, ticket).unwrap();
}

fn change(path: &str, old: (Value, &str), new: (Value, &str)) -> Value {
    row(
        settings::MODULE,
        None,
        path,
        (Some(old.0), old.1),
        (Some(new.0), new.1),
    )
}

pub(super) fn copy_rows(website: i32) -> Vec<Value> {
    vec![
        change(BILLING, (json!(10), "fleet"), (json!(15), "user")),
        change(WEBSITE, (json!(website), "fleet"), (json!(website), "user")),
    ]
}

#[test]
fn exact_whole_copy_admits_equal_valued_siblings_changing_source() {
    let shared = shared(5);
    let pair = fleet_pair(&json!({}), shared.clone());
    assert_eq!(
        Category::Project.shared_preview(&marked_schema(None), &pair),
        Ok(shared.pointer(PROJECT))
    );
    let mut case = Case::new(pair);
    let mut editors = Editors::default();
    let ticket = editors
        .open(1, &Scope::Project("billing".into()), &case.state)
        .unwrap();
    assert_eq!(
        editors.type_row(1, ticket, &mut case.state, [Some("15"), None]),
        Ok(true)
    );
    assert_eq!(case.state.drafts[&case.key].held().len(), 1);
    assert_eq!(case.requests, 0);
    assert!(case.review.unsent().is_none());
    assert!(case.plan().is_none());
    assert!(case.approve().is_none());
    assert!(editors.review_blocked().is_none());

    let preview = named::review(&case.state, &case.reads, Category::Project).unwrap();
    assert_eq!(preview.kind, Kind::SharedCopy);
    let comparison = preview.comparison.unwrap();
    assert_eq!(comparison.rows[0].periods[0].before, Some(json!(10)));
    assert_eq!(comparison.rows[0].periods[0].after, Some(json!(15)));
    assert_eq!(comparison.rows[1].periods[0].before, Some(json!(5)));
    assert_eq!(comparison.rows[1].periods[0].after, Some(json!(5)));

    let request = case.begin().unwrap();
    assert!(editors.reserved());
    assert_eq!(case.review.unsent(), Some(&request.id));
    assert!(case.approve().is_none());
    assert_eq!(
        request.bases,
        BTreeMap::from([(settings::MODULE.into(), 1)])
    );
    assert_eq!(
        request.edits,
        [case
            .key
            .edit(PROJECT.into(), EditAction::Set(map(15, 5)))
            .config_edit()]
    );
    case.answer(&request, json!(copy_rows(5)));
    assert_eq!(case.requests, 1);
    assert_eq!(case.plan().unwrap().digest, DIGEST);
    let approve = case.approve().unwrap();
    assert_eq!(approve.operation.target, DIGEST);
    let sent = case.press(&approve).unwrap();
    assert!(
        case.review
            .receive_apply(&mut case.state, &case.reads, &sent, ApplyAnswer::Applied)
            .is_some()
    );
    assert!(!case.state.drafts.contains_key(&case.key));
}

#[test]
fn a_local_daily_limit_does_not_replace_the_shared_monthly_limit() {
    let mut schema = test_data::declared();
    let limits = &mut schema["properties"]["spend_limits"]["properties"];
    for group in ["overall", "alfonso_default"] {
        for period in ["day_usd", "month_usd"] {
            let leaf = &mut limits[group]["properties"][period];
            assert_eq!(leaf["x-ck-required"], false);
            leaf["x-ck-fleet"] = json!(true);
        }
    }
    let mut pair = fleet_pair(&json!({}), json!({}));
    for show in [&mut pair.above, &mut pair.shown] {
        show.effective = json!({"spend_limits":{"overall":{"day_usd":100,"month_usd":1000}}});
        for period in ["day_usd", "month_usd"] {
            show.sources
                .insert(format!("/spend_limits/overall/{period}"), "fleet".into());
        }
    }
    let mut case = Case::new(pair);
    case.state.schemas.insert(
        settings::MODULE.into(),
        Ok(test_data::schema_of(schema, "test-marked")),
    );
    let mut editors = Editors::<u64>::default();
    let ticket = editors.open(1, &Scope::Overall, &case.state).unwrap();
    assert_eq!(
        editors.type_row(1, ticket, &mut case.state, [Some("75"), None]),
        Ok(true)
    );
    editors.done(1, ticket).unwrap();
    let request = case
        .begin()
        .expect("a single local daily override can be reviewed");
    let day = "/spend_limits/overall/day_usd";
    assert_eq!(
        request.edits,
        [case
            .key
            .edit(day.into(), EditAction::Set(json!(75)))
            .config_edit()]
    );
    case.answer(
        &request,
        json!([change(day, (json!(100), "fleet"), (json!(75), "user"))]),
    );
    let approval = case.approve().unwrap();
    assert!(case.press(&approval).is_some());
}

#[test]
fn named_plan_requires_exact_rows_and_sources() {
    for (name, rows) in [
        (
            "missing equal-valued sibling",
            vec![copy_rows(5)[0].clone()],
        ),
        ("forged sibling", copy_rows(6)),
        ("duplicate row", {
            let mut rows = copy_rows(5);
            rows.push(rows[1].clone());
            rows
        }),
        ("wrong source", {
            let mut rows = copy_rows(5);
            rows[1]["new_source"] = json!("fleet");
            rows
        }),
        ("unstaged period", {
            let mut rows = copy_rows(5);
            rows.push(change(
                "/spend_limits/project/billing/month_usd",
                (Value::Null, "default"),
                (json!(7), "user"),
            ));
            rows
        }),
        (
            "whole object in place of its leaves",
            vec![change(PROJECT, (map(10, 5), "fleet"), (map(15, 5), "user"))],
        ),
    ] {
        let mut case = Case::inherited();
        case.stage("15");
        let request = case.begin().unwrap();
        case.answer(&request, json!(rows));
        assert_eq!(case.requests, 1, "{name}");
        assert!(case.plan().is_none(), "{name}");
        assert!(case.approve().is_none(), "{name}");
        assert!(case.review.set_aside(&case.key).is_some(), "{name}");
    }
}

#[test]
fn a_malformed_reply_to_a_valid_request_never_yields_an_approval() {
    let mut case = Case::inherited();
    case.stage("15");
    let request = case.begin().unwrap();
    let error = decode_plan(br#"{"view":null}"#).unwrap_err();
    assert!(
        case.review
            .receive_plan(
                &case.state,
                &case.reads,
                &request.id,
                PlanAnswer::Refused(error.to_string())
            )
            .is_none()
    );
    assert_eq!(case.requests, 1);
    assert!(case.review.unsent().is_none());
    assert!(case.plan().is_none());
    assert!(case.approve().is_none());
    assert_eq!(
        case.review.notice(&case.key),
        Some(error.to_string().as_str())
    );
    assert_eq!(case.held()[0].action, EditAction::Set(map(15, 5)));
}

#[test]
fn an_invalid_draft_does_not_request_even_its_valid_named_edit() {
    let mut case = Case::inherited();
    case.stage("15");
    assert!(
        case.state
            .draft_forms(&case.key)
            .unwrap()
            .type_value("/spend_limits/overall/month_usd", "not an amount")
    );
    assert_eq!(case.state.drafts[&case.key].held().len(), 1);
    assert_eq!(
        case.review
            .available(&case.state, &case.reads, &case.key, HERE),
        Err(Waiting::Invalid(1))
    );
    case.assert_no_plan_request();
}

#[test]
fn a_named_map_never_requests_a_plan_without_its_exact_recorded_edit() {
    for action in [EditAction::Set(map(15, 5)), EditAction::Remove] {
        // Simulate a held edit from a caller with no typed intent. Ordinary
        // form staging itself does not hold a marked budget map.
        let mut case = Case::new(fleet_pair(
            &json!({"spend_limits":{"project":map(10, 5)}}),
            shared(5),
        ));
        case.state.draft_forms(&case.key).unwrap();
        let edit = case.key.edit(PROJECT.into(), action);
        case.held().push(edit);
        case.refuse(words::PLAN_MISMATCH);
    }

    for (path, action, replace) in [
        (PROJECT, EditAction::Set(map(15, 6)), true),
        (
            PROJECT,
            EditAction::Set(
                json!({"billing":{"day_usd":15,"month_usd":12}, "website":{"day_usd":5}}),
            ),
            true,
        ),
        (
            PROJECT,
            EditAction::Set(json!({"website":{"day_usd":5},"billing":{"day_usd":15}})),
            true,
        ),
        (PROJECT, EditAction::Set(map(15, 5)), false),
        (
            "/spend_limits/project/billing",
            EditAction::Set(json!({"day_usd":15})),
            false,
        ),
        (
            "/spend_limits/sign_in",
            EditAction::Set(json!({"someone":{"day_usd":12}})),
            false,
        ),
    ] {
        let mut case = Case::inherited();
        case.stage("15");
        let edit = case.key.edit(path.into(), action);
        if replace {
            case.held().clear();
        }
        case.held().push(edit);
        case.refuse(words::PLAN_MISMATCH);
    }
}

#[test]
fn whole_map_edits_do_not_admit_other_shared_units_or_module_search_writes() {
    for (name, action, why) in [
        (
            "overall",
            EditAction::Set(json!({"day_usd":15})),
            words::PLAN_UNVERIFIED,
        ),
        (
            "alfonso_default",
            EditAction::Set(json!({"day_usd":15})),
            words::PLAN_UNVERIFIED,
        ),
        // A choice Budgets doesn't offer, and a list nobody confirmed.
        (
            "at_limit",
            EditAction::Set(json!("later")),
            words::PLAN_MISMATCH,
        ),
        ("media", EditAction::Set(json!([])), words::PLAN_MISMATCH),
    ] {
        let mut case = Case::inherited();
        let path = format!("/spend_limits/{name}");
        case.state
            .schemas
            .insert(settings::MODULE.into(), Ok(marked_schema(Some(name))));
        assert_eq!(
            named_maps::stage_restore(&mut case.state, &path),
            Err(named_maps::Refusal::UnsupportedUnit)
        );
        case.stage("15");
        let edit = case.key.edit(path, action);
        case.held().push(edit);
        case.refuse(why);
    }

    // Both the module's page and Settings search use a Module draft.
    let mut case = Case::inherited();
    case.key = DraftKey::new(settings::MODULE, Level::User);
    case.read(fleet_pair(&json!({}), shared(5)));
    let action = EditAction::Set(map(15, 5));
    let mut forms = case.state.draft_forms(&case.key).unwrap();
    assert!(!forms.stage(PROJECT, action.clone()));
    assert!(forms.draft().held().is_empty());
    // Admission also rejects the edit if it didn't come through a form.
    let edit = case.key.edit(PROJECT.into(), action);
    case.held().push(edit);
    case.refuse(words::PLAN_MISMATCH);
}

/// What a computer does at a limit may be shared, and a computer may still
/// have its own choice, alone or beside a change to one of its lists.
#[test]
fn a_shared_rule_takes_a_choice_of_this_computers_own() {
    for beside_a_list in [false, true] {
        let mut case = Case::inherited();
        case.state
            .schemas
            .insert(settings::MODULE.into(), Ok(marked_schema(Some("at_limit"))));
        if beside_a_list {
            case.stage("15");
        }
        let path = "/spend_limits/at_limit".to_owned();
        let edit = case.key.edit(path, EditAction::Set(json!("card")));
        let begun = case.state.show_pairs[&case.key].shown.base_generation;
        let drafts = &mut case.state.drafts;
        drafts
            .entry(case.key.clone())
            .or_insert_with(|| Draft::new(begun));
        case.held().push(edit);
        let request = case.begin().expect("the review of it opens");
        assert_eq!(request.edits.len(), 1 + usize::from(beside_a_list));
    }
}

#[test]
fn a_default_read_stages_tentatively_but_proves_neither_a_preview_nor_a_plan() {
    let mut case = Case::inherited();
    // The reader rejects a reply for the wrong layer. Put one in the
    // accepted pair directly to check the review's own guard as well.
    let pair = case.state.show_pairs.get_mut(&case.key).unwrap();
    pair.above.through = Some("default".into());
    pair.above.effective = json!({});
    pair.above.sources.clear();
    assert_eq!(
        Category::Project.shared_preview(&marked_schema(None), pair),
        Err(Refusal::PreviewUnavailable)
    );
    case.stage("15");
    assert_eq!(case.held()[0].action, EditAction::Set(map(15, 5)));
    assert_eq!(
        named::review(&case.state, &case.reads, Category::Project)
            .unwrap()
            .comparison,
        Err(Refusal::PreviewUnavailable)
    );
    case.refuse(words::PLAN_UNVERIFIED);
}

#[test]
fn no_ready_pair_is_unknown_even_with_an_earlier_matched_pair() {
    let mut missing_user = fleet_pair(&json!({}), shared(5));
    missing_user
        .shown
        .layers
        .retain(|layer| layer.layer != "user");
    assert_eq!(
        Category::Project.shared_preview(&marked_schema(None), &missing_user),
        Err(Refusal::Unread)
    );
    let mut case = Case::new(missing_user);
    assert_eq!(
        named_maps::seed(&case.state, &Scope::Project("billing".into())),
        Err(Refusal::Unread)
    );
    assert!(!case.state.drafts.contains_key(&case.key));
    case.assert_no_plan_request();

    let mut case = Case::inherited();
    case.stage("15");
    let held = case.state.drafts[&case.key].clone();
    let read = case.reads.begin(case.key.clone(), None, &[], 0).unwrap();
    for status in [levels::Status::Reading, levels::Status::Failed] {
        assert_eq!(case.reads.status(&case.key), status);
        assert_eq!(
            named::review(&case.state, &case.reads, Category::Project)
                .unwrap()
                .comparison,
            Err(Refusal::Unread)
        );
        assert_eq!(case.state.drafts[&case.key], held);
        assert_eq!(
            case.review
                .available(&case.state, &case.reads, &case.key, HERE),
            Err(Waiting::Above)
        );
        case.assert_no_plan_request();
        if status == levels::Status::Reading {
            assert!(
                case.reads
                    .receive(&mut case.state, &read, Half::Above, None)
            );
        }
    }
}

#[test]
fn a_fleet_read_of_another_module_or_generation_is_changed() {
    let mut case = Case::inherited();
    case.stage("15");
    let mut pair = fleet_pair(&json!({}), shared(5));
    pair.above.base_generation += 1;
    assert_eq!(
        Category::Project.shared_preview(&marked_schema(None), &pair),
        Err(Refusal::ChangedRead)
    );
    case.read(pair);
    assert_eq!(
        case.reads.status(&case.key),
        levels::Status::GenerationMismatch
    );
    case.refuse(words::PLAN_BASE_CHANGED);

    // Admission also checks the identity of the cached matched pair itself.
    let mut case = Case::inherited();
    case.stage("15");
    let pair = case.state.show_pairs.get_mut(&case.key).unwrap();
    pair.above.module_id = "other".into();
    assert_eq!(
        Category::Project.shared_preview(&marked_schema(None), pair),
        Err(Refusal::ChangedRead)
    );
    case.refuse(words::PLAN_BASE_CHANGED);
}

#[test]
fn a_partial_or_contradictory_fleet_read_cannot_preview_replay_or_plan() {
    for fault in [
        "missing upper source",
        "mixed upper sources",
        "different inherited source",
        "extra upper source",
        "different value",
        "absence instead of empty",
        "wrong local source",
    ] {
        let user = if fault == "wrong local source" {
            shared(5)
        } else {
            json!({})
        };
        let mut pair = fleet_pair(&user, shared(5));
        let mut case = Case::new(pair.clone());
        case.stage("15");
        match fault {
            "missing upper source" => {
                pair.above.sources.remove(WEBSITE);
            }
            "mixed upper sources" => {
                pair.above.sources.insert(WEBSITE.into(), "default".into());
            }
            "different inherited source" => {
                pair.shown.sources.insert(WEBSITE.into(), "default".into());
            }
            "extra upper source" => {
                pair.above
                    .sources
                    .insert(format!("{PROJECT}/absent"), "fleet".into());
            }
            "different value" => {
                *pair.above.effective.pointer_mut(WEBSITE).unwrap() = json!(6);
            }
            "absence instead of empty" => {
                pair = fleet_pair(&user, json!({"spend_limits":{"project":{}}}));
                pair.above.effective = json!({});
                pair.above.sources.clear();
            }
            "wrong local source" => {
                pair.shown.sources.insert(WEBSITE.into(), "fleet".into());
            }
            _ => unreachable!(),
        }
        let schema = case.state.schemas[settings::MODULE].as_ref().unwrap();
        assert_eq!(
            Category::Project.shared_preview(schema, &pair),
            Err(Refusal::ContradictoryRead),
            "{fault}: a partial read must not preview a map"
        );
        let draft = &case.state.drafts[&case.key];
        assert_eq!(
            admission::budget_edits_fit(
                &pair,
                schema,
                draft.held(),
                None,
                Some(draft.named_map_intents())
            ),
            Err(Verdict::Unverified),
            "{fault}"
        );
        case.read(pair);
        let draft = &case.state.drafts[&case.key];
        assert!(draft.held().is_empty(), "{fault}: no reconstructed payload");
        assert_eq!(
            draft.named_map_intent(Category::Project).unwrap().rows()[0]
                .1
                .day,
            Some(Some(1500))
        );
        assert_eq!(
            named::review(&case.state, &case.reads, Category::Project)
                .unwrap()
                .comparison,
            Err(Refusal::ContradictoryRead),
            "{fault}"
        );
        assert_eq!(
            case.review
                .available(&case.state, &case.reads, &case.key, HERE),
            Err(Waiting::Invalid(1))
        );
        case.assert_no_plan_request();
    }
}

#[test]
fn first_entry_is_admitted_when_both_halves_prove_no_shared_map() {
    let pair = fleet_pair(&json!({}), json!({}));
    assert_eq!(
        Category::Project.shared_preview(&marked_schema(None), &pair),
        Ok(None)
    );
    let mut case = Case::new(pair);
    case.stage("15");
    let request = case.begin().unwrap();
    assert_eq!(
        request.edits,
        [case
            .key
            .edit(
                PROJECT.into(),
                EditAction::Set(json!({"billing":{"day_usd":15}}))
            )
            .config_edit()]
    );
    case.answer(
        &request,
        json!([change(
            BILLING,
            (Value::Null, "default"),
            (json!(15), "user")
        )]),
    );
    assert_eq!(case.requests, 1);
    assert_eq!(case.plan().unwrap().digest, DIGEST);
    let approval = case.approve().unwrap();
    assert!(case.press(&approval).is_some());
}

#[test]
fn clearing_the_last_period_matches_the_reported_empty_map_source() {
    // The daemon describes the empty map as default in a plan, but shows
    // the same saved map as user in config.show. Keep those replies distinct.
    let local = json!({"billing":{"day_usd":10}});
    let mut case = Case::new(fleet_pair(
        &json!({"spend_limits":{"project":local}}),
        shared(5),
    ));
    case.stage("");
    let request = case.begin().unwrap();
    assert_eq!(
        request.edits,
        [case
            .key
            .edit(PROJECT.into(), EditAction::Set(json!({})))
            .config_edit()]
    );
    case.answer(
        &request,
        json!([
            change(PROJECT, (local, "user"), (json!({}), "default")),
            change(BILLING, (json!(10), "user"), (Value::Null, "default"))
        ]),
    );
    let approval = case.approve().expect("the plan keeps the empty local map");
    assert!(case.press(&approval).is_some());
}

#[test]
fn restoring_a_list_matches_the_reported_previous_empty_map_source() {
    let mut case = Case::new(fleet_pair(
        &json!({"spend_limits":{"project":{}}}),
        shared(5),
    ));
    assert_eq!(
        named_maps::stage_restore(&mut case.state, PROJECT),
        Ok(true)
    );
    let request = case.begin().unwrap();
    assert_eq!(
        request.edits,
        [case
            .key
            .edit(PROJECT.into(), EditAction::Remove)
            .config_edit()]
    );
    case.answer(
        &request,
        json!([
            change(PROJECT, (json!({}), "default"), (map(10, 5), "fleet")),
            change(BILLING, (Value::Null, "default"), (json!(10), "fleet")),
            change(WEBSITE, (Value::Null, "default"), (json!(5), "fleet"))
        ]),
    );
    let approval = case.approve().expect("the plan restores the inherited map");
    assert!(case.press(&approval).is_some());
}

#[test]
fn clearing_the_last_local_period_sets_empty_and_does_not_merge_shared_siblings() {
    let mut case = Case::new(fleet_pair(
        &json!({"spend_limits":{"project":{"billing":{"day_usd":10}}}}),
        shared(5),
    ));
    case.stage("");
    let request = case.begin().unwrap();
    assert_eq!(
        request.edits,
        [case
            .key
            .edit(PROJECT.into(), EditAction::Set(json!({})))
            .config_edit()]
    );
    case.answer(
        &request,
        json!([
            change(
                PROJECT,
                (json!({"billing":{"day_usd":10}}), "user"),
                (json!({}), "user")
            ),
            change(BILLING, (json!(10), "user"), (Value::Null, "default"))
        ]),
    );
    assert!(
        case.approve().is_some(),
        "an omitted shared sibling must not merge into the Set"
    );
}

#[test]
fn removing_an_empty_local_map_is_distinct_from_setting_empty() {
    let mut case = Case::new(fleet_pair(
        &json!({"spend_limits":{"project":{}}}),
        json!({}),
    ));
    assert_eq!(
        named_maps::stage_restore(&mut case.state, PROJECT),
        Ok(true)
    );
    let request = case.begin().unwrap();
    assert_eq!(
        request.edits,
        [case
            .key
            .edit(PROJECT.into(), EditAction::Remove)
            .config_edit()]
    );
    case.answer(
        &request,
        json!([
            change(
                "/spend_limits",
                (json!({"project":{}}), "user"),
                (json!({}), "user")
            ),
            change(PROJECT, (json!({}), "user"), (Value::Null, "default"))
        ]),
    );
    assert!(case.approve().is_some());
}

#[test]
fn a_restore_with_equal_amounts_still_requires_the_move_to_shared_sources() {
    let local = shared(5);
    let mut case = Case::new(fleet_pair(&local, shared(5)));
    assert_eq!(
        named_maps::stage_restore(&mut case.state, PROJECT),
        Ok(true)
    );
    let request = case.begin().unwrap();
    assert_eq!(
        request.edits,
        [case
            .key
            .edit(PROJECT.into(), EditAction::Remove)
            .config_edit()]
    );
    case.answer(
        &request,
        json!([
            change(BILLING, (json!(10), "user"), (json!(10), "fleet")),
            change(WEBSITE, (json!(5), "user"), (json!(5), "fleet"))
        ]),
    );
    assert!(case.approve().is_some());
}

#[test]
fn copying_without_a_cleared_sibling_proves_its_removal() {
    let mut case = Case::inherited();
    case.stage("15");
    let mut editors = Editors::default();
    let ticket = editors
        .open(1, &Scope::Project("website".into()), &case.state)
        .unwrap();
    assert_eq!(
        editors.type_row(1, ticket, &mut case.state, [Some(""), None]),
        Ok(true)
    );
    editors.done(1, ticket).unwrap();
    let request = case.begin().unwrap();
    assert_eq!(
        request.edits,
        [case
            .key
            .edit(
                PROJECT.into(),
                EditAction::Set(json!({"billing":{"day_usd":15}}))
            )
            .config_edit()]
    );
    case.answer(
        &request,
        json!([
            copy_rows(5)[0],
            change(WEBSITE, (json!(5), "fleet"), (Value::Null, "default"))
        ]),
    );
    assert!(
        case.approve().is_some(),
        "a removed sibling must not reappear from above"
    );
}

#[test]
fn stale_named_review_uses_its_first_pair_but_never_its_old_approval() {
    let mut case = Case::inherited();
    case.stage("15");
    let request = case.begin().unwrap();
    case.answer(&request, json!(copy_rows(5)));
    let approve = case.approve().unwrap();

    let category = Category::Project;
    let next = case.read(fleet_pair(&json!({}), shared(6)));
    assert!(case.plan().is_none());
    assert!(case.press(&approve).is_none());
    assert!(case.review.read_answered(&case.state, &case.reads, &next));
    assert_eq!(
        case.review.set_aside(&case.key),
        Some(words::PLAN_BASE_CHANGED)
    );
    let read = case.reads.begin(case.key.clone(), None, &[], 0).unwrap();
    assert!(
        case.review
            .stale_named_comparison(&case.state, &case.reads, category, HERE)
            .is_none()
    );
    deliver(
        &mut case.state,
        &mut case.reads,
        &read,
        fleet_pair(&json!({}), shared(7)),
    );
    assert!(!case.review.read_answered(&case.state, &case.reads, &read));
    assert!(
        case.review
            .stale_named_comparison(&case.state, &case.reads, category, Owner(2))
            .is_none()
    );
    assert!(
        case.review
            .stale_named_comparison(&case.state, &case.reads, Category::SignIn, HERE)
            .is_none()
    );
    let comparison = case
        .review
        .stale_named_comparison(&case.state, &case.reads, category, HERE)
        .unwrap()
        .shared
        .unwrap();
    assert_eq!(comparison.rows[0].id, "website");
    assert_eq!(comparison.rows[0].periods[0].before, Some(json!(5)));
    assert_eq!(comparison.rows[0].periods[0].after, Some(json!(7)));

    case.read(fleet_pair(&json!({}), shared(5)));
    assert!(
        case.press(&approve).is_none(),
        "a value going back cannot revive an old approval"
    );
    assert!(case.approve().is_none());
    assert!(case.plan().is_none());
    assert_eq!(case.requests, 1);
    assert!(!case.review.close_named_comparison(Owner(2)));
    assert!(case.review.close_named_comparison(HERE));
    assert!(
        case.review
            .stale_named_comparison(&case.state, &case.reads, category, HERE)
            .is_none()
    );
    assert!(case.begin().is_some(), "a new review uses the new read");
}

#[test]
fn a_plan_in_flight_cannot_revive_when_shared_values_change_back() {
    let mut case = Case::inherited();
    case.stage("15");
    let request = case.begin().unwrap();
    let next = case.read(fleet_pair(&json!({}), shared(6)));
    assert!(!case.review.read_answered(&case.state, &case.reads, &next));
    case.read(fleet_pair(&json!({}), shared(5)));
    case.answer(&request, json!(copy_rows(5)));
    assert_eq!(case.requests, 1);
    assert!(case.plan().is_none());
    assert!(case.approve().is_none());
    assert_eq!(
        case.review.set_aside(&case.key),
        Some(words::PLAN_BASE_CHANGED)
    );
}

#[test]
fn a_new_review_can_use_a_new_generation_only_for_exact_named_edits() {
    let newer = |user: Value| {
        let mut pair = fleet_pair(&user, shared(5));
        pair.shown.base_generation = 2;
        pair.above.base_generation = 2;
        pair
    };

    let mut case = Case::inherited();
    case.stage("15");
    let original = case.begin().unwrap();
    assert_eq!(original.bases[settings::MODULE], 1);
    case.answer(&original, json!(copy_rows(5)));
    let old = case.approve().unwrap();
    let read = case.read(newer(json!({})));
    assert!(case.review.read_answered(&case.state, &case.reads, &read));
    assert!(case.press(&old).is_none());
    assert_eq!(case.state.drafts[&case.key].base_generation(), 1);
    let request = case.begin().unwrap();
    assert_eq!(request.bases[settings::MODULE], 2);
    assert_ne!(original.id, request.id);
    case.answer(&request, json!(copy_rows(5)));
    assert!(case.press(&old).is_none());
    assert_eq!(case.approve().unwrap().plan, request.id);

    let mut case = Case::inherited();
    case.stage("15");
    case.read(newer(json!({"spend_limits":{"project":map(10, 5)}})));
    assert!(
        case.begin().is_none(),
        "a newly local list invalidates the inherited copy"
    );
    assert_eq!(case.requests, 0);
    assert!(case.plan().is_none());
    assert!(case.approve().is_none());

    let mut case = Case::inherited();
    case.stage("15");
    assert!(case.state.draft_forms(&case.key).unwrap().stage(
        "/spend_limits/overall",
        EditAction::Set(json!({"month_usd":90})),
    ));
    case.read(newer(json!({})));
    case.refuse(words::PLAN_BASE_CHANGED);
    assert_eq!(case.state.drafts[&case.key].base_generation(), 1);
}

#[test]
fn an_unmarked_named_row_still_uses_normal_layering_and_admission() {
    let user = json!({"spend_limits":{"project":{"billing":{"day_usd":10}}}});
    let mut pair = fleet_pair(&user, json!({}));
    pair.above.effective = json!({"spend_limits":{"project":{"billing":{"month_usd":20}}}});
    let month = "/spend_limits/project/billing/month_usd";
    pair.above.sources.insert(month.into(), "default".into());
    pair.shown.effective["spend_limits"]["project"]["billing"]["month_usd"] = json!(20);
    pair.shown.sources.insert(month.into(), "default".into());
    let mut case = Case::new(pair);
    case.state
        .schemas
        .insert(settings::MODULE.into(), Ok(test_data::tagged_schema()));
    case.stage("15");
    let asked = case.begin().unwrap();
    assert_eq!(
        asked.edits,
        [case
            .key
            .edit(
                "/spend_limits/project/billing".into(),
                EditAction::Set(json!({"day_usd":15}))
            )
            .config_edit()]
    );
    case.answer(
        &asked,
        json!([change(BILLING, (json!(10), "user"), (json!(15), "user"))]),
    );
    assert!(case.approve().is_some());
}

#[test]
fn the_empty_map_source_convention_cannot_cover_other_effects() {
    for restore in [false, true] {
        for fault in [
            "leaf source",
            "populated source",
            "another map",
            "not empty",
            "changed member",
        ] {
            let local = if restore {
                json!({})
            } else {
                json!({"billing":{"day_usd":10}})
            };
            let mut case = Case::new(fleet_pair(
                &json!({"spend_limits":{"project":local}}),
                shared(5),
            ));
            let (mut rows, empty, populated, leaf) = if restore {
                assert_eq!(
                    named_maps::stage_restore(&mut case.state, PROJECT),
                    Ok(true)
                );
                (
                    json!([
                        change(PROJECT, (json!({}), "default"), (map(10, 5), "fleet")),
                        change(BILLING, (Value::Null, "default"), (json!(10), "fleet")),
                        change(WEBSITE, (Value::Null, "default"), (json!(5), "fleet")),
                    ]),
                    "old",
                    "new",
                    "new_source",
                )
            } else {
                case.stage("");
                (
                    json!([
                        change(PROJECT, (local, "user"), (json!({}), "default")),
                        change(BILLING, (json!(10), "user"), (Value::Null, "default")),
                    ]),
                    "new",
                    "old",
                    "old_source",
                )
            };
            let request = case.begin().unwrap();
            match fault {
                "leaf source" => rows[1][leaf] = json!("default"),
                "populated source" => rows[0][format!("{populated}_source")] = json!("default"),
                "another map" => rows[0]["path"] = json!(Category::Alfonso.path()),
                "not empty" => rows[0][empty]["value"] = json!({"billing":{"day_usd":10}}),
                "changed member" => rows[0][populated]["value"]["billing"]["day_usd"] = json!(11),
                _ => unreachable!(),
            }
            case.answer(&request, rows);
            assert_eq!(case.requests, 1);
            assert!(case.plan().is_none(), "{fault}, restore={restore}");
            assert!(case.approve().is_none(), "{fault}, restore={restore}");
            assert_eq!(case.review.set_aside(&case.key), Some(words::PLAN_MISMATCH));
        }
    }
}

#[test]
fn the_empty_map_source_convention_requires_intent_and_the_exact_held_edit() {
    let local = json!({"billing":{"day_usd":10}});
    let user = json!({"spend_limits":{"project":local}});
    let mut case = Case::new(fleet_pair(&user, shared(5)));
    case.state.draft_forms(&case.key).unwrap();
    let unrecorded = case.key.edit(PROJECT.into(), EditAction::Set(json!({})));
    case.held().push(unrecorded);
    case.refuse(words::PLAN_MISMATCH);

    let mut case = Case::new(fleet_pair(&user, shared(5)));
    case.stage("");
    let request = case.begin().unwrap();
    case.answer(
        &request,
        json!([
            change(PROJECT, (local, "user"), (json!({}), "default")),
            change(BILLING, (json!(10), "user"), (Value::Null, "default"))
        ]),
    );
    let approval = case.approve().unwrap();
    case.held()[0].action = EditAction::Set(json!({"billing":{"day_usd":11}}));
    assert!(case.plan().is_none());
    assert!(case.approve().is_none());
    assert!(case.press(&approval).is_none());
}

// Rows whose daily and monthly limits the schema shares one by one, checked
// against the daemon's published samples for that split
// (`fleet-split-h-day-here` and `fleet-split-i-day-back-to-shared`).

const DAY: &str = "/spend_limits/overall/day_usd";

/// The published declaration with both periods of the overall row and of
/// the row for every Alfonso marked as shared, one by one; with `named`,
/// the three named maps marked as shared lists as well.
fn split_schema(named: bool) -> Schema {
    let mut schema = test_data::declared();
    let limits = &mut schema["properties"]["spend_limits"]["properties"];
    for group in ["overall", "alfonso_default"] {
        for period in ["day_usd", "month_usd"] {
            limits[group]["properties"][period]["x-ck-fleet"] = json!(true);
        }
    }
    if named {
        for path in ["project", "alfonso", "sign_in"] {
            limits[path]["x-ck-fleet"] = json!(true);
        }
    }
    test_data::schema_of(schema, "test-split")
}

/// A published split sample, made over to the Spending Tracker: the samples
/// were recorded with the daemon's own `demo` module.
fn split_sample(name: &str) -> Value {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/config-settings-v1");
    let text = std::fs::read_to_string(dir.join(name)).unwrap();
    serde_json::from_str(&text.replace("\"demo\"", &format!("\"{}\"", settings::MODULE))).unwrap()
}

/// A published split read, keeping only the two rows shared one period at
/// a time: the sample's other rows have shapes of the `demo` module's own.
fn split_show(name: &str) -> Show {
    let mut reply = split_sample(name)["reply"].take();
    let rows = ["overall", "alfonso_default"];
    let keep = |value: &mut Value| {
        if let Some(limits) = value
            .pointer_mut("/spend_limits")
            .and_then(Value::as_object_mut)
        {
            limits.retain(|name, _| rows.contains(&name.as_str()));
        }
    };
    keep(&mut reply["effective"]);
    for layer in reply["layers"].as_array_mut().unwrap() {
        keep(&mut layer["document"]);
    }
    reply["sources"].as_object_mut().unwrap().retain(|path, _| {
        rows.iter()
            .any(|row| path.starts_with(&format!("/spend_limits/{row}/")))
    });
    decode_show(&serde_json::to_vec(&reply).unwrap()).unwrap()
}

/// A published split sample's pair of reads: its own and the one through
/// the shared settings.
fn split_pair(sample: &str) -> ShowPair {
    ShowPair {
        shown: split_show(&format!("fleet-split-{sample}-show.json")),
        above: split_show(&format!("fleet-split-{sample}-show-through-fleet.json")),
    }
}

fn split_plan(sample: &Value) -> PlanView {
    decode_plan(&serde_json::to_vec(&sample["reply"]).unwrap()).unwrap()
}

/// Reads like the daemon's for `user` over `shared`, made the way
/// [`fleet_pair`] makes them: each limit attributed to the layer it comes
/// from, the upper half read through the shared settings.
fn split_reads(user: &Value, shared: &Value) -> ShowPair {
    let mut pair = test_data::pair(1, user);
    pair.above.through = Some("fleet".into());
    pair.above.effective = shared.clone();
    for (row, periods) in shared["spend_limits"].as_object().into_iter().flatten() {
        for (period, value) in periods.as_object().into_iter().flatten() {
            let path = format!("/spend_limits/{row}/{period}");
            pair.above.sources.insert(path.clone(), "fleet".into());
            if user.pointer(&path).is_none() {
                pair.shown.effective["spend_limits"][row][period] = value.clone();
                pair.shown.sources.insert(path, "fleet".into());
            }
        }
    }
    for (row, periods) in user["spend_limits"].as_object().into_iter().flatten() {
        for period in periods
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, _)| name)
        {
            pair.shown
                .sources
                .insert(format!("/spend_limits/{row}/{period}"), "user".into());
        }
    }
    pair
}

impl Case {
    fn split(pair: ShowPair) -> Self {
        let mut case = Self::new(pair);
        case.state
            .schemas
            .insert(settings::MODULE.into(), Ok(split_schema(false)));
        case
    }

    fn answer_with(&mut self, request: &PlanRequest, plan: PlanView) {
        assert!(
            self.review
                .receive_plan(
                    &self.state,
                    &self.reads,
                    &request.id,
                    PlanAnswer::Plan(plan)
                )
                .is_none()
        );
    }

    fn type_row(&mut self, scope: &Scope, typed: [Option<&str>; 2]) {
        let mut editors = Editors::<u64>::default();
        let ticket = editors.open(1, scope, &self.state).unwrap();
        assert_eq!(
            editors.type_row(1, ticket, &mut self.state, typed),
            Ok(true)
        );
        editors.done(1, ticket).unwrap();
    }

    fn sent(&self, request: &PlanRequest) -> Value {
        plan_request(self.state.drafts[&self.key].held(), request.bases.clone())
    }
}

#[test]
fn a_local_daily_limit_is_sent_and_admitted_as_the_published_sample() {
    // Before the sample: both periods shared, the user file holding an
    // empty overall object, as the daily limit's way back left it.
    let mut case = Case::split(split_pair("i-day-back-to-shared"));
    let mut editors = Editors::<u64>::default();
    let ticket = editors.open(1, &Scope::Overall, &case.state).unwrap();
    assert_eq!(
        editors.type_row(1, ticket, &mut case.state, [Some("75"), None]),
        Ok(true)
    );
    editors.done(1, ticket).unwrap();
    assert_eq!(editors.change_count_with_reads(&case.state, &case.reads), 1);
    let sample = split_sample("fleet-split-h-day-here-plan.json");
    let request = case.begin().unwrap();
    assert_eq!(case.sent(&request), sample["request"]);
    case.answer_with(&request, split_plan(&sample));
    let approve = case.approve().expect("the published plan is admitted");
    let sent = case.press(&approve).unwrap();
    assert!(
        case.review
            .receive_apply(&mut case.state, &case.reads, &sent, ApplyAnswer::Applied)
            .is_some()
    );
    assert!(!case.state.drafts.contains_key(&case.key));

    // The sample's read afterwards: the daily limit is this computer's own,
    // the monthly one still shared.
    let after = split_pair("h-day-here");
    let schema = split_schema(false);
    let day = draft::period(&after, &schema, &Scope::Overall, Span::Day).unwrap();
    assert_eq!(
        (day.local, day.shared),
        (Some(&json!(75)), Some(&json!(100)))
    );
    let month = draft::period(&after, &schema, &Scope::Overall, Span::Month).unwrap();
    assert_eq!((month.local, month.shared), (None, Some(&json!(1000))));
}

#[test]
fn use_shared_is_previewed_sent_and_admitted_as_the_published_sample() {
    let mut case = Case::split(split_pair("h-day-here"));
    let mut editors = Editors::<u64>::default();
    let ticket = editors.open(1, &Scope::Overall, &case.state).unwrap();
    // The preview the person confirms: the shared daily limit, $100.
    assert_eq!(
        draft::shared_period(&case.state, &Scope::Overall, Span::Day),
        Ok(10_000)
    );
    // The monthly limit is already shared: there is nothing to take out.
    assert!(draft::shared_period(&case.state, &Scope::Overall, Span::Month).is_err());
    assert_eq!(
        editors.use_shared(1, ticket, &mut case.state, Span::Day, 10_000),
        Ok(true)
    );
    editors.done(1, ticket).unwrap();
    let sample = split_sample("fleet-split-i-day-back-to-shared-plan.json");
    let request = case.begin().unwrap();
    assert_eq!(case.sent(&request), sample["request"]);
    case.answer_with(&request, split_plan(&sample));
    let approve = case.approve().expect("the published plan is admitted");
    assert!(case.press(&approve).is_some());

    // The sample's read afterwards holds neither period locally.
    let after = split_pair("i-day-back-to-shared");
    for span in [Span::Day, Span::Month] {
        let period = draft::period(&after, &split_schema(false), &Scope::Overall, span).unwrap();
        assert_eq!(period.local, None);
        assert!(period.shared.is_some());
    }
}

#[test]
fn either_period_of_either_row_is_reviewed_on_its_own() {
    for (scope, row) in [
        (Scope::Overall, "overall"),
        (Scope::EveryAlfonso, "alfonso_default"),
    ] {
        for (span, typed) in [
            (Span::Day, [Some("75"), None]),
            (Span::Month, [None, Some("75")]),
        ] {
            let path = draft::period_path(&scope, span);
            let (name, other) = match span {
                Span::Day => ("day_usd", "month_usd"),
                Span::Month => ("month_usd", "day_usd"),
            };
            let sibling = format!("/spend_limits/{row}/{other}");
            // The other period absent, shared, or this computer's own.
            for (case_name, user, shared) in [
                ("absent", json!({}), json!({row: {name: 100}})),
                ("shared", json!({}), json!({row: {name: 100, other: 1000}})),
                (
                    "overridden",
                    json!({row: {other: 500}}),
                    json!({row: {name: 100, other: 1000}}),
                ),
            ] {
                let user = json!({"spend_limits": user});
                let shared = json!({"spend_limits": shared});
                let set = || {
                    let mut case = Case::split(split_reads(&user, &shared));
                    case.type_row(&scope, typed);
                    case
                };
                let mut case = set();
                let request = case.begin().unwrap();
                assert_eq!(
                    request.edits,
                    [case
                        .key
                        .edit(path.clone(), EditAction::Set(json!(75)))
                        .config_edit()],
                    "{case_name}"
                );
                case.answer(
                    &request,
                    json!([change(&path, (json!(100), "fleet"), (json!(75), "user"))]),
                );
                assert!(case.approve().is_some(), "{case_name}");

                // A plan that also rewrites the untouched period isn't the
                // plan for this edit.
                let mut case = set();
                let request = case.begin().unwrap();
                let was = user
                    .pointer(&sibling)
                    .map(|value| (value.clone(), "user"))
                    .unwrap_or((json!(1000), "fleet"));
                case.answer(
                    &request,
                    json!([
                        change(&path, (json!(100), "fleet"), (json!(75), "user")),
                        change(&sibling, was, (json!(1000), "user"))
                    ]),
                );
                assert!(case.approve().is_none(), "{case_name}");
            }
        }
    }
}

#[test]
fn a_split_review_fails_closed_when_its_period_changes_under_it() {
    type Change = fn(&mut ShowPair);
    let changes: [(&str, Change); 4] = [
        ("the shared amount at the same generation", |pair| {
            for show in [&mut pair.shown, &mut pair.above] {
                show.effective["spend_limits"]["overall"]["day_usd"] = json!(120);
            }
        }),
        ("the source at the same generation", |pair| {
            for show in [&mut pair.shown, &mut pair.above] {
                show.sources.insert(DAY.into(), "default".into());
            }
        }),
        ("a local amount saved elsewhere", |pair| {
            pair.shown.effective["spend_limits"]["overall"]["day_usd"] = json!(80);
            pair.shown.sources.insert(DAY.into(), "user".into());
            let user = pair
                .shown
                .layers
                .iter_mut()
                .find(|layer| layer.layer == "user")
                .unwrap();
            user.document["spend_limits"]["overall"]["day_usd"] = json!(80);
        }),
        ("the generation", |pair| {
            pair.shown.base_generation = 1;
            pair.above.base_generation = 1;
        }),
    ];
    for (why, change) in changes {
        let mut case = Case::split(split_pair("i-day-back-to-shared"));
        case.type_row(&Scope::Overall, [Some("75"), None]);
        let request = case.begin().unwrap();
        case.answer_with(
            &request,
            split_plan(&split_sample("fleet-split-h-day-here-plan.json")),
        );
        let approve = case.approve().expect("admitted before the change");
        let mut pair = split_pair("i-day-back-to-shared");
        change(&mut pair);
        case.read(pair);
        assert!(case.approve().is_none(), "{why}");
        assert!(case.press(&approve).is_none(), "{why}");
    }
}

#[test]
fn a_split_review_refuses_writes_the_page_would_not_make() {
    let object = "/spend_limits/overall";
    for (_why, edits, reason) in [
        (
            "the whole row beside its period",
            vec![
                (DAY, EditAction::Set(json!(75))),
                (object, EditAction::Set(json!({"day_usd": 75}))),
            ],
            words::PLAN_MISMATCH,
        ),
        (
            "the whole row alone",
            vec![(object, EditAction::Set(json!({"day_usd": 75})))],
            words::PLAN_UNVERIFIED,
        ),
        (
            "the period twice",
            vec![
                (DAY, EditAction::Set(json!(75))),
                (DAY, EditAction::Set(json!(75))),
            ],
            words::PLAN_MISMATCH,
        ),
        (
            "a copy of the shared amount",
            vec![(DAY, EditAction::Set(json!(100)))],
            words::PLAN_MISMATCH,
        ),
        (
            "an amount written as the page never writes it",
            vec![(DAY, EditAction::Set(json!(75.0)))],
            words::PLAN_MISMATCH,
        ),
        (
            "an amount over the limit",
            vec![(DAY, EditAction::Set(json!(2_000_000)))],
            words::PLAN_MISMATCH,
        ),
        (
            "a word",
            vec![(DAY, EditAction::Set(json!("75")))],
            words::PLAN_MISMATCH,
        ),
        (
            "taking out a period this computer doesn't hold",
            vec![(DAY, EditAction::Remove)],
            words::PLAN_MISMATCH,
        ),
    ] {
        let mut case = Case::split(split_pair("i-day-back-to-shared"));
        case.type_row(&Scope::Overall, [Some("75"), None]);
        let held = case.held();
        held.clear();
        for (path, action) in edits {
            let edit = case.key.edit(path.into(), action);
            case.held().push(edit);
        }
        case.refuse(reason);
    }
}

#[test]
fn a_period_edit_needs_the_exact_split_and_a_consistent_read() {
    // Unmarked, as today, and with one period marked alone: a period is
    // never written on its own.
    let mut one = test_data::declared();
    one["properties"]["spend_limits"]["properties"]["overall"]["properties"]["day_usd"]["x-ck-fleet"] =
        json!(true);
    for schema in [
        test_data::tagged_schema(),
        test_data::schema_of(one, "test-one-period"),
    ] {
        let mut case = Case::split(split_pair("i-day-back-to-shared"));
        case.type_row(&Scope::Overall, [Some("75"), None]);
        case.state
            .schemas
            .insert(settings::MODULE.into(), Ok(schema));
        case.refuse(words::PLAN_MISMATCH);
    }

    // A read whose period has a default's source, or whose halves are of
    // different generations, can't be checked.
    type Change = fn(&mut ShowPair);
    let malformed: [Change; 3] = [
        |pair| {
            for show in [&mut pair.shown, &mut pair.above] {
                show.sources.insert(DAY.into(), "default".into());
            }
        },
        |pair| pair.above.base_generation += 1,
        |pair| pair.above.through = Some("default".into()),
    ];
    for change in malformed {
        let mut case = Case::split(split_pair("i-day-back-to-shared"));
        case.type_row(&Scope::Overall, [Some("75"), None]);
        change(case.state.show_pairs.get_mut(&case.key).unwrap());
        assert!(case.begin().is_none());
        assert!(case.approve().is_none());
    }
}

#[test]
fn a_shared_list_review_never_vouches_for_a_shared_period() {
    let mut case = Case::inherited();
    case.state
        .schemas
        .insert(settings::MODULE.into(), Ok(split_schema(true)));
    case.stage("15");
    // A removal of a daily limit this computer doesn't hold, beside a
    // shared list's exact copy.
    let edit = case.key.edit(DAY.into(), EditAction::Remove);
    case.held().push(edit);
    case.refuse(words::PLAN_MISMATCH);
}
