use std::borrow::Cow;

#[path = "drain_tests.rs"]
mod drain_tests;
#[path = "leftover_tests.rs"]
mod leftover_tests;

use alfonso_core::gate::Gate;
use alfonso_core::wire::Link;
use alfonso_core::wire::update_restart::RESTARTING as RESTARTS;
use rune::{Key, KeyEvent, Mods, Runtime};
use subc_client_rs::ConnectionState;

use super::scenes::{
    CAN_STOP_AT, DIGEST, PLAN, RESTARTING, RUN, RUN_ID, SCENES, current, failed, newer, plan,
    review, run, stale, stoppable, stopped,
};
use super::*;
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::source::setup::Recording;
use crate::source::update::Script;

const SIZE: (f32, f32) = (1280., 800.);

fn with(scene: impl FnOnce(&mut App)) -> Runtime<App> {
    let mut rt = window_of(SIZE);
    rt.update(|s, _| scene(s));
    settle(&mut rt, 4);
    let _ = crate::gate::take_attempted();
    rt
}

fn scene(name: &str) -> Runtime<App> {
    let (_, scene) = SCENES.iter().find(|(known, _)| *known == name).unwrap();
    with(scene)
}

fn admit(rt: &mut Runtime<App>) {
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    let _ = crate::gate::take_authorized();
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements().iter().any(|el| {
        !el.exiting
            && el.text.as_ref().is_some_and(|text| text.contains(words))
            && el.visible[2] > 0.
            && el.visible[3] > 0.
    })
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    // Far enough apart that no tap is the second click of another.
    settle(rt, 35);
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("no {key}"));
    click(rt, rect);
    settle(rt, 3);
}

/// The list of an update of every part goes on below its edge: it fades
/// there, and the arrow keys reach the last part.
#[test]
fn a_long_list_of_parts_shows_that_it_goes_on_and_scrolls_by_the_keyboard() {
    let mut rt = scene("update-review-many");
    let last = "Alfonso Desktop";
    let in_list = |rt: &Runtime<App>| {
        let list = rect_of(rt, draw::PARTS).unwrap();
        let row = rect_of(rt, &draw::part_key(18)).unwrap();
        row[1] + row[3] <= list[1] + list[3] + 0.5
    };
    assert!(rect_of(&rt, &draw::part_key(18)).is_some(), "{last}");
    assert!(!in_list(&rt), "the sample has to be too long for the list");
    for _ in 0..30 {
        rt.key(event(Key::Down));
        settle(&mut rt, 2);
    }
    assert!(in_list(&rt), "the arrow keys reach {last}");
    rt.key(event(Key::Home));
    settle(&mut rt, 3);
    assert!(!in_list(&rt));
    assert!(crate::gate::take_attempted().is_empty());
}

fn event(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(event(key));
    settle(rt, 3);
}

fn keyboard_at(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|el| el.focused && !el.exiting)
        .and_then(|el| el.key)
}

/// Every command the app would have started.
fn asked(rt: &Runtime<App>) -> Vec<String> {
    let script = rt.state.update_run.script.as_ref().expect("a script");
    script.asked.iter().map(|args| args.join(" ")).collect()
}

fn authorized() -> Vec<(&'static str, String, String)> {
    crate::gate::take_authorized()
        .into_iter()
        .map(|op| (op.kind, op.target, op.choice))
        .collect()
}

fn open_here(rt: &Runtime<App>) -> bool {
    opened(&rt.state, crate::state::FIRST).is_some()
}

/// Lets the next start play the draft run's first `lines` lines.
fn will_play(rt: &mut Runtime<App>, stdout: &'static str, lines: usize) {
    rt.update(|s, _| {
        let script = s.update_run.script.as_mut().unwrap();
        script.runs.push_back(Recording::Stream {
            stdout,
            lines,
            exit: None,
        });
    });
}

fn play(rt: &mut Runtime<App>, from: usize, through: usize, exit: Option<i32>) {
    rt.update(|s, _| s.update_run.play(RUN, from, through, exit));
    settle(rt, 3);
}

const READ: &str = "--json upgrade --dry-run";

fn starts(backup: &str) -> String {
    format!("upgrade --stream --plan {DIGEST} {backup}")
}

#[test]
fn every_update_scene_says_its_words() {
    let expected: &[(&str, &[&str])] = &[
        ("update-reading", &["Checking what an update would change…"]),
        (
            "update-review",
            &[
                "Update this computer?",
                "0.25.12 → 0.26.0",
                "restarts when you say so",
                "156 MB to download. Your Fonsos pause",
                "Remote Builds stays off, as it is now.",
                "Back up first (2.1 GB).",
                "Cancel",
            ],
        ),
        (
            "update-review-many",
            &["Update this computer?", "Agent Coordination"],
        ),
        ("update-review-no-room", &["There isn’t enough room"]),
        (
            "update-review-newer",
            &[
                "The update plan changed. Review it again before updating.",
                "0.50.1",
            ],
        ),
        ("update-review-long", &["AVeryLongPartName"]),
        ("update-cant-plan", &["couldn’t be read", "Try again"]),
        ("update-too-old", &["too old to update", "ck upgrade"]),
        (
            "update-prompt",
            &["Verify it\u{2019}s you", "Verify it’s you to update"],
        ),
        (
            "update-downloading",
            &[
                "Updating this computer",
                "Downloading 4 parts.",
                "Downloading, 31 MB of 63 MB",
                "The update goes on.",
            ],
        ),
        (
            "update-downloading-can-stop",
            &["Stop update", rules::GOES_ON],
        ),
        ("update-stopping", &["Stopping…", rules::GOES_ON]),
        (
            "update-stopped",
            &["Update stopped", rules::STOPPED_NOTE, "Close"],
        ),
        (
            "update-restarting",
            &["CortexKit restarts now.", "Waiting to update", RESTARTS],
        ),
        ("update-running-long", &["AVeryLongPartName"]),
        (
            "update-updated",
            &["This computer is updated", "Updated", "Restart Alfonso…"],
        ),
        (
            "update-updated-open-setup",
            &[
                rules::UPDATED,
                "The extension for your own Chrome couldn’t be checked or was changed by hand.",
                "Open Setup",
            ],
        ),
        (
            "update-updated-with-leftover",
            &[
                rules::UPDATED,
                "Browser and Computer Use",
                "CortexKit does this by itself.",
            ],
        ),
        (
            "update-partly",
            &[
                "Some parts weren’t updated",
                "version 0.6.0 runs again",
                "Show details",
            ],
        ),
        ("update-nothing-changed", &["Nothing was changed"]),
        (
            "update-current",
            &["Nothing was changed", "Everything is up to date."],
        ),
        (
            "update-app-needs-newer-system",
            &[
                "This computer is updated",
                "Alfonso 0.2.0 needs a newer Linux than this one",
                "so the Alfonso you have stays installed.",
            ],
        ),
        (
            "update-app-needs-newer-system-nothing",
            &[
                "Nothing was changed",
                "Alfonso 0.2.0 needs a newer Linux than this one",
            ],
        ),
        (
            "update-review-part-stays",
            &[
                "Update this computer?",
                "Credential Vault",
                "Stays as it is",
                "Context and Memory Manager won’t be updated.",
                "Open its settings",
            ],
        ),
        (
            "update-review-all-stay",
            &[
                "Nothing can be updated right now",
                "Stays as it is",
                "Open its settings",
            ],
        ),
        (
            "update-updated-part-stays",
            &[
                "This computer is updated",
                "Stays as it is",
                "Context and Memory Manager wasn’t updated.",
                "Open its settings",
            ],
        ),
        (
            "update-nothing-part-stays",
            &[
                "Nothing was changed",
                "Stays as it is",
                "Context and Memory Manager wasn’t updated.",
            ],
        ),
        (
            "update-review-in-place",
            &[
                "Update this computer?",
                "Chats go on while CortexKit restarts.",
                "Cancel",
            ],
        ),
        (
            "update-updated-not-running",
            &[
                "This computer is updated",
                "Updated; it isn’t running, as before the update",
            ],
        ),
        (
            "update-protection-on",
            &[
                "This computer is updated",
                "Settings protection is on: changes to important settings ask you first.",
            ],
        ),
        (
            "update-failed",
            &[
                "The update failed",
                "Everything runs as it did",
                "Show details",
            ],
        ),
        (
            "update-show-details-failed",
            &[
                "The update failed",
                "Nothing on this computer opens this file. It’s here:",
                "/example/state/cortexkit/setup/setup.log",
                "Copy",
            ],
        ),
        (
            "update-unseen",
            &["couldn’t see how the update ended", "in a minute"],
        ),
        (
            "settings-updates-running",
            &[
                "Updating…",
                "Updating this computer",
                "Installing 1 of 4",
                "Show",
            ],
        ),
        (
            "settings-updates-failed",
            &[
                "The update failed",
                "CortexKit couldn’t install the update. Everything runs as it did before.",
                "Show",
            ],
        ),
        (
            "settings-updates-partly",
            &[
                "Some parts weren’t updated",
                "Credential Vault · Couldn’t be updated; version 0.6.0 runs again",
                "Show",
            ],
        ),
        (
            "settings-updates-unseen",
            &["Alfonso couldn’t see how the update ended", "Show"],
        ),
        ("update-outside-restarting", &[RESTARTS]),
        ("no-link-restarting", &[RESTARTS, "when it’s back"]),
    ];
    assert_eq!(expected.len(), SCENES.len());
    for ((name, words), (known, _)) in expected.iter().zip(SCENES) {
        assert_eq!(name, known);
        let rt = scene(name);
        for word in *words {
            assert!(shows(&rt, word), "{name} doesn't say {word:?}");
        }
        for el in rt.elements() {
            for value in [el.text.as_deref(), el.label.as_deref()]
                .into_iter()
                .flatten()
            {
                let [before, after] = alfonso_core::panes::setup::TOO_OLD_NOTE;
                if *name == "update-too-old"
                    && (value == rules::TOO_OLD_COMMAND
                        || value == format!("{before}{}{after}", rules::TOO_OLD_COMMAND))
                {
                    continue;
                }
                assert_no_update_command(name, value);
            }
        }
        assert!(!shows(&rt, "No link to CortexKit"), "{name}");
    }
    let rt = scene("no-link-restarting");
    for button in ["connect-now", "no-link-start", "no-link-call-doctor"] {
        assert!(rect_of(&rt, button).is_none(), "{button} is offered");
    }
}

fn assert_no_update_command(scene: &str, value: &str) {
    let tokens: Vec<_> = value
        .split(|ch: char| !ch.is_alphanumeric() && ch != '_' && ch != '-')
        .filter(|word| !word.is_empty())
        .collect();
    assert!(
        !tokens
            .windows(2)
            .any(|words| words[0].eq_ignore_ascii_case("ck")),
        "{scene} shows {value:?}"
    );
}

#[test]
fn one_press_starts_the_plan_it_shows_once() {
    let mut rt = with(|s| review(s, Some(PLAN.into())));
    assert_eq!(asked(&rt), [READ]);
    tap(&mut rt, START);
    assert_eq!(asked(&rt), [READ], "an unsettled window started an update");

    admit(&mut rt);
    will_play(&mut rt, RUN, 5);
    tap(&mut rt, START);
    assert_eq!(
        authorized(),
        [("update.start", DIGEST.to_owned(), "backup".to_owned())]
    );
    assert_eq!(asked(&rt), [READ.to_owned(), starts("--backup")]);
    assert!(shows(&rt, "Downloading 4 parts."));

    // A second press that was already on its way, and one once it is over.
    for over in [false, true] {
        if over {
            play(&mut rt, 5, usize::MAX, Some(0));
        }
        rt.update(|s, tx| start(s, DIGEST, true, tx));
        assert!(authorized().is_empty());
        assert_eq!(asked(&rt).len(), 2, "over: {over}");
    }
}

const STOP_CALL: &str = "--json upgrade --stop 20261222T160000Z-4f9a";
const LAST_CALL: &str = "--json upgrade --last";

fn stop_answer(rt: &mut Runtime<App>, reply: String) {
    rt.update(|s, _| {
        s.update_run
            .script
            .as_mut()
            .unwrap()
            .answers
            .push_back(reply)
    });
}

fn stop_refusal(code: &str, cause: &str, sentence: &str) -> String {
    serde_json::json!({"error":{"code":code,"cause":cause,"sentence":sentence}}).to_string()
}

fn last_stopped() -> String {
    serde_json::json!({
        "schema":"ck.upgrade.last/v1", "app_placement":null,
        "run":{"run_id":RUN_ID,"state":"failed","result":"stopped","can_stop":false,
               "finished_at_ms":crate::state::now_ms(),"error":{
                   "code":"stopped","sentence":"The update was stopped. Nothing was changed."
               }}
    })
    .to_string()
}

#[track_caller]
fn wait_for(rt: &mut Runtime<App>, state: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if state(rt) {
            return;
        }
        settle(rt, 1);
    }
    assert!(state(rt), "the expected update state did not appear");
}

#[test]
fn stop_is_gated_for_one_run_and_close_does_not_cancel_it() {
    let older = scene("update-downloading");
    assert!(rect_of(&older, STOP).is_none());

    let mut rt = scene("update-downloading-can-stop");
    let before = asked(&rt).len();
    let stop = rect_of(&rt, STOP).unwrap();
    let close = rect_of(&rt, CLOSE).unwrap();
    assert!(stop[0] < close[0], "Stop belongs to the left of Close");
    tap(&mut rt, STOP);
    assert_eq!(asked(&rt).len(), before, "a look-only window stopped a run");
    admit(&mut rt);
    let _ = crate::gate::take_attempted();
    rt.update(|s, tx| super::stop(s, "another-run", tx));
    assert!(
        crate::gate::take_attempted().is_empty(),
        "a stale button spent the press"
    );
    tap(&mut rt, STOP);
    wait_for(&mut rt, |rt| shows(rt, "Stopping…"));
    assert_eq!(
        authorized(),
        [("update.stop", RUN_ID.into(), String::new())]
    );
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.key.as_deref() == Some(STOP) && el.disabled)
    );
    tap(&mut rt, STOP);
    assert!(authorized().is_empty());
    assert_eq!(asked(&rt)[before..], [STOP_CALL]);

    tap(&mut rt, CLOSE);
    wait_for(&mut rt, |rt| !open_here(rt));
    assert!(Driver::running(&rt.state.data));
    rt.update(open);
    wait_for(&mut rt, |rt| shows(rt, "Stopping…"));
    assert_eq!(asked(&rt)[before..], [STOP_CALL]);
}

#[test]
fn a_press_held_across_runs_does_not_stop_the_replacement() {
    let mut rt = scene("update-downloading-can-stop");
    let before = asked(&rt).len();
    let bounds = rect_of(&rt, STOP).unwrap();
    let [x, y, w, h] = bounds;
    let (x, y) = (x + w / 2., y + h / 2.);
    admit(&mut rt);
    let _ = crate::gate::take_attempted();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.update(|s, _| {
        let mut next = rules::Run::followed("different-run", Some(true));
        for line in stoppable().lines().take(CAN_STOP_AT) {
            let line = line.replace(RUN_ID, "different-run");
            next.apply(alfonso_core::setup::decode_line(line.as_bytes()));
        }
        s.data.update.run = Some(next);
    });
    wait_for(&mut rt, |rt| {
        rect_of(rt, "update-stop-run-different-run").is_some()
    });
    assert_eq!(rect_of(&rt, STOP), Some(bounds));
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(crate::gate::take_attempted().is_empty());
    assert_eq!(asked(&rt).len(), before);

    tap(&mut rt, STOP);
    assert_eq!(
        asked(&rt)[before..],
        ["--json upgrade --stop different-run"]
    );
}

#[test]
fn stop_success_and_acceptance_wait_for_the_end_line() {
    for reply in [
        r#"{"stopped":true,"run_id":"20261222T160000Z-4f9a"}"#,
        r#"{"stopped":false,"accepted":true,"run_id":"20261222T160000Z-4f9a"}"#,
    ] {
        let mut rt = scene("update-downloading-can-stop");
        let before = asked(&rt).len();
        admit(&mut rt);
        stop_answer(&mut rt, reply.into());
        tap(&mut rt, STOP);
        wait_for(&mut rt, |rt| shows(rt, "Stopping…"));
        assert!(!shows(&rt, "Update stopped"));
        rt.update(|s, _| {
            s.update_run
                .play(stopped(), CAN_STOP_AT, usize::MAX, Some(0))
        });
        wait_for(&mut rt, |rt| shows(rt, "Update stopped"));
        assert!(shows(
            &rt,
            "Nothing was changed. Finished downloads are kept for the next try."
        ));
        assert_eq!(asked(&rt)[before..], [STOP_CALL]);
        assert!(rect_of(&rt, STOP).is_none());
        assert!(rect_of(&rt, CLOSE).is_some());
        assert!(show_row(&rt).is_none());
    }
}

#[test]
fn the_install_line_takes_stop_away_even_while_stopping() {
    let mut rt = scene("update-downloading-can-stop");
    admit(&mut rt);
    tap(&mut rt, STOP);
    wait_for(&mut rt, |rt| shows(rt, "Stopping…"));
    rt.update(|s, _| {
        s.update_run
            .play(stoppable(), CAN_STOP_AT, usize::MAX, None)
    });
    wait_for(&mut rt, |rt| shows(rt, "Installing 4 parts."));
    assert!(rect_of(&rt, STOP).is_none());
    assert!(!shows(&rt, "can’t be stopped any more"));
    assert!(rect_of(&rt, CLOSE).is_some());
}

#[test]
fn too_late_hides_stop_and_explains_why() {
    let mut rt = scene("update-downloading-can-stop");
    let before = asked(&rt).len();
    admit(&mut rt);
    stop_answer(
        &mut rt,
        stop_refusal("too_late", "applying", "The update is already installing."),
    );
    tap(&mut rt, STOP);
    wait_for(&mut rt, |rt| {
        shows(
            rt,
            "This update can’t be stopped any more, because it has begun to make changes.",
        )
    });
    assert!(rect_of(&rt, STOP).is_none());
    assert_eq!(asked(&rt)[before..], [STOP_CALL]);
}

#[test]
fn an_ended_or_missing_run_reads_last_once_without_a_refusal_line() {
    for (code, cause, text) in [
        ("already_ended", "ended", "The update already ended."),
        (
            "run_not_found",
            "missing",
            "There is no update with that ID.",
        ),
    ] {
        let mut rt = scene("update-downloading-can-stop");
        let before = asked(&rt).len();
        admit(&mut rt);
        stop_answer(&mut rt, stop_refusal(code, cause, text));
        stop_answer(&mut rt, last_stopped());
        tap(&mut rt, STOP);
        wait_for(&mut rt, |rt| shows(rt, "Update stopped"));
        assert!(!shows(&rt, text));
        assert_eq!(asked(&rt)[before..], [STOP_CALL, LAST_CALL]);
    }
}

#[test]
fn an_unanswered_stop_or_a_launch_failure_leaves_the_update_running() {
    for cannot_start in [false, true] {
        let mut rt = scene("update-downloading-can-stop");
        let before = asked(&rt).len();
        admit(&mut rt);
        if cannot_start {
            rt.update(|s, _| s.update_run.script.as_mut().unwrap().stop_start_failure = true);
        } else {
            stop_answer(&mut rt, String::new());
        }
        tap(&mut rt, STOP);
        wait_for(&mut rt, |rt| {
            shows(rt, "Alfonso couldn’t stop the update. It goes on.")
        });
        assert!(shows(&rt, "Stop update"));
        assert!(!shows(&rt, "Stopping…"));
        assert!(Driver::running(&rt.state.data));
        assert_eq!(asked(&rt)[before..], [STOP_CALL]);
        tap(&mut rt, STOP);
        assert_eq!(
            asked(&rt)[before..],
            [STOP_CALL, STOP_CALL],
            "only another press retries"
        );
    }
}

#[test]
fn a_followed_update_can_be_stopped_from_the_keyboard() {
    let running = serde_json::json!({"schema":"ck.upgrade.last/v1","app_placement":null,
        "run":{"run_id":RUN_ID,"state":"running","can_stop":true}});
    let mut rt = with(|s| {
        s.update_run.script = Some(Script::answering([running.to_string()]));
        let run = s.run();
        s.update_run.look_back(&mut s.data, None, run);
        s.update_run.take(&mut s.data, None, run);
        show_over(s, s.windows.first_id());
    });
    wait_for(&mut rt, |rt| shows(rt, "Stop update"));
    admit(&mut rt);
    rt.update(|_, tx| crate::ui::focus(tx, STOP));
    wait_for(&mut rt, |rt| keyboard_at(rt).as_deref() == Some(STOP));
    press(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| shows(rt, "Stopping…"));
    assert_eq!(
        authorized(),
        [("update.stop", RUN_ID.into(), String::new())]
    );
    assert_eq!(
        asked(&rt),
        [
            LAST_CALL,
            "upgrade --follow 20261222T160000Z-4f9a",
            STOP_CALL
        ]
    );
}

#[test]
fn a_stopped_update_leaves_no_mark_after_reopening() {
    let mut rt = with(|s| {
        (SCENES
            .iter()
            .find(|(name, _)| *name == "settings-updates-running")
            .unwrap()
            .1)(s);
        *s.data.update = Default::default();
        s.update_run = Driver::default();
        s.update_run.script = Some(Script::answering([last_stopped()]));
        let run = s.run();
        s.update_run.look_back(&mut s.data, None, run);
        s.update_run.take(&mut s.data, None, run);
    });
    wait_for(&mut rt, |rt| !shows(rt, "Updating…"));
    assert!(show_row(&rt).is_none());
    assert_eq!(*rt.state.data.update_outside, Outside::default());
    assert!(rt.state.data.update.run.is_none());
    assert_eq!(asked(&rt), [LAST_CALL]);
}

/// The press names the plan it was drawn with. One drawn before the plan
/// changed starts nothing, and doesn't even spend the press.
#[test]
fn a_press_drawn_for_an_older_plan_starts_nothing() {
    let mut rt = with(|s| review(s, Some(newer())));
    admit(&mut rt);
    let _ = crate::gate::take_attempted();
    rt.update(|s, tx| start(s, DIGEST, true, tx));
    assert_eq!(asked(&rt), [READ], "a changed plan was started");
    assert!(crate::gate::take_attempted().is_empty());
}

#[test]
fn the_press_carries_the_backups_choice() {
    let mut rt = with(|s| review(s, Some(PLAN.into())));
    admit(&mut rt);
    tap(&mut rt, BACKUP);
    tap(&mut rt, START);
    assert_eq!(
        authorized(),
        [("update.start", DIGEST.to_owned(), "no_backup".to_owned())]
    );
    assert_eq!(asked(&rt)[1], starts("--no-backup"));

    let no_room = plan(|plan| plan["plan"]["backup"]["possible"] = false.into());
    let mut rt = with(|s| review(s, Some(no_room)));
    admit(&mut rt);
    tap(&mut rt, BACKUP);
    // A press drawn while there was room.
    rt.update(|s, tx| start(s, DIGEST, true, tx));
    assert_eq!(asked(&rt).len(), 1);
    tap(&mut rt, START);
    assert_eq!(asked(&rt)[1], starts("--no-backup"));
}

#[test]
fn a_second_window_shows_the_same_run_and_starts_none() {
    let (mut rt, b) = two_windows();
    rt.update(|s, _| {
        review(s, Some(PLAN.into()));
        for window in s.windows.ids() {
            let now = crate::gate::now(s);
            *s.windows.get_mut(window).gate = Gate::settled(now);
        }
    });
    in_window(&mut rt, &b, open);
    assert_eq!(asked(&rt), [READ], "B shows the plan A has read");
    rt.update(|s, tx| start(s, DIGEST, true, tx));
    in_window(&mut rt, &b, |s, tx| start(s, DIGEST, true, tx));
    assert_eq!(asked(&rt), [READ.to_owned(), starts("--backup")]);
    assert!(matches!(page(&rt.state), Page::Running));
}

/// One Return held down goes through the whole update without pressing
/// anything but the button it was meant for.
#[test]
fn a_held_return_presses_nothing_on_the_next_pages() {
    for held in [Key::Enter, Key::Text(Cow::Borrowed(" ").into())] {
        for on_button in [true, false] {
            if !on_button && held != Key::Enter {
                continue;
            }
            let mut rt = with(|s| review(s, Some(PLAN.into())));
            admit(&mut rt);
            will_play(&mut rt, RUN, 5);
            if on_button {
                rt.update(|_, tx| tx.focus(START, true));
                settle(&mut rt, 2);
            }
            press(&mut rt, held.clone());
            assert_eq!(asked(&rt).len(), 2, "{held:?} on the button: {on_button}");
            let repeat = |rt: &mut Runtime<App>| {
                for _ in 0..5 {
                    rt.repeat_key(event(held.clone()));
                    settle(rt, 2);
                }
            };
            repeat(&mut rt);
            assert_eq!(keyboard_at(&rt).as_deref(), Some(CLOSE));
            assert!(open_here(&rt), "{held:?} closed page 2");
            play(&mut rt, 5, usize::MAX, Some(0));
            assert!(shows(&rt, "This computer is updated"));
            repeat(&mut rt);
            assert_eq!(keyboard_at(&rt).as_deref(), Some(CLOSE));
            assert!(open_here(&rt), "{held:?} closed page 3");
            assert_eq!(asked(&rt).len(), 2);
        }
    }
}

#[test]
fn everything_on_the_first_page_works_from_the_keyboard() {
    let mut rt = with(|s| review(s, Some(PLAN.into())));
    admit(&mut rt);
    let mut reached = Vec::new();
    for _ in 0..8 {
        press(&mut rt, Key::Tab);
        reached.push(keyboard_at(&rt).unwrap());
    }
    for control in [BACKUP, CLOSE, START] {
        assert!(reached.iter().any(|key| key == control), "{control}");
    }
    let inside = [BACKUP, CLOSE, START, SURFACE, super::super::CLOSE_BUTTON];
    assert!(
        reached.iter().all(|key| inside.contains(&key.as_str())),
        "the keyboard left the dialog: {reached:?}"
    );
    rt.update(|_, tx| tx.focus(BACKUP, true));
    settle(&mut rt, 2);
    press(&mut rt, Key::Text(" ".into()));
    assert!(!backup_ticked(&rt.state, crate::state::FIRST));
    press(&mut rt, Key::Escape);
    assert!(!open_here(&rt));
    assert_eq!(asked(&rt), [READ]);
}

/// The run goes on whatever happens to the dialog, and opening it again
/// shows it from where it is, without another command.
#[test]
fn closing_the_dialog_leaves_the_run_alone() {
    let mut rt = with(|s| run(s, RUN, 5, None, &[]));
    let before = asked(&rt);
    rt.update(open);
    settle(&mut rt, 3);
    tap(&mut rt, CLOSE);
    assert!(!open_here(&rt));
    play(&mut rt, 5, 20, None);
    assert!(Driver::running(&rt.state.data));
    assert!(shows(&rt, "Installing 1 of 4"));
    let show = rt
        .elements()
        .into_iter()
        .filter_map(|el| el.key)
        .find(|key| key.starts_with("settings-updates-running-"))
        .expect("the row's Show");
    tap(&mut rt, &show);
    assert!(shows(&rt, "Installing."));
    assert_eq!(asked(&rt), before);
    assert!(authorized().is_empty(), "showing a run authorizes nothing");
}

/// The key of the Updates page's Show, while it is there.
fn show_row(rt: &Runtime<App>) -> Option<String> {
    (rt.elements().into_iter())
        .filter(|el| !el.exiting)
        .filter_map(|el| el.key)
        .find(|key| key.starts_with("settings-updates-running-"))
}

/// The dialog says that it can be closed. An update that then fails says so
/// on the Updates page, above what a check found, until the person has looked
/// at it. One that ended well leaves nothing.
#[test]
fn an_update_that_failed_while_nobody_looked_waits_on_the_updates_page() {
    let mut rt = with(|s| run(s, failed(), 19, None, &[]));
    let before = asked(&rt);
    rt.update(open);
    settle(&mut rt, 3);
    tap(&mut rt, CLOSE);
    rt.update(|s, _| s.update_run.play(failed(), 19, usize::MAX, Some(1)));
    settle(&mut rt, 5);
    let why = "CortexKit couldn’t install the update. Everything runs as it did before.";
    assert!(shows(&rt, "The update failed") && shows(&rt, why));
    assert!(!shows(&rt, "Updating"));

    let show = show_row(&rt).expect("the row's Show");
    tap(&mut rt, &show);
    assert!(open_here(&rt) && shows(&rt, "Show details"));
    assert_eq!(asked(&rt), before, "a new plan took the end's place");
    tap(&mut rt, CLOSE);
    assert_eq!(show_row(&rt), None, "it stayed after the person saw it");
    assert!(!shows(&rt, "The update failed"));

    for (stdout, from) in [(RUN, 20), (current(), 1)] {
        let mut rt = with(|s| run(s, stdout, from, None, &[]));
        assert!(show_row(&rt).is_some());
        rt.update(|s, _| s.update_run.play(stdout, from, usize::MAX, Some(0)));
        settle(&mut rt, 5);
        assert_eq!(show_row(&rt), None, "a good end leaves a row");
        assert!(rt.state.data.update.run.is_none());
    }
}

/// A plan refused while the dialog was closed changed nothing. Its row says
/// why, and the new plan is read when the person opens it.
#[test]
fn a_plan_refused_while_nobody_looked_is_read_again_on_show() {
    let mut rt = with(|s| run(s, stale(), 1, None, &[newer()]));
    rt.update(|s, _| s.update_run.play(stale(), 1, usize::MAX, Some(2)));
    settle(&mut rt, 5);
    assert!(shows(&rt, "Nothing was changed") && shows(&rt, rules::PLAN_CHANGED));
    assert_eq!(asked(&rt).len(), 2, "nobody asked for the new plan yet");
    let show = show_row(&rt).expect("the row's Show");
    tap(&mut rt, &show);
    settle(&mut rt, 3);
    assert!(shows(&rt, rules::PLAN_CHANGED) && shows(&rt, "0.50.1"));
    assert_eq!(asked(&rt)[2], READ);
}

/// An update whose lines were lost twice goes on by itself, and nothing says
/// "Updating" of it for hours. Its row leads to the dialog's Try again.
#[test]
fn an_update_out_of_sight_says_so_and_leads_to_try_again() {
    let running = r#"{"schema":"ck.upgrade.last/v1","run":{"run_id":"20261222T160000Z-4f9a","state":"running","plan_digest":null,"error":null},"app_placement":null}"#;
    let mut rt = with(|s| run(s, RUN, 20, None, &[running.into(), running.into()]));
    for _ in 0..2 {
        rt.update(|s, _| s.update_run.play(RUN, 20, 20, Some(0)));
        settle(&mut rt, 5);
    }
    assert!(shows(&rt, rules::UNSEEN));
    assert!(!shows(&rt, "Updating"));
    let show = show_row(&rt).expect("the row's Show");
    tap(&mut rt, &show);
    assert!(shows(&rt, rules::LOST_SIGHT));
    let commands = asked(&rt).len();
    tap(&mut rt, "update-try-again");
    assert_eq!(
        asked(&rt)[commands..],
        ["upgrade --follow 20261222T160000Z-4f9a".to_owned()]
    );
}

#[test]
fn a_refused_plan_can_show_the_same_versions_without_another_start() {
    let mut rt = with(|s| review(s, Some(PLAN.into())));
    admit(&mut rt);
    tap(&mut rt, BACKUP);
    let same_versions = plan(|plan| plan["plan"]["digest"] = "b".repeat(64).into());
    let refused = include_str!("../../../fixtures/ck-upgrade-run-v1/plan-stale.jsonl");
    rt.update(move |s, _| {
        let script = s.update_run.script.as_mut().unwrap();
        script.answers.push_back(same_versions);
        script.runs.push_back(Recording::Stream {
            stdout: refused,
            lines: usize::MAX,
            exit: Some(2),
        });
    });
    tap(&mut rt, START);
    settle(&mut rt, 5);
    assert_eq!(
        asked(&rt),
        [READ.to_owned(), starts("--no-backup"), READ.to_owned()]
    );
    assert_eq!(authorized().len(), 1);
    assert!(shows(&rt, "0.25.12 → 0.26.0") && shows(&rt, "0.50.0"));
    assert!(
        !shows(&rt, "There is a newer version now"),
        "a changed plan is not evidence that the version changed"
    );
    assert!(shows(
        &rt,
        "The update plan changed. Review it again before updating."
    ));
    if let Some(path) = std::env::var_os("ALFONSO_PLAN_RECHECK") {
        let mut gpu = crate::screen_tests::gpu::Pictures::sized(1280, 800);
        let pixels = gpu.capture(&mut rt);
        rune::render::write_png(std::path::Path::new(&path), 1280, 800, &pixels).unwrap();
    }
}

#[test]
fn a_changed_list_is_read_again_and_started_only_by_a_new_press() {
    let mut rt = with(|s| review(s, Some(PLAN.into())));
    admit(&mut rt);
    rt.update(|s, _| {
        let script = s.update_run.script.as_mut().unwrap();
        script.answers.push_back(newer());
        script.runs.push_back(Recording::Stream {
            stdout: stale(),
            lines: usize::MAX,
            exit: Some(2),
        });
    });
    tap(&mut rt, START);
    settle(&mut rt, 5);
    assert!(shows(&rt, rules::PLAN_CHANGED));
    assert_eq!(
        asked(&rt),
        [READ.to_owned(), starts("--backup"), READ.to_owned()]
    );
    assert_eq!(authorized().len(), 1);
    tap(&mut rt, START);
    assert_eq!(asked(&rt).len(), 4);
    assert_eq!(authorized()[0].1, "a".repeat(64));
}

#[test]
fn a_stream_without_an_end_asks_once_and_is_no_success() {
    let mut rt = with(|s| {
        run(s, RUN, 20, None, &[]);
        show_over(s, s.windows.first_id());
    });
    play(&mut rt, 20, 20, Some(0));
    settle(&mut rt, 10);
    let last = "--json upgrade --last".to_owned();
    assert_eq!(asked(&rt)[2..], [last]);
    assert!(!shows(&rt, "This computer is updated"));
}

/// A run found with no link, as after Alfonso opened in the middle of it, is
/// followed once. It starts nothing.
#[test]
fn a_run_that_goes_on_is_found_and_followed_once() {
    let last = |state: &str| {
        format!(
            r#"{{"schema":"ck.upgrade.last/v1","run":{{"run_id":"r-1","state":"{state}","plan_digest":null,"error":null}},"app_placement":null}}"#
        )
    };
    for (state, followed) in [("running", true), ("succeeded", false)] {
        let mut rt = with(|_| ());
        rt.update(|s, _| {
            s.update_run.script = Some(Script::answering([last(state)]));
            let run = s.run();
            for _ in 0..3 {
                s.update_run.find_running(&mut s.data, None, run, true);
                s.update_run.take(&mut s.data, None, run);
            }
        });
        let mut expected = vec!["--json upgrade --last".to_owned()];
        if followed {
            expected.push("upgrade --follow r-1".to_owned());
        }
        assert_eq!(asked(&rt), expected);
        assert_eq!(Driver::running(&rt.state.data), followed);
    }
}

#[test]
fn a_terminal_update_between_checks_says_what_remains_without_starting_a_command() {
    use alfonso_core::panes::settings::updates::{CUT_OFF, FINISH_UPDATE, Section};
    use alfonso_core::wire::updates::Report;
    let mut rt = with(|s| {
        (SCENES
            .iter()
            .find(|(name, _)| *name == "settings-updates-running")
            .unwrap()
            .1)(s);
        *s.data.update = Default::default();
        s.update_run = Driver::default();
        s.update_run.script = Some(Script::default());
        s.data.updates.as_mut().unwrap().facts.computer = Section::CutOff("Start again.".into());
    });
    assert!(shows(&rt, CUT_OFF));
    let mut status = subc_client_rs::UpdatesStatus::new(
        Some(
            serde_json::from_str(include_str!(
                "../../../fixtures/ck-upgrade-run-v1/check-recovery-needed.json"
            ))
            .unwrap(),
        ),
        false,
    );
    let last: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/ck-upgrade-run-v1/last-partly.json"
    ))
    .unwrap();
    status.apply = Some(last["run"].clone());
    rt.update(|s, _| s.data.software.0 = Report::Snapshot(std::sync::Arc::new(status)));
    settle(&mut rt, 3);
    assert!(shows(&rt, rules::PARTLY));
    assert!(shows(&rt, &rules::remaining_parts().detail));
    assert!(shows(&rt, FINISH_UPDATE));
    assert!(!shows(&rt, CUT_OFF));
    assert!(asked(&rt).is_empty());
}

/// An update closes Alfonso and opens it again. One that left parts as they
/// were is told by the Alfonso that opens, until the person has seen it.
#[test]
fn an_alfonso_that_opens_says_that_the_last_update_left_parts_as_they_were() {
    use alfonso_core::panes::settings::updates::NOT_FINISHED;
    let last = include_str!("../../../fixtures/ck-upgrade-run-v1/last-partly.json").replace(
        r#""finished_at_ms":1797955200000"#,
        &format!(r#""finished_at_ms":{}"#, crate::state::now_ms()),
    );
    const LEFT: &str = "Alfonso still have the old version. Start the update again to finish it.";
    let mut rt = with(|s| {
        (SCENES
            .iter()
            .find(|(name, _)| *name == "settings-updates-running")
            .unwrap()
            .1)(s);
        *s.data.update = Default::default();
        s.update_run = Driver::default();
        s.update_run.script = Some(Script::answering([last]));
    });
    assert!(!shows(&rt, LEFT) && !shows(&rt, NOT_FINISHED));
    rt.update(|s, _| {
        let run = s.run();
        s.update_run.look_back(&mut s.data, None, run);
        s.update_run.look_back(&mut s.data, None, run);
    });
    settle(&mut rt, 5);
    assert_eq!(asked(&rt), ["--json upgrade --last"]);
    assert!(shows(&rt, rules::PARTLY) && shows(&rt, LEFT) && shows(&rt, NOT_FINISHED));

    rt.update(open);
    settle(&mut rt, 5);
    assert_eq!(asked(&rt).len(), 1, "the end is shown, and no plan is read");
    assert!(shows(&rt, LEFT));
    rt.key(event(Key::Escape));
    settle(&mut rt, 5);
    assert!(!shows(&rt, LEFT) && !shows(&rt, NOT_FINISHED));

    // While the check for updates finds the last one unfinished, the page goes
    // on naming what it left, once, and so does the window that finishes it.
    use alfonso_core::panes::settings::updates::{CUT_OFF, SHOW, Section};
    const CHECK: &str = "The last update was cut off before it was finished.";
    rt.update(|s, _| {
        let source = s.data.updates.as_mut().expect("the page has a source");
        source.facts.computer = Section::CutOff(CHECK.into());
    });
    settle(&mut rt, 5);
    assert!(shows(&rt, LEFT) && shows(&rt, NOT_FINISHED));
    assert!(!shows(&rt, CUT_OFF) && !shows(&rt, CHECK));
    let show = |el: rune::ElementInfo| !el.exiting && el.text.as_deref() == Some(SHOW);
    assert!(
        !rt.elements().into_iter().any(show),
        "nothing new to look at"
    );
    rt.update(|s, _| {
        let source = s.data.updates.as_mut().expect("the page has a source");
        source.facts.computer = Section::Known(Default::default());
    });
    settle(&mut rt, 5);
    assert!(!shows(&rt, LEFT) && !shows(&rt, NOT_FINISHED));
}

#[test]
fn a_window_that_only_draws_starts_no_program() {
    let mut rt = with(|s| {
        review(s, Some(PLAN.into()));
        s.update_run.script = None;
    });
    admit(&mut rt);
    tap(&mut rt, START);
    assert!(!Driver::running(&rt.state.data));
    assert_eq!(rt.state.update_run.live_attempts, 0);
    rt.update(|s, _| {
        for run in [
            crate::instance::Run::classify(true, false, false, false, false),
            crate::instance::Run::classify(false, true, false, false, false),
            crate::instance::Run::classify(false, false, true, false, false),
            crate::instance::Run::classify(false, false, false, false, true),
            crate::instance::Run::classify(false, false, false, false, false).with_setup(true),
        ] {
            s.update_run.read_plan(&mut s.data, None, run, None);
            assert_eq!(s.update_run.live_attempts, 0, "{run:?}");
        }
        let own = crate::instance::Run::classify(false, false, false, false, false);
        s.update_run.read_plan(&mut s.data, None, own, None);
        assert_eq!(s.update_run.live_attempts, 1);
    });
}

fn change_link(rt: &mut Runtime<App>, state: ConnectionState) {
    rt.update(|s, _| s.data.health.connection_changed(state));
    settle(rt, 2);
}

#[test]
fn the_bar_says_the_restart_until_the_link_is_back() {
    let mut rt = with(|s| {
        run(s, RUN, RESTARTING, None, &[]);
        *s.connection_scene = true;
        *s.data.link = Link::Connected {
            modules: 27,
            ready: 27,
        };
    });
    assert!(!shows(&rt, RESTARTS), "the link still holds");
    change_link(&mut rt, ConnectionState::Dropped);
    assert!(shows(&rt, RESTARTS));
    change_link(&mut rt, ConnectionState::Restored { epoch: 2 });
    assert!(!shows(&rt, RESTARTS));
    // The next loss is one like any other.
    change_link(&mut rt, ConnectionState::Dropped);
    assert!(shows(&rt, "No link to CortexKit"));
}

#[test]
fn the_bar_says_the_restart_for_five_minutes_at_most() {
    let mut rt = with(|s| {
        run(s, RUN, RESTARTING, None, &[]);
        *s.connection_scene = true;
        *s.data.link = Link::Connected {
            modules: 27,
            ready: 27,
        };
        s.data.health.connection_changed(ConnectionState::Dropped);
    });
    rt.frame(290.);
    settle(&mut rt, 2);
    assert!(shows(&rt, RESTARTS));
    rt.frame(11.);
    settle(&mut rt, 2);
    assert!(!shows(&rt, RESTARTS));
    assert!(shows(&rt, "No link to CortexKit"));
}

#[test]
fn an_app_needing_a_newer_system_draws_the_services_sentence_and_no_try_again() {
    const SENTENCE: &str = "Alfonso 0.2.0 needs a newer Linux than this one (glibc 2.38 or newer, this computer has 2.35), so the Alfonso you have stays installed.";
    for name in [
        "update-app-needs-newer-system",
        "update-app-needs-newer-system-nothing",
    ] {
        let rt = scene(name);
        assert!(
            shows(&rt, SENTENCE),
            "{name} did not draw the service's sentence"
        );
        assert!(
            rect_of(&rt, "update-try-again").is_none(),
            "{name} offered Try again"
        );
        assert!(
            rect_of(&rt, "update-restart").is_none(),
            "{name} offered Restart"
        );
    }
}

/// Every place the page names the part that waits: once, with nothing red
/// around it, and with the way to its settings from the keyboard.
#[test]
fn a_part_that_waits_for_approval_is_named_once_and_leads_to_its_settings() {
    let waits = "Context and Memory Manager";
    for name in [
        "update-review-part-stays",
        "update-review-all-stay",
        "update-updated-part-stays",
        "update-nothing-part-stays",
    ] {
        let mut rt = scene(name);
        let named = rt
            .elements()
            .iter()
            .filter(|el| !el.exiting && el.text.as_deref() == Some(waits))
            .count();
        assert_eq!(named, 1, "{name}: its name stands once");
        assert_eq!(
            rect_of(&rt, START).is_some(),
            name == "update-review-part-stays",
            "{name}: only an update that changes something can be started"
        );
        let link = settings_key("magic-context");
        for _ in 0..20 {
            if keyboard_at(&rt).as_deref() == Some(&*link) {
                break;
            }
            press(&mut rt, Key::Tab);
        }
        assert_eq!(keyboard_at(&rt).as_deref(), Some(&*link), "{name}");
        press(&mut rt, Key::Enter);
        assert!(!open_here(&rt), "{name}");
        assert_eq!(
            rt.state.windows.first().panes.settings.page,
            alfonso_core::panes::settings::Page::Module("magic-context".into()),
            "{name}"
        );
        assert!(crate::gate::take_attempted().is_empty(), "{name}");
    }
}

/// A screen reader's press on Update has the computer ask the person first,
/// as any program's would.
#[test]
fn a_screen_readers_update_is_confirmed_first() {
    use crate::source::screen_reader::played::{Control, asks_first};
    let mut window = || {
        let mut rt = with(|s| review(s, Some(PLAN.into())));
        admit(&mut rt);
        will_play(&mut rt, RUN, 5);
        rt
    };
    asks_first(
        &mut window,
        &Control {
            key: &|_| START.into(),
            readies: false,
            question: "Update CortexKit on this computer",
            sent: &|rt| asked(rt).len(),
        },
    );
}

#[test]
fn a_module_that_still_does_not_run_is_said_once_and_protection_quietly() {
    let rt = scene("update-updated-not-running");
    let said = rt.elements().into_iter().filter(|el| {
        !el.exiting
            && el
                .text
                .as_deref()
                .is_some_and(|text| text.contains("running, as before the update"))
    });
    assert_eq!(said.count(), 1, "its row says it, and nothing repeats it");
    assert!(rect_of(&rt, "update-try-again").is_none());

    let rt = scene("update-protection-on");
    let p = &rt.state.palette;
    let lines: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|el| {
            !el.exiting
                && el.visible[2] > 0.
                && el.visible[3] > 0.
                && el
                    .text
                    .as_deref()
                    .is_some_and(|text| text.contains("Settings protection is on"))
        })
        .collect();
    assert_eq!(lines.len(), 1, "one quiet line about settings protection");
    assert_eq!(lines[0].text_color, Some(p.ink_2), "quiet note, never red");
    assert!(shows(&rt, rules::UPDATED));
}

#[test]
fn cut_off_notices_stand_above_the_parts_while_running_and_stay_at_the_end() {
    for stdout in [
        include_str!("../../../fixtures/ck-upgrade-run-v1/put-back-and-updated.jsonl"),
        include_str!("../../../fixtures/ck-upgrade-run-v1/finished-last-and-updated.jsonl"),
    ] {
        let notice = stdout
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .find(|event| event["type"] == "notice")
            .and_then(|event| event["text"].as_str().map(str::to_owned))
            .expect("the recording has a notice after its plan");
        let through = stdout
            .lines()
            .position(|line| line.contains(r#""type":"summary""#))
            .unwrap();
        let mut rt = with(|s| {
            run(s, stdout, through, None, &[]);
            show_over(s, s.windows.first_id());
        });
        let notice_el = rt
            .elements()
            .into_iter()
            .find(|el| !el.exiting && el.text.as_deref() == Some(notice.as_str()))
            .unwrap_or_else(|| panic!("running page doesn't show {notice:?}"));
        let first_part = rect_of(&rt, &super::draw::part_key(0)).expect("first part row drawn");
        assert!(
            notice_el.rect[1] < first_part[1],
            "notice stands above the parts: {:?} vs {first_part:?}",
            notice_el.rect
        );
        assert_eq!(notice_el.text_color, Some(rt.state.palette.ink_2));

        rt.update(|s, _| s.update_run.play(stdout, through, usize::MAX, Some(0)));
        settle(&mut rt, 5);
        assert!(shows(&rt, "This computer is updated"));
        let at_end = rt
            .elements()
            .iter()
            .filter(|el| {
                !el.exiting
                    && el.visible[2] > 0.
                    && el.visible[3] > 0.
                    && el.text.as_deref() == Some(notice.as_str())
            })
            .count();
        assert_eq!(at_end, 1, "notice stays once on the end page: {notice}");
    }
}

#[test]
fn macos_too_old_in_update_shows_the_services_sentence_and_no_try_again() {
    const SENTENCE: &str = "CortexKit needs macOS 15 or newer. This Mac has macOS 14.7. Update macOS in System Settings, General, Software Update, then update CortexKit again.";
    const REVIEW_MACOS: &str =
        include_str!("../../../fixtures/ck-upgrade-run-v1/review-macos-too-old.json");
    const REFUSED_MACOS: &str =
        include_str!("../../../fixtures/ck-upgrade-run-v1/refused-macos-too-old.jsonl");

    let mut from_plan = with(|s| review(s, Some(REVIEW_MACOS.into())));
    settle(&mut from_plan, 8);
    assert!(shows(&from_plan, SENTENCE));
    assert!(rect_of(&from_plan, "update-try-again").is_none());
    assert!(rect_of(&from_plan, START).is_none());
    assert!(rect_of(&from_plan, CLOSE).is_some());

    let mut from_run = with(|s| {
        run(s, REFUSED_MACOS, usize::MAX, Some(2), &[]);
        show_over(s, s.windows.first_id());
    });
    settle(&mut from_run, 10);
    assert!(shows(&from_run, SENTENCE));
    assert!(rect_of(&from_run, "update-try-again").is_none());
    assert!(rect_of(&from_run, START).is_none());
    assert!(rect_of(&from_run, CLOSE).is_some());
}

#[test]
fn needs_approval_with_the_new_words_leads_to_the_modules_settings() {
    const NEW_WORDS: &str = "Settings protection is on, and the new file isn’t";
    for name in [
        "update-review-part-stays",
        "update-updated-part-stays",
        "update-nothing-part-stays",
    ] {
        let rt = scene(name);
        assert!(shows(&rt, NEW_WORDS), "{name} doesn't say the new words");
        assert!(
            rect_of(&rt, &settings_key("magic-context")).is_some(),
            "{name} has no way to the module's settings"
        );
    }

    const PROTECTED_REVIEW: &str =
        include_str!("../../../fixtures/ck-upgrade-run-v1/review-protected-module.json");
    let rt = with(|s| review(s, Some(PROTECTED_REVIEW.into())));
    assert!(shows(&rt, NEW_WORDS));
    assert!(rect_of(&rt, &settings_key("magic-context")).is_some());
}
