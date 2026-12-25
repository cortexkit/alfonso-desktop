use alfonso_core::model::Source;
use alfonso_core::stack::{Here, Start, Started};
use alfonso_core::views::STATUS_PAGE_PLACE;
use alfonso_core::wire::{
    Link,
    health::{Health, MODULES_COMMAND, ModuleNames},
    recognition::{Cdhash, Recovery},
    reconnect::{NO_LINK, TRY_COMMAND},
};
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};
use serde_json::Value;

use super::*;
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use crate::source::connection::testing::LinkControl;
use crate::source::stack::Read;

const REASON: &str = "CortexKit isn’t running on this computer.";
const LINKED: Link = Link::Connected {
    modules: 4,
    ready: 3,
};

const HEALTH_OK_DEGRADED: &str =
    include_str!("../../fixtures/supervisor-health-v1/health-ok-degraded.jsonl");
const ROSTER_OK_DEGRADED: &str =
    include_str!("../../fixtures/supervisor-health-v1/list-ok-degraded.jsonl");
const HEALTH_SUMMARY: &str =
    include_str!("../../fixtures/supervisor-health-v1/health-summary.jsonl");
const HEALTH_FAILING_UNKNOWN: &str =
    include_str!("../../fixtures/supervisor-health-v1/health-failing-unknown.jsonl");
const ROSTER_FAILING_UNKNOWN: &str =
    include_str!("../../fixtures/supervisor-health-v1/list-failing-unknown.jsonl");

/// The module rows of a recorded reply: each sample's second line.
fn rows(sample: &str) -> Vec<Value> {
    let mut reply: Value = serde_json::from_str(sample.lines().nth(1).expect("a reply")).unwrap();
    serde_json::from_value(reply["modules"].take()).unwrap()
}

/// The daemon's recorded health and roster samples (in
/// `fixtures/supervisor-health-v1/`): only the healthy module, or one
/// module degraded, one failing and one not checked yet beside it.
fn health(healthy: bool) -> Health {
    let mut reports = rows(HEALTH_OK_DEGRADED);
    let mut roster = rows(ROSTER_OK_DEGRADED);
    if healthy {
        // Keep the healthy row and its roster entry from the mixed sample.
        reports.retain(|row| row["status"] == "ok");
        roster.retain(|row| row["module_id"] == "northstar");
    } else {
        reports.splice(0..0, rows(HEALTH_FAILING_UNKNOWN));
        roster.extend(rows(ROSTER_FAILING_UNKNOWN));
    }
    let mut health = Health::default();
    health.set_entries(Ok(serde_json::from_value(Value::Array(reports)).unwrap()));
    health.set_roster(Ok(serde_json::from_value(Value::Array(roster)).unwrap()));
    health
}

/// The recorded sample whose degraded module gives a summary for the person
/// beside its detail for troubleshooting.
fn with_summary() -> Health {
    let mut health = Health::default();
    health.set_entries(Ok(serde_json::from_value(Value::Array(rows(
        HEALTH_SUMMARY,
    )))
    .unwrap()));
    health
}

/// Shows the page about the modules in a window connected to `modules`
/// modules, whose last health read gave `health`.
fn page_reporting(s: &mut App, modules: usize, health: Health) {
    s.model.source = Source::Live;
    *s.data.link = Link::Connected { modules, ready: 1 };
    *s.data.health = health;
    s.show_view(STATUS_PAGE_PLACE);
}

fn showing_page(rt: &Runtime<App>) -> bool {
    rt.state.view_of(crate::state::FIRST).id == STATUS_PAGE_PLACE
}

fn window() -> Runtime<App> {
    // Tall enough that Settings stands on the rail instead of folding into
    // More, since a test here opens it from there.
    window_of((1200., 1080.))
}

fn live_window() -> (Runtime<App>, LinkControl) {
    let mut rt = window();
    let (live, control) = LinkControl::start();
    rt.update(|s, _| {
        s.model.source = Source::Live;
        *s.data.link = Link::Connecting;
        *s.live = Some(live);
    });
    settle(&mut rt, 3);
    (rt, control)
}

fn refresh(rt: &mut Runtime<App>) {
    rt.update(|_, _| {});
    settle(rt, 3);
}

fn failed() -> (Runtime<App>, LinkControl, impl FnOnce()) {
    let (mut rt, control) = live_window();
    control
        .attempt()
        .send(Link::Unavailable(REASON.into()))
        .unwrap();
    let timer = control.timer(1);
    refresh(&mut rt);
    (rt, control, timer)
}

fn keyed(rt: &Runtime<App>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not drawn"))
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn click_key(rt: &mut Runtime<App>, key: &str) {
    let at = keyed(rt, key).rect;
    click(rt, at);
    settle(rt, 3);
}

fn query(rt: &mut Runtime<App>, words: &str) {
    press(rt, Key::Command('k'));
    press(rt, Key::Text(words.into()));
}

fn option(rt: &Runtime<App>, words: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.role == "option" && !e.exiting && e.label.as_deref() == Some(words))
}

/// The module ids the page's strip names, from top to bottom: each line
/// there has a button to its module's details.
fn attention_lines(rt: &Runtime<App>) -> Vec<String> {
    let mut lines: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            let module = e.key.as_deref()?.strip_prefix("status-details-")?;
            Some((e.rect[1], module.to_string()))
        })
        .collect();
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    lines.into_iter().map(|(_, module)| module).collect()
}

/// The page's list row for `module`.
fn module_row(rt: &Runtime<App>, module: &str) -> ElementInfo {
    let end = format!("-{module}");
    rt.elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.key.as_deref().is_some_and(|key| {
                    key.starts_with("status-module-button-") && key.ends_with(&end)
                })
        })
        .unwrap_or_else(|| panic!("{module} has no row on the page"))
}

#[test]
fn the_status_word_opens_the_page_which_draws_each_new_health_report() {
    let mut rt = window();
    rt.update(|s, _| {
        *s.data.link = LINKED;
        *s.data.health = health(true);
    });
    refresh(&mut rt);
    let word = keyed(&rt, "link");
    assert_eq!(word.role, "button");
    assert!(!word.focusable, "it has no tab stop in the desktop app");
    assert_eq!(
        word.label.as_deref(),
        Some("CortexKit connected · 1 of 1 modules healthy")
    );
    assert!(!showing_page(&rt));
    click_key(&mut rt, "link");
    assert!(showing_page(&rt), "the status word opened the page");
    assert!(rt.state.windows.first().dialog.is_none(), "and no dialog");
    assert_eq!(attention_lines(&rt), Vec::<String>::new());

    // The page already shown draws the next reports without opening again.
    rt.update(|s, _| *s.data.health = health(false));
    refresh(&mut rt);
    let mut lines = attention_lines(&rt);
    lines.sort();
    assert_eq!(lines, ["bluebird", "sundial"]);
}

#[test]
fn the_page_names_modules_by_catalog_display_names_and_falls_back_to_id() {
    let catalog: subc_client_rs::CatalogList = serde_json::from_str(
        r#"{"op":"catalog.list","generation":7,"modules":[
          {"module_id":"bluebird","display_name":"Bluebird Queue","roles":[],"control_ops":[]},
          {"module_id":"raincloud","display_name":"Raincloud Index","roles":[],"control_ops":[]},
          {"module_id":"sundial","roles":[],"control_ops":[]}
        ]}"#,
    )
    .unwrap();
    let mut rt = window();
    rt.update(|s, _| {
        page_reporting(s, 4, health(false));
        s.data
            .apply_module_names(ModuleNames::from_catalog(&catalog));
    });
    refresh(&mut rt);

    assert_eq!(
        keyed(&rt, "status-details-bluebird").label.as_deref(),
        Some("Details of Bluebird Queue"),
        "the strip names the module by its declared display name"
    );
    assert_eq!(
        keyed(&rt, "status-details-sundial").label.as_deref(),
        Some("Details of sundial")
    );
    let raincloud = module_row(&rt, "raincloud").label;
    assert!(
        raincloud
            .as_deref()
            .is_some_and(|label| label.starts_with("Raincloud Index, ")),
        "the module not checked yet is listed by its name: {raincloud:?}"
    );
}

#[test]
fn the_page_offers_the_command_a_health_summary_gives() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| page_reporting(s, 2, with_summary()));
    refresh(&mut rt);
    assert_eq!(attention_lines(&rt), ["bluebird"]);
    assert_eq!(
        keyed(&rt, "status-copy-bluebird").label.as_deref(),
        Some("Copy the command for bluebird")
    );
    assert!(
        top_of(&rt, "ck health bluebird").is_some(),
        "the command has its line"
    );
}

#[test]
fn a_live_view_shows_the_connection_and_failure_then_comes_back_on_a_link() {
    let (mut rt, control) = live_window();
    let pane = crate::holder::pane_key(rt.state.view_of(crate::state::FIRST).root.panes()[0].0);
    assert_eq!(
        keyed(&rt, "no-link").label.as_deref(),
        Some("Connecting to CortexKit. CortexKit runs your Fonsos on this computer.")
    );
    assert!(rect_of(&rt, "connect-now").is_none());
    assert!(rect_of(&rt, &pane).is_none());
    for edge in ["title-bar", "rail", "status"] {
        assert!(
            rect_of(&rt, edge).is_some(),
            "the notice replaced the {edge}"
        );
    }
    control
        .attempt()
        .send(Link::Unavailable(REASON.into()))
        .unwrap();
    let next = control.timer(1);
    refresh(&mut rt);
    assert_eq!(keyed(&rt, "no-link-reason").text.as_deref(), Some(REASON));
    assert_eq!(keyed(&rt, "link").help.as_deref(), Some(REASON));
    click_key(&mut rt, "open-settings");
    assert!(
        rect_of(&rt, "no-link").is_none(),
        "Settings draws without a link"
    );
    rt.update(|s, tx| {
        let id = s.views()[0].id.clone();
        s.open_view_keyed(&id, tx);
    });
    refresh(&mut rt);
    assert!(rect_of(&rt, "no-link").is_some());

    next();
    control.drain_wakes();
    control.attempt().send(LINKED).unwrap();
    control.wait_for_wake();
    refresh(&mut rt);
    assert!(rect_of(&rt, "no-link").is_none());
    assert!(rect_of(&rt, &pane).is_some(), "the original view came back");
}

#[test]
fn the_design_sample_never_shows_the_notice_even_with_an_unavailable_link() {
    let mut rt = window();
    rt.update(|s, _| {
        *s.data.link = Link::Unavailable(REASON.into());
        assert!(s.sample());
        *s.connection_scene = true;
    });
    refresh(&mut rt);
    assert!(
        rect_of(&rt, "no-link").is_none(),
        "the notice covered the design sample"
    );

    rt.update(|s, _| {
        s.model.source = Source::Live;
        *s.connection_scene = false;
    });
    refresh(&mut rt);
    assert!(
        rect_of(&rt, "no-link").is_none(),
        "this window never started a connection"
    );
}

#[test]
fn a_second_press_cannot_start_another_try_while_try_now_is_out() {
    let (mut rt, control, old_timer) = failed();
    assert_eq!(keyed(&rt, "connect-now").label.as_deref(), Some("Try now"));
    click_key(&mut rt, "connect-now");
    let manual = control.attempt();
    let busy = keyed(&rt, "connect-now");
    assert_eq!(busy.label.as_deref(), Some("Trying…"));
    assert!(!busy.focusable);
    click_key(&mut rt, "connect-now");
    control.assert_no_attempt();

    // The command is still offered in this link state, so unlike the
    // disabled button it reaches the same action a second time.
    query(&mut rt, TRY_COMMAND);
    assert!(option(&rt, TRY_COMMAND).is_some());
    press(&mut rt, Key::Enter);
    control.assert_no_attempt();

    manual.send(Link::Unavailable(REASON.into())).unwrap();
    let replacement = control.timer(2);
    old_timer();
    control.assert_no_attempt();
    replacement();
    let timed = control.attempt();
    refresh(&mut rt);
    assert_eq!(keyed(&rt, "connect-now").label.as_deref(), Some("Trying…"));
    control.assert_no_attempt();
    timed.send(Link::Unavailable(REASON.into())).unwrap();
    let _next = control.timer(3);
    refresh(&mut rt);
    assert_eq!(keyed(&rt, "connect-now").label.as_deref(), Some("Try now"));
}

#[test]
fn the_commands_open_the_page_and_start_a_try_only_when_their_link_state_offers_them() {
    let (mut rt, control) = live_window();
    query(&mut rt, TRY_COMMAND);
    assert!(option(&rt, TRY_COMMAND).is_none());
    press(&mut rt, Key::Escape);
    press(&mut rt, Key::Escape);
    control
        .attempt()
        .send(Link::Unavailable(REASON.into()))
        .unwrap();
    let _old_timer = control.timer(1);
    refresh(&mut rt);
    query(&mut rt, TRY_COMMAND);
    assert!(option(&rt, TRY_COMMAND).is_some());
    assert!(top_of(&rt, "APP").is_some());
    press(&mut rt, Key::Enter);
    let manual = control.attempt();
    control.drain_wakes();
    manual.send(LINKED).unwrap();
    control.wait_for_wake();
    refresh(&mut rt);

    query(&mut rt, TRY_COMMAND);
    assert!(option(&rt, TRY_COMMAND).is_none());
    press(&mut rt, Key::Escape);
    press(&mut rt, Key::Escape);
    query(&mut rt, MODULES_COMMAND);
    assert!(top_of(&rt, "VIEWS").is_some());
    let row = option(&rt, MODULES_COMMAND).expect("the list offers the page by its name");
    click(&mut rt, row.rect);
    settle(&mut rt, 3);
    assert!(showing_page(&rt), "the command opened the page");
    assert!(rt.state.windows.first().dialog.is_none(), "and no dialog");
    control.assert_no_attempt();
}

/// Subconscious answered but doesn't recognise this copy of Alfonso. Even on
/// a computer whose files said at startup that CortexKit isn't set up, the
/// window then offers neither setup, nor a start of the service, nor the
/// notice's try, and asks `ck` nothing: the page for such a copy stands in
/// place of the frame that has them. The tries go on by their own timer.
#[test]
fn an_answer_that_does_not_recognise_this_copy_offers_no_start_no_setup_and_no_try() {
    let cdhash = Cdhash::read(&"0a".repeat(20)).unwrap();
    for state in [
        Recovery::Untrusted {
            cdhash,
            can_ask: true,
        },
        Recovery::Installed,
        Recovery::Unchecked { cdhash: None },
    ] {
        let (mut rt, control) = live_window();
        rt.update(|s, _| *s.data.stack_hint = Here::NotSetUp);
        refresh(&mut rt);
        assert!(rect_of(&rt, welcome::WELCOME).is_some());
        let checks = rt.state.service.hint_checks;

        control
            .attempt()
            .send(Link::Recovery(state.clone()))
            .unwrap();
        let timer = control.timer(1);
        refresh(&mut rt);
        for key in [welcome::WELCOME, "no-link", START_BUTTON, "connect-now"] {
            assert!(rect_of(&rt, key).is_none(), "{state:?}: {key} is drawn");
        }
        assert!(rect_of(&rt, recovery::RECOVERY).is_some(), "{state:?}");
        assert!(top_of(&rt, NO_LINK).is_none(), "{state:?}");
        assert!(rect_of(&rt, "link").is_none(), "{state:?}");
        // The command list's shortcut opens nothing behind the page.
        query(&mut rt, TRY_COMMAND);
        assert!(option(&rt, TRY_COMMAND).is_none(), "{state:?}");
        assert!(rt.state.windows.first().dialog.is_none(), "{state:?}");
        control.assert_no_attempt();
        assert_eq!(rt.state.service.hint_checks, checks, "{state:?}");

        // A later try that finds nothing to connect to asks `ck` again.
        timer();
        control
            .attempt()
            .send(Link::Unavailable(REASON.into()))
            .unwrap();
        let _next = control.timer(2);
        refresh(&mut rt);
        assert!(rect_of(&rt, "no-link").is_some(), "{state:?}");
        assert_eq!(rt.state.service.hint_checks, checks + 1, "{state:?}");
    }
}

#[test]
fn a_service_start_is_over_once_subconscious_answers_without_recognising_this_copy() {
    let (mut rt, control, timer) = failed();
    rt.update(|s, _| {
        s.service.plays_starts = true;
        assert!(
            s.service
                .start(&mut s.data, None, crate::instance::Run::default())
        );
    });
    refresh(&mut rt);
    assert_eq!(rt.state.data.stack.start, Start::Waiting);

    timer();
    control
        .attempt()
        .send(Link::Recovery(Recovery::Installed))
        .unwrap();
    let _next = control.timer(2);
    refresh(&mut rt);
    assert_eq!(*rt.state.data.stack, Read::default());
    // `ck` can still report on that start. Nobody waits for it any more, so
    // it changes nothing and asks for no try of its own.
    rt.update(|s, _| s.service.finish_start(&mut s.data, Started::Yes));
    refresh(&mut rt);
    assert_eq!(*rt.state.data.stack, Read::default());
    control.assert_no_attempt();
}

#[test]
fn scripted_retry_presses_start_no_try_but_the_timer_still_can() {
    let (mut rt, control, timer) = failed();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    click_key(&mut rt, "connect-now");
    assert_eq!(keyed(&rt, "connect-now").label.as_deref(), Some("Try now"));
    query(&mut rt, TRY_COMMAND);
    press(&mut rt, Key::Enter);
    control.assert_no_attempt();
    timer();
    let _timed = control.attempt();
}

#[test]
fn a_notice_at_rest_adds_no_frame_wake_between_timed_tries() {
    let (mut rt, control, timer) = failed();
    control.drain_wakes();
    assert!(rect_of(&rt, "no-link").is_some());
    let minute = rt
        .wake_deadline()
        .expect("the window already updates its clock once a minute");
    assert!((59.9..61.).contains(&minute), "an extra wake at {minute}");
    assert!(!rt.frame(0.9), "the quiet notice drew another frame");
    assert_eq!(rt.wake_deadline(), Some(minute));
    assert_eq!(control.drain_wakes(), 0);
    timer();
    let _timed = control.attempt();
    assert_eq!(
        control.drain_wakes(),
        1,
        "starting the timed try changed the button"
    );
}
