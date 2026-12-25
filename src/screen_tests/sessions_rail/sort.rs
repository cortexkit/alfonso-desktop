//! The Sessions list's sort menu: Most recent and Folder, opened from the
//! header's Sort sessions by. Picking one reorders the rows the window
//! holds; closing the menu any other way changes nothing. Neither reads
//! anything again.

use super::*;
use crate::rail::panel::{FILTER_BUTTON, PANEL};

/// The open menu's lines, top to bottom: their spoken names and roles.
fn lines(rt: &Runtime<App>) -> Vec<(String, &'static str)> {
    let mut lines: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role.starts_with("menuitem") && e.path.contains(PANEL))
        .collect();
    lines.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    lines
        .into_iter()
        .map(|e| (e.label.unwrap_or_default(), e.role))
        .collect()
}

/// The words of the list's headings, top to bottom.
fn headings(rt: &Runtime<App>) -> Vec<String> {
    let list = list(rt);
    let inside = format!("{}/", list.path);
    let rows = drawn_rows(rt);
    let mut words: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.path.starts_with(&inside)
                && e.text.is_some()
                && !rows.iter().any(|row| e.path.starts_with(&row.path))
        })
        .collect();
    words.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    words.into_iter().filter_map(|e| e.text).collect()
}

#[test]
fn folder_order_comes_from_the_menu_and_closing_it_otherwise_changes_nothing() {
    let (mut rig, a, b) = usual((1280., 800.));
    click_row(&mut rig.rt, B, "b1");
    assert_eq!(selection(&rig), Some(row_key_of(B, "b1")));
    let newest_first = [
        key_of(A, "a1"),
        key_of(B, "b1"),
        key_of(A, "same"),
        key_of(B, "same"),
    ];
    assert_eq!(drawn(&rig), newest_first);
    assert_eq!(headings(&rig.rt), ["RECENT SESSIONS"]);
    let sent = (a.script.sent(), b.script.sent());
    let projections = rig.host().projections;

    // Opened, it ticks the order shown and holds the keyboard there.
    click_key(&mut rig.rt, FILTER_BUTTON);
    assert_eq!(
        lines(&rig.rt),
        [
            ("Most recent".to_owned(), "menuitemradio"),
            ("Folder".to_owned(), "menuitemradio"),
        ]
    );
    assert_eq!(focused(&rig.rt).as_deref(), Some("rail-menu-0"));
    let menu = element(&rig.rt, PANEL).unwrap();
    assert_eq!(menu.label.as_deref(), Some("Sort sessions by"));

    // Escape, and a press outside, close it and change nothing.
    press(&mut rig.rt, Key::Escape);
    assert!(!rig.rt.state.windows.first().rail_panel.is_open());
    assert_eq!(focused(&rig.rt).as_deref(), Some(FILTER_BUTTON));
    click_key(&mut rig.rt, FILTER_BUTTON);
    press(&mut rig.rt, Key::Down);
    assert_eq!(focused(&rig.rt).as_deref(), Some("rail-menu-1"));
    click(&mut rig.rt, [900., 500., 10., 10.]);
    settle(&mut rig.rt, 2);
    assert!(!rig.rt.state.windows.first().rail_panel.is_open());
    for _ in 0..2 {
        assert_eq!(
            rig.rt.state.windows.first().quick_sessions.sort,
            crate::source::quick_sessions::Sort::MostRecent
        );
        assert_eq!(drawn(&rig), newest_first);
        assert_eq!(selection(&rig), Some(row_key_of(B, "b1")));
        assert_eq!(item_selected(&rig.rt), [key_of(B, "b1")]);
    }

    // Folder groups each computer's folder, newest first in each, and the
    // selection stays on its row wherever that row now stands.
    click_key(&mut rig.rt, FILTER_BUTTON);
    click_key(&mut rig.rt, "rail-menu-1");
    assert!(!rig.rt.state.windows.first().rail_panel.is_open());
    assert_eq!(focused(&rig.rt).as_deref(), Some(FILTER_BUTTON));
    assert_eq!(
        drawn(&rig),
        [
            key_of(A, "a1"),
            key_of(A, "same"),
            key_of(B, "b1"),
            key_of(B, "same"),
        ]
    );
    assert_eq!(headings(&rig.rt), ["DESK", "NOTES"]);
    assert_eq!(selection(&rig), Some(row_key_of(B, "b1")));
    assert_eq!(item_selected(&rig.rt), [key_of(B, "b1")]);
    // A new order is drawn from the rows the window holds: nothing is read
    // or listed again.
    rig.settle();
    assert_eq!((a.script.sent(), b.script.sent()), sent);
    assert_eq!(rig.host().projections, projections);

    // Back to Most recent by keyboard.
    click_key(&mut rig.rt, FILTER_BUTTON);
    assert_eq!(focused(&rig.rt).as_deref(), Some("rail-menu-1"));
    press(&mut rig.rt, Key::Up);
    press(&mut rig.rt, Key::Text(" ".into()));
    assert_eq!(drawn(&rig), newest_first);
    assert_eq!(item_selected(&rig.rt), [key_of(B, "b1")]);
}
