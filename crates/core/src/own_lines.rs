//! The person's own line breaks in what they wrote.
//!
//! Alfonso draws messages as Markdown, where a single line break inside a
//! paragraph counts as a space. A Fonso writes Markdown and wraps its lines
//! as it likes, but the person presses Shift-Return because they want a new
//! line, so what the person wrote keeps each of its line breaks, as the chat
//! already does. Lists, quotes and code are left as they are.

use std::borrow::Cow;

use pulldown_cmark::{Event, Options, Parser};

/// `words`, which the person wrote, as Markdown that breaks its lines where
/// they did.
pub fn kept(words: &str) -> Cow<'_, str> {
    let mut out = String::new();
    let mut from = 0;
    for (event, span) in Parser::new_ext(words, Options::ENABLE_TABLES).into_offset_iter() {
        if event == Event::SoftBreak {
            // Two spaces before a line's end are Markdown's own line break.
            out.push_str(&words[from..span.start]);
            out.push_str("  ");
            from = span.start;
        }
    }
    if from == 0 {
        return words.into();
    }
    out.push_str(&words[from..]);
    out.into()
}

#[cfg(test)]
mod tests {
    use super::kept;

    #[test]
    fn each_line_of_a_paragraph_ends_where_the_person_ended_it() {
        assert_eq!(
            kept("1- Show avatars\n2- This grey\n3- A switch (later)"),
            "1- Show avatars  \n2- This grey  \n3- A switch (later)"
        );
        assert_eq!(kept("one\r\ntwo"), "one  \r\ntwo");
        assert_eq!(kept("a *b\nc* d"), "a *b  \nc* d");
        assert_eq!(kept("> quoted\n> twice"), "> quoted  \n> twice");
    }

    #[test]
    fn what_breaks_its_lines_already_stays_as_it_is() {
        for words in [
            "",
            "one line",
            "a paragraph\n\nanother",
            "- first\n- second",
            "ended by hand  \nnext",
            "```\ncode\nstays\n```",
            "|a|b|\n|-|-|\n|1|2|",
        ] {
            assert_eq!(kept(words), words);
        }
    }
}
