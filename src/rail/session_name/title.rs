//! The one-line title accepted by the quick-session name editor.

pub(crate) const MAX_CHARS: usize = 120;

/// Keep words on either side of a pasted line break separate. A Windows
/// line ending is one break, as are the Unicode line and paragraph marks.
pub(crate) fn one_line(text: &str) -> String {
    let mut chars = text.chars().peekable();
    let mut line = String::new();
    while let Some(c) = chars.next() {
        if c == '\r' && chars.peek() == Some(&'\n') {
            chars.next();
        }
        line.push(if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
            ' '
        } else {
            c
        });
    }
    line
}

pub(crate) fn request_title(text: &str) -> Option<String> {
    let title: String = one_line(text).trim().chars().take(MAX_CHARS).collect();
    (!title.is_empty()).then_some(title)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasted_words_stay_separate() {
        assert_eq!(
            one_line("one\r\ntwo\nthree\u{2028}four\0five"),
            "one two three four five"
        );
    }

    #[test]
    fn blank_titles_request_the_automatic_name() {
        assert_eq!(request_title(" \n\t"), None);
        assert_eq!(
            request_title("λ🌿".repeat(80).as_str()),
            Some("λ🌿".repeat(60))
        );
    }
}
