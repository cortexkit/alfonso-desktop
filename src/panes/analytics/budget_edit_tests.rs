//! Two windows on one draft of the spending limits, driven through the
//! app with its settings calls recorded, not sent. A row is open in one
//! window at a time, input one window hasn't finished holds every window's
//! Review and Apply, Discard waits for it, a plan one window asked for only
//! to check the draft never becomes another window's review, a window
//! that only looks gives back what it held, and only the dialog on top,
//! and only the editor a press was drawn for, acts.

use std::time::Instant;

use alfonso_core::gate::Gate;
use alfonso_core::panes::settings::review::{PlanAnswer, PlanId};
use alfonso_core::panes::spending::editors::{FINISH_ELSEWHERE, OPEN_ELSEWHERE};
use alfonso_core::panes::spending::{Scope, settings as limits};
use alfonso_core::wire::Link;
use alfonso_core::wire::settings::{EditAction, PlanView};
use rune::{Runtime, TextEdit, Tx};
use serde_json::json;

use super::*;
use crate::panes::settings::{SpendingPicture, spending_plan, spending_scene};
use crate::screen_tests::{settle, window_of};
use crate::source::settings_reads::{Request, take_level_plan};

/// A and B, two windows on Budgets, with the settings calls recorded.
struct Two {
    rt: Runtime<App>,
    /// The key the app's windows know B by.
    b: String,
}

/// Budgets in two windows whose gates let a real press through, over the
/// sample limits, with the settings calls recorded.
fn two() -> Two {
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
    // The settings the first draws asked to read again are answered as
    // the scene holds them.
    two.rt
        .update(|s, _| spending_scene(s, SpendingPicture::Set));
    two.both();
    two.rt
        .update(|s, _| s.settings_reads.calls.as_mut().unwrap().clear());
    two
}

impl Two {
    /// Runs `act` as a handler of window B.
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

    /// Runs `act` as a handler of the first window, A.
    fn in_a<R>(&mut self, act: impl FnOnce(&mut App, &mut Tx) -> R) -> R {
        let mut out = None;
        self.rt.update(|s, tx| out = Some(act(s, tx)));
        out.expect("the handler ran")
    }

    /// Lets both windows poll and draw.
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
        pane_of(&self.rt.state, window).expect("Analytics is shown")
    }

    fn state(&self) -> &App {
        &self.rt.state
    }
}

fn calls(two: &Two) -> &[Request] {
    two.rt.state.settings_reads.calls.as_deref().unwrap()
}

fn plans(two: &Two) -> Vec<PlanId> {
    calls(two)
        .iter()
        .filter_map(|call| match call {
            Request::LevelPlan { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect()
}

fn applies(two: &Two) -> usize {
    calls(two)
        .iter()
        .filter(|call| matches!(call, Request::LevelApply { .. }))
        .count()
}

fn discards(two: &Two) -> Vec<String> {
    calls(two)
        .iter()
        .filter_map(|call| match call {
            Request::Discard(digest) => Some(digest.clone()),
            _ => None,
        })
        .collect()
}

const OVERALL: &str = "/spend_limits/overall";
const DEFAULT: &str = "/spend_limits/alfonso_default";

fn held_at(two: &Two, path: &str) -> Option<EditAction> {
    two.state()
        .data
        .settings
        .drafts
        .get(&limits::key())?
        .held()
        .iter()
        .find(|edit| edit.path == path)
        .map(|edit| edit.action.clone())
}

fn no_draft(two: &Two) -> bool {
    !two.state()
        .data
        .settings
        .drafts
        .contains_key(&limits::key())
}

/// Opens `scope`'s row in B, or else A.
fn open(two: &mut Two, in_b: bool, scope: &Scope) {
    let window = if in_b { two.b() } else { two.a() };
    let pane = two.pane(window);
    let scope = scope.clone();
    let act = move |s: &mut App, tx: &mut Tx| open_row(s, pane, &scope, tx);
    if in_b { two.in_b(act) } else { two.in_a(act) }
}

/// The editor window `window` has open on `scope`'s row.
fn ticket_of(two: &Two, window: WindowId, scope: &Scope) -> Option<Ticket> {
    buffer(two.state(), window, scope).map(|held| held.ticket)
}

/// Types `text` into the day field of `scope`'s row open in `window`.
fn type_day(two: &mut Two, window: WindowId, scope: &Scope, text: &str) {
    let ticket = ticket_of(two, window, scope).expect("the day field is open in this window");
    let scope = scope.clone();
    let text = text.to_owned();
    two.in_a(move |s, _| typed(s, window, &scope, ticket, DAY, text));
}

/// Review… in B, or else A.
fn review_in(two: &mut Two, in_b: bool) {
    let window = if in_b { two.b() } else { two.a() };
    let pane = two.pane(window);
    let act = move |s: &mut App, tx: &mut Tx| review(s, pane, tx);
    if in_b {
        two.in_b(act)
    } else {
        two.in_a(act)
    }
    two.both();
}

/// Back in the review B shows, or else A.
fn back_in(two: &mut Two, in_b: bool) {
    let act = |s: &mut App, tx: &mut Tx| crate::dialog::close(s, tx);
    if in_b {
        two.in_b(act)
    } else {
        two.in_a(act)
    }
    two.both();
}

/// The review a window's Review dialog shows.
fn reviewed(two: &Two, window: WindowId) -> Option<PlanId> {
    bound(two.state(), window)
}

/// The daemon's plan of the draft as it stands, under `digest`.
fn plan(two: &Two, digest: &str) -> PlanView {
    let settings = &two.state().data.settings;
    let pair = &settings.show_pairs[&limits::key()];
    let held = settings.drafts[&limits::key()].held().to_vec();
    let mut plan = spending_plan(pair, &held, false);
    plan.digest = digest.into();
    plan
}

fn answer(two: &mut Two, id: &PlanId, plan: PlanView) {
    let id = id.clone();
    two.rt
        .update(move |s, _| take_level_plan(&mut s.data, &id, PlanAnswer::Plan(plan)));
    two.both();
}

/// Apply in the review B shows, or else A, pressed for `plan`.
fn apply_in(two: &mut Two, in_b: bool, plan: &PlanId) {
    let plan = plan.clone();
    let act = move |s: &mut App, tx: &mut Tx| {
        apply(s, &plan, crate::dialog::budget::APPLY, tx);
    };
    if in_b { two.in_b(act) } else { two.in_a(act) }
}

const D: &str = "sha256:dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
const X: &str = "sha256:eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";

#[test]
fn a_covered_budget_review_reserves_the_plan_but_cannot_apply_it() {
    let mut two = two();
    let a = two.a();
    open(&mut two, false, &Scope::Overall);
    type_day(&mut two, a, &Scope::Overall, "25");
    review_in(&mut two, false);
    let id = reviewed(&two, a).unwrap();
    let ready = plan(&two, D);
    answer(&mut two, &id, ready);
    two.in_a(|s, _| s.cover_with_reader(a, Dialog::SettingsChange, None));
    assert_eq!(reviewed(&two, a), Some(id.clone()));
    apply_in(&mut two, false, &id);
    assert_eq!(applies(&two), 0);
    assert!(crate::gate::take_authorized().is_empty());
    two.in_a(|s, _| s.close_dialog(a));
    assert!(matches!(
        &*two.state().windows.get(a).dialog,
        Some(Dialog::Budget(_))
    ));
    apply_in(&mut two, false, &id);
    assert_eq!(applies(&two), 1);
}

#[test]
fn replacing_the_rules_dialog_frees_other_windows_without_staging_a_choice() {
    let mut two = two();
    let (a, b) = (two.a(), two.b());
    open(&mut two, true, &Scope::Overall);
    type_day(&mut two, b, &Scope::Overall, "25");
    let pane = two.pane(a);
    two.in_a(|s, tx| open_rules(s, pane, tx));
    let ticket = editors(two.state()).rules().unwrap().ticket;
    two.in_a(|s, tx| pick(s, ticket, limits::AT_LIMIT, "card", tx));
    assert!(review_blocked(two.state(), b).is_some());
    two.in_a(|s, _| s.open_dialog(a, Dialog::SettingsChange));
    two.both();
    assert!(editors(two.state()).rules().is_none());
    assert!(held_at(&two, limits::AT_LIMIT).is_none());
    assert_eq!(review_blocked(two.state(), b), None);
    review_in(&mut two, true);
    assert!(reviewed(&two, b).is_some());
}

/// A row is open in one window at a time: the other window's Edit budget
/// for it is off and says why, and its other rows stay editable.
#[test]
fn a_row_open_in_one_window_is_read_only_in_the_other() {
    let mut two = two();
    open(&mut two, false, &Scope::Overall);
    open(&mut two, true, &Scope::Overall);
    let a = Driver::owner(two.state(), two.a());
    assert_eq!(
        editors(two.state())
            .editor(&Scope::Overall)
            .map(|e| e.window),
        Some(a)
    );
    assert!(buffer(two.state(), two.b(), &Scope::Overall).is_none());
    two.both();
    let key = edit_key(two.pane(two.b()), &Scope::Overall);
    let b = two.b.clone();
    let label = two
        .rt
        .with_window(&b, move |window| {
            window
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key.as_str()))
                .and_then(|e| e.label)
        })
        .expect("B is open")
        .unwrap_or_default();
    assert!(label.ends_with(OPEN_ELSEWHERE), "{label}");
    open(&mut two, true, &Scope::EveryAlfonso);
    assert!(buffer(two.state(), two.b(), &Scope::EveryAlfonso).is_some());
}

/// Input one window hasn't finished holds every window, even while that
/// window shows something else: Review and Apply do nothing in the other,
/// even with a plan ready. Closing the window puts its row back, and the
/// other window can review with no new edit and no text carried over.
#[test]
fn unfinished_input_in_a_hidden_window_holds_review_and_apply_elsewhere() {
    let mut two = two();
    let (a, b) = (two.a(), two.b());
    // A plan of the overall day at $25, ready in A.
    open(&mut two, false, &Scope::Overall);
    type_day(&mut two, a, &Scope::Overall, "25");
    review_in(&mut two, false);
    let first = reviewed(&two, a).expect("A reviews");
    let ready = plan(&two, D);
    answer(&mut two, &first, ready);
    back_in(&mut two, false);
    // B leaves a typo in another row, then shows another place.
    open(&mut two, true, &Scope::EveryAlfonso);
    type_day(&mut two, b, &Scope::EveryAlfonso, "4x");
    two.in_b(|s, tx| s.open_view_keyed("Rooms", tx));
    two.both();
    assert!(
        !super::super::budgets::shown_in(two.state(), b),
        "B shows Rooms"
    );
    assert!(review_blocked(two.state(), a).is_some());
    review_in(&mut two, false);
    apply_in(&mut two, false, &first);
    two.both();
    assert!(reviewed(&two, a).is_none());
    assert_eq!(applies(&two), 0);
    // B closes: its row goes back as it was, and A reviews the draft as it
    // stood, with no new edit.
    two.rt.update(move |s, _| s.windows.remove(b));
    settle(&mut two.rt, 3);
    assert!(editors(two.state()).editor(&Scope::EveryAlfonso).is_none());
    assert_eq!(held_at(&two, DEFAULT), None);
    assert_eq!(review_blocked(two.state(), a), None);
    let pane = two.pane(a);
    two.in_a(|s, tx| review(s, pane, tx));
    settle(&mut two.rt, 3);
    assert!(reviewed(&two, a).is_some());
}

/// Discard waits while another window holds unfinished input, or a rules
/// dialog with a changed choice, and says why. A finished editor or an
/// unchanged rules dialog elsewhere doesn't hold it: Discard closes them,
/// and their queued presses do nothing.
#[test]
fn discard_waits_for_unfinished_input_in_another_window() {
    let mut two = two();
    let (a, b) = (two.a(), two.b());
    let (a_pane, b_pane) = (two.pane(a), two.pane(b));
    open(&mut two, false, &Scope::Overall);
    type_day(&mut two, a, &Scope::Overall, "25");
    open(&mut two, true, &Scope::EveryAlfonso);
    type_day(&mut two, b, &Scope::EveryAlfonso, "4");
    type_day(&mut two, a, &Scope::Overall, "25x");
    assert_eq!(
        discard_blocked(two.state(), b).as_deref(),
        Some(FINISH_ELSEWHERE)
    );
    two.in_b(|s, tx| discard(s, b_pane, tx));
    assert!(held_at(&two, OVERALL).is_some());
    // A's input reads again: B's Discard closes A's editor, and A's Done,
    // queued before, does nothing.
    type_day(&mut two, a, &Scope::Overall, "30");
    assert_eq!(discard_blocked(two.state(), b), None);
    let queued = ticket_of(&two, a, &Scope::Overall).expect("A's editor");
    two.in_b(|s, tx| discard(s, b_pane, tx));
    assert!(no_draft(&two));
    assert!(editors(two.state()).editors().next().is_none());
    two.in_a(|s, tx| done(s, a_pane, &Scope::Overall, queued, tx));
    assert!(no_draft(&two));
    // A rules dialog with a changed choice holds Discard; with none, it
    // doesn't, and Discard closes it.
    two.in_a(|s, tx| open_rules(s, a_pane, tx));
    let ticket = editors(two.state())
        .rules()
        .expect("the rules dialog")
        .ticket;
    open(&mut two, true, &Scope::EveryAlfonso);
    type_day(&mut two, b, &Scope::EveryAlfonso, "4");
    assert_eq!(discard_blocked(two.state(), b), None);
    two.in_a(|s, tx| pick(s, ticket, limits::AT_LIMIT, "card", tx));
    assert_eq!(
        discard_blocked(two.state(), b).as_deref(),
        Some(FINISH_ELSEWHERE)
    );
    two.in_a(|s, tx| pick(s, ticket, limits::AT_LIMIT, "refuse", tx));
    two.in_b(|s, tx| discard(s, b_pane, tx));
    assert!(editors(two.state()).rules().is_none());
    // The rules dialog's queued Done holds nothing.
    assert_eq!(two.in_a(|s, tx| rules_done(s, ticket, tx)), Ok(()));
    assert!(no_draft(&two));
}

/// A plan one window asked for to check the draft never becomes another
/// window's review: B's Review begins its own, and whichever answer comes
/// first, B's plan is never given back, A authorizes nothing, and B's
/// Apply sends once. A different plan A's check was given is given back
/// once.
#[test]
fn a_check_never_becomes_another_windows_review_in_either_reply_order() {
    for (a_first, a_digest) in [(true, D), (false, D), (true, X)] {
        let mut two = two();
        let (a, b) = (two.a(), two.b());
        let a_pane = two.pane(a);
        open(&mut two, false, &Scope::Overall);
        type_day(&mut two, a, &Scope::Overall, "25");
        let ticket = ticket_of(&two, a, &Scope::Overall).expect("A's editor");
        two.in_a(|s, tx| done(s, a_pane, &Scope::Overall, ticket, tx));
        let check = plans(&two).pop().expect("A's check");
        assert_eq!(check.owner, Driver::owner(two.state(), a));
        review_in(&mut two, true);
        let mine = reviewed(&two, b).expect("B reviews");
        assert_ne!(mine, check);
        assert_eq!(mine.owner, Driver::owner(two.state(), b));
        let (a_plan, b_plan) = (plan(&two, a_digest), plan(&two, D));
        if a_first {
            answer(&mut two, &check, a_plan);
            answer(&mut two, &mine, b_plan);
        } else {
            answer(&mut two, &mine, b_plan);
            answer(&mut two, &check, a_plan);
        }
        two.both();
        assert!(
            !discards(&two).contains(&D.to_owned()),
            "{:?}",
            discards(&two)
        );
        if a_digest == X {
            assert_eq!(discards(&two), [X]);
        }
        apply_in(&mut two, false, &check);
        apply_in(&mut two, false, &mine);
        assert_eq!(applies(&two), 0, "A authorizes nothing");
        apply_in(&mut two, true, &mine);
        apply_in(&mut two, true, &mine);
        assert_eq!(applies(&two), 1);
        assert_eq!(crate::gate::take_authorized().len(), 1);
    }
}

/// A window that may only look gives back what it held: its unsent review
/// and dialog go, its editor with a typo puts its row back, and another
/// window reviews the draft with no new edit.
#[test]
fn a_window_that_comes_to_only_look_gives_back_its_review_and_editors() {
    let mut two = two();
    let (a, b) = (two.a(), two.b());
    open(&mut two, false, &Scope::Overall);
    type_day(&mut two, a, &Scope::Overall, "25");
    review_in(&mut two, false);
    assert!(reviewed(&two, a).is_some());
    two.rt.update(|s, _| s.windows.first_mut().gate.look_only());
    two.both();
    assert!(reviewed(&two, a).is_none());
    assert!(Driver::level_review(&two.state().data).unsent().is_none());
    assert_eq!(review_blocked(two.state(), b), None);
    review_in(&mut two, true);
    assert!(reviewed(&two, b).is_some());
    back_in(&mut two, true);
    // An editor with a typo in a window that comes to only look puts its
    // row back as it found it.
    open(&mut two, true, &Scope::EveryAlfonso);
    type_day(&mut two, b, &Scope::EveryAlfonso, "4");
    let held = held_at(&two, DEFAULT);
    type_day(&mut two, b, &Scope::EveryAlfonso, "4x");
    two.rt
        .update(move |s, _| s.windows.get_mut(b).gate.look_only());
    two.both();
    assert!(editors(two.state()).editor(&Scope::EveryAlfonso).is_none());
    assert_ne!(held, None);
    assert_eq!(held_at(&two, DEFAULT), None);
}

/// A finished editor in A closes when B takes the review, keeping what it
/// held: after B goes Back the draft keeps it, a new editor in A starts
/// from it, and a typo there then Escape leaves it as it was, never A's
/// older value.
#[test]
fn a_review_elsewhere_closes_finished_editors_and_escape_keeps_the_reviewed_value() {
    let mut two = two();
    let a = two.a();
    let a_pane = two.pane(a);
    open(&mut two, false, &Scope::Overall);
    type_day(&mut two, a, &Scope::Overall, "20");
    let twenty = held_at(&two, OVERALL);
    assert_eq!(
        twenty,
        Some(EditAction::Set(json!({"day_usd": 20, "month_usd": 30})))
    );
    review_in(&mut two, true);
    assert!(editors(two.state()).editor(&Scope::Overall).is_none());
    assert_eq!(held_at(&two, OVERALL), twenty);
    // While B reviews, A can't change the draft.
    open(&mut two, false, &Scope::Overall);
    assert!(editors(two.state()).editor(&Scope::Overall).is_none());
    back_in(&mut two, true);
    assert_eq!(held_at(&two, OVERALL), twenty);
    open(&mut two, false, &Scope::Overall);
    assert_eq!(
        editors(two.state()).seed(&two.state().data.settings, &Scope::Overall),
        Some((Some(2000), Some(3000)))
    );
    type_day(&mut two, a, &Scope::Overall, "20x");
    let ticket = ticket_of(&two, a, &Scope::Overall).expect("A's editor");
    two.in_a(|s, tx| escape(s, a_pane, &Scope::Overall, ticket, tx));
    assert_eq!(held_at(&two, OVERALL), twenty);
}

/// Input, Done, Escape and Use the default for an editor that has closed
/// do nothing to the editor opened on the same row after it, even across
/// a discard; the closed editor's field text and undo history go with it.
#[test]
fn a_stale_press_or_input_never_reaches_the_row_opened_again() {
    let mut two = two();
    let (a, b) = (two.a(), two.b());
    let (pane, b_pane) = (two.pane(a), two.pane(b));
    let overall = Scope::Overall;
    open(&mut two, false, &overall);
    type_day(&mut two, a, &overall, "25");
    let old = ticket_of(&two, a, &overall).expect("A's editor");
    // The field's text as Rune left it for that editor.
    two.rt.update(move |s, _| {
        s.windows.get_mut(a).panes.budgets.inputs.insert(
            (Scope::Overall, DAY, old),
            ("25".into(), TextEdit::new("25")),
        );
    });
    two.in_b(|s, tx| discard(s, b_pane, tx));
    assert!(no_draft(&two));
    assert!(two.state().windows.get(a).panes.budgets.inputs.is_empty());
    open(&mut two, false, &overall);
    let new = ticket_of(&two, a, &overall).expect("A's new editor");
    assert_ne!(new, old);
    two.in_a(move |s, _| typed(s, a, &Scope::Overall, old, DAY, "99".into()));
    two.in_a(|s, tx| use_default(s, pane, &Scope::Overall, old, tx));
    two.in_a(|s, tx| done(s, pane, &Scope::Overall, old, tx));
    two.in_a(|s, tx| escape(s, pane, &Scope::Overall, old, tx));
    assert!(no_draft(&two));
    assert_eq!(ticket_of(&two, a, &overall), Some(new), "still open");
    assert_eq!(
        buffer(two.state(), a, &overall).map(|held| held.typed),
        Some([None, None])
    );
    // The new editor's own input and Done act, and its field text goes
    // when it closes.
    type_day(&mut two, a, &overall, "30");
    assert!(held_at(&two, OVERALL).is_some());
    two.rt.update(move |s, _| {
        s.windows.get_mut(a).panes.budgets.inputs.insert(
            (Scope::Overall, DAY, new),
            ("30".into(), TextEdit::new("30")),
        );
    });
    two.in_a(|s, tx| done(s, pane, &Scope::Overall, new, tx));
    assert_eq!(ticket_of(&two, a, &overall), None);
    assert!(two.state().windows.get(a).panes.budgets.inputs.is_empty());
}

/// A Review dialog replaced by another dialog, or cleared from under one,
/// gives back its review once if it was never sent, and another window can
/// then review. One whose Apply was already sent is left to finish: its
/// plan is never given back and the draft stays locked for the answer.
#[test]
fn a_replaced_or_cleared_review_gives_back_only_an_unsent_plan() {
    let mut two = two();
    let (a, b) = (two.a(), two.b());
    open(&mut two, false, &Scope::Overall);
    type_day(&mut two, a, &Scope::Overall, "25");
    review_in(&mut two, false);
    let first = reviewed(&two, a).expect("A reviews");
    let ready = plan(&two, D);
    answer(&mut two, &first, ready);
    // Covered by another dialog, A keeps the review.
    two.in_a(|s, _| s.cover_with_reader(a, Dialog::SettingsChange, None));
    assert_eq!(reviewed(&two, a), Some(first.clone()));
    assert!(review_blocked(two.state(), b).is_some());
    // A new dialog clears the stack: the review is given back, once.
    two.in_a(|s, _| s.open_dialog(a, Dialog::SettingsChange));
    two.both();
    assert!(reviewed(&two, a).is_none());
    assert!(Driver::level_review(&two.state().data).unsent().is_none());
    assert_eq!(discards(&two), [D]);
    assert_eq!(review_blocked(two.state(), b), None);
    // B reviews and applies, then another dialog takes the review's place.
    review_in(&mut two, true);
    let second = reviewed(&two, b).expect("B reviews");
    let ready = plan(&two, X);
    answer(&mut two, &second, ready);
    apply_in(&mut two, true, &second);
    assert_eq!(applies(&two), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    two.in_b(|s, _| s.open_dialog(b, Dialog::SettingsChange));
    two.both();
    assert_eq!(discards(&two), [D], "a sent plan is never given back");
    assert!(Driver::level_review(&two.state().data).locked(&limits::key()));
    assert_eq!(applies(&two), 1);
}

/// A rules dialog another dialog covers keeps its choices and acts on no
/// press until it is on top again; cleared from under a new dialog, its
/// choices go and hold nothing.
#[test]
fn a_covered_rules_dialog_waits_and_a_cleared_one_gives_its_choices_back() {
    let mut two = two();
    let a = two.a();
    let pane = two.pane(a);
    two.in_a(|s, tx| open_rules(s, pane, tx));
    let ticket = editors(two.state())
        .rules()
        .expect("the rules dialog")
        .ticket;
    two.in_a(|s, tx| pick(s, ticket, limits::AT_LIMIT, "card", tx));
    two.in_a(|s, _| s.cover_with_reader(a, Dialog::SettingsChange, None));
    assert_eq!(two.in_a(|s, tx| rules_done(s, ticket, tx)), Ok(()));
    two.in_a(|s, tx| pick(s, ticket, limits::AT_LIMIT, "refuse", tx));
    assert!(held_at(&two, limits::AT_LIMIT).is_none());
    assert!(
        editors(two.state())
            .rules()
            .is_some_and(|rules| rules.changed())
    );
    assert!(editors(two.state()).review_blocked().is_some());
    // On top again, it is the same dialog with the same choice.
    two.in_a(|s, _| s.close_dialog(a));
    assert!(rules_on_top(two.state(), a, ticket));
    assert!(
        editors(two.state())
            .rules()
            .is_some_and(|rules| rules.changed())
    );
    // Covered again, then cleared by a new dialog: its choice goes.
    two.in_a(|s, _| s.cover_with_reader(a, Dialog::SettingsChange, None));
    two.in_a(|s, _| s.open_dialog(a, Dialog::SettingsChange));
    assert!(editors(two.state()).rules().is_none());
    assert!(editors(two.state()).review_blocked().is_none());
    assert!(held_at(&two, limits::AT_LIMIT).is_none());
}

/// A window that doesn't own the review can't act on it: while A's review
/// is open, B's Review… waits and says why, and B's Review…, Apply for A's
/// plan, Discard and giving the plan back do nothing. Each window keeps
/// showing what it showed, and A's own Apply then sends the plan once.
#[test]
fn a_window_that_does_not_own_the_review_cannot_apply_close_or_discard_it() {
    let _ = crate::gate::take_authorized();
    let mut two = two();
    let (a, b) = (two.a(), two.b());
    open(&mut two, false, &Scope::Overall);
    type_day(&mut two, a, &Scope::Overall, "25");
    review_in(&mut two, false);
    let id = reviewed(&two, a).expect("A reviews");
    let ready = plan(&two, D);
    answer(&mut two, &id, ready);
    let draft = two.state().data.settings.drafts.clone();
    let elsewhere = Some(alfonso_core::panes::spending::review::REVIEW_ELSEWHERE.to_owned());
    assert_eq!(review_blocked(two.state(), b), elsewhere);
    assert_eq!(edit_blocked(two.state(), b), elsewhere);
    let asked = plans(&two).len();
    review_in(&mut two, true);
    apply_in(&mut two, true, &id);
    let pane = two.pane(b);
    two.in_b(move |s, tx| discard(s, pane, tx));
    let given = id.clone();
    two.in_b(move |s, tx| release(s, &given, tx));
    two.both();
    assert_eq!(plans(&two).len(), asked, "B asked for no plan");
    assert_eq!(applies(&two), 0);
    assert!(discards(&two).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(two.state().data.settings.drafts, draft);
    assert_eq!(reviewed(&two, a), Some(id.clone()));
    assert_eq!(reviewed(&two, b), None);
    assert!(super::super::budgets::shown_in(two.state(), a));
    assert!(super::super::budgets::shown_in(two.state(), b));
    assert!(two.state().windows.get(b).dialog.is_none());
    apply_in(&mut two, false, &id);
    assert_eq!(applies(&two), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

/// The reviewing window closing before its Apply gives its plan back
/// once and leaves the draft: the other window reviews it with no new edit
/// and applies it once, and the closed window's plan is never applied.
#[test]
fn the_reviewing_window_closing_gives_its_unsent_plan_back_once() {
    let _ = crate::gate::take_authorized();
    let mut two = two();
    let (a, b) = (two.a(), two.b());
    open(&mut two, true, &Scope::Overall);
    type_day(&mut two, b, &Scope::Overall, "25");
    review_in(&mut two, true);
    let id = reviewed(&two, b).expect("B reviews");
    let ready = plan(&two, D);
    answer(&mut two, &id, ready);
    let held = held_at(&two, OVERALL);
    assert!(held.is_some());
    assert!(review_blocked(two.state(), a).is_some());
    let key = two.b.clone();
    assert!(two.rt.request_close_window(&key));
    settle(&mut two.rt, 3);
    assert_eq!(discards(&two), [D], "B's plan goes back once");
    assert_eq!(applies(&two), 0);
    assert_eq!(held_at(&two, OVERALL), held, "the draft stays");
    assert_eq!(review_blocked(two.state(), a), None);
    // A reviews with no new edit, under its own review.
    review_in(&mut two, false);
    let fresh = reviewed(&two, a).expect("A reviews the draft as it stands");
    assert_ne!(fresh, id);
    let ready = plan(&two, X);
    answer(&mut two, &fresh, ready);
    apply_in(&mut two, false, &id);
    assert_eq!(applies(&two), 0, "the closed window's plan");
    apply_in(&mut two, false, &fresh);
    assert_eq!(applies(&two), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert_eq!(discards(&two), [D]);
    assert!(super::super::budgets::shown_in(two.state(), a));
}

/// A window closing after its Apply was sent gives nothing back and sends
/// nothing again: the save is settled from its answer, which takes the
/// change out of the draft.
#[test]
fn a_sent_apply_outlives_its_window_and_is_never_sent_again() {
    let _ = crate::gate::take_authorized();
    let mut two = two();
    let b = two.b();
    open(&mut two, true, &Scope::Overall);
    type_day(&mut two, b, &Scope::Overall, "25");
    review_in(&mut two, true);
    let id = reviewed(&two, b).expect("B reviews");
    let ready = plan(&two, D);
    answer(&mut two, &id, ready);
    apply_in(&mut two, true, &id);
    two.both();
    assert_eq!(applies(&two), 1);
    let key = two.b.clone();
    assert!(two.rt.request_close_window(&key));
    settle(&mut two.rt, 3);
    assert!(discards(&two).is_empty(), "a sent plan isn't given back");
    assert_eq!(applies(&two), 1, "nothing is sent again");
    let apply = calls(&two)
        .iter()
        .find_map(|call| match call {
            Request::LevelApply { id, .. } => Some(id.clone()),
            _ => None,
        })
        .expect("the Apply sent");
    two.rt.update(move |s, _| {
        crate::source::settings_reads::take_level_apply(
            &mut s.data,
            &apply,
            alfonso_core::panes::settings::review::ApplyAnswer::Applied,
        );
    });
    settle(&mut two.rt, 3);
    assert_eq!(
        held_at(&two, OVERALL),
        None,
        "the saved change left the draft"
    );
    assert_eq!(applies(&two), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1);
}
