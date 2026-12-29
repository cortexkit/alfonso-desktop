use std::cell::{Cell, RefCell};

use alfonso_core::gate::Gate;
use alfonso_core::sign_ins::state::{Effect, ReadKind, WriteBody};
use alfonso_core::sign_ins::uses::Section;
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::{App, focused, key, rect_of, row_key, scene, text, wait, washed, window_of, words};
use crate::panes::sign_ins::{TITLE, add, other_computers, route, scenes, search};

fn tab_to(rt: &mut Runtime<App>, control: &str) {
    for _ in 0..24 {
        if focused(rt).as_deref() == Some(control) {
            return;
        }
        key(rt, Key::Tab);
    }
    assert_eq!(focused(rt).as_deref(), Some(control));
}

thread_local! {
    static SENT: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
}

fn sent() -> Vec<Value> {
    SENT.with_borrow(Vec::clone)
}

/// Lets presses in the scene's window act as a person's do, and keeps what
/// they would send.
fn as_a_persons(rt: &mut Runtime<App>) {
    SENT.with_borrow_mut(Vec::clear);
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.sign_ins.preview = None;
        s.panes.sign_ins.run_effect = Some(|_, effect, _| {
            if let Effect::Write {
                body: WriteBody::Plain((_, _, body)),
                ..
            } = effect
            {
                SENT.with_borrow_mut(|sent| sent.push(serde_json::from_slice(&body).unwrap()));
            }
        });
    });
}

fn lost_keys(rt: &Runtime<App>) -> [String; 3] {
    rt.state
        .panes
        .sign_ins
        .vault
        .lost_logins()
        .iter()
        .map(|login| other_computers::lost_key(1, login))
        .collect::<Vec<_>>()
        .try_into()
        .unwrap()
}

fn drawn(rt: &Runtime<App>, is: impl Fn(&ElementInfo) -> bool) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && is(e))
        .expect("it is drawn")
}

fn keyed(rt: &Runtime<App>, key: &str) -> ElementInfo {
    drawn(rt, |e| e.key.as_deref() == Some(key))
}

/// The keys the foot of the window names, as a screen reader hears them.
fn foot(rt: &Runtime<App>) -> String {
    keyed(rt, "status-keys").label.unwrap()
}

#[test]
fn lost_logins_can_be_searched_and_only_supported_ones_offer_sign_in_again() {
    let mut rt = scene("sign-ins-lost-logins", (1440., 900.));
    let [chatgpt, cursor, mcp] = lost_keys(&rt);
    wait(&mut rt, "all three lost logins are drawn", |rt| {
        [&chatgpt, &cursor, &mcp]
            .into_iter()
            .all(|id| rect_of(rt, id).is_some())
    });
    assert!(words(&rt, "WENT WITH A REMOVED COMPUTER"));
    assert!(rect_of(&rt, &format!("{chatgpt}-start")).is_some());
    assert!(rect_of(&rt, &format!("{cursor}-start")).is_none());
    assert!(rect_of(&rt, &format!("{cursor}-dismiss")).is_some());
    let mcp_button = format!("{mcp}-start");
    assert!(rt.elements().iter().any(|e| {
        e.key.as_deref() == Some(&mcp_button)
            && e.role == "button"
            && e.label
                .as_deref()
                .is_some_and(|label| label.starts_with("Sign in again: tools.example.test"))
    }));
    tab_to(&mut rt, &mcp_button);
    key(&mut rt, Key::Enter);
    assert!(
        rt.state.panes.sign_ins.vault.panel().is_none(),
        "the picture window sends nothing"
    );

    rt.update(|_, tx| crate::ui::focus(tx, search::FIELD));
    wait(&mut rt, "the search field has focus", |rt| {
        focused(rt).as_deref() == Some(search::FIELD)
    });
    for ch in "cursor".chars() {
        text(&mut rt, &ch.to_string());
    }
    wait(&mut rt, "search left only Cursor", |rt| {
        rect_of(rt, &cursor).is_some()
            && rect_of(rt, &mcp).is_none()
            && rect_of(rt, &chatgpt).is_none()
    });
    assert!(rect_of(&rt, &format!("{cursor}-disclose")).is_none());
}

#[test]
fn hidden_logins_open_the_existing_named_account_form_with_the_keyboard() {
    let mut rt = scene("sign-ins-hidden-logins", (1440., 900.));
    let button = format!(
        "{}-another-account",
        row_key(1, Section::AiModels, "oauth:anthropic")
    );
    wait(&mut rt, "the hidden login and its action are shown", |rt| {
        rect_of(rt, &button).is_some()
    });
    assert!(words(&rt, FULL));
    assert!(!words(&rt, SHORT), "the open row says it once");
    tab_to(&mut rt, &button);
    key(&mut rt, Key::Enter);
    wait(
        &mut rt,
        "Add has the name for a second Claude account",
        |rt| rect_of(rt, add::NAME_FIELD).is_some(),
    );
    assert!(
        rt.state.panes.sign_ins.vault.panel().is_none(),
        "opening Add sends no sign-in"
    );
}

const SHORT: &str = "Mac Studio has another login with this name";
const FULL: &str = "Mac Studio has another login called Claude. This computer uses its own. To use both, add the other one here under another name.";

#[test]
fn opening_a_row_with_a_hidden_login_moves_nothing_in_its_head() {
    let row = row_key(1, Section::AiModels, "oauth:anthropic");
    // The full sentence still fits on one line at 1100 with some fonts.
    // Include a narrower window that forces a wrap on macOS, Linux and Windows.
    for size in [(1440., 900.), (1100., 700.), (980., 700.), (760., 700.)] {
        let mut rt = scene("sign-ins-hidden-logins-closed", size);
        wait(&mut rt, "the closed row says it in short", |rt| {
            words(rt, SHORT) && !words(rt, FULL)
        });
        let place = |e: ElementInfo| [e.rect[0], e.rect[1]];
        let head = |rt: &Runtime<App>| {
            [
                place(keyed(rt, &format!("{row}-name"))),
                place(drawn(rt, |e| {
                    e.key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("sign-ins-logo-"))
                })),
            ]
        };
        let closed = head(&rt);
        let short = drawn(&rt, |e| e.text.as_deref() == Some(SHORT)).rect;
        key(&mut rt, Key::Enter);
        wait(&mut rt, "the open row says it in full", |rt| {
            words(rt, FULL) && !words(rt, SHORT)
        });
        assert_eq!(head(&rt), closed, "{size:?}: the name and the logo stay");
        let explanation = drawn(&rt, |e| e.text.as_deref() == Some(FULL));
        assert!(!explanation.text_cut, "{size:?}: the sentence is cut");
        let full = explanation.rect;
        assert_eq!(
            full[..2],
            short[..2],
            "{size:?}: one takes the other's place"
        );
        let style = explanation.text_style.expect("the sentence’s typeface");
        let measured = rune::TextStyle::new(style.size, style.weight).lh(style.line_height);
        let wraps = rune::text::measure_lines(FULL, measured, Some(full[2])).len() > 1;
        assert_eq!(full[3] > short[3], wraps, "{size:?}: it wraps");
        if size.0 == 760. || size.0 == 1440. {
            assert_eq!(wraps, size.0 == 760., "{size:?}: both layouts are covered");
        }
        let button = keyed(&rt, &format!("{row}-another-account")).rect;
        assert_eq!(button[0], full[0], "{size:?}: under the sentence's start");
        let gap = button[1] - (full[1] + full[3]);
        assert!((8. ..10.).contains(&gap), "{size:?}: {gap} under it");
    }
}

#[test]
fn the_arrow_keys_reach_each_lost_login_and_its_letters_press_its_buttons_once() {
    let mut rt = scene("sign-ins-lost-logins", (1440., 900.));
    as_a_persons(&mut rt);
    let [chatgpt, cursor, mcp] = lost_keys(&rt);
    let claude = row_key(1, Section::AiModels, "oauth:anthropic");
    // The one marked row is `row`, and the foot names `keys`.
    let reaches = |rt: &mut Runtime<App>, row: &str, keys: &str| {
        wait(rt, &format!("{row} is picked, with {keys}"), |rt| {
            matches!(washed(rt)[..], [one] if rect_of(rt, row) == Some(one))
                && foot(rt).contains(keys)
        });
    };
    assert!(foot(&rt).contains("Enter Open or close"));
    text(&mut rt, "i");
    assert!(sent().is_empty(), "no lost login is picked yet");

    key(&mut rt, Key::Down);
    reaches(&mut rt, &chatgpt, "s Sign in again, i Dismiss");
    assert!(!foot(&rt).contains("Open or close"), "nothing in it opens");
    key(&mut rt, Key::Enter);
    assert!(sent().is_empty(), "Return presses neither button");

    key(&mut rt, Key::Down);
    reaches(&mut rt, &cursor, "i Dismiss");
    assert!(!foot(&rt).contains("Sign in again"));
    text(&mut rt, "s");
    rt.repeat_key(KeyEvent {
        key: Key::Text("i".into()),
        mods: Mods::default(),
    });
    rt.frame(0.);
    assert!(sent().is_empty(), "no such button, and a held key");
    text(&mut rt, "i");
    text(&mut rt, "i");
    assert_eq!(
        sent(),
        [json!({"method":"operator.op", "params":{
            "op":"admin.lost_login_drop", "v":1, "credential_id":"oauth:cursor"
        }})],
        "a second press sends nothing more"
    );

    key(&mut rt, Key::End);
    reaches(&mut rt, &mcp, "s Sign in again, i Dismiss");
    key(&mut rt, Key::Home);
    reaches(&mut rt, &claude, "Enter Open or close");

    // Tab reaches a button without the arrow keys: the letters and the foot
    // speak of the row it stands in.
    tab_to(&mut rt, &format!("{mcp}-dismiss"));
    reaches(&mut rt, &mcp, "s Sign in again, i Dismiss");
    text(&mut rt, "s");
    assert_eq!(sent().len(), 2);
    assert_eq!(sent()[1]["params"]["id"], "oauth:mcp:tools");
    wait(&mut rt, "the open sign-in takes the letters now", |rt| {
        foot(rt).contains("Enter Open or close")
    });
}

thread_local! {
    static LIST_READS: Cell<u32> = const { Cell::new(0) };
}

#[test]
fn opening_the_list_refreshes_it_even_with_an_open_watch() {
    LIST_READS.set(0);
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| {
        s.show_view_keyed(TITLE);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.sign_ins.vault = scenes::inventory(Vec::new(), false);
        let run = |_: &mut App, effect, _: &mut rune::Tx| {
            if matches!(effect, Effect::Read(read) if read.kind == ReadKind::List) {
                LIST_READS.set(LIST_READS.get() + 1);
            }
        };
        s.panes.sign_ins.run_effect = Some(run);
        s.panes.sign_ins.route.stand_in = Some(route::StandIn {
            link: Some(4),
            run,
            home: |_, _| {},
        });
        // The vault's connection and watch were already used by another page.
        route::open_for_test(s);
        route::opened_on_for_test(s, 4);
    });
    wait(&mut rt, "entering the list asked the vault once", |_| {
        LIST_READS.get() == 1
    });
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    assert_eq!(LIST_READS.get(), 1, "staying on the list asks nothing more");
}
