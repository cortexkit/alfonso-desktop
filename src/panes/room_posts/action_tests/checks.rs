//! The room's Join, Leave and Adjourn when the press may not be the
//! person's own: what asks the computer check, what passes the input gate
//! and when, and which changes to the room end a check still waiting.

use alfonso_core::gate::{Gate, Operation, Press};
use alfonso_core::panes::room::posting;
use alfonso_core::wire::rooms::shared::HubFault;
use alfonso_core::wire::{Link, Op, request, rooms as wire, snapshot::Update};
use rune::accesskit::Action;
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

use super::{
    ROOM, ask_to_adjourn, calls, focus, key, made, open_menu, physical, press, sent, window,
};
use crate::screen_tests::{rect_of, settle};
use crate::source::Data;
use crate::source::connection::testing::LinkControl;
use crate::source::screen_reader::{Asked, Recorder};
use crate::state::{App, WindowId};

const UNAVAILABLE: &str =
    "This computer can\u{2019}t confirm the action right now. Nothing was sent.";
const CANCELLED: &str = "Action cancelled.";
/// A room listed beside the one the sample shows.
const NEIGHBOUR: &str = "<empty-room-id>";
/// A room made for a test, with the shown room's title.
const OTHER: &str = "other-room-id";

/// Each final press of a room command.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Command {
    /// Leave in the header's menu.
    MenuLeave,
    /// Join in the header's menu, in a room the person isn't in.
    MenuJoin,
    /// Adjourn in the question that Adjourn in the menu opens.
    Adjourn,
    /// Join under the posts of a room the person isn't in.
    FooterJoin,
}

use Command::{Adjourn, FooterJoin, MenuJoin, MenuLeave};

const COMMANDS: [Command; 4] = [MenuLeave, MenuJoin, Adjourn, FooterJoin];

impl Command {
    fn op(self) -> Op {
        match self {
            MenuLeave => Op::CoreRoomLeave,
            Adjourn => Op::CoreRoomAdjourn,
            MenuJoin | FooterJoin => Op::CoreRoomJoin,
        }
    }

    /// The words the computer check is given.
    fn summary(self) -> String {
        match self {
            MenuLeave => "Leave the selected room",
            Adjourn => "Adjourn the selected room",
            MenuJoin | FooterJoin => "Join the selected room",
        }
        .to_owned()
    }

    fn joins(self) -> bool {
        matches!(self, MenuJoin | FooterJoin)
    }

    /// The control the final press lands on.
    fn control(self) -> &'static str {
        match self {
            MenuLeave | MenuJoin => "menu-item-0",
            Adjourn => "question-confirm",
            FooterJoin => "room-join",
        }
    }

    /// Join under the posts takes no key of its own: Join in the menu is
    /// its key.
    fn has_key(self) -> bool {
        self != FooterJoin
    }
}

/// The kinds of press that reach a final command.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Pointer,
    /// Return with its physical key behind it, down and then up.
    PhysicalKey,
    /// Return with no physical key behind it.
    LogicalKey,
    /// A screen reader's press.
    Assistive,
}

fn operation(op: Op, room: &str) -> Operation {
    posting::act(op, room).operation
}

/// Has the window's computer checks go to a recorded connection, linked
/// and on transport epoch 8 (the number of the connection the checks belong
/// to, the same for the window and the recording), and forgets what the
/// gate saw until then.
fn record_checks(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        *s.data.link = Link::Connected {
            modules: 4,
            ready: 4,
        };
        s.data.sign_ins_transport_epoch = Some(8);
        s.screen_reader.recorded = Some(Recorder::new(8));
    });
    settle(rt, 2);
    crate::gate::take_attempted();
    crate::gate::take_authorized();
}

/// The sample room with a connection that takes every room command, for
/// `command`: a room the person isn't in where it joins. Its checks are
/// recorded ([`record_checks`]).
fn checked(command: Command) -> Runtime<App> {
    let mut rt = window(calls(made));
    if command.joins() {
        rt.update(|s, _| s.data.rooms.rows.get_mut(ROOM).unwrap().can_post = false);
        settle(&mut rt, 2);
    }
    record_checks(&mut rt);
    rt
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

/// How the person's last join, leave or adjournment went, as the room
/// says under its posts.
fn acted(rt: &Runtime<App>) -> Option<String> {
    rt.state.picked_room_feed(crate::state::FIRST).acted.clone()
}

/// What went to the connection, leaving out the read marks a changed
/// unread count makes.
fn writes(rt: &Runtime<App>) -> Vec<(Op, Vec<u8>)> {
    sent(rt)
        .iter()
        .filter(|(op, _)| *op != Op::CoreRoomMarkRead)
        .cloned()
        .collect()
}

/// Asserts that exactly `expected`, each a command and its room, went to
/// the connection, in order, each with its own send id.
fn assert_sent(rt: &Runtime<App>, expected: &[(Op, &str)], case: &str) {
    let writes = writes(rt);
    let ops: Vec<_> = writes.iter().map(|(op, _)| *op).collect();
    assert_eq!(writes.len(), expected.len(), "{case}: {ops:?}");
    for ((op, bytes), (expected, room)) in writes.iter().zip(expected) {
        let request_sent: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        let id = request_sent["params"]["sendId"].as_str().unwrap();
        assert_eq!(
            (*op, bytes),
            (
                *expected,
                &request(*expected, &wire::room_action_params(room, id)).2
            ),
            "{case}"
        );
    }
}

/// Brings the window to just before `command`'s final press: its menu
/// open, or the question Adjourn asks.
fn reach(rt: &mut Runtime<App>, command: Command) {
    match command {
        MenuLeave | MenuJoin => open_menu(rt),
        Adjourn => ask_to_adjourn(rt),
        FooterJoin => {}
    }
    assert!(
        rect_of(rt, command.control()).is_some(),
        "{command:?} is not offered"
    );
}

/// Puts the keyboard on `command`'s final control: the arrows to the
/// menu's first command, or the keyboard on the question's Adjourn.
fn keys_to(rt: &mut Runtime<App>, command: Command) {
    match command {
        MenuLeave | MenuJoin => key(rt, Key::Down),
        Adjourn => focus(rt, "question-confirm".into()),
        FooterJoin => unreachable!("Join under the posts takes no key"),
    }
}

fn assistive(rt: &mut Runtime<App>, command: Command) {
    assert!(rt.accessibility_action(command.control(), Action::Click, None));
    rt.frame(0.);
}

/// The final press of `command`, of the kind `kind`.
fn final_press(rt: &mut Runtime<App>, command: Command, kind: Kind) {
    match kind {
        Kind::Pointer => press(rt, command.control()),
        Kind::PhysicalKey => {
            keys_to(rt, command);
            physical(rt, PhysicalKeyCode::Enter, Key::Enter);
        }
        Kind::LogicalKey => {
            keys_to(rt, command);
            key(rt, Key::Enter);
        }
        Kind::Assistive => assistive(rt, command),
    }
}

/// Asks one check for `command` by a screen reader's press.
fn open_check(rt: &mut Runtime<App>, command: Command) {
    let before = asks(rt).len();
    reach(rt, command);
    assistive(rt, command);
    assert_eq!(asks(rt).len(), before + 1, "{command:?} asked no check");
    assert_eq!(
        summaries(rt)[before],
        (command.summary(), false),
        "{command:?}"
    );
}

/// Asserts that nothing passed the gate or went out, and the room says
/// nothing was done.
fn assert_nothing_done(rt: &mut Runtime<App>, case: &str) {
    assert_eq!(crate::gate::take_attempted(), [], "{case}");
    assert_eq!(crate::gate::take_authorized(), [], "{case}");
    assert_eq!(admitted(rt), [], "{case}");
    assert!(writes(rt).is_empty(), "{case} sent {:?}", writes(rt));
    assert_eq!(acted(rt), None, "{case}");
}

/// Confirms check `at` and asserts that `command` went to `room` once, as
/// a screen reader's press.
fn confirm_sends(rt: &mut Runtime<App>, at: usize, command: Command, room: &str, case: &str) {
    assert!(answer(rt, at, confirmed()), "{case}: the check had ended");
    rt.frame(0.);
    assert_eq!(
        crate::gate::take_authorized(),
        [operation(command.op(), room)],
        "{case}"
    );
    assert_eq!(admitted(rt), [Press::Assistive], "{case}");
    assert_sent(rt, &[(command.op(), room)], case);
    settle(rt, 6);
    assert_eq!(writes(rt).len(), 1, "{case} sent again");
}

/// The shown room's row with `id`, the same title and facts otherwise.
fn twin(s: &App, id: &str) -> wire::Room {
    let mut room = s.data.rooms.rows[ROOM].clone();
    room.id = id.into();
    room
}

/// Lands a list read holding `rows`, as a read of the room list lands.
fn list_says(data: &mut Data, rows: Vec<wire::Room>) {
    data.apply_rooms(Update::All { rows, at: None });
}

/// Lands a list read with the rooms as they are.
fn same_list(data: &mut Data) {
    let rows = data.rooms.rows.values().cloned().collect();
    list_says(data, rows);
}

fn shown_room(data: &mut Data) -> &mut wire::Room {
    data.rooms.rows.get_mut(ROOM).unwrap()
}

/// One final press of `command` of the kind `kind`, from the menu or the
/// question just reached: the person's own click or Return sends at once,
/// and any other press asks one computer check, passes nothing at the gate,
/// sends nothing and says nothing done until it is confirmed. The menu and
/// the question close as before, and the command goes once, to the room
/// offered.
fn final_press_case(command: Command, kind: Kind) {
    let case = format!("{command:?} by {kind:?}");
    let mut rt = checked(command);
    reach(&mut rt, command);
    final_press(&mut rt, command, kind);
    assert!(
        rt.state.windows.first().menu.is_none(),
        "{case}: the menu stayed open"
    );
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "{case}: the question stayed open"
    );
    if matches!(kind, Kind::Pointer | Kind::PhysicalKey) {
        assert_eq!(summaries(&mut rt), [], "{case} asked");
        assert_eq!(
            crate::gate::take_authorized(),
            [operation(command.op(), ROOM)],
            "{case}"
        );
        assert_eq!(admitted(&mut rt), [Press::Direct], "{case}");
        assert_sent(&rt, &[(command.op(), ROOM)], &case);
        settle(&mut rt, 6);
        assert_eq!(writes(&rt).len(), 1, "{case} sent again");
    } else {
        assert_eq!(summaries(&mut rt), [(command.summary(), false)], "{case}");
        settle(&mut rt, 4);
        assert_nothing_done(&mut rt, &format!("{case} before the answer"));
        confirm_sends(&mut rt, 0, command, ROOM, &case);
    }
    assert_eq!(
        acted(&rt).as_deref(),
        Some(posting::act(command.op(), ROOM).done),
        "{case}"
    );
    assert!(summaries(&mut rt).len() <= 1, "{case}");
    assert_eq!(spoken(&mut rt), [], "{case}");
}

// A click sends at once. A screen reader's press, and Return with no
// physical key behind it, ask one computer check first
// ([`final_press_case`]).
#[test]
fn each_kind_of_final_press_asks_one_check_or_sends_at_once() {
    for command in COMMANDS {
        for kind in [Kind::Pointer, Kind::LogicalKey, Kind::Assistive] {
            if command.has_key() || kind != Kind::LogicalKey {
                final_press_case(command, kind);
            }
        }
    }
}

// The person's own Return, its physical key down and then up, on Join or
// Leave in the menu or on the question's Adjourn sends at once, and once
// ([`final_press_case`]).
#[test]
fn a_physical_return_on_a_final_command_sends_at_once() {
    for command in COMMANDS.into_iter().filter(|command| command.has_key()) {
        final_press_case(command, Kind::PhysicalKey);
    }
}

// Return with no physical key behind it on Join in the menu asks first, and
// joins only once the computer confirms.
#[test]
fn logical_return_on_join_in_the_menu_asks_first_and_then_joins() {
    let mut rt = checked(MenuJoin);
    reach(&mut rt, MenuJoin);
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Enter);
    assert_eq!(summaries(&mut rt), [(MenuJoin.summary(), false)]);
    assert_nothing_done(&mut rt, "Return");
    confirm_sends(&mut rt, 0, MenuJoin, ROOM, "Return");
    assert_eq!(acted(&rt).as_deref(), Some("You joined the room."));
}

// Return with no physical key behind it on the question's focused Adjourn
// asks first, and adjourns only once the computer confirms.
#[test]
fn logical_return_on_the_focused_adjourn_asks_first_and_then_adjourns() {
    let mut rt = checked(Adjourn);
    reach(&mut rt, Adjourn);
    focus(&mut rt, "question-confirm".into());
    key(&mut rt, Key::Enter);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(summaries(&mut rt), [(Adjourn.summary(), false)]);
    assert_nothing_done(&mut rt, "Return");
    confirm_sends(&mut rt, 0, Adjourn, ROOM, "Return");
    assert_eq!(acted(&rt).as_deref(), Some("The room is adjourned."));
}

// A held key's repeat, and any press in a window that hasn't settled or
// that a script drives, neither asks nor sends.
#[test]
fn a_repeat_an_unsettled_or_a_scripted_window_asks_and_sends_nothing() {
    for command in COMMANDS {
        for case in ["physical repeat", "logical repeat", "unsettled", "scripted"] {
            if !command.has_key() && case.ends_with("repeat") {
                continue;
            }
            let label = format!("{command:?}, {case}");
            let mut rt = checked(command);
            rt.update(move |s, _| match case {
                "unsettled" => *s.windows.first_mut().gate = Gate::default(),
                "scripted" => s.windows.first_mut().gate.look_only(),
                _ => {}
            });
            reach(&mut rt, command);
            let enter = KeyEvent {
                key: Key::Enter,
                mods: Mods::default(),
            };
            match case {
                "physical repeat" => {
                    keys_to(&mut rt, command);
                    rt.physical_key_input(
                        PhysicalInput::Key {
                            key: PhysicalKeyCode::Enter,
                            mods: Mods::default(),
                            text: None,
                            consumed_mods: Mods::default(),
                            pressed: true,
                            repeat: true,
                        },
                        enter,
                        None,
                    );
                    rt.frame(0.);
                }
                "logical repeat" => {
                    keys_to(&mut rt, command);
                    rt.repeat_key(enter);
                    rt.frame(0.);
                }
                _ => {
                    assistive(&mut rt, command);
                    if case == "unsettled" {
                        reach(&mut rt, command);
                        final_press(&mut rt, command, Kind::Pointer);
                    }
                }
            }
            settle(&mut rt, 4);
            assert_eq!(summaries(&mut rt), [], "{label} asked");
            assert_nothing_done(&mut rt, &label);
            assert_eq!(spoken(&mut rt), [], "{label}");
        }
    }
}

/// Opens a second window on the same page and makes it the active one.
fn activate_second_window(rt: &mut Runtime<App>) {
    crate::windows::let_tests_open_windows();
    rt.update(crate::windows::new_window);
    settle(rt, 2);
    let keys = rt.shared_window_keys();
    assert_eq!(keys.len(), 1);
    let key = keys[0].to_owned();
    crate::screen_tests::window_draws::in_window(rt, &key, |s, tx| {
        crate::gate::focus(s, true, tx);
    });
}

// A check that is declined, whose answer is lost or comes too late, or that
// the person's own press, leaving the page, another window, the menu or the
// question ends, passes nothing at the gate and sends nothing, and takes no
// late answer. After any of these but the direct press, which sends once
// itself, a fresh press asks again and sends once.
#[test]
fn an_ended_check_sends_nothing_and_a_fresh_press_sends_once() {
    for command in COMMANDS {
        for case in [
            "declined",
            "lost",
            "timed out",
            "direct press",
            "left the page",
            "another window",
            "menu opened",
            "question opened and cancelled",
        ] {
            let label = format!("{command:?}, {case}");
            let mut rt = checked(command);
            open_check(&mut rt, command);
            let mut said = Vec::new();
            match case {
                "declined" => {
                    assert!(answer(&mut rt, 0, declined()), "{label}");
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
                "direct press" => {
                    reach(&mut rt, command);
                    final_press(&mut rt, command, Kind::Pointer);
                }
                "left the page" => {
                    rt.update(|s, _| s.show_view_keyed("Flows"));
                    settle(&mut rt, 2);
                }
                "another window" => activate_second_window(&mut rt),
                "menu opened" => {
                    open_menu(&mut rt);
                    key(&mut rt, Key::Escape);
                }
                _ => {
                    ask_to_adjourn(&mut rt);
                    press(&mut rt, "question-cancel");
                }
            }
            assert!(asks(&mut rt)[0].closed(), "{label}: the check still waits");
            if !matches!(case, "declined" | "lost") {
                assert!(
                    !answer(&mut rt, 0, confirmed()),
                    "{label}: the window still took the answer"
                );
            }
            settle(&mut rt, 4);
            assert_eq!(spoken(&mut rt), said, "{label}");
            if case == "direct press" {
                assert_eq!(
                    crate::gate::take_authorized(),
                    [operation(command.op(), ROOM)],
                    "{label}"
                );
                assert_eq!(admitted(&mut rt), [Press::Direct], "{label}");
                assert_sent(&rt, &[(command.op(), ROOM)], &label);
                continue;
            }
            assert_nothing_done(&mut rt, &label);
            if case == "left the page" {
                rt.update(|s, _| s.show_view_keyed("Rooms"));
                settle(&mut rt, 3);
            }
            open_check(&mut rt, command);
            confirm_sends(
                &mut rt,
                1,
                command,
                ROOM,
                &format!("{label}, a fresh press"),
            );
        }
    }
}

// A confirmed answer that comes while the computer check has the window's
// keyboard waits: nothing passes the gate or goes out until the window is
// back and has been active and unmoved for the gate's dwell, the half
// second it waits before it takes any press. Then the command goes once,
// and later frames send nothing more.
#[test]
fn a_confirmed_check_waits_for_the_window_to_settle_and_then_sends_once() {
    for command in COMMANDS {
        let label = format!("{command:?}");
        let mut rt = checked(command);
        open_check(&mut rt, command);
        rt.update(|s, tx| {
            s.windows.first_mut().gate.unsettle();
            crate::gate::focus(s, false, tx);
        });
        assert!(answer(&mut rt, 0, confirmed()), "{label}");
        rt.frame(0.);
        rt.frame(1.);
        assert_nothing_done(&mut rt, &format!("{label} while away"));
        rt.update(|s, tx| crate::gate::focus(s, true, tx));
        rt.frame(0.);
        rt.frame(0.2);
        assert_nothing_done(&mut rt, &format!("{label} within the dwell"));
        rt.frame(0.4);
        assert_eq!(
            crate::gate::take_authorized(),
            [operation(command.op(), ROOM)],
            "{label}"
        );
        assert_eq!(admitted(&mut rt), [Press::Assistive], "{label}");
        assert_sent(&rt, &[(command.op(), ROOM)], &label);
        settle(&mut rt, 6);
        rt.frame(1.);
        assert_eq!(writes(&rt).len(), 1, "{label} sent again");
        assert_eq!(spoken(&mut rt), [], "{label}");
    }
}

// A check waiting on a room command ends, silently and sending nothing,
// once the pane shows another room, even one with the same title, or the
// room's title, the person's place in it or its state changes, even if put
// back, or the command is no longer offered there. A new post, an unread
// count, a change to another room and an identical list read leave it to
// finish. After another room took its place, or a new title, a fresh press
// acts on the room shown.
#[test]
fn a_change_to_the_room_offered_ends_its_check_but_other_changes_do_not() {
    let holding = [
        "a new post",
        "an unread count",
        "another room changed",
        "an identical list read",
    ];
    for command in COMMANDS {
        for case in [
            "another room with the same title",
            "retitled",
            "retitled and put back",
            "membership changed",
            "no longer active",
            "no longer offered",
        ]
        .into_iter()
        .chain(holding)
        {
            let label = format!("{command:?}, {case}");
            let mut rt = checked(command);
            let title = rt.state.data.rooms.rows[ROOM].title.clone();
            open_check(&mut rt, command);
            rt.update(move |s, _| match case {
                "another room with the same title" => {
                    let other = twin(s, OTHER);
                    s.data.rooms.rows.insert(OTHER.into(), other);
                    s.windows.first_mut().panes.room_list.pick(OTHER.into());
                }
                "retitled" | "retitled and put back" => {
                    shown_room(&mut s.data).title = "Renamed room".into();
                }
                "membership changed" => {
                    let room = shown_room(&mut s.data);
                    room.can_post = !room.can_post;
                }
                "no longer active" => shown_room(&mut s.data).state = "adjourned".into(),
                // Join under the posts gives way to the room's repair while
                // its copy is damaged; the menu offers Adjourn only in a
                // channel.
                "no longer offered" if command == FooterJoin => {
                    shown_room(&mut s.data).hub_fault = Some(HubFault::Collided);
                }
                "no longer offered" => shown_room(&mut s.data).mode = "meeting".into(),
                "a new post" => shown_room(&mut s.data).head_seq += 1,
                "an unread count" => s.data.apply_room_counts(ROOM, 3, 1),
                "another room changed" => {
                    s.data.rooms.rows.get_mut(NEIGHBOUR).unwrap().title = "A renamed room".into();
                }
                _ => same_list(&mut s.data),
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
                "{label}: whether the check ended"
            );
            assert_eq!(answer(&mut rt, 0, confirmed()), holds, "{label}");
            rt.frame(0.);
            settle(&mut rt, 4);
            if holds {
                assert_eq!(
                    crate::gate::take_authorized(),
                    [operation(command.op(), ROOM)],
                    "{label}"
                );
                assert_eq!(admitted(&mut rt), [Press::Assistive], "{label}");
                assert_sent(&rt, &[(command.op(), ROOM)], &label);
            } else {
                assert_nothing_done(&mut rt, &label);
                let shown = match case {
                    "another room with the same title" => Some(OTHER),
                    "retitled" => Some(ROOM),
                    _ => None,
                };
                if let Some(room) = shown {
                    open_check(&mut rt, command);
                    confirm_sends(
                        &mut rt,
                        1,
                        command,
                        room,
                        &format!("{label}, a fresh press"),
                    );
                }
            }
            assert_eq!(spoken(&mut rt), [], "{label}");
        }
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

// Two changes from the connection taken in one poll, the first changing
// the room offered or what it offers and the second putting it back, still
// end the check. The same list arriving again, an unread count and a change
// to another room leave it to finish.
#[test]
fn a_room_changed_and_put_back_within_one_batch_of_arrivals_ends_its_check() {
    let holding = [
        "an identical list read",
        "an unread count",
        "another room changed",
    ];
    for command in COMMANDS {
        for case in [
            "retitled",
            "membership changed",
            "no longer active",
            "gone from the list",
            "damaged",
        ]
        .into_iter()
        .chain(holding)
        {
            let label = format!("{command:?}, {case}");
            let mut rt = checked(command);
            let _link = go_live(&mut rt);
            open_check(&mut rt, command);
            let before = rt.state.data.rooms.rows[ROOM].clone();
            let put_back = move |data: &mut Data| {
                data.rooms.rows.insert(ROOM.into(), before);
            };
            match case {
                "retitled" => queue(&rt, |data| shown_room(data).title = "Interim".into()),
                "membership changed" => queue(&rt, |data| {
                    let room = shown_room(data);
                    room.can_post = !room.can_post;
                }),
                "no longer active" => {
                    queue(&rt, |data| shown_room(data).state = "adjourned".into())
                }
                "gone from the list" => queue(&rt, |data| {
                    data.rooms.rows.remove(ROOM);
                }),
                "damaged" => queue(&rt, |data| {
                    shown_room(data).hub_fault = Some(HubFault::Collided);
                }),
                "an identical list read" => queue(&rt, same_list),
                "an unread count" => queue(&rt, |data| data.apply_room_counts(ROOM, 3, 1)),
                _ => queue(&rt, |data| {
                    data.rooms.rows.get_mut(NEIGHBOUR).unwrap().title = "A renamed room".into();
                }),
            }
            let holds = holding.contains(&case);
            // The menu has its own rule, which a damaged copy doesn't change.
            let holds = holds || (case == "damaged" && command != FooterJoin);
            if !holding.contains(&case) {
                queue(&rt, put_back);
            }
            rt.frame(0.);
            assert_eq!(
                asks(&mut rt)[0].cancelled(),
                !holds,
                "{label}: whether the check ended"
            );
            assert_eq!(answer(&mut rt, 0, confirmed()), holds, "{label}");
            settle(&mut rt, 4);
            if holds {
                assert_eq!(
                    crate::gate::take_authorized(),
                    [operation(command.op(), ROOM)],
                    "{label}"
                );
                assert_sent(&rt, &[(command.op(), ROOM)], &label);
            } else {
                assert_nothing_done(&mut rt, &label);
            }
            assert_eq!(spoken(&mut rt), [], "{label}");
        }
    }
}

// A click held on Join under the posts or on Leave in the menu while the
// room list is read again acts on release only for the room it was pressed
// on, as it was offered: a read that retitles the room, takes the person's
// place in it or puts another room in the pane sends nothing, and a fresh
// click then acts on the room shown. An identical read leaves the held
// click to act.
#[test]
fn a_click_held_across_a_room_list_read_acts_only_for_the_room_pressed() {
    let mut failures = Vec::new();
    for (command, case) in [
        (FooterJoin, "identical"),
        (FooterJoin, "retitled"),
        (FooterJoin, "replaced"),
        (MenuLeave, "identical"),
        (MenuLeave, "retitled"),
        (MenuLeave, "membership lost"),
    ] {
        let label = format!("{command:?}, {case}");
        let mut rt = checked(command);
        if case == "replaced" {
            // No room picked, so the pane shows the list's first room,
            // which is the only one.
            rt.update(|s, _| {
                *s.windows.first_mut().panes.room_list = Default::default();
                let only = s.data.rooms.rows[ROOM].clone();
                list_says(&mut s.data, vec![only]);
            });
            settle(&mut rt, 3);
        }
        reach(&mut rt, command);
        let [x, y, w, h] = rect_of(&rt, command.control()).unwrap();
        let (x, y) = (x + w / 2., y + h / 2.);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(0.);
        rt.update(move |s, _| match case {
            "identical" => same_list(&mut s.data),
            "retitled" => shown_room(&mut s.data).title = "Renamed room".into(),
            "membership lost" => shown_room(&mut s.data).can_post = false,
            _ => {
                let other = twin(s, OTHER);
                list_says(&mut s.data, vec![other]);
            }
        });
        settle(&mut rt, 4);
        if command == FooterJoin {
            let [a, b, width, height] = rect_of(&rt, "room-join").expect("Join is offered");
            assert!(
                (a..a + width).contains(&x) && (b..b + height).contains(&y),
                "{label}: the click no longer lands on Join"
            );
        }
        rt.pointer_up(x, y);
        rt.frame(0.);
        settle(&mut rt, 2);
        assert_eq!(summaries(&mut rt), [], "{label} asked");
        if case == "identical" {
            assert_sent(&rt, &[(command.op(), ROOM)], &label);
            continue;
        }
        let acted_on: Vec<String> = writes(&rt)
            .iter()
            .map(|(op, bytes)| {
                let request_sent: serde_json::Value = serde_json::from_slice(bytes).unwrap();
                format!("{op:?} {}", request_sent["params"]["roomId"])
            })
            .collect();
        if !acted_on.is_empty() {
            failures.push((label, acted_on));
            continue;
        }
        assert_eq!(crate::gate::take_attempted(), [], "{label}");
        // A fresh click acts on the room the pane shows now.
        rt.frame(1.);
        let fresh = if case == "membership lost" {
            MenuJoin
        } else {
            command
        };
        let room = if case == "replaced" { OTHER } else { ROOM };
        reach(&mut rt, fresh);
        final_press(&mut rt, fresh, Kind::Pointer);
        assert_eq!(
            crate::gate::take_authorized(),
            [operation(fresh.op(), room)],
            "{label}, a fresh click"
        );
        assert_sent(
            &rt,
            &[(fresh.op(), room)],
            &format!("{label}, a fresh click"),
        );
    }
    assert!(
        failures.is_empty(),
        "a click held across a room list read acted on release: {failures:?}"
    );
}
