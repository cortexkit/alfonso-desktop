//! Pages measured and drawn by the real renderer over its pipes: sizes,
//! turns and crops, and text, pictures and drawings on white paper.

use super::support;

use alfonso_pdf_wire::synthetic::{self, Fixture, LONG_PAGES};
use alfonso_pdf_wire::{Render, RenderExpect};
use support::{dark, measure, pixel, render, white};

/// Checks that the renderer measures every page of `fixture` at the size
/// the generator wrote it with.
#[track_caller]
fn assert_measures(fixture: &Fixture) {
    let measured = measure(&fixture.bytes).measure();
    assert_eq!(measured.pages().len(), fixture.pages.len(), "page count");
    for (number, (got, want)) in (1..).zip(measured.pages().iter().zip(&fixture.pages)) {
        assert!(
            (got.width() - want.width()).abs() < 0.01
                && (got.height() - want.height()).abs() < 0.01
                && got.rotation() == want.rotation(),
            "page {number}: measured {got:?}, written {want:?}"
        );
    }
}

/// Page `page` (from zero) of `fixture` drawn `width` pixels wide, checked as
/// the app checks a reply: exactly that wide, and as tall as the page's own
/// shape makes that width, give or take one pixel.
#[track_caller]
fn draw(fixture: &Fixture, page: u32, width: u32) -> Render {
    let size = fixture.pages[page as usize];
    let exact = f64::from(size.height()) * f64::from(width) / f64::from(size.width());
    let expect = RenderExpect {
        count: fixture.pages.len() as u32,
        page,
        width,
        heights: (exact - 1.0).ceil().max(1.0) as u32..=(exact + 1.0).floor() as u32,
    };
    render(&fixture.bytes, page, width).render(&expect)
}

#[test]
fn mixed_pages_measure_as_shown_after_rotation_and_crop() {
    assert_measures(&synthetic::mixed_geometry());
}

#[test]
fn mixed_pages_are_drawn_upright_at_their_own_shape_on_white_paper() {
    let fixture = synthetic::mixed_geometry();
    for (page, size) in (0..).zip(&fixture.pages) {
        let image = draw(&fixture, page, 400);
        let (right, bottom) = (image.width() - 1, image.height() - 1);
        // Each page draws a black square, its side 15% of the page's shorter
        // side, in the corner shown top left once the page is turned. Probe
        // a third of the way into it, and as far in from the other corners.
        let side = 0.15 * size.width().min(size.height()) * 400.0 / size.width();
        let inset = (side / 3.0) as u32;
        let number = page + 1;
        assert!(dark(pixel(&image, inset, inset)), "page {number}: top left");
        for (x, y, corner) in [
            (right - inset, inset, "top right"),
            (inset, bottom - inset, "bottom left"),
            (right - inset, bottom - inset, "bottom right"),
        ] {
            assert!(white(pixel(&image, x, y)), "page {number}: {corner}");
        }
    }
}

#[test]
fn a_text_page_is_dark_text_on_white() {
    let image = draw(&synthetic::text_page(), 0, 612);
    let pixels = image.rgba().as_chunks::<4>().0;
    let rgb = |p: &[u8; 4]| [p[0], p[1], p[2]];
    let inked = pixels.iter().filter(|p| dark(rgb(p))).count();
    let paper = pixels.iter().filter(|p| white(rgb(p))).count();
    assert!(inked * 500 > pixels.len(), "{inked} dark pixels");
    assert!(paper * 10 > pixels.len() * 8, "{paper} white pixels");
    // At one pixel a point, the 24-point heading's baseline is 72 pixels
    // from the top and the paper above it is clear.
    assert!((50..72).any(|y| (72..300).any(|x| dark(pixel(&image, x, y)))));
    assert!((0..40).all(|y| (0..612).all(|x| white(pixel(&image, x, y)))));
}

#[test]
fn an_image_only_document_shows_its_picture() {
    let fixture = synthetic::image_only();
    // The picture's blue is 160 everywhere; its red rises left to right and
    // its green top to bottom, so its middle is about 128 of each.
    let picture = |[r, g, b]: [u8; 3]| {
        (140..=180).contains(&b) && (90..=170).contains(&r) && (90..=170).contains(&g)
    };
    // Page 1 places it at 72 to 540 points across and 80 to 392 down.
    let placed = draw(&fixture, 0, 612);
    assert!(
        picture(pixel(&placed, 306, 236)),
        "{:?}",
        pixel(&placed, 306, 236)
    );
    assert!(white(pixel(&placed, 36, 36)));
    assert!(white(pixel(&placed, 306, 600)));
    // Page 2 is landscape and the picture fills it.
    let filled = draw(&fixture, 1, 396);
    assert!(
        picture(pixel(&filled, 198, 153)),
        "{:?}",
        pixel(&filled, 198, 153)
    );
    for (x, y) in [(3, 3), (392, 3), (3, 302), (392, 302)] {
        assert!(!white(pixel(&filled, x, y)), "corner {x},{y}");
    }
}

#[test]
fn a_vector_page_draws_its_shapes() {
    let image = draw(&synthetic::vector_page(), 0, 612);
    // At one pixel a point; the drawing's coordinates count up from the
    // bottom, the image's down from the top, 792 points apart.
    let [r, g, b] = pixel(&image, 172, 132);
    assert!(r > 180 && g < 100 && b < 100, "red rectangle: {r},{g},{b}");
    let [r, g, b] = pixel(&image, 440, 132);
    assert!(b > 180 && r < 100, "blue rectangle: {r},{g},{b}");
    let [r, g, b] = pixel(&image, 306, 532);
    assert!(
        r > 200 && (130..=220).contains(&g) && b < 80,
        "yellow circle: {r},{g},{b}"
    );
    assert!(white(pixel(&image, 10, 10)));
}

#[test]
fn a_long_document_measures_every_page_and_draws_its_first_middle_and_last() {
    let fixture = synthetic::long_mixed();
    assert_eq!(fixture.pages.len(), LONG_PAGES as usize);
    assert_measures(&fixture);
    let last = LONG_PAGES - 1;
    let drawn: Vec<(u32, Render)> = [0, 1, 119, last - 1, last]
        .into_iter()
        .map(|page| (page, draw(&fixture, page, 200)))
        .collect();
    for (page, image) in &drawn {
        // Pages alternate portrait and landscape, the first portrait.
        let portrait = page % 2 == 0;
        assert_eq!(
            image.height() > image.width(),
            portrait,
            "page {}",
            page + 1
        );
    }
    // Each page prints its own number, so no two images of the same shape
    // are alike.
    for (i, (first, a)) in drawn.iter().enumerate() {
        for (second, b) in &drawn[i + 1..] {
            assert!(
                a.rgba() != b.rgba(),
                "pages {} and {} match",
                first + 1,
                second + 1
            );
        }
    }
}
