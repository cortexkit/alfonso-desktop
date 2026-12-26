//! A sign-in that outlasts its page: what tells the window that it goes on,
//! that a failed one holds up no other, and that how it ended waits for the
//! person.

use super::*;
use crate::sign_ins::rows::RowAction;
use crate::sign_ins::words;

const FAILED: &str = "The sign-in was cancelled. Nothing was changed.";

/// Two accounts that need a new sign-in, and the catalog.
fn listed() -> Route {
    let mut route = Route::new();
    route.list(vec![
        row("one", "needs_sign_in"),
        row("two", "needs_sign_in"),
    ]);
    route.providers();
    route
}

fn sign_in(route: &mut Route, id: &str) -> Option<WriteId> {
    let key = route.state.row_key(id).unwrap();
    route.action(Press::Direct, move |state, input| {
        state.start_row(&key, RowAction::SignInAgain, input)
    })
}

/// The sign-in of `one`, waiting for its page.
fn waiting(route: &mut Route) -> WriteId {
    let id = sign_in(route, "one").expect("the sign-in starts");
    route.start_reply(
        id,
        json!({"session": "s-1", "mode": "loopback", "url": "https://sign-in.example/"}),
    );
    id
}

fn fail(route: &mut Route) {
    route.session_event(json!({"event": "failed", "reason": "cancelled"}));
}

#[test]
fn a_waiting_sign_in_holds_every_other_and_a_failed_one_none() {
    let mut route = listed();
    waiting(&mut route);
    assert!(route.state.sign_in_open());
    assert!(!route.state.may_start_for_card());
    assert!(!route.state.may_create());
    assert!(!route.state.flow_key_may_open());
    assert_eq!(sign_in(&mut route, "two"), None);

    fail(&mut route);
    assert!(!route.state.sign_in_open());
    assert!(route.state.may_start_for_card());
    assert!(route.state.may_create());
    assert!(route.state.flow_key_may_open());
    assert_eq!(
        route.state.panel().and_then(Panel::problem),
        Some(FAILED),
        "its reason stays until another takes its place"
    );
    let next = sign_in(&mut route, "two").expect("the next one starts at once");
    let panel = route.state.panel().unwrap();
    assert_eq!((panel.id(), panel.row_id()), (next, Some("two")));
    assert_eq!(route.writes.len(), 2, "nothing was cancelled");
}

/// A new key or a card's sign-in takes a failed one's place too.
#[test]
fn a_new_key_or_a_connect_row_takes_a_failed_ones_place() {
    let mut route = listed();
    waiting(&mut route);
    fail(&mut route);
    let need = crate::connect::Need {
        provider: "notion".into(),
        connect_ref: "card".into(),
        resource: None,
    };
    let sent = need.clone();
    let started = route.action(Press::Direct, move |state, input| {
        state.start_connect(&sent, "Notion", ConnectMethod::SignIn, input)
    });
    assert!(started.is_some());
    assert_eq!(route.state.panel().and_then(Panel::connect), Some(&need));
    assert!(!route.state.another_open(&need), "its own row doesn't wait");

    let mut route = listed();
    waiting(&mut route);
    fail(&mut route);
    route.start_add();
    assert_eq!(route.state.panel().and_then(Panel::row_id), None);
}

#[test]
fn a_sign_in_is_in_the_browser_once_its_page_was_opened_or_a_code_shows() {
    let mut route = listed();
    let id = waiting(&mut route);
    let in_browser = |route: &Route| route.state.panel().unwrap().in_browser();
    assert!(!in_browser(&route), "no page was opened yet");
    route.action(Press::Refused, |state, input| state.press_page(id, input));
    assert!(!in_browser(&route) && route.pages.is_empty());
    route.action(Press::Direct, |state, input| state.press_page(id, input));
    assert!(in_browser(&route) && route.pages.len() == 1);

    // The link in the clipboard is on its way to a browser as well.
    let mut route = listed();
    let id = waiting(&mut route);
    route.action(Press::Direct, |state, input| {
        state.press_copy_link(id, input)
    });
    assert!(in_browser(&route));

    let mut route = listed();
    let id = sign_in(&mut route, "one").unwrap();
    route.start_reply(
        id,
        json!({"session": "s-1", "mode": "device", "url": "https://device.example/", "user_code": "CODE"}),
    );
    assert!(in_browser(&route), "the person types the code elsewhere");

    let mut route = listed();
    let id = route.start_add();
    assert!(route.state.panel().unwrap().types_key());
    route.start_reply(id, json!({"session": "s-1", "mode": "key"}));
    let panel = route.state.panel().unwrap();
    assert!(panel.types_key() && !panel.in_browser());
}

/// Leaving the page keeps the sign-in and its row, and sends nothing.
#[test]
fn stepping_away_keeps_the_sign_in_and_its_row_alone() {
    let mut route = listed();
    let id = waiting(&mut route);
    route.state.step_away();
    assert_eq!(route.state.panel().map(Panel::id), Some(id));
    assert_eq!(route.state.opened_row(), Some("one"));
    assert_eq!(route.writes.len(), 1);

    route.session_event(
        json!({"event": "done", "id": "one", "identity": {}, "notes": ["plan_unavailable"]}),
    );
    assert!(route.state.unseen());
    route.state.step_away();
    assert_eq!(route.state.opened_row(), Some("one"));
    assert!(!route.state.done_notes("one").is_empty());
    route.state.seen();
    route.state.step_away();
    assert_eq!(route.state.opened_row(), None);
    assert!(route.state.done_notes("one").is_empty());
}

/// Only the link going away ends one from outside. The row then says why, and
/// keeps the reason of one that had failed before.
#[test]
fn a_lost_link_leaves_the_reason_under_the_row() {
    let mut route = listed();
    waiting(&mut route);
    route.state.step_away();
    route.state.route_lost();
    assert!(route.state.panel().is_none() && route.state.unseen());
    let lost = words::refusal(
        crate::wire::connectors::RefusalCode::LoginSessionUnknown,
        "The vault",
        None,
    );
    assert_eq!(route.state.row_notice("one"), Some(lost.as_ref()));

    let mut route = listed();
    waiting(&mut route);
    fail(&mut route);
    route.state.step_away();
    route.state.route_lost();
    assert_eq!(route.state.row_notice("one"), Some(FAILED));
    assert!(route.state.unseen());
}

/// Another page offers Sign in again for a sign-in that works as well. Its
/// row opens with the sign-in, and not for a press the gate refuses.
#[test]
fn a_press_on_another_page_opens_the_row_only_once_it_started() {
    let mut route = Route::new();
    route.list(vec![row("works", "ok")]);
    let key = route.state.row_key("works").unwrap();
    for (press, starts) in [(Press::Refused, false), (Press::Direct, true)] {
        let key = key.clone();
        let started = route.action(press, move |state, input| {
            state.start_row_from_afar(&key, input)
        });
        assert_eq!(started.is_some(), starts);
        assert_eq!(route.state.opened_row(), starts.then_some("works"));
    }
}
