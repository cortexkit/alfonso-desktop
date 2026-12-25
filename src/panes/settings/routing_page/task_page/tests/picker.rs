//! An open list closes, and sends nothing, once what it was made from is
//! something else: another window's change of the order, a lock, another
//! connection, the page's controls going off, or the window leaving.

use alfonso_core::panes::settings::routing_page::draft::By;
use alfonso_core::wire::routing_page::{AskedChange, Change};
use alfonso_core::wire::settings::Level;
use subc_client_rs::ConnectionState;

use super::super::super::tests::hold_at;
use super::super::models::rule_part;
use super::super::order::{ADD, level_part};
use super::*;
use crate::source::connection::connection_changed;
use crate::source::routing_page::presses;

/// The order's page with the list under `name` open.
fn with_open(name: &str) -> Runtime<App> {
    let mut rt = opened(SUMMARY, &sample(PAGE));
    offer(&mut rt, Some(offers()));
    press(&mut rt, name);
    assert!(menu_open(&rt, FIRST), "{name}");
    assert_eq!(changes(&mut rt), Vec::<Value>::new());
    rt
}

#[track_caller]
fn closed(rt: &mut Runtime<App>, why: &str) {
    settle(rt, 3);
    assert!(!menu_open(rt, FIRST), "{why}");
    assert_eq!(changes(rt), Vec::<Value>::new(), "{why}");
}

/// The page read again with `change` made to it.
fn read_again(rt: &mut Runtime<App>, change: impl FnOnce(&mut Value)) {
    let id = due(rt);
    reply(rt, id, &page_with(change));
}

#[test]
fn another_windows_change_of_the_order_closes_an_open_list() {
    for list in [level_part(1), ADD.to_owned()] {
        let mut rt = opened(SUMMARY, &sample(PAGE));
        open_b(&mut rt, routing_module());
        // The second window may have had the choices read again.
        sent(&mut rt);
        rt.update(|s, _| presses::read_choices_again(s, FIRST, SUMMARY));
        settle(&mut rt, 3);
        offer(&mut rt, Some(offers()));
        press(&mut rt, &list);
        assert!(menu_open(&rt, FIRST), "{list}");
        let moved = [SOL_HIGH, SONNET_HIGH, RETIRED_HIGH];
        let change = Change::TaskOrder {
            task: SUMMARY.into(),
            order: moved.map(str::to_owned).to_vec(),
        };
        rt.update(move |s, _| {
            assert!(presses::press(s, B, &AskedChange::Own(change), By::Press));
        });
        settle(&mut rt, 3);
        assert!(!menu_open(&rt, FIRST), "the order waits for its reply");
        assert_eq!(changes(&mut rt), [order_of(&moved)], "only the other one");
    }
}

/// A pick in the same moment as the change, before the list could close.
#[test]
fn a_pick_on_an_order_that_changed_sends_nothing() {
    let mut rt = with_open(&level_part(1));
    let id = due(&mut rt);
    let entry = |value: &str, model: &str| {
        json!({"value": value, "model": model, "variant": "high", "state": "ready",
               "reason": null})
    };
    let page = page_with(|page| {
        row(page, "tasks", SUMMARY)["order"]["entries"] = json!([
            entry(SOL_HIGH, SOL),
            entry(RETIRED_HIGH, "example/retired-model")
        ]);
    });
    let [x, y, w, h] = rect_of(&rt, "menu-item-0").unwrap();
    rt.pointer_move(x + w / 2., y + h / 2.);
    rt.pointer_down(x + w / 2., y + h / 2.);
    // The reply comes with no frame drawn after it.
    wire::answer_page(&mut rt.state, id, &page);
    rt.pointer_up(x + w / 2., y + h / 2.);
    closed(&mut rt, "another order");
}

#[test]
fn a_lock_other_entries_and_a_gone_task_close_an_open_list() {
    let mut rt = with_open(ADD);
    read_again(&mut rt, |page| page["notices"] = json!([]));
    settle(&mut rt, 3);
    assert!(menu_open(&rt, FIRST), "the order is the same one");
    read_again(&mut rt, |page| {
        row(page, "tasks", SUMMARY)["order"]["locked"] = json!("set_for_all_computers");
    });
    closed(&mut rt, "locked");

    let mut rt = with_open(ADD);
    read_again(&mut rt, |page| {
        let order = &mut row(page, "tasks", SUMMARY)["order"];
        order["entries"].as_array_mut().unwrap().pop();
    });
    closed(&mut rt, "other entries");

    let mut rt = with_open(&level_part(1));
    read_again(&mut rt, |page| {
        let tasks = page["tasks"].as_array_mut().unwrap();
        tasks.retain(|task| task["id"] != SUMMARY);
    });
    closed(&mut rt, "gone");
}

#[test]
fn another_connection_closes_an_open_list() {
    let mut rt = with_open(ADD);
    rt.update(|s, _| {
        connection_changed(&mut s.data, ConnectionState::Dropped);
        s.wake_for_poll();
    });
    closed(&mut rt, "another connection");
}

/// Going to another task or tab closes the list too, and so does a change
/// kept in Settings' own draft, which turns these controls off.
#[test]
fn an_open_list_closes_when_its_page_or_its_controls_go() {
    let mut rt = with_open(&level_part(1));
    go(&mut rt, DELEGATED);
    closed(&mut rt, "another task");
    let rule = rule_part(SOL);
    press(&mut rt, &rule);
    assert!(menu_open(&rt, FIRST));
    hold_at(&mut rt, Level::User);
    closed(&mut rt, "Advanced holds a change");
    assert!(!on(&rt, &rule));
}

/// A list of a model's rules closes once that rule is another one.
#[test]
fn another_rule_closes_the_list_of_a_models_rules() {
    let mut rt = opened(DELEGATED, &sample(PAGE));
    press(&mut rt, &rule_part(SOL));
    assert!(menu_open(&rt, FIRST));
    read_again(&mut rt, |page| {
        row(page, "models", SOL)["tasks"][DELEGATED]["fixed"] = json!("no_sign_in");
    });
    closed(&mut rt, "it can't run here");
    assert!(says(&rt, "No sign-in"));
}
