//! The setup program's page on a computer that has CortexKit already.

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use alfonso_core::doctor::inputs::System;
use alfonso_core::panes::setup::open_app::{OPENING, installed_operation};
use alfonso_core::setup::inputs::{Ck, Entry};
use alfonso_core::setup::open_app::Start;

use super::*;
use crate::source::setup::{OpenRequest, Reply};

/// The page with Alfonso installed or not, on `system`, and what its presses
/// start.
fn page(app_installed: bool, system: System) -> (Runtime<App>, Receiver<OpenRequest>) {
    let (send, requests) = channel();
    let mut rt = start(Here::Unknown);
    rt.update(|s, _| {
        *s.data.app_installed = app_installed;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.setup_run.open_stub = Some(send);
        s.setup_run.plays_system = Some(system);
    });
    settle(&mut rt, 3);
    assert!(rect_of(&rt, ALREADY).is_some() && shows(&rt, "CortexKit is installed"));
    assert!(!shows(&rt, setup::DONE));
    (rt, requests)
}

fn wait(rt: &mut Runtime<App>, message: &str, mut expected: impl FnMut(&mut Runtime<App>) -> bool) {
    let until = Instant::now() + Duration::from_secs(5);
    while !expected(rt) {
        assert!(Instant::now() < until, "{message}");
        std::thread::sleep(Duration::from_millis(5));
        settle(rt, 1);
    }
}

fn answer(request: OpenRequest, reply: Reply) {
    request
        .reply
        .send(reply)
        .unwrap_or_else(|_| panic!("opening was cancelled"));
}

fn quits(rt: &mut Runtime<App>) -> bool {
    rt.take_shell_request() == Some(Shell::Quit)
}

fn installed_ck() -> Start {
    Start::InstalledCk(["app", "open", "alfonso-desktop"].map(String::from).into())
}

#[test]
fn a_second_launch_never_claims_every_step_was_completed() {
    let (mut rt, requests) = page(true, System::Linux);
    rt.update(|s, _| *s.data.unfinished = scenes::left_undone());
    settle(&mut rt, 3);
    assert!(shows(&rt, "Settings → Setup"));
    assert!(!shows(&rt, "nothing more to set up"));
    assert!(rect_of(&rt, MAIN_BUTTON).is_some());
    assert_eq!(rt.state.setup_run.invocation, None);
    assert!(requests.try_recv().is_err());
    if let Some(path) = std::env::var_os("ALFONSO_SETUP_RETURN_PICTURE") {
        let mut renderer = crate::screen_tests::gpu::Pictures::sized(1440, 900);
        renderer.capture(&mut rt);
        rune::render::write_png(
            std::path::Path::new(&path),
            1440,
            900,
            &renderer.capture(&mut rt),
        )
        .unwrap();
    }
}

#[test]
fn an_installed_alfonso_opens_once_the_way_each_system_does_and_the_program_ends() {
    for system in [System::MacOs, System::Windows, System::Linux] {
        let (mut rt, requests) = page(true, system);
        assert!(shows(&rt, "open Alfonso and go to Settings → Setup."));
        assert!(!shows(&rt, "nothing more to set up"));
        assert!(!shows(&rt, "terminal") && !shows(&rt, "Install Alfonso"));
        crate::gate::take_authorized();
        press(&mut rt, Key::Enter, Mods::default());
        let request = requests.try_recv().expect("Return opened nothing");
        match (system, &request.start) {
            (System::MacOs, Start::Bundle(path)) => {
                assert!(path.ends_with("/Applications/Alfonso.app"), "{path}")
            }
            (System::Windows | System::Linux, start) => assert_eq!(*start, installed_ck()),
            (_, start) => panic!("macOS started {start:?}"),
        }
        assert_eq!(
            crate::gate::take_authorized(),
            [installed_operation("Open Alfonso")]
        );
        assert!(
            shows(&rt, OPENING) && shows(&rt, "Esc") && !shows(&rt, alfonso_core::input::RETURN)
        );
        // A second press while it opens starts nothing and ends nothing.
        press(&mut rt, Key::Enter, Mods::default());
        tap(&mut rt, MAIN_BUTTON);
        assert!(requests.try_recv().is_err());
        assert_eq!(rt.take_shell_request(), None);
        answer(request, Reply::Ended(Vec::new(), Some(0)));
        wait(&mut rt, "the program stayed after opening Alfonso", quits);
    }
}

#[test]
fn an_alfonso_that_didnt_open_says_where_it_is_and_opens_on_the_next_press() {
    let (mut rt, requests) = page(true, System::Windows);
    tap(&mut rt, MAIN_BUTTON);
    let request = requests.try_recv().expect("the click opened nothing");
    answer(request, Reply::Ended(Vec::new(), Some(1)));
    wait(&mut rt, "the page never said Alfonso didn't open", |rt| {
        shows(
            rt,
            "Alfonso didn't open. Try again, or open it from the Start menu.",
        )
    });
    assert!(shows(&rt, "open Alfonso and go to Settings → Setup."));
    assert!(shows(&rt, setup::TRY_AGAIN) && shows(&rt, alfonso_core::input::RETURN));
    assert_eq!(rt.take_shell_request(), None);
    press(&mut rt, Key::Enter, Mods::default());
    let again = requests.try_recv().expect("Try again opened nothing");
    assert_eq!(again.start, installed_ck());
    answer(again, Reply::Ended(Vec::new(), Some(0)));
    wait(&mut rt, "the program stayed after opening Alfonso", quits);
}

#[test]
fn a_computer_without_its_ck_is_offered_the_whole_setup() {
    let (mut rt, requests) = page(true, System::Linux);
    press(&mut rt, Key::Enter, Mods::default());
    answer(requests.try_recv().unwrap(), Reply::NoCk);
    wait(
        &mut rt,
        "the page never said CortexKit isn't complete",
        |rt| {
            shows(
                rt,
                "CortexKit isn't complete on this computer. Set it up again.",
            )
        },
    );
    assert!(!shows(&rt, setup::DONE), "it still calls CortexKit set up");
    assert!(!shows(&rt, "CortexKit is installed"));
    rt.update(|s, _| {
        s.setup_recording = Some(Recording::Stream {
            stdout: scenes::PLACED,
            lines: 3,
            exit: None,
        });
    });
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(rt.state.setup_run.invoked, Some(Ck::Packed));
    assert_eq!(
        rt.state.setup_run.invocation.as_deref(),
        Some(&["setup", "--stream", "--bootstrap-desktop"].map(String::from)[..])
    );
    assert!(shows(&rt, "Install CortexKit?"));
}

#[test]
fn alfonso_is_installed_by_the_installed_ck_where_it_is_missing() {
    let (mut rt, requests) = page(false, System::Linux);
    assert!(shows(&rt, "Alfonso isn't on this computer yet."));
    assert!(!shows(&rt, "terminal") && !shows(&rt, "ck setup"));
    rt.update(|s, _| {
        s.setup_recording = Some(Recording::Stream {
            stdout: scenes::made_up::repair(),
            lines: 3,
            exit: None,
        });
    });
    crate::gate::take_authorized();
    tap(&mut rt, MAIN_BUTTON);
    assert_eq!(rt.state.setup_run.invoked, Some(Ck::Installed));
    assert_eq!(
        rt.state.setup_run.invocation.as_deref(),
        Some(&["setup", "alfonso-desktop", "--stream"].map(String::from)[..])
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [setup::operation::start(Entry::Alfonso)]
    );
    assert!(shows(&rt, "Install CortexKit?") && !frame_drawn(&rt));
    assert!(requests.try_recv().is_err());
}

#[test]
fn close_and_escape_end_the_program_also_while_alfonso_opens() {
    for app_installed in [true, false] {
        let (mut rt, _requests) = page(app_installed, System::Linux);
        assert_eq!(rt.take_shell_request(), None);
        tap(&mut rt, CLOSE_BUTTON);
        assert!(quits(&mut rt));
        press(&mut rt, Key::Escape, Mods::default());
        assert!(quits(&mut rt));
    }
    let (mut rt, requests) = page(true, System::Linux);
    press(&mut rt, Key::Enter, Mods::default());
    let _request = requests.try_recv().unwrap();
    press(&mut rt, Key::Escape, Mods::default());
    assert!(quits(&mut rt));
}

#[test]
fn a_window_that_only_looks_opens_and_installs_nothing() {
    for app_installed in [true, false] {
        let (mut rt, requests) = page(app_installed, System::Linux);
        rt.update(|s, _| s.windows.first_mut().gate.look_only());
        press(&mut rt, Key::Enter, Mods::default());
        tap(&mut rt, MAIN_BUTTON);
        assert!(requests.try_recv().is_err());
        assert_eq!(rt.state.setup_run.invoked, None);
        assert!(rt.state.windows.first().dialog.is_none());
    }
}
