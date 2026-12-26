//! What a screen reader hears. Narrator, NVDA, VoiceOver and Orca read out the
//! kind and the name of the control the person is on, and nothing of what stands
//! around it. So a button's own name says what it does and to which thing, and a
//! row says what it is.
//!
//! The tests read the accessibility tree of the scenes the app can draw, which
//! is the tree all three systems are given.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use serde_json::Value;

use super::{settle, window_of};
use crate::Scene;

mod kinds;

/// The larger of the two reference sizes, which shows the most of each scene.
const SIZE: (f32, f32) = (1728., 1080.);

/// What is wrong with an element's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Fault {
    /// A button nobody can tell the use of.
    ButtonWithoutName,
    /// A list's row that says nothing at all.
    RowWithoutWords,
    /// Buttons of one list that all sound the same.
    SameNameInList,
}

/// Faults that stay on purpose, by the start of the element's key, or of the
/// name the buttons share, each with the reason.
const EXCEPTIONS: &[(Fault, &str, &str)] = &[
    (
        Fault::SameNameInList,
        "Details of RemoveAnItemWithATitleLongEnough",
        "two tools with one title and one description, which look the same too",
    ),
    (
        Fault::SameNameInList,
        "Asked Clio",
        "a worker asked twice, and its run shows nothing more of either question",
    ),
    (
        Fault::SameNameInList,
        "Open the approval: May I download the public field chart?",
        "one question asked twice, whose two cards look the same too",
    ),
    (
        Fault::SameNameInList,
        "mini, macOS · Connected",
        "two computers with one name, whose rows look the same too until opened",
    ),
    (
        Fault::SameNameInList,
        "Read the notice: Voice and Media. The person said on the call:",
        "two notices whose lines on the page are the same too",
    ),
    (
        Fault::SameNameInList,
        "Try again: The run failed",
        "a sheet of samples shows one failure twice; no chat's own line has a button",
    ),
    (
        Fault::SameNameInList,
        "mcp.sentry.dev, added 16 Dec",
        "two sign-ins of one service added on one day, which look the same too",
    ),
];

fn role(node: &Value) -> &str {
    node["role"].as_str().unwrap_or_default()
}

fn name(node: &Value) -> &str {
    node["name"].as_str().unwrap_or_default().trim()
}

fn children(node: &Value) -> impl Iterator<Item = &Value> {
    node["children"].as_array().into_iter().flatten()
}

fn is_button(node: &Value) -> bool {
    matches!(role(node), "button" | "default-button")
}

/// A box of many things of one kind, which a person moves through row by row.
fn is_list(node: &Value) -> bool {
    matches!(
        role(node),
        "list" | "list-box" | "grid" | "table" | "tree" | "tree-grid" | "feed"
    )
}

/// Whether anything inside `node` but its controls has words to read.
fn has_words(node: &Value) -> bool {
    children(node).any(|child| !is_button(child) && ((!name(child).is_empty()) || has_words(child)))
}

/// An element as one step of a path: its role, with its name or else its key.
fn step(node: &Value) -> String {
    match (name(node), node["key"].as_str()) {
        ("", Some(key)) => format!("{} ({key})", role(node)),
        ("", None) => role(node).to_owned(),
        (name, _) => format!("{} {name:?}", role(node)),
    }
}

/// The faults of one window's tree.
#[derive(Default)]
struct Reading {
    /// Each fault with its path.
    faults: Vec<(Fault, String)>,
    /// The exceptions met, by their place in [`EXCEPTIONS`].
    excused: BTreeSet<usize>,
    path: Vec<String>,
}

impl Reading {
    fn fault(&mut self, fault: Fault, what: &str, last: String) {
        let known = EXCEPTIONS
            .iter()
            .position(|(kind, start, _)| *kind == fault && what.starts_with(start));
        if let Some(known) = known {
            self.excused.insert(known);
            return;
        }
        let mut path = self.path.join(" > ");
        path.push_str(" > ");
        path.push_str(&last);
        self.faults.push((fault, path));
    }

    /// Reads `node` and what is inside it, and returns the names of the buttons
    /// in it that stand in no fault yet.
    fn read(&mut self, node: &Value) -> Vec<String> {
        let key = node["key"].as_str().unwrap_or_default();
        if is_button(node) && name(node).is_empty() {
            self.fault(Fault::ButtonWithoutName, key, step(node));
        }
        if role(node) == "list-item" && name(node).is_empty() && !has_words(node) {
            self.fault(Fault::RowWithoutWords, key, step(node));
        }
        self.path.push(step(node));
        let mut buttons = Vec::new();
        for child in children(node) {
            buttons.extend(self.read(child));
        }
        self.path.pop();
        if is_list(node) {
            let mut times: BTreeMap<String, usize> = BTreeMap::new();
            for button in buttons {
                *times.entry(button).or_default() += 1;
            }
            for (button, times) in &times {
                if *times > 1 {
                    let last = format!("{} > {times} buttons {button:?}", step(node));
                    self.fault(Fault::SameNameInList, button, last);
                }
            }
            // One of each goes on to the list this one may stand in, so that
            // the same name in two of its rows' own lists is found there.
            buttons = times.into_keys().collect();
        }
        if is_button(node) && !name(node).is_empty() {
            buttons.push(name(node).to_owned());
        }
        buttons
    }
}

type Found = BTreeMap<(Fault, String), Vec<&'static str>>;

/// Draws each of `scenes` and gathers their faults, each with the scenes that
/// show it, and the exceptions they met.
fn read_scenes(scenes: impl Iterator<Item = &'static Scene>) -> (Found, BTreeSet<usize>) {
    let mut found = Found::new();
    let mut excused = BTreeSet::new();
    for &(scene, show) in scenes {
        let mut rt = window_of(SIZE);
        rt.update(|s, _| show(s));
        settle(&mut rt, 4);
        let mut reading = Reading::default();
        reading.read(&rt.accessibility_json());
        excused.append(&mut reading.excused);
        for fault in reading.faults {
            let shown = found.entry(fault).or_default();
            if shown.last() != Some(&scene) {
                shown.push(scene);
            }
        }
    }
    (found, excused)
}

/// Draws `scenes` and fails with every place in them where a button has no
/// name, a row of a list has neither a name nor words of its own, or two buttons
/// of one list have the same name. `all` is whether these are all the scenes
/// there are, among which each exception must still be needed.
fn check(scenes: &[&'static Scene], all: bool) {
    let started = Instant::now();
    // Each thread draws its own windows: there are too many for one.
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    let read: Vec<_> = std::thread::scope(|scope| {
        let part = |part: usize| {
            std::thread::Builder::new()
                .stack_size(16 * 1024 * 1024)
                .spawn_scoped(scope, move || {
                    read_scenes(scenes.iter().copied().skip(part).step_by(threads))
                })
                .expect("a thread for a part of the scenes")
        };
        let parts: Vec<_> = (0..threads).map(part).collect();
        parts
            .into_iter()
            .map(|part| part.join().expect("a scene failed to draw"))
            .collect()
    });
    let mut found = Found::new();
    let mut excused = BTreeSet::new();
    for (faults, mut met) in read {
        for (fault, shown) in faults {
            found.entry(fault).or_default().extend(shown);
        }
        excused.append(&mut met);
    }
    println!(
        "Read the names of {} scenes in {:.1?}",
        scenes.len(),
        started.elapsed()
    );
    let mut report: Vec<String> = found
        .iter()
        .map(|((fault, path), shown)| {
            let more = match shown.len() {
                0..=3 => String::new(),
                many => format!(" and {} more", many - 3),
            };
            let first = shown.iter().take(3).copied().collect::<Vec<_>>();
            format!("{fault:?}: {path}, in {}{more}", first.join(", "))
        })
        .collect();
    let idle = EXCEPTIONS
        .iter()
        .enumerate()
        .filter(|(at, _)| all && !excused.contains(at));
    report.extend(idle.map(|(_, (fault, start, _))| {
        format!("no scene needs the exception {fault:?} {start:?} any more")
    }));
    assert!(
        report.is_empty(),
        "{} places a screen reader can't tell:\n{}",
        report.len(),
        report.join("\n")
    );
}

/// One scene for each kind of page, dialog and state with buttons or rows of
/// its own, which draws in seconds. A new kind of page adds its scene to
/// [`kinds::KINDS`]; until then only the walk over all the scenes reads it.
#[test]
fn every_button_and_row_of_every_kind_of_page_says_what_it_is() {
    let every = crate::scene_table::picture_scenes();
    let scenes: Vec<_> = kinds::KINDS
        .iter()
        .map(|name| {
            every
                .iter()
                .find(|(scene, _)| scene == name)
                .unwrap_or_else(|| panic!("no scene is called {name}"))
        })
        .collect();
    check(&scenes, false);
}

/// The same for all the scenes there are, which takes minutes:
/// `ALFONSO_TESTS=screens cargo test --locked --bin alfonso-desktop -- --ignored
/// every_button_and_row_of_every_scene`.
#[test]
#[ignore = "draws thousands of scenes; for a nightly run"]
fn every_button_and_row_of_every_scene_says_what_it_is() {
    let every: Vec<_> = crate::scene_table::picture_scenes().iter().collect();
    check(&every, true);
}

fn find<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
    if node["key"].as_str() == Some(key) {
        return Some(node);
    }
    children(node).find_map(|child| find(child, key))
}

/// Whether a change in `node` or in anything inside it is spoken at once.
fn announces(node: &Value) -> bool {
    let states = node["states"].as_array().into_iter().flatten();
    states
        .filter_map(Value::as_str)
        .any(|state| state.starts_with("live-"))
        || children(node).any(announces)
}

/// The status bar changes with every move of the keyboard. A screen reader
/// reads it when asked, the keys as one text, and says nothing of its changes.
#[test]
fn the_status_bar_is_one_text_of_keys_and_announces_nothing() {
    let mut rt = window_of(SIZE);
    let list = {
        rt.update(|s, _| {
            crate::live_rooms_readings(s);
            s.show_view_keyed("Rooms");
        });
        settle(&mut rt, 4);
        let panes = rt.state.view_of(crate::state::FIRST).root.panes();
        let list = crate::views::Component::RoomList;
        panes
            .into_iter()
            .find(|(_, shown)| *shown == list)
            .unwrap()
            .0
    };
    rt.update(move |_, tx| tx.focus(crate::holder::pane_key(list), false));
    settle(&mut rt, 3);
    let tree = rt.accessibility_json();
    let bar = find(&tree, "status").expect("the status bar");
    assert!(!announces(bar), "{bar:#}");
    let keys = find(bar, "status-keys").expect("the keys");
    assert!(name(keys).starts_with("ROOMS: "), "{keys:#}");
    assert!(name(keys).contains("n New room, "), "{keys:#}");
    assert_eq!(children(keys).count(), 0, "{keys:#}");
}

/// A screen reader can put the focus on a place of the rail, on Commands and
/// on Notices before it presses them, and Tab passes them by where it goes from
/// control to control.
#[test]
fn the_places_take_a_screen_readers_focus_and_no_tab() {
    use rune::accesskit::Action;
    let mut rt = window_of(SIZE);
    let notices = crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == "notices")
        .expect("the notices' scene")
        .1;
    rt.update(move |s, _| {
        notices(s);
        s.show_view_keyed(alfonso_core::panes::projects::TITLE);
    });
    settle(&mut rt, 6);
    let passed = [
        "place-Rooms",
        "open-settings",
        "toggle-rail",
        "search",
        crate::notices_panel::TRIGGER,
    ];
    for key in passed {
        assert!(rt.accessibility_action(key, Action::Focus, None), "{key}");
        settle(&mut rt, 2);
        assert_eq!(super::keyboard_at(&rt).as_deref(), Some(key));
    }
    let mut reached = BTreeSet::new();
    for _ in 0..80 {
        super::press_key(&mut rt, rune::Key::Tab);
        settle(&mut rt, 1);
        reached.extend(super::keyboard_at(&rt));
    }
    assert!(reached.len() > 3, "Tab went nowhere: {reached:?}");
    assert!(
        !reached.iter().any(|key| passed.contains(&key.as_str())),
        "{reached:?}"
    );
}
