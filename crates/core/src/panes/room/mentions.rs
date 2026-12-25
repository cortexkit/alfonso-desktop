//! Mentions in a room post: finding the one being typed, for which the
//! desktop app offers names in every message box, and telling whom a draft
//! addresses, which decides whether the post can be urgent.
//!
//! A mention is "@" and a member's name, or "@all" for every member. Prefrontal
//! wakes a member by their display name in the room today, and by an agent's
//! registry name once it reads mentions as the apps draw them, so a draft
//! addresses a member by either. Prefrontal matches a name comparing ASCII
//! letters without case, not right after a letter, digit or "_", and not
//! followed by a letter, digit, "_", "-" or a combining mark, so "@all,"
//! counts and "x@all", "@all-hands" and "@allison" don't. The phone's
//! `RoomMentions` follows the same rules. Prefrontal counts any combining
//! mark; this module knows only the common combining blocks, see
//! [`combining`].

use std::ops::Range;

/// The handle that reaches every member of the room.
pub const EVERYONE: &str = "all";

/// The mention being typed: the "@" and the name characters after it up to
/// the caret, as byte offsets into the draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    /// Where the "@" and the typed name sit in the draft, which is what a
    /// picked name replaces.
    pub range: Range<usize>,
    /// The name characters typed after the "@", possibly none.
    pub prefix: String,
}

/// Whom a draft addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Addressing {
    Nobody,
    Members,
    Everyone,
}

/// Whether `c` can be part of a name after the "@": a letter, a digit, "_"
/// or "-", the characters at which Prefrontal's matching does not end a name.
fn name_unit(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

/// A combining mark, which carries a name on. The common combining blocks
/// stand in for the Unicode category, which the standard library does not
/// expose.
fn combining(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}' | '\u{20D0}'..='\u{20FF}' | '\u{FE20}'..='\u{FE2F}')
}

/// A letter, digit or "_": a mention right after one is part of a word.
fn word_unit(c: char) -> bool {
    (c.is_alphanumeric() && !combining(c)) || c == '_'
}

/// A character after a name that carries it on.
fn continues_name(c: char) -> bool {
    word_unit(c) || c == '-' || combining(c)
}

/// The mention being typed when the caret is at byte `caret` in `text`, or
/// none when the caret does not follow one. The "@" must start a word: one
/// right after a letter or digit is part of an address such as "me@host".
pub fn query_at(caret: usize, text: &str) -> Option<Query> {
    if caret > text.len() || !text.is_char_boundary(caret) {
        return None;
    }
    let before = &text[..caret];
    let name_start = before
        .char_indices()
        .rev()
        .take_while(|(_, c)| name_unit(*c))
        .last()
        .map_or(caret, |(at, _)| at);
    let at = before[..name_start].strip_suffix('@').map(str::len)?;
    if before[..at]
        .chars()
        .next_back()
        .is_some_and(|c| name_unit(c) || c == '@')
    {
        return None;
    }
    Some(Query {
        range: at..caret,
        prefix: before[name_start..].to_string(),
    })
}

/// Whether `text` mentions `handle` the way Prefrontal matches a mention.
pub fn mentions(handle: &str, text: &str) -> bool {
    let target = format!("@{handle}");
    if handle.is_empty() || text.len() < target.len() {
        return false;
    }
    let (bytes, wanted) = (text.as_bytes(), target.as_bytes());
    (0..=text.len() - target.len())
        .filter(|&start| text.is_char_boundary(start))
        .any(|start| {
            let end = start + target.len();
            text.is_char_boundary(end)
                && bytes[start..end].eq_ignore_ascii_case(wanted)
                && !text[..start].chars().next_back().is_some_and(word_unit)
                && !text[end..].chars().next().is_some_and(continues_name)
        })
}

/// Whom `text` addresses, given the members' handles.
pub fn addressing(text: &str, handles: &[String]) -> Addressing {
    if mentions(EVERYONE, text) {
        Addressing::Everyone
    } else if handles.iter().any(|h| mentions(h, text)) {
        Addressing::Members
    } else {
        Addressing::Nobody
    }
}

/// What a post will do, in the words under the Urgent switch.
pub fn urgency_detail(urgent: bool, addressing: Addressing) -> &'static str {
    match (urgent, addressing) {
        (true, _) => "Wakes them now, even in quiet hours.",
        (false, Addressing::Everyone) => "Reaches everyone at their next wake.",
        (false, _) => "Wakes them outside quiet hours.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_mention_being_typed_starts_a_word_and_ends_at_the_caret() {
        let text = "hi @CK";
        assert_eq!(
            query_at(text.len(), text),
            Some(Query {
                range: 3..6,
                prefix: "CK".into()
            })
        );
        assert_eq!(
            query_at(4, text),
            Some(Query {
                range: 3..4,
                prefix: String::new()
            }),
            "just the @"
        );
        assert_eq!(query_at(2, text), None, "the caret follows no @");
        assert_eq!(query_at(7, "me@host"), None, "an address is not a mention");
        assert_eq!(query_at(3, "@@a"), None);
        let emoji = "\u{1F44D} @Al";
        assert_eq!(
            query_at(emoji.len(), emoji).map(|q| q.prefix),
            Some("Al".into())
        );
    }

    #[test]
    fn a_mention_matches_as_core_matches_it() {
        assert!(mentions("all", "@all, please look"));
        assert!(mentions("Alma", "thanks @alma"));
        assert!(!mentions("all", "x@all"), "right after a letter");
        assert!(!mentions("all", "@all-hands"), "followed by a dash");
        assert!(!mentions("all", "@allison"), "followed by a letter");
        assert!(
            !mentions("all", "@all\u{301}"),
            "followed by a combining mark"
        );
        assert!(mentions("Agent Name", "ping @agent name."));
        let members = names(&["Alma", "Mae"]);
        assert_eq!(addressing("@all ship it", &members), Addressing::Everyone);
        assert_eq!(addressing("@Mae ship it", &members), Addressing::Members);
        assert_eq!(addressing("ship it", &members), Addressing::Nobody);
    }
}
