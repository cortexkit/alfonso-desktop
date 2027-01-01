use super::*;
use crate::holder::pane_key;
use crate::screen_tests::{click, keyboard_at, recessed, rect_of, settle, top_of, window_of};
use alfonso_core::model::Source;
use alfonso_core::wire::snapshot::Update;
use rune::Runtime;

pub(super) fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

pub(in crate::panes) fn button(rt: &Runtime<App>, label: &str) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .find(|e| e.role == "button" && e.label.as_deref() == Some(label) && !e.exiting)
        .map(|e| e.rect)
}

#[test]
fn the_room_list_draws_pinned_sections_and_its_read_count_in_both_forms() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        crate::live_rooms_readings(s);
        crate::pane_alone(s, Component::RoomList);
    });
    settle(&mut rt, 3);
    let y = |words| top_of(&rt, words).unwrap_or_else(|| panic!("missing {words}"));
    assert!(y("CHANNELS · 4") < y("Release planning"));
    assert!(y("Release planning") < y("Fleet with agents"));
    assert!(y("Fleet with agents") < y("ENDED · 1"));
    y("@ 3");
    assert!(button(&rt, "New room").is_some());
    assert!(rect_of(&rt, "rooms-mentions").is_some());
    assert!(recessed(&rt, 2), "the cards sit on the recessed sheet");

    rt.set_viewport((760., 140.), 1.);
    settle(&mut rt, 3);
    assert!(top_of(&rt, "4 live · 1 with new activity").is_some());
    assert!(button(&rt, "New room").is_none());
    assert!(!recessed(&rt, 2), "the strip keeps the ordinary sheet");
}

/// A card's count of new posts sits in its detail line and must not make
/// the card taller: when the count clears, the cards below would jump.
#[test]
fn a_rooms_count_of_new_posts_leaves_its_card_the_same_height() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        crate::live_rooms_readings(s);
        crate::pane_alone(s, Component::RoomList);
    });
    settle(&mut rt, 3);
    let elements = rt.elements();
    // The card a text sits in, by the card's key in the text's path.
    let card_of = |words: &str| {
        let text = elements
            .iter()
            .find(|e| e.text.as_deref() == Some(words))
            .unwrap_or_else(|| panic!("missing {words}"));
        elements
            .iter()
            .filter(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("room-card-"))
                    && text.path.starts_with(&e.path)
            })
            .max_by_key(|e| e.path.len())
            .unwrap_or_else(|| panic!("{words} is in no card"))
            .rect
    };
    let counted = card_of("@ 3");
    // The shortest other card: one line of title and a detail line with no
    // count, which the card with the count must match.
    let plain = elements
        .iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|key| key.starts_with("room-card-"))
                && e.rect != counted
        })
        .map(|e| e.rect[3])
        .fold(f32::INFINITY, f32::min);
    assert!(
        (counted[3] - plain).abs() < 0.01,
        "a card with a count is {} tall, one without {plain}",
        counted[3]
    );
}

#[test]
fn the_room_list_keeps_its_pick_and_only_steps_into_ended_rooms_when_open() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, tx| {
        crate::live_rooms_readings(s);
        crate::pane_alone(s, Component::RoomList);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    let picked = |rt: &Runtime<App>| {
        rt.state
            .windows
            .first()
            .panes
            .room_list
            .held()
            .unwrap()
            .to_string()
    };
    assert_eq!(picked(&rt), "<invited-room-id>");
    press(&mut rt, Key::Home);
    assert_eq!(picked(&rt), "rm_read_vector_channel");
    press(&mut rt, Key::Text("j".into()));
    assert_eq!(picked(&rt), "<invited-room-id>");
    press(&mut rt, Key::Right);
    assert_eq!(picked(&rt), "<empty-room-id>");
    press(&mut rt, Key::Text("h".into()));
    assert_eq!(picked(&rt), "<invited-room-id>");
    press(&mut rt, Key::End);
    assert_eq!(picked(&rt), "rm_foreign_lifecycle");
    press(&mut rt, Key::Text("e".into()));
    assert!(button(&rt, "Hide ended rooms").is_some());
    press(&mut rt, Key::End);
    let ended = picked(&rt);
    assert_eq!(rt.state.data.rooms.rows[&ended].state, "adjourned");
    let close = button(&rt, "Hide ended rooms").unwrap();
    click(&mut rt, close);
    assert!(button(&rt, "Show ended rooms").is_some());
    assert_eq!(picked(&rt), ended);
    let card = button(&rt, "Fleet with agents").unwrap();
    click(&mut rt, card);
    assert_eq!(picked(&rt), "<invited-room-id>");
    let new = button(&rt, "New room").unwrap();
    let view = rt.state.view_of(crate::state::FIRST).id.clone();
    click(&mut rt, new);
    press(&mut rt, Key::Text("n".into()));
    assert_eq!(rt.state.view_of(crate::state::FIRST).id, view);
    assert_eq!(picked(&rt), "<invited-room-id>");
}

#[test]
fn the_room_list_distinguishes_its_first_failure_from_unread_and_empty() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        crate::pane_alone(s, Component::RoomList);
        s.model.source = Source::Live;
    });
    settle(&mut rt, 3);
    const REASON: &str = "Agent Coordination didn’t answer in time.";
    assert!(top_of(&rt, "Reading…").is_some());
    rt.update(|s, _| s.data.apply_rooms(Update::Failed(REASON.into())));
    rt.frame(0.);
    assert!(top_of(&rt, REASON).is_some());
    assert!(top_of(&rt, "No rooms yet").is_none());
    rt.update(|s, _| {
        s.data.apply_rooms(Update::All {
            rows: Vec::new(),
            at: None,
        })
    });
    rt.frame(0.);
    assert!(top_of(&rt, "No rooms yet").is_some());
    assert!(top_of(&rt, REASON).is_none());
}

/// The Rooms page with no room yet, the keyboard on its list's pane as Tab
/// brings it there. Also gives the pane.
fn empty_page() -> (Runtime<App>, u64) {
    let mut rt = window_of((1280., 820.));
    rt.update(|s, _| {
        crate::live_rooms_readings(s);
        s.data.rooms.rows.clear();
        s.show_view_keyed("Rooms");
    });
    settle(&mut rt, 4);
    assert!(top_of(&rt, "No rooms yet").is_some());
    let panes = rt.state.view_of(crate::state::FIRST).root.panes();
    let (list, _) = *panes
        .iter()
        .find(|(_, shown)| *shown == Component::RoomList)
        .unwrap();
    for _ in 0..panes.len() {
        if keyboard_at(&rt) != Some(pane_key(list)) {
            press(&mut rt, Key::Tab);
            settle(&mut rt, 2);
        }
    }
    assert_eq!(keyboard_at(&rt), Some(pane_key(list)));
    (rt, list)
}

fn asks_for_a_new_room(rt: &Runtime<App>) -> bool {
    matches!(
        *rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::NewRoom(_))
    )
}

#[test]
fn an_empty_rooms_page_makes_a_room_by_its_letter() {
    let (mut rt, _) = empty_page();
    press(&mut rt, Key::Text("n".into()));
    assert!(asks_for_a_new_room(&rt));
}

/// The button is the first control Tab reaches in the list's pane, before the
/// next pane, also with no room to list.
#[test]
fn tab_reaches_new_room_on_an_empty_page_and_return_presses_it() {
    let (mut rt, list) = empty_page();
    press(&mut rt, Key::Tab);
    settle(&mut rt, 2);
    assert_eq!(keyboard_at(&rt), Some(new_room_key(list)));
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert!(asks_for_a_new_room(&rt));
    press(&mut rt, Key::Escape);
    settle(&mut rt, 4);
    assert_eq!(keyboard_at(&rt), Some(new_room_key(list)));
    press(&mut rt, Key::Tab);
    settle(&mut rt, 2);
    let next = keyboard_at(&rt).unwrap();
    assert!(
        next.starts_with("pane-") && next != pane_key(list),
        "{next}"
    );
}

mod search;
