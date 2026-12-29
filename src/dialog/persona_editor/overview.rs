//! The Persona fields and the Advanced control for what the persona builds on.
//!
//! A field the person may change is a text field, or for Builds on a
//! picker; one they can't is drawn as a read-only value in a quieter box. A
//! value the app doesn't know shows a dash.

use alfonso_core::panes::persona_authoring::OpeningToken;
use alfonso_core::panes::persona_editor::UNKNOWN;
use alfonso_core::panes::persona_editor::draft::{BUILDS_ON, Field, availability, builds_on_words};
use alfonso_core::panes::persona_editor::{FONSO_BASE, FONSO_BASE_PACKAGE, renewals};
use alfonso_core::wire::persona_authoring::private::BaseUpdate;
use alfonso_core::wire::persona_authoring::{Base, ExactVersion};
use rune::{El, TextStyle, Tx, col, row, text, text_input};

use super::{Opened, held_mut};
use crate::dialog::BODY_TAB;
use crate::panes::catalog::personas::base_title;
use crate::state::{App, InWindow, WindowId};
use crate::ui::REGULAR;
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{BODY, RADIUS_CONTROL, S4, S10, TITLE};

/// Single-line fields have the same height whether editable or showing a dash.
const FIELD_HEIGHT: f32 = 31.;
const FIELD_GAP: f32 = 12.;
/// The sentence under Builds on and the note under the copy’s instructions.
const NOTE_SIZE: f32 = 12.5;
const NOTE_LINE: f32 = 16.;
const NOTE: TextStyle = TextStyle::new(NOTE_SIZE, REGULAR).lh(NOTE_LINE);

/// The key of field `field` of opening `token`.
fn field_key(token: OpeningToken, field: Field) -> String {
    format!("persona-editor-{}-{}", token.0, field.words())
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> El {
    col()
        .w_full()
        .min_w(0.)
        .gap(FIELD_GAP)
        .children([Field::Title, Field::Summary].map(|field| {
            col()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .child(words(field.words(), TITLE, s.palette.ink).a11y_hidden())
                .child(control(s, opened, field))
                .children(super::field_problem(s, opened, field))
        }))
        .child(crate::dialog::persona_instructions::plain(s, opened))
        .children(opened.draft.copied().map(|copied| note(s, &copied.note())))
}

pub(super) fn base(s: &InWindow, opened: &Opened) -> El {
    let resolved = base_words(s, opened.draft.builds_on());
    let update = offered(opened);
    let shown =
        renewals::builds_on_words(&opened.draft, update, Some(&resolved)).unwrap_or(resolved);
    let change = if opened.draft.editable(Field::BuildsOn) {
        Some(picker(s, opened.token(), &shown))
    } else {
        update_button(s, opened)
    };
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
                .child(words(BUILDS_ON, TITLE, s.palette.ink).role("heading"))
                .child(note(s, &shown))
                .children(availability(opened.draft.builds_on()).map(|sentence| note(s, sentence)))
                .children(super::field_problem(s, opened, Field::BuildsOn)),
        )
        .children(change)
}

pub(in crate::dialog) fn base_words(s: &InWindow, base: Option<Option<&Base>>) -> String {
    match base {
        Some(Some(Base::Catalog(name))) if name.as_str() == FONSO_BASE_PACKAGE => FONSO_BASE.into(),
        Some(Some(Base::Catalog(name))) => base_title(s, name)
            .map(str::to_owned)
            .unwrap_or_else(|| builds_on_words(base)),
        _ => builds_on_words(base),
    }
}

fn words(words: impl Into<String>, style: TextStyle, color: rune::Color) -> El {
    text(words.into()).font(style).color(color)
}

/// A quiet sentence that wraps.
fn note(s: &InWindow, sentence: &str) -> El {
    words(sentence, NOTE, s.palette.ink_3)
        .min_w(0.)
        .shrink()
        .wrap()
}

/// What stands for `field` beside its label: a text field or picker the
/// person can change, or a read-only value.
fn control(s: &InWindow, opened: &Opened, field: Field) -> El {
    let draft = &opened.draft;
    let token = opened.token();
    let editable = draft.editable(field);
    match opened.edits.get(field) {
        Some(edit) if editable => text_field(s, token, field, edit, draft.copied().is_some()),
        _ => read_only(s, field, draft.text(field).unwrap_or(UNKNOWN)),
    }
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

/// A text field the person types in.
fn text_field(
    s: &InWindow,
    token: OpeningToken,
    field: Field,
    edit: &rune::TextEdit,
    copy: bool,
) -> El {
    let p = &s.palette;
    let window = s.id();
    let input = text_input(edit, BODY)
        .key(field_key(token, field))
        .label(field.words())
        .single_line()
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .grow(1.)
        .min_w(0.)
        .shrink()
        .no_focus_ring()
        .tab_index(BODY_TAB)
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(move |s| held_mut(s, window, token)?.edits.get_mut(field))
        })
        .on_input_change(move |s: &mut App, _: &mut Tx| edited(s, window, token, field));
    let input = if copy && field == Field::Title {
        input.autofocus()
    } else {
        input
    };
    field_box(s)
        .focus_within_ring(2., 0., p.control_ring)
        .child(input)
}

/// What the person sees of a field they can't change: its value in a box
/// with no fill, so it doesn't read as a field to type in.
fn read_only(s: &InWindow, field: Field, value: &str) -> El {
    let p = &s.palette;
    let spoken = if value == UNKNOWN {
        format!("{}, not known", field.words())
    } else {
        format!("{}, {value}", field.words())
    };
    row()
        .w_full()
        .min_w(0.)
        .h(FIELD_HEIGHT)
        .center_y()
        .px(S10)
        .radius(RADIUS_CONTROL)
        .border(1., p.rule_2)
        .border_layout()
        .label(spoken)
        .child(
            words(value, BODY, p.ink_2)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
}

/// The key of the button beside the base, which takes its newer version and
/// then goes back. Both share it, so a keyboard on the one is on the other.
pub(in crate::dialog) fn use_key(token: OpeningToken) -> String {
    format!("persona-editor-{}-use-base", token.0)
}

/// The update of its base the persona's edit can still take, as the list
/// this editor read says it of the version edited.
fn offered(opened: &Opened) -> Option<&BaseUpdate> {
    let slot = opened.opening.selection()?;
    let rows = opened.opening.list()?.rows();
    let row = rows.iter().find(|row| row.slot() == slot)?;
    renewals::waiting(row).filter(|update| opened.draft.may_take(update))
}

/// What the button beside the base does.
#[derive(Clone, PartialEq, Eq)]
enum BaseStep {
    /// Builds the draft on this newer version.
    Take(ExactVersion),
    /// Puts it back on this one, which the persona was saved with.
    Keep(ExactVersion),
}

/// The step the button offers now: back, once a newer version was taken, and
/// otherwise the newer version that waits.
fn base_step(opened: &Opened) -> Option<BaseStep> {
    match opened.draft.left_base() {
        Some(left) => Some(BaseStep::Keep(left.clone())),
        None => offered(opened).map(|update| BaseStep::Take(update.to.clone())),
    }
}

/// Takes the newer base or goes back, when the service offered an update.
fn update_button(s: &InWindow, opened: &Opened) -> Option<El> {
    let step = base_step(opened)?;
    let label = match &step {
        BaseStep::Take(to) => renewals::use_words(to),
        BaseStep::Keep(left) => renewals::keep_words(left),
    };
    let (window, token) = (s.id(), opened.token());
    Some(crate::ui::pressable(
        action::button(&s.palette, &label, Weight::Plain, Size::Form, true)
            .key(use_key(token))
            .tab_index(BODY_TAB),
        move |s: &mut App, _: &mut Tx| change_base(s, window, token, &step),
    ))
}

/// Does `step` in the draft of opening `token`, when it is still what the
/// button offers: one drawn before the draft or the list moved on does nothing.
fn change_base(s: &mut App, window: WindowId, token: OpeningToken, step: &BaseStep) {
    let Some(opened) = held_mut(s, window, token) else {
        return;
    };
    if base_step(opened).as_ref() != Some(step) {
        return;
    }
    if matches!(step, BaseStep::Keep(_)) {
        opened.draft.keep_base();
    } else if let Some(update) = offered(opened).cloned() {
        opened.draft.take_base(&update);
    }
}

/// The Builds on picker: what the persona builds on now and a chevron. A
/// press, or Return or Space while it holds the keyboard, opens the
/// choices.
fn picker(s: &InWindow, token: OpeningToken, shown: &str) -> El {
    let p = &s.palette;
    let key = field_key(token, Field::BuildsOn);
    let menu_open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&key));
    crate::menu::trigger(
        crate::ui::pressable(
            action::button(p, "Change…", Weight::Plain, Size::Form, true)
                .key(key)
                .label(format!(
                    "Change what this persona builds on, currently {shown}"
                ))
                .tab_index(BODY_TAB),
            move |s: &mut App, tx: &mut Tx| open_bases(s, token, tx),
        ),
        menu_open,
    )
}

/// Opens the Builds on choices of opening `token`, when it is still the
/// editor open in the window and its base may change.
fn open_bases(s: &mut App, token: OpeningToken, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(opened) = held_mut(s, window, token) else {
        return;
    };
    let choices = opened.draft.base_choices();
    if choices.is_empty() {
        return;
    }
    let held = opened.draft.builds_on();
    let checked = choices.iter().position(|base| Some(base.as_ref()) == held);
    let items = choices
        .into_iter()
        .map(|base| {
            crate::menu::Item::action(
                builds_on_words(Some(base.as_ref())),
                move |s: &mut App, _: &mut Tx| {
                    pick_base(s, window, token, base);
                },
            )
        })
        .collect();
    crate::menu::Opened::new(field_key(token, Field::BuildsOn), BUILDS_ON, items)
        .checked(checked)
        .highlight_checked()
        .align_start()
        .show(s, tx);
}

/// Builds the draft of opening `token` in window `window` on `base`. A
/// choice from the menu of an editor that has since closed, or been
/// opened again, changes nothing.
fn pick_base(s: &mut App, window: WindowId, token: OpeningToken, base: Option<Base>) {
    if let Some(opened) = held_mut(s, window, token) {
        opened.draft.set_builds_on(base);
    }
}

/// Text field `field` of opening `token` changed: the draft takes what it
/// holds now. A change that reaches an editor opened again since takes
/// nothing: its field's editor was a throwaway one.
fn edited(s: &mut App, window: WindowId, token: OpeningToken, field: Field) {
    let Some(opened) = held_mut(s, window, token) else {
        return;
    };
    let Some(typed) = opened.edits.get(field).map(|edit| edit.text.clone()) else {
        return;
    };
    opened.draft.set_text(field, &typed);
}

/// Hands text field `field`'s change to the editor as a change made while
/// opening `token` was drawn would arrive.
#[cfg(test)]
pub(super) fn edited_as_drawn(s: &mut App, window: WindowId, token: OpeningToken, field: Field) {
    edited(s, window, token, field);
}

/// Picks `base` from the Builds on menu as a pick from the menu opened for
/// opening `token` would arrive.
#[cfg(test)]
pub(super) fn pick_base_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    base: Option<Base>,
) {
    pick_base(s, window, token, base);
}

/// Opens the Builds on menu as a press on the picker drawn for opening
/// `token` would.
#[cfg(test)]
pub(super) fn open_bases_as_drawn(s: &mut App, token: OpeningToken, tx: &mut Tx) {
    open_bases(s, token, tx);
}
