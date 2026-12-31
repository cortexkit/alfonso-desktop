//! Window presses for a room's menu, Members pane and New room form.

use alfonso_core::gate::Gate;
use alfonso_core::panes::{room::posting, rooms};
use alfonso_core::wire::{Op, request, rooms as wire};
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{Calls, actions};
use crate::dialog::Dialog;
use crate::holder::pane_key;
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use crate::state::App;
use crate::views::Component;

const ROOM: &str = "<invited-room-id>";
const CREATED: &str = "new-room";

fn window(reply: Option<Calls>) -> Runtime<App> {
    let mut rt = window_of((1280., 820.));
    // The design sample remains disconnected, with the room fixture read in
    // place of an actual room watch. A zero count won't trigger a read mark.
    rt.update(move |s, _| {
        crate::room_readings(s);
        crate::name_room_scene_alfonsos(s);
        s.data.rooms.rows.get_mut(ROOM).unwrap().unread = Some(0);
        s.show_view_keyed("Rooms");
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.room_calls = reply;
    });
    settle(&mut rt, 3);
    rt
}

fn calls(reply: impl FnMut(Op) -> Result<Vec<u8>, CallError> + 'static) -> Option<Calls> {
    Some(Calls {
        sent: Vec::new(),
        post_authorizations: Vec::new(),
        reply: Box::new(reply),
    })
}

fn made(op: Op) -> Result<Vec<u8>, CallError> {
    let room = if op == Op::CoreRoomCreate {
        CREATED
    } else {
        ROOM
    };
    Ok(
        json!({"result": {"roomId": room, "eventId": op.name(), "state": "committed"}})
            .to_string()
            .into_bytes(),
    )
}

fn sent(rt: &Runtime<App>) -> &[(Op, Vec<u8>)] {
    &rt.state
        .room_calls
        .as_ref()
        .expect("the test connection")
        .sent
}

fn params(rt: &Runtime<App>, at: usize) -> Value {
    let request: Value = serde_json::from_slice(&sent(rt)[at].1).unwrap();
    request["params"].clone()
}

fn pane(rt: &Runtime<App>, component: Component) -> u64 {
    rt.state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find(|&(_, shown)| shown == component)
        .unwrap()
        .0
}

fn focus(rt: &mut Runtime<App>, key: String) {
    rt.update(move |_, tx| tx.focus(key, true));
    settle(rt, 2);
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

/// The key `key` with the physical key `code` behind it, down and then up,
/// as the person's own keyboard sends it. Create, Add and Remove are pressed
/// this way rather than with `key`: a key with no physical key behind it
/// may come from a program rather than the person, and the computer check
/// has to confirm such a press before anything is sent.
fn physical(rt: &mut Runtime<App>, code: PhysicalKeyCode, key: Key) {
    let base = match &key {
        Key::Text(letter) => letter.chars().next(),
        _ => None,
    };
    for pressed in [true, false] {
        rt.physical_key_input(
            PhysicalInput::Key {
                key: code,
                mods: Mods::default(),
                text: None,
                consumed_mods: Mods::default(),
                pressed,
                repeat: false,
            },
            KeyEvent {
                key: key.clone(),
                mods: Mods::default(),
            },
            base,
        );
        rt.frame(0.);
    }
    settle(rt, 2);
}

fn press(rt: &mut Runtime<App>, name: &str) {
    let at = rect_of(rt, name).unwrap_or_else(|| panic!("missing control {name}"));
    click(rt, at);
    settle(rt, 2);
}

fn header(rt: &Runtime<App>) -> String {
    actions::anchor(pane(rt, Component::Room))
}

fn open_menu(rt: &mut Runtime<App>) {
    let button = header(rt);
    press(rt, &button);
    assert!(
        rt.state.windows.first().menu.is_some(),
        "the room's button did not open a menu"
    );
}

fn new_button(rt: &Runtime<App>) -> String {
    format!("new-room-{}", pane(rt, Component::RoomList))
}

fn create_form(rt: &mut Runtime<App>, words: &str) {
    let button = new_button(rt);
    press(rt, &button);
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::NewRoom(_))
    ));
    assert_eq!(focused(rt).as_deref(), Some("room-title"));
    if !words.is_empty() {
        key(rt, Key::Text(words.into()));
    }
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

fn highlighted(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.role == "menuitem" && e.hover > 0. && !e.exiting)
        .and_then(|e| e.label)
}

fn menu_words(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| e.role == "menuitem" && !e.exiting)
        .map(|e| e.label.unwrap())
        .collect()
}

#[test]
fn room_o_opens_the_header_menu_only_from_the_pane() {
    let mut rt = window(calls(made));
    let pane = pane(&rt, Component::Room);
    let room_focus = pane_key(pane);
    open_menu(&mut rt);
    let pointer_words = menu_words(&rt);
    let pointer_bounds = rect_of(&rt, crate::menu::SURFACE).unwrap();
    key(&mut rt, Key::Escape);

    focus(&mut rt, room_focus.clone());
    key(&mut rt, Key::Text("o".into()));
    assert!(
        rt.state.windows.first().menu.is_some(),
        "o did not open the room menu"
    );
    assert_eq!(menu_words(&rt), pointer_words);
    assert_eq!(rect_of(&rt, crate::menu::SURFACE), Some(pointer_bounds));
    key(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().menu.is_none());
    assert_eq!(focused(&rt), Some(room_focus.clone()));

    key(&mut rt, Key::Enter);
    key(&mut rt, Key::Text("o".into()));
    assert!(rt.state.windows.first().menu.is_none());
    assert_eq!(rt.state.panes.room_posts.drafts.of(ROOM).unwrap().text, "o");

    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    focus(&mut rt, room_focus.clone());
    key(&mut rt, Key::Text("o".into()));
    assert_eq!(highlighted(&rt).as_deref(), Some("Leave the room"));
    key(&mut rt, Key::Enter);
    assert!(rt.state.windows.first().menu.is_none());
    assert!(
        sent(&rt).is_empty(),
        "a scripted menu pick reached the connection"
    );

    rt.update(|s, _| s.data.rooms.rows.get_mut(ROOM).unwrap().state = "adjourned".into());
    settle(&mut rt, 2);
    assert!(rect_of(&rt, &header(&rt)).is_none());
    focus(&mut rt, room_focus);
    key(&mut rt, Key::Text("o".into()));
    assert!(rt.state.windows.first().menu.is_none());
}

#[test]
fn the_header_menu_anchors_and_takes_arrows_return_escape_and_outside_clicks() {
    let mut rt = window(calls(made));
    let trigger = header(&rt);
    open_menu(&mut rt);
    let [x, y, w, h] = rect_of(&rt, &trigger).unwrap();
    let [mx, my, mw, _] = rect_of(&rt, crate::menu::SURFACE).unwrap();
    assert!(
        (my - y - h - 4.).abs() < 1.,
        "the menu isn't below its opener"
    );
    assert!(
        (mx + mw - x - w).abs() < 1.,
        "the menu doesn't align to the opener's right edge"
    );
    assert_eq!(menu_words(&rt), ["Leave the room", "Adjourn the room…"]);
    assert_eq!(focused(&rt).as_deref(), Some("menu-item-0"));
    assert_eq!(highlighted(&rt), None);
    key(&mut rt, Key::Down);
    assert_eq!(highlighted(&rt).as_deref(), Some("Leave the room"));
    key(&mut rt, Key::Up);
    assert_eq!(highlighted(&rt).as_deref(), Some("Adjourn the room…"));
    key(&mut rt, Key::Enter);
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::Confirm(_))
    ));
    assert!(sent(&rt).is_empty());
    key(&mut rt, Key::Escape);

    open_menu(&mut rt);
    key(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().menu.is_none());
    assert_eq!(focused(&rt).as_deref(), Some(trigger.as_str()));
    key(&mut rt, Key::Enter);
    assert!(
        rt.state.windows.first().menu.is_some(),
        "the menu can be reopened by the restored control"
    );
    let behind = new_button(&rt);
    press(&mut rt, &behind);
    assert!(rt.state.windows.first().menu.is_none());
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "an outside press reached the body"
    );
    assert!(sent(&rt).is_empty());

    rt.update(|s, _| s.data.rooms.rows.get_mut(ROOM).unwrap().can_post = false);
    settle(&mut rt, 2);
    open_menu(&mut rt);
    assert_eq!(menu_words(&rt), ["Join the room", "Adjourn the room…"]);
    key(&mut rt, Key::Escape);
    rt.update(|s, _| s.data.rooms.rows.get_mut(ROOM).unwrap().mode = "meeting".into());
    settle(&mut rt, 2);
    open_menu(&mut rt);
    assert_eq!(menu_words(&rt), ["Join the room"]);
    key(&mut rt, Key::Down);
    // The person's own Return joins at once; a Return with no physical key
    // behind it asks the computer first (`checks`).
    physical(&mut rt, PhysicalKeyCode::Enter, Key::Enter);
    assert_eq!(sent(&rt).len(), 1);
    let id = params(&rt, 0)["sendId"].as_str().unwrap().to_string();
    assert_eq!(
        sent(&rt)[0],
        (
            Op::CoreRoomJoin,
            request(Op::CoreRoomJoin, &wire::room_action_params(ROOM, &id)).2
        )
    );
    assert!(top_of(&rt, "You joined the room.").is_some());
}

#[test]
fn leave_requires_the_gate_and_only_the_first_click_sends() {
    let mut rt = window(calls(made));
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::default());
    open_menu(&mut rt);
    press(&mut rt, "menu-item-0");
    assert!(
        sent(&rt).is_empty(),
        "Leave sent while the window was unsettled"
    );

    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    // A click at a different point starts a new run after the refused press.
    open_menu(&mut rt);
    let [x, y, w, h] = rect_of(&rt, "menu-item-0").unwrap();
    let left = [x, y, w / 2., h];
    click(&mut rt, left);
    click(&mut rt, left);
    assert_eq!(sent(&rt).len(), 1);
    let id = params(&rt, 0)["sendId"].as_str().unwrap().to_string();
    assert_eq!(
        sent(&rt)[0],
        (
            Op::CoreRoomLeave,
            request(Op::CoreRoomLeave, &wire::room_action_params(ROOM, &id)).2
        )
    );
    assert!(top_of(&rt, "You left the room. Join it again from its menu.").is_some());
}

fn ask_to_adjourn(rt: &mut Runtime<App>) {
    open_menu(rt);
    press(rt, "menu-item-1");
}

#[test]
fn adjourn_asks_first_and_only_a_gated_confirmation_sends() {
    let mut rt = window(calls(made));
    ask_to_adjourn(&mut rt);
    assert!(
        sent(&rt).is_empty(),
        "the menu pick sent without the question"
    );
    assert!(top_of(&rt, "Adjourn Fleet with agents?").is_some());
    assert!(top_of(&rt, "No one can post in it again. It stays readable.").is_some());
    press(&mut rt, "question-cancel");
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(sent(&rt).is_empty());
    ask_to_adjourn(&mut rt);
    key(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(sent(&rt).is_empty());

    rt.update(|s, _| *s.windows.first_mut().gate = Gate::default());
    ask_to_adjourn(&mut rt);
    press(&mut rt, "question-confirm");
    assert!(sent(&rt).is_empty(), "an unsettled window adjourned a room");

    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    ask_to_adjourn(&mut rt);
    focus(&mut rt, "question-confirm".into());
    assert_eq!(focused(&rt).as_deref(), Some("question-confirm"));
    physical(&mut rt, PhysicalKeyCode::Enter, Key::Enter);
    assert_eq!(sent(&rt).len(), 1);
    let id = params(&rt, 0)["sendId"].as_str().unwrap().to_string();
    assert_eq!(
        sent(&rt)[0],
        (
            Op::CoreRoomAdjourn,
            request(Op::CoreRoomAdjourn, &wire::room_action_params(ROOM, &id)).2
        )
    );
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(top_of(&rt, "The room is adjourned.").is_some());
}

fn invite_controls(rt: &Runtime<App>) -> [String; 3] {
    let pane = pane(rt, Component::RoomMembers);
    [
        format!("invite-member-{pane}"),
        format!("confirm-member-{pane}"),
        format!("cancel-member-{pane}"),
    ]
}

fn choose_invitee(rt: &mut Runtime<App>) -> String {
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::Commands(_))
    ));
    let row = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.role == "option"
                && e.label
                    .as_deref()
                    .is_some_and(|label| label.starts_with("Add "))
                && !e.exiting
                && e.visible[3] > 0.
        })
        .unwrap();
    let name = row.label.unwrap().strip_prefix("Add ").unwrap().to_string();
    click(rt, row.rect);
    settle(rt, 3);
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(top_of(rt, &format!("Add {name} to this room?")).is_some());
    name
}

#[test]
fn members_i_only_opens_the_picker_when_add_is_shown() {
    let mut rt = window(None);
    let members = pane_key(pane(&rt, Component::RoomMembers));
    let [add, _, _] = invite_controls(&rt);
    let can_post = |rt: &mut Runtime<App>, allowed| {
        rt.update(move |s, _| {
            s.sample_picked_room_feed()
                .read
                .as_mut()
                .unwrap()
                .as_mut()
                .unwrap()
                .can_post = allowed;
        });
        settle(rt, 2);
    };

    can_post(&mut rt, false);
    assert!(rect_of(&rt, &add).is_none());
    focus(&mut rt, members.clone());
    key(&mut rt, Key::Text("i".into()));
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "i opened the picker without Add"
    );

    can_post(&mut rt, true);
    assert!(rect_of(&rt, &add).is_some());
    focus(&mut rt, members);
    key(&mut rt, Key::Text("i".into()));
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::Commands(_))
    ));
}

#[test]
fn a_picker_pick_only_proposes_and_add_sends_through_the_gate_while_cancel_does_not() {
    let mut rt = window(calls(made));
    let [invite, add, cancel] = invite_controls(&rt);
    press(&mut rt, &invite);
    let name = choose_invitee(&mut rt);
    assert!(sent(&rt).is_empty(), "a pick is only a proposal");
    press(&mut rt, &cancel);
    assert!(
        rt.state
            .picked_room_feed(crate::state::FIRST)
            .inviting
            .is_none()
    );
    assert!(sent(&rt).is_empty());

    let members = pane_key(pane(&rt, Component::RoomMembers));
    focus(&mut rt, members.clone());
    key(&mut rt, Key::Text("i".into()));
    assert_eq!(choose_invitee(&mut rt), name);
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::default());
    focus(&mut rt, members);
    physical(&mut rt, PhysicalKeyCode::KeyA, Key::Text("a".into()));
    assert!(sent(&rt).is_empty(), "an unsettled window sent Add");
    assert_eq!(
        rt.state
            .picked_room_feed(crate::state::FIRST)
            .inviting
            .as_deref(),
        Some(name.as_str())
    );

    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    press(&mut rt, &add);
    assert_eq!(
        sent(&rt),
        [(
            Op::CoreRoomInvite,
            request(
                Op::CoreRoomInvite,
                &wire::keyed_invite_params(ROOM, &name, params(&rt, 0)["sendId"].as_str().unwrap())
            )
            .2
        )]
    );
    assert!(
        rt.state
            .picked_room_feed(crate::state::FIRST)
            .inviting
            .is_none()
    );
    assert!(top_of(&rt, &format!("{name} was added.")).is_some());
}

fn element(rt: &Runtime<App>, label: &str) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .find(|e| e.label.as_deref() == Some(label) && !e.exiting)
        .map(|e| e.rect)
}

#[test]
fn the_cross_is_only_on_removable_members_and_removal_needs_the_gate() {
    let mut rt = window(calls(made));
    rt.update(|s, _| {
        let list = &mut s
            .sample_picked_room_feed()
            .read
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .members;
        let mut chair = list.iter().find(|m| m.name == "Scout").unwrap().clone();
        chair.name = "Chair".into();
        chair.identity.session = "chair-session".into();
        chair.agent = Some("chair-agent".into());
        chair.role = "chair".into();
        list.push(chair);
        *s.windows.first_mut().gate = Gate::default();
    });
    settle(&mut rt, 2);
    assert!(element(&rt, "Remove You from this room").is_none());
    assert!(element(&rt, "Remove Chair from this room").is_none());
    let members = pane_key(pane(&rt, Component::RoomMembers));
    focus(&mut rt, members);
    key(&mut rt, Key::Home);
    physical(&mut rt, PhysicalKeyCode::Delete, Key::Delete);
    assert!(
        sent(&rt).is_empty(),
        "the chair cannot be removed by key either"
    );
    key(&mut rt, Key::Down);
    physical(&mut rt, PhysicalKeyCode::KeyX, Key::Text("x".into()));
    assert!(sent(&rt).is_empty(), "an unsettled window removed a member");
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    let remove = element(&rt, "Remove Scout from this room").expect("Scout's cross");
    click(&mut rt, remove);
    settle(&mut rt, 2);
    assert_eq!(sent(&rt).len(), 1);
    let id = params(&rt, 0)["sendId"].as_str().unwrap().to_string();
    assert_eq!(
        sent(&rt)[0],
        (
            Op::CoreRoomRemove,
            request(Op::CoreRoomRemove, &wire::remove_params(ROOM, "Scout", &id)).2
        )
    );
    assert!(top_of(&rt, "Scout was removed.").is_some());
}

#[test]
fn new_room_opens_and_create_and_title_return_send_the_form_through_the_gate() {
    let mut rt = window(calls(made));
    create_form(&mut rt, "  ");
    press(&mut rt, "create-room");
    assert!(sent(&rt).is_empty(), "a blank title sent a request");
    assert!(top_of(&rt, "A room needs a title.").is_some());
    key(&mut rt, Key::Escape);
    let rooms_pane = pane_key(pane(&rt, Component::RoomList));
    focus(&mut rt, rooms_pane);
    key(&mut rt, Key::Text("n".into()));
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::NewRoom(_))
    ));
    assert_eq!(focused(&rt).as_deref(), Some("room-title"));
    key(&mut rt, Key::Text("  Rehearsal  ".into()));
    press(&mut rt, "join-open");
    let invitees: Vec<_> = rooms::creation::agents(&rt.state.model)
        .into_iter()
        .take(2)
        .map(|a| a.id)
        .collect();
    press(&mut rt, "room-invite-agent-0");
    focus(&mut rt, "room-invite-agents".into());
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Text(" ".into()));
    assert!(sent(&rt).is_empty(), "choosing options sends nothing");
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::default());
    press(&mut rt, "create-room");
    assert!(sent(&rt).is_empty(), "Create sent from an unsettled window");
    focus(&mut rt, "room-title".into());
    physical(&mut rt, PhysicalKeyCode::Enter, Key::Enter);
    assert!(
        sent(&rt).is_empty(),
        "title Return sent from an unsettled window"
    );
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    physical(&mut rt, PhysicalKeyCode::Enter, Key::Enter);
    assert_eq!(sent(&rt).len(), 1);
    let id = params(&rt, 0)["sendId"].as_str().unwrap().to_string();
    let expected = wire::create_params("  Rehearsal  ", true, &invitees, &id);
    assert_eq!(
        sent(&rt)[0],
        (Op::CoreRoomCreate, request(Op::CoreRoomCreate, &expected).2)
    );

    create_form(&mut rt, "Smaller room");
    press(&mut rt, "create-room");
    assert_eq!(sent(&rt).len(), 2);
    let id = params(&rt, 1)["sendId"].as_str().unwrap().to_string();
    let expected = wire::create_params("Smaller room", false, &[], &id);
    assert_eq!(
        sent(&rt)[1],
        (Op::CoreRoomCreate, request(Op::CoreRoomCreate, &expected).2)
    );
}

#[test]
fn a_new_room_is_picked_refusal_stays_and_an_unanswered_create_keeps_its_id() {
    let mut tries = 0;
    let mut rt = window(calls(move |op| {
        tries += 1;
        match tries {
            1 => {
                let sample: Value = serde_json::from_str(include_str!(
                    "../../../fixtures/rooms-operator-v1.18/lifecycle/title-too-long.json"
                ))
                .unwrap();
                Err(CallError::Module(
                    serde_json::from_value(sample["error"].clone()).unwrap(),
                ))
            }
            2 => Err(CallError::OutcomeUnknown("no reply".into())),
            _ => made(op),
        }
    }));
    rt.update(|s, _| {
        let mut next = s.data.rooms.rows[ROOM].clone();
        next.id = CREATED.into();
        next.title = "A fresh room".into();
        s.data.rooms.rows.insert(next.id.clone(), next);
    });
    create_form(&mut rt, "Rehearsal");
    physical(&mut rt, PhysicalKeyCode::Enter, Key::Enter);
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::NewRoom(_))
    ));
    assert!(top_of(&rt, "A room title can be at most 120 characters.").is_some());
    physical(&mut rt, PhysicalKeyCode::Enter, Key::Enter);
    assert_eq!(sent(&rt).len(), 2);
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::NewRoom(_))
    ));
    assert!(rt.elements().into_iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|t| t.ends_with("Press Create again: it makes the room at most once."))
    }));
    let refused = params(&rt, 0)["sendId"].clone();
    let lost = params(&rt, 1)["sendId"].as_str().unwrap().to_string();
    assert_ne!(refused, lost, "a refusal needs a new send id");
    key(&mut rt, Key::Text(" tonight".into()));
    press(&mut rt, "join-open");
    press(&mut rt, "create-room");
    assert_eq!(sent(&rt).len(), 3);
    let expected = wire::create_params("Rehearsal tonight", true, &[], &lost);
    assert_eq!(
        params(&rt, 2),
        expected,
        "an unanswered creation keeps its id and takes the current fields"
    );
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(
        rt.state.windows.first().panes.room_list.held(),
        Some(CREATED)
    );
}

#[test]
fn a_scripted_window_never_sends_a_room_change() {
    let mut rt = window(calls(made));
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    open_menu(&mut rt);
    press(&mut rt, "menu-item-0");
    ask_to_adjourn(&mut rt);
    press(&mut rt, "question-confirm");
    rt.update(|s, _| s.data.rooms.rows.get_mut(ROOM).unwrap().can_post = false);
    settle(&mut rt, 2);
    open_menu(&mut rt);
    press(&mut rt, "menu-item-0");

    let [invite, add, cancel] = invite_controls(&rt);
    press(&mut rt, &invite);
    choose_invitee(&mut rt);
    press(&mut rt, &add);
    press(&mut rt, &cancel);
    let members = pane_key(pane(&rt, Component::RoomMembers));
    focus(&mut rt, members);
    key(&mut rt, Key::Home);
    let remove = element(&rt, "Remove Scout from this room").unwrap();
    click(&mut rt, remove);
    physical(&mut rt, PhysicalKeyCode::Delete, Key::Delete);

    create_form(&mut rt, "Not a real room");
    physical(&mut rt, PhysicalKeyCode::Enter, Key::Enter);
    press(&mut rt, "create-room");
    assert!(
        sent(&rt).is_empty(),
        "scripted presses reached the connection"
    );
}

#[test]
fn the_design_sample_has_no_connection_and_room_actions_say_nothing_left() {
    let mut rt = window(None);
    assert!(rt.state.sample());
    crate::gate::take_authorized();
    open_menu(&mut rt);
    press(&mut rt, "menu-item-0");
    assert_eq!(
        crate::gate::take_authorized(),
        [posting::act(Op::CoreRoomLeave, ROOM).operation]
    );
    assert_eq!(
        rt.state
            .picked_room_feed(crate::state::FIRST)
            .acted
            .as_deref(),
        Some(posting::NOT_CONNECTED)
    );
    // Leave and Adjourn say the same line, so the one Leave left must not
    // stand for an Adjourn that never reached the gate.
    rt.update(|s, _| s.sample_picked_room_feed().acted = None);
    ask_to_adjourn(&mut rt);
    press(&mut rt, "question-confirm");
    assert_eq!(
        crate::gate::take_authorized(),
        [posting::act(Op::CoreRoomAdjourn, ROOM).operation]
    );
    assert_eq!(
        rt.state
            .picked_room_feed(crate::state::FIRST)
            .acted
            .as_deref(),
        Some(posting::NOT_CONNECTED)
    );

    let [invite, add, _] = invite_controls(&rt);
    press(&mut rt, &invite);
    choose_invitee(&mut rt);
    press(&mut rt, &add);
    assert_eq!(
        rt.state
            .picked_room_feed(crate::state::FIRST)
            .membership
            .as_deref(),
        Some(posting::NOT_CONNECTED)
    );
    // Both actions use the same outcome line. The failed invitation must
    // not make an ignored Delete look like a removal that reached the gate.
    rt.update(|s, _| s.sample_picked_room_feed().membership = None);
    let members = pane_key(pane(&rt, Component::RoomMembers));
    focus(&mut rt, members);
    key(&mut rt, Key::Home);
    crate::gate::take_authorized();
    physical(&mut rt, PhysicalKeyCode::Delete, Key::Delete);
    assert_eq!(
        crate::gate::take_authorized(),
        [rooms::remove_operation(ROOM, "Scout")]
    );
    assert_eq!(
        rt.state
            .picked_room_feed(crate::state::FIRST)
            .membership
            .as_deref(),
        Some(posting::NOT_CONNECTED)
    );

    create_form(&mut rt, "No room escapes the sample");
    physical(&mut rt, PhysicalKeyCode::Enter, Key::Enter);
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::NewRoom(_))
    ));
    assert!(top_of(&rt, posting::NOT_CONNECTED).is_some());
    assert_eq!(rt.state.windows.first().panes.room_list.held(), Some(ROOM));
}

/// The room read held now, changed by `edit`, landing as a read of the room
/// lands.
fn room_read(s: &mut App, edit: impl FnOnce(&mut wire::RoomRead)) {
    let mut read = s
        .picked_room_feed(crate::state::FIRST)
        .read
        .clone()
        .expect("a read is held")
        .expect("the read worked");
    edit(&mut read);
    let (feed, writes) = s.data.sample_room_feed(ROOM);
    feed.apply_follow(writes, ROOM, Ok((read, vec![])), None);
}

/// Brings the window to rest, lands `change`, and checks that the frame
/// after it built the pane `component` again. Drops what the gate passed
/// until then.
fn change_under(rt: &mut Runtime<App>, component: Component, change: impl FnOnce(&mut App)) {
    use crate::screen_tests::pane_cells::{after_change, assert_kept};
    assert_kept(rt);
    let pane = pane(rt, component);
    let built = after_change(rt, change);
    assert!(
        built.contains(&pane),
        "the change did not build the pane again: {built:?}"
    );
    crate::gate::take_authorized();
}

/// The removable members' crosses, top first, as (name, place).
fn crosses(rt: &Runtime<App>) -> Vec<(String, [f32; 4])> {
    let mut crosses: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            let name = e
                .label
                .as_deref()?
                .strip_prefix("Remove ")?
                .strip_suffix(" from this room")?
                .to_string();
            Some((name, e.rect))
        })
        .collect();
    crosses.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]));
    crosses
}

fn inside([x, y, w, h]: [f32; 4], [px, py, pw, ph]: [f32; 4]) -> bool {
    let (cx, cy) = (px + pw / 2., py + ph / 2.);
    cx >= x && cx <= x + w && cy >= y && cy <= y + h
}

#[test]
fn remove_after_a_member_above_left_removes_the_member_shown() {
    let mut rt = window(calls(made));
    // Three more members who can be removed, by a read as a join lands.
    change_under(&mut rt, Component::RoomMembers, |s| {
        room_read(s, |read| {
            let scout = read
                .members
                .iter()
                .find(|m| m.name == "Scout")
                .unwrap()
                .clone();
            for name in ["Ada", "Bea", "Cy"] {
                let mut member = scout.clone();
                member.name = name.into();
                member.identity.session = format!("{name}-session");
                member.agent = Some(format!("{name}-agent"));
                read.members.push(member);
            }
        })
    });
    let before = crosses(&rt);
    assert!(before.len() >= 2, "removable members: {before:?}");
    let (above, _) = before[0].clone();
    let (was_there, at) = before[1].clone();
    change_under(&mut rt, Component::RoomMembers, |s| {
        room_read(s, |read| read.members.retain(|m| m.name != above))
    });
    let shown = crosses(&rt)
        .into_iter()
        .find(|(_, rect)| inside(*rect, at))
        .map(|(name, _)| name)
        .expect("a member's cross stands where the pressed one stood");
    assert_ne!(shown, was_there, "the rows did not move");
    click(&mut rt, at);
    settle(&mut rt, 2);
    assert_eq!(sent(&rt).len(), 1);
    let id = params(&rt, 0)["sendId"].as_str().unwrap().to_string();
    assert_eq!(
        sent(&rt)[0],
        (
            Op::CoreRoomRemove,
            request(Op::CoreRoomRemove, &wire::remove_params(ROOM, &shown, &id)).2
        )
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [rooms::remove_operation(ROOM, &shown)]
    );
}

#[test]
fn confirm_invite_after_a_members_read_invites_the_name_shown_to_the_room_shown() {
    let mut rt = window(calls(made));
    let [invite, add, _] = invite_controls(&rt);
    press(&mut rt, &invite);
    let name = choose_invitee(&mut rt);
    change_under(&mut rt, Component::RoomMembers, |s| {
        room_read(s, |read| {
            let mut member = read.members[0].clone();
            member.name = "Newcomer".into();
            member.identity.session = "newcomer-session".into();
            read.members.insert(0, member);
        })
    });
    assert!(top_of(&rt, &format!("Add {name} to this room?")).is_some());
    press(&mut rt, &add);
    assert_eq!(
        sent(&rt),
        [(
            Op::CoreRoomInvite,
            request(
                Op::CoreRoomInvite,
                &wire::keyed_invite_params(ROOM, &name, params(&rt, 0)["sendId"].as_str().unwrap())
            )
            .2
        )]
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [rooms::invite_operation(ROOM, &name)]
    );
}

#[test]
fn leave_after_the_room_shown_changed_leaves_the_room_shown_or_nothing() {
    let mut rt = window(calls(made));
    open_menu(&mut rt);
    let leave = rect_of(&rt, "menu-item-0").expect("Leave is offered");
    // A list read without the room: another room is shown in its place.
    change_under(&mut rt, Component::Room, |s| {
        let rows: Vec<_> = s
            .data
            .rooms
            .rows
            .values()
            .filter(|room| room.id != ROOM)
            .cloned()
            .collect();
        s.data
            .apply_rooms(alfonso_core::wire::snapshot::Update::All { rows, at: None });
    });
    let shown = rooms::picked(
        &rt.state.data.rooms,
        rt.state.windows.first().panes.room_list.held(),
    )
    .map(|room| room.id.clone());
    assert_ne!(shown.as_deref(), Some(ROOM), "the room is still shown");
    if rect_of(&rt, "menu-item-0").is_some() {
        click(&mut rt, leave);
        settle(&mut rt, 2);
    }
    let left: Vec<String> = sent(&rt)
        .iter()
        .map(|(_, bytes)| {
            let request: Value = serde_json::from_slice(bytes).unwrap();
            request["params"]["roomId"].as_str().unwrap().to_string()
        })
        .collect();
    assert!(
        left.is_empty() || left == [shown.clone().unwrap()],
        "Leave acted on {left:?} while {shown:?} is shown"
    );
}

#[test]
fn two_shared_room_receipts_close_the_forms_and_the_first_room_opens_before_it_exists() {
    let shared = [
        include_str!("../../../fixtures/rooms-operator-v1.18/lifecycle/create.json"),
        include_str!("../../../fixtures/rooms-operator-v1.18/lifecycle/create-invitees.json"),
    ];
    let mut shared = shared.into_iter();
    let mut rt = window(calls(move |op| {
        assert_eq!(op, Op::CoreRoomCreate);
        let saved: Value = serde_json::from_str(shared.next().expect("two presses")).unwrap();
        Ok(serde_json::to_vec(&json!({ "result": saved["reply"] })).unwrap())
    }));
    rt.update(|s, _| {
        s.data.rooms.rows.remove("<empty-room-id>");
        s.data.rooms.rows.remove("<invited-room-id>");
    });
    settle(&mut rt, 2);
    create_form(&mut rt, "First shared room");
    press(&mut rt, "create-room");
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(
        top_of(&rt, "Creating the room…").is_some(),
        "the list has a reserved room, not a failed read"
    );
    assert!(top_of(&rt, "Creating…").is_some());
    create_form(&mut rt, "Second shared room");
    physical(&mut rt, PhysicalKeyCode::Enter, Key::Enter);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(sent(&rt).len(), 2);
    assert_ne!(params(&rt, 0)["sendId"], params(&rt, 1)["sendId"]);
    assert_eq!(
        rt.state
            .data
            .room_pending_creates
            .entries(&rt.state.data.rooms)
            .count(),
        2
    );
}

#[test]
fn a_rejected_shared_invitation_does_not_draw_the_done_sentence() {
    let mut rt = window(calls(|op| {
        assert_eq!(op, Op::CoreRoomInvite);
        let mut saved: Value = serde_json::from_str(include_str!(
            "../../../fixtures/rooms-operator-v1.18/lifecycle/invite-rejected-retry.json"
        ))
        .unwrap();
        saved["reply"]["roomId"] = json!(ROOM);
        Ok(serde_json::to_vec(&json!({ "result": saved["reply"] })).unwrap())
    }));
    let [invite, add, _] = invite_controls(&rt);
    press(&mut rt, &invite);
    let name = choose_invitee(&mut rt);
    press(&mut rt, &add);
    assert_eq!(sent(&rt).len(), 1);
    assert!(!params(&rt, 0)["sendId"].as_str().unwrap().is_empty());
    assert!(
        top_of(&rt, &rooms::added(&name)).is_none(),
        "the rejected invitation was not done"
    );
    assert!(top_of(&rt, &format!("{name} couldn’t be added.")).is_some());
    assert!(top_of(&rt, "The room has closed.").is_some());
}

#[test]
fn a_committed_shared_create_opens_the_room_once_the_room_list_knows_it_in_either_order() {
    use alfonso_core::wire::snapshot;
    let saved: Value = serde_json::from_str(include_str!(
        "../../../fixtures/rooms-operator-v1.18/lifecycle/committed-create.json"
    ))
    .unwrap();
    let room = saved["reply"]["roomId"].as_str().unwrap();
    let title = saved["request"]["params"]["title"].as_str().unwrap();
    let wire_reply = serde_json::to_vec(&json!({ "result": saved["reply"] })).unwrap();
    for receipt_first in [true, false] {
        let reply = wire_reply.clone();
        let mut rt = window(calls(move |op| {
            assert_eq!(op, Op::CoreRoomCreate);
            Ok(reply.clone())
        }));
        rt.update(|s, _| s.windows.first_mut().panes.room_list.pick(ROOM.into()));
        let list_notice = |rt: &mut Runtime<App>| {
            // Replay a list notice for the room in the receipt alongside the
            // other rooms already shown in the window.
            let saved: Value = serde_json::from_str(include_str!(
                "../../../fixtures/rooms-operator-v1.18/lifecycle/watch-create-committed.json"
            ))
            .unwrap();
            let mut notice = saved["notice"].clone();
            notice["changed"][0]["row"]["room"]["roomId"] = json!(room);
            notice["changed"][0]["row"]["room"]["title"] = json!(title);
            let mut ids: Vec<_> = rt.state.data.rooms.rows.keys().cloned().collect();
            ids.push(room.into());
            notice["ids"] = json!(ids);
            let (snapshot::Notice::Changes(rooms), warnings) = snapshot::notice(
                &serde_json::to_vec(&notice).unwrap(),
                "roomId",
                wire::source().row,
            )
            .unwrap() else {
                panic!("expected a room list notice");
            };
            assert!(warnings.is_empty());
            rt.update(|s, _| {
                s.data.apply_room_list(wire::ListUpdate {
                    rooms,
                    pending: Some(Vec::new()),
                    hub: None,
                })
            });
        };
        if !receipt_first {
            list_notice(&mut rt);
            assert_eq!(rt.state.windows.first().panes.room_list.held(), Some(ROOM));
        }
        create_form(&mut rt, title);
        press(&mut rt, "create-room");
        assert!(rt.state.windows.first().dialog.is_none());
        if receipt_first {
            assert!(
                rt.state
                    .data
                    .selected_room(rt.state.windows.first().panes.room_list.held())
                    .is_none()
            );
            list_notice(&mut rt);
        }
        assert_eq!(rt.state.windows.first().panes.room_list.held(), Some(room));
        assert_eq!(rt.state.data.selected_room(Some(room)).unwrap().id, room);
        assert!(
            rt.state
                .data
                .room_pending_creates
                .entry(&rt.state.data.rooms, room)
                .is_none()
        );
        assert_eq!(sent(&rt).len(), 1, "list changes must not resend Create");
    }
}

mod checks;
