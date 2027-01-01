use alfonso_core::gate::Gate;
use alfonso_core::panes::setup as rules;
use alfonso_core::wire::Link;
use alfonso_core::wire::recognition::Recovery;
use alfonso_core::wire::reconnect::NO_LINK;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use crate::dialog::Dialog;
use crate::dialog::setup::draw::{PARTS_LIST, part_key};
use crate::dialog::setup::{STOP_KEY, scenes};
use crate::module_health::recovery::{PRIMARY, RECOVERY};
use crate::module_health::welcome::{self, SET_UP_BUTTON, WELCOME};
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::source::setup::Recording;
use crate::state::App;

const SIZE: (f32, f32) = (1440., 900.);
const FAILED: &str = include_str!("../../../../fixtures/ck-setup-stream-v1/failed-part.jsonl");
const SEARCH_UNAVAILABLE: &str =
    include_str!("../../../../fixtures/ck-setup-stream-v1/search-unavailable.jsonl");

fn with(scene: impl FnOnce(&mut App)) -> Runtime<App> {
    let mut rt = window_of(SIZE);
    rt.update(|s, _| scene(s));
    settle(&mut rt, 4);
    rt
}

fn admit(rt: &mut Runtime<App>) {
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
}

/// The next setup start plays the first `lines` lines of `stdout`.
fn record(rt: &mut Runtime<App>, stdout: &'static str, lines: usize, exit: Option<i32>) {
    rt.update(|s, _| {
        s.setup_recording = Some(Recording::Stream {
            stdout,
            lines,
            exit,
        })
    });
}

fn authorized() -> Vec<(&'static str, String, String)> {
    crate::gate::take_authorized()
        .into_iter()
        .map(|op| (op.kind, op.target, op.choice))
        .collect()
}

fn inputs(rt: &mut Runtime<App>) -> Vec<Value> {
    let mut lines = Vec::new();
    rt.update(|s, _| lines = s.setup_run.take_inputs());
    lines
        .iter()
        .map(|line| serde_json::from_slice(line.as_bytes()).unwrap())
        .collect()
}

/// Whether some element in sight holds exactly `text`.
fn shows(rt: &Runtime<App>, text: &str) -> bool {
    rt.elements().iter().any(|el| {
        !el.exiting && el.text.as_deref() == Some(text) && el.visible[2] > 0. && el.visible[3] > 0.
    })
}

/// Whether some element in sight holds `text` among its words.
fn shows_in(rt: &Runtime<App>, text: &str) -> bool {
    rt.elements().iter().any(|el| {
        !el.exiting
            && el.text.as_ref().is_some_and(|words| words.contains(text))
            && el.visible[2] > 0.
            && el.visible[3] > 0.
    })
}

/// Waits a few frames at most for the window to show `text`.
fn wait_for(rt: &mut Runtime<App>, text: &str) {
    for _ in 0..20 {
        if shows_in(rt, text) {
            return;
        }
        settle(rt, 1);
    }
    panic!("the window never showed {text:?}");
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    // Each tap is its own press, never the second click of a double
    // click: Rune counts clicks half a second apart as one run.
    settle(rt, 35);
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("missing {key}"));
    click(rt, rect);
    settle(rt, 3);
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

/// Whether setup stands as the whole window.
fn full(rt: &Runtime<App>) -> bool {
    matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::Setup(opened)) if opened.full
    ) && rect_of(rt, super::FOOT).is_some()
}

fn frame_drawn(rt: &Runtime<App>) -> bool {
    ["title-bar", "rail", "link"]
        .iter()
        .any(|key| rect_of(rt, key).is_some())
}

/// What a try that ended says of the link, on a computer where `ck` would
/// say that CortexKit isn't set up.
fn link(rt: &mut Runtime<App>, link: Link) {
    rt.update(|s, _| {
        s.model.source = alfonso_core::model::Source::Live;
        *s.connection_scene = true;
        s.data.stack.here = alfonso_core::stack::Here::NotSetUp;
        *s.data.link = link;
    });
    settle(rt, 3);
}

fn keyboard_at(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|el| el.focused && !el.exiting)
        .and_then(|el| el.key)
}

fn connected(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        *s.data.link = Link::Connected {
            modules: 2,
            ready: 2,
        }
    });
    settle(rt, 3);
}

/// The stream of a run that stopped before its plan, as `ck setup --stream`
/// wrote it on a computer that couldn't reach the release index.
const STOPPED_BEFORE_PLAN: &str = concat!(
    r#"{"dry_run":false,"log_path":"/tmp/setup.log","mode":"install","schema":"ck.setup.event/v1","seq":1,"type":"start","version":null}"#,
    "\n",
    r#"{"schema":"ck.setup.event/v1","seq":2,"text":"Setup could not continue. See the log, then try again.","type":"notice"}"#,
    "\n",
    r#"{"exit_code":1,"schema":"ck.setup.event/v1","seq":3,"type":"end"}"#,
    "\n",
);

#[test]
fn a_run_that_stops_before_its_plan_draws_no_empty_parts_column() {
    let _ = authorized();
    let mut rt = with(scenes::not_set_up);
    admit(&mut rt);
    record(&mut rt, STOPPED_BEFORE_PLAN, 3, Some(1));
    press(&mut rt, Key::Enter);
    wait_for(&mut rt, "Setup could not continue");
    assert!(full(&rt), "setup isn't the whole window");
    assert!(rect_of(&rt, "setup-step").is_some());
    assert!(
        rect_of(&rt, "setup-parts").is_none(),
        "the parts column was drawn with no parts in it"
    );
}

#[test]
fn set_up_cortexkit_passes_the_input_gate_once_and_opens_setup_as_the_whole_window() {
    let _ = authorized();
    let mut rt = with(scenes::not_set_up);
    // A press the gate doesn't admit starts nothing.
    tap(&mut rt, SET_UP_BUTTON);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(rt.state.setup_run.invocation, None);
    assert!(authorized().is_empty());

    admit(&mut rt);
    record(&mut rt, scenes::FULL, 3, None);
    // Return, with the keyboard where the welcome puts it, presses it.
    press(&mut rt, Key::Enter);
    wait_for(&mut rt, "Install CortexKit?");
    assert_eq!(
        authorized(),
        [("setup.start", "run_again".to_owned(), String::new())]
    );
    assert_eq!(
        rt.state.setup_run.invocation.as_deref(),
        Some(&["setup".to_owned(), "--stream".to_owned()][..])
    );
    assert!(full(&rt), "setup isn't the whole window");
    assert!(!frame_drawn(&rt) && rect_of(&rt, WELCOME).is_none());
    assert!(rect_of(&rt, "setup-parts").is_some() && rect_of(&rt, "setup-step").is_some());
    assert!(shows(&rt, "4 PARTS") && shows(&rt, "Credential Vault"));
    // No close button: nothing stands behind the whole window.
    assert!(rect_of(&rt, crate::dialog::CLOSE_BUTTON).is_none());
    assert!(inputs(&mut rt).is_empty(), "starting setup answers nothing");

    // Return goes on with the plan's main button, as on the sheet.
    admit(&mut rt);
    press(&mut rt, Key::Enter);
    assert_eq!(
        inputs(&mut rt),
        [json!({"type": "answer", "id": 1, "choice": 0})]
    );
}

#[test]
fn search_unavailable_shows_one_continue_button_and_keeps_both_answers() {
    for (key, choice) in [(Key::Enter, Some(0)), (Key::Escape, None)] {
        let mut rt = with(scenes::not_set_up);
        admit(&mut rt);
        record(&mut rt, SEARCH_UNAVAILABLE, 41, None);
        press(&mut rt, Key::Enter);
        wait_for(&mut rt, "Search by meaning");
        assert!(full(&rt));
        assert!(
            rect_of(&rt, "setup-choice-0").is_none(),
            "the only choice was drawn as a radio card"
        );
        assert!(rect_of(&rt, "setup-continue").is_some());
        assert!(
            rect_of(&rt, "setup-leave").is_none(),
            "the leave button duplicated Continue"
        );
        assert!(shows(&rt, alfonso_core::input::RETURN) && shows(&rt, "Continue"));
        assert!(!shows(&rt, "Choose") && !shows(&rt, "Esc"));
        assert!(inputs(&mut rt).is_empty());

        // Even without a hint, Escape sends the leave answer, not choice 0.
        admit(&mut rt);
        press(&mut rt, key);
        assert_eq!(
            inputs(&mut rt),
            [json!({"type": "answer", "id": 3, "choice": choice})]
        );
    }
}

#[test]
fn the_welcomes_setup_runs_to_done_and_continue_shows_the_frame_once_cortexkit_answers() {
    let mut rt = with(scenes::not_set_up);
    admit(&mut rt);
    record(&mut rt, scenes::FULL, usize::MAX, Some(0));
    tap(&mut rt, SET_UP_BUTTON);
    wait_for(&mut rt, rules::DONE);
    assert!(full(&rt));
    assert!(shows(&rt, "NEXT") && shows_in(&rt, "Recovery key · Not set up yet."));
    // Done's button is Continue, never Close, and Escape has no hint.
    assert!(shows(&rt, rules::CONTINUE) && !shows(&rt, rules::CLOSE));
    assert!(!shows(&rt, "Esc"));
    press(&mut rt, Key::Escape);
    assert!(full(&rt), "Escape closed the whole window");

    // CortexKit answers while Done still shows: the whole window stays
    // until the person goes on.
    connected(&mut rt);
    assert!(full(&rt) && !frame_drawn(&rt));
    press(&mut rt, Key::Enter);
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(frame_drawn(&rt), "the frame didn't come back");
    assert!(rect_of(&rt, WELCOME).is_none() && !shows(&rt, rules::DONE));
}

#[test]
fn continue_before_cortexkit_answers_shows_the_usual_page_until_it_does() {
    let mut rt = with(scenes::not_set_up);
    admit(&mut rt);
    record(&mut rt, scenes::FULL, usize::MAX, Some(0));
    tap(&mut rt, SET_UP_BUTTON);
    wait_for(&mut rt, rules::DONE);
    tap(&mut rt, "setup-close");
    // What the window read before setup no longer holds: no welcome, and
    // the page for no connection until CortexKit answers.
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(rect_of(&rt, WELCOME).is_none(), "the welcome came back");
    assert!(!frame_drawn(&rt) && shows(&rt, NO_LINK));
    connected(&mut rt);
    assert!(frame_drawn(&rt) && !shows(&rt, NO_LINK));
}

#[test]
fn a_failed_part_offers_try_again_which_passes_the_gate_once_more() {
    let _ = authorized();
    let mut rt = with(scenes::not_set_up);
    admit(&mut rt);
    record(&mut rt, FAILED, usize::MAX, Some(1));
    tap(&mut rt, SET_UP_BUTTON);
    wait_for(&mut rt, "wasn’t set up");
    assert!(full(&rt));
    assert!(shows_in(&rt, "This part could not be installed."));
    assert!(shows(&rt, rules::TRY_AGAIN) && shows(&rt, rules::OPEN_LOG));
    assert!(!shows(&rt, "Esc"));
    press(&mut rt, Key::Escape);
    assert!(full(&rt), "Escape closed the whole window");
    let _ = authorized();

    admit(&mut rt);
    press(&mut rt, Key::Enter);
    assert_eq!(
        authorized(),
        [("setup.start", "run_again".to_owned(), String::new())]
    );
    wait_for(&mut rt, "wasn’t set up");
    assert!(full(&rt), "Try again left the whole window");
}

fn stop_down(rt: &mut Runtime<App>) -> (f32, f32) {
    settle(rt, 35);
    let [x, y, w, h] = rect_of(rt, STOP_KEY).expect("Stop setup is drawn");
    let at = (x + w / 2., y + h / 2.);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.frame(0.);
    at
}

fn stop_up(rt: &mut Runtime<App>, at: (f32, f32)) {
    rt.pointer_up(at.0, at.1);
    rt.frame(0.);
}

fn seconds(rt: &mut Runtime<App>, seconds: f64) {
    for _ in 0..(seconds * 20.).round() as usize {
        rt.frame(0.05);
    }
}

#[test]
fn waiting_controls_setup_retry_while_the_previous_child_stops() {
    const RETRY: &str = "setup-try-again";
    let _ = authorized();
    let mut rt = with(scenes::not_set_up);
    admit(&mut rt);
    record(&mut rt, FAILED, usize::MAX, None);
    tap(&mut rt, SET_UP_BUTTON);
    wait_for(&mut rt, "wasn’t set up");
    assert_eq!(authorized().len(), 1);
    let previous = rt.state.data.setup.as_ref().unwrap().run;

    admit(&mut rt);
    rt.update(|_, tx| crate::ui::focus(tx, RETRY));
    settle(&mut rt, 3);
    let seen = crate::test_support::waiting::observe(
        &mut rt,
        RETRY,
        |rt| shows(rt, "Still stopping the last setup run…"),
        |rt| {
            assert_eq!(rt.state.data.setup.as_ref().unwrap().run, previous);
            assert_eq!(
                authorized(),
                [("setup.start", "run_again".to_owned(), String::new())]
            );
            rt.update(|s, _| {
                s.setup_run
                    .advance(&mut s.data, FAILED, usize::MAX, usize::MAX, Some(1));
            });
        },
        |rt| {
            rt.state
                .data
                .setup
                .as_ref()
                .is_some_and(|setup| setup.run > previous)
                && !shows(rt, "Still stopping the last setup run…")
        },
    );
    assert!(
        seen.while_waiting().is_empty(),
        "{:?}",
        seen.while_waiting()
    );
    assert_eq!(seen.focus_problem(), None);
    assert!(authorized().is_empty());
}

#[test]
fn try_again_waits_for_the_previous_child_then_starts_without_another_press() {
    let _ = authorized();
    let mut rt = with(scenes::not_set_up);
    admit(&mut rt);
    record(&mut rt, FAILED, usize::MAX, None);
    tap(&mut rt, SET_UP_BUTTON);
    wait_for(&mut rt, "wasn’t set up");
    assert_eq!(authorized().len(), 1);
    let previous = rt.state.data.setup.as_ref().unwrap().run;

    admit(&mut rt);
    press(&mut rt, Key::Enter);
    wait_for(&mut rt, "Still stopping the last setup run…");
    assert!(shows(&rt, rules::TRY_AGAIN));
    assert_eq!(rt.state.data.setup.as_ref().unwrap().run, previous);
    assert_eq!(
        authorized(),
        [("setup.start", "run_again".to_owned(), String::new())]
    );

    admit(&mut rt);
    tap(&mut rt, "setup-try-again");
    assert!(authorized().is_empty(), "the waiting button took a press");
    rt.update(|s, _| {
        s.setup_run
            .advance(&mut s.data, FAILED, usize::MAX, usize::MAX, Some(1));
    });
    for _ in 0..20 {
        if !shows(&rt, "Still stopping the last setup run…") {
            break;
        }
        settle(&mut rt, 1);
    }
    assert_eq!(rt.state.data.setup.as_ref().unwrap().run, previous + 1);
    assert!(!shows(&rt, "Still stopping the last setup run…"));
    assert!(shows_in(&rt, "wasn’t set up"));
    assert!(full(&rt), "Try again left the whole window");
    assert!(
        authorized().is_empty(),
        "the restart went through the gate again"
    );
}

#[test]
fn stop_setup_in_the_whole_window_takes_the_whole_hold() {
    let mut rt = with(|s| scenes::window(s, "setup-progress"));
    // A hold counts only in a window in sight that has the person's focus.
    rt.set_live_visible(true);
    rt.window_focus(true);
    rt.update(|s, _| *s.windows.first_mut().window_active = true);
    settle(&mut rt, 2);
    assert!(full(&rt));
    assert!(shows(&rt, rules::WORKING) && shows(&rt, rules::STOP));
    assert!(shows(&rt, "Esc"), "Escape's hold has no hint");
    admit(&mut rt);
    // A click, and a hold let go before its time, stop nothing.
    tap(&mut rt, STOP_KEY);
    assert!(inputs(&mut rt).is_empty(), "a click stopped setup");
    let at = stop_down(&mut rt);
    seconds(&mut rt, 0.75);
    stop_up(&mut rt, at);
    seconds(&mut rt, 2.);
    assert!(inputs(&mut rt).is_empty(), "half a hold stopped setup");

    admit(&mut rt);
    let at = stop_down(&mut rt);
    seconds(&mut rt, 2.);
    assert_eq!(inputs(&mut rt), [json!({"type": "stop"})]);
    stop_up(&mut rt, at);
    seconds(&mut rt, 2.);
    assert!(inputs(&mut rt).is_empty(), "one hold stopped setup twice");
    assert!(full(&rt));
}

/// Closing the window asks over setup, which stays the whole window under the
/// question, and says what becomes of it.
#[test]
fn closing_the_window_during_setup_asks_and_says_what_becomes_of_it() {
    use crate::dialog::before_closing::KEEP_OPEN;

    for (scene, says) in [
        ("setup-plan", "If you close, it changes nothing."),
        ("setup-computer", "it skips this question and any later one"),
        ("setup-progress", "It goes on without Alfonso"),
    ] {
        let mut rt = with(|s| scenes::window(s, scene));
        assert!(full(&rt));
        let close = |rt: &mut Runtime<App>| {
            let mut answer = None;
            rt.update(|s, tx| answer = Some(crate::placement::close_requested(s, tx)));
            settle(rt, 3);
            answer.unwrap()
        };
        assert_eq!(close(&mut rt), rune::CloseResponse::Defer, "{scene}");
        assert!(shows_in(&rt, says), "{scene}");
        let drawn = rect_of(&rt, super::FOOT).is_some() && !frame_drawn(&rt);
        assert!(drawn, "{scene}: setup went from under it");
        tap(&mut rt, KEEP_OPEN);
        assert!(full(&rt) && !shows_in(&rt, says), "{scene}");
        assert!(
            inputs(&mut rt).is_empty(),
            "{scene}: setup was told something"
        );
        // A window that a script drives closes as it always has.
        rt.update(|s, _| s.windows.first_mut().gate.look_only());
        assert_eq!(close(&mut rt), rune::CloseResponse::Close, "{scene}");
    }
}

/// Opens setup as the whole window on the plan of a live run with more
/// parts than the parts list has room for: Try again's run, after one that
/// failed on the network.
fn live_plan() -> Runtime<App> {
    let mut rt = with(scenes::not_set_up);
    admit(&mut rt);
    record(&mut rt, scenes::live_again(), 3, None);
    press(&mut rt, Key::Enter);
    wait_for(&mut rt, "21 PARTS");
    assert!(full(&rt), "setup isn't the whole window");
    rt
}

/// Plays lines `from` up to `through` of that run, and the frames after.
fn play(rt: &mut Runtime<App>, from: usize, through: usize) {
    rt.update(|s, _| {
        s.setup_run
            .advance(&mut s.data, scenes::live_again(), from, through, None)
    });
    settle(rt, 3);
}

/// How many lines of that run it takes until setup first reports `state`
/// on `component`.
fn line_of(component: &str, state: &str) -> usize {
    1 + scenes::live_again()
        .lines()
        .position(|line| {
            let event: Value = serde_json::from_str(line).unwrap();
            event["type"] == "part" && event["component"] == component && event["state"] == state
        })
        .unwrap_or_else(|| panic!("{component} is never {state}"))
}

/// The row of the part setup is on now, by core's rule.
fn in_progress(rt: &Runtime<App>) -> Option<usize> {
    rules::part_in_progress(super::super::state(&rt.state))
}

/// Whether part `at`'s row stands wholly inside the parts list's viewport.
fn in_sight(rt: &Runtime<App>, at: usize) -> bool {
    let [_, top, _, height] = rect_of(rt, PARTS_LIST).expect("the parts list is drawn");
    let [_, y, _, h] = rect_of(rt, &part_key(at)).expect("the part's row is drawn");
    y >= top - 0.5 && y + h <= top + height + 0.5
}

/// Waits a few frames at most for part `at`'s row to come into sight.
fn wait_in_sight(rt: &mut Runtime<App>, at: usize, line: usize) {
    for _ in 0..30 {
        if in_sight(rt, at) {
            return;
        }
        settle(rt, 1);
    }
    panic!("after line {line}, part {at}'s row never came into sight in the parts list");
}

#[test]
fn the_parts_list_keeps_the_part_in_progress_in_sight() {
    let mut rt = live_plan();
    // The plan says what setup would do, and has more parts than fit.
    assert!(shows(&rt, "Would install") && !shows(&rt, "Waiting to install"));
    assert!(in_sight(&rt, 0));
    assert!(
        !in_sight(&rt, 20),
        "every part fits: the list never has to scroll"
    );
    // The heading stays above the list, its words 8 points clear of the
    // edge the rows scroll under.
    let [_, heading_y, _, heading_h] = rt
        .elements()
        .into_iter()
        .find(|el| el.text.as_deref() == Some("21 PARTS") && !el.exiting)
        .map(|el| el.rect)
        .expect("the heading is drawn");
    let [_, list_y, _, _] = rect_of(&rt, PARTS_LIST).expect("the parts list is drawn");
    assert!(
        list_y - (heading_y + heading_h) >= crate::ui::scale::S8 - 0.01,
        "the heading's words stand {} pt from the rows",
        list_y - (heading_y + heading_h)
    );

    // Line by line, the row of the part setup is on stays in sight: down
    // the list as parts finish, and back up to the parts setup comes back
    // to at the end.
    let lines = scenes::live_again().lines().count();
    let mut followed = Vec::new();
    for line in 4..=lines {
        play(&mut rt, line - 1, line);
        if line == 5 {
            // Under way, the parts setup hasn't reached wait their turn.
            assert!(shows(&rt, "Waiting to install") && shows(&rt, "Waiting to set up"));
            assert!(!shows(&rt, "Would install"));
        }
        if let Some(at) = in_progress(&rt) {
            wait_in_sight(&mut rt, at, line);
            if followed.last() != Some(&at) {
                followed.push(at);
            }
        }
    }
    assert!(followed.contains(&20) && followed.ends_with(&[0, 5]));
    assert!(shows(&rt, rules::DONE));
}

#[test]
fn a_scroll_by_the_person_holds_the_list_until_the_next_part_starts() {
    let mut rt = live_plan();
    let coordination = line_of("prefrontal", "working");
    play(&mut rt, 3, coordination);
    assert_eq!(in_progress(&rt), Some(17));
    wait_in_sight(&mut rt, 17, coordination);
    // The person scrolls back up to the first parts.
    let [x, y, w, h] = rect_of(&rt, PARTS_LIST).expect("the parts list is drawn");
    rt.wheel(x + w / 2., y + h / 2., 10_000.);
    settle(&mut rt, 3);
    assert!(in_sight(&rt, 0) && !in_sight(&rt, 17));
    // That part finishes and the next starts a moment later: the list
    // stays where they put it, while the next part runs on past the pause.
    let views = line_of("occipital", "working");
    play(&mut rt, coordination, views);
    assert_eq!(in_progress(&rt), Some(18));
    seconds(&mut rt, rules::HAND_PAUSE + 1.);
    let views_done = line_of("occipital", "done");
    play(&mut rt, views, views_done - 1);
    assert!(
        in_sight(&rt, 0) && !in_sight(&rt, 18),
        "the list left where the person scrolled it"
    );
    // The part after it is followed again.
    play(&mut rt, views_done - 1, views_done);
    assert_eq!(in_progress(&rt), Some(19));
    wait_in_sight(&mut rt, 19, views_done);
}

/// Setup in place of the window stays in front of the page for a copy
/// Subconscious doesn't recognise, with the keyboard, until the person closes
/// it: also a setup opened as the sheet, which the welcome then drew whole.
#[test]
fn setup_as_the_whole_window_stays_in_front_of_the_page_for_an_unrecognised_copy() {
    for opened_as_sheet in [true, false] {
        let mut rt = with(|s| {
            if opened_as_sheet {
                scenes::settings_setup(s);
                scenes::show(s, "setup-plan");
            } else {
                scenes::window(s, "setup-plan");
            }
        });
        if opened_as_sheet {
            assert!(rect_of(&rt, super::FOOT).is_none() && shows(&rt, "4 PARTS"));
            link(&mut rt, Link::Unavailable("It isn’t running.".into()));
            assert!(rect_of(&rt, super::FOOT).is_some(), "the welcome's setup");
        }
        let _ = inputs(&mut rt);

        link(&mut rt, Link::Recovery(Recovery::Installed));
        assert!(rect_of(&rt, super::FOOT).is_some(), "setup left the front");
        assert!(rect_of(&rt, RECOVERY).is_none() && !frame_drawn(&rt));
        assert!(welcome::covers(&rt.state, crate::state::FIRST));
        // Return still goes on with the plan's main button.
        admit(&mut rt);
        press(&mut rt, Key::Enter);
        assert_eq!(
            inputs(&mut rt),
            [json!({"type": "answer", "id": 1, "choice": 0})],
            "opened as a sheet: {opened_as_sheet}"
        );

        // Setup goes on to its end, and closing it gives way to the page.
        rt.update(|s, _| {
            s.setup_run
                .advance(&mut s.data, scenes::FULL, 3, usize::MAX, Some(0));
        });
        wait_for(&mut rt, rules::DONE);
        assert!(rect_of(&rt, super::FOOT).is_some() && rect_of(&rt, RECOVERY).is_none());
        press(&mut rt, Key::Enter);
        assert!(rt.state.windows.first().dialog.is_none());
        assert!(rect_of(&rt, RECOVERY).is_some() && !shows(&rt, rules::DONE));
        assert_eq!(keyboard_at(&rt).as_deref(), Some(PRIMARY));
    }
}

/// A run started again from the whole window opens setup anew. It stays the
/// whole window then too, though only the welcome had made it so.
#[test]
fn try_again_in_front_of_the_page_keeps_setup_as_the_whole_window() {
    let mut rt = with(|s| {
        scenes::settings_setup(s);
        scenes::show(s, "setup-failed-part");
    });
    link(&mut rt, Link::Unavailable("It isn’t running.".into()));
    link(&mut rt, Link::Recovery(Recovery::Installed));
    admit(&mut rt);
    tap(&mut rt, "setup-try-again");
    assert!(rect_of(&rt, super::FOOT).is_some(), "setup left the front");
    assert!(rect_of(&rt, RECOVERY).is_none());
}

/// Setup drawn as the sheet belongs to the workspace: the page hides it with
/// the rest, and it comes back as it was.
#[test]
fn setup_as_a_sheet_is_hidden_by_the_page_for_an_unrecognised_copy_and_comes_back() {
    let mut rt = with(|s| {
        scenes::settings_setup(s);
        scenes::show(s, "setup-words");
    });
    connected(&mut rt);
    let word = crate::ui::secret_words::field_key("setup-word", 0);
    rt.update(|_, tx| tx.focus(word, false));
    settle(&mut rt, 2);
    press(&mut rt, Key::Text("orchard".into()));
    let sheet = |rt: &Runtime<App>| rect_of(rt, crate::dialog::SURFACE);
    let before = (sheet(&rt), keyboard_at(&rt));
    assert!(before.0.is_some() && rect_of(&rt, super::FOOT).is_none());

    link(&mut rt, Link::Recovery(Recovery::Installed));
    assert!(rect_of(&rt, RECOVERY).is_some() && sheet(&rt).is_none());
    assert!(!shows(&rt, "3 PARTS"));
    assert_eq!(keyboard_at(&rt).as_deref(), Some(PRIMARY));

    connected(&mut rt);
    assert!(rect_of(&rt, RECOVERY).is_none() && frame_drawn(&rt));
    assert_eq!(sheet(&rt), before.0, "the sheet didn't come back");
    let typed = match &*rt.state.windows.first().dialog {
        Some(Dialog::Setup(opened)) => opened.words.typed(),
        _ => panic!("setup is not open"),
    };
    assert_eq!(typed, 1, "the word typed before is gone");
}
