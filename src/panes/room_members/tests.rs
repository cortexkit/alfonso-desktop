use super::*;
use crate::holder::pane_key;
use crate::panes::room_list::tests::button;
use crate::screen_tests::{click, settle, top_of, window_of};
use rune::Runtime;

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

#[test]
fn members_draws_the_pinned_snapshot_and_keys_reach_members_without_sending() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, tx| {
        crate::live_rooms_readings(s);
        crate::pane_alone(s, Component::RoomMembers);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    let y = |words| top_of(&rt, words).unwrap_or_else(|| panic!("missing {words}"));
    assert!(y("+ Add a Fonso") < y("Scout"));
    assert!(y("Scout") < y("You"));
    y("2");
    let selected = |rt: &Runtime<App>| {
        rt.state
            .windows
            .first()
            .panes
            .room_members
            .cursors
            .get(&2)
            .copied()
    };
    press(&mut rt, Key::Home);
    assert_eq!(selected(&rt), Some(0));
    press(&mut rt, Key::Down);
    assert_eq!(selected(&rt), Some(1));
    press(&mut rt, Key::Text("k".into()));
    assert_eq!(selected(&rt), Some(0));
    let remove = button(&rt, "Remove Scout from this room").expect("removable member's control");
    click(&mut rt, remove);
    let add = button(&rt, rules::INVITE_LABEL).expect("invitation control");
    click(&mut rt, add);
    for key in [
        Key::Text("i".into()),
        Key::Text("a".into()),
        Key::Text("c".into()),
        Key::Text("x".into()),
        Key::Backspace,
        Key::Delete,
    ] {
        press(&mut rt, key);
    }
    assert!(top_of(&rt, "Scout").is_some());
    assert!(
        rt.state
            .picked_room_feed(crate::state::FIRST)
            .inviting
            .is_none()
    );
    rt.set_viewport((760., 140.), 1.);
    settle(&mut rt, 3);
    assert!(top_of(&rt, "2 · 2 in the room").is_some());
    assert!(top_of(&rt, "Scout").is_none());
}

#[test]
fn members_never_uses_the_previous_rooms_rows_and_retains_a_good_read_on_failure() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        crate::pane_alone(s, Component::RoomMembers);
        s.model.source = alfonso_core::model::Source::Live;
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Reading…").is_some(), "nothing with no pick");
    const REASON: &str = "Agent Coordination can’t be reached right now.";
    rt.update(|s, _| {
        crate::live_rooms_readings(s);
        let id = s
            .picked_room_feed(crate::state::FIRST)
            .room
            .clone()
            .unwrap();
        let (feed, writes) = s.data.sample_room_feed(&id);
        feed.apply_follow(writes, &id, Err(REASON.into()), None);
    });
    rt.frame(0.);
    assert!(top_of(&rt, "Scout").is_some());
    assert!(top_of(&rt, REASON).is_none());
    rt.update(|s, _| {
        s.windows
            .first_mut()
            .panes
            .room_list
            .pick("<empty-room-id>".into())
    });
    rt.frame(0.);
    assert!(top_of(&rt, "Scout").is_none());
    assert!(top_of(&rt, "Reading…").is_some());
    rt.update(|s, _| {
        let room = s.data.rooms.rows["<empty-room-id>"].clone();
        let (feed, writes) = s.data.sample_room_feed(&room.id);
        feed.begin_follow(writes, &room);
        feed.apply_follow(writes, &room.id, Err(REASON.into()), None);
    });
    rt.frame(0.);
    assert!(top_of(&rt, REASON).is_some());
    assert!(top_of(&rt, "Reading…").is_none());
}
/// With no room there is no member read to wait for: the pane says so once
/// the list of rooms was read, and until then what the list says.
#[test]
fn members_says_that_there_are_no_rooms_instead_of_reading_for_ever() {
    use alfonso_core::panes::room::{NO_ROOMS, READING};
    let mut rt = crate::screen_tests::window_of((900., 700.));
    rt.update(|s, _| crate::pane_alone(s, crate::views::Component::RoomMembers));
    let says = |rt: &Runtime<App>, words: &str| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(words))
    };
    for _ in 0..3 {
        rt.frame(1. / 60.);
    }
    assert!(says(&rt, READING));
    rt.update(|s, _| s.data.rooms.read = true);
    for _ in 0..3 {
        rt.frame(1. / 60.);
    }
    assert!(says(&rt, NO_ROOMS));
    assert!(!says(&rt, READING));
}

#[test]
fn members_is_blank_beside_a_room_waiting_for_its_creation() {
    let mut rt =
        crate::screen_tests::window_starting((1280., 800.), crate::shared_room_scenes::hub_list);
    settle(&mut rt, 3);
    let key = |kind| {
        pane_key(
            rt.state
                .view_of(crate::state::FIRST)
                .root
                .panes()
                .into_iter()
                .find(|(_, pane)| *pane == kind)
                .unwrap()
                .0,
        )
    };
    let elements = rt.elements();
    let pane = |kind| {
        elements
            .iter()
            .find(|e| e.key.as_deref() == Some(&key(kind)))
            .unwrap()
    };
    let members = pane(Component::RoomMembers);
    let room = pane(Component::Room);
    let words_in = |pane: &rune::ElementInfo| {
        elements
            .iter()
            .filter(move |e| {
                !e.exiting
                    && e.text.is_some()
                    && e.rect[0] >= pane.rect[0]
                    && e.rect[0] < pane.rect[0] + pane.rect[2]
                    && e.rect[1] >= pane.rect[1]
                    && e.rect[1] < pane.rect[1] + pane.rect[3]
            })
            .filter_map(|e| e.text.as_deref())
            .collect::<Vec<_>>()
    };
    assert!(words_in(room).contains(&"Waiting for your main computer"));
    assert_eq!(words_in(members), ["MEMBERS"]);
}

#[test]
fn members_caption_shortens_at_170_points_and_stays_long_at_250() {
    use crate::screen_tests::rect_of;

    for (height, width, expected) in [
        (120., 250., "128 · 127 in the room"),
        (700., 250., "128 · 127 in the room"),
        (700., 170., "128 · 127 in"),
        (120., 170., "128 · 127 in"),
    ] {
        let mut rt = window_of((1000., height));
        rt.update(|s, _| crate::narrow_members_scene(s, width));
        settle(&mut rt, 3);
        let pane = rect_of(&rt, &crate::holder::pane_key(2)).unwrap();
        assert_eq!(pane[2], width);
        let elements = rt.elements();
        let caption = |words| elements.iter().find(|el| el.text.as_deref() == Some(words));
        let title = caption("MEMBERS").expect("the pane's title is drawn");
        let count =
            caption(expected).unwrap_or_else(|| panic!("missing {expected} at width {width}"));
        assert!(title.rect[0] + title.rect[2] < count.rect[0]);
        assert!(count.rect[0] + count.rect[2] <= pane[0] + pane[2] - GUTTER);
    }
}

/* ------------------------------------------- the computer check on writes */

// Add and removal from the Members pane when the press needs the computer
// check: what asks it, what passes the gate and when, and what ends it.
// These tests take what they need by name rather than from the pane's
// module, so they also build against a pane that has no check, which is
// how they show that such a pane wrote at once.

use alfonso_core::gate::{Gate, Press};
use alfonso_core::wire::rooms::{Happening, RoomEvent, RoomRead};
use alfonso_core::wire::{Link, request};
use rune::accesskit::Action;
use rune::{PhysicalInput, PhysicalKeyCode};
use serde_json::{Value, json};
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

use crate::panes::room_posts::Calls;
use crate::screen_tests::rect_of;
use crate::source::Data;
use crate::source::connection::testing::LinkControl;
use crate::source::screen_reader::{Asked, Recorder};
use crate::state::FIRST;

const ROOM: &str = "<invited-room-id>";
const INVITE: &str = "Add the selected Fonso to the room";
const REMOVE: &str = "Remove the selected Fonso from the room";
const UNAVAILABLE: &str =
    "This computer can\u{2019}t confirm the action right now. Nothing was sent.";
const CANCELLED: &str = "Action cancelled.";
const ALREADY_OPEN: &str = alfonso_core::panes::computer_check::ALREADY_OPEN;
/// Nothing said.
const NOTHING: [&str; 0] = [];
/// The first of the room scenes' Alfonsos, who is not in the recorded room.
const FINCH: &str = "Finch";
/// The recorded room's one member who can be removed.
const SCOUT: &str = "Scout";

/// The recorded room on the Rooms page in a settled window. Its room
/// requests go to recorded replies that take each one, and its computer
/// checks to a recorded connection, linked and on epoch 8.
fn checked() -> Runtime<App> {
    let mut rt = window_of((1280., 820.));
    rt.update(|s, _| {
        crate::room_readings(s);
        crate::name_room_scene_alfonsos(s);
        // A room with no unread count sends no read position.
        s.data.rooms.rows.get_mut(ROOM).unwrap().unread = Some(0);
        s.show_view_keyed("Rooms");
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.room_calls = Some(Calls {
            sent: Vec::new(),
            post_authorizations: Vec::new(),
            reply: Box::new(|op| {
                Ok(
                    json!({"result": {"roomId": ROOM, "eventId": op.name(), "state": "committed"}})
                        .to_string()
                        .into_bytes(),
                )
            }),
        });
        *s.data.link = Link::Connected {
            modules: 4,
            ready: 4,
        };
        s.data.sign_ins_transport_epoch = Some(8);
        s.screen_reader.recorded = Some(Recorder::new(8));
    });
    settle(&mut rt, 3);
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    rt
}

/// Connects the window to a link that takes queued arrivals, and puts two
/// of the room scenes' Alfonsos in the fleet, through the link, so the
/// model the window builds again from the connection's data names them as
/// the scenes do.
fn live(rt: &mut Runtime<App>) -> LinkControl {
    let (live, link) = LinkControl::start();
    rt.update(move |s, _| *s.live = Some(live));
    link.attempt()
        .send(Link::Connected {
            modules: 4,
            ready: 4,
        })
        .unwrap();
    link.wait_for_wake();
    rt.frame(0.);
    settle(rt, 4);
    assert!(rt.state.data.link.is_connected());
    queue(rt, |data| {
        let agents = [("agent_finch", FINCH), ("agent_hazel", "Hazel")].map(|(id, name)| {
            serde_json::from_value(json!({
                "agentId": id,
                "displayName": name,
                "labels": [],
                "role": "assistant",
                "tag": "",
            }))
            .expect("a fleet identity")
        });
        data.fleet.replace(Vec::from(agents));
    });
    rt.frame(0.);
    settle(rt, 4);
    let finch = rt
        .state
        .model
        .agents
        .iter()
        .find(|agent| agent.name == FINCH);
    assert_eq!(
        finch.map(|agent| agent.id.as_str()),
        Some("agent_finch"),
        "the model was built again from the fleet"
    );
    link
}

/// Queues a change from the connection; the window's next poll takes it.
fn queue(rt: &Runtime<App>, change: impl FnOnce(&mut Data) + Send + 'static) {
    rt.state.live.as_ref().unwrap().queue_for_test(change);
}

fn members(rt: &Runtime<App>) -> u64 {
    rt.state
        .shown_panes(FIRST)
        .into_iter()
        .find(|(_, shown)| *shown == Component::RoomMembers)
        .expect("the Members pane")
        .0
}

fn recorder(rt: &mut Runtime<App>) -> &mut Recorder {
    rt.state.screen_reader.recorded.as_mut().unwrap()
}

fn asks(rt: &mut Runtime<App>) -> &mut Vec<Asked> {
    &mut recorder(rt).asks
}

/// Each check's words and whether it let the answer stand for later
/// actions, as the connection was given them.
fn summaries(rt: &mut Runtime<App>) -> Vec<(String, bool)> {
    asks(rt)
        .iter()
        .map(|asked| (asked.summary.clone(), asked.reuse))
        .collect()
}

fn spoken(rt: &mut Runtime<App>) -> Vec<&'static str> {
    recorder(rt)
        .spoken
        .iter()
        .map(|(_, words)| *words)
        .collect()
}

/// The kind of each press that passed the gate for a write, since the last
/// look.
fn admitted(rt: &mut Runtime<App>) -> Vec<Press> {
    std::mem::take(&mut recorder(rt).admitted)
}

fn confirmed() -> Outcome {
    Outcome::Confirmed { window_ms: 0 }
}

fn declined() -> Outcome {
    Outcome::Declined {
        reason: "person".into(),
        retry_after_ms: None,
    }
}

/// Answers check `at` now, by the gate's clock. Whether the window still
/// waited for that answer.
fn answer(rt: &mut Runtime<App>, at: usize, outcome: Outcome) -> bool {
    let now = crate::gate::now(&rt.state);
    asks(rt)[at].answer(outcome, now)
}

fn sent(rt: &Runtime<App>) -> Vec<(Op, Vec<u8>)> {
    rt.state.room_calls.as_ref().unwrap().sent.clone()
}

/// What each request sent was, in order.
fn sent_ops(rt: &Runtime<App>) -> Vec<Op> {
    sent(rt).into_iter().map(|(op, _)| op).collect()
}

fn send_id(rt: &Runtime<App>, at: usize) -> String {
    let request: Value = serde_json::from_slice(&sent(rt)[at].1).unwrap();
    request["params"]["sendId"].as_str().unwrap().to_owned()
}

/// The one invitation of `name` to the recorded room, under the send id
/// the request carried.
fn invited(rt: &Runtime<App>, name: &str) -> Vec<(Op, Vec<u8>)> {
    let params = keyed_invite_params(ROOM, name, &send_id(rt, 0));
    vec![(Op::CoreRoomInvite, request(Op::CoreRoomInvite, &params).2)]
}

/// The one removal of `name` from the recorded room, under the send id the
/// request carried.
fn removed(rt: &Runtime<App>, name: &str) -> Vec<(Op, Vec<u8>)> {
    let params = remove_params(ROOM, name, &send_id(rt, 0));
    vec![(Op::CoreRoomRemove, request(Op::CoreRoomRemove, &params).2)]
}

fn proposal(rt: &Runtime<App>) -> Option<String> {
    rt.state.picked_room_feed(FIRST).inviting.clone()
}

/// Proposes `name` for adding, as a pick in the invitation picker does.
fn propose(rt: &mut Runtime<App>, name: &str) {
    let name = name.to_owned();
    rt.update(move |s, _| {
        s.data
            .update_room_feed(ROOM, |feed, _| rules::propose_invitee(feed, &name))
    });
    settle(rt, 2);
}

fn add_key(rt: &Runtime<App>) -> String {
    format!("confirm-member-{}", members(rt))
}

/// The key of the cross on `name`'s row.
fn cross(rt: &Runtime<App>, name: &str) -> String {
    let order = rules::member_order(Some(rt.state.picked_room_feed(FIRST)));
    let at = order
        .iter()
        .position(|member| member.name == name)
        .unwrap_or_else(|| panic!("{name} is not listed"));
    format!("remove-member-{}-{at}", members(rt))
}

/// The row the keyboard reached in the Members pane.
fn cursor(rt: &Runtime<App>) -> Option<usize> {
    let pane = members(rt);
    rt.state
        .windows
        .first()
        .panes
        .room_members
        .cursors
        .get(&pane)
        .copied()
}

/// A screen reader's press on the control `key`, and the frame after it.
fn assistive(rt: &mut Runtime<App>, key: &str) {
    assert!(
        rt.accessibility_action(key, Action::Click, None),
        "no control {key}"
    );
    rt.frame(0.);
}

fn pointer(rt: &mut Runtime<App>, key: &str) {
    let at = rect_of(rt, key).unwrap_or_else(|| panic!("missing control {key}"));
    click(rt, at);
    settle(rt, 2);
}

/// Gives the Members pane the keyboard.
fn focus_members(rt: &mut Runtime<App>) {
    let key = pane_key(members(rt));
    rt.update(move |_, tx| tx.focus(key, true));
    settle(rt, 2);
}

/// A key with no physical key behind it, as a program may send one.
fn logical(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

/// The key `key` with the physical key `code` behind it, down and then up,
/// as the person's own keyboard sends it; `repeat` as a held key repeats.
fn physical(rt: &mut Runtime<App>, code: PhysicalKeyCode, key: Key, repeat: bool) {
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
                repeat,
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

/// The read of the recorded room held now.
fn read_now(rt: &Runtime<App>) -> RoomRead {
    rt.state
        .picked_room_feed(FIRST)
        .read
        .clone()
        .expect("a read is held")
        .expect("the read worked")
}

/// Lands `read` as a read of the recorded room lands.
fn land(data: &mut Data, read: RoomRead) {
    let (feed, writes) = data.sample_room_feed(ROOM);
    feed.apply_follow(writes, ROOM, Ok((read, vec![])), None);
}

/// A member like Scout, under `name`, who can be removed too.
fn alfonso_like_scout(read: &RoomRead, name: &str) -> Member {
    let mut member = read
        .members
        .iter()
        .find(|member| member.name == SCOUT)
        .unwrap()
        .clone();
    member.name = name.into();
    member.identity.session = format!("{name}-session");
    member.agent = Some(format!("{name}-agent"));
    member
}

/// Adds removable members under `names` to the recorded room.
fn join(rt: &mut Runtime<App>, names: &[&str]) {
    let mut read = read_now(rt);
    for name in names {
        let member = alfonso_like_scout(&read, name);
        read.members.push(member);
    }
    rt.update(move |s, _| land(&mut s.data, read));
    settle(rt, 3);
}

/// Gives the Members pane the keyboard and moves it to `name`'s row with
/// the arrow keys, which ask nothing.
fn reach(rt: &mut Runtime<App>, name: &str) {
    focus_members(rt);
    let order = rules::member_order(Some(rt.state.picked_room_feed(FIRST)));
    let at = order
        .iter()
        .position(|member| member.name == name)
        .unwrap_or_else(|| panic!("{name} is not listed"));
    logical(rt, Key::Home);
    for _ in 0..at {
        logical(rt, Key::Down);
    }
    assert_eq!(cursor(rt), Some(at));
}

// A screen reader's Add asks the computer check once and sends nothing; the
// confirmed answer passes the gate once, as a screen reader's press, and
// invites once. The proposal stays until then.
#[test]
fn an_assistive_add_asks_one_check_and_invites_only_once_it_is_confirmed() {
    let mut rt = checked();
    propose(&mut rt, FINCH);
    let add = add_key(&rt);
    assistive(&mut rt, &add);
    assert_eq!(
        summaries(&mut rt),
        [(INVITE.to_owned(), false)],
        "the press asks one check; requests sent: {:?}",
        sent_ops(&rt)
    );
    assert_eq!(
        crate::gate::take_attempted(),
        [],
        "the gate was asked before the check was confirmed"
    );
    assert!(
        sent(&rt).is_empty(),
        "invited before the check was confirmed"
    );
    settle(&mut rt, 4);
    assert!(sent(&rt).is_empty());
    assert_eq!(proposal(&rt).as_deref(), Some(FINCH));
    assert!(answer(&mut rt, 0, confirmed()));
    rt.frame(0.);
    assert_eq!(
        crate::gate::take_authorized(),
        [rules::invite_operation(ROOM, FINCH)]
    );
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    assert_eq!(sent(&rt), invited(&rt, FINCH));
    assert_eq!(proposal(&rt), None, "the proposal became the invitation");
    settle(&mut rt, 6);
    assert_eq!(sent(&rt), invited(&rt, FINCH), "invited again");
    assert_eq!(admitted(&mut rt), []);
    assert_eq!(spoken(&mut rt), NOTHING);
    assert!(top_of(&rt, &format!("{FINCH} was added.")).is_some());
}

// A screen reader's press on a member's cross asks the computer check once
// and sends nothing; the confirmed answer passes the gate once and removes
// that member once.
#[test]
fn an_assistive_removal_asks_one_check_and_removes_only_once_it_is_confirmed() {
    let mut rt = checked();
    let scout = cross(&rt, SCOUT);
    assistive(&mut rt, &scout);
    assert_eq!(
        summaries(&mut rt),
        [(REMOVE.to_owned(), false)],
        "the press asks one check; requests sent: {:?}",
        sent_ops(&rt)
    );
    assert_eq!(
        crate::gate::take_attempted(),
        [],
        "the gate was asked before the check was confirmed"
    );
    assert!(
        sent(&rt).is_empty(),
        "removed before the check was confirmed"
    );
    settle(&mut rt, 4);
    assert!(sent(&rt).is_empty());
    assert!(answer(&mut rt, 0, confirmed()));
    rt.frame(0.);
    assert_eq!(
        crate::gate::take_authorized(),
        [rules::remove_operation(ROOM, SCOUT)]
    );
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    assert_eq!(sent(&rt), removed(&rt, SCOUT));
    settle(&mut rt, 6);
    assert_eq!(sent(&rt), removed(&rt, SCOUT), "removed again");
    assert_eq!(admitted(&mut rt), []);
    assert_eq!(spoken(&mut rt), NOTHING);
    assert!(top_of(&rt, "Scout was removed.").is_some());
}

// The person's own pointer or keyboard invites at once, through the gate.
// A key with no physical key behind it asks one check, as a screen reader
// does, and invites only once that is confirmed.
#[test]
fn each_kind_of_add_press_asks_one_check_or_invites_at_once() {
    for case in ["pointer", "physical key", "logical key", "screen reader"] {
        let mut rt = checked();
        propose(&mut rt, FINCH);
        let add = add_key(&rt);
        match case {
            "pointer" => pointer(&mut rt, &add),
            "physical key" => {
                focus_members(&mut rt);
                physical(&mut rt, PhysicalKeyCode::KeyA, Key::Text("a".into()), false);
            }
            "logical key" => {
                focus_members(&mut rt);
                logical(&mut rt, Key::Text("a".into()));
            }
            _ => assistive(&mut rt, &add),
        }
        let operation = [rules::invite_operation(ROOM, FINCH)];
        if matches!(case, "pointer" | "physical key") {
            assert_eq!(asks(&mut rt).len(), 0, "{case} asked");
            assert_eq!(crate::gate::take_authorized(), operation, "{case}");
            assert_eq!(admitted(&mut rt), [Press::Direct], "{case}");
        } else {
            assert_eq!(summaries(&mut rt), [(INVITE.to_owned(), false)], "{case}");
            assert_eq!(crate::gate::take_attempted(), [], "{case}");
            assert!(sent(&rt).is_empty(), "{case} invited first");
            assert_eq!(proposal(&rt).as_deref(), Some(FINCH), "{case}");
            assert!(answer(&mut rt, 0, confirmed()), "{case}");
            rt.frame(0.);
            assert_eq!(crate::gate::take_authorized(), operation, "{case}");
            assert_eq!(admitted(&mut rt), [Press::Assistive], "{case}");
        }
        assert_eq!(sent(&rt), invited(&rt, FINCH), "{case}");
        settle(&mut rt, 6);
        assert_eq!(sent(&rt), invited(&rt, FINCH), "{case} invited again");
        assert_eq!(admitted(&mut rt), [], "{case}");
        assert_eq!(proposal(&rt), None, "{case}");
        assert_eq!(spoken(&mut rt), NOTHING, "{case}");
    }
}

// The same for a removal: a click on the cross and the person's own X,
// Delete or Backspace remove at once; those keys with no physical key
// behind them, and a screen reader's press on the cross, ask first.
#[test]
fn each_kind_of_removal_press_asks_one_check_or_removes_at_once() {
    let keys = [
        ("x", PhysicalKeyCode::KeyX, Key::Text("x".into())),
        ("Delete", PhysicalKeyCode::Delete, Key::Delete),
        ("Backspace", PhysicalKeyCode::Backspace, Key::Backspace),
    ];
    let mut cases = vec![("pointer", None, false), ("screen reader", None, true)];
    for key in &keys {
        cases.push(("physical key", Some(key.clone()), false));
        cases.push(("logical key", Some(key.clone()), true));
    }
    for (case, key, asking) in cases {
        let named = key.as_ref().map_or("", |(name, _, _)| *name);
        let mut rt = checked();
        let scout = cross(&rt, SCOUT);
        match (case, key) {
            ("pointer", _) => pointer(&mut rt, &scout),
            ("screen reader", _) => assistive(&mut rt, &scout),
            (_, Some((_, code, key))) => {
                reach(&mut rt, SCOUT);
                if asking {
                    logical(&mut rt, key);
                } else {
                    physical(&mut rt, code, key, false);
                }
            }
            _ => unreachable!(),
        }
        let operation = [rules::remove_operation(ROOM, SCOUT)];
        if asking {
            assert_eq!(
                summaries(&mut rt),
                [(REMOVE.to_owned(), false)],
                "{case} {named}"
            );
            assert_eq!(crate::gate::take_attempted(), [], "{case} {named}");
            assert!(sent(&rt).is_empty(), "{case} {named} removed first");
            assert!(answer(&mut rt, 0, confirmed()), "{case} {named}");
            rt.frame(0.);
            assert_eq!(crate::gate::take_authorized(), operation, "{case} {named}");
            assert_eq!(admitted(&mut rt), [Press::Assistive], "{case} {named}");
        } else {
            assert_eq!(asks(&mut rt).len(), 0, "{case} {named} asked");
            assert_eq!(crate::gate::take_authorized(), operation, "{case} {named}");
            assert_eq!(admitted(&mut rt), [Press::Direct], "{case} {named}");
        }
        assert_eq!(sent(&rt), removed(&rt, SCOUT), "{case} {named}");
        settle(&mut rt, 6);
        assert_eq!(sent(&rt), removed(&rt, SCOUT), "{case} {named} sent again");
        assert_eq!(admitted(&mut rt), [], "{case} {named}");
        assert_eq!(spoken(&mut rt), NOTHING, "{case} {named}");
    }
}

// A held key's repeat, a window that hasn't settled and a window a script
// drives neither ask nor write, for Add or for a removal.
#[test]
fn a_repeat_an_unsettled_or_a_look_only_press_asks_and_writes_nothing() {
    for adding in [true, false] {
        for case in [
            "unsettled screen reader",
            "unsettled logical key",
            "look-only screen reader",
            "logical repeat",
            "physical repeat",
        ] {
            let mut rt = checked();
            let (control, letter, code) = if adding {
                propose(&mut rt, FINCH);
                (add_key(&rt), "a", PhysicalKeyCode::KeyA)
            } else {
                (cross(&rt, SCOUT), "x", PhysicalKeyCode::KeyX)
            };
            if adding {
                focus_members(&mut rt);
            } else {
                reach(&mut rt, SCOUT);
            }
            rt.update(|s, _| match case {
                "unsettled screen reader" | "unsettled logical key" => {
                    *s.windows.first_mut().gate = Gate::default()
                }
                "look-only screen reader" => s.windows.first_mut().gate.look_only(),
                _ => {}
            });
            crate::gate::take_attempted();
            let key = Key::Text(letter.into());
            match case {
                "unsettled logical key" => logical(&mut rt, key),
                "logical repeat" => {
                    rt.repeat_key(KeyEvent {
                        key,
                        mods: Mods::default(),
                    });
                    settle(&mut rt, 2);
                }
                "physical repeat" => physical(&mut rt, code, key, true),
                _ => assistive(&mut rt, &control),
            }
            settle(&mut rt, 4);
            let action = if adding { "Add" } else { "removal" };
            assert_eq!(asks(&mut rt).len(), 0, "{action}: {case} asked");
            assert_eq!(crate::gate::take_attempted(), [], "{action}: {case}");
            assert!(sent(&rt).is_empty(), "{action}: {case} sent");
            assert_eq!(spoken(&mut rt), NOTHING, "{action}: {case}");
            if adding {
                assert_eq!(proposal(&rt).as_deref(), Some(FINCH), "{case}");
            }
        }
    }
}

// A second press that would ask, made while a check waits, says a check is
// already open and asks nothing; the first check still writes once.
#[test]
fn a_second_press_while_a_check_waits_says_one_is_already_open() {
    for adding in [true, false] {
        let mut rt = checked();
        if adding {
            propose(&mut rt, FINCH);
            let add = add_key(&rt);
            assistive(&mut rt, &add);
            focus_members(&mut rt);
            logical(&mut rt, Key::Text("a".into()));
        } else {
            let scout = cross(&rt, SCOUT);
            assistive(&mut rt, &scout);
            reach(&mut rt, SCOUT);
            logical(&mut rt, Key::Text("x".into()));
            assistive(&mut rt, &scout);
        }
        let action = if adding { "Add" } else { "removal" };
        assert_eq!(asks(&mut rt).len(), 1, "{action}: asked twice");
        let again = if adding { 1 } else { 2 };
        assert_eq!(spoken(&mut rt), vec![ALREADY_OPEN; again], "{action}");
        assert!(sent(&rt).is_empty(), "{action}");
        assert!(answer(&mut rt, 0, confirmed()));
        rt.frame(0.);
        let expected = if adding {
            invited(&rt, FINCH)
        } else {
            removed(&rt, SCOUT)
        };
        assert_eq!(sent(&rt), expected, "{action}");
        assert_eq!(admitted(&mut rt), [Press::Assistive], "{action}");
    }
}

// Without a connection a press that would ask says the computer can't
// confirm it, asks nothing, sends nothing, and leaves no sentence about a
// write that never went.
#[test]
fn a_press_that_would_ask_while_disconnected_says_so_and_sends_nothing() {
    for adding in [true, false] {
        for by_key in [false, true] {
            let mut rt = checked();
            rt.update(|s, _| *s.data.link = Link::Connecting);
            settle(&mut rt, 2);
            if adding {
                propose(&mut rt, FINCH);
                if by_key {
                    focus_members(&mut rt);
                    logical(&mut rt, Key::Text("a".into()));
                } else {
                    let add = add_key(&rt);
                    assistive(&mut rt, &add);
                }
            } else if by_key {
                reach(&mut rt, SCOUT);
                logical(&mut rt, Key::Delete);
            } else {
                let scout = cross(&rt, SCOUT);
                assistive(&mut rt, &scout);
            }
            settle(&mut rt, 4);
            let case = format!("adding {adding}, by key {by_key}");
            assert_eq!(asks(&mut rt).len(), 0, "{case}");
            assert_eq!(spoken(&mut rt), [UNAVAILABLE], "{case}");
            assert_eq!(crate::gate::take_attempted(), [], "{case}");
            assert!(sent(&rt).is_empty(), "{case}");
            assert_eq!(rt.state.picked_room_feed(FIRST).membership, None, "{case}");
            assert!(
                top_of(&rt, alfonso_core::panes::room::posting::NOT_CONNECTED).is_none(),
                "{case}"
            );
            if adding {
                assert_eq!(proposal(&rt).as_deref(), Some(FINCH), "{case}");
            }
        }
    }
}

/// Opens a check on Add for Finch, or on Scout's cross, by screen reader.
fn open_check(rt: &mut Runtime<App>, adding: bool) {
    let before = asks(rt).len();
    let control = if adding {
        if proposal(rt).is_none() {
            propose(rt, FINCH);
        }
        add_key(rt)
    } else {
        cross(rt, SCOUT)
    };
    assistive(rt, &control);
    assert_eq!(asks(rt).len(), before + 1, "the press asks one check");
}

/// What the check on Add for Finch, or on Scout's removal, sends once.
fn written(rt: &Runtime<App>, adding: bool) -> Vec<(Op, Vec<u8>)> {
    if adding {
        invited(rt, FINCH)
    } else {
        removed(rt, SCOUT)
    }
}

/// Lands a read of the recorded room in which Scout is replaced, at the
/// same row and under the same name, by a different member.
fn replace_scout(data: &mut Data, mut read: RoomRead) {
    let scout = read
        .members
        .iter_mut()
        .find(|member| member.name == SCOUT)
        .unwrap();
    scout.identity.session = "a-different-scout".into();
    scout.agent = Some("a-different-scout-agent".into());
    land(data, read);
}

// Each way a check ends sends nothing: a decline, an unavailable or lost
// answer, no answer within the wait, leaving the page, and what was
// pressed being replaced. A check that ran out of time or got no answer
// says so; one that something else ended says nothing. After a decline, a
// fresh press asks again and writes once.
#[test]
fn each_end_of_a_check_sends_nothing_and_a_fresh_press_still_works() {
    for adding in [true, false] {
        for (case, line) in [
            ("declined", Some(CANCELLED)),
            ("unavailable", Some(UNAVAILABLE)),
            ("lost", Some(UNAVAILABLE)),
            ("deadline", Some(UNAVAILABLE)),
            ("another page", None),
            ("replaced", None),
        ] {
            let mut rt = checked();
            open_check(&mut rt, adding);
            match case {
                "declined" => assert!(answer(&mut rt, 0, declined())),
                "unavailable" => assert!(answer(
                    &mut rt,
                    0,
                    Outcome::Unavailable {
                        reason: "busy".into()
                    }
                )),
                "lost" => asks(&mut rt)[0].lose(),
                "deadline" => {
                    rt.frame(291.);
                }
                "another page" => rt.update(|s, _| s.show_view_keyed("Flows")),
                _ if adding => propose(&mut rt, "Hazel"),
                _ => {
                    let read = read_now(&rt);
                    rt.update(move |s, _| replace_scout(&mut s.data, read));
                }
            }
            rt.frame(0.);
            let action = if adding { "Add" } else { "removal" };
            let expected: Vec<_> = line.into_iter().collect();
            assert_eq!(spoken(&mut rt), expected, "{action}: {case}");
            assert!(
                asks(&mut rt)[0].closed(),
                "{action}: {case}: the window still waits for the answer"
            );
            if !asks(&mut rt)[0].cancelled() && matches!(case, "another page" | "replaced") {
                panic!("{action}: {case}: the check did not end");
            }
            answer_if_open(&mut rt, 0);
            settle(&mut rt, 6);
            assert!(sent(&rt).is_empty(), "{action}: {case} sent");
            assert_eq!(crate::gate::take_authorized(), [], "{action}: {case}");
            assert_eq!(spoken(&mut rt), expected, "{action}: {case}: said again");
            if case == "replaced" && adding {
                assert_eq!(
                    proposal(&rt).as_deref(),
                    Some("Hazel"),
                    "the newer proposal"
                );
            }
            if case == "declined" {
                open_check(&mut rt, adding);
                assert!(answer(&mut rt, 1, confirmed()));
                rt.frame(0.);
                assert_eq!(sent(&rt), written(&rt, adding), "{action}: the fresh press");
                assert_eq!(admitted(&mut rt), [Press::Assistive], "{action}");
            }
        }
    }
}

/// Confirms check `at` if it is still there to answer: a check that ended
/// takes no answer, and one confirmed late must still send nothing.
fn answer_if_open(rt: &mut Runtime<App>, at: usize) {
    let now = crate::gate::now(&rt.state);
    let asked = &mut asks(rt)[at];
    if asked.closed() {
        return;
    }
    asked.answer(confirmed(), now);
}

// Another window becoming active ends a check waiting in the first, and
// its later answer sends nothing.
#[test]
fn another_window_becoming_active_ends_the_check() {
    use crate::screen_tests::window_draws::in_window;
    for adding in [true, false] {
        let mut rt = checked();
        open_check(&mut rt, adding);
        crate::windows::let_tests_open_windows();
        rt.update(crate::windows::new_window);
        settle(&mut rt, 2);
        let second = rt.shared_window_keys()[0].to_owned();
        in_window(&mut rt, &second, |s, tx| crate::gate::focus(s, true, tx));
        rt.frame(0.);
        assert!(asks(&mut rt)[0].cancelled(), "adding {adding}");
        assert!(!answer(&mut rt, 0, confirmed()), "adding {adding}");
        settle(&mut rt, 4);
        rt.with_window(&second, |window| settle(window, 2));
        assert!(sent(&rt).is_empty(), "adding {adding}");
        assert_eq!(crate::gate::take_authorized(), [], "adding {adding}");
        assert_eq!(spoken(&mut rt), NOTHING, "adding {adding}");
    }
}

// Dropping the proposal and proposing the same Alfonso again while a check
// waits is a new proposal: the old check's confirmation invites no one,
// the new proposal stays, and a fresh press invites once.
#[test]
fn proposing_the_same_alfonso_again_while_a_check_waits_needs_a_fresh_press() {
    for by_keys in [false, true] {
        let mut rt = checked();
        open_check(&mut rt, true);
        if by_keys {
            // The person's own Cancel and the picker's pick, which open no
            // check, in one go between two polls.
            rt.update(|s, _| {
                s.data.update_room_feed(ROOM, |feed, _| {
                    rules::cancel_invite(feed);
                    rules::propose_invitee(feed, FINCH);
                })
            });
        } else {
            focus_members(&mut rt);
            logical(&mut rt, Key::Text("c".into()));
            assert_eq!(proposal(&rt), None);
            propose(&mut rt, FINCH);
        }
        rt.frame(0.);
        assert_eq!(proposal(&rt).as_deref(), Some(FINCH));
        assert!(asks(&mut rt)[0].cancelled(), "by keys {by_keys}");
        answer_if_open(&mut rt, 0);
        settle(&mut rt, 4);
        assert!(
            sent(&rt).is_empty(),
            "by keys {by_keys}: the old check invited"
        );
        assert_eq!(crate::gate::take_authorized(), [], "by keys {by_keys}");
        assert_eq!(
            proposal(&rt).as_deref(),
            Some(FINCH),
            "the ended check dropped the newer proposal"
        );
        open_check(&mut rt, true);
        assert!(answer(&mut rt, 1, confirmed()));
        rt.frame(0.);
        settle(&mut rt, 4);
        assert_eq!(sent(&rt), invited(&rt, FINCH), "by keys {by_keys}");
        assert_eq!(admitted(&mut rt), [Press::Assistive], "by keys {by_keys}");
        assert_eq!(proposal(&rt), None);
    }
}

// Picking another room in the room list ends a check waiting in the room
// that was shown, even once the first room is picked again.
#[test]
fn picking_another_room_ends_the_check() {
    for adding in [true, false] {
        let mut rt = checked();
        open_check(&mut rt, adding);
        let other = rt
            .state
            .data
            .rooms
            .rows
            .keys()
            .find(|id| id.as_str() != ROOM)
            .unwrap()
            .clone();
        rt.update(move |s, _| s.windows.first_mut().panes.room_list.pick(other));
        settle(&mut rt, 2);
        rt.update(|s, _| s.windows.first_mut().panes.room_list.pick(ROOM.into()));
        settle(&mut rt, 2);
        assert!(asks(&mut rt)[0].cancelled(), "adding {adding}");
        answer_if_open(&mut rt, 0);
        settle(&mut rt, 4);
        assert!(sent(&rt).is_empty(), "adding {adding}");
        assert_eq!(crate::gate::take_authorized(), [], "adding {adding}");
    }
}

// The chair and the person have no cross, and the removal keys on their
// rows ask nothing and send nothing.
#[test]
fn the_chair_and_the_person_cannot_be_removed_by_any_press() {
    let mut rt = checked();
    let mut read = read_now(&rt);
    // The recorded room holds the person under their own name.
    let person = read
        .members
        .iter()
        .find(|member| member.role == "human")
        .expect("the person is in the room")
        .name
        .clone();
    let mut chair = alfonso_like_scout(&read, "Chair");
    chair.role = "chair".into();
    read.members.push(chair);
    rt.update(move |s, _| land(&mut s.data, read));
    settle(&mut rt, 3);
    assert!(button(&rt, "Remove Chair from this room").is_none());
    assert!(button(&rt, "Remove You from this room").is_none());
    for name in ["Chair", person.as_str()] {
        for (code, key) in [
            (PhysicalKeyCode::Delete, Key::Delete),
            (PhysicalKeyCode::KeyX, Key::Text("x".into())),
        ] {
            reach(&mut rt, name);
            logical(&mut rt, key.clone());
            physical(&mut rt, code, key, false);
        }
    }
    settle(&mut rt, 4);
    assert_eq!(asks(&mut rt).len(), 0);
    assert_eq!(crate::gate::take_attempted(), []);
    assert!(sent(&rt).is_empty());
    assert_eq!(spoken(&mut rt), NOTHING);
}

// A removal check waits on the member it was pressed for, not on a row:
// once that member leaves and the next one slides into the row, the old
// check removes no one, and a fresh press on the cross now in that row
// removes the member it shows.
#[test]
fn after_the_rows_move_a_fresh_removal_acts_on_the_member_now_shown() {
    let mut rt = checked();
    join(&mut rt, &["Ada", "Bea"]);
    let row = cross(&rt, "Ada");
    assistive(&mut rt, &row);
    assert_eq!(summaries(&mut rt), [(REMOVE.to_owned(), false)]);
    let mut read = read_now(&rt);
    read.members.retain(|member| member.name != "Ada");
    rt.update(move |s, _| land(&mut s.data, read));
    settle(&mut rt, 3);
    assert_eq!(cross(&rt, "Bea"), row, "Bea did not slide into Ada's row");
    assert!(asks(&mut rt)[0].cancelled(), "the check outlived Ada's row");
    answer_if_open(&mut rt, 0);
    settle(&mut rt, 4);
    assert!(
        sent(&rt).is_empty(),
        "the old check took the row's new member"
    );
    assert_eq!(crate::gate::take_authorized(), []);

    assistive(&mut rt, &row);
    assert_eq!(asks(&mut rt).len(), 2);
    assert!(answer(&mut rt, 1, confirmed()));
    rt.frame(0.);
    assert_eq!(sent(&rt), removed(&rt, "Bea"));
    assert_eq!(
        crate::gate::take_authorized(),
        [rules::remove_operation(ROOM, "Bea")]
    );
}

// With two members who can be removed, a check on the first one's cross
// still removes that member, once, after the keyboard moved to the
// second. A check from the removal key on the first one's row ends when
// the keyboard leaves that row: it admits nothing and sends nothing.
#[test]
fn a_cross_check_outlasts_a_keyboard_move_but_a_key_check_does_not() {
    for by_key in [false, true] {
        let mut rt = checked();
        join(&mut rt, &["Ada"]);
        reach(&mut rt, "Ada");
        if by_key {
            logical(&mut rt, Key::Text("x".into()));
        } else {
            let row = cross(&rt, "Ada");
            assistive(&mut rt, &row);
        }
        assert_eq!(
            summaries(&mut rt),
            [(REMOVE.to_owned(), false)],
            "by key {by_key}"
        );
        reach(&mut rt, SCOUT);
        answer_if_open(&mut rt, 0);
        rt.frame(0.);
        settle(&mut rt, 4);
        if by_key {
            assert!(
                asks(&mut rt)[0].cancelled(),
                "the key check outlived its row"
            );
            assert_eq!(admitted(&mut rt), []);
            assert_eq!(crate::gate::take_authorized(), []);
            assert!(sent(&rt).is_empty(), "the key check removed someone");
        } else {
            assert_eq!(admitted(&mut rt), [Press::Assistive]);
            assert_eq!(
                crate::gate::take_authorized(),
                [rules::remove_operation(ROOM, "Ada")]
            );
            assert_eq!(sent(&rt), removed(&rt, "Ada"));
        }
    }
}

/// Lands `read` with `edit` made to it.
fn edited(read: &RoomRead, edit: impl FnOnce(&mut RoomRead)) -> RoomRead {
    let mut read = read.clone();
    edit(&mut read);
    read
}

// Two changes from the connection taken in one poll, the first changing
// what was pressed for and the second putting it back, still end the
// check: Finch seated in the room or the room closed to invitations, or
// the fleet renaming Finch, for Add; Scout leaving or the room leaving the
// list, for a removal.
#[test]
fn a_change_put_back_within_one_batch_of_arrivals_ends_the_check() {
    for (adding, case) in [
        (true, "seated"),
        (true, "closed"),
        (true, "renamed"),
        (false, "left"),
        (false, "room gone"),
    ] {
        let mut rt = checked();
        let _link = live(&mut rt);
        open_check(&mut rt, adding);
        let read = read_now(&rt);
        let restored = read.clone();
        let changed = match case {
            "seated" => Some(edited(&read, |read| {
                let mut finch = alfonso_like_scout(read, FINCH);
                finch.agent = Some("agent_finch".into());
                read.members.push(finch);
            })),
            "closed" => Some(edited(&read, |read| read.can_post = false)),
            "left" => Some(edited(&read, |read| {
                read.members.retain(|member| member.name != SCOUT)
            })),
            _ => None,
        };
        match (changed, case) {
            (Some(changed), _) => {
                queue(&rt, move |data| land(data, changed));
                queue(&rt, move |data| land(data, read));
            }
            (None, "renamed") => {
                queue(&rt, |data| {
                    data.fleet
                        .agents
                        .get_mut("agent_finch")
                        .unwrap()
                        .display_name = "Interim name".into();
                });
                queue(&rt, |data| {
                    data.fleet
                        .agents
                        .get_mut("agent_finch")
                        .unwrap()
                        .display_name = FINCH.into();
                });
            }
            _ => {
                let room = rt.state.data.rooms.rows[ROOM].clone();
                queue(&rt, |data| {
                    data.rooms.rows.remove(ROOM);
                });
                queue(&rt, move |data| {
                    data.rooms.rows.insert(ROOM.into(), room);
                });
            }
        }
        rt.frame(0.);
        // Everything the check was pressed for is as it was by this poll.
        assert_eq!(read_now(&rt), restored, "{case}");
        assert!(rt.state.data.rooms.rows.contains_key(ROOM), "{case}");
        assert_eq!(
            rt.state.data.fleet.name("agent_finch"),
            Some(FINCH),
            "{case}"
        );
        if adding {
            assert_eq!(proposal(&rt).as_deref(), Some(FINCH), "{case}");
        }
        assert!(
            asks(&mut rt)[0].cancelled(),
            "{case}: the check still waits"
        );
        answer_if_open(&mut rt, 0);
        settle(&mut rt, 4);
        assert!(sent(&rt).is_empty(), "{case} sent");
        assert_eq!(crate::gate::take_authorized(), [], "{case}");
        assert_eq!(spoken(&mut rt), NOTHING, "{case}");
    }
}

// What doesn't change the invitation or the member pressed for leaves the
// check to finish, once: the same read landing again, a new post in the
// room, another room's counts, and another Alfonso renamed.
#[test]
fn a_reread_a_new_post_or_another_change_leaves_the_check_to_finish() {
    for adding in [true, false] {
        for case in ["same read", "new post", "another room", "another Alfonso"] {
            let mut rt = checked();
            let _link = live(&mut rt);
            open_check(&mut rt, adding);
            let read = read_now(&rt);
            match case {
                "same read" => {
                    let again = read.clone();
                    queue(&rt, move |data| land(data, again));
                    queue(&rt, move |data| land(data, read));
                }
                "new post" => {
                    let posted = edited(&read, |read| {
                        let seq = read.served + 1;
                        read.events.push(RoomEvent {
                            seq,
                            send_id: None,
                            at: None,
                            author: None,
                            written_on: None,
                            what: Happening::Post {
                                text: "The north trail is clear.".into(),
                                reply_to: None,
                                urgent: false,
                                verified_words: Vec::new(),
                            },
                            deliver: None,
                        });
                        read.served = seq;
                    });
                    queue(&rt, move |data| land(data, posted));
                }
                "another room" => {
                    let other = rt
                        .state
                        .data
                        .rooms
                        .rows
                        .keys()
                        .find(|id| id.as_str() != ROOM)
                        .unwrap()
                        .clone();
                    queue(&rt, move |data| data.apply_room_counts(&other, 4, 1));
                }
                _ => queue(&rt, |data| {
                    data.fleet
                        .agents
                        .get_mut("agent_hazel")
                        .unwrap()
                        .display_name = "Hazel Two".into();
                }),
            }
            rt.frame(0.);
            let action = if adding { "Add" } else { "removal" };
            assert!(
                !asks(&mut rt)[0].closed(),
                "{action}: {case} ended the check"
            );
            assert!(answer(&mut rt, 0, confirmed()));
            rt.frame(0.);
            settle(&mut rt, 4);
            assert_eq!(sent(&rt), written(&rt, adding), "{action}: {case}");
            assert_eq!(admitted(&mut rt), [Press::Assistive], "{action}: {case}");
            assert_eq!(spoken(&mut rt), NOTHING, "{action}: {case}");
        }
    }
}

#[test]
fn a_member_press_cannot_cross_a_replaced_proposal() {
    check_replaced_member(true);
}

#[test]
fn a_member_press_cannot_cross_a_replaced_member() {
    check_replaced_member(false);
}

fn check_replaced_member(adding: bool) {
    let mut rt = checked();
    let key = if adding {
        propose(&mut rt, FINCH);
        add_key(&rt)
    } else {
        join(&mut rt, &["Ada", "Bea"]);
        cross(&rt, "Ada")
    };
    let (x, y) = centre(&rt, &key);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    if adding {
        propose(&mut rt, "Hazel");
    } else {
        let mut read = read_now(&rt);
        read.members.retain(|member| member.name != "Ada");
        rt.update(move |s, _| land(&mut s.data, read));
        settle(&mut rt, 3);
    }
    let next = if adding {
        add_key(&rt)
    } else {
        cross(&rt, "Bea")
    };
    assert_eq!(centre(&rt, &next), (x, y));
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(sent(&rt).is_empty(), "adding {adding}: {:?}", sent_ops(&rt));
    assert!(asks(&mut rt).is_empty());
    assert_eq!(crate::gate::take_authorized(), []);
    rt.frame(1.);
    pointer(&mut rt, &next);
    let expected = if adding {
        invited(&rt, "Hazel")
    } else {
        removed(&rt, "Bea")
    };
    assert_eq!(sent(&rt), expected);
}

fn centre(rt: &Runtime<App>, key: &str) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, key).expect("member action");
    (x + w / 2., y + h / 2.)
}

#[test]
fn changing_and_restoring_the_room_title_cancels_the_invitation() {
    check_replaced_title(true);
}

#[test]
fn changing_and_restoring_the_room_title_cancels_the_removal() {
    check_replaced_title(false);
}

fn check_replaced_title(adding: bool) {
    let mut rt = checked();
    let _link = live(&mut rt);
    open_check(&mut rt, adding);
    let title = rt.state.data.rooms.rows[ROOM].title.clone();
    queue(&rt, |data| {
        data.rooms.rows.get_mut(ROOM).unwrap().title = "Temporary room".into()
    });
    queue(&rt, move |data| {
        data.rooms.rows.get_mut(ROOM).unwrap().title = title
    });
    rt.frame(0.);
    answer_if_open(&mut rt, 0);
    settle(&mut rt, 3);
    assert!(sent(&rt).is_empty(), "adding {adding}: {:?}", sent_ops(&rt));
    assert!(asks(&mut rt)[0].cancelled());
}

#[test]
fn an_invitee_leaving_and_returning_in_one_poll_ends_the_member_check() {
    let mut rt = checked();
    let _link = live(&mut rt);
    open_check(&mut rt, true);
    let finch = rt.state.data.fleet.agents["agent_finch"].clone();
    queue(&rt, |data| {
        data.fleet.agents.remove("agent_finch");
    });
    queue(&rt, move |data| {
        data.fleet.agents.insert("agent_finch".into(), finch);
    });
    rt.frame(0.);
    answer_if_open(&mut rt, 0);
    settle(&mut rt, 3);
    assert!(sent(&rt).is_empty(), "{:?}", sent_ops(&rt));
    assert!(asks(&mut rt)[0].cancelled());
}

/// Picks the first Alfonso the open invitation picker offers, by pointer,
/// and gives the name it proposed.
fn pick_invitee(rt: &mut Runtime<App>) -> String {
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
        .expect("the picker offers an Alfonso");
    let name = row.label.unwrap().strip_prefix("Add ").unwrap().to_owned();
    click(rt, row.rect);
    settle(rt, 3);
    assert_eq!(proposal(rt).as_deref(), Some(name.as_str()));
    name
}

// Opening the picker and proposing, dropping a proposal by its button or
// key, and the arrow keys reaching members ask nothing and send nothing,
// whatever kind of press they are.
#[test]
fn proposing_dropping_and_reaching_members_ask_nothing() {
    let mut rt = checked();
    let pane = members(&rt);
    assistive(&mut rt, &format!("invite-member-{pane}"));
    settle(&mut rt, 2);
    pick_invitee(&mut rt);
    assistive(&mut rt, &format!("cancel-member-{pane}"));
    settle(&mut rt, 2);
    assert_eq!(proposal(&rt), None);
    focus_members(&mut rt);
    logical(&mut rt, Key::Text("i".into()));
    pick_invitee(&mut rt);
    focus_members(&mut rt);
    logical(&mut rt, Key::Text("c".into()));
    assert_eq!(proposal(&rt), None);
    reach(&mut rt, SCOUT);
    logical(&mut rt, Key::End);
    logical(&mut rt, Key::Up);
    settle(&mut rt, 4);
    assert_eq!(asks(&mut rt).len(), 0);
    assert_eq!(crate::gate::take_attempted(), []);
    assert!(sent(&rt).is_empty());
    assert_eq!(spoken(&mut rt), NOTHING);
}

// A Members pane that shows only a count, or a window that has gone on to
// another room, offers neither Add nor a cross: the keys that would add
// or remove do nothing there, from the person's keyboard or not.
#[test]
fn a_count_only_pane_or_another_room_neither_asks_nor_writes() {
    for case in ["count", "another room"] {
        for adding in [true, false] {
            let mut rt = checked();
            rt.update(|s, _| crate::pane_alone(s, Component::RoomMembers));
            settle(&mut rt, 3);
            if adding {
                propose(&mut rt, FINCH);
                focus_members(&mut rt);
            } else {
                reach(&mut rt, SCOUT);
            }
            if case == "count" {
                rt.set_viewport((760., 140.), 1.);
                settle(&mut rt, 3);
                assert!(top_of(&rt, "2 · 2 in the room").is_some(), "the count");
            } else {
                let other = rt
                    .state
                    .data
                    .rooms
                    .rows
                    .keys()
                    .find(|id| id.as_str() != ROOM)
                    .unwrap()
                    .clone();
                rt.update(move |s, _| s.windows.first_mut().panes.room_list.pick(other));
                settle(&mut rt, 3);
            }
            assert_eq!(
                rt.elements()
                    .into_iter()
                    .find(|e| e.focused && !e.exiting)
                    .and_then(|e| e.key),
                Some(pane_key(members(&rt))),
                "{case}: the pane lost the keyboard"
            );
            let (letter, code) = if adding {
                ("a", PhysicalKeyCode::KeyA)
            } else {
                ("x", PhysicalKeyCode::KeyX)
            };
            logical(&mut rt, Key::Text(letter.into()));
            physical(&mut rt, code, Key::Text(letter.into()), false);
            settle(&mut rt, 4);
            let action = if adding { "Add" } else { "removal" };
            assert_eq!(asks(&mut rt).len(), 0, "{action}: {case}");
            assert_eq!(crate::gate::take_attempted(), [], "{action}: {case}");
            assert!(sent(&rt).is_empty(), "{action}: {case}");
            assert_eq!(spoken(&mut rt), NOTHING, "{action}: {case}");
        }
    }
}
