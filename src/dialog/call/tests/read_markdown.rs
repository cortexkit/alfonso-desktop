//! A Markdown file that a call read is a document with a choice, as a written
//! one is; the lines of any other file keep their numbers.

use rune::{Runtime, runtime::ElementInfo};

use super::{
    App, aft::message, click, has_text, hit, letter, press, reached, rect_of, settle,
    window_with_message,
};
use crate::dialog::call::scenes::aft::{Sample, sample};
use crate::source_syntax::HIGHLIGHT_RUNS;
use rune::Key;
use serde_json::json;

const CARD: &str = "call-view-0";
const FORMATTED: &str = "call-view-0-file-formatted";
const COPY: &str = "call-view-0-file-copy";
const FOLD: &str = "call-view-0-file-all";
const LONG_NOTE: &str = "This is a long file. The tool may have shown only part of it.";

fn open(call: Sample) -> Runtime<App> {
    let mut rt = window_with_message((1180., 900.), message(call));
    rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s))
    });
    hit(&mut rt, "row-weather-call#k0:call");
    reached(&mut rt, |rt| rect_of(rt, "call-view").is_some());
    rt
}

fn read(path: &str, first: usize, source: &str) -> Sample {
    let answer = source
        .lines()
        .enumerate()
        .map(|(at, line)| format!("{}: {line}\n", first + at))
        .collect();
    Sample {
        tool: "read",
        input: json!({"path":path,"startLine":first}),
        answer: Some(answer),
        status: "completed",
    }
}

fn texts_in(rt: &Runtime<App>, key: &str) -> Vec<String> {
    let elements = rt.elements();
    let root = elements
        .iter()
        .find(|node| !node.exiting && node.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} did not draw"));
    elements
        .iter()
        .filter(|node| !node.exiting && node.path.starts_with(&root.path))
        .filter_map(|node| node.text.clone())
        .collect()
}

fn side(rt: &Runtime<App>, label: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|node| {
            node.path.contains("call-view-0-file-face/") && node.label.as_deref() == Some(label)
        })
        .unwrap_or_else(|| panic!("the {label} choice did not draw"))
}

fn pick(rt: &mut Runtime<App>, label: &str) {
    let rect = side(rt, label).rect;
    click(rt, rect);
    settle(rt, 2);
    assert!(side(rt, label).item_selected, "{label} was not picked");
}

/// The file's own text, as the sample's tool numbered it.
fn own_text(call: &Sample) -> String {
    let answer = call.answer.as_deref().unwrap();
    answer
        .lines()
        .map_while(|line| Some(line.split_once(": ")?.1))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_long_markdown_read_opens_formatted_and_shows_its_numbers_on_source() {
    let call = sample("aft-read-markdown").unwrap();
    let text = own_text(&call);
    let count = text.lines().count();
    assert!(count > 48, "the sample is no long file: {count} lines");
    let mut rt = open(call);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);

    assert!(side(&rt, "Formatted").item_selected);
    assert!(
        rect_of(&rt, CARD).is_none(),
        "the numbered card is drawn too"
    );
    let formatted = texts_in(&rt, FORMATTED);
    assert!(
        formatted.iter().any(|text| text == "Station handbook"),
        "the heading should draw without its mark: {formatted:?}"
    );
    assert!(
        !formatted
            .iter()
            .any(|text| text.starts_with(|c: char| c.is_ascii_digit()) && text.contains(": ")),
        "a line number shows: {formatted:?}"
    );
    assert!(has_text(&rt, &format!("{count} lines")));
    assert!(has_text(&rt, LONG_NOTE));
    assert!(!has_text(&rt, "startLine"));
    hit(&mut rt, COPY);
    assert_eq!(clipboard.content().unwrap().text(), text);

    assert!(!has_text(&rt, "A reading has three parts:"));
    hit(&mut rt, FOLD);
    assert!(rect_of(&rt, FOLD).is_none());
    assert!(has_text(&rt, "A reading has three parts:"));

    pick(&mut rt, "Source");
    assert!(rect_of(&rt, FORMATTED).is_none());
    let source = texts_in(&rt, CARD);
    for line in [
        format!("Lines 1 to {count}").as_str(),
        "1",
        "# Station handbook",
        "8",
        "| Station | Height | Reports every |",
    ] {
        assert!(source.iter().any(|text| text == line), "{line}: {source:?}");
    }
    clipboard.set_text("unchanged");
    hit(&mut rt, COPY);
    assert_eq!(clipboard.content().unwrap().text(), text);

    clipboard.set_text("unchanged");
    letter(&mut rt, "c");
    let page = clipboard.content().unwrap().text().to_owned();
    assert!(page.contains(&text), "{page}");

    pick(&mut rt, "Formatted");
    assert!(rect_of(&rt, FOLD).is_none(), "the fold closed by itself");
}

#[test]
fn a_part_of_a_markdown_file_says_which_lines_it_has() {
    let rt = open(sample("aft-read-markdown-range").unwrap());
    assert!(rect_of(&rt, FORMATTED).is_some());
    assert!(has_text(&rt, "Lines 57 to 81"));
    assert!(!has_text(&rt, "Last line"), "the caption says it already");
    assert!(rt.elements().iter().any(|node| {
        node.key.as_deref() == Some("call-view-0-file")
            && node.label.as_deref() == Some("File, Lines 57 to 81")
    }));
}

#[test]
fn lines_that_begin_inside_a_code_block_open_on_source_and_can_be_formatted() {
    let mut rt = open(read(
        "docs/tides.md",
        40,
        "tide --high\n```\n\n# Low water\n\nIt comes six hours later.",
    ));
    assert!(side(&rt, "Source").item_selected);
    assert!(rect_of(&rt, CARD).is_some());
    assert!(has_text(&rt, "# Low water"));
    pick(&mut rt, "Formatted");
    assert!(rect_of(&rt, FORMATTED).is_some());
    assert!(has_text(&rt, "Low water"));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    hit(&mut rt, COPY);
    assert_eq!(
        clipboard.content().unwrap().text(),
        "tide --high\n```\n\n# Low water\n\nIt comes six hours later."
    );
}

#[test]
fn the_keyboard_picks_the_other_side() {
    let mut rt = open(sample("aft-read-markdown").unwrap());
    let on_the_choice = |rt: &Runtime<App>| {
        rt.elements().iter().any(|node| {
            node.focused && !node.exiting && node.path.contains("call-view-0-file-face/")
        })
    };
    for _ in 0..40 {
        if on_the_choice(&rt) {
            break;
        }
        press(&mut rt, Key::Tab);
    }
    assert!(on_the_choice(&rt), "Tab never came to the choice");
    press(&mut rt, Key::Right);
    assert!(side(&rt, "Source").item_selected);
    assert!(rect_of(&rt, CARD).is_some());
    assert!(on_the_choice(&rt), "Right left the choice");
    press(&mut rt, Key::Left);
    assert!(side(&rt, "Formatted").item_selected);
}

#[test]
fn a_long_code_file_keeps_its_numbers_and_colours_above_the_note() {
    let before = HIGHLIGHT_RUNS.get();
    let rt = open(sample("aft-read-long-code").unwrap());
    let lines = texts_in(&rt, CARD);
    for line in ["1", "4", "pub struct Feed {", LONG_NOTE] {
        assert!(lines.iter().any(|text| text == line), "{line}: {lines:?}");
    }
    assert_eq!(HIGHLIGHT_RUNS.get() - before, 1, "the code has no colours");
    assert!(rect_of(&rt, "call-view-0-file").is_none());
    assert!(!has_text(&rt, "OUTPUT"));
}
