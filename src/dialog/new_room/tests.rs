//! Create in New room when the press needs the computer check: which presses
//! ask it, what the form must still hold when it is confirmed, what ends it
//! without making the room, and what a made, refused or unanswered room does
//! to the next press.

use alfonso_core::gate::{Gate, Operation, Press};
use alfonso_core::panes::{room::posting, rooms::creation};
use alfonso_core::wire::{Link, Op, request, rooms as wire};
use rune::accesskit::Action;
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use serde_json::{Value, json};
use subc_client_rs::{AppConfirmScreenReaderOutcome as Outcome, CallError};

use super::Opened;
use crate::dialog::Dialog;
use crate::panes::room_posts::Calls;
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use crate::source::Data;
use crate::source::connection::testing::LinkControl;
use crate::source::screen_reader::{Asked, Recorder};
use crate::state::{App, FIRST, WindowId};

/// What the check asks, whatever the form holds.
const SUMMARY: &str = "Create the room with the selected members";
const UNAVAILABLE: &str =
    "This computer can\u{2019}t confirm the action right now. Nothing was sent.";
const CANCELLED: &str = "Action cancelled.";
const ALREADY_OPEN: &str = alfonso_core::panes::computer_check::ALREADY_OPEN;
/// The title typed into the form, spaces kept as the request sends them.
const TITLE: &str = "  Rehearsal  ";
/// The room a made room's reply names.
const CREATED: &str = "new-room";

type Reply = Box<dyn FnMut(Op) -> Result<Vec<u8>, CallError>>;

/// The room is made.
fn made() -> Reply {
    Box::new(|_| {
        Ok(
            json!({"result": {"roomId": CREATED, "eventId": "made", "state": "committed"}})
                .to_string()
                .into_bytes(),
        )
    })
}

/// The answers `first` gives in order, then the room is made.
fn replies(first: Vec<Result<Vec<u8>, CallError>>) -> Reply {
    let mut first = first.into_iter();
    let mut then = made();
    Box::new(move |op| first.next().unwrap_or_else(|| then(op)))
}

/// The service's refusal of a title that is too long, as recorded.
fn refused() -> Result<Vec<u8>, CallError> {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../fixtures/rooms-operator-v1/lifecycle/title-too-long.json"
    ))
    .unwrap();
    Err(CallError::Module(
        serde_json::from_value(sample["error"].clone()).unwrap(),
    ))
}

/// A request whose outcome never came back.
fn lost() -> Result<Vec<u8>, CallError> {
    Err(CallError::OutcomeUnknown("no reply".into()))
}

/// The Rooms page on the recorded rooms, its gate settled and its room
/// requests answered by `reply`. Its computer checks go to a recorded
/// connection, linked and on epoch 8.
fn window(reply: Reply) -> Runtime<App> {
    let mut rt = window_of((1280., 820.));
    rt.update(move |s, _| {
        crate::room_readings(s);
        crate::name_room_scene_alfonsos(s);
        // A room with no unread posts sends no read mark among the requests.
        for room in s.data.rooms.rows.values_mut() {
            room.unread = Some(0);
        }
        s.show_view_keyed("Rooms");
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.room_calls = Some(Calls {
            sent: Vec::new(),
            post_authorizations: Vec::new(),
            reply,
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

/// Opens New room and types `title` into its title field.
fn open_form(rt: &mut Runtime<App>, title: &str) {
    rt.update(|s, _| super::open(s, FIRST));
    settle(rt, 2);
    focus_title(rt);
    if !title.is_empty() {
        typed(rt, title);
    }
}

/// [`open_form`] with `TITLE`, anyone may join, and the first `invited`
/// Alfonsos of the list picked. Their ids, in the order they were picked.
fn filled_form(rt: &mut Runtime<App>, invited: usize) -> Vec<String> {
    open_form(rt, TITLE);
    press(rt, "join-open");
    (0..invited)
        .map(|at| {
            press(rt, &format!("room-invite-agent-{at}"));
            creation::agents(&rt.state.model)[at].id.clone()
        })
        .collect()
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

fn focus_title(rt: &mut Runtime<App>) {
    rt.update(|_, tx| tx.focus(super::TITLE.to_owned(), true));
    settle(rt, 2);
    assert_eq!(focused(rt).as_deref(), Some(super::TITLE));
}

fn key(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt, 2);
}

/// Types `text` where the keyboard is.
fn typed(rt: &mut Runtime<App>, text: &str) {
    key(rt, Key::Text(text.into()), Mods::default());
}

/// A click on the control `name`.
fn press(rt: &mut Runtime<App>, name: &str) {
    let at = rect_of(rt, name).unwrap_or_else(|| panic!("missing control {name}"));
    click(rt, at);
    settle(rt, 2);
}

/// The Return key with the physical key behind it, down and then up, as
/// the person's own keyboard sends it.
fn physical_return(rt: &mut Runtime<App>) {
    for pressed in [true, false] {
        rt.physical_key_input(
            PhysicalInput::Key {
                key: PhysicalKeyCode::Enter,
                mods: Mods::default(),
                text: None,
                consumed_mods: Mods::default(),
                pressed,
                repeat: false,
            },
            KeyEvent {
                key: Key::Enter,
                mods: Mods::default(),
            },
            None,
        );
        rt.frame(0.);
    }
    settle(rt, 2);
}

/// A screen reader's press on Create, and the frame after it.
fn reader_create(rt: &mut Runtime<App>) {
    assert!(rt.accessibility_action(super::CREATE, Action::Click, None));
    rt.frame(0.);
}

/// Presses Create the way `how` names: a click on it, Return in the title
/// with or without the physical key behind it, or a screen reader's press.
fn create(rt: &mut Runtime<App>, how: &str) {
    match how {
        "pointer" => press(rt, super::CREATE),
        "physical key" => {
            focus_title(rt);
            physical_return(rt);
        }
        "logical key" => {
            focus_title(rt);
            key(rt, Key::Enter, Mods::default());
        }
        "screen reader" => reader_create(rt),
        _ => unreachable!("{how}"),
    }
}

/// The form the first window shows.
fn form(rt: &Runtime<App>) -> &Opened {
    match &*rt.state.windows.get(FIRST).dialog {
        Some(Dialog::NewRoom(opened)) => opened,
        _ => panic!("New room is not open"),
    }
}

/// The id the form's next Create would send.
fn send_id(rt: &Runtime<App>) -> String {
    form(rt).draft.params("")["sendId"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// What the form holds: its title, who may join, how many it invites, the
/// id its next Create sends, its words under the fields, and whether a
/// room is on its way.
fn fields(rt: &Runtime<App>) -> (String, bool, String, String, Option<String>, bool) {
    let form = form(rt);
    (
        form.title.text.to_string(),
        form.draft.open(),
        form.draft.invited_count(),
        send_id(rt),
        form.draft.note().map(str::to_owned),
        form.sending.is_some(),
    )
}

/// The answer to the form's room comes while a question that the person
/// reached by its notification covers the form.
#[test]
fn a_room_answered_under_a_question_lands_in_its_form() {
    for is_made in [false, true] {
        let mut rt = window(made());
        let ids = filled_form(&mut rt, 1);
        assert_eq!(ids.len(), 1);
        let before = fields(&rt);
        let asks = rt.state.model.asks.iter();
        let mut asks = asks.filter(|ask| ask.hire.is_none());
        let question = asks.next().expect("the sample has a question").id.clone();
        // The room is on its way.
        rt.update(|s, _| super::opened(s, FIRST).unwrap().sending = Some("sent-1".into()));
        crate::screen_tests::click_notification(&mut rt, &question);
        let result = if is_made {
            made()(Op::CoreRoomCreate)
        } else {
            refused()
        };
        rt.update(move |s, _| {
            super::finished(s, "sent-1", TITLE.trim(), wire::creation_outcome(result));
        });
        settle(&mut rt, 2);
        let window = rt.state.windows.first();
        assert!(
            matches!(&*window.dialog, Some(Dialog::Ask(opened)) if opened.id == question),
            "made: {is_made}: the question went"
        );
        assert_eq!(window.covered_dialogs.len(), usize::from(!is_made));
        key(&mut rt, Key::Escape, Mods::default());
        if is_made {
            assert!(rt.state.windows.first().dialog.is_none());
            continue;
        }
        let after = fields(&rt);
        assert_eq!(
            (&after.0, after.1, &after.2),
            (&before.0, before.1, &before.2)
        );
        assert!(after.4.is_some(), "the form doesn't say why");
        assert!(!after.5, "the form still waits");
    }
}

fn sent(rt: &Runtime<App>) -> &[(Op, Vec<u8>)] {
    &rt.state
        .room_calls
        .as_ref()
        .expect("the test connection")
        .sent
}

fn sent_id(rt: &Runtime<App>, at: usize) -> String {
    let request: Value = serde_json::from_slice(&sent(rt)[at].1).unwrap();
    request["params"]["sendId"].as_str().unwrap().to_owned()
}

/// The creation request for these fields, as the connection sends it.
fn creation(title: &str, open: bool, invitees: &[String], id: &str) -> (Op, Vec<u8>) {
    let params = wire::create_params(title, open, invitees, id);
    (Op::CoreRoomCreate, request(Op::CoreRoomCreate, &params).2)
}

fn operation(id: &str, title: &str) -> Operation {
    Operation {
        kind: "rooms.create",
        target: id.to_owned(),
        choice: title.to_owned(),
    }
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

fn spoken(rt: &mut Runtime<App>) -> Vec<(WindowId, &'static str)> {
    recorder(rt).spoken.clone()
}

/// The kind of each press that passed the gate for a write since the last
/// call.
fn admitted(rt: &mut Runtime<App>) -> Vec<Press> {
    std::mem::take(&mut recorder(rt).admitted)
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

fn first(rt: &Runtime<App>) -> WindowId {
    rt.state.windows.first_id()
}

/// The platform's own shortcut key held with another.
fn primary() -> Mods {
    Mods {
        cmd: true,
        ctrl: !cfg!(target_os = "macos"),
        logo: cfg!(target_os = "macos"),
        ..Mods::default()
    }
}

/// Opens a second window and makes it the active one.
fn another_window(rt: &mut Runtime<App>) {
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

// The person's own click, or Return with the physical key behind it, makes
// the room at once. A screen reader's press on Create, and Return with no
// physical key behind it, each ask one check, in the same words whoever the
// form invites, and pass, spend, send and show nothing before its answer.
// Confirmed, the press passes the gate once and sends the request the form
// held, once.
#[test]
fn each_kind_of_press_on_create_asks_one_check_or_makes_the_room_at_once() {
    for (how, invited) in [
        ("screen reader", 2),
        ("logical key", 2),
        ("pointer", 2),
        ("physical key", 2),
        ("screen reader", 0),
        ("logical key", 0),
    ] {
        let case = format!("{how}, {invited} invited");
        let mut rt = window(made());
        let invitees = filled_form(&mut rt, invited);
        let id = send_id(&rt);
        let before = fields(&rt);
        crate::gate::take_attempted();
        create(&mut rt, how);
        if matches!(how, "pointer" | "physical key") {
            assert_eq!(summaries(&mut rt), [], "{case}: asked");
            assert_eq!(
                crate::gate::take_authorized(),
                [operation(&id, TITLE)],
                "{case}"
            );
            assert_eq!(admitted(&mut rt), [Press::Direct], "{case}");
        } else {
            assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)], "{case}");
            assert!(sent(&rt).is_empty(), "{case}: made before the check");
            assert_eq!(crate::gate::take_attempted(), [], "{case}");
            assert_eq!(crate::gate::take_authorized(), [], "{case}");
            assert_eq!(fields(&rt), before, "{case}: the form changed");
            assert_eq!(form(&rt).draft.button(false), "Create room", "{case}");
            settle(&mut rt, 4);
            assert!(sent(&rt).is_empty(), "{case}: made before the check");
            assert!(answer(&mut rt, 0, confirmed()), "{case}");
            rt.frame(0.);
            assert_eq!(
                crate::gate::take_authorized(),
                [operation(&id, TITLE)],
                "{case}"
            );
            assert_eq!(admitted(&mut rt), [Press::Assistive], "{case}");
        }
        assert_eq!(sent(&rt), [creation(TITLE, true, &invitees, &id)], "{case}");
        assert!(
            rt.state.windows.get(FIRST).dialog.is_none(),
            "{case}: the made room left its form open"
        );
        settle(&mut rt, 6);
        assert_eq!(sent(&rt).len(), 1, "{case}: sent again");
        assert_eq!(admitted(&mut rt), [], "{case}");
        assert!(summaries(&mut rt).len() <= 1, "{case}");
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// A held Return's repeat, and any press in a window a script drives or one
// that has not settled, neither ask nor send, and the form stays as it was.
#[test]
fn a_repeat_or_a_press_in_a_scripted_or_unsettled_window_asks_and_makes_nothing() {
    for case in [
        "held return",
        "held physical return",
        "scripted reader",
        "scripted return",
        "unsettled reader",
        "unsettled return",
    ] {
        let mut rt = window(made());
        filled_form(&mut rt, 1);
        focus_title(&mut rt);
        let before = fields(&rt);
        rt.update(|s, _| {
            if case.starts_with("scripted") {
                s.windows.first_mut().gate.look_only();
            } else if case.starts_with("unsettled") {
                *s.windows.first_mut().gate = Gate::default();
            }
        });
        crate::gate::take_attempted();
        match case {
            "held return" => {
                rt.repeat_key(KeyEvent {
                    key: Key::Enter,
                    mods: Mods::default(),
                });
                rt.frame(0.);
            }
            "held physical return" => {
                rt.physical_key_input(
                    PhysicalInput::Key {
                        key: PhysicalKeyCode::Enter,
                        mods: Mods::default(),
                        text: None,
                        consumed_mods: Mods::default(),
                        pressed: true,
                        repeat: true,
                    },
                    KeyEvent {
                        key: Key::Enter,
                        mods: Mods::default(),
                    },
                    None,
                );
                rt.frame(0.);
            }
            "scripted reader" | "unsettled reader" => reader_create(&mut rt),
            _ => key(&mut rt, Key::Enter, Mods::default()),
        }
        settle(&mut rt, 4);
        assert_eq!(asks(&mut rt).len(), 0, "{case} asked");
        assert_eq!(crate::gate::take_attempted(), [], "{case}");
        assert!(sent(&rt).is_empty(), "{case} made the room");
        assert_eq!(spoken(&mut rt), [], "{case}");
        assert_eq!(fields(&rt), before, "{case}");
    }
}

// A second checked press while the first check waits asks nothing more and
// says a check is already open; the first, confirmed, makes the room once.
#[test]
fn a_second_checked_create_while_one_waits_says_a_check_is_already_open() {
    let mut rt = window(made());
    let invitees = filled_form(&mut rt, 1);
    let id = send_id(&rt);
    reader_create(&mut rt);
    create(&mut rt, "logical key");
    reader_create(&mut rt);
    assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)]);
    let here = first(&rt);
    assert_eq!(
        spoken(&mut rt),
        [(here, ALREADY_OPEN), (here, ALREADY_OPEN)]
    );
    assert!(sent(&rt).is_empty());
    assert_eq!(crate::gate::take_authorized(), []);
    assert!(answer(&mut rt, 0, confirmed()));
    rt.frame(0.);
    assert_eq!(sent(&rt), [creation(TITLE, true, &invitees, &id)]);
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    settle(&mut rt, 6);
    assert_eq!(sent(&rt).len(), 1, "sent again");
}

// Without a connection a checked press says the computer can't confirm it,
// asks nothing and sends nothing; the form shows no sentence about a room
// that could not be made, since no request was tried.
#[test]
fn a_checked_create_without_a_connection_says_so_and_makes_nothing() {
    for how in ["screen reader", "logical key"] {
        let mut rt = window(made());
        filled_form(&mut rt, 1);
        rt.update(|s, _| *s.data.link = Link::Connecting);
        settle(&mut rt, 2);
        let before = fields(&rt);
        crate::gate::take_attempted();
        create(&mut rt, how);
        assert_eq!(spoken(&mut rt), [(first(&rt), UNAVAILABLE)], "{how}");
        assert_eq!(asks(&mut rt).len(), 0, "{how} asked");
        assert_eq!(crate::gate::take_attempted(), [], "{how}");
        assert!(sent(&rt).is_empty(), "{how} made the room");
        assert_eq!(fields(&rt), before, "{how}");
        assert!(top_of(&rt, posting::NOT_CONNECTED).is_none(), "{how}");
        settle(&mut rt, 4);
        assert_eq!(spoken(&mut rt).len(), 1, "{how}: said again");
    }
}

// A blank title says why, as it always has, and asks nothing; the form is
// left to edit, and once titled a press asks the check.
#[test]
fn a_blank_title_says_why_asks_nothing_and_leaves_the_form_to_edit() {
    for how in ["screen reader", "logical key"] {
        let mut rt = window(made());
        open_form(&mut rt, "  ");
        crate::gate::take_attempted();
        create(&mut rt, how);
        settle(&mut rt, 2);
        assert!(top_of(&rt, "A room needs a title.").is_some(), "{how}");
        assert_eq!(asks(&mut rt).len(), 0, "{how} asked");
        assert_eq!(crate::gate::take_attempted(), [], "{how}");
        assert!(sent(&rt).is_empty(), "{how} made the room");
        assert_eq!(spoken(&mut rt), [], "{how}");
        focus_title(&mut rt);
        typed(&mut rt, "Plans");
        assert_eq!(
            fields(&rt).0.trim(),
            "Plans",
            "{how}: the title took no typing"
        );
        reader_create(&mut rt);
        assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)], "{how}");
    }
}

// An Alfonso picked to invite who has since left the fleet makes Create do
// nothing: no reason, no check, nothing passed or sent, and the form, its
// id among it, as it was.
#[test]
fn an_invited_alfonso_gone_from_the_fleet_makes_create_do_nothing() {
    for how in ["screen reader", "logical key"] {
        let mut rt = window(made());
        let gone = filled_form(&mut rt, 1).remove(0);
        rt.update(move |s, _| s.model.agents.retain(|agent| agent.id != gone));
        settle(&mut rt, 2);
        let before = fields(&rt);
        assert_eq!(before.2, "1 Fonso", "{how}");
        crate::gate::take_attempted();
        create(&mut rt, how);
        settle(&mut rt, 4);
        assert_eq!(asks(&mut rt).len(), 0, "{how} asked");
        assert_eq!(crate::gate::take_attempted(), [], "{how}");
        assert_eq!(crate::gate::take_authorized(), [], "{how}");
        assert!(sent(&rt).is_empty(), "{how} made the room");
        assert_eq!(spoken(&mut rt), [], "{how}");
        assert_eq!(fields(&rt), before, "{how}");
        assert_eq!(before.4, None, "{how}: the form gave a reason");
    }
}

// A letter typed into the title and undone leaves the words as they were,
// but each is a change the title reports, so the waiting check ends and its
// answer makes nothing. Moving the caret changes no text: the check holds
// and makes the room.
#[test]
fn a_letter_typed_and_undone_ends_the_check_but_moving_the_caret_does_not() {
    for case in ["typed and undone", "caret moved"] {
        let mut rt = window(made());
        let invitees = filled_form(&mut rt, 1);
        let id = send_id(&rt);
        reader_create(&mut rt);
        assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)], "{case}");
        focus_title(&mut rt);
        let edits = form(&rt).draft.edits();
        if case == "typed and undone" {
            // Both keys land before the window's next poll, so the check
            // never sees the title with the letter in it.
            rt.key(KeyEvent {
                key: Key::Text("x".into()),
                mods: Mods::default(),
            });
            rt.key(KeyEvent {
                key: Key::Command('z'),
                mods: primary(),
            });
            rt.frame(0.);
            settle(&mut rt, 2);
            assert_eq!(form(&rt).draft.edits(), edits + 2, "the title's changes");
        } else {
            key(&mut rt, Key::Left, Mods::default());
            key(&mut rt, Key::Right, Mods::default());
            assert_eq!(
                form(&rt).draft.edits(),
                edits,
                "the caret changed the title"
            );
        }
        assert_eq!(fields(&rt).0, TITLE, "{case}: the words differ");
        let holds = case == "caret moved";
        assert_eq!(answer(&mut rt, 0, confirmed()), holds, "{case}");
        settle(&mut rt, 4);
        if holds {
            assert_eq!(sent(&rt), [creation(TITLE, true, &invitees, &id)]);
            assert_eq!(admitted(&mut rt), [Press::Assistive]);
        } else {
            assert!(sent(&rt).is_empty(), "{case} made the room");
            assert_eq!(crate::gate::take_authorized(), [], "{case}");
            assert_eq!(fields(&rt).3, id, "{case}");
        }
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// Each change to what the form would send, or to the names it shows for
// it, ends a waiting check silently, and its answer then makes nothing: the
// title edited, who may join, an Alfonso picked, taken off or put in
// another's place, the invited Alfonso renamed or gone, and the form closed
// and opened again, or replaced by a new one, with the same title.
#[test]
fn each_change_to_the_form_ends_a_waiting_check_and_its_answer_makes_nothing() {
    for case in [
        "title edited",
        "invited only",
        "another Alfonso picked",
        "the Alfonso taken off",
        "another Alfonso in its place",
        "the Alfonso renamed",
        "the Alfonso gone from the fleet",
        "closed and opened again",
        "replaced by a new form",
    ] {
        let mut rt = window(made());
        let invited = filled_form(&mut rt, 1).remove(0);
        reader_create(&mut rt);
        assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)], "{case}");
        match case {
            "title edited" => {
                focus_title(&mut rt);
                typed(&mut rt, "!");
            }
            "invited only" => press(&mut rt, "join-invited"),
            "another Alfonso picked" => press(&mut rt, "room-invite-agent-1"),
            "the Alfonso taken off" => press(&mut rt, "room-invite-agent-0"),
            "another Alfonso in its place" => {
                press(&mut rt, "room-invite-agent-0");
                press(&mut rt, "room-invite-agent-1");
            }
            "the Alfonso renamed" => rt.update(move |s, _| {
                let agent = s.model.agents.iter_mut().find(|a| a.id == invited);
                agent.unwrap().name = "Interim".into();
            }),
            "the Alfonso gone from the fleet" => {
                rt.update(move |s, _| s.model.agents.retain(|a| a.id != invited));
            }
            "closed and opened again" => {
                rt.update(|s, _| s.close_dialog(FIRST));
                settle(&mut rt, 2);
                assert!(rt.state.windows.get(FIRST).dialog.is_none());
                filled_form(&mut rt, 1);
            }
            _ => {
                filled_form(&mut rt, 1);
            }
        }
        settle(&mut rt, 2);
        assert!(
            asks(&mut rt)[0].cancelled(),
            "{case}: the check still waits"
        );
        assert!(!answer(&mut rt, 0, confirmed()), "{case}");
        settle(&mut rt, 4);
        assert!(sent(&rt).is_empty(), "{case} made the room");
        assert_eq!(crate::gate::take_authorized(), [], "{case}");
        assert_eq!(admitted(&mut rt), [], "{case}");
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// Each way a check ends while the form stays as it was: declined, no answer
// to be had, the answer lost, its time run out, the page left, or another
// window made active. None makes the room or spends anything of the form:
// it keeps its fields and its id, and a fresh press asks again and makes
// the room with that id.
#[test]
fn each_end_of_a_create_check_makes_nothing_and_keeps_the_form_for_a_fresh_press() {
    for (case, line) in [
        ("declined", Some(CANCELLED)),
        ("unavailable", Some(UNAVAILABLE)),
        ("lost", Some(UNAVAILABLE)),
        ("no answer within the wait", Some(UNAVAILABLE)),
        ("another page", None),
        ("another window", None),
    ] {
        let mut rt = window(made());
        let invitees = filled_form(&mut rt, 2);
        let id = send_id(&rt);
        let before = fields(&rt);
        reader_create(&mut rt);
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
            "no answer within the wait" => {
                rt.frame(291.);
            }
            "another page" => rt.update(|s, _| s.show_view_keyed("Flows")),
            _ => another_window(&mut rt),
        }
        rt.frame(0.);
        let expected: Vec<_> = line.map(|line| (first(&rt), line)).into_iter().collect();
        assert_eq!(spoken(&mut rt), expected, "{case}");
        assert!(
            asks(&mut rt)[0].closed(),
            "{case}: the window still waits for the answer"
        );
        settle(&mut rt, 6);
        assert!(sent(&rt).is_empty(), "{case} made the room");
        assert_eq!(crate::gate::take_authorized(), [], "{case}");
        assert_eq!(spoken(&mut rt), expected, "{case}: said again");
        assert_eq!(fields(&rt), before, "{case}: the form changed");
        if case == "another window" {
            rt.update(|s, tx| crate::gate::focus(s, true, tx));
            settle(&mut rt, 2);
        }
        reader_create(&mut rt);
        assert_eq!(summaries(&mut rt).len(), 2, "{case}: the fresh press");
        assert!(answer(&mut rt, 1, confirmed()), "{case}");
        rt.frame(0.);
        assert_eq!(sent(&rt), [creation(TITLE, true, &invitees, &id)], "{case}");
    }
}

/// The fleet's entry for one Alfonso, named `name`.
fn listed(id: &str, name: &str) -> cortexkit_agent_identity::FleetAgentIdentity {
    serde_json::from_value(json!({
        "agentId": id, "displayName": name, "tag": "", "labels": [], "role": "head",
    }))
    .unwrap()
}

const ADA: &str = "agent-ada";
const LIN: &str = "agent-lin";

/// Ada and Lin, as the fleet lists them.
fn fleet(data: &mut Data) {
    data.fleet
        .replace(vec![listed(ADA, "Ada"), listed(LIN, "Lin")]);
}

/// Queues a change from the connection; the window's next poll takes it.
fn queue(rt: &Runtime<App>, change: impl FnOnce(&mut Data) + Send + 'static) {
    rt.state.live.as_ref().unwrap().queue_for_test(change);
}

/// [`window`] with a connection that takes queued arrivals, as a live
/// window's does, and a fleet of Ada and Lin, which the window builds its
/// Alfonsos from once the fleet arrives.
fn live_window() -> (Runtime<App>, LinkControl) {
    let mut rt = window(made());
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
    queue(&rt, fleet);
    settle(&mut rt, 4);
    assert!(rt.state.data.link.is_connected());
    let names: Vec<_> = creation::agents(&rt.state.model)
        .into_iter()
        .map(|agent| agent.name)
        .collect();
    assert_eq!(names, ["Ada", "Lin"]);
    (rt, link)
}

// Two arrivals taken in one poll, the first renaming the invited Alfonso or
// taking it out of the fleet and the second putting it back, still end the
// check, though the form then reads as it did. The same fleet arriving
// again, another Alfonso renamed, or a change to something else leave it to
// finish, and it makes the room.
#[test]
fn an_invitee_changed_and_put_back_within_one_batch_of_arrivals_ends_the_check() {
    for case in [
        "renamed and back",
        "gone and back",
        "the same fleet again",
        "another Alfonso renamed",
        "something else",
    ] {
        let (mut rt, _link) = live_window();
        let invitees = filled_form(&mut rt, 1);
        assert_eq!(invitees, [ADA], "{case}");
        let id = send_id(&rt);
        reader_create(&mut rt);
        assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)], "{case}");
        match case {
            "renamed and back" => {
                queue(&rt, |data| {
                    data.fleet.agents.get_mut(ADA).unwrap().display_name = "Interim".into();
                });
                queue(&rt, |data| {
                    data.fleet.agents.get_mut(ADA).unwrap().display_name = "Ada".into();
                });
            }
            "gone and back" => {
                queue(&rt, |data| {
                    data.fleet.agents.remove(ADA);
                });
                queue(&rt, fleet);
            }
            "the same fleet again" => queue(&rt, fleet),
            "another Alfonso renamed" => queue(&rt, |data| {
                data.fleet.agents.get_mut(LIN).unwrap().display_name = "Lin Two".into();
            }),
            _ => queue(&rt, |data| *data.room_rows_version += 1),
        }
        rt.frame(0.);
        let names: Vec<_> = creation::agents(&rt.state.model)
            .into_iter()
            .map(|agent| agent.name)
            .collect();
        let after = if case == "another Alfonso renamed" {
            ["Ada", "Lin Two"]
        } else {
            ["Ada", "Lin"]
        };
        assert_eq!(names, after, "{case}: the fleet as it ends");
        let holds = !case.ends_with("and back");
        assert_eq!(
            asks(&mut rt)[0].cancelled(),
            !holds,
            "{case}: whether the check ended"
        );
        assert_eq!(answer(&mut rt, 0, confirmed()), holds, "{case}");
        settle(&mut rt, 4);
        if holds {
            assert_eq!(sent(&rt), [creation(TITLE, true, &invitees, &id)], "{case}");
            assert_eq!(
                crate::gate::take_authorized(),
                [operation(&id, TITLE)],
                "{case}"
            );
        } else {
            assert!(sent(&rt).is_empty(), "{case} made the room");
            assert_eq!(crate::gate::take_authorized(), [], "{case}");
            assert_eq!(fields(&rt).3, id, "{case}");
        }
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// The person's own Return while a check waits ends the check and makes one
// request. With that request's outcome lost, the old check's confirmation
// makes no second one, and the next press sends the same id again, as an
// unanswered creation must.
#[test]
fn a_physical_return_during_a_check_ends_it_and_a_lost_reply_keeps_the_id() {
    let mut rt = window(replies(vec![lost()]));
    let invitees = filled_form(&mut rt, 1);
    let id = send_id(&rt);
    reader_create(&mut rt);
    create(&mut rt, "physical key");
    assert!(
        asks(&mut rt)[0].cancelled(),
        "the person's own press left the check waiting"
    );
    assert_eq!(admitted(&mut rt), [Press::Direct]);
    assert_eq!(sent(&rt), [creation(TITLE, true, &invitees, &id)]);
    let note = fields(&rt).4.expect("the form says the outcome is unknown");
    assert!(
        note.ends_with("Press Create again: it makes the room at most once."),
        "{note}"
    );
    assert!(
        !answer(&mut rt, 0, confirmed()),
        "the old check still waited"
    );
    settle(&mut rt, 6);
    assert_eq!(sent(&rt).len(), 1, "the old check's answer sent again");
    assert_eq!(admitted(&mut rt), []);
    assert_eq!(fields(&rt).3, id, "an unanswered creation keeps its id");
    reader_create(&mut rt);
    assert_eq!(summaries(&mut rt).len(), 2, "the fresh press");
    assert!(answer(&mut rt, 1, confirmed()));
    rt.frame(0.);
    assert_eq!(sent(&rt).len(), 2);
    assert_eq!(sent(&rt)[1], creation(TITLE, true, &invitees, &id));
    assert_eq!(sent_id(&rt, 1), id);
    assert_eq!(spoken(&mut rt), []);
}

// A refused creation shows why and is not tried again on its own; the next
// press sends a new id.
#[test]
fn a_refused_creation_shows_why_and_the_next_press_sends_a_new_id() {
    let mut rt = window(replies(vec![refused()]));
    let invitees = filled_form(&mut rt, 1);
    let id = send_id(&rt);
    reader_create(&mut rt);
    assert!(answer(&mut rt, 0, confirmed()));
    rt.frame(0.);
    assert_eq!(sent(&rt), [creation(TITLE, true, &invitees, &id)]);
    settle(&mut rt, 2);
    assert!(top_of(&rt, "A room title can be at most 120 characters.").is_some());
    settle(&mut rt, 10);
    assert_eq!(sent(&rt).len(), 1, "the refused creation was tried again");
    let next = send_id(&rt);
    assert_ne!(next, id, "a refusal needs a new id");
    reader_create(&mut rt);
    assert_eq!(summaries(&mut rt).len(), 2, "the next press");
    assert!(answer(&mut rt, 1, confirmed()));
    rt.frame(0.);
    assert_eq!(
        sent(&rt),
        [
            creation(TITLE, true, &invitees, &id),
            creation(TITLE, true, &invitees, &next),
        ]
    );
}

// The computer check can take the keyboard from the window. A confirmed
// answer then waits until the window is back and has been still for the
// gate's settling time, and makes the room once.
#[test]
fn a_confirmed_create_waits_for_the_window_to_settle_again() {
    let mut rt = window(made());
    let invitees = filled_form(&mut rt, 1);
    let id = send_id(&rt);
    reader_create(&mut rt);
    rt.update(|s, tx| {
        s.windows.first_mut().gate.unsettle();
        crate::gate::focus(s, false, tx);
    });
    assert!(answer(&mut rt, 0, confirmed()));
    rt.frame(1.);
    assert!(sent(&rt).is_empty(), "made while the window was away");
    rt.update(|s, tx| crate::gate::focus(s, true, tx));
    rt.frame(0.2);
    assert!(sent(&rt).is_empty(), "made before the window settled");
    assert_eq!(crate::gate::take_attempted(), []);
    rt.frame(0.4);
    assert_eq!(sent(&rt), [creation(TITLE, true, &invitees, &id)]);
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    settle(&mut rt, 6);
    assert_eq!(sent(&rt).len(), 1, "sent again");
    assert_eq!(spoken(&mut rt), []);
}

// Test the final comparison separately from the connection's arrival hook.
// The open form still shows Ada; the latest fleet list may no longer do so.
#[test]
fn create_rechecks_the_current_fleet_even_before_the_displayed_names_change() {
    for change in ["unrelated", "removed", "renamed"] {
        let (mut rt, _link) = live_window();
        let invitees = filled_form(&mut rt, 1);
        assert_eq!(invitees, [ADA]);
        let id = send_id(&rt);
        reader_create(&mut rt);
        assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)]);
        assert!(answer(&mut rt, 0, confirmed()));
        rt.update(|s, tx| {
            assert!(s.data.fleet.read);
            match change {
                "unrelated" => {
                    s.data.fleet.agents.get_mut(LIN).unwrap().display_name = "Lin Two".into()
                }
                "removed" => assert!(s.data.fleet.agents.remove(ADA).is_some()),
                _ => s.data.fleet.agents.get_mut(ADA).unwrap().display_name = "Ada Two".into(),
            }
            assert_eq!(s.model.agent(ADA).unwrap().name, "Ada");
            crate::source::screen_reader::poll(s, tx);
        });
        if change == "unrelated" {
            assert_eq!(sent(&rt), [creation(TITLE, true, &invitees, &id)]);
            assert_eq!(crate::gate::take_authorized(), [operation(&id, TITLE)]);
        } else {
            assert!(
                sent(&rt).is_empty(),
                "{change}: used the old list of invitees"
            );
            assert!(crate::gate::take_attempted().is_empty());
            assert_eq!(send_id(&rt), id);
            assert_eq!(fields(&rt).0, TITLE);
        }
    }
}

#[test]
fn create_wont_ask_about_an_invitee_already_missing_from_the_latest_list() {
    let (mut rt, _link) = live_window();
    assert_eq!(filled_form(&mut rt, 1), [ADA]);
    let before = fields(&rt);
    rt.state.test_layout_only = true;
    rt.update(|s, _| {
        assert!(s.data.fleet.agents.remove(ADA).is_some());
        assert_eq!(s.model.agent(ADA).unwrap().name, "Ada");
    });
    reader_create(&mut rt);
    assert!(asks(&mut rt).is_empty(), "asked about a removed invitee");
    assert!(sent(&rt).is_empty());
    assert!(crate::gate::take_attempted().is_empty());
    assert_eq!(fields(&rt), before);
}

#[test]
fn return_on_the_focused_create_button_uses_the_same_check_as_return_in_the_title() {
    for physical in [false, true] {
        let mut rt = window(made());
        let invited = filled_form(&mut rt, 2);
        let id = send_id(&rt);
        rt.update(|_, tx| tx.focus(super::CREATE, true));
        settle(&mut rt, 2);
        assert_eq!(focused(&rt).as_deref(), Some(super::CREATE));
        if physical {
            physical_return(&mut rt);
            assert!(asks(&mut rt).is_empty());
            assert_eq!(admitted(&mut rt), [Press::Direct]);
        } else {
            key(&mut rt, Key::Enter, Mods::default());
            assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)]);
            assert!(sent(&rt).is_empty());
            assert!(crate::gate::take_attempted().is_empty());
            assert!(answer(&mut rt, 0, confirmed()));
            settle(&mut rt, 4);
            assert_eq!(admitted(&mut rt), [Press::Assistive]);
        }
        assert_eq!(sent(&rt), [creation(TITLE, true, &invited, &id)]);
        assert_eq!(crate::gate::take_authorized(), [operation(&id, TITLE)]);
    }
}

mod wait;
