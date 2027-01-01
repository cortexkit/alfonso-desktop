//! Each page that takes the whole window, how long a break waits for one, and
//! what of the workspace comes back after it.

use alfonso_core::gate::{Gate, Operation, Press};
use alfonso_core::wire::copy_refused::Refusal;
use alfonso_core::wire::reconnect::BROKE;
use alfonso_core::wire::update_restart::RESTARTING;
use subc_client_rs::ConnectionState;

use super::*;
use crate::module_health::no_link::{NO_LINK as PAGE, TRY_NOW};
use crate::module_health::{copy_refused, recovery::restarted};
use crate::screen_tests::{keyboard_at, quiet_motion, window_starting};
use crate::state::FIRST;

const SIZE: (f32, f32) = (1440., 900.);
/// The dialog's own surface.
const SURFACE: &str = crate::dialog::SURFACE;

/// What stands in the window around its panes, and the panes.
const FRAME: [&str; 7] = [
    "title-bar",
    "rail",
    "view",
    "status",
    "status-keys",
    "link",
    "search",
];

fn scene(name: &str) -> Runtime<App> {
    let (_, show) = crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no scene {name}"));
    let mut rt = window_of(SIZE);
    rt.update(|s, _| show(s));
    settle(&mut rt, 5);
    rt
}

fn drawn(rt: &Runtime<App>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn says(rt: &Runtime<App>, words: &str) -> bool {
    drawn(rt)
        .iter()
        .any(|e| e.text.as_ref().is_some_and(|text| text.contains(words)))
}

#[track_caller]
fn stands_alone(rt: &Runtime<App>, page: &str, what: &str) {
    let [x, y, w, h] = rect_of(rt, page).unwrap_or_else(|| panic!("{what}: no page {page}"));
    assert_eq!([x, y], [0., 0.], "{what}");
    assert!(w > 0. && h > 0., "{what}");
    for part in FRAME {
        assert!(rect_of(rt, part).is_none(), "{what}: {part} is drawn");
    }
}

/// A live window with a connection, on the page `name`.
fn workspace(name: &str) -> Runtime<App> {
    workspace_of(name, SIZE)
}

fn workspace_of(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| {
        s.model.source = Source::Live;
        *s.connection_scene = true;
        *s.data.link = LINKED;
        s.show_page(name);
    });
    settle(&mut rt, 5);
    assert!(rect_of(&rt, "rail").is_some() && rect_of(&rt, "view").is_some());
    rt
}

fn connection(rt: &mut Runtime<App>, state: ConnectionState) {
    rt.update(|s, _| s.data.health.connection_changed(state));
    settle(rt, 3);
}

fn breaks(rt: &mut Runtime<App>) {
    connection(rt, ConnectionState::Dropped);
}

fn returns(rt: &mut Runtime<App>) {
    connection(rt, ConnectionState::Restored { epoch: 2 });
}

/// The connection breaks and stays away for longer than the window waits.
fn page_comes(rt: &mut Runtime<App>) {
    breaks(rt);
    rt.frame(2.);
    settle(rt, 2);
    stands_alone(rt, PAGE, "after a break");
}

fn type_words(rt: &mut Runtime<App>, words: &str) {
    for letter in words.chars() {
        rt.key(KeyEvent {
            key: Key::Text(letter.to_string()),
            mods: Mods::default(),
        });
    }
    settle(rt, 2);
}

fn message_box(rt: &Runtime<App>) -> ElementInfo {
    drawn(rt)
        .into_iter()
        .find(|e| {
            e.key
                .as_deref()
                .is_some_and(|key| key.starts_with("chat-words-"))
        })
        .expect("a chat's message box is drawn")
}

/// Each text in sight above the status bar, whose words follow the
/// connection, and where it stands.
fn sight(rt: &Runtime<App>) -> Vec<(String, [f32; 4])> {
    let bar = rect_of(rt, "status").expect("the status bar")[1];
    drawn(rt)
        .into_iter()
        .filter(|e| e.rect[1] < bar && e.visible[2] > 0. && e.visible[3] > 0.)
        .filter_map(|e| Some((e.text?, e.rect)))
        .collect()
}

#[test]
fn every_page_stands_alone_with_the_keyboard_on_its_main_button() {
    let refused = copy_refused::REFUSED;
    for (name, page, title, first) in [
        (
            "copy-refused",
            refused,
            "CortexKit doesn’t accept this copy of Alfonso",
            Some(copy_refused::PRIMARY),
        ),
        (
            "copy-refused-newer-waits",
            refused,
            "CortexKit doesn’t accept this copy of Alfonso",
            Some(copy_refused::PRIMARY),
        ),
        (
            "copy-refused-settings",
            refused,
            "CortexKit doesn’t accept this copy of Alfonso",
            Some(copy_refused::PRIMARY),
        ),
        (
            "subconscious-connecting",
            PAGE,
            "Connecting to CortexKit",
            None,
        ),
        ("link-broke", PAGE, "Connecting to CortexKit", None),
        ("link-broke-long", PAGE, NO_LINK, Some(TRY_NOW)),
        ("subconscious-unavailable", PAGE, NO_LINK, Some(TRY_NOW)),
        (
            "no-link-not-running",
            PAGE,
            "CortexKit isn’t running",
            Some(START_BUTTON),
        ),
        (
            "no-link-starting",
            PAGE,
            "Starting CortexKit…",
            Some(CANCEL_START),
        ),
        (
            "no-link-didnt-start",
            PAGE,
            "CortexKit didn’t start",
            Some(DOCTOR_BUTTON),
        ),
        (
            "no-link-start-refused",
            PAGE,
            "CortexKit didn’t start",
            Some(DOCTOR_BUTTON),
        ),
        ("no-link-restarting", PAGE, RESTARTING, None),
        ("update-outside-restarting", PAGE, RESTARTING, None),
        (
            "restarted-soon",
            restarted::REOPENING,
            "CortexKit restarted",
            None,
        ),
    ] {
        let rt = scene(name);
        stands_alone(&rt, page, name);
        assert!(says(&rt, title), "{name}");
        assert_eq!(keyboard_at(&rt).as_deref(), first, "{name}");
        let label = keyed(&rt, page).label.unwrap_or_default();
        assert!(label.starts_with(title), "{name}: {label}");
    }
}

#[test]
fn the_start_says_nothing_for_half_a_second() {
    let start = || {
        window_starting(SIZE, |s| {
            s.model.source = Source::Live;
            *s.connection_scene = true;
            *s.data.link = Link::Connecting;
        })
    };
    let mut rt = start();
    for seconds in [0., 0.45] {
        rt.frame(seconds);
        stands_alone(&rt, PAGE, "at the start");
        assert!(drawn(&rt).iter().all(|e| e.text.is_none()), "{seconds}");
    }
    // The window wakes by itself for the words.
    let due = rt.wake_deadline().expect("a wake");
    assert!((0.45..0.55).contains(&due), "{due}");
    rt.frame(0.1);
    settle(&mut rt, 1);
    assert!(says(&rt, "Connecting to CortexKit"));

    // An ordinary start shows the workspace without a word before it.
    let mut rt = start();
    rt.frame(0.3);
    rt.update(|s, _| *s.data.link = LINKED);
    settle(&mut rt, 3);
    assert!(rect_of(&rt, "rail").is_some() && rect_of(&rt, PAGE).is_none());
}

#[test]
fn a_break_of_less_than_two_seconds_changes_nothing_above_the_status_bar() {
    let mut rt = workspace("Focus");
    // Some panes here still wait for their first answer.
    rt.update(|s, _| crate::panes::first_picture::play(s));
    settle(&mut rt, 2);
    rt.frame(0.5);
    settle(&mut rt, 2);
    let (before, checks) = (sight(&rt), rt.state.service.hint_checks);
    assert!(before.len() > 10);
    breaks(&mut rt);
    assert_eq!(sight(&rt), before);
    assert!(says(&rt, NO_LINK), "the status bar says it at once");
    rt.frame(1.9);
    assert_eq!(sight(&rt), before);
    returns(&mut rt);
    rt.frame(5.);
    settle(&mut rt, 2);
    assert_eq!(sight(&rt), before);
    assert_eq!(rt.state.service.hint_checks, checks, "`ck` was asked");
}

#[test]
fn after_a_longer_break_the_page_the_draft_and_the_dialog_come_back() {
    let mut rt = workspace("Focus");
    let field = message_box(&rt);
    click(&mut rt, field.rect);
    type_words(&mut rt, "A first draft");
    rt.update(|s, _| crate::dialog::rename_page::open(s, FIRST));
    settle(&mut rt, 3);
    type_words(&mut rt, "Harbor");
    page_comes(&mut rt);
    assert!(rect_of(&rt, SURFACE).is_none() && !says(&rt, "Harbor"));
    returns(&mut rt);
    assert!(rect_of(&rt, SURFACE).is_some() && says(&rt, "Harbor"));
    assert!(says(&rt, "A first draft"));
    // Its field has the keyboard.
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.view_of(FIRST).title(), "Harbor");
}

#[test]
fn after_a_longer_break_the_scroll_position_comes_back() {
    let mut rt = workspace("Focus");
    // Up a little, off the end the chat stands at by itself.
    let [x, y, w, _] = message_box(&rt).rect;
    let still = sight(&rt);
    rt.wheel(x + w / 2., y - 150., 300.);
    settle(&mut rt, 60);
    let before = sight(&rt);
    assert_ne!(before, still, "the chat doesn't scroll");

    page_comes(&mut rt);
    returns(&mut rt);
    settle(&mut rt, 10);
    assert_eq!(sight(&rt), before);
}

/// Rune keeps the place of every list for the page, not only of a chat, which
/// has its own memory of what was read.
#[test]
fn after_a_longer_break_every_list_stands_where_it_was_scrolled() {
    for page in ["Focus", "Fleet"] {
        let mut rt = workspace_of(page, (1280., 480.));
        let [x, y, w, h] = rect_of(&rt, "view").unwrap();
        let mut scrolled = 0;
        for at in 0..12 {
            let (across, down) = ((at % 6) as f32, (at / 6) as f32);
            let still = sight(&rt);
            // Down from a list's start, or up from the end a chat stands at.
            for way in [-60., 60.] {
                rt.wheel(x + w * (across + 0.5) / 6., y + h * (down + 0.5) / 2., way);
                settle(&mut rt, 60);
                if sight(&rt) != still {
                    scrolled += 1;
                    break;
                }
            }
        }
        let fewest = if page == "Focus" { 2 } else { 1 };
        assert!(scrolled >= fewest, "{scrolled} lists of {page} scroll");
        let before = sight(&rt);
        page_comes(&mut rt);
        returns(&mut rt);
        settle(&mut rt, 10);
        assert_eq!(sight(&rt), before, "{page}");
    }
}

/// The service can stop after `ck` was asked, or `ck` can have seen it running
/// for a moment longer. It is asked again while the page stands, so the button
/// that starts the service comes without a press.
#[test]
fn ck_is_asked_again_every_ten_seconds_while_the_page_stands() {
    let mut rt = workspace("Focus");
    quiet_motion(&mut rt);
    let asked = |rt: &Runtime<App>| rt.state.service.status_reads;
    let before = asked(&rt);
    page_comes(&mut rt);
    rt.update(|s, _| crate::source::stack::status_answered(&mut s.data, Here::Running));
    settle(&mut rt, 2);
    assert!(says(&rt, "Connecting to CortexKit"));
    assert_eq!(asked(&rt), before + 1);
    // The window wakes by itself for each question.
    for more in 2..5 {
        let began = rt.state.gate_clock;
        while asked(&rt) < before + more {
            let due = rt.wake_deadline().expect("a wake");
            rt.frame((due - rt.state.gate_clock).max(0.01));
        }
        let waited = rt.state.gate_clock - began;
        assert!((9.8..10.2).contains(&waited), "{waited}");
    }
    rt.update(|s, _| crate::source::stack::status_answered(&mut s.data, Here::NotRunning));
    settle(&mut rt, 3);
    assert!(says(&rt, "CortexKit isn’t running"));
    assert_eq!(keyboard_at(&rt).as_deref(), Some(START_BUTTON));

    returns(&mut rt);
    let asked_then = asked(&rt);
    rt.frame(30.);
    settle(&mut rt, 2);
    assert_eq!(asked(&rt), asked_then, "nobody asks while there is a link");
}

/// Nothing says at first why a connection stays away. `ck` is asked when the
/// page comes, and a page always offers a way out in the end.
#[test]
fn a_page_after_a_break_leads_on_by_what_ck_says_or_after_fifteen_seconds() {
    let mut rt = workspace("Focus");
    let checks = rt.state.service.hint_checks;
    page_comes(&mut rt);
    assert!(says(&rt, "Connecting to CortexKit") && keyboard_at(&rt).is_none());
    assert_eq!(rt.state.service.hint_checks, checks + 1);
    rt.frame(12.8);
    assert!(rect_of(&rt, TRY_NOW).is_none());
    rt.frame(0.2);
    settle(&mut rt, 2);
    assert_eq!(keyed(&rt, "no-link-reason").text.as_deref(), Some(BROKE));
    assert_eq!(keyboard_at(&rt).as_deref(), Some(TRY_NOW));
    assert!(rect_of(&rt, DOCTOR_BUTTON).is_some());
    assert_eq!(
        rt.state.service.hint_checks,
        checks + 1,
        "the files are looked at once for each break"
    );
    returns(&mut rt);
    assert!(rect_of(&rt, "rail").is_some());

    // The next break: the service is stopped.
    page_comes(&mut rt);
    assert_eq!(rt.state.service.hint_checks, checks + 2);
    rt.update(|s, _| {
        crate::source::stack::status_answered(&mut s.data, Here::StoppedByPerson);
        s.service.plays_starts = true;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);
    assert!(says(&rt, "CortexKit is stopped"));
    assert_eq!(keyboard_at(&rt).as_deref(), Some(START_BUTTON));
    let _ = crate::gate::take_authorized();
    press(&mut rt, Key::Enter);
    assert!(says(&rt, "Starting CortexKit…"));
    assert_eq!(
        crate::gate::take_authorized(),
        [alfonso_core::stack::start_operation()]
    );
    rt.update(|s, _| s.service.finish_start(&mut s.data, Started::Yes));
    returns(&mut rt);
    assert!(rect_of(&rt, "rail").is_some());
    assert_eq!(*rt.state.data.stack, Read::default());
}

#[test]
fn a_press_allowed_before_the_page_does_nothing_after_it() {
    let write = || Operation {
        kind: "test.write",
        target: "before".into(),
        choice: String::new(),
    };
    for page in [false, true] {
        let mut rt = workspace("Focus");
        rt.update(|s, _| {
            let now = crate::gate::now(s);
            *s.windows.first_mut().gate = Gate::settled(now);
            let gate = &mut s.windows.first_mut().gate;
            gate.authorize(write(), Press::Direct, now).unwrap();
        });
        breaks(&mut rt);
        rt.frame(if page { 2. } else { 1.5 });
        settle(&mut rt, 1);
        assert_eq!(rect_of(&rt, PAGE).is_some(), page);
        returns(&mut rt);
        rt.update(|s, _| assert_eq!(s.consumes(FIRST, &write()), !page));
    }
}

/// The update runs from Alfonso and restarts the service itself. Its dialog
/// stays in front with the keyboard, and shows how the update ended.
#[test]
fn the_update_dialog_stays_over_the_page_and_shows_its_end() {
    use crate::dialog::update::scenes::{RESTARTING as LINES, RUN};
    let mut rt = scene("update-restarting");
    assert!(rect_of(&rt, PAGE).is_some() && rect_of(&rt, "rail").is_none());
    let dialog = rect_of(&rt, SURFACE).expect("the update's dialog");
    assert!(says(&rt, "CortexKit restarts now."));
    let keyboard = keyboard_at(&rt);
    assert!(keyboard.is_some());
    // More of the run comes while the service is away.
    rt.update(|s, _| s.update_run.play(RUN, LINES, LINES + 2, None));
    settle(&mut rt, 3);
    assert!(rect_of(&rt, PAGE).is_some() && rect_of(&rt, SURFACE).is_some());
    returns(&mut rt);
    assert_eq!(rect_of(&rt, SURFACE).map(|r| r[0]), Some(dialog[0]));
    assert_eq!(keyboard_at(&rt), keyboard);
    rt.update(|s, _| {
        s.update_run.play(RUN, LINES + 2, usize::MAX, Some(0));
    });
    settle(&mut rt, 3);
    assert!(says(&rt, "This computer is updated"));
}

#[test]
fn two_windows_show_the_page_and_come_back() {
    let mut rt = workspace("Focus");
    crate::windows::let_tests_open_windows();
    rt.update(crate::windows::new_window);
    settle(&mut rt, 2);
    let other = rt.shared_window_keys()[0].to_owned();
    page_comes(&mut rt);
    rt.with_window(&other, |window| {
        // Its frames have a clock of their own.
        window.frame(4.);
        settle(window, 3);
        stands_alone(window, PAGE, "the second window");
    });
    returns(&mut rt);
    assert!(rect_of(&rt, "rail").is_some() && rect_of(&rt, PAGE).is_none());
    rt.with_window(&other, |window| {
        settle(window, 3);
        assert!(rect_of(window, "rail").is_some() && rect_of(window, PAGE).is_none());
    });
}

#[test]
fn changes_in_settings_wait_behind_the_page() {
    let mut rt = workspace("Focus");
    rt.update(|s, _| {
        crate::panes::settings::scene(s, crate::panes::settings::Scene::Changed);
        s.model.source = Source::Live;
        *s.data.link = LINKED;
    });
    settle(&mut rt, 5);
    assert!(rect_of(&rt, "settings-review-edits").is_some());
    let edits = |s: &App| {
        let drafts = s.data.settings.drafts.values();
        drafts.filter(|draft| draft.has_edits()).count()
    };
    let before = (edits(&rt.state), sight(&rt));
    assert!(before.0 > 0);
    page_comes(&mut rt);
    returns(&mut rt);
    settle(&mut rt, 5);
    assert_eq!((edits(&rt.state), sight(&rt)), before);
}

/// "Restart Alfonso?" belongs to the page that opens it. The workspace's own
/// dialog waits under it and isn't lost.
#[test]
fn the_restarts_question_over_the_page_keeps_the_dialog_the_page_hides() {
    let mut rt = workspace("Focus");
    rt.update(|s, _| crate::dialog::rename_page::open(s, FIRST));
    settle(&mut rt, 3);
    type_words(&mut rt, "Harbor");
    rt.update(|s, _| {
        let page = s.view_of(FIRST).id.clone();
        crate::panes::settings::restart_page(s);
        s.show_view(&page);
        *s.data.copy_refused = Some(Refusal::read(""));
    });
    settle(&mut rt, 5);
    stands_alone(&rt, copy_refused::REFUSED, "refused");
    assert!(rect_of(&rt, SURFACE).is_none());
    press(&mut rt, Key::Enter);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::RestartAlfonso(_))
    ));
    assert!(rect_of(&rt, SURFACE).is_some() && !says(&rt, "Harbor"));
    press(&mut rt, Key::Escape);
    assert_eq!(
        keyboard_at(&rt).as_deref(),
        Some(copy_refused::PRIMARY),
        "back to the button that opened it"
    );
    rt.update(|s, _| *s.data.copy_refused = None);
    settle(&mut rt, 3);
    assert!(rect_of(&rt, SURFACE).is_some() && says(&rt, "Harbor"));
}

/// A service that stops while it checks this copy never says what it found.
/// The page that waits for it has nothing to press.
#[test]
fn a_lost_connection_comes_before_the_page_for_a_copy_still_being_checked() {
    let mut rt = workspace("Fleet");
    rt.update(|s, _| *s.data.copy_still_checking = true);
    settle(&mut rt, 3);
    let checking = crate::module_health::copy_refused::STILL_CHECKING;
    stands_alone(&rt, checking, "while the service checks");
    // Only panes are kept for the first moment of a break.
    breaks(&mut rt);
    stands_alone(&rt, PAGE, "after a break");
    returns(&mut rt);
    stands_alone(&rt, checking, "as the connection is back");
}
