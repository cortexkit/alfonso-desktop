//! The words a message box holds before, between and after its quotes.

use super::Row;

/// What a screen reader calls the button beside a quote.
pub const REMOVE_LABEL: &str = "Remove this quote";

/// A quote in a draft, and what's written before it: the opening for the
/// first quote, and then the comment on the previous quote for each later one.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Quoted {
    /// The person's words immediately before the quote.
    pub before: String,
    /// The passage quoted, without Markdown quote marks added by the box.
    pub quote: String,
}

impl Quoted {
    /// Puts the last field's words before a new quote. Blank passages do
    /// not add anything to the message box.
    pub fn new(text: &str, written: &str) -> Option<Self> {
        let text = text.trim();
        (!text.is_empty()).then(|| Self {
            quote: text.into(),
            before: written.into(),
        })
    }
}

/// The selected words, or the newest post not written by the person.
pub fn room_source<'a>(
    selected: &'a str,
    rows: impl DoubleEndedIterator<Item = &'a Row>,
) -> &'a str {
    if !selected.trim().is_empty() {
        return selected;
    }
    rows.rev()
        .find_map(|row| match row {
            Row::Post(post) if !post.who.mine => Some(post.text.as_str()),
            _ => None,
        })
        .unwrap_or_default()
}

/// The window's selected words take precedence over the newest chat reply.
/// Ask for the reply's text only if needed: rich replies can take work to export.
pub fn chat_source(selected: &str, newest_reply: impl FnOnce() -> Option<String>) -> String {
    if selected.trim().is_empty() {
        newest_reply().unwrap_or_default()
    } else {
        selected.to_owned()
    }
}

/// The words left after removing a quote and the caret where they meet.
pub fn join_words(before: &str, after: &str) -> (String, usize) {
    let head = before.trim_end();
    match (head.is_empty(), after.trim().is_empty()) {
        (true, _) => (after.to_string(), 0),
        (false, true) => (head.to_string(), head.len()),
        (false, false) => (format!("{head}\n\n{after}"), head.len()),
    }
}

/// The thing immediately above an empty field that Backspace removes.
pub enum Remove {
    /// A staged file, by its position among the files.
    File(usize),
    /// A quote, by its position among the quotes.
    Quote(usize),
}

/// Records that a Backspace is about to delete words in the field.
pub fn record_deletion(field: &str, deleting_words: &mut bool) {
    if !field.is_empty() {
        *deleting_words = true;
    }
}

/// A fresh Backspace in an empty field removes what stands above it.
/// A held key, or one following a deletion of words, removes nothing.
/// The message box clears `deleting_words` when a different key is pressed.
pub fn backspace_removes(
    field: &str,
    held: bool,
    deleting_words: &mut bool,
    at: usize,
    fields: usize,
    files: usize,
) -> Option<Remove> {
    if !field.is_empty() || held || std::mem::take(deleting_words) {
        return None;
    }
    if at + 1 == fields && files > 0 {
        Some(Remove::File(files - 1))
    } else {
        at.checked_sub(1).map(Remove::Quote)
    }
}

/// Which field the arrow reaches and whether the caret goes at its end.
/// An arrow crosses a quote only from the boundary of the current field.
pub fn field_move(
    up: bool,
    at: usize,
    fields: usize,
    caret: usize,
    end: usize,
) -> Option<(usize, bool)> {
    if up && at > 0 && caret == 0 {
        Some((at - 1, true))
    } else if !up && at + 1 < fields && caret == end {
        Some((at + 1, false))
    } else {
        None
    }
}

/// The first opening field is hidden until it has text or the caret.
pub fn show_before(index: usize, words: &str, focused: bool) -> bool {
    index > 0 || !words.is_empty() || focused
}

/// The passage's words on the tray, flattened to fit the strip.
pub fn tray_words(quote: &str) -> String {
    quote.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The text a message with quotes sends, as the phone builds it: for each
/// of `parts`, what's written before the quote, as typed, then the quote as
/// Markdown, and last `after`, what's written after the last quote. Parts
/// are joined with a blank line, one with nothing written is left out, and
/// the whole is trimmed, so a message of quotes alone is just its quotes.
pub fn with_quotes(parts: &[(String, String)], after: &str) -> String {
    let mut blocks: Vec<String> = Vec::new();
    for (before, quote) in parts {
        if !before.trim().is_empty() {
            blocks.push(before.clone());
        }
        blocks.push(quoted(quote));
    }
    if !after.trim().is_empty() {
        blocks.push(after.to_string());
    }
    blocks.join("\n\n").trim().to_string()
}

/// The most characters of a quote a message carries, as the phone sends it.
pub const QUOTE_MOST: usize = 2_000;

/// Trim, cap at 2,000 characters plus an ellipsis, and mark every line,
/// keeping empty lines inside the quote as a bare `>`.
pub fn quoted(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let text = text.trim();
    let text: String = match text.char_indices().nth(QUOTE_MOST) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_string(),
    };
    text.lines()
        .map(|line| match line.trim_end() {
            "" => ">".to_string(),
            line => format!("> {line}"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    #[test]
    fn chat_quote_prefers_the_selection_and_leaves_a_reply_without_words_unquoted() {
        use super::chat_source;
        assert_eq!(chat_source("selected words", || panic!()), "selected words");
        assert_eq!(chat_source(" \n", || Some("reply".into())), "reply");
        assert_eq!(chat_source("", || None), "");
    }

    /// A message reads as the phone sends it: what's written before each
    /// quote, the quote, and what's written after the last, joined by blank
    /// lines, leaving out what's empty; one of quotes alone is its quotes.
    #[test]
    fn a_message_puts_each_quote_where_it_was_quoted() {
        let parts = [
            ("About these:".to_string(), "First.".to_string()),
            ("  ".to_string(), "Two\nlines.".to_string()),
        ];
        assert_eq!(
            super::with_quotes(&parts, "Why?"),
            "About these:\n\n> First.\n\n> Two\n> lines.\n\nWhy?"
        );
        assert_eq!(
            super::with_quotes(&[(String::new(), "First.".into())], "  "),
            "> First."
        );
        assert_eq!(super::with_quotes(&[], "Plain"), "Plain");
        let long = "x".repeat(super::QUOTE_MOST + 5);
        assert_eq!(
            super::quoted(&long).chars().count(),
            2 + super::QUOTE_MOST + 1,
            "a long quote is cut, with its ellipsis"
        );
    }

    /// A quote marks each line and leaves a blank line for the answer; an
    /// empty line inside it stays part of the quote.
    #[test]
    fn a_quote_marks_every_line_and_leaves_room_for_the_answer() {
        assert_eq!(
            super::quoted("  First line.\r\n\r\nSecond line.  \n"),
            "> First line.\n>\n> Second line."
        );
    }
}
