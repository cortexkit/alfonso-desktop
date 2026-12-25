//! How an answer from the renderer reaches the window showing its preview,
//! and that the preview plans again when rows it was waiting for are let go,
//! whether a wake says so or not.

use std::sync::Arc;

use alfonso_core::history::Document;
use alfonso_pdf_client::Demand;
use rune::{Key, Runtime};

use super::{SHIFT, page_rect, paper_rect, press, preview, until, wheel};
use crate::panes::pdf::transport::Scripted;
use crate::screen_tests::pane_cells::builds_of;
use crate::screen_tests::settle;
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::state::App;

fn held_pdf() -> Document {
    Document::Held {
        known: None,
        name: "walkthrough.pdf".into(),
        mime: "application/pdf".into(),
        bytes: Arc::from(&b"%PDF-1.7 held"[..]),
    }
}

/// The preview window `key` shows.
fn in_window_of<'a>(rt: &'a Runtime<App>, key: &str) -> Option<&'a crate::panes::pdf::Preview> {
    crate::panes::document::pdf_in(&rt.state, Some(key))
}

/// The ids of the panes the window draws.
fn panes(rt: &Runtime<App>) -> Vec<u64> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key?.strip_prefix("pane-")?.parse().ok())
        .collect()
}

#[test]
fn an_answer_after_the_windows_are_at_rest_wakes_the_window_showing_the_preview_alone() {
    let (mut rt, b) = two_windows();
    let renderer = Scripted::pages(&[(612., 792.)], 4, false);
    rt.update({
        let renderer = renderer.clone();
        move |s, tx| {
            s.pdf.install(renderer);
            // The main window shows a reader pane of its own, kept between
            // frames, which has nothing to do with the PDF.
            s.open_view_keyed("Artifacts", tx);
        }
    });
    settle(&mut rt, 3);
    let kept = panes(&rt);
    assert!(!kept.is_empty(), "the main window shows its panes");
    in_window(&mut rt, &b, |s, tx| {
        crate::panes::document::open(s, held_pdf(), Some(tx));
    });
    let b_frames = |rt: &mut Runtime<App>, n: usize| {
        rt.with_window(&b, |rt| settle(rt, n))
            .expect("window b is open");
    };
    for _ in 0..20 {
        b_frames(&mut rt, 1);
        if renderer.viewers() > 0 {
            break;
        }
    }
    renderer.answer(None);
    b_frames(&mut rt, 3);
    settle(&mut rt, 3);
    // Both windows at rest, the second waiting for its pages.
    let pending = renderer.pending();
    assert!(!pending[0].is_empty(), "the second window asked for pages");
    assert!(in_window_of(&rt, &b).unwrap().pictures.is_empty());
    assert!(
        crate::panes::document::pdf_in(&rt.state, rt.state.windows.first_id()).is_none(),
        "the main window shows no preview"
    );
    let before: Vec<usize> = kept.iter().map(|&id| builds_of(id)).collect();
    let _ = crate::shown::Shown::peek(&rt.state.window_place).take_wake();

    // The renderer answers on its own thread, with no input and no timer.
    renderer.answer(None);
    assert!(
        crate::shown::Shown::peek(&rt.state.window_place).take_wake(),
        "the answer woke the app through Rune's waker"
    );
    // The main window's frame comes first, as the wake reaches Rune through
    // it; then the second window's frame takes the pictures.
    rt.frame(0.);
    let drew = rt
        .with_window(&b, |rt| rt.frame(0.))
        .expect("window b is open");
    assert!(drew, "the second window was built again");
    assert!(
        !in_window_of(&rt, &b).unwrap().pictures.is_empty(),
        "its first frame shows the pictures"
    );
    let after: Vec<usize> = kept.iter().map(|&id| builds_of(id)).collect();
    assert_eq!(
        before, after,
        "the main window's kept panes were not built again"
    );
}

/// A window with a long document of tall pages zoomed to 300%, scrolled so
/// that the first two pages are both in sight. Each page's picture then
/// takes a quarter of the pixels a preview may hold.
fn tall_pages() -> (Runtime<App>, Scripted) {
    let renderer = Scripted::pages(&[(100., 300.)], 40, false);
    let mut rt = crate::screen_tests::window_of((1728., 1080.));
    rt.update({
        let renderer = renderer.clone();
        move |s, _| {
            s.pdf.install(renderer);
            crate::panes::document::open(s, held_pdf(), None);
        }
    });
    until(&mut rt, "the page sizes are asked for", |_| {
        renderer.viewers() > 0
    });
    renderer.answer(Some(&[]));
    until(&mut rt, "the pages are laid out", |rt| {
        page_rect(rt, 0).is_some()
    });
    super::focus_paper(&mut rt);
    for _ in 0..5 {
        press(&mut rt, Key::Text("+".into()), SHIFT);
    }
    assert_eq!(super::place(&rt).unwrap().1, "300%");
    let [_, top, _, height] = page_rect(&rt, 0).unwrap();
    let [_, paper_top, _, paper_height] = paper_rect(&rt).unwrap();
    wheel(&mut rt, paper_top + paper_height / 2. - (top + height));
    settle(&mut rt, 2);
    let view = preview(&rt).unwrap().rules.view().unwrap().clone();
    assert_eq!(view.in_sight(), 0..2, "pages 1 and 2 are in sight");
    assert_eq!(last(&renderer), (vec![0, 1], Some(2)));
    (rt, renderer)
}

/// The pages the last demand named, in sight and ahead.
fn last(renderer: &Scripted) -> (Vec<u32>, Option<u32>) {
    demands(renderer).pop().expect("pages were asked for")
}

fn demands(renderer: &Scripted) -> Vec<(Vec<u32>, Option<u32>)> {
    renderer
        .demands()
        .into_iter()
        .filter_map(|(_, demand)| match demand {
            Demand::Pages { visible, ahead, .. } => Some((
                visible.iter().map(|p| p.page).collect(),
                ahead.map(|p| p.page),
            )),
            Demand::Measure => None,
        })
        .collect()
}

/// Scrolls ten and a half pages on, far from the pages asked for, to the
/// middle of a page taller than the paper.
fn jump(rt: &mut Runtime<App>) -> usize {
    let [_, _, _, height] = page_rect(rt, 0).unwrap();
    let gutter = alfonso_core::panes::pdf::GUTTER;
    wheel(rt, -10.5 * (height + gutter));
    let sight = preview(rt).unwrap().rules.view().unwrap().in_sight();
    assert_eq!(sight.len(), 1, "one page in sight: {sight:?}");
    sight.start
}

#[test]
fn covering_the_reader_releases_its_pages_and_uncovering_resumes_in_place() {
    let (mut rt, renderer) = tall_pages();
    let position = super::place(&rt).unwrap();
    renderer.answer(Some(&[0]));
    until(&mut rt, "the first picture", |rt| {
        preview(rt).is_some_and(|p| p.pictures.contains_key(&0))
    });
    assert!(!renderer.pending()[0].is_empty(), "another page is running");
    let asked = renderer.demands().len();
    rt.update(|s, tx| {
        let notes = Document::Held {
            name: "Notes.txt".into(),
            mime: "text/plain".into(),
            known: None,
            bytes: Arc::from(&b"Notes about the document"[..]),
        };
        crate::panes::document::open(s, notes, Some(tx));
    });
    until(&mut rt, "the notes over the preview", |rt| {
        super::shows(rt, "Notes about the document")
    });
    renderer.finish_cancelled();
    settle(&mut rt, 3);
    assert!(renderer.pending()[0].is_empty());
    assert_eq!(renderer.demands().len(), asked, "no work while covered");
    rt.update(|s, tx| s.close_dialog(tx.window_key()));
    until(&mut rt, "a fresh request for the visible pages", |_| {
        renderer.demands().len() > asked
    });
    assert_eq!(super::place(&rt), Some(position));
    assert!(preview(&rt).unwrap().pictures.is_empty());
    assert_eq!(last(&renderer).0, [0, 1]);
    renderer.answer(Some(&[1]));
    until(&mut rt, "a new picture", |rt| {
        preview(rt).is_some_and(|p| p.pictures.contains_key(&1))
    });
}

#[test]
fn rows_let_go_by_cancelled_pages_that_had_started_wake_the_preview_to_plan_again() {
    let (mut rt, renderer) = tall_pages();
    // The three pages asked for start, so cancelling them holds their rows
    // until each has ended.
    renderer.start();
    let page = jump(&mut rt) as u32;
    assert_eq!(last(&renderer), (vec![page], None), "no room to read ahead");
    renderer.start();
    renderer.answer(Some(&[page]));
    until(&mut rt, "the page in sight is shown", |rt| {
        preview(rt).is_some_and(|p| p.pictures.contains_key(&(page as usize)))
    });
    settle(&mut rt, 2);
    assert_eq!(last(&renderer).1, None, "still no room");
    // The cancelled pages end with nothing to hand over; their wake alone
    // tells the preview the rows are free.
    renderer.finish_cancelled();
    rt.frame(0.);
    assert_eq!(
        last(&renderer).1,
        Some(page + 1),
        "the next page is read ahead"
    );
}

#[test]
fn pages_cancelled_before_they_started_free_their_rows_at_once_and_the_preview_plans_again() {
    let (mut rt, renderer) = tall_pages();
    let asked = demands(&renderer).len();
    // Nothing has started: the jump's ask cancels the three pages at once,
    // and no wake will follow.
    let page = jump(&mut rt) as u32;
    let since = demands(&renderer)[asked..].to_vec();
    assert_eq!(
        since,
        [(vec![page], None), (vec![page], Some(page + 1))],
        "the same poll asks again once the rows are free"
    );
}
