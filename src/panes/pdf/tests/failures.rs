//! What the preview says when it can't show a file or a page, and that
//! nothing but a real failure counts as one.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use alfonso_core::panes::pdf::preview as words;
use alfonso_pdf_client::Demand;
use rune::{Key, Runtime};

use super::{
    PLAIN, answer_until_shown, ask_window, focus_paper, key_of, page_rect, press, preview, shows,
    until, wheel,
};
use crate::panes::document::pdf_scenes::{PAGES, SIZES};
use crate::panes::pdf::transport::{Script, Scripted};
use crate::screen_tests::rect_of;
use crate::state::App;

const SIZE: (f32, f32) = (1280., 800.);

fn pages(broken: &[usize], prompt: bool) -> Scripted {
    Scripted::new(
        Script::Pages {
            sizes: (0..PAGES).map(|at| SIZES[at % SIZES.len()]).collect(),
            broken: broken.iter().copied().collect(),
        },
        prompt,
    )
}

/// The pages the first demand for pages named, in sight and ahead.
fn first_pages(renderer: &Scripted) -> (Vec<u32>, Option<u32>) {
    renderer
        .demands()
        .into_iter()
        .find_map(|(_, demand)| match demand {
            Demand::Pages { visible, ahead, .. } => Some((
                visible.iter().map(|p| p.page).collect(),
                ahead.map(|p| p.page),
            )),
            Demand::Measure => None,
        })
        .expect("pages were asked for")
}

fn reopen(rt: &mut Runtime<App>, renderer: &Scripted) {
    rt.update(|s, _| crate::panes::ask_dialog::set_reading(s, None, None));
    crate::screen_tests::settle(rt, 2);
    assert!(
        renderer.all_dropped(),
        "closing the file let go of its viewer"
    );
    rt.update(|s, _| crate::panes::ask_dialog::set_reading(s, Some(0), None));
    crate::screen_tests::settle(rt, 2);
}

#[test]
fn a_renderer_that_wont_start_says_previews_arent_available_and_open_in_stays() {
    // The app's own client, pointed at a program that isn't there.
    let missing = std::env::temp_dir()
        .join(format!("alfonso-no-pdf-renderer-{}", std::process::id()))
        .join("alfonso-desktop-pdf");
    let mut rt = crate::screen_tests::window_of(SIZE);
    rt.update(move |s, _| {
        s.pdf.install(alfonso_pdf_client::Service::with_renderer(
            missing,
            Duration::from_secs(5),
        ));
        super::open_ask(s);
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    while !shows(&rt, words::UNAVAILABLE) {
        assert!(Instant::now() < deadline, "the preview says why it can't");
        rt.frame(1. / 60.);
        std::thread::sleep(Duration::from_millis(5));
    }
    let open_in = alfonso_core::panes::document::FileCommand::OpenIn.label();
    assert!(crate::screen_tests::labelled(&rt, open_in).is_some());
    assert!(!shows(&rt, words::file_failed(true)), "it is not the file");
}

#[test]
fn a_file_whose_pages_cant_be_read_says_so_in_place_of_the_pages() {
    let renderer = Scripted::new(Script::Damaged, false);
    let mut rt = ask_window(SIZE, &renderer);
    until(&mut rt, "the page sizes are asked for", |_| {
        renderer.viewers() > 0
    });
    assert!(shows(&rt, words::OPENING));
    renderer.answer(None);
    until(&mut rt, "the file failure", |rt| {
        shows(rt, words::file_failed(true))
    });
    let key = key_of(&rt);
    assert!(rect_of(&rt, &format!("pdf-{key}-toolbar")).is_none());
    assert!(!shows(&rt, words::OPENING));
}

#[test]
fn a_page_that_fails_says_so_in_its_own_space_and_is_never_asked_for_again() {
    let renderer = pages(&[0], false);
    let mut rt = ask_window(SIZE, &renderer);
    until(&mut rt, "the page sizes are asked for", |_| {
        renderer.viewers() > 0
    });
    for _ in 0..3 {
        renderer.answer(None);
        crate::screen_tests::settle(&mut rt, 2);
    }
    until(&mut rt, "page 1 says it failed", |rt| {
        shows(rt, words::PAGE_FAILED) && page_rect(rt, 0).is_some()
    });
    assert!(
        preview(&rt).unwrap().pictures.contains_key(&1),
        "the next page is still drawn"
    );
    let asked = renderer.demands().len();
    focus_paper(&mut rt);
    for zoom in ["+", "+", "0"] {
        press(&mut rt, Key::Text(zoom.into()), PLAIN);
        renderer.answer(None);
        rt.frame(1. / 60.);
    }
    press(&mut rt, Key::Down, PLAIN);
    renderer.answer(None);
    crate::screen_tests::settle(&mut rt, 2);
    assert!(renderer.demands().len() > asked, "the zooms asked again");
    for (_, demand) in &renderer.demands()[asked..] {
        if let Demand::Pages { visible, ahead, .. } = demand {
            assert!(
                visible.iter().chain(ahead).all(|p| p.page != 0),
                "page 1 was asked for again: {demand:?}"
            );
        }
    }
    assert!(shows(&rt, words::PAGE_FAILED));
    assert!(shows(&rt, "Page 1 of 12"), "the controls stay");
}

#[test]
fn a_page_read_ahead_that_fails_says_so_only_once_it_is_scrolled_to() {
    let probe = pages(&[], false);
    let mut rt = ask_window(SIZE, &probe);
    answer_until_shown(&mut rt, &probe);
    let (_, ahead) = first_pages(&probe);
    let ahead = ahead.expect("a page is read ahead") as usize;

    let renderer = pages(&[ahead], false);
    let mut rt = ask_window(SIZE, &renderer);
    answer_until_shown(&mut rt, &renderer);
    renderer.answer(None);
    crate::screen_tests::settle(&mut rt, 3);
    let p = preview(&rt).unwrap();
    assert!(p.rules.view().unwrap().in_sight().end <= ahead);
    assert!(!shows(&rt, words::PAGE_FAILED), "not in sight yet");
    focus_paper(&mut rt);
    for _ in 0..ahead {
        press(&mut rt, Key::PageDown, PLAIN);
    }
    until(&mut rt, "the failure once in sight", |rt| {
        shows(rt, words::PAGE_FAILED) && page_rect(rt, ahead).is_some()
    });
}

/// The pictures held and whether page 1 shows its failure, once pages 1
/// and 2 have been answered in `order`.
fn answered_in(order: [u32; 2]) -> (BTreeSet<usize>, bool) {
    let renderer = pages(&[0], false);
    let mut rt = ask_window(SIZE, &renderer);
    until(&mut rt, "the page sizes are asked for", |_| {
        renderer.viewers() > 0
    });
    renderer.answer(Some(&[]));
    until(&mut rt, "pages are asked for", |_| {
        renderer
            .demands()
            .iter()
            .any(|(_, d)| matches!(d, Demand::Pages { .. }))
    });
    renderer.answer(Some(&order));
    crate::screen_tests::settle(&mut rt, 3);
    let p = preview(&rt).unwrap();
    (
        p.pictures.keys().copied().collect(),
        p.rules.shows_failure(0),
    )
}

#[test]
fn a_picture_and_a_page_failure_land_the_same_whichever_comes_first() {
    let first = answered_in([0, 1]);
    assert_eq!(first, (BTreeSet::from([1]), true));
    assert_eq!(answered_in([1, 0]), first);
}

#[test]
fn a_renderer_lost_after_a_picture_ends_the_preview_and_drops_its_pictures() {
    let renderer = pages(&[], false);
    let mut rt = ask_window(SIZE, &renderer);
    answer_until_shown(&mut rt, &renderer);
    renderer.set_script(Script::Missing);
    // A scroll asks for new pages, which the renderer can't start.
    wheel(&mut rt, -2000.);
    rt.frame(1. / 60.);
    renderer.answer(None);
    until(&mut rt, "the renderer is missing", |rt| {
        shows(rt, words::UNAVAILABLE)
    });
    assert!(preview(&rt).unwrap().pictures.is_empty());
}

#[test]
fn a_cancelled_page_is_no_failure_and_opening_the_file_again_starts_afresh() {
    let renderer = pages(&[0], false);
    let mut rt = ask_window(SIZE, &renderer);
    until(&mut rt, "the page sizes are asked for", |_| {
        renderer.viewers() > 0
    });
    renderer.answer(Some(&[]));
    until(&mut rt, "pages are asked for", |_| {
        last_pages_any(&renderer)
    });
    // Leaving the first pages before they arrive cancels them.
    focus_paper(&mut rt);
    press(&mut rt, Key::End, PLAIN);
    crate::screen_tests::settle(&mut rt, 2);
    let p = preview(&rt).unwrap();
    assert!(p.rules.view().unwrap().page() + 1 == PAGES);
    assert!(!p.rules.shows_failure(0));
    press(&mut rt, Key::Home, PLAIN);
    renderer.answer(None);
    until(&mut rt, "page 1 fails once asked for", |rt| {
        shows(rt, words::PAGE_FAILED)
    });
    let before = key_of(&rt);
    reopen(&mut rt, &renderer);
    until(&mut rt, "a new viewer asks for the page sizes", |_| {
        renderer.viewers() == 2
    });
    assert_ne!(key_of(&rt), before, "a new preview");
    assert!(!shows(&rt, words::PAGE_FAILED), "the failure was not kept");
    let first = renderer.demands().into_iter().find(|(v, _)| *v == 1);
    assert_eq!(first, Some((1, Demand::Measure)));
}

fn last_pages_any(renderer: &Scripted) -> bool {
    renderer
        .demands()
        .iter()
        .any(|(_, d)| matches!(d, Demand::Pages { .. }))
}
