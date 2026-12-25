//! The newer parts' shapes that no built view draws, so no reference
//! picture shows them: a file moved with no changed lines, a group of
//! matches mixing numbered, unnumbered and meaning-only lines, the gap a
//! service left in an output, and a post's room and delivery. Each is
//! checked on its own: where it is drawn, that its words are there once
//! and inside its card, and the marks it carries.

use alfonso_core::panes::call_view::page::{ChangeKind, PagePart};

use super::twins::{inside, scene};
use super::*;

const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

fn rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    rect_of(rt, key).unwrap_or_else(|| panic!("{key} was not drawn"))
}

/// The drawn element whose words are exactly `text`, inside `key`.
fn words_in(rt: &Runtime<App>, key: &str, text: &str) -> [f32; 4] {
    found_in(rt, key, text, |words| words == text)
}

/// The one drawn element inside `key` whose words hold `text`.
fn holding(rt: &Runtime<App>, key: &str, text: &str) -> [f32; 4] {
    found_in(rt, key, text, |words| words.contains(text))
}

fn found_in(rt: &Runtime<App>, key: &str, text: &str, matches: impl Fn(&str) -> bool) -> [f32; 4] {
    let found: Vec<_> = inside(rt, key)
        .into_iter()
        .filter(|el| el.text.as_deref().is_some_and(&matches))
        .collect();
    assert_eq!(found.len(), 1, "{text:?} is drawn once in {key}");
    found[0].rect
}

fn within(outer: [f32; 4], inner: [f32; 4]) -> bool {
    inner[0] >= outer[0] - 0.5
        && inner[1] >= outer[1] - 0.5
        && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5
        && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
}

#[test]
fn shapes_without_a_built_form_draw_inside_their_cards_at_every_reference_size() {
    for size in SIZES {
        let mut rt = scene("call-page-new-only", size);
        let at = |what: &str| format!("{size:?}: {what}");

        // A moved file with no changed lines: its head alone, naming the
        // file, its folder and where it came from, with no counts or lines.
        let moved = "call-changes-call-page-[0]-0-0";
        let head = rect(&rt, "call-change-head-call-page-[0]-0-0");
        for text in ["reader.rs", "src/stations", "Moved from src/reader.rs"] {
            assert!(within(head, words_in(&rt, moved, text)), "{}", at(text));
        }
        let card = rect(&rt, moved);
        assert!(
            card[3] <= head[3] + 2.,
            "{}",
            at(&format!(
                "the moved file's card {card:?} holds only its head {head:?}"
            ))
        );
        assert!(
            !inside(&rt, moved).iter().any(|el| el
                .text
                .as_deref()
                .is_some_and(|t| t.starts_with('+') || t.starts_with('−'))),
            "{}",
            at("a moved file with no lines counts none")
        );
        // The edited file after it numbers only the side the page gave.
        let edited = "call-changes-call-page-[0]-0-1";
        assert!(
            rect(&rt, edited)[1] >= card[1] + card[3],
            "{}",
            at("file order")
        );
        words_in(&rt, edited, "40");
        assert!(!has_text(&rt, "Edited file"));

        // A group mixing a numbered line, an unnumbered one and one found
        // by meaning, then the count the search reported.
        let group = "call-page-[1]-0-group-0";
        let group_rect = rect(&rt, group);
        let numbered = words_in(&rt, group, "14");
        let lines = [
            "        self.last_good = Some(next.clone());",
            "    // Keep the last_good reading until a fresh one arrives.",
            "A reading stays on the chart while the station is quiet.",
        ]
        .map(|text| words_in(&rt, group, text));
        assert!(lines.iter().all(|line| within(group_rect, *line)));
        assert!(
            lines.is_sorted_by(|a, b| a[1] < b[1]),
            "{}",
            at("line order")
        );
        // The number stands in the gutter beside the first line only.
        assert!((numbered[1] - lines[0][1]).abs() < 4. && numbered[0] < lines[0][0]);
        assert_eq!(
            inside(&rt, group)
                .iter()
                .filter(|el| el.text.as_deref().is_some_and(|t| t.parse::<u64>().is_ok()))
                .count(),
            1,
            "{}",
            at("only the numbered line has a number")
        );
        let count = words_in(&rt, "call-page-[1]", "3 of 5 matches shown");
        assert!(count[1] >= group_rect[1] + group_rect[3]);

        // The gap between an output's start and end, inside its card.
        let stream = "call-page-[2]-1-0";
        let gap = rect(&rt, &format!("{stream}-gap"));
        assert!(within(rect(&rt, stream), gap), "{}", at("gap in its card"));
        let gap_words = words_in(&rt, stream, "48 lines · 2210 bytes omitted");
        assert!(within(gap, gap_words));
        let start = holding(&rt, stream, "reading station north");
        let end = holding(&rt, stream, "52 observations checked");
        assert!(
            start[1] + start[3] <= gap[1] + 0.5 && gap[1] + gap[3] <= end[1] + 0.5,
            "{}",
            at(&format!("start {start:?}, gap {gap:?}, end {end:?}"))
        );
        let error = rect(&rt, "call-page-[2]-1-1");
        assert!(error[1] >= rect(&rt, stream)[1] + rect(&rt, stream)[3]);
        words_in(&rt, "call-page-[2]", "STANDARD ERROR");
        words_in(&rt, "call-page-[2]", "60 lines · 2600 bytes · Exit 0");

        // A post's line names both agents and its delivery, and its room
        // stands beneath it.
        let line = rect(&rt, "call-page-[3]-0");
        let note = words_in(&rt, "call-page-[3]-0", "Delivered");
        let room = rect(&rt, "call-page-[3]-0-room");
        assert!(within(line, note));
        assert!(
            room[1] >= line[1] + line[3],
            "{}",
            at("the room under the line")
        );
        words_in(&rt, "call-page-[3]", "Room: weather-notes");
        let names: Vec<String> = rt.state.model.agents[..2]
            .iter()
            .map(|agent| agent.name.clone())
            .collect();
        for name in &names {
            words_in(&rt, "call-page-[3]-0", name);
        }
        words_in(&rt, "call-page-[4]", "Delivered to the room.");

        // No block overlaps the next, and every block keeps to the View. The
        // View draws only the blocks near it, so its end is looked at after
        // scrolling there.
        let keeps_clear = |rt: &Runtime<App>, blocks: std::ops::Range<usize>| {
            let body = rect(rt, "call-dialog-body");
            let tops: Vec<[f32; 4]> = blocks
                .map(|block| rect(rt, &format!("call-page-[{block}]")))
                .collect();
            for pair in tops.windows(2) {
                assert!(
                    pair[0][1] + pair[0][3] <= pair[1][1],
                    "{}",
                    at("blocks overlap")
                );
            }
            for block in &tops {
                assert!(block[0] >= body[0] && block[0] + block[2] <= body[0] + body[2]);
            }
        };
        // Every caption and heading has words.
        let captions_say = |rt: &Runtime<App>| {
            for el in rt.elements() {
                if el.role == "heading"
                    && el
                        .key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("call-page-"))
                {
                    assert!(
                        el.label.as_deref().is_some_and(|t| !t.trim().is_empty()),
                        "{}",
                        at("an empty caption")
                    );
                }
            }
        };
        keeps_clear(&rt, 0..5);
        captions_say(&rt);
        let scroll = scroller(&rt);
        rt.update(move |_, tx| tx.scroll_to_instant(scroll, 0., 1_000_000.));
        settle(&mut rt, 3);
        captions_say(&rt);

        // A structured Fonso value leads with its avatar only when the id is
        // in the fleet; an unknown id keeps its words alone. The value is a
        // row of its own under the last block, with no block around it.
        let last = rect(&rt, "call-page-[4]");
        let elements = rt.elements();
        let face = elements
            .iter()
            .find(|el| !el.exiting && el.key.as_deref() == Some("call-agent-avatar-[5, 0]"))
            .unwrap_or_else(|| {
                let drawn: Vec<_> = elements
                    .iter()
                    .filter(|el| el.path.contains("call-scroll"))
                    .map(|el| (&el.key, &el.text, el.rect))
                    .collect();
                panic!("{}", at(&format!("the known Fonso's avatar in {drawn:?}")))
            });
        let named: Vec<_> = elements
            .iter()
            .filter(|el| el.parent == face.parent && el.text.as_deref() == Some(names[0].as_str()))
            .collect();
        assert_eq!(named.len(), 1, "{}", at("the name beside its avatar"));
        let (face, name) = (face.rect, named[0].rect);
        assert!(face[1] >= last[1] + last[3], "{}", at("under the blocks"));
        assert!(face[0] + face[2] <= name[0], "{}", at("avatar before name"));
        assert!(
            ((face[1] + face[3] / 2.) - (name[1] + name[3] / 2.)).abs() < 1.,
            "{}",
            at("avatar centred on the name")
        );
        assert!(has_text(&rt, "retired-fonso"));
        assert!(rect_of(&rt, "call-agent-avatar-[6, 0]").is_none());
    }
}

#[test]
fn the_shapes_without_a_built_form_carry_their_marks_and_copy_them_once() {
    let mut rt = scene("call-page-new-only", (1280., 800.));
    let tree = opened(&rt).scene_page.clone().unwrap();
    let lowered = opened(&rt).lowered(&rt.state, &tree).unwrap();
    let [PagePart::FileChanges(files)] = &lowered.blocks[0].parts[..] else {
        panic!("{:?}", lowered.blocks[0])
    };
    assert_eq!(
        files[0].change,
        ChangeKind::Move(Some("src/reader.rs".into()))
    );
    assert!(files[0].hunks.is_empty());
    let hunk = &files[1].hunks[0];
    assert_eq!((hunk.old_start, hunk.new_start), (None, Some(40)));
    // The added line's mark covers "self.observed" by characters.
    assert_eq!(hunk.hunk.marks.get(&1), Some(&one(4..17)));
    let [PagePart::Matches { groups, count }] = &lowered.blocks[1].parts[..] else {
        panic!("{:?}", lowered.blocks[1])
    };
    assert_eq!(count.as_deref(), Some("3 of 5 matches shown"));
    let spans: Vec<_> = groups[0]
        .lines
        .iter()
        .map(|line| line.spans.clone())
        .collect();
    assert_eq!(spans, [one(13..22), one(16..25), vec![]]);
    assert_eq!(
        groups[0].lines.iter().map(|l| l.number).collect::<Vec<_>>(),
        [Some(14), None, None]
    );

    let clipboard = watch_clipboard(&mut rt);
    rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s))
    });
    letter(&mut rt, "c");
    let copy = copied(&clipboard);
    for once in [
        "Moved from src/reader.rs",
        "48 lines · 2210 bytes omitted",
        "Room: weather-notes",
        "Delivered to the room.",
        "3 of 5 matches shown",
    ] {
        assert_eq!(copy.matches(once).count(), 1, "{once:?} in {copy:?}");
    }
}

/// A list holding the one range `range`.
fn one(range: std::ops::Range<usize>) -> Vec<std::ops::Range<usize>> {
    vec![range]
}
