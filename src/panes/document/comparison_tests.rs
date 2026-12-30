use rune::{Key, KeyEvent, Mods, Runtime};

use super::{active, open, rules, scenes};
use crate::{
    dialog::SURFACE,
    panes::ask_dialog,
    screen_tests::{click, rect_of, settle, top_of, window_of},
    state::App,
};

fn document(size: (f32, f32), embedded: bool, seen: bool, comparable: bool) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, tx| {
        let (old, new) = scenes::revision_text(false);
        let (ask, document) = scenes::revised_attachment(s, &old, &new, seen, comparable, false);
        if embedded {
            ask_dialog::open(s, crate::dialog::one_holder::By::Press(tx), &ask);
            ask_dialog::set_reading(s, Some(0), Some(tx));
        } else {
            open(s, document, Some(tx));
        }
    });
    settle(&mut rt, 4);
    rt.update(|_, tx| tx.focus(SURFACE, false));
    rt.frame(0.);
    rt
}

fn letter(rt: &mut Runtime<App>, key: &str) {
    rt.key(KeyEvent {
        key: Key::Text(key.into()),
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn press(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("missing control {key}"));
    click(rt, rect);
    settle(rt, 2);
}

fn count(rt: &Runtime<App>, place: &str) {
    let actual = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("reader-changes-count"))
        .unwrap();
    assert_eq!(
        actual.label.as_deref(),
        Some(place),
        "place in the comparison bar"
    );
}

#[test]
fn compared_markdown_marks_added_removed_and_changed_paragraphs_and_their_words() {
    let mut rt = document((1728., 1080.), false, true, true);
    count(&rt, "5 changes · 1 of 5");
    assert!(
        top_of(&rt, "Crossing the bay").is_some(),
        "the newer heading is formatted without the Markdown marker"
    );
    assert!(top_of(&rt, "Removed paragraph").is_some());
    letter(&mut rt, "n");
    assert!(top_of(&rt, "Changed paragraph").is_some());
    let marks: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            e.key.as_deref().is_some_and(|key| {
                key.starts_with("change-removed-word-7-") || key.starts_with("change-added-word-7-")
            }) && e.visible[2] > 0.
                && e.visible[3] > 0.
        })
        .collect();
    assert!(
        marks
            .iter()
            .any(|el| el.key.as_ref().unwrap().contains("removed-word")),
        "the replaced word has a rendered mark"
    );
    assert!(
        marks
            .iter()
            .any(|el| el.key.as_ref().unwrap().contains("added-word")),
        "the replacement word has a rendered mark"
    );
    letter(&mut rt, "n");
    assert!(top_of(&rt, "Added paragraph").is_some());
    assert!(top_of(&rt, "Added heading").is_some());
    assert!(top_of(&rt, "Added list item").is_some());
}

#[test]
fn the_fold_counts_unchanged_blocks_and_a_press_opens_it() {
    let mut rt = document((1400., 960.), true, true, true);
    letter(&mut rt, "u");
    assert!(top_of(&rt, "⋯ 3 unchanged blocks").is_some());
    assert!(top_of(&rt, "Carry drinking water for the whole crew.").is_none());
    press(&mut rt, "open-fold-3");
    assert!(top_of(&rt, "⋯ 3 unchanged blocks").is_none());
    assert!(top_of(&rt, "Carry drinking water for the whole crew.").is_some());
}

#[test]
fn next_and_previous_wrap_reveal_and_outline_the_current_change() {
    let mut rt = document((1200., 650.), true, true, true);
    let outlined = |rt: &Runtime<App>, tag: &str| {
        let ink = rt.state.palette.picked_rule;
        rt.elements().into_iter().any(|e| {
            e.key
                .as_ref()
                .is_some_and(|key| key.starts_with("change-mark-"))
                && e.label
                    .as_deref()
                    .is_some_and(|label| label.starts_with(tag))
                && e.border_color == Some(ink)
                && e.visible[3] > 0.
        })
    };
    assert!(outlined(&rt, "Removed paragraph"));
    letter(&mut rt, "p");
    count(&rt, "5 changes · 5 of 5");
    assert!(
        outlined(&rt, "Added list item"),
        "the last change was scrolled into view and outlined"
    );
    letter(&mut rt, "n");
    count(&rt, "5 changes · 1 of 5");
    assert!(
        outlined(&rt, "Removed paragraph"),
        "the first change was scrolled back into view"
    );
    press(&mut rt, "changes-step-n");
    count(&rt, "5 changes · 2 of 5");
    assert!(outlined(&rt, "Changed paragraph"));
}

#[test]
fn source_lines_hide_the_scope_switch_until_formatted_returns() {
    let mut rt = document((1400., 960.), false, true, true);
    letter(&mut rt, "s");
    assert!(rect_of(&rt, "comparison-source").is_some());
    assert!(top_of(&rt, "- Retire the spare bell.").is_some());
    assert!(rect_of(&rt, "changes-scope-1").is_none());
    letter(&mut rt, "s");
    assert!(rect_of(&rt, "comparison-formatted").is_some());
    assert!(rect_of(&rt, "changes-scope-1").is_some());
}

#[test]
fn switching_scope_restores_the_whole_file_and_closes_open_folds() {
    let mut rt = document((1400., 960.), true, true, true);
    letter(&mut rt, "u");
    press(&mut rt, "open-fold-3");
    assert!(rect_of(&rt, "open-fold-3").is_none());
    letter(&mut rt, "u");
    assert!(
        top_of(&rt, "Carry drinking water for the whole crew.").is_some(),
        "the whole file shows"
    );
    letter(&mut rt, "u");
    assert!(
        rect_of(&rt, "open-fold-3").is_some(),
        "the opened fold closed on the scope switch"
    );
}

#[test]
fn comparison_heading_names_the_last_seen_version_or_the_older_label() {
    let rt = document((1400., 960.), false, true, true);
    assert!(top_of(&rt, "Changes since the version you last saw").is_some());
    let mut rt = document((1400., 960.), false, false, true);
    press(&mut rt, "reader-changes-since");
    let heading = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("reader-changes-heading"))
        .unwrap();
    assert!(
        heading
            .text
            .unwrap()
            .starts_with("Changes since Version 1 · ")
    );
}

#[test]
fn the_version_keys_leave_note_writing_alone_and_c_comments_on_a_selection() {
    let mut rt = document((1600., 960.), false, false, true);
    let passage = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.path.contains("document-note-markdown-")
                && e.text.as_deref() == Some("Crossing the bay")
        })
        .expect("a selectable heading in the newer file");
    rt.update(|_, tx| tx.select_text(passage.path, 0.."Crossing the bay".len()));
    settle(&mut rt, 2);
    letter(&mut rt, "c");
    assert!(
        rect_of(&rt, "note-text").is_some(),
        "c started a comment on the selected text"
    );
    assert!(
        active(&rt.state, crate::state::FIRST)
            .unwrap()
            .compare_from
            .is_none()
    );
    // Rune's text input normally consumes these letters first. Also exercise
    // the reader's handler with the real note field focused, in case the
    // focused control doesn't consume a key before it reaches the reader.
    rt.update(|s, tx| {
        assert!(tx.focus_within("note-fields"));
        for letter in ["c", "v", "n", "p", "s", "u"] {
            super::key(s, &KeyEvent { key: Key::Text(letter.into()), mods: Mods::default() }, tx);
            let view = active(s, tx.window_key()).unwrap();
            assert!(view.compare_from.is_none(), "{letter} switched versions while writing a note");
            assert!(matches!(&view.document, super::Document::Attachment { artifact, .. } if artifact == scenes::NEW_REVISION));
        }
    });
}

fn revised_picture(embedded: bool) -> Runtime<App> {
    revised(
        embedded,
        "image/png",
        [scenes::picture(), scenes::picture()],
    )
}

/// A revised file of the type `file_type` that the person saw an earlier version
/// of, as the ask's only attachment.
fn revised(embedded: bool, file_type: &str, versions: [Vec<u8>; 2]) -> Runtime<App> {
    use alfonso_core::{model::Attached, panes::document::attachment_at};
    let mut rt = window_of((1400., 960.));
    rt.update(|s, tx| {
        let (old, new) = scenes::revision_text(false);
        let (ask, _) = scenes::revised_attachment(s, &old, &new, true, true, false);
        let held = s.model.asks.iter_mut().find(|row| row.id == ask).unwrap();
        held.attachments[0].title = "Where it is offered".into();
        let Attached::File {
            mime, source_path, ..
        } = &mut held.attachments[0].what
        else {
            unreachable!("a stored file")
        };
        *mime = Some(file_type.into());
        *source_path = None;
        let document = attachment_at(held, 0).expect("stored attachment");
        for (key, bytes) in [scenes::OLD_REVISION, scenes::NEW_REVISION]
            .into_iter()
            .zip(versions)
        {
            let stored = super::Reply::Stored(None, scenes::content(file_type, bytes));
            s.documents.samples.insert(key.into(), stored);
        }
        if embedded {
            ask_dialog::open(s, crate::dialog::one_holder::By::Press(tx), &ask);
            ask_dialog::set_reading(s, Some(0), Some(tx));
        } else {
            open(s, document, Some(tx));
        }
    });
    settle(&mut rt, 4);
    rt.update(|_, tx| tx.focus(SURFACE, false));
    rt.frame(0.);
    rt
}

#[test]
fn a_revised_picture_opens_as_the_picture_and_offers_no_changes() {
    for embedded in [false, true] {
        let mut rt = revised_picture(embedded);
        assert!(
            active(&rt.state, crate::state::FIRST)
                .unwrap()
                .compare_from
                .is_none(),
            "the reader opened on a comparison it can't draw (beside an ask: {embedded})"
        );
        assert!(top_of(&rt, rules::NOT_COMPARABLE).is_none());
        assert!(
            rect_of(&rt, "reader-changes-since").is_none()
                && rect_of(&rt, "reader-as-it-was").is_none(),
            "a picture offers no switch to its changes"
        );
        assert!(
            rect_of(&rt, "reader-version-0").is_some()
                && rect_of(&rt, "reader-version-1").is_some(),
            "both versions can still be looked at"
        );
        letter(&mut rt, "c");
        assert!(
            active(&rt.state, crate::state::FIRST)
                .unwrap()
                .compare_from
                .is_none(),
            "c started a comparison of two pictures"
        );
        press(&mut rt, "reader-version-0");
        assert!(
            matches!(&active(&rt.state, crate::state::FIRST).unwrap().document, super::Document::Attachment { artifact, .. } if artifact == scenes::OLD_REVISION),
            "the earlier picture opens from its chip"
        );
    }
}

/// A person reads a page as the page. What changed in its HTML is for its
/// source, and its embedded pictures aren't spelled out there.
#[test]
fn a_revised_page_opens_as_the_page_and_shows_its_changes_only_in_its_source() {
    let html = |price: &str, picture: &str| {
        let data = picture.repeat(4096);
        format!("<!doctype html>\n<p>{price}</p>\n<img src=\"data:image/png;base64,{data}\">\n")
            .into_bytes()
    };
    let compares = |rt: &Runtime<App>| {
        let view = active(&rt.state, crate::state::FIRST).unwrap();
        view.compare_from.is_some()
    };
    let says = |rt: &Runtime<App>, words: &str| {
        let shown = rt.elements().into_iter().filter(|element| !element.exiting);
        shown
            .filter_map(|element| element.text)
            .any(|text| text.contains(words))
    };
    for embedded in [false, true] {
        let mut rt = revised(
            embedded,
            "text/html",
            [html("A month costs $1.", "A"), html("No price yet.", "B")],
        );
        assert!(!compares(&rt), "opened on its changes ({embedded})");
        assert!(rect_of(&rt, "reader-version-0").is_some());
        assert!(rect_of(&rt, "reader-changes-since").is_none());
        letter(&mut rt, "c");
        assert!(!compares(&rt), "c compared the pages' HTML ({embedded})");

        press(&mut rt, "document-face-Source");
        press(&mut rt, "reader-changes-since");
        settle(&mut rt, 4);
        assert!(compares(&rt));
        assert!(says(&rt, "\u{2212} <p>A month costs $1.</p>"));
        assert!(says(&rt, "+ <p>No price yet.</p>"));
        assert!(says(&rt, "base64,\u{2026}(3 KB, "));
        assert!(!says(&rt, &"A".repeat(300)) && !says(&rt, &"B".repeat(300)));

        press(&mut rt, "document-face-Page");
        assert!(!compares(&rt), "the page itself shows no changes");
        assert!(rect_of(&rt, "reader-changes-since").is_none());
    }
}

#[test]
fn versions_that_cannot_be_compared_as_text_say_so() {
    let rt = document((1400., 960.), true, true, false);
    assert!(top_of(&rt, rules::NOT_COMPARABLE).is_some());
    assert!(rect_of(&rt, "reader-comparison-bar").is_none());
}

fn measure_kept_comparison(source: bool) {
    use std::fmt::Write as _;

    use crate::screen_tests::kept_rows::List;

    let mut rt = window_of((1400., 800.));
    rt.update(|s, tx| {
        s.windows.get_mut(tx.window_key()).gate.look_only();
        let (mut old, mut new) = scenes::revision_text(false);
        for i in 0..100 {
            writeln!(old, "\nRecorded paragraph {i}").unwrap();
            writeln!(new, "\nRevised paragraph {i}").unwrap();
        }
        let (_, document) = scenes::revised_attachment(s, &old, &new, true, true, false);
        open(s, document, Some(tx));
    });
    settle(&mut rt, 8);
    rt.update(|_, tx| tx.focus(SURFACE, false));
    rt.frame(0.);
    let (list, name, key, opposite) = if source {
        letter(&mut rt, "s");
        (
            List::DocumentSourceComparison,
            "source comparison",
            "comparison-source",
            "comparison-formatted",
        )
    } else {
        (
            List::DocumentFormattedComparison,
            "formatted comparison",
            "comparison-formatted",
            "comparison-source",
        )
    };
    assert!(rect_of(&rt, key).is_some());
    assert!(top_of(&rt, "Revised paragraph 99").is_none());
    let _baseline = list.measure(&mut rt, name, None);
    letter(&mut rt, "s");
    assert!(rect_of(&rt, opposite).is_some());
    assert!(rect_of(&rt, key).is_none());
    let before = list.count();
    letter(&mut rt, "s");
    assert!(list.count() > before);
    assert!(rect_of(&rt, key).is_some());
}

#[test]
fn kept_rows_document_formatted_comparison() {
    measure_kept_comparison(false);
}

#[test]
fn kept_rows_document_source_comparison() {
    measure_kept_comparison(true);
}
