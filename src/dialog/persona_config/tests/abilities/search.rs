//! The search over an ability's long list, such as Messages' chats: it only
//! narrows the list, so Save works while the keyboard is still in it.

use rune::Mods;

use super::*;

/// A calendar picked, then the list searched: one press on Save, by a click
/// or by its keys, sends the pick once, with the keyboard in the search.
#[test]
fn save_works_while_the_keyboard_is_in_a_lists_search() {
    for keys in [false, true] {
        let (mut rt, id, calls, _, choosing) = stand_in("list.none", "choices.ungranted", "grant");
        let mut read: Value = serde_json::from_str(&choosing.borrow()).unwrap();
        read["result"]["sections"][0]["searchable"] = json!(true);
        *choosing.borrow_mut() = read.to_string();
        open_page(&mut rt);
        space(&mut rt, ability_key(CALENDAR, "check"));
        open_row(&mut rt, CALENDAR);
        wait_for(&mut rt, "Calendar's list", |rt| {
            text(rt, "Calendars it may read")
        });
        space(&mut rt, pick_key(WORK_1));
        let search = ability_key(CALENDAR, "search-calendar");
        key_on(&mut rt, search.clone(), Key::Text("Work".into()));
        assert_eq!(note(&rt).as_deref(), Some("1 change"));
        assert!(
            element(&rt, |e| e.key.as_deref() == Some(search.as_str())
                && e.focused)
            .is_some(),
            "the keyboard is in the search"
        );
        if keys {
            rt.key(KeyEvent {
                key: Key::Enter,
                mods: Mods {
                    cmd: true,
                    ..Mods::default()
                },
            });
        } else {
            crate::dialog::details::tests::press(&mut rt, SAVE);
        }
        settle(&mut rt, 10);
        assert_eq!(
            sent(&calls, Op::AbilityAccessGrant),
            [json!({
                "ability": CALENDAR,
                "agent_id": id,
                "picks": {"calendar": [WORK_1]},
                "reach_digest": DIGEST,
            })],
            "Save sent the pick once, by keys: {keys}"
        );
    }
}
