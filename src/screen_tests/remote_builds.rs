//! Settings for building on a server, in whole windows. The Remote Builds
//! module (`motor`), and the remote runs group of AFT and Prefrontal (the
//! setting `/remote_exec` and everything under it), show while the last
//! clear answer for this account on this computer is positive. Each
//! answer here is a reply's bytes, decoded and held by the read the app
//! itself runs and handed to the read a poll started. No daemon, account,
//! build server or lease is reached: the window draws the design sample,
//! which has no connection, and the settings driver records the requests it
//! would send without sending them.
//!
//! Beside the three places stand settings the rule must leave alone: an
//! unrelated module with the same title and its own `/remote_exec` group, a
//! setting whose pointer only starts like the group's (`/remote_exec_extra`)
//! and one that ends in it (`/local/remote_exec`).

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use alfonso_core::gate::Gate;
use alfonso_core::panes::settings::editing::Draft;
use alfonso_core::panes::settings::review::PlanId;
use alfonso_core::panes::settings::{Page, words};
use alfonso_core::wire::Link;
use alfonso_core::wire::settings::{
    DraftKey, EditAction, Level, Modules, Show, decode_modules, decode_schema,
};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Map, Value, json};

use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::source::settings_reads::{Driver, Request, remote_builds_offline as offline};
use crate::state::{App, FIRST, Which};
use crate::views::{Component, SETTINGS_PLACE};

mod commands;
mod demand;
mod focus;
mod places;
mod reviews;
mod steady;

const MOTOR: &str = "motor";
/// An unrelated module whose catalog entry carries Remote Builds' title.
const TWIN: &str = "remote-builds-twin";
const AFT: &str = "aft";
const PREFRONTAL: &str = "prefrontal";
const TITLE: &str = "Remote Builds";

const ENABLED: &str = "/remote_exec/enabled";
const LIMIT: &str = "/remote_exec/limit";
const MODE: &str = "/remote_exec/mode";
/// A list inside the group, whose values have a page of their own.
const WORKERS: &str = "/remote_exec/workers";
const EXTRA: &str = "/remote_exec_extra";
const LOCAL: &str = "/local_limit";
const NESTED: &str = "/local/remote_exec";
const POOL: &str = "/pool";

/// The settings of the group, each with the words its row shows.
const GROUP: [(&str, &str); 4] = [
    (ENABLED, "Allow remote runs"),
    (LIMIT, "Remote run limit"),
    (MODE, "Remote run mode"),
    (WORKERS, "Remote worker names"),
];
/// The settings the rule never hides, each with the words its row shows:
/// AFT's three beside the group, and the twin's own group.
const KEPT: [(&str, &str); 3] = [
    (EXTRA, "Remote runner words"),
    (LOCAL, "Local remote limit"),
    (NESTED, "Local remote switch"),
];
const TWIN_SWITCH: &str = "Twin remote switch";
/// What the twin's own group is called. Its page shows the group's only
/// setting, which turns it on, under this name.
const TWIN_GROUP: &str = "Twin remote runs";

const START: i64 = 1_800_000_000_000;
const VALID: i64 = 660_000;
const ACCOUNT: &str = "00000000000000aa";

fn remote_runs() -> Value {
    json!({"type": "object", "title": "Remote runs", "properties": {
        "enabled": {"type": "boolean", "title": "Allow remote runs", "default": false},
        "limit": {"type": "integer", "title": "Remote run limit", "default": 1},
        "mode": {"type": "string", "title": "Remote run mode", "oneOf": [
            {"const": "fast", "title": "Fast"}, {"const": "careful", "title": "Careful"}
        ], "default": "fast"},
        "workers": {"type": "array", "title": "Remote worker names",
            "items": {"type": "string"}, "default": ["builder"]}
    }})
}

fn pool() -> Value {
    json!({"type": "integer", "title": "Build pool", "default": 2})
}

/// Each module's settings as its schema declares them.
fn properties(module: &str) -> Value {
    match module {
        MOTOR => json!({"pool": pool()}),
        TWIN => json!({
            "pool": pool(),
            "remote_exec": {"type": "object", "title": TWIN_GROUP, "properties": {
                "enabled": {"type": "boolean", "title": TWIN_SWITCH, "default": false}
            }}
        }),
        AFT => json!({
            "remote_exec": remote_runs(),
            "remote_exec_extra": {"type": "string", "title": "Remote runner words", "default": ""},
            "local_limit": {"type": "integer", "title": "Local remote limit", "default": 1},
            "local": {"type": "object", "title": "Local", "properties": {
                "remote_exec": {"type": "boolean", "title": "Local remote switch", "default": true}
            }}
        }),
        PREFRONTAL => json!({"remote_exec": remote_runs()}),
        _ => unreachable!("no settings for {module}"),
    }
}

fn roster() -> Modules {
    let entry = |id: &str, name: &str| json!({"module_id": id, "display_name": name, "status": "adopted", "gated": true});
    let modules = json!({"stamped": true, "modules": [
        entry(MOTOR, TITLE), entry(TWIN, TITLE), entry(AFT, "AFT"), entry(PREFRONTAL, "Prefrontal")
    ]});
    decode_modules(&serde_json::to_vec(&modules).unwrap()).unwrap()
}

/// The defaults of `properties`, whose pointers start at `at`, with the
/// default layer as the source of each setting that holds a value.
fn defaults(properties: &Value, at: &str, sources: &mut Map<String, Value>) -> Value {
    let mut values = Map::new();
    for (name, field) in properties.as_object().expect("properties") {
        let pointer = format!("{at}/{name}");
        let value = match field.get("properties") {
            Some(members) => defaults(members, &pointer, sources),
            None => {
                sources.insert(pointer, json!("default"));
                field["default"].clone()
            }
        };
        values.insert(name.clone(), value);
    }
    Value::Object(values)
}

/// `module`'s settings with `properties` as the person's own settings
/// read them, every one at its default, and as read through the fleet.
fn install(s: &mut App, module: &str, properties: Value) {
    let raw = json!({
        "module_id": module, "schema_digest": format!("{module}-schema"),
        "schema": {"type": "object", "properties": properties}
    });
    let schema = decode_schema(&serde_json::to_vec(&raw).unwrap()).unwrap();
    let mut sources = Map::new();
    let effective = defaults(&properties, "", &mut sources);
    let show = |through: Option<&str>| -> Show {
        serde_json::from_value(json!({
            "module_id": module, "through": through, "base_generation": 1, "stamped": true,
            "effective": effective, "sources": sources,
            "layers": [{"layer": "default", "document": effective}]
        }))
        .unwrap()
    };
    let (shown, above) = (show(None), show(Some("fleet")));
    s.data.settings.schemas.insert(module.into(), Ok(schema));
    Driver::sample_shows(&mut s.data, &key(module), shown, above);
}

/// Settings over the design sample in the first window, on `page`, with
/// every module's settings read. The window's gate lets a press through.
fn set_up(s: &mut App, page: Page) {
    s.settings_reads.calls = Some(Vec::new());
    s.settings_reads.now = Some(Instant::now());
    *s.data.link = Link::Connected {
        modules: 4,
        ready: 4,
    };
    s.show_view_keyed(SETTINGS_PLACE);
    s.windows.first_mut().panes.settings.page = page;
    s.data.settings.modules = Some(Ok(roster()));
    for module in [MOTOR, TWIN, AFT, PREFRONTAL] {
        install(s, module, properties(module));
    }
    s.test_clock = Some(Rc::new(Cell::new(START)));
    *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
}

/// One window on Settings' `page`. No catalog is observed yet, so no
/// Remote Builds read can start.
fn fleet(page: Page) -> Runtime<App> {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| set_up(s, page));
    settle(&mut rt, 3);
    rt
}

fn key(module: &str) -> DraftKey {
    DraftKey::new(module, Level::User)
}

/// A reply of the Remote Builds read, checked at `checked` and good for
/// the eleven minutes the service gives.
fn reply(eligible: Option<bool>, account: Option<&str>, checked: i64) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "eligible": eligible, "account_ref": account,
        "checked_at_ms": checked, "valid_until_ms": checked + VALID
    }))
    .unwrap()
}

fn positive(account: &str, checked: i64) -> Vec<u8> {
    reply(Some(true), Some(account), checked)
}

/// Opens the simulated catalog watch and observes its listing, which lets
/// the next poll with a window on Settings start the read.
fn observe(rt: &mut Runtime<App>) -> offline::Watch {
    let mut watch = None;
    rt.update(|s, _| watch = Some(offline::Watch::observe(&mut s.data)));
    watch.unwrap()
}

/// Answers the read in flight with `reply`'s bytes once one is, and draws
/// the answer. Fails if none starts within two seconds.
#[track_caller]
fn answer(rt: &mut Runtime<App>, reply: Vec<u8>) {
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        let mut answered = false;
        rt.update(|s, _| answered = offline::answer(&mut s.data, &reply));
        if answered {
            break;
        }
        assert!(Instant::now() < until, "no Remote Builds read started");
        rt.frame(0.);
    }
    settle(rt, 3);
}

/// Draws several frames and says whether a Remote Builds read is in
/// flight then. A read found is answered with nothing usable.
fn reads(rt: &mut Runtime<App>) -> bool {
    settle(rt, 4);
    let mut started = false;
    rt.update(|s, _| started = offline::answer(&mut s.data, b"{}"));
    settle(rt, 2);
    started
}

/// Observes the catalog and answers the read it starts with a positive for
/// [`ACCOUNT`], checked now.
#[track_caller]
fn grant(rt: &mut Runtime<App>) -> offline::Watch {
    let watch = observe(rt);
    let now = clock(rt).get();
    answer(rt, positive(ACCOUNT, now));
    assert!(proof(rt).is_some(), "a fresh positive is held");
    watch
}

fn deny(rt: &mut Runtime<App>, watch: &offline::Watch) {
    rt.update(|s, _| {
        watch.end(&mut s.data);
        watch.relist(&mut s.data);
    });
    let now = clock(rt).get();
    answer(rt, reply(Some(false), Some(ACCOUNT), now));
    assert_eq!(proof(rt), None);
}

fn proof(rt: &Runtime<App>) -> Option<u64> {
    rt.state.data.remote_builds.proof_revision()
}

fn clock(rt: &Runtime<App>) -> Rc<Cell<i64>> {
    rt.state
        .test_clock
        .clone()
        .expect("the window's wall clock")
}

#[track_caller]
fn wait_for(rt: &mut Runtime<App>, reached: impl Fn(&Runtime<App>) -> bool) {
    let until = Instant::now() + Duration::from_secs(2);
    while !reached(rt) {
        assert!(
            Instant::now() < until,
            "the window did not reach the expected state"
        );
        rt.frame(0.);
    }
}

fn settings_pane(s: &App, which: impl Which) -> Option<u64> {
    s.shown_panes(which)
        .into_iter()
        .find_map(|(pane, part)| (part == Component::Settings).then_some(pane))
}

fn pane(rt: &Runtime<App>) -> u64 {
    settings_pane(&rt.state, FIRST).expect("the window shows Settings")
}

fn control_key(pane: u64, path: &str) -> String {
    format!("settings-value-{pane}-{path}")
}

fn nav_key(pane: u64, module: &str) -> String {
    format!("settings-nav-{pane}-module-{module}")
}

fn search_key(pane: u64) -> String {
    format!("settings-search-{pane}")
}

/// The foot's controls and first line.
const REVIEW: &str = crate::panes::settings::review::REVIEW;
const DISCARD: &str = "settings-discard";
const SUMMARY: &str = "settings-edits-summary";
const APPLY: &str = crate::dialog::settings_review::APPLY;

fn control(rt: &Runtime<App>, path: &str) -> bool {
    rect_of(rt, &control_key(pane(rt), path)).is_some()
}

fn in_list(rt: &Runtime<App>, module: &str) -> bool {
    rect_of(rt, &nav_key(pane(rt), module)).is_some()
}

/// Whether `words` are drawn anywhere in the window.
fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| !element.exiting && element.text.as_deref() == Some(words))
}

fn text_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| !element.exiting && element.key.as_deref() == Some(key))
        .and_then(|element| element.text)
}

/// Whether the control drawn under `key` can't be pressed or reached.
fn disabled(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.key.as_deref() == Some(key) && !element.focusable)
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.key)
}

/// The page the window holds as its own, which may differ from the one it
/// draws while the rule withholds it.
fn own_page(rt: &Runtime<App>) -> Page {
    rt.state.windows.first().panes.settings.page.clone()
}

fn draft(rt: &Runtime<App>, module: &str) -> Option<Draft> {
    rt.state.data.settings.drafts.get(&key(module)).cloned()
}

fn change(rt: &Runtime<App>, module: &str, path: &str) -> Option<EditAction> {
    draft(rt, module).and_then(|draft| draft.change_at(path).cloned())
}

fn calls(rt: &Runtime<App>) -> &[Request] {
    rt.state.settings_reads.calls.as_deref().unwrap()
}

fn plans(rt: &Runtime<App>) -> Vec<PlanId> {
    calls(rt)
        .iter()
        .filter_map(|call| match call {
            Request::LevelPlan { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect()
}

fn applies(rt: &Runtime<App>) -> usize {
    calls(rt)
        .iter()
        .filter(|call| matches!(call, Request::LevelApply { .. }))
        .count()
}

fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt, 3);
}

fn push(rt: &mut Runtime<App>, key: Key) {
    press(rt, key, Mods::default());
}

/// A click on what is drawn under `key`, which must be drawn.
#[track_caller]
fn click_on(rt: &mut Runtime<App>, key: &str) {
    let at = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click(rt, at);
    settle(rt, 3);
}

/// Clicks the field drawn under `key`, selects all it holds and types
/// `text` over it.
#[track_caller]
fn type_over(rt: &mut Runtime<App>, key: &str, text: &str) {
    click_on(rt, key);
    press(
        rt,
        Key::Command('a'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    push(rt, Key::Text(text.into()));
}

/// Types `text` over the value of the setting at `path` on the page shown.
#[track_caller]
fn type_into(rt: &mut Runtime<App>, path: &str, text: &str) {
    let field = control_key(pane(rt), path);
    type_over(rt, &field, text);
}

/// A click on `module`'s row in the list of pages.
#[track_caller]
fn click_nav(rt: &mut Runtime<App>, module: &str) {
    let row = nav_key(pane(rt), module);
    click_on(rt, &row);
}

/// Types `words` over whatever the search box holds.
fn search(rt: &mut Runtime<App>, words: &str) {
    let field = search_key(pane(rt));
    type_over(rt, &field, words);
    settle(rt, 3);
}

/// What the foot says of `module`'s draft of `count` changes.
fn unsaved(rt: &Runtime<App>, module: &str, count: usize) -> String {
    let target = crate::panes::settings::review::target(&rt.state, FIRST, &key(module));
    words::unsaved_at(count, &target)
}

/// The command list's words for opening `module`'s page.
fn command_label(rt: &Runtime<App>, module: &str) -> String {
    use alfonso_core::panes::settings as rules;
    let s = &rt.state;
    let row = rules::module_row(&s.data.settings, module).expect("a listed module");
    rules::module_command(row, &s.data.module_names)
}

/// The labels of the rows the open command list shows.
fn command_rows(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| e.role == "option" && e.path.contains("command-list") && !e.exiting)
        .filter_map(|e| e.label)
        .collect()
}

/// Opens the command list and types `words` into it.
fn command_list(rt: &mut Runtime<App>, words: &str) {
    rt.update(|s, _| crate::panes::commands::open(s, FIRST));
    settle(rt, 3);
    push(rt, Key::Text(words.into()));
}

fn commands_open(rt: &Runtime<App>) -> bool {
    matches!(
        *rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::Commands(_))
    )
}

#[track_caller]
fn close_dialog(rt: &mut Runtime<App>) {
    for _ in 0..4 {
        if rt.state.windows.first().dialog.is_none() {
            return;
        }
        push(rt, Key::Escape);
    }
    panic!("the dialog stays open");
}
