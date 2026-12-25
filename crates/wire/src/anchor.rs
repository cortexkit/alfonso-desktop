//! Where a note the person writes on a document points: the passage quoted,
//! a little of the text around it, and its place in the file, built from the
//! byte range of the Markdown source the person selected. The rules are the
//! Alfonso iPhone app's (its `MarkdownAnchor`), so a note anchors the same
//! from either app:
//!
//! - `start` and `end` are UTF-8 byte offsets into the source, `end`
//!   exclusive, and never fall inside a grapheme cluster.
//! - The quote is refused over [`EXACT_MAX`] bytes rather than cut, since the
//!   agent reads it. The text before and after it only helps find it again,
//!   so it takes what fits: whole clusters outward from the quote, at most
//!   [`CONTEXT_GRAPHEMES`] of them and [`CONTEXT_BYTES`] bytes, stopping
//!   before one that would pass either.
//! - Lines are 1-based and physical: any Unicode line break ends one, and
//!   CR LF counts once. The end line is the line of the quote's last byte,
//!   so a quote that ends with its line break stays on that line.
//!
//! On a later version of the document, [`locate`] finds the passage again
//! only where that is certain; the anchor itself is never rewritten.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation as _;

use crate::wire::reviews::Passage;

/// The longest quote, in UTF-8 bytes.
pub const EXACT_MAX: usize = 4096;
/// The most grapheme clusters of context on each side of the quote.
pub const CONTEXT_GRAPHEMES: usize = 32;
/// The most UTF-8 bytes of context on each side of the quote.
pub const CONTEXT_BYTES: usize = 256;

/// Why a selection can't anchor a note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unanchored {
    /// Empty, past the file's end, or starting or ending inside a character
    /// or a grapheme cluster.
    Range,
    /// The quote is over [`EXACT_MAX`] bytes.
    TooLong,
}

/// Whether `at` falls between two grapheme clusters of `text`, its ends
/// included.
fn on_boundary(text: &str, at: usize) -> bool {
    at == 0
        || at == text.len()
        || (text.is_char_boundary(at) && text.grapheme_indices(true).any(|(index, _)| index == at))
}

/// Whole clusters taken one by one from `outward`, nearest the quote first,
/// until the next would pass either limit. They come back in that order.
fn context<'a>(outward: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut taken = Vec::new();
    let mut bytes = 0;
    for cluster in outward {
        if taken.len() >= CONTEXT_GRAPHEMES || bytes + cluster.len() > CONTEXT_BYTES {
            break;
        }
        bytes += cluster.len();
        taken.push(cluster);
    }
    taken
}

/// Where each line of `text` starts, by byte offset: after every line break,
/// where CR LF ends one line.
fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0];
    let mut previous_cr = false;
    for (at, ch) in text.char_indices() {
        // The line breaks Apple's `CharacterSet.newlines` holds, which the
        // phone counts by.
        if matches!(
            ch,
            '\n' | '\u{0B}' | '\u{0C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}'
        ) {
            let next = at + ch.len_utf8();
            if ch == '\n' && previous_cr {
                *starts.last_mut().expect("starts holds the first line") = next;
            } else {
                starts.push(next);
            }
        }
        previous_cr = ch == '\r';
    }
    starts
}

/// The 1-based lines of `range` in `text`: its first byte's and its last's.
fn lines(text: &str, range: &Range<usize>) -> (u64, u64) {
    let starts = line_starts(text);
    let line_of = |at: usize| starts.partition_point(|&start| start <= at) as u64;
    let last = range.end.saturating_sub(1).max(range.start);
    (line_of(range.start), line_of(last))
}

/// The passage `range` selects in `source`, as a note's anchor.
pub fn make(source: &str, range: Range<usize>) -> Result<Passage, Unanchored> {
    if range.is_empty()
        || range.end > source.len()
        || !on_boundary(source, range.start)
        || !on_boundary(source, range.end)
    {
        return Err(Unanchored::Range);
    }
    let exact = &source[range.clone()];
    if exact.len() > EXACT_MAX {
        return Err(Unanchored::TooLong);
    }
    let mut before = context(source[..range.start].graphemes(true).rev());
    before.reverse();
    let after = context(source[range.end..].graphemes(true));
    let (start_line, end_line) = lines(source, &range);
    Ok(Passage {
        exact: exact.to_string(),
        prefix: Some(before.concat()),
        suffix: Some(after.concat()),
        start: Some(range.start),
        end: Some(range.end),
        start_line,
        end_line,
    })
}

/// Where a note's passage is in a later version of its document, for drawing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    At {
        range: Range<usize>,
        start_line: u64,
        end_line: u64,
    },
    /// Its quote is gone or occurs more than once; the note shows on the
    /// version it was written on instead.
    Outdated,
}

/// Finds `passage` in `source`: the one place whose text around it matches
/// both stored contexts, or else the quote's only place in the file. Several
/// places, or none, leave the note outdated; the passage's old offsets are
/// never taken as a guess.
pub fn locate(passage: &Passage, source: &str) -> Found {
    let needle = passage.exact.as_bytes();
    if needle.is_empty() || needle.len() > source.len() {
        return Found::Outdated;
    }
    let bytes = source.as_bytes();
    let before = passage.prefix.as_deref().unwrap_or("").as_bytes();
    let after = passage.suffix.as_deref().unwrap_or("").as_bytes();
    let mut places = Vec::new();
    let mut fitting = Vec::new();
    // Every start, one byte apart, so overlapping places count separately.
    for at in 0..=bytes.len() - needle.len() {
        if &bytes[at..at + needle.len()] != needle {
            continue;
        }
        let range = at..at + needle.len();
        places.push(range.clone());
        if bytes[..at].ends_with(before) && bytes[range.end..].starts_with(after) {
            fitting.push(range);
        }
    }
    let range = match (fitting.as_slice(), places.as_slice()) {
        ([one], _) => one.clone(),
        (_, [one]) => one.clone(),
        _ => return Found::Outdated,
    };
    let (start_line, end_line) = lines(source, &range);
    Found::At {
        range,
        start_line,
        end_line,
    }
}

/// Finds a note Prefrontal sent back, which keeps only its quote and its lines,
/// in `source`. On the version the note was written on (`same_version`),
/// the quote's place on its start line is the passage, even when the quote
/// occurs elsewhere too; on another version only the quote's one place in
/// the file is, as [`locate`] decides with no stored context.
pub fn locate_quote(
    exact: &str,
    start_line: Option<u64>,
    same_version: bool,
    source: &str,
) -> Found {
    let passage = Passage {
        exact: exact.to_string(),
        ..Passage::default()
    };
    if same_version
        && let Some(line) = start_line
        && !exact.is_empty()
        && exact.len() <= source.len()
    {
        let bytes = source.as_bytes();
        let on_line: Vec<Range<usize>> = (0..=bytes.len() - exact.len())
            .filter(|&at| &bytes[at..at + exact.len()] == exact.as_bytes())
            .map(|at| at..at + exact.len())
            .filter(|range| lines(source, range).0 == line)
            .collect();
        if let [range] = on_line.as_slice() {
            let (start_line, end_line) = lines(source, range);
            return Found::At {
                range: range.clone(),
                start_line,
                end_line,
            };
        }
    }
    locate(&passage, source)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range_of(source: &str, exact: &str) -> Range<usize> {
        let at = source.find(exact).unwrap();
        at..at + exact.len()
    }

    #[test]
    fn a_selection_becomes_the_anchor_core_recorded() {
        // The question in Prefrontal's sample, on lines 3 to 5 of a plan.
        let source = "# Plan\n\nWe ship in three\nphases\nof work.\n";
        let passage = make(source, range_of(source, "three\nphases")).unwrap();
        assert_eq!(passage.exact, "three\nphases");
        assert_eq!(passage.prefix.as_deref(), Some("# Plan\n\nWe ship in "));
        assert_eq!(passage.suffix.as_deref(), Some("\nof work.\n"));
        assert_eq!((passage.start_line, passage.end_line), (3, 4));
        assert_eq!(
            (passage.start, passage.end),
            (Some(19), Some(31)),
            "offsets count UTF-8 bytes"
        );
    }

    #[test]
    fn context_takes_whole_clusters_up_to_either_limit() {
        let long = "a".repeat(40);
        let source = format!("{long}QUOTE{long}");
        let passage = make(&source, range_of(&source, "QUOTE")).unwrap();
        assert_eq!(passage.prefix.unwrap().len(), CONTEXT_GRAPHEMES);
        assert_eq!(passage.suffix.unwrap().len(), CONTEXT_GRAPHEMES);
        // A family emoji is one cluster of 25 bytes: ten of them pass 256
        // bytes, so the context stops before the one that would.
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}";
        let source = format!("{}QUOTE", family.repeat(12));
        let prefix = make(&source, range_of(&source, "QUOTE"))
            .unwrap()
            .prefix
            .unwrap();
        assert_eq!(prefix, family.repeat(CONTEXT_BYTES / family.len()));
        assert!(prefix.len() <= CONTEXT_BYTES);
    }

    #[test]
    fn a_quote_ending_with_its_line_break_stays_on_its_line() {
        let source = "one\nquote\nthree\n";
        let passage = make(source, range_of(source, "quote\n")).unwrap();
        assert_eq!((passage.start_line, passage.end_line), (2, 2));
        // CR LF ends a line once, and a lone CR ends one too.
        let source = "one\r\ntwo\rthree";
        let passage = make(source, range_of(source, "three")).unwrap();
        assert_eq!(passage.start_line, 3);
    }

    #[test]
    fn a_selection_inside_a_cluster_or_too_long_is_refused() {
        let source = "e\u{301}clair";
        // Between the e and its accent, which draw as one character.
        assert_eq!(make(source, 1..source.len()), Err(Unanchored::Range));
        assert_eq!(make(source, 0..0), Err(Unanchored::Range));
        let long = "x".repeat(EXACT_MAX + 1);
        assert_eq!(make(&long, 0..long.len()), Err(Unanchored::TooLong));
    }

    #[test]
    fn a_passage_moves_only_where_it_is_certain() {
        let first = "Intro.\nThe teh word.\nEnd.\n";
        let passage = make(first, range_of(first, "teh")).unwrap();
        // Lines added above: one place fits, so the note moves with it.
        let later = format!("New line.\n{first}");
        let Found::At {
            range, start_line, ..
        } = locate(&passage, &later)
        else {
            panic!("the passage wasn't found again");
        };
        assert_eq!(&later[range], "teh");
        assert_eq!(start_line, 3);
        // The quote twice, but with the stored text around only one: that
        // one is the passage.
        let twice = format!("teh at the top.\n{first}");
        assert!(matches!(
            locate(&passage, &twice),
            Found::At { start_line: 3, .. }
        ));
        // Twice with the same context, or gone: outdated, never a guess.
        let doubled = format!("{first}{first}");
        assert_eq!(locate(&passage, &doubled), Found::Outdated);
        assert_eq!(locate(&passage, "Intro.\nThe word.\n"), Found::Outdated);
        // Overlapping places count separately.
        let aa = make("xaay", 1..3).unwrap();
        assert_eq!(locate(&aa, "zaaaz"), Found::Outdated);
    }

    #[test]
    fn a_sent_note_is_found_by_its_line_only_on_its_own_version() {
        let source = "the start\nthe middle\nthe end\n";
        // "the" is on every line: its own version takes the one on line 2.
        let Found::At { range, .. } = locate_quote("the", Some(2), true, source) else {
            panic!("the note's own line wasn't found");
        };
        assert_eq!(range, 10..13);
        // Another version can't trust the line, and the quote isn't unique.
        assert_eq!(locate_quote("the", Some(2), false, source), Found::Outdated);
        // A quote found once is found on any version.
        assert!(matches!(
            locate_quote("middle", Some(9), false, source),
            Found::At { start_line: 2, .. }
        ));
    }
}
