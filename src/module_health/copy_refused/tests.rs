use alfonso_core::wire::recognition::Recovery;
use rune::clipboard;
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::dialog::Dialog;
use crate::screen_tests::{click, keyboard_at, rect_of, settle, window_of};

fn scene(name: &str) -> Runtime<App> {
    let (_, show) = SCENES.iter().find(|(scene, _)| *scene == name).unwrap();
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| show(s));
    settle(&mut rt, 5);
    rt
}

fn keyed(rt: &Runtime<App>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not drawn"))
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

/// Where Tab takes the keyboard, from the page's first control on.
fn tab_stops(rt: &mut Runtime<App>, first: &str, count: usize) -> Vec<String> {
    for _ in 0..100 {
        press(rt, Key::Tab);
        if keyboard_at(rt).as_deref() == Some(first) {
            let mut stops = vec![first.to_owned()];
            while stops.len() < count {
                press(rt, Key::Tab);
                stops.push(keyboard_at(rt).unwrap_or_default());
            }
            return stops;
        }
    }
    panic!("Tab never reached {first}: {:?}", keyboard_at(rt));
}

#[test]
fn the_page_stands_for_the_window_with_its_command_and_two_buttons() {
    let mut rt = scene("copy-refused");
    let pane = crate::holder::pane_key(rt.state.view_of(crate::state::FIRST).root.panes()[0].0);
    let line = "It is older than version 0.2.0, or it was changed after it was signed. Install \
                Alfonso again with:";
    assert_eq!(
        keyed(&rt, REFUSED).label.as_deref(),
        Some(
            format!(
                "CortexKit doesn’t accept this copy of Alfonso. {line} ck setup alfonso-desktop"
            )
            .as_str()
        )
    );
    assert_eq!(
        keyed(&rt, "copy-refused-reason").text.as_deref(),
        Some(line)
    );
    assert!(rect_of(&rt, &pane).is_none(), "a pane is drawn behind it");
    for edge in ["title-bar", "rail", "status"] {
        assert!(rect_of(&rt, edge).is_none(), "{edge} stands around it");
    }
    assert_eq!(keyed(&rt, PRIMARY).label.as_deref(), Some("Check again"));
    assert_eq!(
        keyed(&rt, DOCTOR_BUTTON).label.as_deref(),
        Some("Check this computer")
    );

    let held = clipboard::memory();
    rt.use_clipboard(&held);
    let copy = keyed(&rt, recovery::COPY).rect;
    click(&mut rt, copy);
    settle(&mut rt, 3);
    assert_eq!(held.content().unwrap().text(), "ck setup alfonso-desktop");

    rt.update(|s, _| *s.data.copy_refused = None);
    settle(&mut rt, 3);
    assert!(rect_of(&rt, REFUSED).is_none());
    assert!(rect_of(&rt, &pane).is_some(), "the panes came back");
}

#[test]
fn the_keyboard_alone_reaches_every_control_and_comes_back_from_the_doctor() {
    let mut rt = scene("copy-refused");
    assert_eq!(
        tab_stops(&mut rt, recovery::COPY, 3),
        [recovery::COPY, PRIMARY, DOCTOR_BUTTON]
    );
    press(&mut rt, Key::Enter);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::Doctor(_))
    ));
    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(keyboard_at(&rt).as_deref(), Some(DOCTOR_BUTTON));
}

#[test]
fn without_a_message_it_says_to_install_again() {
    let rt = scene("copy-refused-no-message");
    assert_eq!(
        keyed(&rt, "copy-refused-reason").text.as_deref(),
        Some("Install Alfonso again, then open it.")
    );
    assert!(rect_of(&rt, recovery::COMMAND).is_none());
}

#[test]
fn still_checking_is_a_spoken_status_with_no_buttons() {
    let rt = scene("copy-still-checking");
    let title = "CortexKit is still checking this copy of Alfonso";
    let line = "If a question about Alfonso is open on this computer, answer it there. Alfonso goes on by itself after that.";
    let page = keyed(&rt, STILL_CHECKING);
    assert_eq!(page.role, "status");
    assert_eq!(
        page.label.as_deref(),
        Some(format!("{title}. {line}").as_str())
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(title))
    );
    assert_eq!(
        keyed(&rt, "copy-still-checking-reason").text.as_deref(),
        Some(line)
    );
    for key in ["copy-still-checking-buttons", "title-bar", "rail", "status"] {
        assert!(rect_of(&rt, key).is_none(), "{key} stands around it");
    }
}

#[test]
fn a_version_that_waits_is_offered_first_and_opens_the_restarts_question() {
    let mut rt = scene("copy-refused-newer-waits");
    assert_eq!(
        keyed(&rt, "copy-refused-reason").text.as_deref(),
        Some("A newer version is ready. Restart Alfonso to use it.")
    );
    assert!(rect_of(&rt, recovery::COMMAND).is_none());
    assert_eq!(
        keyed(&rt, PRIMARY).label.as_deref(),
        Some("Restart Alfonso\u{2026}")
    );
    tab_stops(&mut rt, PRIMARY, 1);
    press(&mut rt, Key::Enter);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::RestartAlfonso(_))
    ));
    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(keyboard_at(&rt).as_deref(), Some(PRIMARY));
}

/// Text from the service is never drawn as a link or in another style.
#[test]
fn the_message_is_drawn_as_it_is() {
    let mut rt = scene("copy-refused");
    let message = "See **this** [page](https://example.com) or https://example.com.";
    rt.update(|s, _| *s.data.copy_refused = Some(Refusal::read(message)));
    settle(&mut rt, 3);
    let notice = keyed(&rt, REFUSED).rect;
    assert_eq!(
        keyed(&rt, "copy-refused-reason").text.as_deref(),
        Some(message)
    );
    assert!(
        rt.elements().iter().all(|e| e.role != "link"
            || e.rect[0] < notice[0]
            || e.rect[1] >= notice[1] + notice[3])
    );
}

/// Settings can be drawn without the modules, but while CortexKit refuses this
/// copy of Alfonso nothing the person presses there reaches it.
#[test]
fn settings_gives_way_to_the_page_too() {
    let rt = scene("copy-refused-settings");
    assert!(rect_of(&rt, REFUSED).is_some());
    assert!(rect_of(&rt, "status").is_none() && rect_of(&rt, "rail").is_none());
    assert_eq!(keyboard_at(&rt).as_deref(), Some(PRIMARY));
}

#[test]
fn a_copy_the_recovery_page_stands_for_never_gets_the_notice() {
    for state in [Recovery::Installed, Recovery::Unchecked { cdhash: None }] {
        let mut rt = scene("copy-refused");
        rt.update(|s, _| *s.data.link = Link::Recovery(state.clone()));
        settle(&mut rt, 3);
        assert!(rect_of(&rt, recovery::RECOVERY).is_some(), "{state:?}");
        assert!(rect_of(&rt, REFUSED).is_none(), "{state:?}");
        assert!(rect_of(&rt, PRIMARY).is_none(), "{state:?}");
    }
}

/// A picture's window has no connection to touch.
#[test]
fn check_again_does_nothing_without_a_connection() {
    let mut rt = scene("copy-refused");
    tab_stops(&mut rt, PRIMARY, 1);
    press(&mut rt, Key::Enter);
    assert!(!*rt.state.data.trying_link);
    assert!(rect_of(&rt, REFUSED).is_some());
}
