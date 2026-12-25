//! On every control the keyboard can reach, Return does what Space does: a
//! person who tabs to a button may press either. The view asks Rune for that
//! window-wide (`Cx::press_on_return`), but a pane or dialog that takes
//! Return for itself comes first, so each must leave it to a focused control.

use std::collections::BTreeSet;

use rune::{Key, KeyEvent, Mods, Runtime};

use super::{settle, window_of};
use crate::scene_table::picture_scenes;
use crate::state::App;

const SIZE: (f32, f32) = (1280., 800.);
/// The roles a press acts on. A row of a list has its own keys.
const ROLES: [&str; 6] = ["button", "link", "checkbox", "switch", "radio", "tab"];

/// What a person could tell apart after a press: everything drawn, and what
/// the input gate was asked for.
#[derive(PartialEq)]
struct Seen {
    drawn: Vec<String>,
    asked: Vec<alfonso_core::gate::Operation>,
}

fn seen(rt: &Runtime<App>) -> Seen {
    let drawn = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .map(|e| {
            let rect = e.rect.map(f32::round);
            // Some keys hold an id made anew for every window, or say which
            // of two equal places holds a list's rows.
            let key = e.key.as_deref().map(kind).unwrap_or_default();
            let key = key.replace("history-place-b-", "history-place-a-");
            format!(
                "{key} {} {:?} {:?} {rect:?} {}",
                e.role, e.label, e.text, e.disabled
            )
        })
        .collect();
    Seen {
        drawn,
        asked: crate::gate::take_attempted(),
    }
}

fn window(show: fn(&mut App)) -> Runtime<App> {
    let mut rt = window_of(SIZE);
    rt.set_system_reduced_motion(true);
    rt.update(move |s, _| show(s));
    settle(&mut rt, 4);
    rt
}

/// The scene after `press` on its control `key`; none when the keyboard
/// can't stand on it.
fn after(show: fn(&mut App), key: &str, press: Option<Key>) -> Option<Seen> {
    let mut rt = window(show);
    let to = key.to_owned();
    rt.update(move |_, tx| tx.focus(to, true));
    settle(&mut rt, 2);
    let stands = rt
        .elements()
        .into_iter()
        .any(|e| e.focused && e.key.as_deref() == Some(key));
    if !stands {
        return None;
    }
    crate::gate::take_attempted();
    if let Some(key) = press {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
    }
    settle(&mut rt, 4);
    Some(seen(&rt))
}

/// A key without the ids in it, so one control of a kind is enough.
fn kind(key: &str) -> String {
    let mut kind = String::new();
    for part in key.split(['-', '/', ':', '_', '.', ' ']) {
        // A run of hexadecimal letters is a piece of an id too.
        let hex = part.len() > 2 && part.chars().all(|c| c.is_ascii_hexdigit());
        let id = hex || part.len() > 20 || part.chars().any(|c| c.is_ascii_digit());
        kind.push_str(if id { "#" } else { part });
        kind.push('-');
    }
    kind
}

/// Rows with keys of their own: Return opens one, and Space means something
/// else there.
fn has_its_own_keys(key: &str) -> bool {
    // Space picks a memory.
    key.starts_with("mc-memory-")
        // A space is part of the folder name being typed.
        || key.starts_with("projects-browse-row-")
        || key.starts_with("details-browse-row-")
        // Return answers setup's question with the choice, as its foot says.
        || key.starts_with("setup-choice-")
        // Return opens the step the arrows picked.
        || key.starts_with("step-log-head-")
}

/// What only one of two drawings of one press holds, the first few of each,
/// and what each asked the gate for.
fn difference(one: &Seen, other: &Seen) -> String {
    let only = |these: &Seen, those: &Seen| -> Vec<String> {
        let those: BTreeSet<&String> = those.drawn.iter().collect();
        let mut only: Vec<String> = these
            .drawn
            .iter()
            .filter(|drawn| !those.contains(drawn))
            .cloned()
            .collect();
        only.truncate(5);
        only
    };
    format!(
        "\n  only one: {:#?}\n  only the other: {:#?}\n  asked {:?} and {:?}",
        only(one, other),
        only(other, one),
        one.asked,
        other.asked
    )
}

/// A dialog's × gets the keyboard when the button being pressed turns off. It
/// ignores Return and Space after a press of another control there, however
/// often and however late they come, until a key moves the keyboard, and for
/// as long as its ring doesn't show. After the press that opened the dialog
/// it ignores them for half a second.
#[test]
fn a_dialogs_cross_ignores_a_press_meant_for_another_control() {
    use crate::dialog::CLOSE_BUTTON;

    fn press(rt: &mut Runtime<App>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(rt, 4);
    }
    fn stand(rt: &mut Runtime<App>, on: &str, ring: bool) {
        let on = on.to_owned();
        rt.update(move |_, tx| tx.focus(on, ring));
        settle(rt, 2);
    }
    let shown = |rt: &Runtime<App>| rt.state.windows.first().dialog.is_some();
    let &(_, show) = picture_scenes()
        .iter()
        .find(|(name, _)| *name == "stop-all-dialog")
        .expect("Stop everything has a scene");
    // Held to act, so a tap of it changes nothing.
    let other = crate::dialog::stop_everything::BUTTON;
    for second in [Key::Enter, Key::Text(" ".into())] {
        let mut rt = window(show);
        stand(&mut rt, other, true);
        press(&mut rt, Key::Enter);
        for _ in 0..2 {
            stand(&mut rt, CLOSE_BUTTON, true);
            press(&mut rt, second.clone());
            assert!(shown(&rt), "a press meant for the button closed the dialog");
            rt.frame(5.);
        }

        // The press opened this dialog: only a quick second one is held back.
        let mut rt = window(show);
        stand(&mut rt, other, true);
        press(&mut rt, Key::Enter);
        rt.update(|s, _| s.windows.first_mut().departures += 1);
        for _ in 0..2 {
            stand(&mut rt, CLOSE_BUTTON, true);
            press(&mut rt, second.clone());
            assert!(shown(&rt), "a quick press closed the new dialog");
        }
        rt.frame(0.6);
        press(&mut rt, second.clone());
        assert!(!shown(&rt), "the × closes the new dialog later");

        let mut rt = window(show);
        stand(&mut rt, other, true);
        press(&mut rt, Key::Enter);
        press(&mut rt, Key::Tab);
        stand(&mut rt, CLOSE_BUTTON, true);
        press(&mut rt, second.clone());
        assert!(!shown(&rt), "Tab ends the wait");

        let mut rt = window(show);
        stand(&mut rt, CLOSE_BUTTON, false);
        press(&mut rt, second);
        assert!(shown(&rt), "no ring showed where the keyboard was");
    }
}

/// How many tests share the scenes, so that they run side by side.
const PARTS: usize = 8;

/// Every `PARTS`th scene from `part` on.
fn sweep(part: usize) {
    let (mut kinds, mut wrong) = (BTreeSet::new(), Vec::new());
    let (mut pressed, mut still, mut unsteady) = (0, Vec::new(), Vec::new());
    for &(name, show) in picture_scenes().iter().skip(part).step_by(PARTS) {
        let controls: Vec<String> = window(show)
            .elements()
            .into_iter()
            .filter(|e| e.focusable && !e.disabled && !e.inert && !e.exiting)
            .filter(|e| ROLES.contains(&e.role))
            .filter_map(|e| e.key)
            .collect();
        for key in controls {
            if has_its_own_keys(&key) || !kinds.insert(kind(&key)) {
                continue;
            }
            let space = || after(show, &key, Some(Key::Text(" ".into())));
            let (Some(rest), Some(first), Some(second)) =
                (after(show, &key, None), space(), space())
            else {
                continue;
            };
            if first != second {
                unsteady.push(format!("{name}: {key}: {}", difference(&first, &second)));
                continue;
            }
            let entered = after(show, &key, Some(Key::Enter)).expect("it was reached before");
            if first == rest {
                still.push(format!("{name}: {key}"));
            }
            pressed += 1;
            if entered != first {
                wrong.push(format!("{name}: {key}: {}", difference(&first, &entered)));
            }
        }
    }
    println!("{pressed} kinds pressed");
    println!("Space changes nothing on: {still:#?}");
    println!("not steady from run to run: {unsteady:#?}");
    assert!(pressed > 100, "the scenes hold few controls");
    assert!(wrong.is_empty(), "Return and Space differ on: {wrong:#?}");
}

macro_rules! parts {
    ($($name:ident: $part:literal,)*) => {$(
        #[test]
        #[ignore = "presses every kind of control in every scene, which takes minutes"]
        fn $name() {
            sweep($part);
        }
    )*};
}

parts! {
    return_does_what_space_does_part_0: 0,
    return_does_what_space_does_part_1: 1,
    return_does_what_space_does_part_2: 2,
    return_does_what_space_does_part_3: 3,
    return_does_what_space_does_part_4: 4,
    return_does_what_space_does_part_5: 5,
    return_does_what_space_does_part_6: 6,
    return_does_what_space_does_part_7: 7,
}
