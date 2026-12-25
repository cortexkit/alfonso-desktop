//! An Alfonso's row in the rail opens its details on a double click, whose
//! first click picks the Alfonso as one click does, and on Return, the
//! double click's key, while Space only picks. The rail does so open and
//! collapsed.

use rune::{ElementInfo, Key, KeyEvent, Runtime};

use super::*;
use crate::screen_tests::{click, rect_of, settle};
use crate::state::FIRST;

/// The Alfonsos on the rail, other than the one picked, whose details can
/// open, in the rail's order.
fn others(rt: &Runtime<App>) -> Vec<String> {
    let picked = rt.state.current_agent(FIRST).map(str::to_owned);
    crate::rail::order(&rt.state.model, None)
        .into_iter()
        .filter(|agent| Some(&agent.id) != picked.as_ref())
        .filter(|agent| can_open(&rt.state, &agent.id))
        .filter(|agent| rect_of(rt, &row(&agent.id)).is_some())
        .map(|agent| agent.id.clone())
        .collect()
}

fn row(id: &str) -> String {
    format!("rail-{id}")
}

/// Whose details the window shows.
fn details(rt: &Runtime<App>) -> Option<String> {
    opened(&rt.state, FIRST).map(|opened| opened.agent().to_owned())
}

fn picked(rt: &Runtime<App>) -> Option<String> {
    rt.state.current_agent(FIRST).map(str::to_owned)
}

/// Two clicks on the row of `id` within a double click's time and place,
/// with whose details the window shows after each.
fn double_click(rt: &mut Runtime<App>, id: &str) -> [Option<String>; 2] {
    let [x, y, w, h] = rect_of(rt, &row(id)).expect("the Fonso is on the rail");
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    [(); 2].map(|_| {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.);
        details(rt)
    })
}

fn close(rt: &mut Runtime<App>) {
    key(rt, Key::Escape);
    assert_eq!(details(rt), None);
}

/// The hints the status bar shows, as their words.
fn status_words(rt: &Runtime<App>) -> Vec<String> {
    let elements = rt.elements();
    let keys = elements
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("status-keys"))
        .expect("the status bar's keys");
    let inside = |e: &&ElementInfo| {
        e.path
            .strip_prefix(&keys.path)
            .is_some_and(|tail| tail.starts_with('/'))
    };
    elements
        .iter()
        .filter(|e| !e.exiting && inside(e))
        .filter_map(|e| e.text.clone())
        .collect()
}

fn focus(rt: &mut Runtime<App>, key: String) {
    rt.update(|_, tx| tx.focus(key, true));
    settle(rt, 2);
}

#[test]
fn rail_double_click_picks_then_opens_the_details_once() {
    let (mut rt, _, _) = window();
    let others = others(&rt);
    assert!(others.len() >= 3, "the sample rail has Fonsos to pick");

    // One click picks the Alfonso and opens nothing.
    let one = rect_of(&rt, &row(&others[0])).unwrap();
    click(&mut rt, one);
    settle(&mut rt, 2);
    assert_eq!(picked(&rt).as_ref(), Some(&others[0]));
    assert_eq!(details(&rt), None, "one click opened the details");

    // A double click on another: its first click picks that Alfonso, and
    // its second opens that Alfonso's details, once.
    let twice = others[1].clone();
    assert_eq!(
        double_click(&mut rt, &twice),
        [None, Some(twice.clone())],
        "the first click only picks and the second opens"
    );
    assert_eq!(picked(&rt), Some(twice.clone()));
    assert!(
        rt.state.windows.first().covered_dialogs.is_empty(),
        "the double click opened the details twice"
    );
    settle(&mut rt, 3);
    assert_eq!(details(&rt), Some(twice.clone()));
    close(&mut rt);

    // The collapsed rail's rows do the same.
    let toggle = rect_of(&rt, "toggle-rail").unwrap();
    click(&mut rt, toggle);
    settle(&mut rt, 3);
    assert!(!*rt.state.windows.first().rail_open);
    let collapsed = others[2].clone();
    assert_eq!(
        double_click(&mut rt, &collapsed),
        [None, Some(collapsed.clone())]
    );
    assert_eq!(picked(&rt), Some(collapsed));
}

#[test]
fn rail_return_picks_and_opens_the_details_and_space_only_picks() {
    let (mut rt, _, _) = window();
    let others = others(&rt);
    assert!(others.len() >= 2, "the sample rail has Fonsos to pick");

    // Space on a row picks its Alfonso, as a click does.
    focus(&mut rt, row(&others[0]));
    key(&mut rt, Key::Text(" ".into()));
    assert_eq!(picked(&rt).as_ref(), Some(&others[0]));
    assert_eq!(details(&rt), None, "Space opened the details");

    // While the row has the keyboard, the status bar names Return.
    let other = others[1].clone();
    focus(&mut rt, row(&other));
    let mac = cfg!(target_os = "macos");
    let words = status_words(&rt);
    assert!(
        words
            .iter()
            .any(|w| w == if mac { "Return" } else { "Enter" })
            && words.iter().any(|w| w == "Details"),
        "the status bar doesn't name Return on a rail row: {words:?}"
    );

    // Return picks the Alfonso and opens its details.
    rt.key(KeyEvent::from(Key::Enter));
    rt.frame(0.);
    assert_eq!(details(&rt).as_ref(), Some(&other), "Return opened nothing");
    let opening = opened(&rt.state, FIRST).map(|opened| opened.opening.clone());
    // Held, Return repeats; the details stay as they opened, on their
    // first page, neither opened again nor pressed on.
    rt.repeat_key(KeyEvent::from(Key::Enter));
    rt.repeat_key(KeyEvent::from(Key::Enter));
    settle(&mut rt, 3);
    assert_eq!(picked(&rt), Some(other.clone()));
    assert_eq!(details(&rt), Some(other));
    let still = opened(&rt.state, FIRST).unwrap();
    assert_eq!(
        Some(&still.opening),
        opening.as_ref(),
        "a held Return opened the details again"
    );
    assert!(matches!(still.page, Page::Rows), "a held Return pressed on");
    assert!(
        rt.state.windows.first().covered_dialogs.is_empty(),
        "a held Return opened a second dialog"
    );
    close(&mut rt);

    // On More, below the places, the rail's keys leave Return out. Moving
    // the line up folds places into More, so it shows.
    let more = crate::rail::split::MORE;
    rt.update(|s, _| s.windows.first_mut().rail_split.rows = Some(2));
    for _ in 0..60 {
        if rect_of(&rt, more).is_some() {
            break;
        }
        settle(&mut rt, 1);
    }
    focus(&mut rt, more.to_string());
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some(more)),
        "More didn't take the keyboard"
    );
    let words = status_words(&rt);
    assert!(
        words.iter().any(|w| w == "More places") && !words.iter().any(|w| w == "Details"),
        "More has the Fonsos' keys: {words:?}"
    );
}
