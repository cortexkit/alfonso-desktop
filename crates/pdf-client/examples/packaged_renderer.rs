//! Run the packaged helper through the same pipe launcher and checks as the app.

use alfonso_pdf_client::{Demand, Outcome, Service};
use std::{path::PathBuf, sync::Arc, sync::mpsc, time::Duration};

fn main() {
    let helper = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .expect("give the packaged PDF helper"),
    );
    let helper = helper.canonicalize().expect("find the packaged PDF helper");
    let fixture = alfonso_pdf_wire::synthetic::text_page();
    let document = Arc::new(fixture.bytes);
    let (wake, ready) = mpsc::channel();
    let service = Service::with_renderer(helper, alfonso_pdf_client::DEADLINE);
    let viewer = service.viewer(move || {
        let _ = wake.send(());
    });
    viewer.demand(&document, Demand::Measure).unwrap();
    ready
        .recv_timeout(Duration::from_secs(10))
        .expect("the PDF helper did not answer");
    let outcomes = viewer.take();
    let [Outcome::Measured(measure)] = outcomes.as_slice() else {
        panic!("the PDF helper did not measure the document: {outcomes:?}")
    };
    assert_eq!(measure.pages(), fixture.pages);
    println!("Packaged PDF helper measured {} page(s)", measure.count());
}
