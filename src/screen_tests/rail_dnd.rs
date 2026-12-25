//! What the rail's hold controls show and what their presses send.

use std::{cell::RefCell, rc::Rc};

use alfonso_core::gate::{Gate, Operation};
use alfonso_core::wire::{Op, residence};
use rune::{
    ElementInfo, Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, PointerButton, Runtime,
};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{click, rect_of, settle, top_of, window_of};
use crate::{rail_scenes::RAIL_DND_SCENE_NOW as NOW, state::App};

mod checks;

const AGENT: &str = "Clio";
const SET: &str = "Do not disturb for…";
const HOUR: &str = "For 1 hour, until 20:42";
const DEADLINE: i64 = NOW + 3_600_000;
const REASON: &str = "Do not disturb wasn’t set. Try again.";

type Calls = Rc<RefCell<Vec<(Op, Value)>>>;

/// How the recorded module answers the first write; every later one succeeds.
#[derive(Clone, Copy)]
enum First {
    /// Prefrontal refuses it with this error code.
    Refused(&'static str),
    /// The write went out but its reply never came.
    Lost,
}

fn window(refuse_first: bool) -> (Runtime<App>, Calls) {
    window_answering(refuse_first.then_some(First::Refused("until_not_in_future")))
}

fn window_answering(first: Option<First>) -> (Runtime<App>, Calls) {
    let mut rt = window_of((1400., 1000.));
    let calls = Calls::default();
    let record = calls.clone();
    rt.update(|s, _| {
        s.pin_sample_time(NOW);
        crate::context_rail(s, false);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.data.dnd_calls = Some(Box::new(move |op, params| {
            let mut sent = record.borrow_mut();
            sent.push((op, params));
            if sent.len() == 1
                && let Some(first) = first
            {
                return Err(match first {
                    First::Refused(code) => CallError::Module(
                        serde_json::from_value(json!({
                            "code": code, "message": "the module's private wording"
                        }))
                        .unwrap(),
                    ),
                    First::Lost => CallError::OutcomeUnknown("recorded lost reply".into()),
                });
            }
            Ok(match op {
                Op::CoreDndSet => br#"{"result":{"ok":true,"replaced_until_ms":null,"held":true,"held_by":[{"claim":"person"}]}}"#.to_vec(),
                Op::CoreDndClear => br#"{"result":{"ok":true,"cleared":true,"held":true,"held_by":[{"claim":"restart"}]}}"#.to_vec(),
                _ => panic!("unexpected call: {}", op.name()),
            })
        }));
    });
    settle(&mut rt, 3);
    crate::gate::take_authorized();
    crate::gate::take_attempted();
    (rt, calls)
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent::from(key));
    settle(rt, 2);
}

/// Return from the person's own keyboard, down and then up, with the
/// physical key behind it. A Return with no physical key behind it may come
/// from a program, so a hold it picks waits for the computer check first
/// ([`checks`]); the menus and the command list open with either.
fn physical_enter(rt: &mut Runtime<App>) {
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
            KeyEvent::from(Key::Enter),
            None,
        );
        rt.frame(0.);
    }
    settle(rt, 2);
}

fn right_click(rt: &mut Runtime<App>) {
    let [x, y, w, h] = rect_of(rt, "rail-Clio").expect("Clio's rail row");
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.button_down(x, y, PointerButton::Secondary);
    rt.button_up(x, y, PointerButton::Secondary);
    settle(rt, 2);
}

fn entry(rt: &Runtime<App>, spoken: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.role == "menuitem" && e.label.as_deref() == Some(spoken))
        .unwrap_or_else(|| panic!("missing menu item: {spoken}"))
}

fn pick(rt: &mut Runtime<App>, spoken: &str) {
    let rect = entry(rt, spoken).rect;
    click(rt, rect);
    settle(rt, 2);
}

fn choose_hour(rt: &mut Runtime<App>) {
    right_click(rt);
    pick(rt, SET);
    pick(rt, HOUR);
}

#[test]
fn a_held_clear_cannot_become_wake() {
    let (mut rt, calls) = window(false);
    hold(&mut rt, NOW + 118 * 60_000);
    right_click(&mut rt);
    let [x, y, w, h] = entry(&rt, "Turn off Do not disturb, on until 21:40").rect;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    sleep_claims(&mut rt, json!([{"claim":"person"}]));
    rt.update(|s, _| {
        crate::shell::refresh_rail_menu(s);
    });
    settle(&mut rt, 3);
    let label = "Wake Clio, asleep until you wake it";
    let [a, b, w, h] = entry(&rt, label).rect;
    assert!((a..a + w).contains(&x) && (b..b + h).contains(&y));
    rt.pointer_up(x, y);
    settle(&mut rt, 4);
    assert!(
        calls.borrow().is_empty(),
        "replacement: {:?}",
        calls.borrow()
    );
    assert!(crate::gate::take_authorized().is_empty());
    rt.frame(1.);
    pick(&mut rt, label);
    assert_eq!(
        &*calls.borrow(),
        &[(
            Op::CoreDndClear,
            json!({"scope":{"agent_id":AGENT,"kind":"agent_move"}})
        )]
    );
}

#[test]
fn a_quiet_command_cannot_clear_a_different_deadline() {
    let (mut rt, calls) = window(false);
    hold(&mut rt, NOW + 118 * 60_000);
    let clear = "Turn off Do not disturb for Clio";
    let open = |rt: &mut Runtime<App>| {
        rt.update(|s, _| crate::panes::commands::open(s, crate::state::FIRST));
        settle(rt, 2);
        key(rt, Key::Text(clear.into()));
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.role == "option" && e.label.as_deref() == Some(clear))
            .expect("the original command")
            .rect
    };
    let rect = open(&mut rt);
    hold(&mut rt, DEADLINE);
    click(&mut rt, rect);
    settle(&mut rt, 4);
    assert!(
        calls.borrow().is_empty(),
        "new deadline: {:?}",
        calls.borrow()
    );
    assert!(crate::gate::take_authorized().is_empty());
    rt.frame(1.);
    let rect = open(&mut rt);
    click(&mut rt, rect);
    settle(&mut rt, 4);
    assert_eq!(
        &*calls.borrow(),
        &[(
            Op::CoreDndClear,
            json!({"scope":{"agent_id":AGENT,"kind":"agent"}})
        )]
    );
}

fn hold(rt: &mut Runtime<App>, until_ms: i64) {
    set_layers(rt, json!([{"layer": "user_agent", "until_ms": until_ms}]));
}

fn set_layers(rt: &mut Runtime<App>, layers: Value) {
    rt.update(|s, _| {
        let reply = json!({"kind": "resync", "cursor": "test:1", "final": true, "agents": [{
            "agentId": AGENT, "activity": "idle",
            "dnd_layers": layers,
        }]});
        s.data
            .apply_residences(residence::Update::Notice(residence::notice_for_tests(
                reply.to_string().as_bytes(),
            )));
        let layers = s.data.residences.rows[AGENT].dnd_layers.clone();
        s.model
            .agents
            .iter_mut()
            .find(|a| a.id == AGENT)
            .unwrap()
            .dnd = layers;
    });
    settle(rt, 2);
}

fn sleep_claims(rt: &mut Runtime<App>, claims: Value) {
    set_layers(rt, json!([{"layer":"move_hold","held_by":claims}]));
}

fn set_operation() -> Operation {
    Operation {
        kind: "dnd.set",
        target: AGENT.into(),
        choice: DEADLINE.to_string(),
    }
}

#[test]
fn rail_dnd_one_hour_authorizes_and_sends_exactly_one_request() {
    let (mut rt, calls) = window(false);
    choose_hour(&mut rt);
    assert_eq!(crate::gate::take_authorized(), [set_operation()]);
    assert_eq!(
        &*calls.borrow(),
        &[(
            Op::CoreDndSet,
            json!({
                "scope": {"kind": "agent", "agent_id": AGENT}, "until_ms": DEADLINE
            })
        )]
    );
    assert!(
        rt.state.model.agent(AGENT).unwrap().dnd.is_empty(),
        "only a fleet status update shows a hold"
    );
}

#[test]
fn rail_dnd_clear_authorizes_and_sends_exactly_one_request() {
    let (mut rt, calls) = window(false);
    hold(&mut rt, NOW + 118 * 60_000);
    right_click(&mut rt);
    pick(&mut rt, "Turn off Do not disturb, on until 21:40");
    assert_eq!(
        crate::gate::take_authorized(),
        [Operation {
            kind: "dnd.clear",
            target: AGENT.into(),
            choice: String::new(),
        }]
    );
    assert_eq!(
        &*calls.borrow(),
        &[(
            Op::CoreDndClear,
            json!({
                "scope": {"kind": "agent", "agent_id": AGENT}
            })
        )]
    );
}

#[test]
fn rail_dnd_escape_goes_back_to_the_same_anchor_without_a_write() {
    let (mut rt, calls) = window(false);
    right_click(&mut rt);
    let origin = rect_of(&rt, crate::menu::SURFACE).unwrap();
    pick(&mut rt, SET);
    assert_eq!(
        rect_of(&rt, crate::menu::SURFACE).unwrap()[..2],
        origin[..2]
    );
    let note = "Do not disturb Clio. Your own messages still reach it.";
    let line = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some(note) && !e.exiting)
        .unwrap();
    assert!(!line.focusable && line.role != "menuitem");
    key(&mut rt, Key::Escape);
    entry(&rt, SET);
    assert_eq!(rect_of(&rt, crate::menu::SURFACE), Some(origin));
    key(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().menu.is_none());
    assert!(calls.borrow().is_empty());
    assert!(crate::gate::take_attempted().is_empty());
}

#[test]
fn rail_dnd_context_key_and_arrows_pick_a_time() {
    let (mut rt, calls) = window(false);
    rt.update(|_, tx| tx.focus("rail-Clio", true));
    settle(&mut rt, 2);
    key(&mut rt, Key::ContextMenu);
    entry(&rt, SET);
    // Past Show, Open in a new window, Details and Add to Do not disturb.
    for _ in 0..4 {
        key(&mut rt, Key::Down);
    }
    key(&mut rt, Key::Enter);
    entry(&rt, HOUR);
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Up);
    physical_enter(&mut rt);
    assert_eq!(crate::gate::take_authorized(), [set_operation()]);
    assert_eq!(calls.borrow().len(), 1);
}

#[test]
fn rail_dnd_look_only_pick_cannot_send() {
    let (mut rt, calls) = window(false);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    choose_hour(&mut rt);
    assert!(
        calls.borrow().is_empty(),
        "the write reached the sender without authorization"
    );
    // A window a script drives is refused before its gate is asked for the
    // write, as every press that may need the computer check is.
    assert!(crate::gate::take_attempted().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn rail_dnd_command_list_and_menu_send_the_same_operation() {
    let (mut rt, calls) = window(false);
    choose_hour(&mut rt);
    let menu_op = crate::gate::take_authorized();
    rt.update(|s, _| crate::panes::commands::open(s, crate::state::FIRST));
    settle(&mut rt, 2);
    assert!(top_of(&rt, "Do not disturb Clio for 1 hour").is_none());
    key(&mut rt, Key::Text(AGENT.into()));
    assert!(top_of(&rt, "Show Clio").is_some());
    assert!(top_of(&rt, "Do not disturb Clio for 1 hour").is_none());
    key(&mut rt, Key::Escape);
    rt.update(|s, _| crate::panes::commands::open(s, crate::state::FIRST));
    settle(&mut rt, 2);
    key(&mut rt, Key::Text("Do not disturb Clio for 1 hour".into()));
    assert!(top_of(&rt, "Do not disturb Clio for 1 hour").is_some());
    physical_enter(&mut rt);
    assert_eq!(crate::gate::take_authorized(), menu_op);
    let sent = calls.borrow();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0], sent[1]);
}

fn refused_mark(rt: &Runtime<App>) {
    assert!(top_of(rt, "Not set").is_some());
    let row = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("rail-Clio"))
        .unwrap();
    assert_eq!(row.help.as_deref(), Some(REASON));
    assert_eq!(row.label, Some(format!("Clio, {REASON}")));
}

#[test]
fn rail_dnd_refusal_marks_the_affected_row_and_menu_until_a_success() {
    let (mut rt, calls) = window(true);
    choose_hour(&mut rt);
    refused_mark(&rt);
    right_click(&mut rt);
    assert!(top_of(&rt, REASON).is_some());
    assert!(top_of(&rt, "the module's private wording").is_none());
    rt.frame(0.6);
    pick(&mut rt, SET);
    pick(&mut rt, HOUR);
    assert_eq!(calls.borrow().len(), 2, "retry is another press");
    assert!(top_of(&rt, "Not set").is_none());
    right_click(&mut rt);
    assert!(top_of(&rt, REASON).is_none());
}

#[test]
fn rail_dnd_watch_confirms_the_requested_layer_after_a_refusal() {
    let (mut rt, _) = window(true);
    choose_hour(&mut rt);
    refused_mark(&rt);
    hold(&mut rt, DEADLINE);
    assert!(top_of(&rt, "Not set").is_none());
    right_click(&mut rt);
    assert!(top_of(&rt, REASON).is_none());
    entry(&rt, "Turn off Do not disturb, on until 20:42");
}

/// The words for a hold Prefrontal sends with no deadline. A timed hold a
/// year ahead once read the same, when "Until I turn it off" sent such a
/// deadline; it now says its own date like any timed hold.
#[test]
fn rail_dnd_narrow_mark_uses_the_same_end_words_as_the_wide_rail() {
    let (mut rt, _) = window(false);
    for (layers, help, shown) in [
        (
            json!([{"layer": "user_agent"}]),
            "until you turn it off",
            None,
        ),
        (
            json!([{"layer": "user_agent", "until_ms": NOW + 365 * 24 * 3_600_000}]),
            "until 24 Oct",
            Some("24 Oct"),
        ),
    ] {
        set_layers(&mut rt, layers);
        for open in [true, false] {
            rt.update(|s, _| *s.windows.first_mut().rail_open = open);
            settle(&mut rt, 2);
            let row = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some("rail-Clio"))
                .unwrap();
            assert_eq!(
                row.help.as_deref(),
                Some(format!("Do not disturb {help}").as_str())
            );
            assert_eq!(
                row.label.as_deref(),
                Some(format!("Clio, Do not disturb {help}").as_str())
            );
            assert!(top_of(&rt, "you turn it off").is_none());
            // The open rail writes a timed hold's end beside the name.
            if let (Some(shown), true) = (shown, open) {
                assert!(top_of(&rt, shown).is_some(), "{shown}");
            }
            assert_eq!(rect_of(&rt, "rail-hold-mark-Clio").is_some(), !open);
        }
    }
}

const TURN_OFF: &str = "Until I turn it off";

fn no_deadline_request() -> (Op, Value) {
    (
        Op::CoreDndSet,
        json!({"scope": {"kind": "agent", "agent_id": AGENT}}),
    )
}

fn no_deadline_operation() -> Operation {
    Operation {
        kind: "dnd.set",
        target: AGENT.into(),
        choice: "agent".into(),
    }
}

fn choose_turn_off(rt: &mut Runtime<App>) {
    right_click(rt);
    pick(rt, SET);
    pick(rt, TURN_OFF);
}

/// "Until I turn it off" sends one write with no `until_ms` member at all,
/// not a null and not a far deadline, whether the person clicks it, picks it
/// with keys, or runs it from the command list; each press authorizes that
/// exact write for this Alfonso, apart from any timed one.
#[test]
fn rail_dnd_until_turned_off_sends_no_deadline_from_every_path() {
    let (mut rt, calls) = window(false);
    choose_turn_off(&mut rt);
    assert_eq!(crate::gate::take_authorized(), [no_deadline_operation()]);
    assert_ne!(no_deadline_operation(), set_operation());
    assert_eq!(&*calls.borrow(), &[no_deadline_request()]);
    assert!(
        !calls.borrow()[0]
            .1
            .as_object()
            .unwrap()
            .contains_key("until_ms"),
        "a hold with no deadline named until_ms"
    );
    assert!(
        rt.state.model.agent(AGENT).unwrap().dnd.is_empty(),
        "only a fleet status update shows a hold"
    );

    // The keys and the command list each start in a fresh window, with no
    // pointer left resting over a menu from the click above.
    let (mut rt, calls) = window(false);
    rt.update(|_, tx| tx.focus("rail-Clio", true));
    settle(&mut rt, 2);
    key(&mut rt, Key::ContextMenu);
    entry(&rt, SET);
    for _ in 0..4 {
        key(&mut rt, Key::Down);
    }
    key(&mut rt, Key::Enter);
    entry(&rt, TURN_OFF);
    // Past the hour and the next 08:00.
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Down);
    physical_enter(&mut rt);
    assert_eq!(crate::gate::take_authorized(), [no_deadline_operation()]);
    assert_eq!(&*calls.borrow(), &[no_deadline_request()]);

    let (mut rt, calls) = window(false);
    rt.update(|s, _| crate::panes::commands::open(s, crate::state::FIRST));
    settle(&mut rt, 2);
    let command = "Do not disturb Clio until I turn it off";
    key(&mut rt, Key::Text(command.into()));
    assert!(top_of(&rt, command).is_some());
    physical_enter(&mut rt);
    assert_eq!(crate::gate::take_authorized(), [no_deadline_operation()]);
    assert_eq!(&*calls.borrow(), &[no_deadline_request()]);
}

/// A route Prefrontal doesn't take as the person's is refused a hold with
/// no deadline. The refusal shows on the row and nothing is sent again: no
/// retry, and no timed hold in its place.
#[test]
fn rail_dnd_until_turned_off_refused_marks_the_row_and_sends_nothing_more() {
    let (mut rt, calls) = window_answering(Some(First::Refused("person_route_required")));
    choose_turn_off(&mut rt);
    assert_eq!(crate::gate::take_authorized(), [no_deadline_operation()]);
    let reason = "This computer didn’t accept the change from this app.";
    assert!(top_of(&rt, "Not set").is_some());
    let row = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("rail-Clio"))
        .unwrap();
    assert_eq!(row.help.as_deref(), Some(reason));
    for _ in 0..5 {
        rt.frame(0.6);
    }
    settle(&mut rt, 2);
    assert_eq!(&*calls.borrow(), &[no_deadline_request()]);
    assert!(crate::gate::take_authorized().is_empty());
    right_click(&mut rt);
    assert!(top_of(&rt, reason).is_some());
    assert!(top_of(&rt, "the module's private wording").is_none());
}

/// A lost reply leaves the row marked until the fleet watch shows the
/// person's own hold with no deadline. No hold, a timed one, or the fleet's
/// hold with no deadline confirms nothing.
#[test]
fn rail_dnd_lost_reply_is_settled_only_by_a_hold_with_no_deadline() {
    let (mut rt, calls) = window_answering(Some(First::Lost));
    choose_turn_off(&mut rt);
    let reason = "Do not disturb may not have been set. Look at Clio in the list.";
    let marked = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("rail-Clio"))
            .unwrap()
            .help
            .is_some_and(|help| help.contains(reason))
    };
    assert!(marked(&rt));
    for layers in [
        json!([]),
        json!([{"layer": "user_agent", "until_ms": DEADLINE}]),
        json!([{"layer": "user_fleet"}]),
    ] {
        set_layers(&mut rt, layers.clone());
        assert!(marked(&rt), "{layers} confirmed a hold with no deadline");
    }
    set_layers(&mut rt, json!([{"layer": "user_agent"}]));
    assert!(!marked(&rt));
    assert!(top_of(&rt, "Not set").is_none());
    right_click(&mut rt);
    entry(&rt, "Turn off Do not disturb, on until you turn it off");
    assert_eq!(calls.borrow().len(), 1, "a lost reply was sent again");
}

#[test]
fn rail_sleep_indefinitely_authorizes_and_sends_one_deadline_free_request() {
    let (mut rt, calls) = window(false);
    right_click(&mut rt);
    let origin = rect_of(&rt, crate::menu::SURFACE).unwrap();
    pick(&mut rt, "Sleep for…");
    assert_eq!(
        rect_of(&rt, crate::menu::SURFACE).unwrap()[..2],
        origin[..2]
    );
    for words in [
        "Clio ends its turn and gets nothing until it wakes.",
        "Sending it a message wakes it.",
    ] {
        let line = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(words))
            .unwrap();
        assert!(!line.focusable && line.role != "menuitem");
    }
    key(&mut rt, Key::Escape);
    assert_eq!(rect_of(&rt, crate::menu::SURFACE), Some(origin));
    pick(&mut rt, "Sleep for…");
    pick(&mut rt, "Until I wake it");
    let requests = calls.borrow();
    assert_eq!(requests.len(), 1, "one pick sends one request");
    assert!(
        requests[0].1.get("until_ms").is_none(),
        "indefinite Sleep sent an until_ms"
    );
    assert_eq!(
        requests[0],
        (
            Op::CoreDndSet,
            json!({"scope":{"agent_id":AGENT,"kind":"agent_move"}})
        )
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [Operation {
            kind: "dnd.set",
            target: AGENT.into(),
            choice: "agent_move".into(),
        }]
    );
}

#[test]
fn rail_sleep_wake_clears_the_person_and_leaves_restart_to_the_watch() {
    let (mut rt, calls) = window(false);
    sleep_claims(&mut rt, json!([{"claim":"restart"}, {"claim":"person"}]));
    right_click(&mut rt);
    pick(&mut rt, "Wake Clio, asleep until you wake it");
    assert_eq!(
        &*calls.borrow(),
        &[(
            Op::CoreDndClear,
            json!({"scope":{"agent_id":AGENT,"kind":"agent_move"}})
        )]
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [Operation {
            kind: "dnd.clear",
            target: AGENT.into(),
            choice: "agent_move".into(),
        }]
    );
    assert!(
        top_of(&rt, "Still asleep").is_none(),
        "held by another claim is a successful wake"
    );
    sleep_claims(
        &mut rt,
        json!([{"claim":"restart", "until_ms": NOW + 118 * 60_000}]),
    );
    for open in [true, false] {
        rt.update(|s, _| *s.windows.first_mut().rail_open = open);
        settle(&mut rt, 2);
        let row = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("rail-Clio"))
            .unwrap();
        assert_eq!(
            row.help.as_deref(),
            Some("Clio is paused while CortexKit restarts, until 21:40.")
        );
        assert_eq!(row.label, row.help);
        assert_eq!(rect_of(&rt, "rail-hold-mark-Clio").is_some(), !open);
        assert!(top_of(&rt, "On hold").is_none());
    }
}

#[test]
fn rail_sleep_offers_wake_for_a_restart_pause_and_sends_the_persons_clear() {
    let (mut rt, calls) = window(false);
    sleep_claims(
        &mut rt,
        json!([{"claim":"restart", "until_ms": NOW + 118 * 60_000}]),
    );
    right_click(&mut rt);
    let line = rt
        .elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.text.as_deref()
                    == Some("Clio is paused while CortexKit restarts, until 21:40.")
        })
        .unwrap();
    assert!(!line.focusable && line.role != "menuitem");
    // Prefrontal lets the person's Wake end a restart's pause too, so the
    // menu offers it, as the same request a person's own sleep takes.
    pick(&mut rt, "Wake Clio");
    assert_eq!(
        &*calls.borrow(),
        &[(
            Op::CoreDndClear,
            json!({"scope":{"agent_id":AGENT,"kind":"agent_move"}})
        )]
    );
}

#[test]
fn rail_sleep_commands_only_appear_in_search_and_use_the_same_operation() {
    let (mut rt, calls) = window(false);
    rt.update(|s, _| crate::panes::commands::open(s, crate::state::FIRST));
    settle(&mut rt, 2);
    assert!(top_of(&rt, "Sleep Clio until I wake it").is_none());
    key(&mut rt, Key::Text("Sleep Clio until I wake it".into()));
    assert!(top_of(&rt, "Sleep Clio until I wake it").is_some());
    physical_enter(&mut rt);
    assert_eq!(
        &*calls.borrow(),
        &[(
            Op::CoreDndSet,
            json!({"scope":{"agent_id":AGENT,"kind":"agent_move"}})
        )]
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [Operation {
            kind: "dnd.set",
            target: AGENT.into(),
            choice: "agent_move".into(),
        }]
    );
}
