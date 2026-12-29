//! A Tools, Skills or Flows tab of the persona editor: the list's heading and
//! its Add button, a row for each entry the draft lists, and the notes under
//! the list.
//!
//! Each row names the entry and what it does, then its requirement and, for a
//! tool group or a skill, its delivery, each a picker that opens a menu, and a
//! button that removes it. A list the app doesn't know (a copy's, or an edit's
//! before its read) shows a dash. A mandatory entry's delivery is fixed: its
//! box is drawn like the others but takes no press.

use std::rc::Rc;

use alfonso_core::panes::persona_authoring::OpeningToken;
use alfonso_core::panes::persona_editor::Tab;
use alfonso_core::panes::persona_editor::lists::{
    DELIVERY, Kind, NEEDS, REMOVE, REQUIREMENT, Row, delivery_words, need_spoken, need_words,
};
use alfonso_core::wire::persona_authoring::{Delivery, Need};
use rune::{Color, El, Key, Mods, TextStyle, Tx, col, el, row, text};

use super::{add_key, key, open_add};
use crate::dialog::BODY_TAB;
use crate::dialog::persona_editor::{Opened as Editor, held_mut};
use crate::icons;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{BODY, RADIUS_CONTROL, S4, S8, S10, S16};
use crate::ui::{REGULAR, SEMIBOLD, icon};

const HEADING_SIZE: f32 = 14.;
const HEADING_LINE: f32 = 20.;
const HEADING: TextStyle = TextStyle::new(HEADING_SIZE, SEMIBOLD).lh(HEADING_LINE);
/// A row: its height from its rule to the next, the room above its name
/// and above its pickers.
const ROW_HEIGHT: f32 = 74.;
const NAME_ABOVE: f32 = 12.;
const PICKERS_ABOVE: f32 = 13.;
const NAME_SIZE: f32 = 13.5;
const NAME_LINE: f32 = 18.;
const NAME: TextStyle = TextStyle::new(NAME_SIZE, SEMIBOLD).lh(NAME_LINE);
const SUMMARY_SIZE: f32 = 12.;
const SUMMARY_LINE: f32 = 16.;
const SUMMARY: TextStyle = TextStyle::new(SUMMARY_SIZE, REGULAR).lh(SUMMARY_LINE);
const NAME_GAP: f32 = 3.;
/// The pickers' sizes and the room between them and the remove button.
const PICKER_HEIGHT: f32 = 31.;
const NEED_WIDTH: f32 = 145.;
const DELIVERY_WIDTH: f32 = 97.;
const PICKER_GAP: f32 = S8;
const REMOVE_GAP: f32 = 11.;
const REMOVE_SIZE: f32 = 24.;
const REMOVE_GLYPH: f32 = 14.;
const REMOVE_END: f32 = 3.;
const CHEVRON: f32 = 13.;
/// The notes under the list.
const NOTES_ABOVE: f32 = 12.;
const NOTE_GAP: f32 = 5.;
const NOTE_SIZE: f32 = 12.5;
const NOTE_LINE: f32 = 16.;
const NOTE: TextStyle = TextStyle::new(NOTE_SIZE, REGULAR).lh(NOTE_LINE);

fn words(words: impl Into<String>, style: TextStyle, color: Color) -> El {
    text(words.into()).font(style).color(color)
}

/// The content of the editor's tab `tab` for opening `opened`: its list,
/// scrolled when it is longer than the editor is tall.
pub(crate) fn tab(s: &InWindow, opened: &Editor, tab: Tab) -> El {
    let Some(kind) = Kind::of(tab) else {
        return col().w_full().min_w(0.);
    };
    let token = opened.token();
    let rows = opened.lists.rows(kind, &opened.inputs.names);
    let empty = rows.as_ref().is_some_and(Vec::is_empty);
    let editable = opened.lists.editable();
    let body = match rows {
        None => vec![unknown(s, opened)],
        Some(rows) => {
            let ids: Rc<[String]> = rows.iter().map(|row| row.id.clone()).collect();
            rows.iter()
                .map(|entry| row_of(s, token, kind, entry, editable, &ids))
                .collect()
        }
    };
    col()
        .key(key(token, kind, "list"))
        .w_full()
        .min_w(0.)
        .child(head(s, token, kind, editable, empty))
        .children(crate::dialog::persona_editor::problem_at(
            s,
            opened,
            match kind {
                Kind::Tools => "capabilities",
                Kind::Skills => "skills",
                Kind::Flows => "flows",
            },
        ))
        .children(body)
        .children((!empty && opened.lists.known()).then(|| notes(s, kind)))
        .children(inherited(s, opened, kind))
}

/// The heading and, when the list may change, its Add button.
fn head(s: &InWindow, token: OpeningToken, kind: Kind, editable: bool, empty: bool) -> El {
    let p = &s.palette;
    let window = s.id();
    let add = editable.then(|| {
        crate::ui::pressable(
            action::button(p, kind.add(), Weight::Plain, Size::Form, true)
                .key(add_key(token, kind))
                .tab_index(BODY_TAB),
            move |s: &mut App, tx: &mut Tx| {
                open_add(s, window, token, kind);
                if kind == Kind::Skills && super::picker_mut(s, window, token, kind).is_some() {
                    crate::ui::focus_when_shown(tx, key(token, kind, "search"));
                }
            },
        )
    });
    row()
        .w_full()
        .min_w(0.)
        .center_y()
        .justify_between()
        .gap(S10)
        .child(
            col()
                .min_w(0.)
                .shrink()
                .gap(S4)
                .child(words("Added to this persona", HEADING, p.ink).role("heading"))
                .children(empty.then(|| {
                    words(
                        match kind {
                            Kind::Tools => "No extra tools yet.",
                            Kind::Skills => "No extra skills yet.",
                            Kind::Flows => "No extra automations yet.",
                        },
                        NOTE,
                        p.ink_3,
                    )
                    .min_w(0.)
                    .wrap()
                })),
        )
        .children(add)
}

fn inherited(s: &InWindow, opened: &Editor, kind: Kind) -> Option<El> {
    let base = opened.draft.builds_on()?.map(Some)?;
    let inherited = opened.lists.from_base(kind, &opened.inputs);
    if inherited.is_empty() {
        return None;
    }
    let title = crate::dialog::persona_editor::base_words(s, Some(base));
    let note = match (kind, opened.draft.copied().is_some()) {
        (Kind::Tools, true) => {
            "These tools belong to the base persona. You can’t remove them from this copy."
        }
        (Kind::Skills, true) => {
            "These skills belong to the base persona. You can’t remove them from this copy."
        }
        (Kind::Flows, true) => {
            "These automations belong to the base persona. You can’t remove them from this copy."
        }
        (Kind::Tools, false) => "These tools belong to the base persona and can’t be removed here.",
        (Kind::Skills, false) => {
            "These skills belong to the base persona and can’t be removed here."
        }
        (Kind::Flows, false) => {
            "These automations belong to the base persona and can’t be removed here."
        }
    };
    Some(
        col()
            .w_full()
            .min_w(0.)
            .pt(S16)
            .gap(S16)
            .child(el().w_full().h(1.).fill(s.palette.rule))
            .child(
                words(format!("From {title}"), HEADING, s.palette.ink)
                    .role("heading")
                    .min_w(0.)
                    .wrap(),
            )
            .children(inherited.into_iter().map(|entry| {
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(S4)
                    .child(words(&entry.title, NAME, s.palette.ink).min_w(0.).wrap())
                    .children(
                        entry
                            .summary
                            .as_ref()
                            .map(|summary| words(summary, NOTE, s.palette.ink_3).min_w(0.).wrap()),
                    )
            }))
            .child(words(note, NOTE, s.palette.ink_3).min_w(0.).wrap()),
    )
}

/// What stands for a list the app doesn't know: where its read stands.
fn unknown(s: &InWindow, editor: &Editor) -> El {
    row()
        .w_full()
        .min_w(0.)
        .pt(NAME_ABOVE)
        .children(crate::dialog::persona_editor::unread(s, editor))
}

/// One entry's row, under its rule. `ids` are the list's entries in order,
/// for where the keyboard goes when this one is removed.
fn row_of(
    s: &InWindow,
    token: OpeningToken,
    kind: Kind,
    entry: &Row,
    editable: bool,
    ids: &Rc<[String]>,
) -> El {
    let p = &s.palette;
    let named = col()
        .min_w(0.)
        .shrink()
        .grow(1.)
        .pt(NAME_ABOVE)
        .gap(NAME_GAP)
        .child(
            words(entry.title.clone(), NAME, p.ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .children(entry.summary.clone().map(|summary| {
            words(summary, SUMMARY, p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate()
        }));
    let need = picker(s, Picker::Need { token, kind, entry }, editable, NEED_WIDTH);
    // A flow names no delivery; its room stays empty so its requirement
    // lines up with the other lists'.
    let delivery = match entry.delivery {
        Some(delivery) => picker(
            s,
            Picker::Delivery {
                token,
                kind,
                entry,
                delivery,
            },
            editable && !entry.delivery_fixed,
            DELIVERY_WIDTH,
        ),
        None => el().w(DELIVERY_WIDTH),
    };
    let controls = row()
        .pt(PICKERS_ABOVE)
        .pr(REMOVE_END)
        .center_y()
        .gap(PICKER_GAP)
        .child(need)
        .child(delivery)
        .child(
            row()
                .pl(REMOVE_GAP - PICKER_GAP)
                .children(editable.then(|| remove_button(s, token, kind, entry, ids))),
        );
    col()
        .key(key(token, kind, &format!("row-{}", entry.id)))
        .w_full()
        .min_w(0.)
        .h(ROW_HEIGHT)
        .child(el().w_full().h(1.).fill(p.rule))
        .child(
            row()
                .w_full()
                .min_w(0.)
                .items_start()
                .gap(PICKER_GAP)
                .child(named)
                .child(controls),
        )
}

/// The notes under the list.
fn notes(s: &InWindow, kind: Kind) -> El {
    col()
        .w_full()
        .min_w(0.)
        .pt(NOTES_ABOVE)
        .gap(NOTE_GAP)
        .children(kind.notes().iter().map(|note| {
            words(*note, NOTE, s.palette.ink_3)
                .min_w(0.)
                .shrink()
                .wrap()
        }))
}

/// Which of a row's pickers.
enum Picker<'a> {
    Need {
        token: OpeningToken,
        kind: Kind,
        entry: &'a Row,
    },
    Delivery {
        token: OpeningToken,
        kind: Kind,
        entry: &'a Row,
        delivery: Delivery,
    },
}

/// A row's requirement or delivery: a box with its value and a chevron. A
/// press, or Return or Space while it holds the keyboard, opens its menu.
/// One that can't change is drawn the same, but takes no press and is
/// skipped by Tab.
fn picker(s: &InWindow, which: Picker<'_>, enabled: bool, width: f32) -> El {
    let p = &s.palette;
    let (token, kind, entry, control, shown, spoken) = match which {
        Picker::Need { token, kind, entry } => (
            token,
            kind,
            entry,
            "need",
            need_words(entry.need),
            format!(
                "{} {}, {}",
                entry.title,
                REQUIREMENT.to_lowercase(),
                need_spoken(kind, entry.need)
            ),
        ),
        Picker::Delivery {
            token,
            kind,
            entry,
            delivery,
        } => (
            token,
            kind,
            entry,
            "delivery",
            delivery_words(delivery),
            format!(
                "{} {}, {}",
                entry.title,
                DELIVERY.to_lowercase(),
                delivery_words(delivery)
            ),
        ),
    };
    let anchor = key(token, kind, &format!("{control}-{}", entry.id));
    let menu_open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&anchor));
    let shown_box = row()
        .key(anchor)
        .w(width)
        .h(PICKER_HEIGHT)
        .center_y()
        .justify_between()
        .px(S10)
        .radius(RADIUS_CONTROL)
        .fill(p.raised)
        .border(1., p.control_rule)
        .border_layout()
        .role("button")
        .label(spoken)
        .child(
            words(shown, BODY, p.ink)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
        .child(icon(&icons::CHEVRON_DOWN, CHEVRON, p.ink_3).a11y_hidden());
    if !enabled {
        return shown_box.disabled(true);
    }
    let id = entry.id.clone();
    let is_need = control == "need";
    let opens = move |s: &mut App, tx: &mut Tx| {
        if is_need {
            open_needs(s, token, kind, &id, tx);
        } else {
            open_deliveries(s, token, kind, &id, tx);
        }
    };
    let on_key = opens.clone();
    crate::menu::trigger(
        shown_box
            .focusable(true)
            .tab_index(BODY_TAB)
            .cursor(rune::Cursor::Pointer)
            .focus_visible_within_ring(2., 0., p.control_ring)
            .on_press(opens)
            .on_key(move |s: &mut App, ev, tx| {
                let opens = matches!(&ev.key, Key::Enter)
                    || matches!(&ev.key, Key::Text(typed) if typed == " ");
                if !opens || ev.mods != Mods::default() {
                    return false;
                }
                if !tx.key_repeat() {
                    on_key(s, tx);
                }
                true
            }),
        menu_open,
    )
}

/// The button that takes the entry out of the draft.
fn remove_button(
    s: &InWindow,
    token: OpeningToken,
    kind: Kind,
    entry: &Row,
    ids: &Rc<[String]>,
) -> El {
    let p = &s.palette;
    let window = s.id();
    let id = entry.id.clone();
    let ids = Rc::clone(ids);
    crate::ui::pressable(
        row()
            .key(key(token, kind, &format!("remove-{}", entry.id)))
            .size(REMOVE_SIZE, REMOVE_SIZE)
            .center()
            .radius(RADIUS_CONTROL)
            .role("button")
            .label(format!("{REMOVE} {}", entry.title))
            .focusable(true)
            .keyboard_focus_only()
            .tab_index(BODY_TAB)
            .cursor(rune::Cursor::Pointer)
            .hover_fill(p.sheet_2)
            .focus_visible_within_ring(2., 0., p.control_ring)
            .child(icon(&icons::X, REMOVE_GLYPH, p.ink_3).a11y_hidden()),
        move |s: &mut App, tx: &mut Tx| remove(s, window, token, kind, &id, &ids, tx),
    )
}

// --- What the presses do ----------------------------------------------------------

/// The window the press `tx` came from.
fn window_of(s: &App, tx: &Tx) -> WindowId {
    s.windows.id_of(tx.window_key())
}

/// The row `id` of list `kind` of opening `token` in window `window`, when
/// that editor is still open there and its lists may change.
fn editable_row(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    kind: Kind,
    id: &str,
) -> Option<Row> {
    let opened = held_mut(s, window, token)?;
    if !opened.lists.editable() {
        return None;
    }
    opened
        .lists
        .rows(kind, &opened.inputs.names)?
        .into_iter()
        .find(|row| row.id == id)
}

/// Opens the requirement menu of row `id`, when it is still a row of the
/// editor of opening `token`.
fn open_needs(s: &mut App, token: OpeningToken, kind: Kind, id: &str, tx: &mut Tx) {
    let window = window_of(s, tx);
    let Some(shown) = editable_row(s, window, token, kind, id) else {
        return;
    };
    let items = NEEDS
        .iter()
        .map(|&need| {
            let id = id.to_owned();
            crate::menu::Item::action(need_words(need), move |s: &mut App, _: &mut Tx| {
                set_need(s, window, token, kind, &id, need);
            })
        })
        .collect();
    crate::menu::Opened::new(key(token, kind, &format!("need-{id}")), REQUIREMENT, items)
        .checked(NEEDS.iter().position(|need| *need == shown.need))
        .highlight_checked()
        .align_start()
        .show(s, tx);
}

/// Opens the delivery menu of row `id`, when it is still a row of the
/// editor of opening `token` whose delivery may change.
fn open_deliveries(s: &mut App, token: OpeningToken, kind: Kind, id: &str, tx: &mut Tx) {
    let window = window_of(s, tx);
    let Some(shown) = editable_row(s, window, token, kind, id) else {
        return;
    };
    if shown.delivery_fixed || shown.delivery.is_none() {
        return;
    }
    let choices = kind.deliveries();
    let items = choices
        .iter()
        .map(|&delivery| {
            let id = id.to_owned();
            crate::menu::Item::action(delivery_words(delivery), move |s: &mut App, _: &mut Tx| {
                set_delivery(s, window, token, kind, &id, delivery);
            })
        })
        .collect();
    crate::menu::Opened::new(key(token, kind, &format!("delivery-{id}")), DELIVERY, items)
        .checked(
            choices
                .iter()
                .position(|choice| Some(*choice) == shown.delivery),
        )
        .highlight_checked()
        .align_start()
        .show(s, tx);
}

/// Sets row `id`'s requirement in the editor of opening `token`. A pick
/// from the menu of an editor that has since closed, or been opened
/// again, changes nothing.
fn set_need(s: &mut App, window: WindowId, token: OpeningToken, kind: Kind, id: &str, need: Need) {
    if let Some(opened) = held_mut(s, window, token) {
        opened.lists.set_need(kind, id, need);
    }
}

/// Sets row `id`'s delivery, as [`set_need`] sets its requirement.
fn set_delivery(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    kind: Kind,
    id: &str,
    delivery: Delivery,
) {
    if let Some(opened) = held_mut(s, window, token) {
        opened.lists.set_delivery(kind, id, delivery);
    }
}

/// Takes row `id` out of the draft of opening `token`, and hands the
/// keyboard to the next row's remove button, or the one before, or the
/// Add button when the list is now empty. `ids` are the list's entries as
/// drawn.
fn remove(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    kind: Kind,
    id: &str,
    ids: &[String],
    tx: &mut Tx,
) {
    let Some(opened) = held_mut(s, window, token) else {
        return;
    };
    if !opened.lists.remove(kind, id) {
        return;
    }
    let left = opened.lists.ids(kind);
    let at = ids.iter().position(|held| held == id).unwrap_or(0);
    let next = ids[at + 1..]
        .iter()
        .chain(ids[..at].iter().rev())
        .find(|held| left.contains(held));
    let focus = match next {
        Some(next) => key(token, kind, &format!("remove-{next}")),
        None => add_key(token, kind),
    };
    crate::ui::focus(tx, focus);
}

// --- Presses as they would arrive from what was drawn, for tests -------------------

#[cfg(test)]
pub(super) fn open_needs_as_drawn(
    s: &mut App,
    token: OpeningToken,
    kind: Kind,
    id: &str,
    tx: &mut Tx,
) {
    open_needs(s, token, kind, id, tx);
}

#[cfg(test)]
pub(super) fn open_deliveries_as_drawn(
    s: &mut App,
    token: OpeningToken,
    kind: Kind,
    id: &str,
    tx: &mut Tx,
) {
    open_deliveries(s, token, kind, id, tx);
}

#[cfg(test)]
pub(super) fn set_need_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    kind: Kind,
    id: &str,
    need: Need,
) {
    set_need(s, window, token, kind, id, need);
}

#[cfg(test)]
pub(super) fn set_delivery_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    kind: Kind,
    id: &str,
    delivery: Delivery,
) {
    set_delivery(s, window, token, kind, id, delivery);
}

#[cfg(test)]
pub(super) fn remove_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    kind: Kind,
    id: &str,
    tx: &mut Tx,
) {
    let ids = held_mut(s, window, token)
        .map(|opened| opened.lists.ids(kind))
        .unwrap_or_default();
    remove(s, window, token, kind, id, &ids, tx);
}
