use rune::{ElementInfo, Runtime};

use super::*;

mod advice;
mod commands;
mod fixes;
use crate::dialog::one_holder::{answer_raises, take_raised};
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::screen_tests::{pane_cells, rect_of, settle, window_of};
use alfonso_core::one_holder::Activation;

fn open(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| scenes::show(s, name));
    settle(&mut rt, 4);
    rt
}

fn words(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements().iter().any(|el| {
        !el.exiting
            && el.path.contains(SURFACE)
            && el.text.as_deref() == Some(words)
            && el.visible[2] > 0.
            && el.visible[3] > 0.
    })
}

fn press(rt: &mut Runtime<App>, key: Key, shift: bool) {
    rt.key(KeyEvent {
        key,
        mods: Mods {
            shift,
            ..Mods::default()
        },
    });
    settle(rt, 2);
}

fn focused(rt: &Runtime<App>) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|el| el.focused && !el.exiting)
}

fn key_focus(rt: &Runtime<App>, key: &str) {
    assert_eq!(focused(rt).and_then(|el| el.key).as_deref(), Some(key));
}

#[test]
fn every_doctor_scene_draws_the_recordings_words_and_right_number_of_cards() {
    let cases: [(_, &[_], _); 14] = [
        (
            "doctor-checking",
            &[
                "Example computer · checking…",
                "THE DOCTOR IS CHECKING THIS COMPUTER",
                "CortexKit service running",
                "0 of 4",
            ],
            0,
        ),
        (
            "doctor-found",
            &[
                "Example computer · checked at 10:24",
                "3 things need attention",
                "vault: The index needs a refresh.",
                "Fine",
                "Not checked",
                rules::REPORT,
            ],
            3,
        ),
        (
            "doctor-explains",
            &[
                "1 thing needs attention",
                "This is why your message to vault was refused.",
            ],
            1,
        ),
        (
            "doctor-healthy",
            &[
                "Nothing needs attention",
                "CortexKit service running \u{b7} 1 module running \u{b7} 0 notes",
            ],
            0,
        ),
        (
            "doctor-daemon-down",
            &[
                "1 thing needs attention",
                "The CortexKit service didn't answer.",
                "Called from the notice that Alfonso can’t reach CortexKit on this computer.",
            ],
            1,
        ),
        (
            "doctor-no-checks",
            &[
                "Nothing needs attention",
                "No checks yet",
                "1 part of CortexKit has no checks of its own yet.",
            ],
            0,
        ),
        (
            "doctor-repeated",
            &[
                "2 things need attention",
                "vault: The second cache could not be read.",
            ],
            2,
        ),
        (
            "doctor-refused",
            &["The --from file is not a valid ck.doctor.from/v1 object."],
            0,
        ),
        (
            "doctor-older-ck",
            &["The doctor needs a newer CortexKit.", "ck upgrade", "Copy"],
            0,
        ),
        (
            "doctor-no-ck",
            &[
                "CortexKit’s ck program isn’t on this computer where Alfonso looks for it.",
                "~/.local/share/cortexkit/cmd/ck",
            ],
            0,
        ),
        (
            "doctor-cant-start",
            &[
                "CortexKit’s ck program is on this computer but couldn’t be started.",
                "~/.local/share/cortexkit/cmd/ck",
            ],
            0,
        ),
        (
            "doctor-stopped",
            &[
                "The doctor stopped before it finished.",
                "1 thing needs attention",
                rules::REPORT,
            ],
            1,
        ),
        (
            "doctor-fine-open",
            &[
                "3 things need attention",
                "You have ck 1.0.0 installed.",
                "vault: The last backup is ready.",
            ],
            3,
        ),
        ("doctor-long", &["3 things need attention"], 3),
    ];
    for (scene, expected, number) in cases {
        let rt = open(scene, (1400., 1000.));
        for word in expected.iter().copied().chain([
            rules::TITLE,
            rules::CHECK_AGAIN,
            rules::TALK,
            rules::BACK,
        ]) {
            assert!(words(&rt, word), "{scene}: {word:?} is not on screen");
        }
        let count = rt
            .elements()
            .iter()
            .filter(|el| {
                !el.exiting
                    && el
                        .key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("doctor-card-"))
            })
            .count();
        assert_eq!(count, number, "{scene}: cards do not match the result");
        if matches!(
            scene,
            "doctor-no-ck"
                | "doctor-cant-start"
                | "doctor-older-ck"
                | "doctor-refused"
                | "doctor-checking"
        ) {
            assert!(
                !words(&rt, rules::REPORT),
                "{scene}: there is no report here"
            );
        }
    }
}

#[test]
fn doctor_tab_and_shift_tab_visit_every_control_and_escape_returns_focus() {
    let mut rt = window_of((1400., 1000.));
    let pane = crate::holder::pane_key(rt.state.shown_panes(crate::state::FIRST)[0].0);
    let before = pane.clone();
    rt.update(move |_, tx| tx.focus(before, false));
    settle(&mut rt, 2);
    key_focus(&rt, &pane);
    rt.update(|s, _| scenes::show(s, "doctor-found"));
    rt.update(|_, tx| tx.focus(SURFACE, false));
    settle(&mut rt, 3);
    for expected in [
        CHECK,
        CLOSE_BUTTON,
        "doctor-offer-vault/cache.bad",
        "doctor-offer-vault/index.stale",
        "doctor-fine",
        "doctor-not-checked",
        CHECK,
    ] {
        press(&mut rt, Key::Tab, false);
        key_focus(&rt, expected);
    }
    for expected in [
        "doctor-not-checked",
        "doctor-fine",
        "doctor-offer-vault/index.stale",
        "doctor-offer-vault/cache.bad",
        CLOSE_BUTTON,
        CHECK,
    ] {
        press(&mut rt, Key::Tab, true);
        key_focus(&rt, expected);
    }
    press(&mut rt, Key::Escape, false);
    assert!(rt.state.windows.first().dialog.is_none() && rt.state.data.doctor.is_none());
    key_focus(&rt, &pane);
}

#[test]
fn doctor_arrow_cursor_opens_the_first_action_and_can_toggle_fine() {
    let mut rt = open("doctor-found", (1400., 1000.));
    let cursor = |rt: &Runtime<App>| match &*rt.state.windows.first().dialog {
        Some(super::super::Dialog::Doctor(opened)) => opened.cursor,
        _ => None,
    };
    press(&mut rt, Key::Down, false);
    assert_eq!(cursor(&rt), Some(0));
    press(&mut rt, Key::Down, false);
    assert_eq!(cursor(&rt), Some(1));
    press(&mut rt, Key::Enter, false);
    key_focus(&rt, "doctor-apply-vault/cache.bad");
    press(&mut rt, Key::Escape, false);
    assert!(!words(&rt, "What the fix does"));
    press(&mut rt, Key::Down, false);
    press(&mut rt, Key::Down, false);
    press(&mut rt, Key::Up, false);
    assert_eq!(cursor(&rt), Some(2));
    press(&mut rt, Key::Down, false);
    assert_eq!(cursor(&rt), Some(3));
    press(&mut rt, Key::Enter, false);
    assert!(words(&rt, "You have ck 1.0.0 installed."));
    press(&mut rt, Key::Enter, false);
    assert!(!words(&rt, "You have ck 1.0.0 installed."));
}

#[test]
fn doctor_narrow_tabs_own_left_and_right_only_when_focused() {
    let mut rt = open("doctor-found", (900., 700.));
    rt.update(|_, tx| tx.focus(SURFACE, false));
    settle(&mut rt, 2);
    assert!(rect_of(&rt, TABS[0]).is_some());
    assert!(rect_of(&rt, "doctor-talk").is_none());
    for expected in [CHECK, CLOSE_BUTTON, TABS[0], TABS[1]] {
        press(&mut rt, Key::Tab, false);
        key_focus(&rt, expected);
    }
    press(&mut rt, Key::Left, false);
    key_focus(&rt, TABS[0]);
    assert!(words(&rt, "3 things need attention"));
    press(&mut rt, Key::Right, false);
    key_focus(&rt, TABS[1]);
    assert!(words(&rt, rules::TALK));
    assert!(rect_of(&rt, findings::VIEWPORT).is_none());
    press(&mut rt, Key::Left, false);
    assert!(words(&rt, "3 things need attention"));
    for expected in [
        TABS[1],
        "doctor-offer-vault/cache.bad",
        "doctor-offer-vault/index.stale",
        "doctor-fine",
        "doctor-not-checked",
    ] {
        press(&mut rt, Key::Tab, false);
        key_focus(&rt, expected);
        let target = focused(&rt).unwrap();
        assert!(
            target.visible[2] > 0. && target.visible[3] > 0.,
            "Tab did not reveal {expected}"
        );
    }
}

#[test]
fn doctor_long_sentences_wrap_inside_the_cards_in_each_form() {
    for size in [
        (1400., 1000.),
        (900., 700.),
        alfonso_core::placement::MIN_SIZE,
    ] {
        let rt = open("doctor-long", size);
        let elements = rt.elements();
        for (i, finding) in ["ck/disk.low_space", "vault/cache.bad"]
            .into_iter()
            .enumerate()
        {
            let key = format!("doctor-sentence-{i}");
            let card = rect_of(&rt, &findings::card_key(finding)).unwrap();
            let words = elements
                .iter()
                .find(|el| el.key.as_deref() == Some(&key))
                .unwrap();
            let [lines, height] = words.text_size.expect("the sentence has laid-out lines");
            let room = words.rect[2] - words.inset[0] - words.inset[2];
            assert!(
                lines <= room + 0.5,
                "{size:?}: {key} lays out {lines} points in a {room} point box"
            );
            assert!(height > 19., "{size:?}: {key} was not wrapped");
            assert!(
                words.rect[0] + lines <= card[0] + card[2] + 0.5,
                "{size:?}: {key} runs outside its card"
            );
        }
        let copy = rect_of(&rt, "doctor-copy-1-0").unwrap();
        let offer = rect_of(&rt, &fix::offer_key("vault/cache.bad")).unwrap();
        let card = rect_of(&rt, &findings::card_key("vault/cache.bad")).unwrap();
        assert!(copy[0] + copy[2] <= card[0] + card[2]);
        assert!(offer[0] + offer[2] <= card[0] + card[2]);
    }
}

mod context_file;

fn manual(s: &mut App) {
    s.doctor_recording = Some((Recording::Manual, 0));
    s.open_doctor(crate::state::FIRST, CalledFrom::CommandList, None, None);
}

#[test]
fn a_test_window_asks_only_the_doctor_recording_and_closing_discards_it() {
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| {
        s.open_doctor(crate::state::FIRST, CalledFrom::CommandList, None, None);
        assert_eq!(
            s.doctor_check.live_attempts, 0,
            "a test window tried the live doctor starter"
        );
        assert!(
            s.windows.first().dialog.is_some(),
            "looking at the doctor still opens its dialog"
        );
        s.close_dialog(crate::state::FIRST);
        manual(s);
        manual(s);
    });
    settle(&mut rt, 4);
    assert_eq!(rt.state.doctor_check.recording_requests, 1);
    assert!(rt.state.windows.first().dialog.is_some());
    press(&mut rt, Key::Text("r".into()), false);
    assert_eq!(rt.state.doctor_check.recording_requests, 1);
    rt.update(|s, _| {
        assert!(
            s.doctor_check
                .recorded_line(scenes::FINDINGS.lines().next().unwrap().as_bytes())
        )
    });
    settle(&mut rt, 2);
    assert!(words(&rt, "Example computer · checking…"));
    press(&mut rt, Key::Escape, false);
    assert!(rt.state.data.doctor.is_none());
    rt.update(|s, _| {
        assert!(!s.doctor_check.recorded_line(b"late stdout"));
        manual(s);
    });
    settle(&mut rt, 4);
    assert_eq!(rt.state.doctor_check.recording_requests, 2);
    assert_eq!(rt.state.doctor_check.live_attempts, 0);
    assert!(words(&rt, "checking…"));
    assert!(!words(&rt, "Example computer · checking…"));
}

#[test]
fn a_doctor_line_builds_its_dialog_and_no_pane_behind_it() {
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| manual(s));
    settle(&mut rt, 4);
    assert!(words(&rt, "checking…"));
    let (built, cells) = pane_cells::panes_built(&mut rt, |rt| {
        rt.update(|s, _| {
            assert!(
                s.doctor_check
                    .recorded_line(scenes::FINDINGS.lines().next().unwrap().as_bytes())
            )
        });
        settle(rt, 2);
    });
    assert!(
        words(&rt, "Example computer · checking…"),
        "the doctor did not rebuild"
    );
    assert!(
        built.is_empty(),
        "panes behind the doctor must stay kept: {built:?}, {cells:?}"
    );
    assert_eq!(cells, ["Data::doctor"]);
}

/// The Doctor runs once for the app. A dialog in another window leaves it as
/// it is, a press there brings its window forward, and it ends with its own.
#[test]
fn a_doctor_in_one_window_goes_on_whatever_another_one_does() {
    let (mut rt, b) = two_windows();
    let first = scenes::FINDINGS.lines().next().unwrap().as_bytes();
    rt.update(|s, _| {
        manual(s);
        assert!(s.doctor_check.recorded_line(first));
    });
    settle(&mut rt, 4);
    let checking = "Example computer · checking…";
    assert!(words(&rt, checking));

    in_window(&mut rt, &b, |s, tx| {
        crate::panes::commands::open(s, tx.window_key());
        assert!(s.data.doctor.is_some(), "another dialog ended the check");
        s.close_dialog(tx.window_key());
    });
    settle(&mut rt, 2);
    assert!(words(&rt, checking), "the check stands as it was");

    answer_raises(Activation::Activated);
    take_raised();
    in_window(&mut rt, &b, |s, tx| {
        s.press_doctor(CalledFrom::CommandList, None, None, tx);
        assert!(s.windows.get(tx.window_key()).dialog.is_none());
    });
    assert_eq!(take_raised(), ["main"]);

    // Once it closed there, the other window opens it, and takes it along.
    press(&mut rt, Key::Escape, false);
    assert!(rt.state.data.doctor.is_none());
    in_window(&mut rt, &b, |s, tx| {
        s.doctor_recording = Some((Recording::Manual, 0));
        s.press_doctor(CalledFrom::CommandList, None, None, tx);
        assert!(s.doctor_check.recorded_line(first));
    });
    assert!(rt.state.data.doctor.is_some());
    assert!(rt.request_close_window(&b));
    assert!(rt.state.data.doctor.is_none());
    rt.update(|s, _| assert!(!s.doctor_check.recorded_line(first)));
}
