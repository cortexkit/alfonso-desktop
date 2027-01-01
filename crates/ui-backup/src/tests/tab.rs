//! Tab reaches every button of the place that isn't in a row of its lists, in
//! the order drawn. Nothing here puts the keyboard on one of them itself.

use super::*;

pub(super) fn press(rt: &mut Runtime<App>, key: Key) -> String {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 4);
    keyboard_at(rt).expect("something holds the keyboard")
}

/// The keyboard on the page's pane, as a click on its bare space puts it.
pub(super) fn enter(rt: &mut Runtime<App>) -> String {
    let pane = pane_key(pane(rt));
    let to = pane.clone();
    rt.update(move |_, tx| tx.focus(to, false));
    settle(rt, 2);
    pane
}

/// The buttons and fields drawn outside the lists' rows, from the top.
fn drawn(rt: &Runtime<App>) -> Vec<String> {
    let page = format!("backup-{}", pane(rt));
    let in_a_row = |id: &str| {
        ["point:", "entry:", "button:restore:"]
            .iter()
            .any(|row| id.starts_with(row))
    };
    rt.elements()
        .into_iter()
        .filter(|e| e.path.contains(&page) && e.focusable && !e.disabled && !e.exiting)
        .filter(|e| !e.test_id.as_deref().is_some_and(in_a_row))
        .filter_map(|e| e.key)
        // The arrows go through a choice of several, which is one stop.
        .filter(|key| !key.starts_with("segment") || key == "segment0")
        .collect()
}

#[test]
fn tab_reaches_every_button_of_the_place_and_of_its_boxes() {
    type Show = fn(&mut App, &str);
    let shown: [(Show, &[&str]); 6] = [
        (
            scenes::story,
            &[
                "rest",
                "paused",
                "opened",
                "folder",
                "running",
                "done",
                "done-damaged",
                "export-failed",
            ],
        ),
        (
            scenes::more,
            &[
                "delete-confirm",
                "delete-declined",
                "export",
                "limit",
                "limit-refused",
                "older",
                "older-preview",
                "older-nothing",
                "older-sending",
                "older-unread",
            ],
        ),
        (scenes::recovery, &["ready", "moving", "none"]),
        (scenes::removal, &["rest", "checking"]),
        (|s, _| scenes::removed_all(s), &["removed-all"]),
        // Each has Set up… between the words and the button pressed again.
        (
            scenes::cannot_ask,
            &[
                "pause", "cancel", "delete", "older", "export", "limit", "move", "remove",
            ],
        ),
    ];
    for (show, states) in shown {
        for state in states {
            let mut rt = window_of((1400., 900.));
            rt.update(move |s, _| show(s, state));
            until(&mut rt, |rt| boxed(rt, "head").is_some());
            settle(&mut rt, 4);
            let expected = drawn(&rt);
            assert!(!expected.is_empty(), "{state}");
            let pane = enter(&mut rt);
            assert!(shows(&rt, "Reach the buttons"), "{state}: named in the bar");
            let mut reached = Vec::new();
            loop {
                let key = press(&mut rt, Key::Tab);
                if key == pane {
                    break;
                }
                reached.push(key);
                assert!(reached.len() <= expected.len(), "{state}: {reached:?}");
            }
            assert_eq!(reached, expected, "{state}");
        }
    }
}

#[test]
fn recovery_explanation_is_reachable_and_opens_from_the_keyboard() {
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| scenes::recovery(s, "ready"));
    until(&mut rt, |rt| boxed(rt, "head").is_some());
    settle(&mut rt, 4);
    let sign = format!("backup-{}-recovery-about-sign", pane(&rt));
    enter(&mut rt);
    for _ in 0..12 {
        if press(&mut rt, Key::Tab) == sign {
            break;
        }
    }
    assert_eq!(keyboard_at(&rt), Some(sign));
    press(&mut rt, Key::Enter);
    until(&mut rt, |rt| shows(rt, rules::recovery::READY_DETAILS));
    press(&mut rt, Key::Escape);
    until(&mut rt, |rt| !shows(rt, rules::recovery::READY_DETAILS));
}

/// Without a mouse: Export… opens its box, whose own button comes after it,
/// and an arrow takes the keyboard back to the rows.
#[test]
fn a_restore_point_is_exported_with_the_keyboard_alone() {
    let mut rt = scene("opened");
    let rows = enter(&mut rt);
    let pane = pane(&rt);
    let export = boxes::export_key(pane);
    let to = |rt: &mut Runtime<App>, control: &str| {
        for _ in 0..12 {
            if press(rt, Key::Tab) == control {
                return;
            }
        }
        panic!("Tab never reached {control}");
    };
    to(&mut rt, &export);
    press(&mut rt, Key::Enter);
    until(&mut rt, |rt| boxed(rt, "export-box").is_some());
    to(&mut rt, &format!("backup-{pane}-export-confirm"));
    assert_eq!(press(&mut rt, Key::Escape), export, "Esc closes the box");
    until(&mut rt, |rt| boxed(rt, "export-box").is_none());
    assert_eq!(press(&mut rt, Key::Down), rows);
}
