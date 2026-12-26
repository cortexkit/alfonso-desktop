//! A copy of Alfonso the service lets connect and then refuses on every
//! route: from the refusals to the window's notice, and from Check again to
//! the workspace.

use super::*;
use crate::module_health::copy_refused::{PRIMARY, REFUSED, RELEASED};
use crate::screen_tests::{keyboard_at, rect_of};
use crate::state::App;
use alfonso_core::wire::conn::Conn;
use alfonso_core::wire::{Op, call_options};
use rune::{Key, KeyEvent, Mods};

const ROUTE: &str = "route.open";
/// Two reads that go to different modules.
const FIRST: Op = Op::AgentFleetIdentityWatch;
const SECOND: Op = Op::CoreAsksPending;

fn refuses(_: &str) -> Option<Value> {
    Some(json!({"code": "operator_carrier_required", "message": RELEASED}))
}

/// Only the first module refuses, and no other runs.
fn first_alone(module: &str) -> Option<Value> {
    if module == FIRST.module() {
        refuses(module)
    } else {
        Some(json!({"code": "module_removed", "message": "It was removed."}))
    }
}

/// A connection to `daemon`, which names no app when asked who this is, as for
/// a released copy it doesn't accept.
fn opened(refuse_route: fn(&str) -> Option<Value>) -> (Daemon, rune::Runtime<App>) {
    let mut script = Script::new(neither(), Reply::Never);
    script.refuse_route = refuse_route;
    let daemon = Daemon::start(script);
    let (live, _, _) = live(daemon.file(), MAC, DEFAULT_CALL_TIMEOUT);
    let mut rt = window(live);
    frames_until(&mut rt, "the link", |s| s.data.link.is_connected());
    (daemon, rt)
}

/// Asks `op`'s module something over the app's connection, and lets the
/// window take in what that showed.
fn ask(rt: &mut rune::Runtime<App>, op: Op) {
    let live = rt.state.live.as_ref().unwrap();
    let conn = Conn::Here(live.document_consumer().unwrap());
    let answer =
        live.document_task(async move { conn.call(op, &json!({}), call_options()).await.is_err() });
    assert!(answer.recv_timeout(LIMIT).expect("an answer"), "{op:?}");
    pass(rt, 0.);
    pass(rt, 0.);
}

fn stands(rt: &rune::Runtime<App>) -> bool {
    rect_of(rt, REFUSED).is_some()
}

fn press(rt: &mut rune::Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    pass(rt, 0.);
}

#[test]
fn the_notice_comes_with_the_second_modules_refusal_and_not_with_one_alone() {
    let (daemon, mut rt) = opened(first_alone);
    assert_ne!(FIRST.module(), SECOND.module());
    ask(&mut rt, FIRST);
    ask(&mut rt, FIRST);
    ask(&mut rt, SECOND);
    assert!(rt.state.data.copy_refused.is_none());
    assert!(!stands(&rt), "one module refused by itself");

    daemon.held().script.refuse_route = refuses;
    ask(&mut rt, SECOND);
    assert!(stands(&rt));
}

#[test]
fn check_again_connects_anew_and_the_notice_goes_when_a_route_opens() {
    let (daemon, mut rt) = opened(refuses);
    // The app's own first reads are enough.
    frames_until(&mut rt, "the notice", |s| s.data.copy_refused.is_some());
    pass(&mut rt, 0.);
    assert!(stands(&rt));
    assert_eq!(daemon.held().connections.len(), 1);

    for _ in 0..100 {
        press(&mut rt, Key::Tab);
        if keyboard_at(&rt).as_deref() == Some(PRIMARY) {
            break;
        }
    }
    assert_eq!(keyboard_at(&rt).as_deref(), Some(PRIMARY));
    // The daemon can't answer while the test holds its state, so the check
    // stays under way. The button takes no second press meanwhile, and keeps
    // the keyboard.
    let held = daemon.held();
    for _ in 0..2 {
        press(&mut rt, Key::Enter);
        assert!(*rt.state.data.trying_link);
        assert_eq!(keyboard_at(&rt).as_deref(), Some(PRIMARY));
    }
    drop(held);
    frames_until(&mut rt, "the check's end", |s| !*s.data.trying_link);
    pass(&mut rt, 0.);
    assert!(stands(&rt), "the service refuses the new connection too");
    assert_eq!(keyboard_at(&rt).as_deref(), Some(PRIMARY));
    {
        let held = daemon.held();
        assert_eq!(held.connections.len(), 2);
        let asked = held.connections[1].asked.iter();
        let routes = asked.filter(|body| operation(body) == ROUTE).count();
        assert!(routes >= 2, "both modules are asked again: {routes}");
    }

    daemon.held().script.refuse_route = |_| None;
    press(&mut rt, Key::Enter);
    // The old connection may open a route before it is closed for the new one.
    frames_until(&mut rt, "a route that opens on a new connection", |s| {
        s.data.copy_refused.is_none() && daemon.held().connections.len() > 2
    });
    pass(&mut rt, 0.);
    assert!(!stands(&rt));
    assert_eq!(daemon.held().connections.len(), 3);
}

/// The service came back by itself, as after its own update, and accepts this
/// copy now.
#[test]
fn the_notice_goes_by_itself_once_a_newer_connection_opens_a_route() {
    let (daemon, mut rt) = opened(refuses);
    frames_until(&mut rt, "the notice", |s| s.data.copy_refused.is_some());
    daemon.held().script.refuse_route = |_| None;
    daemon.end_connections();
    frames_until(&mut rt, "a route that opens", |s| {
        s.data.copy_refused.is_none()
    });
}

/// A window that only draws pictures of the live app leaves its connection
/// alone.
#[test]
fn check_again_in_a_window_that_only_looks_changes_nothing() {
    let (daemon, mut rt) = opened(refuses);
    frames_until(&mut rt, "the notice", |s| s.data.copy_refused.is_some());
    rt.update(|s, tx| {
        s.windows.first_mut().gate.look_only();
        tx.focus(PRIMARY, true);
    });
    pass(&mut rt, 0.);
    press(&mut rt, Key::Enter);
    assert!(!*rt.state.data.trying_link);
    assert_eq!(daemon.held().connections.len(), 1);
}

/// The client makes a broken connection anew by itself, and Try now has it do
/// so at once.
#[test]
fn try_now_makes_a_connection_that_broke_anew() {
    use crate::module_health::no_link::{NO_LINK, TRY_NOW};
    let (daemon, mut rt) = opened(|_| None);
    rt.update(|s, _| s.data.health.connection_changed(ConnectionState::Dropped));
    for seconds in [0., 2., 15., 0.] {
        pass(&mut rt, seconds);
    }
    assert!(rect_of(&rt, NO_LINK).is_some());
    assert_eq!(keyboard_at(&rt).as_deref(), Some(TRY_NOW));
    let before = daemon.held().connections.len();
    // The frame that takes the key also takes in what arrived, and no module
    // has to be asked first, since none refused this copy. So the new
    // connection may stand by the end of that frame, and the mark that one is
    // being made be gone again.
    let marked = Shown::version(&rt.state.data.trying_link);
    press(&mut rt, Key::Enter);
    assert_ne!(Shown::version(&rt.state.data.trying_link), marked);
    frames_until(&mut rt, "the connection made anew", |s| {
        !*s.data.trying_link
            && !s.data.health.link_dropped()
            && daemon.held().connections.len() > before
    });
    pass(&mut rt, 0.);
    assert_eq!(daemon.held().connections.len(), before + 1);
    assert!(rect_of(&rt, NO_LINK).is_none());
}
