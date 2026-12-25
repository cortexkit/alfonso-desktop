//! A field for a 12-digit approval code, drawn as three groups of four digit
//! cells.
//!
//! One text field takes the typing, so the keyboard, pasting and a screen
//! reader all meet a single field ("Code, 12 digits") with its value; the
//! field itself is drawn clear over the cells, which show its digits. It
//! keeps only digits, at most twelve, and fills the cells in order: typing
//! fills the next cell, Backspace empties the last one filled, and a pasted
//! code fills every cell whatever separators it came with.

use rune::{
    ClipboardContent, Color, El, InputMode, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, row,
    text_input,
};

use crate::dialog::BODY_TAB;
use crate::panes::room_list::words;
use crate::state::{App, WindowId};
use crate::ui::scale::S6;
use crate::ui::{REGULAR, SEMIBOLD};

/// How many digits the code has.
pub(crate) const DIGITS: usize = 12;

/// How many cells stand together before a gap.
const GROUP: usize = 4;

/// What a screen reader calls the field.
pub(crate) const LABEL: &str = "Code, 12 digits";

const CELL_WIDTH: f32 = 28.;
const CELL_HEIGHT: f32 = 36.;

/// The digits of `typed`, no more than the field holds.
pub(crate) fn digits(typed: &str) -> String {
    typed
        .chars()
        .filter(char::is_ascii_digit)
        .take(DIGITS)
        .collect()
}

/// Puts `next` in the field, with the caret after it, if it changes it.
fn set(edit: &mut TextEdit, next: String) {
    if edit.text != next {
        edit.replace_text(next);
    }
}

/// Draws the field for `edit` in the window `window`, which `access`
/// reaches there for the field's own edits. `key` names the field; `on_key`
/// sees each key first and returns true for one it takes, such as Return
/// sending the answer.
pub(crate) fn code_entry(
    s: &App,
    key: &'static str,
    edit: &TextEdit,
    window: WindowId,
    access: fn(&mut App, WindowId) -> &mut TextEdit,
    on_key: fn(&mut App, &KeyEvent, &mut Tx) -> bool,
) -> El {
    let p = &s.palette;
    let filled: Vec<char> = edit.text.chars().collect();
    // The next cell to fill is marked, so it is plain where typing goes.
    let next = Some(filled.len()).filter(|at| *at < DIGITS);
    let cell = |at: usize| {
        let digit = filled.get(at).map(char::to_string);
        let ready = next == Some(at);
        col()
            .size(CELL_WIDTH, CELL_HEIGHT)
            .center()
            .radius(6.)
            .fill(p.sheet)
            .border(
                if ready { 2. } else { 1. },
                if ready { p.picked_rule } else { p.rule_2 },
            )
            .border_layout()
            .children(digit.map(|digit| words(digit, 18., SEMIBOLD, p.ink)))
    };
    let cells = row()
        .gap(14.)
        .a11y_hidden()
        .children((0..DIGITS / GROUP).map(|group| {
            row()
                .gap(S6)
                .children((group * GROUP..(group + 1) * GROUP).map(cell))
        }));
    let field = text_input(edit, TextStyle::new(14., REGULAR))
        .key(key)
        .label(LABEL)
        .single_line()
        .input_mode(InputMode::Numeric)
        // The cells show the digits, so the field's own text and caret are
        // drawn clear.
        .color(Color::TRANSPARENT)
        .caret(Color::TRANSPARENT, Color::TRANSPARENT)
        .absolute(0., 0.)
        .w_full()
        .h_full()
        .tab_index(BODY_TAB)
        .autofocus()
        .no_focus_ring()
        .on_edit(move |s: &mut App| access(s, window))
        .on_input_key(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
            on_key(s, ev, tx) || typed(access(s, window), ev)
        })
        .on_input_paste(move |s: &mut App, content: &ClipboardContent, _: &mut Tx| {
            pasted(access(s, window), content.text());
            true
        })
        // Whatever reaches the field another way, such as an input method,
        // is cut back to its digits.
        .on_input_change(move |s: &mut App, _: &mut Tx| {
            let edit = access(s, window);
            let next = digits(&edit.text);
            set(edit, next);
        })
        // The cells fill in order, so the caret stays after the last digit.
        .on_input_selection(move |s: &mut App, _: &mut Tx| {
            let edit = access(s, window);
            let end = edit.text.len();
            if edit.anchor != end || edit.focus != end {
                edit.set_caret(end);
            }
        });
    row().child(cells).child(field)
}

/// Takes a key the field holds: a digit fills the next cell, Backspace
/// empties the last one filled, and other text is dropped. Keys with Command
/// or Control, such as pasting, go to the field as usual.
fn typed(edit: &mut TextEdit, ev: &KeyEvent) -> bool {
    let Mods {
        cmd,
        alt,
        ctrl,
        logo,
        ..
    } = ev.mods;
    if cmd || alt || ctrl || logo {
        return false;
    }
    match &ev.key {
        Key::Text(text) => {
            let next = digits(&format!("{}{text}", edit.text));
            set(edit, next);
            true
        }
        Key::Backspace => {
            let mut next = edit.text.clone();
            next.pop();
            set(edit, next);
            true
        }
        // There is no caret to move between cells, and nothing after it to
        // delete.
        Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End | Key::Delete => true,
        _ => false,
    }
}

/// A pasted whole code fills every cell; a shorter run of digits fills the
/// cells after those already filled.
fn pasted(edit: &mut TextEdit, text: &str) {
    let digits_pasted: String = text.chars().filter(char::is_ascii_digit).collect();
    let next = if digits_pasted.len() >= DIGITS {
        digits(&digits_pasted)
    } else {
        digits(&format!("{}{digits_pasted}", edit.text))
    };
    set(edit, next);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: Key) -> KeyEvent {
        KeyEvent {
            key,
            mods: Mods::default(),
        }
    }

    #[test]
    fn the_field_keeps_twelve_digits_in_order() {
        let mut edit = TextEdit::new("");
        assert!(typed(&mut edit, &key(Key::Text("12a-3".into()))));
        assert_eq!(edit.text, "123");
        assert!(typed(&mut edit, &key(Key::Backspace)));
        assert_eq!(edit.text, "12");
        pasted(&mut edit, "34");
        assert_eq!(edit.text, "1234");
        pasted(&mut edit, "6130-8098-6999");
        assert_eq!(edit.text, "613080986999", "a whole code replaces the cells");
        assert!(typed(&mut edit, &key(Key::Text("5".into()))));
        assert_eq!(edit.text, "613080986999", "no thirteenth digit");
        assert!(!typed(&mut edit, &key(Key::Enter)));
    }
}
