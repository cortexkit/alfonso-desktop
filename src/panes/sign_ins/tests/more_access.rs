//! The button of an approval card that asks for more access at a service, in
//! a window: what its press sends and to whom, where the keyboard goes, each
//! step the card shows until its module closes it, and that the sign-in is the
//! card's and not the dialog's.

use std::cell::RefCell;

use alfonso_core::gate::Gate;
use alfonso_core::model::Source;
use alfonso_core::panes::ask_dialog::approval::more_access as rules;
use alfonso_core::sign_ins::state::{Effect, SessionWatch, WriteBody, WriteId, WriteKind};
use alfonso_core::sign_ins::words;
use alfonso_core::wire::consent::{self, Answered, Update};
use rune::{Key, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{App, click, focused, key, rect_of, wait, window_of, words as drawn};
use crate::panes::ask_dialog::more_access_scenes as cards;
use crate::panes::document::outside;
use crate::panes::sign_ins::more_access::{BUTTON, OPEN_AGAIN, STOP, press_as_drawn, samples};
use crate::panes::sign_ins::other_account::{KEEP, REPLACE};
use crate::panes::sign_ins::route::{self, Arrival};
use crate::panes::sign_ins::scenes;

const PAGE: &str = "https://sign-in.example/authorize?state=sample";
const WAITING: &str = "Waiting for Cloudflare…";
const NO_LONGER_WAITING: &str = "This ask is no longer waiting: it was answered or ended.";

#[derive(Default)]
struct Recording {
    writes: Vec<(WriteId, WriteKind, Value)>,
    session: Option<SessionWatch>,
    /// The choices sent to Approvals.
    answers: Vec<String>,
}

thread_local! {
    static ROUTE: RefCell<Recording> = RefCell::new(Recording::default());
}

fn record(effect: Effect) {
    ROUTE.with_borrow_mut(|route| match effect {
        Effect::WatchSession(watch) => route.session = Some(watch),
        Effect::Write {
            id,
            kind,
            body: WriteBody::Plain((_, _, body)),
        } => route
            .writes
            .push((id, kind, serde_json::from_slice(&body).unwrap())),
        Effect::Write { .. } => panic!("a card's sign-in sends no secret"),
        Effect::Read(_) | Effect::WatchInventory(_) => {}
        Effect::AtHome { .. } | Effect::OpenPage(_) | Effect::CopyText(_) => {
            panic!("a window effect went to the route")
        }
    });
}

/// Every request sent to the vault, as its method and parameters.
fn sent() -> Vec<Value> {
    ROUTE.with_borrow(|route| {
        route
            .writes
            .iter()
            .map(|(_, _, body)| body.clone())
            .collect()
    })
}

/// The choices sent to Approvals, which takes each at once.
fn answers() -> Vec<String> {
    ROUTE.with_borrow(|route| route.answers.clone())
}

fn starts() -> usize {
    ROUTE.with_borrow(|route| {
        let starts = route.writes.iter();
        starts
            .filter(|(_, kind, _)| *kind == WriteKind::Start)
            .count()
    })
}

/// A window whose vault answers, with the route open as it is while a card
/// needs it.
fn window(install: impl FnOnce(&mut App) + 'static) -> Runtime<App> {
    let mut rt = window_of((1440., 900.));
    ROUTE.with_borrow_mut(|route| *route = Recording::default());
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.documents.outside = Some(Vec::new());
        s.panes.sign_ins.vault = scenes::inventory(samples::rows(), false);
        s.panes.sign_ins.run_effect = Some(|_, effect, _| record(effect));
        route::open_for_test(s);
        s.model.source = Source::Live;
        s.panes.ask_dialog.approval_wire = Some(Box::new(|request| {
            let body: Value = serde_json::from_slice(request.body()).unwrap();
            let choice = body["params"]["choiceId"].as_str().unwrap().to_owned();
            ROUTE.with_borrow_mut(|route| route.answers.push(choice));
            Some(Ok(Answered::Taken))
        }));
        install(s);
    });
    rt.frame(0.);
    rt
}

/// Cloudflare's card, open in the window.
fn cloudflare() -> Runtime<App> {
    let mut rt = window(|s| {
        cards::install(s, &cards::cloudflare());
    });
    wait(&mut rt, "the card's button", |rt| {
        rect_of(rt, BUTTON).is_some()
    });
    rt
}

fn press(rt: &mut Runtime<App>, control: &str) {
    wait(rt, control, |rt| rect_of(rt, control).is_some());
    let rect = rect_of(rt, control).unwrap();
    click(rt, rect);
    rt.frame(0.);
}

fn started(rt: &mut Runtime<App>, answer: Result<Value, CallError>) {
    let id = ROUTE.with_borrow(|route| route.writes.last().expect("a start").0);
    rt.update(move |s, tx| {
        let body = answer.map(|reply| serde_json::to_vec(&reply).unwrap());
        route::apply(s, Arrival::Write(id, WriteKind::Start, body), tx);
    });
    rt.frame(0.);
}

/// The connection ended before the vault's answer came.
fn lost() -> CallError {
    CallError::OutcomeUnknown("the route closed".into())
}

fn with_a_page(rt: &mut Runtime<App>) {
    started(
        rt,
        Ok(json!({"result": {"session": "s-1", "mode": "loopback", "url": PAGE}})),
    );
}

fn event(rt: &mut Runtime<App>, event: Value) {
    let watch = ROUTE.with_borrow(|route| route.session.clone().expect("the watched session"));
    rt.update(move |s, tx| {
        let body = serde_json::to_vec(&json!({"result": event})).unwrap();
        route::apply(s, Arrival::Session(watch, Ok(body)), tx);
    });
    rt.frame(0.);
}

fn saved(rt: &mut Runtime<App>) {
    event(
        rt,
        json!({"event": "done", "id": samples::CLOUDFLARE, "notes": [],
            "identity": {"account_id": null, "email": "person@example.com", "org_name": null}}),
    );
}

fn failed(rt: &mut Runtime<App>, reason: &str) {
    event(rt, json!({"event": "failed", "reason": reason}));
}

fn opened_pages(rt: &Runtime<App>) -> Vec<String> {
    let actions = rt.state.documents.outside.as_ref().unwrap();
    actions
        .iter()
        .map(|action| match action {
            outside::Action::Web(url) => url.clone(),
            other => panic!("not a page: {other:?}"),
        })
        .collect()
}

fn sample(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// What Approvals' watch delivers for a card on this computer's list.
fn delivered(rt: &mut Runtime<App>, item: &Value) {
    let card = consent::card(&item["card"]).unwrap();
    rt.update(move |s, _| {
        s.data.apply_approval(Update::Changed(Box::new(card)));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    rt.frame(0.);
}

fn change_in_place(rt: &mut Runtime<App>) {
    let change = sample(include_str!(
        "../../../../fixtures/consent-sign-in-v1/change-in-place.json"
    ));
    delivered(rt, &change["watch_item"]);
}

/// The press asks the vault for exactly the sign-in the card names, once, and
/// tells Approvals nothing: the card still waits. Its page opens by itself
/// once, and again only by a press.
#[test]
fn the_press_opens_exactly_the_cards_sign_in_and_answers_nothing() {
    let mut rt = cloudflare();
    let button = rect_of(&rt, BUTTON).unwrap();
    let not_now = rect_of(&rt, "option-1").unwrap();
    assert!(button[1] + button[3] <= not_now[1], "the button is first");
    press(&mut rt, BUTTON);
    let start = json!({"method": "login.start", "params": {
        "provider": "mcp",
        "id": "oauth:mcp:mcp.cloudflare.com-08594bff",
        "resource": "https://mcp.cloudflare.com/mcp",
        "scopes": ["account:read", "user:read", "workers:read", "workers:write"],
        "replace": true,
    }});
    assert_eq!(sent(), std::slice::from_ref(&start));
    assert!(drawn(&rt, WAITING));
    assert!(rect_of(&rt, BUTTON).is_none(), "the wait takes its place");
    assert!(opened_pages(&rt).is_empty());
    with_a_page(&mut rt);
    wait(&mut rt, "the page opened", |rt| {
        !opened_pages(rt).is_empty()
    });
    for _ in 0..5 {
        rt.frame(1. / 60.);
    }
    assert_eq!(opened_pages(&rt), [PAGE]);
    press(&mut rt, OPEN_AGAIN);
    assert_eq!(opened_pages(&rt), [PAGE, PAGE]);
    assert_eq!(sent(), [start]);
    assert_eq!(rt.state.data.approvals.cards["el_1"].state, "pending");
    assert!(answers().is_empty(), "nothing goes to Approvals");
}

/// The first Tab reaches the button, Return presses it, and the keyboard is
/// then on the control that opens the page again.
#[test]
fn the_keyboard_reaches_the_button_first_and_goes_on_to_the_page() {
    let mut rt = cloudflare();
    key(&mut rt, Key::Tab);
    assert_eq!(focused(&rt).as_deref(), Some(BUTTON));
    key(&mut rt, Key::Enter);
    assert_eq!(starts(), 1);
    with_a_page(&mut rt);
    wait(&mut rt, "the keyboard follows", |rt| {
        focused(rt).as_deref() == Some(OPEN_AGAIN)
    });
    key(&mut rt, Key::Tab);
    assert_eq!(focused(&rt).as_deref(), Some(STOP));
    key(&mut rt, Key::Enter);
    wait(&mut rt, "the button is back", |rt| {
        focused(rt).as_deref() == Some(BUTTON)
    });
    let last = sent().pop().unwrap();
    assert_eq!(last["method"], "login.cancel");
    assert_eq!(starts(), 1, "stopping starts nothing");
}

/// The sign-in is the first of three answers with a number each: 1 starts it,
/// and the card's own follow as 2 and 3. While it goes on and when it ends,
/// the answers below stay where they are.
#[test]
fn the_sign_in_is_answer_one_and_moves_no_other() {
    let mut rt = cloudflare();
    let below = |rt: &Runtime<App>| [rect_of(rt, "option-1"), rect_of(rt, "option-2")];
    let rest = below(&rt);
    assert!(rest.iter().all(Option::is_some));
    key(&mut rt, Key::Text("2".into()));
    wait(&mut rt, "Not now is readied", |rt| {
        rect_of(rt, "option-1-tag").is_some()
    });
    assert_eq!(starts(), 0);
    key(&mut rt, Key::Text("1".into()));
    assert_eq!(starts(), 1);
    assert!(answers().is_empty());
    with_a_page(&mut rt);
    assert_eq!(below(&rt), rest, "while the person signs in");
    key(&mut rt, Key::Text("1".into()));
    assert_eq!(starts(), 1, "one sign-in at a time");
    failed(&mut rt, "cancelled");
    wait(&mut rt, "the button is back", |rt| {
        rect_of(rt, BUTTON).is_some()
    });
    assert_eq!(below(&rt), rest, "after it was cancelled");
}

/// Google Workspace's sign-in names no address.
#[test]
fn googles_sign_in_names_no_address() {
    let mut rt = window(|s| {
        cards::install(s, &cards::google());
    });
    press(&mut rt, BUTTON);
    assert_eq!(
        sent(),
        [json!({"method": "login.start", "params": {
            "provider": "google-workspace",
            "id": "oauth:google-workspace",
            "scopes": ["https://www.googleapis.com/auth/gmail.modify"],
            "replace": true,
        }})]
    );
    assert!(drawn(&rt, "Waiting for Google Workspace…"));
}

/// A card that changes while it is open is drawn anew in place. A press meant
/// for what it said before starts nothing; one on the button as it is drawn now
/// asks for what the card says now.
#[test]
fn a_press_starts_only_what_the_button_was_drawn_for() {
    let mut rt = cloudflare();
    let serial = opened(&rt).expect("the dialog is open");
    let before = rt.state.data.approvals.cards["el_1"].sign_in.clone();
    change_in_place(&mut rt);
    assert_eq!(opened(&rt), Some(serial), "the same dialog");
    rt.update(move |s, tx| press_as_drawn(s, "el_1", &before.unwrap(), tx));
    rt.frame(0.);
    assert_eq!(starts(), 0, "the older list is no longer asked for");
    // Delivered the same way, one for the card as it is now does start.
    let now = rt.state.data.approvals.cards["el_1"].sign_in.clone();
    rt.update(move |s, tx| press_as_drawn(s, "el_1", &now.unwrap(), tx));
    rt.frame(0.);
    assert_eq!(starts(), 1);
    assert_eq!(
        sent()[0]["params"]["scopes"],
        json!([
            "account:read",
            "user:read",
            "workers:read",
            "workers:write",
            "d1:write"
        ])
    );
}

fn opened(rt: &Runtime<App>) -> Option<u64> {
    match &*rt.state.windows.first().dialog {
        Some(crate::dialog::Dialog::Ask(opened)) => Some(opened.serial()),
        _ => None,
    }
}

/// A saved sign-in is checked until its card closes, which says that the
/// access was added, in place of today's words for a card that ended.
#[test]
fn a_saved_sign_in_is_checked_until_the_card_closes_as_added() {
    for (closed, said) in [
        (
            include_str!("../../../../fixtures/consent-sign-in-v1/closed-access-added.json"),
            "Access added",
        ),
        (
            include_str!("../../../../fixtures/consent-sign-in-v1/closed-without-reason.json"),
            NO_LONGER_WAITING,
        ),
    ] {
        let mut rt = cloudflare();
        press(&mut rt, BUTTON);
        with_a_page(&mut rt);
        saved(&mut rt);
        assert!(drawn(&rt, rules::CHECKING));
        assert!(rect_of(&rt, BUTTON).is_none());
        delivered(&mut rt, &sample(closed)["watch_item"]);
        wait(&mut rt, "the card says how it ended", |rt| drawn(rt, said));
        assert!(!drawn(&rt, rules::CHECKING));
        // Where nothing was added, the button keeps its place among the
        // answers, and like them takes no press any more.
        if let Some(button) = rect_of(&rt, BUTTON) {
            assert_eq!(said, NO_LONGER_WAITING);
            rt.frame(1.);
            click(&mut rt, button);
            rt.frame(0.);
        }
        assert_eq!(starts(), 1);
    }
}

/// A check that takes twenty seconds gives the button back, saying that it
/// goes on; a changed card gives it back at once and says nothing.
#[test]
fn the_button_comes_back_after_twenty_seconds_or_with_a_changed_card() {
    let mut rt = cloudflare();
    press(&mut rt, BUTTON);
    with_a_page(&mut rt);
    saved(&mut rt);
    rt.frame(19.);
    assert!(drawn(&rt, rules::CHECKING));
    rt.frame(1.1);
    wait(&mut rt, "the button is back", |rt| {
        rect_of(rt, BUTTON).is_some()
    });
    assert!(drawn(&rt, rules::STILL_CHECKING));
    assert_eq!(starts(), 1, "nothing starts by itself");
    press(&mut rt, BUTTON);
    assert_eq!(starts(), 2);
    assert!(!drawn(&rt, rules::STILL_CHECKING));

    let mut rt = cloudflare();
    press(&mut rt, BUTTON);
    with_a_page(&mut rt);
    saved(&mut rt);
    change_in_place(&mut rt);
    wait(&mut rt, "the button is back", |rt| {
        rect_of(rt, BUTTON).is_some()
    });
    assert!(!drawn(&rt, rules::CHECKING) && !drawn(&rt, rules::STILL_CHECKING));
}

/// A sign-in that wasn't finished says why in the vault's words and gives the
/// button back. A lost answer does the same: it never starts a second one.
#[test]
fn an_unfinished_sign_in_says_why_and_only_a_press_starts_another() {
    let mut rt = cloudflare();
    press(&mut rt, BUTTON);
    with_a_page(&mut rt);
    failed(&mut rt, "cancelled");
    wait(&mut rt, "the vault's reason", |rt| {
        drawn(rt, "The sign-in was cancelled. Nothing was changed.")
    });
    assert!(rect_of(&rt, BUTTON).is_some());
    assert_eq!(starts(), 1);
    // It is back in the very place it had, where a second click right after
    // the first one would be half of a double click.
    rt.frame(1.);
    press(&mut rt, BUTTON);
    assert_eq!(starts(), 2);
    started(&mut rt, Err(lost()));
    for _ in 0..30 {
        rt.frame(1.);
    }
    assert_eq!(starts(), 2, "a lost answer starts nothing");
    assert!(rect_of(&rt, BUTTON).is_some());
    assert!(rect_of(&rt, "more-access-line").is_some(), "it says why");
}

/// Another account than the saved one: the same question as everywhere, with
/// the keyboard on Keep, and a yes that starts the sign-in once more.
#[test]
fn another_account_is_asked_about_as_everywhere_else() {
    for replaces in [false, true] {
        let mut rt = cloudflare();
        press(&mut rt, BUTTON);
        with_a_page(&mut rt);
        failed(&mut rt, "account_changed");
        wait(&mut rt, "Keep has the keyboard", |rt| {
            focused(rt).as_deref() == Some(KEEP)
        });
        // Whose sign-in at a server is saved is known only from Service
        // Connections, which this window hasn't read.
        let question = words::account_question(None);
        assert!(drawn(&rt, question.title) && drawn(&rt, &question.text));
        if replaces {
            press(&mut rt, REPLACE);
            let mut again = sent()[0].clone();
            again["params"]["replace_account"] = json!(true);
            assert_eq!(sent()[1], again);
            assert!(drawn(&rt, WAITING));
        } else {
            press(&mut rt, KEEP);
            wait(&mut rt, "the button is back", |rt| {
                rect_of(rt, BUTTON).is_some()
            });
            assert_eq!(starts(), 1);
        }
    }
}

/// The sign-in goes on when the dialog closes, and the card opened again
/// shows where it stands. Once the card is answered the wait is over, and
/// the vault's route closes with it.
#[test]
fn the_sign_in_outlives_its_dialog_and_ends_with_its_card() {
    let mut rt = cloudflare();
    press(&mut rt, BUTTON);
    with_a_page(&mut rt);
    key(&mut rt, Key::Escape);
    wait(&mut rt, "the dialog closed", |rt| opened(rt).is_none());
    for _ in 0..10 {
        rt.frame(1. / 60.);
    }
    assert!(route::is_open(&rt.state));
    let under_way = |rt: &Runtime<App>| {
        let panel = rt.state.panes.sign_ins.vault.panel();
        panel.and_then(|panel| panel.card()).map(str::to_owned)
    };
    assert_eq!(under_way(&rt).as_deref(), Some("el_1"));
    let reopen = |rt: &mut Runtime<App>| {
        rt.update(|s, _| {
            let by = crate::dialog::one_holder::By::Itself(s.windows.first_id());
            assert!(crate::panes::ask_dialog::open(s, by, "el_1"));
        });
        rt.frame(0.);
    };
    reopen(&mut rt);
    wait(&mut rt, "it still waits", |rt| drawn(rt, WAITING));
    assert_eq!(starts(), 1);

    // An answer from the phone ends it, with the dialog closed again.
    key(&mut rt, Key::Escape);
    wait(&mut rt, "the dialog closed", |rt| opened(rt).is_none());
    let mut record = cards::cloudflare();
    record["state"] = json!("answered");
    delivered(&mut rt, &json!({ "card": record }));
    wait(&mut rt, "the wait is over", |rt| under_way(rt).is_none());
    wait(&mut rt, "the route closed", |rt| !route::is_open(&rt.state));
    assert_eq!(sent().len(), 1, "nothing more is sent");
}

/// Leaving the Sign-ins & keys place leaves the card's sign-in alone.
#[test]
fn leaving_the_sign_ins_place_keeps_a_cards_sign_in() {
    let mut rt = window(|s| {
        s.show_view_keyed(super::TITLE);
        cards::install(s, &cards::cloudflare());
    });
    press(&mut rt, BUTTON);
    with_a_page(&mut rt);
    key(&mut rt, Key::Escape);
    wait(&mut rt, "the dialog closed", |rt| opened(rt).is_none());
    rt.update(|s, tx| {
        route::leave(s, alfonso_core::sign_ins::state::Close::Place, tx);
        s.show_view_keyed(crate::views::NEEDS_PLACE);
    });
    for _ in 0..10 {
        rt.frame(1. / 60.);
    }
    assert!(route::is_open(&rt.state));
    assert!(rt.state.panes.sign_ins.vault.panel().is_some());
    assert_eq!(sent().len(), 1, "no cancel is sent");
}

/// Both answers can be given while the person signs in. One ends the wait
/// with the card, and sends the vault nothing.
#[test]
fn both_answers_stay_usable_and_end_the_wait() {
    for (answer, choice) in [("option-1", "not_now"), ("option-2", "dont_ask")] {
        let mut rt = cloudflare();
        press(&mut rt, BUTTON);
        with_a_page(&mut rt);
        press(&mut rt, answer);
        let tag = format!("{answer}-tag");
        wait(&mut rt, "the answer is readied", |rt| {
            rect_of(rt, &tag).is_some()
        });
        assert!(drawn(&rt, WAITING), "a first press ends nothing");
        // Beside the first press, or the two would count as a double click.
        let [x, y, w, h] = rect_of(&rt, answer).unwrap();
        click(&mut rt, [x + 14., y, w, h]);
        rt.frame(0.);
        wait(&mut rt, "the card was answered", |rt| opened(rt).is_none());
        assert_eq!(answers(), [choice]);
        wait(&mut rt, "the wait is over", |rt| {
            rt.state.panes.sign_ins.vault.panel().is_none()
        });
        assert_eq!(sent().len(), 1, "only the start went to the vault");
    }
}

/// A paired computer's card has no button: it says where to do it.
#[test]
fn a_paired_computers_card_says_where_to_do_it() {
    let mut rt = window(|s| {
        cards::install_paired(s, &cards::cloudflare());
    });
    wait(&mut rt, "where to do it", |rt| {
        drawn(rt, "Do this in Alfonso on mac-garden.")
    });
    assert!(rect_of(&rt, BUTTON).is_none());
    assert!(rect_of(&rt, "option-1").is_some(), "its answers stay");
}

/// A button this app can't use leaves the card with its answers alone.
#[test]
fn a_malformed_button_is_not_drawn() {
    let mut record = cards::cloudflare();
    record["signIn"]["provider"] = json!("microsoft-365");
    let mut rt = window(move |s| {
        cards::install(s, &record);
    });
    wait(&mut rt, "the answers", |rt| {
        rect_of(rt, "option-2").is_some()
    });
    assert!(rect_of(&rt, BUTTON).is_none());
}

/// The vault takes one sign-in at a time: while one is open for another card,
/// this one says so, and its button does nothing.
#[test]
fn a_second_card_waits_for_the_first_ones_sign_in() {
    let mut rt = window(|s| {
        cards::install(s, &cards::cloudflare());
    });
    press(&mut rt, BUTTON);
    with_a_page(&mut rt);
    rt.update(|s, _| {
        let mut record = cards::google();
        record["elicitationId"] = json!("el_2");
        let first = s.data.approvals.cards["el_1"].clone();
        let second = cards::card(s, &record);
        s.close_dialog(s.windows.first_id());
        s.data.approvals.apply(Update::All(vec![first, second]));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
        let by = crate::dialog::one_holder::By::Itself(s.windows.first_id());
        assert!(crate::panes::ask_dialog::open(s, by, "el_2"));
    });
    wait(&mut rt, "why the button waits", |rt| {
        drawn(rt, rules::ANOTHER_OPEN)
    });
    press(&mut rt, BUTTON);
    assert_eq!(starts(), 1);
}
