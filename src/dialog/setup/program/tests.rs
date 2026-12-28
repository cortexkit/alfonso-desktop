use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use alfonso_core::gate::Gate;
use alfonso_core::panes::{setup, welcome as words};
use alfonso_core::stack::Here;
use alfonso_core::wire::Link;
use rune::{Env, Runtime, Shell};

use super::*;
use crate::dialog::setup::scenes;
use crate::instance::Run;
use crate::module_health::welcome::{SET_UP_BUTTON, WELCOME};
use crate::placement::{Save, WindowFile};
use crate::screen_tests::{click, rect_of, settle};
use crate::source::setup::Recording;
use crate::state::Options;

mod already;
mod open_app;
mod safety;

const SIZE: (f32, f32) = (1440., 900.);

/// A run of the setup program as a person starts it, except that a test
/// never starts `ck`.
fn run() -> Run {
    Run::classify(false, false, false, true, false).with_setup(true)
}

/// The regular app's folder as it would be handed to the setup program.
fn folder() -> &'static Path {
    static FOLDER: OnceLock<PathBuf> = OnceLock::new();
    FOLDER.get_or_init(|| {
        std::env::temp_dir().join(format!("alfonso-setup-program-{}", std::process::id()))
    })
}

fn state() -> App {
    App::with_windows(
        Options::default(),
        Some(folder()),
        run(),
        run().clock(true),
        WindowFile::default(),
    )
}

/// The setup program's window as it starts on a computer whose files say
/// `here`.
fn start(here: Here) -> Runtime<App> {
    let mut rt = crate::app_with_state(SIZE, (720., 480.), state)
        .headless_runtime(SIZE, Env::new(false, 1.));
    rt.update(|s, _| *s.data.stack_hint = here);
    settle(&mut rt, 3);
    rt
}

fn shows(rt: &Runtime<App>, text: &str) -> bool {
    rt.elements().iter().any(|el| {
        !el.exiting
            && el.text.as_ref().is_some_and(|words| words.contains(text))
            && el.visible[2] > 0.
            && el.visible[3] > 0.
    })
}

fn frame_drawn(rt: &Runtime<App>) -> bool {
    ["title-bar", "rail", "link"]
        .iter()
        .any(|key| rect_of(rt, key).is_some())
}

fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt, 3);
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    settle(rt, 35);
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("missing {key}"));
    click(rt, rect);
    settle(rt, 3);
}

#[test]
fn the_setup_program_shows_only_the_welcome_or_that_nothing_is_left_to_set_up() {
    let mut rt = start(Here::NotSetUp);
    assert!(rect_of(&rt, WELCOME).is_some(), "no welcome");
    assert!(shows(&rt, words::TITLE) && shows(&rt, words::PLAN_FIRST));
    assert!(!frame_drawn(&rt));

    // Whatever the window comes to hear of this computer, no page of the
    // regular app is drawn.
    let states: [fn(&mut App); 4] = [
        |s| *s.data.stack_hint = Here::Unknown,
        |s| *s.data.stack_hint = Here::NotInstalled,
        |s| *s.data.link = Link::Unavailable("CortexKit isn’t running.".into()),
        |s| {
            *s.data.link = Link::Connected {
                modules: 2,
                ready: 2,
            }
        },
    ];
    for (at, state) in states.into_iter().enumerate() {
        rt.update(|s, _| state(s));
        settle(&mut rt, 3);
        assert!(!frame_drawn(&rt), "case {at} drew the regular app's frame");
        assert!(
            rect_of(&rt, WELCOME).is_some() != rect_of(&rt, ALREADY).is_some(),
            "case {at} drew neither page, or both"
        );
    }
}

#[test]
fn a_damaged_download_says_so_and_starts_nothing() {
    let mut rt = start(Here::NotInstalled);
    assert!(shows(
        &rt,
        "This download is incomplete. Download Alfonso Setup again."
    ));
    assert!(!shows(&rt, words::CANT_SET_UP));
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    tap(&mut rt, SET_UP_BUTTON);
    press(&mut rt, Key::Enter, Mods::default());
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(rt.state.setup_run.invocation, None);
}

#[test]
fn the_regular_apps_keys_open_nothing() {
    let command = Mods {
        cmd: true,
        ..Mods::default()
    };
    for here in [Here::NotSetUp, Here::Unknown] {
        let mut rt = start(here);
        for key in ['k', 'n', 't', ',', '['] {
            press(&mut rt, Key::Command(key), command);
            assert!(rt.state.windows.first().dialog.is_none(), "{key}");
            assert_eq!(rt.state.windows.iter().count(), 1, "{key}");
        }
        assert!(!frame_drawn(&rt));
    }
    // Command-N or Ctrl+N opens no second window even where the regular app
    // offers one.
    crate::windows::let_tests_open_windows();
    let mut rt = start(Here::NotSetUp);
    press(&mut rt, Key::Command('n'), command);
    assert_eq!(rt.state.windows.iter().count(), 1);
}

#[test]
fn the_download_is_visible_from_welcome_until_the_installer_takes_over() {
    let download =
        include_str!("../../../../fixtures/first-download-v1/bootstrap-download-progress.jsonl");
    for (lines, percent) in [(2, Some(24)), (3, Some(0)), (5, Some(100)), (6, None)] {
        let mut rt = start(Here::NotSetUp);
        rt.update(|s, _| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            s.setup_recording = Some(Recording::Stream {
                stdout: download,
                lines,
                exit: None,
            });
        });
        tap(&mut rt, SET_UP_BUTTON);
        assert!(rect_of(&rt, "setup-window-body").is_some());
        let visible = rect_of(&rt, "setup-first-download").is_some();
        assert_eq!(visible, percent.is_some(), "after line {lines}");
        if let Some(percent) = percent {
            assert!(shows(&rt, &format!("Downloading CortexKit: {percent}% (")));
        }
        assert!(!shows(&rt, setup::DONE));
    }
}

#[test]
fn setup_runs_the_packed_ck_and_its_last_page_closes_the_program() {
    let mut rt = start(Here::NotSetUp);
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.setup_recording = Some(Recording::Stream {
            stdout: scenes::FULL,
            lines: scenes::FULL.lines().count(),
            exit: Some(0),
        });
    });
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(
        rt.state.setup_run.invocation.as_deref(),
        Some(
            &[
                "setup".to_owned(),
                "--stream".to_owned(),
                "--bootstrap-desktop".to_owned()
            ][..]
        )
    );
    assert!(shows(&rt, setup::DONE), "setup didn't finish");
    assert!(!frame_drawn(&rt));
    // This older stream doesn't name an installed app to open.
    assert!(shows(&rt, setup::CLOSE) && !shows(&rt, setup::CONTINUE));
    assert!(!shows(&rt, "Open Alfonso"));
    assert_eq!(rt.take_shell_request(), None);
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(rt.take_shell_request(), Some(Shell::Quit));
}

#[test]
fn the_setup_program_never_tries_to_connect() {
    let mut rt = start(Here::NotSetUp);
    // A try that finds no service answers within a few milliseconds.
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        settle(&mut rt, 1);
    }
    let live = rt.state.live.as_ref().expect("the runtime `ck` runs on");
    assert!(!live.has_consumer());
    assert_eq!(*rt.state.data.link, Link::Connecting);
    assert!(rt.state.notifications.is_none());
    assert!(rt.state.presence.is_none());
}

#[test]
fn nothing_is_written_to_the_regular_apps_folder() {
    let mut rt = start(Here::NotSetUp);
    rt.update(|s, _| {
        *s.windows.first_mut().rail_open = false;
        crate::pages::save(s);
        s.drafts.set_text("chat", "An unsent thought".into());
        s.drafts.flush_pending(false);
        s.pick_accent(alfonso_core::appearance::Accent::Blue);
        crate::windows::save(s, Save::Minute);
        s.window_place.finish_writes();
    });
    settle(&mut rt, 5);
    drop(rt);
    assert!(
        !folder().exists(),
        "the setup program made the regular app's folder"
    );
}
