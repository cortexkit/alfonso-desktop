//! The setup program's page on a computer that has CortexKit already.

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use alfonso_core::doctor::inputs::System;
use alfonso_core::panes::setup::open_app::{OPENING, installed_operation};
use alfonso_core::setup::inputs::{Ck, Entry};
use alfonso_core::setup::open_app::Start;

use super::*;
use crate::source::setup::enrollment::resume;
use crate::source::setup::{OpenRequest, Reply};

const RESUMED: &[u8] = include_bytes!(
    "../../../../../fixtures/login-pair-new-computer-v1/setup-closed-before-continue-then-called-again.jsonl"
);
const ADDED_STATUS: &[u8] = include_bytes!(
    "../../../../../fixtures/login-pair-new-computer-v1.1-pretag/status-before-continue.jsonl"
);

fn own_setup(s: &mut App) {
    s.set_run(Run::classify(false, false, false, false, false).with_setup(true));
}

#[test]
fn setup_resumes_without_a_code_and_only_a_press_starts_continue_or_undo() {
    use alfonso_core::add_computer::Program;

    for (control, program) in [
        ("setup-add-continue", Program::Accept),
        ("setup-add-undo", Program::Leave),
    ] {
        let (mut rt, _) = page(true, System::Linux);
        let (send, receive) = channel();
        rt.update(|s, _| {
            own_setup(s);
            s.setup_run.enrollment.resume.review_script = Some(receive);
        });
        assert!(rect_of(&rt, ALREADY).is_some());
        send.send(resume::recorded((0, ADDED_STATUS), Some((0, RESUMED))))
            .unwrap();
        wait(&mut rt, "no resumed review", |rt| {
            shows(rt, "This computer is added")
        });
        assert!(!shows(&rt, "Verify it’s you") && !shows(&rt, "Add this computer"));
        assert!(rect_of(&rt, "setup-add-code-place").is_none());
        assert!(rt.state.setup_run.enrollment.started.is_empty());
        crate::gate::take_authorized();
        tap(&mut rt, control);
        wait(&mut rt, "no action started", |rt| {
            rt.state.setup_run.enrollment.started == [program]
        });
        if program == Program::Accept {
            press(&mut rt, Key::Enter, Mods::default());
        } else {
            rt.update(|s, _| {
                let flow = &mut s
                    .data
                    .setup
                    .as_mut()
                    .unwrap()
                    .enrollment
                    .as_mut()
                    .unwrap()
                    .flow;
                flow.line(br#"{"event":"done","left":"the-account"}"#, 0);
                flow.ended(Some(0));
            });
            wait(&mut rt, "undo did not return to the installed page", |rt| {
                rect_of(rt, ALREADY).is_some()
            });
        }
        assert_eq!(rt.state.setup_run.enrollment.started, [program]);
        assert_eq!(crate::gate::take_authorized().len(), 1);
        assert!(rt.state.setup_run.invocation.is_none());
    }
}

#[test]
fn setup_keeps_the_installed_page_without_a_review_or_after_the_person_acts() {
    for reply in [
        resume::recorded((0, br#"{"signed_in":true,"account_id":"acct"}"#), None),
        resume::recorded((1, ADDED_STATUS), None),
        resume::recorded((0, ADDED_STATUS), Some((1, RESUMED))),
        resume::recorded((0, ADDED_STATUS), Some((0, br#"{"event":"confirm"}"#))),
    ] {
        let (mut rt, _) = page(true, System::Linux);
        let (send, receive) = channel();
        rt.update(|s, _| {
            own_setup(s);
            s.setup_run.enrollment.resume.review_script = Some(receive);
        });
        send.send(reply).unwrap();
        settle(&mut rt, 3);
        assert!(rect_of(&rt, ALREADY).is_some() && rt.state.data.setup.is_none());
    }

    let (mut rt, requests) = page(true, System::Linux);
    let (send, receive) = channel();
    rt.update(|s, _| {
        own_setup(s);
        s.setup_run.enrollment.resume.review_script = Some(receive);
    });
    settle(&mut rt, 3);
    press(&mut rt, Key::Enter, Mods::default());
    let request = requests.try_recv().expect("Open Alfonso was not sent");
    assert!(
        send.send(resume::recorded((0, ADDED_STATUS), Some((0, RESUMED))))
            .is_err()
    );
    settle(&mut rt, 3);
    assert!(rect_of(&rt, ALREADY).is_some() && rt.state.data.setup.is_none());
    drop(request);
}

#[test]
fn earlier_work_restart_offers_try_now_without_accepting_again() {
    use alfonso_core::add_computer::Program;

    const ACCEPTED: &[u8] = br#"{"event":"resumed"}
{"event":"added","account":"acct","by":"Phone","accepted":true,"works_with":[]}
{"event":"done","account":"acct","by":"Phone","accepted":true,"works_with":[{"name":"Studio","connected":true},{"name":"Field laptop","connected":false}]}"#;
    for leave in [false, true] {
        let (mut rt, _) = page(true, System::Linux);
        let (send, receive) = channel();
        rt.update(|s, _| {
            own_setup(s);
            s.setup_run.enrollment.resume.review_script = Some(receive);
        });
        crate::gate::take_authorized();
        send.send(resume::recorded((0, ADDED_STATUS), Some((0, ACCEPTED))))
            .unwrap();
        wait(&mut rt, "no accepted addition", |rt| {
            shows(
                rt,
                "It connects with your other computers by itself, as soon as it can.",
            )
        });
        assert!(shows(&rt, "Studio") && shows(&rt, "Field laptop"));
        assert!(shows(&rt, "connects by itself when it’s on again"));
        assert!(rect_of(&rt, "setup-add-continue").is_none());
        assert!(rect_of(&rt, "setup-add-undo").is_none());
        assert!(rt.state.setup_run.enrollment.started.is_empty());
        assert!(crate::gate::take_authorized().is_empty());
        if leave {
            press(&mut rt, Key::Escape, Mods::default());
            wait(
                &mut rt,
                "Close did not return to the installed page",
                |rt| rect_of(rt, ALREADY).is_some(),
            );
            assert!(rt.state.setup_run.enrollment.started.is_empty());
            assert!(crate::gate::take_authorized().is_empty());
        } else {
            assert!(shows(&rt, "Try now"));
            press(&mut rt, Key::Enter, Mods::default());
            wait(&mut rt, "Try now did not start join", |rt| {
                rt.state.setup_run.enrollment.started == [Program::Join]
            });
            assert_eq!(crate::gate::take_authorized().len(), 1);
        }
    }
}

#[test]
fn closing_earlier_work_after_a_resumed_continue_does_not_offer_it_again() {
    use alfonso_core::add_computer::Program;

    let (mut rt, _) = page(true, System::Linux);
    let (send, receive) = channel();
    rt.update(|s, _| {
        own_setup(s);
        s.setup_run.enrollment.resume.review_script = Some(receive);
    });
    send.send(resume::recorded((0, ADDED_STATUS), Some((0, RESUMED))))
        .unwrap();
    wait(&mut rt, "no resumed review", |rt| {
        shows(rt, "This computer is added")
    });
    crate::gate::take_authorized();
    tap(&mut rt, "setup-add-continue");
    wait(&mut rt, "Continue did not start", |rt| {
        rt.state.setup_run.enrollment.started == [Program::Accept]
    });
    assert_eq!(crate::gate::take_authorized().len(), 1);
    rt.update(|s, _| {
        let session = s.data.setup.as_mut().unwrap().enrollment.as_mut().unwrap();
        assert!(session.flow.line(br#"{"event":"accepted","asks":true}"#, 0));
        session
            .flow
            .line(br#"{"event":"confirm","for":"earlier_work"}"#, 0);
    });
    wait(&mut rt, "no earlier-work question", |rt| {
        rt.elements().iter().any(|e| {
            !e.exiting
                && e.key.as_deref() == Some("setup-add-status")
                && e.text
                    .as_deref()
                    .is_some_and(|text| text.contains("This computer was in another account."))
        })
    });
    press(&mut rt, Key::Escape, Mods::default());
    wait(
        &mut rt,
        "closing did not return to the installed page",
        |rt| rect_of(rt, ALREADY).is_some(),
    );
    assert_eq!(rt.state.setup_run.enrollment.closed, 1);
    assert!(rect_of(&rt, "setup-add-continue").is_none());
    assert_eq!(rt.state.setup_run.enrollment.started, [Program::Accept]);
    assert!(crate::gate::take_authorized().is_empty());

    let (mut restarted, _) = page(true, System::Linux);
    let (send, receive) = channel();
    restarted.update(|s, _| {
        own_setup(s);
        s.setup_run.enrollment.resume.review_script = Some(receive);
    });
    // This status has no unused addition or unfinished connection to reopen.
    send.send(resume::recorded(
        (0, br#"{"signed_in":true,"account_id":"acct"}"#),
        None,
    ))
    .unwrap();
    settle(&mut restarted, 3);
    assert!(rect_of(&restarted, ALREADY).is_some());
    assert!(rect_of(&restarted, "setup-add-continue").is_none());
    assert!(restarted.state.setup_run.enrollment.started.is_empty());
}

#[test]
fn closing_the_resumed_setup_review_keeps_open_alfonso_available() {
    let (mut rt, requests) = page(true, System::Linux);
    let (send, receive) = channel();
    rt.update(|s, _| {
        own_setup(s);
        s.setup_run.enrollment.resume.review_script = Some(receive);
    });
    send.send(resume::recorded((0, ADDED_STATUS), Some((0, RESUMED))))
        .unwrap();
    wait(&mut rt, "no resumed review", |rt| {
        shows(rt, "This computer is added")
    });
    press(&mut rt, Key::Escape, Mods::default());
    wait(&mut rt, "no installed page", |rt| {
        rect_of(rt, ALREADY).is_some()
    });
    assert!(rt.state.setup_run.enrollment.started.is_empty());
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(requests.try_recv().unwrap().start, installed_ck());
}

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
                assert_eq!(path, "/Applications/Alfonso.app")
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
            "Alfonso didn’t open. Try again, or open it from the Start menu.",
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
                "CortexKit isn’t complete on this computer. Set it up again.",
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
    assert_eq!(rt.state.setup_run.invoked, Some(Ck::Fetched));
    assert_eq!(
        rt.state.setup_run.invocation.as_deref(),
        Some(&["setup", "--stream", "--bootstrap-desktop"].map(String::from)[..])
    );
    assert!(shows(&rt, "Install CortexKit?"));
}

#[test]
fn alfonso_is_installed_by_the_installed_ck_where_it_is_missing() {
    let (mut rt, requests) = page(false, System::Linux);
    assert!(shows(&rt, "Alfonso isn’t on this computer yet."));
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
