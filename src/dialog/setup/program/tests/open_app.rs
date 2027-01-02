use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use alfonso_core::doctor::inputs::System;
use alfonso_core::panes::setup::open_app::{OPEN, OPENING};
use alfonso_core::setup::inputs::Ck;
use alfonso_core::setup::inputs::Entry;
use alfonso_core::setup::open_app::{NO_ANSWER, Start};

use super::*;
use crate::dialog::setup as sheet;
use crate::source::setup::{OpenRequest, Reply};

const OPEN_BUTTON: &str = "setup-open-app";
const CLOSE: &str = "setup-close";
const STATUS: &str = "setup-open-status";

fn recording(lines: usize, exit: Option<i32>) -> Recording {
    Recording::Stream {
        stdout: scenes::PLACED,
        lines,
        exit,
    }
}

fn with_stub(lines: usize, exit: Option<i32>) -> (Runtime<App>, Receiver<OpenRequest>) {
    let (send, requests) = channel();
    let mut rt = start(Here::NotSetUp);
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.setup_run.open_stub = Some(send);
        s.setup_recording = Some(recording(lines, exit));
    });
    press(&mut rt, Key::Enter, Mods::default());
    (rt, requests)
}

fn placed() -> (Runtime<App>, Receiver<OpenRequest>) {
    let (rt, requests) = with_stub(usize::MAX, Some(0));
    assert!(shows(&rt, setup::DONE));
    assert!(
        rect_of(&rt, OPEN_BUTTON).is_some(),
        "no Open Alfonso button after placement"
    );
    assert!(shows(&rt, OPEN) && shows(&rt, alfonso_core::input::RETURN) && shows(&rt, "Esc"));
    (rt, requests)
}

fn answer(request: OpenRequest, bytes: Vec<u8>, code: i32) {
    request
        .reply
        .send(Reply::Ended(bytes, Some(code)))
        .unwrap_or_else(|_| panic!("opening was cancelled"));
}

fn wait(rt: &mut Runtime<App>, message: &str, mut expected: impl FnMut(&mut Runtime<App>) -> bool) {
    let until = Instant::now() + Duration::from_secs(5);
    while !expected(rt) {
        assert!(Instant::now() < until, "{message}");
        std::thread::sleep(Duration::from_millis(5));
        settle(rt, 1);
    }
}

fn wait_for_exit(rt: &mut Runtime<App>) {
    wait(rt, "setup did not quit after opening Alfonso", |rt| {
        rt.take_shell_request() == Some(Shell::Quit)
    });
}

fn status(rt: &mut Runtime<App>, text: &str) {
    wait(rt, "the refusal never appeared on the page", |rt| {
        shows(rt, text)
    });
    let [_, y, _, h] = rect_of(rt, STATUS).expect("the refusal has its own status");
    let elements = rt.elements();
    let title = elements
        .iter()
        .find(|el| el.text.as_deref() == Some(setup::DONE))
        .unwrap();
    let next = elements
        .iter()
        .find(|el| el.text.as_deref() == Some(setup::NEXT))
        .unwrap();
    assert!(title.rect[1] + title.rect[3] <= y && y + h <= next.rect[1]);
}

#[test]
fn setup_open_app_return_opens_once_and_quits() {
    let (mut rt, requests) = placed();
    crate::gate::take_authorized();
    press(&mut rt, Key::Enter, Mods::default());
    let request = requests
        .try_recv()
        .expect("Return didn't ask ck to open Alfonso");
    assert_eq!(
        request.start,
        Start::FetchedCk(
            [
                "app",
                "open",
                "alfonso-desktop",
                "--after-setup",
                "e34eeb499ec2add1afa365ea4878532e018aab79fc4c5b238ed3998c47b82826",
                "--json",
                "--bootstrap-desktop",
            ]
            .map(String::from)
            .into()
        )
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [alfonso_core::panes::setup::open_app::operation(1, OPEN),]
    );
    assert!(shows(&rt, OPENING) && !shows(&rt, alfonso_core::input::RETURN) && shows(&rt, "Esc"));

    press(&mut rt, Key::Enter, Mods::default());
    tap(&mut rt, OPEN_BUTTON);
    assert!(matches!(requests.try_recv(), Err(TryRecvError::Empty)));
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(rt.take_shell_request(), None);

    answer(request, scenes::OPENED.to_vec(), 0);
    wait_for_exit(&mut rt);
}

#[test]
fn setup_open_app_held_return_from_the_previous_page_does_not_open() {
    let (mut rt, requests) = with_stub(3, None);
    assert!(shows(&rt, "Install CortexKit?"));
    press(&mut rt, Key::Enter, Mods::default());
    rt.update(|s, _| {
        s.setup_run
            .advance(&mut s.data, scenes::PLACED, 3, usize::MAX, Some(0))
    });
    settle(&mut rt, 3);
    assert!(shows(&rt, setup::DONE));
    rt.repeat_key(KeyEvent::from(Key::Enter));
    settle(&mut rt, 3);
    assert!(matches!(requests.try_recv(), Err(TryRecvError::Empty)));
    assert!(shows(&rt, OPEN));
    rt.key_up(KeyEvent::from(Key::Enter));
    press(&mut rt, Key::Enter, Mods::default());
    assert!(
        requests.try_recv().is_ok(),
        "a fresh Return should open Alfonso"
    );
}

#[test]
fn setup_open_app_retry_uses_the_same_command_and_close_does_not_cancel_it() {
    let (mut rt, requests) = placed();
    tap(&mut rt, OPEN_BUTTON);
    let request = requests
        .try_recv()
        .expect("click didn't ask ck to open Alfonso");
    let start = request.start.clone();
    answer(request, scenes::BUSY.to_vec(), 1);
    status(
        &mut rt,
        "CortexKit is being installed or updated right now.",
    );
    assert!(shows(&rt, setup::TRY_AGAIN) && shows(&rt, alfonso_core::input::RETURN));

    press(&mut rt, Key::Enter, Mods::default());
    let retry = requests
        .try_recv()
        .expect("Return didn't retry opening Alfonso");
    assert_eq!(retry.start, start);
    assert!(shows(&rt, OPENING));
    assert!(rect_of(&rt, STATUS).is_none());
    tap(&mut rt, CLOSE);
    assert_eq!(rt.take_shell_request(), Some(Shell::Quit));
    assert!(rt.state.windows.first().dialog.is_none());
    answer(retry, scenes::OPENED.to_vec(), 0);
}

#[test]
fn setup_open_app_escape_closes_while_opening() {
    let (mut rt, requests) = placed();
    press(&mut rt, Key::Enter, Mods::default());
    let request = requests.try_recv().unwrap();
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(rt.take_shell_request(), Some(Shell::Quit));
    answer(request, scenes::OPENED.to_vec(), 0);
}

#[test]
fn setup_open_app_refusal_the_app_doesnt_know_has_only_close() {
    let (mut rt, requests) = placed();
    tap(&mut rt, OPEN_BUTTON);
    answer(
        requests.try_recv().unwrap(),
        String::from_utf8(scenes::BUSY.to_vec())
            .unwrap()
            .replace(r#""busy""#, r#""new""#)
            .into_bytes(),
        1,
    );
    status(&mut rt, "Wait until that is done, then try again.");
    assert!(rect_of(&rt, OPEN_BUTTON).is_none());
    assert!(rect_of(&rt, CLOSE).is_some());
    assert!(!shows(&rt, setup::TRY_AGAIN));
    assert!(shows(&rt, alfonso_core::input::RETURN));
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(rt.take_shell_request(), Some(Shell::Quit));
    assert!(matches!(requests.try_recv(), Err(TryRecvError::Empty)));
}

/// Presses Open Alfonso on a finished first install and refuses it with
/// `answer`.
fn refused_with(bytes: &[u8], words: &str) -> (Runtime<App>, Receiver<OpenRequest>) {
    let (mut rt, requests) = placed();
    press(&mut rt, Key::Enter, Mods::default());
    answer(requests.try_recv().unwrap(), bytes.to_vec(), 1);
    status(&mut rt, words);
    (rt, requests)
}

/// Plays `stdout` as the next setup started in place of its process.
fn plays(rt: &mut Runtime<App>, stdout: &'static str, lines: usize, exit: Option<i32>) {
    rt.update(|s, _| {
        s.setup_recording = Some(Recording::Stream {
            stdout,
            lines,
            exit,
        });
        s.setup_run.invocation = None;
        s.setup_run.invoked = None;
    });
}

fn started(rt: &Runtime<App>) -> (Option<Ck>, Option<Vec<String>>) {
    let run = &rt.state.setup_run;
    (run.invoked, run.invocation.clone())
}

const REPAIR: [&str; 3] = ["setup", "alfonso-desktop", "--stream"];
const FIRST_INSTALL: [&str; 3] = ["setup", "--stream", "--bootstrap-desktop"];

fn with(which: Ck, args: [&str; 3]) -> (Option<Ck>, Option<Vec<String>>) {
    (Some(which), Some(args.map(String::from).to_vec()))
}

#[test]
fn set_up_again_runs_the_installed_ck_once_and_its_last_page_opens_alfonso() {
    let (mut rt, requests) = refused_with(
        scenes::FILES_DIFFER,
        "Some of Alfonso’s files aren’t the way setup installed them.",
    );
    assert!(shows(&rt, "Set up again") && !shows(&rt, "Contents/Info.plist"));
    let repair = scenes::made_up::repair();
    plays(&mut rt, repair, 3, None);
    crate::gate::take_authorized();
    tap(&mut rt, "setup-start");
    assert_eq!(started(&rt), with(Ck::Installed, REPAIR));
    assert_eq!(
        crate::gate::take_authorized(),
        [setup::operation::start(Entry::Alfonso)]
    );
    // The ordinary pages, with their plan first; the next press answers it
    // and starts nothing.
    assert!(shows(&rt, "Install CortexKit?") && shows(&rt, "1 PART"));
    plays(&mut rt, repair, usize::MAX, Some(0));
    press(&mut rt, Key::Enter, Mods::default());
    assert_eq!(started(&rt), (None, None));
    rt.update(|s, _| {
        s.setup_run
            .advance(&mut s.data, repair, 3, usize::MAX, Some(0));
    });
    settle(&mut rt, 3);
    assert!(shows(&rt, setup::DONE) && shows(&rt, OPEN));

    rt.update(|s, _| s.setup_run.plays_system = Some(System::Linux));
    press(&mut rt, Key::Enter, Mods::default());
    let request = requests.try_recv().expect("nothing opened Alfonso");
    assert_eq!(
        request.start,
        Start::InstalledCk(["app", "open", "alfonso-desktop"].map(String::from).into())
    );
    answer(request, Vec::new(), 0);
    wait_for_exit(&mut rt);
}

/// An installed `ck` that is missing, broken or too old to add Alfonso: the
/// page asks for the whole setup again, and one press starts the fetched `ck`
/// at its plan, not the same page once more.
#[test]
fn an_installed_ck_that_cant_repair_leads_to_the_fetched_ones_plan() {
    for (recording, name) in [
        (
            Recording::Stream {
                stdout: "",
                lines: 0,
                exit: Some(2),
            },
            "too old",
        ),
        (Recording::NotFound(&[]), "missing"),
        (Recording::CantStart("/nowhere/ck"), "broken"),
    ] {
        let (mut rt, _requests) = refused_with(
            scenes::DOWNLOAD_CHANGED,
            "Setup can’t check Alfonso any more, because its download is gone or was changed.",
        );
        rt.update(|s, _| s.setup_recording = Some(recording));
        press(&mut rt, Key::Enter, Mods::default());
        assert_eq!(started(&rt), with(Ck::Installed, REPAIR), "{name}");
        assert!(
            shows(
                &rt,
                "CortexKit isn’t complete on this computer. Set it up again."
            ),
            "{name}"
        );
        for word in ["`ck`", "terminal", "too old"] {
            assert!(!shows(&rt, word), "{name} says {word}");
        }

        plays(&mut rt, scenes::PLACED, 3, None);
        press(&mut rt, Key::Enter, Mods::default());
        assert_eq!(started(&rt), with(Ck::Fetched, FIRST_INSTALL), "{name}");
        assert!(shows(&rt, "Install CortexKit?"), "{name}");
        // Once: the next press is the plan's own.
        plays(&mut rt, scenes::PLACED, 3, None);
        press(&mut rt, Key::Enter, Mods::default());
        assert_eq!(started(&rt), (None, None), "{name}");
    }
}

#[test]
fn the_last_page_names_the_recovery_key_in_words_a_person_can_follow() {
    let mut rt = start(Here::NotSetUp);
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.setup_recording = Some(Recording::Stream {
            stdout: scenes::made_up::last_page(),
            lines: usize::MAX,
            exit: Some(0),
        });
    });
    press(&mut rt, Key::Enter, Mods::default());
    assert!(shows(
        &rt,
        "Recovery key · Not set up yet. In Alfonso, open Sign-ins & keys to make one, or to use \
         the one from your other computer."
    ));
    assert!(!shows(&rt, "Recovery key: not set up") && !shows(&rt, "terminal"));
    // The safety level's own note keeps its text, with its lines under it.
    assert!(shows(&rt, "Safety level: Balanced.") && shows(&rt, "before anything leaves"));
}

#[test]
fn setup_open_app_unreadable_or_oversized_output_offers_retry() {
    let mut oversized = scenes::OPENED.to_vec();
    // A readable success followed only by whitespace is still too long.
    oversized.resize(64 * 1024 + 1, b' ');
    for bytes in [b"not an answer".to_vec(), oversized] {
        let (mut rt, requests) = placed();
        press(&mut rt, Key::Enter, Mods::default());
        answer(requests.try_recv().unwrap(), bytes, 0);
        status(&mut rt, NO_ANSWER);
        assert!(shows(&rt, setup::TRY_AGAIN));
        assert_eq!(rt.take_shell_request(), None);
    }
}

#[test]
fn setup_open_app_old_answer_does_not_quit_a_new_run() {
    let (mut rt, requests) = placed();
    press(&mut rt, Key::Enter, Mods::default());
    let first = requests.try_recv().unwrap();
    rt.update(|s, _| {
        let which = s.windows.first_id();
        sheet::begin(
            s,
            which,
            Entry::RunAgain,
            Some(recording(usize::MAX, Some(0))),
        );
    });
    settle(&mut rt, 3);
    tap(&mut rt, OPEN_BUTTON);
    assert!(matches!(requests.try_recv(), Err(TryRecvError::Empty)));
    answer(first, scenes::OPENED.to_vec(), 0);
    wait(&mut rt, "the old answer was not consumed", |rt| {
        !rt.state.setup_run.open_pending()
    });
    assert!(shows(&rt, OPEN));
    assert_eq!(rt.take_shell_request(), None);
}

#[test]
fn setup_open_app_look_only_presses_start_nothing() {
    let (mut rt, requests) = placed();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, Key::Enter, Mods::default());
    tap(&mut rt, OPEN_BUTTON);
    assert!(matches!(requests.try_recv(), Err(TryRecvError::Empty)));
    assert!(!shows(&rt, OPENING));
}

#[test]
fn setup_open_app_does_not_change_the_regular_apps_last_page() {
    let mut rt = crate::screen_tests::window_of(SIZE);
    rt.update(|s, _| {
        scenes::not_set_up(s);
        let which = s.windows.first_id();
        sheet::begin(
            s,
            which,
            Entry::RunAgain,
            Some(recording(usize::MAX, Some(0))),
        );
        sheet::show_full(s, which);
    });
    settle(&mut rt, 3);
    assert!(shows(&rt, setup::DONE) && shows(&rt, setup::CONTINUE));
    assert!(!shows(&rt, OPEN) && !shows(&rt, "Esc"));
    press(&mut rt, Key::Escape, Mods::default());
    assert!(shows(&rt, setup::DONE));
    press(&mut rt, Key::Enter, Mods::default());
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(rt.take_shell_request(), None);
}
