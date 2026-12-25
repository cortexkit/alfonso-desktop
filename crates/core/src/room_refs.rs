//! Post numbers in a room post (`#95`), linked to the post they name.
//!
//! Agents in a room name an earlier post by its number, as `#95` or
//! `(reply to #40)`. [`linked`] turns each such number in a post's Markdown
//! into a link whose address is the number itself (`[#95](#95)`), and
//! [`post_of`] reads a link's address back as a post number, so a click on
//! one takes the reader to that post. Only what is shown changes: the stored
//! post, its copy and quotes keep the text as written.

use std::fmt::Write as _;
use std::ops::Range;

use markdown::mdast::Node;

/// `markdown` with each `#N` naming a post before post `below` (1 to
/// `below` - 1) written as a link to it. A number inside code, inside a
/// link's text or address, inside an HTML tag, or joined to a word, an
/// escape or an entity (`abc#95`, `\#95`, `&#95;`, `#95a`) stays as it is,
/// and so does one naming no earlier post.
pub fn linked(markdown: &str, below: u64) -> String {
    if below <= 1 || !markdown.contains('#') {
        return markdown.to_string();
    }
    let Ok(tree) = markdown::to_mdast(markdown, &markdown::ParseOptions::gfm()) else {
        return markdown.to_string();
    };
    let mut spans = Vec::new();
    texts(&tree, &mut spans);
    let mut out = String::with_capacity(markdown.len() + 32);
    let mut at = 0;
    for span in spans {
        for (number, n) in numbers(markdown, span) {
            if n >= below || number.start < at {
                continue;
            }
            out.push_str(&markdown[at..number.start]);
            let _ = write!(out, "[{}](#{n})", &markdown[number.clone()]);
            at = number.end;
        }
    }
    out.push_str(&markdown[at..]);
    out
}

/// The post a link's address names, when the address is a post number as
/// [`linked`] writes it (`#95`).
pub fn post_of(href: &str) -> Option<u64> {
    let digits = href.strip_prefix('#')?;
    if digits.is_empty() || digits.len() > 18 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().filter(|n| *n > 0)
}

/// The source spans of the text in `node` that a reader sees as plain
/// words: not code, raw HTML, or a link's or image's text.
fn texts(node: &Node, spans: &mut Vec<Range<usize>>) {
    match node {
        Node::Text(text) => {
            if let Some(position) = &text.position {
                spans.push(position.start.offset..position.end.offset);
            }
        }
        Node::Link(_)
        | Node::LinkReference(_)
        | Node::Image(_)
        | Node::ImageReference(_)
        | Node::Definition(_)
        | Node::Code(_)
        | Node::InlineCode(_)
        | Node::Html(_) => {}
        other => {
            for child in other.children().into_iter().flatten() {
                texts(child, spans);
            }
        }
    }
}

/// Each `#N` in `markdown[span]` with the number it names: `#` then digits,
/// with no letter, digit, `_`, `&`, `\` or `#` just before it and no letter,
/// digit or `_` just after it.
fn numbers(markdown: &str, span: Range<usize>) -> Vec<(Range<usize>, u64)> {
    let bytes = markdown.as_bytes();
    let joined = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut found = Vec::new();
    let mut i = span.start;
    while i < span.end {
        if bytes[i] != b'#' {
            i += 1;
            continue;
        }
        let start = i;
        let mut end = i + 1;
        while end < span.end && bytes[end].is_ascii_digit() {
            end += 1;
        }
        let before = start.checked_sub(1).map(|b| bytes[b]);
        let after = bytes.get(end).copied();
        let alone = !before.is_some_and(|b| joined(b) || matches!(b, b'&' | b'\\' | b'#'))
            && !after.is_some_and(joined);
        if end > start + 1
            && alone
            && let Some(n) = post_of(&markdown[start..end])
        {
            found.push((start..end, n));
        }
        i = end;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_post_number_links_to_the_post() {
        assert_eq!(
            linked("I agree with both #95 and #96: the red gate stays.", 100),
            "I agree with both [#95](#95) and [#96](#96): the red gate stays."
        );
        assert_eq!(
            linked("Done. (reply to #40)", 41),
            "Done. (reply to [#40](#40))"
        );
        assert_eq!(linked("#7 first", 8), "[#7](#7) first");
        assert_eq!(linked("ü #3 é", 9), "ü [#3](#3) é", "offsets are bytes");
        assert_eq!(linked("- **Bold #12.**", 20), "- **Bold [#12](#12).**");
    }

    #[test]
    fn a_number_naming_no_earlier_post_stays_text() {
        assert_eq!(linked("see #95", 95), "see #95", "not before this post");
        assert_eq!(linked("see #10923", 200), "see #10923");
        assert_eq!(linked("see #0", 200), "see #0");
        assert_eq!(linked("see #95", 1), "see #95");
    }

    #[test]
    fn numbers_in_code_links_and_words_stay_as_written() {
        let untouched = [
            "in `#95` code",
            "```\n#95\n```",
            "[PR #95](https://example.org/95)",
            "[@Stella](mention:Stella) said #fleet-notices",
            "abc#95 and #95a and #95_x",
            "an entity &#95; here",
            "an escape \\#95 here",
            "a heading\n\n## 95 things",
            "##95",
            "<a href=\"x\">",
        ];
        for text in untouched {
            assert_eq!(linked(text, 200), text, "{text}");
        }
        assert_eq!(
            linked("[PR #4](https://example.org/4) and #4", 10),
            "[PR #4](https://example.org/4) and [#4](#4)"
        );
    }

    #[test]
    fn a_links_address_names_the_post() {
        assert_eq!(post_of("#95"), Some(95));
        assert_eq!(post_of(&linked("#95", 100)[6..9]), Some(95));
        for href in ["#", "#0", "#+5", "#9a", "95", "#section", "ask_12345678"] {
            assert_eq!(post_of(href), None, "{href}");
        }
    }
}
