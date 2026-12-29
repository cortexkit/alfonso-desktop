//! Add's setup for a sign-in made with the person's own OAuth app, driven
//! as the person drives it, over a vault whose catalog is the recorded
//! `login.providers` reply that marks Google Workspace and Slack as needing
//! the person's own app, and whose route is played back with the recorded
//! `login.start` answers (`fixtures/own-client-start-v1`). What each
//! control sends, once, and what it never sends. The client values typed
//! are the recording's synthetic ones; the recorder keeps a start's bytes
//! to compare and never prints them.

use std::cell::RefCell;

use alfonso_core::gate::Gate;
use alfonso_core::sign_ins::state::{
    Effect, PanelPhase, SessionWatch, WriteBody, WriteId, WriteKind,
};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::{App, TITLE, click, focused, key, rect_of, text, wait, window_of};
use crate::dialog::{CLOSE_BUTTON, Dialog};
use crate::holder::pane_key;
use crate::panes::document::outside::Action;
use crate::panes::sign_ins::add::{self, Pick, setup};
use crate::panes::sign_ins::personal::{self, Setup};
use crate::panes::sign_ins::route::{self, Arrival};
use crate::panes::sign_ins::{scenes, session};

/// Google Workspace's catalog entry, under the id the recorded start used,
/// so the recorded ending names it.
const GOOGLE: &str = "oauth:google-workspace:own-client-start";
const SLACK: &str = "oauth:slack";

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

/// The recorded new Google Workspace sign-in: the client values it was
/// made with, the vault's answer and the event that ended it.
fn recorded() -> Value {
    let all: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/own-client-start-v1/cases.json"
    ))
    .unwrap();
    all["cases"]["google-workspace_new_id"].clone()
}

fn client_id() -> String {
    recorded()["request"]["params"]["client_id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn client_secret() -> String {
    recorded()["request"]["params"]["client_secret"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The one `login.start` an Add of Google Workspace with the recorded
/// client values sends: no permissions of its own, the entry's id.
fn expected_start() -> Vec<u8> {
    format!(
        concat!(
            r#"{{"method":"login.start","params":{{"provider":"google-workspace","#,
            r#""replace":false,"id":"{}","scopes":[],"client_id":{},"client_secret":{}}}}}"#
        ),
        GOOGLE,
        serde_json::to_string(&client_id()).unwrap(),
        serde_json::to_string(&client_secret()).unwrap(),
    )
    .into_bytes()
}

/// Whether the starts sent are exactly `count` of the expected Add start.
/// Says which way they differ without showing what they hold.
fn sent_starts(count: usize) {
    ROUTE.with_borrow(|route| {
        assert_eq!(route.starts.len(), count, "how many starts were sent");
        assert!(
            route.starts.iter().all(|start| *start == expected_start()),
            "a start sent isn't the recorded Add of Google Workspace"
        );
    });
}

/// The recorded own-client catalog, with Google Workspace's entry under
/// the recorded start's id.
fn catalog() -> Value {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/login-providers-own-client-v1/login-providers.json"
    ))
    .unwrap();
    let mut catalog = sample["cases"]["desktop"]["body"].clone();
    let google = catalog["result"]["providers"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|entry| entry["id"] == "oauth:google-workspace")
        .unwrap();
    google["id"] = json!(GOOGLE);
    catalog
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

fn vault_with(rows: Vec<Value>) -> alfonso_core::sign_ins::state::State {
    scenes::inventory_with_catalog(rows, catalog()).0
}

/// Sign-ins & keys in a settled window of `size` with the own-client
/// catalog, the place's `rows`, and a recorder in place of the vault.
fn window_sized(size: (f32, f32), rows: Vec<Value>) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.use_clipboard(&rune::clipboard::memory());
    ROUTE.with_borrow_mut(|route| *route = Recording::default());
    rt.update(move |s, _| {
        s.show_view_keyed(TITLE);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.documents.outside = Some(Vec::new());
        s.panes.sign_ins.vault = vault_with(rows);
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    wait(&mut rt, "the inventory took focus", |rt| {
        focused(rt) == Some(pane_key(1))
    });
    rt
}

fn window() -> Runtime<App> {
    window_sized((980., 640.), place_rows())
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

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn shown(rt: &Runtime<App>) -> bool {
    matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(Dialog::AddSignIn(_))
    )
}

fn enabled(rt: &Runtime<App>, control: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(control) && !e.disabled)
}

fn picked(rt: &Runtime<App>) -> Option<Pick> {
    rt.state.panes.sign_ins.add.as_ref()?.entry.clone()
}

fn opening(rt: &Runtime<App>) -> Option<u64> {
    Some(rt.state.panes.sign_ins.setup.as_ref()?.form.opening())
}

fn id_field(opening: u64) -> String {
    personal::client_id_key(setup::PREFIX, opening)
}

fn secret_field(opening: u64) -> String {
    personal::client_secret_key(setup::PREFIX, opening)
}

/// Presses Add, finds `query` and picks what it finds first.
fn pick(rt: &mut Runtime<App>, query: &str, id: &str) {
    press(rt, "sign-ins-add");
    wait(rt, "the dialog opened on its search field", |rt| {
        focused(rt).as_deref() == Some(add::SEARCH)
    });
    text(rt, query);
    wait(rt, "the search picked the entry", |rt| {
        picked(rt) == Some(Pick::Provider(id.into()))
    });
}

/// Opens Add on Google Workspace and continues to its setup, whose client
/// ID field takes the keyboard. Returns the setup's number.
fn open_setup(rt: &mut Runtime<App>) -> u64 {
    pick(rt, "Google Workspace", GOOGLE);
    assert!(enabled(rt, add::CONTINUE), "Continue is off for Google");
    press(rt, add::CONTINUE);
    wait(rt, "the setup opened", |rt| opening(rt).is_some());
    let opening = opening(rt).unwrap();
    wait(rt, "the client ID field took the keyboard", |rt| {
        focused(rt) == Some(id_field(opening))
    });
    opening
}

/// Types the recorded client values into the setup opened under `opening`.
fn fill(rt: &mut Runtime<App>, opening: u64) {
    press(rt, &id_field(opening));
    text(rt, &client_id());
    press(rt, &secret_field(opening));
    text(rt, &client_secret());
    wait(rt, "Continue came on", |rt| enabled(rt, setup::CONTINUE));
}

/// The vault's recorded answer to the last start, by the route's own path.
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

fn opened_pages(rt: &Runtime<App>) -> Vec<Action> {
    rt.state.documents.outside.clone().unwrap_or_default()
}

/// Continue on Google Workspace opens its setup in place of the list and
/// sends nothing; so do typing and Back, and the setup opens again empty,
/// under a new number. Nothing opens a browser by itself.
#[test]
fn google_opens_its_setup_and_nothing_is_sent_until_its_own_continue() {
    let mut rt = window();
    let first = open_setup(&mut rt);
    assert!(shows(&rt, "Sign in to Google Workspace"));
    assert!(shows(&rt, "Open Google Cloud setup"));
    assert!(shows(&rt, personal::NOTE));
    assert!(rect_of(&rt, &secret_field(first)).is_some());
    assert!(
        !enabled(&rt, setup::CONTINUE),
        "Continue waits for both values"
    );
    text(&mut rt, &client_id());
    assert!(
        !enabled(&rt, setup::CONTINUE),
        "Continue waits for the secret"
    );
    press(&mut rt, &secret_field(first));
    text(&mut rt, "   ");
    assert!(!enabled(&rt, setup::CONTINUE), "spaces aren't a secret");
    key(&mut rt, Key::Enter);
    assert!(writes().is_empty(), "Return sent an incomplete setup");
    assert!(opened_pages(&rt).is_empty(), "a page opened by itself");

    press(&mut rt, add::BACK);
    wait(&mut rt, "the list came back", |rt| {
        focused(rt).as_deref() == Some(add::SEARCH)
    });
    assert!(rt.state.panes.sign_ins.setup.is_none());
    assert_eq!(picked(&rt), Some(Pick::Provider(GOOGLE.into())));
    settle_clicks(&mut rt);
    press(&mut rt, add::CONTINUE);
    wait(&mut rt, "the setup opened again", |rt| {
        opening(rt).is_some()
    });
    let second = opening(&rt).unwrap();
    assert!(second > first, "the setup reopened under its old number");
    let form = &rt.state.panes.sign_ins.setup.as_ref().unwrap().form;
    assert!(!form.ready(), "the values typed before came back");
    assert!(writes().is_empty());
    assert!(opened_pages(&rt).is_empty());
}

/// The setup's Continue, pressed once both values are typed, sends the
/// recorded Add start once, through the gate, with the values moved out of
/// their fields. The vault's answer shows the browser step, which opens
/// nothing by itself and offers no field and no Continue; Copy link and
/// Open browser act only when pressed, and the recorded ending closes the
/// dialog without a second Continue.
#[test]
fn a_fresh_continue_sends_the_recorded_start_once_and_the_sign_in_finishes_in_the_browser() {
    let mut rt = window();
    let opening = open_setup(&mut rt);
    fill(&mut rt, opening);
    press(&mut rt, setup::CONTINUE);
    sent_starts(1);
    assert_eq!(writes(), [WriteKind::Start]);
    assert!(rt.state.panes.sign_ins.setup.is_none(), "the setup stayed");
    let panel = rt.state.panes.sign_ins.vault.panel().unwrap();
    assert_eq!(panel.opening(), Some(opening));
    assert_eq!(panel.phase(), &PanelPhase::Starting);
    wait(&mut rt, "Back took the keyboard", |rt| {
        focused(rt).as_deref() == Some(add::BACK)
    });

    let case = recorded();
    answer(&mut rt, last_start(), &case["reply"]["body"]);
    wait(&mut rt, "the browser step", |rt| {
        shows(rt, personal::BROWSER_STEP)
    });
    assert!(shows(&rt, "Sign in to Google Workspace"));
    assert!(
        rect_of(&rt, session::SECRET).is_none(),
        "a field to paste into"
    );
    assert!(rect_of(&rt, session::SUBMIT).is_none(), "a Continue");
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
    wait(
        &mut rt,
        "the dialog closed once the sign-in finished",
        |rt| !shown(rt),
    );
    assert!(rt.state.panes.sign_ins.vault.panel().is_none());
    assert_eq!(writes(), [WriteKind::Start], "nothing more was sent");
    sent_starts(1);
}

/// The keyboard alone: Tab reaches the link, both fields and the foot's
/// controls, each with a spoken name; Return on the link opens Google's
/// page once, a held Return opens nothing more, and Return in a field sends
/// the start once. A held Return sends nothing.
#[test]
fn the_keyboard_reaches_every_control_and_return_continues_once() {
    let mut rt = window();
    let opening = open_setup(&mut rt);
    let named = |rt: &Runtime<App>, key: &str| {
        rt.elements()
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .and_then(|e| e.label.clone())
    };
    assert_eq!(
        named(&rt, &personal::link_key(setup::PREFIX)).as_deref(),
        Some("Open Google Cloud setup")
    );
    assert_eq!(
        named(&rt, &id_field(opening)).as_deref(),
        Some(personal::CLIENT_ID)
    );
    // The secret field speaks its label to the system's screen reader;
    // what Rune reports of a masked field to a test carries neither its
    // label nor anything typed.
    let secret = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(secret_field(opening).as_str()))
        .unwrap();
    assert!(secret.focusable && secret.text.is_none());
    text(&mut rt, &client_id());
    key(&mut rt, Key::Tab);
    assert_eq!(focused(&rt), Some(secret_field(opening)));
    text(&mut rt, &client_secret());
    let mut reached = Vec::new();
    for _ in 0..8 {
        key(&mut rt, Key::Tab);
        reached.extend(focused(&rt));
    }
    for control in [
        personal::link_key(setup::PREFIX),
        id_field(opening),
        add::CANCEL.into(),
        setup::CONTINUE.into(),
        add::BACK.into(),
        CLOSE_BUTTON.into(),
    ] {
        assert!(
            reached.contains(&control),
            "Tab never reached {control}: {reached:?}"
        );
    }
    rt.update(|_, tx| crate::ui::focus(tx, personal::link_key(setup::PREFIX)));
    rt.frame(0.);
    key(&mut rt, Key::Enter);
    rt.repeat_key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.);
    assert_eq!(
        opened_pages(&rt),
        [Action::Web(Setup::Google.link().into())],
        "the link opened Google's page other than once"
    );
    assert!(writes().is_empty());

    press(&mut rt, &secret_field(opening));
    rt.repeat_key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.);
    assert!(writes().is_empty(), "a held Return sent the start");
    key(&mut rt, Key::Enter);
    sent_starts(1);
    assert_eq!(writes(), [WriteKind::Start]);
}

/// Puts a new Google Workspace setup, under a new number, in place of the
/// open one, with values typed when `filled`, and leaves the keyboard
/// where it was. Returns the new setup's number.
fn replace_setup(rt: &mut Runtime<App>, filled: bool) -> u64 {
    rt.update(move |s, _| {
        let state = &mut *s.panes.sign_ins;
        setup::drop_setup(state);
        let entry = state
            .vault
            .providers()
            .unwrap()
            .iter()
            .find(|entry| entry.id == GOOGLE)
            .unwrap()
            .clone();
        let opening = state.open_personal_form();
        let form = if filled {
            personal::Form::sample(Setup::Google, opening, &client_id(), &client_secret())
        } else {
            personal::Form::new(Setup::Google, opening)
        };
        state.setup = Some(setup::Setup {
            entry,
            label: None,
            form,
        });
    });
    opening(rt).unwrap()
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

/// A click held on Continue while the keyboard moves back to a field
/// still sends once on release: what the next test changes while a click
/// is held is all that keeps its click from sending.
#[test]
fn a_held_click_with_nothing_changed_sends_once() {
    let mut rt = window();
    let opening = open_setup(&mut rt);
    fill(&mut rt, opening);
    let at = held_at(&mut rt, setup::CONTINUE);
    rt.update(move |_, tx| crate::ui::focus(tx, secret_field(opening)));
    rt.frame(0.);
    released(&mut rt, at);
    sent_starts(1);
}

/// Controls drawn for one setup act on nothing once it changed: a click
/// held on Continue while a value changed or while another setup took its
/// place, and a Return and an edit that reach a field of a setup that has
/// gone. Each leaves the new setup untouched and sends nothing; a fresh
/// press then sends once.
#[test]
fn stale_controls_act_on_nothing_and_a_fresh_press_sends_once() {
    let mut rt = window();
    let first = open_setup(&mut rt);
    fill(&mut rt, first);

    // A click held on Continue while a key was typed in the secret field.
    let at = held_at(&mut rt, setup::CONTINUE);
    rt.update(move |_, tx| crate::ui::focus(tx, secret_field(first)));
    rt.frame(0.);
    text(&mut rt, "x");
    released(&mut rt, at);
    assert!(writes().is_empty(), "a click held across an edit sent");

    // A key typed, and Return, while the keyboard is still on the first
    // setup's secret field once a second setup, filled in, took its place.
    rt.update(move |_, tx| crate::ui::focus(tx, secret_field(first)));
    rt.frame(0.);
    assert_eq!(focused(&rt), Some(secret_field(first)));
    let second = replace_setup(&mut rt, true);
    assert_ne!(first, second);
    rt.key(KeyEvent {
        key: Key::Text("late".into()),
        mods: Mods::default(),
    });
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.);
    let form = &rt.state.panes.sign_ins.setup.as_ref().unwrap().form;
    assert_eq!(form.opening(), second);
    assert_eq!(
        form.bound().revision,
        0,
        "the late edit reached the new setup"
    );
    assert!(form.ready());
    assert!(writes().is_empty(), "the late Return sent");

    // A click held on Continue while another setup, filled in, took the
    // place of the one it was pressed on.
    wait(&mut rt, "the second setup is shown", |rt| {
        rect_of(rt, &id_field(second)).is_some() && enabled(rt, setup::CONTINUE)
    });
    let at = held_at(&mut rt, setup::CONTINUE);
    let third = replace_setup(&mut rt, true);
    rt.frame(0.);
    assert!(enabled(&rt, setup::CONTINUE));
    released(&mut rt, at);
    assert!(writes().is_empty(), "a click held across setups sent");
    assert_eq!(opening(&rt), Some(third));

    settle_clicks(&mut rt);
    press(&mut rt, setup::CONTINUE);
    sent_starts(1);
    assert_eq!(writes(), [WriteKind::Start]);
}

/// A click held on Continue while the vault's connection went and came
/// back, and the setup was opened and filled in again, acts on nothing;
/// the connection's loss took the first setup with it.
#[test]
fn a_click_held_across_a_lost_connection_acts_on_nothing() {
    let mut rt = window();
    let first = open_setup(&mut rt);
    fill(&mut rt, first);
    let at = held_at(&mut rt, setup::CONTINUE);
    rt.update(|s, _| route::opened_on_for_test(s, 7));
    wait(&mut rt, "the lost connection closed the dialog", |rt| {
        !shown(rt)
    });
    assert!(rt.state.panes.sign_ins.setup.is_none());

    // The connection is back: the vault's list and catalog are read again.
    rt.update(|s, _| {
        s.panes.sign_ins.vault = vault_with(place_rows());
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
    });
    rt.frame(0.);
    rt.update(add::open);
    wait(&mut rt, "Add opened again", |rt| {
        focused(rt).as_deref() == Some(add::SEARCH)
    });
    text(&mut rt, "Google Workspace");
    key(&mut rt, Key::Enter);
    wait(&mut rt, "the setup opened again", |rt| {
        opening(rt).is_some()
    });
    let second = opening(&rt).unwrap();
    assert!(second > first);
    fill(&mut rt, second);
    released(&mut rt, at);
    assert!(
        writes().is_empty(),
        "a click held across the connection sent"
    );
    settle_clicks(&mut rt);
    press(&mut rt, setup::CONTINUE);
    sent_starts(1);
}

/// A new Google Workspace account needs its own client values. It keeps
/// the name picked in Add, even if a refresh would suggest a different one.
#[test]
fn a_second_workspace_sign_in_keeps_the_account_name_from_the_picker() {
    const ENTRY: &str = "oauth:google-workspace";
    let mut rt = window();
    rt.update(|s, _| {
        let sample: Value = serde_json::from_str(include_str!(
            "../../../../fixtures/login-providers-own-client-v1/login-providers.json"
        ))
        .unwrap();
        let rows = vec![scenes::connector(
            ENTRY,
            "Google Workspace",
            "communication",
            "ok",
            Some("google-workspace"),
            false,
        )];
        s.panes.sign_ins.vault =
            scenes::inventory_with_catalog(rows, sample["cases"]["desktop"]["body"].clone()).0;
    });
    rt.frame(0.);
    pick(&mut rt, "Google Workspace", ENTRY);
    wait(&mut rt, "the second account takes a name", |rt| {
        rect_of(rt, add::NAME_FIELD).is_some()
    });
    assert_eq!(
        rt.state.panes.sign_ins.add.as_ref().unwrap().name.text,
        "account-2"
    );
    press(&mut rt, add::NAME_FIELD);
    key(&mut rt, Key::End);
    text(&mut rt, " work");
    assert!(!enabled(&rt, add::CONTINUE), "the label contains a space");
    for _ in 0..5 {
        key(&mut rt, Key::Backspace);
    }
    text(&mut rt, "-work");
    assert!(enabled(&rt, add::CONTINUE));
    press(&mut rt, add::CONTINUE);
    wait(&mut rt, "the setup opened", |rt| opening(rt).is_some());
    let number = opening(&rt).unwrap();
    assert!(!enabled(&rt, setup::CONTINUE));
    assert!(writes().is_empty());
    fill(&mut rt, number);
    press(&mut rt, setup::CONTINUE);
    assert_eq!(writes(), [WriteKind::Start]);
    ROUTE.with_borrow(|route| {
        let sent: Value = serde_json::from_slice(&route.starts[0]).unwrap();
        let expected = json!({"method":"login.start", "params":{
            "provider":"google-workspace", "id":"oauth:google-workspace:account-2-work",
            "replace":false, "scopes":[], "client_id":client_id(), "client_secret":client_secret()
        }});
        assert!(
            sent == expected,
            "the setup did not send the reviewed account and client pair"
        );
    });
}

/// What the vault refuses before anything is sent is said under the note,
/// and the values typed stay: a sign-in already saved under the entry's
/// id; a window just brought forward says nothing. An edit clears the
/// words, and a press the gate takes then sends once.
#[test]
fn a_refused_continue_says_why_and_keeps_the_values() {
    let mut saved = place_rows();
    saved.push(scenes::connector(
        GOOGLE,
        "Google Workspace",
        "communication",
        "ok",
        None,
        false,
    ));
    let mut rt = window();
    let opening = open_setup(&mut rt);
    // The default id was free at the picker. It became occupied while
    // the form was open. Do not silently switch to another account.
    rt.update(move |s, _| s.panes.sign_ins.vault = vault_with(saved));
    rt.frame(0.);
    fill(&mut rt, opening);
    press(&mut rt, setup::CONTINUE);
    let already = "This sign-in is already in the vault. Open it in Sign-ins & keys and choose Sign in again.";
    wait(&mut rt, "the refusal is said", |rt| shows(rt, already));
    assert!(writes().is_empty());
    let form = &rt.state.panes.sign_ins.setup.as_ref().unwrap().form;
    assert!(form.ready(), "the refusal took the values typed");
    let status = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some(already))
        .unwrap();
    assert_eq!(status.role, "status");

    // The gate takes no press in a window just brought forward: nothing
    // is said, and the values stay.
    press(&mut rt, &id_field(opening));
    text(&mut rt, "x");
    assert!(!shows(&rt, already), "an edit kept the old refusal");
    rt.update(|s, _| {
        s.panes.sign_ins.vault = vault_with(place_rows());
        *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s));
    });
    rt.frame(0.);
    press(&mut rt, setup::CONTINUE);
    assert!(writes().is_empty());
    let form = &rt.state.panes.sign_ins.setup.as_ref().unwrap().form;
    assert!(form.ready(), "a press the gate refused took the values");
    assert_eq!(
        form.problem(),
        None,
        "a press the gate refused said something"
    );
}

/// A sign-in whose dialog was cancelled before the vault answered keeps
/// the next one waiting: its Continue says so and keeps the values, and
/// the first's late answer opens nothing in the new setup. Once the answer
/// has come, a fresh Continue sends once.
#[test]
fn an_unanswered_start_holds_the_next_until_its_answer_comes() {
    let mut rt = window();
    let first = open_setup(&mut rt);
    fill(&mut rt, first);
    press(&mut rt, setup::CONTINUE);
    assert_eq!(phase(&rt), Some(PanelPhase::Starting));
    let started = last_start();
    press(&mut rt, add::CANCEL);
    wait(&mut rt, "Cancel closed the dialog", |rt| !shown(rt));
    assert!(rt.state.panes.sign_ins.vault.panel().is_none());
    assert_eq!(
        writes(),
        [WriteKind::Start],
        "a start not answered has no session to cancel"
    );

    let second = open_setup(&mut rt);
    fill(&mut rt, second);
    settle_clicks(&mut rt);
    press(&mut rt, setup::CONTINUE);
    let waiting =
        "The vault hasn’t answered the previous sign-in request yet. Try again in a moment.";
    wait(&mut rt, "the wait is said", |rt| shows(rt, waiting));
    assert!(rt.state.panes.sign_ins.setup.as_ref().unwrap().form.ready());
    assert_eq!(writes(), [WriteKind::Start]);

    answer(&mut rt, started, &recorded()["reply"]["body"]);
    assert!(
        rt.state.panes.sign_ins.vault.panel().is_none(),
        "the first sign-in's late answer opened a step"
    );
    assert_eq!(opening(&rt), Some(second));
    settle_clicks(&mut rt);
    press(&mut rt, setup::CONTINUE);
    assert_eq!(
        writes()
            .iter()
            .filter(|kind| **kind == WriteKind::Start)
            .count(),
        2
    );
    sent_starts(2);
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

/// Cancel and the close button cancel a started sign-in through the gate,
/// which a window just brought forward keeps; a page the window shows in
/// the dialog's place lets the sign-in go without a cancel, and Add shows
/// none of it again.
#[test]
fn cancelling_goes_through_the_gate_and_leaving_lets_the_sign_in_go() {
    let mut rt = window();
    let opening = open_setup(&mut rt);
    fill(&mut rt, opening);
    press(&mut rt, setup::CONTINUE);
    answer(&mut rt, last_start(), &recorded()["reply"]["body"]);
    wait(&mut rt, "the browser step", |rt| {
        shows(rt, personal::BROWSER_STEP)
    });
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s)));
    key(&mut rt, Key::Escape);
    assert!(
        shown(&rt),
        "the dialog closed on a sign-in it couldn't cancel"
    );
    assert!(rt.state.panes.sign_ins.vault.panel().is_some());
    assert_eq!(writes(), [WriteKind::Start]);
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    press(&mut rt, add::CANCEL);
    wait(&mut rt, "Cancel closed the dialog", |rt| !shown(rt));
    assert_eq!(writes(), [WriteKind::Start, WriteKind::Cancel]);

    // Another sign-in, left when the window shows another page.
    let opening = open_setup(&mut rt);
    fill(&mut rt, opening);
    settle_clicks(&mut rt);
    press(&mut rt, setup::CONTINUE);
    answer(&mut rt, last_start(), &recorded()["reply"]["body"]);
    wait(&mut rt, "the browser step", |rt| {
        shows(rt, personal::BROWSER_STEP)
    });
    rt.update(|s, _| {
        let other = s
            .views()
            .iter()
            .find(|view| view.template_name() != TITLE)
            .unwrap()
            .id
            .clone();
        s.show_view(&other);
    });
    wait(&mut rt, "the dialog closed with its page", |rt| !shown(rt));
    assert!(rt.state.panes.sign_ins.vault.panel().is_none());
    assert_eq!(
        writes(),
        [WriteKind::Start, WriteKind::Cancel, WriteKind::Start],
        "leaving sent a cancel"
    );
    assert!(opened_pages(&rt).is_empty());
}

/// Once its page was opened, closing the dialog puts the sign-in away: above
/// the list it says what it says in the dialog, and takes no pasted address.
#[test]
fn one_in_the_browser_goes_on_without_the_dialog() {
    let mut rt = window();
    let opening = open_setup(&mut rt);
    fill(&mut rt, opening);
    press(&mut rt, setup::CONTINUE);
    answer(&mut rt, last_start(), &recorded()["reply"]["body"]);
    press(&mut rt, session::PAGE);
    key(&mut rt, Key::Escape);
    wait(&mut rt, "Escape closed the dialog", |rt| !shown(rt));
    rt.frame(0.);
    assert!(phase(&rt).is_some());
    assert_eq!(writes(), [WriteKind::Start]);
    assert!(shows(&rt, personal::BROWSER_STEP));
    assert!(rect_of(&rt, session::SECRET).is_none());
    press(&mut rt, session::CLOSE);
    assert_eq!(writes(), [WriteKind::Start, WriteKind::Cancel]);
}

/// Slack's first sign-in is made from Catalog: Add says so in place of
/// Continue, which stays off, and neither Continue nor Return sends or
/// opens anything.
#[test]
fn slack_in_add_points_to_catalog_and_continues_to_nothing() {
    let mut rt = window();
    pick(&mut rt, "Slack", SLACK);
    wait(&mut rt, "the line about Catalog", |rt| {
        shows(rt, personal::SLACK_IN_CATALOG)
    });
    assert!(!enabled(&rt, add::CONTINUE));
    key(&mut rt, Key::Enter);
    press(&mut rt, add::CONTINUE);
    assert!(rt.state.panes.sign_ins.setup.is_none());
    assert!(rt.state.panes.sign_ins.vault.panel().is_none());
    assert!(writes().is_empty());
    assert!(shown(&rt));

    let saved = scenes::connector(SLACK, "Slack", "communication", "ok", Some("slack"), false);
    let mut rt = window_sized((980., 640.), vec![saved]);
    pick(&mut rt, "Slack", SLACK);
    wait(&mut rt, "Slack points to Catalog", |rt| {
        shows(rt, personal::SLACK_IN_CATALOG)
    });
    assert!(rect_of(&rt, add::NAME_FIELD).is_none());
    assert!(!enabled(&rt, add::CONTINUE));
    assert!(writes().is_empty());
}

/// A window a script drives may open the setup and type in it, but its
/// Continue sends nothing and its link opens nothing.
#[test]
fn a_look_only_window_sends_nothing_and_opens_nothing() {
    let mut rt = window();
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        s.panes.sign_ins.run_effect = Some(|_, _, _| panic!("a look-only window sent"));
    });
    let opening = open_setup(&mut rt);
    fill(&mut rt, opening);
    press(&mut rt, setup::CONTINUE);
    press(&mut rt, &personal::link_key(setup::PREFIX));
    assert!(rt.state.panes.sign_ins.vault.panel().is_none());
    assert!(opened_pages(&rt).is_empty());
    assert!(rt.state.panes.sign_ins.setup.as_ref().unwrap().form.ready());
}

/// The setup's dialog, its guide, its fields and its foot, measured in
/// 980×640, 1280×800 and 1728×1080 windows: each stands inside the
/// window and inside the dialog, nothing is cut, and the foot stays in
/// sight. The bounds are printed when the test runs.
#[test]
fn the_setup_stands_whole_in_each_window_size() {
    for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        let mut rt = window_sized(size, place_rows());
        let opening = open_setup(&mut rt);
        let keys = [
            crate::dialog::SURFACE.to_owned(),
            format!("{}-guide", setup::PREFIX),
            personal::link_key(setup::PREFIX),
            id_field(opening),
            secret_field(opening),
            crate::dialog::FOOT.to_owned(),
            add::BACK.to_owned(),
            add::CANCEL.to_owned(),
            setup::CONTINUE.to_owned(),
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

/// Every scene of the setup draws its dialog in a window that only looks,
/// and opens nothing.
#[test]
fn the_setup_scenes_draw_without_effects() {
    for name in [
        "add-personal-google",
        "add-personal-google-filled",
        "add-personal-google-refused",
        "add-personal-google-long-words",
        "add-personal-google-browser",
        "add-personal-slack",
        "add-personal-slack-picked",
    ] {
        let mut rt = super::mount_scene(name, (980., 640.));
        wait(&mut rt, name, shown);
        rt.frame(0.);
        assert!(rt.state.windows.first().gate.looks_only(), "{name} can act");
        assert!(opened_pages(&rt).is_empty());
    }
}
