//! Install MCP server… in a settled window, with Service Connections and the
//! vault played by a stand-in that records each request it is handed and
//! leaves it unanswered until the test answers it. Every address, name and
//! key here is made up; the key is a sentinel whose only place is the
//! vault's create.

use std::cell::RefCell;
use std::sync::Arc;

use alfonso_core::gate::Gate;
use alfonso_core::one_holder::Activation;
use alfonso_core::panes::catalog::add_server::dialog::Page;
use alfonso_core::panes::catalog::add_server::identity::Shows;
use alfonso_core::sign_ins::state::{Effect, WriteBody, WriteKind};
use rune::{ClipboardContent, ElementInfo, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{draw::words, keys};
use crate::dialog::Dialog;
use crate::screen_tests::{click, let_pass, rect_of, window_of};
use crate::shown::Shown;
use crate::source::connections::add_server as runtime;
use crate::state::App;

mod access;
mod commands;
mod flows;
mod holds;
mod local;
mod page;
mod stdio;

/// A recorded address the add takes: letter case, port, path and query
/// kept exactly.
const URL: &str = "https://Docs.Example.test:443/MCP?team=dev";
/// The name the person gives it.
const NAME: &str = "Team docs";
/// The added server's id in Service Connections' answer.
const ID: &str = "plugin-added__teamdocs";
/// A key that must reach only the vault's create.
const SENTINEL: &str = "sentinel-7f3a-not-a-real-key";
/// The incarnation the vault answers a create with: 32 lowercase hex.
const INCARNATION: &str = "0123456789abcdef0123456789abcdef";

thread_local! {
    /// Every request the stand-in was handed, oldest first, as its body.
    static SENT: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
    /// Every write the vault's state asked for: its kind and its request.
    static VAULT: RefCell<Vec<(WriteKind, Value)>> = const { RefCell::new(Vec::new()) };
}

/// The bodies of the requests the stand-in was handed whose method is
/// `method`.
fn sent(method: &str) -> Vec<Value> {
    SENT.with_borrow(|sent| {
        sent.iter()
            .filter(|body| body["method"] == method)
            .cloned()
            .collect()
    })
}

fn count(method: &str) -> usize {
    sent(method).len()
}

/// Every request handed to the stand-in, as text, for a sentinel's search.
fn all_sent() -> String {
    SENT.with_borrow(|sent| {
        sent.iter()
            .filter(|body| body["method"] != "apikey.create")
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    })
}

fn record(effect: Effect) {
    if let Effect::Write { kind, body, .. } = effect {
        let bytes = match body {
            WriteBody::Plain((_, _, body)) => body,
            WriteBody::Secret((_, _, body)) => body.as_ref().to_vec(),
            WriteBody::Key((_, _, body)) => body.as_ref().to_vec(),
        };
        let body = serde_json::from_slice(&bytes).unwrap_or_default();
        VAULT.with_borrow_mut(|writes| writes.push((kind, body)));
    }
}

/// The sign-ins the vault's state started, as their requests read.
fn starts() -> Vec<Value> {
    VAULT.with_borrow(|writes| {
        writes
            .iter()
            .filter(|(kind, _)| *kind == WriteKind::Start)
            .map(|(_, body)| body.clone())
            .collect()
    })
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

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn element(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

/// Whether the control `key` is drawn and may be pressed.
fn enabled(rt: &Runtime<App>, key: &str) -> bool {
    element(rt, key).is_some_and(|e| !e.disabled)
}

/// The stand-in for Service Connections and the vault: it records each
/// request and answers none, until the test does.
fn stand_in(s: &mut App) {
    let held = Shown::quiet(&mut s.data.connections);
    held.adding.link_for_test = Some(1);
    held.calls = Some(Arc::new(|request: &alfonso_core::wire::Request| {
        let body: Value = serde_json::from_slice(&request.2).unwrap_or_default();
        SENT.with_borrow_mut(|sent| sent.push(body));
        None
    }));
    s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
}

/// A settled window with the stand-in in place, on link 1.
fn window() -> Runtime<App> {
    SENT.with_borrow_mut(Vec::clear);
    VAULT.with_borrow_mut(Vec::clear);
    crate::gate::take_authorized();
    let mut rt = window_of((1280., 800.));
    rt.use_clipboard(&rune::clipboard::memory());
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        stand_in(s);
        bind_here(s);
    });
    rt.frame(0.);
    rt
}

/// Decides each sample Alfonso's binding, as a window's poll does once the
/// fleet's places are read: none has a place elsewhere, so each lives here.
fn bind_here(s: &mut App) {
    let agents: Vec<String> = s
        .model
        .agents
        .iter()
        .map(|agent| agent.id.clone())
        .collect();
    for agent in agents {
        s.data.decide_for_test(&agent);
    }
}

/// Whether the whole of `control` is in sight.
fn in_sight(rt: &Runtime<App>, control: &str) -> bool {
    element(rt, control).is_some_and(|e| {
        let ([_, y, _, h], [_, top, _, high]) = (e.rect, e.visible);
        (top - y).abs() < 1. && (high - h).abs() < 1.
    })
}

/// A press by the pointer: a click in the middle of `control`, scrolled into
/// sight first. The run of clicks ends after it, so the next click is a press
/// of its own.
fn press(rt: &mut Runtime<App>, control: &str) {
    wait(rt, control, |rt| rect_of(rt, control).is_some());
    if !in_sight(rt, control) {
        let key = control.to_owned();
        rt.update(move |_, tx| tx.scroll_into_view(key.clone()));
        settle(rt);
    }
    let rect = rect_of(rt, control).unwrap();
    click(rt, rect);
    rt.update(|s, _| s.gate_clock += 1.);
    rt.frame(1. / 60.);
}

/// A press by the keyboard: the keyboard moves to `control`, and Return.
fn enter(rt: &mut Runtime<App>, control: &str) {
    wait(rt, control, |rt| rect_of(rt, control).is_some());
    let control = control.to_owned();
    rt.update(move |_, tx| crate::ui::focus(tx, control));
    rt.frame(0.);
    key(rt, Key::Enter);
    rt.frame(1. / 60.);
}

/// How a test presses a control: by the pointer or by the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    Pointer,
    Keyboard,
}

impl By {
    fn press(self, rt: &mut Runtime<App>, control: &str) {
        match self {
            By::Pointer => press(rt, control),
            By::Keyboard => enter(rt, control),
        }
    }
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

/// Types `text` into the field `field`, which takes the keyboard first.
fn type_into(rt: &mut Runtime<App>, field: &str, text: &str) {
    wait(rt, field, |rt| rect_of(rt, field).is_some());
    let control = field.to_owned();
    rt.update(move |_, tx| crate::ui::focus(tx, control));
    rt.frame(0.);
    key(rt, Key::Text(text.into()));
}

/// Pastes `text` into the field `field`.
fn paste_into(rt: &mut Runtime<App>, field: &str, text: &str) {
    wait(rt, field, |rt| rect_of(rt, field).is_some());
    let control = field.to_owned();
    rt.update(move |_, tx| crate::ui::focus(tx, control));
    rt.frame(0.);
    rt.paste_content(ClipboardContent::new(text));
    rt.frame(0.);
}

/// Opens the dialog in the window, as the Catalog's action does.
fn open(rt: &mut Runtime<App>) {
    rt.update(super::open);
    wait(rt, "the dialog opens", |rt| {
        rect_of(rt, keys::HTTP).is_some()
    });
}

/// The dialog on top in the first window.
fn opened(rt: &Runtime<App>) -> Option<&super::Opened> {
    super::opened(&rt.state, crate::state::FIRST)
}

fn page(rt: &Runtime<App>) -> Option<Page> {
    opened(rt).map(|opened| opened.core.page())
}

/// The keyboard goes to the paste field, away from whatever had it.
fn leave_field(rt: &mut Runtime<App>) {
    rt.update(|_, tx| crate::ui::focus(tx, keys::PASTE));
    settle(rt);
}

/// The key of the element that has the keyboard.
fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.focused)
        .and_then(|e| e.key)
}

/// Whether `words` stand nowhere: not drawn, not spoken, and not in what the
/// window's elements hold.
fn unseen(rt: &Runtime<App>, words: &str) -> bool {
    !rt.accessibility_json().to_string().contains(words)
        && !format!("{:?}", rt.elements()).contains(words)
}

/// How the person connects, on the form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Browser,
    Key,
    None,
}

/// From the page as it opens to the review of `url` reached `way`, named `NAME`,
/// with the Alfonsos `picks` picked.
fn review(rt: &mut Runtime<App>, by: By, url: &str, way: Way, picks: &[String]) {
    open(rt);
    by.press(rt, keys::HTTP);
    type_into(rt, keys::URL, url);
    match way {
        Way::Browser => {}
        Way::Key => {
            by.press(rt, keys::KEY_WAY);
            type_into(rt, keys::HEADER, "X-API-Key");
            paste_into(rt, keys::KEY, SENTINEL);
        }
        Way::None => by.press(rt, keys::NONE),
    }
    by.press(rt, keys::CONTINUE);
    wait(rt, "the review shows", |rt| page(rt) == Some(Page::Review));
    let name = keys::NAME.to_owned();
    rt.update(move |_, tx| crate::ui::focus(tx, name));
    rt.frame(0.);
    // Replaces the name the address filled in.
    rt.update(|s, _| {
        if let Some(opened) = super::opened_mut(s, crate::state::FIRST) {
            opened.name.text.clear();
        }
    });
    key(rt, Key::Text(NAME.into()));
    for pick in picks {
        by.press(rt, &keys::pick(pick));
    }
}

/// The ids of the Alfonsos offered now, in the fleet's order.
fn offered(rt: &Runtime<App>) -> Vec<String> {
    runtime::candidates(&rt.state)
        .into_iter()
        .map(|candidate| candidate.id)
        .collect()
}

/// Answers the oldest unanswered request of `method` with `reply`.
fn answer(rt: &mut Runtime<App>, method: &'static str, reply: Result<Vec<u8>, CallError>) {
    let mut reply = Some(reply);
    rt.update(|s, _| {
        assert!(
            crate::source::connections::answer_held_for_test(s, method, reply.take().unwrap()),
            "a {method} waits for its answer"
        );
    });
    settle(rt);
}

fn body(value: Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(&value).unwrap())
}

/// The add's success, in the state `state`.
fn added(state: &str) -> Result<Vec<u8>, CallError> {
    body(json!({ "connection_id": ID, "state": state }))
}

/// The key's create kept it as this server's key.
fn created() -> Result<Vec<u8>, CallError> {
    let id = alfonso_core::wire::connections::add_mcp::credential_id(URL).unwrap();
    body(json!({ "result": { "id": id, "incarnation": INCARNATION } }))
}

/// No answer came after the request may have left.
fn lost() -> Result<Vec<u8>, CallError> {
    Err(CallError::OutcomeUnknown(Box::new(std::io::Error::other(
        "lost",
    ))))
}

/// A refusal by its code.
fn refusal(code: &str, detail: Option<Value>) -> Result<Vec<u8>, CallError> {
    let mut error = json!({ "code": code, "message": "words this app never shows" });
    if let Some(detail) = detail {
        error["detail"] = detail;
    }
    Err(CallError::Module(serde_json::from_value(error).unwrap()))
}

/// The person declined the add on this computer.
fn declined() -> Result<Vec<u8>, CallError> {
    body(json!({ "outcome": "declined" }))
}

/// The recorded overview, with `rows` among its connections.
fn overview(rows: Vec<Value>) -> Result<Vec<u8>, CallError> {
    let mut body: Value = serde_json::from_str(include_str!(
        "../../../fixtures/connections-app-v1.17/overview.json"
    ))
    .unwrap();
    let connections = body["connections"].as_array_mut().unwrap();
    connections.extend(rows);
    self::body(body)
}

/// The added server's row, as the overview lists it.
fn row(id: &str, url: &str, state: &str) -> Value {
    json!({
        "app_key": "added__teamdocs",
        "connection_id": id,
        "credential": null,
        "name": NAME,
        "origin": "added",
        "owner": "direct",
        "plugin": "@local/plugin-teamdocs",
        "state": state,
        "url": url,
    })
}

/// What the sign-in page shows of the added server.
fn identity(rt: &Runtime<App>) -> Option<Shows> {
    opened(rt)?.core.identity().map(|identity| identity.shows())
}

/// The vault's list, holding the key this server's create kept.
fn listed() -> Result<Vec<u8>, CallError> {
    let id = alfonso_core::wire::connections::add_mcp::credential_id(URL).unwrap();
    body(json!({ "result": { "rows": [{
        "id": id,
        "incarnation": INCARNATION,
        "kind": "api_key",
        "name": id,
        "category": "connector",
        "permissions": [],
        "setup": [],
        "status": { "state": "ok" },
    }], "version": "v", "watch": true } }))
}

/// Lets the vault answer the sign-in page's ask about the added server, as
/// if it had read it: the address isn't signed in.
fn vault_answers(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let need = super::opened(s, crate::state::FIRST)
            .and_then(super::Opened::sign_in_need)
            .expect("the sign-in page asks about its server");
        crate::panes::sign_ins::connect_samples::added_server_row(s, &need, Vec::new());
    });
    settle(rt);
}

#[test]
fn the_catalogs_action_opens_the_dialog_with_the_keyboard_on_the_type() {
    let mut rt = window();
    rt.update(|s, _| {
        let (_, catalog) = crate::scene_table::picture_scenes()
            .iter()
            .find(|(name, _)| *name == "catalog-mcp-servers")
            .expect("the Catalog's picture");
        catalog(s);
    });
    settle(&mut rt);
    let action = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.label.as_deref() == Some(words::ENTRY))
        .expect("Install MCP server\u{2026} is beneath the chips");
    // It stands clear of the chips above and the list below.
    let [_, top, _, height] = action.rect;
    let chips_end = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.contains("-chip-")))
        .map(|e| e.rect[1] + e.rect[3])
        .fold(0., f32::max);
    let list_start = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("catalog-slot-"))
        })
        .map(|e| e.rect[1])
        .fold(f32::MAX, f32::min);
    assert!(
        chips_end <= top,
        "the chips end at {chips_end}, the action starts at {top}"
    );
    assert!(
        top + height <= list_start,
        "the action ends at {}, the list starts at {list_start}",
        top + height
    );
    click(&mut rt, action.rect);
    wait(&mut rt, "the dialog opens", |rt| {
        matches!(
            rt.state.windows.first().dialog.as_ref(),
            Some(Dialog::AddServer(_))
        )
    });
    wait(&mut rt, "the picked type takes the keyboard", |rt| {
        focused(rt).as_deref() == Some(keys::STDIO)
    });
}
