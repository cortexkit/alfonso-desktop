//! The editor's Overview tab: the persona's title, name, summary and what
//! it builds on, then where a copy comes from or a note for a new persona,
//! as the core draft (`alfonso_core::panes::persona_editor::draft`) holds
//! and allows them.
//!
//! A field the person may change is a text field, or for Builds on a
//! picker; one they can't is drawn as a read-only value in a quieter box. A
//! value the app doesn't know shows a dash.

use alfonso_core::panes::persona_authoring::OpeningToken;
use alfonso_core::panes::persona_editor::UNKNOWN;
use alfonso_core::panes::persona_editor::draft::{BUILDS_ON, Field, availability, builds_on_words};
use alfonso_core::panes::persona_editor::{COPIED_FROM, NONE, renewals};
use alfonso_core::wire::persona_authoring::private::BaseUpdate;
use alfonso_core::wire::persona_authoring::{Base, ExactVersion};
use rune::{El, Key, Mods, TextStyle, Tx, col, row, text, text_input};

use super::{Opened, held_mut};
use crate::dialog::BODY_TAB;
use crate::icons;
use crate::panes::catalog::personas::base_title;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{BODY, RADIUS_CONTROL, S10, TITLE};
use crate::ui::{REGULAR, icon};

/// The room each field's label takes before its field, the field's height and
/// the room between fields.
const LABEL_COLUMN: f32 = 122.;
const FIELD_HEIGHT: f32 = 31.;
const FIELD_GAP: f32 = 18.;
/// Room above a field's label, which sets it half as far below the middle of
/// its field.
const LABEL_NUDGE: f32 = 3.;
/// The room above the first field, under the tabs.
const FIELDS_ABOVE: f32 = 36.;
/// The sentence under Builds on and the note under a copy's source.
const NOTE_SIZE: f32 = 12.5;
const NOTE_LINE: f32 = 16.;
const NOTE: TextStyle = TextStyle::new(NOTE_SIZE, REGULAR).lh(NOTE_LINE);
/// The sentence under Builds on: the room above it, and the room it takes
/// whether it is there or not, so what follows keeps its place either way.
const AVAILABILITY_ABOVE: f32 = 5.;
const AVAILABILITY_ROOM: f32 = AVAILABILITY_ABOVE + NOTE_LINE;
/// The room above the line naming a copy's source, and above the note at
/// the foot of a new persona.
const SOURCE_ABOVE: f32 = 22.;
const FOOT_ABOVE: f32 = 24.;
/// The room between a copy's source and the note under it.
const SOURCE_NOTE_ABOVE: f32 = 5.;
/// The chevron at the end of the Builds on picker.
const CHEVRON: f32 = 13.;

/// The key of field `field` of opening `token`.
fn field_key(token: OpeningToken, field: Field) -> String {
    format!("persona-editor-{}-{}", token.0, field.words())
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> El {
    let p = &s.palette;
    let draft = &opened.draft;
    let fields = col().w_full().min_w(0.).gap(FIELD_GAP).children(
        Field::ALL.map(|field| labelled(s, field.words(), control(s, opened, field), false)),
    );
    let availability = col().w_full().min_w(0.).h(AVAILABILITY_ROOM).children(
        availability(draft.builds_on()).map(|sentence| {
            row()
                .w_full()
                .min_w(0.)
                .pt(AVAILABILITY_ABOVE)
                .pl(LABEL_COLUMN)
                .child(note(s, sentence))
        }),
    );
    let source = draft.copied().map(|copied| {
        col()
            .w_full()
            .min_w(0.)
            .pt(SOURCE_ABOVE)
            .gap(SOURCE_NOTE_ABOVE)
            .child(labelled(
                s,
                COPIED_FROM,
                words(copied.words(), BODY, p.ink)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
                true,
            ))
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .pl(LABEL_COLUMN)
                    .child(note(s, &copied.note())),
            )
    });
    let unread = super::unread(s, opened)
        .map(|unread| row().w_full().min_w(0.).pt(FOOT_ABOVE).child(unread));
    let foot = draft.note().map(|foot| {
        row()
            .w_full()
            .min_w(0.)
            .pt(FOOT_ABOVE)
            .child(words(foot, BODY, p.ink_3).min_w(0.).shrink().wrap())
    });
    col()
        .w_full()
        .min_w(0.)
        .pt(FIELDS_ABOVE)
        .child(fields)
        .child(availability)
        .children(source)
        .children(unread)
        .children(foot)
}

/// A row of the Overview: `label` in its column, then `control`. A field's
/// control speaks its own label; `spoken` lets a screen reader hear the
/// label of a row whose control is only words.
fn labelled(s: &InWindow, label: &str, control: El, spoken: bool) -> El {
    let label = text(label.to_owned()).font(TITLE).color(s.palette.ink);
    let (label, nudge) = if spoken {
        (label, 0.)
    } else {
        (label.a11y_hidden(), LABEL_NUDGE)
    };
    row()
        .w_full()
        .min_w(0.)
        .center_y()
        .child(
            // The label's own box keeps to its words, so nothing measured of
            // it runs into the field beside it.
            row().w(LABEL_COLUMN).pt(nudge).child(label),
        )
        .child(control.grow(1.).min_w(0.).shrink())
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
    match (field, opened.edits.get(field)) {
        (Field::BuildsOn, _) if editable => picker(s, token, builds_on_words(draft.builds_on())),
        (Field::BuildsOn, _) => fixed_base(s, opened),
        (_, Some(edit)) if editable => text_field(s, token, field, edit),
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
fn text_field(s: &InWindow, token: OpeningToken, field: Field, edit: &rune::TextEdit) -> El {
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

/// What a persona whose base can't change builds on. While a newer version
/// of that base waits or was taken, the base is named with its version, and a
/// button beside it takes the newer one or goes back.
fn fixed_base(s: &InWindow, opened: &Opened) -> El {
    let draft = &opened.draft;
    let offered = offered(opened);
    let title = match draft.builds_on() {
        Some(Some(Base::Catalog(name))) => base_title(s, name),
        _ => None,
    };
    let words = renewals::builds_on_words(draft, offered, title)
        .unwrap_or_else(|| builds_on_words(draft.builds_on()));
    let value = read_only(s, Field::BuildsOn, &words);
    let Some(step) = base_step(opened) else {
        return value;
    };
    let label = match &step {
        BaseStep::Take(to) => renewals::use_words(to),
        BaseStep::Keep(left) => renewals::keep_words(left),
    };
    let (window, token) = (s.id(), opened.token());
    row()
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S10)
        .child(value.grow(1.).shrink())
        .child(crate::ui::pressable(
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
fn picker(s: &InWindow, token: OpeningToken, shown: String) -> El {
    let p = &s.palette;
    let key = field_key(token, Field::BuildsOn);
    let menu_open = s
        .window()
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&key));
    crate::menu::trigger(
        field_box(s)
            .key(key)
            .role("button")
            .label(format!("{BUILDS_ON}, {shown}"))
            .focusable(true)
            .tab_index(BODY_TAB)
            .cursor(rune::Cursor::Pointer)
            .focus_visible_within_ring(2., 0., p.control_ring)
            .justify_between()
            .child(words(shown, BODY, p.ink).min_w(0.).shrink().truncate())
            .child(icon(&icons::CHEVRON_DOWN, CHEVRON, p.ink_3).a11y_hidden())
            .on_press(move |s: &mut App, tx: &mut Tx| open_bases(s, token, tx))
            .on_key(move |s: &mut App, ev, tx| {
                let opens = matches!(&ev.key, Key::Enter)
                    || matches!(&ev.key, Key::Text(typed) if typed == " ");
                if !opens || ev.mods != Mods::default() {
                    return false;
                }
                if !tx.key_repeat() {
                    open_bases(s, token, tx);
                }
                true
            }),
        menu_open,
    )
}

/// The words of a base choice in the picker.
fn choice_words(base: Option<&Base>) -> String {
    match base {
        None => NONE.into(),
        Some(_) => builds_on_words(Some(base)),
    }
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
                choice_words(base.as_ref()),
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
