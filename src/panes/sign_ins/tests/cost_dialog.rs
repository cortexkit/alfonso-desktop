//! Window tests of the cost dialog on a saved API key: opening it from the
//! open row, what it shows, the person's edits by pointer, keyboard and
//! screen reader, and one dialog per key across windows. Every request is
//! recorded, none goes anywhere, and only Save's own press may send.

use alfonso_core::one_holder::Activation;
use alfonso_core::sign_ins::cost::{AllowanceInput, Choice, face};
use alfonso_core::views::Component;
use alfonso_core::wire::{self, Op, Request};
use rune::accesskit::Action;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::super::{actions, cost_dialog, cost_edit, row_key};
use super::cost_transport::{KEY, bytes, expand_row, listed_key, transport, windows};
use crate::dialog::Dialog;
use crate::dialog::one_holder::{answer_raises, take_raised};
use crate::screen_tests::{click, rect_of, settle, window_draws::in_window};
use crate::shown::Shown;
use crate::state::App;

/// The saved key, listed and opened in the first window, drawn: its row
/// offers Change cost…. Returns the second window's key.
pub(super) fn listed() -> (Runtime<App>, String) {
    let (mut rt, b) = windows();
    rt.update(|s, tx| {
        expand_row(s, tx, listed_key());
    });
    settle(&mut rt, 3);
    (rt, b)
}

/// The Change cost… button of the first window's open listing.
pub(super) fn change_cost(rt: &Runtime<App>) -> String {
    let s = &rt.state;
    let window = s.windows.first_id();
    let (pane, _) = s
        .shown_panes(window)
        .into_iter()
        .find(|(_, component)| *component == Component::SignIns)
        .expect("the first window shows Sign-ins & keys");
    let at = actions::opened(&s.panes.sign_ins).expect("the key's row is open");
    format!("{}-change-cost", row_key(pane, &at))
}

/// The cost dialog over the first window, if one is open.
pub(super) fn dialog(rt: &Runtime<App>) -> Option<&cost_edit::Opened> {
    match rt.state.windows.first().dialog.as_ref()? {
        Dialog::KeyCost(opened) => Some(opened),
        _ => None,
    }
}

pub(super) fn press(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click(rt, rect);
    settle(rt, 2);
}

pub(super) fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

/// Opens the dialog with a pointer press on Change cost….
pub(super) fn open(rt: &mut Runtime<App>) {
    let button = change_cost(rt);
    press(rt, &button);
    assert!(dialog(rt).is_some(), "Change cost\u{2026} opens the dialog");
}

/// The catalog's read of the units OpenAI prices, which an opening sends.
pub(super) fn lookup() -> Request {
    wire::request(
        Op::FusiformCatalogGet,
        &json!({"provider_id": "openai", "fact_prefixes": ["rate."]}),
    )
}

/// The catalog's answer pricing OpenAI by the request.
pub(super) fn request_rates() -> Value {
    json!({"result": {"models": {"openai/sample": {
        "rate.lookup.per_request": {"state": "priced", "units": 12}
    }}}})
}

/// The names the dialog's unit menu offers.
pub(super) fn units(rt: &Runtime<App>) -> Vec<&'static str> {
    dialog(rt)
        .unwrap()
        .drawn
        .units
        .iter()
        .map(|unit| unit.name)
        .collect()
}

/// The text the element `key` draws.
pub(super) fn words(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        .and_then(|element| element.text.or(element.label))
}

pub(super) fn element(rt: &Runtime<App>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        .unwrap_or_else(|| panic!("{key} is drawn"))
}

pub(super) fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.key)
}

/// The choice the dialog shows.
pub(super) fn choice(rt: &Runtime<App>) -> Choice {
    dialog(rt).unwrap().drawn.choice.clone()
}

pub(super) fn metered(amount: &str) -> Choice {
    Choice::PayPerUse(Some(AllowanceInput {
        amount: amount.into(),
        unit: alfonso_core::wire::connectors::cost::Unit::Usd,
    }))
}

#[test]
fn change_cost_opens_the_keys_dialog_and_sends_only_the_units_read() {
    let (mut rt, _) = listed();
    let button = element(&rt, &change_cost(&rt));
    assert_eq!(button.role, "button");
    assert_eq!(button.label.as_deref(), Some(face::CHANGE_COST));
    assert!(transport(&mut rt.state).saves.is_empty());
    assert!(!transport(&mut rt.state).has_exact(&lookup()));

    open(&mut rt);
    let opened = dialog(&rt).unwrap();
    assert_eq!(
        opened.drawn.title,
        "Cost of OpenAI \u{b7} charge-basis-sample"
    );
    assert_eq!(opened.phase, cost_edit::Phase::Editing);
    assert!(!opened.ready, "the saved setting can't be saved again");
    let pay = element(&rt, cost_dialog::choice_key(cost_edit::Pick::PayPerUse));
    assert_eq!(pay.role, "radio");
    let allowance = element(&rt, cost_dialog::ALLOWANCE);
    assert_eq!(allowance.role, "checkbox");
    assert_eq!(choice(&rt), metered("1.25"));
    assert_eq!(dialog(&rt).unwrap().amount.text, "1.25");
    assert_eq!(
        words(&rt, cost_dialog::APPLIES).as_deref(),
        Some("It doesn\u{2019}t change your plan with the provider."),
        "a key for models and media, not search, isn't said to apply to both"
    );
    assert!(
        !element(&rt, cost_edit::SAVE).focusable,
        "Save takes no press until the choice changes"
    );
    assert_eq!(units(&rt), ["US dollars"]);

    // Opening read the provider's priced units, and nothing else.
    let read = transport(&mut rt.state).take_exact(&lookup());
    assert!(transport(&mut rt.state).saves.is_empty());
    assert!(read.answer(Ok(bytes(request_rates()))));
    settle(&mut rt, 3);
    assert_eq!(units(&rt), ["US dollars", "Requests"]);
    assert_eq!(crate::gate::take_authorized(), []);
}

#[test]
fn pointer_and_keyboard_edits_change_only_the_dialog() {
    let (mut rt, _) = listed();
    open(&mut rt);
    let covered = cost_dialog::choice_key(cost_edit::Pick::Covered);
    press(&mut rt, covered);
    assert_eq!(
        words(&rt, cost_dialog::AFTER).as_deref(),
        Some("Saving removes the $1.25 monthly allowance.")
    );
    assert!(dialog(&rt).unwrap().ready, "a changed choice can be saved");
    assert!(element(&rt, cost_edit::SAVE).focusable);

    // Up moves to Pay per use and Space picks it: the saved setting again.
    rt.update(move |_, tx| crate::ui::focus(tx, covered));
    settle(&mut rt, 1);
    key(&mut rt, Key::Up);
    let pay = cost_dialog::choice_key(cost_edit::Pick::PayPerUse);
    assert_eq!(focused(&rt).as_deref(), Some(pay));
    key(&mut rt, Key::Text(" ".into()));
    assert_eq!(choice(&rt), metered("1.25"));
    assert!(!dialog(&rt).unwrap().ready);
    assert_eq!(
        words(&rt, cost_dialog::AFTER).as_deref(),
        Some(face::COUNTS_ONLY)
    );

    // An amount with three decimal places is marked and can't be saved.
    let amount = cost_dialog::AMOUNT;
    rt.update(move |_, tx| crate::ui::focus(tx, amount));
    settle(&mut rt, 1);
    key(&mut rt, Key::Text("9".into()));
    assert_eq!(dialog(&rt).unwrap().amount.text, "1.259");
    assert_eq!(
        words(&rt, cost_dialog::AMOUNT_NOTE).as_deref(),
        Some("Enter a positive amount with at most two decimal places.")
    );
    assert!(!dialog(&rt).unwrap().ready);

    // Unticking the allowance drops it, which can be saved.
    press(&mut rt, cost_dialog::ALLOWANCE);
    assert_eq!(choice(&rt), Choice::PayPerUse(None));
    assert!(rect_of(&rt, cost_dialog::AMOUNT).is_none());
    assert!(dialog(&rt).unwrap().ready);
    assert_eq!(
        words(&rt, cost_dialog::AFTER).as_deref(),
        Some("Saving removes the $1.25 monthly allowance.")
    );
    assert!(
        transport(&mut rt.state).saves.is_empty(),
        "editing sends nothing"
    );
    assert_eq!(crate::gate::take_authorized(), []);
}

/// A press on Save takes the keyboard from the amount's field as it goes
/// down. It must save all the same, not only at the second try.
#[test]
fn save_takes_the_first_press_after_an_amount_was_typed() {
    let (mut rt, _) = listed();
    open(&mut rt);
    rt.update(|_, tx| crate::ui::focus(tx, cost_dialog::AMOUNT));
    settle(&mut rt, 1);
    key(&mut rt, Key::Backspace);
    assert_eq!(dialog(&rt).unwrap().amount.text, "1.2");
    assert_eq!(focused(&rt).as_deref(), Some(cost_dialog::AMOUNT));
    rt.frame(1.);
    let save = rect_of(&rt, cost_edit::SAVE).expect("Save is drawn");
    crate::screen_tests::held_click(&mut rt, save);
    assert_eq!(transport(&mut rt.state).saves.len(), 1, "the press saves");
    crate::gate::take_authorized();
}

#[test]
fn a_screen_readers_press_picks_a_choice_and_escape_closes_without_saving() {
    let (mut rt, _) = listed();
    open(&mut rt);
    let covered = cost_dialog::choice_key(cost_edit::Pick::Covered);
    assert!(rt.accessibility_action(covered, Action::Click, None));
    settle(&mut rt, 2);
    assert_eq!(choice(&rt), Choice::CoveredByPlan);
    assert_eq!(Shown::peek(&rt.state.panes.sign_ins).cost.editors(), (1, 0));

    key(&mut rt, Key::Escape);
    crate::dialog::discard::let_go(&mut rt);
    assert!(dialog(&rt).is_none(), "Escape closes the dialog");
    assert_eq!(
        Shown::peek(&rt.state.panes.sign_ins).cost.editors(),
        (0, 0),
        "the closed dialog's opening ended with it"
    );
    assert!(transport(&mut rt.state).saves.is_empty());
}

#[test]
fn the_keys_dialog_is_held_by_one_window_and_ends_with_it() {
    let (mut rt, b) = listed();
    in_window(&mut rt, &b, |s, tx| {
        cost_edit::open(s, KEY, String::new(), tx);
    });
    let in_b = |rt: &Runtime<App>| {
        matches!(
            rt.state.windows.get(Some(b.as_str())).dialog.as_ref(),
            Some(Dialog::KeyCost(_))
        )
    };
    assert!(in_b(&rt));
    let _ = take_raised();

    // A press in the first window brings the holder forward; nothing opens
    // there.
    answer_raises(Activation::Activated);
    open_refused(&mut rt);
    assert_eq!(take_raised(), std::slice::from_ref(&b));
    assert!(dialog(&rt).is_none());
    assert!(in_b(&rt));

    // The holder's window closing ends its opening.
    assert!(rt.request_close_window(&b));
    settle(&mut rt, 2);
    assert_eq!(Shown::peek(&rt.state.panes.sign_ins).cost.editors(), (0, 0));
    open(&mut rt);
    assert_eq!(Shown::peek(&rt.state.panes.sign_ins).cost.editors(), (1, 0));
}

/// Presses Change cost… where another window holds the key's dialog.
fn open_refused(rt: &mut Runtime<App>) {
    let button = change_cost(rt);
    press(rt, &button);
}
