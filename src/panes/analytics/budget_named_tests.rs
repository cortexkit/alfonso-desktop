//! Drive project budgets in two windows with the sample in `budget_named_scenes`.
//! Record settings calls without sending them. Cover a local copy, a
//! longer review that holds a list beside other changes, the switch back
//! to the shared list, a review the shared list changed under and the one
//! that replaces it, and the windows that must never approve anything:
//! one whose review is covered, stale or replaced, one with no connection,
//! and one that only looks. Nothing is saved.

use std::time::Instant;

use alfonso_core::gate::Gate;
use alfonso_core::panes::settings::review::{PlanAnswer, PlanId};
use alfonso_core::panes::spending::named_maps::Category;
use alfonso_core::panes::spending::review::named::{page, words};
use alfonso_core::panes::spending::{Scope, settings as limits};
use alfonso_core::wire::Link;
use alfonso_core::wire::settings::EditAction;
use rune::{Key, KeyEvent, Mods, Runtime, Tx};
use serde_json::{Value, json};

use super::super::budget_edit::{self, DAY};
use super::super::budget_media_scenes::plan_of;
use super::super::budget_named_scenes::{self as sample, BILLING, local, shared};
use super::*;
use crate::dialog::budget::named::{AGAIN, table_key};
use crate::dialog::budget::{APPLY, BACK};
use crate::panes::settings::{SpendingPicture, spending_scene};
use crate::screen_tests::{click, press_return, rect_of, settle, window_of};
use crate::source::settings_reads::{Request, take_level_plan};

/// A and B, two windows on Budgets, with the settings calls recorded.
struct Two {
    rt: Runtime<App>,
    b: String,
}

/// Budgets in two windows whose gates let a real press through, over this
/// computer's own project list `local`, if any, and the shared `shared`.
fn two(local: Option<Value>, shared: Value) -> Two {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| {
        s.settings_reads.calls = Some(Vec::new());
        s.settings_reads.now = Some(Instant::now());
        *s.data.link = Link::Connected {
            modules: 5,
            ready: 5,
        };
        spending_scene(s, SpendingPicture::Set);
    });
    settle(&mut rt, 2);
    crate::windows::let_tests_open_windows();
    rt.update(crate::windows::new_window);
    settle(&mut rt, 2);
    let b = rt.shared_window_keys()[0].to_owned();
    let mut two = Two { rt, b };
    two.in_b(|s, tx| s.open_view("Analytics", tx));
    two.rt.update(|s, _| {
        let now = crate::gate::now(s);
        for window in s.windows.iter_mut() {
            *window.gate = Gate::settled(now);
        }
    });
    two.both();
    // The reads the first draws asked for are answered as the sample holds
    // them.
    two.rt
        .update(move |s, _| sample::stage(s, local.as_ref(), &shared));
    two.both();
    two.rt
        .update(|s, _| s.settings_reads.calls.as_mut().unwrap().clear());
    assert!(
        standing(two.state(), Category::Project).is_some(),
        "the sample's read is current"
    );
    two
}

impl Two {
    fn in_b<R>(&mut self, act: impl FnOnce(&mut App, &mut Tx) -> R) -> R {
        let b = self.b.clone();
        self.rt
            .with_window(&b, |window| {
                let mut out = None;
                window.update(|s, tx| out = Some(act(s, tx)));
                out.expect("the handler ran")
            })
            .expect("B is open")
    }

    fn in_a<R>(&mut self, act: impl FnOnce(&mut App, &mut Tx) -> R) -> R {
        let mut out = None;
        self.rt.update(|s, tx| out = Some(act(s, tx)));
        out.expect("the handler ran")
    }

    fn both(&mut self) {
        settle(&mut self.rt, 3);
        let b = self.b.clone();
        self.rt.with_window(&b, |window| settle(window, 3));
    }

    fn a(&self) -> WindowId {
        self.rt.state.windows.first_id()
    }

    fn b(&self) -> WindowId {
        self.rt.state.windows.ids()[1]
    }

    fn pane(&self, window: WindowId) -> u64 {
        budget_edit::pane_of(&self.rt.state, window).expect("Analytics is shown")
    }

    fn state(&self) -> &App {
        &self.rt.state
    }

    /// A pointer press on the control keyed `key` in A.
    fn click(&mut self, key: &str) {
        let rect = rect_of(&self.rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
        click(&mut self.rt, rect);
        self.both();
    }

    /// Whether A draws a control keyed `key` that the keyboard reaches.
    fn live(&self, key: &str) -> bool {
        self.rt.elements().into_iter().any(|element| {
            element.key.as_deref() == Some(key) && element.focusable && !element.exiting
        })
    }

    /// Whether A draws `words`.
    fn shows(&self, words: &str) -> bool {
        self.rt
            .elements()
            .into_iter()
            .any(|element| element.text.as_deref() == Some(words) && !element.exiting)
    }

    fn calls(&self) -> &[Request] {
        self.state().settings_reads.calls.as_deref().unwrap()
    }

    fn plans(&self) -> Vec<PlanId> {
        self.calls()
            .iter()
            .filter_map(|call| match call {
                Request::LevelPlan { id, .. } => Some(id.clone()),
                _ => None,
            })
            .collect()
    }

    /// The digests each approval sent names.
    fn applies(&self) -> Vec<String> {
        self.calls()
            .iter()
            .filter_map(|call| match call {
                Request::LevelApply { operation, .. } => Some(operation.target.clone()),
                _ => None,
            })
            .collect()
    }

    /// The Budgets dialog on top in `window`.
    fn top(&self, window: WindowId) -> Option<&Opened> {
        match &*self.state().windows.get(window).dialog {
            Some(Dialog::Budget(opened)) => Some(opened),
            _ => None,
        }
    }

    fn reviewed(&self, window: WindowId) -> Option<PlanId> {
        self.top(window).and_then(Opened::review_plan).cloned()
    }

    /// The daemon's plan for review `id`, under `digest`, with `rows`.
    fn answer(&mut self, id: &PlanId, rows: Value, digest: &str) {
        let id = id.clone();
        let mut plan = plan_of(rows);
        plan.digest = digest.into();
        self.rt
            .update(move |s, _| take_level_plan(&mut s.data, &id, PlanAnswer::Plan(plan)));
        self.both();
    }

    /// Apply in `window`'s review, pressed for `plan`, as a queued press
    /// drawn for it would.
    fn apply_for(&mut self, in_b: bool, plan: &PlanId) {
        let plan = plan.clone();
        let act = move |s: &mut App, tx: &mut Tx| budget_edit::apply(s, &plan, APPLY, tx);
        if in_b {
            self.in_b(act)
        } else {
            self.in_a(act)
        }
        self.both();
    }

    /// The project list the draft holds.
    fn held(&self) -> Option<Value> {
        let draft = self.state().data.settings.drafts.get(&limits::key())?;
        match &draft
            .held()
            .iter()
            .find(|edit| edit.path == Category::Project.path())?
            .action
        {
            EditAction::Set(list) => Some(list.clone()),
            EditAction::Remove => None,
        }
    }

    fn no_draft(&self) -> bool {
        !self
            .state()
            .data
            .settings
            .drafts
            .contains_key(&limits::key())
    }

    /// Billing's day typed as `day` in A's open row, then Done.
    fn copy_billing(&mut self, day: &str) {
        let a = self.a();
        let pane = self.pane(a);
        let scope = Scope::Project(BILLING.into());
        let open = scope.clone();
        self.in_a(move |s, tx| budget_edit::open_row(s, pane, &open, tx));
        let ticket = budget_edit::buffer(self.state(), a, &scope)
            .expect("Billing is open in A")
            .ticket;
        let text = day.to_owned();
        let typed = scope.clone();
        self.in_a(move |s, _| budget_edit::typed(s, a, &typed, ticket, DAY, text));
        self.in_a(move |s, tx| budget_edit::done(s, pane, &scope, ticket, tx));
        self.both();
    }

    /// Review… in A.
    fn review(&mut self) -> PlanId {
        let a = self.a();
        let pane = self.pane(a);
        self.in_a(move |s, tx| budget_edit::review(s, pane, tx));
        self.both();
        self.reviewed(a).expect("the review opened in A")
    }
}

const D: &str = "sha256:dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
const X: &str = "sha256:eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";

#[test]
fn one_local_day_and_one_local_list_reach_review_as_two_separate_edits() {
    let mut two = two(None, shared(5));
    let a = two.a();
    let pane = two.pane(a);
    two.in_a(|s, _| {
        let mut schema: Value = serde_json::from_slice(include_bytes!(
            "../../../fixtures/settings-declaration-v2/schema.json"
        ))
        .unwrap();
        let lists = &mut schema["properties"]["spend_limits"]["properties"];
        for name in ["project", "alfonso", "sign_in"] {
            lists[name]["x-ck-fleet"] = json!(true);
        }
        for row in ["overall", "alfonso_default"] {
            for name in ["day_usd", "month_usd"] {
                lists[row]["properties"][name]["x-ck-fleet"] = json!(true);
            }
        }
        let schema = alfonso_core::wire::settings::decode_schema(
            &serde_json::to_vec(&json!({
                "module_id": limits::MODULE,
                "schema_digest": "sha256:budget-lists-sample",
                "schema": schema
            }))
            .unwrap(),
        )
        .unwrap();
        s.data
            .settings
            .schemas
            .insert(limits::MODULE.into(), Ok(schema));
        let current = json!({
            "spend_limits": {"project":shared(5), "overall":{"day_usd":100,"month_usd":1000}}
        });
        let mut sources = serde_json::Map::new();
        for (project, value) in shared(5).as_object().unwrap() {
            for period in value.as_object().unwrap().keys() {
                sources.insert(
                    format!("/spend_limits/project/{project}/{period}"),
                    json!("fleet"),
                );
            }
        }
        for period in ["day_usd", "month_usd"] {
            sources.insert(format!("/spend_limits/overall/{period}"), json!("fleet"));
        }
        let shown: alfonso_core::wire::settings::Show = serde_json::from_value(json!({
            "module_id":limits::MODULE, "base_generation":1, "stamped":true,
            "effective":current, "sources":sources,
            "layers":[{"layer":"default","document":{}},{"layer":"user","document":{}}]
        }))
        .unwrap();
        let mut above = shown.clone();
        above.layers.pop();
        above.through = Some("fleet".into());
        Driver::sample_shows(&mut s.data, &limits::key(), shown, above);
    });
    two.both();
    two.in_a(move |s, tx| budget_edit::open_row(s, pane, &Scope::Overall, tx));
    let ticket = budget_edit::buffer(two.state(), a, &Scope::Overall)
        .unwrap()
        .ticket;
    two.in_a(move |s, _| budget_edit::typed(s, a, &Scope::Overall, ticket, DAY, "75".into()));
    two.in_a(move |s, tx| budget_edit::done(s, pane, &Scope::Overall, ticket, tx));
    two.copy_billing("15");
    let id = two.review();
    assert_eq!(budget_edit::change_count(two.state()), 2);
    let day = "/spend_limits/overall/day_usd";
    let mut edits = two.state().data.settings.drafts[&limits::key()]
        .held()
        .iter()
        .map(|edit| edit.path.clone())
        .collect::<Vec<_>>();
    edits.sort();
    assert_eq!(edits, [day, Category::Project.path()]);
    let mut rows = sample::rows(&shared(5), "fleet", &two.held().unwrap(), "user");
    rows.as_array_mut()
        .unwrap()
        .push(row(day, (json!(100), "fleet"), (json!(75), "user")));
    two.answer(&id, rows, D);
    assert!(two.live(APPLY));
    assert!(two.shows("$75.00"));
    assert!(two.shows("Billing · daily"));
    two.click(APPLY);
    assert_eq!(two.applies(), [D]);
}

#[test]
fn losing_the_switch_review_before_its_answer_cannot_restore_the_list_later() {
    let mut two = two(Some(local()), shared(6));
    let a = two.a();
    two.click(&restore_key(two.pane(a), Category::Project));
    let plan = two.reviewed(a).unwrap();
    two.in_a(|s, _| s.open_dialog(a, Dialog::SettingsChange));
    two.both();
    assert!(two.no_draft());
    two.answer(
        &plan,
        sample::rows(&local(), "user", &shared(6), "fleet"),
        D,
    );
    assert!(two.no_draft());
    two.apply_for(false, &plan);
    assert!(two.applies().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

/// One row of a plan.
fn row(path: &str, old: (Value, &str), new: (Value, &str)) -> Value {
    json!({
        "module_id": limits::MODULE, "project_id": null, "path": path,
        "old": {"kind": "value", "value": old.0}, "old_source": old.1,
        "new": {"kind": "value", "value": new.0}, "new_source": new.1,
        "apply": "live", "reasons": []
    })
}

/// A review of a local copy shows the edited amount alongside the unchanged
/// limits for every project. Only a press in the window showing the plan can
/// approve it, and only once.
#[test]
fn a_copy_alone_is_reviewed_as_its_whole_list_and_approved_once_for_its_plan() {
    let mut two = two(None, shared(5));
    two.copy_billing("15");
    let id = two.review();
    assert_eq!(two.plans(), std::slice::from_ref(&id));
    let key = table_key(Category::Project);
    assert!(
        rect_of(&two.rt, &key).is_some(),
        "the review shows the whole project list"
    );
    for words in [
        "Use local project budgets?",
        "Billing goes from $10 to $15 a day.",
        "Billing \u{b7} daily",
        "Billing \u{b7} monthly",
        "Website \u{b7} daily / monthly",
        "Design \u{b7} daily / monthly",
        "$15.00",
    ] {
        assert!(two.shows(words), "the review says {words:?}");
    }
    assert!(!two.live(APPLY), "nothing to approve before the plan comes");
    let rows = sample::rows(&shared(5), "fleet", &two.held().unwrap(), "user");
    two.answer(&id, rows, D);
    assert!(two.live(APPLY), "the plan's own control is offered");
    assert!(two.shows(words::USE_LOCAL));
    // B can't approve A's review.
    two.apply_for(true, &id);
    assert!(two.applies().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    two.click(APPLY);
    assert_eq!(two.applies(), [D]);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    // The press is never sent again.
    two.apply_for(false, &id);
    assert_eq!(two.applies(), [D]);
}

/// Beside an ordinary limit, the list is one part of the longer review:
/// each value and the list are shown once, under the original Apply and
/// the plan's word about this computer's check.
#[test]
fn a_list_beside_other_changes_is_one_part_of_the_original_review() {
    let mut two = two(None, shared(5));
    let a = two.a();
    let pane = two.pane(a);
    two.in_a(move |s, tx| budget_edit::open_row(s, pane, &Scope::Overall, tx));
    let ticket = budget_edit::buffer(two.state(), a, &Scope::Overall)
        .unwrap()
        .ticket;
    two.in_a(move |s, _| budget_edit::typed(s, a, &Scope::Overall, ticket, DAY, "40".into()));
    two.in_a(move |s, tx| budget_edit::done(s, pane, &Scope::Overall, ticket, tx));
    two.copy_billing("15");
    let id = two.review();
    let count = budget_edit::change_count(two.state());
    assert_eq!(count, 2);
    assert!(two.shows(&alfonso_core::panes::spending::review::title(count)));
    assert!(!two.shows("Use local project budgets?"));
    let key = table_key(Category::Project);
    let tables = two
        .rt
        .elements()
        .into_iter()
        .filter(|element| element.key.as_deref() == Some(key.as_str()) && !element.exiting)
        .count();
    assert_eq!(tables, 1, "the list is shown once");
    assert!(two.shows("Projects"));
    assert!(two.shows(
        "This computer will copy all three shared project budgets, then change Billing\u{2019}s \
         daily limit. No other computer will change."
    ));
    let mut rows = sample::rows(&shared(5), "fleet", &two.held().unwrap(), "user");
    rows.as_array_mut().unwrap().push(row(
        "/spend_limits/overall/day_usd",
        (Value::Null, "default"),
        (json!(40), "user"),
    ));
    two.answer(&id, rows, D);
    assert!(two.live(APPLY));
    assert!(two.shows(alfonso_core::panes::spending::review::APPLY));
    two.click(APPLY);
    assert_eq!(two.applies(), [D]);
}

/// Use shared project budgets… opens the switch back alone, from the
/// pointer and from the keyboard; Cancel and Escape take it out of the
/// draft again, and nothing is approved until its own control is pressed
/// for its plan.
#[test]
fn the_switch_back_is_reviewed_alone_and_cancel_or_escape_takes_it_out() {
    let mut two = two(Some(local()), shared(6));
    let (a, b) = (two.a(), two.b());
    let restore = restore_key(two.pane(a), Category::Project);
    assert!(two.live(&restore));
    two.click(&restore);
    assert!(
        two.state()
            .data
            .settings
            .drafts
            .get(&limits::key())
            .is_some_and(|draft| { page::sole_restore(draft, Category::Project) })
    );
    let first = two.reviewed(a).expect("the switch's review opened");
    assert!(
        matches!(two.top(a), Some(Opened::Named(form)) if form.restore == Some(Category::Project))
    );
    assert_eq!(two.plans(), std::slice::from_ref(&first));
    for words in [
        "Use shared project budgets?",
        "Two daily limits will change here.",
        "Billing \u{b7} daily",
        "Website \u{b7} daily",
        "Design and all monthly limits have the same amounts. Other budget categories \
         won\u{2019}t change.",
        words::USE_SHARED,
    ] {
        assert!(two.shows(words), "the review says {words:?}");
    }
    // The other window waits: its switch is off and says why.
    assert!(restore_blocked(two.state(), b, Category::Project).is_some());
    two.click(BACK);
    assert!(two.top(a).is_none());
    assert!(two.no_draft(), "Cancel takes the switch out");
    assert!(Driver::level_review(&two.state().data).unsent().is_none());

    // The keyboard: Return on the control, then Escape.
    let key = restore.clone();
    two.in_a(move |_, tx| crate::ui::focus(tx, key));
    settle(&mut two.rt, 2);
    press_return(&mut two.rt, false);
    two.both();
    let second = two.reviewed(a).expect("Return opened the review");
    assert_ne!(second, first);
    two.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    two.both();
    assert!(two.top(a).is_none());
    assert!(two.no_draft(), "Escape takes the switch out");

    // Approved, it is sent once, for its own plan.
    two.click(&restore);
    let third = two.reviewed(a).unwrap();
    two.apply_for(false, &third);
    assert!(two.applies().is_empty(), "no plan yet");
    let rows = sample::rows(&local(), "user", &shared(6), "fleet");
    two.answer(&third, rows, X);
    two.apply_for(false, &second);
    assert!(
        two.applies().is_empty(),
        "a closed review's press approves nothing"
    );
    two.click(APPLY);
    assert_eq!(two.applies(), [X]);
}

/// A shared amount can change without advancing this computer's settings
/// version. Neither a queued click nor Review again may approve the old
/// list. Only a fresh press on the new review approves the updated list.
#[test]
fn a_stale_review_never_approves_and_review_again_opens_a_new_one() {
    let mut two = two(None, shared(5));
    let a = two.a();
    two.copy_billing("15");
    let first = two.review();
    let rows = sample::rows(&shared(5), "fleet", &two.held().unwrap(), "user");
    two.answer(&first, rows, D);
    assert!(two.live(APPLY));
    two.rt.update(|s, _| sample::install(s, None, &shared(6)));
    two.both();
    assert!(two.shows("Shared project budgets changed"));
    assert!(two.shows("Website\u{2019}s daily limit changed from $5 to $6."));
    assert!(!two.live(APPLY), "a stale review offers no approval");
    assert!(two.live(AGAIN));
    two.apply_for(false, &first);
    assert!(two.applies().is_empty());
    assert!(crate::gate::take_authorized().is_empty());

    two.click(AGAIN);
    assert!(two.applies().is_empty(), "Review again approves nothing");
    let plans = two.plans();
    assert_eq!(plans.len(), 2);
    let second = two.reviewed(a).expect("a new review opened");
    assert_eq!(second, plans[1]);
    assert_ne!(second, first);
    assert!(matches!(two.top(a), Some(Opened::Named(form)) if form.since.is_some()));
    assert!(two.shows(
        "This copy includes the new $6 daily limit for Website. No other computer will change."
    ));
    assert!(two.shows("$6 / $12"));
    assert!(!two.live(APPLY));
    let rows = sample::rows(&shared(6), "fleet", &two.held().unwrap(), "user");
    two.answer(&second, rows, X);
    two.apply_for(false, &first);
    assert!(
        two.applies().is_empty(),
        "the replaced review's press sends nothing"
    );
    two.apply_for(true, &second);
    assert!(
        two.applies().is_empty(),
        "another window's press sends nothing"
    );
    two.click(APPLY);
    assert_eq!(two.applies(), [X]);
}

/// A review covered by another dialog, a window with no connection and a
/// window that only looks approve nothing and leave no switch behind.
#[test]
fn covered_disconnected_and_look_only_windows_write_nothing() {
    let mut two = two(Some(local()), shared(6));
    let (a, b) = (two.a(), two.b());
    let restore = restore_key(two.pane(a), Category::Project);
    two.click(&restore);
    let id = two.reviewed(a).unwrap();
    let rows = sample::rows(&local(), "user", &shared(6), "fleet");
    two.answer(&id, rows, D);
    two.in_a(|s, _| s.cover_with_reader(a, Dialog::SettingsChange, None));
    two.apply_for(false, &id);
    assert!(
        two.applies().is_empty(),
        "a covered review approves nothing"
    );
    two.in_a(|s, _| s.close_dialog(a));

    // A comes to only look: its review is given back and the switch goes.
    two.rt.update(|s, _| s.windows.first_mut().gate.look_only());
    two.both();
    two.apply_for(false, &id);
    assert!(two.applies().is_empty());
    assert!(two.top(a).is_none());
    assert!(two.no_draft(), "the switch left with its review");
    assert!(restore_blocked(two.state(), a, Category::Project).is_some());
    let pane = two.pane(a);
    two.in_a(move |s, tx| super::restore(s, pane, Category::Project, tx));
    assert!(two.no_draft(), "a window that only looks stages nothing");

    // With no connection, B's press stages nothing and asks for nothing.
    two.rt
        .update(|s, _| *s.data.link = Link::Unavailable("No link.".into()));
    two.both();
    let asked = two.plans().len();
    let pane = two.pane(b);
    two.in_b(move |s, tx| super::restore(s, pane, Category::Project, tx));
    two.both();
    assert_eq!(two.plans().len(), asked);
    assert!(two.no_draft());
    assert!(two.top(b).is_none());
    assert!(two.applies().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

/// A long comparison builds only the rows in or near the visible area.
#[test]
fn a_long_list_builds_only_the_lines_near_sight() {
    let mut list = serde_json::Map::new();
    for at in 0..120 {
        list.insert(
            format!("p{at:03}"),
            json!({"day_usd": at + 1, "month_usd": 100 + at}),
        );
    }
    list.insert(BILLING.into(), json!({"day_usd": 10, "month_usd": 20}));
    let mut two = two(None, Value::Object(list));
    two.copy_billing("15");
    two.review();
    let lines = format!("{}-lines", table_key(Category::Project));
    let prefix = format!("{lines}-");
    let built = two
        .rt
        .elements()
        .into_iter()
        .filter(|element| {
            element.key.as_deref().is_some_and(|key| {
                key.strip_prefix(&prefix)
                    .is_some_and(|at| at.chars().all(|c| c.is_ascii_digit()))
            })
        })
        .count();
    assert!(rect_of(&two.rt, &format!("{lines}-0")).is_some());
    assert!(built > 0 && built < 60, "{built} of 122 lines are built");
}
