//! When the Computer permissions page reads, what an answer does to it, the
//! press on one permission, and who may open the watch, with every call kept
//! instead of sent.

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::computer_permissions::{Feature, State};
use rune::Runtime;

use super::*;
use crate::panes::settings::computer_permissions::scenes;
use crate::permission_card::take_opened;
use crate::screen_tests::{settle, window_of};
#[cfg(unix)]
use crate::state::FIRST;

mod request;

/// A window on a Mac with a connection whose calls are kept.
pub(crate) fn window(size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    on_mac(&mut rt);
    rt
}

pub(crate) fn on_mac(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        *s.data.link = Link::Connected {
            modules: 5,
            ready: 5,
        };
        s.data.permission_setup.macos = (27, 0);
        let reads = &mut s.data.permission_setup_reads;
        reads.test_macos = Some(true);
        reads.calls = Some(Vec::new());
        reads.test_epoch = Some(1);
        *s.windows.first_mut().window_active = true;
    });
    settle(rt, 2);
    // The existing navigation and guide tests use the old module's behavior.
    rt.update(|s, _| s.data.permission_setup.presses.may_request = false);
    take_opened();
}

/// What was asked since the last call.
pub(crate) fn calls(rt: &mut Runtime<App>) -> Vec<Call> {
    std::mem::take(
        rt.state
            .data
            .permission_setup_reads
            .calls
            .as_mut()
            .expect("the calls are kept"),
    )
}

/// The one call made since the last look, by its number.
pub(crate) fn only(rt: &mut Runtime<App>) -> (Call, u64) {
    let calls = calls(rt);
    let [call] = calls.as_slice() else {
        panic!("one call, not {calls:?}");
    };
    let serial = match call {
        Call::List(serial)
        | Call::Check(serial)
        | Call::Resolve(serial, _)
        | Call::Request(serial, _)
        | Call::Followup(serial, _)
        | Call::Reveal(serial, _)
        | Call::Watch(serial) => *serial,
    };
    (call.clone(), serial)
}

pub(crate) fn answer(rt: &mut Runtime<App>, answer: Answer) {
    rt.update(|s, _| s.data.permission_setup_answered(answer));
    settle(rt, 3);
}

pub(crate) fn go_to(rt: &mut Runtime<App>, page: Page) {
    rt.update(|s, tx| crate::panes::settings::open(s, page, tx));
    settle(rt, 3);
}

/// Opens the page and answers its check with the usual sample, where two of
/// Computer Use's permissions are off.
pub(crate) fn on_page(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.data.permission_setup.hold(Ok(listed()), 27));
    go_to(rt, Page::ComputerPermissions);
    let (call, serial) = only(rt);
    assert_eq!(call, Call::Check(serial));
    answer(rt, Answer::Read(serial, Ok(checked())));
}

pub(crate) fn checked() -> Reading {
    scenes::reading(&scenes::usual("denied"))
}

#[test]
fn input_monitoring_is_not_a_step_until_it_is_explicitly_denied() {
    let mut rt = window((1400., 1000.));
    on_page(&mut rt);
    rt.update(|s, _| s.data.permission_setup.macos = (27, 3));
    let old = pressed_row(&rt, Feature::ComputerUse, 2);
    for (name, sample, third) in [
        (
            "first",
            include_str!(
                "../../../fixtures/permission-status-v1/desktop-computer-use-nothing-yet-response.json"
            ),
            false,
        ),
        (
            "denied",
            include_str!(
                "../../../fixtures/permission-status-v1/desktop-input-monitoring-off-response.json"
            ),
            true,
        ),
        (
            "restart",
            include_str!(
                "../../../fixtures/permission-status-v1/desktop-input-monitoring-off-response.json"
            ),
            true,
        ),
    ] {
        let data: serde_json::Value = serde_json::from_str(sample).unwrap();
        let mut rows = scenes::usual("unknown");
        for (row, answer) in rows
            .iter_mut()
            .zip(data["result"]["rows"].as_array().unwrap())
        {
            assert_eq!(row.1, answer["permission"].as_str().unwrap());
            row.3 = Some(answer.clone());
        }
        if name == "restart" {
            // A new process can already use the grant, while the running one
            // still cannot. Do not send the person to the Settings list twice.
            rows[2].3 = Some(serde_json::json!({"state":"granted", "relaunch_required":true}));
        }
        rt.update(check_again);
        let (_, serial) = only(&mut rt);
        answer(&mut rt, Answer::Read(serial, Ok(scenes::reading(&rows))));
        let shows = |word| {
            rt.elements()
                .iter()
                .any(|e| !e.exiting && e.text.as_deref() == Some(word))
        };
        assert!(shows("System & App Protection Override"));
        assert!(shows("Screen & System Audio Recording"));
        assert_eq!(shows("Input Monitoring"), third);
        if name == "restart" {
            assert!(shows("Allowed after a restart"));
            assert!(!shows("Turn on\u{2026}"));
        }
        rt.update(|s, tx| press(s, old.clone(), To::Settings, tx));
        if name == "denied" {
            assert!(matches!(only(&mut rt).0, Call::Resolve(..)));
        } else {
            assert!(
                calls(&mut rt).is_empty(),
                "the button from the old check is gone"
            );
        }
    }
}

pub(crate) fn listed() -> Reading {
    checked().without_states()
}

fn held(rt: &Runtime<App>) -> &Held {
    Shown::peek(&rt.state.data.permission_setup)
}

/// The state of `feature`'s `at`th permission, as the page has it.
fn state(rt: &Runtime<App>, feature: Feature, at: usize) -> State {
    let rows = held(rt).rows().unwrap().unwrap();
    let row = rows.iter().find(|row| row.feature == feature).unwrap();
    row.lines[at].state
}

/// The row a press on `feature`'s `at`th permission acts on.
fn pressed_row(rt: &Runtime<App>, feature: Feature, at: usize) -> VerifiedRow {
    let rows = held(rt).rows().unwrap().unwrap();
    let row = rows.iter().find(|row| row.feature == feature).unwrap();
    row.lines[at].press.clone().expect("a way on")
}

fn active(rt: &mut Runtime<App>, active: bool) {
    rt.update(move |s, _| *s.windows.first_mut().window_active = active);
    settle(rt, 2);
}

pub(crate) fn back_from_settings(rt: &mut Runtime<App>) {
    active(rt, false);
    active(rt, true);
}

pub(crate) fn next_retry(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.data.permission_setup_reads.retry.0.all_at_once());
    settle(rt, 2);
}

/// A real file, as Subconscious's answer names it.
#[cfg(unix)]
pub(crate) fn file(name: &str) -> (PathBuf, VerifiedFile) {
    use std::os::unix::fs::MetadataExt;
    use subc_client_rs::{
        PermissionSetupFileIdentity, PermissionSetupInstallId, PermissionSetupProgram,
        PermissionSetupResolveReply,
    };
    let dir = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("alfonso-permission-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("ck-cerebellum");
    std::fs::write(&path, "program").unwrap();
    let found = std::fs::symlink_metadata(&path).unwrap();
    let reply = PermissionSetupResolveReply::new(
        PermissionSetupInstallId::new("ck-cerebellum").unwrap(),
        PermissionSetupProgram::Cerebellum,
        path.clone(),
        "a".repeat(64),
        PermissionSetupFileIdentity {
            device: found.dev(),
            inode: found.ino(),
            mtime_sec: found.mtime(),
            mtime_nsec: found.mtime_nsec() as u32,
            ctime_sec: found.ctime(),
            ctime_nsec: found.ctime_nsec() as u32,
        },
    )
    .unwrap();
    (path, VerifiedFile::of(&reply))
}

/// Subconscious tells the program that somebody sees its hint as long as a
/// watch is open. Only the person's own window makes that true, so a run
/// that a script drives, that draws pictures, that shows the sample or that
/// is the review copy opens none, while it may still read.
#[test]
fn a_run_that_only_looks_opens_no_watch() {
    let ordinary = Run::classify(false, false, false, false, false);
    for (run, watches) in [
        (ordinary, true),
        (Run::classify(false, true, false, false, false), false),
        (Run::classify(false, false, true, false, false), false),
        (Run::classify(false, false, false, false, true), false),
        (Run::classify(true, false, false, false, false), false),
        (ordinary.with_pictures(true), false),
    ] {
        let mut rt = window((1280., 800.));
        assert!(calls(&mut rt).is_empty(), "a test's own run opens none");
        rt.update(move |s, _| s.set_run(run));
        settle(&mut rt, 3);
        let expected = if watches {
            vec![Call::Watch(1)]
        } else {
            vec![]
        };
        assert_eq!(calls(&mut rt), expected, "{run:?}");
        go_to(&mut rt, Page::Appearance);
        assert!(matches!(only(&mut rt).0, Call::Check(_)), "{run:?} reads");
    }
}

/// The watch belongs to one connection. The requests it told of go with it,
/// and the next connection gets a watch of its own.
#[test]
fn a_lost_connection_takes_the_hint_and_the_watch_with_it() {
    let mut rt = window((1280., 800.));
    let ordinary = Run::classify(false, false, false, false, false);
    rt.update(move |s, _| s.set_run(ordinary));
    settle(&mut rt, 2);
    assert_eq!(calls(&mut rt), [Call::Watch(1)]);
    rt.update(|s, _| {
        let open = scenes::requests(&[("r1", "computer-use", &["accessibility"])]);
        s.data.permission_setup.hints.take(Some(&open));
    });
    settle(&mut rt, 2);
    let (call, _) = only(&mut rt);
    assert!(
        matches!(call, Call::List(_)),
        "a hint needs its page listed: {call:?}"
    );
    rt.update(|s, _| s.data.permission_setup_reads.test_epoch = None);
    settle(&mut rt, 2);
    assert!(held(&rt).hints.shown().is_empty());
    assert!(!held(&rt).hints.known(), "lost, not empty");
    assert!(calls(&mut rt).is_empty(), "nothing is asked without a link");
    rt.update(|s, _| s.data.permission_setup_reads.test_epoch = Some(2));
    settle(&mut rt, 2);
    assert_eq!(calls(&mut rt), [Call::Watch(2)]);
}

/// A check that nobody pressed for only reads. Whatever it finds, no file is
/// asked for on a press's behalf, none is shown, and no card opens beside
/// System Settings.
#[test]
fn a_check_without_a_press_opens_and_hands_over_nothing() {
    let mut rt = window((1280., 800.));
    on_page(&mut rt);
    assert_eq!(calls(&mut rt), [], "after the first check");
    rt.update(check_again);
    settle(&mut rt, 3);
    let (call, serial) = only(&mut rt);
    assert_eq!(call, Call::Check(serial));
    answer(&mut rt, Answer::Read(serial, Ok(checked())));
    assert_eq!(calls(&mut rt), [], "after the next one");
    assert!(take_opened().is_empty());
}

/// Only macOS keeps these permissions: on any other system the app asks
/// nothing, whatever the person opens, and lists no page.
#[test]
fn another_system_is_never_asked() {
    assert_eq!(Reads::default().on_macos(), cfg!(target_os = "macos"));
    let mut rt = window((1280., 800.));
    let ordinary = Run::classify(false, false, false, false, false);
    rt.update(move |s, _| {
        s.set_run(ordinary);
        s.data.permission_setup_reads.test_macos = Some(false);
    });
    go_to(&mut rt, Page::Appearance);
    go_to(&mut rt, Page::ComputerPermissions);
    active(&mut rt, false);
    active(&mut rt, true);
    assert!(calls(&mut rt).is_empty());
    assert!(held(&rt).found.is_none());
}

/// The page reads when a window comes to it, when the person comes back to
/// that window, and on Check again, and at no other time.
#[test]
fn the_page_reads_only_when_the_person_comes_to_it_or_asks() {
    let mut rt = window((1280., 800.));
    settle(&mut rt, 20);
    assert!(calls(&mut rt).is_empty(), "nothing before Settings is open");
    // Settings in sight: the page is read before the person gets there.
    go_to(&mut rt, Page::Appearance);
    let (call, serial) = only(&mut rt);
    assert_eq!(call, Call::Check(serial));
    answer(&mut rt, Answer::Read(serial, Ok(checked())));
    assert!(held(&rt).listed() && held(&rt).was_checked());
    active(&mut rt, false);
    active(&mut rt, true);
    assert!(calls(&mut rt).is_empty(), "it isn't read again for that");

    go_to(&mut rt, Page::ComputerPermissions);
    let (call, serial) = only(&mut rt);
    assert_eq!(call, Call::Check(serial));
    assert!(held(&rt).checking);
    assert_eq!(state(&rt, Feature::ComputerUse, 0), State::Allowed);
    answer(&mut rt, Answer::Read(serial, Ok(checked())));
    assert!(!held(&rt).checking);
    assert_eq!(state(&rt, Feature::ComputerUse, 0), State::Allowed);
    settle(&mut rt, 60);
    assert!(calls(&mut rt).is_empty(), "never by itself");

    // Back from System Settings: a new check, and the last states stay
    // while it runs.
    active(&mut rt, false);
    assert!(calls(&mut rt).is_empty());
    active(&mut rt, true);
    let (call, first) = only(&mut rt);
    assert_eq!(call, Call::Check(first));
    assert_eq!(state(&rt, Feature::ComputerUse, 1), State::Off);
    // The person left and came back before it answered: what it asked may
    // be older than what they did meanwhile, so one more follows it.
    active(&mut rt, false);
    active(&mut rt, true);
    assert!(calls(&mut rt).is_empty(), "one at a time");
    answer(&mut rt, Answer::Read(first, Ok(checked())));
    let (call, second) = only(&mut rt);
    assert_eq!(call, Call::Check(second));
    assert!(held(&rt).checking);
    let allowed = scenes::reading(&scenes::usual("granted"));
    answer(&mut rt, Answer::Read(second, Ok(allowed)));
    assert_eq!(state(&rt, Feature::ComputerUse, 1), State::Allowed);

    rt.update(check_again);
    settle(&mut rt, 2);
    let (call, _) = only(&mut rt);
    assert!(matches!(call, Call::Check(_)));
    rt.update(check_again);
    settle(&mut rt, 2);
    assert!(calls(&mut rt).is_empty(), "busy until it answers");
}

/// While CortexKit starts again, nothing is listed. A page that is open then
/// checks again by itself, and stops once there is something to show.
#[test]
fn a_page_with_nothing_to_list_checks_again_by_itself() {
    let mut rt = window((1280., 800.));
    on_page(&mut rt);
    back_from_settings(&mut rt);
    for found in [Gone::Empty, Gone::Unreadable] {
        let (call, serial) = only(&mut rt);
        assert_eq!(call, Call::Check(serial));
        answer(&mut rt, Answer::Read(serial, Err(found)));
        settle(&mut rt, 20);
        assert!(calls(&mut rt).is_empty(), "not before the pause is over");
        assert_eq!(held(&rt).rows(), Some(Err(found)));
        next_retry(&mut rt);
        assert!(!held(&rt).checking, "nobody pressed Check again");
    }
    let (_, serial) = only(&mut rt);
    answer(&mut rt, Answer::Read(serial, Ok(checked())));
    rt.update(|s, _| s.data.permission_setup_reads.retry.0.all_at_once());
    settle(&mut rt, 20);
    assert!(calls(&mut rt).is_empty(), "it has its rows");
}

/// An empty list is a restart at first. One that stays empty won't fill by
/// waiting, so the page offers the doctor, until there is something to show.
#[test]
fn a_list_that_stays_empty_offers_the_doctor() {
    let mut rt = window((1280., 800.));
    on_page(&mut rt);
    back_from_settings(&mut rt);
    let empty = |rt: &mut Runtime<App>| {
        let (_, serial) = only(rt);
        answer(rt, Answer::Read(serial, Err(Gone::Empty)));
        settle(rt, 20);
    };
    empty(&mut rt);
    next_retry(&mut rt);
    empty(&mut rt);
    assert!(!held(&rt).still_empty(), "it can still be a restart");

    rt.update(|s, _| {
        let since = &mut s.data.permission_setup_reads.empty_since;
        *since = since.and_then(|at| at.checked_sub(rules::EMPTY_FOR_LONG));
        assert!(since.is_some());
    });
    next_retry(&mut rt);
    empty(&mut rt);
    assert!(held(&rt).still_empty());

    // It goes on asking, and the first rows take the offer away.
    next_retry(&mut rt);
    let (_, serial) = only(&mut rt);
    answer(&mut rt, Answer::Read(serial, Ok(checked())));
    assert!(!held(&rt).still_empty());
}

/// A page nobody looks at any more asks nothing.
#[test]
fn an_empty_page_that_was_left_does_not_check_again() {
    let mut rt = window((1280., 800.));
    on_page(&mut rt);
    active(&mut rt, false);
    active(&mut rt, true);
    let (_, serial) = only(&mut rt);
    answer(&mut rt, Answer::Read(serial, Err(Gone::Empty)));
    go_to(&mut rt, Page::Appearance);
    calls(&mut rt);
    rt.update(|s, _| s.data.permission_setup_reads.retry.0.all_at_once());
    settle(&mut rt, 20);
    let again = calls(&mut rt);
    assert!(
        !again.iter().any(|call| matches!(call, Call::Check(_))),
        "{again:?}"
    );
}

/// A person who never opened Settings finds its pages by typing their names:
/// the command list asks what they are, and for nothing more.
#[test]
fn the_command_list_finds_the_page_before_settings_was_ever_open() {
    use rune::{Key, KeyEvent};
    let mut rt = window((1280., 800.));
    let demand = |rt: &Runtime<App>| crate::panes::settings::demand(&rt.state).watches_alone();
    assert!(!demand(&rt));
    rt.key(KeyEvent::from(Key::Command('k')));
    settle(&mut rt, 3);
    assert!(demand(&rt), "the list of modules is followed");
    let (call, serial) = only(&mut rt);
    assert_eq!(call, Call::List(serial));
    answer(&mut rt, Answer::Read(serial, Ok(listed())));
    rt.key(KeyEvent::from(Key::Text("computer permissions".into())));
    settle(&mut rt, 3);
    rt.key(KeyEvent::from(Key::Enter));
    settle(&mut rt, 3);
    assert!(page::in_sight(&rt.state, rt.state.windows.first_id()));
    let (call, serial) = only(&mut rt);
    assert_eq!(call, Call::Check(serial));
    assert!(!demand(&rt));
}

/// The last states wait for the next visit, which reads them afresh. An
/// answer that comes after the page was closed counts, too, and the list of
/// the same programs takes no state away.
#[test]
fn a_page_that_was_left_keeps_its_states_for_the_next_visit() {
    let mut rt = window((1280., 800.));
    on_page(&mut rt);
    back_from_settings(&mut rt);
    let (_, late) = only(&mut rt);
    go_to(&mut rt, Page::Appearance);
    assert!(held(&rt).listed(), "the page stays listed");
    assert_eq!(state(&rt, Feature::ComputerUse, 1), State::Off);
    assert!(!held(&rt).checking);
    let granted = scenes::reading(&scenes::usual("granted"));
    answer(&mut rt, Answer::Read(late, Ok(granted)));
    assert_eq!(state(&rt, Feature::ComputerUse, 1), State::Allowed);

    rt.key(rune::KeyEvent::from(rune::Key::Command('k')));
    settle(&mut rt, 3);
    let (call, serial) = only(&mut rt);
    assert_eq!(call, Call::List(serial));
    answer(&mut rt, Answer::Read(serial, Ok(listed())));
    assert_eq!(state(&rt, Feature::ComputerUse, 1), State::Allowed);
    rt.key(rune::KeyEvent::from(rune::Key::Escape));
    settle(&mut rt, 3);

    go_to(&mut rt, Page::ComputerPermissions);
    let (call, serial) = only(&mut rt);
    assert_eq!(call, Call::Check(serial));
    assert!(held(&rt).checking);
    assert_eq!(state(&rt, Feature::ComputerUse, 1), State::Allowed);
}

/// Without a link nothing is known, and the page says so. The next
/// connection is read afresh, and an answer from the old one is not.
#[test]
fn a_lost_link_takes_the_rows_until_the_next_connection_answers() {
    let mut rt = window((1280., 800.));
    on_page(&mut rt);
    active(&mut rt, false);
    active(&mut rt, true);
    let (_, old) = only(&mut rt);
    rt.update(|s, _| s.data.permission_setup_reads.test_epoch = None);
    settle(&mut rt, 2);
    assert_eq!(held(&rt).rows(), Some(Err(Gone::NoLink)));
    rt.update(|s, _| s.data.permission_setup_reads.test_epoch = Some(2));
    settle(&mut rt, 2);
    let (call, new) = only(&mut rt);
    assert_eq!(call, Call::Check(new));
    answer(&mut rt, Answer::Read(old, Ok(checked())));
    assert!(!held(&rt).was_checked());
    answer(&mut rt, Answer::Read(new, Err(Gone::Empty)));
    assert_eq!(held(&rt).rows(), Some(Err(Gone::Empty)));
}

/// A press asks for exactly its own row and hands the card what came back.
/// While its answer is out, no other press goes.
#[cfg(unix)]
#[test]
fn a_press_opens_the_card_for_its_own_row() {
    let mut rt = window((1280., 800.));
    on_page(&mut rt);
    let row = pressed_row(&rt, Feature::ComputerUse, 1);
    let other = pressed_row(&rt, Feature::ComputerUse, 2);
    let asked = row.clone();
    rt.update(move |s, tx| press(s, asked, To::Settings, tx));
    let (call, serial) = only(&mut rt);
    assert_eq!(call, Call::Resolve(serial, row.clone()));
    assert!(held(&rt).press_waits());
    rt.update(move |s, tx| press(s, other, To::Finder, tx));
    assert!(calls(&mut rt).is_empty(), "one press at a time");
    assert!(take_opened().is_empty(), "nothing before the answer");
    let (path, file) = file("card");
    answer(&mut rt, Answer::File(serial, Ok(file.clone())));
    assert_eq!(take_opened(), [row.handoff(file)]);
    assert!(!held(&rt).press_waits());
    assert_eq!(state(&rt, Feature::ComputerUse, 1), State::Off, "no guess");
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

/// Show in Finder looks at the file again right before it shows it.
#[cfg(unix)]
#[test]
fn finder_shows_the_verified_file_and_no_other() {
    let mut rt = window((1280., 800.));
    on_page(&mut rt);
    let row = pressed_row(&rt, Feature::ComputerUse, 1);
    let (path, file) = file("finder");
    let ask = |rt: &mut Runtime<App>, replaced: bool| {
        let row = row.clone();
        rt.update(move |s, tx| press(s, row, To::Finder, tx));
        let (_, serial) = only(rt);
        if replaced {
            let other = path.with_file_name("other");
            std::fs::write(&other, "program").unwrap();
            std::fs::rename(&other, &path).unwrap();
        }
        answer(rt, Answer::File(serial, Ok(file.clone())));
        serial
    };
    let serial = ask(&mut rt, false);
    assert_eq!(calls(&mut rt), [Call::Reveal(serial, path.clone())]);
    assert!(held(&rt).press_waits(), "until it is shown");
    answer(&mut rt, Answer::Revealed(serial, true));
    assert!(!held(&rt).press_waits());
    assert_eq!(held(&rt).presses, Presses::default());

    ask(&mut rt, true);
    assert!(calls(&mut rt).is_empty(), "another file is not shown");
    assert_eq!(held(&rt).presses.failed.as_ref(), Some(&row));
    assert!(take_opened().is_empty());
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

/// What a press without a file leaves on the page goes with the next check.
#[test]
fn a_press_that_got_no_file_says_so_until_the_next_check() {
    let mut rt = window((1280., 800.));
    on_page(&mut rt);
    for (why, then) in [
        (NoFile::Failed, State::Off),
        (NoFile::Unverified, State::CantBeSetUp),
    ] {
        let row = pressed_row(&rt, Feature::ComputerUse, 1);
        let asked = row.clone();
        rt.update(move |s, tx| press(s, asked, To::Settings, tx));
        let (_, serial) = only(&mut rt);
        answer(&mut rt, Answer::File(serial, Err(why)));
        assert!(take_opened().is_empty());
        assert_eq!(state(&rt, Feature::ComputerUse, 1), then);
        let failed = held(&rt).presses.failed.is_some();
        assert_eq!(failed, why == NoFile::Failed);
        rt.update(check_again);
        settle(&mut rt, 2);
        let (_, serial) = only(&mut rt);
        answer(&mut rt, Answer::Read(serial, Ok(checked())));
        assert_eq!(held(&rt).presses, Presses::default());
        assert_eq!(state(&rt, Feature::ComputerUse, 1), State::Off);
    }
}

/// A press acts only from a window the person uses, on a row the page still
/// offers, and its answer only while that window still shows the page.
#[cfg(unix)]
#[test]
fn a_press_that_no_longer_stands_opens_nothing() {
    let mut rt = window((1280., 800.));
    on_page(&mut rt);
    let row = pressed_row(&rt, Feature::ComputerUse, 1);
    // Leaving the page before the answer.
    let asked = row.clone();
    rt.update(move |s, tx| press(s, asked, To::Settings, tx));
    let (_, serial) = only(&mut rt);
    go_to(&mut rt, Page::Appearance);
    let (path, file) = file("left");
    answer(&mut rt, Answer::File(serial, Ok(file)));
    assert!(take_opened().is_empty());
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    // A button drawn before the states changed under it.
    go_to(&mut rt, Page::ComputerPermissions);
    let (_, serial) = only(&mut rt);
    let allowed = scenes::reading(&scenes::usual("granted"));
    answer(&mut rt, Answer::Read(serial, Ok(allowed)));
    let asked = row.clone();
    rt.update(move |s, tx| press(s, asked, To::Settings, tx));
    assert!(calls(&mut rt).is_empty(), "allowed now");
    // A window a script drives.
    rt.update(check_again);
    settle(&mut rt, 2);
    let (_, serial) = only(&mut rt);
    answer(&mut rt, Answer::Read(serial, Ok(checked())));
    rt.update(|s, _| s.windows.get_mut(FIRST).gate.look_only());
    rt.update(move |s, tx| press(s, row, To::Settings, tx));
    assert!(calls(&mut rt).is_empty(), "it only looks");
}
