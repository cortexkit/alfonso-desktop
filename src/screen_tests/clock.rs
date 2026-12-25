use rune::Env;

use crate::{
    SCENES, app_with_state,
    instance::Run,
    state::{App, OPTIONS, Options},
};

use super::{arrivals::Pictures, settle};

// These stand in for different reads of the real clock, without changing the
// clock of the machine or the time other window tests see.
fn morning() -> i64 {
    1_792_828_800_000
}

fn afternoon() -> i64 {
    1_792_857_600_000
}

fn sample(pinned: bool, wall: fn() -> i64) -> App {
    let run = Run::classify(true, true, false, false, false);
    // The control uses the clock a real sample window would get, but is still
    // drawn into a look-only runtime with no real input.
    let display = Run::classify(true, pinned, false, false, false).clock_with(false, wall);
    App::with_clock(
        Options {
            sample: true,
            ..Options::default()
        },
        None,
        run,
        display,
    )
}

#[test]
fn named_scene_pixels_ignore_the_wall_clock() {
    let _ = OPTIONS.set(Options {
        sample: true,
        ..Options::default()
    });
    let mut pictures = Pictures::new();
    let mut draw = |name, init| {
        let size = (1440., 900.);
        let mut rt = app_with_state(size, size, init).headless_runtime(size, Env::new(false, 1.));
        let (_, scene) = SCENES
            .iter()
            .find(|(key, _)| *key == name)
            .expect("named scene");
        rt.update(|s, _| scene(s));
        settle(&mut rt, 4);
        pictures.capture(&mut rt)
    };
    for name in [
        "chat-arrival-cards",
        "chat-files-sent",
        "words-message",
        "wdlg-details",
    ] {
        let first = draw(name, || sample(true, morning));
        let second = draw(name, || sample(true, afternoon));
        assert!(
            first == second,
            "{name}: pinned frames differ with the supplied wall clock"
        );
    }

    let early = draw("chat-files-sent", || sample(false, morning));
    let late = draw("chat-files-sent", || sample(false, afternoon));
    assert!(
        early != late,
        "the control frames must show the different wall times"
    );
}
