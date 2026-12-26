use std::borrow::Cow;

use alfonso_core::gate::Gate;
use alfonso_core::wire::Link;
use alfonso_core::wire::update_restart::RESTARTING as RESTARTS;
use rune::{Key, KeyEvent, Mods, Runtime};
use subc_client_rs::ConnectionState;

use super::scenes::{
    DIGEST, PLAN, RESTARTING, RUN, SCENES, current, failed, newer, plan, review, run, stale,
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
        ("update-review-no-room", &["There isn't enough room"]),
        (
            "update-review-newer",
            &["There is a newer version now. Please look again.", "0.50.1"],
        ),
        ("update-review-long", &["AVeryLongPartName"]),
        ("update-cant-plan", &["couldn't be read", "Try again"]),
        ("update-too-old", &["too old to update", "ck upgrade"]),
        (
            "update-prompt",
            &["Verify it\u{2019}s you", "Verify it's you to update"],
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
            "update-restarting",
            &["CortexKit restarts now.", "Waiting to update", RESTARTS],
        ),
        ("update-running-long", &["AVeryLongPartName"]),
        (
            "update-updated",
            &["This computer is updated", "Updated", "Restart Alfonso…"],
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
                "Context and Memory Manager won't be updated.",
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
                "Context and Memory Manager wasn't updated.",
                "Open its settings",
            ],
        ),
        (
            "update-nothing-part-stays",
            &[
                "Nothing was changed",
                "Stays as it is",
                "Context and Memory Manager wasn't updated.",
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
                "CortexKit couldn't install the update. Everything runs as it did before.",
                "Show",
            ],
        ),
        (
            "settings-updates-partly",
            &[
                "Some parts weren’t updated",
                "Credential Vault · Couldn't be updated; version 0.6.0 runs again",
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
        assert!(!shows(&rt, "No link to CortexKit"), "{name}");
    }
    let rt = scene("no-link-restarting");
    for button in ["connect-now", "no-link-start", "no-link-call-doctor"] {
        assert!(rect_of(&rt, button).is_none(), "{button} is offered");
    }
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
    let why = "CortexKit couldn't install the update. Everything runs as it did before.";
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
    assert!(shows(&rt, "Nothing was changed") && shows(&rt, rules::NEWER));
    assert_eq!(asked(&rt).len(), 2, "nobody asked for the new plan yet");
    let show = show_row(&rt).expect("the row's Show");
    tap(&mut rt, &show);
    settle(&mut rt, 3);
    assert!(shows(&rt, rules::NEWER) && shows(&rt, "0.50.1"));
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
    assert!(shows(&rt, rules::NEWER));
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
