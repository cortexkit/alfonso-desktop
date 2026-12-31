use super::{click, picture};
use alfonso_desktop::state::{App, FIRST};
use alfonso_desktop::test_support::{keyboard_at, rect_of, startup};
use rune::{Key, KeyEvent, Mods, Runtime};

fn keyboard_in(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.focused && e.path.split('/').any(|part| part == key))
}

#[test]
fn a_group_with_no_fonso_can_be_removed_once_the_fleet_answers() {
    super::super::set_areas();
    let mut rt = startup::window();
    rt.update(|s, _| startup::show_stale_group(s));
    rt.frame(0.);
    let remove = "group-close-3";
    assert!(rect_of(&rt, remove).is_none());

    let place = &startup::places::CHATS;
    let mut donor = startup::recorded(place.scene);
    startup::arrive(&mut rt, |s| (place.replies[0].apply)(s, &mut donor));
    rt.frame(0.);
    let label = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(remove));
    assert_eq!(
        label.and_then(|e| e.label).as_deref(),
        Some("Remove This Fonso from this view"),
    );
    let heading = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.path.split('/').any(|part| part == "group-3")
                && e.key.as_deref() == Some("group-heading")
                && e.label.as_deref() == Some("This Fonso")
        })
        .expect("the group keeps its focus control");
    click(&mut rt, heading.rect);
    let before = rt.state.view_of(FIRST).root.groups().len();
    let button = rect_of(&rt, remove).expect("the group keeps its pointer control");
    click(&mut rt, button);
    assert_eq!(rt.state.view_of(FIRST).root.groups().len(), before - 1);
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.02);
}

#[test]
fn backup_and_computers_keep_the_pane_keyboard_target_while_opening() {
    super::super::set_areas();
    for place in [&startup::places::BACKUP, &startup::places::COMPUTERS] {
        let mut donor = startup::recorded(place.scene);
        let mut rt = startup::window();
        rt.update(|s, tx| {
            startup::prepare(s, place, &donor, false);
            s.show_view_keyed(place.view);
            tx.focus("pane-1", true);
        });
        rt.frame(0.);
        assert!(picture::body(&rt, false).is_empty(), "{}", place.name);
        assert_eq!(
            keyboard_at(&rt).as_deref(),
            Some("pane-1"),
            "{}",
            place.name
        );
        rt.frame(0.4);
        assert!(!picture::reading_slots(&rt).is_empty());
        assert_eq!(
            keyboard_at(&rt).as_deref(),
            Some("pane-1"),
            "{}",
            place.name
        );
        for reply in place.replies {
            startup::arrive(&mut rt, |s| (reply.apply)(s, &mut donor));
        }
        rt.frame(0.);
        assert!(picture::reading_slots(&rt).is_empty());
        assert_eq!(
            keyboard_at(&rt).as_deref(),
            Some("pane-1"),
            "{}",
            place.name
        );
    }
}

#[test]
fn a_chat_opened_by_key_keeps_the_first_letters_and_the_caret() {
    super::super::set_areas();
    let place = &startup::places::CHAT;
    let mut donor = startup::recorded(place.scene);
    let mut rt = startup::window();
    rt.verify_memos(rune::memo::MemoVerifyMode::STRICT);
    let mut keys = None;
    rt.update(|app, tx| {
        let (digit, before, after) = startup::another_chat(app, &donor);
        tx.focus(before, true);
        keys = Some((digit, after));
    });
    rt.frame(0.);
    let (digit, after) = keys.unwrap();
    rt.key(KeyEvent {
        key: Key::Command(digit),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    rt.frame(0.02);
    assert!(keyboard_in(&rt, &after), "focus: {:?}", keyboard_at(&rt));
    assert!(picture::body(&rt, false).is_empty());
    let first = rect_of(&rt, &after).expect("the first frame's editor");

    for letter in ["a", "b", "c"] {
        press(&mut rt, Key::Text(letter.into()));
    }
    assert_eq!(startup::target_chat_draft(&rt.state), "abc");
    press(&mut rt, Key::Left);
    let editor = rect_of(&rt, &after).expect("the first frame's editor");
    startup::arrive(&mut rt, |s| (place.replies[0].apply)(s, &mut donor));
    rt.frame(0.);
    assert!(
        !picture::body(&rt, false).is_empty(),
        "the arriving words draw at once"
    );
    assert_eq!(
        rect_of(&rt, &after),
        Some(editor),
        "the words don't move the box"
    );
    assert_eq!(rect_of(&rt, &after), Some(first));
    assert!(keyboard_in(&rt, &after));
    assert_eq!(startup::target_chat_draft(&rt.state), "abc");
    press(&mut rt, Key::Text("!".into()));
    assert_eq!(startup::target_chat_draft(&rt.state), "ab!c");
}

#[test]
fn search_shortcuts_reach_catalog_and_projects_before_the_lists_answer() {
    super::super::set_areas();
    for (place, field) in [
        ("Catalog", "catalog-1-search"),
        ("Projects & Workspaces", "projects-search-field"),
    ] {
        let mut rt = startup::window();
        rt.update(|s, tx| {
            s.show_view_keyed(place);
            tx.focus("pane-1", true);
        });
        rt.frame(0.);
        assert!(picture::body(&rt, false).is_empty());
        press(&mut rt, Key::Text("/".into()));
        assert_eq!(keyboard_at(&rt).as_deref(), Some(field), "{place}");
        assert!(picture::body(&rt, false).is_empty());
    }
}

#[test]
fn settings_find_reaches_the_toolbar_while_the_page_is_opening() {
    super::super::set_areas();
    let place = &startup::places::SAFETY;
    let donor = startup::recorded(place.scene);
    let mut rt = startup::window();
    rt.update(|s, tx| {
        startup::prepare(s, place, &donor, false);
        startup::settings_link(s);
        s.show_view_keyed(place.view);
        startup::open_settings(s, place.settings.unwrap(), tx);
        tx.focus("pane-1", true);
    });
    rt.frame(0.);
    assert!(!picture::slots(&rt, "opening-body").is_empty());
    rt.key(KeyEvent {
        key: Key::Command('f'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    rt.frame(0.02);
    assert!(
        keyboard_in(&rt, "settings-search-1"),
        "focus: {:?}",
        keyboard_at(&rt)
    );
}

#[test]
fn a_writable_room_keeps_its_box_before_the_posts_answer() {
    super::super::set_areas();
    let place = &startup::places::ROOMS;
    let mut donor = startup::recorded(place.scene);
    let mut rt = startup::window();
    rt.update(|s, tx| {
        s.show_view_keyed(place.view);
        tx.focus("pane-2", true);
    });
    rt.frame(0.);
    startup::arrive(&mut rt, |s| (place.replies[0].apply)(s, &mut donor));
    rt.frame(0.035);
    assert!(picture::body(&rt, false).is_empty());
    press(&mut rt, Key::Enter);
    let key = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key)
        .find(|key| key.starts_with("room-words-2-"))
        .expect("a writable room has a message box");
    assert!(keyboard_in(&rt, &key), "focus: {:?}", keyboard_at(&rt));
    press(&mut rt, Key::Text("a".into()));
    let before = rect_of(&rt, &key).unwrap();
    startup::arrive(&mut rt, |s| (place.replies[1].apply)(s, &mut donor));
    rt.frame(0.);
    assert_eq!(rect_of(&rt, &key), Some(before));
    assert!(keyboard_in(&rt, &key));
}
