//! A person at the keyboard alone, for the tests that replay a quick
//! session's screens with no pointer: Tab from control to control, the keys
//! that send, and a key held down. A control is always reached by the keys a
//! person has, never given the keyboard by the test.

use super::*;
use crate::screen_tests::queue_physical_key;

/// Return with each of the modifiers a message box listens for, and what the
/// test calls it.
pub(super) const RETURNS: [(&str, Mods); 4] = [
    ("Return", NONE),
    (
        "Shift+Return",
        Mods {
            shift: true,
            ..NONE
        },
    ),
    ("Command+Return", COMMAND),
    ("Option+Return", Mods { alt: true, ..NONE }),
];

const NONE: Mods = Mods {
    cmd: false,
    alt: false,
    ctrl: false,
    logo: false,
    shift: false,
};

/// The window's shortcut modifier: Command on a Mac, else Control.
pub(super) const COMMAND: Mods = Mods {
    cmd: true,
    ctrl: !cfg!(target_os = "macos"),
    logo: cfg!(target_os = "macos"),
    ..NONE
};

/// `key` with `mods`, a second after whatever was pressed before it, so that
/// two presses are never taken for one double press.
pub(super) fn tap_with(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.frame(1.);
    rt.key(KeyEvent { key, mods });
    settle(rt, 4);
}

/// `key` on its own, as [`tap_with`] presses it.
pub(super) fn tap(rt: &mut Runtime<App>, key: Key) {
    tap_with(rt, key, NONE);
}

/// Shift and Tab.
pub(super) fn back_tab(rt: &mut Runtime<App>) {
    tap_with(
        rt,
        Key::Tab,
        Mods {
            shift: true,
            ..NONE
        },
    );
}

/// Takes the keyboard from everything in the window, as it is when the
/// window opens.
pub(super) fn nowhere(rt: &mut Runtime<App>) {
    rt.update(|_, tx| tx.blur());
    settle(rt, 2);
}

/// Whether the element keyed `key`, or something inside it, has the
/// keyboard. A text field's own element lies inside the one that is keyed.
pub(super) fn holds(rt: &Runtime<App>, key: &str) -> bool {
    let Some(keyed) = element(rt, key) else {
        return false;
    };
    let inside = format!("{}/", keyed.path);
    rt.elements()
        .into_iter()
        .any(|e| e.focused && !e.exiting && (e.path == keyed.path || e.path.starts_with(&inside)))
}

/// Where the keyboard is, in words for a failure.
pub(super) fn at(rt: &Runtime<App>) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .map_or_else(
            || "nowhere".to_owned(),
            |e| e.key.or(e.label).unwrap_or(e.path),
        )
}

/// More controls than Tab passes in any window here.
const ROUND: usize = 90;

/// Presses Tab, or Shift+Tab when `back`, until the control keyed `key` has
/// the keyboard.
#[track_caller]
fn walks_to(rt: &mut Runtime<App>, key: &str, back: bool) {
    let mut passed = Vec::new();
    while !holds(rt, key) {
        assert!(passed.len() < ROUND, "Tab never reached {key}: {passed:?}");
        if back {
            back_tab(rt);
        } else {
            tap(rt, Key::Tab);
        }
        passed.push(at(rt));
    }
}

/// Tab until the control keyed `key` has the keyboard.
#[track_caller]
pub(super) fn tab_to(rt: &mut Runtime<App>, key: &str) {
    walks_to(rt, key, false);
}

/// Shift+Tab until the control keyed `key` has the keyboard.
#[track_caller]
pub(super) fn back_to(rt: &mut Runtime<App>, key: &str) {
    walks_to(rt, key, true);
}

/// Goes to the control keyed `key` in a window whose message box, keyed
/// `field`, keeps Tab to itself, as a chat's does: Tab until the box has the
/// keyboard, then out of it by Escape and on by Shift+Tab.
#[track_caller]
pub(super) fn goes_to(rt: &mut Runtime<App>, key: &str, field: &str) {
    let mut passed = Vec::new();
    for back in [false, true] {
        if holds(rt, field) {
            tap(rt, Key::Escape);
        }
        while !holds(rt, key) && !holds(rt, field) && passed.len() < ROUND {
            if back {
                back_tab(rt);
            } else {
                tap(rt, Key::Tab);
            }
            passed.push(at(rt));
        }
        if holds(rt, key) {
            return;
        }
    }
    panic!("no key reached {key}: {passed:?}");
}

/// Every control Tab passes from where the keyboard is, until it comes to
/// one it passed already.
pub(super) fn round(rt: &mut Runtime<App>) -> Vec<String> {
    let mut passed: Vec<String> = Vec::new();
    loop {
        tap(rt, Key::Tab);
        let now = at(rt);
        if passed.contains(&now) || passed.len() >= ROUND {
            return passed;
        }
        passed.push(now);
    }
}

/// Return goes down and stays down for `seconds`, repeating as a keyboard
/// repeats it, and is let go.
pub(super) fn holds_return(rt: &mut Runtime<App>, seconds: f32) {
    rt.frame(1.);
    let event = KeyEvent {
        key: Key::Enter,
        mods: NONE,
    };
    queue_physical_key(rt, event.clone(), true, false);
    rt.frame(0.);
    for _ in 0..(seconds / 0.05).ceil() as usize {
        rt.frame(0.05);
        queue_physical_key(rt, event.clone(), true, true);
        rt.frame(0.);
    }
    queue_physical_key(rt, event, false, false);
    rt.frame(0.);
    settle(rt, 4);
}

/// Opens the window's command list by its own key, types `words` there, and
/// gives the words of the rows found, best first.
pub(super) fn finds_commands(rt: &mut Runtime<App>, words: &str) -> Vec<String> {
    tap_with(rt, Key::Command('k'), COMMAND);
    tap(
        rt,
        Key::Text(words.trim_end_matches('\u{2026}').to_lowercase()),
    );
    let surface = element(rt, crate::dialog::SURFACE).expect("the command list");
    let mut rows: Vec<ElementInfo> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "option" && e.path.starts_with(&surface.path))
        .collect();
    rows.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    rows.into_iter().filter_map(|e| e.label).collect()
}

/// Picks the command saying `words` from the window's command list.
#[track_caller]
pub(super) fn picks_command(rt: &mut Runtime<App>, words: &str) {
    let rows = finds_commands(rt, words);
    assert_eq!(rows.first().map(String::as_str), Some(words), "{rows:?}");
    tap(rt, Key::Enter);
    settle(rt, 4);
}
