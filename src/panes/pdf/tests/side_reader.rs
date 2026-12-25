//! The preview in the Artifacts reader beside the list, with the scripted
//! renderer standing in for the real one: a PDF row fills the reader under
//! its heading, Open PDF opens the same held bytes in the document reader,
//! and the preview asks for nothing before its bytes are read, nor once its
//! row, its place or its window's top dialog leaves it out of sight.

use std::sync::Arc;

use alfonso_core::history::Document;
use alfonso_core::panes::pdf::preview as words;
use alfonso_core::panes::reader as reader_rules;
use alfonso_core::wire::artifacts::{Address, Content, Kind};
use alfonso_pdf_client::Demand;
use rune::{Key, Runtime};

use super::{PLAIN, press, shows, until};
use crate::panes::document::pdf_scenes::SIZES;
use crate::panes::pdf::Preview;
use crate::panes::pdf::draw::paper_key;
use crate::panes::pdf::transport::Scripted;
use crate::screen_tests::pane_cells::builds_of;
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::state::App;

/// The reader pane of the Artifacts place's default layout.
pub(super) const READER: u64 = 2;
/// The reader's Open PDF.
pub(super) const OPEN_PDF: &str = "reader-2-open-pdf";
/// The bytes every stored PDF here holds. The scripted renderer reads none
/// of them.
const PDF: &[u8] = b"%PDF-1.7 a stored walkthrough";

const FIRST: &str = "art_pdf_first";
const SECOND: &str = "art_pdf_second";
/// A PDF whose name has no extension and whose read says only that it is
/// bytes: its row's kind alone says PDF.
const BARE: &str = "art_pdf_bare";
/// The same name, type and bytes, listed as a file of no known kind.
const OTHER: &str = "art_not_pdf";
/// A PDF whose bytes are not read yet.
const UNREAD: &str = "art_pdf_unread";
const TEXT: &str = "art_text_notes";

/// The rows listed: id, name, the list's type, and the read's type where
/// its bytes are held.
const ROWS: &[(&str, &str, &str, Option<&str>)] = &[
    (
        FIRST,
        "Planting walkthrough.pdf",
        "application/pdf",
        Some("application/pdf"),
    ),
    (
        SECOND,
        "Seed order.pdf",
        "application/pdf",
        Some("application/pdf"),
    ),
    (
        BARE,
        "walkthrough",
        "application/pdf",
        Some("application/octet-stream"),
    ),
    (
        OTHER,
        "walkthrough",
        "application/octet-stream",
        Some("application/octet-stream"),
    ),
    (UNREAD, "Unread walkthrough.pdf", "application/pdf", None),
    (TEXT, "notes.txt", "text/plain", Some("text/plain")),
];

/// Holds `bytes` as the read of the stored file `id`, of type `mime`.
pub(super) fn hold(s: &mut App, id: &str, mime: &str, bytes: &[u8]) {
    s.data.artifacts.set_content(
        Address::Artifact(id.to_owned()).key(),
        Content::Bytes {
            mime: mime.to_owned(),
            bytes: Arc::new(bytes.to_vec()),
            sealed: true,
            at: std::time::Instant::now(),
        },
    );
}

/// A `size` window on the Artifacts place listing [`ROWS`], its reader on
/// `picked`, with `renderer` drawing its PDFs.
fn window(size: (f32, f32), renderer: &Scripted, picked: &'static str) -> Runtime<App> {
    let mut rt = window_of(size);
    let renderer = renderer.clone();
    rt.update(move |s, _| {
        s.pdf.install(renderer);
        let records = ROWS
            .iter()
            .map(|(id, title, mime, _)| crate::panes::reader::pdf_scenes::record(id, title, mime))
            .collect();
        let key = crate::place_pages(s, records);
        for (id, _, _, read) in ROWS {
            if let Some(mime) = read {
                let bytes: &[u8] = if *id == TEXT {
                    b"North bed first."
                } else {
                    PDF
                };
                hold(s, id, mime, bytes);
            }
        }
        s.windows.first_mut().panes.artifacts.pick(&key, picked);
        s.show_view_keyed("Artifacts");
    });
    rt.frame(0.);
    rt
}

/// Picks the row `id` in the first window's list, and draws.
fn pick(rt: &mut Runtime<App>, id: &'static str) {
    rt.update(move |s, _| {
        let key = crate::panes::artifacts::place_key(s, crate::state::FIRST);
        s.windows.first_mut().panes.artifacts.pick(&key, id);
    });
    rt.frame(0.);
}

/// The first window's reader preview.
pub(super) fn side(rt: &Runtime<App>) -> Option<std::cell::Ref<'_, Preview>> {
    crate::panes::reader::pdf::preview_in(&rt.state, rt.state.windows.first_id(), READER)
}

pub(super) fn key_of(rt: &Runtime<App>) -> u64 {
    side(rt).expect("the reader shows a PDF").key
}

/// Where the reader preview draws page `page`.
pub(super) fn page_rect(rt: &Runtime<App>, page: usize) -> Option<[f32; 4]> {
    let key = side(rt)?.key;
    rect_of(rt, &format!("pdf-{key}-page-{page}"))
}

/// Whether the reader preview shows page `page`'s picture.
pub(super) fn pictured(rt: &Runtime<App>, page: usize) -> bool {
    side(rt).is_some_and(|p| p.pictures.contains_key(&page)) && page_rect(rt, page).is_some()
}

/// The reader preview's current page, from zero, and its zoom.
pub(super) fn place(rt: &Runtime<App>) -> Option<(usize, String)> {
    let preview = side(rt)?;
    let view = preview.rules.view()?;
    Some((view.page(), view.zoom_label()))
}

/// Gives the reader preview's paper the keyboard.
pub(super) fn focus_paper(rt: &mut Runtime<App>) {
    let paper = paper_key(key_of(rt));
    rt.update(move |_, tx| crate::ui::focus(tx, paper));
    rt.frame(0.);
}

/// The element that has the keyboard.
pub(super) fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

/// How many demands viewer `viewer` has made.
fn demands_of(renderer: &Scripted, viewer: usize) -> usize {
    renderer
        .demands()
        .iter()
        .filter(|(from, _)| *from == viewer)
        .count()
}

/// Answers what the renderer was asked until the reader shows the first
/// page's picture.
fn answer_until_shown(rt: &mut Runtime<App>, renderer: &Scripted) {
    until(rt, "the reader asks for the page sizes", |_| {
        renderer.viewers() > 0
    });
    for _ in 0..4 {
        renderer.answer(None);
        rt.frame(1. / 60.);
        rt.frame(1. / 60.);
    }
    until(rt, "the first page's picture", |rt| pictured(rt, 0));
}

/// The bytes the read of `id` holds.
fn held(rt: &Runtime<App>, id: &str) -> Arc<Vec<u8>> {
    match rt
        .state
        .data
        .artifacts
        .shown_content(&Address::Artifact(id.to_owned()).key())
    {
        Some(Content::Bytes { bytes, .. }) => bytes.clone(),
        other => panic!("{id} is not held: {other:?}"),
    }
}

#[test]
fn a_pdf_row_fills_the_reader_under_its_heading_with_no_scroller_of_its_own() {
    let renderer = Scripted::pages(&SIZES, 12, true);
    let mut rt = window((980., 640.), &renderer, FIRST);
    until(&mut rt, "the first page's picture", |rt| pictured(rt, 0));
    settle(&mut rt, 2);
    let key = key_of(&rt);
    let pane = rect_of(&rt, &crate::holder::pane_key(READER)).expect("the reader pane");
    let frame = rect_of(&rt, &format!("pdf-{key}")).expect("the preview");
    let open = rect_of(&rt, OPEN_PDF).expect("Open PDF in the heading");
    assert!(
        frame[1] >= open[1] + open[3],
        "the preview stands under the heading: {frame:?} under {open:?}"
    );
    assert!(
        (frame[0] - pane[0]).abs() <= 2. && (frame[0] + frame[2] - pane[0] - pane[2]).abs() <= 2.,
        "edge to edge across the pane: {frame:?} in {pane:?}"
    );
    let foot = pane[1] + pane[3];
    let bottom = frame[1] + frame[3];
    assert!(
        bottom <= foot && bottom >= foot - 20.,
        "it fills the pane to just clear of its foot: {bottom} of {foot}"
    );
    assert!(
        rect_of(&rt, "reader-2").is_none(),
        "the reader draws no scroller of its own round a PDF"
    );
    assert!(crate::screen_tests::top_of(&rt, "This file is a PDF").is_none());
    let open = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(OPEN_PDF) && !e.exiting)
        .unwrap();
    assert_eq!(open.role, "button");
    assert_eq!(open.label.as_deref(), Some(reader_rules::OPEN_PDF));
    let paper = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(&paper_key(key)) && !e.exiting)
        .unwrap();
    assert_eq!(
        paper.label.as_deref(),
        Some(words::label(false)),
        "the reader has no Open in\u{2026} of its own"
    );
}

#[test]
fn a_long_name_wraps_in_the_heading_and_open_pdf_keeps_its_words() {
    let mut rt = window_of((980., 640.));
    rt.update(|s, _| {
        crate::panes::reader::pdf_scenes::SCENES
            .iter()
            .find(|(name, _)| *name == "reader-pdf-long-name")
            .expect("the long name's scene")
            .1(s)
    });
    until(&mut rt, "the first page's picture", |rt| pictured(rt, 0));
    let pane = rect_of(&rt, &crate::holder::pane_key(READER)).unwrap();
    let open = rect_of(&rt, OPEN_PDF).unwrap();
    assert!(
        open[0] >= pane[0] && open[0] + open[2] <= pane[0] + pane[2],
        "Open PDF stays inside the pane: {open:?} in {pane:?}"
    );
    let label = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some(reader_rules::OPEN_PDF) && !e.exiting)
        .expect("Open PDF's words");
    assert!(
        label.rect[0] >= open[0] && label.rect[0] + label.rect[2] <= open[0] + open[2] + 0.5,
        "its words fit inside it: {:?} in {open:?}",
        label.rect
    );
    let frame = rect_of(&rt, &format!("pdf-{}", key_of(&rt))).unwrap();
    assert!(frame[1] >= open[1] + open[3], "the pages stand under it");
}

#[test]
fn open_pdf_opens_the_held_bytes_in_the_document_reader_as_the_pdf_its_row_says_it_is() {
    let renderer = Scripted::pages(&SIZES, 12, true);
    let mut rt = window((980., 640.), &renderer, BARE);
    rt.update(|s, _| s.documents.outside = Some(Vec::new()));
    until(&mut rt, "the bare PDF's first page", |rt| pictured(rt, 0));
    let bytes = held(&rt, BARE);
    // Return on Open PDF, as a press on it does.
    rt.update(|_, tx| crate::ui::focus(tx, OPEN_PDF));
    rt.frame(0.);
    press(&mut rt, Key::Enter, PLAIN);
    until(&mut rt, "the document reader's preview", |rt| {
        crate::panes::document::pdf_in(&rt.state, rt.state.windows.first_id()).is_some()
    });
    let Some(crate::dialog::Dialog::Document(view)) = &*rt.state.windows.first().dialog else {
        panic!("the document reader opened");
    };
    assert_eq!(
        view.original,
        Document::Held {
            known: Some(Kind::Pdf),
            name: "walkthrough".into(),
            mime: "application/octet-stream".into(),
            bytes: Arc::from(bytes.as_slice()),
        },
        "the held bytes, as a PDF, under their own name and type"
    );
    assert!(
        rt.state.documents.reads.is_empty(),
        "opening held bytes reads nothing"
    );
    assert_eq!(
        rt.state.documents.outside.as_ref().map(Vec::len),
        Some(0),
        "nothing opened outside the app"
    );

    // The control: the same name, type and bytes, with no PDF kind known,
    // stay out of the PDF preview in either reader.
    rt.update(|s, tx| s.close_dialog(tx.window_key()));
    rt.frame(0.);
    pick(&mut rt, OTHER);
    settle(&mut rt, 2);
    assert!(side(&rt).is_none(), "no preview for a file of no PDF kind");
    assert!(rect_of(&rt, OPEN_PDF).is_none(), "and no Open PDF");
    assert!(
        crate::screen_tests::top_of(
            &rt,
            "This file is of type application/octet-stream, 29 B, which can\u{2019}t be shown here yet."
        )
        .is_some()
    );
    let other = held(&rt, OTHER);
    rt.update(move |s, tx| {
        let document = Document::Held {
            known: None,
            name: "walkthrough".into(),
            mime: "application/octet-stream".into(),
            bytes: Arc::from(other.as_slice()),
        };
        crate::panes::document::open_held_artifact(s, document, OTHER.into(), tx);
    });
    settle(&mut rt, 3);
    assert!(
        matches!(
            &*rt.state.windows.first().dialog,
            Some(crate::dialog::Dialog::Document(_))
        ),
        "the document reader opened"
    );
    assert!(
        crate::panes::document::pdf_in(&rt.state, rt.state.windows.first_id()).is_none(),
        "with no kind known, the bytes are no PDF"
    );
}

#[test]
fn open_pdf_never_opens_replacement_bytes_before_the_new_preview_is_drawn() {
    let renderer = Scripted::pages(&SIZES, 12, true);
    let mut rt = window((980., 640.), &renderer, FIRST);
    until(&mut rt, "the first PDF", |rt| pictured(rt, 0));
    let first = key_of(&rt);
    rt.update(|_, tx| crate::ui::focus(tx, OPEN_PDF));
    rt.frame(0.);
    assert_eq!(focused(&rt).as_deref(), Some(OPEN_PDF));
    // The file was read again after the button was drawn, before the next frame.
    const NEW: &[u8] = b"%PDF-1.7 replacement";
    rt.update(|s, _| hold(s, FIRST, "application/pdf", NEW));
    assert_eq!(first, key_of(&rt));
    press(&mut rt, Key::Enter, PLAIN);
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "the previous button opened another copy"
    );
    until(&mut rt, "the new preview", |rt| {
        key_of(rt) != first && pictured(rt, 0)
    });
    rt.update(|_, tx| crate::ui::focus(tx, OPEN_PDF));
    rt.frame(0.);
    press(&mut rt, Key::Enter, PLAIN);
    let Some(crate::dialog::Dialog::Document(view)) = &*rt.state.windows.first().dialog else {
        panic!("the new button must open its document");
    };
    assert!(matches!(&view.original, Document::Held { bytes, .. } if bytes.as_ref() == NEW));
}

#[test]
fn open_pdf_ignores_a_pointer_press_when_another_group_reuses_the_pane_number() {
    let renderer = Scripted::pages(&SIZES, 12, true);
    let mut rt = window((980., 640.), &renderer, FIRST);
    until(&mut rt, "the first PDF", |rt| pictured(rt, 0));
    let open = rect_of(&rt, OPEN_PDF).unwrap();
    let (x, y) = (open[0] + open[2] / 2., open[1] + open[3] / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.update(|s, _| {
        s.show_view_keyed("Focus");
        s.show_pane_alone(
            s.model.agents[0].id.clone(),
            crate::views::Component::Reader,
        );
        assert!(s.readers_shown(crate::state::FIRST).contains(&READER));
    });
    rt.pointer_up(x, y);
    rt.frame(0.);
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "the previous page's button still opened its file"
    );
}

#[test]
fn open_pdf_ignores_a_press_after_the_artifacts_selection_changed() {
    let renderer = Scripted::pages(&SIZES, 12, true);
    let mut rt = window((980., 640.), &renderer, FIRST);
    until(&mut rt, "the first PDF", |rt| pictured(rt, 0));
    rt.update(|_, tx| crate::ui::focus(tx, OPEN_PDF));
    rt.frame(0.);
    assert_eq!(focused(&rt).as_deref(), Some(OPEN_PDF));
    rt.update(|s, _| {
        let key = crate::panes::artifacts::place_key(s, crate::state::FIRST);
        s.windows.first_mut().panes.artifacts.pick(&key, SECOND);
    });
    press(&mut rt, Key::Enter, PLAIN);
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "the previous button acted on a different row"
    );
    until(&mut rt, "the second PDF", |rt| pictured(rt, 0));
    rt.update(|_, tx| crate::ui::focus(tx, OPEN_PDF));
    rt.frame(0.);
    press(&mut rt, Key::Enter, PLAIN);
    let Some(crate::dialog::Dialog::Document(view)) = &*rt.state.windows.first().dialog else {
        panic!("the second document must open");
    };
    assert!(matches!(&view.original, Document::Held {name, ..} if name == "Seed order.pdf"));
}

#[test]
fn another_row_starts_a_new_preview_and_the_old_one_is_let_go_with_its_pages() {
    let renderer = Scripted::pages(&SIZES, 12, false);
    let mut rt = window((980., 640.), &renderer, FIRST);
    answer_until_shown(&mut rt, &renderer);
    let first = key_of(&rt);
    let first_asked = demands_of(&renderer, 0);
    pick(&mut rt, SECOND);
    let second = key_of(&rt);
    assert_ne!(first, second, "another row is another preview");
    assert!(
        side(&rt).unwrap().pictures.is_empty(),
        "no picture of the other file"
    );
    assert!(rect_of(&rt, &format!("pdf-{first}-page-0")).is_none());
    assert!(rect_of(&rt, &format!("pdf-{first}")).is_none());
    until(&mut rt, "the new preview asks", |_| renderer.viewers() > 1);
    settle(&mut rt, 2);
    assert_eq!(
        demands_of(&renderer, 0),
        first_asked,
        "the old preview asks for nothing more"
    );
    assert!(renderer.pending()[0].is_empty(), "and holds nothing");
    for _ in 0..4 {
        renderer.answer(None);
        rt.frame(1. / 60.);
        rt.frame(1. / 60.);
    }
    until(&mut rt, "the new preview's own first page", |rt| {
        pictured(rt, 0)
    });
    assert_eq!(key_of(&rt), second);

    // A row that isn't a PDF lets the preview go altogether.
    pick(&mut rt, TEXT);
    settle(&mut rt, 3);
    assert!(side(&rt).is_none());
    assert!(renderer.all_dropped(), "every viewer was let go");
    let asked = renderer.demands().len();
    settle(&mut rt, 4);
    assert_eq!(renderer.demands().len(), asked, "nothing more is asked");

    // Back on the first row, its preview starts afresh at the top.
    pick(&mut rt, FIRST);
    answer_until_shown(&mut rt, &renderer);
    assert!(![first, second].contains(&key_of(&rt)));
    assert_eq!(place(&rt), Some((0, "100%".into())));
}

#[test]
fn nothing_is_asked_before_the_bytes_are_read_or_while_the_reader_is_out_of_sight() {
    let renderer = Scripted::pages(&SIZES, 12, false);
    let mut rt = window((980., 640.), &renderer, UNREAD);
    settle(&mut rt, 4);
    assert!(shows(&rt, reader_rules::READING));
    assert!(side(&rt).is_none());
    assert_eq!(renderer.viewers(), 0, "nothing asked before the read");

    rt.update(|s, _| hold(s, UNREAD, "application/pdf", PDF));
    answer_until_shown(&mut rt, &renderer);
    focus_paper(&mut rt);
    press(&mut rt, Key::PageDown, PLAIN);
    renderer.answer(None);
    settle(&mut rt, 3);
    let at = place(&rt).unwrap();
    assert_eq!(at.0, 1);

    // Another place: the preview lets go of its pictures and requests and
    // keeps its place.
    rt.update(|s, _| s.show_view_keyed("Focus"));
    settle(&mut rt, 3);
    let preview = side(&rt).expect("the preview is kept");
    assert!(preview.pictures.is_empty(), "no pictures held out of sight");
    drop(preview);
    assert!(renderer.pending()[0].is_empty(), "no requests out of sight");
    let asked = renderer.demands().len();
    settle(&mut rt, 4);
    assert_eq!(
        renderer.demands().len(),
        asked,
        "nothing asked out of sight"
    );

    rt.update(|s, _| s.show_view_keyed("Artifacts"));
    until(&mut rt, "a fresh request for the pages in sight", |_| {
        renderer.demands().len() > asked
    });
    assert_eq!(place(&rt), Some(at), "the same place");
    assert!(matches!(
        renderer.demands().last(),
        Some((0, Demand::Pages { .. }))
    ));
}

#[test]
fn the_document_reader_over_the_side_reader_covers_it_until_it_closes() {
    let renderer = Scripted::pages(&SIZES, 12, false);
    let mut rt = window((980., 640.), &renderer, FIRST);
    answer_until_shown(&mut rt, &renderer);
    let at = place(&rt).unwrap();
    let open = rect_of(&rt, OPEN_PDF).unwrap();
    click(&mut rt, open);
    until(&mut rt, "the document reader's own viewer", |_| {
        renderer.viewers() > 1
    });
    settle(&mut rt, 3);
    assert!(
        side(&rt).unwrap().pictures.is_empty(),
        "covered: no pictures"
    );
    assert!(renderer.pending()[0].is_empty(), "covered: no requests");
    let asked = demands_of(&renderer, 0);
    renderer.answer(None);
    settle(&mut rt, 4);
    assert_eq!(
        demands_of(&renderer, 0),
        asked,
        "nothing asked while covered"
    );

    rt.update(|s, tx| s.close_dialog(tx.window_key()));
    until(&mut rt, "a fresh request once uncovered", |_| {
        demands_of(&renderer, 0) > asked
    });
    assert_eq!(place(&rt), Some(at));
    renderer.answer(None);
    until(&mut rt, "the pictures again", |rt| pictured(rt, 0));
}

#[test]
fn an_idle_frame_does_no_work_and_a_picture_builds_the_reader_alone_again() {
    let renderer = Scripted::pages(&SIZES, 12, false);
    let mut rt = window((980., 640.), &renderer, FIRST);
    answer_until_shown(&mut rt, &renderer);
    settle(&mut rt, 4);
    let panes: Vec<u64> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key?.strip_prefix("pane-")?.parse().ok())
        .collect();
    assert!(panes.contains(&READER) && panes.len() > 1, "{panes:?}");
    let builds = |panes: &[u64]| panes.iter().map(|&id| builds_of(id)).collect::<Vec<_>>();
    let before = builds(&panes);
    let asked = renderer.demands().len();
    for _ in 0..6 {
        rt.frame(1. / 60.);
    }
    assert_eq!(builds(&panes), before, "idle frames build nothing again");
    assert_eq!(renderer.demands().len(), asked, "and ask for nothing");

    // The last pages come into sight, and their pictures arrive: the reader
    // alone is built again.
    focus_paper(&mut rt);
    press(&mut rt, Key::End, PLAIN);
    settle(&mut rt, 2);
    assert!(!pictured(&rt, 11));
    let before = builds(&panes);
    renderer.answer(None);
    until(&mut rt, "the last page's picture", |rt| pictured(rt, 11));
    let after = builds(&panes);
    for ((id, was), now) in panes.iter().zip(&before).zip(&after) {
        if *id == READER {
            assert!(now > was, "the reader showed the picture");
        } else {
            assert_eq!(now, was, "pane {id} was not built again");
        }
    }
}

#[test]
fn a_new_size_keeps_the_page_and_asks_for_pictures_to_fit() {
    let renderer = Scripted::pages(&SIZES, 12, true);
    let mut rt = window((980., 640.), &renderer, FIRST);
    until(&mut rt, "the first page's picture", |rt| pictured(rt, 0));
    focus_paper(&mut rt);
    press(&mut rt, Key::PageDown, PLAIN);
    press(&mut rt, Key::PageDown, PLAIN);
    settle(&mut rt, 2);
    assert_eq!(place(&rt).unwrap().0, 2);
    let width = |rt: &Runtime<App>| page_rect(rt, 2).unwrap()[2];
    let narrow = width(&rt);
    let widest = |renderer: &Scripted| {
        renderer
            .demands()
            .iter()
            .filter_map(|(_, demand)| match demand {
                Demand::Pages { visible, .. } => visible.iter().map(|p| p.width).max(),
                Demand::Measure => None,
            })
            .next_back()
            .unwrap()
    };
    let asked = widest(&renderer);
    rt.set_viewport((1400., 900.), 1.);
    until(&mut rt, "the pages laid out wider", |rt| {
        page_rect(rt, 2).is_some_and(|rect| rect[2] > narrow)
    });
    settle(&mut rt, 2);
    assert_eq!(place(&rt).unwrap().0, 2, "the same page");
    assert!(
        widest(&renderer) > asked,
        "pictures asked for the new width"
    );
    assert!(pictured(&rt, 2));
}

#[test]
fn keys_on_the_paper_page_and_scroll_and_tab_leaves_it() {
    let renderer = Scripted::pages(&SIZES, 12, true);
    let mut rt = window((980., 640.), &renderer, FIRST);
    until(&mut rt, "the first page's picture", |rt| pictured(rt, 0));
    let paper = paper_key(key_of(&rt));
    focus_paper(&mut rt);
    press(&mut rt, Key::PageDown, PLAIN);
    assert_eq!(place(&rt).unwrap().0, 1);
    let top = page_rect(&rt, 1).unwrap()[1];
    press(&mut rt, Key::Down, PLAIN);
    assert_eq!(page_rect(&rt, 1).unwrap()[1], top - 48.);
    press(&mut rt, Key::End, PLAIN);
    assert_eq!(place(&rt).unwrap().0, 11);
    press(&mut rt, Key::Home, PLAIN);
    assert_eq!(place(&rt).unwrap().0, 0);
    press(&mut rt, Key::Text("+".into()), super::SHIFT);
    assert_eq!(place(&rt).unwrap().1, "125%");
    assert_eq!(focused(&rt).as_deref(), Some(paper.as_str()));
    press(&mut rt, Key::Tab, PLAIN);
    assert_ne!(
        focused(&rt).as_deref(),
        Some(paper.as_str()),
        "Tab leaves the paper"
    );
}

#[test]
fn a_document_of_five_thousand_pages_stays_within_the_mounted_budget() {
    let renderer = Scripted::pages(&SIZES, 5_000, true);
    let mut rt = window((980., 640.), &renderer, FIRST);
    until(&mut rt, "the first page's picture", |rt| pictured(rt, 0));
    focus_paper(&mut rt);
    press(&mut rt, Key::End, PLAIN);
    until(&mut rt, "the last page", |rt| pictured(rt, 4_999));
    assert!(shows(&rt, "Page 5000 of 5000") || shows(&rt, "5000 / 5000"));
    let built = (0..5_000).filter(|&p| page_rect(&rt, p).is_some()).count();
    assert!((1..10).contains(&built), "{built} pages built");
    let count = rt.stats.layout_nodes;
    assert!(
        (1..=3_000).contains(&count),
        "the page mounts {count} elements (budget 3000)"
    );
}
