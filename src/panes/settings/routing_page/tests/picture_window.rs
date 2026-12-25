//! The page's scenes in a window drawn for a picture. A window drawn for a
//! picture runs on a real computer, so whatever it shows and whatever is
//! pressed in it, it must ask routing for nothing.

use rune::Env;

use super::*;
use crate::state::Options;

/// A window that no person uses, over a connection where routing serves the
/// page.
fn picture_window() -> Runtime<App> {
    let start = || {
        let options = Options {
            sample: true,
            ..Options::default()
        };
        App::with_config(options, None, true)
    };
    let size = (1280., 800.);
    crate::app_with_state(size, size, start).headless_runtime(size, Env::new(false, 1.))
}

/// The picture of a draft shows it as the person sees it, with Save changes
/// on.
#[test]
fn the_drawn_draft_could_be_saved() {
    let rt = pictures::scene("draft", (1280., 800.));
    assert!(works(&rt, &part(&rt, super::super::bar::SAVE)));
    assert!(says(&rt, words::NOT_SAVED_YET));
}

#[test]
fn a_picture_window_asks_for_nothing_whatever_is_pressed() {
    for (name, show) in scenes::SCENES {
        let mut rt = picture_window();
        rt.update(|s, _| {
            serve(s);
            show(s);
        });
        settle(&mut rt, 5);
        assert!(shown(&rt.state, FIRST).is_some(), "{name} shows a tab");
        let held = holds(&rt);
        let pressed = rt.elements().into_iter().filter(|e| {
            let ours = e
                .key
                .as_ref()
                .is_some_and(|key| key.starts_with(&part(&rt, "")));
            ours && e.focusable && e.role != "tab"
        });
        let pressed: Vec<_> = pressed.filter_map(|e| e.key).collect();
        for key in pressed {
            // Some presses take others off the page.
            if draws(&rt, &key) {
                click_on(&mut rt, &key);
                push(&mut rt, Key::Escape);
            }
        }
        rt.update(|s, _| assert!(!presses::press(s, FIRST, &never(), By::Press)));
        rt.update(|s, _| assert_eq!(wire::calls(s), [], "{name}"));
        assert_eq!(holds(&rt), held, "{name}");
    }
}
