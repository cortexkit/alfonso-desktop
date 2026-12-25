//! A review of a stored PDF in the Artifacts reader: the preview stands
//! above the notes in the review's own scroller, at half the pane's height
//! within its bounds, and the wheel and keys over its paper move the pages
//! only where they can move, passing on to the review where they can't.

use alfonso_core::history::Document;
use alfonso_core::panes::reader as reader_rules;
use alfonso_core::wire::artifacts::Kind;
use alfonso_core::wire::reviews::Snapshot;
use rune::{Key, KeyEvent, Runtime};
use std::sync::Arc;

use super::side_reader::{
    OPEN_PDF, READER, focus_paper, focused, hold, key_of, page_rect, pictured, place,
};
use super::{PLAIN, SHIFT, press, until};
use crate::panes::document::pdf_scenes::SIZES;
use crate::panes::pdf::draw::paper_key;
use crate::panes::pdf::transport::Scripted;
use crate::panes::reader::pdf_scenes::{PATH, REVIEW};
use crate::screen_tests::{rect_of, settle, window_of};
use crate::state::App;
use crate::ui::scale::{PDF_REVIEW_LEAST, PDF_REVIEW_MOST};

/// The preview's frame in the review.
const FRAME: &str = "reader-2-pdf";

/// A `size` window on the Artifacts place, its reader on the sample review
/// of a stored PDF, with `renderer` drawing it.
fn review_window(size: (f32, f32), renderer: &Scripted) -> Runtime<App> {
    let mut rt = window_of(size);
    let renderer = renderer.clone();
    rt.update(move |s, _| {
        crate::panes::reader::pdf_scenes::review(s);
        s.pdf.install(renderer);
    });
    rt.frame(0.);
    until(&mut rt, "the first page's picture", |rt| pictured(rt, 0));
    settle(&mut rt, 2);
    rt
}

/// Where the review's scroller has the preview: higher once the review
/// scrolls down.
fn frame_top(rt: &Runtime<App>) -> f32 {
    rect_of(rt, FRAME).expect("the preview's frame")[1]
}

/// The review's note cards, top to bottom: id and where each is drawn.
fn notes(rt: &Runtime<App>) -> Vec<(String, [f32; 4])> {
    let mut cards: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            let id = e.key.as_deref()?.strip_prefix("reader-2-note-")?.to_owned();
            Some((id, e.rect))
        })
        .collect();
    cards.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]));
    cards
}

/// The note the review's keys act on, as core picks it.
fn picked(rt: &Runtime<App>) -> Option<String> {
    let detail = rt.state.data.reviews.by_id[REVIEW].detail.as_ref()?;
    let reader = &rt.state.panes.reader;
    reader_rules::picked_note(detail, &reader.versions, &reader.notes).map(|note| note.id)
}

/// A turn of the wheel, `dx` and `dy` points, over the middle of the part of
/// the paper in sight, and the frames after it.
fn wheel(rt: &mut Runtime<App>, dx: f32, dy: f32) {
    let [x, y, w, h] = rect_of(rt, &paper_key(key_of(rt))).expect("the paper");
    let pane = rect_of(rt, "reader-2").expect("the review's scroller");
    let top = y.max(pane[1]);
    let bottom = (y + h).min(pane[1] + pane[3]);
    assert!(bottom - top > 20., "the paper is in sight: {top}..{bottom}");
    rt.wheel_event(rune::WheelEvent::new(dx, dy).at(x + w / 2., (top + bottom) / 2.));
    rt.frame(0.);
    rt.frame(1. / 60.);
}

#[test]
fn a_review_pdf_takes_half_the_pane_within_its_bounds_with_the_notes_below_it() {
    for (size, bound) in [
        ((980., 640.), None),
        ((1400., 1080.), Some(PDF_REVIEW_MOST)),
        ((980., 400.), Some(PDF_REVIEW_LEAST)),
    ] {
        let renderer = Scripted::pages(&SIZES, 12, true);
        let rt = review_window(size, &renderer);
        let pane = rect_of(&rt, &crate::holder::pane_key(READER)).unwrap();
        let half = pane[3] / 2.;
        let want = match bound {
            Some(bound) => {
                assert!(
                    (bound == PDF_REVIEW_MOST && half > bound)
                        || (bound == PDF_REVIEW_LEAST && half < bound),
                    "{size:?}: the pane, {pane:?}, is past the bound"
                );
                bound
            }
            None => {
                assert!((PDF_REVIEW_LEAST..=PDF_REVIEW_MOST).contains(&half));
                half
            }
        };
        let frame = rect_of(&rt, FRAME).unwrap();
        assert!(
            (frame[3] - want).abs() < 0.5,
            "{size:?}: the preview is {} high, not {want}",
            frame[3]
        );
        let key = key_of(&rt);
        let toolbar = rect_of(&rt, &format!("pdf-{key}-toolbar")).unwrap();
        let paper = rect_of(&rt, &paper_key(key)).unwrap();
        assert!(
            toolbar[1] >= frame[1] - 0.5 && paper[1] + paper[3] <= frame[1] + frame[3] + 0.5,
            "{size:?}: the toolbar and the paper are inside it"
        );
        let first = notes(&rt).first().cloned().expect("the notes");
        assert!(
            first.1[1] >= frame[1] + frame[3],
            "{size:?}: the notes follow the preview"
        );
        assert!(
            rect_of(&rt, "reader-2").is_some(),
            "{size:?}: the review keeps its scroller"
        );
        assert!(rect_of(&rt, OPEN_PDF).is_some(), "{size:?}: Open PDF");
    }
}

#[test]
fn the_wheel_over_the_paper_moves_the_pages_until_they_cannot_go_that_way_then_the_review() {
    let renderer = Scripted::pages(&SIZES, 12, true);
    let mut rt = review_window((980., 640.), &renderer);
    let start = frame_top(&rt);
    let top = page_rect(&rt, 0).unwrap()[1];
    wheel(&mut rt, 0., -60.);
    assert!(page_rect(&rt, 0).unwrap()[1] < top, "the pages moved");
    assert_eq!(frame_top(&rt), start, "the review stayed");
    wheel(&mut rt, 0., 60.);
    assert_eq!(page_rect(&rt, 0).unwrap()[1], top, "the pages are back");
    assert_eq!(frame_top(&rt), start, "the review stayed");

    // At the document's end the wheel goes on to the review.
    focus_paper(&mut rt);
    press(&mut rt, Key::End, PLAIN);
    assert_eq!(place(&rt).unwrap().0, 11);
    let last = page_rect(&rt, 11).unwrap()[1];
    wheel(&mut rt, 0., -60.);
    let lower = frame_top(&rt);
    assert!(lower < start, "the review scrolled down");
    assert!(
        (page_rect(&rt, 11).unwrap()[1] - last - (lower - start)).abs() < 0.5,
        "the pages moved only with the review"
    );

    // At the document's top it goes on to the review the other way.
    press(&mut rt, Key::Home, PLAIN);
    assert_eq!(place(&rt).unwrap().0, 0);
    assert_eq!(frame_top(&rt), lower, "Home moved the pages alone");
    wheel(&mut rt, 0., 60.);
    assert!(frame_top(&rt) > lower, "the review scrolled up");

    // Zoomed so the pages can pan, a mostly upright turn at the end still
    // goes to the review: its slight sideways part does not keep it.
    press(&mut rt, Key::Text("+".into()), SHIFT);
    press(&mut rt, Key::Text("+".into()), SHIFT);
    press(&mut rt, Key::End, PLAIN);
    let before = frame_top(&rt);
    let left = page_rect(&rt, 11).unwrap()[0];
    wheel(&mut rt, -4., -60.);
    assert!(frame_top(&rt) < before, "the review took it");
    assert_eq!(page_rect(&rt, 11).unwrap()[0], left, "no pan");
}

#[test]
fn over_a_short_single_page_the_wheel_scrolls_the_review() {
    let renderer = Scripted::pages(&[(612., 150.)], 1, true);
    let mut rt = review_window((980., 640.), &renderer);
    let start = frame_top(&rt);
    let page = page_rect(&rt, 0).unwrap();
    wheel(&mut rt, 0., -60.);
    assert!(frame_top(&rt) < start, "the review scrolled");
    let moved = frame_top(&rt) - start;
    assert!(
        (page_rect(&rt, 0).unwrap()[1] - page[1] - moved).abs() < 0.5,
        "the page moved only with the review"
    );
}

#[test]
fn keys_on_the_paper_move_the_pages_first_then_pass_to_the_review_and_tab_leaves() {
    let renderer = Scripted::pages(&SIZES, 12, true);
    let mut rt = review_window((980., 640.), &renderer);
    let paper = paper_key(key_of(&rt));
    focus_paper(&mut rt);
    let start = frame_top(&rt);
    let top = page_rect(&rt, 0).unwrap()[1];
    press(&mut rt, Key::Down, PLAIN);
    assert_eq!(page_rect(&rt, 0).unwrap()[1], top - 48.);
    assert_eq!(frame_top(&rt), start, "Down moved the pages alone");
    press(&mut rt, Key::Up, PLAIN);
    press(&mut rt, Key::Up, PLAIN);
    assert_eq!(page_rect(&rt, 0).unwrap()[1], top);
    assert_eq!(
        frame_top(&rt),
        start,
        "Up at the top: the review is at its top too"
    );
    press(&mut rt, Key::PageUp, PLAIN);
    assert_eq!(place(&rt).unwrap().0, 0);
    press(&mut rt, Key::End, PLAIN);
    assert_eq!(place(&rt).unwrap().0, 11);
    assert_eq!(frame_top(&rt), start, "End moved the pages alone");
    press(&mut rt, Key::End, PLAIN);
    let end = frame_top(&rt);
    assert!(end < start, "End again took the review to its end");
    assert_eq!(place(&rt).unwrap().0, 11);
    press(&mut rt, Key::PageDown, PLAIN);
    assert_eq!(frame_top(&rt), end, "nothing further down");
    press(&mut rt, Key::Home, PLAIN);
    assert_eq!(place(&rt).unwrap().0, 0);
    assert_eq!(frame_top(&rt), end, "Home moved the pages alone");
    press(&mut rt, Key::Home, PLAIN);
    assert_eq!(
        frame_top(&rt),
        start,
        "Home again took the review to its top"
    );
    assert_eq!(page_rect(&rt, 0).unwrap()[1], top);
    press(&mut rt, Key::PageDown, PLAIN);
    assert_eq!(place(&rt).unwrap().0, 1, "Page Down pages while it can");
    assert_eq!(frame_top(&rt), start);
    assert_eq!(focused(&rt).as_deref(), Some(paper.as_str()));
    press(&mut rt, Key::Tab, PLAIN);
    assert_ne!(
        focused(&rt).as_deref(),
        Some(paper.as_str()),
        "Tab leaves the paper"
    );
}

#[test]
fn from_the_paper_n_and_p_step_through_the_notes_and_bring_each_into_sight() {
    let renderer = Scripted::pages(&SIZES, 12, true);
    let mut rt = review_window((980., 640.), &renderer);
    let shown: Vec<String> = {
        let detail = rt.state.data.reviews.by_id[REVIEW].detail.as_ref().unwrap();
        reader_rules::shown_notes(detail, &rt.state.panes.reader.versions)
            .into_iter()
            .map(|note| note.id)
            .collect()
    };
    let first = picked(&rt).expect("a note is picked");
    let start = shown.iter().position(|id| *id == first).unwrap();
    assert!(shown.len() > start + 1, "notes to step through");
    focus_paper(&mut rt);
    let pane = rect_of(&rt, "reader-2").unwrap();
    for id in &shown[start + 1..] {
        press(&mut rt, Key::Text("n".into()), PLAIN);
        settle(&mut rt, 2);
        assert_eq!(picked(&rt).as_ref(), Some(id), "n picks the next note");
        let card = notes(&rt)
            .into_iter()
            .find(|(held, _)| held == id)
            .expect("the note's card")
            .1;
        assert!(
            card[1] >= pane[1] - 0.5 && card[1] < pane[1] + pane[3],
            "{id} is brought into sight: {card:?} in {pane:?}"
        );
    }
    press(&mut rt, Key::Text("p".into()), PLAIN);
    settle(&mut rt, 2);
    assert_eq!(picked(&rt).as_ref(), Some(&shown[shown.len() - 2]));
    // The pages stayed where they were and kept the keyboard.
    assert_eq!(place(&rt).unwrap(), (0, "100%".into()));
    assert_eq!(
        focused(&rt).as_deref(),
        Some(paper_key(key_of(&rt)).as_str())
    );
}

#[test]
fn words_typed_in_a_reply_field_under_the_pdf_go_to_the_field_alone() {
    let renderer = Scripted::pages(&SIZES, 12, true);
    let mut rt = review_window((980., 640.), &renderer);
    let picked_before = picked(&rt);
    rt.update(|s, tx| {
        let detail = s.data.reviews.by_id[REVIEW]
            .detail
            .as_ref()
            .expect("the review's read");
        let on = crate::panes::reader::on_review(s, detail).expect("the review names its file");
        let note = detail.notes[0].id.clone();
        crate::panes::reader::drafts::reply(s, READER, on, &note, tx);
    });
    settle(&mut rt, 3);
    let field = rt
        .elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .expect("the reply field has the keyboard");
    assert_eq!(
        field.label.as_deref(),
        Some(alfonso_core::panes::review_send::REPLY_PLACEHOLDER)
    );
    for typed in ["+", "0", "-", "n", "d"] {
        rt.key(KeyEvent {
            key: Key::Text(typed.into()),
            mods: PLAIN,
        });
        rt.frame(0.);
    }
    settle(&mut rt, 2);
    let Some(crate::panes::reader::drafts::Field::Reply { text, .. }) =
        rt.state.windows.first().panes.reader.fields.get(&READER)
    else {
        panic!("the reply field is still open");
    };
    assert_eq!(text.text, "+0-nd", "every letter went into the field");
    assert_eq!(place(&rt).unwrap(), (0, "100%".into()), "no zoom");
    assert_eq!(picked(&rt), picked_before, "no note stepped");
    assert!(rect_of(&rt, OPEN_PDF).is_some(), "Open PDF stays");
}

#[test]
fn the_reader_pdf_scenes_are_registered_and_draw_the_pages_at_980_by_640() {
    for name in ["reader-pdf", "reader-pdf-long-name", "reader-pdf-review"] {
        let scene = crate::scene_table::picture_scenes()
            .iter()
            .find(|(registered, _)| *registered == name)
            .unwrap_or_else(|| panic!("{name} is registered"))
            .1;
        let mut rt = window_of((980., 640.));
        rt.update(move |s, _| scene(s));
        rt.frame(0.);
        until(&mut rt, name, |rt| pictured(rt, 0));
        settle(&mut rt, 2);
        let key = key_of(&rt);
        let open = rect_of(&rt, OPEN_PDF).unwrap_or_else(|| panic!("{name}: Open PDF"));
        let toolbar = rect_of(&rt, &format!("pdf-{key}-toolbar"))
            .unwrap_or_else(|| panic!("{name}: the toolbar"));
        assert!(toolbar[1] >= open[1] + open[3], "{name}: under the heading");
        assert!(
            super::shows(&rt, "Page 1 of 12") || super::shows(&rt, "1 / 12"),
            "{name}: the page count"
        );
        let review = name.ends_with("review");
        assert_eq!(rect_of(&rt, FRAME).is_some(), review, "{name}");
        assert_eq!(rect_of(&rt, "reader-2").is_some(), review, "{name}");
        if review {
            let frame = rect_of(&rt, FRAME).unwrap();
            let first = notes(&rt).first().cloned().expect("the notes").1;
            assert!(first[1] >= frame[1] + frame[3], "{name}: notes below");
        }
    }
}

/// An older stored copy of the reviewed PDF, which the review's first round
/// was made on, and its bytes.
const OLDER: &str = "<snapshot-pdf-older>";
const OLDER_BYTES: &[u8] = b"%PDF-1.7 the older walkthrough";

#[test]
fn open_pdf_ignores_a_press_after_the_review_picked_another_version() {
    let renderer = Scripted::pages(&SIZES, 12, true);
    let mut rt = window_of((980., 640.));
    rt.update({
        let renderer = renderer.clone();
        move |s, _| {
            crate::panes::reader::pdf_scenes::review(s);
            s.pdf.install(renderer);
            hold(s, OLDER, "application/pdf", OLDER_BYTES);
            let detail = s
                .data
                .reviews
                .by_id
                .get_mut(REVIEW)
                .and_then(|held| held.detail.as_mut())
                .expect("the review's read");
            let mut older = detail.rounds[0].clone();
            older.snapshot = Snapshot::Stored {
                artifact: OLDER.into(),
                size: OLDER_BYTES.len() as u64,
            };
            detail.rounds[0].number = 2;
            detail.rounds.insert(0, older);
            for note in &mut detail.notes {
                note.round = 2;
            }
        }
    });
    rt.frame(0.);
    until(&mut rt, "the newest copy's first page", |rt| {
        pictured(rt, 0)
    });
    let newest = key_of(&rt);
    rt.update(|_, tx| crate::ui::focus(tx, OPEN_PDF));
    rt.frame(0.);
    assert_eq!(focused(&rt).as_deref(), Some(OPEN_PDF));
    // The older version is picked after the button was drawn, before the
    // next frame.
    rt.update(|s, _| s.panes.reader.versions.pick(REVIEW, OLDER, false));
    press(&mut rt, Key::Enter, PLAIN);
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "the button drawn for the newest copy opened nothing"
    );
    until(&mut rt, "the older copy's own preview", |rt| {
        key_of(rt) != newest && pictured(rt, 0)
    });
    rt.update(|_, tx| crate::ui::focus(tx, OPEN_PDF));
    rt.frame(0.);
    press(&mut rt, Key::Enter, PLAIN);
    let Some(crate::dialog::Dialog::Document(view)) = &*rt.state.windows.first().dialog else {
        panic!("the older copy's button opens it");
    };
    assert_eq!(
        view.original,
        Document::Held {
            known: Some(Kind::Pdf),
            name: PATH.into(),
            mime: "application/pdf".into(),
            bytes: Arc::from(OLDER_BYTES),
        }
    );
}
