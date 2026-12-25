//! Budgets' media list at the review's admission sites: before a plan is
//! asked for and against every plan, the list must be the saved list with
//! exactly the changes Done recorded, in the published declaration's one
//! typed place. Every other check a plan passes still applies.

use serde_json::{Value, json};

use super::test_plans::{Synthetic, row};
use super::*;
use crate::panes::settings::levels::{Half, Reads, test_data};
use crate::panes::spending::editors::Editors;
use crate::panes::spending::media::editor::{AmountField, Done, ModeChoice};
use crate::panes::spending::media::test_data::{self as media_data, People, WITH_START};
use crate::panes::spending::media::{Covers, MediaKind, PATH, RuleTarget};
use crate::panes::spending::settings;
use crate::wire::settings::{EditAction, Level, PlanView};

const HERE: Owner = Owner(1);
const THERE: Owner = Owner(2);
const NOW: i64 = 1_767_500_000_000;

/// Budgets' settings read with the published declaration, `media` saved
/// (or not) beside an overall monthly limit of $100.
struct Case {
    state: SettingsState,
    reads: Reads,
    key: DraftKey,
    editors: Editors<u64>,
    people: People,
    ids: u64,
}

impl Case {
    fn new(media: Option<Value>) -> Self {
        let key = settings::key();
        let mut state = SettingsState::default();
        let schema = media_data::tagged_schema();
        state.schemas.insert(key.module_id.clone(), Ok(schema));
        let mut reads = Reads::default();
        let read = reads
            .begin(key.clone(), None, &test_data::registry(), 1)
            .unwrap();
        let user = media_data::with_media(media.clone());
        let mut sources = json!({"/spend_limits/overall/month_usd": "user"});
        if media.is_some() {
            sources[PATH] = json!("user");
        }
        for (half, effective, sources, user) in [
            (Half::Shown, user.clone(), sources, Some(user)),
            (Half::Above, json!({}), json!({}), None),
        ] {
            let mut show = test_data::show(&read, half, 0, effective, sources);
            if let Some(user) = user {
                test_data::layer(&mut show, "user", None, None, user);
            }
            assert!(reads.receive(&mut state, &read, half, Some(show)));
        }
        Self {
            state,
            reads,
            key,
            editors: Editors::default(),
            people: People::sample(),
            ids: 0,
        }
    }

    /// Adds a rule through the media dialog in `window`.
    fn add(
        &mut self,
        window: u64,
        target: RuleTarget,
        covers: Covers,
        mode: ModeChoice,
        amount: Option<&str>,
    ) {
        let ticket = self.editors.open_media(window, None, &self.state).unwrap();
        self.editors
            .pick_media(window, ticket, |choices| {
                choices.target = Some(target);
                choices.covers = Some(covers);
                choices.mode = Some(mode);
                if let Some(amount) = amount {
                    choices.amount = AmountField::Typed(amount.into());
                }
            })
            .unwrap();
        let roster = self.people.roster();
        let ids = &mut self.ids;
        let done =
            self.editors
                .media_done(window, ticket, &mut self.state, &roster, NOW, &mut || {
                    *ids += 1;
                    format!("desktop-review-{ids}")
                });
        assert_eq!(done, Ok(Done::Staged));
    }

    /// Updates a saved rule's amount through the dialog.
    fn amount(&mut self, id: &str, amount: &str) {
        let ticket = self.editors.open_media(1, Some(id), &self.state).unwrap();
        self.editors
            .pick_media(1, ticket, |choices| {
                choices.amount = AmountField::Typed(amount.into());
            })
            .unwrap();
        let roster = self.people.roster();
        let done = self
            .editors
            .media_done(1, ticket, &mut self.state, &roster, NOW, &mut || {
                unreachable!("an update keeps its id")
            });
        assert_eq!(done, Ok(Done::Staged));
    }

    fn held(&self) -> Value {
        let draft = &self.state.drafts[&self.key];
        match &draft
            .held()
            .iter()
            .find(|edit| edit.path == PATH)
            .unwrap()
            .action
        {
            EditAction::Set(list) => list.clone(),
            EditAction::Remove => panic!("the list is set whole"),
        }
    }

    fn begin(&self, review: &mut LevelReview, owner: Owner) -> Result<PlanRequest, Waiting> {
        review.begin(&self.state, &self.reads, &self.key, owner)
    }

    /// The plan Subconscious would make, with these rows.
    fn plan(&self, rows: Value, digest: &str) -> PlanView {
        Synthetic::for_key(&self.key).fields(rows).plan(digest)
    }

    /// Whether `plan` answers `review`'s request and shows with Approve in
    /// the window that owns it.
    fn shows(&self, review: &mut LevelReview, id: &PlanId, plan: PlanView) -> bool {
        review.receive_plan(&self.state, &self.reads, id, PlanAnswer::Plan(plan));
        review
            .card(&self.state, &self.reads, &self.key, id.owner)
            .and_then(|card| card.approve)
            .is_some()
    }
}

/// The plan's row for the media list.
fn media_row(old: (Value, &str), new: &Value) -> Value {
    row(
        "astrocyte",
        None,
        PATH,
        (Some(old.0), old.1),
        (Some(new.clone()), "user"),
    )
}

fn cmo() -> RuleTarget {
    RuleTarget::Alfonso("example-agent".into())
}

#[test]
fn a_first_rule_over_an_absent_list_and_over_a_saved_empty_one_differ_in_the_old_side() {
    for (saved, old, wrong) in [
        (None, (Value::Null, "default"), (json!([]), "user")),
        (
            Some(json!([])),
            (json!([]), "user"),
            (Value::Null, "default"),
        ),
    ] {
        let mut case = Case::new(saved.clone());
        case.add(
            1,
            cmo(),
            Covers::Only(MediaKind::Video),
            ModeChoice::Once,
            Some("20"),
        );
        let held = case.held();
        assert_eq!(
            held[0]["mode"],
            json!({"limit": 20, "period": "once", "since_ms": NOW})
        );
        let mut review = LevelReview::default();
        let request = case.begin(&mut review, HERE).unwrap();
        assert_eq!(request.edits.len(), 1, "one set of the whole list");
        let right = case.plan(json!([media_row(old.clone(), &held)]), "sha256:right");
        assert!(case.shows(&mut review, &request.id, right), "{saved:?}");
        // The other no-rules case's old side, or an old side the view
        // leaves as null where a list was saved, is never approved.
        review.cancel(&request.id);
        let request = case.begin(&mut review, HERE).unwrap();
        let mismatched = case.plan(json!([media_row(wrong.clone(), &held)]), "sha256:wrong");
        assert!(
            !case.shows(&mut review, &request.id, mismatched),
            "{saved:?}"
        );
        assert_eq!(review.set_aside(&case.key), Some(words::PLAN_MISMATCH));
        if saved.is_none() {
            // Nothing saved, yet the view names the person's settings.
            let request = case.begin(&mut review, HERE).unwrap();
            let user = case.plan(
                json!([media_row((Value::Null, "user"), &held)]),
                "sha256:source",
            );
            assert!(!case.shows(&mut review, &request.id, user));
        }
    }
}

#[test]
fn rules_in_every_mode_and_scope_with_a_limit_beside_them_are_one_review() {
    let published = media_data::published_rules(WITH_START);
    let mut case = Case::new(Some(published.clone()));
    case.amount("agent-videos", "30");
    case.amount("project-media", "4");
    case.add(
        1,
        RuleTarget::Workspace("example-workspace".into()),
        Covers::Only(MediaKind::Music),
        ModeChoice::Day,
        Some("2.50"),
    );
    case.add(
        1,
        RuleTarget::Project("example-project".into()),
        Covers::Only(MediaKind::Video),
        ModeChoice::Month,
        Some("7"),
    );
    case.add(
        1,
        RuleTarget::Overall,
        Covers::Only(MediaKind::Image),
        ModeChoice::Ask,
        None,
    );
    let ticket = case
        .editors
        .open(1, &crate::panes::spending::Scope::Overall, &case.state)
        .unwrap();
    case.editors
        .type_row(1, ticket, &mut case.state, [None, Some("90")])
        .unwrap();
    case.editors.done(1, ticket).unwrap();
    assert_eq!(
        case.editors.change_count(&case.state),
        6,
        "five rules and one limit"
    );
    let held = case.held();
    assert_eq!(held.as_array().unwrap().len(), 9);
    assert_eq!(
        held[0]["mode"]["since_ms"],
        published[0]["mode"]["since_ms"]
    );
    let mut review = LevelReview::default();
    let request = case.begin(&mut review, HERE).unwrap();
    assert_eq!(request.edits.len(), 2);
    let month = row(
        "astrocyte",
        None,
        "/spend_limits/overall/month_usd",
        (Some(json!(100)), "user"),
        (Some(json!(90)), "user"),
    );
    let media = media_row((published.clone(), "user"), &held);
    let both = case.plan(json!([month.clone(), media.clone()]), "sha256:both");
    assert!(case.shows(&mut review, &request.id, both));
    review.cancel(&request.id);
    // A plan that leaves either change out, or shows another list, is not
    // this review's.
    let mut other = held.clone();
    other[2]["mode"]["limit"] = json!(7);
    for (why, rows) in [
        ("no media row", json!([month.clone()])),
        ("no limit row", json!([media.clone()])),
        (
            "another list",
            json!([
                month.clone(),
                media_row((published.clone(), "user"), &other)
            ]),
        ),
    ] {
        let request = case.begin(&mut review, HERE).unwrap();
        assert!(
            !case.shows(&mut review, &request.id, case.plan(rows, why)),
            "{why}"
        );
    }
}

#[test]
fn a_list_changed_beyond_what_done_recorded_gets_no_plan() {
    let published = media_data::published_rules(WITH_START);
    let mut case = Case::new(Some(published.clone()));
    case.amount("project-media", "4");
    let record = case.state.drafts[&case.key].media_record().cloned();
    let mut injected = case.held();
    injected[2]["mode"]["limit"] = json!(7);
    // Staged as a form would stage it: the record goes with the list it
    // was kept beside.
    assert!(
        case.state
            .draft_forms(&case.key)
            .unwrap()
            .stage(PATH, EditAction::Set(injected.clone()))
    );
    assert!(case.state.drafts[&case.key].media_record().is_none());
    let mut review = LevelReview::default();
    assert_eq!(case.begin(&mut review, HERE).err(), Some(Waiting::NoEdits));
    assert_eq!(review.set_aside(&case.key), Some(words::PLAN_MISMATCH));
    // With the record put back beside the changed list, still no plan.
    case.state
        .drafts
        .get_mut(&case.key)
        .unwrap()
        .set_media_record(record.clone());
    assert_eq!(case.begin(&mut review, HERE).err(), Some(Waiting::NoEdits));

    // A plan that shows a list the record doesn't, for an honest draft.
    let mut case = Case::new(Some(published.clone()));
    case.amount("project-media", "4");
    let mut review = LevelReview::default();
    let request = case.begin(&mut review, HERE).unwrap();
    let plan = case.plan(
        json!([media_row((published, "user"), &injected)]),
        "sha256:other",
    );
    assert!(!case.shows(&mut review, &request.id, plan));
    assert_eq!(review.set_aside(&case.key), Some(words::PLAN_MISMATCH));
}

#[test]
fn only_the_one_typed_list_in_budgets_user_draft_is_ever_planned() {
    let published = media_data::published_rules(WITH_START);
    let case = Case::new(Some(published.clone()));
    let list = json!([published[3]]);
    for (why, key, path, action) in [
        (
            "an item of the list",
            case.key.clone(),
            format!("{PATH}/0"),
            EditAction::Set(published[3].clone()),
        ),
        (
            "the list taken out",
            case.key.clone(),
            PATH.to_owned(),
            EditAction::Remove,
        ),
        (
            "the group above it",
            case.key.clone(),
            "/spend_limits".to_owned(),
            EditAction::Set(json!({"media": list})),
        ),
        (
            "the module's own page",
            DraftKey::new("astrocyte", Level::User),
            PATH.to_owned(),
            EditAction::Set(list.clone()),
        ),
        (
            "another module",
            DraftKey::new("other", Level::User).with_part(DraftPart::SpendLimits),
            PATH.to_owned(),
            EditAction::Set(list.clone()),
        ),
        (
            "a project's settings",
            DraftKey::new("astrocyte", Level::Project("A".into()))
                .with_part(DraftPart::SpendLimits),
            PATH.to_owned(),
            EditAction::Set(list.clone()),
        ),
    ] {
        let edit = key.edit(path, action);
        let schema = case.state.schemas[&case.key.module_id].as_ref().unwrap();
        assert!(!admission::belongs(&key, schema, &edit), "{why}");
    }
    assert!(admission::belongs(
        &case.key,
        case.state.schemas[&case.key.module_id].as_ref().unwrap(),
        &case.key.edit(PATH.into(), EditAction::Set(list))
    ));
}

#[test]
fn a_review_in_one_window_closes_the_other_windows_dialog_and_its_presses() {
    let published = media_data::published_rules(WITH_START);
    let mut case = Case::new(Some(published.clone()));
    case.amount("project-media", "4");
    // The other window has the dialog open, unchanged, under this review.
    let covered = case
        .editors
        .open_media(2, Some("music"), &case.state)
        .unwrap();
    assert!(case.editors.reserved(), "the review takes the draft");
    let mut review = LevelReview::default();
    let request = case.begin(&mut review, HERE).unwrap();
    assert!(review.locked_for(&case.key, THERE));
    let before = case.state.drafts.clone();
    let roster = case.people.roster();
    assert_eq!(
        case.editors.media_done(
            2,
            covered,
            &mut case.state,
            &roster,
            NOW,
            &mut || unreachable!()
        ),
        Err(crate::panes::spending::editors::Refusal::Stale)
    );
    assert_eq!(case.state.drafts, before);
    let plan = case.plan(
        json!([media_row((published, "user"), &case.held())]),
        "sha256:reviewed",
    );
    assert!(case.shows(&mut review, &request.id, plan));
    assert!(case.state.drafts.contains_key(&case.key));
    assert!(
        review
            .card(&case.state, &case.reads, &case.key, THERE)
            .is_none(),
        "only the reviewing window sees the plan"
    );
}

#[test]
fn a_draft_without_media_changes_is_reviewed_as_before() {
    let mut case = Case::new(None);
    let ticket = case
        .editors
        .open(1, &crate::panes::spending::Scope::Overall, &case.state)
        .unwrap();
    case.editors
        .type_row(1, ticket, &mut case.state, [None, Some("90")])
        .unwrap();
    case.editors.done(1, ticket).unwrap();
    let mut review = LevelReview::default();
    let request = case.begin(&mut review, HERE).unwrap();
    let month = row(
        "astrocyte",
        None,
        "/spend_limits/overall/month_usd",
        (Some(json!(100)), "user"),
        (Some(json!(90)), "user"),
    );
    assert!(case.shows(
        &mut review,
        &request.id,
        case.plan(json!([month]), "sha256:limit")
    ));
}
