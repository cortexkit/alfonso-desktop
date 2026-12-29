use std::time::Instant;

use alfonso_core::{gate::Gate, history::Shown, wire::files::Failure};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::{draw::file_menu_key, outside::Action, scenes::*, *};
use crate::screen_tests::{click, labelled, rect_of, settle, top_of, window_of};

fn hit(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("missing {key}"));
    click(rt, rect);
}

fn link(rt: &mut Runtime<App>, label: &str) {
    let rect = rt
        .elements()
        .into_iter()
        .find(|e| e.role == "link" && e.label.as_deref() == Some(label) && e.visible[3] > 0.)
        .unwrap_or_else(|| panic!("missing link {label}"))
        .visible;
    click(rt, rect);
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn shortcut(rt: &mut Runtime<App>, key: char, alt: bool) {
    rt.key(KeyEvent {
        key: Key::Command(key),
        mods: Mods {
            cmd: true,
            alt,
            ..Mods::default()
        },
    });
    rt.frame(0.);
}

fn focus(rt: &mut Runtime<App>) -> Option<String> {
    let mut focus = None;
    rt.update(|_, tx| focus = tx.focused().map(str::to_owned));
    focus
}

fn chat(rt: &mut Runtime<App>, markdown: String) {
    use crate::chat::{
        items::{Item, Said},
        levels::Level,
    };
    rt.update(move |s, tx| {
        let id = crate::rail::order(&s.model, None)[0].id.clone();
        s.show_alone(id.clone());
        s.chat_pick(tx.window_key(), &id, Level::Everything);
        s.chats.get_mut(&id).unwrap().replace(
            vec![Item::Said(Said {
                id: "reader-links".into(),
                markdown,
                rich: None,
                quote: None,
                about: None,
                time: String::new(),
            })],
            false,
            String::new(),
        );
        tx.focus(crate::holder::pane_key(2), false);
    });
    settle(rt, 4);
}

fn shows(rt: &Runtime<App>, wanted: &Document) -> bool {
    matches!(&*rt.state.windows.first().dialog, Some(Dialog::Document(view)) if &view.original == wanted)
}

#[test]
fn pressing_a_chat_file_opens_the_reader_and_escape_restores_focus() {
    let mut rt = window_of((1250., 850.));
    rt.update(|s, _| files(s, 180));
    chat(&mut rt, format!("[Go to line 120]({SOURCE_PATH}:120)"));
    let previous = focus(&mut rt);
    assert!(previous.is_some());
    link(&mut rt, "Go to line 120");
    assert!(
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Document(view)) if matches!(&view.original, Document::File { path, line: Some(120), .. } if path == SOURCE_PATH))
    );
    assert_eq!(focus(&mut rt).as_deref(), Some(SURFACE));
    key(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(focus(&mut rt), previous);
}

#[test]
fn each_document_shape_draws_its_words_and_the_named_source_line_is_in_sight() {
    let mut rt = window_of((1250., 850.));
    rt.update(|s, _| standalone(s, MARKDOWN_PATH, None));
    settle(&mut rt, 4);
    assert!(top_of(&rt, "Planting plan").is_some());
    assert!(top_of(&rt, rules::NO_NOTES).is_some());
    assert!(rect_of(&rt, "notes-margin").is_some());
    rt.update(|s, tx| open(s, file(SOURCE_PATH, Some(120), false), Some(tx)));
    settle(&mut rt, 4);
    let line = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("source-line-120"))
        .expect("line 120 drawn");
    assert!(line.visible[3] > 0., "line 120 is shown, not just prepared");
    assert!(rt.elements().iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|text| text.lines().any(|line| line == "120"))
    }));
    rt.update(|s, tx| open(s, file(IMAGE_PATH, None, false), Some(tx)));
    settle(&mut rt, 4);
    assert!(rect_of(&rt, "reader-picture").unwrap()[3] > 0.);
    rt.update(|s, tx| open(s, file(UNKNOWN_PATH, None, false), Some(tx)));
    settle(&mut rt, 4);
    assert!(top_of(&rt, "This file, 7 B, isn’t text this app can show.").is_some());
    let too_large = "/Work/large.log";
    let missing = "/Work/missing.txt";
    rt.update(|s, tx| {
        for (path, failure) in [
            (too_large, Failure::TooLarge(Some(12_000_000))),
            (missing, Failure::Missing),
        ] {
            let (words, retry) = rules::file_failure(failure);
            s.documents
                .samples
                .insert(path.into(), Reply::Failed(words, retry));
        }
        open(s, file(too_large, None, false), Some(tx));
    });
    settle(&mut rt, 4);
    assert!(top_of(&rt, "This file is 12 MB, too large to show here.").is_some());
    rt.update(|s, tx| open(s, file(missing, None, false), Some(tx)));
    settle(&mut rt, 4);
    assert!(top_of(&rt, "The file isn’t there anymore.").is_some());
}

#[test]
fn a_relative_document_link_opens_the_file_beside_it() {
    let mut rt = window_of((1250., 850.));
    rt.update(|s, _| standalone(s, MARKDOWN_PATH, None));
    settle(&mut rt, 4);
    link(&mut rt, "season notes");
    settle(&mut rt, 3);
    assert!(shows(&rt, &file(SIDE_PATH, None, true)));
    assert!(top_of(&rt, "Season notes").is_some());
    key(&mut rt, Key::Escape);
    assert!(shows(&rt, &file(MARKDOWN_PATH, None, true)));
}

#[test]
fn a_chat_link_that_leads_nowhere_opens_nothing() {
    let mut rt = window_of((1250., 850.));
    chat(&mut rt, "[not a destination](unknown:unhandled)".into());
    link(&mut rt, "not a destination");
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "an unknown link must not open a dialog"
    );
    assert!(rt.state.documents.reads.is_empty());
}

#[test]
fn an_artifact_link_opens_the_artifact_and_an_ask_link_opens_the_ask() {
    let mut rt = window_of((1250., 850.));
    let mut ids = None;
    rt.update(|s, _| ids = Some((artifact(s), ask(s))));
    let (artifact, ask) = ids.unwrap();
    chat(
        &mut rt,
        format!("[Stored report]({artifact}) and [Question]({ask})"),
    );
    link(&mut rt, "Stored report");
    settle(&mut rt, 3);
    assert!(shows(&rt, &Document::Artifact { id: artifact }));
    assert!(top_of(&rt, "Artifact planting plan.md").is_some());
    key(&mut rt, Key::Escape);
    link(&mut rt, "Question");
    assert!(matches!(&*rt.state.windows.first().dialog, Some(Dialog::Ask(view)) if view.id == ask));
}

#[test]
fn attachments_replace_details_and_step_without_displacing_the_answers() {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| attached(s, None));
    settle(&mut rt, 3);
    hit(&mut rt, "attachment-0");
    settle(&mut rt, 3);
    assert!(top_of(&rt, "1 of 7").is_some());
    assert!(rect_of(&rt, "previous-file").is_none());
    key(&mut rt, Key::Left);
    assert!(top_of(&rt, "1 of 7").is_some());
    hit(&mut rt, "next-file");
    assert!(top_of(&rt, "2 of 7").is_some());
    assert!(top_of(&rt, rules::PAGE_SOURCE_FALLBACK).is_some());
    // A screen reader is told which of Page and Source is showing.
    let showing = |rt: &Runtime<App>| {
        ["Page", "Source"].map(|name| {
            let key = format!("document-face-{name}");
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some(key.as_str()) && e.item_selected)
        })
    };
    assert_eq!(showing(&rt), [true, false]);
    hit(&mut rt, "document-face-Source");
    settle(&mut rt, 3);
    assert_eq!(showing(&rt), [false, true]);
    assert!(rt.elements().iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|text| text.starts_with("<!doctype html>"))
    }));
    hit(&mut rt, "previous-file");
    assert!(top_of(&rt, "1 of 7").is_some());
    key(&mut rt, Key::Text("1".into()));
    assert!(top_of(&rt, "Press again to answer").is_some());
    hit(&mut rt, "close-attachment");
    assert!(rect_of(&rt, "attachment-0").is_some());
    key(&mut rt, Key::Text("o".into()));
    assert!(top_of(&rt, "1 of 7").is_some());
    key(&mut rt, Key::Escape);
    assert!(rect_of(&rt, "attachment-0").is_some());
}

#[test]
fn a_held_pdf_keeps_its_kind_when_history_reopens_it_without_the_list() {
    use alfonso_core::wire::artifacts::Kind;

    for known in [Some(Kind::Pdf), None] {
        let mut rt = window_of((1250., 850.));
        let document = Document::Held {
            name: "Notes".into(),
            mime: "application/octet-stream".into(),
            bytes: Arc::from(&b"A file with no type in its name or media type"[..]),
            known,
        };
        rt.update(|s, tx| open_held_artifact(s, document.clone(), "held-notes".into(), tx));
        settle(&mut rt, 3);
        let check = |rt: &Runtime<App>| {
            assert!(shows(rt, &document));
            let Some(Dialog::Document(view)) = &*rt.state.windows.first().dialog else {
                panic!("the document must be open");
            };
            assert_eq!(view.mime.as_deref(), Some("application/octet-stream"));
            if known.is_some() {
                assert!(matches!(view.shape, Some(rules::Shape::Pdf)));
            } else {
                assert!(matches!(view.shape, Some(rules::Shape::Source)));
            }
        };
        check(&rt);
        hit(&mut rt, crate::dialog::CLOSE_BUTTON);
        settle(&mut rt, 2);
        assert!(rt.state.windows.first().dialog.is_none());
        rt.update(|s, tx| s.go(false, tx));
        settle(&mut rt, 3);
        check(&rt);
    }
}

#[test]
fn back_reopens_a_closed_reader_and_returns_an_ask_to_details_first() {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| standalone(s, SOURCE_PATH, Some(120)));
    settle(&mut rt, 4);
    hit(&mut rt, crate::dialog::CLOSE_BUTTON);
    settle(&mut rt, 2);
    rt.update(|s, tx| s.go(false, tx));
    settle(&mut rt, 3);
    assert!(shows(&rt, &file(SOURCE_PATH, Some(120), false)));
    key(&mut rt, Key::Escape);
    rt.update(|s, _| attached(s, None));
    settle(&mut rt, 3);
    hit(&mut rt, "attachment-0");
    settle(&mut rt, 3);
    assert!(matches!(
        rt.state.place().dialogs.last(),
        Some(Shown::Ask {
            reading: Some(0),
            ..
        })
    ));
    rt.update(|s, tx| s.go(false, tx));
    settle(&mut rt, 3);
    assert!(matches!(
        rt.state.place().dialogs.last(),
        Some(Shown::Ask { reading: None, .. })
    ));
    assert!(rect_of(&rt, "attachment-0").is_some());
}

fn controls(rt: &mut Runtime<App>) {
    hit(rt, "reader-copy-path");
    shortcut(rt, 'o', false);
    let key = file_menu_key(active(&rt.state, crate::state::FIRST).unwrap());
    hit(rt, &key);
    settle(rt, 3);
    hit(rt, "menu-item-2");
    settle(rt, 2);
    link(rt, "weather report");
}

#[test]
fn a_script_driven_window_opens_nothing_outside_itself() {
    let mut rt = window_of((1250., 850.));
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        s.documents.outside = Some(Vec::new());
        standalone(s, MARKDOWN_PATH, None);
    });
    settle(&mut rt, 4);
    controls(&mut rt);
    assert!(
        rt.state.documents.outside.as_ref().unwrap().is_empty(),
        "scripted controls must not reach the stand-in"
    );
}

#[test]
fn real_presses_ask_for_one_copy_open_reveal_or_web_action_each() {
    let mut rt = window_of((1250., 850.));
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.documents.outside = Some(Vec::new());
        standalone(s, MARKDOWN_PATH, None);
    });
    settle(&mut rt, 4);
    controls(&mut rt);
    use rules::FileCommand::*;
    assert_eq!(
        rt.state.documents.outside.as_ref().unwrap(),
        &[
            Action::File(CopyPath, None),
            Action::File(OpenInDefaultApp, None),
            Action::File(OpenIn, None),
            Action::File(ShowInFolder, None),
            Action::Web("https://example.org/weather".into()),
        ]
    );
}

#[test]
fn the_margin_goes_under_a_narrow_markdown_and_beside_a_wide_one() {
    for (width, below) in [(650., true), (1250., false)] {
        let mut rt = window_of((width, 850.));
        rt.update(|s, _| standalone(s, MARKDOWN_PATH, None));
        settle(&mut rt, 4);
        let scroll = rect_of(&rt, "reader-markdown").unwrap();
        let document = rect_of(&rt, "noted-document").unwrap();
        let margin = rect_of(&rt, "notes-margin").unwrap();
        let dialog = rect_of(&rt, crate::dialog::SURFACE).unwrap();
        assert!(
            (margin[0] + margin[2] - dialog[0] - dialog[2]).abs() <= 1.,
            "its ground ends at the dialog's edge: {margin:?} in {dialog:?}"
        );
        if below {
            assert!(
                (document[2] - scroll[2]).abs() <= 1.,
                "document gets the full width {document:?} in {scroll:?}"
            );
            assert!(margin[1] >= document[1] + document[3] - 1.);
        } else {
            assert!(margin[0] >= document[0] + document[2] - 1.);
            assert!((margin[1] - document[1]).abs() <= 1.);
        }
    }
}

#[test]
fn the_document_comment_moves_below_a_tight_ask_header() {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| revision(s, None, false));
    settle(&mut rt, 3);
    assert!(rect_of(&rt, "comment-whole-document").is_none());
    hit(&mut rt, "reader-as-it-was");
    settle(&mut rt, 3);

    let detail = rect_of(&rt, "document-detail").unwrap();
    let comment = rect_of(&rt, "comment-whole-document").unwrap();
    assert!(
        comment[1] >= detail[1] + detail[3],
        "the whole-document comment must move below the file type: {comment:?} vs {detail:?}"
    );

    rt.update(|s, _| standalone(s, MARKDOWN_PATH, None));
    settle(&mut rt, 3);
    let name = rect_of(&rt, "document-name").unwrap();
    let comment = rect_of(&rt, "comment-whole-document").unwrap();
    assert!(
        comment[1] < name[1] + name[3],
        "a wide reader fits one header row"
    );
}

/// Source offers no comment on the whole document, so the header's controls
/// change when the person flips the switch; the switch itself must not move.
fn assert_switch_stays_put(rt: &mut Runtime<App>, reader: &str) {
    assert!(rect_of(rt, "comment-whole-document").is_some(), "{reader}");
    let before = rect_of(rt, "document-face-Formatted").expect(reader);
    hit(rt, "document-face-Source");
    settle(rt, 3);
    assert!(rect_of(rt, "comment-whole-document").is_none(), "{reader}");
    let after = rect_of(rt, "document-face-Formatted").expect(reader);
    assert!(
        (after[0] - before[0]).abs() <= 0.5 && (after[1] - before[1]).abs() <= 0.5,
        "{reader}: the switch moved from {before:?} to {after:?}"
    );
}

#[test]
fn the_formatted_source_switch_stays_put_when_it_is_flipped() {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| standalone(s, MARKDOWN_PATH, None));
    settle(&mut rt, 3);
    assert_switch_stays_put(&mut rt, "the document dialog");

    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| revision(s, None, false));
    settle(&mut rt, 3);
    hit(&mut rt, "reader-as-it-was");
    settle(&mut rt, 3);
    assert_switch_beside_the_name(&rt, "Formatted");
    assert_switch_stays_put(&mut rt, "a file beside its ask");
    assert_switch_beside_the_name(&rt, "Source");
}

/// Beside an ask the switch follows the file's name and type on their line,
/// whatever the header's other end holds.
fn assert_switch_beside_the_name(rt: &Runtime<App>, face: &str) {
    let name = rect_of(rt, "document-name").unwrap();
    let text_end = rect_of(rt, "document-detail").map_or(0., |detail| detail[0] + detail[2]);
    let switch = rect_of(rt, "document-face-Formatted").unwrap();
    let gap = switch[0] - (name[0] + name[2]).max(text_end);
    assert!(
        (0. ..=12.).contains(&gap) && switch[1] < name[1] + name[3],
        "in {face} the switch {switch:?} is not beside the name {name:?}"
    );
}

#[test]
fn a_markdown_table_fills_the_width_of_its_text() {
    let mut rt = window_of((1250., 850.));
    rt.update(|s, _| standalone(s, MARKDOWN_PATH, None));
    settle(&mut rt, 4);
    let document = rect_of(&rt, "noted-document").unwrap();
    let table = rt
        .elements()
        .into_iter()
        .find(|e| e.role == "table" && e.visible[3] > 0.)
        .expect("the plan's table is drawn")
        .visible;
    // The sample document's table has two short columns: left to its
    // content it is a fraction of the page. The document's own padding is the only room
    // between a full-width table and the document's edges.
    assert!(
        table[2] >= document[2] * 0.8,
        "the table {table:?} hugs its content inside the document {document:?}"
    );
}

/// A level-two heading keeps 0.35 times its size below it and 1.6 times
/// its size between the preceding paragraph and its first line.
#[test]
fn a_heading_keeps_space_proportional_to_its_size() {
    let mut rt = window_of((1250., 850.));
    rt.update(|s, _| standalone(s, MARKDOWN_PATH, None));
    settle(&mut rt, 4);
    let block = |starts: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.text.as_deref().is_some_and(|t| t.starts_with(starts)) && !e.exiting)
            .unwrap_or_else(|| panic!("\"{starts}\" is drawn"))
            .rect
    };
    let title = block("Planting plan");
    let lead = block("The north bed");
    let section = block("Before planting");
    // The reader's text is 14 points, so the title is 25.2 points and the
    // section's heading 18.67.
    let below_title = lead[1] - (title[1] + title[3]);
    let above_section = section[1] - (lead[1] + lead[3]);
    assert!(
        (below_title - 25.2 * 0.35).abs() <= 1.,
        "{below_title} points under the title {title:?}, before {lead:?}"
    );
    assert!(
        (above_section - 14. * 4. / 3. * 1.6).abs() <= 1.,
        "{above_section} points over the section's heading {section:?}, after {lead:?}"
    );
}

/// A reply in a chat is drawn with the same look of formatted text as a
/// document, so its table fills the reply's column too.
#[test]
fn a_table_in_a_reply_fills_the_replys_column() {
    let mut rt = window_of((1250., 850.));
    chat(
        &mut rt,
        "Two beds:\n\n| Row | Plant |\n|---|---|\n| North | Peas |\n".into(),
    );
    let reply = rect_of(&rt, "said-reader-links").unwrap();
    let table = rt
        .elements()
        .into_iter()
        .find(|e| e.role == "table" && e.visible[3] > 0.)
        .expect("the reply's table is drawn")
        .visible;
    assert!(
        table[2] >= reply[2] * 0.85,
        "the table {table:?} hugs its content inside the reply {reply:?}"
    );
}

/// A table too wide for its text narrows its long column and keeps a short
/// one on one line, with a rule between the columns.
#[test]
fn a_wide_table_keeps_its_short_column_whole_and_rules_its_columns() {
    let mut rt = window_of((760., 850.));
    chat(
        &mut rt,
        concat!(
            "| Oven id | What happened |\n|---|---|\n",
            "| oven 7 | The kitchen refused the order because another cake was using its only free tin ",
            "for half an hour, and the whole batch then started again from its first step |\n",
        )
        .into(),
    );
    let drawn = rt.elements();
    let words = |text: &str| {
        drawn
            .iter()
            .find(|e| e.text.as_deref() == Some(text) && !e.exiting)
            .unwrap_or_else(|| panic!("\"{text}\" is drawn"))
    };
    let short = words("oven 7");
    let line = short
        .text_style
        .as_ref()
        .expect("text has a style")
        .line_height;
    let height = short.text_size.expect("text has a size")[1];
    assert!(
        (height / line).round() == 1.,
        "the short cell stays on one line: {height} points of {line}-point lines"
    );
    let long_cell = drawn
        .iter()
        .find(|e| e.role == "cell" && e.path.ends_with("r0/c1"))
        .expect("the long cell is drawn");
    assert!(
        long_cell.rect[3] > 2. * line,
        "the long cell wraps: {:?}",
        long_cell.rect
    );
    assert!(
        drawn.iter().any(|e| {
            e.path.ends_with("r0/c1/rule")
                && e.fill == rt.state.palette.rule_2
                && e.rect[0] == long_cell.rect[0]
                && e.rect[3] == long_cell.rect[3]
        }),
        "a line starts the second column"
    );
}

#[test]
fn showing_a_document_only_reads_once_and_a_failed_read_waits_for_a_press() {
    let mut rt = window_of((1250., 850.));
    rt.update(|s, _| {
        let path = "/Work/held.txt";
        s.documents.samples.insert(
            path.into(),
            Reply::Failed("This read did not answer.".into(), true),
        );
        s.documents.outside = Some(Vec::new());
        open(s, file(path, None, false), None);
        assert!(
            s.documents.reads.is_empty(),
            "a view not yet shown cannot read"
        );
    });
    settle(&mut rt, 8);
    assert_eq!(rt.state.documents.reads.len(), 1);
    assert!(top_of(&rt, "This read did not answer.").is_some());
    assert!(rt.state.documents.outside.as_ref().unwrap().is_empty());
    hit(&mut rt, "reader-retry");
    settle(&mut rt, 5);
    assert_eq!(rt.state.documents.reads.len(), 2);
}

/// A document starts its read from the poll once its view shows, and the
/// view first shows in a draw, after that frame's poll has run. So that
/// draw asks at once for the next frame, whose poll starts the read, though
/// nothing else wakes the window.
#[test]
fn an_opened_document_is_read_by_the_poll_of_the_frame_right_after_it_shows() {
    let mut rt = window_of((1250., 850.));
    rt.update(|s, _| {
        let path = "/Work/held.txt";
        s.documents.samples.insert(
            path.into(),
            Reply::Failed("This read did not answer.".into(), true),
        );
        open(s, file(path, None, false), None);
    });
    for _ in 0..10 {
        rt.frame(0.);
        if rect_of(&rt, "document-view").is_some() {
            break;
        }
    }
    assert!(
        rect_of(&rt, "document-view").is_some(),
        "the document shows"
    );
    assert!(
        rt.state.documents.reads.is_empty(),
        "the poll of the frame that first showed the view ran before it showed"
    );
    assert!(
        crate::screen_tests::next_frame_due(&rt),
        "the frame that showed the document asked for no next frame, so its read waits for something else to wake the window"
    );
    rt.frame(0.);
    assert_eq!(
        rt.state.documents.reads.len(),
        1,
        "the next frame's poll starts the read"
    );
}

#[test]
fn a_twenty_thousand_line_file_builds_only_rows_near_the_viewport() {
    let mut rt = window_of((1250., 850.));
    rt.update(|s, _| {
        crate::pane_alone(s, crate::views::Component::Board);
        files(s, 20_000);
        open(s, file(SOURCE_PATH, Some(12_000), false), None);
    });
    settle(&mut rt, 4);
    let count = rt
        .elements()
        .iter()
        .filter(|element| {
            element
                .key
                .as_ref()
                .is_some_and(|key| key.starts_with("source-block-"))
        })
        .count();
    assert!((1..30).contains(&count), "{count} source blocks built");
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("source-line-12000") && e.visible[3] > 0.)
    );
    let [x, y, w, h] = rect_of(&rt, "document-source-1").unwrap();
    let mut millis = Vec::new();
    for _ in 0..12 {
        let start = Instant::now();
        rt.wheel(x + w / 2., y + h / 2., -75.);
        rt.frame(1. / 60.);
        millis.push(start.elapsed().as_secs_f64() * 1000.);
    }
    millis.sort_by(f64::total_cmp);
    eprintln!(
        "20,000 source lines: {count} {}-line blocks built, wheel + frame median {:.2} ms, max {:.2} ms (12 samples)",
        super::draw::SOURCE_BLOCK,
        millis[6],
        millis[11]
    );
}

#[test]
fn javascript_attachment_keeps_its_colours_when_the_name_arrives_after_the_code() {
    let title = "New mail for one address: flow.js";
    let mime = "text/javascript";
    let js = "const STATE_KEY = 'mail';\nfunction titleFor(address) { return address; }\n";
    for late in [false, true] {
        let mut rt = window_of((1250., 850.));
        let id = "art_00000008";
        rt.update(move |s, tx| {
            if late {
                s.documents.samples.insert(
                    id.into(),
                    Reply::Stored(None, content(mime, js.as_bytes().to_vec())),
                );
            } else {
                hold_artifact(s, id, title, mime, js.as_bytes().to_vec());
            }
            open(s, Document::Artifact { id: id.into() }, Some(tx));
        });
        settle(&mut rt, 5);
        assert!(rect_of(&rt, "source-code-1").is_some());
        if late {
            assert_eq!(
                active(&rt.state, crate::state::FIRST).unwrap().title,
                "Artifact"
            );
            rt.update(move |s, _| {
                let view = active_mut(&mut s.windows.first_mut().dialog).unwrap();
                let (send, recv) = std::sync::mpsc::channel();
                view.description = Some(recv);
                send.send(Some(Described {
                    made_by: None,
                    kind: "file".into(),
                    title: title.into(),
                    mime: mime.into(),
                    url: None,
                    byte_count: Some(js.len() as u64),
                    source_path: Some("/work/example/flow.js".into()),
                }))
                .unwrap();
            });
            settle(&mut rt, 5);
        }
        let view = active(&rt.state, crate::state::FIRST).unwrap();
        assert_eq!(view.title, title);
        let Body::Source { lines, syntax, .. } = &view.body else {
            panic!("not source")
        };
        let spans = syntax.get().unwrap().spans(
            &crate::palette::syntax_theme(&rt.state.kit),
            0,
            lines[0].len(),
        );
        let inks = spans.iter().filter_map(|s| s.color).collect::<Vec<_>>();
        assert!(
            inks.iter().any(|ink| *ink != inks[0]),
            "no JavaScript colours after the filename arrived: late={late}"
        );
    }
}

#[test]
fn rust_source_wraps_under_one_number_and_uses_the_markdown_syntax_colours() {
    let mut rt = window_of((1000., 700.));
    rt.update(|s, _| source_width(s, Some(alfonso_core::panes::ask_dialog::NARROWEST)));
    settle(&mut rt, 4);
    let elements = rt.elements();
    let line = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("source-code-3"))
        .unwrap();
    let next = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("source-code-4"))
        .unwrap();
    let height = line.text_style.as_ref().unwrap().line_height;
    assert!(
        line.text_size.unwrap()[1] > 2. * height,
        "the long line did not wrap"
    );
    assert!(next.rect[1] > line.rect[1] + 2. * height);
    let numbered = |number| {
        elements
            .iter()
            .filter(|e| e.path.contains("document-source-") && e.text.as_deref() == Some(number))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        numbered("3").len(),
        1,
        "wrapped rows must not repeat the number"
    );
    assert_eq!(numbered("3")[0].rect[1], line.rect[1]);
    assert_eq!(numbered("4")[0].rect[1], next.rect[1]);
    let Body::Source { lines, syntax, .. } = &active(&rt.state, crate::state::FIRST).unwrap().body
    else {
        panic!("source not shown")
    };
    let theme = rune_kit::syntax::SyntaxTheme::from_kit(&rt.state.kit);
    let spans = syntax.get().unwrap().spans(&theme, 2, lines[2].len());
    let colours = spans
        .iter()
        .filter_map(|span| span.color)
        .collect::<Vec<_>>();
    assert!(
        colours.iter().any(|ink| *ink != colours[0]),
        "the visible Rust line has fewer than two syntax colours"
    );
}

#[test]
fn source_menu_copy_takes_the_selected_words_without_a_line_number() {
    use crate::screen_tests::menus::{labels, pick, secondary};
    let mut rt = window_of((1200., 800.));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    rt.update(|s, _| source_width(s, None));
    settle(&mut rt, 4);
    let line = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("source-code-2"))
        .unwrap();
    let start = line.text.as_deref().unwrap().find("north_path").unwrap();
    rt.update(|_, tx| tx.select_text(line.path, start..start + "north_path".len()));
    settle(&mut rt, 2);
    secondary(&mut rt, line.visible);
    assert_eq!(labels(&rt), ["Copy"]);
    pick(&mut rt, "Copy");
    assert_eq!(clipboard.content().unwrap().text(), "north_path");
}

fn copy_source_file(name: &str, mime: &str, exact: &str) -> Runtime<App> {
    let mut rt = window_of((1200., 800.));
    let document = Document::Held {
        known: None,
        name: name.into(),
        mime: mime.into(),
        bytes: Arc::from(exact.as_bytes()),
    };
    rt.update(|s, tx| open(s, document, Some(tx)));
    settle(&mut rt, 4);
    rt
}

fn drag_source(rt: &mut Runtime<App>, first: &str, last: &str) {
    let point = |line: &str, end: bool| {
        let line = rt
            .elements()
            .into_iter()
            .find(|el| el.key.as_deref() == Some(line) && el.visible[3] > 0.)
            .expect("the source line is visible");
        let [x, y, w, h] = line.visible;
        let text_width = line.text_size.expect("measured source text")[0];
        (
            x + if end { text_width.min(w) - 0.5 } else { 0.5 },
            y + h / 2.,
        )
    };
    let (a, b) = (point(first, false), point(last, true));
    rt.pointer_move(a.0, a.1);
    rt.pointer_down(a.0, a.1);
    rt.frame(0.);
    rt.pointer_move(b.0, b.1);
    rt.frame(0.);
    rt.pointer_up(b.0, b.1);
    settle(rt, 2);
}

#[test]
fn copy_source_markdown_keeps_blank_lines_and_crlf() {
    let exact = "\r\n# Orchard\r\n\r\nA row of trees.  \r\n\r\n";
    let mut rt = copy_source_file("orchard.md", "text/markdown", exact);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    hit(&mut rt, "document-face-Source");
    settle(&mut rt, 3);
    drag_source(&mut rt, "source-code-2", "source-code-4");
    shortcut(&mut rt, 'a', false);
    shortcut(&mut rt, 'c', false);
    assert_eq!(clipboard.content().unwrap().text(), exact);
}

#[test]
fn copy_source_code_keeps_the_file_including_lines_never_drawn() {
    let beginning = "fn orchard() {\n\n\n\tlet trees = 8;";
    let exact = format!(
        "{beginning}\n{} }}",
        "\t// a row of trees  \n\n".repeat(1_000)
    );
    let mut rt = copy_source_file("orchard.rs", "text/plain", &exact);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    assert!(rect_of(&rt, "source-code-1000").is_none());

    drag_source(&mut rt, "source-code-1", "source-code-4");
    shortcut(&mut rt, 'c', false);
    assert_eq!(clipboard.content().unwrap().text(), beginning);

    shortcut(&mut rt, 'a', false);
    shortcut(&mut rt, 'c', false);
    assert_eq!(clipboard.content().unwrap().text(), exact);
}

#[test]
fn a_work_link_in_the_reader_and_chat_opens_the_row_or_says_why_it_cannot() {
    let mut rt = window_of((1250., 850.));
    let transcript = "wi_abcdabcd";
    let chart = "wi_abcdabc1";
    let waiting = "wi_abcdabc2";
    let missing = "wi_abcdabc3";
    let body = format!(
        "[Open worker]({transcript}) · [Open run]({chart}) · [Open queued]({waiting}) · [Open missing]({missing})"
    );
    rt.update(|s, tx| {
        let agent = crate::dialog::work::scene::seed(s, false);
        let items = s.model.work.get_mut(&agent).unwrap();
        items[0].id = transcript.into();
        items[2].id = chart.into();
        let mut queued = items[0].clone();
        queued.id = waiting.into();
        queued.session = None;
        queued.executions.clear();
        items.push(queued);
        s.documents.samples.insert(
            MARKDOWN_PATH.into(),
            Reply::File(body.as_bytes().to_vec().into()),
        );
        s.work_row_reads = Some(Default::default());
        open(s, file(MARKDOWN_PATH, None, true), Some(tx));
    });
    settle(&mut rt, 4);
    link(&mut rt, "Open queued");
    assert!(top_of(&rt, "This work hasn’t started yet.").is_some());
    link(&mut rt, "Open missing");
    assert!(top_of(&rt, crate::dialog::work::lookup::FINDING).is_some());
    rt.update(|s, _| {
        let reads = s.work_row_reads.as_mut().unwrap();
        assert_eq!(reads.calls.len(), 1);
        assert_eq!(
            reads.calls[0].1,
            serde_json::json!({"method":"work.row", "params":{"id":missing}})
        );
        reads
            .replies
            .pop_front()
            .unwrap()
            .send(alfonso_core::wire::work_row::Outcome::NotFound)
            .unwrap();
    });
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while top_of(&rt, crate::dialog::work::lookup::NOT_FOUND).is_none() {
        assert!(
            Instant::now() < deadline,
            "the work lookup did not show not found"
        );
        rt.frame(0.);
    }
    link(&mut rt, "Open worker");
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::Work(_))
    ));
    key(&mut rt, Key::Escape);
    chat(&mut rt, body);
    link(&mut rt, "Open run");
    assert!(
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::RunChart(opened)) if opened.run == "consult-run")
    );
    assert_eq!(rt.state.work_row_reads.as_ref().unwrap().calls.len(), 1);
}

#[test]
fn sent_pictures_share_one_square_frame_and_still_open_the_document() {
    use alfonso_core::panes::chat_files::SENT_PICTURE_SIDE;

    let mut rt = window_of((1250., 850.));
    let mut host = None;
    let digest = "0".repeat(64);
    rt.update(|s, _| {
        host = Some(crate::chat::files::scene_sent_pictures(s, true));
        s.documents.samples.insert(
            digest.clone(),
            Reply::ChatFile(
                "image/png".into(),
                alfonso_core::attachments::sample_png(360, 160),
            ),
        );
    });
    settle(&mut rt, 4);
    for (index, shape) in ["wide", "tall", "small", "unmeasured", "loading"]
        .into_iter()
        .enumerate()
    {
        let [_, _, w, h] = rect_of(&rt, &format!("message-file-{index}"))
            .unwrap_or_else(|| panic!("the {shape} picture's frame isn't drawn"));
        assert_eq!((w, h), (SENT_PICTURE_SIDE, SENT_PICTURE_SIDE), "{shape}");
    }
    let wide = labelled(&rt, "Open Northern ridge panorama.png").unwrap();
    click(&mut rt, wide);
    settle(&mut rt, 4);
    assert!(shows(
        &rt,
        &Document::ChatFile {
            chat: host.unwrap(),
            sha256: digest,
            name: "Northern ridge panorama.png".into(),
            mime: Some("image/png".into()),
        }
    ));
    assert!(rect_of(&rt, "reader-picture").is_some());
}

/// A sent picture whose bytes don't decode draws, in its frame, the mark
/// that says it can't be shown, never an empty box.
#[test]
fn a_sent_picture_that_can_t_be_decoded_draws_its_mark() {
    use alfonso_core::panes::reader::PICTURE_CANT_SHOW;

    let mut rt = window_of((1250., 850.));
    rt.update(|s, _| {
        crate::chat::files::scene_sent_pictures_one_unreadable(s, 0);
    });
    settle(&mut rt, 4);
    let [x, y, w, h] = rect_of(&rt, "message-file-0").expect("the picture's frame is drawn");
    let mark = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("picture-cannot-show"))
        .expect("the frame draws the mark");
    assert_eq!(mark.label.as_deref(), Some(PICTURE_CANT_SHOW));
    let [mx, my, mw, mh] = mark.rect;
    assert!(
        mx >= x && my >= y && mx + mw <= x + w + 0.5 && my + mh <= y + h + 0.5,
        "the mark sits in the picture's frame"
    );
}

#[test]
fn chat_chips_open_the_exact_chat_and_checksum_once_even_for_same_named_files() {
    let mut rt = window_of((1250., 850.));
    let mut host = None;
    rt.update(|s, _| {
        host = Some(crate::chat::files::scene_chips(s, true));
        s.documents.samples.insert(
            "a".repeat(64),
            Reply::ChatFile("text/plain".into(), b"North path open".to_vec()),
        );
        s.documents.samples.insert(
            "b".repeat(64),
            Reply::ChatFile(
                "image/png".into(),
                alfonso_core::attachments::sample_png(144, 96),
            ),
        );
    });
    let host = host.unwrap();
    settle(&mut rt, 4);
    let element = |rt: &Runtime<App>, i| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(&format!("message-file-{i}")))
            .unwrap()
    };
    let description = element(&rt, 2);
    assert_ne!(
        description.role, "button",
        "a file with no checksum must not be a button"
    );
    assert!(!description.focusable);
    click(&mut rt, description.visible);
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(rt.state.documents.reads.is_empty());
    for (index, digest, mime) in [
        (0, "a".repeat(64), "text/plain"),
        (1, "b".repeat(64), "image/png"),
    ] {
        let chip = element(&rt, index);
        assert_eq!(chip.role, "button");
        assert_eq!(chip.label.as_deref(), Some("Open survey.txt"));
        assert!(chip.focusable);
        click(&mut rt, chip.visible);
        settle(&mut rt, 6);
        let want = Document::ChatFile {
            chat: host.clone(),
            sha256: digest,
            name: "survey.txt".into(),
            mime: Some(mime.into()),
        };
        assert!(shows(&rt, &want));
        assert_eq!(rt.state.documents.reads.len(), index + 1);
        assert_eq!(rt.state.documents.reads.last(), Some(&want));
        if index == 1 {
            assert!(rect_of(&rt, "reader-picture").is_some());
        }
        key(&mut rt, Key::Escape);
    }
}

#[test]
fn kept_rows_document_source() {
    use crate::screen_tests::kept_rows::List;

    let mut rt = window_of((1250., 850.));
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        files(s, 400);
        open(s, file(SOURCE_PATH, Some(100), false), None);
    });
    settle(&mut rt, 8);
    let visible = |rt: &Runtime<App>, line: &str| {
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(line) && e.visible[3] > 0.)
    };
    assert!(visible(&rt, "source-line-100"));
    assert!(rect_of(&rt, "source-line-400").is_none());
    let _baseline = List::DocumentSource.measure(&mut rt, "document source", None);
    let before = List::DocumentSource.count();
    rt.update(|s, _| open(s, file(SOURCE_PATH, Some(300), false), None));
    settle(&mut rt, 8);
    assert!(List::DocumentSource.count() > before);
    assert!(visible(&rt, "source-line-300"));
}

mod picture_zoom_tests;
