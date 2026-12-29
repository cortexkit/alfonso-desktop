//! A Catalog review's first sign-in to Slack or Google Workspace made with
//! the person's own OAuth app, driven as the person drives it. The review
//! is Service Connections' published example for each service
//! (`fixtures/plugin-review-v2`), the vault's catalog and description are
//! the recorded ones that mark both services as needing the person's own
//! app (`fixtures/login-providers-own-client-v1`,
//! `fixtures/connect-flow-v1.5`), and the route is played back with the
//! recorded `login.start` answers (`fixtures/own-client-start-v1`). The
//! service's catalog entry carries the id the recorded start used, and
//! where a test sends the recorded request exactly, the plugin's listed
//! permissions are the recorded request's. What each control sends, once,
//! and what it never sends. The recorder keeps a start's bytes to compare
//! and never prints them.

use std::cell::RefCell;

use alfonso_core::connect::Need;
use alfonso_core::gate::Gate;
use alfonso_core::sign_ins::state::{
    Effect, PanelPhase, SessionWatch, WriteBody, WriteId, WriteKind,
};
use rune::{Key, Runtime};
use serde_json::{Value, json};

use super::{App, focused, key, text, wait};
use crate::panes::catalog::review::BODY_KEY;
use crate::panes::catalog::review_scenes::permissions;
use crate::panes::document::outside::Action;
use crate::panes::sign_ins::card_setup::{self, BACK, CANCEL, CONTINUE, PREFIX};
use crate::panes::sign_ins::connect::button_key;
use crate::panes::sign_ins::route::{self, Arrival};
use crate::panes::sign_ins::{personal, scenes, session};
use crate::screen_tests::{click, rect_of, window_of};

#[derive(Default)]
struct Recording {
    writes: Vec<(WriteId, WriteKind)>,
    /// Each start's body as sent. A start made with the person's own app
    /// holds its secret: compared, never printed.
    starts: Vec<Vec<u8>>,
    session: Option<SessionWatch>,
}

thread_local! {
    static ROUTE: RefCell<Recording> = RefCell::new(Recording::default());
}

fn record(effect: Effect) {
    ROUTE.with_borrow_mut(|route| match effect {
        Effect::Read(_) | Effect::WatchInventory(_) => {}
        Effect::WatchSession(watch) => route.session = Some(watch),
        Effect::Write { id, kind, body } => {
            if kind == WriteKind::Start {
                route.starts.push(match &body {
                    WriteBody::Key((_, _, body)) => body.as_ref().to_vec(),
                    WriteBody::Plain((_, _, body)) => body.clone(),
                    WriteBody::Secret(_) => Vec::new(),
                });
            }
            route.writes.push((id, kind));
        }
        Effect::AtHome { .. } | Effect::OpenPage(_) | Effect::CopyText(_) => {
            panic!("a window effect went to the route")
        }
    });
}

fn writes() -> Vec<WriteKind> {
    ROUTE.with_borrow(|route| route.writes.iter().map(|(_, kind)| *kind).collect())
}

fn last_start() -> WriteId {
    ROUTE.with_borrow(|route| {
        route
            .writes
            .iter()
            .rfind(|(_, kind)| *kind == WriteKind::Start)
            .unwrap()
            .0
    })
}

/// The service a review's plugin needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Service {
    Slack,
    Google,
}

impl Service {
    fn provider(self) -> &'static str {
        match self {
            Self::Slack => "slack",
            Self::Google => "google-workspace",
        }
    }

    /// The recorded new sign-in with the person's own app.
    fn case(self) -> &'static str {
        match self {
            Self::Slack => "slack_new_id",
            Self::Google => "google-workspace_new_id",
        }
    }

    /// Service Connections' published example of a plugin needing it.
    fn sample(self) -> &'static str {
        match self {
            Self::Slack => permissions::SLACK,
            Self::Google => permissions::FIRST_INSTALL,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Slack => "Sign in to Slack",
            Self::Google => "Sign in to Google Workspace",
        }
    }
}

/// The recorded case of `service`'s new sign-in: the request with the
/// client values it was made with, the vault's answer and its ending.
fn recorded(service: Service) -> Value {
    let all: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/own-client-start-v1/cases.json"
    ))
    .unwrap();
    all["cases"][service.case()].clone()
}

fn param(service: Service, name: &str) -> String {
    recorded(service)["request"]["params"][name]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The recorded start's own permissions, as a plugin lists them.
fn recorded_scopes(service: Service) -> Value {
    recorded(service)["request"]["params"]["scopes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|scope| json!({"scope": scope, "label": null}))
        .collect()
}

/// The one `login.start` the step's Continue sends with the recorded
/// client values: the service, a new account under the catalog entry's
/// id, the permissions `scopes`, then the two values.
fn expected_start(service: Service, scopes: &Value) -> Vec<u8> {
    format!(
        concat!(
            r#"{{"method":"login.start","params":{{"provider":"{}","replace":false,"id":{},"#,
            r#""scopes":{},"client_id":{},"client_secret":{}}}}}"#
        ),
        service.provider(),
        serde_json::to_string(&param(service, "id")).unwrap(),
        serde_json::to_string(scopes).unwrap(),
        serde_json::to_string(&param(service, "client_id")).unwrap(),
        serde_json::to_string(&param(service, "client_secret")).unwrap(),
    )
    .into_bytes()
}

/// Whether the starts sent are exactly `count` of `expected`. Says which
/// way they differ without showing what they hold.
fn sent_starts(count: usize, expected: &[u8]) {
    ROUTE.with_borrow(|route| {
        assert_eq!(route.starts.len(), count, "how many starts were sent");
        assert!(
            route.starts.iter().all(|start| start == expected),
            "a start sent isn't the expected one"
        );
    });
}

/// The recorded own-client catalog, with `service`'s entry under the
/// recorded start's id.
fn catalog(service: Service) -> Value {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/login-providers-own-client-v1/login-providers.json"
    ))
    .unwrap();
    let mut catalog = sample["cases"]["desktop"]["body"].clone();
    let entry = catalog["result"]["providers"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|entry| entry["provider"] == service.provider() && entry["client"] == "own")
        .unwrap();
    entry["id"] = json!(param(service, "id"));
    catalog
}

/// The vault's recorded description of both services, `service` not yet
/// connected.
fn described(service: Service) -> Vec<u8> {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/connect-flow-v1.5/connect-describe.json"
    ))
    .unwrap();
    let mut body = sample["cases"]["desktop"]["body"].clone();
    body["result"]["providers"][service.provider()]["connected"] = json!(false);
    serde_json::to_vec(&body).unwrap()
}

fn place_rows() -> Vec<Value> {
    vec![scenes::connector(
        "claude",
        "Claude",
        "ai_models",
        "ok",
        Some("anthropic"),
        false,
    )]
}

/// The review's one need, under the reference the review lists it.
fn need(service: Service) -> Need {
    Need {
        provider: service.provider().into(),
        connect_ref: "<connect-ref-1>".into(),
        resource: None,
    }
}

/// The published example of a plugin needing `service`, its listed
/// permissions the recorded start's when `recorded` is set.
fn fact(service: Service, recorded: bool) -> Value {
    let mut fact = permissions::fact(service.sample());
    if recorded {
        fact["connector"]["scopes"] = recorded_scopes(service);
    }
    fact
}

/// Puts the review of `fact` over the window, and gives the vault the list
/// `rows`, the catalog and the description, as reads would.
fn show_review(s: &mut App, service: Service, fact: Value, rows: Vec<Value>) {
    permissions::show_fact(s, fact);
    s.panes.sign_ins.vault = scenes::inventory_with_catalog(rows, catalog(service)).0;
    s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    let body = described(service);
    crate::panes::sign_ins::connect_samples::described_as(s, &[need(service)], &body);
}

/// A settled window of `size` showing the review of a plugin needing
/// `service`, with the list `rows` and a recorder in place of the vault.
fn window_with(size: (f32, f32), service: Service, fact: Value, rows: Vec<Value>) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.use_clipboard(&rune::clipboard::memory());
    ROUTE.with_borrow_mut(|route| *route = Recording::default());
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.documents.outside = Some(Vec::new());
        show_review(s, service, fact, rows);
    });
    let button = button_key(&need(service));
    wait(&mut rt, "the row offers Sign in", |rt| {
        shows_key(rt, &button)
    });
    rt
}

fn window(service: Service) -> Runtime<App> {
    window_with((1280., 800.), service, fact(service, true), place_rows())
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn shows_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn enabled(rt: &Runtime<App>, control: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(control) && !e.disabled)
}

fn press(rt: &mut Runtime<App>, control: &str) {
    wait(rt, control, |rt| rect_of(rt, control).is_some());
    let rect = rect_of(rt, control).unwrap();
    click(rt, rect);
}

/// Lets a double click's time pass, so the next click on a control just
/// clicked is a press of its own.
fn settle_clicks(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.gate_clock += 1.);
    rt.frame(1.);
}

fn opening(rt: &Runtime<App>) -> Option<u64> {
    let setup = rt.state.panes.sign_ins.card_setup.as_ref()?;
    Some(setup.form.opening())
}

fn id_field(opening: u64) -> String {
    personal::client_id_key(PREFIX, opening)
}

fn secret_field(opening: u64) -> String {
    personal::client_secret_key(PREFIX, opening)
}

fn opened_pages(rt: &Runtime<App>) -> Vec<Action> {
    rt.state.documents.outside.clone().unwrap_or_default()
}

/// Return on the row's Sign in…, as the keyboard presses it: the setup
/// opens in place of the review, its client ID field taking the keyboard.
/// Returns the setup's number.
fn open_setup(rt: &mut Runtime<App>, service: Service) -> u64 {
    let button = button_key(&need(service));
    rt.update(move |_, tx| crate::ui::focus(tx, button.clone()));
    rt.frame(0.);
    key(rt, Key::Enter);
    wait(rt, "the setup opened", |rt| opening(rt).is_some());
    let opening = opening(rt).unwrap();
    wait(rt, "the client ID field took the keyboard", |rt| {
        focused(rt) == Some(id_field(opening))
    });
    opening
}

/// Types the recorded client values into the setup opened under `opening`.
fn fill(rt: &mut Runtime<App>, service: Service, opening: u64) {
    press(rt, &id_field(opening));
    text(rt, &param(service, "client_id"));
    press(rt, &secret_field(opening));
    text(rt, &param(service, "client_secret"));
    wait(rt, "Continue came on", |rt| enabled(rt, CONTINUE));
}

/// The vault's recorded answer to the start `id`, by the route's own path.
fn answer(rt: &mut Runtime<App>, id: WriteId, body: &Value) {
    let body = serde_json::to_vec(body).unwrap();
    rt.update(move |s, tx| {
        route::apply(s, Arrival::Write(id, WriteKind::Start, Ok(body)), tx);
    });
    rt.frame(0.);
}

fn event(rt: &mut Runtime<App>, body: &Value) {
    let watch = ROUTE.with_borrow(|route| route.session.clone().expect("the session was watched"));
    let body = serde_json::to_vec(body).unwrap();
    rt.update(move |s, tx| {
        route::apply(s, Arrival::Session(watch, Ok(body)), tx);
    });
    rt.frame(0.);
}

fn phase(rt: &Runtime<App>) -> Option<PanelPhase> {
    rt.state
        .panes
        .sign_ins
        .vault
        .panel()
        .map(|panel| panel.phase().clone())
}

/// Whether the review shows in its own place again.
fn review_shown(rt: &Runtime<App>) -> bool {
    shows_key(rt, BODY_KEY) && !shows_key(rt, CONTINUE)
}

fn held_at(rt: &mut Runtime<App>, control: &str) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, control).unwrap();
    let at = (x + w / 2., y + h / 2.);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.frame(0.);
    at
}

fn released(rt: &mut Runtime<App>, at: (f32, f32)) {
    rt.pointer_up(at.0, at.1);
    rt.frame(0.);
}

/// For each service, Sign in… on its row opens the setup in place of the
/// review and sends nothing; typing sends nothing either. Continue,
/// pressed once both values are typed, sends the recorded new sign-in
/// once, with exactly the plugin's permissions, through the gate. The
/// vault's answer shows the browser step, which opens nothing by itself
/// and offers no field and no Continue; Copy link and Open browser act only
/// when pressed, and the recorded ending gives the review its place back
/// with nothing more sent.
#[test]
fn each_services_continue_sends_the_recorded_start_once_and_finishes_in_the_browser() {
    for service in [Service::Slack, Service::Google] {
        let mut rt = window(service);
        let opening = open_setup(&mut rt, service);
        assert!(shows(&rt, service.title()), "{service:?}");
        assert!(shows(&rt, personal::NOTE));
        assert!(!enabled(&rt, CONTINUE), "Continue waits for both values");
        assert!(!shows_key(&rt, BODY_KEY), "the review stayed in sight");
        fill(&mut rt, service, opening);
        assert!(writes().is_empty(), "typing sent something");
        press(&mut rt, CONTINUE);
        let expected = expected_start(service, &recorded(service)["request"]["params"]["scopes"]);
        sent_starts(1, &expected);
        assert_eq!(writes(), [WriteKind::Start]);
        let panel = rt.state.panes.sign_ins.vault.panel().unwrap();
        assert_eq!(panel.opening(), Some(opening));
        assert_eq!(panel.phase(), &PanelPhase::Starting);
        wait(&mut rt, "Back took the keyboard", |rt| {
            focused(rt).as_deref() == Some(BACK)
        });

        let case = recorded(service);
        answer(&mut rt, last_start(), &case["reply"]["body"]);
        wait(&mut rt, "the browser step", |rt| {
            shows(rt, personal::BROWSER_STEP)
        });
        assert!(shows(&rt, service.title()));
        assert!(
            rect_of(&rt, session::SECRET).is_none(),
            "a field to paste into"
        );
        assert!(rect_of(&rt, session::SUBMIT).is_none(), "a Continue");
        assert!(!shows_key(&rt, CONTINUE));
        assert!(opened_pages(&rt).is_empty(), "the browser opened by itself");

        let clipboard = rune::clipboard::memory();
        rt.use_clipboard(&clipboard);
        press(&mut rt, session::COPY_LINK);
        assert_eq!(
            clipboard.content().unwrap().text(),
            case["reply"]["body"]["result"]["url"].as_str().unwrap()
        );
        assert!(opened_pages(&rt).is_empty());
        press(&mut rt, session::PAGE);
        assert_eq!(opened_pages(&rt).len(), 1);

        event(&mut rt, &case["terminal"]["body"]);
        wait(&mut rt, "the review came back", review_shown);
        assert!(rt.state.panes.sign_ins.vault.panel().is_none());
        assert!(rt.state.panes.sign_ins.card_setup.is_none());
        assert_eq!(writes(), [WriteKind::Start], "nothing more was sent");
        sent_starts(1, &expected);
    }
}

/// The published Slack plugin lists its permissions as they are: the
/// start asks for every one of them, byte for byte, in the plugin's order,
/// and for nothing else.
#[test]
fn the_start_asks_for_exactly_the_plugins_listed_permissions_in_order() {
    let service = Service::Slack;
    let published = fact(service, false);
    let scopes: Value = published["connector"]["scopes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|scope| scope["scope"].clone())
        .collect();
    assert!(scopes.as_array().unwrap().len() > 30);
    let mut rt = window_with((1280., 800.), service, published, place_rows());
    let opening = open_setup(&mut rt, service);
    fill(&mut rt, service, opening);
    press(&mut rt, CONTINUE);
    sent_starts(1, &expected_start(service, &scopes));
}

/// Back, Cancel, Escape and the head's close button each end the setup:
/// nothing is sent, the values typed are gone, the review shows again with
/// its row's Sign in… holding the keyboard, and the setup opens again
/// empty under a new number. The review closing under it, as when its
/// window shows another page, ends it the same way.
#[test]
fn back_cancel_escape_and_close_end_the_setup_and_send_nothing() {
    let service = Service::Slack;
    let mut rt = window(service);
    let mut last = 0;
    for end in ["back", "cancel", "escape", "close"] {
        let opening = open_setup(&mut rt, service);
        assert!(opening > last, "the setup reopened under an old number");
        last = opening;
        assert!(
            !rt.state
                .panes
                .sign_ins
                .card_setup
                .as_ref()
                .unwrap()
                .form
                .ready(),
            "the values typed before came back"
        );
        fill(&mut rt, service, opening);
        match end {
            "back" => press(&mut rt, BACK),
            "cancel" => press(&mut rt, CANCEL),
            "close" => press(&mut rt, crate::dialog::CLOSE_BUTTON),
            _ => key(&mut rt, Key::Escape),
        }
        wait(
            &mut rt,
            &format!("the review came back after {end}"),
            review_shown,
        );
        assert!(rt.state.panes.sign_ins.card_setup.is_none(), "{end}");
        assert!(
            rt.state.windows.first().dialog.is_some(),
            "{end} closed the review"
        );
        let button = button_key(&need(service));
        wait(&mut rt, "the row's Sign in took the keyboard", |rt| {
            focused(rt).as_deref() == Some(button.as_str())
        });
        assert!(writes().is_empty(), "{end} sent something");
        settle_clicks(&mut rt);
    }
    let opening = open_setup(&mut rt, service);
    fill(&mut rt, service, opening);
    rt.update(|s, tx| s.close_dialog(tx.window_key()));
    rt.frame(0.);
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(rt.state.panes.sign_ins.card_setup.is_none());
    assert!(writes().is_empty(), "closing sent something");
}

/// Cancel on the browser step lets the started sign-in go without a
/// cancel, and the review shows again; the start's late session never
/// opens another step.
#[test]
fn cancel_on_the_browser_step_lets_the_sign_in_go_without_sending() {
    let service = Service::Slack;
    let mut rt = window(service);
    let opening = open_setup(&mut rt, service);
    fill(&mut rt, service, opening);
    press(&mut rt, CONTINUE);
    answer(&mut rt, last_start(), &recorded(service)["reply"]["body"]);
    wait(&mut rt, "the browser step", |rt| {
        shows(rt, personal::BROWSER_STEP)
    });
    settle_clicks(&mut rt);
    press(&mut rt, CANCEL);
    wait(&mut rt, "the review came back", review_shown);
    assert!(rt.state.panes.sign_ins.vault.panel().is_none());
    assert_eq!(writes(), [WriteKind::Start], "Cancel sent something");
    event(&mut rt, &recorded(service)["terminal"]["body"]);
    assert!(review_shown(&rt));
    assert!(rt.state.panes.sign_ins.vault.panel().is_none());
}

/// A click held on Continue while the keyboard moves back to a field
/// still sends once on release: what the next tests change while a click
/// is held is all that keeps their clicks from sending.
#[test]
fn a_held_click_with_nothing_changed_sends_once() {
    let service = Service::Slack;
    let mut rt = window(service);
    let opening = open_setup(&mut rt, service);
    fill(&mut rt, service, opening);
    let at = held_at(&mut rt, CONTINUE);
    rt.update(move |_, tx| crate::ui::focus(tx, secret_field(opening)));
    rt.frame(0.);
    released(&mut rt, at);
    sent_starts(
        1,
        &expected_start(service, &recorded(service)["request"]["params"]["scopes"]),
    );
}

/// Puts a review equal to the open one, needing the same service under the
/// same reference, in its place, as a second opening of the same plugin's
/// review does.
fn replace_review(rt: &mut Runtime<App>, service: Service) {
    rt.update(move |s, _| permissions::show_fact(s, fact(service, true)));
    rt.frame(0.);
}

/// A click held on Continue across a change acts on nothing, and a fresh
/// Continue afterwards sends once: across an edit of a value, and across a
/// replacement of the review by an equal one, which ends the setup, after
/// which the setup is opened and filled in again.
///
/// What stops these clicks is the keyed part Continue is drawn in: its
/// key names the form's number and its count of edits, so a release after
/// either changed lands on a part that is gone and never reaches the
/// handler. The handler's own check of the binding it was drawn for is
/// shown by the next test.
#[test]
fn a_click_held_across_an_edit_or_a_replaced_review_acts_on_nothing() {
    let service = Service::Slack;
    let expected = expected_start(service, &recorded(service)["request"]["params"]["scopes"]);
    let mut rt = window(service);
    let first = open_setup(&mut rt, service);
    fill(&mut rt, service, first);

    // A click held on Continue while a key was typed in the secret field.
    let at = held_at(&mut rt, CONTINUE);
    rt.update(move |_, tx| crate::ui::focus(tx, secret_field(first)));
    rt.frame(0.);
    text(&mut rt, "x");
    released(&mut rt, at);
    assert!(writes().is_empty(), "a click held across an edit sent");
    // A click held on Continue while an equal review took the place of the
    // one the setup stood in.
    settle_clicks(&mut rt);
    let at = held_at(&mut rt, CONTINUE);
    replace_review(&mut rt, service);
    wait(&mut rt, "the replaced review's setup went", |rt| {
        opening(rt).is_none()
    });
    let button = button_key(&need(service));
    wait(&mut rt, "the new review offers Sign in", |rt| {
        shows_key(rt, &button)
    });
    let second = open_setup(&mut rt, service);
    assert!(second > first);
    fill(&mut rt, service, second);
    released(&mut rt, at);
    assert!(writes().is_empty(), "a click held across reviews sent");

    settle_clicks(&mut rt);
    press(&mut rt, CONTINUE);
    sent_starts(1, &expected);
    assert_eq!(writes(), [WriteKind::Start]);
}

/// Continue's handler itself acts only for the form and values it was
/// drawn for. A press delivered with the binding drawn before two edits
/// that left the secret's text as it was (a key typed, then taken back)
/// sends nothing, never asks the window's gate, and leaves the step and
/// its values as they are. A press drawn now then sends once.
#[test]
fn a_press_drawn_before_an_edit_sends_nothing_even_with_the_same_text() {
    let service = Service::Slack;
    let mut rt = window(service);
    let opening = open_setup(&mut rt, service);
    fill(&mut rt, service, opening);
    let drawn = rt
        .state
        .panes
        .sign_ins
        .card_setup
        .as_ref()
        .unwrap()
        .form
        .bound();
    text(&mut rt, "x");
    key(&mut rt, Key::Backspace);
    let now_bound = rt
        .state
        .panes
        .sign_ins
        .card_setup
        .as_ref()
        .unwrap()
        .form
        .bound();
    assert_eq!(now_bound.opening, drawn.opening);
    assert!(
        now_bound.revision > drawn.revision,
        "the edits weren't counted"
    );

    // An authorization only a test makes: asking the gate replaces it, so
    // finding it still there shows the press never reached the gate.
    let untouched = alfonso_core::gate::Operation {
        kind: "test.untouched",
        target: String::new(),
        choice: String::new(),
    };
    let marker = untouched.clone();
    rt.update(move |s, _| {
        let now = crate::gate::now(s);
        s.windows
            .first_mut()
            .gate
            .authorize(marker, alfonso_core::gate::Press::Direct, now)
            .unwrap();
    });
    rt.update(move |s, tx| card_setup::press_as_drawn(s, drawn, tx));
    rt.frame(0.);
    assert!(writes().is_empty(), "a press drawn before an edit sent");
    assert!(
        rt.state
            .windows
            .first()
            .gate
            .authorized(&untouched, crate::gate::now(&rt.state)),
        "a press drawn before an edit asked the gate"
    );
    let setup = rt.state.panes.sign_ins.card_setup.as_ref().unwrap();
    assert_eq!(setup.form.bound(), now_bound, "the step changed");
    assert!(setup.form.ready(), "the values typed went");
    assert!(rt.state.panes.sign_ins.vault.panel().is_none());

    rt.update(move |s, tx| card_setup::press_as_drawn(s, now_bound, tx));
    rt.frame(0.);
    sent_starts(
        1,
        &expected_start(service, &recorded(service)["request"]["params"]["scopes"]),
    );
}

/// The review the setup stood in was checked again and changed: here the
/// plugin's service lists a permission more. The setup ends before a click
/// held on its Continue is released, and that click sends nothing. A setup
/// opened on the changed review then sends its permissions once.
#[test]
fn a_click_held_while_the_review_changed_acts_on_nothing() {
    let service = Service::Slack;
    let mut rt = window(service);
    let first = open_setup(&mut rt, service);
    fill(&mut rt, service, first);
    let at = held_at(&mut rt, CONTINUE);
    let mut changed = fact(service, true);
    changed["connector"]["scopes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"scope": "channels:read", "label": null}));
    let scopes: Value = changed["connector"]["scopes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|scope| scope["scope"].clone())
        .collect();
    rt.update(move |s, _| {
        permissions::show_fact(s, changed);
        // A review checked again keeps its opening: the setup stays tied
        // to it, and only what the review says changed.
        let window = s.windows.id_of(crate::state::SCENE);
        let review = crate::panes::catalog::review::opened(s, window)
            .unwrap()
            .opening_id();
        card_setup::retie_for_test(&mut s.panes.sign_ins, review);
    });
    rt.frame(0.);
    wait(&mut rt, "the changed review ended the setup", |rt| {
        opening(rt).is_none()
    });
    released(&mut rt, at);
    assert!(
        writes().is_empty(),
        "a click held across a changed review sent"
    );
    assert!(rt.state.panes.sign_ins.vault.panel().is_none());

    let second = open_setup(&mut rt, service);
    assert!(second > first);
    fill(&mut rt, service, second);
    settle_clicks(&mut rt);
    press(&mut rt, CONTINUE);
    sent_starts(1, &expected_start(service, &scopes));
}

/// A click held on Continue while the vault's connection went acts on
/// nothing: the connection's loss took the setup with it. Once the
/// connection is back, the setup opened and filled in again sends once.
#[test]
fn a_click_held_across_a_lost_connection_acts_on_nothing() {
    let service = Service::Slack;
    let mut rt = window(service);
    let first = open_setup(&mut rt, service);
    fill(&mut rt, service, first);
    let at = held_at(&mut rt, CONTINUE);
    rt.update(|s, _| route::opened_on_for_test(s, 7));
    wait(&mut rt, "the lost connection ended the setup", |rt| {
        opening(rt).is_none()
    });
    released(&mut rt, at);
    assert!(
        writes().is_empty(),
        "a click held across the connection sent"
    );

    // The connection is back: the vault's list, catalog and description
    // are read again.
    rt.update(move |s, _| {
        s.panes.sign_ins.vault = scenes::inventory_with_catalog(place_rows(), catalog(service)).0;
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
        let body = described(service);
        crate::panes::sign_ins::connect_samples::described_as(s, &[need(service)], &body);
    });
    let button = button_key(&need(service));
    wait(&mut rt, "the row offers Sign in again", |rt| {
        shows_key(rt, &button)
    });
    let second = open_setup(&mut rt, service);
    assert!(second > first);
    fill(&mut rt, service, second);
    settle_clicks(&mut rt);
    press(&mut rt, CONTINUE);
    sent_starts(
        1,
        &expected_start(service, &recorded(service)["request"]["params"]["scopes"]),
    );
}

/// A review replaced by an equal one after Continue, before the vault
/// answered: the started sign-in leaves with the old review, nothing is
/// sent for it, and its late answer opens no step in the new review. The
/// new review's Continue waits for that answer and says so, keeping the
/// values; once it came, a fresh Continue sends once.
#[test]
fn a_review_replaced_after_continue_keeps_the_late_answer_out_of_the_new_one() {
    let service = Service::Slack;
    let expected = expected_start(service, &recorded(service)["request"]["params"]["scopes"]);
    let mut rt = window(service);
    let first = open_setup(&mut rt, service);
    fill(&mut rt, service, first);
    press(&mut rt, CONTINUE);
    assert_eq!(phase(&rt), Some(PanelPhase::Starting));
    let started = last_start();
    replace_review(&mut rt, service);
    wait(&mut rt, "the started step went with its review", |rt| {
        opening(rt).is_none() && rt.state.panes.sign_ins.vault.panel().is_none()
    });
    assert_eq!(writes(), [WriteKind::Start]);

    let button = button_key(&need(service));
    wait(&mut rt, "the new review offers Sign in", |rt| {
        shows_key(rt, &button)
    });
    let second = open_setup(&mut rt, service);
    fill(&mut rt, service, second);
    settle_clicks(&mut rt);
    press(&mut rt, CONTINUE);
    let waiting =
        "The vault hasn’t answered the previous sign-in request yet. Try again in a moment.";
    wait(&mut rt, "the wait is said", |rt| shows(rt, waiting));
    assert!(
        rt.state
            .panes
            .sign_ins
            .card_setup
            .as_ref()
            .unwrap()
            .form
            .ready()
    );
    assert_eq!(writes(), [WriteKind::Start]);

    answer(&mut rt, started, &recorded(service)["reply"]["body"]);
    assert!(
        rt.state.panes.sign_ins.vault.panel().is_none(),
        "the first sign-in's late answer opened a step"
    );
    assert_eq!(opening(&rt), Some(second));
    settle_clicks(&mut rt);
    press(&mut rt, CONTINUE);
    sent_starts(2, &expected);
    assert_eq!(
        rt.state
            .panes
            .sign_ins
            .vault
            .panel()
            .and_then(|panel| panel.opening()),
        Some(second)
    );
}

/// What the vault refuses before anything is sent is said under the note,
/// read out, and the values typed stay: a sign-in already saved under the
/// entry's id. A press the gate refuses in a window just brought forward
/// says nothing and keeps the values too.
#[test]
fn a_refused_continue_says_why_and_keeps_the_values() {
    let service = Service::Slack;
    let mut saved = place_rows();
    saved.push(scenes::connector(
        &param(service, "id"),
        "Slack",
        "communication",
        "ok",
        None,
        false,
    ));
    let mut rt = window_with((1280., 800.), service, fact(service, true), saved);
    let opening = open_setup(&mut rt, service);
    fill(&mut rt, service, opening);
    press(&mut rt, CONTINUE);
    let already = "This sign-in is already in the vault. Open it in Sign-ins & keys and choose Sign in again.";
    wait(&mut rt, "the refusal is said", |rt| shows(rt, already));
    assert!(writes().is_empty());
    assert!(
        rt.state
            .panes
            .sign_ins
            .card_setup
            .as_ref()
            .unwrap()
            .form
            .ready()
    );
    let status = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some(already))
        .unwrap();
    assert_eq!(status.role, "status");

    press(&mut rt, &id_field(opening));
    text(&mut rt, "x");
    assert!(!shows(&rt, already), "an edit kept the old refusal");
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s)));
    rt.frame(0.);
    press(&mut rt, CONTINUE);
    assert!(writes().is_empty());
    let form = &rt.state.panes.sign_ins.card_setup.as_ref().unwrap().form;
    assert!(form.ready(), "a press the gate refused took the values");
    assert_eq!(
        form.problem(),
        None,
        "a press the gate refused said something"
    );
}

/// A window a script drives may open the setup and type in it, but its
/// Continue sends nothing and its link opens nothing.
#[test]
fn a_look_only_window_sends_nothing_and_opens_nothing() {
    let service = Service::Slack;
    let mut rt = window(service);
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        s.panes.sign_ins.run_effect = Some(|_, _, _| panic!("a look-only window sent"));
    });
    let opening = open_setup(&mut rt, service);
    fill(&mut rt, service, opening);
    press(&mut rt, CONTINUE);
    press(&mut rt, &personal::link_key(PREFIX));
    assert!(rt.state.panes.sign_ins.vault.panel().is_none());
    assert!(opened_pages(&rt).is_empty());
    assert!(
        rt.state
            .panes
            .sign_ins
            .card_setup
            .as_ref()
            .unwrap()
            .form
            .ready()
    );
}

/// The setup in place of the review, its guide, its fields and its foot,
/// measured in 980×640, 1280×800 and 1728×1080 windows: each stands inside
/// the window and inside the dialog, nothing is cut, and the foot stays in
/// sight. The bounds are printed when the test runs.
#[test]
fn the_setup_stands_whole_in_each_window_size() {
    let service = Service::Slack;
    for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        let mut rt = window_with(size, service, fact(service, false), place_rows());
        let opening = open_setup(&mut rt, service);
        let keys = [
            crate::dialog::SURFACE.to_owned(),
            format!("{PREFIX}-guide"),
            personal::link_key(PREFIX),
            id_field(opening),
            secret_field(opening),
            crate::dialog::FOOT.to_owned(),
            BACK.to_owned(),
            CANCEL.to_owned(),
            CONTINUE.to_owned(),
        ];
        let dialog = rect_of(&rt, crate::dialog::SURFACE).unwrap();
        for key in &keys {
            let e = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))
                .unwrap_or_else(|| panic!("{key} isn't drawn at {size:?}"));
            let [x, y, w, h] = e.rect;
            eprintln!("bounds {size:?} {key}: {x:.1} {y:.1} {w:.1} {h:.1}");
            assert!(
                x >= dialog[0] - 0.5
                    && y >= dialog[1] - 0.5
                    && x + w <= dialog[0] + dialog[2] + 0.5
                    && y + h <= dialog[1] + dialog[3] + 0.5,
                "{key} stands outside the dialog at {size:?}"
            );
            assert!(
                (e.visible[2] - w).abs() < 0.5 && (e.visible[3] - h).abs() < 0.5,
                "{key} is cut at {size:?}: {:?} of {:?}",
                e.visible,
                e.rect
            );
        }
        assert!(
            dialog[0] >= 0.
                && dialog[1] >= 0.
                && dialog[0] + dialog[2] <= size.0
                && dialog[1] + dialog[3] <= size.1,
            "the dialog stands outside the window at {size:?}"
        );
        assert_eq!(dialog[2], 560.);
        assert!(writes().is_empty());
    }
}

/// Every scene of the step draws it in a window that only looks, and
/// opens nothing.
#[test]
fn the_step_scenes_draw_without_effects() {
    for (name, words) in [
        ("catalog-personal-slack", personal::NOTE),
        ("catalog-personal-slack-filled", personal::NOTE),
        ("catalog-personal-slack-refused", personal::NOTE),
        ("catalog-personal-slack-long-words", personal::NOTE),
        ("catalog-personal-slack-browser", personal::BROWSER_STEP),
    ] {
        let mut rt = super::mount_scene(name, (980., 640.));
        wait(&mut rt, name, |rt| shows(rt, words));
        assert!(rt.state.windows.first().gate.looks_only(), "{name} can act");
        assert!(opened_pages(&rt).is_empty());
    }
}
