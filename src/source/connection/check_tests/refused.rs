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

fn turned_away() -> Script {
    Script::new(neither(), launch("index_missing"))
}

#[test]
fn an_unrecognised_copy_keeps_its_workspace_when_modules_answer() {
    let daemon = Daemon::start(turned_away());
    let (live, _, _) = live(daemon.file(), ELSEWHERE, DEFAULT_CALL_TIMEOUT);
    let mut rt = window(live);
    frames_until(&mut rt, "the workspace", |s| s.data.link.is_connected());
    ask(&mut rt, SECOND);
    assert!(rt.state.data.copy_refused.is_none());
    assert!(!stands(&rt));

    daemon.held().script.launch = launch("ready_release");
    daemon.end_connections();
    frames_until(&mut rt, "the installed copy is ready", |s| {
        *s.data.link == Link::Recovery(Recovery::Installed)
    });
    assert!(rt.state.data.copy_refused.is_none());
}

#[test]
fn an_unrecognised_copy_with_one_route_refusal_waits_for_a_new_links_answer() {
    let mut script = turned_away();
    script.refuse_route = first_alone;
    let daemon = Daemon::start(script);
    let (live, _, _) = live(daemon.file(), ELSEWHERE, DEFAULT_CALL_TIMEOUT);
    let mut rt = window(live);
    frames_until(&mut rt, "one module turned this copy away", |s| {
        s.data.copy_refused.is_some()
    });
    assert_eq!(
        rt.state
            .data
            .copy_refused
            .as_ref()
            .unwrap()
            .notice(false)
            .command,
        Some("ck app open alfonso")
    );

    {
        let mut held = daemon.held();
        held.script.refuse_route = |_| None;
        held.script.module_reply = |_| Some(Reply::Never);
    }
    daemon.end_connections();
    frames_until(&mut rt, "the replacement link", |s| {
        s.data.sign_ins_transport_epoch == Some(2)
    });
    pass(&mut rt, 0.);
    assert!(stands(&rt), "no module has answered over the replacement");
    assert!(rt.state.live.as_ref().unwrap().consumer.asking());

    daemon.held().script.module_reply = |_| None;
    ask(&mut rt, SECOND);
    frames_until(&mut rt, "an ordinary module answer", |s| {
        s.data.copy_refused.is_none()
    });
    assert!(!rt.state.live.as_ref().unwrap().consumer.asking());
    assert!(rt.state.data.link.is_connected());
}

#[test]
#[cfg(not(target_os = "macos"))]
fn unfinished_recognition_then_a_module_refusal_keeps_both_writes_until_recognition() {
    let mut script = Script::new(unfinished(), launch("index_missing"));
    // Module reads can still answer, so the unfinished check lets writes go
    // before recognition learns what the service says about this copy.
    script.module_reply = |op| {
        matches!(op, CHAT_SEND | ROOM_POST).then_some(Reply::Refuse("operator_carrier_required"))
    };
    let daemon = Daemon::start(script);
    let (live, _, _) = live(daemon.file(), ELSEWHERE, DEFAULT_CALL_TIMEOUT);
    let mut rt = window(live);
    frames_until(&mut rt, "the workspace", |s| s.data.link.is_connected());
    assert!(rt.state.data.copy_refused.is_none());
    assert!(daemon.held().requests(DESCRIBE).len() >= LOOKED_AT_MOST);

    pass(&mut rt, 6.);
    let waiting = |s: &App| {
        matches!(s.data.outbox.get("message-1").unwrap().state,
            outbox::SendState::TryLater(ref reason) if reason.contains("reach"))
            && s.data
                .room_writes
                .saved_posts()
                .get(ROOM)
                .is_some_and(|posts| {
                    posts[0].state == rooms::SavedState::Waiting
                        && posts[0]
                            .reason
                            .as_ref()
                            .is_some_and(|reason| reason.contains("reach"))
                })
    };
    frames_until(
        &mut rt,
        "both writes waiting after the module refusals",
        waiting,
    );
    assert!(
        rt.state.data.copy_refused.is_none(),
        "the check is unfinished"
    );

    daemon.held().script.describe = neither();
    frames_until(&mut rt, "the unrecognised copy notice", |s| {
        s.data.copy_refused.is_some()
    });
    let refusal = rt.state.data.copy_refused.as_ref().unwrap().notice(false);
    assert_eq!(
        refusal.line,
        "CortexKit doesn’t recognise this copy. Close Alfonso, then open it in a terminal with:"
    );
    assert_eq!(refusal.command, Some("ck app open alfonso"));
    let ids = |op, key: &str| {
        daemon
            .held()
            .requests(op)
            .iter()
            .map(|body| body["params"][key].clone())
            .collect::<Vec<_>>()
    };
    for _ in 0..4 {
        pass(&mut rt, 6.);
    }
    assert_eq!(ids(CHAT_SEND, "clientMessageId"), ["message-1"]);
    assert_eq!(ids(ROOM_POST, "sendId"), ["post-1"]);

    {
        let mut held = daemon.held();
        held.script.describe = recognised();
        held.script.module_reply = |_| None;
    }
    frames_until(&mut rt, "recognition takes away the notice", |s| {
        s.data.recognised && s.data.copy_refused.is_none()
    });
    frames_until(
        &mut rt,
        "the chat message is accepted under its first id",
        |s| {
            s.data
                .outbox
                .get("message-1")
                .is_some_and(|sent| sent.state == outbox::SendState::Taken)
        },
    );
    frames_until(&mut rt, "the room post is accepted", |s| {
        s.data.room_writes.saved_posts().is_empty()
    });
    for _ in 0..4 {
        pass(&mut rt, 6.);
    }
    assert_eq!(
        ids(CHAT_SEND, "clientMessageId"),
        ["message-1", "message-1"]
    );
    assert_eq!(ids(ROOM_POST, "sendId"), ["post-1", "post-1"]);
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
