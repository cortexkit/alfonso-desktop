//! The code being entered belongs to one open editor, not to the app's model.
//! Rune's secure editor shows the digits without offering them to scripts,
//! accessibility, copy or undo. A pasted QR code is never shown.

use alfonso_core::panes::computers::add_computer::{Zeroizing, qr_text, typed};
use rune::TextEdit;

pub(super) struct Code {
    pub(super) edit: TextEdit,
    qr: Option<Zeroizing<String>>,
}

impl Default for Code {
    fn default() -> Self {
        Self {
            edit: blank(),
            qr: None,
        }
    }
}

fn blank() -> TextEdit {
    TextEdit::default().secure().revealed(true)
}

impl Code {
    pub(super) fn ready(&self) -> bool {
        let grouped = typed(&self.edit.text);
        let _shown = Zeroizing::new(grouped.in_groups);
        self.qr.is_some() || grouped.can_continue
    }

    pub(super) fn has_qr(&self) -> bool {
        self.qr.is_some()
    }

    pub(super) fn clear_qr(&mut self) {
        self.qr = None;
    }

    pub(super) fn take(&mut self) -> Zeroizing<String> {
        let text = self
            .qr
            .take()
            .unwrap_or_else(|| Zeroizing::new(std::mem::take(&mut self.edit.text)));
        self.edit = blank();
        text
    }

    pub(super) fn changed(&mut self) {
        self.clear_qr();
        let (grouped, at) = groups(&self.edit.text, self.edit.focus);
        self.amend(grouped, at);
    }

    /// The space is only a separator. Backspace over it removes the digit on
    /// its left; forward-delete over it removes the digit on its right.
    pub(super) fn delete_gap(&mut self, backward: bool) -> bool {
        let at = self.edit.focus;
        if self.edit.anchor != at {
            return false;
        }
        let Some(gap) = (if backward {
            at.checked_sub(1)
        } else {
            Some(at)
        }) else {
            return false;
        };
        if self.edit.text.as_bytes().get(gap) != Some(&b' ') {
            return false;
        }
        let digit = if backward {
            gap.saturating_sub(1)
        } else {
            gap + 1
        };
        let mut text = Zeroizing::new(self.edit.text.clone());
        if text.as_bytes().get(digit).is_none() {
            return false;
        }
        text.remove(digit);
        let (grouped, at) = groups(&text, digit.min(at));
        self.amend(grouped, at);
        true
    }

    pub(super) fn paste(&mut self, text: &str) {
        if qr_text(text) {
            self.edit = blank();
            self.qr = Some(Zeroizing::new(text.to_owned()));
        } else if text.bytes().any(|b| b.is_ascii_digit())
            && text.chars().all(|c| {
                c.is_ascii_digit()
                    || c.is_whitespace()
                    || matches!(c, '-' | '\u{2010}'..='\u{2013}')
            })
        {
            self.clear_qr();
            let (grouped, at) = groups(text, text.len());
            self.amend(grouped, at);
        }
    }

    fn amend(&mut self, mut grouped: Zeroizing<String>, at: usize) {
        if self.edit.text != *grouped {
            // Transfers the grouped allocation to the secure editor, which
            // wipes its old text whenever it replaces it.
            self.edit.amend_text(std::mem::take(&mut *grouped));
        }
        self.edit.set_selection(at, at);
    }
}

fn groups(raw: &str, caret: usize) -> (Zeroizing<String>, usize) {
    let mut grouped = Zeroizing::new(String::with_capacity(14));
    let mut at = 0;
    let digits = raw
        .bytes()
        .enumerate()
        .filter(|(_, b)| b.is_ascii_digit())
        .take(12);
    for (count, (byte, digit)) in digits.enumerate() {
        if count != 0 && count % 4 == 0 {
            grouped.push(' ');
        }
        grouped.push(char::from(digit));
        if byte < caret {
            at = grouped.len();
        }
    }
    // At an existing group's right edge, don't move the caret over its space
    // if the person was already on the right of that space.
    if caret.checked_sub(1).and_then(|i| raw.as_bytes().get(i)) == Some(&b' ')
        && grouped.as_bytes().get(at) == Some(&b' ')
    {
        at += 1;
    }
    (grouped, at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computer_add_groups_digits_without_moving_a_middle_edit_to_the_end() {
        let (grouped, caret) = groups("1234 5978 1234", 7);
        assert!(grouped.as_str() == "1234 5978 1234");
        assert_eq!(caret, 7);
        let (grouped, caret) = groups("12345 6789 123", 5);
        assert!(grouped.as_str() == "1234 5678 9123");
        assert_eq!(caret, 6);
    }

    #[test]
    fn computer_add_backspaces_over_a_groups_gap() {
        let mut code = Code::default();
        code.paste("1234-5678\n1234");
        code.edit.set_selection(5, 5);
        assert!(code.delete_gap(true));
        assert!(code.edit.text == "1235 6781 234");
        assert_eq!(code.edit.focus, 3);
    }

    #[test]
    fn computer_add_qr_text_is_never_in_the_editor_or_its_debug() {
        let mut code = Code::default();
        let sample = "https://cortexkit.io/add#7392.__________________________________________A";
        code.paste(sample);
        assert!(code.has_qr());
        assert!(code.ready());
        assert!(code.edit.text.is_empty());
        assert!(!format!("{:?}", code.edit).contains("7392"));
        assert!(code.take().as_str() == sample);
        assert!(!code.ready());
    }
}
