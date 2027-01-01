use alfonso_core::panes::welcome as rules;
use alfonso_core::stack::{Here, Start};
use alfonso_core::wire::Link;
use alfonso_core::wire::reconnect::{CONNECTING, NO_LINK};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::*;
pub(super) mod machine;
use crate::dialog::setup::scenes;
use crate::screen_tests::{click, rect_of, settle, window_of, window_starting};

const SIZE: (f32, f32) = (1440., 900.);

fn with(scene: fn(&mut App)) -> Runtime<App> {
    let mut rt = window_of(SIZE);
    rt.update(|s, _| scene(s));
    settle(&mut rt, 4);
    rt
}

/// Whether `text` is drawn, in sight, in some element.
fn shows_text(rt: &Runtime<App>, text: &str) -> bool {
    rt.elements().iter().any(|el| {
        !el.exiting
            && el.text.as_ref().is_some_and(|words| words.contains(text))
            && el.visible[2] > 0.
            && el.visible[3] > 0.
    })
}

/// Whether any of the window's frame is drawn: the title bar with its tabs,
/// the rail, or the status bar's word on the link.
fn frame_drawn(rt: &Runtime<App>) -> bool {
    ["title-bar", "rail", "link"]
        .iter()
        .any(|key| rect_of(rt, key).is_some())
}

fn keyboard_at(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.key)
}

fn here(s: &mut App, here: Here) {
    crate::module_health::scenes::unavailable(s);
    *s.data.stack = crate::source::stack::Read {
        here,
        start: Start::None,
    };
}

#[test]
fn a_computer_with_nothing_set_up_shows_the_welcome_and_nothing_of_the_frame() {
    let rt = with(scenes::not_set_up);
    assert!(rect_of(&rt, WELCOME).is_some(), "no welcome");
    assert!(!frame_drawn(&rt), "the frame stands around the welcome");
    for words in [
        rules::TITLE,
        rules::REASON,
        rules::SET_UP,
        rules::PLAN_FIRST,
    ] {
        assert!(shows_text(&rt, words), "the welcome is missing {words:?}");
    }
    assert!(
        shows_text(&rt, alfonso_core::input::RETURN),
        "no Return hint"
    );
    assert_eq!(
        rect_of(&rt, SET_UP_BUTTON).unwrap()[3],
        crate::ui::scale::CONTROL_REGULAR
    );
    assert!(!shows_text(&rt, NO_LINK), "the usual notice is drawn");
    assert!(!shows_text(&rt, "Start CortexKit"));
    assert_eq!(
        keyboard_at(&rt).as_deref(),
        Some(SET_UP_BUTTON),
        "the keyboard starts on Set up CortexKit"
    );
}

#[test]
fn a_computer_without_ck_leads_to_the_setups_download_and_starts_nothing() {
    let mut rt = with(scenes::not_installed);
    assert!(rect_of(&rt, WELCOME).is_some(), "no welcome");
    assert!(!frame_drawn(&rt), "the frame stands around the welcome");
    assert!(shows_text(&rt, rules::TITLE));
    if rules::setup_download().is_none() {
        // A system that no Alfonso Setup is made for: the page says what to
        // do instead, and offers no download.
        assert!(shows_text(&rt, rules::CANT_SET_UP) && !shows_text(&rt, rules::UPDATE_ONLY));
        assert!(rect_of(&rt, DOWNLOAD_BUTTON).is_none());
        return;
    }
    assert!(shows_text(&rt, rules::UPDATE_ONLY));
    assert!(!shows_text(&rt, rules::PLAN_FIRST) && !shows_text(&rt, rules::CANT_SET_UP));
    assert!(shows_text(&rt, alfonso_core::input::RETURN));
    assert!(rect_of(&rt, SET_UP_BUTTON).is_none());
    assert_eq!(keyboard_at(&rt).as_deref(), Some(DOWNLOAD_BUTTON));
    let button = rect_of(&rt, DOWNLOAD_BUTTON).expect("the download is offered");
    assert_eq!(button[3], crate::ui::scale::CONTROL_REGULAR);
    // A press and Return each open the page once, and no setup starts.
    rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        s.documents.outside = Some(Vec::new());
    });
    let _ = crate::gate::take_authorized();
    settle(&mut rt, 35);
    click(&mut rt, button);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(&mut rt, 3);
    let page = crate::panes::document::outside::Action::Web(rules::setup_download().unwrap());
    assert_eq!(
        rt.state.documents.outside.take().unwrap(),
        [page.clone(), page]
    );
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(rt.state.setup_run.invocation, None);
    assert!(rt.state.windows.first().dialog.is_none());
}

#[test]
fn a_running_or_offline_service_never_shows_the_welcome() {
    let usual: [fn(&mut App); 7] = [
        // Before the first try has answered, whatever the last read said.
        |s| {
            crate::module_health::scenes::connecting(s);
            *s.data.stack = crate::source::stack::Read {
                here: Here::NotSetUp,
                start: Start::None,
            };
        },
        |s| here(s, Here::Unknown),
        |s| here(s, Here::Running),
        |s| here(s, Here::NotRunning),
        scenes::starting,
        scenes::didnt_start,
        // Once CortexKit answers, a read from before means nothing.
        |s| {
            here(s, Here::NotSetUp);
            *s.data.link = Link::Connected {
                modules: 2,
                ready: 2,
            };
        },
    ];
    for (at, scene) in usual.into_iter().enumerate() {
        let rt = with(scene);
        assert!(
            rect_of(&rt, WELCOME).is_none(),
            "case {at} shows the welcome"
        );
        // Only a link brings the window's frame.
        assert_eq!(frame_drawn(&rt), at == 6, "case {at}");
        assert!(!shows_text(&rt, rules::TITLE), "case {at}");
    }
    // Their own pages stand there.
    assert!(shows_text(&with(|s| here(s, Here::Unknown)), NO_LINK));
    assert!(shows_text(
        &with(|s| here(s, Here::NotRunning)),
        "CortexKit isn’t running"
    ));
}

#[test]
fn the_frames_keys_do_nothing_on_the_welcome() {
    let mut rt = with(scenes::not_set_up);
    // The command list's shortcut opens nothing behind the welcome.
    rt.key(KeyEvent {
        key: Key::Command('k'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    settle(&mut rt, 3);
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(rect_of(&rt, WELCOME).is_some());
}

/// A live window whose first try to connect is still out, on a computer
/// whose files said `hint` at startup, drawn once: its first frame.
fn first_frame(hint: Here) -> Runtime<App> {
    window_starting(SIZE, |s| crate::module_health::scenes::hinted(s, hint))
}

/// Whether the window says it can't reach CortexKit, in any of the
/// notice's forms.
fn no_link_drawn(rt: &Runtime<App>) -> bool {
    rect_of(rt, "no-link").is_some() || shows_text(rt, CONNECTING) || shows_text(rt, NO_LINK)
}

fn fail_first_try(rt: &mut Runtime<App>) {
    rt.update(|s, _| *s.data.link = Link::Unavailable("CortexKit isn’t running.".into()));
}

fn connect(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        *s.data.link = Link::Connected {
            modules: 2,
            ready: 2,
        };
    });
    settle(rt, 4);
}

#[test]
fn a_computer_without_cortexkit_opens_on_the_welcome_from_the_first_frame() {
    for (hint, note) in [
        (Here::NotSetUp, Welcome::SetUp.note()),
        (
            Here::NotInstalled,
            rules::setup_download().map_or(rules::CANT_SET_UP, |_| rules::UPDATE_ONLY),
        ),
    ] {
        let mut rt = first_frame(hint);
        assert!(
            rect_of(&rt, WELCOME).is_some(),
            "{hint:?}: no welcome on the first frame"
        );
        assert!(!frame_drawn(&rt), "{hint:?}: the frame on the first frame");
        assert!(!no_link_drawn(&rt), "{hint:?}: the no-link notice is drawn");
        assert!(shows_text(&rt, note), "{hint:?}");
        // The first try fails: the welcome stays while `ck`'s status read
        // is out, and after it answers the same.
        fail_first_try(&mut rt);
        for frame in 0..4 {
            settle(&mut rt, 1);
            assert!(
                rect_of(&rt, WELCOME).is_some() && !no_link_drawn(&rt),
                "{hint:?}: frame {frame} after the failed try"
            );
        }
        rt.update(|s, _| crate::source::stack::status_answered(&mut s.data, hint));
        settle(&mut rt, 3);
        assert!(rect_of(&rt, WELCOME).is_some(), "{hint:?}: after the read");
        assert!(!no_link_drawn(&rt), "{hint:?}: after the read");
    }
}

#[test]
fn a_link_that_connects_shows_the_frame_whatever_the_files_said() {
    // Files that say CortexKit is set up: the page for the first try from the
    // first frame, then the usual frame once the link is up.
    let mut rt = first_frame(Here::Unknown);
    assert!(
        rect_of(&rt, WELCOME).is_none(),
        "a set-up computer welcomed"
    );
    assert!(!frame_drawn(&rt));
    assert!(shows_text(&rt, CONNECTING));
    connect(&mut rt);
    assert!(frame_drawn(&rt) && rect_of(&rt, WELCOME).is_none());
    assert!(rect_of(&rt, "no-link").is_none());

    // Files that say it isn't set up give way to a link that connects
    // anyway: a daemon found through its connection file.
    let mut rt = first_frame(Here::NotSetUp);
    assert!(rect_of(&rt, WELCOME).is_some());
    connect(&mut rt);
    assert!(
        rect_of(&rt, WELCOME).is_none(),
        "the welcome stayed over a link"
    );
    assert!(frame_drawn(&rt), "no frame once linked");
    assert!(rect_of(&rt, "no-link").is_none());
}

#[test]
fn the_status_reads_answer_replaces_the_files_hint() {
    // Files that say CortexKit is set up, with its daemon down: the usual
    // notice, as before.
    let mut rt = first_frame(Here::Unknown);
    fail_first_try(&mut rt);
    settle(&mut rt, 3);
    assert!(rect_of(&rt, WELCOME).is_none());
    assert!(shows_text(&rt, NO_LINK));

    // Files that say it isn't set up, but `ck` says it is and stopped: the
    // notice that offers to start it.
    let mut rt = first_frame(Here::NotSetUp);
    fail_first_try(&mut rt);
    settle(&mut rt, 3);
    assert!(rect_of(&rt, WELCOME).is_some());
    rt.update(|s, _| crate::source::stack::status_answered(&mut s.data, Here::NotRunning));
    settle(&mut rt, 3);
    assert!(
        rect_of(&rt, WELCOME).is_none(),
        "the hint outlived the read"
    );
    assert!(shows_text(&rt, alfonso_core::stack::NOT_RUNNING));

    // An answer that says nothing replaces the hint too.
    let mut rt = first_frame(Here::NotInstalled);
    fail_first_try(&mut rt);
    settle(&mut rt, 3);
    rt.update(|s, _| crate::source::stack::status_answered(&mut s.data, Here::Unknown));
    settle(&mut rt, 3);
    assert!(
        rect_of(&rt, WELCOME).is_none(),
        "the hint outlived the read"
    );
    assert!(shows_text(&rt, NO_LINK));
}
