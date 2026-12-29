//! The Skills tab of an existing Alfonso in a window. Every state of a
//! skill is drawn at each size the app may have, in a narrow window and with
//! names that run on: what each control is and is called, the order Tab
//! goes in, where Up and Down go, and that nothing is cut or out of reach.
//! Then what each control does, by the pointer, the keyboard and a screen
//! reader, and when none of them does anything. Every skill is synthetic: no
//! reply of Agent Coordination's with a skill inventory has been recorded
//! yet. Nothing leaves these windows but to a stand-in.

use alfonso_core::panes::persona_config::skills::SKILLS_CHANGED;
use rune::accesskit::Action;
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::save_route::Page;
use super::*;
use crate::dialog::persona_config::skill_scenes::{
    self as given, CHARTS, KNOTS, LETTERS, MAPS, SIGNALS, TIDES,
};
use crate::dialog::persona_config::skills::{NONE, NOT_AVAILABLE, ROWS, SOME_MISSING, skill_key};
use crate::screen_tests::{assert_put_back, click, let_pass, look, rect_of, window_of};
use crate::source::reach::fake::Recorder;

/// The smallest window the app has, a common one, and one narrower than any
/// it has, where the choices go under the words.
const SMALL: (f32, f32) = (980., 640.);
const USUAL: (f32, f32) = (1280., 800.);
const NARROW: (f32, f32) = (560., 640.);

const CHOICES: [&str; 3] = ["Off", "Search", "Pinned"];

/// What is said of one skill's row.
struct Row {
    id: &'static str,
    /// Its title and source, which its controls are called by.
    name: &'static str,
    /// The rest of what a screen reader hears where the keyboard stands on
    /// it; `{persona}` is the persona's title.
    says: &'static str,
    selected: Option<&'static str>,
    /// The choices it takes.
    offers: &'static [&'static str],
    /// Its controls that take the keyboard, in the order Tab goes to them,
    /// and what each of them beside the choices is called.
    stops: &'static [(&'static str, &'static str)],
}

/// One state of the tab.
struct State {
    name: &'static str,
    given: fn() -> Option<Value>,
    /// What the person did, once the page shows.
    then: fn(&mut Runtime<App>),
    /// The lines over the rows, or in place of them.
    lines: &'static [&'static str],
    rows: &'static [Row],
    /// What the foot says of the changes.
    note: Option<&'static str>,
}

const ALL: &[&str] = &CHOICES;

const PLAIN_LETTERS: Row = Row {
    id: LETTERS,
    name: "Lighthouse letters, This project",
    says: "Pinned.",
    selected: Some("Pinned"),
    offers: ALL,
    stops: &[
        ("reset", "Reset Lighthouse letters, This project to Search"),
        ("choices", ""),
    ],
};
const PLAIN_TIDES: Row = Row {
    id: TIDES,
    name: "Tide tables, Example Press \u{b7} Package",
    says: "Off.",
    selected: Some("Off"),
    offers: ALL,
    stops: &[
        (
            "reset",
            "Reset Tide tables, Example Press \u{b7} Package to Search",
        ),
        ("choices", ""),
    ],
};
const PLAIN_CHARTS: Row = Row {
    id: CHARTS,
    name: "Harbour charts, Shared folder",
    says: "Search. Recommended by {persona}.",
    selected: Some("Search"),
    offers: ALL,
    stops: &[
        ("choices", ""),
        ("open", "Details of Harbour charts, Shared folder"),
    ],
};
const PLAIN_KNOTS: Row = Row {
    id: KNOTS,
    name: "Knots and splices, Example Rigging \u{b7} Plugin package",
    says: "Pinned. Waiting to add the shortcut to the prompt.",
    selected: Some("Pinned"),
    offers: ALL,
    stops: &[
        (
            "reset",
            "Reset Knots and splices, Example Rigging \u{b7} Plugin package to Search",
        ),
        ("choices", ""),
    ],
};

fn nothing_then(_: &mut Runtime<App>) {}

const STATES: &[State] = &[
    State {
        name: "ordinary",
        given: || Some(given::ordinary()),
        then: nothing_then,
        lines: &[],
        rows: &[PLAIN_CHARTS, PLAIN_LETTERS, PLAIN_TIDES, PLAIN_KNOTS],
        note: None,
    },
    State {
        name: "partial",
        given: || Some(given::partial()),
        then: nothing_then,
        lines: &[
            "Skills from plugins couldn\u{2019}t be read.",
            "Some skills can\u{2019}t be shown right now.",
        ],
        rows: &[PLAIN_CHARTS, PLAIN_LETTERS, PLAIN_TIDES],
        note: None,
    },
    State {
        name: "missing inventory",
        given: || None,
        then: nothing_then,
        lines: &["Skills aren\u{2019}t available right now."],
        rows: &[],
        note: None,
    },
    State {
        name: "required and unavailable",
        given: || Some(given::fixed()),
        then: nothing_then,
        lines: &[],
        rows: &[
            Row {
                id: CHARTS,
                name: "Harbour charts, Shared folder",
                says: "Pinned. Locked. Required by {persona}. \
                       The persona can\u{2019}t work without this skill.",
                selected: Some("Pinned"),
                offers: &[],
                stops: &[],
            },
            PLAIN_LETTERS,
            Row {
                id: KNOTS,
                name: "Knots and splices, Example Rigging \u{b7} Plugin package",
                says: "Search. Locked. This choice can\u{2019}t be changed now.",
                selected: Some("Search"),
                offers: &[],
                stops: &[],
            },
            Row {
                id: MAPS,
                name: "Folding maps, Example Press \u{b7} Package",
                says: "Locked. Unavailable. This package couldn\u{2019}t be checked.",
                selected: None,
                offers: &[],
                stops: &[],
            },
        ],
        note: None,
    },
    State {
        name: "pin limit",
        given: || Some(given::over_limit()),
        then: nothing_then,
        lines: &[],
        rows: &[
            PLAIN_LETTERS,
            Row {
                id: MAPS,
                name: "Folding maps, Shared folder",
                says: "Search. Saved as Pinned. Only 8 skills can be pinned at once.",
                selected: Some("Search"),
                offers: &["Off", "Search"],
                stops: &[
                    ("action", "Use Search for Folding maps, Shared folder"),
                    ("reset", "Reset Folding maps, Shared folder to Search"),
                    ("choices", ""),
                ],
            },
            PLAIN_TIDES,
        ],
        note: None,
    },
    State {
        name: "conflict",
        given: || Some(given::conflicting()),
        then: nothing_then,
        lines: &[],
        rows: &[
            Row {
                id: SIGNALS,
                name: "Signal flags, Shared folder",
                says: "Search. Recommended by {persona}. Two older choices for this skill \
                       disagree. The stricter one is in effect.",
                selected: Some("Search"),
                offers: ALL,
                stops: &[
                    ("action", "Keep Search for Signal flags, Shared folder"),
                    ("reset", "Reset Signal flags, Shared folder to Search"),
                    ("choices", ""),
                ],
            },
            PLAIN_LETTERS,
            Row {
                id: MAPS,
                name: "Folding maps, This project",
                says: "Off. Recommended by {persona}. Two older choices for this skill \
                       disagree. The stricter one is in effect.",
                selected: Some("Off"),
                offers: ALL,
                stops: &[
                    ("action", "Keep Off for Folding maps, This project"),
                    ("reset", "Reset Folding maps, This project to Search"),
                    ("choices", ""),
                ],
            },
        ],
        note: None,
    },
    State {
        name: "pending change",
        given: || Some(given::ordinary()),
        then: |rt| pick_with_pointer(rt, CHARTS, "Pinned"),
        lines: &[],
        rows: &[
            Row {
                says: "Pinned. Recommended by {persona}.",
                selected: Some("Pinned"),
                ..PLAIN_CHARTS
            },
            PLAIN_LETTERS,
            PLAIN_TIDES,
            PLAIN_KNOTS,
        ],
        note: Some("1 change"),
    },
    State {
        name: "reset",
        given: || {
            let mut given = given::ordinary();
            let rows = given["items"].as_array_mut().unwrap();
            // The second one's default can't be picked now.
            rows[2]["default"] = json!("pinned");
            rows[2]["allowed"] = json!(["off", "search"]);
            Some(given)
        },
        then: |rt| {
            for id in [LETTERS, TIDES] {
                press_row(rt, &skill_key(id, "reset"));
            }
        },
        lines: &[],
        rows: &[
            PLAIN_CHARTS,
            Row {
                says: "Search.",
                selected: Some("Search"),
                stops: &[("choices", "")],
                ..PLAIN_LETTERS
            },
            Row {
                says: "Resets to the default, Pinned.",
                selected: None,
                offers: &["Off", "Search"],
                stops: &[("choices", "")],
                ..PLAIN_TIDES
            },
            PLAIN_KNOTS,
        ],
        note: Some("2 changes"),
    },
    State {
        name: "after a move",
        given: || Some(given::ordinary()),
        then: |rt| {
            pick_with_pointer(rt, CHARTS, "Pinned");
            rt.update(|s, _| {
                let agent = now(s).agent.clone().unwrap();
                move_away(s, &agent);
            });
            settle(rt, 4);
        },
        lines: &[],
        // The controls stay where they were and take no press.
        rows: &[
            Row {
                says: "Pinned. Recommended by {persona}.",
                selected: Some("Pinned"),
                offers: &[],
                ..PLAIN_CHARTS
            },
            Row {
                offers: &[],
                ..PLAIN_LETTERS
            },
            Row {
                offers: &[],
                ..PLAIN_TIDES
            },
            Row {
                offers: &[],
                ..PLAIN_KNOTS
            },
        ],
        // The computer the Alfonso is on now takes no change from here.
        note: Some("Workshop doesn\u{2019}t share this with this app yet."),
    },
];

/* ------------------------------------------------------ reading a window */

fn now(s: &App) -> &Opened {
    opened(s, crate::state::FIRST).expect("the page is open")
}

/// The page over `inventory` on its Skills tab, as its pictures draw it.
fn window_on(inventory: Option<Value>, size: (f32, f32), long: bool) -> Runtime<App> {
    let mut rt = window_of(size);
    show_on(&mut rt, inventory, long);
    rt
}

fn show_on(rt: &mut Runtime<App>, inventory: Option<Value>, long: bool) {
    rt.update(|s, _| {
        given::open(s, inventory, long);
    });
    settle(rt, 8);
    crate::gate::take_authorized();
}

#[test]
fn shared_skill_provenance_moves_to_the_line_over_the_rows() {
    let first = || {
        given::skill(
            CHARTS,
            "Harbour charts",
            ("shared", "Shared folder"),
            json!({"personaNeed": "recommended"}),
        )
    };
    let second = |source, need| {
        given::skill(
            LETTERS,
            "Lighthouse letters",
            source,
            json!({"personaNeed": need}),
        )
    };
    let both = window_on(
        Some(given::inventory(vec![
            first(),
            second(("shared", "Shared folder"), "recommended"),
        ])),
        USUAL,
        false,
    );
    let recommendation = format!(
        "Recommended by {}",
        now(&both.state).persona.as_deref().unwrap()
    );
    let says = |rt: &Runtime<App>, words: &str| {
        rt.elements()
            .into_iter()
            .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
    };
    assert!(says(
        &both,
        &format!("also puts a shortcut in the prompt. · Shared folder · {recommendation}")
    ));
    let check = |rt: &Runtime<App>, id, keeps_source, keeps_recommendation| {
        let row = keyed(rt, &skill_key(id, "words"));
        let visible = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.path.starts_with(&format!("{}/", row.path)))
            .filter_map(|e| e.text)
            .collect::<Vec<_>>()
            .join("\n");
        let spoken = row.label.unwrap();
        for copy in [&visible, &spoken] {
            assert_eq!(copy.contains("Shared folder"), keeps_source, "{copy}");
            assert_eq!(
                copy.contains(&recommendation),
                keeps_recommendation,
                "{copy}"
            );
        }
        if keeps_source && keeps_recommendation {
            assert!(visible.contains(&format!("Shared folder · {recommendation}")));
        }
    };
    check(&both, CHARTS, false, false);
    check(&both, LETTERS, false, false);

    for (source, need, keeps_source, keeps_recommendation) in [
        (("shared", "Shared folder"), "optional", false, true),
        (("project", "This project"), "recommended", true, false),
        (("project", "This project"), "optional", true, true),
    ] {
        let rt = window_on(
            Some(given::inventory(vec![first(), second(source, need)])),
            USUAL,
            false,
        );
        check(&rt, CHARTS, keeps_source, keeps_recommendation);
    }
}

fn keyed(rt: &Runtime<App>, key: &str) -> ElementInfo {
    element(rt, |e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} isn't drawn"))
}

/// The three choices of the skill `id`, as drawn.
fn choices(rt: &Runtime<App>, id: &str) -> Vec<ElementInfo> {
    let within = format!("{}/", keyed(rt, &skill_key(id, "choices")).path);
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "radio" && e.path.starts_with(&within))
        .collect()
}

fn labels(choices: &[ElementInfo], which: impl Fn(&ElementInfo) -> bool) -> Vec<String> {
    let which = choices.iter().filter(|choice| which(choice));
    which.map(|e| e.label.clone().expect("a name")).collect()
}

fn selected(rt: &Runtime<App>, id: &str) -> Option<String> {
    labels(&choices(rt, id), |choice| choice.item_selected).pop()
}

/// What holds the keyboard: a control's key, or for one of a skill's three
/// choices, which Rune keys alike in every row, the key of the three.
fn holder(rt: &Runtime<App>) -> String {
    let focused = element(rt, |e| e.focused).expect("something holds the keyboard");
    if focused.role != "radio" {
        return focused.key.unwrap_or_default();
    }
    let elements = rt.elements();
    let group = elements.into_iter().find(|e| {
        e.role == "radiogroup" && !e.exiting && focused.path.starts_with(&format!("{}/", e.path))
    });
    group.expect("a choice is one of three").key.unwrap()
}

fn tap(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent::from(key));
    settle(rt, 4);
}

fn space() -> Key {
    Key::Text(" ".into())
}

/// Presses the choice `word` of the skill `id` with the pointer, wherever
/// the list has to be for that.
fn pick_with_pointer(rt: &mut Runtime<App>, id: &str, word: &str) {
    reveal(rt, &skill_key(id, "choices"));
    let choice = choices(rt, id)
        .into_iter()
        .find(|choice| choice.label.as_deref() == Some(word))
        .expect("the choice");
    click(rt, choice.rect);
    settle(rt, 4);
}

fn move_away(s: &mut App, agent: &str) {
    const WORKSHOP: &str = "workshop-fingerprint";
    const BOX: &str = "0123456789abcdef0123456789abcdef";
    s.data.links.stand_in(
        &[(WORKSHOP, BOX)],
        [(WORKSHOP.to_owned(), Some(Recorder::new().link()))],
    );
    let place = crate::source::reach::tests::elsewhere(agent, BOX, "Workshop");
    s.data.places.by_agent.insert(agent.to_owned(), place);
    s.data.decide_for_test(agent);
    assert!(s.data.elsewhere(agent));
}

/// The parts of the page the list may use: its panel.
fn panel(rt: &Runtime<App>) -> [f32; 4] {
    rect_of(rt, &list_key(Tab::Skills)).expect("the Skills panel")
}

/// Whether the panel of `tab` holds a three-way choice.
fn choice_in(rt: &Runtime<App>, tab: Tab) -> bool {
    let panel = format!("{}/", keyed(rt, &list_key(tab)).path);
    element(rt, |e| e.role == "radiogroup" && e.path.starts_with(&panel)).is_some()
}

/// Asserts that every word and control drawn in the panel is whole: no text
/// is cut, and nothing reaches past the panel's sides.
fn nothing_cut(rt: &Runtime<App>, case: &str) {
    let path = format!("{}/", keyed(rt, &list_key(Tab::Skills)).path);
    let [left, _, width, _] = panel(rt);
    for e in rt.elements() {
        if e.exiting || !e.path.starts_with(&path) || e.virtual_extent {
            continue;
        }
        let what = || format!("{case}: {:?} {:?}", e.key, e.text);
        assert!(!e.text_cut, "{} is cut", what());
        assert!(
            e.rect[0] >= left - 0.5 && e.rect[0] + e.rect[2] <= left + width + 0.5,
            "{} is outside the panel: {:?}",
            what(),
            e.rect
        );
    }
}

/// Asserts that what holds the keyboard is wholly in sight.
fn in_sight(rt: &Runtime<App>, case: &str) {
    let focused = element(rt, |e| e.focused).expect("something holds the keyboard");
    let [_, top, _, height] = panel(rt);
    let [_, y, _, h] = focused.rect;
    assert!(
        y >= top - 0.5 && y + h.min(height) <= top + height + 0.5,
        "{case}: {:?} is out of sight at {y}, {h} high, in a panel at {top}, {height} high",
        focused.key
    );
}

/* ----------------------------------------------- what is drawn and heard */

/// Every state in a window `size` large, with names that run on if `long`,
/// and with Tab walked through its controls if `walk`. The states share a
/// window: before each the page of the one before it is closed, and the
/// window must then show what it did before the first. The last state moves the
/// Alfonso to another computer, which nothing puts back, so no state may
/// follow it.
fn every_state_in(size: (f32, f32), long: bool, walk: bool) {
    let mut rt = window_of(size);
    // The first page opened leaves a step to go back to, so the window is
    // looked at after one.
    show_on(&mut rt, None, long);
    close_page(&mut rt);
    let bare = look(&rt);
    for state in STATES {
        let case = format!("{} at {size:?}, long names: {long}", state.name);
        close_page(&mut rt);
        assert_put_back(&rt, &bare, &format!("before {case}"));
        let mut inventory = (state.given)();
        if long {
            inventory = inventory.map(given::lengthened);
        }
        show_on(&mut rt, inventory, long);
        (state.then)(&mut rt);
        check(&mut rt, state, size == NARROW, long, &case);
        if walk {
            walk_with_tab(&mut rt, state, size == NARROW, &case);
        }
        assert!(
            crate::gate::take_authorized().is_empty(),
            "{case}: a press was let through"
        );
    }
}

/// Closes the page without asking about what was picked in it, and moves the
/// pointer away.
fn close_page(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        tx.blur();
        *s.windows.first_mut().dialog = None;
    });
    rt.pointer_move(-1., -1.);
    let_pass(rt, 1.);
    settle(rt, 3);
}

// A row has the same controls at every size, and only a narrow window has
// others after the page, so Tab is walked once in a wide window and once in a
// narrow one.
#[test]
fn every_state_is_whole_and_in_reach_in_a_small_window() {
    every_state_in(SMALL, false, true);
}

#[test]
fn every_state_is_whole_in_a_common_window() {
    every_state_in(USUAL, false, false);
}

#[test]
fn every_state_is_whole_in_a_narrow_window() {
    every_state_in(NARROW, false, false);
}

#[test]
fn every_state_with_long_names_is_whole_in_a_small_window() {
    every_state_in(SMALL, true, false);
}

#[test]
fn every_state_with_long_names_is_whole_and_in_reach_in_a_narrow_window() {
    every_state_in(NARROW, true, true);
}

fn check(rt: &mut Runtime<App>, state: &State, narrow: bool, long: bool, case: &str) {
    assert_eq!(note(rt).as_deref(), state.note, "{case}");
    for line in state.lines {
        assert!(text(rt, line), "{case}: {line}");
    }
    let name = rt.state.agent(now(&rt.state).agent.as_deref().unwrap());
    let about = format!(
        "Off hides a skill. Search lets {} find it when needed. Pinned also puts a shortcut in \
         the prompt.",
        name.unwrap().name
    );
    assert_eq!(text(rt, &about), !state.rows.is_empty(), "{case}");

    let Some(first) = state.rows.first() else {
        assert!(!choice_in(rt, Tab::Skills), "{case}: nothing to choose");
        return;
    };
    // Down goes to every row, those with nothing to press as well.
    let words = |row: &Row| skill_key(row.id, "words");
    // The arrow keys bring a whole row into sight; the keyboard is put on the
    // first with the list at its top.
    rt.update(|_, tx| {
        tx.scroll_to_instant(list_key(Tab::Skills), 0., 0.);
        crate::ui::focus(tx, skill_key(first.id, "words"));
    });
    settle(rt, 3);
    let persona = now(&rt.state).persona.clone().expect("the persona's title");
    let mut columns = Vec::new();
    for (at, row) in state.rows.iter().enumerate() {
        if at > 0 {
            tap(rt, Key::Down);
        }
        assert_eq!(holder(rt), words(row), "{case}: Down");
        in_sight(rt, case);
        nothing_cut(rt, case);
        let head = keyed(rt, &words(row));
        assert_eq!(head.role, "group", "{case}");
        let group = keyed(rt, &skill_key(row.id, "choices"));
        assert_eq!(group.role, "radiogroup", "{case}");
        if !long {
            let says = format!("{}. {}", row.name, row.says.replace("{persona}", &persona));
            assert_eq!(head.label.as_deref(), Some(says.as_str()), "{case}");
            assert_eq!(group.label.as_deref(), Some(row.name), "{case}");
        }
        let three = choices(rt, row.id);
        assert_eq!(labels(&three, |_| true), CHOICES, "{case}: {}", row.id);
        assert_eq!(
            labels(&three, |choice| !choice.disabled),
            row.offers,
            "{case}: {}",
            row.id
        );
        assert_eq!(
            labels(&three, |choice| choice.item_selected).as_slice(),
            row.selected.as_slice(),
            "{case}: {}",
            row.id
        );
        for (part, label) in row.stops.iter().filter(|(part, _)| *part != "choices") {
            let control = keyed(rt, &skill_key(row.id, part));
            assert_eq!(control.role, "button", "{case}: {part}");
            if !long {
                assert_eq!(control.label.as_deref(), Some(*label), "{case}");
            }
        }
        // Beside the words, or under them where there is no room.
        let (words, group) = (head.rect, group.rect);
        if narrow {
            assert!(group[1] >= words[1] + words[3], "{case}: {}", row.id);
        } else {
            assert!(group[0] >= words[0] + words[2], "{case}: {}", row.id);
        }
        columns.push(group[0]);
    }
    assert!(
        columns.iter().all(|x| (x - columns[0]).abs() < 0.5),
        "{case}: the choices don't stand in one column: {columns:?}"
    );
    tap(rt, Key::Down);
    let last = state.rows.last().unwrap();
    assert_eq!(holder(rt), words(last), "{case}: past the end");
    tap(rt, Key::Home);
    assert_eq!(holder(rt), words(first), "{case}: Home");
    tap(rt, Key::Up);
    assert_eq!(holder(rt), words(first), "{case}: before the start");
    tap(rt, Key::End);
    assert_eq!(holder(rt), words(last), "{case}: End");
    assert_eq!(
        note(rt).as_deref(),
        state.note,
        "{case}: walking changes nothing"
    );
}

/// Tab goes from the tab to each control of every row in turn and then to
/// what stands after the page, and Shift with it back the same way.
fn walk_with_tab(rt: &mut Runtime<App>, state: &State, narrow: bool, case: &str) {
    // From the tab, Tab goes to each control in the order it stands on the
    // page, then to the foot.
    let expected: Vec<String> = state
        .rows
        .iter()
        .flat_map(|row| row.stops.iter().map(|(part, _)| skill_key(row.id, part)))
        .collect();
    let shows = control_of(rt, Tab::Skills);
    rt.update(move |_, tx| {
        tx.scroll_to_instant(list_key(Tab::Skills), 0., 0.);
        crate::ui::focus(tx, shows);
    });
    settle(rt, 3);
    for stop in &expected {
        tap(rt, Key::Tab);
        assert_eq!(&holder(rt), stop, "{case}: the order of Tab");
        in_sight(rt, case);
        nothing_cut(rt, case);
    }
    tap(rt, Key::Tab);
    // Then the save bar, where something waits, or what stands after the page.
    let after = if rect_of(rt, "details-discard").is_some() {
        "details-discard"
    } else if narrow {
        crate::dialog::CLOSE_BUTTON
    } else {
        "details-archive"
    };
    assert_eq!(holder(rt), after, "{case}: after the rows");
    // And back the same way.
    for stop in expected.iter().rev() {
        rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods {
                shift: true,
                ..Mods::default()
            },
        });
        settle(rt, 4);
        assert_eq!(&holder(rt), stop, "{case}: back with Shift");
    }
}

/// A read with nothing in it says there are none, which one that couldn't
/// be read never does; and why some are missing stands over the rows.
#[test]
fn no_skills_is_said_only_when_there_are_none() {
    let rt = window_on(Some(given::inventory(Vec::new())), SMALL, false);
    assert!(text(&rt, NONE) && !text(&rt, NOT_AVAILABLE));
    let rt = window_on(None, SMALL, false);
    assert!(text(&rt, NOT_AVAILABLE) && !text(&rt, NONE));

    let mut only_sources = given::partial();
    only_sources["items"] = json!([]);
    only_sources["unavailableSources"] = json!([{"reason": "Synthetic."}, {"reason": " "}]);
    let rt = window_on(Some(only_sources), SMALL, false);
    assert!(text(&rt, "Synthetic.") && text(&rt, SOME_MISSING));
    assert!(!text(&rt, NONE) && !text(&rt, NOT_AVAILABLE));

    let rt = window_on(Some(given::partial()), SMALL, false);
    let over = |line: &str| element(&rt, |e| e.text.as_deref() == Some(line)).unwrap();
    let first = keyed(&rt, &skill_key(CHARTS, "row")).rect[1];
    let source = over("Skills from plugins couldn\u{2019}t be read.").rect[1];
    let some = over(SOME_MISSING).rect[1];
    assert!(source < some && some < first, "{source}, {some}, {first}");
}

/// The arrow at a row's end shows the skill's reference just as it was
/// given, and is there only for a skill with one. No id is shown anywhere.
#[test]
fn a_rows_arrow_shows_the_whole_reference() {
    let mut rt = window_on(Some(given::ordinary()), SMALL, false);
    let whole = "github:example/harbour-skills#charts";
    let open = skill_key(CHARTS, "open");
    assert!(!text(&rt, whole));
    assert_eq!(keyed(&rt, &open).expanded, Some(false));
    press_row(&mut rt, &open);
    assert!(text(&rt, whole));
    assert_eq!(keyed(&rt, &open).expanded, Some(true));
    rt.update(|_, tx| crate::ui::focus(tx, skill_key(CHARTS, "open")));
    settle(&mut rt, 3);
    tap(&mut rt, Key::Enter);
    assert!(!text(&rt, whole));
    assert!(rect_of(&rt, &skill_key(LETTERS, "open")).is_none());
    assert_eq!(note(&rt), None);
    let shown = |e: &ElementInfo| {
        let said = [&e.text, &e.label, &e.help, &e.description];
        said.into_iter()
            .flatten()
            .any(|words| words.contains("synthetic:"))
    };
    assert!(element(&rt, shown).is_none(), "an id is shown");
}

/// The hire form's Skills tab goes on checking the persona's own skills.
#[test]
fn before_a_hire_the_personas_skills_are_checked() {
    let (mut rt, _, _) = window("configure");
    rt.update(|s, tx| {
        let read = scenes::sample("fresh");
        cover(
            s,
            Opened::preview("Synthetic hire", Some("Synthetic".into()), read),
            "back",
            tx,
        );
        pick_tab(s, Tab::Skills, tx);
    });
    settle(&mut rt, 4);
    assert!(text(&rt, rules::FROM_PERSONA));
    assert!(rect_of(&rt, ROWS).is_none());
    let check = element(&rt, |e| {
        e.role == "checkbox"
            && e.key
                .as_deref()
                .is_some_and(|key| key.starts_with("persona-config-skill-"))
    });
    assert!(check.is_some());
}

/// Another tab and back leaves a long list at the skill it was at.
#[test]
fn a_long_list_comes_back_to_the_skill_it_was_at() {
    let mut rt = window_on(Some(given::many(300)), SMALL, false);
    rt.update(|_, tx| crate::ui::focus(tx, skill_key("synthetic:0", "words")));
    settle(&mut rt, 3);
    tap(&mut rt, Key::End);
    for _ in 0..40 {
        tap(&mut rt, Key::Up);
    }
    let row = skill_key("synthetic:259", "words");
    assert_eq!(holder(&rt), row);
    let was = rect_of(&rt, &row).unwrap()[1];
    for tab in [Tab::Tools, Tab::Skills] {
        rt.update(|s, tx| pick_tab(s, tab, tx));
        settle(&mut rt, 6);
    }
    let back = rect_of(&rt, &row).expect("the skill is in sight again")[1];
    assert!((back - was).abs() < 1., "{was}, then {back}");
}

/* ------------------------------------------------------- a plugin's line */

/// A plugin whose server names its tools shows what it is for, and nothing
/// of tools to come. The page lists plugins and offers no choice for the
/// skills they bring, which are rows of the Skills page.
#[test]
fn a_plugin_whose_server_names_its_tools_says_what_it_is_for_at_every_size() {
    for size in [SMALL, USUAL, NARROW] {
        for long in [false, true] {
            let case = format!("{size:?}, a long description: {long}");
            let mut rt = window_of(size);
            rt.update(|s, _| given::plugin_from_server(s));
            let package = "@cortexkit/plugin-notion";
            let packages = &rt.state.data.cloud_catalog.packages;
            let listed = packages.iter().flatten().find(|p| p.name == package);
            let mut summary = listed.expect("the sample's package").summary.clone();
            if long {
                summary = format!("{} on and on", summary.repeat(6));
                let summary = summary.clone();
                rt.update(move |s, _| {
                    let packages = s.data.cloud_catalog.packages.as_mut().unwrap();
                    let listed = packages.iter_mut().find(|p| p.name == package);
                    listed.unwrap().summary = summary;
                });
            }
            settle(&mut rt, 8);
            let line = element(&rt, |e| {
                e.text
                    .as_deref()
                    .is_some_and(|text| text.starts_with(&summary))
            });
            let line = line.unwrap_or_else(|| panic!("{case}: its line isn't drawn"));
            if line.text_cut {
                assert!(long || size == NARROW, "{case}: cut");
                assert_eq!(line.help, line.text, "{case}: no way to read all of it");
            }
            assert!(
                element(&rt, |e| e
                    .text
                    .as_deref()
                    .is_some_and(|text| text.contains("after you connect")))
                .is_none(),
                "{case}"
            );
            assert!(
                !choice_in(&rt, Tab::Abilities),
                "{case}: a choice of a guide"
            );
            let check = keyed(&rt, &plugin_key(package, "check"));
            assert_eq!(check.role, "switch", "{case}");
            assert_eq!(check.label.as_deref(), Some("Notion"), "{case}");
            let shows = control_of(&rt, Tab::Abilities);
            rt.update(move |_, tx| crate::ui::focus(tx, shows));
            settle(&mut rt, 3);
            let mut stops = Vec::new();
            for _ in 0..5 {
                tap(&mut rt, Key::Tab);
                stops.push(holder(&rt));
            }
            let drive = "@cortexkit/plugin-drive";
            assert_eq!(
                stops,
                [
                    one_list::ADD.to_owned(),
                    plugin_key(package, "check"),
                    plugin_key(package, "more"),
                    plugin_key(drive, "check"),
                    plugin_key(drive, "more"),
                ],
                "{case}"
            );
        }
    }
}

/* ----------------------------------------------------- what a press does */

/// A way to press a control.
#[derive(Clone, Copy, Debug)]
enum By {
    Pointer,
    Keyboard,
    ScreenReader,
}

/// The page over the stand-in for the services, on `inventory`.
fn page_on(inventory: Value) -> Page {
    let mut page = Page::open();
    page.service.borrow_mut().configuration["result"]["skillInventory"] = inventory;
    let agent = page.agent.clone();
    page.rt.update(|s, tx| {
        Page::hint(s, &agent);
        pick_tab(s, Tab::Skills, tx);
    });
    page.settled();
    page
}

fn press_by(rt: &mut Runtime<App>, key: &str, by: By) {
    match by {
        By::Pointer => press_row(rt, key),
        By::Keyboard => {
            reveal(rt, key);
            let to = key.to_owned();
            rt.update(|_, tx| crate::ui::focus(tx, to));
            settle(rt, 3);
            tap(rt, Key::Enter);
        }
        By::ScreenReader => {
            assert!(rt.accessibility_action(key, Action::Click, None), "{key}");
            settle(rt, 4);
        }
    }
}

/// A control of a skill, and the choice Save sends once it was pressed.
struct Press {
    name: &'static str,
    given: fn() -> Value,
    id: &'static str,
    part: &'static str,
    delivery: &'static str,
}

const PRESSES: [Press; 4] = [
    Press {
        name: "Reset",
        given: given::ordinary,
        id: LETTERS,
        part: "reset",
        delivery: "default",
    },
    Press {
        name: "Use Search",
        given: given::over_limit,
        id: MAPS,
        part: "action",
        delivery: "search",
    },
    Press {
        name: "Keep Search",
        given: given::conflicting,
        id: SIGNALS,
        part: "action",
        delivery: "search",
    },
    Press {
        name: "Keep Off",
        given: given::conflicting,
        id: MAPS,
        part: "action",
        delivery: "off",
    },
];

/// Each control of a skill makes one change, whichever way it is pressed,
/// and Save sends that change alone, by the skill's own id. The keyboard is
/// never left on a control that went.
#[test]
fn each_control_makes_one_change_by_pointer_keyboard_and_screen_reader() {
    for Press {
        name,
        given,
        id,
        part,
        delivery,
    } in PRESSES
    {
        for by in [By::Pointer, By::Keyboard, By::ScreenReader] {
            let case = format!("{name} by {by:?}");
            let mut page = page_on(given());
            let key = skill_key(id, part);
            press_by(&mut page.rt, &key, by);
            assert_eq!(page.note().as_deref(), Some("1 change"), "{case}");
            assert!(
                rect_of(&page.rt, &key).is_none(),
                "{case}: it is still there"
            );
            if matches!(by, By::Keyboard) {
                assert_eq!(holder(&page.rt), skill_key(id, "words"), "{case}");
            }
            assert!(page.writes().is_empty(), "{case}: sent before Save");
            press(&mut page.rt, SAVE);
            page.settled();
            assert_eq!(page.writes(), ["agent.configure"], "{case}");
            assert_eq!(
                page.batches()[0]["changes"],
                json!([{"kind": "skill", "id": id, "delivery": delivery}]),
                "{case}"
            );
            assert_eq!(page.batches()[0]["skillInventoryRevision"], "synthetic-1");
            assert!(!page.open_still(), "{case}");
        }
    }
}

/// The three choices by the pointer and by the keyboard, where Left and
/// Right pick the one beside. A choice the skill doesn't offer takes no
/// press and leaves a waiting one alone, and picking what is in effect
/// where nothing else was saved is no change.
#[test]
fn the_choices_pick_what_the_skill_offers() {
    let mut page = page_on(given::over_limit());
    let rt = &mut page.rt;
    // Nothing here depends on this press: a control that shows a choice as
    // picked may not take another for it.
    pick_with_pointer(rt, MAPS, "Off");
    assert_eq!(selected(rt, MAPS).as_deref(), Some("Off"));
    assert_eq!(note(rt).as_deref(), Some("1 change"));
    assert!(text(
        rt,
        "Saved as Pinned. Only 8 skills can be pinned at once."
    ));
    pick_with_pointer(rt, MAPS, "Pinned");
    assert_eq!(selected(rt, MAPS).as_deref(), Some("Off"));
    press_row(rt, &skill_key(MAPS, "action"));
    assert_eq!(selected(rt, MAPS).as_deref(), Some("Search"));
    assert_eq!(note(rt).as_deref(), Some("1 change"));

    let mut page = page_on(given::ordinary());
    let rt = &mut page.rt;
    pick_with_pointer(rt, CHARTS, "Search");
    assert_eq!(note(rt), None, "it stands at Search already");
    rt.update(|_, tx| crate::ui::focus(tx, skill_key(CHARTS, "words")));
    settle(rt, 3);
    tap(rt, Key::Tab);
    assert_eq!(holder(rt), skill_key(CHARTS, "choices"));
    let on = element(rt, |e| e.focused).unwrap();
    assert_eq!(
        on.label.as_deref(),
        Some("Search"),
        "Tab goes to the picked one"
    );
    tap(rt, Key::Right);
    assert_eq!(selected(rt, CHARTS).as_deref(), Some("Pinned"));
    assert_eq!(note(rt).as_deref(), Some("1 change"));
    tap(rt, Key::Left);
    assert_eq!(selected(rt, CHARTS).as_deref(), Some("Search"));
    assert_eq!(note(rt), None, "back at what is in effect");
    // Up and Down leave the choices for the row before or after.
    tap(rt, Key::Down);
    assert_eq!(holder(rt), skill_key(LETTERS, "words"));
    assert_eq!(note(rt), None);
}

/// A default that can't be picked leaves none of the three selected. The
/// keyboard still comes to them, and Space picks the one it is on.
#[test]
fn with_nothing_selected_the_choices_still_take_the_keyboard() {
    let mut given = given::ordinary();
    given["items"][1]["default"] = json!("pinned");
    given["items"][1]["allowed"] = json!(["off", "search"]);
    let mut page = page_on(given);
    let rt = &mut page.rt;
    press_by(rt, &skill_key(LETTERS, "reset"), By::Keyboard);
    assert_eq!(selected(rt, LETTERS), None);
    tap(rt, Key::Tab);
    assert_eq!(holder(rt), skill_key(LETTERS, "choices"));
    let on = element(rt, |e| e.focused).unwrap();
    assert_eq!(
        on.label.as_deref(),
        Some("Off"),
        "the first that takes a press"
    );
    assert_eq!(selected(rt, LETTERS), None, "coming to it picks nothing");
    tap(rt, space());
    assert_eq!(selected(rt, LETTERS).as_deref(), Some("Off"));
}

/* ------------------------------------------------ when no press does it */

/// Every way to change what the Alfonso is made of, tried on the skill
/// `CHARTS` and on the Tools tab, with nothing drawn between.
fn try_everything(s: &mut App, tx: &mut Tx) {
    crate::dialog::persona_config::skills::pick(s, CHARTS, 0, tx);
    crate::dialog::persona_config::skills::reset(s, LETTERS, tx);
}

/// After a read that failed, the page says so over the rows, the person's
/// choice still waits, and every control of the configuration is off, on
/// the Tools tab too, until a read lands. A keyboard on one of them stays
/// there. Check again makes one read and sends nothing; then Save sends the
/// choice once.
#[test]
fn a_failed_read_keeps_the_choice_and_holds_every_control() {
    let mut page = page_on(given::ordinary());
    pick_with_pointer(&mut page.rt, CHARTS, "Pinned");
    page.rt
        .update(|_, tx| crate::ui::focus(tx, skill_key(CHARTS, "words")));
    page.settled();
    tap(&mut page.rt, Key::Tab);
    assert_eq!(holder(&page.rt), skill_key(CHARTS, "choices"));

    page.service.borrow_mut().down = true;
    let agent = page.agent.clone();
    page.rt.update(|s, _| Page::hint(s, &agent));
    page.settled();
    assert!(page.failed() && !page.save_on());
    let failed = rect_of(&page.rt, FAILED).unwrap();
    let first = rect_of(&page.rt, &skill_key(CHARTS, "row")).unwrap();
    assert!(failed[1] + failed[3] <= first[1], "it stands over the rows");
    assert_eq!(selected(&page.rt, CHARTS).as_deref(), Some("Pinned"));
    assert_eq!(page.note().as_deref(), Some("1 change"));
    assert_eq!(holder(&page.rt), skill_key(CHARTS, "choices"));
    for id in [CHARTS, LETTERS] {
        assert!(choices(&page.rt, id).iter().all(|choice| choice.disabled));
    }
    assert!(keyed(&page.rt, &skill_key(LETTERS, "reset")).disabled);
    assert!(!keyed(&page.rt, &skill_key(CHARTS, "open")).disabled);
    tap(&mut page.rt, space());
    tap(&mut page.rt, Key::Left);
    pick_with_pointer(&mut page.rt, CHARTS, "Off");
    press_row(&mut page.rt, &skill_key(LETTERS, "reset"));
    page.rt.update(try_everything);
    page.settled();
    assert_eq!(selected(&page.rt, CHARTS).as_deref(), Some("Pinned"));
    assert_eq!(page.note().as_deref(), Some("1 change"));

    show_tab(&mut page.rt, Tab::Tools);
    let read = Item::capability("code.read/v1");
    for key in [
        control_key(&shell(), "check"),
        control_key(&read, "served"),
        control_key(&read, "delivery"),
    ] {
        assert!(keyed(&page.rt, &key).disabled, "{key}");
        press_row(&mut page.rt, &key);
        assert!(page.rt.state.windows.first().menu.is_none(), "{key}");
        assert_eq!(page.note().as_deref(), Some("1 change"), "{key}");
    }
    show_tab(&mut page.rt, Tab::Flows);
    let flow = control_key(&Item::flow("phone-template"), "check");
    assert!(keyed(&page.rt, &flow).disabled);
    press_row(&mut page.rt, &flow);
    assert_eq!(page.note().as_deref(), Some("1 change"), "a flow");
    show_tab(&mut page.rt, Tab::Skills);

    let reads = page.reads();
    page.service.borrow_mut().down = false;
    press(&mut page.rt, CHECK_READ);
    page.settled();
    assert_eq!(page.reads(), reads + 1);
    assert!(page.writes().is_empty(), "Check again sends nothing");
    assert!(!page.failed() && page.save_on());
    assert!(
        choices(&page.rt, CHARTS)
            .iter()
            .all(|choice| !choice.disabled)
    );
    pick_with_pointer(&mut page.rt, TIDES, "Search");
    assert_eq!(page.note().as_deref(), Some("2 changes"));
    press(&mut page.rt, SAVE);
    page.settled();
    assert_eq!(
        page.batches()[0]["changes"],
        json!([
            {"kind": "skill", "id": CHARTS, "delivery": "pinned"},
            {"kind": "skill", "id": TIDES, "delivery": "search"},
        ])
    );
    assert_eq!(page.writes(), ["agent.configure"]);
}

/// Between something saying the Alfonso changed and the read that follows,
/// and once the Alfonso is on another computer, a press on a control still
/// drawn changes nothing. Neither does one on a tab that no longer shows.
#[test]
fn a_press_over_an_overtaken_read_or_another_computer_changes_nothing() {
    for moved in [false, true] {
        let mut page = page_on(given::ordinary());
        let agent = page.agent.clone();
        page.rt.update(|s, tx| {
            if moved {
                move_away(s, &agent);
            } else {
                Page::hint(s, &agent);
            }
            try_everything(s, tx);
            assert!(!now(s).draft.as_ref().unwrap().dirty(), "moved: {moved}");
        });
        page.settled();
        assert_eq!(page.note(), None, "moved: {moved}");
        page.rt.update(try_everything);
        page.settled();
        let expected = (!moved).then_some("2 changes");
        assert_eq!(page.note().as_deref(), expected, "moved: {moved}");
        assert!(page.writes().is_empty());
    }
    let mut page = page_on(given::ordinary());
    page.rt.update(|s, tx| {
        pick_tab(s, Tab::Tools, tx);
        try_everything(s, tx);
    });
    page.settled();
    assert_eq!(page.note(), None);
}

/// Skills read at another revision drop the choices made over the last, and
/// the foot asks the person to look again, until they choose once more.
#[test]
fn skills_read_anew_drop_the_choice_and_say_so() {
    let mut page = page_on(given::ordinary());
    pick_with_pointer(&mut page.rt, CHARTS, "Pinned");
    let mut newer = given::ordinary();
    newer["revision"] = json!("synthetic-2");
    page.service.borrow_mut().configuration["result"]["skillInventory"] = newer;
    let agent = page.agent.clone();
    page.rt.update(|s, _| Page::hint(s, &agent));
    page.settled();
    assert_eq!(page.note().as_deref(), Some(SKILLS_CHANGED));
    assert_eq!(selected(&page.rt, CHARTS).as_deref(), Some("Search"));
    assert!(!page.save_on());
    pick_with_pointer(&mut page.rt, CHARTS, "Pinned");
    assert_eq!(page.note().as_deref(), Some("1 change"));
}

/// A window a script drives takes choices into its own page and sends none.
#[test]
fn a_look_only_window_sends_no_choice() {
    let mut page = page_on(given::over_limit());
    page.rt
        .update(|s, _| s.windows.first_mut().gate.look_only());
    press_row(&mut page.rt, &skill_key(MAPS, "action"));
    assert_eq!(page.note().as_deref(), Some("1 change"));
    press(&mut page.rt, SAVE);
    page.settled();
    assert!(page.writes().is_empty());
    assert!(page.open_still());
}
