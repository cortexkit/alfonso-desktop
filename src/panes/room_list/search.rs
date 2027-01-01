//! The search and result cursor belong to the list pane, not to the open room.

use std::time::Duration;

use alfonso_core::pane_keys::{self, Hints};
use rune::{El, Key, Mods, TextEdit, Tx, row, text_input};

use super::{App, GUTTER, InWindow, card_key, pick, rules, step_key, viewport_key};
use crate::holder::pane_key;
use crate::icons;
use crate::ui::scale::{BODY, CONTROL_LARGE, RADIUS_CONTROL, S8, S10};
use crate::ui::{focus, icon};

const QUIET: Duration = Duration::from_millis(300);

#[derive(Default)]
pub(super) struct Search {
    pub(super) edit: TextEdit,
    pub(super) focused: bool,
    pub(super) cursor: Option<String>,
    announce_at: Option<f64>,
}

fn field_key(pane: u64) -> String {
    format!("room-search-{pane}")
}

pub(super) fn overflows(area: &str, content: &str) -> bool {
    // Measure against the whole body below the heading and any notice, never
    // the scroll viewport that the field itself would make shorter. Rune
    // resolves both measurements before presenting the frame.
    let area = rune::memo::layout_size(area);
    let content = rune::memo::layout_size(content);
    matches!((area, content), (Some([_, room]), Some([_, needed])) if needed > room)
}

pub(crate) fn hints(s: &InWindow, pane: u64) -> Hints {
    let search = s.window().panes.room_list.searches.get(&pane);
    if rune::memo::layout_with(&field_key(pane), |_| true).is_none() {
        pane_keys::ROOM_LIST
    } else if search.is_some_and(|search| search.focused) {
        pane_keys::ROOM_SEARCH_FIELD
    } else if search.is_some_and(|search| rules::searching(&search.edit.text)) {
        pane_keys::ROOM_SEARCH_RESULTS
    } else {
        pane_keys::ROOM_LIST_WITH_SEARCH
    }
}

pub(super) fn field(s: &InWindow, pane: u64, search: Option<&Search>) -> El {
    let p = &s.palette;
    let window = s.id();
    let blank = TextEdit::default();
    let edit = search.map_or(&blank, |search| &search.edit);
    let input = text_input(edit, BODY)
        .key(field_key(pane))
        .label(rules::SEARCH_ROOMS)
        .single_line()
        .placeholder(rules::SEARCH_ROOMS, p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .min_w(0.)
        .grow(1.)
        .no_focus_ring()
        .on_edit(move |s: &mut App| {
            &mut s
                .windows
                .get_mut(window)
                .panes
                .room_list
                .searches
                .entry(pane)
                .or_default()
                .edit
        })
        .on_input_change(move |s: &mut App, tx| edited(s, pane, tx))
        .on_focus_change(move |s: &mut App, focused, _| {
            if let Some(window) = s.windows.live_mut(window) {
                let own = &mut window.panes.room_list;
                if own.searches.get(&pane).is_some_and(|search| search.focused) != focused {
                    own.searches.entry(pane).or_default().focused = focused;
                }
            }
        })
        .on_input_key(move |s: &mut App, ev, tx| {
            ev.mods == Mods::default() && input_key(s, pane, &ev.key, tx)
        });
    row().w_full().min_w(0.).px(GUTTER).py(S8).child(
        row()
            .w_full()
            .min_w(0.)
            .h(CONTROL_LARGE)
            .center_y()
            .gap(S8)
            .px(S10)
            .radius(RADIUS_CONTROL)
            .fill(p.sheet)
            .border(1., p.control_rule)
            .border_layout()
            .focus_visible_within_ring(2., 0., p.control_ring)
            .child(icon(&icons::SEARCH, 15., p.ink_3).a11y_hidden())
            .child(input),
    )
}

fn edited(s: &mut App, pane: u64, tx: &mut Tx) {
    let search = s
        .windows
        .get_mut(tx.window_key())
        .panes
        .room_list
        .searches
        .entry(pane)
        .or_default();
    search.cursor = None;
    let at = tx.clock() + QUIET.as_secs_f64();
    search.announce_at = Some(at);
    tx.wake_after(QUIET);
    tx.scroll_to_instant(viewport_key(pane), 0., 0.);
}

/// Only speak the result count once the person has stopped typing.
pub(crate) fn poll_search(s: &mut App, tx: &mut Tx) {
    let window = s.windows.get(tx.window_key());
    let Some(pane) = *window.focused_pane else {
        return;
    };
    let own = &window.panes.room_list;
    let Some(search) = own.searches.get(&pane) else {
        return;
    };
    let Some(at) = search.announce_at else { return };
    if at > tx.clock() {
        tx.wake_at(at);
        return;
    }
    let count = rules::ordered_matches(&s.data.rooms, own.show_ended, &search.edit.text).len();
    s.windows
        .get_mut(tx.window_key())
        .panes
        .room_list
        .searches
        .get_mut(&pane)
        .unwrap()
        .announce_at = None;
    let words = if count == 1 {
        "1 matching room".into()
    } else {
        format!("{count} matching rooms")
    };
    crate::source::screen_reader::announce(s, tx, &words);
}

fn input_key(s: &mut App, pane: u64, key: &Key, tx: &mut Tx) -> bool {
    let own = &s.windows.get(tx.window_key()).panes.room_list;
    let query = own
        .searches
        .get(&pane)
        .map_or("", |search| search.edit.text.as_str());
    match key {
        Key::Down | Key::Enter => {
            if let Some(room) = rules::step_match(&s.data.rooms, own.show_ended, query, None, 1) {
                let id = room.id.clone();
                if *key == Key::Enter {
                    pick(s, tx.window_key(), id.clone());
                }
                reach(s, pane, id, tx);
                focus(tx, pane_key(pane));
            }
        }
        Key::Escape => {
            if !tx.key_repeat() {
                if query.is_empty() {
                    focus(tx, pane_key(pane));
                } else {
                    s.windows
                        .get_mut(tx.window_key())
                        .panes
                        .room_list
                        .searches
                        .entry(pane)
                        .or_default()
                        .edit
                        .replace_text("");
                    edited(s, pane, tx);
                }
            }
        }
        _ => return false,
    }
    true
}

fn reach(s: &mut App, pane: u64, id: String, tx: &mut Tx) {
    tx.scroll_into_view_in(viewport_key(pane), card_key(pane, &id));
    s.windows
        .get_mut(tx.window_key())
        .panes
        .room_list
        .searches
        .entry(pane)
        .or_default()
        .cursor = Some(id);
}

pub(super) fn clicked(s: &mut App, pane: u64, id: &str, tx: &Tx) {
    let own = &s.windows.get(tx.window_key()).panes.room_list;
    if own
        .searches
        .get(&pane)
        .is_some_and(|search| !search.edit.text.is_empty() || search.cursor.is_some())
    {
        s.windows
            .get_mut(tx.window_key())
            .panes
            .room_list
            .searches
            .entry(pane)
            .or_default()
            .cursor = Some(id.to_owned());
    }
}

/// Result navigation is separate from the open room; Return is the pick.
pub(super) fn list_key(s: &mut App, pane: u64, key: &Key, tx: &mut Tx) -> Option<bool> {
    let own = &s.windows.get(tx.window_key()).panes.room_list;
    let search = own.searches.get(&pane);
    if search.is_some_and(|search| search.focused) {
        return Some(false);
    }
    if matches!(key, Key::Text(letter) if rules::list_key(letter) == Some(rules::ListKey::Search)) {
        focus(tx, field_key(pane));
        return Some(true);
    }
    let query = search.map_or("", |search| search.edit.text.as_str());
    let cursor = search.and_then(|search| search.cursor.as_deref());
    let matching = rules::searching(query);
    let step = |at, by| rules::step_match(&s.data.rooms, own.show_ended, query, at, by);
    if let Some(by) = step_key(key) {
        let current = if matching || cursor.is_some() {
            cursor
        } else {
            rules::picked(&s.data.rooms, own.held()).map(|room| room.id.as_str())
        };
        if *key == Key::Up
            && current.is_some_and(|id| step(None, 1).is_some_and(|first| first.id == id))
            && (matching || super::creations(s).next().is_none())
        {
            focus(tx, field_key(pane));
            return Some(true);
        }
        if matching || cursor.is_some() {
            if let Some(next) = step(current, by) {
                reach(s, pane, next.id.clone(), tx);
            }
            return Some(true);
        }
    }
    if *key == Key::Enter && (matching || cursor.is_some()) {
        let id = cursor
            .and_then(|id| step(Some(id), 0).filter(|room| room.id == id))
            .or_else(|| step(None, 1))
            .map(|room| room.id.clone());
        if let Some(id) = id {
            pick(s, tx.window_key(), id);
        }
        return Some(true);
    }
    if matching && matches!(key, Key::Text(letter) if letter == "e") {
        return Some(true);
    }
    None
}
