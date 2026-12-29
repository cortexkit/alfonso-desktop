//! The page's requests, compared whole, with the test standing in for the
//! connection: nothing here is sent. The replies are the draft samples in
//! `fixtures/route-settings-draft-3/`, some with a member changed.

use alfonso_core::panes::settings::routing_page::draft::By;
use alfonso_core::panes::settings::routing_page::models::Colour;
use alfonso_core::wire::Link;
use alfonso_core::wire::routing_page::{
    AskedChange, BelowBar, CAPABILITY, Change, Malformed, Number, RuleState, Target, page_reply,
    simulation_reply,
};
use alfonso_core::wire::settings::{Modules, decode_modules};
use serde_json::{Value, json};
use subc_client_rs::ConnectionState;

use super::*;
use crate::source::connection::connection_changed as connection_reported;
use crate::state::Options;
use crate::state::window::{Opening, WindowState};

mod eligible;
mod jobs;
mod orders;
pub(crate) mod saves;
mod travel;

/// Another window answered a request while this one still shows the old list.
pub(crate) fn refresh_keys(s: &mut App) {
    keys_answered(&mut s.data);
    s.wake_for_poll();
}

pub(crate) const PAGE: &str =
    include_str!("../../../fixtures/route-settings-draft-3/page.reply.json");
pub(crate) const PAGE_CHANGE: &str =
    include_str!("../../../fixtures/route-settings-draft-3/page-change.reply.json");
const SIMULATE: &str = include_str!("../../../fixtures/route-settings-draft-3/simulate.reply.json");

pub(crate) const DELEGATED: &str = "prefrontal.mason";
pub(crate) const SUMMARY: &str = "magic-context.summary";
pub(crate) const ROUTING: &str = "routing/v1";

pub(crate) fn sample(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

pub(crate) fn decoded(page: &Value) -> Page {
    page_reply(page.to_string().as_bytes()).unwrap()
}

/// The sample `text` with the member at `pointer` set to `value`.
pub(crate) fn with(text: &str, pointer: &str, value: Value) -> Value {
    let mut reply = sample(text);
    *reply.pointer_mut(pointer).expect(pointer) = value;
    reply
}

/// The saved settings after somebody changed them.
pub(crate) fn newer_base() -> Value {
    json!({"generation": 18, "digest": "sha256:other"})
}

/// The list of models after routing took over a newer one.
fn newer_models() -> Value {
    json!({"state": "ready", "id": "catalog-example-2", "version": "1041"})
}

/// A module as the connection's list of modules gives it.
pub(crate) fn module(id: &str, state: &str, provides: &[&str]) -> Value {
    json!({
        "module_id": id, "roles": [], "control_ops": [], "state": state,
        "ready": state == "running", "nonce_verified": true,
        "capabilities": {"provides": provides, "requires": [], "must_never_reach": []}
    })
}

/// The module that serves the page and routing.
pub(crate) fn both() -> Value {
    module("striatum", "running", &[ROUTING, CAPABILITY])
}

pub(crate) fn names(modules: Vec<Value>) -> ModuleNames {
    let list = json!({"op": "catalog.list", "generation": 3, "modules": modules});
    ModuleNames::from_catalog(&serde_json::from_value(list).unwrap())
}

/// Settings' list of modules with the page's own in it.
pub(crate) fn rows(gated: bool) -> Modules {
    let rows = json!({"stamped": true, "modules": [{
        "module_id": "striatum", "gated": gated, "status": "adopted",
        "schema_digest": "served", "approved_generation": 17, "pending_plan": null
    }]});
    decode_modules(rows.to_string().as_bytes()).unwrap()
}

/// This computer's connection comes up as its number `epoch`, and lists the
/// module that serves the page.
pub(crate) fn connect(s: &mut App, epoch: u64) {
    *s.data.link = Link::Connected {
        modules: 1,
        ready: 1,
    };
    connection_reported(&mut s.data, ConnectionState::Restored { epoch });
    s.data.apply_module_names(names(vec![both()]));
}

/// Routing serves the page to `s`, and nothing was asked for yet.
pub(crate) fn serve(s: &mut App) {
    let page = Shown::quiet(&mut s.data.routing_page);
    page.calls = Some(Vec::new());
    page.now = Some(Instant::now());
    connect(s, 1);
    s.data.settings.modules = Some(Ok(rows(true)));
}

/// A real window over the sample fleet or, when the run only looks, one with no
/// person over this computer's own services: over the sample fleet that would
/// be a scene, which asks for nothing.
fn served_in(run_looks_only: bool) -> App {
    let options = Options {
        sample: !run_looks_only,
        ..Options::default()
    };
    let mut s = App::with_config(options, None, run_looks_only);
    serve(&mut s);
    s
}

fn served() -> App {
    served_in(false)
}

/// The page comes into sight in the first window, and `page` is read.
fn open(s: &mut App, page: &Value) -> WindowId {
    let window = s.windows.first_id();
    look(s, window, Some(Sight::default()));
    let (id, query) = page_asked(sent(s));
    assert_eq!(query, json!({}));
    answer_page(s, id, page);
    assert_eq!(sent(s), []);
    window
}

fn opened() -> (App, WindowId) {
    let mut s = served();
    let window = open(&mut s, &sample(PAGE));
    (s, window)
}

/// A press in `window` leaves the sample's draft of two edits.
fn change(s: &mut App, window: WindowId) {
    assert!(presses::press(s, window, &never(), By::Press));
    let (id, _) = page_asked(calls(s));
    answer_page(s, id, &sample(PAGE_CHANGE));
    assert_eq!(sent(s), []);
    assert!(draft(s).holds_change());
}

fn drafted() -> (App, WindowId) {
    let (mut s, window) = opened();
    change(&mut s, window);
    (s, window)
}

/// The body that asks for the page with the draft that `page` shows.
fn draft_of(page: &Value) -> Value {
    json!({"base": page["base"], "edits": page["edits"]})
}

fn another_window(s: &mut App) -> WindowId {
    s.windows.add(WindowState::new(Opening {
        view: alfonso_core::views::initial_views(None).remove(0),
        rail_open: false,
        rail_place_rows: None,
        rail_list: Default::default(),
        focus: String::new(),
        alone: None,
        looks_only: false,
    }));
    *s.windows.ids().last().unwrap()
}

fn draft(s: &App) -> &PageDraft {
    s.data.routing_page.draft()
}

/// What was sent since the last look.
pub(crate) fn calls(s: &mut App) -> Vec<Request> {
    let calls = &mut Shown::quiet(&mut s.data.routing_page).calls;
    std::mem::take(calls.as_mut().unwrap())
}

/// The same after one more poll of a window.
fn sent(s: &mut App) -> Vec<Request> {
    travel(s);
    calls(s)
}

fn later(s: &mut App, seconds: u64) {
    pass(s, Duration::from_secs(seconds));
}

fn pass(s: &mut App, time: Duration) {
    let now = &mut Shown::quiet(&mut s.data.routing_page).now;
    *now.as_mut().unwrap() += time;
}

/// The values a window shows have stood still long enough to be asked about.
pub(crate) fn rested(s: &mut App) {
    pass(s, super::jobs::REST);
}

fn body(query: &impl serde::Serialize) -> Value {
    serde_json::to_value(query).unwrap()
}

/// The one request there is, which asks for the page, with its whole body.
#[track_caller]
pub(crate) fn page_asked(requests: Vec<Request>) -> (RequestId, Value) {
    let [Request::Page(request)] = &requests[..] else {
        panic!("expected one request for the page, not {requests:?}");
    };
    (request.id, body(&request.query))
}

pub(crate) fn answer_page(s: &mut App, id: RequestId, page: &Value) {
    take(&mut s.data, Answer::Page(id, Ok(decoded(page))));
}

pub(crate) fn fail_page(s: &mut App, id: RequestId, failure: Failure) {
    take(&mut s.data, Answer::Page(id, Err(failure)));
}

pub(crate) fn changed_settings() -> Failure {
    Failure::SettingsChanged(None)
}

/// A press on a model's rule.
pub(crate) fn never() -> AskedChange {
    AskedChange::Own(Change::Rule {
        target: Target::Model("openai/gpt-6.1-terra".into()),
        task: DELEGATED.into(),
        state: RuleState::Never,
    })
}

/// A press on another control.
pub(crate) fn best_effort() -> AskedChange {
    AskedChange::Own(Change::BelowBar {
        task: DELEGATED.into(),
        action: BelowBar::BestEffort,
    })
}
