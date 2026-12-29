//! Setting a key's cost from Budgets, which names the keys no limit counts:
//! the vault's list is read while Budgets does, the dialog opens over the
//! page, and the vault's answer to a save has the Spending Tracker's status
//! read again at once. Requests are recorded, none goes anywhere.

use std::time::{Duration, Instant};

use alfonso_core::analytics::Tab;
use alfonso_core::views::Component;
use alfonso_core::wire::spend_limits::{Read, WatchEvent, status_reply};
use rune::{Key, Runtime};
use serde_json::{Value, json};

use super::super::route;
use super::cost_dialog::{dialog, key, press};
use super::cost_save::{sample, take_answers};
use super::cost_transport::{KEY, STATUS, bytes, list, listed_key, transport, windows};
use crate::dialog::Dialog;
use crate::panes::sign_ins::cost_edit;
use crate::screen_tests::settle;
use crate::shown::Shown;
use crate::state::App;

/// Gives the page a status that lists `keys` in `unknown_payer`, with a
/// quiet watch: nothing else calls for a read.
pub(super) fn report(s: &mut App, keys: Value) {
    let mut reply: Value = serde_json::from_slice(STATUS).unwrap();
    if keys != json!([]) {
        reply["result"]["unknown_payer"] = keys;
    }
    let (status, unreadable) = status_reply(&bytes(reply)).unwrap();
    assert!(unreadable.is_empty());
    Shown::apply(&mut s.data.spending, |held| {
        held.apply_watch(WatchEvent::Attached);
        held.take(Ok(Read {
            status,
            events: Vec::new(),
            cursor: None,
            unreadable: Vec::new(),
        }))
    });
}

fn uncounted() -> Value {
    json!([{"credential_id": KEY, "calls_this_month": 12}])
}

/// Every window on Budgets, over the recorded route.
fn budgets(keys: Value) -> Runtime<App> {
    let (mut rt, _) = windows();
    rt.update(|s, _| {
        report(s, keys);
        s.data.analytics.tab = Tab::Budgets;
        for id in s.windows.ids() {
            s.show_view_in(id, "Analytics");
        }
    });
    settle(&mut rt, 3);
    rt
}

fn say(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key)
        .find(|key| key.contains("-uncounted-say-"))
}

fn on_budgets(s: &App) -> bool {
    s.shown_panes(s.windows.first_id())
        .iter()
        .any(|(_, component)| *component == Component::Analytics)
}

#[test]
fn budgets_keeps_the_vaults_list_only_while_it_names_a_key() {
    let mut rt = budgets(json!([]));
    assert!(!route::is_open(&rt.state), "nothing on the page needs it");
    rt.update(|s, _| {
        // The read Sign-ins & keys asked for before Budgets took its place.
        transport(s).take_list();
        assert!(!transport(s).has_list());
        report(s, uncounted());
    });
    settle(&mut rt, 3);
    assert!(route::is_open(&rt.state));
    assert_eq!(say(&rt), None, "no button before the vault has answered");
    rt.update(|s, _| list(s, vec![listed_key()]));
    take_answers(&mut rt);
    assert!(say(&rt).is_some());
    rt.update(|s, _| report(s, json!([])));
    settle(&mut rt, 3);
    assert!(!route::is_open(&rt.state));
}

#[test]
fn a_cost_saved_from_budgets_has_its_status_read_again_at_once() {
    let mut rt = budgets(uncounted());
    rt.update(|s, _| list(s, vec![listed_key()]));
    take_answers(&mut rt);
    let button = say(&rt).expect("the key has a button");
    // Return on the button opens the dialog, as a press does.
    let at = button.clone();
    rt.update(move |_, tx| crate::ui::focus(tx, at));
    settle(&mut rt, 2);
    key(&mut rt, Key::Enter);
    let opened = dialog(&rt).expect("the dialog opens over Budgets");
    assert_eq!(opened.key(), KEY);
    assert_eq!(opened.return_focus, button);
    assert!(on_budgets(&rt.state));

    // The tracker may count the key before the dialog is done with it.
    rt.update(|s, _| report(s, json!([])));
    settle(&mut rt, 3);
    assert!(route::is_open(&rt.state), "the open dialog keeps the list");
    rt.update(|s, _| report(s, uncounted()));
    settle(&mut rt, 3);

    press(&mut rt, "key-cost-choice-covered");
    press(&mut rt, cost_edit::SAVE);
    let due = |rt: &Runtime<App>| rt.state.data.spending.due(Instant::now());
    assert_eq!(due(&rt), None, "nothing to read before the vault answers");
    let save = transport(&mut rt.state).saves.remove(0);
    assert!(save.answer(Ok(sample("careful_desktop_confirmed"))));
    take_answers(&mut rt);
    assert!(!matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(Dialog::KeyCost(_))
    ));
    assert!(on_budgets(&rt.state));
    assert_eq!(due(&rt), Some(Duration::ZERO));
}

/// A save the person declined changed nothing, so nothing is read again.
#[test]
fn a_declined_cost_calls_for_no_read() {
    let mut rt = budgets(uncounted());
    rt.update(|s, _| list(s, vec![listed_key()]));
    take_answers(&mut rt);
    let button = say(&rt).expect("the key has a button");
    press(&mut rt, &button);
    press(&mut rt, "key-cost-choice-covered");
    press(&mut rt, cost_edit::SAVE);
    let save = transport(&mut rt.state).saves.remove(0);
    assert!(save.answer(Ok(sample("careful_desktop_declined"))));
    take_answers(&mut rt);
    assert!(dialog(&rt).is_some(), "it can be edited again");
    assert_eq!(rt.state.data.spending.due(Instant::now()), None);
}
