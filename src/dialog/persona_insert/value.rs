//! The Insert value dialog: the values a template may read, as the last
//! preview served them, searchable by name or path together with the
//! author's own options. The person picks a group or searches, picks a
//! value, and for a value that may be missing, what to leave out without
//! it. "Will insert" shows the template text Insert writes: the value's
//! served path, never a sample value, guarded when it may be missing.

use alfonso_core::panes::persona_authoring::OpeningToken;
use alfonso_core::panes::persona_template::condition::{CANCEL, INSERT, INSERT_VALUE_TITLE};
use alfonso_core::panes::persona_template::vocabulary::{
    CHECKS_FIRST, Guard, NOT_READ, Offer, SEARCH, Value, WILL_INSERT, filled_in_words,
    missing_words, type_words,
};
use rune::{El, ScrollSpec, TextEdit, TextStyle, Tx, col, el, row, text_input};
use rune_kit::syntax::Syntax;

use super::{
    BODY, BUTTON_MAX, FIELD_HEIGHT, Form, Opened as Dialog, around, cover, editor_on_top,
    editor_under, last_line_selected, list_row, on_top, picker, scene_editor, words,
};
use crate::dialog::persona_editor::{Step, held_mut};
use crate::dialog::persona_instructions::caret_to;
use crate::dialog::{BODY_TAB, Foot, FootAction, Frame, Ground, Head, Hint};
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{RADIUS_CONTROL, S10};
use crate::ui::{REGULAR, SEMIBOLD};

/// The dialog's width: 744 points, and the 24 points a dialog standing over
/// another gives up on each side (`dialog::stack`).
const WIDTH: f32 = 792.;
/// The body's height and insets.
const BODY_HEIGHT: f32 = 456.;
const INSET: f32 = 22.;
const BODY_ABOVE: f32 = 21.;
/// The search field's height, and the room under it.
const LIST_ABOVE: f32 = 18.;
/// The groups' column: its width, a row's height and the room between
/// rows, the room inside a row, and the rule beside the column with the
/// room on either side of it.
const GROUPS_WIDTH: f32 = 171.;
const GROUP_HEIGHT: f32 = 26.;
const GROUP_GAP: f32 = 1.;
const GROUP_INSET: f32 = 9.;
const RULE_BEFORE: f32 = 12.;
const RULE_AFTER: f32 = 18.;
const LIST_HEIGHT: f32 = 365.;
/// The room above the first group, which sets how far down its words start.
const GROUPS_ABOVE: f32 = 4.;
/// The values' column: the heading over them, a value's row, its words,
/// and the type column at its right.
const HEADING_ABOVE: f32 = 8.;
const HEADING_SIZE: f32 = 15.;
const HEADING: TextStyle = TextStyle::new(HEADING_SIZE, SEMIBOLD).lh(19.);
const ENTRIES_ABOVE: f32 = 6.;
const ENTRY_HEIGHT: f32 = 45.;
const ENTRY_GAP: f32 = 2.;
const ENTRY_INSET: f32 = 10.;
const ENTRY_ABOVE: f32 = 8.5;
const NAME_SIZE: f32 = 13.;
const NAME: TextStyle = TextStyle::new(NAME_SIZE, SEMIBOLD).lh(17.);
const PATH_SIZE: f32 = 12.;
const PATH: TextStyle = TextStyle::new(PATH_SIZE, REGULAR).lh(16.);
const TYPE_WIDTH: f32 = 111.;
const TYPE_ABOVE: f32 = 18.;
/// The room the values' heading, the values and the guard take before the rule
/// over "Will insert", which stands in the same place, however many values
/// show.
const CHOOSING_HEIGHT: f32 = 231.;
/// The guard: the room above its words, above its picker and above the
/// sentence under it.
const GUARD_ABOVE: f32 = 32.5;
const GUARD_PICKER_ABOVE: f32 = 10.;
const GUARD_NOTE_ABOVE: f32 = 29.;
const NOTE_SIZE: f32 = 12.5;
const NOTE: TextStyle = TextStyle::new(NOTE_SIZE, REGULAR).lh(16.);
const LABEL_SIZE: f32 = 13.;
const LABEL: TextStyle = TextStyle::new(LABEL_SIZE, SEMIBOLD).lh(17.);
/// "Will insert", the template text under it and the sentence after.
const WILL_ABOVE: f32 = 16.;
const WILL_SIZE: f32 = 12.5;
const WILL: TextStyle = TextStyle::new(WILL_SIZE, SEMIBOLD).lh(16.);
const SNIPPET_ABOVE: f32 = 8.;
const SNIPPET_SIZE: f32 = 13.;
const SNIPPET: TextStyle = TextStyle::new(SNIPPET_SIZE, REGULAR).lh(22.);
const AFTER_ABOVE: f32 = 22.;
/// The room between the sentences under it.
const AFTER_GAP: f32 = 4.;

/// The dialog as it is open: for which opening of the editor, its form and
/// its search field.
pub(in crate::dialog) struct Opened {
    token: OpeningToken,
    form: Value,
    search: TextEdit,
}

impl Opened {
    pub(super) fn holds_changes(&self) -> bool {
        self.form.chosen()
    }
}

/// The key of control `control` of opening `token`'s dialog.
pub(super) fn key(token: OpeningToken, control: &str) -> String {
    format!("persona-value-{}-{control}", token.0)
}

/// The dialog of opening `token`, when it is the dialog open on top of
/// window `window`.
fn dialog_mut(s: &mut App, window: WindowId, token: OpeningToken) -> Option<&mut Opened> {
    match on_top(s, window)?.form.as_mut() {
        Some(Form::Value(opened)) if opened.token == token => Some(&mut **opened),
        _ => None,
    }
}

/// Opens Insert value over the editor of opening `token` in window
/// `window`, at the text selected in its instructions, when that editor is
/// on top and its instructions may change. Closing it gives the keyboard
/// back to `back`.
pub(crate) fn open(s: &mut App, window: WindowId, token: OpeningToken, back: String) {
    let Some(editor) = editor_on_top(s, window, token) else {
        return;
    };
    let instructions = &editor.instructions;
    let Some(form) = Value::new(&instructions.rules, instructions.selection()) else {
        return;
    };
    let opened = Opened {
        token,
        form,
        search: TextEdit::new(""),
    };
    let step = Step::new(INSERT_VALUE_TITLE, WIDTH);
    cover(
        s,
        window,
        token,
        Dialog::with(step, Form::Value(Box::new(opened))),
        back,
    );
}

/// The values on offer and the instructions' text, from the editor under
/// the dialog; none while nothing is served.
fn offers_of(s: &InWindow, token: OpeningToken) -> Option<(Vec<Offer>, String)> {
    let editor = editor_under(s, token)?;
    let served = editor.served.as_ref()?;
    let text = editor.instructions.rules.text()?.to_owned();
    Some((served.offers(&editor.options), text))
}

pub(in crate::dialog) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let token = opened.token;
    let served = offers_of(s, token);
    let body = col()
        .key(key(token, "form"))
        .w_full()
        .min_w(0.)
        .h(BODY_HEIGHT)
        .px(INSET)
        .pt(BODY_ABOVE);
    let body = match &served {
        None => body.child(words(NOT_READ, BODY, p.ink_3).min_w(0.).shrink().wrap()),
        Some((offers, text)) => body.child(search(s, opened)).child(
            row()
                .w_full()
                .min_w(0.)
                .pt(LIST_ABOVE)
                .items_start()
                .child(groups(s, opened, offers))
                .child(
                    el().w(1.)
                        .h(LIST_HEIGHT)
                        .ml(RULE_BEFORE)
                        .mr(RULE_AFTER)
                        .fill(p.rule),
                )
                .child(values(s, opened, offers, text)),
        ),
    };
    let picked = served
        .as_ref()
        .and_then(|(offers, _)| opened.form.picked(offers).cloned());
    let hints: [Hint; 0] = [];
    let mut foot = Foot::new(hints);
    foot.hide_escape_hint();
    foot.actions.push(cancel_button(s, token));
    foot.actions.push(insert_button(s, token, picked.is_some()));
    Frame {
        width: WIDTH,
        label: INSERT_VALUE_TITLE.into(),
        ground: Ground::Flat(p.sheet),
        // The dialog takes the keyboard as it opens, with nothing ringed; Tab goes on
        // to the search field.
        focus_surface: true,
        scroll: false,
        head: Head::new(s, INSERT_VALUE_TITLE),
        body,
        foot,
    }
}

/// The search field: what is typed narrows the values to those whose name
/// or path holds it, in every group.
fn search(s: &InWindow, opened: &Opened) -> El {
    let p = &s.palette;
    let token = opened.token;
    let window = s.id();
    row()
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
                .key(key(token, "search"))
                .label(SEARCH)
                .placeholder(SEARCH, p.ink_3)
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
                        dialog_mut(s, window, token).map(|opened| &mut opened.search)
                    })
                })
                .on_input_change(move |s: &mut App, _: &mut Tx| searched(s, window, token)),
        )
}

/// The groups' column: each group with a value to offer, the picked
/// value's marked. A press, or Return or Space while one holds the
/// keyboard, shows its values; Up and Down move between them.
fn groups(s: &InWindow, opened: &Opened, offers: &[Offer]) -> El {
    let p = &s.palette;
    let (token, window) = (opened.token, s.id());
    let Some(editor) = editor_under(s, token) else {
        return col();
    };
    let Some(served) = editor.served.as_ref() else {
        return col();
    };
    let groups = opened.form.groups(served, offers);
    let marked = opened.form.marked(offers);
    let keys: Vec<String> = groups
        .iter()
        .map(|group| key(token, &format!("group-{}", group.id)))
        .collect();
    col()
        .w(GROUPS_WIDTH)
        .h(LIST_HEIGHT)
        .pt(GROUPS_ABOVE)
        .gap(GROUP_GAP)
        .scroll(ScrollSpec::default())
        .key(key(token, "groups"))
        .role("list")
        .children(groups.iter().enumerate().map(|(at, group)| {
            let picked = marked == Some(group.id.as_str());
            let id = group.id.clone();
            let (before, after) = around(&keys, at);
            let row = row()
                .key(keys[at].clone())
                .w_full()
                .min_w(0.)
                .h(GROUP_HEIGHT)
                .center_y()
                .px(GROUP_INSET)
                .radius(RADIUS_CONTROL)
                .role("radio")
                .label(group.title.clone())
                .checked(picked)
                .focusable(true)
                .keyboard_focus_only()
                .tab_index(BODY_TAB)
                .cursor(rune::Cursor::Pointer)
                .focus_visible_within_ring(2., 0., p.control_ring)
                .child(
                    words(
                        group.title.clone(),
                        if picked { LABEL } else { BODY },
                        if picked { p.picked_mark } else { p.ink },
                    )
                    .min_w(0.)
                    .shrink()
                    .truncate()
                    .a11y_hidden(),
                );
            let row = if picked { row.fill(p.picked_wash) } else { row };
            list_row(row, before, after, move |s: &mut App, _: &mut Tx| {
                pick_group(s, window, token, &id)
            })
        }))
}

/// The values' column: the values shown under their groups' titles, the
/// guard for a picked value that may be missing, then what Insert writes.
fn values(s: &InWindow, opened: &Opened, offers: &[Offer], text: &str) -> El {
    let p = &s.palette;
    let (token, window) = (opened.token, s.id());
    let form = &opened.form;
    let shown = form.shown(offers);
    let picked = form.picked(offers);
    let titles = editor_under(s, token)
        .and_then(|editor| editor.served.as_ref())
        .map(|served| served.groups())
        .unwrap_or_default();
    let keys: Vec<String> = shown
        .iter()
        .map(|offer| key(token, &format!("value-{}", offer.path)))
        .collect();
    let mut list = col().w_full().min_w(0.).gap(ENTRY_GAP);
    let mut last_group: Option<&str> = None;
    for (at, offer) in shown.iter().enumerate() {
        if last_group != Some(offer.group.as_str()) {
            let title = titles
                .iter()
                .find(|group| group.id == offer.group)
                .map_or(offer.group.clone(), |group| group.title.clone());
            let above = if last_group.is_none() { 0. } else { S10 };
            list = list.child(
                row()
                    .w_full()
                    .min_w(0.)
                    .pt(above)
                    .pb(ENTRIES_ABOVE - ENTRY_GAP)
                    .child(
                        words(title, HEADING, p.ink)
                            .role("heading")
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    ),
            );
            last_group = Some(offer.group.as_str());
        }
        let is_picked = picked.is_some_and(|picked| picked.path == offer.path);
        let path = offer.path.clone();
        let (before, after) = around(&keys, at);
        let entry = row()
            .key(keys[at].clone())
            .w_full()
            .min_w(0.)
            .h(ENTRY_HEIGHT)
            .items_start()
            .px(ENTRY_INSET)
            .radius(RADIUS_CONTROL)
            .role("radio")
            .label(format!(
                "{}, {}, {}",
                offer.title,
                offer.path,
                type_words(offer)
            ))
            .checked(is_picked)
            .focusable(true)
            .keyboard_focus_only()
            .tab_index(BODY_TAB)
            .cursor(rune::Cursor::Pointer)
            .focus_visible_within_ring(2., 0., p.control_ring)
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .items_start()
                    .pt(ENTRY_ABOVE)
                    .a11y_hidden()
                    .child(
                        words(offer.title.clone(), NAME, p.ink)
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    )
                    .child(
                        words(offer.path.clone(), PATH, p.ink_3)
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    ),
            )
            .child(
                row().w(TYPE_WIDTH).pt(TYPE_ABOVE).a11y_hidden().child(
                    words(type_words(offer), PATH, p.ink_3)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                ),
            );
        let entry = if is_picked {
            entry.fill(p.picked_wash)
        } else {
            entry
        };
        list = list.child(list_row(
            entry,
            before,
            after,
            move |s: &mut App, _: &mut Tx| pick(s, window, token, &path),
        ));
    }
    let guard = picked.filter(|offer| offer.guarded()).map(|offer| {
        col()
            .w_full()
            .min_w(0.)
            .pt(GUARD_ABOVE)
            .child(
                words(missing_words(&offer.title), LABEL, p.ink)
                    .min_w(0.)
                    .shrink()
                    .wrap(),
            )
            .child(
                row().w_full().min_w(0.).pt(GUARD_PICKER_ABOVE).child(
                    picker(
                        s,
                        key(token, "guard"),
                        &missing_words(&offer.title),
                        form.guard().words(),
                        move |s: &mut App, tx: &mut Tx| open_guards(s, token, tx),
                    )
                    .w_full()
                    .min_w(0.),
                ),
            )
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .pt(GUARD_NOTE_ABOVE)
                    .child(words(CHECKS_FIRST, NOTE, p.ink_3).min_w(0.).shrink().wrap()),
            )
    });
    let choosing = col()
        .key(key(token, "values"))
        .w_full()
        .min_w(0.)
        .h(CHOOSING_HEIGHT)
        .scroll(ScrollSpec::default())
        .child(list)
        .children(guard);
    let snippet = picked.and_then(|offer| form.snippet(text, offer));
    let ink = crate::palette::syntax_theme(&s.kit).color(Syntax::Keyword);
    let lines = snippet.iter().flat_map(|snippet| {
        snippet
            .text
            .split('\n')
            .map(|line| {
                words(line.to_owned(), SNIPPET, ink)
                    .min_w(0.)
                    .shrink()
                    .wrap_anywhere()
            })
            .collect::<Vec<_>>()
    });
    let after = picked.map(|offer| {
        let mut sentences = Vec::new();
        if !offer.guarded() {
            sentences.push(filled_in_words(&offer.title));
        }
        // The service's note on when the value is there, as served.
        sentences.extend(offer.availability.clone());
        col()
            .w_full()
            .min_w(0.)
            .pt(AFTER_ABOVE)
            .gap(AFTER_GAP)
            .children(
                sentences
                    .into_iter()
                    .map(|sentence| words(sentence, NOTE, p.ink_3).min_w(0.).shrink().wrap()),
            )
    });
    col()
        .grow(1.)
        .min_w(0.)
        .shrink()
        .pt(HEADING_ABOVE)
        .child(choosing)
        .child(el().w_full().h(1.).fill(p.rule))
        .child(
            row()
                .w_full()
                .min_w(0.)
                .pt(WILL_ABOVE)
                .child(words(WILL_INSERT, WILL, p.ink)),
        )
        .child(
            col()
                .key(key(token, "will-insert"))
                .w_full()
                .min_w(0.)
                .pt(SNIPPET_ABOVE)
                .children(lines),
        )
        .children(after)
}

/// Cancel: closes the dialog, changing nothing.
fn cancel_button(s: &InWindow, token: OpeningToken) -> FootAction {
    let p = &s.palette;
    let (_, width) = action::draw(p, CANCEL, Weight::Plain, Size::Form, None, BUTTON_MAX);
    FootAction::fixed(
        crate::ui::pressable(
            action::button(p, CANCEL, Weight::Plain, Size::Form, true)
                .key(key(token, "cancel"))
                .tab_index(BODY_TAB),
            crate::dialog::close_pressed,
        ),
        width,
    )
}

/// Insert: waits while no value is picked.
fn insert_button(s: &InWindow, token: OpeningToken, enabled: bool) -> FootAction {
    let p = &s.palette;
    let window = s.id();
    let (_, width) = action::draw(p, INSERT, Weight::Primary, Size::Form, None, BUTTON_MAX);
    let button = action::button(p, INSERT, Weight::Primary, Size::Form, enabled)
        .key(key(token, "insert"))
        .tab_index(BODY_TAB);
    let button = if enabled {
        crate::ui::pressable(button, move |s: &mut App, tx: &mut Tx| {
            insert(s, window, token, tx)
        })
    } else {
        button
    };
    FootAction::fixed(button, width)
}

// --- What the presses do ----------------------------------------------------------

/// The search field of the dialog of opening `token` changed: the values
/// are narrowed by what it holds now.
fn searched(s: &mut App, window: WindowId, token: OpeningToken) {
    if let Some(opened) = dialog_mut(s, window, token) {
        let typed = opened.search.text.clone();
        opened.form.set_query(&typed);
    }
}

/// Shows group `id` in the dialog of opening `token`, with the search
/// cleared.
fn pick_group(s: &mut App, window: WindowId, token: OpeningToken, id: &str) {
    if let Some(opened) = dialog_mut(s, window, token)
        && opened.form.pick_group(id)
        && !opened.search.text.is_empty()
    {
        opened.search = TextEdit::new("");
    }
}

/// Picks the value at `path` in the dialog of opening `token`.
fn pick(s: &mut App, window: WindowId, token: OpeningToken, path: &str) {
    if let Some(opened) = dialog_mut(s, window, token) {
        opened.form.pick(path);
    }
}

/// Opens the guard menu of the dialog of opening `token`.
fn open_guards(s: &mut App, token: OpeningToken, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = dialog_mut(s, window, token) else {
        return;
    };
    let checked = Guard::ALL
        .iter()
        .position(|guard| *guard == opened.form.guard());
    let items = Guard::ALL
        .iter()
        .map(|guard| {
            let guard = *guard;
            crate::menu::Item::action(guard.words(), move |s: &mut App, _: &mut Tx| {
                set_guard(s, window, token, guard)
            })
        })
        .collect::<Vec<_>>();
    crate::menu::Opened::new(key(token, "guard"), CHECKS_FIRST, items)
        .checked(checked)
        .highlight_checked()
        .align_start()
        .show(s, tx);
}

fn set_guard(s: &mut App, window: WindowId, token: OpeningToken, guard: Guard) {
    if let Some(opened) = dialog_mut(s, window, token) {
        opened.form.set_guard(guard);
    }
}

/// Inserts the picked value into the instructions of the editor of
/// opening `token` and closes the dialog. Nothing changes when the dialog
/// or the editor was opened again since, or when the instructions changed
/// since the dialog took its selection.
fn insert(s: &mut App, window: WindowId, token: OpeningToken, tx: &mut Tx) {
    if insert_into(s, window, token) {
        crate::dialog::close_now(s, tx);
    }
}

/// The insertion Insert does, without closing the dialog. Returns whether
/// the instructions changed.
fn insert_into(s: &mut App, window: WindowId, token: OpeningToken) -> bool {
    let Some(form) = dialog_mut(s, window, token).map(|opened| opened.form.clone()) else {
        return false;
    };
    let Some(held) = held_mut(s, window, token) else {
        return false;
    };
    let Some(served) = held.served.as_ref() else {
        return false;
    };
    let offers = served.offers(&held.options);
    let Ok(inserted) = form.insert(&mut held.instructions.rules, &offers) else {
        return false;
    };
    caret_to(s, window, token, inserted.whole.end);
    true
}

// --- For scenes ---------------------------------------------------------------------

/// Opens Insert value over the editor in the first window, with its
/// form changed by `fill`, for a scene.
fn scene(s: &mut App, token: Option<OpeningToken>, fill: impl FnOnce(&mut Opened)) {
    let window = s.windows.first_id();
    let Some(token) = token.or_else(|| scene_editor(s).map(|editor| editor.token())) else {
        return;
    };
    open(s, window, token, String::new());
    if let Some(opened) = dialog_mut(s, window, token) {
        fill(opened);
    }
}

/// Insert value on the Model group, its provider picked.
pub(crate) fn values_scene(s: &mut App) {
    scene(s, None, |opened| {
        opened.form.pick_group("model");
    });
}

/// Insert value searched for "folder" with the words "the project folder"
/// selected.
pub(crate) fn optional_scene(s: &mut App) {
    let token = last_line_selected(s, "Work in the project folder.", "the project folder");
    scene(s, token, |opened| {
        opened.search = TextEdit::new("folder");
        opened.form.set_query("folder");
    });
}

// --- Presses as they would arrive from what was drawn, for tests -------------------

#[cfg(test)]
pub(super) fn open_as_drawn(s: &mut App, window: WindowId, token: OpeningToken) {
    open(s, window, token, String::new());
}

#[cfg(test)]
pub(super) fn searched_as_drawn(s: &mut App, window: WindowId, token: OpeningToken) {
    searched(s, window, token);
}

#[cfg(test)]
pub(super) fn pick_group_as_drawn(s: &mut App, window: WindowId, token: OpeningToken, id: &str) {
    pick_group(s, window, token, id);
}

#[cfg(test)]
pub(super) fn pick_as_drawn(s: &mut App, window: WindowId, token: OpeningToken, path: &str) {
    pick(s, window, token, path);
}

#[cfg(test)]
pub(super) fn open_guards_as_drawn(s: &mut App, token: OpeningToken, tx: &mut Tx) {
    open_guards(s, token, tx);
}

#[cfg(test)]
pub(super) fn set_guard_as_drawn(s: &mut App, window: WindowId, token: OpeningToken, guard: Guard) {
    set_guard(s, window, token, guard);
}

#[cfg(test)]
pub(super) fn insert_as_drawn(s: &mut App, window: WindowId, token: OpeningToken, tx: &mut Tx) {
    insert(s, window, token, tx);
}

#[cfg(test)]
impl Opened {
    pub(super) fn form(&self) -> &Value {
        &self.form
    }

    pub(super) fn search_mut(&mut self) -> &mut TextEdit {
        &mut self.search
    }
}
