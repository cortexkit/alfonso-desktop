//! The Fonso rail as it was: what it draws, its New and Filter and sort
//! menus, and its keys, the same while another window shows the Sessions
//! list, and the same in a window back from its own Sessions list as
//! before it went, and as in a window never offered Sessions but for the
//! list switch's two choices.

use super::*;
use crate::rail::panel::{FILTER_BUTTON, NEW_BUTTON, PANEL};

/// Every element of the rail, one line each: its key, role, spoken name
/// and help, words, place and state. The lines of the list switch's two
/// choices and what they hold start "switch".
fn drawn_rail(rt: &Runtime<App>) -> Vec<String> {
    let elements = rt.elements();
    let within = |e: &rune::ElementInfo, outer: &rune::ElementInfo| {
        e.path == outer.path || e.path.starts_with(&format!("{}/", outer.path))
    };
    let rail = elements
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("rail"))
        .expect("the rail");
    let choices: Vec<_> = elements
        .iter()
        .filter(|e| !e.exiting && [Some(SESSIONS), Some(FONSOS)].contains(&e.key.as_deref()))
        .collect();
    elements
        .iter()
        .filter(|e| !e.exiting && within(e, rail))
        .map(|e| {
            let [x, y, w, h] = e.rect;
            let part = if choices.iter().any(|choice| within(e, choice)) {
                "switch"
            } else {
                "rail"
            };
            format!(
                "{part} {:?} {} {:?} {:?} {:?} {x:.1},{y:.1} {w:.1}x{h:.1} focusable {} \
                 disabled {} selected {} focused {}",
                e.key,
                e.role,
                e.label,
                e.help,
                e.text,
                e.focusable,
                e.disabled,
                e.item_selected,
                e.focused
            )
        })
        .collect()
}

/// The open menu's lines, top to bottom: name, role and place.
fn menu_lines(rt: &Runtime<App>) -> Vec<String> {
    let mut lines: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role.starts_with("menuitem") && e.path.contains(PANEL))
        .collect();
    lines.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    lines
        .into_iter()
        .map(|e| format!("{:?} {} {:?}", e.label, e.role, e.rect))
        .collect()
}

/// The first Fonso row in the rail.
fn first_fonso(rt: &Runtime<App>) -> String {
    rt.elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.role == "option"
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("rail-") && !key.starts_with(ROW))
        })
        .and_then(|e| e.key)
        .expect("a Fonso row")
}

/// Whether a line of [`look`] is of the list switch's two choices, which a
/// window offering Sessions makes controls.
fn switch(line: &&String) -> bool {
    line.starts_with("switch ")
}

/// What window 1's rail draws, what its two menus hold and where the
/// keyboard goes in them, and where the arrows take the keyboard in its
/// Fonso list. Leaves the window as it found it, but for the keyboard.
fn look(rt: &mut Runtime<App>) -> Vec<String> {
    // The keyboard starts on the first Fonso, wherever it was before.
    let first = first_fonso(rt);
    focus(rt, &first);
    rt.pointer_leave();
    settle(rt, 4);
    let mut seen = drawn_rail(rt);
    for button in [NEW_BUTTON, FILTER_BUTTON] {
        click_key(rt, button);
        rt.pointer_leave();
        settle(rt, 2);
        seen.extend(menu_lines(rt));
        seen.push(format!("{button} opened, keyboard on {:?}", focused(rt)));
        press(rt, Key::Down);
        seen.push(format!("down to {:?}", focused(rt)));
        press(rt, Key::Escape);
        seen.push(format!("closed, keyboard on {:?}", focused(rt)));
    }
    let first = first_fonso(rt);
    focus(rt, &first);
    for key in [Key::Down, Key::Down, Key::Up, Key::End, Key::Home] {
        let name = format!("{key:?}");
        press(rt, key);
        seen.push(format!("{name} to {:?}", focused(rt)));
    }
    let window = rt.state.windows.first();
    seen.push(format!(
        "picked {:?} on page {}",
        window.focus, window.view.id
    ));
    rt.pointer_leave();
    settle(rt, 2);
    seen.extend(drawn_rail(rt));
    seen
}

/// Return on the second Fonso picks it, as it always did.
fn pick_second(rt: &mut Runtime<App>) -> Vec<String> {
    let first = first_fonso(rt);
    focus(rt, &first);
    press(rt, Key::Down);
    press(rt, Key::Enter);
    let window = rt.state.windows.first();
    let mut seen = vec![format!(
        "picked {:?} on page {}, keyboard on {:?}",
        window.focus,
        window.view.id,
        focused(rt)
    )];
    rt.pointer_leave();
    settle(rt, 2);
    seen.extend(drawn_rail(rt));
    seen
}

/// Draws frames in `rt` until `ready` holds, within a few seconds.
fn frames_until(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !ready(rt) {
        assert!(std::time::Instant::now() < deadline, "did not see {what}");
        rt.frame(0.);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    settle(rt, 10);
}

#[test]
fn the_fonso_rail_is_the_same_while_another_window_shows_sessions() {
    let mut plain = Connected::new(false, false);
    let mut busy = Connected::new(false, false);
    busy.window.rt.update(|s, _| {
        s.open_test_window("w2");
        let id = s.windows.id(Some("w2")).unwrap();
        let window = s.windows.get_mut(id);
        window.on_screen = true;
        *window.quick_sessions = WindowChoice::offered();
        window.quick_sessions.sessions = true;
    });
    frames_until(&mut busy.window.rt, "the second window's Sessions", |rt| {
        read_in(rt, 2)
    });
    assert!(busy.workshop.watching_method("session.watch"));
    assert!(!plain.workshop.watching_method("session.watch"));
    assert!(busy.rail(1).is_none(), "window 1 holds nothing");
    assert_eq!(look(&mut busy.window.rt), look(&mut plain.window.rt));
    assert_eq!(
        pick_second(&mut busy.window.rt),
        pick_second(&mut plain.window.rt)
    );
}

#[test]
fn a_window_back_from_its_sessions_has_its_fonso_rail_as_before() {
    let mut plain = Connected::new(false, false);
    let mut offered = Connected::new(true, false);
    let rt: &mut Runtime<App> = &mut offered.window.rt;
    let before = look(rt);
    click_key(rt, SESSIONS);
    frames_until(rt, "both computers' sessions", |rt| {
        read_in(rt, 1) && drawn_rows(rt).len() == 2
    });
    click_key(rt, FONSOS);
    frames_until(rt, "the list let go", |rt| rail_of(rt, 1).is_none());
    assert!(element(rt, LIST).is_none());
    assert_eq!(look(rt), before, "back from Sessions");
    // Against a window never offered Sessions, only the switch's two
    // choices differ, and only in being controls.
    let never = look(&mut plain.window.rt);
    let not_switch = |lines: &[String]| -> Vec<String> {
        lines.iter().filter(|line| !switch(line)).cloned().collect()
    };
    assert_eq!(not_switch(&before), not_switch(&never));
    assert_eq!(
        not_switch(&pick_second(&mut offered.window.rt)),
        not_switch(&pick_second(&mut plain.window.rt))
    );
}
