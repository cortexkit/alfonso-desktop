use super::*;
use crate::panes::document::{ReaderBody, reader_hints_with_find};

#[test]
fn the_field_replaces_the_title_when_the_head_is_too_narrow() {
    let fixed = 212.;
    assert!(!beside_title(511.5, fixed));
    assert!(beside_title(512., fixed));
    assert!(beside_title(512.5, fixed));
}

#[test]
fn source_matching_is_literal_caseless_and_line_by_line() {
    let hits = source_matches("a+B A+b\r\na+\nb\naXb", "a+b");
    assert_eq!(
        hits,
        [
            SourceMatch {
                line: 0,
                bytes: 0..3,
                offset: 0
            },
            SourceMatch {
                line: 0,
                bytes: 4..7,
                offset: 4
            },
        ]
    );
    assert!(source_matches("a+\nb", "a+\nb").is_empty());
    assert!(source_matches("a+\nb", "").is_empty());
    assert_eq!(
        source_matches("aaaa", "aa")
            .into_iter()
            .map(|hit| hit.bytes)
            .collect::<Vec<_>>(),
        [0..2, 2..4]
    );
}

#[test]
fn source_ranges_stay_on_utf8_boundaries() {
    let source = "🙂CAFÉ\r\n界café ςΣ";
    let hits = source_matches(source, "Café");
    assert_eq!(
        hits[0],
        SourceMatch {
            line: 0,
            bytes: 4..9,
            offset: 4
        }
    );
    assert_eq!(
        hits[1],
        SourceMatch {
            line: 1,
            bytes: 3..8,
            offset: 14
        }
    );
    assert_eq!(source_matches(source, "σσ")[0].bytes, 9..13);
    assert!(source_matches("İ", "i").is_empty());
    assert_eq!(&"İi"[source_matches("İi", "i")[0].bytes.clone()], "i");
}

#[test]
fn current_match_wraps_and_follows_the_previous_source_position() {
    let mut matches = Matches::default();
    matches.step(Step::Next);
    assert_eq!(matches.current(), None);
    matches.replace([2, 9, 16]);
    assert_eq!(matches.current(), Some(0));
    matches.step(Step::Previous);
    assert_eq!(matches.current(), Some(2));
    matches.step(Step::Next);
    assert_eq!(matches.current(), Some(0));
    matches.step(Step::Next);
    assert_eq!(matches.current(), Some(1));

    matches.replace([3, 5, 9, 12]);
    assert_eq!(matches.current(), Some(2), "keep the match at byte 9");
    matches.replace([2, 7, 8, 10, 12]);
    assert_eq!(
        matches.current(),
        Some(3),
        "otherwise take the next byte after 9"
    );
    matches.replace([2, 7]);
    assert_eq!(matches.current(), Some(0), "wrap if no match follows");
    matches.replace([]);
    assert_eq!(matches.current(), None);
    matches.replace([5, 12]);
    assert_eq!(matches.current(), Some(0));
}

#[test]
fn count_is_exact_even_when_only_the_current_match_is_marked() {
    let mut matches = Matches::default();
    assert_eq!(matches.count_words(true), None);
    assert_eq!(matches.count_words(false).as_deref(), Some("No matches"));
    matches.replace([22]);
    assert_eq!(matches.count_words(false).as_deref(), Some("1 of 1"));
    assert_eq!(matches.marked(), 0..1);

    matches.replace(0..2_000);
    assert_eq!(matches.marked(), 0..2_000);
    matches.replace(0..2_003);
    assert_eq!(matches.marked(), 22..23);
    matches.step(Step::Previous);
    assert_eq!(matches.count_words(false).as_deref(), Some("22 of 2003"));
    assert_eq!(matches.marked(), 21..22);
}

#[test]
fn shortcuts_respect_the_body_and_the_find_fields_focus() {
    assert!(Body::Markdown.searchable(false, false));
    assert!(Body::Source.searchable(false, false));
    assert!(!Body::Other.searchable(false, false));
    assert!(!Body::Source.searchable(true, false));
    assert!(!Body::Markdown.searchable(false, true));

    let cmd = |key, shift, hints, open| super::key(key, true, shift, hints, open);
    assert_eq!(
        cmd(Key::Letter('f'), false, Hints::Reader, false),
        Some(Command::Open)
    );
    assert_eq!(
        cmd(Key::Letter('f'), false, Hints::Unavailable, false),
        None
    );
    assert_eq!(cmd(Key::Letter('g'), false, Hints::Reader, false), None);
    assert_eq!(
        cmd(Key::Letter('g'), false, Hints::Reader, true),
        Some(Command::Step(Step::Next))
    );
    assert_eq!(
        cmd(Key::Letter('G'), true, Hints::Field, true),
        Some(Command::Step(Step::Previous))
    );
    assert_eq!(
        key(Key::Return, false, true, Hints::Field, true),
        Some(Command::Step(Step::Previous))
    );
    assert_eq!(key(Key::Return, false, false, Hints::Reader, true), None);
    assert_eq!(
        key(Key::Escape, false, false, Hints::Field, true),
        Some(Command::Close)
    );
    assert_eq!(key(Key::Escape, false, false, Hints::Reader, true), None);
}

#[test]
fn footer_keeps_find_ahead_of_resize_but_not_file_actions() {
    let labels = |find| {
        reader_hints_with_find(ReaderBody::Plain, false, true, find)
            .into_iter()
            .map(|(_, label)| label)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        labels(Hints::Reader),
        [
            "Resize reader",
            "Find",
            "Launch default application",
            "Copy path",
            "Choose app"
        ]
    );
    assert!(!labels(Hints::Unavailable).contains(&"Find"));
    assert_eq!(labels(Hints::Field), ["Next", "Previous"]);
}
