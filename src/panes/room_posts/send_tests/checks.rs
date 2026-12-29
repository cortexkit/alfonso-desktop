//! Agree and Try again when the press may not be the person's own: what
//! asks the computer check, what passes the input gate and when, what goes
//! out, and which changes end a check still waiting. Each count is kept
//! apart: the checks asked, the presses the gate passed, and the requests
//! that went.

use alfonso_core::gate::Press;
use alfonso_core::panes::room::posting;
use alfonso_core::wire::rooms::{self as wire, EventFailure, Happening, RoomRead};
use alfonso_core::wire::{Link, Op};
use rune::accesskit::Action;
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use serde_json::Value;
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

use super::{
    Answer, ROOM, agree_on, agreements, arrived, key, leave_room, mark_key, newest_pending,
    one_event_more, physical, physical_a, point_at, room_read, room_window, sent, wait, write,
};
use crate::screen_tests::{click, rect_of, settle};
use crate::source::Data;
use crate::source::connection::testing::LinkControl;
use crate::source::screen_reader::{Asked, Recorder};
use crate::state::{App, FIRST, WindowId};

const UNAVAILABLE: &str =
    "This computer can\u{2019}t confirm the action right now. Nothing was sent.";
const CANCELLED: &str = "Action cancelled.";
/// The words each check shows the person.
const AGREE: &str = "Agree with the selected room post";
const RETRY_POST: &str = "Retry the selected room post";
const RETRY_AGREEMENT: &str = "Retry the selected room agreement";
/// The post the tests agree with, which someone else wrote.
const POST: u64 = 5;
/// A room made for a test, with the shown room's title and posts.
const OTHER: &str = "rm_twin_words";

/// Start with one room and a clear press log. The recorder and the app
/// use the same connection number so a reconnect invalidates old checks.
fn checked(answer: Answer) -> (Runtime<App>, u64) {
    let (mut rt, pane) = room_window(answer);
    rt.update(|s, _| {
        *s.data.link = Link::Connected {
            modules: 4,
            ready: 4,
        };
        s.data.sign_ins_transport_epoch = Some(8);
        s.screen_reader.recorded = Some(Recorder::new(8));
    });
    settle(&mut rt, 2);
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    (rt, pane)
}

fn recorder(rt: &mut Runtime<App>) -> &mut Recorder {
    rt.state.screen_reader.recorded.as_mut().unwrap()
}

fn asks(rt: &mut Runtime<App>) -> &mut Vec<Asked> {
    &mut recorder(rt).asks
}

/// Each check's words and whether its answer could stand for a later
/// action, as the connection was given them.
fn summaries(rt: &mut Runtime<App>) -> Vec<(String, bool)> {
    asks(rt)
        .iter()
        .map(|asked| (asked.summary.clone(), asked.reuse))
        .collect()
}

fn spoken(rt: &mut Runtime<App>) -> Vec<(WindowId, &'static str)> {
    recorder(rt).spoken.clone()
}

/// The kind of each press that passed the gate for a write since the last
/// call.
fn admitted(rt: &mut Runtime<App>) -> Vec<Press> {
    std::mem::take(&mut recorder(rt).admitted)
}

fn first(rt: &Runtime<App>) -> WindowId {
    rt.state.windows.first_id()
}

/// Answers check `at` now, by the gate's clock. Whether the window still
/// waited for that answer.
fn answer(rt: &mut Runtime<App>, at: usize, outcome: Outcome) -> bool {
    let now = crate::gate::now(&rt.state);
    asks(rt)[at].answer(outcome, now)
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

/// Every write that went to the connection, leaving out the read marks a
/// changed unread count makes.
fn writes(rt: &Runtime<App>) -> Vec<(Op, Value)> {
    sent(rt)
        .into_iter()
        .filter(|(op, _)| *op != Op::CoreRoomMarkRead)
        .collect()
}

/// Each request that went under the send id `id`, as its bytes.
fn tries(rt: &Runtime<App>, id: &str) -> Vec<Vec<u8>> {
    let calls = rt.state.room_calls.as_ref().unwrap();
    calls
        .sent
        .iter()
        .filter(|(_, bytes)| {
            serde_json::from_slice::<Value>(bytes).unwrap()["params"]["sendId"] == id
        })
        .map(|(_, bytes)| bytes.clone())
        .collect()
}

/// Asserts that nothing was put to the gate or passed it since the last
/// look.
fn assert_nothing_passed(rt: &mut Runtime<App>, case: &str) {
    assert_eq!(crate::gate::take_attempted(), [], "{case}");
    assert_eq!(crate::gate::take_authorized(), [], "{case}");
    assert_eq!(admitted(rt), [], "{case}");
}

/// A screen reader's press on the control keyed `key`, and the frame after.
fn reader(rt: &mut Runtime<App>, key: &str) {
    assert!(
        rt.accessibility_action(key, Action::Click, None),
        "{key} took no press"
    );
    rt.frame(0.);
}

/// Puts the keyboard on the control keyed `key`.
fn focus(rt: &mut Runtime<App>, key: String) {
    rt.update(move |_, tx| tx.focus(key, true));
    settle(rt, 2);
}

/// The menu item labelled `label` in the window's open menu.
fn menu_item(rt: &Runtime<App>, label: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.role == "menuitem" && e.label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("no menu item {label:?}"))
}

/// Shows, in place of the room, a room with the same title holding the
/// same posts under the same numbers.
fn show_twin(s: &mut App) {
    let mut twin = s.data.rooms.rows[ROOM].clone();
    twin.id = OTHER.into();
    let read = s
        .picked_room_feed(FIRST)
        .read
        .clone()
        .expect("a read is held")
        .expect("the read worked");
    s.data.rooms.rows.insert(OTHER.into(), twin.clone());
    s.windows.first_mut().panes.room_list.pick(OTHER.into());
    let (feed, writes) = s.data.sample_room_feed(OTHER);
    feed.begin_follow(writes, &twin);
    feed.apply_follow(writes, OTHER, Ok((read, Vec::new())), None);
}

fn shown_room(data: &mut Data) -> &mut wire::Room {
    data.rooms.rows.get_mut(ROOM).unwrap()
}

/// Gives post `seq` in `read` other words.
fn reword(read: &mut RoomRead, seq: u64) {
    let event = read.events.iter_mut().find(|e| e.seq == seq).unwrap();
    let Happening::Post { text, .. } = &mut event.what else {
        panic!("post {seq} is a post");
    };
    text.push_str(" Edited.");
}

/// Adds the person's own agreement with post `seq` to `read`, under the
/// request `id` when it came from this computer.
fn agreed_by_the_person(read: &mut RoomRead, seq: u64, id: Option<String>) {
    let mut signal = read
        .events
        .iter()
        .find(|e| e.seq == seq)
        .expect("the post is held")
        .clone();
    signal.seq = read.events.last().unwrap().seq + 1;
    signal.send_id = id;
    let author = signal
        .author
        .get_or_insert_with(|| read.members[0].identity.clone().into());
    author.identity.harness = "ck-operator".into();
    author.identity.session = "operator".into();
    signal.what = Happening::Signal {
        kind: posting::AGREE.into(),
        target: Some(seq),
        note: None,
    };
    read.served = signal.seq;
    read.events.push(signal);
}

/// The ways a press reaches Agree on a post.
#[derive(Clone, Copy, Debug, PartialEq)]
enum How {
    /// A click on Agree in the post's bar.
    Click,
    /// The person's own `a`, its physical key behind it.
    PhysicalA,
    /// `a` with no physical key behind it.
    LogicalA,
    /// A screen reader's press on Agree in the post's bar.
    Reader,
    /// A click on Agree in the menu of the post's More button.
    MenuClick,
    /// A screen reader's press on Agree in that menu.
    MenuReader,
}

use How::{Click, LogicalA, MenuClick, MenuReader, PhysicalA, Reader};

impl How {
    /// Whether the person's own pointer or keyboard pressed: it agrees at
    /// once.
    fn direct(self) -> bool {
        matches!(self, Click | PhysicalA | MenuClick)
    }
}

/// Agrees with post `seq` of pane `pane` by `how`: the pointer on the post
/// first, and for a key, the keyboard on the pane and its two presses.
fn agree_by(rt: &mut Runtime<App>, pane: u64, seq: u64, how: How) {
    if matches!(how, PhysicalA | LogicalA) {
        focus(rt, crate::holder::pane_key(pane));
    }
    point_at(rt, seq);
    match how {
        PhysicalA => {
            physical_a(rt);
            physical_a(rt);
        }
        LogicalA => {
            for _ in 0..2 {
                key(rt, Key::Text("a".into()), Mods::default());
            }
        }
        Click => {
            click(
                rt,
                rect_of(rt, &agree_on(pane, seq)).expect("Agree is drawn"),
            );
            settle(rt, 2);
        }
        Reader => reader(rt, &agree_on(pane, seq)),
        MenuClick | MenuReader => {
            let more = rect_of(rt, &format!("room-post-more-{pane}-{seq}")).expect("More");
            click(rt, more);
            settle(rt, 2);
            let item = menu_item(rt, "Agree");
            if how == MenuClick {
                click(rt, item.rect);
            } else {
                reader(rt, item.key.as_deref().expect("a keyed menu item"));
            }
            settle(rt, 3);
        }
    }
}

/// Asks one check for Agree on [`POST`] by a screen reader's press.
fn open_agree_check(rt: &mut Runtime<App>, pane: u64) {
    let before = asks(rt).len();
    agree_by(rt, pane, POST, Reader);
    assert_eq!(asks(rt).len(), before + 1, "Agree asked no check");
    assert_eq!(summaries(rt)[before], (AGREE.to_owned(), false));
}

/// Asserts that the one write so far is an agreement with post `seq` in
/// `room` under a send id of its own, which the gate passed once as a
/// `press`.
fn assert_agreed(rt: &mut Runtime<App>, room: &str, seq: u64, press: Press, case: &str) {
    assert_eq!(
        crate::gate::take_authorized(),
        [posting::agree(room, seq)],
        "{case}"
    );
    assert_eq!(admitted(rt), [press], "{case}");
    let writes = writes(rt);
    assert_eq!(writes.len(), 1, "{case}: {writes:?}");
    let (op, body) = &writes[0];
    let id = body["params"]["sendId"].as_str().unwrap_or_default();
    assert!(!id.is_empty(), "{case}: the agreement has no send id");
    assert_eq!(
        (*op, &body["params"]),
        (
            Op::CoreRoomSignal,
            &wire::signal_params(room, posting::AGREE, Some(seq), id)
        ),
        "{case}"
    );
}

/// Confirms check `at` and asserts that it agreed with [`POST`] in `room`
/// once, as a screen reader's press, and that nothing more went later.
fn confirm_agrees(rt: &mut Runtime<App>, at: usize, room: &str, case: &str) {
    assert!(answer(rt, at, confirmed()), "{case}: the check had ended");
    rt.frame(0.);
    assert_agreed(rt, room, POST, Press::Assistive, case);
    settle(rt, 6);
    assert_eq!(writes(rt).len(), 1, "{case} sent again");
}

// A click on Agree, in the post's bar or its menu, and the second press of
// the person's own `a` agree at once. A screen reader's press, and `a` with no physical key
// behind it, ask one computer check first: until it is confirmed nothing
// passes the gate, no agreement is made ready and nothing goes; then the
// agreement goes once, with a send id made only then. The menu closes as
// before.
#[test]
fn agree_by_each_kind_of_press_asks_once_or_agrees_at_once() {
    for how in [Click, PhysicalA, LogicalA, Reader, MenuClick, MenuReader] {
        let case = format!("{how:?}");
        let (mut rt, pane) = checked(Answer::Taken);
        agree_by(&mut rt, pane, POST, how);
        assert!(
            rt.state.windows.first().menu.is_none(),
            "{case}: the menu stayed open"
        );
        if how.direct() {
            assert_eq!(summaries(&mut rt), [], "{case} asked");
            assert_agreed(&mut rt, ROOM, POST, Press::Direct, &case);
            settle(&mut rt, 6);
            assert_eq!(writes(&rt).len(), 1, "{case} sent again");
        } else {
            assert_eq!(summaries(&mut rt), [(AGREE.to_owned(), false)], "{case}");
            settle(&mut rt, 4);
            assert_nothing_passed(&mut rt, &format!("{case} before the answer"));
            assert_eq!(writes(&rt), [], "{case} before the answer");
            assert!(
                rt.state.data.room_writes.pending(ROOM).is_empty(),
                "{case}: an agreement was made ready before the answer"
            );
            confirm_agrees(&mut rt, 0, ROOM, &case);
        }
        assert_eq!(agreements(&rt), [Some(POST)], "{case}");
        assert_eq!(
            summaries(&mut rt).len(),
            usize::from(!how.direct()),
            "{case}"
        );
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// A check on Agree that is declined, whose answer is lost or comes too
// late, or that the person's own click, a menu opening or a dialog opening
// over the pane ends, passes nothing at the gate, sends nothing and takes
// no late answer. After any of these but the click, which agrees once
// itself, a fresh press asks again and agrees once.
#[test]
fn an_ended_agree_check_sends_nothing_and_a_fresh_press_agrees_once() {
    for case in [
        "declined",
        "lost",
        "timed out",
        "direct press",
        "menu opened",
        "dialog opened",
    ] {
        let (mut rt, pane) = checked(Answer::Taken);
        open_agree_check(&mut rt, pane);
        let mut said = Vec::new();
        match case {
            "declined" => {
                assert!(answer(&mut rt, 0, declined()), "{case}");
                rt.frame(0.);
                said.push((first(&rt), CANCELLED));
            }
            "lost" => {
                asks(&mut rt)[0].lose();
                rt.frame(0.);
                said.push((first(&rt), UNAVAILABLE));
            }
            "timed out" => {
                rt.frame(291.);
                said.push((first(&rt), UNAVAILABLE));
            }
            "direct press" => agree_by(&mut rt, pane, POST, Click),
            "menu opened" => {
                let more = rect_of(&rt, &format!("room-post-more-{pane}-{POST}")).unwrap();
                click(&mut rt, more);
                settle(&mut rt, 2);
                key(&mut rt, Key::Escape, Mods::default());
            }
            _ => {
                rt.update(|s, tx| crate::dialog::room::open(s, ROOM, None, None, None, tx));
                settle(&mut rt, 3);
                rt.update(crate::dialog::close);
                settle(&mut rt, 3);
            }
        }
        assert!(asks(&mut rt)[0].closed(), "{case}: the check still waits");
        if !matches!(case, "declined" | "lost") {
            assert!(
                !answer(&mut rt, 0, confirmed()),
                "{case}: the window still took the answer"
            );
        }
        settle(&mut rt, 4);
        assert_eq!(spoken(&mut rt), said, "{case}");
        if case == "direct press" {
            assert_agreed(&mut rt, ROOM, POST, Press::Direct, case);
            settle(&mut rt, 4);
            assert_eq!(writes(&rt).len(), 1, "{case} sent again");
            continue;
        }
        assert_nothing_passed(&mut rt, case);
        assert_eq!(writes(&rt), [], "{case}");
        open_agree_check(&mut rt, pane);
        confirm_agrees(&mut rt, 1, ROOM, &format!("{case}, a fresh press"));
        assert_eq!(asks(&mut rt).len(), 2, "{case}");
    }
}

// A check on Agree ends, silently and sending nothing, once the post under
// its number is gone or says something else, the person agreed with it
// from another computer, the pane shows another room holding a post under
// the same number, or the room changes, even if put back. A new post, an
// agreement with another post, an identical read, an unread count and a
// change to another room leave it to finish. Where the pane still offers a
// post under the number, a fresh press agrees with the one it shows now.
#[test]
fn a_change_to_the_post_or_its_room_ends_an_agree_check_but_others_do_not() {
    let holding = [
        "a new post",
        "an agreement with another post",
        "an identical read",
        "an unread count",
        "another room changed",
    ];
    for case in [
        "post gone",
        "post reworded",
        "agreed from another computer",
        "another room under the same number",
        "can no longer post",
        "retitled and put back",
    ]
    .into_iter()
    .chain(holding)
    {
        let (mut rt, pane) = checked(Answer::Taken);
        let title = rt.state.data.rooms.rows[ROOM].title.clone();
        open_agree_check(&mut rt, pane);
        rt.update(move |s, _| match case {
            "post gone" => room_read(s, |read| read.events.retain(|e| e.seq != POST)),
            "post reworded" => room_read(s, |read| reword(read, POST)),
            "agreed from another computer" => {
                room_read(s, |read| agreed_by_the_person(read, POST, None));
            }
            "another room under the same number" => show_twin(s),
            "can no longer post" => shown_room(&mut s.data).can_post = false,
            "retitled and put back" => shown_room(&mut s.data).title = "Renamed room".into(),
            "a new post" => room_read(s, one_event_more),
            "an agreement with another post" => {
                room_read(s, |read| agreed_by_the_person(read, 4, None));
            }
            "an identical read" => room_read(s, |_| {}),
            "an unread count" => s.data.apply_room_counts(ROOM, 3, 1),
            _ => {
                let mut neighbour = s.data.rooms.rows[ROOM].clone();
                neighbour.id = "rm_neighbour".into();
                neighbour.title = "A neighbouring room".into();
                s.data.rooms.rows.insert(neighbour.id.clone(), neighbour);
            }
        });
        rt.frame(0.);
        if case == "retitled and put back" {
            rt.update(move |s, _| shown_room(&mut s.data).title = title);
            rt.frame(0.);
        }
        let holds = holding.contains(&case);
        assert_eq!(
            asks(&mut rt)[0].cancelled(),
            !holds,
            "{case}: whether the check ended"
        );
        assert_eq!(answer(&mut rt, 0, confirmed()), holds, "{case}");
        rt.frame(0.);
        settle(&mut rt, 4);
        if holds {
            assert_agreed(&mut rt, ROOM, POST, Press::Assistive, case);
        } else {
            assert_nothing_passed(&mut rt, case);
            assert_eq!(writes(&rt), [], "{case}");
            let shown = match case {
                "another room under the same number" => Some(OTHER),
                "post reworded" | "retitled and put back" => Some(ROOM),
                _ => None,
            };
            if let Some(room) = shown {
                open_agree_check(&mut rt, pane);
                confirm_agrees(&mut rt, 1, room, &format!("{case}, a fresh press"));
            }
        }
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

/// Gives the window a connection that takes queued changes, as a live
/// window's does.
fn go_live(rt: &mut Runtime<App>) -> LinkControl {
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
    link
}

/// Queues a change from the connection; the window's next poll takes it.
fn queue(rt: &Runtime<App>, change: impl FnOnce(&mut Data) + Send + 'static) {
    rt.state.live.as_ref().unwrap().queue_for_test(change);
}

/// Lands `read` as a read of the room lands.
fn land(data: &mut Data, read: RoomRead) {
    let (feed, writes) = data.sample_room_feed(ROOM);
    feed.apply_follow(writes, ROOM, Ok((read, Vec::new())), None);
}

/// The room's read held now.
fn read_now(rt: &Runtime<App>) -> RoomRead {
    rt.state
        .picked_room_feed(FIRST)
        .read
        .clone()
        .expect("a read is held")
        .expect("the read worked")
}

// Two changes from the connection taken in one poll, the first changing
// the post or its room and the second putting it back, still end a check
// on Agree. The same read again, a new post and a change to another room
// leave it to finish.
#[test]
fn a_post_or_room_changed_and_put_back_in_one_batch_of_arrivals_ends_an_agree_check() {
    let holding = ["an identical read", "a new post", "another room changed"];
    for case in [
        "post reworded",
        "agreed from another computer",
        "damaged",
        "retitled",
    ]
    .into_iter()
    .chain(holding)
    {
        let (mut rt, pane) = checked(Answer::Taken);
        let _link = go_live(&mut rt);
        open_agree_check(&mut rt, pane);
        let read = read_now(&rt);
        let room = rt.state.data.rooms.rows[ROOM].clone();
        let mut changed = read.clone();
        match case {
            "post reworded" => reword(&mut changed, POST),
            "agreed from another computer" => agreed_by_the_person(&mut changed, POST, None),
            "a new post" => one_event_more(&mut changed),
            _ => {}
        }
        match case {
            "damaged" => queue(&rt, |data| {
                shown_room(data).hub_fault = Some(wire::shared::HubFault::Collided);
            }),
            "retitled" => queue(&rt, |data| shown_room(data).title = "Interim".into()),
            "another room changed" => queue(&rt, |data| {
                let mut neighbour = data.rooms.rows[ROOM].clone();
                neighbour.id = "rm_neighbour".into();
                data.rooms.rows.insert(neighbour.id.clone(), neighbour);
            }),
            _ => queue(&rt, move |data| land(data, changed)),
        }
        if !holding.contains(&case) {
            queue(&rt, move |data| {
                data.rooms.rows.insert(ROOM.into(), room);
                land(data, read);
            });
        }
        rt.frame(0.);
        let holds = holding.contains(&case);
        assert_eq!(
            asks(&mut rt)[0].cancelled(),
            !holds,
            "{case}: whether the check ended"
        );
        assert_eq!(answer(&mut rt, 0, confirmed()), holds, "{case}");
        settle(&mut rt, 4);
        if holds {
            assert_agreed(&mut rt, ROOM, POST, Press::Assistive, case);
        } else {
            assert_nothing_passed(&mut rt, case);
            assert_eq!(writes(&rt), [], "{case}");
        }
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// A click held on a post's Agree while the pane comes to show another room
// with a post under the same number agrees with nothing on release. Nor
// does a press that reaches the Agree drawn for the first room once the
// pane shows the other, by a screen reader or a click, or Agree picked
// from a post's menu that stayed open over the other room. A fresh click
// then agrees with the post the pane shows now, in the room it shows.
#[test]
fn a_held_click_or_an_open_menu_never_agrees_with_another_rooms_post_under_the_same_number() {
    let (mut rt, pane) = checked(Answer::Taken);
    point_at(&mut rt, POST);
    let [x, y, w, h] = rect_of(&rt, &agree_on(pane, POST)).expect("Agree is drawn");
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.update(|s, _| show_twin(s));
    settle(&mut rt, 4);
    assert_eq!(
        rt.state.picked_room_id(FIRST),
        Some(OTHER),
        "the pane doesn't show the other room"
    );
    rt.pointer_up(x, y);
    rt.frame(0.);
    settle(&mut rt, 2);
    assert_eq!(summaries(&mut rt), [], "the held click asked");
    assert_eq!(writes(&rt), [], "the held click agreed");
    assert_nothing_passed(&mut rt, "the held click");
    rt.frame(1.);
    agree_by(&mut rt, pane, POST, Click);
    assert_agreed(&mut rt, OTHER, POST, Press::Direct, "a fresh click");

    for how in [Reader, Click] {
        let case = format!("{how:?} on the Agree drawn for the first room");
        let (mut rt, pane) = checked(Answer::Taken);
        point_at(&mut rt, POST);
        let agree = agree_on(pane, POST);
        let drawn = rect_of(&rt, &agree).expect("Agree is drawn");
        // The pane shows the other room before it is drawn again, so the
        // press reaches the handler drawn for the first.
        rt.update(|s, _| show_twin(s));
        if how == Reader {
            assert!(
                rt.accessibility_action(&agree, Action::Click, None),
                "{case}: Agree took no press"
            );
            rt.frame(0.);
        } else {
            click(&mut rt, drawn);
        }
        settle(&mut rt, 3);
        assert_eq!(summaries(&mut rt), [], "{case} asked");
        assert_eq!(writes(&rt), [], "{case} agreed");
        assert_nothing_passed(&mut rt, &case);
        rt.frame(1.);
        agree_by(&mut rt, pane, POST, Click);
        assert_agreed(
            &mut rt,
            OTHER,
            POST,
            Press::Direct,
            &format!("{case}, a fresh click"),
        );
    }
    for how in [MenuClick, MenuReader] {
        let case = format!("{how:?} after the room changed");
        let (mut rt, pane) = checked(Answer::Taken);
        let card = crate::panes::room_posts::card_of(&rt, &format!("post-{POST}")).unwrap();
        crate::screen_tests::menus::secondary(&mut rt, card);
        rt.update(|s, _| show_twin(s));
        settle(&mut rt, 4);
        let item = menu_item(&rt, "Agree");
        if how == MenuClick {
            click(&mut rt, item.rect);
        } else {
            reader(&mut rt, item.key.as_deref().unwrap());
        }
        settle(&mut rt, 3);
        assert!(
            rt.state.windows.first().menu.is_none(),
            "{case}: the menu stayed open"
        );
        assert_eq!(summaries(&mut rt), [], "{case} asked");
        assert_eq!(writes(&rt), [], "{case} agreed");
        assert_nothing_passed(&mut rt, &case);
        agree_by(&mut rt, pane, POST, Click);
        assert_agreed(
            &mut rt,
            OTHER,
            POST,
            Press::Direct,
            &format!("{case}, a fresh click"),
        );
    }
}

// A held key's repeat, of `a` or of Return on a post's mark, asks and
// sends nothing, nor does any press in a window a script drives.
#[test]
fn a_repeat_or_a_scripted_window_asks_and_sends_nothing() {
    let a = KeyEvent {
        key: Key::Text("a".into()),
        mods: Mods::default(),
    };
    let enter = KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    };
    for case in [
        "physical repeat of a",
        "logical repeat of a",
        "scripted Agree",
        "scripted a",
        "physical repeat of Return on the mark",
        "logical repeat of Return on the mark",
        "scripted mark",
    ] {
        let (mut rt, pane) = checked(Answer::Unreachable);
        let on_mark = case.ends_with("mark");
        let id = on_mark.then(|| waiting_post(&mut rt, pane, "Held words"));
        let tried = id.as_deref().map_or(0, |id| tries(&rt, id).len());
        if case.starts_with("scripted") {
            rt.update(|s, _| s.windows.first_mut().gate.look_only());
        }
        match (case, &id) {
            (_, Some(id)) => {
                focus(&mut rt, mark_key(id));
                match case {
                    "scripted mark" => reader(&mut rt, &mark_key(id)),
                    "logical repeat of Return on the mark" => {
                        rt.repeat_key(enter.clone());
                        rt.frame(0.);
                    }
                    _ => {
                        repeat_physical(&mut rt, PhysicalKeyCode::Enter, enter.clone());
                    }
                }
            }
            ("scripted Agree", None) => agree_by(&mut rt, pane, POST, Reader),
            ("scripted a", None) => agree_by(&mut rt, pane, POST, LogicalA),
            (_, None) => {
                focus(&mut rt, crate::holder::pane_key(pane));
                point_at(&mut rt, POST);
                if case.starts_with("physical") {
                    repeat_physical(&mut rt, PhysicalKeyCode::KeyA, a.clone());
                } else {
                    rt.repeat_key(a.clone());
                    rt.frame(0.);
                }
            }
        }
        settle(&mut rt, 4);
        assert_eq!(summaries(&mut rt), [], "{case} asked");
        assert_nothing_passed(&mut rt, case);
        match &id {
            Some(id) => assert_eq!(tries(&rt, id).len(), tried, "{case} sent"),
            None => assert_eq!(writes(&rt), [], "{case} sent"),
        }
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

/// A held key's repeat of `event`, its physical key `code` behind it.
fn repeat_physical(rt: &mut Runtime<App>, code: PhysicalKeyCode, event: KeyEvent) {
    let base = match &event.key {
        Key::Text(letter) => letter.chars().next(),
        _ => None,
    };
    rt.physical_key_input(
        PhysicalInput::Key {
            key: code,
            mods: Mods::default(),
            text: None,
            consumed_mods: Mods::default(),
            pressed: true,
            repeat: true,
        },
        event,
        base,
    );
    rt.frame(0.);
}

/// Posts `words` from pane `pane` to a module that can't be reached, and
/// waits until the post's mark offers Try now. Returns its send id.
fn waiting_post(rt: &mut Runtime<App>, pane: u64, words: &str) -> String {
    write(rt, pane, words);
    super::enter(rt);
    let id = newest_pending(rt).id;
    wait(rt, 6);
    assert!(
        rect_of(rt, &mark_key(&id)).is_some(),
        "the post offers no Try now"
    );
    crate::gate::take_attempted();
    assert_eq!(crate::gate::take_authorized(), [posting::post(ROOM, words)]);
    assert_eq!(admitted(rt), [Press::Direct]);
    id
}

/// The kinds of press that reach Try now or Try again.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Pointer,
    /// Return with its physical key behind it, the keyboard on the control.
    PhysicalKey,
    /// Return with no physical key behind it.
    LogicalKey,
    /// A screen reader's press.
    Assistive,
}

/// The press `kind` on the control keyed `control`.
fn press_by(rt: &mut Runtime<App>, control: &str, kind: Kind) {
    match kind {
        Kind::Pointer => {
            click(rt, rect_of(rt, control).expect("the control is drawn"));
            settle(rt, 2);
        }
        Kind::PhysicalKey => {
            focus(rt, control.to_owned());
            physical(rt, PhysicalKeyCode::Enter, Key::Enter);
        }
        Kind::LogicalKey => {
            focus(rt, control.to_owned());
            key(rt, Key::Enter, Mods::default());
        }
        Kind::Assistive => reader(rt, control),
    }
}

/// Asks one check, with the words `summary`, by a screen reader's press on
/// the control keyed `control`.
fn open_retry_check(rt: &mut Runtime<App>, control: &str, summary: &str) {
    let before = asks(rt).len();
    reader(rt, control);
    assert_eq!(asks(rt).len(), before + 1, "{control} asked no check");
    assert_eq!(summaries(rt)[before], (summary.to_owned(), false));
}

/// Asserts that request `id` went once more since `before` of its tries,
/// as its first try went, byte for byte, the gate having passed
/// `operation` once as a `press`.
fn assert_sent_again(
    rt: &mut Runtime<App>,
    id: &str,
    before: usize,
    operation: alfonso_core::gate::Operation,
    press: Press,
    case: &str,
) {
    assert_eq!(crate::gate::take_authorized(), [operation], "{case}");
    assert_eq!(admitted(rt), [press], "{case}");
    let tries = tries(rt, id);
    assert_eq!(
        tries.len(),
        before + 1,
        "{case}: sent {} times",
        tries.len()
    );
    assert!(
        tries.iter().all(|sent| *sent == tries[0]),
        "{case}: a try changed the request, its id or time"
    );
}

// The person's own click on a waiting post's mark, or their Return on it,
// sends its first request again at once. A screen reader's press, or
// Return with no physical key behind it, asks one computer check first,
// and the same request goes once that is confirmed, under its first id.
#[test]
fn try_now_by_each_kind_of_press_asks_once_or_sends_the_same_request_at_once() {
    let words = "Is anyone there?";
    for kind in [
        Kind::Pointer,
        Kind::PhysicalKey,
        Kind::LogicalKey,
        Kind::Assistive,
    ] {
        let case = format!("{kind:?}");
        let (mut rt, pane) = checked(Answer::Unreachable);
        let id = waiting_post(&mut rt, pane, words);
        let tried = tries(&rt, &id).len();
        press_by(&mut rt, &mark_key(&id), kind);
        let operation = posting::post(ROOM, words);
        if matches!(kind, Kind::Pointer | Kind::PhysicalKey) {
            assert_eq!(summaries(&mut rt), [], "{case} asked");
            assert_sent_again(&mut rt, &id, tried, operation, Press::Direct, &case);
        } else {
            assert_eq!(
                summaries(&mut rt),
                [(RETRY_POST.to_owned(), false)],
                "{case}"
            );
            settle(&mut rt, 4);
            assert_nothing_passed(&mut rt, &format!("{case} before the answer"));
            assert_eq!(tries(&rt, &id).len(), tried, "{case} before the answer");
            assert!(
                answer(&mut rt, 0, confirmed()),
                "{case}: the check had ended"
            );
            rt.frame(0.);
            assert_sent_again(&mut rt, &id, tried, operation, Press::Assistive, &case);
        }
        settle(&mut rt, 6);
        assert_eq!(tries(&rt, &id).len(), tried + 1, "{case} sent again");
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

/// Agrees with [`POST`] by a click, its answer lost, so the agreement may
/// not have arrived and offers Try again. Returns its send id.
fn lost_agreement(rt: &mut Runtime<App>, pane: u64) -> String {
    agree_by(rt, pane, POST, Click);
    let id = newest_pending(rt).id;
    assert!(
        rect_of(rt, &format!("room-retry-{id}")).is_some(),
        "the agreement offers no Try again"
    );
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    admitted(rt);
    id
}

// A click on Try again under an agreement that may not have arrived sends
// its first request again at once. A screen reader's press asks one
// computer check first, and the same request goes once that is confirmed,
// under its first id.
#[test]
fn try_again_on_an_agreement_asks_once_or_sends_the_same_request_at_once() {
    for kind in [Kind::Pointer, Kind::Assistive] {
        let case = format!("{kind:?}");
        let (mut rt, pane) = checked(Answer::Lost);
        let id = lost_agreement(&mut rt, pane);
        let control = format!("room-retry-{id}");
        press_by(&mut rt, &control, kind);
        let operation = posting::agree(ROOM, POST);
        if kind == Kind::Pointer {
            assert_eq!(summaries(&mut rt), [], "{case} asked");
            assert_sent_again(&mut rt, &id, 1, operation, Press::Direct, &case);
        } else {
            assert_eq!(
                summaries(&mut rt),
                [(RETRY_AGREEMENT.to_owned(), false)],
                "{case}"
            );
            settle(&mut rt, 4);
            assert_nothing_passed(&mut rt, &format!("{case} before the answer"));
            assert_eq!(tries(&rt, &id).len(), 1, "{case} before the answer");
            assert!(
                answer(&mut rt, 0, confirmed()),
                "{case}: the check had ended"
            );
            rt.frame(0.);
            assert_sent_again(&mut rt, &id, 1, operation, Press::Assistive, &case);
        }
        settle(&mut rt, 6);
        assert_eq!(tries(&rt, &id).len(), 2, "{case} sent again");
        assert_eq!(writes(&rt).len(), 2, "{case} sent something else");
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// A check on Try now ends, sending nothing, once its post goes again by
// itself, even though the post then waits again and offers Try now; also
// once the post is deleted or arrives, the pane shows another room, or the
// person presses the mark themselves, which sends once. A new post and an
// identical read leave it to finish. Where the post still waits, a fresh
// press asks again and sends the same request once.
#[test]
fn a_try_now_check_ends_when_its_post_changes_even_if_it_waits_again() {
    let words = "Still waiting";
    let holding = ["a new post", "an identical read"];
    for case in [
        "went again by itself",
        "went at once as the window came back",
        "deleted",
        "arrived",
        "another room shown",
        "direct press",
    ]
    .into_iter()
    .chain(holding)
    {
        let (mut rt, pane) = checked(Answer::Unreachable);
        let id = waiting_post(&mut rt, pane, words);
        let mark = mark_key(&id);
        let tried = tries(&rt, &id).len();
        open_retry_check(&mut rt, &mark, RETRY_POST);
        let mut by_itself = 0;
        match case {
            "went again by itself" => {
                for _ in 0..16 {
                    if tries(&rt, &id).len() > tried {
                        break;
                    }
                    rt.frame(0.5);
                }
                by_itself = 1;
            }
            "went at once as the window came back" => {
                rt.update(|s, tx| crate::windows::focus(s, true, tx));
                rt.frame(0.);
                rt.update(|s, _| {
                    *s.windows.first_mut().gate =
                        alfonso_core::gate::Gate::settled(crate::gate::now(s));
                });
                by_itself = 1;
            }
            "deleted" => {
                let gone = id.clone();
                rt.update(move |s, _| crate::panes::room_posts::send::discard(s, ROOM, &gone));
            }
            "arrived" => {
                let arrival = id.clone();
                rt.update(move |s, _| room_read(s, |read| arrived(read, arrival, words)));
            }
            "another room shown" => leave_room(&mut rt),
            "direct press" => press_by(&mut rt, &mark, Kind::Pointer),
            "a new post" => rt.update(|s, _| room_read(s, one_event_more)),
            _ => rt.update(|s, _| room_read(s, |_| {})),
        }
        rt.frame(0.);
        assert_eq!(
            tries(&rt, &id).len(),
            tried + by_itself + usize::from(case == "direct press"),
            "{case}"
        );
        let holds = holding.contains(&case);
        assert_eq!(
            asks(&mut rt)[0].cancelled(),
            !holds,
            "{case}: whether the check ended"
        );
        assert_eq!(answer(&mut rt, 0, confirmed()), holds, "{case}");
        rt.frame(0.);
        settle(&mut rt, 4);
        let operation = posting::post(ROOM, words);
        if holds {
            assert_sent_again(&mut rt, &id, tried, operation, Press::Assistive, case);
            assert_eq!(spoken(&mut rt), [], "{case}");
            continue;
        }
        if case == "direct press" {
            assert_sent_again(&mut rt, &id, tried, operation, Press::Direct, case);
            continue;
        }
        assert_nothing_passed(&mut rt, case);
        let now = tries(&rt, &id).len();
        assert_eq!(now, tried + by_itself, "{case}: the check sent");
        if by_itself == 1 {
            assert!(rect_of(&rt, &mark).is_some(), "{case}: no Try now again");
            open_retry_check(&mut rt, &mark, RETRY_POST);
            assert!(
                answer(&mut rt, 1, confirmed()),
                "{case}: the fresh check ended"
            );
            rt.frame(0.);
            assert_sent_again(&mut rt, &id, now, operation, Press::Assistive, case);
        }
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// The posts of a room go in the order they were written. An earlier one going
// again by itself leaves a check on a later one's Try now to finish. The press
// then lets the earlier one try at once, and the later one still waits for it.
#[test]
fn an_earlier_post_going_again_leaves_a_try_now_check_to_finish_and_goes_first() {
    let (mut rt, pane) = checked(Answer::Unreachable);
    write(&mut rt, pane, "The first words");
    super::enter(&mut rt);
    let first_post = newest_pending(&rt).id;
    wait(&mut rt, 2);
    write(&mut rt, pane, "The second words");
    super::enter(&mut rt);
    let second = newest_pending(&rt).id;
    assert_ne!(first_post, second);
    for _ in 0..30 {
        if rect_of(&rt, &mark_key(&second)).is_some() {
            break;
        }
        rt.frame(0.25);
    }
    let mark = mark_key(&second);
    assert!(
        rect_of(&rt, &mark).is_some(),
        "the second post offers no Try now"
    );
    crate::gate::take_attempted();
    assert_eq!(
        crate::gate::take_authorized(),
        [
            posting::post(ROOM, "The first words"),
            posting::post(ROOM, "The second words")
        ]
    );
    assert_eq!(admitted(&mut rt), [Press::Direct, Press::Direct]);
    let (others, tried) = (tries(&rt, &first_post).len(), tries(&rt, &second).len());
    open_retry_check(&mut rt, &mark, RETRY_POST);
    // Its next try waits longer than the one before.
    for _ in 0..60 {
        if tries(&rt, &first_post).len() > others {
            break;
        }
        rt.frame(0.25);
    }
    assert_eq!(
        tries(&rt, &first_post).len(),
        others + 1,
        "the first post didn't go again by itself"
    );
    assert_eq!(tries(&rt, &second).len(), tried, "the second post went");
    assert!(
        !asks(&mut rt)[0].cancelled(),
        "another post ended the check"
    );
    assert!(answer(&mut rt, 0, confirmed()), "the check had ended");
    rt.frame(0.);
    assert_sent_again(
        &mut rt,
        &first_post,
        others + 1,
        posting::post(ROOM, "The second words"),
        Press::Assistive,
        "the first post",
    );
    assert_eq!(
        tries(&rt, &second).len(),
        tried,
        "the second went before it"
    );
    assert_eq!(spoken(&mut rt), [], "the second post");
}

// A check on Try again under an agreement ends, sending nothing, once the
// agreement is discarded or arrives, or the person clicks Try again
// themselves, which sends once. A new post leaves it to finish.
#[test]
fn a_try_again_check_ends_when_its_agreement_changes() {
    for case in ["discarded", "arrived", "direct press", "a new post"] {
        let (mut rt, pane) = checked(Answer::Lost);
        let id = lost_agreement(&mut rt, pane);
        let control = format!("room-retry-{id}");
        open_retry_check(&mut rt, &control, RETRY_AGREEMENT);
        match case {
            "discarded" => {
                let discard = rect_of(&rt, &format!("room-discard-{id}")).unwrap();
                click(&mut rt, discard);
            }
            "arrived" => {
                let arrival = id.clone();
                rt.update(move |s, _| {
                    room_read(s, |read| agreed_by_the_person(read, POST, Some(arrival)));
                });
            }
            "direct press" => press_by(&mut rt, &control, Kind::Pointer),
            _ => rt.update(|s, _| room_read(s, one_event_more)),
        }
        rt.frame(0.);
        let holds = case == "a new post";
        assert_eq!(
            asks(&mut rt)[0].cancelled(),
            !holds,
            "{case}: whether the check ended"
        );
        assert_eq!(answer(&mut rt, 0, confirmed()), holds, "{case}");
        rt.frame(0.);
        settle(&mut rt, 4);
        let operation = posting::agree(ROOM, POST);
        match case {
            "a new post" => {
                assert_sent_again(&mut rt, &id, 1, operation, Press::Assistive, case);
            }
            "direct press" => assert_sent_again(&mut rt, &id, 1, operation, Press::Direct, case),
            _ => {
                assert_nothing_passed(&mut rt, case);
                assert_eq!(tries(&rt, &id).len(), 1, "{case}");
            }
        }
        assert_eq!(
            writes(&rt).len(),
            tries(&rt, &id).len(),
            "{case} sent something else"
        );
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// A kept post or agreement that two changes from the connection in one
// poll send off and then put back to wait, as it was, still ends a check
// on trying it again. An identical read and an unread count leave it to
// finish.
#[test]
fn a_request_changed_and_put_back_in_one_batch_of_arrivals_ends_its_retry_check() {
    for (agreement, case) in [
        (true, "sent and lost again"),
        (false, "sent and waiting again"),
        (true, "an identical read"),
        (false, "an unread count"),
    ] {
        let label = format!("{}: {case}", if agreement { "agreement" } else { "post" });
        let answer_with = if agreement {
            Answer::Lost
        } else {
            Answer::Unreachable
        };
        let (mut rt, pane) = checked(answer_with);
        let _link = go_live(&mut rt);
        let words = "Words that wait";
        let (id, control, summary, operation) = if agreement {
            let id = lost_agreement(&mut rt, pane);
            let control = format!("room-retry-{id}");
            (id, control, RETRY_AGREEMENT, posting::agree(ROOM, POST))
        } else {
            let id = waiting_post(&mut rt, pane, words);
            let control = mark_key(&id);
            (id, control, RETRY_POST, posting::post(ROOM, words))
        };
        let tried = tries(&rt, &id).len();
        open_retry_check(&mut rt, &control, summary);
        let read = read_now(&rt);
        let (taken, back) = (id.clone(), id.clone());
        match case {
            "an identical read" => queue(&rt, move |data| land(data, read)),
            "an unread count" => queue(&rt, |data| data.apply_room_counts(ROOM, 3, 1)),
            _ => {
                queue(&rt, move |data| {
                    assert!(data.room_writes.retry(ROOM, &taken).is_some());
                });
                queue(&rt, move |data| {
                    let failure = if agreement {
                        EventFailure::Unknown("The answer was lost.".into())
                    } else {
                        EventFailure::TryLater(wire::Wait {
                            reason: "Agent Coordination can\u{2019}t be reached.".into(),
                            unreachable: true,
                            retry_after: None,
                        })
                    };
                    data.finish_room_send(ROOM, &back, Err(failure));
                });
            }
        }
        rt.frame(0.);
        assert!(
            rect_of(&rt, &control).is_some(),
            "{label}: no longer offered again"
        );
        let holds = case.starts_with("an ");
        assert_eq!(
            asks(&mut rt)[0].cancelled(),
            !holds,
            "{label}: whether the check ended"
        );
        assert_eq!(answer(&mut rt, 0, confirmed()), holds, "{label}");
        rt.frame(0.);
        settle(&mut rt, 4);
        if holds {
            assert_sent_again(&mut rt, &id, tried, operation, Press::Assistive, &label);
        } else {
            assert_nothing_passed(&mut rt, &label);
            assert_eq!(tries(&rt, &id).len(), tried, "{label}");
        }
        assert_eq!(spoken(&mut rt), [], "{label}");
    }
}
