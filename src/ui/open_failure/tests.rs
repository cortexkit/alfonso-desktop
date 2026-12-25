//! Window tests for what the four places show when the system can't open a
//! file or show a folder, with a stand-in opener in place of the system's.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use alfonso_core::gate::Gate;
use alfonso_core::sign_ins::passkey_file::{File, Step};
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::panes::document::outside;
use crate::screen_tests::{click, rect_of, settle, window_of};

const LOG_PATH: &str = "/example/state/cortexkit/setup/setup.log";
const NO_APP_FILE: &str = "Nothing on this computer opens this file. It’s here:";
const NO_APP_FOLDER: &str = "Nothing on this computer shows folders. It’s here:";
const OTHER_FILE: &str = "The file couldn’t be opened. It’s here:";
const OTHER_FOLDER: &str = "The folder couldn’t be opened. It’s here:";

struct Place {
    name: &'static str,
    rt: Runtime<App>,
    button: String,
    failure_key: &'static str,
    action: Action,
    path: String,
    reopen: fn(&mut App),
}

impl Place {
    fn no_app_words(&self) -> &'static str {
        if self.action.folder() {
            NO_APP_FOLDER
        } else {
            NO_APP_FILE
        }
    }

    fn other_words(&self) -> &'static str {
        if self.action.folder() {
            OTHER_FOLDER
        } else {
            OTHER_FILE
        }
    }

    fn path_key(&self) -> String {
        format!("{}-path", self.failure_key)
    }

    fn copy_key(&self) -> String {
        format!("{}-copy", self.failure_key)
    }

    fn tap_button(&mut self) {
        tap_key(&mut self.rt, &self.button);
    }
}

fn setup_place() -> Place {
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| crate::dialog::setup::scenes::show(s, "setup-failed-part"));
    settle(&mut rt, 4);
    assert!(
        rect_of(&rt, "setup-open-log").is_some(),
        "Open the setup log is drawn"
    );
    Place {
        name: "setup",
        rt,
        button: "setup-open-log".into(),
        failure_key: "setup-open-failure",
        action: Action::OpenFile,
        path: LOG_PATH.into(),
        reopen: |s| crate::dialog::setup::scenes::show(s, "setup-failed-part"),
    }
}

fn update_place() -> Place {
    let mut rt = window_of((1280., 800.));
    (update_place_reopen)(&mut rt.state);
    settle(&mut rt, 4);
    assert!(
        rect_of(&rt, "update-details").is_some(),
        "Show details is drawn"
    );
    Place {
        name: "update",
        rt,
        button: "update-details".into(),
        failure_key: "update-open-failure",
        action: Action::OpenFile,
        path: LOG_PATH.into(),
        reopen: update_place_reopen,
    }
}

fn update_place_reopen(s: &mut App) {
    let (_, scene) = crate::dialog::update::scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "update-failed")
        .unwrap();
    scene(s);
}

fn backup_place() -> Place {
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| crate::panes::backup::scenes::story(s, "done"));
    settle(&mut rt, 4);
    let button = rt
        .elements()
        .into_iter()
        .find(|e| e.test_id.as_deref() == Some("button:show") && !e.exiting)
        .and_then(|e| e.key)
        .expect("the job card's Show button is drawn");
    let path = rt
        .state
        .data
        .backup
        .job
        .as_ref()
        .and_then(|job| job.folder.clone())
        .expect("the restored folder is named");
    Place {
        name: "backup",
        rt,
        button,
        failure_key: "backup-open-failure",
        action: Action::OpenFolder,
        path,
        reopen: |s| crate::panes::backup::scenes::story(s, "done"),
    }
}

fn passkey_path() -> PathBuf {
    PathBuf::from(format!(
        "/tmp/alfonso-nothing-opens-{}/deeply/nested/passkey/folder/for/a/very/long/place/cortexkit-recovery-98eb7541.ckrec",
        std::process::id()
    ))
}

fn passkey_step() -> Step {
    let path = passkey_path();
    Step::Saved {
        file: File {
            name: "cortexkit-recovery-98eb7541.ckrec".into(),
            size: 200,
            passkey: "CortexKit recovery 98eb7541".into(),
        },
        folder: path.parent().unwrap().to_string_lossy().into_owned(),
        path,
    }
}

fn passkey_place() -> Place {
    let mut rt = window_of((1400., 1000.));
    passkey_place_reopen(&mut rt.state);
    settle(&mut rt, 4);
    assert!(
        rect_of(&rt, "passkey-show").is_some(),
        "Show in folder is drawn"
    );
    Place {
        name: "passkey",
        rt,
        button: "passkey-show".into(),
        failure_key: "passkey-open-failure",
        action: Action::RevealFile,
        path: passkey_path().to_string_lossy().into_owned(),
        reopen: passkey_place_reopen,
    }
}

fn passkey_place_reopen(s: &mut App) {
    let window = s.windows.first_id();
    crate::dialog::passkey_file::open_on(s, window, passkey_step(), None);
}

struct Probe {
    calls: Arc<Mutex<Vec<(Action, PathBuf, thread::ThreadId)>>>,
    replies: mpsc::Sender<Result<(), alfonso_open_with::Error>>,
}

impl Probe {
    fn count(&self) -> usize {
        self.calls.lock().unwrap().len()
    }

    fn reply(&self, reply: Result<(), alfonso_open_with::Error>) {
        self.replies.send(reply).unwrap();
    }
}

/// Installs an opener that records each ask and holds its worker thread until
/// the test sends an answer through `Probe::reply`.
fn install_probe(rt: &mut Runtime<App>) -> Probe {
    let (replies, receiver) = mpsc::channel();
    let receiver = Arc::new(Mutex::new(receiver));
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.open_failures.test_opener = Some(Arc::new(move |path, action| {
            seen.lock()
                .unwrap()
                .push((action, path.to_owned(), thread::current().id()));
            receiver.lock().unwrap().recv().unwrap_or_else(|_| {
                Err(alfonso_open_with::Error::Other(
                    "the test ended before answering the open".into(),
                ))
            })
        }));
    });
    Probe { calls, replies }
}

fn until(rt: &mut Runtime<App>, reason: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready(rt) {
        assert!(Instant::now() < deadline, "{reason}");
        rt.frame(0.01);
        thread::sleep(Duration::from_millis(5));
    }
}

fn wait_idle(rt: &mut Runtime<App>, why: &str) {
    until(
        rt,
        &format!("{why}: all open answers were taken by the window thread"),
        |rt| rt.state.open_failures.in_flight == 0,
    );
    settle(rt, 2);
}

fn tap_key(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("missing {key}"));
    click(rt, rect);
    settle(rt, 2);
}

fn element_at<'a>(elements: &'a [ElementInfo], key: &str) -> Option<&'a ElementInfo> {
    elements
        .iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn text_shown(rt: &Runtime<App>, text: &str) -> bool {
    rt.elements().iter().any(|e| {
        !e.exiting && e.visible[2] > 0. && e.visible[3] > 0. && e.text.as_deref() == Some(text)
    })
}

fn assert_failure_drawn(p: &Place, words: &str) {
    let rt = &p.rt;
    assert!(line_drawn(p, words), "expected line {words:?} and path");
    let elements = rt.elements();
    let root = element_at(&elements, p.failure_key).expect("failure block drawn");
    let path = element_at(&elements, &p.path_key()).expect("path text drawn");
    assert_eq!(
        path.text.as_deref(),
        Some(p.path.as_str()),
        "whole path, uncut"
    );
    assert_eq!(
        path.text_color,
        Some(rt.state.palette.ink),
        "path drawn in the text ink"
    );
    let head = elements
        .iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some(words))
        .expect("words element drawn");
    assert_eq!(
        head.text_color,
        Some(rt.state.palette.ink_2),
        "non-dangerous failure ink ({})",
        p.failure_key
    );
    let copy = element_at(&elements, &p.copy_key()).expect("Copy drawn");
    assert_eq!(copy.role, "button");
    assert_eq!(copy.label.as_deref(), Some("Copy"));
    assert!(copy.focusable, "Copy takes the keyboard");
    // Path wraps inside the block rather than running past it or cutting.
    assert!(
        path.rect[0] + path.rect[2] <= root.rect[0] + root.rect[2] + 1.,
        "path fits the failure block's width: {:?} in {:?}",
        path.rect,
        root.rect
    );
    assert!(
        copy.rect[0] + copy.rect[2] <= root.rect[0] + root.rect[2] + 1.,
        "Copy stays inside the block: {:?} in {:?}",
        copy.rect,
        root.rect
    );
    if p.path.len() > 100 {
        assert!(
            path.rect[3] > 40.,
            "a long path wraps over lines: height {}",
            path.rect[3]
        );
    }
}

fn line_drawn(p: &Place, words: &str) -> bool {
    text_shown(&p.rt, words) && rect_of(&p.rt, p.failure_key).is_some()
}

fn assert_no_line(p: &Place) {
    assert!(
        rect_of(&p.rt, p.failure_key).is_none(),
        "{}: no open-failure block drawn",
        p.name
    );
    for words in [NO_APP_FILE, NO_APP_FOLDER, OTHER_FILE, OTHER_FOLDER] {
        assert!(
            !text_shown(&p.rt, words),
            "{}: not showing {words:?}",
            p.name
        );
    }
}

#[test]
fn failure_words_come_from_the_error_kind_not_its_english_words() {
    let path = Path::new("/home/ada/log.txt");
    for action in [Action::OpenFile, Action::RevealFile] {
        let none = Failure::for_error(action, &alfonso_open_with::Error::NoApplication, path);
        assert_eq!(none.head, NO_APP_FILE);
        assert_eq!(none.path(), "/home/ada/log.txt");
        // Even when another failure's words read like the sentence, `Other`
        // gives the file-couldn't-be-opened sentence, never "nothing opens".
        let other = Failure::for_error(
            action,
            &alfonso_open_with::Error::Other("No application is available for this file".into()),
            path,
        );
        assert_eq!(other.head, OTHER_FILE);
    }
    let folder = Failure::for_error(
        Action::OpenFolder,
        &alfonso_open_with::Error::NoApplication,
        path,
    );
    assert_eq!(folder.head, NO_APP_FOLDER);
    let folder_other = Failure::for_error(
        Action::OpenFolder,
        &alfonso_open_with::Error::Other("busy".into()),
        path,
    );
    assert_eq!(folder_other.head, OTHER_FOLDER);
}

#[test]
fn no_application_refusal_shows_words_whole_path_and_copy_at_all_four_places() {
    for make in [
        setup_place as fn() -> Place,
        update_place,
        backup_place,
        passkey_place,
    ] {
        let mut p = make();
        let window_thread = thread::current().id();
        let probe = install_probe(&mut p.rt);
        let clipboard = rune::clipboard::memory();
        clipboard.set_text("unchanged");
        p.rt.use_clipboard(&clipboard);

        p.tap_button();
        until(&mut p.rt, "the opener was asked once", |_| {
            probe.count() == 1
        });
        assert_no_line(&p);
        {
            let calls = probe.calls.lock().unwrap();
            assert_eq!(calls.len(), 1);
            assert_eq!(
                calls[0].0, p.action,
                "stand-in opener asked the right action"
            );
            assert_eq!(
                calls[0].1,
                PathBuf::from(&p.path),
                "stand-in opener asked the path"
            );
            assert_ne!(
                calls[0].2, window_thread,
                "the opener did not run on the window's thread"
            );
        }
        probe.reply(Err(alfonso_open_with::Error::NoApplication));
        let words = p.no_app_words();
        let failure_key = p.failure_key;
        until(&mut p.rt, "the failure line is drawn", |rt| {
            line_drawn_for(rt, failure_key, words)
        });
        wait_idle(&mut p.rt, "no application");
        assert_failure_drawn(&p, p.no_app_words());

        // Copy goes through the app's guarded copy function and puts the exact path.
        outside::start_recording_copies();
        let copy_key = p.copy_key();
        tap_key(&mut p.rt, &copy_key);
        assert_eq!(
            outside::finish_recording_copies(),
            vec![p.path.clone()],
            "Copy used the app's one copy function with the whole path"
        );
        assert_eq!(clipboard.content().unwrap().text(), p.path);

        // Pressing the button again clears the line before the second answer.
        p.tap_button();
        until(&mut p.rt, "the second press reached the opener", |_| {
            probe.count() == 2
        });
        assert_no_line(&p);
        probe.reply(Ok(()));
        wait_idle(&mut p.rt, "second press that worked");
        assert_no_line(&p);
    }
}

fn line_drawn_for(rt: &Runtime<App>, failure_key: &str, words: &str) -> bool {
    rect_of(rt, failure_key).is_some()
        && rt.elements().iter().any(|e| {
            !e.exiting && e.visible[2] > 0. && e.visible[3] > 0. && e.text.as_deref() == Some(words)
        })
}

#[test]
fn another_reason_shows_only_its_first_sentence_and_logs_the_reason() {
    for make in [
        setup_place as fn() -> Place,
        update_place,
        backup_place,
        passkey_place,
    ] {
        let mut p = make();
        let probe = install_probe(&mut p.rt);
        p.tap_button();
        until(&mut p.rt, "the opener was asked", |_| probe.count() == 1);
        probe.reply(Err(alfonso_open_with::Error::Other(
            "Permission denied bySecretTestReason".into(),
        )));
        let words = p.other_words();
        let failure_key = p.failure_key;
        until(&mut p.rt, "the failure line is drawn", |rt| {
            line_drawn_for(rt, failure_key, words)
        });
        wait_idle(&mut p.rt, "other reason");
        assert_failure_drawn(&p, p.other_words());
        assert!(
            !text_shown(&p.rt, "Permission denied bySecretTestReason")
                && !p.rt.elements().iter().any(|e| e
                    .text
                    .as_deref()
                    .is_some_and(|t| t.contains("Permission denied"))),
            "the system's reason stays in the log, not on screen"
        );
    }
}

#[test]
fn a_late_answer_after_close_or_reopen_does_nothing_and_page_leave_clears_backup() {
    for make in [setup_place as fn() -> Place, update_place, passkey_place] {
        for reopen_first in [false, true] {
            let mut p = make();
            let probe = install_probe(&mut p.rt);
            p.tap_button();
            until(&mut p.rt, "the opener was asked", |_| probe.count() == 1);
            assert_no_line(&p);

            // Close the dialog by its own Close control.
            tap_key(&mut p.rt, crate::dialog::CLOSE_BUTTON);
            until(&mut p.rt, "the dialog closed", |rt| {
                rt.state.windows.first().dialog.as_ref().is_none()
            });

            if reopen_first {
                let reopen = p.reopen;
                let button = p.button.clone();
                p.rt.update(move |s, _| reopen(s));
                until(&mut p.rt, "dialog reopened with its button", |rt| {
                    rect_of(rt, &button).is_some()
                });
                settle(&mut p.rt, 3);
            }

            probe.reply(Err(alfonso_open_with::Error::NoApplication));
            wait_idle(&mut p.rt, "late answer after close");
            assert_no_line(&p);
            if reopen_first {
                assert!(
                    rect_of(&p.rt, &p.button).is_some(),
                    "{}: the reopened dialog stays open",
                    p.name
                );
            } else {
                assert!(
                    p.rt.state.windows.first().dialog.as_ref().is_none(),
                    "{}: the closed dialog stays closed",
                    p.name
                );
            }
        }
    }

    // Backup's line belongs to the page: leaving the page takes it away for good.
    let mut p = backup_place();
    let probe = install_probe(&mut p.rt);
    p.tap_button();
    until(&mut p.rt, "the opener was asked", |_| probe.count() == 1);
    probe.reply(Err(alfonso_open_with::Error::NoApplication));
    until(&mut p.rt, "the failure line is drawn", |rt| {
        line_drawn_for(rt, p.failure_key, NO_APP_FOLDER)
    });
    wait_idle(&mut p.rt, "backup failure");
    assert_failure_drawn(&p, NO_APP_FOLDER);
    p.rt.update(|s, _| {
        let window = s.windows.first_id();
        s.windows.get_mut(window).leave_view();
    });
    settle(&mut p.rt, 2);
    assert_no_line(&p);
    // A new visit to the page does not bring it back either.
    let reopen = p.reopen;
    p.rt.update(move |s, _| reopen(s));
    settle(&mut p.rt, 3);
    assert_no_line(&p);
}

#[test]
fn tab_reaches_copy_in_reading_order_and_return_copies() {
    for make in [
        setup_place as fn() -> Place,
        update_place,
        backup_place,
        passkey_place,
    ] {
        let mut p = make();
        let probe = install_probe(&mut p.rt);
        p.tap_button();
        until(&mut p.rt, "the opener was asked", |_| probe.count() == 1);
        probe.reply(Err(alfonso_open_with::Error::NoApplication));
        let words = p.no_app_words();
        let failure_key = p.failure_key;
        until(&mut p.rt, "the failure line is drawn", |rt| {
            line_drawn_for(rt, failure_key, words)
        });
        wait_idle(&mut p.rt, "failure for Tab");

        let copy_rect = rect_of(&p.rt, &p.copy_key()).expect("Copy drawn");
        let button_rect = rect_of(&p.rt, &p.button).expect("button drawn");
        let clipboard = rune::clipboard::memory();
        p.rt.use_clipboard(&clipboard);

        let copy_key = p.copy_key();
        if p.action == Action::OpenFolder {
            // In the job card, Tab from Show reaches Copy on a line below it.
            let button = p.button.clone();
            p.rt.update(move |_, tx| crate::ui::focus(tx, button));
            settle(&mut p.rt, 2);
            assert_eq!(
                focused_key(&p.rt).as_deref(),
                Some(p.button.as_str()),
                "focus started on Show"
            );
            let mut reached = false;
            for _ in 0..8 {
                rt_tab(&mut p.rt);
                if focused_key(&p.rt).as_deref() == Some(copy_key.as_str()) {
                    reached = true;
                    break;
                }
            }
            assert!(reached, "Tab from Show reached Copy in the backup job card");
            assert!(copy_rect[1] > button_rect[1], "Copy stands below Show");
        } else {
            // In the dialogs, Tab from Close at the head reaches Copy (in the
            // body, above the foot) before the button in the foot below it.
            p.rt.update(|_, tx| crate::ui::focus(tx, crate::dialog::CLOSE_BUTTON));
            settle(&mut p.rt, 2);
            let mut order = Vec::new();
            for _ in 0..12 {
                rt_tab(&mut p.rt);
                if let Some(key) = focused_key(&p.rt) {
                    order.push(key);
                }
            }
            let copy_at = order
                .iter()
                .position(|key| key == &copy_key)
                .unwrap_or_else(|| panic!("Tab never reached Copy: {order:?}"));
            let button_at = order
                .iter()
                .position(|key| key == &p.button)
                .unwrap_or_else(|| panic!("Tab never reached the button: {order:?}"));
            assert!(
                copy_at < 4,
                "Copy comes early in reading order, not after the foot: {order:?}"
            );
            assert!(
                copy_at < button_at && copy_rect[1] < button_rect[1],
                "Tab order ({copy_at}, {button_at}) follows reading order: {order:?}"
            );

            // Put the keyboard back on Copy.
            let key = copy_key.clone();
            p.rt.update(move |_, tx| crate::ui::focus(tx, key));
            settle(&mut p.rt, 2);
        }
        assert_eq!(focused_key(&p.rt).as_deref(), Some(copy_key.as_str()));
        p.rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        settle(&mut p.rt, 2);
        assert_eq!(
            clipboard.content().unwrap().text(),
            p.path,
            "Return on focused Copy copied the whole path"
        );
    }
}

#[test]
fn a_look_only_window_opens_nothing() {
    for make in [
        setup_place as fn() -> Place,
        update_place,
        backup_place,
        passkey_place,
    ] {
        let mut p = make();
        let probe = install_probe(&mut p.rt);
        p.rt.update(|s, _| {
            s.windows.first_mut().gate.look_only();
        });
        p.tap_button();
        // Give any wrongly started worker thread real time to run its opener.
        for _ in 0..12 {
            p.rt.frame(0.01);
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(probe.count(), 0, "a look-only window asked the opener");
        assert_no_line(&p);
        assert_eq!(p.rt.state.open_failures.in_flight, 0);
    }
}

fn rt_tab(rt: &mut Runtime<App>) {
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

fn focused_key(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}
