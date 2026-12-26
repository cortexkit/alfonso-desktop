//! The rail's Sessions list in a real window, driven as a person drives it:
//! the list switch and the sort menu by pointer and keyboard, rows pressed
//! and reached by the arrows. The computers are recording links standing in
//! for paired computers (`source::quick_sessions::recorders`), read through
//! the app's own poll, so what a row shows and what a selection holds come
//! from the real pass and engine.
//!
//! `header` compares the header and the rows with the Fonso rail's, `sort` covers
//! the sort menu, `selection` and `scopes` what a selection keeps or loses, `rows`
//! the rows' keys, order and builds, `pictures` draws pictures of the list, `form`
//! covers the form that starts a session, `chat` a session's chat and `delete`
//! deleting one, and `isolation` checks that a page waits unchanged and unread
//! while a quick session stands in its place. `hands` presses keys as a person
//! does, for the tests that replay the screens with no pointer.

use std::sync::Arc;

use alfonso_core::panes::quick_sessions::RowKey;
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::{click, rect_of, settle};
use crate::rail::sessions::{LIST, NOTICE, ROW, row_key, slot_key};
use crate::source::quick_sessions::WindowChoice;
use crate::source::quick_sessions::recorders::{Recorder, row};
use crate::source::quick_sessions::tests::{A, B, Rig};
use crate::state::App;

mod activity;
mod chat;
mod comparison;
mod delete;
mod entry;
mod form;
mod hands;
mod header;
mod isolation;
mod pictures;
mod preview;
mod rows;
mod scopes;
mod selection;
mod sort;

/// The list switch's Sessions choice and its Fonsos choice.
pub(super) const SESSIONS: &str = "rail-show-sessions";
pub(super) const FONSOS: &str = "rail-show-alfonsos";

/// Computer `owner`'s session `id`, its computer named `name`, with
/// `title` if given, opened in `folder` `minutes` before the model's clock
/// in `rig`.
pub(super) fn session(
    rig: &Rig,
    (owner, name): (&str, &str),
    id: &str,
    title: Option<&str>,
    folder: &str,
    minutes: i64,
) -> Value {
    let mut value = row(owner, name, id);
    if let Some(title) = title {
        value["title"] = json!(title);
    }
    value["folder"] = json!(folder);
    value["created_at_ms"] = json!(rig.rt.state.model.now - minutes * 60_000);
    value
}

/// Lets window 1's list switch offer Sessions, as only a test can in an
/// ordinary build.
pub(super) fn offer(rig: &mut Rig) {
    rig.rt
        .update(|s, _| *s.windows.first_mut().quick_sessions = WindowChoice::offered());
    settle(&mut rig.rt, 2);
}

/// Presses the list switch's choice keyed `key` in window 1.
pub(super) fn press_switch(rig: &mut Rig, key: &str) {
    click_key(&mut rig.rt, key);
}

/// A window offering Sessions, showing them by a press on the switch.
pub(super) fn showing(size: (f32, f32)) -> Rig {
    let mut rig = Rig::sized(size);
    offer(&mut rig);
    press_switch(&mut rig, SESSIONS);
    assert!(rig.rt.state.windows.first().quick_sessions.sessions);
    rig
}

/// Has the window connected to this computer's CortexKit. Without a connection
/// the page that says so takes the whole window after a moment, rail and all.
pub(super) fn linked(rig: &mut Rig) {
    rig.rt.update(|s, _| {
        *s.data.link = alfonso_core::wire::Link::Connected {
            modules: 4,
            ready: 4,
        };
    });
    settle(&mut rig.rt, 2);
}

/// A window showing the Sessions of computers A and B, with `a` and `b`
/// rows, once every one of them is listed.
pub(super) fn two(
    size: (f32, f32),
    a_rows: impl FnOnce(&Rig) -> Vec<Value>,
    b_rows: impl FnOnce(&Rig) -> Vec<Value>,
) -> (Rig, Arc<Recorder>, Arc<Recorder>) {
    two_after(size, |_| {}, a_rows, b_rows)
}

/// [`two`], with `before` run on the window before A and B are paired.
pub(super) fn two_after(
    size: (f32, f32),
    before: impl FnOnce(&mut Rig),
    a_rows: impl FnOnce(&Rig) -> Vec<Value>,
    b_rows: impl FnOnce(&Rig) -> Vec<Value>,
) -> (Rig, Arc<Recorder>, Arc<Recorder>) {
    let mut rig = showing(size);
    before(&mut rig);
    let a = rig.pair("fa", A);
    let b = rig.pair("fb", B);
    let (a_rows, b_rows) = (a_rows(&rig), b_rows(&rig));
    let count = a_rows.len() + b_rows.len();
    a.script.set_rows(a_rows);
    b.script.set_rows(b_rows);
    rig.until("every row listed", |rig| {
        rig.rail(1).is_some_and(|rail| rail.rows.len() == count)
    });
    rig.settle();
    (rig, a, b)
}

/// The rows of A and B most tests start from: A's "a1" and "same", B's
/// "b1" and "same", newest first a1, b1, A's same, B's same.
pub(super) fn usual(size: (f32, f32)) -> (Rig, Arc<Recorder>, Arc<Recorder>) {
    usual_after(size, |_| {})
}

/// [`usual`], with `before` run on the window before A and B are paired.
pub(super) fn usual_after(
    size: (f32, f32),
    before: impl FnOnce(&mut Rig),
) -> (Rig, Arc<Recorder>, Arc<Recorder>) {
    two_after(
        size,
        before,
        |rig| {
            vec![
                session(
                    rig,
                    (A, "Studio"),
                    "a1",
                    Some("Plan the release"),
                    "/w/desk",
                    1,
                ),
                session(rig, (A, "Studio"), "same", Some("Same on A"), "/w/desk", 30),
            ]
        },
        |rig| {
            vec![
                session(
                    rig,
                    (B, "Workshop"),
                    "b1",
                    Some("Check the notes"),
                    "/w/notes",
                    5,
                ),
                session(
                    rig,
                    (B, "Workshop"),
                    "same",
                    Some("Same on B"),
                    "/w/notes",
                    40,
                ),
            ]
        },
    )
}

/// The element keyed `key`, as drawn now.
pub(super) fn element(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

/// The session rows drawn in window 1, top to bottom.
pub(super) fn drawn_rows(rt: &Runtime<App>) -> Vec<ElementInfo> {
    let mut rows: Vec<ElementInfo> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|key| key.starts_with(ROW)))
        .collect();
    rows.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    rows
}

/// The keys of the session rows drawn in the rig's window, top to bottom.
pub(super) fn drawn(rig: &Rig) -> Vec<String> {
    drawn_rows(&rig.rt)
        .into_iter()
        .filter_map(|e| e.key)
        .collect()
}

/// The key of the row drawn for computer `owner`'s session `id`.
pub(super) fn key_of(owner: &str, id: &str) -> String {
    row_key(&row_key_of(owner, id))
}

pub(super) fn row_key_of(owner: &str, id: &str) -> RowKey {
    crate::source::quick_sessions::tests::row_key(owner, id)
}

/// The rows that say they are the selected one.
pub(super) fn item_selected(rt: &Runtime<App>) -> Vec<String> {
    drawn_rows(rt)
        .into_iter()
        .filter(|e| e.item_selected)
        .filter_map(|e| e.key)
        .collect()
}

/// The key of the element holding the keyboard.
pub(super) fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

/// Window 1's selection of record.
pub(super) fn selection(rig: &Rig) -> Option<RowKey> {
    rig.rt
        .state
        .windows
        .first()
        .quick_sessions
        .selection
        .clone()
}

/// What the list says in place of rows, if anything.
pub(super) fn notice(rt: &Runtime<App>) -> Option<String> {
    element(rt, NOTICE).and_then(|e| e.text)
}

/// A click on the element keyed `key`, which must be drawn.
pub(super) fn click_key(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click(rt, rect);
    settle(rt, 2);
}

/// A click on computer `owner`'s session row `id`, brought into sight
/// first, as a person scrolls to a row before pressing it.
pub(super) fn click_row(rt: &mut Runtime<App>, owner: &str, id: &str) {
    let slot = slot_key(&row_key_of(owner, id));
    rt.update(move |_, tx| tx.scroll_into_view_in(LIST, slot));
    settle(rt, 3);
    let row = element(rt, &key_of(owner, id)).unwrap_or_else(|| panic!("{id} is drawn"));
    assert!(row.visible[3] > 0., "{id} is in sight");
    click(rt, row.visible);
    settle(rt, 2);
}

/// A key with no modifier, and the frames after it.
pub(super) fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 4);
}

/// Gives the keyboard to the element keyed `key`.
pub(super) fn focus(rt: &mut Runtime<App>, key: &str) {
    let key = key.to_owned();
    rt.update(move |_, tx| tx.focus(key, true));
    settle(rt, 2);
}

/// The list itself, which must be drawn.
pub(super) fn list(rt: &Runtime<App>) -> ElementInfo {
    element(rt, LIST).expect("the Sessions list")
}
