//! A sign-in the person finishes in the browser goes on while they look at
//! another page, close the dialog it was begun in or close its window, and
//! Sign-ins & keys shows them what became of it.

use rune::Tx;

use super::*;
use crate::screen_tests::settle;
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::views::{COMPUTERS_PLACE, place_key};

const EXPIRED: &str =
    "It wasn’t finished within 5 minutes, so the vault stopped waiting. Nothing was changed.";
const ACCOUNT: &str = "test-account";

fn started() -> Value {
    json!({"session": "web", "mode": "loopback", "url": "https://sign-in.example/"})
}

/// The account's sign-in made again, with its page opened in the browser.
fn waiting() -> Runtime<App> {
    let mut rt = window();
    rt.update(|s, _| route::open_for_test(s));
    let id = start_row(&mut rt, ACCOUNT, "sign-in-again");
    reply(&mut rt, id, started());
    press(&mut rt, session::PAGE);
    rt
}

fn go(rt: &mut Runtime<App>, place: &'static str) {
    rt.update(move |s, tx| s.press_view(place_key(place), tx));
    settle(rt, 3);
}

/// The words and controls of the sign-in's step, wherever it is drawn.
fn step(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.contains("-session-"))
        .filter_map(|e| e.text)
        .collect()
}

fn panel(rt: &Runtime<App>) -> Option<WriteId> {
    let panel = rt.state.panes.sign_ins.vault.panel();
    panel.map(|panel| panel.id())
}

fn away(rt: &Runtime<App>) {
    let window = rt.state.windows.first();
    assert!(window.dialog.is_none(), "something opened over the page");
    let place = rt.state.view_of(rt.state.windows.first_id());
    assert_ne!(place.template_name(), TITLE);
}

fn opened(rt: &Runtime<App>) -> Option<&str> {
    rt.state.panes.sign_ins.vault.opened_row()
}

/// Whether the page was left with a press or the app showed another one.
#[test]
fn a_waiting_sign_in_stands_as_it_did_when_the_person_comes_back() {
    let leave: [fn(&mut App, &mut Tx); 2] = [
        |s, tx| s.press_view(place_key(COMPUTERS_PLACE), tx),
        |s, tx| s.open_view(place_key(COMPUTERS_PLACE), tx),
    ];
    for leave in leave {
        let mut rt = waiting();
        settle(&mut rt, 3);
        let (stood, id) = (step(&rt), panel(&rt));
        assert!(stood.iter().any(|words| words == words::OPEN_PAGE));
        assert!(stood.iter().any(|words| words == words::CANCEL));
        rt.update(leave);
        settle(&mut rt, 5);
        away(&rt);
        assert!(step(&rt).is_empty());
        assert_eq!(panel(&rt), id);
        assert!(route::is_open(&rt.state), "its end can still arrive");

        go(&mut rt, TITLE);
        assert_eq!(step(&rt), stood);
        assert_eq!((panel(&rt), opened(&rt)), (id, Some(ACCOUNT)));
        assert_eq!(writes(), [WriteKind::Start], "the vault heard nothing");
    }
}

/// It is finished while the person is elsewhere: nothing shows there, and the
/// row is open for them, once.
#[test]
fn one_finished_elsewhere_is_open_in_its_row_when_the_person_comes_back() {
    let note = "The vault couldn’t find the plan. Set it yourself if you want it shown.";
    let mut rt = waiting();
    go(&mut rt, COMPUTERS_PLACE);
    let on_page = focused(&rt);
    event(
        &mut rt,
        json!({"event": "done", "id": ACCOUNT, "identity": {}, "notes": ["plan_unavailable"]}),
    );
    let read = ROUTE.with_borrow(|route| route.reads.last().cloned());
    answer_list(
        &mut rt,
        read.expect("the list is read again"),
        json!({"rows": place_rows()}),
    );
    settle(&mut rt, 5);
    away(&rt);
    assert_eq!(focused(&rt), on_page);
    assert!(panel(&rt).is_none());

    go(&mut rt, TITLE);
    wait(&mut rt, "the row is open with its note", |rt| {
        drawn(rt, note)
    });
    assert_eq!(opened(&rt), Some(ACCOUNT));
    let picked = rt.state.panes.sign_ins.picked.as_ref();
    assert_eq!(picked.map(|at| at.id.as_str()), Some(ACCOUNT));
    assert!(in_sight(&rt, &row_key(1, Section::AiModels, ACCOUNT)));

    // Seen, it goes with the page as before.
    go(&mut rt, COMPUTERS_PLACE);
    assert!(!route::is_open(&rt.state));
    go(&mut rt, TITLE);
    assert_eq!(opened(&rt), None);
    assert!(!drawn(&rt, note));
}

/// It fails while the person is elsewhere: the reason waits on its row until
/// they close it there, and no other sign-in waits for that.
#[test]
fn the_reason_one_failed_elsewhere_stays_until_it_is_closed() {
    let mut rt = waiting();
    go(&mut rt, COMPUTERS_PLACE);
    event(&mut rt, json!({"event": "failed", "reason": "expired"}));
    settle(&mut rt, 5);
    away(&rt);
    for _ in 0..2 {
        go(&mut rt, TITLE);
        assert!(drawn(&rt, EXPIRED));
        assert_eq!(opened(&rt), Some(ACCOUNT));
        go(&mut rt, COMPUTERS_PLACE);
    }
    go(&mut rt, TITLE);
    press(&mut rt, session::CLOSE);
    settle(&mut rt, 3);
    assert!(!drawn(&rt, EXPIRED));
    go(&mut rt, COMPUTERS_PLACE);
    go(&mut rt, TITLE);
    assert!(!drawn(&rt, EXPIRED));
    assert_eq!(writes(), [WriteKind::Start]);
}

#[test]
fn cancel_still_ends_it_and_frees_the_place() {
    let mut rt = waiting();
    go(&mut rt, COMPUTERS_PLACE);
    go(&mut rt, TITLE);
    press(&mut rt, session::CLOSE);
    assert_eq!(writes(), [WriteKind::Start, WriteKind::Cancel]);
    assert!(panel(&rt).is_none());
    start_row(&mut rt, "test-key", "replace-key");
    assert_eq!(writes().len(), 3, "the next one starts at once");
}

/// A key typed into a row's form goes with the page, as everything on it.
#[test]
fn a_key_being_typed_goes_with_the_page() {
    let mut rt = window();
    rt.update(|s, _| route::open_for_test(s));
    let id = start_row(&mut rt, "test-key", "replace-key");
    reply(&mut rt, id, json!({"session": "one", "mode": "key"}));
    wait(&mut rt, "the key field", |rt| {
        focused(rt).as_deref() == Some(session::SECRET)
    });
    text(&mut rt, "not retained");
    go(&mut rt, COMPUTERS_PLACE);
    assert!(panel(&rt).is_none());
    assert!(rt.state.panes.sign_ins.secret.empty());
    assert!(!route::is_open(&rt.state));
}

fn adding(rt: &Runtime<App>) -> bool {
    matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(crate::dialog::Dialog::AddSignIn(_))
    )
}

/// A sign-in begun with Add, which shows its page to open.
fn add_shows_the_page() -> Runtime<App> {
    let mut rt = window();
    rt.update(|s, _| route::open_for_test(s));
    press(&mut rt, "sign-ins-add");
    press(&mut rt, "sign-ins-provider-chatgpt:openai-pick");
    press(&mut rt, add::CONTINUE);
    reply(&mut rt, last_start(), started());
    wait(&mut rt, "the page to open", |rt| {
        rect_of(rt, session::PAGE).is_some()
    });
    rt
}

/// Escape, the close button and a press outside, which put a dialog away.
fn put_away(rt: &mut Runtime<App>, how: usize) {
    match how {
        0 => key(rt, Key::Escape),
        1 => {
            let close = labelled(rt, "Close").expect("the close button");
            click(rt, close);
        }
        _ => click(rt, [4., 400., 4., 4.]),
    }
    wait(rt, "the dialog closed", |rt| !adding(rt));
    settle(rt, 3);
}

#[test]
fn closing_adds_dialog_puts_away_a_sign_in_in_the_browser() {
    for how in 0..3 {
        let mut rt = add_shows_the_page();
        press(&mut rt, session::PAGE);
        let id = panel(&rt);
        put_away(&mut rt, how);
        assert_eq!((panel(&rt), writes()), (id, vec![WriteKind::Start]));
        let shown = step(&rt);
        for words in [words::OPEN_PAGE, words::CANCEL] {
            assert!(shown.iter().any(|shown| shown == words), "{words}");
        }
        // It stands there still after another page, and Add shows its step.
        go(&mut rt, COMPUTERS_PLACE);
        go(&mut rt, TITLE);
        assert_eq!(step(&rt), shown);
        press(&mut rt, "sign-ins-add");
        wait(&mut rt, "Add's dialog is back", adding);
        settle(&mut rt, 3);
        assert!(step(&rt).is_empty(), "it stands in one place");
        assert!(rect_of(&rt, session::PAGE).is_some());
        assert_eq!(panel(&rt), id);

        press(&mut rt, add::CANCEL);
        wait(&mut rt, "Cancel closed the dialog", |rt| !adding(rt));
        assert_eq!(writes(), [WriteKind::Start, WriteKind::Cancel]);
        assert!(panel(&rt).is_none());
    }
}

/// Cancel above the list ends it as Cancel in the dialog does.
#[test]
fn cancel_above_the_list_ends_a_sign_in_begun_with_add() {
    let mut rt = add_shows_the_page();
    press(&mut rt, session::PAGE);
    put_away(&mut rt, 0);
    press(&mut rt, session::CLOSE);
    settle(&mut rt, 3);
    assert_eq!(writes(), [WriteKind::Start, WriteKind::Cancel]);
    assert!(panel(&rt).is_none() && step(&rt).is_empty());
    press(&mut rt, "sign-ins-add");
    wait(&mut rt, "Add's list", |rt| {
        rect_of(rt, add::SEARCH).is_some()
    });
}

/// Nothing goes on yet before its page was opened, so closing the dialog
/// drops it as before.
#[test]
fn closing_adds_dialog_before_the_page_was_opened_cancels() {
    for how in 0..3 {
        let mut rt = add_shows_the_page();
        put_away(&mut rt, how);
        assert_eq!(writes(), [WriteKind::Start, WriteKind::Cancel]);
        assert!(panel(&rt).is_none() && step(&rt).is_empty());
    }
}

/// Finished without its dialog: nothing opens, and its new row is open.
#[test]
fn one_begun_with_add_ends_in_its_row() {
    let mut rt = add_shows_the_page();
    press(&mut rt, session::PAGE);
    put_away(&mut rt, 0);
    go(&mut rt, COMPUTERS_PLACE);
    event(
        &mut rt,
        json!({"event": "done", "id": "chatgpt:openai", "identity": {}, "notes": []}),
    );
    let mut rows = place_rows();
    rows.push(scenes::connector(
        "chatgpt:openai",
        "ChatGPT",
        "ai_models",
        "ok",
        Some("openai"),
        false,
    ));
    let read = ROUTE.with_borrow(|route| route.reads.last().cloned());
    answer_list(&mut rt, read.unwrap(), json!({"rows": rows}));
    settle(&mut rt, 5);
    away(&rt);
    go(&mut rt, TITLE);
    assert_eq!(opened(&rt), Some("chatgpt:openai"));
    assert!(!adding(&rt) && step(&rt).is_empty());
}

/// Two windows, the second on Sign-ins & keys with the account's sign-in
/// waiting, the first on `first`.
fn two(first: &'static str) -> (Runtime<App>, String) {
    let (mut rt, b) = two_windows();
    ROUTE.with_borrow_mut(|route| *route = Recording::default());
    in_window(&mut rt, &b, |s, tx| s.open_view(place_key(TITLE), tx));
    rt.update(move |s, tx| {
        s.open_view(place_key(first), tx);
        for window in s.windows.ids() {
            *s.windows.get_mut(window).gate = Gate::settled(crate::gate::now(s));
        }
        s.panes.sign_ins.vault = scenes::inventory_and_watch(place_rows(), false, Vec::new()).0;
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
        route::open_for_test(s);
        scenes::goes_on::of_row(s, ACCOUNT);
    });
    settle(&mut rt, 3);
    (rt, b)
}

#[test]
fn only_closing_the_last_window_ends_it() {
    for first in [COMPUTERS_PLACE, TITLE] {
        let (mut rt, b) = two(first);
        let id = panel(&rt);
        assert!(id.is_some());
        assert!(rt.request_close_window(&b));
        settle(&mut rt, 5);
        assert_eq!(panel(&rt), id, "the window it began in closed");
        assert_eq!(writes(), []);
        go(&mut rt, TITLE);
        assert_eq!(opened(&rt), Some(ACCOUNT));
        assert!(step(&rt).iter().any(|words| words == words::CANCEL));

        rt.update(crate::placement::close_or_quit);
        assert!(panel(&rt).is_none(), "the last window closed");
        assert_eq!(writes(), []);
    }
}

/// A key being typed in one window stays when another one closes.
#[test]
fn closing_a_window_leaves_the_step_another_one_shows() {
    let (mut rt, b) = two(TITLE);
    rt.update(|s, tx| {
        // In place of the account's sign-in.
        s.panes.sign_ins.vault = scenes::inventory_and_watch(place_rows(), false, Vec::new()).0;
        let key = s.panes.sign_ins.vault.row_key("test-key").unwrap();
        actions::with_input(s, alfonso_core::gate::Press::Direct, tx, |state, input| {
            let replace = alfonso_core::sign_ins::rows::RowAction::ReplaceKey;
            state.vault.start_row(&key, replace, input)
        });
    });
    let id = panel(&rt);
    assert!(id.is_some());
    assert!(rt.request_close_window(&b));
    settle(&mut rt, 3);
    assert_eq!(panel(&rt), id);
    assert_eq!(writes(), [WriteKind::Start]);
}

/// Another row's Sign in again on the page itself brings the open one into
/// sight, and a failed one gives way.
#[test]
fn a_rows_own_button_shows_the_open_sign_in_or_replaces_a_failed_one() {
    let mut rt = add_shows_the_page();
    press(&mut rt, session::PAGE);
    put_away(&mut rt, 0);
    let id = panel(&rt);
    let button = format!("{}-sign-in-again", row_key(1, Section::AiModels, ACCOUNT));
    press(&mut rt, &button);
    assert_eq!((panel(&rt), writes()), (id, vec![WriteKind::Start]));
    event(&mut rt, json!({"event": "failed", "reason": "expired"}));
    settle(&mut rt, 3);
    assert!(drawn(&rt, EXPIRED));
    press(&mut rt, &button);
    assert_eq!(writes(), [WriteKind::Start, WriteKind::Start]);
    assert!(!drawn(&rt, EXPIRED));
}
