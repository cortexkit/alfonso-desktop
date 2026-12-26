//! The spending limits driven as a person drives them: Settings' Spending
//! entry opens Budgets in Analytics, where a row's Edit budget holds typed
//! limits in the draft, Budget rules… holds the two rules, and only Apply
//! in the review saves, through the input gate. What the window shows and
//! what it asks the daemon for are both checked.

use alfonso_core::gate::Gate;
use alfonso_core::panes::settings::review as plan_rules;
use alfonso_core::panes::spending::{Scope, review as budget_words, settings as limits};
use alfonso_core::wire::settings::{EditAction, PlanView};
use serde_json::{Value, json};

use super::edits::{enter, focus, type_over, value, wait_for};
use super::*;
use crate::dialog::Dialog;
use crate::dialog::budget as review_dialog;
use crate::panes::analytics::{budget_draw, budget_edit};
use crate::source::settings_reads::{take_level_apply, take_level_plan, take_schema};

/// Budgets as `picture` draws it, in a window whose gate lets a real press
/// through and whose settings calls are recorded, not sent.
fn ready(picture: SpendingPicture) -> Runtime<App> {
    let mut rt = window();
    rt.update(|s, _| {
        linked(s);
        spending_scene(s, picture);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 4);
    // Reinstall the sample settings and clear calls from the first draw.
    rt.update(|s, _| {
        spending_scene(s, picture);
        s.settings_reads.calls.as_mut().unwrap().clear();
    });
    settle(&mut rt, 4);
    rt
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
}

/// The Analytics pane of the first window.
fn budgets_pane(rt: &Runtime<App>) -> u64 {
    budget_edit::pane_of(&rt.state, rt.state.windows.first_id()).expect("Analytics is shown")
}

const OVERALL: &str = "/spend_limits/overall";

/// What the budget draft holds at `path`.
fn held_at(rt: &Runtime<App>, path: &str) -> Option<EditAction> {
    rt.state
        .data
        .settings
        .drafts
        .get(&limits::key())?
        .held()
        .iter()
        .find(|edit| edit.path == path)
        .map(|edit| edit.action.clone())
}

/// The plans asked for so far, with the edits each carries.
fn plans(rt: &Runtime<App>) -> Vec<(plan_rules::PlanId, Value)> {
    calls(rt)
        .iter()
        .filter_map(|call| match call {
            Request::LevelPlan { id, edits, .. } => {
                Some((id.clone(), serde_json::to_value(edits).unwrap()))
            }
            _ => None,
        })
        .collect()
}

/// The approvals sent so far.
fn applies(rt: &Runtime<App>) -> Vec<(plan_rules::ApplyId, alfonso_core::gate::Operation)> {
    calls(rt)
        .iter()
        .filter_map(|call| match call {
            Request::LevelApply { id, operation } => Some((id.clone(), operation.clone())),
            _ => None,
        })
        .collect()
}

/// The plans given back so far.
fn discards(rt: &Runtime<App>) -> Vec<String> {
    calls(rt)
        .iter()
        .filter_map(|call| match call {
            Request::Discard(digest) => Some(digest.clone()),
            _ => None,
        })
        .collect()
}

/// Each edit a plan request carries, as `(path, module, layer, set or
/// remove)`.
fn sent(edits: &Value) -> Vec<(String, String, String, Value)> {
    edits
        .as_array()
        .unwrap()
        .iter()
        .map(|edit| {
            let action = edit
                .get("set")
                .map(|set| json!({"set": set}))
                .unwrap_or_else(|| json!({"remove": edit["remove"]}));
            (
                edit["path"].as_str().unwrap().to_owned(),
                edit["module_id"].as_str().unwrap().to_owned(),
                edit["layer"].as_str().unwrap().to_owned(),
                action,
            )
        })
        .collect()
}

/// The paths a draft holds.
fn held(rt: &Runtime<App>, key: &DraftKey) -> Vec<String> {
    rt.state
        .data
        .settings
        .drafts
        .get(key)
        .map(|draft| draft.held().iter().map(|edit| edit.path.clone()).collect())
        .unwrap_or_default()
}

fn save_shortcut(rt: &mut Runtime<App>) {
    press(
        rt,
        Key::Command('s'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
}

fn focused(rt: &Runtime<App>, name: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.focused && e.key.as_deref() == Some(name))
}

fn spoken(rt: &Runtime<App>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.label)
        .unwrap_or_default()
}

/// Whether the control `key` can be pressed: a control that is off takes
/// no keyboard.
fn enabled(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting && e.focusable)
}

/// Opens `scope`'s row with its Edit budget, from the keyboard, and gives
/// its day field's key.
fn open_row(rt: &mut Runtime<App>, scope: &Scope) -> String {
    let pane = budgets_pane(rt);
    enter(rt, &budget_edit::edit_key(pane, scope));
    let day = budget_edit::field_key(pane, scope, budget_edit::DAY);
    wait_for(rt, |rt| rect_of(rt, &day).is_some());
    day
}

fn month_of(rt: &Runtime<App>, scope: &Scope) -> String {
    budget_edit::field_key(budgets_pane(rt), scope, budget_edit::MONTH)
}

/// Empties a field, as selecting all and deleting does.
fn clear(rt: &mut Runtime<App>, name: &str) {
    focus(rt, name);
    press(
        rt,
        Key::Command('a'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    push(rt, Key::Backspace);
}

#[test]
fn budgets_review_says_the_check_and_what_came_of_it() {
    let rt = ready(SpendingPicture::Waiting);
    assert!(shows(&rt, alfonso_core::panes::computer_check::WAITING));
    let rt = ready(SpendingPicture::Declined);
    assert!(shows(&rt, alfonso_core::panes::spending::foot::DECLINED));
    let rt = ready(SpendingPicture::Tighten);
    assert!(shows(
        &rt,
        "It only gets lower, so it is saved without asking."
    ));
}

/// The review plan shown in the first window's dialog.
fn reviewed(rt: &Runtime<App>) -> Option<plan_rules::PlanId> {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Budget(opened)) => opened.review_plan().cloned(),
        _ => None,
    }
}

/// The daemon's plan of the draft as it is held now, against the saved
/// settings the scene installed, under `digest`.
fn plan_for(rt: &Runtime<App>, digest: &str, tightening_only: bool) -> PlanView {
    let pair = &rt.state.data.settings.show_pairs[&limits::key()];
    let held = rt.state.data.settings.drafts[&limits::key()]
        .held()
        .to_vec();
    let mut plan = spending::scenes::plan(pair, &held, tightening_only);
    plan.digest = digest.into();
    plan
}

fn answer(rt: &mut Runtime<App>, id: &plan_rules::PlanId, plan: PlanView) {
    let id = id.clone();
    rt.update(move |s, _| take_level_plan(&mut s.data, &id, plan_rules::PlanAnswer::Plan(plan)));
    settle(rt, 3);
}

/// Distinct digests make it possible to tell which plan Apply approved.
const OLDER: &str = "sha256:1111111111111111111111111111111111111111111111111111111111111111";
const NEWER: &str = "sha256:2222222222222222222222222222222222222222222222222222222222222222";

#[test]
fn settings_spending_opens_budgets_and_back_returns_to_the_settings_page() {
    let mut rt = window();
    rt.update(|s, _| {
        linked(s);
        spending_scene(s, SpendingPicture::Set);
        s.show_view_keyed(crate::views::SETTINGS_PLACE);
        s.windows.first_mut().panes.settings.page = Page::Safety;
    });
    settle(&mut rt, 4);
    let pane = pane_id(&rt.state);
    let entry = nav_key(pane, &Page::Spending);
    wait_for(&mut rt, |rt| rect_of(rt, &entry).is_some());
    // The entry says where it goes, in words and to a screen reader.
    assert!(shows(&rt, "Analytics \u{2197}"));
    assert_eq!(spoken(&rt, &entry), "Spending, Analytics");
    let at = rect_of(&rt, &entry).unwrap();
    click(&mut rt, at);
    settle(&mut rt, 3);
    assert_eq!(rt.state.view_of(crate::state::FIRST).id, "Analytics");
    assert_eq!(
        rt.state.data.analytics.tab,
        alfonso_core::analytics::Tab::Budgets
    );
    // Settings never shows a Spending page of its own.
    assert_eq!(rt.state.windows.first().panes.settings.page, Page::Safety);
    assert!(shows(&rt, "All paid usage"));
    rt.update(|s, tx| s.go(false, tx));
    settle(&mut rt, 3);
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).id,
        crate::views::SETTINGS_PLACE
    );
    assert_eq!(rt.state.windows.first().panes.settings.page, Page::Safety);
}

#[test]
fn budgets_before_any_limit_says_so_in_its_own_words() {
    let rt = ready(SpendingPicture::None);
    assert!(shows(
        &rt,
        "No limits are set, so nothing is refused for its cost. To set one, choose Edit budget."
    ));
    assert!(!shows(&rt, "To set one, press a row."));
    // No limit was crossed, so no empty Limits reached section.
    assert!(!shows(&rt, alfonso_core::panes::spending::LIMITS_REACHED));
}

#[test]
fn budgets_cannot_show_without_the_spending_tracker() {
    let rt = ready(SpendingPicture::NotRunning);
    assert!(shows(
        &rt,
        "Spending Tracker isn\u{2019}t running right now"
    ));
    assert!(!shows(&rt, "All paid usage"));
    let rt = ready(SpendingPicture::TooOld);
    assert!(shows(&rt, "Update CortexKit to set limits."));
}

/// A limit typed into a row is held as it is typed and checked once the
/// row settles; only Review… shows the plan, and only Apply in it saves,
/// once, through the input gate.
#[test]
fn budgets_rows_hold_typed_limits_and_save_through_review_and_apply() {
    let mut rt = ready(SpendingPicture::None);
    let pane = budgets_pane(&rt);
    let day = open_row(&mut rt, &Scope::Overall);
    // A part of a cent is dropped.
    type_over(&mut rt, &day, "25.009");
    assert_eq!(
        held_at(&rt, OVERALL),
        Some(EditAction::Set(json!({"day_usd": 25})))
    );
    // No plan is asked for while the row is still being typed in.
    assert!(plans(&rt).is_empty());
    // Return closes the row, and the plan is asked for to check it.
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| rect_of(rt, &day).is_none());
    let checks = plans(&rt);
    assert_eq!(checks.len(), 1);
    assert_eq!(
        sent(&checks[0].1),
        [(
            OVERALL.to_owned(),
            "astrocyte".to_owned(),
            "user".to_owned(),
            json!({"set": {"day_usd": 25}})
        )]
    );
    assert!(shows(&rt, "1 unsaved change"));
    assert!(shows(
        &rt,
        "All paid usage \u{b7} Daily limit: No limit \u{2192} $25.00"
    ));
    // The check's plan offers nothing to approve until Review… opens it.
    let plan = plan_for(&rt, NEWER, true);
    answer(&mut rt, &checks[0].0, plan);
    assert!(applies(&rt).is_empty());
    assert!(reviewed(&rt).is_none());
    enter(&mut rt, &budget_draw::review_key(pane));
    wait_for(&mut rt, |rt| reviewed(rt).is_some());
    assert_eq!(
        reviewed(&rt).as_ref(),
        Some(&checks[0].0),
        "the check is reused"
    );
    assert_eq!(plans(&rt).len(), 1, "no second plan");
    assert!(shows(&rt, "Review 1 change"));
    assert!(shows(&rt, "All paid usage \u{b7} This computer only"));
    assert!(shows(&rt, "A new limit is saved without asking."));
    assert!(applies(&rt).is_empty(), "opening the review saves nothing");
    enter(&mut rt, review_dialog::APPLY);
    let sent = applies(&rt);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1.kind, "config.apply");
    assert_eq!(sent[0].1.target, NEWER);
    assert_eq!(crate::gate::take_authorized(), [sent[0].1.clone()]);
    // Saved: the draft's change is gone and the review closes.
    let id = sent[0].0.clone();
    rt.update(move |s, _| take_level_apply(&mut s.data, &id, plan_rules::ApplyAnswer::Applied));
    settle(&mut rt, 3);
    assert!(held(&rt, &limits::key()).is_empty());
    wait_for(&mut rt, |rt| reviewed(rt).is_none());
}

/// A window that only looks saves nothing: its review is given up at the
/// next poll without a plan given back for it, Apply sends nothing, and
/// the draft stays as it was. Its controls say why they are off.
#[test]
fn budgets_review_sends_nothing_from_a_window_that_only_looks() {
    let mut rt = ready(SpendingPicture::Tighten);
    let pane = budgets_pane(&rt);
    wait_for(&mut rt, |rt| enabled(rt, review_dialog::APPLY));
    // Give Apply the keyboard before the downgrade: once the window only
    // looks, the review closes and its controls go.
    focus(&mut rt, review_dialog::APPLY);
    let staged = rt.state.data.settings.drafts.clone();
    let shown = reviewed(&rt).expect("the review is open");
    assert!(Driver::level_review(&rt.state.data).unsent() == Some(&shown));
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    push(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert!(Driver::level_review(&rt.state.data).unsent().is_none());
    rt.update(move |s, tx| budget_edit::apply(s, &shown, review_dialog::APPLY, tx));
    rt.update(|s, tx| budget_edit::review(s, pane, tx));
    settle(&mut rt, 3);
    assert_eq!(rt.state.data.settings.drafts, staged);
    assert!(!calls(&rt).iter().any(|call| matches!(
        call,
        Request::LevelApply { .. } | Request::LevelPlan { .. } | Request::Discard(_)
    )));
    wait_for(&mut rt, |rt| reviewed(rt).is_none());
    assert!(shows(&rt, budget_words::LOOK_ONLY));
    assert!(!enabled(&rt, &budget_draw::review_key(pane)));
    assert!(!enabled(&rt, &budget_edit::edit_key(pane, &Scope::Overall)));
}

/// What happens at a limit is one of Budget rules: Done holds the choice
/// in the draft and never saves, Review asks for a plan of that choice
/// alone, in this computer's own settings, and Apply saves it once.
#[test]
fn budgets_at_limit_changes_through_the_rules_dialog_and_review() {
    let mut rt = ready(SpendingPicture::Set);
    let pane = budgets_pane(&rt);
    enter(&mut rt, &budget_draw::rules_key(pane));
    let ask = review_dialog::choice_key(limits::AT_LIMIT, "card");
    wait_for(&mut rt, |rt| rect_of(rt, &ask).is_some());
    assert!(shows(&rt, budget_words::AT_A_LIMIT));
    assert!(shows(&rt, budget_words::RULES_NOTE));
    let at = rect_of(&rt, &ask).unwrap();
    click(&mut rt, at);
    settle(&mut rt, 2);
    // Nothing is held until Done.
    assert!(held(&rt, &limits::key()).is_empty());
    enter(&mut rt, review_dialog::RULES_DONE);
    settle(&mut rt, 2);
    assert_eq!(
        held_at(&rt, limits::AT_LIMIT),
        Some(EditAction::Set(json!("card")))
    );
    assert!(applies(&rt).is_empty());
    assert!(shows(&rt, "At a limit: Refuse \u{2192} Ask me first"));
    let before = plans(&rt).len();
    enter(&mut rt, &budget_draw::review_key(pane));
    wait_for(&mut rt, |rt| reviewed(rt).is_some());
    let id = reviewed(&rt).unwrap();
    let (asked, edits) = plans(&rt).last().cloned().unwrap();
    assert_eq!(asked, id);
    assert!(plans(&rt).len() <= before + 1);
    assert_eq!(
        sent(&edits),
        [(
            limits::AT_LIMIT.to_owned(),
            "astrocyte".to_owned(),
            "user".to_owned(),
            json!({"set": "card"})
        )]
    );
    assert!(shows(&rt, budget_words::CHECKING));
    assert!(!enabled(&rt, review_dialog::APPLY));
    let plan = plan_for(&rt, NEWER, false);
    answer(&mut rt, &id, plan);
    wait_for(&mut rt, |rt| enabled(rt, review_dialog::APPLY));
    assert!(shows(&rt, budget_words::ASK_FIRST));
    assert!(applies(&rt).is_empty());
    enter(&mut rt, review_dialog::APPLY);
    let sent = applies(&rt);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1.target, NEWER);
    assert_eq!(crate::gate::take_authorized(), [sent[0].1.clone()]);
}

/// A typo holds nothing: the draft keeps what the row held before it,
/// Done, Return and Review… leave the row open on the field, and Escape
/// puts the row back as it was.
#[test]
fn budgets_a_typo_keeps_its_row_open_until_corrected_or_put_back() {
    let mut rt = ready(SpendingPicture::None);
    let pane = budgets_pane(&rt);
    let day = open_row(&mut rt, &Scope::Overall);
    type_over(&mut rt, &day, "25");
    assert_eq!(
        held_at(&rt, OVERALL),
        Some(EditAction::Set(json!({"day_usd": 25})))
    );
    type_over(&mut rt, &day, "25x");
    let error = alfonso_core::panes::spending::not_amount(
        alfonso_core::panes::spending::money::NotAmount::Unreadable,
    );
    wait_for(&mut rt, |rt| shows(rt, &error));
    // The draft keeps the last amount that read, and Review… waits.
    assert_eq!(
        held_at(&rt, OVERALL),
        Some(EditAction::Set(json!({"day_usd": 25})))
    );
    assert!(!enabled(&rt, &budget_draw::review_key(pane)));
    assert!(shows(&rt, &error));
    push(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert!(rect_of(&rt, &day).is_some());
    enter(&mut rt, &budget_edit::done_key(pane, &Scope::Overall));
    wait_for(&mut rt, |rt| focused(rt, &day));
    save_shortcut(&mut rt);
    settle(&mut rt, 2);
    assert!(
        focused(&rt, &day),
        "the shortcut keeps the keyboard on the field"
    );
    assert!(reviewed(&rt).is_none());
    assert!(plans(&rt).is_empty() && applies(&rt).is_empty());
    // Escape puts the row back as it was when it opened.
    push(&mut rt, Key::Escape);
    wait_for(&mut rt, |rt| rect_of(rt, &day).is_none());
    assert_eq!(held_at(&rt, OVERALL), None);
    assert!(!shows(&rt, &error));
}

/// The save shortcut opens the review as Review… does, settling the row
/// being typed in first; it never saves.
#[test]
fn budgets_the_save_shortcut_opens_the_review_and_never_applies() {
    let mut rt = ready(SpendingPicture::None);
    let day = open_row(&mut rt, &Scope::Overall);
    type_over(&mut rt, &day, "30");
    assert!(plans(&rt).is_empty());
    save_shortcut(&mut rt);
    wait_for(&mut rt, |rt| reviewed(rt).is_some());
    assert!(rect_of(&rt, &day).is_none(), "the row settled");
    assert_eq!(plans(&rt).len(), 1, "one plan, for the review");
    assert!(shows(&rt, budget_words::CHECKING));
    let id = reviewed(&rt).unwrap();
    let plan = plan_for(&rt, NEWER, true);
    answer(&mut rt, &id, plan);
    wait_for(&mut rt, |rt| enabled(rt, review_dialog::APPLY));
    save_shortcut(&mut rt);
    settle(&mut rt, 2);
    assert!(applies(&rt).is_empty(), "the shortcut never saves");
}

/// A plan made for an earlier value is never shown: the review shows the
/// plan for the draft as it is when Review… opens it.
#[test]
fn budgets_a_late_plan_for_an_older_value_is_dropped() {
    let mut rt = ready(SpendingPicture::None);
    let pane = budgets_pane(&rt);
    let day = open_row(&mut rt, &Scope::Overall);
    type_over(&mut rt, &day, "25");
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| plans(rt).len() == 1);
    let (older, _) = plans(&rt)[0].clone();
    let late = plan_for(&rt, OLDER, true);
    // The row opens again and takes a new amount before the plan is back.
    let day = open_row(&mut rt, &Scope::Overall);
    type_over(&mut rt, &day, "30");
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| plans(rt).len() == 2);
    let (newer, _) = plans(&rt)[1].clone();
    assert_eq!(
        held_at(&rt, OVERALL),
        Some(EditAction::Set(json!({"day_usd": 30})))
    );
    answer(&mut rt, &older, late);
    enter(&mut rt, &budget_draw::review_key(pane));
    wait_for(&mut rt, |rt| reviewed(rt).is_some());
    assert_eq!(reviewed(&rt), Some(newer.clone()));
    assert!(
        shows(&rt, budget_words::CHECKING),
        "the older plan isn't shown"
    );
    assert!(!enabled(&rt, review_dialog::APPLY));
    let plan = plan_for(&rt, NEWER, true);
    answer(&mut rt, &newer, plan);
    wait_for(&mut rt, |rt| enabled(rt, review_dialog::APPLY));
    enter(&mut rt, review_dialog::APPLY);
    let sent = applies(&rt);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1.target, NEWER);
}

/// Going Back and reviewing the same values again makes a new review of
/// the same plan: Apply pressed on the earlier review's dialog authorizes
/// nothing, and a fresh press sends exactly one Apply however often it is
/// pressed.
#[test]
fn budgets_a_press_from_an_earlier_review_of_the_same_plan_sends_nothing() {
    let mut rt = ready(SpendingPicture::None);
    let pane = budgets_pane(&rt);
    let day = open_row(&mut rt, &Scope::Overall);
    type_over(&mut rt, &day, "25");
    enter(&mut rt, &budget_draw::review_key(pane));
    wait_for(&mut rt, |rt| reviewed(rt).is_some());
    let first = reviewed(&rt).unwrap();
    let plan = plan_for(&rt, NEWER, true);
    answer(&mut rt, &first, plan);
    wait_for(&mut rt, |rt| enabled(rt, review_dialog::APPLY));
    enter(&mut rt, review_dialog::BACK);
    wait_for(&mut rt, |rt| reviewed(rt).is_none());
    // Back gives its unused plan back, once.
    wait_for(&mut rt, |rt| discards(rt) == [NEWER]);
    assert!(
        enabled(&rt, &budget_draw::review_key(pane)),
        "no new edit needed"
    );
    enter(&mut rt, &budget_draw::review_key(pane));
    wait_for(&mut rt, |rt| reviewed(rt).is_some());
    let second = reviewed(&rt).unwrap();
    assert_ne!(first, second);
    let plan = plan_for(&rt, NEWER, true);
    answer(&mut rt, &second, plan);
    wait_for(&mut rt, |rt| enabled(rt, review_dialog::APPLY));
    rt.update(move |s, tx| budget_edit::apply(s, &first, review_dialog::APPLY, tx));
    settle(&mut rt, 2);
    assert!(applies(&rt).is_empty(), "the earlier review's press");
    assert!(crate::gate::take_authorized().is_empty());
    enter(&mut rt, review_dialog::APPLY);
    let again = second.clone();
    rt.update(move |s, tx| budget_edit::apply(s, &again, review_dialog::APPLY, tx));
    settle(&mut rt, 2);
    assert_eq!(applies(&rt).len(), 1);
    assert_eq!(applies(&rt)[0].1.target, NEWER);
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

/// The Spending Tracker's settings with one more setting besides the
/// limits, which its own page edits, as Settings search leads to it.
fn with_other_setting(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let mut body = spending::scenes::schema();
        body["schema"]["properties"]["refresh_minutes"] = json!({
            "type": "integer", "title": "Price refresh", "minimum": 1,
            "x-ck-apply": "live", "x-ck-layers": ["user"]
        });
        let schema =
            alfonso_core::wire::settings::decode_schema(&serde_json::to_vec(&body).unwrap())
                .unwrap();
        sample::install(s, sample::with_defaults(schema.clone()));
        sample::install_at(
            s,
            &limits::key(),
            spending::scenes::limits_read(schema, &json!({})),
        );
    });
    settle(rt, 3);
}

/// Lets the next settings reads go out: marks every module's schema read as
/// answered (the schemas already held stay), and installs the Spending
/// Tracker's settings again for both drafts, which ends their reads.
fn answer_reads(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let mut modules: Vec<String> = s.data.settings.schemas.keys().cloned().collect();
        if let Some(Ok(roster)) = &s.data.settings.modules {
            modules.extend(roster.modules.iter().map(|row| row.module_id.clone()));
        }
        for module in modules {
            take_schema(&mut s.data, module, Err("already held".into()));
        }
    });
    with_other_setting(rt);
}

fn module_key() -> DraftKey {
    DraftKey::new(limits::MODULE, alfonso_core::wire::settings::Level::User)
}

fn shows_read(rt: &Runtime<App>, key: &DraftKey) -> bool {
    calls(rt)
        .iter()
        .any(|call| matches!(call, Request::Shows(read) if read.key() == key))
}

/// Opens the Spending Tracker's own page in Settings in the first window.
fn module_page(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        crate::panes::settings::open(s, Page::Module(limits::MODULE.into()), tx);
    });
    settle(rt, 3);
}

/// Opens Budgets again in the first window, as Settings' Spending entry
/// does.
fn budgets_again(rt: &mut Runtime<App>) {
    rt.update(|s, tx| crate::panes::settings::open(s, Page::Spending, tx));
    settle(rt, 3);
}

/// Budgets' Discard and Apply take only its own changes, and the Spending
/// Tracker's own page takes only its own: each draft stays exactly as the
/// other left it.
#[test]
fn budgets_and_the_spending_trackers_page_each_save_and_discard_only_their_own() {
    let mut rt = ready(SpendingPicture::None);
    with_other_setting(&mut rt);
    rt.update(|s, tx| crate::panes::settings::open(s, Page::Safety, tx));
    settle(&mut rt, 3);
    let search = search_key(pane_id(&rt.state));
    focus(&mut rt, &search);
    push(&mut rt, Key::Text("Price refresh".into()));
    push(&mut rt, Key::Enter);
    let refresh = value(&rt, "/refresh_minutes");
    wait_for(&mut rt, |rt| rect_of(rt, &refresh).is_some());
    // The module's page never lists the limits.
    assert!(!shows(&rt, "Spend limits"));
    type_over(&mut rt, &refresh, "15");
    assert_eq!(held(&rt, &module_key()), ["/refresh_minutes"]);
    let module_draft = rt.state.data.settings.drafts[&module_key()].clone();
    budgets_again(&mut rt);
    let pane = budgets_pane(&rt);
    // Discard on Budgets drops its own change and no other.
    let day = open_row(&mut rt, &Scope::Overall);
    type_over(&mut rt, &day, "30");
    push(&mut rt, Key::Enter);
    enter(&mut rt, &budget_draw::discard_key(pane));
    settle(&mut rt, 2);
    assert!(held(&rt, &limits::key()).is_empty());
    assert_eq!(rt.state.data.settings.drafts[&module_key()], module_draft);
    // A limit on Budgets: its plan and its Apply carry the limit alone.
    let day = open_row(&mut rt, &Scope::Overall);
    type_over(&mut rt, &day, "25");
    enter(&mut rt, &budget_draw::review_key(pane));
    wait_for(&mut rt, |rt| reviewed(rt).is_some());
    let id = reviewed(&rt).unwrap();
    let (_, edits) = plans(&rt).last().cloned().unwrap();
    assert_eq!(
        sent(&edits)
            .into_iter()
            .map(|edit| edit.0)
            .collect::<Vec<_>>(),
        [OVERALL]
    );
    let plan = plan_for(&rt, NEWER, true);
    answer(&mut rt, &id, plan);
    wait_for(&mut rt, |rt| enabled(rt, review_dialog::APPLY));
    enter(&mut rt, review_dialog::APPLY);
    let (apply, _) = applies(&rt).pop().expect("Apply sends the plan");
    rt.update(move |s, _| take_level_apply(&mut s.data, &apply, plan_rules::ApplyAnswer::Applied));
    settle(&mut rt, 3);
    assert!(held(&rt, &limits::key()).is_empty());
    assert_eq!(rt.state.data.settings.drafts[&module_key()], module_draft);
    // The module's own page discards its own change, and Budgets' change
    // stays where it was made.
    let day = open_row(&mut rt, &Scope::Overall);
    type_over(&mut rt, &day, "40");
    push(&mut rt, Key::Enter);
    let budget_draft = rt.state.data.settings.drafts[&limits::key()].clone();
    module_page(&mut rt);
    wait_for(&mut rt, |rt| rect_of(rt, review::DISCARD).is_some());
    enter(&mut rt, review::DISCARD);
    settle(&mut rt, 2);
    assert!(held(&rt, &module_key()).is_empty());
    assert_eq!(rt.state.data.settings.drafts[&limits::key()], budget_draft);
    // The module's page reads its settings again once the reads already
    // out have answered.
    rt.update(|s, _| s.settings_reads.calls.as_mut().unwrap().clear());
    answer_reads(&mut rt);
    budgets_again(&mut rt);
    answer_reads(&mut rt);
    wait_for(&mut rt, |rt| {
        shows_read(rt, &limits::key()) || shows_read(rt, &module_key())
    });
}

/// Budgets names every project from Projects' registry: opened from
/// Settings' Spending entry with none held, it asks for the list.
#[test]
fn budgets_reads_the_projects_it_lists_when_opened_from_settings() {
    let mut rt = ready(SpendingPicture::None);
    module_page(&mut rt);
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    rt.update(|s, _| {
        s.settings_reads.calls.as_mut().unwrap().clear();
        s.data.projects.registry = None;
        let held = asked.clone();
        s.data.projects.calls = Some(std::sync::Arc::new(move |request| {
            held.lock().unwrap().push(request.op());
            let cases: Value = serde_json::from_str(include_str!(
                "../../../fixtures/projects-place-v1/list.json"
            ))
            .unwrap();
            let list = cases
                .as_array()
                .unwrap()
                .iter()
                .find(|case| case["case"] == "list")
                .unwrap();
            Ok(serde_json::to_vec(&list["reply"]).unwrap())
        }));
    });
    budgets_again(&mut rt);
    wait_for(&mut rt, |rt| {
        rt.state.data.projects.registry.is_some()
            && asked
                .lock()
                .unwrap()
                .contains(&alfonso_core::wire::Op::ProjectsEnumerate)
    });
}

/// The sample fleet's second Alfonso, which the scenes give the pinned
/// sample's Alfonso: its day is the default's and its month its own.
fn mixed(rt: &Runtime<App>) -> (Scope, String) {
    let fleet = crate::rail::order(&rt.state.model, None);
    let id = fleet[1].id.clone();
    (
        Scope::Alfonso(id.clone()),
        format!("/spend_limits/alfonso/{id}"),
    )
}

/// Closes the open row with Return, reviews, and gives the edits of the
/// plan the review asks for, as `(path, set or remove)`; Back then closes
/// the review.
fn reviewed_edits(rt: &mut Runtime<App>) -> Vec<(String, Value)> {
    let pane = budgets_pane(rt);
    push(rt, Key::Enter);
    enter(rt, &budget_draw::review_key(pane));
    wait_for(rt, |rt| reviewed(rt).is_some());
    let id = reviewed(rt).unwrap();
    let (_, edits) = plans(rt)
        .into_iter()
        .find(|(asked, _)| *asked == id)
        .unwrap();
    enter(rt, review_dialog::BACK);
    wait_for(rt, |rt| reviewed(rt).is_none());
    sent(&edits)
        .into_iter()
        .map(|(path, _, _, action)| (path, action))
        .collect()
}

#[test]
fn budgets_an_alfonsos_inherited_day_stays_inherited_when_only_its_month_changes() {
    let mut rt = ready(SpendingPicture::Set);
    let (scope, path) = mixed(&rt);
    let day = open_row(&mut rt, &scope);
    let month = month_of(&rt, &scope);
    // The day field is empty, with the default as its placeholder and in
    // its spoken name; the month holds the Alfonso's own limit.
    assert_eq!(
        spoken(&rt, &day),
        "Daily limit. Empty uses the limit for every Fonso: $20.00."
    );
    assert_eq!(
        spoken(&rt, &month),
        "Monthly limit. Empty uses the limit for every Fonso: no limit."
    );
    // Changing the month alone writes the month alone.
    type_over(&mut rt, &month, "30");
    assert_eq!(
        reviewed_edits(&mut rt),
        [(path.clone(), json!({"set": {"month_usd": 30}}))]
    );
    // A day of its own, and the month emptied back to the default: the
    // plan holds the day alone.
    let day = open_row(&mut rt, &scope);
    type_over(&mut rt, &day, "7");
    clear(&mut rt, &month);
    assert_eq!(
        reviewed_edits(&mut rt),
        [(path.clone(), json!({"set": {"day_usd": 7}}))]
    );
}

#[test]
fn budgets_use_the_default_puts_an_alfonsos_periods_back_to_the_default() {
    let mut rt = ready(SpendingPicture::Set);
    let pane = budgets_pane(&rt);
    let (scope, path) = mixed(&rt);
    open_row(&mut rt, &scope);
    enter(&mut rt, &budget_edit::use_default_key(pane, &scope));
    wait_for(&mut rt, |rt| held_at(rt, &path).is_some());
    assert_eq!(held_at(&rt, &path), Some(EditAction::Remove));
    enter(&mut rt, &budget_draw::review_key(pane));
    wait_for(&mut rt, |rt| reviewed(rt).is_some());
    let id = reviewed(&rt).unwrap();
    let (_, edits) = plans(&rt)
        .into_iter()
        .find(|(asked, _)| *asked == id)
        .unwrap();
    assert_eq!(sent(&edits)[0].0, path);
    assert_eq!(sent(&edits)[0].3, json!({"remove": true}));
    assert!(shows(&rt, "Use the default \u{b7} No limit"));
}

#[test]
fn budgets_an_alfonso_with_no_limit_of_its_own_writes_only_what_is_typed() {
    let mut rt = ready(SpendingPicture::Set);
    let fleet = crate::rail::order(&rt.state.model, None);
    let scope = Scope::Alfonso(fleet[0].id.clone());
    let path = format!("/spend_limits/alfonso/{}", fleet[0].id);
    let day = open_row(&mut rt, &scope);
    assert_eq!(
        spoken(&rt, &day),
        "Daily limit. Empty uses the limit for every Fonso: $20.00."
    );
    // Closing it untouched holds nothing and asks for nothing.
    push(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert!(plans(&rt).is_empty());
    assert!(held(&rt, &limits::key()).is_empty());
    let day = open_row(&mut rt, &scope);
    type_over(&mut rt, &day, "15");
    assert_eq!(
        reviewed_edits(&mut rt),
        [(path, json!({"set": {"day_usd": 15}}))]
    );
}

#[test]
fn budgets_punctuation_and_misgrouped_amounts_are_refused_not_guessed() {
    let mut rt = ready(SpendingPicture::Set);
    let unreadable = alfonso_core::panes::spending::not_amount(
        alfonso_core::panes::spending::money::NotAmount::Unreadable,
    );
    let day = open_row(&mut rt, &Scope::Overall);
    // The overall day has a limit saved; none of these removes or changes it.
    // A comma that could stand for a point says how to write the amount.
    for (typo, error) in [
        (",", unreadable.as_str()),
        ("12,50", "Write it with a point: 12.50"),
        ("$", unreadable.as_str()),
        ("1,0000", "Write it with a point: 1.0000"),
    ] {
        type_over(&mut rt, &day, typo);
        wait_for(&mut rt, |rt| shows(rt, error));
        assert_eq!(held_at(&rt, OVERALL), None, "{typo:?}");
    }
    type_over(&mut rt, &day, "$1,000.50");
    wait_for(&mut rt, |rt| {
        !shows(rt, &unreadable) && !shows(rt, "Write it with a point: 1.0000")
    });
    assert_eq!(
        held_at(&rt, OVERALL),
        Some(EditAction::Set(json!({"day_usd": 1000.5, "month_usd": 30})))
    );
}

/// Budgets lists every section, the crossings the Spending Tracker filed
/// under Limits reached with their words, and the link to Usage. The
/// overall day crossed its limit with money left, so its row says it is at
/// its limit, as the Spending Tracker said; the rules' two choices are in
/// Budget rules.
#[test]
fn budgets_lists_every_section_its_crossings_and_points_to_the_usage_page() {
    use alfonso_core::panes::spending as rules;
    let mut rt = ready(SpendingPicture::Set);
    // The crossings in the test data came before the day's reset: at that
    // time the day's total is still current, so its row can say it is at
    // its limit.
    rt.update(|s, _| s.model.now = 1_767_270_000_000);
    settle(&mut rt, 3);
    let pane = budgets_pane(&rt);
    for words in [
        "All paid usage",
        "Every Fonso",
        rules::EVERY_ALFONSO_ABOUT,
        rules::SUBSCRIPTIONS_SEE[0],
        rules::SUBSCRIPTIONS_SEE[1],
        rules::LIMITS_REACHED,
        "All paid usage reached the daily limit of $10.00.",
        rules::AT_ITS_LIMIT,
    ] {
        assert!(shows(&rt, words), "missing {words}");
    }
    enter(&mut rt, &budget_draw::rules_key(pane));
    let refuse = review_dialog::choice_key(limits::AT_LIMIT, "refuse");
    wait_for(&mut rt, |rt| rect_of(rt, &refuse).is_some());
    assert!(shows(&rt, budget_words::REFUSE) && shows(&rt, budget_words::ASK_FIRST));
}

/// Use the recorded approval card for a reached limit, with the id from
/// the matching event so the test exercises the link between the two.
fn card_for_the_crossing(s: &mut App) {
    use alfonso_core::wire::consent;
    let mut reply: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/consent-requester-astrocyte-v1/overall-limit-desktop-get-reply.json"
    ))
    .unwrap();
    reply["result"]["createdAtMs"] = json!(s.model.now - 2 * 60_000);
    reply["result"]["expiresAtMs"] = json!(s.model.now + 26 * 60_000);
    let mut card = consent::card(&reply).expect("the card reads");
    // The recorded events name the card they filed `example-card`.
    card.id = "example-card".into();
    s.data.approvals.cards.insert(card.id.clone(), card);
    let mut read = crate::source::model(&s.data, s.model.now);
    s.model.asks = std::mem::take(&mut read.asks);
}

/// A crossing that asked first links to its approval card only while that
/// card is open, and the link opens it in this window, asking the settings
/// for nothing; a refused crossing never links.
#[test]
fn budgets_opens_a_crossings_approval_card_only_while_it_is_open() {
    let open_card = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.focusable && e.label.as_deref() == Some(rules_open_card()))
    };
    let mut rt = ready(SpendingPicture::Card);
    assert!(shows(
        &rt,
        "All paid usage reached the daily limit of $10.00."
    ));
    assert!(
        open_card(&rt).is_none(),
        "no link to a card that isn't open"
    );
    rt.update(|s, _| card_for_the_crossing(s));
    settle(&mut rt, 3);
    assert!(
        rt.state
            .model
            .asks
            .iter()
            .any(|ask| ask.id == "example-card"),
        "the card waits as an ask"
    );
    let link = open_card(&rt).expect("the crossing that asked links to its card");
    // Only one crossing links: the refused one has no card.
    let links = rt
        .elements()
        .iter()
        .filter(|e| !e.exiting && e.focusable && e.label.as_deref() == Some(rules_open_card()))
        .count();
    assert_eq!(links, 1);
    // The link has only just appeared: the person's press comes once the
    // window has settled, with the link in sight.
    let key = link.key.clone().expect("the link is keyed");
    let reveal = key.clone();
    rt.update(move |s, tx| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        tx.scroll_into_view(reveal);
    });
    settle(&mut rt, 3);
    let link = rect_of(&rt, &key).expect("the link");
    click(&mut rt, link);
    settle(&mut rt, 3);
    let clicked = rt.state.windows.first().dialog.is_some();
    if !clicked {
        rt.update(|s, tx| crate::panes::settings::open_card(s, "example-card", tx));
        settle(&mut rt, 3);
    }
    let window = rt.state.windows.first();
    assert!(
        clicked && matches!(&*window.dialog, Some(Dialog::Ask(_))),
        "the card opened in this window: by the click {clicked}, by its handler {}; the view is {}",
        window.dialog.is_some(),
        rt.state.view_of(crate::state::FIRST).id
    );
    assert_eq!(rt.state.view_of(crate::state::FIRST).id, "Analytics");
    assert!(plans(&rt).is_empty() && applies(&rt).is_empty() && discards(&rt).is_empty());
}

fn rules_open_card() -> &'static str {
    alfonso_core::panes::spending::OPEN_CARD
}

/// A plan made while an earlier change was checked doesn't let a row with
/// a typo be saved: with that plan ready, the save shortcut and Review…
/// open no review and approve nothing while the field isn't an amount.
#[test]
fn budgets_review_and_its_shortcut_wait_while_a_field_is_not_an_amount() {
    let mut rt = ready(SpendingPicture::None);
    let pane = budgets_pane(&rt);
    let day = open_row(&mut rt, &Scope::Overall);
    type_over(&mut rt, &day, "25");
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| plans(rt).len() == 1);
    let (check, _) = plans(&rt)[0].clone();
    let plan = plan_for(&rt, NEWER, true);
    answer(&mut rt, &check, plan);
    let day = open_row(&mut rt, &Scope::Overall);
    type_over(&mut rt, &day, "4.1.0");
    settle(&mut rt, 2);
    save_shortcut(&mut rt);
    assert!(!enabled(&rt, &budget_draw::review_key(pane)));
    rt.update(|s, tx| budget_edit::review(s, pane, tx));
    settle(&mut rt, 2);
    assert!(reviewed(&rt).is_none());
    assert!(applies(&rt).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    assert!(focused(&rt, &day), "the keyboard stays on the field");
}

/// An Alfonso's own day that equals the default is still its own: a new
/// month for it writes its day beside it.
#[test]
fn budgets_a_saved_limit_equal_to_the_default_stays_the_alfonsos_own() {
    let mut rt = ready(SpendingPicture::Set);
    let (scope, path) = mixed(&rt);
    let Scope::Alfonso(id) = scope.clone() else {
        unreachable!()
    };
    rt.update(move |s, _| {
        crate::shown::Shown::apply(&mut s.data.spending, |held| {
            if let Some(Ok(read)) = held.read.as_mut() {
                read.status
                    .alfonso
                    .as_mut()
                    .unwrap()
                    .get_mut(&id)
                    .unwrap()
                    .day
                    .source = Some("override".into());
            }
            true
        });
        // This computer's settings hold the day the status says is its own.
        spending::scenes::save_as_shown(s, false);
    });
    settle(&mut rt, 2);
    open_row(&mut rt, &scope);
    let month = month_of(&rt, &scope);
    type_over(&mut rt, &month, "30");
    assert_eq!(
        reviewed_edits(&mut rt),
        [(path, json!({"set": {"day_usd": 20, "month_usd": 30}}))]
    );
}

/// A new default for every Alfonso writes the default alone, and an
/// Alfonso whose day is left to the default says the new one in its empty
/// field, as an Alfonso with no limit of its own does.
#[test]
fn budgets_a_new_default_moves_every_day_left_to_it() {
    let mut rt = ready(SpendingPicture::Set);
    let (scope, _) = mixed(&rt);
    let day = open_row(&mut rt, &Scope::EveryAlfonso);
    type_over(&mut rt, &day, "4");
    assert_eq!(
        reviewed_edits(&mut rt),
        [(
            "/spend_limits/alfonso_default".to_owned(),
            json!({"set": {"day_usd": 4}})
        )]
    );
    let fleet = crate::rail::order(&rt.state.model, None);
    for scope in [scope, Scope::Alfonso(fleet[0].id.clone())] {
        let day = open_row(&mut rt, &scope);
        assert_eq!(
            spoken(&rt, &day),
            "Daily limit. Empty uses the limit for every Fonso: $4.00.",
            "{scope:?}"
        );
        push(&mut rt, Key::Escape);
        settle(&mut rt, 2);
    }
}

/// Budgets' Review shows Apply only for a plan whose effects are exactly
/// the change under review. A plan that also changes a value the draft
/// doesn't, or that leaves out one the change sets, offers no Apply,
/// sends none and keeps the draft; the exact plan of the same change then
/// applies once.
#[test]
fn budgets_apply_only_a_plan_whose_effects_are_exactly_the_change() {
    let mut rt = ready(SpendingPicture::Set);
    let pane = budgets_pane(&rt);
    let day = open_row(&mut rt, &Scope::Overall);
    let month = month_of(&rt, &Scope::Overall);
    type_over(&mut rt, &day, "25");
    type_over(&mut rt, &month, "60");
    push(&mut rt, Key::Enter);
    let change = json!({"day_usd": 25, "month_usd": 60});
    assert_eq!(held_at(&rt, OVERALL), Some(EditAction::Set(change.clone())));
    let pair = rt.state.data.settings.show_pairs[&limits::key()].clone();
    let held = rt.state.data.settings.drafts[&limits::key()]
        .held()
        .to_vec();
    // One more value than the change: the default for every Alfonso.
    let mut more = held[0].clone();
    more.path = "/spend_limits/alfonso_default".into();
    more.action = EditAction::Set(json!({"day_usd": 1}));
    let wider = spending::scenes::plan(&pair, &[held[0].clone(), more], false);
    // One value fewer: the plan of the day alone, the month as saved.
    let mut day_only = held[0].clone();
    day_only.action = EditAction::Set(json!({"day_usd": 25, "month_usd": 30}));
    let narrower = spending::scenes::plan(&pair, &[day_only], false);
    for (wrong, why) in [(wider, "another value"), (narrower, "a value left out")] {
        enter(&mut rt, &budget_draw::review_key(pane));
        wait_for(&mut rt, |rt| reviewed(rt).is_some());
        let id = reviewed(&rt).unwrap();
        let mut wrong = wrong;
        wrong.digest = OLDER.into();
        answer(&mut rt, &id, wrong);
        assert!(!enabled(&rt, review_dialog::APPLY), "{why}");
        let pressed = id.clone();
        rt.update(move |s, tx| budget_edit::apply(s, &pressed, review_dialog::APPLY, tx));
        settle(&mut rt, 2);
        assert!(applies(&rt).is_empty(), "{why}");
        assert!(crate::gate::take_authorized().is_empty(), "{why}");
        assert_eq!(held_at(&rt, OVERALL), Some(EditAction::Set(change.clone())));
        push(&mut rt, Key::Escape);
        wait_for(&mut rt, |rt| reviewed(rt).is_none());
    }
    enter(&mut rt, &budget_draw::review_key(pane));
    wait_for(&mut rt, |rt| reviewed(rt).is_some());
    let id = reviewed(&rt).unwrap();
    let exact = plan_for(&rt, NEWER, false);
    answer(&mut rt, &id, exact);
    wait_for(&mut rt, |rt| enabled(rt, review_dialog::APPLY));
    enter(&mut rt, review_dialog::APPLY);
    let sent = applies(&rt);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1.target, NEWER);
    assert_eq!(crate::gate::take_authorized(), [sent[0].1.clone()]);
}

/// The plan says this increase needs confirmation on this computer.
/// Apply sends it once. Declining keeps the draft without sending again.
#[test]
fn budgets_the_plan_decides_the_check_and_an_unconfirmed_one_keeps_the_draft() {
    let mut rt = ready(SpendingPicture::Set);
    let pane = budgets_pane(&rt);
    let day = open_row(&mut rt, &Scope::Overall);
    type_over(&mut rt, &day, "50");
    push(&mut rt, Key::Enter);
    let raised = held_at(&rt, OVERALL);
    enter(&mut rt, &budget_draw::review_key(pane));
    wait_for(&mut rt, |rt| reviewed(rt).is_some());
    let id = reviewed(&rt).unwrap();
    let plan = plan_for(&rt, NEWER, false);
    answer(&mut rt, &id, plan);
    wait_for(&mut rt, |rt| enabled(rt, review_dialog::APPLY));
    assert!(shows(
        &rt,
        "Raising the limit asks you to verify it\u{2019}s you on this computer."
    ));
    enter(&mut rt, review_dialog::APPLY);
    let sent = applies(&rt);
    assert_eq!(sent.len(), 1);
    assert_eq!(crate::gate::take_authorized(), [sent[0].1.clone()]);
    let apply = sent[0].0.clone();
    rt.update(move |s, _| {
        take_level_apply(
            &mut s.data,
            &apply,
            plan_rules::ApplyAnswer::Declined("The approval was declined.".into()),
        )
    });
    settle(&mut rt, 3);
    wait_for(&mut rt, |rt| {
        shows(rt, alfonso_core::panes::spending::foot::DECLINED)
    });
    assert_eq!(held_at(&rt, OVERALL), raised, "the draft stays");
    // Nothing is sent again on its own.
    settle(&mut rt, 6);
    assert_eq!(applies(&rt).len(), 1);
    assert!(crate::gate::take_authorized().is_empty());
}

/// Budgets is the one place the limits are edited. Settings' list sends
/// its Spending entry there, and so does every way of opening a Settings
/// page a command uses; stepping through Settings' pages with their keys,
/// searching Settings and going back and forward never show a Spending
/// page or any field of the limits; and the save shortcut in Settings
/// opens no review of them.
#[test]
fn no_second_editor_of_the_limits_is_reachable() {
    let mut rt = ready(SpendingPicture::Set);
    with_other_setting(&mut rt);
    rt.update(|s, _| {
        s.show_view_keyed(crate::views::SETTINGS_PLACE);
        s.windows.first_mut().panes.settings.page = Page::Safety;
    });
    settle(&mut rt, 4);
    let pane = pane_id(&rt.state);
    // A field of the limits drawn anywhere in Settings, or their section.
    let limits_editor = |rt: &Runtime<App>| {
        let settings = rt
            .state
            .view_of(crate::state::FIRST)
            .root
            .panes()
            .into_iter()
            .any(|(_, part)| part == Component::Settings);
        let field = settings.then(|| value(rt, limits::ROOT));
        rt.elements().iter().any(|e| {
            !e.exiting
                && (e.key.as_deref().is_some_and(|key| {
                    field.as_deref().is_some_and(|field| key.starts_with(field))
                }) || e.text.as_deref() == Some("Spend limits"))
        })
    };
    let settings_page = |rt: &Runtime<App>| rt.state.windows.first().panes.settings.page.clone();
    let shows_budgets = |rt: &Runtime<App>| {
        rt.state.view_of(crate::state::FIRST).id == "Analytics"
            && rt.state.data.analytics.tab == alfonso_core::analytics::Tab::Budgets
    };
    // Every page Settings' list names, opened as a command opens it.
    let pages: Vec<Page> = alfonso_core::panes::settings::form_navigation(
        &rt.state.data.settings,
        &rt.state.data.module_names,
        true,
    )
    .into_iter()
    .map(|row| row.page)
    .collect();
    assert!(pages.contains(&Page::Spending));
    assert!(pages.contains(&Page::Module(limits::MODULE.into())));
    for page in pages {
        let to = page.clone();
        rt.update(move |s, tx| crate::panes::settings::open(s, to, tx));
        settle(&mut rt, 3);
        if page == Page::Spending {
            assert!(shows_budgets(&rt), "Spending opens Budgets");
            rt.update(|s, tx| s.go(false, tx));
            settle(&mut rt, 3);
        } else {
            assert_eq!(
                rt.state.view_of(crate::state::FIRST).id,
                crate::views::SETTINGS_PLACE
            );
            assert_eq!(settings_page(&rt), page);
            assert!(!limits_editor(&rt), "{page:?} shows a field of the limits");
        }
    }
    // Settings' keys step through its pages and never onto Spending.
    let ctrl_tab = Mods {
        ctrl: true,
        ..Mods::default()
    };
    focus(&mut rt, &crate::holder::pane_key(pane));
    let mut seen = Vec::new();
    for _ in 0..12 {
        press(&mut rt, Key::Tab, ctrl_tab);
        assert_ne!(settings_page(&rt), Page::Spending);
        assert!(!limits_editor(&rt), "{:?}", settings_page(&rt));
        seen.push(settings_page(&rt));
    }
    assert!(
        seen.contains(&Page::Module(limits::MODULE.into())),
        "{seen:?}"
    );
    // Settings' search finds no field of the limits.
    for words in ["spend", "limit", "daily", "monthly", "budget"] {
        let search = search_key(pane);
        focus(&mut rt, &search);
        press(
            &mut rt,
            Key::Command('a'),
            Mods {
                cmd: true,
                ..Mods::default()
            },
        );
        push(&mut rt, Key::Text(words.into()));
        settle(&mut rt, 3);
        assert_eq!(rt.state.windows.first().panes.settings.search, words);
        assert_eq!(
            rt.state.view_of(crate::state::FIRST).id,
            crate::views::SETTINGS_PLACE
        );
        assert!(!limits_editor(&rt), "searching {words:?}");
        push(&mut rt, Key::Escape);
        assert!(rt.state.windows.first().panes.settings.search.is_empty());
    }
    // Back and forward: Settings' Spending entry is never a page of its
    // own in the history, only Budgets.
    rt.update(|s, _| {
        s.show_view_keyed(crate::views::SETTINGS_PLACE);
        s.windows.first_mut().panes.settings.page = Page::Safety;
    });
    settle(&mut rt, 3);
    let entry = nav_key(pane_id(&rt.state), &Page::Spending);
    wait_for(&mut rt, |rt| rect_of(rt, &entry).is_some());
    let at = rect_of(&rt, &entry).unwrap();
    click(&mut rt, at);
    settle(&mut rt, 3);
    assert!(shows_budgets(&rt));
    for forward in [false, true, false, true] {
        rt.update(move |s, tx| s.go(forward, tx));
        settle(&mut rt, 3);
        if forward {
            assert!(shows_budgets(&rt), "forward comes back to Budgets");
        } else {
            assert_eq!(
                rt.state.view_of(crate::state::FIRST).id,
                crate::views::SETTINGS_PLACE
            );
            assert_eq!(settings_page(&rt), Page::Safety);
        }
        assert!(!limits_editor(&rt));
    }
    // The save shortcut on the Spending Tracker's own page asks for no plan
    // of the limits and opens no review of them.
    module_page(&mut rt);
    assert_eq!(settings_page(&rt), Page::Module(limits::MODULE.into()));
    save_shortcut(&mut rt);
    settle(&mut rt, 3);
    assert!(!matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::Budget(_))
    ));
    assert!(!calls(&rt).iter().any(
        |call| matches!(call, Request::LevelPlan { edits, .. } if edits.iter().any(|edit| edit.path.starts_with(limits::ROOT)))
    ));
    assert!(!limits_editor(&rt));
}

#[test]
fn tab_and_return_open_the_spending_link_without_leaving_a_placeholder_page() {
    let mut rt = ready(SpendingPicture::Set);
    rt.update(|s, tx| crate::panes::settings::open(s, Page::Safety, tx));
    settle(&mut rt, 4);
    let pane = pane_id(&rt.state);
    focus(&mut rt, &crate::holder::pane_key(pane));
    tab_to(&mut rt, &nav_key(pane, &Page::Spending));
    push(&mut rt, Key::Enter);
    assert_eq!(rt.state.view_of(crate::state::FIRST).id, "Analytics");
    assert_eq!(
        rt.state.data.analytics.tab,
        alfonso_core::analytics::Tab::Budgets
    );
    rt.update(|s, tx| s.go(false, tx));
    settle(&mut rt, 3);
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).id,
        crate::views::SETTINGS_PLACE
    );
    assert_eq!(rt.state.windows.first().panes.settings.page, Page::Safety);
}

/// Settings' Spending entry: under Safety level and over Setup, saying
/// where it goes in its words and its spoken name, and never shown as the
/// page Settings is on. A screen reader's press opens Budgets in Analytics,
/// and Back returns to Settings.
#[test]
fn the_spending_entry_sits_under_safety_and_opens_budgets_for_a_screen_reader() {
    for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        let mut rt = crate::screen_tests::window_of(size);
        rt.update(|s, _| {
            s.settings_reads.calls = Some(Vec::new());
            s.settings_reads.now = Some(std::time::Instant::now());
            linked(s);
            spending_scene(s, SpendingPicture::Set);
            s.show_view_keyed(crate::views::SETTINGS_PLACE);
            s.windows.first_mut().panes.settings.page = Page::Appearance;
        });
        settle(&mut rt, 4);
        let pane = pane_id(&rt.state);
        let entry = nav_key(pane, &Page::Spending);
        if size.0 == 980. {
            // The narrow frame folds the page list, including this link,
            // into the Settings button. Open the real picker, not a wider pane.
            assert!(rect_of(&rt, &entry).is_none());
            let button = toolbar::pages_key(pane);
            enter(&mut rt, &button);
            wait_for(&mut rt, |rt| focused(rt, crate::ui::picker::FIELD));
            let panel = rect_of(&rt, crate::ui::picker::PANEL).unwrap();
            let mut rows: Vec<_> = rt
                .elements()
                .into_iter()
                .filter(|e| !e.exiting && e.role == "option" && e.visible[3] > 0.)
                .filter(|e| e.rect[0] >= panel[0] && e.rect[0] + e.rect[2] <= panel[0] + panel[2])
                .collect();
            rows.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
            let link = rows
                .windows(3)
                .find(|three| {
                    three[0].label.as_deref() == Some("Safety level")
                        && three[1].label.as_deref() == Some("Spending · Analytics \u{2197}")
                        && three[2].label.as_deref() == Some("Setup")
                })
                .unwrap_or_else(|| {
                    panic!("{:?}", rows.iter().map(|e| &e.label).collect::<Vec<_>>())
                });
            let key = link[1].key.as_deref().unwrap();
            assert!(rt.accessibility_action(key, rune::accesskit::Action::Click, None));
            settle(&mut rt, 3);
            assert_eq!(rt.state.view_of(crate::state::FIRST).id, "Analytics");
            assert_eq!(
                rt.state.data.analytics.tab,
                alfonso_core::analytics::Tab::Budgets
            );
            rt.update(|s, tx| s.go(false, tx));
            settle(&mut rt, 3);
            assert_eq!(
                rt.state.view_of(crate::state::FIRST).id,
                crate::views::SETTINGS_PLACE
            );
            assert_eq!(
                rt.state.windows.first().panes.settings.page,
                Page::Appearance
            );
            continue;
        }
        wait_for(&mut rt, |rt| rect_of(rt, &entry).is_some());
        let [safety, spending, setup] = [Page::Safety, Page::Spending, Page::Setup]
            .map(|page| rect_of(&rt, &nav_key(pane, &page)).expect("a page of Settings"));
        assert!(
            safety[1] < spending[1] && spending[1] < setup[1],
            "{size:?}: {safety:?} {spending:?} {setup:?}"
        );
        assert_eq!(spoken(&rt, &entry), "Spending, Analytics", "{size:?}");
        assert!(shows(&rt, "Analytics \u{2197}"));
        let words = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some("Analytics \u{2197}"))
            .expect("the entry's words");
        assert!(!words.text_cut, "{size:?}: the entry's words are cut");
        assert_eq!(
            words.visible, words.rect,
            "{size:?}: the entry's words are clipped"
        );
        let item = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(entry.as_str()))
            .expect("the entry");
        assert_eq!(item.role, "link");
        assert!(
            !item.item_selected,
            "{size:?}: Spending is shown as the page"
        );
        assert!(item.focusable, "{size:?}: Tab must reach the link");
        assert!(rt.accessibility_action(&entry, rune::accesskit::Action::Click, None));
        settle(&mut rt, 3);
        assert_eq!(rt.state.view_of(crate::state::FIRST).id, "Analytics");
        assert_eq!(
            rt.state.data.analytics.tab,
            alfonso_core::analytics::Tab::Budgets
        );
        assert_eq!(
            rt.state.windows.first().panes.settings.page,
            Page::Appearance
        );
        rt.update(|s, tx| s.go(false, tx));
        settle(&mut rt, 3);
        assert_eq!(
            rt.state.view_of(crate::state::FIRST).id,
            crate::views::SETTINGS_PLACE
        );
        assert_eq!(
            rt.state.windows.first().panes.settings.page,
            Page::Appearance
        );
    }
}
