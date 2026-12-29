use super::*;
use rune::{Key, KeyEvent, Mods};

fn key(edit: &mut TextEdit, key: Key) {
    edit.key(
        &KeyEvent {
            key,
            mods: Mods::default(),
        },
        None,
    );
    group_digits(edit);
}

#[test]
fn settings_decimal_comma_does_not_inherit_automatic_grouping_on_paste_or_undo() {
    let mut edit = TextEdit::default();
    for expected in ["6", "60", "600", "6,000", "60,000", "600,000", "6,000,000"] {
        let digit = if edit.text.is_empty() { "6" } else { "0" };
        key(&mut edit, Key::Text(digit.into()));
        assert_eq!(edit.display_plain(), expected);
        assert!(!edit.text.contains(','));
    }
    edit.set_selection(0, edit.text.len());
    edit.paste("0,35");
    group_digits(&mut edit);
    assert_eq!(edit.display_plain(), "0,35");
    assert_eq!(
        alfonso_core::typed_number::normalize(&edit.text).as_deref(),
        Some("0.35")
    );
    edit.undo();
    group_digits(&mut edit);
    assert_eq!(edit.text, "6000000");
    assert_eq!(edit.display_plain(), "6,000,000");
    edit.redo();
    group_digits(&mut edit);
    assert_eq!(edit.text, "0,35");
}

#[test]
fn settings_decimal_comma_grouping_allows_backspace_and_delete_at_every_digit() {
    let backspace = ["6,000", "000", "600", "600", "600"];
    let delete = ["000", "600", "600", "600", "6,000"];
    for (command, expected) in [(Key::Backspace, backspace), (Key::Delete, delete)] {
        for (at, text) in expected.into_iter().enumerate() {
            let mut edit = from_app("6,000");
            edit.set_caret(at);
            key(&mut edit, command.clone());
            assert_eq!(edit.display_plain(), text, "caret after {at} digits");
        }
    }
}
