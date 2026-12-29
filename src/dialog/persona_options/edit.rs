//! The Add option dialog: the option's title and ID, its choices (each a
//! title and an ID, removable, with Add choice for another), the default
//! picked from the choices by title, and the note that Insert condition
//! uses the IDs. Its main button adds the option to the draft, or changes
//! the option it was opened for, and closes the dialog; Cancel closes it
//! and changes nothing. A kept option's ID can't change: it is shown, not
//! typed.

use alfonso_core::panes::persona_authoring::OpeningToken;
use alfonso_core::panes::persona_template::options::{
    ADD_CHOICE, ADD_OPTION_TITLE, CANCEL, CHOICE, CHOICES, DEFAULT, DONE, EDIT_OPTION_TITLE, ID,
    IDS_NOTE, Options, REMOVE, TITLE,
};
use rune::{Color, El, Key, Mods, ScrollSpec, TextEdit, TextStyle, Tx, col, row, text, text_input};

use super::{ChoiceEdits, Input, Opened, dialog_mut, key};
use crate::dialog::persona_editor::{Opened as Editor, held_mut};
use crate::dialog::{BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head, Hint};
use crate::icons;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{BODY, RADIUS_CONTROL, S10};
use crate::ui::{REGULAR, SEMIBOLD, icon};

/// The dialog's width: 556 points, and the 24 points a dialog standing over
/// another gives up on each side (`dialog::stack`).
const WIDTH: f32 = 604.;
/// The body's height and insets. The room above sets how far down the Title
/// label's words start.
const BODY_HEIGHT: f32 = 313.;
const INSET: f32 = 22.;
const BODY_ABOVE: f32 = 21.;
/// A field: its height, the title column's width and the room between the
/// title and the ID.
const FIELD_HEIGHT: f32 = 31.;
const TITLE_WIDTH: f32 = 295.;
const COLUMN_GAP: f32 = 17.;
/// A choice's ID field, narrower to leave room for its remove button.
const CHOICE_ID_WIDTH: f32 = 167.;
const REMOVE_SIZE: f32 = 24.;
const REMOVE_GLYPH: f32 = 14.;
const REMOVE_END: f32 = 2.;
/// A field's label and the room between it and its field.
const SMALL_SIZE: f32 = 12.5;
const SECTION_SIZE: f32 = 13.;
const LABEL: TextStyle = TextStyle::new(SMALL_SIZE, SEMIBOLD).lh(16.);
const LABEL_GAP: f32 = 7.;
/// The Choices row: the room above it, its height, and the room under it.
const CHOICES_ABOVE: f32 = 18.;
const CHOICES_HEIGHT: f32 = 27.;
const CHOICES_BELOW: f32 = 13.;
const SECTION: TextStyle = TextStyle::new(SECTION_SIZE, SEMIBOLD).lh(17.);
/// The room between two choices.
const CHOICE_GAP: f32 = 12.;
/// The Default row: the room above it, its label's column and its
/// picker's width.
const DEFAULT_ABOVE: f32 = 18.;
const DEFAULT_LABEL: f32 = 87.;
const DEFAULT_WIDTH: f32 = 208.;
const CHEVRON: f32 = 13.;
/// The note under the form and a problem under it.
const NOTE: TextStyle = TextStyle::new(SMALL_SIZE, REGULAR).lh(16.);
const NOTE_ABOVE: f32 = 19.;
const PROBLEM_ABOVE: f32 = 6.;
/// The widest a foot button may draw.
const BUTTON_MAX: f32 = 240.;

fn words(words: impl Into<String>, style: TextStyle, color: Color) -> El {
    text(words.into()).font(style).color(color)
}

/// The editor of opening `token`, under the dialog in window `s`.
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

/// What a screen reader says of a choice's field: "Choice 2 title".
fn choice_label(at: usize, what: &str) -> String {
    format!("{CHOICE} {} {}", at + 1, what.to_lowercase())
}

pub(in crate::dialog) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let token = opened.token;
    let options = editor(s, token).map(|editor| &editor.options);
    let checked = options.map(|options| opened.form.check(options));
    let title_words = if opened.form.editing().is_some() {
        EDIT_OPTION_TITLE
    } else {
        ADD_OPTION_TITLE
    };
    let names = row()
        .w_full()
        .min_w(0.)
        .gap(COLUMN_GAP)
        .child(
            labelled(
                s,
                TITLE,
                input(s, opened, Input::Title, &opened.title, TITLE.into()),
            )
            .w(TITLE_WIDTH),
        )
        .child(
            labelled(
                s,
                ID,
                if opened.form.id_editable() {
                    input(s, opened, Input::Id, &opened.id, ID.into())
                } else {
                    shown(s, ID, opened.form.id())
                },
            )
            .grow(1.)
            .min_w(0.)
            .shrink(),
        );
    let choices_head = row().w_full().min_w(0.).pt(CHOICES_ABOVE).child(
        row()
            .w_full()
            .min_w(0.)
            .h(CHOICES_HEIGHT)
            .center_y()
            .justify_between()
            .child(words(CHOICES, SECTION, p.ink).role("heading"))
            .child(add_choice_button(s, token)),
    );
    let choices = col()
        .w_full()
        .min_w(0.)
        .pt(CHOICES_BELOW)
        .gap(CHOICE_GAP)
        .children(
            opened
                .choices
                .iter()
                .enumerate()
                .map(|(at, edits)| choice_row(s, opened, at, edits)),
        );
    let default = row().w_full().min_w(0.).pt(DEFAULT_ABOVE).child(
        row()
            .w_full()
            .min_w(0.)
            .h(FIELD_HEIGHT)
            .center_y()
            .child(
                row()
                    .w(DEFAULT_LABEL)
                    .child(words(DEFAULT, SECTION, p.ink).a11y_hidden()),
            )
            .child(default_picker(s, opened)),
    );
    let problem = options.and_then(|options| opened.form.said(options));
    let note = col()
        .w_full()
        .min_w(0.)
        .pt(NOTE_ABOVE)
        .child(words(IDS_NOTE, NOTE, p.ink_3).min_w(0.).shrink().wrap())
        .children(problem.map(|problem| {
            row().w_full().min_w(0.).pt(PROBLEM_ABOVE).child(
                words(problem, NOTE, p.danger)
                    .key(key(token, "problem"))
                    .role("alert")
                    .min_w(0.)
                    .shrink()
                    .wrap(),
            )
        }));
    let hints: [Hint; 0] = [];
    let mut foot = Foot::new(hints);
    foot.hide_escape_hint();
    foot.actions.push(cancel_button(s, token));
    let main_words = if opened.form.editing().is_some() {
        DONE
    } else {
        ADD_OPTION_TITLE
    };
    foot.actions.push(submit_button(
        s,
        token,
        main_words,
        matches!(checked, Some(Ok(_))),
    ));
    Frame {
        width: WIDTH,
        label: title_words.into(),
        ground: Ground::Flat(p.sheet),
        // The dialog itself takes the keyboard as it opens, with no field ringed; Tab
        // goes on to the Title field.
        focus_surface: true,
        scroll: false,
        head: Head::new(s, title_words),
        body: col()
            .key(key(token, "form"))
            .w_full()
            .min_w(0.)
            .h(BODY_HEIGHT)
            .scroll(ScrollSpec::default())
            .px(INSET)
            .pt(BODY_ABOVE)
            .child(names)
            .child(choices_head)
            .child(choices)
            .child(default)
            .child(note),
        foot,
    }
}

/// `control` under its label. The control speaks its own label.
fn labelled(s: &InWindow, label: &str, control: El) -> El {
    col()
        .gap(LABEL_GAP)
        .child(words(label, LABEL, s.palette.ink).a11y_hidden())
        .child(control)
}

/// A field's box: white with a hairline, as a value to fill reads.
fn field_box(s: &InWindow) -> El {
    let p = &s.palette;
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
}

/// The text field `which`, holding `edit`.
fn input(s: &InWindow, opened: &Opened, which: Input, edit: &TextEdit, label: String) -> El {
    let p = &s.palette;
    let window = s.id();
    let token = opened.token;
    let field = text_input(edit, BODY)
        .key(input_key(token, which))
        .label(label)
        .single_line()
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .grow(1.)
        .min_w(0.)
        .shrink()
        .no_focus_ring()
        .tab_index(BODY_TAB)
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(move |s| dialog_mut(s, window, token)?.edit_mut(which))
        })
        .on_input_change(move |s: &mut App, _: &mut Tx| typed(s, window, token, which));
    // The ring shows only when the keyboard brought the field its focus, so the
    // dialog opens with no field ringed.
    field_box(s)
        .focus_visible_within_ring(2., 0., p.control_ring)
        .child(field)
}

/// A value the person can't change: in a box with no fill, so it doesn't
/// read as a field to type in.
fn shown(s: &InWindow, label: &str, value: &str) -> El {
    let p = &s.palette;
    row()
        .w_full()
        .min_w(0.)
        .h(FIELD_HEIGHT)
        .center_y()
        .px(S10)
        .radius(RADIUS_CONTROL)
        .border(1., p.rule_2)
        .border_layout()
        .label(format!("{label}, {value}"))
        .child(
            words(value, BODY, p.ink_2)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
}

fn input_key(token: OpeningToken, which: Input) -> String {
    match which {
        Input::Title => key(token, "title"),
        Input::Id => key(token, "id"),
        Input::ChoiceTitle(serial) => key(token, &format!("choice-{serial}-title")),
        Input::ChoiceId(serial) => key(token, &format!("choice-{serial}-id")),
    }
}

fn remove_key(token: OpeningToken, serial: u64) -> String {
    key(token, &format!("choice-{serial}-remove"))
}

/// One choice: its title, its ID and, when it may go, its remove button.
fn choice_row(s: &InWindow, opened: &Opened, at: usize, edits: &ChoiceEdits) -> El {
    let p = &s.palette;
    let window = s.id();
    let token = opened.token;
    let serial = edits.serial;
    let form_choice = &opened.form.choices()[at];
    let id = if form_choice.fixed() {
        shown(s, &choice_label(at, ID), &form_choice.id)
    } else {
        input(
            s,
            opened,
            Input::ChoiceId(serial),
            &edits.id,
            choice_label(at, ID),
        )
    };
    let remove = opened.form.can_remove(at).then(|| {
        crate::ui::pressable(
            row()
                .key(remove_key(token, serial))
                .size(REMOVE_SIZE, REMOVE_SIZE)
                .center()
                .radius(RADIUS_CONTROL)
                .role("button")
                .label(format!("{REMOVE} {}", choice_label(at, "").trim_end()))
                .focusable(true)
                .keyboard_focus_only()
                .tab_index(BODY_TAB)
                .cursor(rune::Cursor::Pointer)
                .hover_fill(p.sheet_2)
                .focus_visible_within_ring(2., 0., p.control_ring)
                .child(icon(&icons::X, REMOVE_GLYPH, p.ink_3).a11y_hidden()),
            move |s: &mut App, tx: &mut Tx| remove_choice(s, window, token, serial, tx),
        )
    });
    row()
        .key(key(token, &format!("choice-{serial}")))
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(COLUMN_GAP)
        .child(row().w(TITLE_WIDTH).child(input(
            s,
            opened,
            Input::ChoiceTitle(serial),
            &edits.title,
            choice_label(at, TITLE),
        )))
        .child(row().w(CHOICE_ID_WIDTH).child(id))
        .child(
            row()
                .grow(1.)
                .min_w(0.)
                .justify_end()
                .pr(REMOVE_END)
                .children(remove),
        )
}

/// What the default picker and its menu call choice `at`: its title, or
/// its place while it has none.
fn choice_words(opened: &Opened, at: usize) -> String {
    let choice = &opened.form.choices()[at];
    if choice.title.trim().is_empty() {
        format!("{CHOICE} {}", at + 1)
    } else {
        choice.title.trim().to_owned()
    }
}

/// The default picker: the default choice's title and a chevron. A press,
/// or Return or Space while it holds the keyboard, opens the choices.
fn default_picker(s: &InWindow, opened: &Opened) -> El {
    let p = &s.palette;
    let token = opened.token;
    let anchor = key(token, "default");
    let shown = opened
        .form
        .default_choice()
        .filter(|at| *at < opened.form.choices().len())
        .map(|at| choice_words(opened, at))
        .unwrap_or_default();
    let menu_open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&anchor));
    crate::menu::trigger(
        field_box(s)
            .w(DEFAULT_WIDTH)
            .key(anchor)
            .role("button")
            .label(format!("{DEFAULT}, {shown}"))
            .focusable(true)
            .tab_index(BODY_TAB)
            .cursor(rune::Cursor::Pointer)
            .focus_visible_within_ring(2., 0., p.control_ring)
            .justify_between()
            .child(
                words(shown, BODY, p.ink)
                    .min_w(0.)
                    .shrink()
                    .truncate()
                    .a11y_hidden(),
            )
            .child(icon(&icons::CHEVRON_DOWN, CHEVRON, p.ink_3).a11y_hidden())
            .on_press(move |s: &mut App, tx: &mut Tx| open_defaults(s, token, tx))
            .on_key(move |s: &mut App, ev, tx| {
                let opens = matches!(&ev.key, Key::Enter)
                    || matches!(&ev.key, Key::Text(typed) if typed == " ");
                if !opens || ev.mods != Mods::default() {
                    return false;
                }
                if !tx.key_repeat() {
                    open_defaults(s, token, tx);
                }
                true
            }),
        menu_open,
    )
}

fn add_choice_button(s: &InWindow, token: OpeningToken) -> El {
    let window = s.id();
    crate::ui::pressable(
        action::button(&s.palette, ADD_CHOICE, Weight::Plain, Size::Form, true)
            .key(key(token, "add-choice"))
            .tab_index(BODY_TAB),
        move |s: &mut App, tx: &mut Tx| add_choice(s, window, token, tx),
    )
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

/// Add option, or Done when changing an option: waits until the form
/// defines an option the draft may take.
fn submit_button(s: &InWindow, token: OpeningToken, words_: &str, enabled: bool) -> FootAction {
    let p = &s.palette;
    let window = s.id();
    let (_, width) = action::draw(p, words_, Weight::Primary, Size::Form, None, BUTTON_MAX);
    let button = action::button(p, words_, Weight::Primary, Size::Form, enabled)
        .key(key(token, "submit"))
        .tab_index(BODY_TAB);
    let button = if enabled {
        crate::ui::pressable(button, move |s: &mut App, tx: &mut Tx| {
            submit(s, window, token, tx)
        })
    } else {
        button
    };
    FootAction::fixed(button, width)
}

// --- What the presses do ----------------------------------------------------------

/// Text field `which` of the dialog of opening `token` changed: the form
/// takes what it holds now. A change that reaches a dialog opened again
/// since takes nothing: its field's editor was a throwaway one.
fn typed(s: &mut App, window: WindowId, token: OpeningToken, which: Input) {
    let Some(opened) = dialog_mut(s, window, token) else {
        return;
    };
    let Some(words_) = opened.edit_mut(which).map(|edit| edit.text.clone()) else {
        return;
    };
    match which {
        Input::Title => opened.form.set_title(&words_),
        Input::Id => opened.form.set_id(&words_),
        Input::ChoiceTitle(serial) => opened
            .at(serial)
            .is_some_and(|at| opened.form.set_choice_title(at, &words_)),
        Input::ChoiceId(serial) => opened
            .at(serial)
            .is_some_and(|at| opened.form.set_choice_id(at, &words_)),
    };
}

/// Adds an empty choice to the dialog of opening `token` and gives its
/// title field the keyboard.
fn add_choice(s: &mut App, window: WindowId, token: OpeningToken, tx: &mut Tx) {
    let Some(opened) = dialog_mut(s, window, token) else {
        return;
    };
    opened.form.add_choice();
    let serial = opened.next;
    opened.next += 1;
    opened.choices.push(ChoiceEdits {
        serial,
        title: TextEdit::default(),
        id: TextEdit::default(),
    });
    crate::ui::focus(tx, input_key(token, Input::ChoiceTitle(serial)));
}

/// Removes choice `serial` from the dialog of opening `token`, and hands
/// the keyboard to the next choice's remove button, or the one before, or
/// Add choice when none is left to remove.
fn remove_choice(s: &mut App, window: WindowId, token: OpeningToken, serial: u64, tx: &mut Tx) {
    let Some(opened) = dialog_mut(s, window, token) else {
        return;
    };
    let Some(at) = opened.at(serial) else {
        return;
    };
    if !opened.form.remove_choice(at) {
        return;
    }
    opened.choices.remove(at);
    let removable = |at: usize| {
        opened
            .form
            .can_remove(at)
            .then(|| opened.choices[at].serial)
    };
    let next = (at..opened.choices.len())
        .chain((0..at).rev())
        .find_map(removable);
    let focus = match next {
        Some(serial) => remove_key(token, serial),
        None => key(token, "add-choice"),
    };
    crate::ui::focus(tx, focus);
}

/// Opens the default menu of the dialog of opening `token`.
fn open_defaults(s: &mut App, token: OpeningToken, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = dialog_mut(s, window, token) else {
        return;
    };
    let items = opened
        .choices
        .iter()
        .enumerate()
        .map(|(at, edits)| {
            let serial = edits.serial;
            crate::menu::Item::action(choice_words(opened, at), move |s: &mut App, _: &mut Tx| {
                set_default(s, window, token, serial)
            })
        })
        .collect::<Vec<_>>();
    if items.is_empty() {
        return;
    }
    let checked = opened.form.default_choice();
    crate::menu::Opened::new(key(token, "default"), DEFAULT, items)
        .checked(checked)
        .highlight_checked()
        .align_start()
        .show(s, tx);
}

/// Makes choice `serial` the default in the dialog of opening `token`. A
/// pick from the menu of a dialog opened again since changes nothing.
fn set_default(s: &mut App, window: WindowId, token: OpeningToken, serial: u64) {
    if let Some(opened) = dialog_mut(s, window, token)
        && let Some(at) = opened.at(serial)
    {
        opened.form.set_default(at);
    }
}

/// Adds the option the dialog of opening `token` defines to that editor's
/// draft, or changes the option it was opened for, and closes the dialog.
/// Nothing changes when the dialog or the editor was opened again since,
/// when the editor's options changed since the dialog opened, or when the
/// form doesn't define an option the draft may take.
fn submit(s: &mut App, window: WindowId, token: OpeningToken, tx: &mut Tx) {
    let Some(opened) = dialog_mut(s, window, token) else {
        return;
    };
    let (form, revision) = (opened.form.clone(), opened.revision);
    let Some(editor) = held_mut(s, window, token) else {
        return;
    };
    let options: &mut Options = &mut editor.options;
    if options.revision() != revision || options.apply(&form).is_err() {
        return;
    }
    crate::dialog::close_now(s, tx);
}

// --- Presses as they would arrive from what was drawn, for tests -------------------

#[cfg(test)]
pub(super) fn typed_as_drawn(s: &mut App, window: WindowId, token: OpeningToken, which: Input) {
    typed(s, window, token, which);
}

#[cfg(test)]
pub(super) fn add_choice_as_drawn(s: &mut App, window: WindowId, token: OpeningToken, tx: &mut Tx) {
    add_choice(s, window, token, tx);
}

#[cfg(test)]
pub(super) fn remove_choice_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    serial: u64,
    tx: &mut Tx,
) {
    remove_choice(s, window, token, serial, tx);
}

#[cfg(test)]
pub(super) fn open_defaults_as_drawn(s: &mut App, token: OpeningToken, tx: &mut Tx) {
    open_defaults(s, token, tx);
}

#[cfg(test)]
pub(super) fn set_default_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    serial: u64,
) {
    set_default(s, window, token, serial);
}

#[cfg(test)]
pub(super) fn submit_as_drawn(s: &mut App, window: WindowId, token: OpeningToken, tx: &mut Tx) {
    submit(s, window, token, tx);
}
