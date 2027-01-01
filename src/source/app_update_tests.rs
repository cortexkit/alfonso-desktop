//! The restart into a waiting version, with the command only written down:
//! which answers let the app quit, what the others show, and what quitting
//! starts. And the status bar's line after an update.

use std::cell::RefCell;
use std::path::PathBuf;

use alfonso_core::gate::{Gate, Operation};
use alfonso_core::panes::settings::updates::{self as facts, Section, Updates};
use rune::{Key, KeyEvent, Mods, Runtime, Shell};
use serde_json::{Value, json};

use super::*;
use crate::dialog::restart::{LEAVE, RESTART, SAID};
use crate::dialog::{CLOSE_BUTTON, SURFACE};
use crate::panes::settings::{failed_update_page, restart_page};
use crate::screen_tests::{click, offered, offers, rect_of, settle, top_of, window_of};
use crate::shell::{UPDATED_CLOSE, WHATS_NEW};

const LINK: &str = "https://github.com/cortexkit/aft/releases/tag/v0.1.1";

/// What the app asked for, in place of the command.
#[derive(Default)]
struct Recorder {
    restarts: RefCell<Vec<Answer>>,
    quits: RefCell<usize>,
}

impl Runner for Recorder {
    fn restart(&self, answer: Answer) {
        self.restarts.borrow_mut().push(answer);
    }

    fn at_quit(&self) {
        *self.quits.borrow_mut() += 1;
    }
}

impl Recorder {
    fn count(&self) -> usize {
        self.restarts.borrow().len()
    }

    /// Gives press `at` the answer `line`.
    fn answer(&self, at: usize, line: Option<&Value>) {
        self.restarts.borrow()[at].give(line.map(|line| serde_json::to_vec(line).unwrap()));
    }
}

fn started() -> Value {
    json!({"schema": "ck.app.place/v1", "state": "started", "version": "0.1.1",
           "reopened": false, "reason": null, "sentence": "Alfonso restarts in a moment."})
}

/// The Updates page as the app shows it while 0.1.1 waits, in a window
/// that takes presses.
fn waiting() -> (Runtime<App>, Rc<Recorder>) {
    let mut rt = window_of((1280., 800.));
    let recorder = Rc::new(Recorder::default());
    let runner = recorder.clone();
    rt.update(|s, _| {
        restart_page(s);
        Shown::quiet(&mut s.app_update).runner = Some(runner);
        settled(s);
    });
    settle(&mut rt, 3);
    crate::gate::take_authorized();
    (rt, recorder)
}

fn settled(s: &mut App) {
    let now = crate::gate::now(s);
    for id in s.windows.ids() {
        *s.windows.get_mut(id).gate = Gate::settled(now);
    }
}

fn hit(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click(rt, rect);
    settle(rt, 3);
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn a_second_later(rt: &mut Runtime<App>) {
    rt.frame(1.);
}

fn tab_to(rt: &mut Runtime<App>, name: &str) {
    for _ in 0..48 {
        let there = rt
            .elements()
            .iter()
            .any(|element| element.focused && element.key.as_deref() == Some(name));
        if there {
            return;
        }
        key(rt, Key::Tab);
    }
    panic!("Tab did not reach {name}");
}

/// Presses Restart Alfonso… on the page's row.
fn ask(rt: &mut Runtime<App>) {
    let row = offered(rt, facts::RESTART).expect("the row's button");
    click(rt, row);
    settle(rt, 3);
    assert!(asks(rt), "the question opens");
}

fn asks(rt: &Runtime<App>) -> bool {
    rt.state.windows.iter().any(|window| {
        matches!(
            &*window.dialog,
            Some(crate::dialog::Dialog::RestartAlfonso(_))
        )
    })
}

fn says(rt: &Runtime<App>, words: &str) -> bool {
    top_of(rt, words).is_some()
}

#[test]
fn started_for_this_press_saves_and_quits() {
    let (mut rt, recorder) = waiting();
    ask(&mut rt);
    assert_eq!(recorder.count(), 0, "opening the question starts nothing");
    assert!(crate::gate::take_authorized().is_empty());
    for line in rules::question("0.1.1", &[]) {
        assert!(says(&rt, &line), "{line}");
    }
    hit(&mut rt, RESTART);
    assert_eq!(recorder.count(), 1);
    assert_eq!(
        crate::gate::take_authorized(),
        [Operation::restart_alfonso("0.1.1", 1)]
    );
    assert!(says(&rt, rules::RESTARTING));
    assert_eq!(rt.shell_request, None, "it waits for the answer");
    // The button takes no second press while the answer is awaited.
    hit(&mut rt, RESTART);
    assert_eq!(recorder.count(), 1);

    recorder.answer(0, Some(&started()));
    rt.frame(1.);
    assert_eq!(rt.shell_request, Some(Shell::Quit));
    rt.update(|s, _| quitting(s));
    assert_eq!(*recorder.quits.borrow(), 0, "its helper is at work already");
}

/// Taking the check for `started` out makes this fail: each of these
/// answers comes for this very press, while its version waits.
#[test]
fn no_other_answer_quits_and_each_leaves_words_or_closes() {
    let with = |change: fn(&mut Value)| {
        let mut line = started();
        change(&mut line);
        line
    };
    let sentence = "Another update is running.";
    for (line, says_so, again) in [
        (
            Some(with(|line| {
                line["state"] = json!("placed");
                line["sentence"] = json!("Another update is running.");
            })),
            sentence,
            false,
        ),
        (
            Some(with(|line| {
                line["state"] = json!("waiting");
                line["reason"] = json!("busy");
                line["sentence"] = json!("Another update\nis running.\u{7}");
            })),
            sentence,
            false,
        ),
        (
            Some(with(|line| {
                line["state"] = json!("a_later_state");
                line["sentence"] = json!("Another update is running.");
            })),
            sentence,
            false,
        ),
        (
            Some(with(|line| line["reason"] = json!("a_later_reason"))),
            rules::DID_NOT_START,
            true,
        ),
        (Some(json!("started")), rules::DID_NOT_START, true),
        (None, rules::DID_NOT_START, true),
    ] {
        let (mut rt, recorder) = waiting();
        ask(&mut rt);
        hit(&mut rt, RESTART);
        recorder.answer(0, line.as_ref());
        settle(&mut rt, 3);
        assert_eq!(rt.shell_request, None, "{line:?}");
        assert!(rect_of(&rt, SAID).is_some());
        assert!(says(&rt, says_so), "{line:?}");
        assert!(says(&rt, rules::CLOSE));
        assert_eq!(rect_of(&rt, RESTART).is_some(), again, "{line:?}");
        // Close leaves it, and a new question starts afresh.
        hit(&mut rt, LEAVE);
        assert!(!asks(&rt));
        assert_eq!(recorder.count(), 1);
        ask(&mut rt);
        assert!(rect_of(&rt, SAID).is_none());
    }

    let (mut rt, recorder) = waiting();
    ask(&mut rt);
    hit(&mut rt, RESTART);
    recorder.answer(
        0,
        Some(&with(|line| {
            line["state"] = json!("nothing");
            line["version"] = Value::Null;
        })),
    );
    settle(&mut rt, 3);
    assert_eq!(rt.shell_request, None);
    assert!(!asks(&rt), "nothing waits any more");
}

#[test]
fn return_goes_on_with_the_restart_unless_something_would_be_lost() {
    let (mut rt, recorder) = waiting();
    ask(&mut rt);
    a_second_later(&mut rt);
    key(&mut rt, Key::Enter);
    assert_eq!(recorder.count(), 1);
    assert!(says(&rt, rules::RESTARTING));

    let (mut rt, recorder) = waiting();
    rt.update(|s, _| crate::dialog::restart::scenes::record(s));
    ask(&mut rt);
    a_second_later(&mut rt);
    key(&mut rt, Key::Enter);
    assert_eq!(recorder.count(), 0, "a recording would be lost");
    assert!(!asks(&rt), "the keyboard was on Later");
}

#[test]
fn restart_again_is_a_press_of_its_own_and_an_earlier_answer_counts_for_nothing() {
    let (mut rt, recorder) = waiting();
    ask(&mut rt);
    hit(&mut rt, RESTART);
    recorder.answer(0, None);
    settle(&mut rt, 3);
    hit(&mut rt, RESTART);
    assert_eq!(recorder.count(), 2);
    assert_eq!(crate::gate::take_authorized().len(), 2);
    // The first press's own answer comes after all, and comes twice.
    recorder.answer(0, Some(&started()));
    recorder.answer(0, Some(&started()));
    settle(&mut rt, 3);
    assert_eq!(rt.shell_request, None);
    assert!(says(&rt, rules::RESTARTING), "the second is still awaited");
    recorder.answer(1, Some(&started()));
    settle(&mut rt, 1);
    assert_eq!(rt.shell_request, Some(Shell::Quit));
}

#[test]
fn a_second_answer_to_one_press_does_nothing() {
    let (mut rt, recorder) = waiting();
    ask(&mut rt);
    hit(&mut rt, RESTART);
    recorder.answer(0, None);
    recorder.answer(0, Some(&started()));
    settle(&mut rt, 3);
    assert_eq!(rt.shell_request, None);
    assert!(says(&rt, rules::DID_NOT_START));
}

#[test]
fn a_question_that_was_closed_never_quits() {
    for close in [LEAVE, CLOSE_BUTTON, "Escape"] {
        let (mut rt, recorder) = waiting();
        ask(&mut rt);
        hit(&mut rt, RESTART);
        if close == "Escape" {
            key(&mut rt, Key::Escape);
        } else {
            hit(&mut rt, close);
        }
        assert!(!asks(&rt), "{close}");
        // Also not while a new opening of it stands there.
        ask(&mut rt);
        recorder.answer(0, Some(&started()));
        settle(&mut rt, 3);
        assert_eq!(rt.shell_request, None, "{close}");
        assert!(rect_of(&rt, SAID).is_none());
    }
}

fn set_facts(s: &mut App, updates: Updates) {
    s.data.updates.as_mut().unwrap().facts = updates;
}

fn waits_for(version: Option<&str>) -> Updates {
    Updates {
        checked_at: None,
        computer: if version.is_some() {
            Section::Known(facts::Computer::default())
        } else {
            Section::Unavailable
        },
        own: facts::Own {
            restart: version.map(|version| facts::Ready {
                name: facts::ALFONSO_NAME.into(),
                version: version.into(),
            }),
            ..Default::default()
        },
        catalog: Section::Unavailable,
    }
}

#[test]
fn a_report_that_changed_closes_the_question_and_voids_its_press() {
    for next in [Some("0.1.2"), None] {
        let (mut rt, recorder) = waiting();
        ask(&mut rt);
        rt.update(|s, _| set_facts(s, waits_for(next)));
        settle(&mut rt, 3);
        assert!(!asks(&rt), "{next:?}: it asked about 0.1.1");

        let (mut rt, pressed) = waiting();
        ask(&mut rt);
        hit(&mut rt, RESTART);
        rt.update(|s, _| set_facts(s, waits_for(next)));
        settle(&mut rt, 3);
        assert!(asks(&rt), "the answer still says what became of it");
        pressed.answer(0, Some(&started()));
        settle(&mut rt, 3);
        assert_eq!(rt.shell_request, None, "{next:?}");
        assert!(!asks(&rt));
        assert_eq!(recorder.count(), 0);
    }
}

const B: &str = "b";

#[test]
fn another_windows_answer_never_quits_for_this_one() {
    let (mut rt, recorder) = waiting();
    rt.update(|s, _| {
        s.open_test_window(B);
        settled(s);
    });
    ask(&mut rt);
    hit(&mut rt, RESTART);
    // B can't ask while A does.
    let (a, b) = {
        let ids = rt.state.windows.ids();
        (ids[0], ids[1])
    };
    rt.set_window_key(Some(B));
    rt.update(crate::dialog::restart::open);
    assert!(rt.state.windows.get(b).dialog.is_none());
    // A's question closes, and B asks and presses.
    rt.update(|s, _| s.close_dialog(a));
    rt.update(crate::dialog::restart::open);
    assert!(rt.state.windows.get(b).dialog.is_some());
    rt.update(|s, _| restart_pressed(s, b));
    recorder.answer(0, Some(&started()));
    rt.update(|s, tx| {
        poll(s, tx);
    });
    assert_eq!(rt.shell_request, None, "that was A's press");
    recorder.answer(1, Some(&started()));
    rt.update(|s, tx| {
        poll(s, tx);
    });
    assert_eq!(rt.shell_request, Some(Shell::Quit));
}

/// Presses Restart in the question over `window`, whose own frames the test
/// doesn't draw.
fn restart_pressed(s: &mut App, window: WindowId) {
    let (opening, version) = crate::dialog::restart::press_as_drawn(s, window);
    restart(s, window, opening, version);
}

#[test]
fn the_keyboard_opens_answers_and_leaves_the_question() {
    let (mut rt, recorder) = waiting();
    let row = rt
        .elements()
        .into_iter()
        .find(|e| e.focusable && offers(e, facts::RESTART))
        .and_then(|e| e.key)
        .unwrap();
    tab_to(&mut rt, &row);
    key(&mut rt, Key::Enter);
    assert!(asks(&rt));
    // Restart holds the keyboard, but the second of two quick Returns was
    // meant for the page.
    assert_eq!(
        crate::screen_tests::keyboard_at(&rt).as_deref(),
        Some(RESTART)
    );
    key(&mut rt, Key::Enter);
    assert!(asks(&rt) && recorder.count() == 0);
    key(&mut rt, Key::Escape);
    assert!(!asks(&rt), "Escape is Later");

    for (button, press) in [
        (LEAVE, Key::Enter),
        (LEAVE, Key::Text(" ".into())),
        (RESTART, Key::Enter),
        (RESTART, Key::Text(" ".into())),
    ] {
        let (mut rt, recorder) = waiting();
        ask(&mut rt);
        a_second_later(&mut rt);
        tab_to(&mut rt, button);
        key(&mut rt, press);
        assert_eq!(asks(&rt), button == RESTART);
        assert_eq!(recorder.count(), usize::from(button == RESTART));
    }
    assert!(rect_of(&rt, SURFACE).is_none());
}

#[test]
fn the_question_names_what_would_be_lost() {
    let recording = &rules::question("0.1.1", &[rules::Unfinished::Recording])[2];
    let settings = &rules::question("0.1.1", &[rules::Unfinished::Settings])[2];
    let (mut rt, _) = waiting();
    ask(&mut rt);
    assert!(!says(&rt, recording) && !says(&rt, settings));
    // A recording that begins while the question is open is named too.
    rt.update(|s, _| crate::dialog::restart::scenes::record(s));
    settle(&mut rt, 3);
    assert!(says(&rt, "Your Fonsos keep working."));
    assert!(says(&rt, recording));
    assert!(!says(&rt, settings));

    let (mut rt, _) = waiting();
    rt.update(|s, _| {
        crate::panes::settings::scene(s, crate::panes::settings::Scene::Changed);
        restart_page(s);
        crate::dialog::restart::scenes::record(s);
    });
    settle(&mut rt, 3);
    ask(&mut rt);
    let (first, second) = (
        top_of(&rt, recording).unwrap(),
        top_of(&rt, settings).unwrap(),
    );
    assert!(first < second);
}

#[test]
fn a_window_that_only_looks_restarts_nothing() {
    let (mut rt, recorder) = waiting();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    ask(&mut rt);
    hit(&mut rt, RESTART);
    assert_eq!(recorder.count(), 0);
    assert!(says(&rt, rules::RESTART));
}

#[test]
fn a_failed_installation_offers_the_restart_again_through_the_same_question() {
    let (mut rt, recorder) = waiting();
    rt.update(|s, _| failed_update_page(s));
    settle(&mut rt, 3);
    assert!(says(&rt, "Alfonso 0.1.1 couldn\u{2019}t be installed"));
    assert!(!says(&rt, "Alfonso 0.1.1 is ready"));
    ask(&mut rt);
    hit(&mut rt, RESTART);
    assert_eq!(recorder.count(), 1);
}

/// A report in which Alfonso `staged` waits, as the service sends one.
fn report(s: &mut App, staged: Option<&str>, listed: Option<(&str, &str)>) {
    let mut report: Value = serde_json::from_slice(include_bytes!(
        "../../fixtures/updates-v1/ck-service-and-module.json"
    ))
    .unwrap();
    let mut row = report["updates"][0].clone();
    report["updates"] = json!([]);
    if let Some((to, notes)) = listed {
        row["id"] = json!("alfonso-desktop");
        row["to"] = json!(to);
        row["notes_url"] = json!(notes);
        report["updates"] = json!([row]);
    }
    report["app"]["restart_needed"] = json!(staged.is_some());
    report["app"]["staged"] = staged.map_or(
        Value::Null,
        |version| json!({"version": version, "sha256": "ab", "verified_at_ms": 1}),
    );
    let status =
        subc_client_rs::UpdatesStatus::new(Some(serde_json::from_value(report).unwrap()), false);
    s.data.software.0 = Report::Snapshot(Arc::new(status));
}

#[test]
fn quitting_places_a_version_only_while_the_last_report_says_one_waits() {
    let quits = |change: fn(&mut App)| {
        let (mut rt, recorder) = waiting();
        rt.update(|s, _| {
            change(s);
            quitting(s);
            quitting(s);
        });
        assert_eq!(recorder.count(), 0, "never a restart");
        *recorder.quits.borrow()
    };
    assert_eq!(quits(|_| {}), 0, "no report spoke of one");
    assert_eq!(quits(|s| report(s, Some("0.1.1"), None)), 1, "once");
    assert_eq!(quits(|s| report(s, None, None)), 0);
    assert_eq!(
        quits(|s| {
            report(s, Some("0.1.1"), None);
            let Report::Snapshot(status) = &mut s.data.software.0 else {
                unreachable!()
            };
            Arc::make_mut(status).app_placement = Some(json!({
                "version": "0.1.1", "state": "waiting", "reason": "app_state_unknown"
            }));
        }),
        0,
        "closing wouldn't put it in place"
    );
    assert_eq!(
        quits(|s| {
            report(s, Some("0.1.1"), None);
            observe(s);
            s.data.software.0 = Report::Unavailable;
        }),
        1,
        "the service went away since"
    );
    assert_eq!(
        quits(|s| {
            report(s, Some("0.1.1"), None);
            observe(s);
            report(s, None, None);
        }),
        0
    );
}

#[test]
fn quitting_while_an_answer_is_awaited_starts_no_second_command() {
    let (mut rt, recorder) = waiting();
    ask(&mut rt);
    hit(&mut rt, RESTART);
    rt.update(|s, _| {
        report(s, Some("0.1.1"), None);
        quitting(s);
    });
    assert_eq!(*recorder.quits.borrow(), 0);
}

#[test]
fn a_run_that_only_draws_or_tests_has_nothing_that_starts_ck() {
    let live = Run::classify(false, false, false, false, false);
    assert!(may_start(live));
    for run in [
        Run::classify(true, false, false, false, false),
        Run::classify(false, true, false, false, false),
        Run::classify(false, false, true, false, false),
        Run::classify(false, false, false, true, false),
        Run::classify(false, false, false, false, true),
        live.with_pictures(true),
        live.with_setup(true),
    ] {
        assert!(!may_start(run));
        assert!(State::opened(run).kept.is_none());
    }
    // Without a runner a press says that nothing started, and a quit does
    // nothing.
    let (mut rt, _) = waiting();
    rt.update(|s, _| Shown::quiet(&mut s.app_update).runner = None);
    ask(&mut rt);
    hit(&mut rt, RESTART);
    settle(&mut rt, 3);
    assert!(says(&rt, rules::DID_NOT_START));
    rt.update(|s, _| {
        report(s, Some("0.1.1"), None);
        quitting(s);
    });
}

struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let path = std::env::temp_dir().join(format!("alfonso-news-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A window as the first start of 0.1.1 opens it, after 0.1.0 read a
/// report that linked to the new version's notes.
fn updated(folder: &Folder, linked: bool) -> Runtime<App> {
    let mut rt = window_of((980., 640.));
    rt.update(|s, _| {
        let now = s.model.now;
        let start = |version| Kept::start(&folder.0, version, now);
        Shown::quiet(&mut s.app_update).kept = Some(start("0.1.0"));
        if linked {
            // Listed first, then downloaded and waiting: from then on the
            // report names no link for it.
            report(s, None, Some(("0.1.1", LINK)));
            observe(s);
            report(s, Some("0.1.1"), None);
            observe(s);
        }
        s.app_update.kept = Some(start("0.1.1"));
    });
    settle(&mut rt, 3);
    rt
}

#[test]
fn after_an_update_one_window_says_so_until_it_is_pressed_or_closed() {
    for (pressed, by_key) in [
        (WHATS_NEW, false),
        (WHATS_NEW, true),
        (UPDATED_CLOSE, false),
        (UPDATED_CLOSE, true),
    ] {
        let folder = Folder::new(&format!("said-{pressed}-{by_key}"));
        let mut rt = updated(&folder, true);
        assert!(says(&rt, "Updated to 0.1.1"));
        rt.update(|s, _| {
            s.open_test_window(B);
            let (a, b) = (s.windows.ids()[0], s.windows.ids()[1]);
            assert!(s.app_update.news(a).is_some());
            assert!(s.app_update.news(b).is_none(), "one window says it");
            s.documents.outside = Some(Vec::new());
        });
        if by_key {
            rt.update(|_, tx| crate::ui::focus(tx, pressed));
            settle(&mut rt, 1);
            key(&mut rt, Key::Enter);
        } else {
            hit(&mut rt, pressed);
        }
        assert!(!says(&rt, "Updated to 0.1.1"));
        let asked = format!("{:?}", rt.state.documents.outside);
        assert_eq!(asked.contains(LINK), pressed == WHATS_NEW, "{asked}");
        // The next start of this version says nothing either.
        let now = rt.state.model.now;
        assert!(
            Kept::start(&folder.0, "0.1.1", now)
                .record()
                .news(now)
                .is_none()
        );
    }
}

#[test]
fn without_a_kept_link_the_line_offers_no_notes() {
    let folder = Folder::new("unlinked");
    let rt = updated(&folder, false);
    assert!(says(&rt, "Updated to 0.1.1"));
    assert!(rect_of(&rt, WHATS_NEW).is_none());
    assert!(rect_of(&rt, UPDATED_CLOSE).is_some());
}

#[test]
fn the_line_goes_after_a_day_and_moves_on_when_its_window_closes() {
    let folder = Folder::new("day");
    let mut rt = updated(&folder, true);
    rt.update(|s, _| {
        s.open_test_window(B);
        let a = s.windows.ids()[0];
        crate::placement::forget_window(s, Some(s.windows.key(a).to_owned().as_str()));
        keep_news(s);
        let b = s.windows.ids()[0];
        assert!(s.app_update.news(b).is_some());
        s.model.now += 24 * 60 * 60 * 1000;
        assert!(keep_news(s));
        assert!(s.app_update.news(b).is_none());
    });
}

#[test]
fn a_test_window_keeps_no_record_and_says_nothing() {
    let mut rt = window_of((980., 640.));
    settle(&mut rt, 3);
    assert!(rt.state.app_update.kept.is_none());
    assert!(rect_of(&rt, UPDATED_CLOSE).is_none());
    rt.update(|s, _| {
        report(s, None, Some(("0.1.1", LINK)));
        observe(s);
        close_news(s);
    });
    assert!(rt.state.app_update.kept.is_none());
}
