//! Apply for a review that starts a new one-off media amount. The press asks
//! for one fresh plan with only those rules' starts moved to the press's
//! time; only that plan, checked again and compared with the reviewed one,
//! is applied, under its own digest. A review that starts no new one-off
//! amount is approved by its own plan, as before.

use serde_json::{Value, json};
use subc_client_rs::{ConfigEdit, ConfigEditAction};

use super::chain::same_but_starts;
use super::test_plans::{Synthetic, row};
use super::*;
use crate::panes::settings::levels::{Half, Reads, test_data};
use crate::panes::spending::editors::Editors;
use crate::panes::spending::media::editor::{AmountField, Choices, Done, ModeChoice};
use crate::panes::spending::media::test_data::{self as media_data, People, WITH_START};
use crate::panes::spending::media::{Covers, MediaKind, PATH, RuleTarget};
use crate::panes::spending::{Scope, settings};
use crate::wire::settings::{EditAction, decode_plan};

const HERE: Owner = Owner(1);
/// 10:00 on 5 January 2026, UTC: the rules are confirmed and reviewed.
const REVIEWED: i64 = 1_767_607_200_000;
/// 10:05:00 the same day: Apply is pressed.
const PRESSED: i64 = REVIEWED + 5 * 60_000;
/// The start the published one-off amount (`agent-videos`) was saved with.
const SAVED_START: i64 = 1_767_340_800_000;
const MONTH: &str = "/spend_limits/overall/month_usd";

/// Budgets' settings read with the published declaration, `media` saved
/// (or not) beside an overall monthly limit of $100.
struct Case {
    state: SettingsState,
    reads: Reads,
    key: DraftKey,
    saved: Option<Value>,
    editors: Editors<u64>,
    people: People,
    ids: u64,
    review: LevelReview,
}

impl Case {
    fn new(media: Option<Value>) -> Self {
        let key = settings::key();
        let mut state = SettingsState::default();
        state
            .schemas
            .insert(key.module_id.clone(), Ok(media_data::tagged_schema()));
        let mut reads = Reads::default();
        read(&mut state, &mut reads, &key, media.clone());
        Self {
            state,
            reads,
            key,
            saved: media,
            editors: Editors::default(),
            people: People::sample(),
            ids: 0,
            review: LevelReview::default(),
        }
    }

    /// Confirms the rule the media dialog shows once `pick` has made its
    /// choices, opened on `rule` or on a new rule.
    fn done(&mut self, rule: Option<&str>, pick: impl FnOnce(&mut Choices)) {
        let ticket = self.editors.open_media(1, rule, &self.state).unwrap();
        self.editors.pick_media(1, ticket, pick).unwrap();
        let roster = self.people.roster();
        let ids = &mut self.ids;
        let done =
            self.editors
                .media_done(1, ticket, &mut self.state, &roster, REVIEWED, &mut || {
                    *ids += 1;
                    format!("desktop-review-{ids}")
                });
        assert_eq!(done, Ok(Done::Staged));
    }

    fn add(&mut self, target: RuleTarget, covers: Covers, mode: ModeChoice, amount: &str) {
        self.done(None, |choices| {
            choices.target = Some(target);
            choices.covers = Some(covers);
            choices.mode = Some(mode);
            choices.amount = AmountField::Typed(amount.into());
        });
    }

    fn change(&mut self, id: &str, mode: ModeChoice, amount: &str) {
        self.done(Some(id), |choices| {
            choices.mode = Some(mode);
            choices.amount = AmountField::Typed(amount.into());
        });
    }

    /// The overall monthly limit, typed and confirmed in its row.
    fn month(&mut self, amount: &str) {
        let ticket = self.editors.open(1, &Scope::Overall, &self.state).unwrap();
        self.editors
            .type_row(1, ticket, &mut self.state, [None, Some(amount)])
            .unwrap();
        self.editors.done(1, ticket).unwrap();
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

    /// The plan's rows for the list `media` and, when it changed, the
    /// overall monthly limit at `month`.
    fn rows(&self, media: &Value, month: Option<i64>) -> Value {
        let old = match &self.saved {
            Some(list) => (Some(list.clone()), "user"),
            None => (None, "default"),
        };
        let mut rows = vec![row(
            "astrocyte",
            None,
            PATH,
            old,
            (Some(media.clone()), "user"),
        )];
        if let Some(month) = month {
            rows.insert(
                0,
                row(
                    "astrocyte",
                    None,
                    MONTH,
                    (Some(json!(100)), "user"),
                    (Some(json!(month)), "user"),
                ),
            );
        }
        Value::Array(rows)
    }

    fn plan(&self, rows: Value, digest: &str) -> PlanView {
        Synthetic::for_key(&self.key).fields(rows).plan(digest)
    }

    /// Review: the plan is asked for and answered with `plan` made from
    /// the request, and its Approve shows. The request and the button.
    fn review(&mut self, plan: impl FnOnce(&Self) -> PlanView) -> (PlanRequest, Approve) {
        let request = self
            .review
            .begin(&self.state, &self.reads, &self.key, HERE)
            .unwrap();
        let plan = plan(self);
        self.review.receive_plan(
            &self.state,
            &self.reads,
            &request.id,
            PlanAnswer::Plan(plan),
        );
        let approve = self
            .review
            .card(&self.state, &self.reads, &self.key, HERE)
            .and_then(|card| card.approve)
            .expect("the reviewed plan can be approved");
        (request, approve)
    }

    /// Apply pressed at `at`: the fresh plan's request.
    fn press(&mut self, approve: &Approve, at: i64) -> Option<PlanRequest> {
        self.review.chain(
            &self.state,
            &self.reads,
            &approve.plan,
            &approve.operation,
            at,
        )
    }

    fn answer(&mut self, request: &PlanRequest, plan: PlanView) -> Option<Refresh> {
        self.review.receive_plan(
            &self.state,
            &self.reads,
            &request.id,
            PlanAnswer::Plan(plan),
        )
    }

    /// The check and the send, as the window that pressed makes them.
    fn send(&mut self) -> Result<ApplyId, &'static str> {
        let operation = self.review.chain_check(&self.state, &self.reads)?;
        Ok(self
            .review
            .chain_sent(&self.state, &self.reads, &operation)
            .expect("a checked plan is sent"))
    }

    fn discards(&mut self) -> Vec<String> {
        self.review.take_discards().into_keys().collect()
    }
}

/// Answers a read of Budgets' settings with `media` saved beside the
/// overall monthly limit.
fn read(state: &mut SettingsState, reads: &mut Reads, key: &DraftKey, media: Option<Value>) {
    let read = reads
        .begin(key.clone(), None, &test_data::registry(), 1)
        .unwrap();
    let user = media_data::with_media(media.clone());
    let mut sources = json!({MONTH: "user"});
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
        assert!(reads.receive(state, &read, half, Some(show)));
    }
}

/// The list a request sets.
fn list_of(edits: &[ConfigEdit]) -> Value {
    let edit = edits.iter().find(|edit| edit.path == PATH).unwrap();
    match &edit.action {
        ConfigEditAction::Set { set } => set.clone(),
        ConfigEditAction::Remove { .. } => panic!("the list is set whole"),
    }
}

/// `list` with the rules `ids` starting at `at`.
fn started(list: &Value, ids: &[&str], at: i64) -> Value {
    let mut list = list.clone();
    for rule in list.as_array_mut().unwrap() {
        if ids.contains(&rule["id"].as_str().unwrap()) {
            rule["mode"]["since_ms"] = json!(at);
        }
    }
    list
}

fn starts(list: &Value) -> Vec<i64> {
    list.as_array()
        .unwrap()
        .iter()
        .filter_map(|rule| rule["mode"]["since_ms"].as_i64())
        .collect()
}

fn cmo() -> RuleTarget {
    RuleTarget::Alfonso("example-agent".into())
}

/// The published rules with a top-up of the saved one-off amount, a monthly
/// rule that becomes a one-off amount (changed twice), two new one-off
/// amounts and the overall monthly limit lowered to $90.
fn mixed() -> Case {
    let mut case = Case::new(Some(media_data::published_rules(WITH_START)));
    case.change("agent-videos", ModeChoice::Once, "30");
    case.change("project-media", ModeChoice::Once, "5");
    case.change("project-media", ModeChoice::Once, "6");
    case.add(
        RuleTarget::Alfonso("other-agent".into()),
        Covers::Only(MediaKind::Image),
        ModeChoice::Once,
        "4",
    );
    case.add(
        RuleTarget::Workspace("example-workspace".into()),
        Covers::Only(MediaKind::Video),
        ModeChoice::Once,
        "7",
    );
    case.month("90");
    case
}

/// The rules [`mixed`] starts at Apply.
const FRESH: [&str; 3] = ["project-media", "desktop-review-1", "desktop-review-2"];

#[test]
fn one_off_apply_checks_the_same_whole_map_before_the_fresh_plan_and_at_approval() {
    use super::named_admission_tests::{
        copy_rows, deliver, fleet_pair, marked_schema, stage_billing,
    };
    use crate::panes::spending::named_maps::Category;

    for fault in [
        None,
        Some("wrong source"),
        Some("wrong source after receipt"),
        Some("stale read"),
    ] {
        let mut case = Case::new(None);
        case.state
            .schemas
            .insert(case.key.module_id.clone(), Ok(marked_schema(None)));
        let pair = fleet_pair(
            &media_data::with_media(None),
            json!({"spend_limits":{"project":{"billing":{"day_usd":10},"website":{"day_usd":5}}}}),
        );
        let read = case
            .reads
            .begin(case.key.clone(), None, &test_data::registry(), 1)
            .unwrap();
        deliver(&mut case.state, &mut case.reads, &read, pair);
        stage_billing(&mut case.state, &mut case.editors, "15");
        case.month("90");
        case.add(cmo(), Covers::Only(MediaKind::Image), ModeChoice::Once, "4");
        let with_map = |case: &Case, list: &Value, wrong_source: bool| {
            let mut rows = case.rows(list, Some(90));
            let mut named = copy_rows(5);
            if wrong_source {
                named[1]["new_source"] = json!("fleet");
            }
            rows.as_array_mut().unwrap().extend(named);
            rows
        };
        let (asked, approve) = case.review(|case| {
            case.plan(
                with_map(case, &case.held(), false),
                "sha256:named-and-one-off",
            )
        });
        if fault == Some("stale read") {
            case.reads
                .begin(case.key.clone(), None, &test_data::registry(), 1)
                .unwrap();
            assert!(case.press(&approve, PRESSED).is_none());
            assert!(case.review.chained().is_none());
            continue;
        }
        let fresh = case.press(&approve, PRESSED).unwrap();
        assert_eq!(asked.bases, fresh.bases);
        assert_eq!(fresh.edits.len(), 3);
        for path in [Category::Project.path(), "/spend_limits/overall"] {
            assert_eq!(
                fresh.edits.iter().find(|edit| edit.path == path).unwrap(),
                asked.edits.iter().find(|edit| edit.path == path).unwrap()
            );
        }
        let list = list_of(&fresh.edits);
        assert_eq!(starts(&list), [PRESSED]);
        let plan = case.plan(
            with_map(&case, &list, fault == Some("wrong source")),
            "sha256:fresh-with-named",
        );
        assert!(case.answer(&fresh, plan).is_none());
        if fault == Some("wrong source") {
            assert!(!case.review.chain_answered());
            assert_eq!(case.review.set_aside(&case.key), Some(words::PLAN_MISMATCH));
            assert!(case.send().is_err());
            continue;
        }
        assert!(case.review.chain_answered());
        if fault == Some("wrong source after receipt") {
            let mut pair = case.state.show_pairs[&case.key].clone();
            pair.shown.sources.insert(
                "/spend_limits/project/website/day_usd".into(),
                "default".into(),
            );
            let read = case
                .reads
                .begin(case.key.clone(), None, &test_data::registry(), 1)
                .unwrap();
            deliver(&mut case.state, &mut case.reads, &read, pair);
            assert!(case.send().is_err());
            assert!(case.review.sent_plan().is_none());
            continue;
        }
        let operation = case.review.chain_check(&case.state, &case.reads).unwrap();
        assert_eq!(operation.target, "sha256:fresh-with-named");
        assert!(case.send().is_ok());
    }
}

#[test]
fn only_the_new_one_off_amounts_start_at_the_press() {
    let mut case = mixed();
    let held = case.held();
    assert_eq!(starts(&held), [SAVED_START, REVIEWED, REVIEWED, REVIEWED]);
    let (asked, approve) = case.review(|case| case.plan(case.rows(&held, Some(90)), "sha256:r"));
    assert!(case.review.starts_at_apply(&case.state, &approve.plan));
    let fresh = case
        .press(&approve, PRESSED)
        .expect("the fresh plan is asked for");
    assert_ne!(fresh.id, asked.id);
    assert_eq!(fresh.bases, asked.bases, "the same bases");
    // The press's time and nothing else moves: the top-up keeps its saved
    // start, and the limit beside the rules is the reviewed edit.
    let written = list_of(&fresh.edits);
    assert_eq!(written, started(&held, &FRESH, PRESSED));
    assert_eq!(starts(&written), [SAVED_START, PRESSED, PRESSED, PRESSED]);
    assert_eq!(
        fresh
            .edits
            .iter()
            .filter(|e| e.path != PATH)
            .collect::<Vec<_>>(),
        asked
            .edits
            .iter()
            .filter(|e| e.path != PATH)
            .collect::<Vec<_>>(),
    );
    // The draft itself is never changed to pass a check.
    assert_eq!(case.held(), held);
    assert_eq!(
        case.review.chained().map(|(plan, _)| plan),
        Some(&approve.plan)
    );
    assert_eq!(
        case.review.chained().map(|(_, op)| op),
        Some(&approve.operation)
    );
    // The review stays reserved while the plan is made, and no second
    // press, send or review begins beside it.
    assert!(case.press(&approve, PRESSED + 1_000).is_none());
    assert!(
        case.review
            .apply_sent(&case.state, &case.reads, &approve.plan, &approve.operation)
            .is_none()
    );
    assert_eq!(
        case.review
            .available(&case.state, &case.reads, &case.key, HERE),
        Err(Waiting::Open)
    );
    assert!(!case.review.chain_answered());
    assert_eq!(case.discards(), Vec::<String>::new());

    let plan = case.plan(case.rows(&written, Some(90)), "sha256:f");
    assert_eq!(case.answer(&fresh, plan.clone()), None);
    assert!(case.review.chain_answered());
    let sent = case.send().unwrap();
    assert!(case.review.locked(&case.key));
    assert_eq!(case.review.sent_plan(), Some(&plan));
    assert_eq!(case.review.chained(), None);
    // The card the person saw stays until the answer.
    let card = case
        .review
        .card(&case.state, &case.reads, &case.key, HERE)
        .unwrap();
    assert!(card.sent);
    assert_eq!(card.id, approve.plan);
    assert_eq!(case.discards(), Vec::<String>::new());
    case.review
        .receive_apply(&mut case.state, &case.reads, &sent, ApplyAnswer::Applied);
    assert!(!case.state.drafts.contains_key(&case.key));
    // The reviewed plan was never applied: it is given back, once.
    assert_eq!(case.discards(), ["sha256:r"]);
    assert_eq!(case.discards(), Vec::<String>::new());
}

#[test]
fn a_new_record_for_the_same_budget_value_needs_a_fresh_read_but_not_a_higher_generation() {
    let mut case = Case::new(Some(media_data::published_rules(WITH_START)));
    case.change("agent-videos", ModeChoice::Once, "30");
    let held = case.held();
    let (_, approve) = case.review(|case| case.plan(case.rows(&held, None), "sha256:first"));
    let sent = case
        .review
        .apply_sent(&case.state, &case.reads, &approve.plan, &approve.operation)
        .unwrap();
    let refresh = case
        .review
        .receive_apply(
            &mut case.state,
            &case.reads,
            &sent,
            ApplyAnswer::SharedRecordChanged,
        )
        .unwrap();
    assert!(refresh.close_watch);
    assert_eq!(refresh.key, case.key);
    assert!(
        !case
            .review
            .after_read(&mut case.state, &case.reads, &case.key)
    );
    assert!(
        case.review
            .begin(&case.state, &case.reads, &case.key, HERE)
            .is_err()
    );
    read(
        &mut case.state,
        &mut case.reads,
        &case.key,
        case.saved.clone(),
    );
    assert!(
        case.review
            .after_read(&mut case.state, &case.reads, &case.key)
    );
    assert_eq!(case.held(), held);
    assert!(
        case.review
            .apply_sent(&case.state, &case.reads, &approve.plan, &approve.operation)
            .is_none()
    );
    let (_, next) = case.review(|case| case.plan(case.rows(&held, None), "sha256:second"));
    assert_ne!(next.plan, approve.plan);
}

#[test]
fn a_top_up_alone_is_approved_by_its_own_plan() {
    let mut case = Case::new(Some(media_data::published_rules(WITH_START)));
    case.change("agent-videos", ModeChoice::Once, "30");
    let held = case.held();
    assert_eq!(starts(&held), [SAVED_START]);
    let (_, approve) = case.review(|case| case.plan(case.rows(&held, None), "sha256:r"));
    assert!(!case.review.starts_at_apply(&case.state, &approve.plan));
    assert!(case.press(&approve, PRESSED).is_none());
    assert_eq!(case.review.chained(), None);
    assert!(
        case.review
            .apply_sent(&case.state, &case.reads, &approve.plan, &approve.operation)
            .is_some()
    );
    assert_eq!(case.review.sent_plan(), None);
}

#[test]
fn a_press_at_the_provisional_time_still_asks_for_a_fresh_plan() {
    let mut case = mixed();
    let held = case.held();
    let (asked, approve) = case.review(|case| case.plan(case.rows(&held, Some(90)), "sha256:same"));
    let fresh = case.press(&approve, REVIEWED).unwrap();
    assert_ne!(fresh.id, asked.id);
    assert_eq!(fresh.edits, asked.edits);
    case.answer(&fresh, case.plan(case.rows(&held, Some(90)), "sha256:same"));
    let sent = case.send().unwrap();
    assert_eq!(
        case.review.sent_plan().map(|plan| plan.digest.as_str()),
        Some("sha256:same")
    );
    case.review
        .receive_apply(&mut case.state, &case.reads, &sent, ApplyAnswer::Applied);
    // One plan under both names: nothing to give back.
    assert_eq!(case.discards(), Vec::<String>::new());
}

#[test]
fn an_absent_list_and_a_saved_empty_one_keep_their_own_old_side() {
    for (saved, wrong) in [
        (None, (Some(json!([])), "user")),
        (Some(json!([])), (None, "default")),
    ] {
        let mut case = Case::new(saved.clone());
        case.add(
            cmo(),
            Covers::Only(MediaKind::Video),
            ModeChoice::Once,
            "20",
        );
        let held = case.held();
        let (_, approve) = case.review(|case| case.plan(case.rows(&held, None), "sha256:r"));
        let fresh = case.press(&approve, PRESSED).unwrap();
        let written = list_of(&fresh.edits);
        assert_eq!(
            written,
            json!([{"id": "desktop-review-1", "kind": "video",
                "mode": {"limit": 20, "period": "once", "since_ms": PRESSED},
                "scope": {"alfonso": "example-agent"}}])
        );
        case.answer(&fresh, case.plan(case.rows(&written, None), "sha256:f"));
        assert!(case.send().is_ok(), "{saved:?}");

        // The other no-rules case's old side is never applied.
        let mut case = Case::new(saved.clone());
        case.add(
            cmo(),
            Covers::Only(MediaKind::Video),
            ModeChoice::Once,
            "20",
        );
        let held = case.held();
        let (_, approve) = case.review(|case| case.plan(case.rows(&held, None), "sha256:r"));
        let fresh = case.press(&approve, PRESSED).unwrap();
        let written = list_of(&fresh.edits);
        let rows = json!([row(
            "astrocyte",
            None,
            PATH,
            wrong.clone(),
            (Some(written), "user")
        )]);
        case.answer(&fresh, case.plan(rows, "sha256:wrong"));
        assert_eq!(case.send(), Err(words::PLAN_MISMATCH), "{saved:?}");
        assert!(case.review.halt_chain(words::PLAN_MISMATCH));
        assert_eq!(case.review.set_aside(&case.key), Some(words::PLAN_MISMATCH));
        assert!(case.state.drafts.contains_key(&case.key), "the draft stays");
        let mut given_back = case.discards();
        given_back.sort();
        assert_eq!(given_back, ["sha256:r", "sha256:wrong"]);
    }
}

/// What a fresh plan of [`mixed`] made at the press may differ in, and
/// whether that is still the reviewed plan.
#[test]
fn a_fresh_plan_that_differs_beyond_the_starts_is_never_sent() {
    type Make = fn(&Case, &Value) -> PlanView;
    let variants: [(&str, Make, Result<(), &str>); 10] = [
        (
            "only its own digests",
            |case, written| {
                Synthetic::for_key(&case.key)
                    .set(
                        "/apply_plan/edit_plan/write_back/0/candidate_digest",
                        json!("sha256:another-candidate"),
                    )
                    .fields(case.rows(written, Some(90)))
                    .plan("sha256:f")
            },
            Ok(()),
        ),
        (
            "a changed sibling",
            |case, written| {
                let mut sibling = written.clone();
                sibling[3]["mode"] = json!({"limit": 1, "period": "day"});
                case.plan(case.rows(&sibling, Some(90)), "sha256:f")
            },
            Err(words::PLAN_MISMATCH),
        ),
        (
            "the provisional start",
            |case, _| case.plan(case.rows(&case.held(), Some(90)), "sha256:f"),
            Err(words::PLAN_MISMATCH),
        ),
        (
            "the answer's time as the start",
            |case, _| {
                let late = started(&case.held(), &FRESH, PRESSED + 1_000);
                case.plan(case.rows(&late, Some(90)), "sha256:f")
            },
            Err(words::PLAN_MISMATCH),
        ),
        (
            "a changed effect",
            |case, written| case.plan(case.rows(written, Some(95)), "sha256:f"),
            Err(words::PLAN_MISMATCH),
        ),
        (
            "a changed source",
            |case, written| {
                let mut rows = case.rows(written, Some(90));
                rows[1]["old_source"] = json!("default");
                case.plan(rows, "sha256:f")
            },
            Err(words::PLAN_MISMATCH),
        ),
        (
            "another classification",
            |case, written| {
                let mut plan = case.plan(case.rows(written, Some(90)), "sha256:f");
                plan.tightening_only = true;
                plan
            },
            Err(words::PLAN_MISMATCH),
        ),
        (
            "another file state",
            |case, written| {
                Synthetic::for_key(&case.key)
                    .set(
                        "/apply_plan/edit_plan/write_back/0/expected/digest",
                        json!("sha256:another-file"),
                    )
                    .fields(case.rows(written, Some(90)))
                    .plan("sha256:f")
            },
            Err(words::PLAN_MISMATCH),
        ),
        (
            "a refusal",
            |case, written| {
                let mut plan = case.plan(case.rows(written, Some(90)), "sha256:f");
                plan.refusals.push(crate::wire::settings::Refusal {
                    module_id: "astrocyte".into(),
                    path: PATH.into(),
                    code: "invalid".into(),
                    message: "No.".into(),
                });
                plan
            },
            Err(words::PLAN_MISMATCH),
        ),
        (
            "a row moved to another timing",
            |case, written| {
                let mut rows = case.rows(written, Some(90));
                rows[0]["apply"] = json!("restart");
                case.plan(rows, "sha256:f")
            },
            Err(words::PLAN_MISMATCH),
        ),
    ];
    for (why, make, outcome) in variants {
        let mut case = mixed();
        let held = case.held();
        let (_, approve) = case.review(|case| case.plan(case.rows(&held, Some(90)), "sha256:r"));
        let fresh = case.press(&approve, PRESSED).unwrap();
        let written = list_of(&fresh.edits);
        let plan = make(&case, &written);
        case.answer(&fresh, plan);
        match outcome {
            Ok(()) => {
                assert!(case.send().is_ok(), "{why}");
                assert_eq!(
                    case.review.sent_plan().map(|plan| plan.digest.as_str()),
                    Some("sha256:f"),
                    "{why}"
                );
            }
            Err(notice) => {
                assert_eq!(
                    case.review.chain_check(&case.state, &case.reads),
                    Err(notice),
                    "{why}"
                );
                let any = Operation {
                    kind: "config.apply",
                    target: "sha256:f".into(),
                    choice: "Approve".into(),
                };
                assert_eq!(
                    case.review.chain_sent(&case.state, &case.reads, &any),
                    None,
                    "{why}"
                );
                assert!(!case.review.locked(&case.key), "{why}");
            }
        }
    }
}

#[test]
fn the_comparison_moves_only_the_reviewed_starts() {
    let case = mixed();
    let held = case.held();
    let written = started(&held, &FRESH, PRESSED);
    let reviewed = case.plan(case.rows(&held, Some(90)), "sha256:r");
    let fresh = case.plan(case.rows(&written, Some(90)), "sha256:f");
    let rules = |list: &Value| -> Vec<Value> {
        FRESH
            .iter()
            .map(|id| {
                list.as_array()
                    .unwrap()
                    .iter()
                    .find(|rule| rule["id"] == *id)
                    .unwrap()
                    .clone()
            })
            .collect()
    };
    let moves: Vec<(Value, Value)> = rules(&held).into_iter().zip(rules(&written)).collect();
    assert!(same_but_starts(&reviewed, &fresh, &moves));
    // Without the moves, or with one of them only, the plans differ.
    assert!(!same_but_starts(&reviewed, &fresh, &[]));
    assert!(!same_but_starts(&reviewed, &fresh, &moves[..1]));
    // A plan is itself with no moves.
    assert!(same_but_starts(&reviewed, &reviewed, &[]));
}

#[test]
fn a_refusal_or_changed_settings_end_the_press_with_nothing_applied() {
    // The module refuses the fresh plan.
    let mut case = mixed();
    let held = case.held();
    let (_, approve) = case.review(|case| case.plan(case.rows(&held, Some(90)), "sha256:r"));
    let fresh = case.press(&approve, PRESSED).unwrap();
    let refused = case.review.receive_plan(
        &case.state,
        &case.reads,
        &fresh.id,
        PlanAnswer::Refused("Not now.".into()),
    );
    assert_eq!(refused, None);
    assert_eq!(case.review.chained(), None);
    assert_eq!(case.review.notice(&case.key), Some("Not now."));
    assert!(
        case.review
            .card(&case.state, &case.reads, &case.key, HERE)
            .is_none()
    );
    assert!(case.state.drafts.contains_key(&case.key));
    assert_eq!(case.discards(), ["sha256:r"]);
    // Review again, and Apply again, is a fresh press with its own time.
    let (_, again) = case.review(|case| case.plan(case.rows(&held, Some(90)), "sha256:r2"));
    let retry = case.press(&again, PRESSED + 60_000).unwrap();
    assert_eq!(
        list_of(&retry.edits),
        started(&held, &FRESH, PRESSED + 60_000)
    );

    // The saved settings changed under the review.
    for answer in [
        PlanAnswer::BaseChanged,
        PlanAnswer::Plan({
            let mut plan = case.plan(json!([]), "sha256:stale");
            plan.refusals.push(crate::wire::settings::Refusal {
                module_id: "astrocyte".into(),
                path: PATH.into(),
                code: "config_changed_since_review".into(),
                message: "Changed.".into(),
            });
            plan
        }),
    ] {
        let mut case = mixed();
        let (_, approve) = case.review(|case| case.plan(case.rows(&held, Some(90)), "sha256:r"));
        let fresh = case.press(&approve, PRESSED).unwrap();
        let stale = matches!(answer, PlanAnswer::Plan(_));
        let refresh = case
            .review
            .receive_plan(&case.state, &case.reads, &fresh.id, answer);
        assert_eq!(
            refresh,
            Some(Refresh {
                key: case.key.clone(),
                close_watch: true
            })
        );
        assert_eq!(case.review.chained(), None);
        assert_eq!(
            case.review.notice(&case.key),
            Some(words::PLAN_BASE_CHANGED)
        );
        assert!(case.state.drafts.contains_key(&case.key));
        let mut given_back = case.discards();
        given_back.sort();
        let mut want = vec!["sha256:r"];
        if stale {
            want.push("sha256:stale");
        }
        assert_eq!(given_back, want);
    }
}

#[test]
fn a_press_that_stops_gives_its_late_plan_back_and_sends_nothing() {
    let mut case = mixed();
    let held = case.held();
    let (_, approve) = case.review(|case| case.plan(case.rows(&held, Some(90)), "sha256:r"));
    let fresh = case.press(&approve, PRESSED).unwrap();
    // The window that pressed moved before the plan came.
    assert!(case.review.halt_chain(words::PLAN_UNVERIFIED));
    assert!(!case.review.halt_chain(words::PLAN_UNVERIFIED), "once");
    assert_eq!(
        case.review.set_aside(&case.key),
        Some(words::PLAN_UNVERIFIED)
    );
    assert_eq!(case.review.chained(), None);
    assert!(case.state.drafts.contains_key(&case.key));
    assert_eq!(case.held(), held);
    assert_eq!(case.discards(), ["sha256:r"]);
    let written = list_of(&fresh.edits);
    case.answer(&fresh, case.plan(case.rows(&written, Some(90)), "sha256:f"));
    assert!(!case.review.chain_answered());
    assert_eq!(case.discards(), ["sha256:f"]);
    assert_eq!(case.send(), Err(words::PLAN_UNVERIFIED));
    assert!(!case.review.locked(&case.key));

    // An answer kept, then the review cancelled: both plans go back.
    let mut case = mixed();
    let (_, approve) = case.review(|case| case.plan(case.rows(&held, Some(90)), "sha256:r"));
    let fresh = case.press(&approve, PRESSED).unwrap();
    case.answer(&fresh, case.plan(case.rows(&written, Some(90)), "sha256:f"));
    // The same answer twice is held once; another is given back.
    case.answer(&fresh, case.plan(case.rows(&written, Some(90)), "sha256:f"));
    assert_eq!(case.discards(), Vec::<String>::new());
    case.answer(&fresh, case.plan(case.rows(&written, Some(90)), "sha256:g"));
    assert_eq!(case.discards(), ["sha256:g"]);
    assert!(case.review.cancel(&approve.plan));
    let mut given_back = case.discards();
    given_back.sort();
    assert_eq!(given_back, ["sha256:f", "sha256:r"]);
    assert_eq!(case.send(), Err(words::PLAN_UNVERIFIED));

    // The draft changing ends the press as it ends the review.
    let mut case = mixed();
    let (_, approve) = case.review(|case| case.plan(case.rows(&held, Some(90)), "sha256:r"));
    case.press(&approve, PRESSED).unwrap();
    case.review.draft_changed(&case.key);
    assert_eq!(case.review.chained(), None);
    assert_eq!(
        case.review.notice(&case.key),
        Some(words::REVIEW_DRAFT_CHANGED)
    );
}

#[test]
fn a_cancelled_reviews_late_answer_cannot_discard_the_fresh_plan() {
    for late_first in [true, false] {
        let mut case = mixed();
        let held = case.held();
        let (_, first) = case.review(|c| c.plan(c.rows(&held, Some(90)), "sha256:r"));
        let cancelled = case.press(&first, PRESSED).unwrap();
        assert!(case.review.cancel(&first.plan));
        assert_eq!(case.discards(), ["sha256:r"]);
        let (_, again) = case.review(|c| c.plan(c.rows(&held, Some(90)), "sha256:r"));
        let current = case.press(&again, PRESSED).unwrap();
        assert_ne!(cancelled.id, current.id);
        assert_eq!(list_of(&cancelled.edits), list_of(&current.edits));
        let plan = case.plan(case.rows(&list_of(&current.edits), Some(90)), "sha256:f");
        let order = if late_first {
            [&cancelled, &current]
        } else {
            [&current, &cancelled]
        };
        for request in order {
            case.answer(request, plan.clone());
            assert!(
                case.discards().is_empty(),
                "the fresh digest is still needed; late first: {late_first}"
            );
        }
        let applied = case.send().unwrap();
        assert_eq!(case.review.sent_plan(), Some(&plan));
        case.review
            .receive_apply(&mut case.state, &case.reads, &applied, ApplyAnswer::Applied);
        assert_eq!(case.discards(), ["sha256:r"]);
    }
}

#[test]
fn matching_json_in_another_plans_input_must_not_move_with_a_new_allowance() {
    let case = mixed();
    let held = case.held();
    let written = started(&held, &FRESH, PRESSED);
    let mut reviewed = case.plan(case.rows(&held, Some(90)), "sha256:r");
    let mut fresh = case.plan(case.rows(&written, Some(90)), "sha256:f");
    let moves: Vec<_> = held
        .as_array()
        .unwrap()
        .iter()
        .zip(written.as_array().unwrap())
        .filter(|(old, new)| old != new)
        .map(|(old, new)| (old.clone(), new.clone()))
        .collect();
    assert_eq!(moves.len(), 3);
    // The full plan also holds inputs that are not being written. An equal
    // JSON object there must stay exactly as it was at Review.
    let previous = "/plan/changeset/apply_plan/previous";
    reviewed.raw.pointer_mut(previous).unwrap()["other"] = held.clone();
    fresh.raw.pointer_mut(previous).unwrap()["other"] = held;
    assert!(same_but_starts(&reviewed, &fresh, &moves));
    fresh.raw.pointer_mut(previous).unwrap()["other"] = written;
    assert!(!same_but_starts(&reviewed, &fresh, &moves));
}

#[test]
fn a_clock_no_start_can_hold_closes_the_review_and_asks_for_nothing() {
    for at in [0, -1, i64::MAX] {
        let mut case = mixed();
        let held = case.held();
        let (_, approve) = case.review(|case| case.plan(case.rows(&held, Some(90)), "sha256:r"));
        assert!(case.press(&approve, at).is_none(), "{at}");
        assert_eq!(case.review.chained(), None);
        assert_eq!(
            case.review.set_aside(&case.key),
            Some(words::PLAN_UNVERIFIED)
        );
        assert!(
            case.review
                .card(&case.state, &case.reads, &case.key, HERE)
                .is_none()
        );
        assert_eq!(case.held(), held);
        assert_eq!(case.discards(), ["sha256:r"]);
    }
}

#[test]
fn after_the_apply_goes_a_decline_or_a_loss_never_sends_it_again() {
    // Declined: the reviewed card stays, the fresh plan goes back, and
    // Apply again is a new press with its own fresh plan.
    let mut case = mixed();
    let held = case.held();
    let (_, approve) = case.review(|case| case.plan(case.rows(&held, Some(90)), "sha256:r"));
    let fresh = case.press(&approve, PRESSED).unwrap();
    let written = list_of(&fresh.edits);
    case.answer(&fresh, case.plan(case.rows(&written, Some(90)), "sha256:f"));
    let sent = case.send().unwrap();
    case.review.receive_apply(
        &mut case.state,
        &case.reads,
        &sent,
        ApplyAnswer::Declined("Not confirmed.".into()),
    );
    assert!(case.review.declined(&case.key));
    assert_eq!(case.discards(), ["sha256:f"]);
    let card = case
        .review
        .card(&case.state, &case.reads, &case.key, HERE)
        .unwrap();
    assert_eq!(
        card.approve.map(|approve| approve.operation),
        Some(approve.operation.clone())
    );
    // A second answer to the same apply changes nothing.
    assert_eq!(
        case.review
            .receive_apply(&mut case.state, &case.reads, &sent, ApplyAnswer::Applied),
        None
    );
    assert!(case.state.drafts.contains_key(&case.key));
    let retry = case.press(&approve, PRESSED + 60_000).unwrap();
    assert!(!case.review.declined(&case.key), "the press is a new try");
    let written = list_of(&retry.edits);
    assert_eq!(written, started(&held, &FRESH, PRESSED + 60_000));
    case.answer(
        &retry,
        case.plan(case.rows(&written, Some(90)), "sha256:f2"),
    );
    let again = case.send().unwrap();
    assert_ne!(again, sent);

    // Lost: the reviewed plan goes back, the draft stays locked until its
    // own fresh read, and nothing is sent again.
    case.review
        .receive_apply(&mut case.state, &case.reads, &again, ApplyAnswer::Lost);
    assert_eq!(case.discards(), ["sha256:r"]);
    assert!(case.review.locked(&case.key));
    assert!(case.press(&approve, PRESSED + 120_000).is_none());
    assert!(
        case.review
            .apply_sent(&case.state, &case.reads, &approve.plan, &approve.operation)
            .is_none()
    );
    assert_eq!(
        case.review
            .receive_apply(&mut case.state, &case.reads, &again, ApplyAnswer::Applied),
        None,
        "a late answer after the loss settles nothing"
    );
    // The fresh read shows the rules saved with the press's start: the
    // apply landed, which only that read says.
    let saved = started(&held, &FRESH, PRESSED + 60_000);
    read(&mut case.state, &mut case.reads, &case.key, Some(saved));
    assert!(
        case.review
            .after_read(&mut case.state, &case.reads, &case.key)
    );
    assert!(!case.review.locked(&case.key));
    assert_eq!(case.review.chained(), None);
    assert_eq!(case.review.sent_plan(), None);
    assert_eq!(case.discards(), Vec::<String>::new());
}

/// The Spending Tracker's user file, as a realistic plan names it.
const USER_FILE: &str = "/home/example/cortexkit/astrocyte.jsonc";

/// A plan in the shape of the published opaque-list plan
/// (`plan-edit-opaque-json-no-default.json`): its one write is the Spending
/// Tracker's user file, whose contents before the change (`previous`) and
/// as the change would leave them (`snapshot`) it holds beside the module's
/// other inputs. The list `list` is written with the overall monthly limit
/// at `month`, over what `case` saved.
fn realistic(case: &Case, list: &Value, month: i64, digest: &str) -> PlanView {
    let mut reply: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/config-settings-v1/plan-edit-opaque-json-no-default.json"
    ))
    .unwrap();
    let view = &mut reply["reply"]["view"];
    view["plan"]["changeset"]["fields"] = case.rows(list, Some(month));
    let apply = &mut view["plan"]["changeset"]["apply_plan"];
    apply["edit_plan"]["write_back"][0]["module_id"] = json!("astrocyte");
    apply["edit_plan"]["write_back"][0]["path"] = json!(USER_FILE);
    let saved = media_data::with_media(case.saved.clone());
    let mut proposed = media_data::with_media(Some(list.clone()));
    proposed["spend_limits"]["overall"]["month_usd"] = json!(month);
    let key = json!({"Layer": {"module": "astrocyte", "path": USER_FILE}}).to_string();
    for (inputs, document) in [("previous", saved), ("snapshot", proposed)] {
        let inputs = apply[inputs].as_object_mut().unwrap();
        let published = inputs
            .keys()
            .find(|input| input.starts_with("{\"Layer\""))
            .cloned()
            .unwrap();
        let mut file = inputs.shift_remove(&published).unwrap();
        file["value"]["value"]["value"] = document;
        inputs.insert(key.clone(), file);
    }
    let mut plan = decode_plan(&serde_json::to_vec(&reply["reply"]).unwrap()).unwrap();
    plan.digest = digest.into();
    plan
}

/// The file contents a realistic plan holds at `inputs` (`previous` or
/// `snapshot`).
fn file_at<'p>(plan: &'p mut PlanView, inputs: &str) -> &'p mut Value {
    let key = json!({"Layer": {"module": "astrocyte", "path": USER_FILE}}).to_string();
    &mut plan.raw["plan"]["changeset"]["apply_plan"][inputs][key.as_str()]["value"]["value"]["value"]
}

/// Each new one-off rule as reviewed, and as the press writes it.
fn moves(held: &Value, written: &Value) -> Vec<(Value, Value)> {
    held.as_array()
        .unwrap()
        .iter()
        .zip(written.as_array().unwrap())
        .filter(|(old, new)| old != new)
        .map(|(old, new)| (old.clone(), new.clone()))
        .collect()
}

#[test]
fn starts_move_only_in_the_written_list_and_the_proposed_file() {
    let case = mixed();
    let held = case.held();
    let written = started(&held, &FRESH, PRESSED);
    let moves = moves(&held, &written);
    let reviewed = realistic(&case, &held, 90, "sha256:r");
    let fresh = realistic(&case, &written, 90, "sha256:f");
    assert_eq!(
        file_at(&mut fresh.clone(), "snapshot")["spend_limits"]["media"],
        written
    );
    assert!(same_but_starts(&reviewed, &fresh, &moves));
    type Change = fn(&mut PlanView, &Value, &Value);
    let changes: [(&str, Change); 6] = [
        (
            "the proposed file keeps the reviewed starts",
            |plan, held, _| {
                file_at(plan, "snapshot")["spend_limits"]["media"] = held.clone();
            },
        ),
        ("another setting in the proposed file", |plan, _, _| {
            file_at(plan, "snapshot")["spend_limits"]["overall"]["month_usd"] = json!(95);
        }),
        ("the file as it was before", |plan, _, _| {
            file_at(plan, "previous")["spend_limits"]["media"][1]["mode"]["limit"] = json!(4);
        }),
        ("another file holding the same rules", |plan, _, written| {
            let other = json!({"Layer": {"module": "astrocyte", "path": "/elsewhere.jsonc"}});
            plan.raw["plan"]["changeset"]["apply_plan"]["snapshot"][other.to_string()] =
                json!({"value": {"value": {"value": {"spend_limits": {"media": written}}}}});
        }),
        ("the row's old side", |plan, _, written| {
            plan.fields[1].old = Some(written.clone());
            plan.raw["plan"]["changeset"]["fields"][1]["old"]["value"] = written.clone();
        }),
        ("the module's declaration", |plan, _, _| {
            let declared = "{\"Declaration\":\"demo\"}";
            plan.raw["plan"]["changeset"]["apply_plan"]["snapshot"][declared]["value"]["value"]["value"]
                ["user_file"] = json!(USER_FILE);
        }),
    ];
    for (why, change) in changes {
        let mut changed = fresh.clone();
        change(&mut changed, &held, &written);
        assert!(!same_but_starts(&reviewed, &changed, &moves), "{why}");
    }
    // The same rules in another file stay as they were in both plans.
    let mut both = (reviewed.clone(), fresh.clone());
    for plan in [&mut both.0, &mut both.1] {
        let other = json!({"Layer": {"module": "astrocyte", "path": "/elsewhere.jsonc"}});
        plan.raw["plan"]["changeset"]["apply_plan"]["snapshot"][other.to_string()] =
            json!({"value": {"value": {"value": {"spend_limits": {"media": held}}}}});
    }
    assert!(same_but_starts(&both.0, &both.1, &moves));
}

#[test]
fn a_realistic_plan_is_applied_given_back_and_kept_at_the_same_time() {
    // Applied under its own digest; the reviewed plan goes back once.
    let mut case = mixed();
    let held = case.held();
    let (_, approve) = case.review(|case| realistic(case, &held, 90, "sha256:r"));
    let fresh = case.press(&approve, PRESSED).unwrap();
    let written = list_of(&fresh.edits);
    let plan = realistic(&case, &written, 90, "sha256:f");
    case.answer(&fresh, plan.clone());
    let sent = case.send().unwrap();
    assert_eq!(case.review.sent_plan(), Some(&plan));
    case.review
        .receive_apply(&mut case.state, &case.reads, &sent, ApplyAnswer::Applied);
    assert_eq!(case.discards(), ["sha256:r"]);

    // Cancelled: both plans go back.
    let mut case = mixed();
    let (_, approve) = case.review(|case| realistic(case, &held, 90, "sha256:r"));
    let fresh = case.press(&approve, PRESSED).unwrap();
    case.answer(&fresh, realistic(&case, &written, 90, "sha256:f"));
    assert!(case.review.cancel(&approve.plan));
    let mut given_back = case.discards();
    given_back.sort();
    assert_eq!(given_back, ["sha256:f", "sha256:r"]);

    // At the provisional time the daemon names the same plan: applied, and
    // nothing given back.
    let mut case = mixed();
    let (_, approve) = case.review(|case| realistic(case, &held, 90, "sha256:same"));
    let fresh = case.press(&approve, REVIEWED).unwrap();
    case.answer(&fresh, realistic(&case, &held, 90, "sha256:same"));
    let sent = case.send().unwrap();
    case.review
        .receive_apply(&mut case.state, &case.reads, &sent, ApplyAnswer::Applied);
    assert!(case.discards().is_empty());
}
