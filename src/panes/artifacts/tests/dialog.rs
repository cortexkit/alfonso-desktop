//! Return or a double click on an artifacts list's row opens the row in the
//! reading dialog, whose arrows step through the list, in an Alfonso's
//! Artifacts pane and in the Artifacts place alike.

use std::sync::Arc;

use alfonso_core::artifacts_list;
use alfonso_core::wire::artifacts::{Content, Described};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::super::card_key;
use super::{PLACE_LIST, live_window, place_window};
use crate::dialog::{Dialog, SURFACE};
use crate::screen_tests::{click, go_in_history, press_return, rect_of, settle};
use crate::state::{App, FIRST};

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn keyboard_at(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.key)
}

/// The row of its list the reader on top shows, when one opened from a
/// list is on top.
fn reading(rt: &Runtime<App>) -> Option<String> {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Document(view)) => view.listed.as_ref().map(|listed| listed.row.clone()),
        _ => None,
    }
}

/// The row picked in the list `key`.
fn picked(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.state
        .windows
        .first()
        .panes
        .artifacts
        .held(key)
        .map(str::to_owned)
}

/// The rows of the list `key` the reader can show, in the list's order.
fn readable(rt: &Runtime<App>, key: &str) -> Vec<String> {
    let listing = &rt.state.data.artifacts.by_agent[key];
    artifacts_list::rows(key, &listing.rows, &rt.state.data.seen_reviews)
        .into_iter()
        .filter(|row| artifacts_list::reading(row).is_some())
        .map(|row| row.id.clone())
        .collect()
}

/// The first row of the list `key`, which is a review of a code change.
fn code_change(rt: &Runtime<App>, key: &str) -> String {
    let listing = &rt.state.data.artifacts.by_agent[key];
    artifacts_list::rows(key, &listing.rows, &rt.state.data.seen_reviews)
        .into_iter()
        .find(|row| artifacts_list::reading(row).is_none())
        .map(|row| row.id.clone())
        .expect("the list holds a review of a code change")
}

fn double_click(rt: &mut Runtime<App>, rect: [f32; 4]) -> [bool; 2] {
    let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
    rt.pointer_move(x, y);
    [(); 2].map(|_| {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.);
        reading(rt).is_some()
    })
}

#[test]
fn return_opens_the_picked_artifact_and_the_arrows_step_the_list_and_its_pick() {
    let (mut rt, agent) = live_window();
    let page = rt.state.view_of(FIRST).title().to_owned();
    let rows = readable(&rt, &agent);
    assert!(rows.len() > 2, "the list has rows to step through");
    rt.update(|s, _| s.windows.first_mut().panes.artifacts.pick(&agent, &rows[1]));
    rt.frame(0.);
    press_return(&mut rt, false);
    assert_eq!(
        reading(&rt).as_deref(),
        Some(rows[1].as_str()),
        "Return opens the picked row"
    );
    assert_eq!(
        rt.state.view_of(FIRST).title(),
        page,
        "Return no longer goes to the Artifacts place"
    );
    assert_eq!(keyboard_at(&rt).as_deref(), Some(SURFACE));
    let label = format!("2 of {}", rows.len());
    assert!(
        crate::screen_tests::top_of(&rt, &label).is_some(),
        "the head says where the row stands: {label}"
    );
    // → shows the next row and picks it in the list.
    press(&mut rt, Key::Right);
    assert_eq!(reading(&rt).as_deref(), Some(rows[2].as_str()));
    assert_eq!(picked(&rt, &agent).as_deref(), Some(rows[2].as_str()));
    // ← goes back, and stops at the first row the reader can show.
    for _ in 0..3 {
        press(&mut rt, Key::Left);
    }
    assert_eq!(reading(&rt).as_deref(), Some(rows[0].as_str()));
    // The arrow buttons in the head do the same.
    let next = rect_of(&rt, "next-file").expect("the next arrow is drawn");
    click(&mut rt, next);
    assert_eq!(reading(&rt).as_deref(), Some(rows[1].as_str()));
    // Esc closes the reader and leaves the last row shown picked, with
    // the list's pane holding the keyboard.
    press(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(picked(&rt, &agent).as_deref(), Some(rows[1].as_str()));
    assert_eq!(
        keyboard_at(&rt),
        Some(crate::holder::pane_key(2)),
        "the list's pane takes the keyboard back"
    );
}

#[test]
fn the_arrows_stop_at_the_lists_last_row_without_wrapping() {
    let (mut rt, agent) = live_window();
    let rows = readable(&rt, &agent);
    let last = rows.last().unwrap().clone();
    rt.update(|s, _| s.windows.first_mut().panes.artifacts.pick(&agent, &last));
    rt.frame(0.);
    press_return(&mut rt, false);
    assert_eq!(reading(&rt).as_deref(), Some(last.as_str()));
    press(&mut rt, Key::Right);
    assert_eq!(
        reading(&rt).as_deref(),
        Some(last.as_str()),
        "→ at the last row wrapped"
    );
    let label = format!("{0} of {0}", rows.len());
    assert!(crate::screen_tests::top_of(&rt, &label).is_some());
}

#[test]
fn a_double_click_on_a_card_picks_it_then_opens_it_once() {
    let (mut rt, agent) = live_window();
    let rows = readable(&rt, &agent);
    let card = rect_of(&rt, &card_key(2, &rows[1])).expect("the card is drawn");
    assert_eq!(
        double_click(&mut rt, card),
        [false, true],
        "the first click only picks and the second opens"
    );
    assert_eq!(reading(&rt).as_deref(), Some(rows[1].as_str()));
    assert!(
        rt.state.windows.first().covered_dialogs.is_empty(),
        "the double click opened the reader twice"
    );
    press(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    // A single click on another card only picks it.
    let other = rect_of(&rt, &card_key(2, &rows[2])).expect("the card is drawn");
    click(&mut rt, other);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(picked(&rt, &agent).as_deref(), Some(rows[2].as_str()));
}

#[test]
fn opening_the_reader_is_a_history_step_and_back_shows_the_last_row_again() {
    let (mut rt, agent) = live_window();
    let rows = readable(&rt, &agent);
    rt.update(|s, _| s.windows.first_mut().panes.artifacts.pick(&agent, &rows[0]));
    rt.frame(0.);
    press_return(&mut rt, false);
    press(&mut rt, Key::Right);
    press(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    go_in_history(&mut rt, false);
    assert_eq!(
        reading(&rt).as_deref(),
        Some(rows[1].as_str()),
        "Back reopens the reader on the row it showed last"
    );
    go_in_history(&mut rt, false);
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "stepping inside the reader was a step of its own"
    );
    go_in_history(&mut rt, true);
    assert_eq!(reading(&rt).as_deref(), Some(rows[1].as_str()));
    // The reopened reader steps through its list too.
    press(&mut rt, Key::Left);
    assert_eq!(reading(&rt).as_deref(), Some(rows[0].as_str()));
}

#[test]
fn the_place_opens_the_reader_by_return_and_double_click_and_keeps_its_reader_pane() {
    let (mut rt, key) = place_window((1400., 1200.));
    let rows = readable(&rt, &key);
    let has_reader = |rt: &Runtime<App>| {
        rt.state
            .view_of(FIRST)
            .root
            .panes()
            .iter()
            .any(|(_, component)| *component == crate::views::Component::Reader)
    };
    assert!(has_reader(&rt));
    rt.update(|s, tx| {
        s.windows.first_mut().panes.artifacts.pick(&key, &rows[0]);
        tx.focus(crate::holder::pane_key(PLACE_LIST), false);
    });
    rt.frame(0.);
    press_return(&mut rt, false);
    assert_eq!(reading(&rt).as_deref(), Some(rows[0].as_str()));
    press(&mut rt, Key::Right);
    assert_eq!(picked(&rt, &key).as_deref(), Some(rows[1].as_str()));
    press(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert_eq!(rt.state.view_of(FIRST).title(), "Artifacts");
    assert!(has_reader(&rt), "the reader beside the list stays");
    let card = rect_of(&rt, &card_key(PLACE_LIST, &rows[2])).expect("the card is drawn");
    assert_eq!(double_click(&mut rt, card), [false, true]);
    assert_eq!(reading(&rt).as_deref(), Some(rows[2].as_str()));
    press(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    // A review of a code change has nothing the dialog reads; the reader
    // beside the list shows it already, so Return leaves it there.
    let review = code_change(&rt, &key);
    rt.update(|s, tx| {
        s.windows.first_mut().panes.artifacts.pick(&key, &review);
        tx.focus(crate::holder::pane_key(PLACE_LIST), false);
    });
    rt.frame(0.);
    press_return(&mut rt, false);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(rt.state.view_of(FIRST).title(), "Artifacts");
}

/// The words the status bar shows for the keys, left to right.
fn status_words(rt: &Runtime<App>) -> Vec<String> {
    let elements = rt.elements();
    let Some(keys) = elements
        .iter()
        .find(|el| el.key.as_deref() == Some("status-keys") && !el.exiting)
    else {
        return Vec::new();
    };
    let mut text: Vec<_> = elements
        .iter()
        .filter(|el| {
            el.path
                .strip_prefix(&keys.path)
                .is_some_and(|tail| tail.starts_with('/'))
                && !el.exiting
                && el.text.is_some()
        })
        .collect();
    text.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
    text.into_iter()
        .map(|el| el.text.clone().unwrap())
        .collect()
}

#[test]
fn the_status_bar_names_return_open_in_an_alfonsos_list_and_the_places() {
    let names = |rt: &Runtime<App>| {
        status_words(rt)
            .windows(2)
            .any(|pair| pair == [alfonso_core::input::RETURN, "Open"])
    };
    let mut rt = crate::screen_tests::window_of((1400., 900.));
    rt.update(|s, tx| {
        crate::live_artifacts_scene(s);
        tx.focus(crate::holder::pane_key(2), false);
    });
    settle(&mut rt, 2);
    assert!(names(&rt), "a Fonso's list: {:?}", status_words(&rt));
    let (mut rt, _) = place_window((1400., 900.));
    rt.update(|_, tx| tx.focus(crate::holder::pane_key(PLACE_LIST), false));
    settle(&mut rt, 2);
    assert!(names(&rt), "the place's list: {:?}", status_words(&rt));
}

#[test]
fn an_html_artifact_shows_as_a_page_with_its_page_and_source_switch() {
    let (mut rt, agent) = live_window();
    let listing = &rt.state.data.artifacts.by_agent[&agent];
    let (row, artifact) = listing
        .rows
        .iter()
        .find(|row| row.title == "index.html")
        .map(|row| {
            let record = row.artifact.as_ref().expect("a stored page");
            (row.id.clone(), record.artifact_id.clone())
        })
        .expect("the list holds a page");
    rt.update(|s, _| {
        let described = Described {
            made_by: None,
            kind: "file".into(),
            title: "index.html".into(),
            mime: "text/html".into(),
            url: None,
            byte_count: Some(46),
            source_path: None,
        };
        let content = Content::Bytes {
            mime: "text/html".into(),
            bytes: Arc::new(b"<!doctype html><title>Plan</title><p>Rows</p>".to_vec()),
            sealed: true,
            at: std::time::Instant::now(),
        };
        crate::panes::document::sample_artifact(s, &artifact, described, content);
        s.windows.first_mut().panes.artifacts.pick(&agent, &row);
    });
    rt.frame(0.);
    press_return(&mut rt, false);
    settle(&mut rt, 2);
    assert_eq!(reading(&rt).as_deref(), Some(row.as_str()));
    let page = format!("document-face-{}", alfonso_core::panes::document::PAGE);
    assert!(
        rect_of(&rt, &page).is_some(),
        "the reader offers the page and its source"
    );
}
