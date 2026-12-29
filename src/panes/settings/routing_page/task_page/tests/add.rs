//! "Add a model…" opens the app's model picker over the order. It lists what
//! routing lets join, asks for the whole order with the pick at its end, and
//! follows the page: a waiting order holds its button, a lock closes it.

use alfonso_core::panes::model_dialog as rules;
use alfonso_core::panes::settings::routing_page::draft::By;
use alfonso_core::wire::routing_page::{AskedChange, Change};

use super::super::order::ADD;
use super::*;
use crate::dialog::choose_model::{USE, picked};
use crate::dialog::{Dialog, model};
use crate::source::routing_page::presses;

/// The order's page with the picker open over it.
fn with_picker() -> Runtime<App> {
    let mut rt = opened(SUMMARY, &sample(PAGE));
    offer(&mut rt, Some(offers()));
    press(&mut rt, ADD);
    assert!(picker_open(&rt));
    rt
}

fn picker_open(rt: &Runtime<App>) -> bool {
    let dialog = &*rt.state.windows.get(FIRST).dialog;
    matches!(dialog, Some(Dialog::ChooseModel(_)))
}

/// Whether the picker's main button takes a press.
fn takes(rt: &Runtime<App>) -> bool {
    let button = element(rt, USE);
    button.focusable && !button.disabled
}

/// The row of `model` in the picker.
#[track_caller]
fn pick(rt: &mut Runtime<App>, provider: &str, model: &str) {
    click_on(rt, &model::choice_key(provider, model));
    settle(rt, 3);
}

fn order_change(values: &[&str]) -> AskedChange {
    AskedChange::Own(Change::TaskOrder {
        task: SUMMARY.into(),
        order: values.iter().map(|value| (*value).to_owned()).collect(),
    })
}

/// Terra runs as it is, so it joins without an effort. Grok has named efforts
/// only, so the picker starts on one.
#[test]
fn a_model_from_the_picker_joins_at_the_end_of_the_order() {
    let mut rt = with_picker();
    assert!(says(&rt, rules::ADD_TITLE));
    assert!(says(
        &rt,
        "Chat summaries \u{b7} It joins at the end of your order"
    ));
    // Sol is in the order already.
    let sol = model::choice_key("openai", "gpt-6.2-sol");
    assert!(rect_of(&rt, &sol).is_none());
    pick(&mut rt, "openai", "gpt-6.1-terra");
    assert_eq!(
        changes(&mut rt),
        Vec::<Value>::new(),
        "a pick alone sends nothing"
    );
    click_on(&mut rt, USE);
    settle(&mut rt, 3);
    assert!(!picker_open(&rt));
    assert_eq!(names_in_order(&rt)[3], "4. GPT-6.1 Terra, Default, OpenAI");
    assert_eq!(focused(&rt), Some(part(&rt, ADD)));
    let more = [SONNET_HIGH, SOL_HIGH, RETIRED_HIGH, TERRA];
    assert_eq!(answered(&mut rt, &ordered(&more)), order_of(&more));

    press(&mut rt, ADD);
    pick(&mut rt, "xai", "grok-4.7");
    click_on(&mut rt, USE);
    settle(&mut rt, 3);
    let more = [
        SONNET_HIGH,
        SOL_HIGH,
        RETIRED_HIGH,
        TERRA,
        "xai/grok-4.7:low",
    ];
    assert_eq!(changes(&mut rt), [order_of(&more)]);
}

/// Another window changes the order while the picker is open: it keeps the
/// pick, waits for that reply, and then adds to the order as it is by then.
#[test]
fn a_change_of_the_order_elsewhere_holds_the_picker_and_loses_nothing() {
    let mut rt = with_picker();
    pick(&mut rt, "xai", "grok-4.7");
    let named = picked(&rt.state, FIRST);
    let moved = [SOL_HIGH, SONNET_HIGH, RETIRED_HIGH];
    let change = order_change(&moved);
    rt.update(move |s, _| {
        assert!(presses::press(s, FIRST, &change, By::Press));
    });
    settle(&mut rt, 3);
    assert!(picker_open(&rt) && !takes(&rt), "it waits for the reply");
    assert_eq!(picked(&rt.state, FIRST), named);
    click_on(&mut rt, USE);
    assert_eq!(answered(&mut rt, &ordered(&moved)), order_of(&moved));
    assert!(picker_open(&rt) && takes(&rt));
    assert_eq!(picked(&rt.state, FIRST), named);
    click_on(&mut rt, USE);
    settle(&mut rt, 3);
    let more = [SOL_HIGH, SONNET_HIGH, RETIRED_HIGH, "xai/grok-4.7:low"];
    assert_eq!(changes(&mut rt), [order_of(&more)]);
}

#[test]
fn a_lock_or_another_page_closes_the_picker_and_sends_nothing() {
    let mut rt = with_picker();
    let id = due(&mut rt);
    let page = page_with(|page| {
        row(page, "tasks", SUMMARY)["order"]["locked"] = json!("set_for_all_computers");
    });
    reply(&mut rt, id, &page);
    settle(&mut rt, 3);
    assert!(!picker_open(&rt), "locked");
    assert_eq!(changes(&mut rt), Vec::<Value>::new());

    let mut rt = with_picker();
    go(&mut rt, DELEGATED);
    settle(&mut rt, 3);
    assert!(!picker_open(&rt), "another task");
    assert_eq!(changes(&mut rt), Vec::<Value>::new());
}

/// Everything by keys: the search has the keyboard at once, the arrows pick,
/// Return adds.
#[test]
fn a_model_is_added_from_the_keyboard_alone() {
    let mut rt = opened(SUMMARY, &sample(PAGE));
    offer(&mut rt, Some(offers()));
    focus(&mut rt, ADD);
    push_with(&mut rt, Key::Enter, Mods::default());
    assert!(picker_open(&rt));
    assert_eq!(focused(&rt).as_deref(), Some(model::SEARCH));
    rt.key(KeyEvent::from(Key::Text("grok".into())));
    settle(&mut rt, 3);
    push_with(&mut rt, Key::Down, Mods::default());
    push_with(&mut rt, Key::Enter, Mods::default());
    settle(&mut rt, 3);
    assert!(!picker_open(&rt));
    let more = [SONNET_HIGH, SOL_HIGH, RETIRED_HIGH, "xai/grok-4.7:low"];
    assert_eq!(changes(&mut rt), [order_of(&more)]);
}
