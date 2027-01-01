//! The secret sheet's word fields: a set number of masked fields for words
//! the person types or pastes, such as a vault's recovery words. What is
//! typed is never shown, saved or logged. It leaves only as one buffer that
//! is wiped when dropped, for the program that asked for it, and the fields
//! are wiped as it leaves and whenever they go.
//!
//! Also the grid that shows words the other way, once, for the person to
//! write down ([`shown_grid`]).

use alfonso_core::setup::inputs::RecoveryWords;
use alfonso_core::sign_ins::words::HIDDEN_VALUE;
use alfonso_core::wire::sealed::SecretText;
use rune::{El, KeyEvent, TextEdit, TextStyle, Tx, col, el, row, text, text_input};

use crate::panes::LINE_HEIGHT;
use crate::state::App;
use crate::ui::scale::{META, RADIUS_CARD, S6, S8, S12};
use crate::ui::{MEDIUM, REGULAR, label};

#[derive(Default)]
pub(crate) struct SecretWords {
    fields: Vec<TextEdit>,
}

/// Wipes what `edit` holds and leaves it empty and masked.
pub(crate) fn wipe(edit: &mut TextEdit) {
    drop(SecretText::new(std::mem::take(&mut edit.text)));
    *edit = TextEdit::default().secure();
}

impl SecretWords {
    /// Makes room for `count` words, wiping what was typed for another
    /// request.
    pub(crate) fn ready(&mut self, count: usize) {
        if self.fields.len() != count {
            self.clear();
            self.fields = (0..count).map(|_| TextEdit::default().secure()).collect();
        }
    }

    /// Wipes every field.
    pub(crate) fn clear(&mut self) {
        self.fields.iter_mut().for_each(wipe);
    }

    /// How many fields there are.
    pub(crate) fn len(&self) -> usize {
        self.fields.len()
    }

    /// How many words the fields hold, wherever they were typed.
    pub(crate) fn typed(&self) -> usize {
        self.fields
            .iter()
            .map(|edit| edit.text.split_whitespace().count())
            .sum()
    }

    /// Takes the words out, joined, and wipes the fields.
    pub(crate) fn take(&mut self) -> RecoveryWords {
        let words = self.joined();
        self.clear();
        words
    }

    /// The words, joined, leaving them in the fields.
    pub(crate) fn joined(&self) -> RecoveryWords {
        RecoveryWords::from_fields(self.fields.iter().map(|edit| edit.text.as_str()))
    }

    /// Find a field to mark without returning its words to the page.
    pub(crate) fn first_marked(&self, marked: impl Fn(&str) -> bool) -> Option<usize> {
        self.fields.iter().position(|field| marked(&field.text))
    }

    /// The field for word `at`, as its editor changes it.
    pub(crate) fn field(&mut self, at: usize) -> &mut TextEdit {
        if at >= self.fields.len() {
            self.fields
                .resize_with(at + 1, || TextEdit::default().secure());
        }
        &mut self.fields[at]
    }
}

impl Drop for SecretWords {
    fn drop(&mut self) {
        self.clear();
    }
}

/// The key of word field `at` under `prefix`.
pub(crate) fn field_key(prefix: &str, at: usize) -> String {
    format!("{prefix}-{at}")
}

/// The fields, four to a row, numbered from 1. `access` finds the field an
/// edit goes to; `key` takes a key pressed in a field first.
pub(crate) fn grid(
    s: &App,
    words: &SecretWords,
    prefix: &'static str,
    access: impl Fn(&mut App, usize) -> &mut TextEdit + Clone + 'static,
    key: impl Fn(&mut App, &KeyEvent, &mut Tx) -> bool + Clone + 'static,
) -> El {
    fields(
        s,
        words,
        prefix,
        access,
        key,
        None::<Marks<fn(&mut App, usize, bool)>>,
    )
}

/// How a grid marks a field whose word isn't one a key is written in.
pub(crate) struct Marks<'a, F> {
    /// Whether field `at`, holding `text`, is marked.
    pub(crate) marked: &'a dyn Fn(usize, &str) -> bool,
    /// What a screen reader says of a marked field.
    pub(crate) spoken: &'static str,
    /// Told when field `at` takes the keyboard (`true`) or loses it, since
    /// a word still being typed isn't judged yet.
    pub(crate) focus: F,
}

/// [`grid`], with the fields `marks` names drawn in the danger colour.
pub(crate) fn marked_grid<F: Fn(&mut App, usize, bool) + Clone + 'static>(
    s: &App,
    words: &SecretWords,
    prefix: &'static str,
    access: impl Fn(&mut App, usize) -> &mut TextEdit + Clone + 'static,
    key: impl Fn(&mut App, &KeyEvent, &mut Tx) -> bool + Clone + 'static,
    marks: Marks<'_, F>,
) -> El {
    fields(s, words, prefix, access, key, Some(marks))
}

fn fields<F: Fn(&mut App, usize, bool) + Clone + 'static>(
    s: &App,
    words: &SecretWords,
    prefix: &'static str,
    access: impl Fn(&mut App, usize) -> &mut TextEdit + Clone + 'static,
    key: impl Fn(&mut App, &KeyEvent, &mut Tx) -> bool + Clone + 'static,
    marks: Option<Marks<'_, F>>,
) -> El {
    let p = &s.palette;
    let count = words.fields.len();
    let columns = 4;
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .children((0..count.div_ceil(columns)).map(|line| {
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .children((0..columns).map(|column| {
                    let at = line * columns + column;
                    if at >= count {
                        return rune::el().grow(1.).w(0.);
                    }
                    let access = access.clone();
                    let key = key.clone();
                    let number = at + 1;
                    let marked = marks
                        .as_ref()
                        .is_some_and(|marks| (marks.marked)(at, &words.fields[at].text));
                    let mut field = text_input(
                        &words.fields[at],
                        TextStyle::new(13., MEDIUM).lh(13. * LINE_HEIGHT),
                    )
                    .key(field_key(prefix, at))
                    .label(format!("Word {number}"))
                    .single_line()
                    .secure()
                    .a11y_value(HIDDEN_VALUE)
                    .color(p.ink_2)
                    .caret(p.ink, p.text_selection)
                    .grow(1.)
                    .min_w(0.)
                    .no_focus_ring()
                    .on_edit(move |s: &mut App| access(s, at))
                    .on_input_key(move |s: &mut App, event, tx| key(s, event, tx));
                    if let Some(marks) = &marks {
                        let focus = marks.focus.clone();
                        field =
                            field.chain_on_focus_change(move |s: &mut App, on, _| focus(s, at, on));
                        if marked {
                            field = field.invalid(true).description(marks.spoken);
                        }
                    }
                    row()
                        .grow(1.)
                        .w(0.)
                        .min_w(0.)
                        .h(30.)
                        .px(S8)
                        .gap(S6)
                        .center_y()
                        .radius(6.)
                        .fill(p.sheet)
                        .border(1., if marked { p.danger } else { p.control_rule })
                        .border_layout()
                        .focus_visible_within_ring(2., 0., p.control_ring)
                        .child(
                            label(number.to_string(), 11., REGULAR, p.ink_3)
                                .w(16.)
                                .a11y_hidden(),
                        )
                        .child(field)
                }))
        }))
}

/// How many columns a grid of words has.
const COLUMNS: usize = 4;

/// A word to be copied by hand is set larger than the words around it, so
/// each letter reads clearly while it is written down.
const SHOWN_WORD_SIZE: f32 = 14.;
const SHOWN_WORD: TextStyle =
    TextStyle::new(SHOWN_WORD_SIZE, MEDIUM).lh(SHOWN_WORD_SIZE * LINE_HEIGHT);

/// Room for a word's number, two digits wide, so the words line up.
const NUMBER_WIDTH: f32 = 18.;

/// Words shown once to be written down by hand, such as a new recovery
/// key's: numbered from 1, read down each of four columns. They can't be
/// selected or copied, because they belong on paper only. `words` borrows
/// from the one buffer that holds them, which wipes them when it goes.
/// `key` names the grid, and each word's key follows from it
/// ([`field_key`]).
pub(crate) fn shown_grid<'a>(
    s: &App,
    key: &'static str,
    spoken: &str,
    words: impl Iterator<Item = &'a str>,
) -> El {
    let p = &s.palette;
    let words: Vec<&str> = words.collect();
    let lines = words.len().div_ceil(COLUMNS);
    col()
        .key(key)
        .role("list")
        .label(spoken)
        .w_full()
        .min_w(0.)
        .gap(S8)
        .padding(S12)
        .radius(RADIUS_CARD)
        .fill(p.sheet_2)
        .children((0..lines).map(|line| {
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .children((0..COLUMNS).map(|column| {
                    let at = column * lines + line;
                    let Some(word) = words.get(at) else {
                        return el().grow(1.).w(0.);
                    };
                    let number = at + 1;
                    row()
                        .key(field_key(key, at))
                        .role("listitem")
                        .label(format!("{number} {word}"))
                        .grow(1.)
                        .w(0.)
                        .min_w(0.)
                        .gap(S8)
                        .center_y()
                        .child(
                            text(number.to_string())
                                .font(META)
                                .color(p.ink_3)
                                .w(NUMBER_WIDTH)
                                .nowrap()
                                .selectable(false)
                                .a11y_hidden(),
                        )
                        .child(
                            text(*word)
                                .font(SHOWN_WORD)
                                .color(p.ink)
                                .nowrap()
                                .selectable(false)
                                .a11y_hidden(),
                        )
                }))
        }))
}
