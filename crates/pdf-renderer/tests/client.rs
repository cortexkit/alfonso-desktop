//! The app's client, `alfonso-pdf-client`, running this renderer as the app
//! runs it: one document measured, then one of its turned pages drawn.

use alfonso_pdf_client::{Demand, Outcome, Page, Service};
use alfonso_pdf_wire::synthetic;
use std::{
    sync::{Arc, mpsc},
    time::Duration,
};

/// The renderer Cargo built for these tests.
const RENDERER: &str = env!("CARGO_BIN_EXE_alfonso-desktop-pdf");

/// Each run's deadline. The app gives five seconds; a test build on a busy
/// machine gets more, so only a renderer that hangs fails here.
const DEADLINE: Duration = Duration::from_secs(60);

/// The next result for a viewer whose wake function signals `woken`.
fn next(viewer: &alfonso_pdf_client::Viewer, woken: &mpsc::Receiver<()>) -> Outcome {
    loop {
        let mut taken = viewer.take();
        if let Some(outcome) = taken.pop() {
            assert!(taken.is_empty(), "more than one result");
            return outcome;
        }
        woken
            .recv_timeout(DEADLINE * 2)
            .expect("a result before the deadline");
    }
}

#[test]
fn the_client_measures_and_draws_a_page_with_the_real_renderer() {
    let service = Service::with_renderer(RENDERER, DEADLINE);
    let (wake, woken) = mpsc::channel();
    let viewer = service.viewer(move || {
        let _ = wake.send(());
    });
    let fixture = synthetic::mixed_geometry();
    let document = Arc::new(fixture.bytes.clone());

    viewer
        .demand(&document, Demand::Measure)
        .expect("a valid demand");
    let Outcome::Measured(measured) = next(&viewer, &woken) else {
        panic!("the document wasn't measured");
    };
    assert_eq!(measured.pages().len(), fixture.pages.len());
    for (got, want) in measured.pages().iter().zip(&fixture.pages) {
        assert!(
            (got.width() - want.width()).abs() < 0.01
                && (got.height() - want.height()).abs() < 0.01,
            "measured {got:?}, written {want:?}"
        );
    }

    // The page turned a quarter: drawn upright, wider than tall, with the
    // black square the generator puts in the corner shown top left.
    let number = 3;
    let size = measured.pages()[number as usize];
    assert!(size.width() > size.height(), "{size:?}");
    let width = 300;
    let exact = f64::from(size.height()) * f64::from(width) / f64::from(size.width());
    let page = Page {
        page: number,
        width,
        height: exact.ceil() as u32,
    };
    viewer
        .demand(
            &document,
            Demand::Pages {
                count: measured.count(),
                visible: vec![page],
                ahead: None,
            },
        )
        .expect("a valid demand");
    let Outcome::Rendered(image) = next(&viewer, &woken) else {
        panic!("the page wasn't drawn");
    };
    assert_eq!((image.page(), image.width()), (number, width));
    // The renderer rounds the height to a whole pixel.
    assert!(
        (f64::from(image.height()) - exact).abs() < 1.0,
        "{} rows for {exact}",
        image.height()
    );
    let pixel = |x: u32, y: u32| {
        let at = 4 * (y as usize * width as usize + x as usize);
        image.rgba()[at..at + 3].to_vec()
    };
    assert!(pixel(4, 4).iter().all(|c| *c < 64), "top left isn't dark");
    let (right, bottom) = (image.width() - 5, image.height() - 5);
    assert!(
        pixel(right, bottom).iter().all(|c| *c > 245),
        "bottom right isn't white"
    );
}
