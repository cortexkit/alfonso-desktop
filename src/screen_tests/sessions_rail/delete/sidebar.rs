//! The list can ask about one session while the page shows something else.

use super::*;
use crate::screen_tests::sessions_rail::chat::{
    also_listed, drawn_texts, listed, open, second_row,
};
use rune::PointerButton;

fn right_click(rt: &mut Runtime<App>, id: &str) {
    let [x, y, w, h] = element(rt, &key_of(A, id)).expect("the row").visible;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.button_down(x, y, PointerButton::Secondary);
    rt.button_up(x, y, PointerButton::Secondary);
    settle(rt, 2);
}

fn command(rt: &Runtime<App>, label: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("rail-menu-"))
                && e.label.as_deref().is_some_and(|words| {
                    words == label
                        || words
                            .strip_prefix(label)
                            .is_some_and(|reason| reason.starts_with(", "))
                })
        })
        .unwrap_or_else(|| panic!("the menu offers {label}"))
}

fn ask_from_row(rt: &mut Runtime<App>, id: &str) {
    right_click(rt, id);
    let delete = command(rt, quick_delete::DELETE_WORDS);
    assert!(!delete.disabled);
    click_key(rt, &delete.key.unwrap());
    assert!(element(rt, CONFIRM).is_some());
}

#[test]
fn sidebar_menu_opens_by_pointer_and_both_menu_keys_without_opening_the_row() {
    let (mut rig, a) = listed(Runner::ModelRunner);
    let row = key_of(A, ROW);
    let view = shown(&rig);
    right_click(&mut rig.rt, ROW);
    assert!(element(&rig.rt, crate::menu::SURFACE).is_some());
    assert!(element(&rig.rt, &row).is_some_and(|e| e.expanded == Some(true)));
    assert!(
        command(&rig.rt, "Open").rect[1] < command(&rig.rt, quick_delete::DELETE_WORDS).rect[1]
    );
    assert_eq!(shown(&rig), view);
    assert_eq!(selection(&rig), None);
    press(&mut rig.rt, Key::Escape);

    for (key, mods) in [
        (Key::ContextMenu, Mods::default()),
        (
            Key::Function(10),
            Mods {
                shift: true,
                ..Default::default()
            },
        ),
    ] {
        focus(&mut rig.rt, &row);
        rig.rt.key(KeyEvent { key, mods });
        settle(&mut rig.rt, 3);
        assert!(element(&rig.rt, crate::menu::SURFACE).is_some());
        assert_eq!(shown(&rig), view);
        press(&mut rig.rt, Key::Down);
        assert!(focused(&rig.rt).is_some_and(|key| key.starts_with("rail-menu-")));
        press(&mut rig.rt, Key::Escape);
        assert!(element(&rig.rt, crate::menu::SURFACE).is_none());
        assert_eq!(focused(&rig.rt).as_deref(), Some(row.as_str()));
    }
    assert!(sent(&a).is_empty());

    queue_chat(&a, Runner::ModelRunner, Archive::ChatV1);
    right_click(&mut rig.rt, ROW);
    let open = command(&rig.rt, "Open").key.unwrap();
    click_key(&mut rig.rt, &open);
    rig.until("Open shows the session", |rig| shown(rig).is_some());
    assert_eq!(selection(&rig), Some(row_key_of(A, ROW)));
}

#[test]
fn sidebar_delete_of_the_row_above_or_below_the_open_chat_keeps_the_page_and_moves_focus() {
    for newer in [true, false] {
        let (mut rig, a) = listed(Runner::ModelRunner);
        let mut other = second_row();
        let target = row_of("open-chat", A, "Studio", ROW);
        let at = target["last_activity_at_ms"]
            .as_i64()
            .or_else(|| target["created_at_ms"].as_i64())
            .unwrap();
        let at = at + if newer { 60_000 } else { -60_000 };
        other["created_at_ms"] = json!(at);
        other["last_activity_at_ms"] = json!(at);
        also_listed(&mut rig, &a, 1, other.clone());
        let chat = open(&mut rig, &a, "qs_b");
        let before = crate::rail::sessions::rows_in_order(&rig.rt.state, crate::state::FIRST);
        assert_eq!(before.first().unwrap().id == "qs_b", newer);
        a.take_captured();
        ask_from_row(&mut rig.rt, ROW);
        assert_eq!(shown(&rig).as_ref(), Some(&chat));
        assert!(
            drawn_texts(&rig.rt)
                .iter()
                .any(|text| text.starts_with("Last used "))
        );
        assert!(sent(&a).is_empty(), "the menu only opened the question");

        a.script.queue_reply(Archive::QuickSessions, "delete");
        a.script.set_rows(vec![other]);
        confirm(&mut rig.rt);
        let remaining = key_of(A, "qs_b");
        rig.until("the neighboring row has the keyboard", |rig| {
            !is_listed(rig) && stage(rig).is_none() && focused(&rig.rt).as_ref() == Some(&remaining)
        });
        assert_eq!(shown(&rig), Some(chat));
        assert_eq!(selection(&rig), Some(row_key_of(A, "qs_b")));
        assert_eq!(sent(&a).len(), 1);
    }
}

#[test]
fn sidebar_sheets_in_two_windows_share_the_same_delete() {
    let (mut rig, a) = listed(Runner::ModelRunner);
    crate::windows::let_tests_open_windows();
    rig.rt.update(crate::windows::new_window);
    let key = rig.rt.shared_window_keys()[0].to_owned();
    rig.rt
        .with_window(&key, |rt| {
            rt.update(|s, tx| {
                let window = s.windows.get_mut(tx.window_key());
                *window.rail_open = true;
                window.quick_sessions.sessions = true;
            });
            settle(rt, 3);
        })
        .unwrap();
    rig.until("both lists show Studio’s row", |rig| {
        rig.rows(2, A) == [ROW]
    });
    rig.rt
        .with_window(&key, |rt| {
            settle(rt, 3);
            ask_from_row(rt, ROW);
        })
        .unwrap();
    ask_from_row(&mut rig.rt, ROW);

    let answer = a.hold_next("session.delete");
    a.script.queue_reply(Archive::QuickSessions, "delete");
    confirm(&mut rig.rt);
    until_stage(&mut rig, Stage::Deleting);
    rig.rt
        .with_window(&key, |rt| {
            settle(rt, 3);
            assert!(element(rt, CONFIRM).is_some_and(|button| button.disabled));
        })
        .unwrap();
    a.script.set_rows(vec![]);
    answer.send(()).unwrap();
    rig.until("the row and the first confirmation are gone", |rig| {
        !is_listed(rig) && stage(rig).is_none()
    });
    rig.rt
        .with_window(&key, |rt| {
            settle(rt, 3);
            assert!(element(rt, CONFIRM).is_none());
        })
        .unwrap();
    assert_eq!(sent(&a).len(), 1);
}

#[test]
fn sidebar_delete_sheet_closes_when_the_row_or_its_link_goes() {
    for disconnect in [false, true] {
        let (mut rig, a) = listed(Runner::ModelRunner);
        ask_from_row(&mut rig.rt, ROW);
        assert!(shown(&rig).is_none());
        if disconnect {
            rig.link("fa", None);
        } else {
            deleted_elsewhere(&a);
        }
        rig.until("the confirmation closed", |rig| stage(rig).is_none());
        assert!(shown(&rig).is_none());
        assert!(sent(&a).is_empty());
        if disconnect {
            assert!(is_listed(&rig));
            right_click(&mut rig.rt, ROW);
            let delete = command(&rig.rt, quick_delete::DELETE_WORDS);
            assert!(delete.disabled);
            assert!(
                delete
                    .help
                    .is_some_and(|help| help.contains("can’t be reached"))
            );
        }
    }
}
