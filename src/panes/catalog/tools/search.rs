//! The search over a tool list and its filter menu, and what the area says
//! when they leave no row. Each window keeps its own search and filters,
//! and changing either only chooses which rows are drawn: nothing here
//! changes a tool. A review or label editor open on a row they hide closes.

use alfonso_core::menus::Row;
use alfonso_core::panes::connections::tools::find::{
    self, FILTER, Filters, LABEL as LABEL_GROUP, LabelFilter, SEARCH_TOOLS, SELECTED, STATUS,
    StatusFilter,
};
use rune::{Cursor, El, Key, Mods, TextEdit, Tx, col, row, text_input};

use super::{Area, narrowed, words};
use crate::icons;
use crate::menu::{Item, Opened};
use crate::shown::Shown;
use crate::state::{App, InWindow};
use crate::ui::action::{Size, Weight};
use crate::ui::icon;
use crate::ui::scale::{
    BODY, CONTROL_LARGE, LABEL, RADIUS_CONTROL, S4, S6, S8, S10, S24, TEXT, TITLE,
};

/// The glyphs in the search field and on the Filter button.
const GLYPH: f32 = 15.;
const SMALL_GLYPH: f32 = 12.;
/// The room above and below what the area says when nothing matches.
const NOTHING_ROOM: f32 = 35.;

pub(super) fn field_key(pane: u64) -> String {
    format!("catalog-{pane}-tools-search")
}

pub(super) fn clear_key(pane: u64) -> String {
    format!("catalog-{pane}-tools-clear-search")
}

pub(super) fn filter_key(pane: u64) -> String {
    format!("catalog-{pane}-tools-filter")
}

pub(super) fn nothing_key(pane: u64) -> String {
    format!("catalog-{pane}-tools-nothing-found")
}

pub(super) fn clear_all_key(pane: u64) -> String {
    format!("catalog-{pane}-tools-clear")
}

/// The search field and the Filter button, side by side.
pub(super) fn bar(s: &InWindow, pane: u64, area: &Area) -> El {
    row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .child(field(s, pane, &area.query))
        .child(filter_button(s, pane, area.filters))
}

/// The search: it finds tools by their title or name in any case. Escape
/// empties it, and the button at its end does too; Return does nothing, so
/// a key meant for the search never presses a row's control.
fn field(s: &InWindow, pane: u64, query: &TextEdit) -> El {
    let p = &s.palette;
    let window = s.id();
    let typed = !query.text.is_empty();
    let input = text_input(query, BODY)
        .key(field_key(pane))
        .label(SEARCH_TOOLS)
        .single_line()
        .placeholder(SEARCH_TOOLS, p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .min_w(0.)
        .grow(1.)
        .no_focus_ring()
        .on_edit(move |s: &mut App| &mut s.windows.get_mut(window).panes.catalog.tools.query)
        .on_input_change(move |s: &mut App, _: &mut Tx| narrowed(s, window))
        .on_input_key(move |s: &mut App, ev, tx| {
            if ev.mods != Mods::default() {
                return false;
            }
            match ev.key {
                Key::Escape if typed => {
                    if !tx.key_repeat() {
                        clear(s, pane, true, false, tx);
                    }
                    true
                }
                Key::Enter => true,
                _ => false,
            }
        });
    row()
        .key(format!("{}-box", field_key(pane)))
        .grow(1.)
        .min_w(0.)
        .shrink()
        .h(CONTROL_LARGE)
        .center_y()
        .gap(S8)
        .px(S10)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., p.control_rule)
        .border_layout()
        .focus_visible_within_ring(2., 0., p.control_ring)
        .child(icon(&icons::SEARCH, GLYPH, p.ink_3).a11y_hidden())
        .child(input)
        .children(typed.then(|| {
            crate::ui::pressable(
                row()
                    .key(clear_key(pane))
                    .role("button")
                    .label(find::CLEAR_SEARCH)
                    .focusable(true)
                    .keyboard_focus_only()
                    .cursor(Cursor::Pointer)
                    .size(S24, S24)
                    .center()
                    .child(icon(&icons::CIRCLE_X, GLYPH, p.ink_3).a11y_hidden()),
                move |s: &mut App, tx: &mut Tx| clear(s, pane, true, false, tx),
            )
        }))
}

/// The button that opens the filter menu. While a filter is on it is
/// tinted, and a screen reader hears which filters are on.
fn filter_button(s: &InWindow, pane: u64, filters: Filters) -> El {
    let p = &s.palette;
    let key = filter_key(pane);
    let on = filters.on();
    let menu_open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&key));
    let face = row()
        .key(key)
        .role("button")
        .label(filters.spoken())
        .focusable(true)
        .keyboard_focus_only()
        .cursor(Cursor::Pointer)
        .press_on_return()
        .h(CONTROL_LARGE)
        .px(S10)
        .gap(S6)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(if on { p.picked_wash } else { p.sheet })
        .border(1., if on { p.picked_rule } else { p.control_rule })
        .border_layout()
        .child(icon(&icons::LIST_FILTER, GLYPH, p.ink).a11y_hidden())
        .child(words(FILTER, LABEL, p.ink).a11y_hidden())
        .child(icon(&icons::CHEVRON_DOWN, SMALL_GLYPH, p.ink_3).a11y_hidden())
        .on_press(move |s: &mut App, tx: &mut Tx| open_menu(s, pane, tx));
    crate::menu::trigger(face, menu_open)
}

/// A choice the filter menu offers.
#[derive(Clone, Copy)]
enum Choice {
    Status(StatusFilter),
    Label(LabelFilter),
}

/// Opens the filter menu under the Filter button.
fn open_menu(s: &mut App, pane: u64, tx: &mut Tx) {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return;
    };
    let filters = s.windows.get(window).panes.catalog.tools.filters;
    let page = s.view_of(tx.window_key()).id.clone();
    if let Some(menu) = menu(pane, filters) {
        menu.bound_to(page, Some(pane)).show(s, tx);
    }
}

/// The filter menu of pane `pane` with `filters` on: the states, then the
/// labels, each under its heading, with the chosen one of each marked by a
/// check and the word Selected, which a screen reader hears too. Picking a
/// row sets that filter and leaves the other as it was.
fn menu(pane: u64, filters: Filters) -> Option<Opened> {
    let mut rows = vec![Row::Text(STATUS.into())];
    let mut checked = Vec::new();
    let mut at = 0;
    let mut offer = |choice: Choice, chosen: bool, rows: &mut Vec<Row<Choice>>| {
        if chosen {
            checked.push(at);
            rows.push(Row::CommandWithEnd(choice, SELECTED.into()));
        } else {
            rows.push(Row::Command(choice));
        }
        at += 1;
    };
    for status in StatusFilter::CHOICES {
        offer(Choice::Status(status), status == filters.status, &mut rows);
    }
    rows.extend([Row::Separator, Row::Text(LABEL_GROUP.into())]);
    for label in LabelFilter::CHOICES {
        offer(Choice::Label(label), label == filters.label, &mut rows);
    }
    let menu = Opened::from_rows(filter_key(pane), FILTER, rows, |choice| {
        let words = match choice {
            Choice::Status(status) => status.words(),
            Choice::Label(label) => label.words(),
        };
        Item::action(words, move |s, tx| pick(s, choice, tx))
    })?;
    Some(menu.icons(checked.into_iter().map(|at| (at, &icons::CHECK)).collect()))
}

/// Sets the filter `choice` names in the window `tx` handles.
fn pick(s: &mut App, choice: Choice, tx: &mut Tx) {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return;
    };
    let mut filters = s.windows.get(window).panes.catalog.tools.filters;
    match choice {
        Choice::Status(status) => filters.status = status,
        Choice::Label(label) => filters.label = label,
    }
    set(s, window, None, Some(filters));
}

/// Sets the window's search to `query` and its filters to `filters`, where
/// given, and closes a draft on a row they hide.
fn set(
    s: &mut App,
    window: crate::state::WindowId,
    query: Option<TextEdit>,
    filters: Option<Filters>,
) {
    let area = &s.windows.get(window).panes.catalog.tools;
    let query = query.filter(|query| query.text != area.query.text);
    let filters = filters.filter(|filters| *filters != area.filters);
    if query.is_none() && filters.is_none() {
        return;
    }
    Shown::apply(&mut s.windows.get_mut(window).panes.catalog, |own| {
        if let Some(query) = query {
            own.tools.query = query;
        }
        if let Some(filters) = filters {
            own.tools.filters = filters;
        }
        true
    });
    narrowed(s, window);
}

/// Empties the search, the filters or both in the window `tx` handles, and
/// gives the keyboard to the search.
fn clear(s: &mut App, pane: u64, search: bool, filters: bool, tx: &mut Tx) {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return;
    };
    set(
        s,
        window,
        search.then(TextEdit::default),
        filters.then(Filters::default),
    );
    crate::ui::focus(tx, field_key(pane));
}

/// What the area says where the search and filters leave no row, with the
/// button that clears what narrowed it.
pub(super) fn nothing_found(s: &InWindow, pane: u64, searching: bool, filtering: bool) -> El {
    let p = &s.palette;
    let (help, clear_words) = find::no_matches(searching, filtering);
    col()
        .key(nothing_key(pane))
        .w_full()
        .min_w(0.)
        .child(super::rows::rule(p))
        .child(
            col()
                .w_full()
                .min_w(0.)
                .items_center()
                .gap(S4)
                .py(NOTHING_ROOM)
                .child(
                    words(find::NO_MATCHES, TITLE, p.ink)
                        .role("status")
                        .label(find::NO_MATCHES),
                )
                .child(words(help, TEXT, p.ink_3).min_w(0.).wrap())
                .child(
                    row().pt(S8).child(
                        super::super::command(p, clear_words, Weight::Plain, Size::Compact, true)
                            .key(clear_all_key(pane))
                            .on_press(move |s: &mut App, tx: &mut Tx| {
                                clear(s, pane, searching, filtering, tx);
                            }),
                    ),
                ),
        )
}
