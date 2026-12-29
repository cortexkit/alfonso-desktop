//! The registered PDF scenes, each at the split an ask opens with (980×640,
//! 1280×800 and 1728×1080) and at a wider one (980×640 and 1280×800),
//! checked by where things are drawn and what they say. The dark check
//! lives here too: the app has no dark theme to register a scene with, so
//! the test applies a dark palette of its own.

use alfonso_core::panes::pdf::preview as words;
use rune::Runtime;

use super::{page_rect, paper_rect, preview, shows, until};
use crate::panes::document::pdf_scenes::{self, PAGES, SIZES, State};
use crate::panes::pdf::transport::Scripted;
use crate::screen_tests::{rect_of, settle, window_of};
use crate::state::App;

/// Every size and split a scene is checked at.
const CASES: [((f32, f32), bool); 5] = [
    ((980., 640.), false),
    ((1280., 800.), false),
    ((1728., 1080.), false),
    ((980., 640.), true),
    ((1280., 800.), true),
];

fn scene(size: (f32, f32), state: State, wide: bool) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(move |s, _| pdf_scenes::show(s, state, wide));
    let case = format!("{state:?} at {size:?}, wide {wide}");
    until(&mut rt, &case, |rt| match state {
        State::Opening => shows(rt, words::OPENING),
        State::FileFailed => shows(rt, words::file_failed(true)),
        State::Unavailable => shows(rt, words::UNAVAILABLE),
        State::PageFailed => shows(rt, words::PAGE_FAILED),
        State::Page | State::Zoomed => {
            preview(rt).is_some_and(|p| p.pictures.contains_key(&0)) && page_rect(rt, 0).is_some()
        }
    });
    settle(&mut rt, 3);
    rt
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1.
}

/// Whether `inner` lies within `outer`, give or take a point.
fn within(inner: [f32; 4], outer: [f32; 4]) -> bool {
    inner[0] >= outer[0] - 1.
        && inner[1] >= outer[1] - 1.
        && inner[0] + inner[2] <= outer[0] + outer[2] + 1.
        && inner[1] + inner[3] <= outer[1] + outer[3] + 1.
}

fn words_rect(rt: &Runtime<App>, words: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some(words) && !e.exiting)
        .map(|e| e.rect)
        .unwrap_or_else(|| panic!("{words:?} is drawn"))
}

/// What every state keeps: the file's header with Open in…, the controls
/// that change files, and words that fit inside the paper.
fn check_frame(rt: &Runtime<App>, case: &str) {
    let open_in = alfonso_core::panes::document::FileCommand::OpenIn.label();
    assert!(
        crate::screen_tests::labelled(rt, open_in).is_some(),
        "{case}: Open in… stays in the header"
    );
    assert!(rect_of(rt, "next-file").is_some(), "{case}: the next file");
    assert!(shows(rt, "1 of 3"), "{case}: the file count");
    let paper = paper_rect(rt).unwrap_or_else(|| panic!("{case}: the paper is drawn"));
    assert!(
        paper[2] > 200. && paper[3] > 100.,
        "{case}: paper {paper:?}"
    );
}

/// The page's own width and height in points at fit width on `paper`.
fn fit(paper: [f32; 4], page: usize) -> (f32, f32) {
    let (w, h) = SIZES[page % SIZES.len()];
    let width = paper[2] - 24.;
    (width, width * h / w)
}

fn check_pages(rt: &Runtime<App>, case: &str, zoom: f32) {
    let paper = paper_rect(rt).unwrap();
    let key = preview(rt).unwrap().key;
    let toolbar = rect_of(rt, &format!("pdf-{key}-toolbar")).expect("the toolbar");
    assert!(
        toolbar[0] + toolbar[2] <= paper[0] + paper[2] + 1.,
        "{case}: the toolbar {toolbar:?} fits over the paper {paper:?}"
    );
    assert!(
        toolbar[1] + toolbar[3] <= paper[1] + 1.,
        "{case}: the toolbar sits above the paper"
    );
    assert!(shows(rt, "Page 1 of 12"), "{case}: the count");
    for name in [words::PREVIOUS_PAGE, words::NEXT_PAGE, words::ZOOM_IN] {
        let named = rt
            .elements()
            .into_iter()
            .any(|e| e.label.as_deref() == Some(name) && !e.exiting);
        assert!(named, "{case}: {name}");
    }
    let page = page_rect(rt, 0).expect("the first page");
    let (width, height) = fit(paper, 0);
    assert!(
        near(page[2], width * zoom) && near(page[3], height * zoom),
        "{case}: page 1 is {page:?}, wanted {}×{}",
        width * zoom,
        height * zoom
    );
    assert!(near(page[1], paper[1] + 12.), "{case}: the top gutter");
    if zoom == 1. {
        assert!(near(page[0], paper[0] + 12.), "{case}: the left gutter");
    }
    // Every page drawn is in sight, and only those near sight are built.
    let built = (0..PAGES).filter(|&p| page_rect(rt, p).is_some()).count();
    assert!((1..PAGES).contains(&built), "{case}: {built} pages built");
}

#[test]
fn the_page_scenes_show_the_first_pages_at_fit_width_under_a_toolbar_that_fits() {
    for (size, wide) in CASES {
        let case = format!("page at {size:?}, wide {wide}");
        let rt = scene(size, State::Page, wide);
        check_frame(&rt, &case);
        check_pages(&rt, &case, 1.);
        assert!(shows(&rt, "100%"), "{case}");
    }
}

#[test]
fn the_zoomed_scenes_draw_the_pages_wider_than_the_paper_at_the_zoom_they_say() {
    for (size, wide) in CASES {
        let case = format!("zoomed at {size:?}, wide {wide}");
        let rt = scene(size, State::Zoomed, wide);
        check_frame(&rt, &case);
        assert!(shows(&rt, "156%"), "{case}");
        check_pages(&rt, &case, 1.5625);
    }
}

#[test]
fn the_page_failure_scenes_say_so_in_the_first_page_and_keep_the_others() {
    for (size, wide) in CASES {
        let case = format!("page failure at {size:?}, wide {wide}");
        let mut rt = scene(size, State::PageFailed, wide);
        check_frame(&rt, &case);
        let page = page_rect(&rt, 0).expect("the failed page keeps its space");
        let said = words_rect(&rt, words::PAGE_FAILED);
        assert!(within(said, page), "{case}: {said:?} in {page:?}");
        let paper = paper_rect(&rt).unwrap();
        assert!(within(said, paper), "{case}: {said:?} outside {paper:?}");
        assert!(shows(&rt, "Page 1 of 12"), "{case}: the toolbar stays");
        let p = preview(&rt).unwrap();
        assert!(!p.pictures.contains_key(&0));

        // At high zoom even the centre of page one can be off screen in
        // both directions. The message belongs in the part still in sight.
        super::focus_paper(&mut rt);
        for _ in 0..5 {
            super::press(&mut rt, rune::Key::Text("+".into()), super::SHIFT);
        }
        super::wheel(&mut rt, -100.);
        assert!(shows(&rt, "300%"));
        let said = words_rect(&rt, words::PAGE_FAILED);
        assert!(within(said, page_rect(&rt, 0).unwrap()), "{case}: {said:?}");
        assert!(within(said, paper_rect(&rt).unwrap()), "{case}: {said:?}");
    }
}

#[test]
fn the_opening_and_failure_scenes_say_why_inside_the_paper() {
    for state in [State::Opening, State::FileFailed, State::Unavailable] {
        let said = match state {
            State::Opening => words::OPENING,
            State::FileFailed => words::file_failed(true),
            _ => words::UNAVAILABLE,
        };
        for (size, wide) in CASES {
            let case = format!("{state:?} at {size:?}, wide {wide}");
            let rt = scene(size, state, wide);
            check_frame(&rt, &case);
            let words = words_rect(&rt, said);
            let paper = paper_rect(&rt).unwrap();
            assert!(within(words, paper), "{case}: {words:?} in {paper:?}");
            let key = preview(&rt).unwrap().key;
            assert!(
                rect_of(&rt, &format!("pdf-{key}-toolbar")).is_none(),
                "{case}: no toolbar before the pages"
            );
        }
    }
}

/// A dark palette for the check below: the app has no dark theme of its
/// own, so this stands in for one.
fn darken(s: &mut App) {
    use crate::palette::{Srgb, Theme};
    let dark = Theme {
        dark: true,
        foreground: Srgb::rgb(0xe9e9e9),
        background: Srgb::rgb(0x151515),
        popover: Srgb::rgb(0x1e1e1e),
        muted: Srgb::rgb(0x262626),
        secondary: Srgb::rgb(0x2a2a2a),
        border: Srgb::rgb(0x353535),
        ..Theme::DEFAULT_LIGHT
    };
    let (palette, kit) = crate::theme::window(&dark, Default::default(), Some(&s.palette))
        .expect("the dark palette is made");
    *s.palette = palette;
    *s.kit = kit;
}

/// The colour drawn at `x`, `y` in `pixels`, a window `width` points wide.
fn at(pixels: &[u8], width: usize, x: f32, y: f32) -> [u8; 3] {
    let i = (y as usize * width + x as usize) * 4;
    [pixels[i], pixels[i + 1], pixels[i + 2]]
}

fn white(colour: [u8; 3]) -> bool {
    colour.iter().all(|&c| c >= 250)
}

fn dark(colour: [u8; 3]) -> bool {
    // The page's shadow and the rounding of the graphics driver change the
    // ground by a little.
    colour.iter().all(|&c| c <= 110)
}

#[test]
fn in_a_dark_palette_the_pages_and_the_blank_paper_stay_white_on_a_dark_ground() {
    for (size, wide) in CASES {
        for answered in [true, false] {
            let case = format!("at {size:?}, wide {wide}, pictures {answered}");
            let renderer = if answered {
                pdf_scenes::renderer(State::Page)
            } else {
                // Pages whose pictures never come: blank paper.
                Scripted::pages(&SIZES, PAGES, false)
            };
            let mut rt = window_of(size);
            rt.update({
                let renderer = renderer.clone();
                move |s, _| {
                    darken(s);
                    pdf_scenes::show(s, State::Page, wide);
                    s.pdf.install(renderer);
                }
            });
            if !answered {
                until(&mut rt, &case, |_| renderer.viewers() > 0);
                // The page sizes only.
                renderer.answer(Some(&[]));
            }
            until(&mut rt, &case, |rt| {
                page_rect(rt, 0).is_some()
                    && (!answered || preview(rt).is_some_and(|p| p.pictures.contains_key(&0)))
            });
            settle(&mut rt, 3);
            let page = page_rect(&rt, 0).unwrap();
            let paper = paper_rect(&rt).unwrap();
            let pixels = crate::screen_tests::gpu::Pictures::sized(size.0 as u32, size.1 as u32)
                .capture(&mut rt);
            let width = size.0 as usize;
            // Inside the page, below its top marks and above its lines, in
            // the part the paper shows.
            let inside = at(
                &pixels,
                width,
                page[0] + page[2] * 0.5,
                page[1] + page[3] * 0.15,
            );
            assert!(
                page[1] + page[3] * 0.15 < paper[1] + paper[3],
                "{case}: in sight"
            );
            assert!(white(inside), "{case}: the page is {inside:?}");
            // The gutter left of the page is the dark ground.
            let gutter = at(&pixels, width, paper[0] + 5., page[1] + page[3] * 0.5);
            assert!(dark(gutter), "{case}: the ground is {gutter:?}");
            if answered {
                // The picture's own mark near its top left corner is dark.
                let mark = at(
                    &pixels,
                    width,
                    page[0] + page[2] * 0.1,
                    page[1] + page[3] * 0.06,
                );
                assert!(dark(mark), "{case}: the corner mark is {mark:?}");
            }
        }
    }
}
