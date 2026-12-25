//! The decoder wakes the main window even if the picture belongs to
//! another window. Check the first frame after that wake: a later frame
//! from an unrelated event could hide a missed redraw.

use std::time::{Duration, Instant};

use rune::Runtime;

use super::{
    READER, draws_pixels, hold_picture, pause_picture_decoders, picture_id, pictures_scene, png,
};
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::screen_tests::{rect_of, settle};
use crate::source::connection::testing::LinkControl;
use crate::state::App;
use alfonso_core::wire::Link;

const LIMIT: Duration = Duration::from_secs(30);

/// A window `key` of none names the main window, here and in [`frame_of`].
/// Gives the picture's place, and whether its pixels are drawn in it.
fn picture_in(rt: &mut Runtime<App>, key: Option<&str>, stage: &str) -> ([f32; 4], bool) {
    let at = |rt: &Runtime<App>| {
        let picture = format!("reader-picture-{}", picture_id(0));
        let place = rect_of(rt, &picture)
            .unwrap_or_else(|| panic!("{stage}: the reader shows the picture's frame"));
        (place, draws_pixels(rt, &picture))
    };
    match key {
        None => at(rt),
        Some(key) => rt
            .with_window(key, |rt| at(rt))
            .expect("the window is open"),
    }
}

fn frame_of(rt: &mut Runtime<App>, key: Option<&str>) {
    match key {
        None => rt.frame(0.),
        Some(key) => rt
            .with_window(key, |rt| rt.frame(0.))
            .expect("the window is open"),
    };
}

/// Return the reader's picture bounds, and whether it is drawn, before and
/// after releasing the decoder. A quiet connection exercises the live path without any data
/// arriving to trigger a redraw.
fn drawn_after_the_decode(live: bool, other: bool) -> [([f32; 4], bool); 2] {
    let (mut rt, b) = two_windows();
    rt.update(|s, _| {
        crate::shown::Shown::quiet(&mut s.creatures).decode_in_background();
        pictures_scene(s, 0, |_| false);
    });
    let reader = other.then_some(b.as_str());
    if other {
        in_window(&mut rt, &b, |s, tx| {
            s.open_view_keyed("Artifacts", tx);
            let key = crate::panes::artifacts::place_key(s, tx.window_key());
            s.windows
                .get_mut(tx.window_key())
                .panes
                .artifacts
                .pick(&key, &picture_id(0));
        });
        rt.update(|s, tx| s.open_view("Transcripts", tx));
    }
    settle(&mut rt, 3);
    rt.with_window(&b, |rt| settle(rt, 3));
    assert_eq!(
        rt.state
            .windows
            .get(reader)
            .panes
            .reader
            .open_pending(READER),
        Some(true),
        "the reader waits for the picture's bytes"
    );
    if other {
        assert_eq!(
            rt.state.windows.first().panes.reader.open_pending(READER),
            None,
            "the main window shows no reader"
        );
    }
    let (release, _probes) = pause_picture_decoders();
    // The bytes are held as the connection starts, so the connected poll
    // has no read of them to send.
    let (connection, link) = LinkControl::start();
    rt.update(move |s, _| {
        hold_picture(s, 0, png(1));
        if live {
            *s.live = Some(connection);
        }
    });
    if live {
        // Connected, as the window would be: one still connecting shows
        // that in place of the page's panes.
        link.attempt()
            .send(Link::Connected {
                modules: 4,
                ready: 4,
            })
            .unwrap();
        link.wait_for_wake();
        rt.frame(0.);
        assert!(rt.state.data.link.is_connected());
    }
    let deadline = Instant::now() + LIMIT;
    let watch = loop {
        frame_of(&mut rt, reader);
        if let Some(watch) = rt.state.panes.reader.pictures.watch_of(&picture_id(0)) {
            break watch;
        }
        assert!(Instant::now() < deadline, "the reader asks for the decode");
    };
    settle(&mut rt, 2);
    rt.with_window(&b, |rt| settle(rt, 2));
    let before = picture_in(&mut rt, reader, "before");
    assert_eq!(watch.span().decoded, None, "the decode is still parked");
    drop(release);
    assert!(
        watch.wait_for_decode(LIMIT).is_some(),
        "the image cache's waker stamps the decode"
    );
    rt.frame(0.);
    // The main window's poll is the first after the decode, the one the
    // reader's timing log counts as the decode's next poll, even where
    // the main window shows no reader.
    assert!(
        watch.span().framed.is_some(),
        "the main window's poll stamps the decode's next poll"
    );
    if other {
        frame_of(&mut rt, reader);
    }
    [before, picture_in(&mut rt, reader, "after")]
}

/// The test picture is 400 by 300. Allow one point for rounding.
fn at_its_shape([_, _, w, h]: [f32; 4]) -> bool {
    w > 0. && (h - w * 3. / 4.).abs() < 1.
}

/// The connected cases are the ones that regressed; the design sample's
/// poll, which already reported the decode, is the control.
#[test]
fn a_decoded_picture_is_drawn_by_the_frames_its_decode_brings_in_every_window() {
    let mut missed = Vec::new();
    for (live, other) in [(false, true), (true, false), (true, true)] {
        let [(before, early), (after, drawn)] = drawn_after_the_decode(live, other);
        let case = format!(
            "{} reader, {}",
            if other {
                "a second window's"
            } else {
                "the main window's"
            },
            if live {
                "connected"
            } else {
                "the design sample"
            },
        );
        assert!(!early, "{case}: nothing drawn while decoding");
        assert!(at_its_shape(before), "{case}: its place has its shape");
        if !drawn || after != before {
            missed.push(format!("{case}: {after:?}"));
        }
    }
    assert!(
        missed.is_empty(),
        "not drawn in its place after the decode's frames: {missed:?}"
    );
}
