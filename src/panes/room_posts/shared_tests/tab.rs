//! Tab reaches what a shared room's status lines offer, in the pane that
//! draws it and in the order drawn, before it goes on to the next pane.
//! Nothing here puts the keyboard on one of these controls itself.

use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::json;

use super::{ROOM, count, no_call, vector, window, window_in};
use crate::holder::pane_key;
use crate::panes::room_posts::shared::stops;
use crate::screen_tests::{keyboard_at, rect_of, settle};
use crate::shared_room_scenes as scenes;
use crate::state::{App, FIRST, InWindow};
use crate::views::Component;

fn pane_of(rt: &Runtime<App>, component: Component) -> u64 {
    let panes = rt.state.view_of(FIRST).root.panes();
    let of = |(pane, shown): &(u64, Component)| (*shown == component).then_some(*pane);
    panes.iter().find_map(of).expect("the pane")
}

/// The keyboard on `component`'s pane, as a click on its bare space puts it.
fn enter(rt: &mut Runtime<App>, component: Component) -> u64 {
    let pane = pane_of(rt, component);
    rt.update(move |_, tx| tx.focus(pane_key(pane), false));
    settle(rt, 2);
    pane
}

fn tab(rt: &mut Runtime<App>, back: bool) -> String {
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods {
            shift: back,
            ..Mods::default()
        },
    });
    settle(rt, 4);
    keyboard_at(rt).expect("something holds the keyboard")
}

/// Whether the control `key` is drawn inside the window.
fn in_sight(rt: &Runtime<App>, key: &str) -> bool {
    rect_of(rt, key).is_some_and(|[_, y, _, h]| y >= 0. && y + h <= 820.)
}

fn hinted(rt: &Runtime<App>) -> bool {
    count(rt, "Reach room controls") > 0
}

#[test]
fn tab_reaches_edit_and_delete_under_a_refused_post_then_leaves_the_pane() {
    let mut rt = window(scenes::rejected, no_call);
    let pane = enter(&mut rt, Component::Room);
    assert!(hinted(&rt), "the status bar names Tab for them");
    let edit = stops::edit_key("room-post", pane, "refused-post");
    let delete = stops::remove_key("room-post", pane, "refused-post");
    assert_eq!(tab(&mut rt, false), edit);
    assert_eq!(tab(&mut rt, false), delete);
    assert_eq!(tab(&mut rt, true), edit, "Shift+Tab goes back");
    assert_eq!(tab(&mut rt, false), delete);
    assert_eq!(tab(&mut rt, false), pane_key(pane), "the only pane");
}

/// The list builds only the posts near sight, so a refused post under a long
/// history isn't there to take the keyboard until the list comes to it.
#[test]
fn tab_reaches_a_refused_post_far_below_sight() {
    let mut rt = window(
        |s| {
            let mut saved = vector(scenes::REJECTED);
            let body = &mut saved["reply"]["result"];
            body["events"] = (1..=200)
                .map(|seq| {
                    json!({
                        "seq": seq, "roomId": ROOM, "kind": "post",
                        "createdAt": 1_800_000_000_000_i64 + seq * 60_000,
                        "author": { "harness": "ck-operator", "sessionId": "operator" },
                        "body": { "text": format!("Post {seq} of a long talk") }
                    })
                })
                .collect();
            body["servedSeq"] = json!(200);
            body["snapshot"]["headSeq"] = json!(200);
            scenes::read(s, &saved.to_string());
            crate::pane_alone(s, Component::Room);
        },
        no_call,
    );
    let pane = enter(&mut rt, Component::Room);
    rt.key(KeyEvent {
        key: Key::Home,
        mods: Mods::default(),
    });
    settle(&mut rt, 6);
    let edit = stops::edit_key("room-post", pane, "refused-post");
    assert!(
        rect_of(&rt, &edit).is_none(),
        "the refused post is far away"
    );
    assert_eq!(tab(&mut rt, false), edit);
    assert!(in_sight(&rt, &edit), "{:?}", rect_of(&rt, &edit));
}

#[test]
fn tab_reaches_repair_and_both_answers_to_its_question() {
    let mut rt = window(scenes::damaged, no_call);
    let pane = enter(&mut rt, Component::Room);
    let ask = stops::ask_repair_key(pane);
    assert_eq!(tab(&mut rt, false), ask);
    assert_ne!(tab(&mut rt, false), ask, "then the next pane");
    enter(&mut rt, Component::Room);
    tab(&mut rt, false);
    crate::screen_tests::physical_return(&mut rt);
    settle(&mut rt, 4);
    // Return on Repair opens the question with the keyboard on Cancel.
    let (confirm, cancel) = (
        stops::confirm_repair_key(pane),
        stops::cancel_repair_key(pane),
    );
    assert_eq!(keyboard_at(&rt), Some(cancel.clone()));
    assert_eq!(tab(&mut rt, true), confirm);
    assert_eq!(tab(&mut rt, false), cancel);
    assert_ne!(tab(&mut rt, false), cancel, "then the next pane");
}

#[test]
fn tab_reaches_dismiss_in_the_list_and_in_members() {
    let mut rt = window(scenes::creation_refused, no_call);
    let pane = enter(&mut rt, Component::RoomList);
    let refused = crate::panes::room_list::dismissals(&InWindow::new(&rt.state, FIRST), pane);
    assert!(hinted(&rt) && !refused.is_empty());
    // New room stands in the header, over the cards.
    assert_eq!(tab(&mut rt, false), format!("new-room-{pane}"));
    for id in &refused {
        let key = stops::remove_key("list-create", pane, id);
        assert_eq!(tab(&mut rt, false), key);
        assert!(in_sight(&rt, &key));
    }
    let next = tab(&mut rt, false);
    assert_ne!(next, pane_key(pane), "then the next pane");

    let mut rt = window(
        |s| {
            scenes::membership_refused(s);
            crate::pane_alone(s, Component::RoomMembers);
        },
        no_call,
    );
    let pane = enter(&mut rt, Component::RoomMembers);
    let refused = crate::panes::room_members::dismissals(&InWindow::new(&rt.state, FIRST), pane);
    assert!(hinted(&rt) && !refused.is_empty());
    for id in &refused {
        let key = stops::remove_key("member-write", pane, id);
        assert_eq!(tab(&mut rt, false), key);
        assert!(in_sight(&rt, &key));
    }
    assert_eq!(tab(&mut rt, false), pane_key(pane), "the only pane");
}

/// In a window so low that the list is one line of counts, it draws no card,
/// so there is no Dismiss for Tab to wait for.
#[test]
fn a_list_drawn_as_one_line_lets_tab_pass() {
    let mut rt = window_in((1280., 150.), scenes::creation_refused, no_call);
    let pane = enter(&mut rt, Component::RoomList);
    let drawn = rt.elements();
    let dismiss = |key: &String| key.starts_with("list-create-remove-");
    assert!(!drawn.iter().filter_map(|el| el.key.as_ref()).any(dismiss));
    let next = tab(&mut rt, false);
    assert!(
        next.starts_with("pane-") && next != pane_key(pane),
        "{next}"
    );
}

/// Members lists no refused write while a Room pane shows, which lists them
/// itself, so its Tab goes straight on and the status bar says so.
#[test]
fn members_beside_the_room_names_no_control_it_does_not_draw() {
    let mut rt = window(scenes::membership_refused, no_call);
    let room = enter(&mut rt, Component::Room);
    assert!(hinted(&rt));
    let first = tab(&mut rt, false);
    assert!(
        first.starts_with(&format!("room-write-remove-{room}-")),
        "{first}"
    );
    let members = enter(&mut rt, Component::RoomMembers);
    assert!(!hinted(&rt));
    let next = tab(&mut rt, false);
    assert!(
        next.starts_with("pane-") && next != pane_key(members),
        "{next}"
    );
}

#[test]
fn a_room_with_nothing_to_answer_keeps_tab_for_the_panes() {
    let mut rt = window(scenes::sending, no_call);
    let pane = enter(&mut rt, Component::Room);
    assert!(!hinted(&rt));
    assert_eq!(tab(&mut rt, false), pane_key(pane));
}

/// A post of this app that the service refused has one mark beside it, which
/// opens its menu.
#[test]
fn tab_reaches_the_mark_of_a_post_this_app_could_not_send() {
    let mut rt = window(
        |s| {
            crate::live_room_posts_readings(s);
            crate::pane_alone(s, Component::Room);
            let refused = alfonso_core::wire::rooms::EventFailure::Refused("Not now.".into());
            crate::panes::room_posts::scene_post(s, "Looks right to me.", Some(refused));
        },
        no_call,
    );
    let pane = enter(&mut rt, Component::Room);
    assert!(hinted(&rt));
    let mark = tab(&mut rt, false);
    assert!(mark.starts_with("room-mark-"), "{mark}");
    assert!(in_sight(&rt, &mark));
    assert_eq!(tab(&mut rt, false), pane_key(pane));
}
