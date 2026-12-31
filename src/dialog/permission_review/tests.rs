//! The review of a permission shared across computers: it opens from the
//! row without asking the input gate anything, starts on every computer,
//! holds in one window at a time, and only its own red button, pressed
//! once while everything it showed still holds, sends one removal.

use std::collections::BTreeSet;

use alfonso_core::gate::{Gate, Operation, Press};
use alfonso_core::model::Source;
use alfonso_core::one_holder::Activation;
use alfonso_core::panes::permissions::{
    CLOSE as CLOSE_WORDS, INVALIDATED, NOT_CONFIRMED, ON_ALL_COMPUTERS, ON_THIS_COMPUTER,
    REVOKE_EVERYWHERE, SENDING, TITLE, WARNING, shared_revoke_operation,
};
use alfonso_core::wire::Op;
use alfonso_core::wire::permissions::{Identity, inventory};
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::{CallError, ConnectionState};

use super::*;
use crate::dialog::one_holder::{answer_raises, take_raised};
use crate::gate::{take_attempted, take_authorized};
use crate::holder::pane_key;
use crate::panes::device_approvals::calls::{Calls, land, requests};
use crate::panes::permissions::tests::{
    admitted, answer, confirm_last, confirmed, connect, queue, record_checks, spoken, summaries,
};
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};

/// This computer's machine id in [`applied`]: "My Computer", which hasn't
/// confirmed the grant yet.
const MINE: &str = "0000000000000000000000000000000a";
/// Juniper's machine id in [`applied`], which applied the grant.
const JUNIPER: &str = "0000000000000000000000000000000b";

/// The pinned list with one permission shared by two computers.
fn applied() -> Value {
    let recorded: Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-fleet-v1.7/served-list-applied.json"
    ))
    .unwrap();
    recorded["reply"].clone()
}

/// A pinned reply of the scoped revoke, as the connection delivers it.
fn reply(name: &str) -> Result<Vec<u8>, CallError> {
    let recorded: Value = serde_json::from_str(match name {
        "pending" => {
            include_str!(
                "../../../fixtures/permissions-fleet-v1.7/served-revoke-all-computers.json"
            )
        }
        "revoked" => {
            include_str!(
                "../../../fixtures/permissions-fleet-v1.7/served-revoke-this-computer.json"
            )
        }
        "scope_unsupported" => include_str!(
            "../../../fixtures/permissions-fleet-v1.7/served-revoke-scope-unsupported.json"
        ),
        _ => unreachable!("no recording named {name}"),
    })
    .unwrap();
    Ok(serde_json::to_vec(&json!({"result": recorded["reply"]})).unwrap())
}

fn whole(reply: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(&json!({"result": reply})).unwrap())
}

/// Supplies the catalog declaration that a live connection reads from Approvals.
fn declare_revoke_all(s: &mut App) {
    let catalog = serde_json::from_value(json!({"op":"catalog.list","generation":1,"modules":[
        {"module_id":"cingulate","nonce_verified":true,"ready":true,"roles":[],"control_ops":[],
         "capabilities":{"provides":["permissions-revoke-all/v1"],"requires":[],"must_never_reach":[]}}
    ]})).unwrap();
    s.data
        .apply_module_names(alfonso_core::wire::health::ModuleNames::from_catalog(
            &catalog,
        ));
}

/// Puts `reply` in the window as a live list, with requests recorded.
fn hold(s: &mut App, reply: &Value) {
    s.model.source = Source::Live;
    s.model.now = 1_060_000;
    declare_revoke_all(s);
    s.data.apply_permission_inventory(inventory(reply));
    s.computer_calls = Some(Calls::default());
}

/// The pane alone over `reply`, holding the keyboard, with requests
/// recorded, an open gate, and the computer check on a recorded connection.
fn pane(reply: &Value) -> Runtime<App> {
    let mut rt = window_of((1280., 800.));
    let reply = reply.clone();
    rt.update(move |s, tx| {
        hold(s, &reply);
        crate::pane_outside(s, Component::Permissions);
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    record_checks(&mut rt);
    rt
}

/// What the computer check says for the review's red button at each scope.
const HERE: &str = "Revoke the selected permission on this computer";
const EVERYWHERE: &str = "Revoke the selected permission on all computers";

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn element(rt: &Runtime<App>, find: impl Fn(&ElementInfo) -> bool) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && find(e))
}

/// The row's Revoke…, when it is drawn.
fn revoke_control(rt: &Runtime<App>) -> Option<ElementInfo> {
    element(rt, |e| {
        e.role == "button"
            && e.key
                .as_deref()
                .is_some_and(|key| key.starts_with("permission-review-row-"))
    })
}

/// The review's red button, when it is drawn.
fn red(rt: &Runtime<App>) -> Option<ElementInfo> {
    element(rt, |e| {
        e.key
            .as_deref()
            .is_some_and(|key| key.starts_with("permission-review-revoke-"))
    })
}

fn first_identity(rt: &Runtime<App>) -> Identity {
    rt.state.data.permissions.inventory.as_ref().unwrap().grants[0]
        .identity()
        .unwrap()
}

/// The review on top of the window `window`.
fn shown(rt: &Runtime<App>, window: Option<&str>) -> Option<(u64, RemovalScope, bool)> {
    let id = rt.state.windows.id_of(window);
    top(&rt.state, id).map(|opened| (opened.serial, opened.scope, opened.invalidated))
}

/// Reaches the first row with the arrows and presses its Revoke….
fn open_by_pointer(rt: &mut Runtime<App>) {
    key(rt, Key::Down);
    let rect = revoke_control(rt).expect("Revoke… is drawn").rect;
    click(rt, rect);
    settle(rt, 2);
}

fn press_red(rt: &mut Runtime<App>) {
    let rect = red(rt).expect("the red button is drawn").rect;
    click(rt, rect);
    settle(rt, 2);
}

#[test]
fn permissions_review_offers_all_only_with_the_catalog_and_row() {
    for (catalog, grant, expected) in [
        (true, true, true),
        (true, false, false),
        (false, true, false),
    ] {
        let mut reply = applied();
        if !grant {
            reply["modules"][0]["grants"][0]["fleet"]["revoke_all"] = json!(false);
        }
        let mut rt = pane(&reply);
        if !catalog {
            rt.update(|s, _| s.data.apply_module_names(Default::default()));
        }
        open_by_pointer(&mut rt);
        for _ in 0..120 {
            if red(&rt).is_some() {
                break;
            }
            rt.frame(1. / 60.);
        }
        assert_eq!(
            element(&rt, |e| e.key.as_deref()
                == Some(&choice_key(RemovalScope::AllComputers)))
            .is_some(),
            expected,
            "all-computers choice with catalog={catalog}, row={grant}"
        );
        assert_eq!(
            element(&rt, |e| e.key.as_deref()
                == Some(&choice_key(RemovalScope::ThisComputer)))
            .is_some(),
            expected,
            "the plain confirmation has no radio buttons"
        );
        assert_eq!(
            shown(&rt, None).map(|(_, scope, _)| scope),
            Some(if expected {
                RemovalScope::AllComputers
            } else {
                RemovalScope::ThisComputer
            })
        );
        assert_eq!(
            red(&rt).unwrap().label.as_deref(),
            Some(if expected {
                REVOKE_EVERYWHERE
            } else {
                "Revoke on My Computer"
            })
        );
        assert!(requests(&rt).is_empty());
        if !expected {
            let identity = first_identity(&rt);
            press_red(&mut rt);
            assert_eq!(requests(&rt), [revoke_request(&identity, "this_computer")]);
        }
    }
}

/// A screen reader unfolds a shared row, opens its review, chooses a scope
/// and presses the red button: none of it asks the computer check but the
/// red button, which asks one, for the scope chosen, and sends nothing
/// until it is confirmed. A button drawn before the scope changed is gone.
#[test]
fn a_screen_reader_can_choose_here_and_revoke_only_here() {
    use rune::accesskit::Action;

    for (scope, summary, wire) in [
        (RemovalScope::ThisComputer, HERE, "this_computer"),
        (RemovalScope::AllComputers, EVERYWHERE, "all_computers"),
    ] {
        let mut rt = pane(&applied());
        let identity = first_identity(&rt);
        // The row's disclosure unfolds its computers and asks nothing.
        let disclosure = element(&rt, |e| {
            e.role == "button"
                && e.label.as_deref().is_some_and(|label| {
                    label.starts_with("1 of 2 computers confirmed, ")
                        && label.ends_with(", collapsed")
                })
        })
        .and_then(|e| e.key)
        .expect("the row's disclosure");
        assert!(rt.accessibility_action(&disclosure, Action::Click, None));
        settle(&mut rt, 2);
        assert_eq!(summaries(&mut rt), [], "the disclosure asked");
        let row = revoke_control(&rt).unwrap().key.unwrap();
        assert!(rt.accessibility_action(&row, Action::Click, None));
        settle(&mut rt, 2);
        assert_eq!(summaries(&mut rt), [], "opening the review asked");
        let old = red(&rt).unwrap().key.unwrap();
        let (serial, ..) = shown(&rt, None).unwrap();
        let mut page = 0;
        // Choosing this computer, and for every computer away and back.
        let picks: &[RemovalScope] = match scope {
            RemovalScope::ThisComputer => &[RemovalScope::ThisComputer],
            RemovalScope::AllComputers => &[RemovalScope::ThisComputer, RemovalScope::AllComputers],
        };
        for pick in picks {
            assert!(rt.accessibility_action(&choice_key(*pick), Action::Click, None));
            settle(&mut rt, 2);
            page += 1;
            assert_eq!(summaries(&mut rt), [], "choosing {pick:?} asked");
        }
        let local = red(&rt).unwrap().key.unwrap();
        assert_eq!(local, revoke_key(serial, page));
        assert_ne!(old, local);
        assert!(!rt.accessibility_action(&old, Action::Click, None));
        assert!(take_attempted().is_empty());
        assert!(requests(&rt).is_empty());
        assert!(rt.accessibility_action(&local, Action::Click, None));
        rt.frame(0.);
        assert!(requests(&rt).is_empty(), "{scope:?} sent before the check");
        confirm_last(&mut rt, summary);
        settle(&mut rt, 2);
        assert_eq!(requests(&rt), [revoke_request(&identity, wire)]);
        let frozen = match scope {
            RemovalScope::ThisComputer => machines(&[MINE]),
            RemovalScope::AllComputers => machines(&[MINE, JUNIPER]),
        };
        assert_eq!(
            take_authorized(),
            [shared_revoke_operation(&identity, &frozen, scope)]
        );
        assert!(shown(&rt, None).is_none(), "the review closed on its send");
        assert_eq!(summaries(&mut rt).len(), 1);
        assert_eq!(spoken(&mut rt), []);
    }
}

#[test]
fn a_covered_review_loses_its_press_if_the_names_change_and_change_back() {
    use alfonso_core::panes::words::{Body, Mark, Page, Words};

    let mut rt = pane(&applied());
    open_by_pointer(&mut rt);
    let (serial, ..) = shown(&rt, None).unwrap();
    let button = red(&rt).unwrap().key.unwrap();
    rt.update(|s, tx| {
        let page = Page {
            mark: Mark::Notice,
            title: "A notice".into(),
            time: String::new(),
            woke: None,
            reason: None,
            body: Body::Text(Words::whole("Reading a notice.")),
            origin: Default::default(),
        };
        crate::dialog::words::open(s, page.into(), None, tx);
    });
    settle(&mut rt, 2);
    assert!(matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(Dialog::Words(_))
    ));
    assert!(!rt.accessibility_action(&button, rune::accesskit::Action::Click, None));
    rt.update(move |s, tx| press(s, serial, 0, tx));
    for (version, name) in [("renamed", "Alder"), ("original name", "Juniper")] {
        let mut next = applied();
        next["version"] = version.into();
        next["modules"][0]["grants"][0]["fleet"]["computers"][1]["name"] = name.into();
        rt.update(move |s, _| s.data.apply_permission_inventory(inventory(&next)));
        settle(&mut rt, 2);
    }
    key(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert_eq!(
        shown(&rt, None),
        Some((serial, RemovalScope::AllComputers, true))
    );
    assert!(red(&rt).is_none());
    assert!(take_attempted().is_empty());
    assert!(requests(&rt).is_empty());
}

#[test]
fn a_held_click_cannot_revoke_after_changing_scope_and_returning_to_all() {
    let mut rt = pane(&applied());
    open_by_pointer(&mut rt);
    let (serial, ..) = shown(&rt, None).unwrap();
    let [x, y, w, h] = red(&rt).unwrap().rect;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_down(x, y);
    for scope in [RemovalScope::ThisComputer, RemovalScope::AllComputers] {
        rt.update(move |s, tx| choose(s, serial, scope, tx));
        settle(&mut rt, 2);
    }
    assert_eq!(red(&rt).unwrap().key.unwrap(), revoke_key(serial, 2));
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert!(requests(&rt).is_empty());
    assert!(take_attempted().is_empty());
    press_red(&mut rt);
    assert_eq!(
        requests(&rt),
        [revoke_request(&first_identity(&rt), "all_computers")]
    );
}

/// Whether a person can read the warning. Its room stays where it doesn't apply.
fn warns(rt: &Runtime<App>) -> bool {
    let warning = element(rt, |e| e.text.as_deref() == Some(WARNING));
    warning.is_some_and(|warning| warning.layer_opacity > 0. && warning.opacity > 0.)
}

/// The red button's words change with the computers chosen, its line doesn't: a
/// press meant for it lands on it.
#[test]
fn choosing_other_computers_leaves_the_red_button_in_its_line() {
    let mut rt = pane(&applied());
    open_by_pointer(&mut rt);
    let (serial, ..) = shown(&rt, None).unwrap();
    assert!(warns(&rt));
    let line = |rt: &Runtime<App>| red(rt).unwrap().rect[1];
    let first = line(&rt);
    for (scope, warned) in [
        (RemovalScope::ThisComputer, false),
        (RemovalScope::AllComputers, true),
    ] {
        rt.update(move |s, tx| choose(s, serial, scope, tx));
        settle(&mut rt, 2);
        assert_eq!(warns(&rt), warned, "{scope:?}");
        assert!(
            (line(&rt) - first).abs() < 0.5,
            "{scope:?} moved the button"
        );
    }
}

fn machines(ids: &[&str]) -> BTreeSet<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

fn revoke_request(identity: &Identity, scope: &str) -> (Op, Value) {
    (
        Op::PermissionsRevoke,
        json!({"method": "permissions.revoke", "params": {
            "scope": scope,
            "targets": [{
                "module": identity.module,
                "id": identity.id,
                "row_key": identity.row_key,
                "grant_id": identity.grant_id,
            }],
        }}),
    )
}

/// The whole-list read that a reply owes: it sends no version.
fn whole_read() -> (Op, Value) {
    (
        Op::PermissionsList,
        json!({"method": "permissions.list_all", "params": {"clientFeatures": ["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions", "permissions-catalog-state", "permissions-went-back", "permissions-sign"]}}),
    )
}

/// Revoke… opens the review and nothing else; choosing a scope asks the
/// gate nothing; the red button sends exactly one removal of every
/// computer, authorized as that removal, closes the review, and its reply
/// owes one whole read and never a second send.
#[test]
fn only_the_red_press_sends_one_removal_of_every_computer() {
    let mut rt = pane(&applied());
    let identity = first_identity(&rt);
    open_by_pointer(&mut rt);
    let (serial, scope, invalidated) = shown(&rt, None).expect("the review opened");
    assert_eq!(scope, RemovalScope::AllComputers, "every computer first");
    assert!(!invalidated);
    let window = rt.state.windows.first_id();
    let body = top(&rt.state, window).unwrap().initial.body.clone();
    assert!(body[0].starts_with("For: "), "{body:?}");
    assert_eq!(
        body[1..],
        [
            "Permission: Hire helpers",
            "Scope: Hire helpers without asking again"
        ]
    );
    for words in body.iter().map(String::as_str).chain([
        TITLE,
        ON_THIS_COMPUTER,
        ON_ALL_COMPUTERS,
        WARNING,
        REVOKE_EVERYWHERE,
    ]) {
        assert!(top_of(&rt, words).is_some(), "{words} is drawn");
    }
    let surface = element(&rt, |e| e.role == "dialog").expect("a dialog");
    assert_eq!(surface.label.as_deref(), Some(TITLE));
    assert!(
        red(&rt).is_some_and(|button| !button.focused),
        "the keyboard doesn't start on the red button"
    );
    // The row's shortcut under the review opens nothing more.
    key(&mut rt, Key::Text("x".into()));
    assert_eq!(shown(&rt, None).map(|(at, ..)| at), Some(serial));
    let all = element(&rt, |e| {
        e.key.as_deref() == Some(choice_key(RemovalScope::AllComputers).as_str())
    })
    .unwrap();
    assert_eq!(all.role, "radio");
    assert!(all.focusable, "a key reaches each scope");
    // Switching away and back asks the gate nothing either.
    for scope in [RemovalScope::ThisComputer, RemovalScope::AllComputers] {
        let rect = rect_of(&rt, &choice_key(scope)).unwrap();
        click(&mut rt, rect);
        settle(&mut rt, 2);
    }
    assert_eq!(shown(&rt, None).map(|(at, ..)| at), Some(serial));
    assert!(
        take_attempted().is_empty(),
        "opening and choosing ask nothing"
    );
    assert!(requests(&rt).is_empty());

    press_red(&mut rt);
    let everywhere = machines(&[MINE, JUNIPER]);
    let operation = shared_revoke_operation(&identity, &everywhere, RemovalScope::AllComputers);
    assert_eq!(operation.kind, "permissions.revoke");
    assert_eq!(operation.choice, "all_computers");
    assert_eq!(take_authorized(), std::slice::from_ref(&operation));
    assert_eq!(take_attempted(), [operation]);
    assert_eq!(requests(&rt), [revoke_request(&identity, "all_computers")]);
    assert!(shown(&rt, None).is_none(), "the review closed on its send");
    assert!(top_of(&rt, SENDING).is_some());
    assert!(
        revoke_control(&rt).is_none(),
        "nothing more while it is sent"
    );

    land(&mut rt, reply("pending"));
    settle(&mut rt, 3);
    assert_eq!(
        requests(&rt),
        [revoke_request(&identity, "all_computers"), whole_read()],
        "one whole read follows the reply, and no second send"
    );
    assert!(
        revoke_control(&rt).is_none(),
        "the read owed lifts it, not the reply"
    );
}

/// This computer alone: chosen by the keyboard, sent by Return on the red
/// button, named by its own machine id, and a repeated Return sends nothing.
#[test]
fn the_keyboard_chooses_this_computer_and_its_return_sends_once() {
    let mut rt = pane(&applied());
    let identity = first_identity(&rt);
    key(&mut rt, Key::Down);
    rt.repeat_key(KeyEvent {
        key: Key::Text("x".into()),
        mods: Mods::default(),
    });
    rt.frame(0.);
    assert!(shown(&rt, None).is_none(), "a repeat opens nothing");
    key(&mut rt, Key::Text("x".into()));
    assert!(shown(&rt, None).is_some(), "the shortcut opens the review");
    let local = choice_key(RemovalScope::ThisComputer);
    rt.update(move |_, tx| tx.focus(local, false));
    rt.frame(0.);
    key(&mut rt, Key::Text(" ".into()));
    settle(&mut rt, 2);
    assert_eq!(
        shown(&rt, None).map(|(_, scope, _)| scope),
        Some(RemovalScope::ThisComputer)
    );
    assert!(top_of(&rt, "Revoke on My Computer").is_some());
    assert!(!warns(&rt), "the warning is for every computer");
    let button = red(&rt).unwrap().key.unwrap();
    rt.update(move |_, tx| tx.focus(button, false));
    rt.frame(0.);
    rt.repeat_key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.);
    assert!(requests(&rt).is_empty(), "a repeated Return sends nothing");
    assert!(take_attempted().is_empty());
    assert_eq!(
        summaries(&mut rt),
        [],
        "opening, choosing or a repeat asked"
    );
    key(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert!(requests(&rt).is_empty(), "a Return sent before its check");
    confirm_last(&mut rt, HERE);
    settle(&mut rt, 2);
    let operation =
        shared_revoke_operation(&identity, &machines(&[MINE]), RemovalScope::ThisComputer);
    assert_eq!(operation.choice, "this_computer");
    assert_eq!(take_authorized(), [operation]);
    assert_eq!(requests(&rt), [revoke_request(&identity, "this_computer")]);
    land(&mut rt, reply("revoked"));
    settle(&mut rt, 3);
    assert_eq!(
        requests(&rt),
        [revoke_request(&identity, "this_computer"), whole_read()]
    );
}

/// Tab stops once at the scopes, on the chosen one. Return there chooses
/// nothing and sends nothing: a person who means the red button must not end
/// up with another scope than the one they saw.
#[test]
fn return_on_a_scope_changes_nothing_and_the_arrows_choose() {
    let mut rt = pane(&applied());
    open_by_pointer(&mut rt);
    let [here, all] = [RemovalScope::ThisComputer, RemovalScope::AllComputers].map(choice_key);
    let scope = |rt: &Runtime<App>| shown(rt, None).map(|(_, scope, _)| scope);
    let focused = |rt: &Runtime<App>| {
        let mut elements = rt.elements().into_iter();
        elements
            .find(|element| element.focused)
            .and_then(|element| element.key)
    };
    let mut stops = Vec::new();
    for _ in 0..8 {
        key(&mut rt, Key::Tab);
        rt.frame(0.);
        stops.extend(focused(&rt));
        if focused(&rt).as_deref() == Some(all.as_str()) {
            break;
        }
    }
    assert_eq!(focused(&rt).as_deref(), Some(all.as_str()));
    assert!(!stops.contains(&here), "one stop for the group: {stops:?}");
    key(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert_eq!(scope(&rt), Some(RemovalScope::AllComputers));
    for (arrow, now, at) in [
        (Key::Up, RemovalScope::ThisComputer, &here),
        (Key::Enter, RemovalScope::ThisComputer, &here),
        (Key::Down, RemovalScope::AllComputers, &all),
    ] {
        key(&mut rt, arrow);
        settle(&mut rt, 2);
        assert_eq!(scope(&rt), Some(now));
        assert_eq!(focused(&rt).as_ref(), Some(at));
    }
    assert_eq!(summaries(&mut rt), []);
    assert!(take_attempted().is_empty() && requests(&rt).is_empty());
}

/// Cancel, Escape and closing send nothing and ask the gate nothing, and
/// the keyboard goes back to the pane.
#[test]
fn cancel_and_escape_send_nothing() {
    let mut rt = pane(&applied());
    open_by_pointer(&mut rt);
    let cancel = rect_of(&rt, CANCEL).expect("Cancel");
    click(&mut rt, cancel);
    settle(&mut rt, 2);
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "the review closed and nothing else opened"
    );
    key(&mut rt, Key::Text("x".into()));
    assert!(
        shown(&rt, None).is_some(),
        "the pane has the keyboard again"
    );
    key(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert!(shown(&rt, None).is_none());
    assert!(take_attempted().is_empty());
    assert!(requests(&rt).is_empty());
}

/// Each change of something the review shows, or of the connection, page
/// or lifetime it holds on, leaves the review saying so with Close alone:
/// it holds nothing, has no red button, and its old press sends nothing.
#[test]
fn a_change_of_any_reviewed_fact_leaves_only_close() {
    let base = applied();
    let grant = "/modules/0/grants/0";
    let computer = "/modules/0/grants/0/fleet/computers";
    type Change = Box<dyn Fn(&mut App)>;
    let edited = |path: String, value: Value| -> Change {
        let mut changed = base.clone();
        changed["version"] = "changed".into();
        *changed.pointer_mut(&path).unwrap() = value;
        Box::new(move |s: &mut App| s.data.apply_permission_inventory(inventory(&changed)))
    };
    let mut third = base.clone();
    third["version"] = "a third computer".into();
    let mut added = third["modules"][0]["grants"][0]["fleet"]["computers"][1].clone();
    added["machine_id"] = "0000000000000000000000000000000c".into();
    added["name"] = "Studio".into();
    third["modules"][0]["grants"][0]["fleet"]["computers"]
        .as_array_mut()
        .unwrap()
        .push(added);
    let cases: Vec<(&str, Change)> = vec![
        (
            "a computer's printed name",
            edited(format!("{computer}/1/name"), "Juniper Two".into()),
        ),
        (
            "what it is for",
            edited(format!("{grant}/subject_label"), "Hire anyone".into()),
        ),
        (
            "this computer's own scope",
            edited(format!("{computer}/0/state"), "refused".into()),
        ),
        (
            "the computers it is removed from",
            Box::new(move |s: &mut App| s.data.apply_permission_inventory(inventory(&third))),
        ),
        (
            "the replacement grant",
            edited(
                format!("{grant}/fleet/record_digest"),
                "f".repeat(64).into(),
            ),
        ),
        (
            "a failed read",
            Box::new(|s: &mut App| {
                s.data
                    .apply_permission_inventory(Err("Approvals didn\u{2019}t answer.".into()));
            }),
        ),
        (
            "a drop and return of the connection",
            Box::new(|s: &mut App| {
                crate::source::connection::connection_changed(
                    &mut s.data,
                    ConnectionState::Dropped,
                );
                crate::source::connection::connection_changed(
                    &mut s.data,
                    ConnectionState::Restored { epoch: 2 },
                );
            }),
        ),
    ];
    for (what, change) in cases {
        let mut rt = pane(&base);
        open_by_pointer(&mut rt);
        let (serial, ..) = shown(&rt, None).unwrap();
        rt.update(move |s, _| change(s));
        settle(&mut rt, 2);
        assert_eq!(
            shown(&rt, None),
            Some((serial, RemovalScope::AllComputers, true)),
            "{what} changes the review"
        );
        assert!(top_of(&rt, INVALIDATED).is_some(), "{what}");
        assert!(rect_of(&rt, CLOSE).is_some(), "{what}: Close is offered");
        assert!(red(&rt).is_none(), "{what}: no red button");
        assert!(top_of(&rt, REVOKE_EVERYWHERE).is_none(), "{what}");
        let window = rt.state.windows.first_id();
        assert!(
            rt.state
                .windows
                .get(window)
                .dialog
                .as_ref()
                .unwrap()
                .held()
                .is_none(),
            "{what}: a changed review holds nothing"
        );
        // The press drawn before the change.
        rt.update(move |s, tx| press(s, serial, 0, tx));
        settle(&mut rt, 2);
        assert!(requests(&rt).is_empty(), "{what}: nothing sent");
        assert!(take_attempted().is_empty(), "{what}: nothing asked");
        let close = element(&rt, |e| e.key.as_deref() == Some(CLOSE)).unwrap();
        assert_eq!(close.label.as_deref(), Some(CLOSE_WORDS));
        click(&mut rt, close.rect);
        settle(&mut rt, 2);
        assert!(shown(&rt, None).is_none(), "{what}: Close closes it");
    }
}

/// A grant that runs out while it is reviewed has nothing left to remove.
#[test]
fn a_grant_that_expires_while_reviewed_changes_the_review() {
    let mut expiring = applied();
    expiring["modules"][0]["grants"][0]["expires_at_ms"] = json!(1_100_000);
    let mut rt = pane(&expiring);
    open_by_pointer(&mut rt);
    assert_eq!(shown(&rt, None).map(|(_, _, changed)| changed), Some(false));
    rt.update(|s, _| s.model.now = 1_100_000);
    settle(&mut rt, 2);
    assert_eq!(shown(&rt, None).map(|(_, _, changed)| changed), Some(true));
    assert!(red(&rt).is_none());
}

/// What the review doesn't show, such as when a computer answered or the
/// revision of its answer, draws again but changes nothing: the press
/// still sends.
#[test]
fn a_change_the_review_does_not_show_keeps_it() {
    let base = applied();
    let mut rt = pane(&base);
    let identity = first_identity(&rt);
    open_by_pointer(&mut rt);
    let mut later = base.clone();
    later["version"] = "later".into();
    let juniper = &mut later["modules"][0]["grants"][0]["fleet"]["computers"][1];
    juniper["result_at_ms"] = json!(1_700_000_000_099_i64);
    juniper["revision"] = json!(8);
    let version = |rt: &Runtime<App>| Shown::version(&rt.state.windows.first().dialog);
    let before = version(&rt);
    rt.update(move |s, _| s.data.apply_permission_inventory(inventory(&later)));
    settle(&mut rt, 2);
    assert_eq!(version(&rt), before, "a review that holds is not written");
    assert_eq!(shown(&rt, None).map(|(_, _, changed)| changed), Some(false));
    press_red(&mut rt);
    assert_eq!(requests(&rt), [revoke_request(&identity, "all_computers")]);
}

/// A press drawn before the scope changed, even away and back, or drawn
/// for another review, sends nothing; the first leaves the review saying
/// it changed.
#[test]
fn a_press_from_an_older_page_or_another_review_sends_nothing() {
    let mut rt = pane(&applied());
    open_by_pointer(&mut rt);
    let (serial, ..) = shown(&rt, None).unwrap();
    rt.update(move |s, tx| press(s, serial + 1, 0, tx));
    rt.frame(0.);
    assert_eq!(
        shown(&rt, None),
        Some((serial, RemovalScope::AllComputers, false)),
        "another review's press is no press here"
    );
    for scope in [RemovalScope::ThisComputer, RemovalScope::AllComputers] {
        let rect = rect_of(&rt, &choice_key(scope)).unwrap();
        click(&mut rt, rect);
        settle(&mut rt, 2);
    }
    assert!(rect_of(&rt, &revoke_key(serial, 2)).is_some());
    rt.update(move |s, tx| press(s, serial, 0, tx));
    settle(&mut rt, 2);
    assert_eq!(
        shown(&rt, None),
        Some((serial, RemovalScope::AllComputers, true))
    );
    assert!(requests(&rt).is_empty());
    assert!(take_attempted().is_empty());
}

/// With the connection down, the press is refused before the gate is
/// asked, and nothing is sent.
#[test]
fn no_connection_refuses_the_press_before_the_gate() {
    let mut rt = pane(&applied());
    rt.update(|s, _| {
        crate::source::connection::connection_changed(&mut s.data, ConnectionState::Dropped);
    });
    settle(&mut rt, 2);
    open_by_pointer(&mut rt);
    assert_eq!(shown(&rt, None).map(|(_, _, changed)| changed), Some(false));
    press_red(&mut rt);
    assert!(take_attempted().is_empty(), "the gate was never asked");
    assert!(requests(&rt).is_empty());
}

#[test]
fn a_removal_that_cannot_be_queued_reserves_no_computers() {
    let mut rt = pane(&applied());
    let identity = first_identity(&rt);
    rt.update(|s, _| {
        crate::source::connection::connection_changed(&mut s.data, ConnectionState::Dropped);
        let grant = s.data.permissions.inventory.as_ref().unwrap().grants[0].clone();
        assert!(!s.revoke_shared_permission(
            &grant,
            RemovalScope::AllComputers,
            machines(&[MINE, JUNIPER]),
        ));
    });
    assert!(requests(&rt).is_empty());
    assert!(!rt.state.data.permission_removals.blocks(&identity));
    assert!(!rt.state.data.permission_removals.unresolved(&identity));
}

/// A refusal keeps nothing: Revoke… comes back at once beside its
/// sentence, after one whole read, and no removal is held for the row.
#[test]
fn a_refusal_retains_nothing() {
    let mut rt = pane(&applied());
    let identity = first_identity(&rt);
    open_by_pointer(&mut rt);
    press_red(&mut rt);
    land(&mut rt, reply("scope_unsupported"));
    settle(&mut rt, 3);
    let refused = "This service can\u{2019}t remove the permission for the selected computers.";
    assert!(top_of(&rt, refused).is_some());
    assert!(!rt.state.data.permission_removals.blocks(&identity));
    assert!(!rt.state.data.permission_removals.unresolved(&identity));
    assert_eq!(
        requests(&rt),
        [revoke_request(&identity, "all_computers"), whole_read()]
    );
    key(&mut rt, Key::Text("x".into()));
    assert!(shown(&rt, None).is_some(), "a fresh review opens");
    assert!(
        top_of(&rt, refused).is_none(),
        "a new review ends the sentence"
    );
}

/// A lost reply blocks Revoke… until a whole read begun after the loss
/// lists the same row with no removal; the outcome stays unconfirmed.
#[test]
fn a_lost_reply_blocks_until_the_read_after_it() {
    let base = applied();
    let mut rt = pane(&base);
    let identity = first_identity(&rt);
    open_by_pointer(&mut rt);
    press_red(&mut rt);
    land(
        &mut rt,
        Err(CallError::OutcomeUnknown("the call timed out".into())),
    );
    settle(&mut rt, 3);
    assert!(top_of(&rt, NOT_CONFIRMED).is_some());
    key(&mut rt, Key::Text("x".into()));
    assert!(shown(&rt, None).is_none(), "no review before the read");
    assert_eq!(
        requests(&rt),
        [revoke_request(&identity, "all_computers"), whole_read()]
    );
    land(&mut rt, whole(&base));
    settle(&mut rt, 3);
    assert!(
        revoke_control(&rt).is_some(),
        "the read after the loss lifts it"
    );
    assert!(top_of(&rt, NOT_CONFIRMED).is_some(), "still unconfirmed");
    assert_eq!(requests(&rt).len(), 2, "nothing is sent again");
}

/// Two windows over the same list, the main one holding the keyboard.
fn two_panes() -> (Runtime<App>, String) {
    let (mut rt, b) = two_windows();
    let reply = applied();
    rt.update(move |s, tx| {
        hold(s, &reply);
        crate::pane_outside(s, Component::Permissions);
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
    });
    let page = rt.state.windows.get(None::<&str>).pages.shown.clone();
    in_window(&mut rt, &b, |s, tx| {
        s.open_view(&page, tx);
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);
    rt.with_window(&b, |window| settle(window, 3))
        .expect("window B is open");
    take_attempted();
    take_authorized();
    take_raised();
    (rt, b)
}

/// Whatever the system answers when asked to bring the window holding the
/// review forward, opening the same review from another window opens
/// nothing there and never moves it; the press in the holding window
/// still sends.
#[test]
fn a_second_windows_review_brings_the_holder_forward_and_never_moves_it() {
    for activation in [
        Activation::Activated,
        Activation::Requested,
        Activation::Unsupported,
        Activation::Unavailable,
        Activation::Denied,
    ] {
        let (mut rt, b) = two_panes();
        let identity = first_identity(&rt);
        let opening = identity.clone();
        rt.update(move |s, tx| open(s, 2, None, &opening, tx));
        settle(&mut rt, 2);
        let (serial, ..) = shown(&rt, None).expect("the main window reviews it");
        answer_raises(activation);
        let opening = identity.clone();
        in_window(&mut rt, &b, move |s, tx| open(s, 2, None, &opening, tx));
        assert_eq!(take_raised(), ["main"], "{activation:?}");
        assert!(shown(&rt, Some(b.as_str())).is_none(), "{activation:?}");
        assert_eq!(
            shown(&rt, None),
            Some((serial, RemovalScope::AllComputers, false)),
            "{activation:?}: the review stays where it is"
        );
        assert!(take_attempted().is_empty());
        rt.update(|s, tx| {
            *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        });
        press_red(&mut rt);
        assert_eq!(
            requests(&rt),
            [revoke_request(&identity, "all_computers")],
            "{activation:?}"
        );
        let expected: Vec<Operation> = vec![shared_revoke_operation(
            &identity,
            &machines(&[MINE, JUNIPER]),
            RemovalScope::AllComputers,
        )];
        assert_eq!(take_authorized(), expected, "{activation:?}");
    }
}

/// Once the main window's review changed, it holds nothing: the second
/// window reviews the row that replaced it while the first keeps its
/// Close-only review, and closing that leaves the second's alone. A fresh
/// review there starts on every computer again.
#[test]
fn a_changed_review_lets_another_window_review_the_replacement() {
    let (mut rt, b) = two_panes();
    let identity = first_identity(&rt);
    let opening = identity.clone();
    rt.update(move |s, tx| open(s, 2, None, &opening, tx));
    settle(&mut rt, 2);
    let (old, ..) = shown(&rt, None).unwrap();
    let mut replaced = applied();
    replaced["version"] = "replaced".into();
    replaced["modules"][0]["grants"][0]["fleet"]["record_digest"] = json!("f".repeat(64));
    rt.update(move |s, _| s.data.apply_permission_inventory(inventory(&replaced)));
    settle(&mut rt, 2);
    assert_eq!(shown(&rt, None).map(|(_, _, changed)| changed), Some(true));
    let replacement = first_identity(&rt);
    assert_ne!(replacement, identity);
    assert_eq!(replacement.module, identity.module);
    assert_eq!(replacement.id, identity.id);

    let opening = replacement.clone();
    in_window(&mut rt, &b, move |s, tx| open(s, 2, None, &opening, tx));
    assert!(take_raised().is_empty(), "nothing holds it elsewhere");
    let (new, scope, changed) = shown(&rt, Some(b.as_str())).expect("B reviews the replacement");
    assert_ne!(new, old);
    assert_eq!(scope, RemovalScope::AllComputers);
    assert!(!changed);
    assert_eq!(
        shown(&rt, None).map(|(at, _, changed)| (at, changed)),
        Some((old, true))
    );

    rt.update(crate::dialog::close);
    settle(&mut rt, 2);
    assert!(shown(&rt, None).is_none());
    assert_eq!(
        shown(&rt, Some(b.as_str())),
        Some((new, RemovalScope::AllComputers, false)),
        "closing the old review leaves B's"
    );
    in_window(&mut rt, &b, |s, tx| {
        choose(s, new, RemovalScope::ThisComputer, tx)
    });
    assert_eq!(
        shown(&rt, Some(b.as_str())).map(|(_, scope, _)| scope),
        Some(RemovalScope::ThisComputer)
    );
    // The choice made there is asked about before it closes.
    in_window(&mut rt, &b, crate::dialog::close);
    assert!(shown(&rt, Some(b.as_str())).is_some());
    in_window(&mut rt, &b, crate::dialog::close_now);
    let opening = replacement.clone();
    in_window(&mut rt, &b, move |s, tx| open(s, 2, None, &opening, tx));
    assert_eq!(
        shown(&rt, Some(b.as_str())).map(|(_, scope, _)| scope),
        Some(RemovalScope::AllComputers),
        "a fresh review starts on every computer"
    );
    assert!(take_attempted().is_empty());
    assert!(requests(&rt).is_empty());
}

/// The design sample draws pictures of the person's fleet and never sends:
/// its press is refused before the gate is asked.
#[test]
fn a_sample_window_sends_nothing() {
    let mut rt = pane(&applied());
    open_by_pointer(&mut rt);
    rt.update(|s, _| s.model.source = Source::Sample);
    rt.update(|s, tx| {
        let window = s.windows.id_of(tx.window_key());
        let Some(opened) = top(s, window) else {
            return;
        };
        let (serial, page) = (opened.serial, opened.page);
        press(s, serial, page, tx);
    });
    settle(&mut rt, 2);
    assert!(take_attempted().is_empty());
    assert!(requests(&rt).is_empty());
}

/// Long words in every place a name or a title goes stay inside the
/// review, and the red button stays in sight.
#[test]
fn long_words_stay_inside_the_review() {
    let mut long = applied();
    let row = &mut long["modules"][0]["grants"][0];
    row["subject_label"] = json!("https://".to_owned() + &"subject".repeat(40));
    row["scope_label"] = json!("scope".repeat(60));
    row["fleet"]["computers"][1]["name"] = json!("Juniper".repeat(30));
    row["fleet"]["computers"][0]["name"] = json!("Mine".repeat(40));
    let mut rt = pane(&long);
    open_by_pointer(&mut rt);
    for scope in [RemovalScope::AllComputers, RemovalScope::ThisComputer] {
        let rect = rect_of(&rt, &choice_key(scope)).unwrap();
        click(&mut rt, rect);
        settle(&mut rt, 2);
        let surface = element(&rt, |e| e.role == "dialog").expect("the review");
        let [x, _, w, _] = surface.rect;
        for drawn in rt.elements().into_iter().filter(|e| !e.exiting) {
            let inside = drawn.rect[0] >= x - 0.5 && drawn.rect[0] + drawn.rect[2] <= x + w + 0.5;
            let in_review = drawn.path.contains(crate::dialog::SURFACE);
            assert!(
                !in_review || inside,
                "{scope:?}: {:?} {:?} runs out of the review",
                drawn.key,
                drawn.text
            );
        }
        let button = red(&rt).expect("the red button");
        assert!(button.rect[0] >= x && button.rect[0] + button.rect[2] <= x + w);
    }
}

/// A change from the connection that lands `reply` as a list read.
fn lands(reply: Value) -> impl FnOnce(&mut crate::source::Data) + Send + 'static {
    move |data| data.apply_permission_inventory(inventory(&reply))
}

/// [`applied`] under the inventory version `version`, as `edit` leaves it.
fn applied_as(version: &str, edit: impl FnOnce(&mut Value)) -> Value {
    let mut reply = applied();
    reply["version"] = version.into();
    edit(&mut reply);
    reply
}

/// A screen reader's press on the review's red button binds the review it
/// was drawn in: that review, at that scope change, on top of its window,
/// reading as it did. A scope changed and changed back, a computer renamed
/// and renamed back or added and taken away by two reads before the next
/// poll, the holder renamed and renamed back the same way, another review
/// in its place or a dialog over it ends the check silently. The same list
/// again, a change the review doesn't show, another agent renamed, or the
/// keyboard moving within the review leave it to finish.
#[test]
fn a_shared_revoke_check_holds_only_while_the_same_review_does() {
    use crate::panes::permissions::tests::{HOLDER, name_agents, rename_agent};
    use alfonso_core::panes::words::{Body, Mark, Page, Words};
    use rune::accesskit::Action;

    let computers = "/modules/0/grants/0/fleet/computers";
    for case in [
        "scope away and back",
        "computer renamed and back",
        "computer added and removed",
        "holder renamed and back",
        "another review",
        "covered",
        "same list again",
        "an answer's time",
        "another agent renamed",
        "focus moves",
    ] {
        let mut rt = pane(&applied());
        let _link = connect(&mut rt);
        rt.update(|s, _| declare_revoke_all(s));
        name_agents(&mut rt, &[(HOLDER, "Dana"), ("agent-other", "Riley")]);
        let identity = first_identity(&rt);
        open_by_pointer(&mut rt);
        assert!(
            top(&rt.state, rt.state.windows.first_id())
                .unwrap()
                .initial
                .body[0]
                .contains("Dana"),
            "{case}: the review names its holder"
        );
        let (serial, ..) = shown(&rt, None).unwrap();
        let button = red(&rt).unwrap().key.unwrap();
        assert!(rt.accessibility_action(&button, Action::Click, None));
        rt.frame(0.);
        assert_eq!(
            summaries(&mut rt),
            [(EVERYWHERE.to_owned(), false)],
            "{case}"
        );
        match case {
            "scope away and back" => rt.update(move |s, tx| {
                choose(s, serial, RemovalScope::ThisComputer, tx);
                choose(s, serial, RemovalScope::AllComputers, tx);
            }),
            "computer renamed and back" => {
                let renamed = applied_as("renamed", |reply| {
                    *reply.pointer_mut(&format!("{computers}/1/name")).unwrap() = "Alder".into();
                });
                queue(&rt, lands(renamed));
                queue(&rt, lands(applied_as("named again", |_| {})));
            }
            "computer added and removed" => {
                let third = applied_as("a third computer", |reply| {
                    let list = reply
                        .pointer_mut(computers)
                        .unwrap()
                        .as_array_mut()
                        .unwrap();
                    let mut added = list[1].clone();
                    added["machine_id"] = "0000000000000000000000000000000c".into();
                    added["name"] = "Studio".into();
                    list.push(added);
                });
                queue(&rt, lands(third));
                queue(&rt, lands(applied_as("two again", |_| {})));
            }
            "holder renamed and back" => {
                rename_agent(&rt, HOLDER, "Interim name");
                rename_agent(&rt, HOLDER, "Dana");
            }
            "another review" => {
                let opening = identity.clone();
                rt.update(move |s, tx| {
                    crate::dialog::close(s, tx);
                    open(s, 2, None, &opening, tx);
                });
            }
            "covered" => rt.update(|s, tx| {
                let page = Page {
                    mark: Mark::Notice,
                    title: "A notice".into(),
                    time: String::new(),
                    woke: None,
                    reason: None,
                    body: Body::Text(Words::whole("Reading a notice.")),
                    origin: Default::default(),
                };
                crate::dialog::words::open(s, page.into(), None, tx);
            }),
            "same list again" => {
                queue(&rt, lands(applied_as("again", |_| {})));
                queue(&rt, lands(applied_as("again and again", |_| {})));
            }
            "an answer's time" => queue(
                &rt,
                lands(applied_as("later", |reply| {
                    let juniper = reply.pointer_mut(&format!("{computers}/1")).unwrap();
                    juniper["result_at_ms"] = json!(1_700_000_000_099_i64);
                    juniper["revision"] = json!(8);
                })),
            ),
            "another agent renamed" => rename_agent(&rt, "agent-other", "Interim name"),
            _ => {
                let here = choice_key(RemovalScope::ThisComputer);
                rt.update(move |_, tx| tx.focus(here, false));
            }
        }
        rt.frame(0.);
        let ends = !matches!(
            case,
            "same list again" | "an answer's time" | "another agent renamed" | "focus moves"
        );
        let asked = &crate::panes::permissions::tests::recorder(&mut rt).asks[0];
        assert_eq!(asked.cancelled(), ends, "{case}");
        assert_eq!(answer(&mut rt, 0, confirmed()), !ends, "{case}");
        settle(&mut rt, 4);
        if ends {
            assert!(requests(&rt).is_empty(), "{case} sent");
            assert_eq!(take_authorized(), [], "{case}");
            assert_eq!(admitted(&mut rt), [], "{case}");
        } else {
            assert_eq!(
                requests(&rt),
                [revoke_request(&identity, "all_computers")],
                "{case}"
            );
            let everywhere = machines(&[MINE, JUNIPER]);
            assert_eq!(
                take_authorized(),
                [shared_revoke_operation(
                    &identity,
                    &everywhere,
                    RemovalScope::AllComputers
                )],
                "{case}"
            );
            assert_eq!(admitted(&mut rt), [Press::Assistive], "{case}");
            assert!(shown(&rt, None).is_none(), "{case}: the review stayed open");
        }
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

/// The person's own press on the red button while a screen reader's check
/// for it waits ends that check first and is the only removal; the check's
/// answer, when it comes, finds nothing waiting.
#[test]
fn a_direct_press_on_the_red_button_ends_its_waiting_check() {
    use rune::accesskit::Action;

    let mut rt = pane(&applied());
    let identity = first_identity(&rt);
    open_by_pointer(&mut rt);
    let button = red(&rt).unwrap().key.unwrap();
    assert!(rt.accessibility_action(&button, Action::Click, None));
    rt.frame(0.);
    assert_eq!(summaries(&mut rt), [(EVERYWHERE.to_owned(), false)]);
    press_red(&mut rt);
    assert!(crate::panes::permissions::tests::recorder(&mut rt).asks[0].cancelled());
    assert_eq!(admitted(&mut rt), [Press::Direct]);
    assert_eq!(requests(&rt), [revoke_request(&identity, "all_computers")]);
    assert!(shown(&rt, None).is_none(), "the review closed on its send");
    assert!(!answer(&mut rt, 0, confirmed()));
    settle(&mut rt, 6);
    assert_eq!(requests(&rt), [revoke_request(&identity, "all_computers")]);
    assert_eq!(take_authorized().len(), 1);
    assert_eq!(admitted(&mut rt), []);
    assert_eq!(spoken(&mut rt), []);
}

/// A shared permission of a module that can't be reached, which the list
/// gives as it was last read (a list made up from the recorded row, as no
/// recording gives one yet), is removed through the same review: one
/// request, the same as ever, and the row then waits.
#[test]
fn a_shared_row_as_last_read_is_removed_through_its_review() {
    let mut away = applied();
    let grants = away["modules"][0]["grants"].take();
    away["modules"][0]["status"] = "unreachable".into();
    away["modules"][0]["last_read"] = json!({"read_at_ms": 1_000_000, "grants": grants});
    let identity = first_identity(&pane(&applied()));
    let mut rt = pane(&away);
    open_by_pointer(&mut rt);
    let (_, scope, invalidated) = shown(&rt, None).expect("the review opened");
    assert_eq!((scope, invalidated), (RemovalScope::AllComputers, false));
    press_red(&mut rt);
    let sent = revoke_request(&identity, "all_computers");
    assert_eq!(requests(&rt), std::slice::from_ref(&sent));
    land(
        &mut rt,
        Ok(serde_json::to_vec(&json!({"result": {"results": [{
            "module": identity.module, "id": identity.id, "row_key": identity.row_key,
            "outcome": "pending",
        }]}}))
        .unwrap()),
    );
    assert_eq!(requests(&rt), [sent, whole_read()]);
    land(&mut rt, whole(&away));
    settle(&mut rt, 2);
    assert!(top_of(&rt, "Revoke pending").is_some());
    assert!(revoke_control(&rt).is_none(), "nothing removes it twice");
}
