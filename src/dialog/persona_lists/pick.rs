//! The Add picker: the tool groups, skills or flows this computer serves
//! that the draft doesn't list, each with a box to tick, under a field
//! that narrows them by what is typed. Add selected adds what is ticked to
//! the draft and closes the picker; Back closes it and changes nothing.

use alfonso_core::panes::persona_authoring::OpeningToken;
use alfonso_core::panes::persona_editor::lists::{
    ADD_SELECTED, BACK, Kind, READING, Served, TRY_AGAIN, matching,
};
use rune::{Color, El, TextStyle, Tx, col, row, text, text_input};

use super::{Opened, key, picker_mut};
use crate::dialog::persona_editor::{Opened as Editor, held_mut};
use crate::dialog::{BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head, Hint};
use crate::icons;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{BODY, RADIUS_CONTROL, S10};
use crate::ui::{REGULAR, SEMIBOLD, icon};

/// The picker's width: 500 points, and the 24 points a dialog standing over
/// another gives up on each side (`dialog::stack`).
const WIDTH: f32 = 548.;
/// The body's height and insets.
const BODY_HEIGHT: f32 = 310.;
const INSET: f32 = 22.;
const FIELD_HEIGHT: f32 = 31.;
/// The room between the search field and the first entry, and each
/// entry's height.
const LIST_ABOVE: f32 = 21.;
const ENTRY_HEIGHT: f32 = 54.;
/// The tick box, the room above it and beside it.
const CHECK: f32 = 16.;
const CHECK_ABOVE: f32 = 5.;
const CHECK_RADIUS: f32 = 4.;
const CHECK_GLYPH: f32 = 12.;
const CHECK_GAP: f32 = 11.;
const CHECK_RULE: f32 = 1.;
/// An entry's name and what it does.
const NAME_ABOVE: f32 = 2.;
const NAME_GAP: f32 = 2.;
const NAME_SIZE: f32 = 13.;
const NAME_LINE: f32 = 17.;
const NAME: TextStyle = TextStyle::new(NAME_SIZE, SEMIBOLD).lh(NAME_LINE);
const SUMMARY_SIZE: f32 = 12.;
const SUMMARY_LINE: f32 = 16.;
const SUMMARY: TextStyle = TextStyle::new(SUMMARY_SIZE, REGULAR).lh(SUMMARY_LINE);
/// The room between the line saying the list couldn't be read and Try
/// again under it.
const UNREAD_GAP: f32 = S10;
/// The widest a foot button may draw.
const BUTTON_MAX: f32 = 240.;

fn words(words: impl Into<String>, style: TextStyle, color: Color) -> El {
    text(words.into()).font(style).color(color)
}

/// The editor of opening `token`, under the picker in window `s`.
fn editor<'a>(s: &'a InWindow, token: OpeningToken) -> Option<&'a Editor> {
    s.window()
        .covered_dialogs
        .iter()
        .rev()
        .find_map(|(dialog, _)| match dialog {
            Dialog::PersonaEditor(opened) if opened.token() == token => Some(&**opened),
            _ => None,
        })
}

pub(in crate::dialog) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let (kind, token) = (opened.kind, opened.token);
    let window = s.id();
    // Whether what may be added couldn't be read, and if so whether it may
    // be asked for again now (not while that read is out again).
    let unread = editor(s, token)
        .filter(|editor| editor.inputs_read.failed())
        .map(|editor| editor.inputs_read.can_retry());
    let offered: Vec<Served> = editor(s, token)
        .map(|editor| {
            let offer = editor.lists.offered(kind, &editor.inputs.offered);
            matching(&offer, &opened.query)
                .into_iter()
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let field = row()
        .w_full()
        .min_w(0.)
        .h(FIELD_HEIGHT)
        .center_y()
        .px(S10)
        .radius(RADIUS_CONTROL)
        .fill(p.raised)
        .border(1., p.control_rule)
        .border_layout()
        .focus_visible_within_ring(2., 0., p.control_ring)
        .child(
            text_input(&opened.search, BODY)
                .key(key(token, kind, "search"))
                .label(kind.search())
                .placeholder(kind.search(), p.ink_3)
                .single_line()
                .color(p.ink)
                .caret(p.ink, p.text_selection)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .no_focus_ring()
                .tab_index(BODY_TAB)
                .on_edit(move |s: &mut App| {
                    s.editor_or_spare(move |s| {
                        picker_mut(s, window, token, kind).map(|picker| &mut picker.search)
                    })
                })
                .on_input_change(move |s: &mut App, _: &mut Tx| searched(s, window, token, kind)),
        );
    let list = col()
        .key(key(token, kind, "offer"))
        .w_full()
        .min_w(0.)
        .grow(1.)
        .scroll(rune::ScrollSpec::default())
        .pt(LIST_ABOVE);
    let list = match unread {
        Some(retry) => list
            .gap(UNREAD_GAP)
            .child(unread_line(s, opened))
            .child(row().child(try_again(s, opened, retry))),
        None if offered.is_empty() => list.child(
            words(empty_words(s, opened), SUMMARY, p.ink_3)
                .key(key(token, kind, "empty"))
                .min_w(0.)
                .wrap(),
        ),
        None => list.children(
            offered
                .iter()
                .map(|served| entry(s, opened, served, opened.picking.is_chosen(&served.id))),
        ),
    };
    let hints: [Hint; 0] = [];
    let mut foot = Foot::new(hints);
    foot.hide_escape_hint();
    foot.actions.push(back(s));
    foot.actions.push(add_selected_button(s, opened));
    let title = kind.picker_title();
    Frame {
        width: WIDTH,
        label: title.into(),
        ground: Ground::Flat(p.sheet),
        // The picker itself takes the keyboard as it opens, with no field ringed; Tab
        // goes on to the search field.
        focus_surface: true,
        scroll: false,
        head: Head::new(s, title),
        body: col()
            .key(key(token, kind, "picker"))
            .w_full()
            .min_w(0.)
            .h(BODY_HEIGHT)
            .px(INSET)
            .pt(INSET)
            .child(field)
            .child(list),
        foot,
    }
}

/// One entry the picker offers: its tick box, its name and what it does.
/// A press, or Space or Return while it holds the keyboard, ticks it or
/// unticks it.
fn entry(s: &InWindow, opened: &Opened, served: &Served, ticked: bool) -> El {
    let p = &s.palette;
    let window = s.id();
    let (kind, token) = (opened.kind, opened.token);
    let id = served.id.clone();
    let tick = row()
        .size(CHECK, CHECK)
        .center()
        .radius(CHECK_RADIUS)
        .a11y_hidden();
    let tick = if ticked {
        tick.fill(p.ink)
            .child(icon(&icons::CHECK, CHECK_GLYPH, p.sheet))
    } else {
        tick.fill(p.raised)
            .border(CHECK_RULE, p.control_rule)
            .border_layout()
    };
    crate::ui::pressable(
        row()
            .key(key(token, kind, &format!("pick-{}", served.id)))
            .w_full()
            .min_w(0.)
            .h(ENTRY_HEIGHT)
            .items_start()
            .gap(CHECK_GAP)
            .role("checkbox")
            .label(served.title.clone())
            .checked(ticked)
            .focusable(true)
            .keyboard_focus_only()
            .tab_index(BODY_TAB)
            .cursor(rune::Cursor::Pointer)
            .focus_visible_within_ring(2., 0., p.control_ring)
            .child(row().pt(CHECK_ABOVE).child(tick))
            .child(
                col()
                    .min_w(0.)
                    .shrink()
                    .grow(1.)
                    .pt(NAME_ABOVE)
                    .gap(NAME_GAP)
                    .a11y_hidden()
                    .child(
                        words(served.title.clone(), NAME, p.ink)
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    )
                    .children(served.summary.clone().map(|summary| {
                        words(summary, SUMMARY, p.ink_3)
                            .min_w(0.)
                            .shrink()
                            .truncate()
                    })),
            ),
        move |s: &mut App, _: &mut Tx| toggle(s, window, token, kind, &id),
    )
}

/// What the picker says while it has nothing to offer.
fn empty_words(s: &InWindow, opened: &Opened) -> &'static str {
    let Some(editor) = editor(s, opened.token) else {
        return "";
    };
    if editor.inputs_read.reading() {
        READING
    } else if opened.query.trim().is_empty() {
        opened.kind.none_left()
    } else {
        opened.kind.no_match()
    }
}

/// The line in place of the entries when what may be added couldn't be
/// read.
fn unread_line(s: &InWindow, opened: &Opened) -> El {
    words(opened.kind.unread(), SUMMARY, s.palette.ink)
        .key(key(opened.token, opened.kind, "unread"))
        .min_w(0.)
        .wrap_anywhere()
}

/// Try again, under the line: asks for the read once more. It waits while
/// that read is out.
fn try_again(s: &InWindow, opened: &Opened, enabled: bool) -> El {
    let window = s.id();
    let token = opened.token;
    let button = action::button(&s.palette, TRY_AGAIN, Weight::Plain, Size::Form, enabled)
        .key(key(token, opened.kind, "try-again"))
        .tab_index(BODY_TAB);
    if enabled {
        crate::ui::pressable(button, move |s: &mut App, _: &mut Tx| {
            super::source::retry(s, window, token)
        })
    } else {
        button
    }
}

/// Back: closes the picker, adding nothing.
fn back(s: &App) -> FootAction {
    let (_, width) = action::draw(
        &s.palette,
        BACK,
        Weight::Plain,
        Size::Form,
        None,
        BUTTON_MAX,
    );
    FootAction::fixed(
        crate::ui::pressable(
            action::button(&s.palette, BACK, Weight::Plain, Size::Form, true).tab_index(BODY_TAB),
            crate::dialog::close_pressed,
        ),
        width,
    )
}

/// Add selected: waits until something is ticked.
fn add_selected_button(s: &InWindow, opened: &Opened) -> FootAction {
    let p = &s.palette;
    let window = s.id();
    let (kind, token) = (opened.kind, opened.token);
    let enabled = !opened.picking.chosen().is_empty();
    let (_, width) = action::draw(
        p,
        ADD_SELECTED,
        Weight::Primary,
        Size::Form,
        None,
        BUTTON_MAX,
    );
    let button = action::button(p, ADD_SELECTED, Weight::Primary, Size::Form, enabled)
        .key(key(token, kind, "add-selected"))
        .tab_index(BODY_TAB);
    let button = if enabled {
        crate::ui::pressable(button, move |s: &mut App, tx: &mut Tx| {
            add_selected(s, window, token, kind, tx)
        })
    } else {
        button
    };
    FootAction::fixed(button, width)
}

// --- What the presses do ----------------------------------------------------------

/// The search field of the picker of opening `token` changed: the offer is
/// narrowed by what it holds now.
fn searched(s: &mut App, window: WindowId, token: OpeningToken, kind: Kind) {
    if let Some(picker) = picker_mut(s, window, token, kind)
        && picker.query != picker.search.text
    {
        picker.query = picker.search.text.clone();
    }
}

/// Ticks or unticks `id` in the picker of opening `token`, when that
/// picker is still the one open.
fn toggle(s: &mut App, window: WindowId, token: OpeningToken, kind: Kind, id: &str) {
    if let Some(picker) = picker_mut(s, window, token, kind) {
        picker.picking.toggle(id);
    }
}

/// Adds what the picker of opening `token` has ticked to that editor's
/// draft, as far as the editor still offers it, and closes the picker. A
/// press that reaches a picker or an editor opened again since changes
/// nothing.
fn add_selected(s: &mut App, window: WindowId, token: OpeningToken, kind: Kind, tx: &mut Tx) {
    let Some(picker) = picker_mut(s, window, token, kind) else {
        return;
    };
    let chosen = picker.picking.chosen();
    let Some(editor) = held_mut(s, window, token) else {
        return;
    };
    let offered = editor.inputs.offered.clone();
    editor.lists.add(kind, &chosen, &offered);
    crate::dialog::close(s, tx);
}

#[cfg(test)]
pub(super) fn toggle_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    kind: Kind,
    id: &str,
) {
    toggle(s, window, token, kind, id);
}

#[cfg(test)]
pub(super) fn add_selected_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    kind: Kind,
    tx: &mut Tx,
) {
    add_selected(s, window, token, kind, tx);
}
