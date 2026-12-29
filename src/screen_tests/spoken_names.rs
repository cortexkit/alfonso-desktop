//! What a screen reader hears of the window around the pages. That every button
//! and row has a name of its own is checked over the scenes of every area, in
//! `crates/program`.

use std::collections::BTreeSet;

use serde_json::Value;

use super::{settle, window_of};
use crate::test_support::tree::{children, name};

const SIZE: (f32, f32) = (1728., 1080.);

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
