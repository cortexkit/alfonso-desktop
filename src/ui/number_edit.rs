//! Automatic grouping belongs to the display, never to the editable text.

use rune::TextEdit;

/// A number written by the app carries grouping only for display. This is
/// never used on typing, where a comma belongs to the person until they leave
/// the box, and could mean a decimal point.
pub(crate) fn app_digits(text: &str) -> String {
    text.replace(',', "")
}

pub fn from_app(text: &str) -> TextEdit {
    let mut edit = TextEdit::new(app_digits(text));
    group_digits(&mut edit);
    edit
}

/// Attach each automatic comma to the digit after it in the display only.
/// The caret, selection, clipboard and undo work on the original digits.
pub fn group_digits(edit: &mut TextEdit) {
    let text = edit.text.trim_start();
    let unsigned = text.strip_prefix(['-', '+']).unwrap_or(text);
    let start = edit.text.len() - unsigned.len();
    let whole = unsigned.bytes().take_while(u8::is_ascii_digit).count();
    if text.contains(',') || unsigned.starts_with('0') || unsigned[whole..].starts_with(['e', 'E'])
    {
        edit.clear_replacements();
        return;
    }
    let groups: Vec<_> = (1..whole)
        .filter(|at| (whole - at).is_multiple_of(3))
        .map(|at| {
            let range = start + at..start + at + 1;
            let display = format!(",{}", &edit.text[range.clone()]);
            (range, display)
        })
        .collect();
    edit.set_replacements(groups);
}

pub fn settle(edit: &mut TextEdit, text: &str) {
    let plain = app_digits(text);
    if edit.text != plain {
        edit.replace_text_recorded(plain);
        group_digits(edit);
    }
}

#[cfg(test)]
tests_in! { settings: mod tests; }
