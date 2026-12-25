//! Window tests for the Catalog's review of a flow whose one reference needs
//! two addresses on the same MCP server and Notion: each address drawn as its
//! own row; a press on team B's
//! Sign in… sending one start for that very address through the window's
//! gate, by pointer or by Return on the focused button; Return on Install
//! still installing; and the presses that must send nothing: one delivered
//! after its row changed, for an address the review doesn't name, after the
//! review closed, after the vault's route went, in a window a script drives,
//! a held Return, a second click, and another window's address while a
//! sign-in is open. Each zero is paired with a press that does send, so it
//! fails for its own reason. Replies are the vault's recorded ones
//! (`desktop-mcp-signin-v1`), moved to the review's addresses, and the
//! catalog's route is a stand-in that writes nothing.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

use alfonso_core::connect::{self, End, Need};
use alfonso_core::gate::Gate;
use alfonso_core::sign_ins::state::{Effect, WriteBody, WriteId, WriteKind};
use alfonso_core::wire::Op;
use alfonso_core::wire::login::server;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use crate::panes::sign_ins::route::{self, Arrival};
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use crate::shown::Shown;
use crate::state::App;

const TEAM_A: &str = "https://Mcp.example.com/team-a";
const TEAM_B: &str = "https://Mcp.example.com/team-b";
const TEAM_C: &str = "https://Mcp.example.com/team-c";
/// The reference the tagged two-address review keeps its needs under.
const REVIEW_REF: &str = "11111111111111111111111111111111";
const SCENE: &str = "catalog-review-mcp-addresses";
const B: &str = "b";

thread_local! {
    /// Every write the vault's state asked for, by kind, as its request reads.
    static WRITES: RefCell<Vec<(WriteId, WriteKind, Value)>> = const { RefCell::new(Vec::new()) };
    /// The describes the rows' poll would have sent, taken out of the state.
    static READS: RefCell<Vec<connect::DescribeRead>> = const { RefCell::new(Vec::new()) };
}

fn record(effect: Effect) {
    if let Effect::Write { id, kind, body } = effect {
        let bytes = match body {
            WriteBody::Plain((_, _, body)) => body,
            WriteBody::Secret((_, _, body)) => body.as_ref().to_vec(),
            WriteBody::Key((_, _, body)) => body.as_ref().to_vec(),
        };
        WRITES.with_borrow_mut(|writes| {
            writes.push((id, kind, serde_json::from_slice(&bytes).unwrap()));
        });
    }
}

fn starts() -> Vec<(WriteId, Value)> {
    WRITES.with_borrow(|writes| {
        writes
            .iter()
            .filter(|(_, kind, _)| *kind == WriteKind::Start)
            .map(|(id, _, body)| (*id, body.clone()))
            .collect()
    })
}

/// The vault's writes of any kind but a sign-in's start.
fn other_writes() -> Vec<WriteKind> {
    WRITES.with_borrow(|writes| {
        writes
            .iter()
            .map(|(_, kind, _)| *kind)
            .filter(|kind| *kind != WriteKind::Start)
            .collect()
    })
}

/// The one `login.start` a press on `address`'s Sign in… sends: the generic
/// provider, the exact address and the id the vault's rule gives it.
fn start_for(address: &str) -> Value {
    json!({"method": "login.start", "params": {
        "provider": "mcp",
        "resource": address,
        "id": server::new_id(address).unwrap(),
        "replace": false,
    }})
}

fn server_need(address: &str) -> Need {
    Need {
        provider: server::PROVIDER.into(),
        connect_ref: REVIEW_REF.into(),
        resource: Some(address.into()),
    }
}

fn notion() -> Need {
    Need {
        provider: "notion".into(),
        connect_ref: REVIEW_REF.into(),
        resource: None,
    }
}

fn recorded(case: &str) -> Value {
    let cases: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/desktop-mcp-signin-v1/cases.json"
    ))
    .unwrap();
    serde_json::from_str(
        cases["cases"][case]["replies"][0]["body_utf8"]
            .as_str()
            .unwrap(),
    )
    .unwrap()
}

/// The vault's recorded describe of two paths on one host, its entries
/// moved to `answers` in their recorded shape, with Notion connected.
fn answer(answers: &[(&str, bool)]) -> Vec<u8> {
    let mut body = recorded("describe_stored_resources");
    let shape = |connected: bool| {
        body["result"]["resources"]
            .as_object()
            .unwrap()
            .values()
            .find(|entry| entry["connected"] == json!(connected))
            .unwrap()
            .clone()
    };
    let resources: serde_json::Map<_, _> = answers
        .iter()
        .map(|(address, connected)| ((*address).to_owned(), shape(*connected)))
        .collect();
    body["result"]["resources"] = resources.into();
    body["result"]["providers"]["notion"] =
        json!({"connected": true, "display_name": "Notion", "mode": "browser"});
    serde_json::to_vec(&body).unwrap()
}

/// Gives the open cards' rows the vault's `body` about their addresses, as
/// a fresh describe would.
fn answered(s: &mut App, body: &[u8]) {
    let needs = super::open_needs(s);
    let state = &mut *s.panes.sign_ins;
    let notices = state.vault.inventory_notices();
    state.connect.describe.forget();
    let read = state
        .connect
        .describe
        .want(&needs, notices, true)
        .expect("the rows' addresses are asked about");
    state.connect.describe.reply(read.id, Ok(body));
}

fn wait(rt: &mut Runtime<App>, reason: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if ready(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(ready(rt), "{reason}");
}

fn button(address: &str) -> String {
    super::button_key(&server_need(address))
}

fn count(rt: &Runtime<App>, words: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
        .count()
}

/// The two-address review open in a settled window of 1280 by 800 points,
/// one of the reference sizes, its starts recorded instead of sent.
fn window() -> Runtime<App> {
    WRITES.with_borrow_mut(Vec::clear);
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(name, _)| *name == SCENE)
        .unwrap_or_else(|| panic!("no scene {SCENE}"))
        .1;
    let mut rt = window_of((1280., 800.));
    rt.update(move |s, _| {
        show(s);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    wait(&mut rt, "team B's row offers Sign in", |rt| {
        rect_of(rt, &button(TEAM_B)).is_some()
    });
    rt
}

fn press(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click(rt, rect);
    settle(rt, 3);
}

/// Delivers a press on Sign in… for `need`, as drawn before whatever
/// changed since, in the window the runtime drives now.
fn deliver(rt: &mut Runtime<App>, need: Need) {
    rt.update(move |s, tx| super::pressed(s, &need, &End::SignIn, tx));
    settle(rt, 2);
}

#[test]
fn each_address_on_the_server_is_a_row_of_its_own() {
    let rt = window();
    assert_eq!(count(&rt, "MCP server"), 0);
    // The review names no title for its package: each row is named by its
    // address's host, with its own address and account under it.
    assert_eq!(count(&rt, "Mcp.example.com"), 2);
    for words in [
        TEAM_A,
        TEAM_B,
        "Signed in as Alex",
        "Notion",
        "Signed in as alex@example.com",
        connect::NOTE,
    ] {
        assert_eq!(count(&rt, words), 1, "{words}");
    }
    assert_eq!(count(&rt, connect::CONNECTED), 2);
    assert_eq!(count(&rt, connect::SIGN_IN), 1);
    assert_eq!(
        count(&rt, connect::NEEDS_SIGN_IN),
        0,
        "no line repeats the button"
    );
    // In the review's order; each address under its name, the account under
    // the address.
    let top = |words: &str| top_of(&rt, words).unwrap_or_else(|| panic!("{words}"));
    assert!(top(TEAM_A) < top("Signed in as Alex"));
    assert!(top("Signed in as Alex") < top(TEAM_B));
    assert!(top(TEAM_B) < top("Notion"));
    // Each row is its own element and reads its address aloud.
    let a = rect_of(&rt, &super::draw::row_key(&server_need(TEAM_A))).unwrap();
    let b = rect_of(&rt, &super::draw::row_key(&server_need(TEAM_B))).unwrap();
    assert!(a[1] < b[1]);
    for label in [
        format!("Mcp.example.com, {TEAM_A}: Signed in as Alex"),
        format!("Mcp.example.com, {TEAM_B}"),
        "Notion: Signed in as alex@example.com".to_owned(),
    ] {
        assert!(
            rt.elements()
                .iter()
                .any(|e| !e.exiting && e.role == "group" && e.label.as_deref() == Some(&label)),
            "{label}"
        );
    }
}

/// One start for team B's exact address, under its own id and with no card
/// reference; only its row waits. The vault refuses it, as recorded for an
/// address it won't take: the row says so and offers Sign in… again, which
/// sends the same start anew. A late answer to the first start changes
/// nothing.
#[test]
fn team_bs_sign_in_sends_one_start_for_that_address_alone() {
    let mut rt = window();
    press(&mut rt, &button(TEAM_B));
    let sent = starts();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1, start_for(TEAM_B));
    assert_eq!(
        rt.state.panes.sign_ins.vault.panel().unwrap().connect(),
        Some(&server_need(TEAM_B))
    );
    assert_eq!(count(&rt, connect::WAITING), 1);
    assert_eq!(count(&rt, connect::SIGNING), 1);
    assert_eq!(count(&rt, connect::SIGN_IN), 0);
    assert_eq!(
        count(&rt, "Signed in as Alex"),
        1,
        "team A's row is as it was"
    );
    let first = sent[0].0;
    let refused = serde_json::to_vec(&recorded("refuse_malformed_resource")).unwrap();
    let late = refused.clone();
    rt.update(move |s, tx| {
        route::apply(s, Arrival::Write(first, WriteKind::Start, Ok(refused)), tx);
    });
    settle(&mut rt, 3);
    let problem = rt
        .state
        .panes
        .sign_ins
        .vault
        .panel()
        .and_then(|panel| panel.problem())
        .expect("the refusal is worded")
        .to_owned();
    assert_eq!(count(&rt, &problem), 1);
    assert_eq!(count(&rt, connect::WAITING), 0);
    press(&mut rt, &button(TEAM_B));
    let sent = starts();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1].1, start_for(TEAM_B));
    rt.update(move |s, tx| {
        route::apply(s, Arrival::Write(first, WriteKind::Start, Ok(late)), tx);
    });
    settle(&mut rt, 3);
    assert_eq!(
        count(&rt, connect::WAITING),
        1,
        "the second start still waits"
    );
    assert_eq!(starts().len(), 2, "nothing is sent again on its own");
}

/// A press delivered after its row turned Connected, or for an address the
/// review doesn't name (another letter case, a final slash, another path),
/// sends nothing; the same press as drawn now sends once.
#[test]
fn a_press_for_a_row_that_changed_or_an_address_not_in_the_review_sends_nothing() {
    let mut rt = window();
    rt.update(|s, _| answered(s, &answer(&[(TEAM_A, true), (TEAM_B, true)])));
    settle(&mut rt, 2);
    deliver(&mut rt, server_need(TEAM_B));
    for address in [
        "https://mcp.example.com/team-b",
        "https://Mcp.example.com/team-b/",
        TEAM_C,
    ] {
        deliver(&mut rt, server_need(address));
    }
    deliver(&mut rt, notion());
    assert!(starts().is_empty());
    rt.update(|s, _| answered(s, &answer(&[(TEAM_A, true), (TEAM_B, false)])));
    settle(&mut rt, 2);
    deliver(&mut rt, server_need(TEAM_B));
    assert_eq!(
        starts()
            .into_iter()
            .map(|(_, body)| body)
            .collect::<Vec<_>>(),
        [start_for(TEAM_B)]
    );
}

/// Once the review closes, or the vault's route goes, or a script drives the
/// window, a press drawn before sends nothing.
#[test]
fn a_press_after_the_review_closed_the_route_went_or_a_script_took_over_sends_nothing() {
    let mut rt = window();
    rt.update(|s, _| *s.windows.first_mut().dialog = None);
    deliver(&mut rt, server_need(TEAM_B));
    assert!(starts().is_empty(), "the review closed");

    let mut rt = window();
    let rect = rect_of(&rt, &button(TEAM_B)).unwrap();
    rt.update(|s, _| s.panes.sign_ins.vault.route_lost());
    click(&mut rt, rect);
    settle(&mut rt, 2);
    assert!(starts().is_empty(), "the route went");

    let mut rt = window();
    let rect = rect_of(&rt, &button(TEAM_B)).unwrap();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    click(&mut rt, rect);
    settle(&mut rt, 2);
    assert!(starts().is_empty(), "a script drives the window");

    let mut rt = window();
    press(&mut rt, &button(TEAM_B));
    assert_eq!(starts().len(), 1, "the same press, as drawn now, sends");
}

/// Stands in for the catalog's route to Fonsos and Projects, the module
/// that installs packages, so the review's Install can go out and be seen
/// while nothing is written: each request's operation is kept, the record
/// of what's installed reads empty, and every other request is refused.
fn stand_in(rt: &mut Runtime<App>) -> Arc<Mutex<Vec<Op>>> {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&sent);
    rt.update(move |s, _| {
        Shown::quiet(&mut s.data.cloud_catalog).calls = Some(Arc::new(move |request| {
            kept.lock().unwrap().push(request.op());
            match request.op() {
                Op::CatalogInstalled => {
                    Ok(serde_json::to_vec(&json!({"result": {"packages": []}})).unwrap())
                }
                _ => Err(CallError::Module(
                    serde_json::from_value(json!({
                        "code": "stand_in",
                        "message": "Nothing is written from a test.",
                    }))
                    .unwrap(),
                )),
            }
        }));
    });
    settle(rt, 2);
    sent
}

/// How many installs went out to the stand-in.
fn installs(sent: &Mutex<Vec<Op>>) -> usize {
    sent.lock()
        .unwrap()
        .iter()
        .filter(|op| **op == Op::CatalogReviewApply)
        .count()
}

/// Gives the keyboard to the control keyed `key` and lets a moment pass, as
/// it does before a person's next key.
fn focus(rt: &mut Runtime<App>, key: &str) {
    let focus = key.to_owned();
    rt.update(move |_, tx| crate::ui::focus(tx, focus));
    wait(rt, "the control took the keyboard", |rt| {
        rt.elements()
            .iter()
            .any(|e| e.focused && !e.exiting && e.key.as_deref() == Some(key))
    });
    rt.frame(1.);
}

fn enter() -> KeyEvent {
    KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    }
}

/// Return on the focused Sign in…, alone, before any click or repeat,
/// starts team B's exact address once, through the window's gate, and
/// approves no install and sends nothing else, though Install could go out.
/// Held on so it repeats, it sends nothing more.
#[test]
fn return_on_the_focused_sign_in_starts_that_address_once_and_nothing_else() {
    let mut rt = window();
    let sent = stand_in(&mut rt);
    crate::gate::take_authorized();
    focus(&mut rt, &button(TEAM_B));
    rt.key(enter());
    settle(&mut rt, 2);
    let once = [start_for(TEAM_B)];
    let bodies = || {
        starts()
            .into_iter()
            .map(|(_, body)| body)
            .collect::<Vec<_>>()
    };
    assert_eq!(bodies(), once);
    assert_eq!(
        rt.state.panes.sign_ins.vault.panel().unwrap().connect(),
        Some(&server_need(TEAM_B))
    );
    assert!(other_writes().is_empty());
    assert!(
        crate::gate::take_authorized().is_empty(),
        "no install or other write was let through"
    );
    assert_eq!(installs(&sent), 0);
    rt.repeat_key(enter());
    rt.repeat_key(enter());
    settle(&mut rt, 3);
    assert_eq!(bodies(), once, "a held Return sends nothing more");
    assert!(other_writes().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(installs(&sent), 0);
}

/// A second click where Sign in… was, or a press delivered again, while
/// the sign-in is open starts nothing more.
#[test]
fn a_second_click_or_press_while_the_sign_in_is_open_starts_nothing_more() {
    let mut rt = window();
    let rect = rect_of(&rt, &button(TEAM_B)).unwrap();
    click(&mut rt, rect);
    settle(&mut rt, 2);
    assert_eq!(starts().len(), 1);
    click(&mut rt, rect);
    settle(&mut rt, 2);
    deliver(&mut rt, server_need(TEAM_B));
    deliver(&mut rt, server_need(TEAM_B));
    assert_eq!(
        starts()
            .into_iter()
            .map(|(_, body)| body)
            .collect::<Vec<_>>(),
        [start_for(TEAM_B)]
    );
    assert!(other_writes().is_empty());
}

/// Away from the rows, Return on the focused Install still approves the
/// review once, through the gate, and starts no sign-in.
#[test]
fn return_on_install_outside_the_rows_still_installs_once() {
    let mut rt = window();
    let sent = stand_in(&mut rt);
    crate::gate::take_authorized();
    focus(&mut rt, crate::panes::catalog::review::INSTALL);
    rt.key(enter());
    wait(&mut rt, "the install went out", |_| installs(&sent) == 1);
    settle(&mut rt, 3);
    assert_eq!(installs(&sent), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert!(starts().is_empty());
    assert!(other_writes().is_empty());
}

/// Two windows review two packages naming different addresses on the same
/// server: the vault is asked about all of them at once, each window shows
/// its own rows, a sign-in started in one waits there alone, and the other
/// window's address can't start while it is open. A late answer to the
/// describe the second review replaced changes nothing.
#[test]
fn two_windows_reviewing_different_addresses_keep_their_own_rows_and_sign_ins() {
    let mut rt = window();
    rt.update(|s, _| {
        s.panes.sign_ins.connect.sent = Some(Vec::new());
        s.open_test_window(B);
        crate::panes::catalog::review_scenes::open_addressed(
            s,
            Some(B),
            "@example/team-c-digest",
            "scene-b",
            &[TEAM_C],
        );
        *s.windows.get_mut(Some(B)).gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);
    rt.update(|s, _| {
        let sent = s.panes.sign_ins.connect.sent.replace(Vec::new());
        READS.with_borrow_mut(|reads| *reads = sent.unwrap_or_default());
    });
    let mut reads = READS.with_borrow_mut(std::mem::take);
    assert_eq!(reads.len(), 1, "one describe covers both windows");
    let read = reads.remove(0);
    let (_, _, body) = &read.request;
    assert_eq!(
        serde_json::from_slice::<Value>(body).unwrap()["params"],
        json!({"providers": ["mcp", "notion"], "resources": [TEAM_A, TEAM_B, TEAM_C]})
    );
    let id = read.id;
    let stale = answer(&[(TEAM_A, true), (TEAM_B, true)]);
    let fresh = answer(&[(TEAM_A, true), (TEAM_B, false), (TEAM_C, false)]);
    rt.update(move |s, tx| {
        route::apply(s, Arrival::Describe(id - 1, Ok(stale)), tx);
        route::apply(s, Arrival::Describe(id, Ok(fresh)), tx);
    });
    rt.set_window_key(Some(B));
    wait(&mut rt, "window B's row offers Sign in", |rt| {
        rect_of(rt, &button(TEAM_C)).is_some()
    });
    assert_eq!(count(&rt, TEAM_C), 1);
    assert_eq!(count(&rt, TEAM_B), 0, "window B shows its own review alone");
    press(&mut rt, &button(TEAM_C));
    assert_eq!(
        starts()
            .into_iter()
            .map(|(_, body)| body)
            .collect::<Vec<_>>(),
        [start_for(TEAM_C)]
    );
    assert_eq!(count(&rt, connect::WAITING), 1);
    rt.set_window_key(None);
    wait(
        &mut rt,
        "window A's team B row still offers Sign in",
        |rt| rect_of(rt, &button(TEAM_B)).is_some(),
    );
    assert_eq!(count(&rt, connect::WAITING), 0, "only team C's row waits");
    press(&mut rt, &button(TEAM_B));
    assert_eq!(
        starts().len(),
        1,
        "team B can't start while team C's is open"
    );
}

thread_local! {
    static WATCHES: RefCell<Vec<alfonso_core::sign_ins::state::SessionWatch>> =
        const { RefCell::new(Vec::new()) };
}

fn record_all(effect: Effect) {
    if let Effect::WatchSession(watch) = &effect {
        WATCHES.with_borrow_mut(|watches| watches.push(watch.clone()));
    }
    record(effect);
}

fn prepare_vault_and_describe(s: &mut App, answers: &[(&str, bool)]) {
    s.panes.sign_ins.vault =
        super::super::scenes::inventory_with(Vec::new(), false, super::samples::providers());
    answered(s, &answer(answers));
    *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    s.panes.sign_ins.run_effect = Some(|_, effect, _| record_all(effect));
}

fn review_window(
    file: &str,
    case: &str,
    edit: fn(&mut Value),
    answers: Vec<(String, bool)>,
) -> Runtime<App> {
    WRITES.with_borrow_mut(Vec::clear);
    WATCHES.with_borrow_mut(Vec::clear);
    let mut rt = window_of((1280., 1200.));
    rt.update(move |s, _| {
        crate::panes::catalog::review_scenes::reading_edited(s, file, case, edit);
        let refs: Vec<(&str, bool)> = answers
            .iter()
            .map(|(address, connected)| (address.as_str(), *connected))
            .collect();
        prepare_vault_and_describe(s, &refs);
    });
    settle(&mut rt, 3);
    rt
}

fn mcp_needs_in_window(rt: &Runtime<App>) -> Vec<Need> {
    super::window_needs(&rt.state, rt.state.windows.first_id())
        .into_iter()
        .filter(|need| need.provider == server::PROVIDER)
        .collect()
}

fn group_labeled(rt: &Runtime<App>, label: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.role == "group" && e.label.as_deref() == Some(label))
}

fn no_vault_server_words(rt: &Runtime<App>) {
    assert_eq!(count(rt, "MCP server"), 0, "\"MCP server\" drawn");
    for element in rt.elements() {
        if element.exiting {
            continue;
        }
        if let Some(label) = &element.label
            && label.starts_with("MCP server")
            && !label.starts_with("MCP servers")
        {
            panic!("label starts with MCP server: {label}");
        }
    }
}

fn deliver_start(rt: &mut Runtime<App>, bytes: Vec<u8>) {
    let id = rt
        .state
        .panes
        .sign_ins
        .vault
        .panel()
        .expect("a sign-in panel is open")
        .id();
    rt.update(move |s, tx| {
        route::apply(s, Arrival::Write(id, WriteKind::Start, Ok(bytes)), tx);
    });
    settle(rt, 3);
}

fn deliver_session(rt: &mut Runtime<App>, body: Value) {
    let watch = WATCHES.with_borrow(|watches| watches.last().unwrap().clone());
    let bytes = serde_json::to_vec(&body).unwrap();
    rt.update(move |s, tx| {
        route::apply(s, Arrival::Session(watch, Ok(bytes)), tx);
    });
    settle(rt, 3);
}

fn loopback_reply() -> Vec<u8> {
    serde_json::to_vec(&json!({"result": {
        "session": "s-review", "mode": "loopback", "url": "https://issuer.example.test/authorize"
    }}))
    .unwrap()
}

fn discovery_unusable_reply() -> Vec<u8> {
    // The vault sends code `discovery_failed` with class `permanent` for
    // `discovery_unusable` (`connectors::check_refusal`).
    serde_json::to_vec(&json!({"result": {"error": {
        "class": "permanent", "code": "discovery_failed", "message": "vault words"
    }}}))
    .unwrap()
}

/// On recorded reviews that have a generic MCP server need, the row, its
/// screen reader label, the waiting line, the `discovery_unusable` refusal
/// and the sign-in panel all name the plugin's title, never "MCP server".
#[test]
fn recorded_reviews_name_server_rows_labels_and_panels_by_plugin_title() {
    const SERVER: &str =
        include_str!("../../../../fixtures/catalog-review-v2/agent-plugin-server.json");
    const DEPENDENCY: &str = include_str!(
        "../../../../fixtures/catalog-review-v2/agent-plugin-third-party-dependency.json"
    );
    for (file, case, address) in [
        (
            SERVER,
            "agent-plugin-server-prepare",
            "https://mcp.linear.app/mcp",
        ),
        (
            DEPENDENCY,
            "agent-plugin-third-party-dependency-prepare",
            "https://issues.example.invalid/mcp",
        ),
    ] {
        // Row and its screen reader label, then press -> waiting line, then
        // the open sign-in panel's title.
        let mut rt = review_window(file, case, |_| {}, vec![(address.to_owned(), false)]);
        let needs = mcp_needs_in_window(&rt);
        assert_eq!(needs.len(), 1, "{case}");
        let need = needs[0].clone();
        let window = rt.state.windows.first_id();
        let row = super::row_of(&rt.state, window, &need).unwrap();
        assert_eq!(
            (row.name.as_str(), row.initial.as_str()),
            ("Linear", "L"),
            "{case}"
        );
        assert_eq!(row.address.as_deref(), Some(address), "{case}");
        assert_eq!(row.end, End::SignIn);
        assert!(
            group_labeled(&rt, &format!("Linear, {address}")),
            "{case}: label"
        );
        no_vault_server_words(&rt);

        press(&mut rt, &super::button_key(&need));
        assert_eq!(starts().len(), 1, "{case}");
        assert_eq!(starts()[0].1, start_for(address), "{case}");
        let row = super::row_of(&rt.state, window, &need).unwrap();
        assert_eq!(row.end, End::Waiting);
        assert_eq!(row.line.as_deref(), Some(connect::SIGNING));
        assert!(
            group_labeled(&rt, &format!("Linear, {address}: {}", connect::SIGNING)),
            "{case}: waiting label"
        );

        deliver_start(&mut rt, loopback_reply());
        let panel_title = "Finish signing in to Linear in your browser";
        assert!(group_labeled(&rt, panel_title), "{case}: panel group label");
        assert!(count(&rt, panel_title) >= 1, "{case}: panel title drawn");
        no_vault_server_words(&rt);

        // Refusal `discovery_unusable`: row line, row's screen reader label
        // and the panel's words.
        let mut rt = review_window(file, case, |_| {}, vec![(address.to_owned(), false)]);
        let need = mcp_needs_in_window(&rt)[0].clone();
        press(&mut rt, &super::button_key(&need));
        assert_eq!(starts().len(), 1, "{case}");
        deliver_start(&mut rt, discovery_unusable_reply());
        let problem = "Linear doesn\u{2019}t describe its sign-in in a way CortexKit can use.";
        let panel = rt
            .state
            .panes
            .sign_ins
            .vault
            .panel()
            .expect("panel still open");
        assert_eq!(panel.problem(), Some(problem), "{case}");
        assert_eq!(panel.words().unwrap().text, problem, "{case}");
        assert_eq!(count(&rt, problem), 1, "{case}: row refusal line drawn");
        assert!(
            group_labeled(&rt, &format!("Linear, {address}: {problem}")),
            "{case}: refusal spoken label"
        );
        no_vault_server_words(&rt);
    }
}

const TWO_A: &str = "https://mcp.linear.example.test/one";
const TWO_B: &str = "https://mcp.linear.example.test/two";

fn two_server_needs_edit(review: &mut Value) {
    review["result"]["subject"]["title"] = json!("Linear");
    review["result"]["needs"] = json!([
        {
            "connect_ref": REVIEW_REF, "consumer": "plexus", "package": "@example/hello-skill",
            "version": "1.0.0", "provider": "mcp", "resource": TWO_A,
        },
        {
            "connect_ref": REVIEW_REF, "consumer": "plexus", "package": "@example/hello-skill",
            "version": "1.0.0", "provider": "mcp", "resource": TWO_B,
        },
    ]);
}

/// Two servers of one plugin: both rows carry its title with their own
/// addresses and are still two separate rows; each row's press starts its
/// own sign-in.
#[test]
fn two_servers_of_one_plugin_both_have_its_title_and_each_press_starts_its_own() {
    const SKILL: &str = include_str!("../../../../fixtures/catalog-review-v2/plain-skill.json");
    let mut rt = review_window(
        SKILL,
        "phone-prepare-skill",
        two_server_needs_edit,
        vec![(TWO_A.into(), false), (TWO_B.into(), false)],
    );
    let needs = mcp_needs_in_window(&rt);
    assert_eq!(needs.len(), 2);
    let window = rt.state.windows.first_id();
    let rows: Vec<_> = needs
        .iter()
        .map(|need| super::row_of(&rt.state, window, need).unwrap())
        .collect();
    for (row, address) in rows.iter().zip([TWO_A, TWO_B]) {
        assert_eq!(row.name, "Linear");
        assert_eq!(row.initial, "L");
        assert_eq!(row.address.as_deref(), Some(address));
        assert_eq!(row.end, End::SignIn);
    }
    let a_rect = rect_of(&rt, &super::draw::row_key(&needs[0])).unwrap();
    let b_rect = rect_of(&rt, &super::draw::row_key(&needs[1])).unwrap();
    assert_ne!(
        super::draw::row_key(&needs[0]),
        super::draw::row_key(&needs[1])
    );
    assert!(a_rect[1] < b_rect[1], "two separate rows in order");
    assert!(group_labeled(&rt, &format!("Linear, {TWO_A}")));
    assert!(group_labeled(&rt, &format!("Linear, {TWO_B}")));

    press(&mut rt, &super::button_key(&needs[0]));
    assert_eq!(starts().len(), 1);
    assert_eq!(starts()[0].1, start_for(TWO_A));
    assert_eq!(
        rt.state.panes.sign_ins.vault.panel().unwrap().connect(),
        Some(&needs[0])
    );

    deliver_start(&mut rt, loopback_reply());
    press(&mut rt, super::super::session::CLOSE);
    assert!(
        rt.state.panes.sign_ins.vault.panel().is_none(),
        "first closed"
    );

    press(&mut rt, &super::button_key(&needs[1]));
    assert_eq!(starts().len(), 2);
    assert_eq!(starts()[1].1, start_for(TWO_B));
    assert_eq!(
        rt.state.panes.sign_ins.vault.panel().unwrap().connect(),
        Some(&needs[1])
    );
    assert!(
        rt.state
            .panes
            .sign_ins
            .vault
            .panel()
            .unwrap()
            .words()
            .is_none()
    );
}

fn one_late_server_need_edit(review: &mut Value) {
    review["result"]["needs"] = json!([{
        "connect_ref": REVIEW_REF, "consumer": "plexus", "package": "@example/hello-skill",
        "version": "1.0.0", "provider": "mcp", "resource": "https://mcp.linear.app/mcp",
    }]);
}

/// A title that arrives while a server sign-in is open changes its words
/// (and an open problem's words), keeps the same open sign-in and need, and
/// doesn't stop a later press.
#[test]
fn a_title_arriving_while_open_changes_only_words_not_the_sign_in_or_press() {
    use alfonso_core::sign_ins::state::PanelPhase;
    use alfonso_core::wire::login::Mode;

    const ADDRESS: &str = "https://mcp.linear.app/mcp";
    const SKILL: &str = include_str!("../../../../fixtures/catalog-review-v2/plain-skill.json");
    let mut rt = review_window(
        SKILL,
        "phone-prepare-skill",
        one_late_server_need_edit,
        vec![(ADDRESS.into(), false)],
    );

    let need = mcp_needs_in_window(&rt)
        .into_iter()
        .find(|need| need.resource.as_deref() == Some(ADDRESS))
        .unwrap();
    assert_eq!(
        super::row_of(&rt.state, rt.state.windows.first_id(), &need)
            .unwrap()
            .name,
        "mcp.linear.app"
    );

    press(&mut rt, &super::button_key(&need));
    deliver_start(&mut rt, loopback_reply());
    assert_eq!(
        rt.state.panes.sign_ins.vault.panel().unwrap().phase(),
        &PanelPhase::Live(Mode::Loopback)
    );
    assert!(group_labeled(
        &rt,
        "Finish signing in to mcp.linear.app in your browser"
    ));

    // A problem arises while its name is still the host.
    deliver_session(
        &mut rt,
        json!({"event": "failed", "reason": "provider_denied"}),
    );
    let panel_id = rt.state.panes.sign_ins.vault.panel().unwrap().id();
    let phase_before = rt
        .state
        .panes
        .sign_ins
        .vault
        .panel()
        .unwrap()
        .phase()
        .clone();
    assert_eq!(
        rt.state.panes.sign_ins.vault.panel().unwrap().problem(),
        Some("mcp.linear.app refused the sign-in. Nothing was changed.")
    );
    assert!(group_labeled(
        &rt,
        &format!(
            "mcp.linear.app, {ADDRESS}: mcp.linear.app refused the sign-in. Nothing was changed."
        )
    ));

    // Now the plugin's title arrives in the Catalog's listing. The poll
    // puts it on the open panel and the row.
    rt.update(|s, tx| {
        if let Some(listed) = s.data.cloud_catalog.packages.as_mut()
            && !listed.is_empty()
        {
            let mut entry = listed[0].clone();
            entry.name = "@example/hello-skill".into();
            entry.version = "1.0.0".into();
            entry.title = Some("Linear".into());
            listed.push(entry);
        }
        crate::panes::sign_ins::poll(s, tx);
    });
    settle(&mut rt, 4);

    let panel = rt
        .state
        .panes
        .sign_ins
        .vault
        .panel()
        .expect("the title did not close the panel");
    assert_eq!(panel.id(), panel_id, "the very same open sign-in");
    assert_eq!(panel.connect(), Some(&need));
    assert_eq!(panel.phase(), &phase_before, "its phase is unchanged");
    let new_problem = "Linear refused the sign-in. Nothing was changed.";
    assert_eq!(panel.problem(), Some(new_problem));
    assert_eq!(panel.words().unwrap().text, new_problem);

    let row = super::row_of(&rt.state, rt.state.windows.first_id(), &need).unwrap();
    assert_eq!((row.name.as_str(), row.initial.as_str()), ("Linear", "L"));
    assert_eq!(row.line.as_deref(), Some(new_problem));
    assert_eq!(row.end, End::SignIn);
    assert!(group_labeled(
        &rt,
        &format!("Linear, {ADDRESS}: {new_problem}")
    ));
    no_vault_server_words(&rt);

    // And a fresh press on that row still starts its sign-in.
    press(&mut rt, &super::button_key(&need));
    assert_eq!(starts().len(), 2);
    assert_eq!(starts()[1].1, start_for(ADDRESS));
    deliver_start(&mut rt, loopback_reply());
    assert!(group_labeled(
        &rt,
        "Finish signing in to Linear in your browser"
    ));
}
