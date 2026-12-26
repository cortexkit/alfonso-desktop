//! Do not disturb and Sleep picks whose press needs the computer check: a
//! screen reader's, or a Return with no physical key behind it, which a
//! program can send. What asks the check and in which words, what passes
//! the input gate and when, and what ends a check before anything is sent.

use alfonso_core::gate::{Operation, Press};
use alfonso_core::wire::bindings::LinkAnswer;
use alfonso_core::wire::{Link, Op, residence};
use rune::accesskit::Action;
use rune::{ElementInfo, Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use serde_json::{Value, json};
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

use super::{
    AGENT, Calls, DEADLINE, First, HOUR, NOW, SET, TURN_OFF, entry, key, physical_enter, pick,
    refused_mark, right_click, set_layers, sleep_claims, window_answering,
};
use crate::dialog::Dialog;
use crate::screen_tests::window_draws::in_window;
use crate::screen_tests::{click, settle};
use crate::source::Data;
use crate::source::screen_reader::{Asked, Recorder};
use crate::state::{App, FIRST, WindowId};

const DND_ON: &str = "Turn on Do not disturb for the selected Fonso";
const DND_OFF: &str = "Turn off Do not disturb for the selected Fonso";
const SLEEP: &str = "Put the selected Fonso to sleep";
const WAKE: &str = "Wake the selected Fonso";
const UNAVAILABLE: &str =
    "This computer can\u{2019}t confirm the action right now. Nothing was sent.";
const CANCELLED: &str = "Action cancelled.";
/// The next 08:00 after the scene's 19:42, which "Until 08:00" sends.
const MORNING: i64 = NOW + (12 * 60 + 18) * 60_000;
/// The end of the person's Do not disturb in the scenes that have one, and
/// the rail's entry that turns it off.
const ON_UNTIL: i64 = NOW + 118 * 60_000;
const TURN_OFF_ENTRY: &str = "Turn off Do not disturb, on until 21:40";
const SLEEP_FOR: &str = "Sleep for…";
const HOUR_COMMAND: &str = "Do not disturb Clio for 1 hour";

/// The window of [`window_answering`], with its computer checks going to a
/// recorded connection, linked and on epoch 8, and what the gate saw until
/// then forgotten.
fn checked(first: Option<First>) -> (Runtime<App>, Calls) {
    let (mut rt, calls) = window_answering(first);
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
    (rt, calls)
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

fn asked(summary: &str) -> Vec<(String, bool)> {
    vec![(summary.to_owned(), false)]
}

fn spoken(rt: &mut Runtime<App>) -> Vec<(WindowId, &'static str)> {
    recorder(rt).spoken.clone()
}

/// The kind of each press that passed the gate for a write, since the last
/// time this was asked.
fn admitted(rt: &mut Runtime<App>) -> Vec<Press> {
    std::mem::take(&mut recorder(rt).admitted)
}

fn first(rt: &Runtime<App>) -> WindowId {
    rt.state.windows.first_id()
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

fn wait(rt: &mut Runtime<App>, seconds: f64) {
    for _ in 0..(seconds * 100.).round() as u64 {
        rt.frame(0.01);
    }
}

fn operation(kind: &'static str, choice: impl Into<String>) -> Operation {
    Operation {
        kind,
        target: AGENT.into(),
        choice: choice.into(),
    }
}

fn hour_operation() -> Operation {
    operation("dnd.set", DEADLINE.to_string())
}

fn hour_request() -> (Op, Value) {
    (
        Op::CoreDndSet,
        json!({"scope": {"kind": "agent", "agent_id": AGENT}, "until_ms": DEADLINE}),
    )
}

/// Opens Clio's menu and in it the times of `hold`, by pointer. Opening
/// either asks nothing.
fn times(rt: &mut Runtime<App>, hold: &str) {
    right_click(rt);
    pick(rt, hold);
}

/// Opens Clio's Do not disturb times with keys, as a person on the
/// keyboard does, with the hour highlighted.
fn times_by_keys(rt: &mut Runtime<App>) {
    rt.update(|_, tx| tx.focus("rail-Clio", true));
    settle(rt, 2);
    key(rt, Key::ContextMenu);
    entry(rt, SET);
    // Past Show, Open in a new window, Details and Add to Do not disturb.
    for _ in 0..4 {
        key(rt, Key::Down);
    }
    key(rt, Key::Enter);
    entry(rt, HOUR);
}

/// A screen reader's press on the menu item it calls `spoken`, and the
/// frames after it.
fn assistive_item(rt: &mut Runtime<App>, spoken: &str) {
    let key = entry(rt, spoken).key.expect("a menu item has a key");
    assert!(
        rt.accessibility_action(&key, Action::Click, None),
        "{spoken}"
    );
    settle(rt, 2);
}

/// The command list, open on the commands that match `command`.
fn search(rt: &mut Runtime<App>, command: &str) {
    rt.update(|s, _| crate::panes::commands::open(s, FIRST));
    settle(rt, 2);
    key(rt, Key::Text(command.into()));
    assert!(option(rt, command).is_some(), "{command} is not listed");
}

/// The command list's row for `command`, if it lists one.
fn option(rt: &Runtime<App>, command: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.role == "option" && e.label.as_deref() == Some(command))
}

/// A screen reader's press on the command list's row for `command`.
fn assistive_command(rt: &mut Runtime<App>, command: &str) {
    search(rt, command);
    let key = option(rt, command)
        .and_then(|row| row.key)
        .expect("the command's row has a key");
    assert!(
        rt.accessibility_action(&key, Action::Click, None),
        "{command}"
    );
    settle(rt, 2);
}

/// Return as a program sends it, with no physical key behind it.
fn logical_enter(rt: &mut Runtime<App>) {
    key(rt, Key::Enter);
}

/// A held Return's repeat, with the physical key behind it.
fn physical_repeat(rt: &mut Runtime<App>) {
    rt.physical_key_input(
        PhysicalInput::Key {
            key: PhysicalKeyCode::Enter,
            mods: Mods::default(),
            text: None,
            consumed_mods: Mods::default(),
            pressed: true,
            repeat: true,
        },
        KeyEvent::from(Key::Enter),
        None,
    );
    settle(rt, 2);
}

/// The computer check takes the keyboard: the window stops being active,
/// and waits out the gate's dwell again once it is back.
fn away(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        s.windows.first_mut().gate.unsettle();
        crate::gate::focus(s, false, tx);
    });
}

fn back(rt: &mut Runtime<App>) {
    rt.update(|s, tx| crate::gate::focus(s, true, tx));
}

/// Fleet status rows as a whole resync lands them: each of `rows` replaces
/// what was held, and an Alfonso missing from them has no row.
fn land(data: &mut Data, rows: Value) {
    let reply = json!({"kind": "resync", "cursor": "test:1", "final": true, "agents": rows});
    data.apply_residences(residence::Update::Notice(residence::notice_for_tests(
        reply.to_string().as_bytes(),
    )));
}

/// Clio's fleet status row, idle, with the holds `layers`.
fn row(layers: Value) -> Value {
    json!({"agentId": AGENT, "activity": "idle", "dnd_layers": layers})
}

/// What the window's model shows of Clio's holds once it is built again
/// from its fleet status row: none without a row.
fn rebuild(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let layers = s
            .data
            .residences
            .rows
            .get(AGENT)
            .map(|row| row.dnd_layers.clone())
            .unwrap_or_default();
        let agent = s.model.agents.iter_mut().find(|a| a.id == AGENT).unwrap();
        agent.dnd = layers;
    });
    settle(rt, 2);
}

/// Two changes from the connection taken in one poll, as the window takes
/// a batch of them: `change` and then `back`. The computer check hears of
/// each before the window's model is built again from them.
fn one_drain(rt: &mut Runtime<App>, change: impl FnOnce(&mut Data), back: impl FnOnce(&mut Data)) {
    rt.update(|s, _| {
        change(&mut s.data);
        s.screen_reader.arrived(&s.data, &s.model);
        back(&mut s.data);
        s.screen_reader.arrived(&s.data, &s.model);
    });
}

/// Has the fleet name the Alfonsos `names` lists, by id, as the identity
/// list the window builds its model from would.
fn name_in_fleet(data: &mut Data, names: &[(&str, &str)]) {
    use cortexkit_agent_identity::{AgentFleetIdentityReply, Presence};
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../fixtures/agent-identity-reads-v1/fleet-identity.json"
    ))
    .unwrap();
    let mut reply = fixture[0]["reply"]["result"].clone();
    let entry = reply["agents"][2].clone();
    reply["agents"] = names
        .iter()
        .map(|(id, name)| {
            let mut row = entry.clone();
            row["agentId"] = json!(id);
            row["displayName"] = json!(name);
            row
        })
        .collect();
    let reply: AgentFleetIdentityReply = serde_json::from_value(reply).unwrap();
    let Presence::Present(agents) = reply.agents else {
        panic!("expected the identities");
    };
    data.fleet.replace(agents);
}

fn rename_in_fleet(data: &mut Data, id: &str, name: &str) {
    data.fleet.agents.get_mut(id).unwrap().display_name = name.into();
}

/// Has Clio wait for a paired computer's link, as one held there does
/// before that link answers; `here` binds it to this computer instead.
fn bind(data: &mut Data, agent: &str, here: bool) {
    if here {
        data.bindings.resolve(agent, None, |_| LinkAnswer::NoLink);
    } else {
        data.bindings
            .resolve(agent, Some("paired-fingerprint"), |_| LinkAnswer::NotYet);
    }
}

/// One way to pick a hold, with what its check says and what it sends.
struct Case {
    name: &'static str,
    /// Clio's holds before the pick, as the fleet status watch says.
    layers: Option<Value>,
    pick: fn(&mut Runtime<App>),
    summary: &'static str,
    operation: Operation,
    request: (Op, Value),
}

fn scope(kind: &str) -> Value {
    json!({"kind": kind, "agent_id": AGENT})
}

fn person_asleep() -> Value {
    json!([{"layer": "move_hold", "held_by": [{"claim": "person"}]}])
}

fn restart_pause() -> Value {
    json!([{"layer": "move_hold", "held_by": [{"claim": "restart", "until_ms": ON_UNTIL}]}])
}

fn quiet_until(until_ms: i64) -> Value {
    json!([{"layer": "user_agent", "until_ms": until_ms}])
}

/// Every hold each entry point offers: the rail's menus and the command
/// list, an hour, the next morning and no end, and both ends of each hold,
/// with Wake offered on the rail for a restart's pause as well.
fn cases() -> Vec<Case> {
    let set = |until: Option<i64>| match until {
        Some(until_ms) => json!({"scope": scope("agent"), "until_ms": until_ms}),
        None => json!({"scope": scope("agent")}),
    };
    let sleep = |until: Option<i64>| match until {
        Some(until_ms) => json!({"scope": scope("agent_move"), "until_ms": until_ms}),
        None => json!({"scope": scope("agent_move")}),
    };
    let clear = json!({"scope": scope("agent")});
    let wake = json!({"scope": scope("agent_move")});
    vec![
        Case {
            name: "rail, Do not disturb for an hour",
            layers: None,
            pick: |rt| {
                times(rt, SET);
                assistive_item(rt, HOUR);
            },
            summary: DND_ON,
            operation: hour_operation(),
            request: hour_request(),
        },
        Case {
            name: "rail, Do not disturb until 08:00",
            layers: None,
            pick: |rt| {
                times(rt, SET);
                assistive_item(rt, "Until 08:00, tomorrow");
            },
            summary: DND_ON,
            operation: operation("dnd.set", MORNING.to_string()),
            request: (Op::CoreDndSet, set(Some(MORNING))),
        },
        Case {
            name: "rail, Do not disturb until turned off",
            layers: None,
            pick: |rt| {
                times(rt, SET);
                assistive_item(rt, TURN_OFF);
            },
            summary: DND_ON,
            operation: operation("dnd.set", "agent"),
            request: (Op::CoreDndSet, set(None)),
        },
        Case {
            name: "rail, turn off Do not disturb",
            layers: Some(quiet_until(ON_UNTIL)),
            pick: |rt| {
                right_click(rt);
                assistive_item(rt, TURN_OFF_ENTRY);
            },
            summary: DND_OFF,
            operation: operation("dnd.clear", ""),
            request: (Op::CoreDndClear, clear.clone()),
        },
        Case {
            name: "rail, Sleep for an hour",
            layers: None,
            pick: |rt| {
                times(rt, SLEEP_FOR);
                assistive_item(rt, HOUR);
            },
            summary: SLEEP,
            operation: operation("dnd.set", format!("agent_move:{DEADLINE}")),
            request: (Op::CoreDndSet, sleep(Some(DEADLINE))),
        },
        Case {
            name: "rail, Sleep until woken",
            layers: None,
            pick: |rt| {
                times(rt, SLEEP_FOR);
                assistive_item(rt, "Until I wake it");
            },
            summary: SLEEP,
            operation: operation("dnd.set", "agent_move"),
            request: (Op::CoreDndSet, sleep(None)),
        },
        Case {
            name: "rail, Wake from the person's sleep",
            layers: Some(person_asleep()),
            pick: |rt| {
                right_click(rt);
                assistive_item(rt, "Wake Clio, asleep until you wake it");
            },
            summary: WAKE,
            operation: operation("dnd.clear", "agent_move"),
            request: (Op::CoreDndClear, wake.clone()),
        },
        Case {
            name: "rail, Wake from a restart's pause",
            layers: Some(restart_pause()),
            pick: |rt| {
                right_click(rt);
                assistive_item(rt, "Wake Clio");
            },
            summary: WAKE,
            operation: operation("dnd.clear", "agent_move"),
            request: (Op::CoreDndClear, wake.clone()),
        },
        Case {
            name: "command list, Do not disturb for an hour",
            layers: None,
            pick: |rt| assistive_command(rt, HOUR_COMMAND),
            summary: DND_ON,
            operation: hour_operation(),
            request: hour_request(),
        },
        Case {
            name: "command list, Do not disturb until 08:00",
            layers: None,
            pick: |rt| assistive_command(rt, "Do not disturb Clio until 08:00"),
            summary: DND_ON,
            operation: operation("dnd.set", MORNING.to_string()),
            request: (Op::CoreDndSet, set(Some(MORNING))),
        },
        Case {
            name: "command list, Do not disturb until turned off",
            layers: None,
            pick: |rt| assistive_command(rt, "Do not disturb Clio until I turn it off"),
            summary: DND_ON,
            operation: operation("dnd.set", "agent"),
            request: (Op::CoreDndSet, set(None)),
        },
        Case {
            name: "command list, turn off Do not disturb",
            layers: Some(quiet_until(ON_UNTIL)),
            pick: |rt| assistive_command(rt, "Turn off Do not disturb for Clio"),
            summary: DND_OFF,
            operation: operation("dnd.clear", ""),
            request: (Op::CoreDndClear, clear),
        },
        Case {
            name: "command list, Sleep for an hour",
            layers: None,
            pick: |rt| assistive_command(rt, "Sleep Clio for 1 hour"),
            summary: SLEEP,
            operation: operation("dnd.set", format!("agent_move:{DEADLINE}")),
            request: (Op::CoreDndSet, sleep(Some(DEADLINE))),
        },
        Case {
            name: "command list, Sleep until woken",
            layers: None,
            pick: |rt| assistive_command(rt, "Sleep Clio until I wake it"),
            summary: SLEEP,
            operation: operation("dnd.set", "agent_move"),
            request: (Op::CoreDndSet, sleep(None)),
        },
        Case {
            name: "command list, Wake",
            layers: Some(person_asleep()),
            pick: |rt| assistive_command(rt, "Wake Clio"),
            summary: WAKE,
            operation: operation("dnd.clear", "agent_move"),
            request: (Op::CoreDndClear, wake),
        },
    ]
}

// A screen reader's pick asks one check, in words that name neither the
// Alfonso nor the time, and lets no answer stand for a later action. It
// passes nothing at the gate and sends nothing, through later frames,
// until the confirmed answer passes the gate once, as a screen reader's
// press, and sends the exact change picked. Only the fleet status watch
// then shows a hold.
#[test]
fn every_hold_asks_in_its_own_words_and_sends_its_exact_change_once_confirmed() {
    for case in cases() {
        let name = case.name;
        let (mut rt, calls) = checked(None);
        if let Some(layers) = case.layers.clone() {
            set_layers(&mut rt, layers);
        }
        let shown = rt.state.model.agent(AGENT).unwrap().dnd.clone();
        (case.pick)(&mut rt);
        assert_eq!(summaries(&mut rt), asked(case.summary), "{name}");
        assert_eq!(
            crate::gate::take_attempted(),
            [],
            "{name}: the gate was asked first"
        );
        wait(&mut rt, 1.);
        assert!(calls.borrow().is_empty(), "{name} sent before the answer");
        assert_eq!(crate::gate::take_authorized(), [], "{name}");
        assert_eq!(admitted(&mut rt), [], "{name}");
        assert!(answer(&mut rt, 0, confirmed()), "{name}: the check ended");
        rt.frame(0.);
        assert_eq!(
            crate::gate::take_attempted(),
            std::slice::from_ref(&case.operation),
            "{name}"
        );
        assert_eq!(crate::gate::take_authorized(), [case.operation], "{name}");
        assert_eq!(admitted(&mut rt), [Press::Assistive], "{name}");
        assert_eq!(&*calls.borrow(), &[case.request], "{name}");
        assert!(!asks(&mut rt)[0].cancelled(), "{name}");
        wait(&mut rt, 1.);
        assert_eq!(calls.borrow().len(), 1, "{name} sent again");
        assert_eq!(crate::gate::take_attempted(), [], "{name}");
        assert_eq!(admitted(&mut rt), [], "{name}");
        assert_eq!(spoken(&mut rt), [], "{name}");
        assert_eq!(asks(&mut rt).len(), 1, "{name}");
        assert_eq!(
            rt.state.model.agent(AGENT).unwrap().dnd,
            shown,
            "{name}: only the fleet status watch shows a hold"
        );
    }
}

// The person's own pointer and keyboard pick at once, through the gate
// once. A screen reader and a Return with no physical key behind it each
// ask one check and pass nothing before its answer, from either entry
// point.
#[test]
fn each_kind_of_press_asks_one_check_or_sends_at_once() {
    for (entry_point, press) in [
        ("rail", "pointer"),
        ("rail", "logical key"),
        ("rail", "screen reader"),
        ("command list", "pointer"),
        ("command list", "physical key"),
        ("command list", "logical key"),
        ("command list", "screen reader"),
        ("rail", "physical key"),
    ] {
        let case = format!("{entry_point}, {press}");
        let (mut rt, calls) = checked(None);
        match (entry_point, press) {
            ("rail", "pointer") => {
                times(&mut rt, SET);
                pick(&mut rt, HOUR);
            }
            ("rail", "physical key") => {
                times_by_keys(&mut rt);
                physical_enter(&mut rt);
            }
            ("rail", "logical key") => {
                times_by_keys(&mut rt);
                logical_enter(&mut rt);
            }
            ("rail", _) => {
                times(&mut rt, SET);
                assistive_item(&mut rt, HOUR);
            }
            (_, "pointer") => {
                search(&mut rt, HOUR_COMMAND);
                let rect = option(&rt, HOUR_COMMAND).unwrap().rect;
                click(&mut rt, rect);
                settle(&mut rt, 2);
            }
            (_, "physical key") => {
                search(&mut rt, HOUR_COMMAND);
                physical_enter(&mut rt);
            }
            (_, "logical key") => {
                search(&mut rt, HOUR_COMMAND);
                logical_enter(&mut rt);
            }
            _ => assistive_command(&mut rt, HOUR_COMMAND),
        }
        assert!(rt.state.windows.first().menu.is_none(), "{case}");
        assert!(rt.state.windows.first().dialog.is_none(), "{case}");
        if matches!(press, "pointer" | "physical key") {
            assert_eq!(asks(&mut rt).len(), 0, "{case} asked");
            assert_eq!(crate::gate::take_authorized(), [hour_operation()], "{case}");
            assert_eq!(admitted(&mut rt), [Press::Direct], "{case}");
        } else {
            assert_eq!(summaries(&mut rt), asked(DND_ON), "{case}");
            assert_eq!(crate::gate::take_attempted(), [], "{case}");
            assert!(calls.borrow().is_empty(), "{case} sent first");
            assert!(answer(&mut rt, 0, confirmed()), "{case}");
            rt.frame(0.);
            assert_eq!(crate::gate::take_authorized(), [hour_operation()], "{case}");
            assert_eq!(admitted(&mut rt), [Press::Assistive], "{case}");
        }
        assert_eq!(&*calls.borrow(), &[hour_request()], "{case}");
        settle(&mut rt, 6);
        assert_eq!(calls.borrow().len(), 1, "{case} sent again");
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// A held Return's repeat, a pick in a window that hasn't been active and
// unmoved long enough, and one in a window a script drives neither ask
// nor pass the gate nor send. Once the window has settled, a fresh pick
// asks and sends once.
#[test]
fn a_repeat_an_unsettled_or_a_scripted_window_asks_and_sends_nothing() {
    for case in [
        "physical repeat",
        "logical repeat",
        "unsettled, screen reader",
        "unsettled, pointer",
        "script, screen reader",
        "script, pointer",
    ] {
        let (mut rt, calls) = checked(None);
        match case {
            "physical repeat" => {
                times_by_keys(&mut rt);
                physical_repeat(&mut rt);
            }
            "logical repeat" => {
                times_by_keys(&mut rt);
                rt.repeat_key(KeyEvent::from(Key::Enter));
                settle(&mut rt, 2);
            }
            _ => {
                times(&mut rt, SET);
                rt.update(|s, _| {
                    let gate = &mut s.windows.first_mut().gate;
                    if case.starts_with("unsettled") {
                        gate.unsettle();
                    } else {
                        gate.look_only();
                    }
                });
                if case.ends_with("pointer") {
                    pick(&mut rt, HOUR);
                } else {
                    assistive_item(&mut rt, HOUR);
                }
            }
        }
        settle(&mut rt, 4);
        assert_eq!(asks(&mut rt).len(), 0, "{case} asked");
        assert_eq!(crate::gate::take_attempted(), [], "{case}");
        assert_eq!(admitted(&mut rt), [], "{case}");
        assert!(calls.borrow().is_empty(), "{case} sent");
        assert_eq!(spoken(&mut rt), [], "{case}");
        if case.starts_with("script") {
            continue;
        }
        if case.starts_with("unsettled") {
            back(&mut rt);
            wait(&mut rt, 0.6);
        }
        rt.update(|s, _| *s.windows.first_mut().menu = None);
        settle(&mut rt, 2);
        times(&mut rt, SET);
        assistive_item(&mut rt, HOUR);
        assert_eq!(summaries(&mut rt), asked(DND_ON), "{case}");
        assert!(answer(&mut rt, 0, confirmed()), "{case}");
        rt.frame(0.);
        assert_eq!(crate::gate::take_authorized(), [hour_operation()], "{case}");
        assert_eq!(&*calls.borrow(), &[hour_request()], "{case}");
    }
}

/// Opens a check by a screen reader's pick of Do not disturb for an hour
/// on the rail.
fn open_check(rt: &mut Runtime<App>) {
    let before = asks(rt).len();
    times(rt, SET);
    assistive_item(rt, HOUR);
    assert_eq!(asks(rt).len(), before + 1, "the pick asks one check");
}

#[test]
fn a_hold_pick_requires_the_listed_agent_even_before_the_model_catches_up() {
    let (mut rt, calls) = checked(None);
    rt.update(|s, _| name_in_fleet(&mut s.data, &[(AGENT, "Clio")]));
    times(&mut rt, SET);
    rt.update(|s, _| name_in_fleet(&mut s.data, &[("OTHER", "Hazel")]));
    assert!(rt.state.model.agent(AGENT).is_some());
    assert!(rt.state.data.fleet.read);
    assert!(rt.state.data.fleet.name(AGENT).is_none());
    pick(&mut rt, HOUR);
    sent_nothing(&mut rt, &calls, "agent gone");
    assert!(asks(&mut rt).is_empty());
}

#[test]
fn a_quiet_command_cannot_clear_a_different_deadline() {
    let (mut rt, calls) = checked(None);
    quiet(&mut rt);
    let clear = "Turn off Do not disturb for Clio";
    search(&mut rt, clear);
    let rect = option(&rt, clear).unwrap().rect;
    set_layers(&mut rt, quiet_until(DEADLINE));
    click(&mut rt, rect);
    sent_nothing(&mut rt, &calls, "different end");
    assert!(asks(&mut rt).is_empty());
}

#[test]
fn a_time_menu_cannot_apply_a_hold_to_a_renamed_alfonso() {
    let (mut rt, calls) = checked(None);
    times(&mut rt, SET);
    let key = entry(&rt, HOUR).key.unwrap();
    rt.update(|s, _| {
        s.model
            .agents
            .iter_mut()
            .find(|a| a.id == AGENT)
            .unwrap()
            .name = "Renamed".into();
    });
    settle(&mut rt, 3);
    rt.accessibility_action(&key, Action::Click, None);
    settle(&mut rt, 3);
    assert!(asks(&mut rt).is_empty(), "asked about a stale name");
    sent_nothing(&mut rt, &calls, "renamed");
}

#[test]
fn a_held_clear_cannot_become_wake() {
    let (mut rt, calls) = checked(None);
    quiet(&mut rt);
    right_click(&mut rt);
    let [x, y, w, h] = entry(&rt, TURN_OFF_ENTRY).rect;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    asleep(&mut rt);
    rt.update(|s, _| {
        crate::shell::refresh_rail_menu(s);
    });
    settle(&mut rt, 3);
    let [a, b, w, h] = entry(&rt, "Wake Clio, asleep until you wake it").rect;
    assert!((a..a + w).contains(&x) && (b..b + h).contains(&y));
    rt.pointer_up(x, y);
    rt.frame(0.);
    sent_nothing(&mut rt, &calls, "replacement");
    assert!(asks(&mut rt).is_empty());
}

/// Nothing passed the gate or was sent for a check that ended, and nothing
/// is later either.
fn sent_nothing(rt: &mut Runtime<App>, calls: &Calls, case: &str) {
    settle(rt, 4);
    assert_eq!(crate::gate::take_attempted(), [], "{case}");
    assert_eq!(crate::gate::take_authorized(), [], "{case}");
    assert_eq!(admitted(rt), [], "{case}");
    assert!(calls.borrow().is_empty(), "{case} sent");
}

/// A fresh screen reader's pick after an ended check asks again and sends
/// the hour once when confirmed.
fn fresh_pick_sends_once(rt: &mut Runtime<App>, calls: &Calls, case: &str) {
    open_check(rt);
    let at = asks(rt).len() - 1;
    assert!(answer(rt, at, confirmed()), "{case}");
    rt.frame(0.);
    assert_eq!(crate::gate::take_authorized(), [hour_operation()], "{case}");
    assert_eq!(admitted(rt), [Press::Assistive], "{case}");
    assert_eq!(&*calls.borrow(), &[hour_request()], "{case}");
    wait(rt, 1.);
    assert_eq!(calls.borrow().len(), 1, "{case} sent again");
}

// The person's own pick of the same hour while a check waits, by pointer
// on the rail or by Return in the command list, ends the check and is the
// only write; the check's answer then does nothing.
#[test]
fn a_direct_pick_during_the_wait_ends_the_check_and_sends_once() {
    for case in ["rail, pointer", "command list, physical key"] {
        let (mut rt, calls) = checked(None);
        open_check(&mut rt);
        if case.starts_with("rail") {
            times(&mut rt, SET);
            pick(&mut rt, HOUR);
        } else {
            search(&mut rt, HOUR_COMMAND);
            physical_enter(&mut rt);
        }
        assert!(
            asks(&mut rt)[0].cancelled(),
            "{case}: the check still waits"
        );
        assert_eq!(crate::gate::take_authorized(), [hour_operation()], "{case}");
        assert_eq!(admitted(&mut rt), [Press::Direct], "{case}");
        assert_eq!(&*calls.borrow(), &[hour_request()], "{case}");
        assert!(
            !answer(&mut rt, 0, confirmed()),
            "{case}: the old check waited"
        );
        wait(&mut rt, 1.);
        assert_eq!(calls.borrow().len(), 1, "{case}: the answer sent again");
        assert_eq!(crate::gate::take_authorized(), [], "{case}");
        assert_eq!(admitted(&mut rt), [], "{case}");
        assert_eq!(spoken(&mut rt), [], "{case}");
        assert_eq!(asks(&mut rt).len(), 1, "{case}");
    }
}

// A declined check sends nothing and passes nothing at the gate. Opening
// the menu again ends a check still waiting, so a second screen reader's
// pick asks afresh rather than being told one is open; only the newest
// check's confirmation sends, once.
#[test]
fn a_declined_or_replaced_check_sends_nothing_and_a_fresh_pick_sends_once() {
    let (mut rt, calls) = checked(None);
    open_check(&mut rt);
    assert!(answer(&mut rt, 0, declined()));
    rt.frame(0.);
    assert_eq!(spoken(&mut rt), [(first(&rt), CANCELLED)]);
    sent_nothing(&mut rt, &calls, "declined");
    open_check(&mut rt);
    open_check(&mut rt);
    assert!(
        asks(&mut rt)[1].cancelled(),
        "the replaced check still waits"
    );
    assert_eq!(
        summaries(&mut rt),
        [DND_ON, DND_ON, DND_ON].map(|words| (words.to_owned(), false))
    );
    assert!(!answer(&mut rt, 1, confirmed()));
    sent_nothing(&mut rt, &calls, "replaced");
    assert!(answer(&mut rt, 2, confirmed()));
    rt.frame(0.);
    assert_eq!(crate::gate::take_authorized(), [hour_operation()]);
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    assert_eq!(&*calls.borrow(), &[hour_request()]);
    assert_eq!(spoken(&mut rt), [(first(&rt), CANCELLED)]);
}

// A connection that ends without an answer, a check the computer can't
// make, a confirmation that would stand for later actions, one that never
// comes in time, and no connection at the pick each say that nothing was
// sent, pass nothing at the gate and send nothing. A fresh pick then
// still sends once.
#[test]
fn a_lost_unavailable_or_late_answer_sends_nothing_and_a_fresh_pick_sends_once() {
    for case in [
        "lost",
        "unavailable",
        "reusable",
        "timed out",
        "no connection",
    ] {
        let (mut rt, calls) = checked(None);
        if case == "no connection" {
            rt.update(|s, _| *s.data.link = Link::Connecting);
            times(&mut rt, SET);
            assistive_item(&mut rt, HOUR);
            assert_eq!(asks(&mut rt).len(), 0, "{case}");
        } else {
            open_check(&mut rt);
            match case {
                "lost" => asks(&mut rt)[0].lose(),
                "unavailable" => {
                    assert!(answer(
                        &mut rt,
                        0,
                        Outcome::Unavailable {
                            reason: "no presence".into()
                        }
                    ));
                }
                "reusable" => {
                    assert!(answer(&mut rt, 0, Outcome::Confirmed { window_ms: 60_000 }));
                }
                _ => {
                    rt.frame(291.);
                }
            }
            rt.frame(0.);
        }
        assert_eq!(spoken(&mut rt), [(first(&rt), UNAVAILABLE)], "{case}");
        sent_nothing(&mut rt, &calls, case);
        if case == "timed out" {
            assert!(!answer(&mut rt, 0, confirmed()), "{case}: still waited");
            sent_nothing(&mut rt, &calls, case);
        }
        if case == "no connection" {
            rt.update(|s, _| {
                *s.data.link = Link::Connected {
                    modules: 4,
                    ready: 4,
                }
            });
        }
        fresh_pick_sends_once(&mut rt, &calls, case);
        assert_eq!(spoken(&mut rt), [(first(&rt), UNAVAILABLE)], "{case}");
    }
}

// Leaving the page, a dialog or a menu opened and closed again, or another
// of the app's windows becoming active, all while the check waits, end it
// silently: its confirmation passes nothing at the gate and sends nothing.
#[test]
fn leaving_the_page_or_another_window_becoming_active_ends_the_check() {
    for case in ["page", "dialog", "menu", "another window"] {
        let (mut rt, calls) = checked(None);
        open_check(&mut rt);
        match case {
            "page" => rt.update(|s, _| {
                s.show_view_keyed("Rooms");
            }),
            "dialog" => rt.update(|s, _| {
                s.open_dialog(FIRST, Dialog::SettingsChange);
                s.close_dialog(FIRST);
            }),
            "menu" => {
                right_click(&mut rt);
                rt.update(|s, _| *s.windows.first_mut().menu = None);
            }
            _ => {
                crate::windows::let_tests_open_windows();
                rt.update(crate::windows::new_window);
                settle(&mut rt, 2);
                let second = rt.shared_window_keys()[0].to_owned();
                in_window(&mut rt, &second, |s, tx| crate::gate::focus(s, true, tx));
            }
        }
        settle(&mut rt, 2);
        assert!(
            asks(&mut rt)[0].cancelled(),
            "{case}: the check still waits"
        );
        answer(&mut rt, 0, confirmed());
        sent_nothing(&mut rt, &calls, case);
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// The computer check takes the keyboard. Its confirmation waits until the
// window is back and has been active for the gate's dwell, then passes the
// gate once and sends once; later frames send nothing more.
#[test]
fn a_confirmation_waits_for_the_window_to_settle_again_then_sends_once() {
    let (mut rt, calls) = checked(None);
    open_check(&mut rt);
    away(&mut rt);
    assert!(answer(&mut rt, 0, confirmed()));
    rt.frame(1.);
    assert!(calls.borrow().is_empty(), "sent while the window was away");
    back(&mut rt);
    rt.frame(0.2);
    assert!(calls.borrow().is_empty(), "sent inside the dwell");
    assert_eq!(crate::gate::take_attempted(), []);
    rt.frame(0.4);
    assert_eq!(crate::gate::take_authorized(), [hour_operation()]);
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    assert_eq!(&*calls.borrow(), &[hour_request()]);
    wait(&mut rt, 2.);
    assert_eq!(calls.borrow().len(), 1, "sent again");
    assert_eq!(admitted(&mut rt), []);
    assert_eq!(spoken(&mut rt), []);
}

fn rail_hour(rt: &mut Runtime<App>) {
    times(rt, SET);
    assistive_item(rt, HOUR);
}

fn rail_turn_off(rt: &mut Runtime<App>) {
    right_click(rt);
    assistive_item(rt, TURN_OFF_ENTRY);
}

fn rail_wake(rt: &mut Runtime<App>) {
    right_click(rt);
    assistive_item(rt, "Wake Clio, asleep until you wake it");
}

fn rail_wake_restart(rt: &mut Runtime<App>) {
    right_click(rt);
    assistive_item(rt, "Wake Clio");
}

fn command_hour(rt: &mut Runtime<App>) {
    assistive_command(rt, HOUR_COMMAND);
}

fn no_row(rt: &mut Runtime<App>) {
    // The sample's fleet status rows include one for Clio, with no hold.
    rt.update(|s, _| land(&mut s.data, json!([])));
}

fn quiet(rt: &mut Runtime<App>) {
    set_layers(rt, quiet_until(ON_UNTIL));
}

fn asleep(rt: &mut Runtime<App>) {
    set_layers(rt, person_asleep());
}

fn paused(rt: &mut Runtime<App>) {
    set_layers(rt, restart_pause());
}

fn clear_operation() -> Operation {
    operation("dnd.clear", "")
}

fn clear_request() -> (Op, Value) {
    (Op::CoreDndClear, json!({"scope": scope("agent")}))
}

fn wake_operation() -> Operation {
    operation("dnd.clear", "agent_move")
}

fn wake_request() -> (Op, Value) {
    (Op::CoreDndClear, json!({"scope": scope("agent_move")}))
}

/// A check on Clio, and two changes from the connection taken in one
/// poll while it waits.
struct Drain {
    name: &'static str,
    /// Clio as the window knows it before the pick.
    before: fn(&mut Runtime<App>),
    pick: fn(&mut Runtime<App>),
    change: fn(&mut Data),
    back: fn(&mut Data),
    operation: fn() -> Operation,
    request: fn() -> (Op, Value),
}

/// What the connection's data says of Clio that a hold's check reviews:
/// the fleet's name, the holds in its fleet status row (none without a
/// row), its binding and whether it is read from another computer.
type Facts = (
    Option<String>,
    Option<Vec<alfonso_core::model::DndLayer>>,
    Option<u64>,
    Option<crate::source::reach::Away>,
);

fn facts(rt: &Runtime<App>) -> Facts {
    let data = &rt.state.data;
    (
        data.fleet.name(AGENT).map(str::to_owned),
        data.residences
            .rows
            .get(AGENT)
            .map(|row| row.dnd_layers.clone()),
        data.binding_number(AGENT),
        data.away(AGENT),
    )
}

// What the check reviewed changes and is put back between two polls of its
// window, so the window looks as it did at the pick: the fleet's name for
// Clio, a fleet status row for it with no hold coming and going (or
// going and coming back), its hold of the picked kind (Do not disturb's
// end, a claim on its sleep, a claim's end) and its binding. Each still
// ends the check; a fresh pick then asks again and sends once.
#[test]
fn a_change_put_back_within_one_batch_of_arrivals_still_ends_the_check() {
    for case in [
        Drain {
            name: "the fleet's name",
            before: |rt| rt.update(|s, _| name_in_fleet(&mut s.data, &[(AGENT, "Clio")])),
            pick: rail_hour,
            change: |data| rename_in_fleet(data, AGENT, "Interim name"),
            back: |data| rename_in_fleet(data, AGENT, "Clio"),
            operation: hour_operation,
            request: hour_request,
        },
        Drain {
            name: "a row with no hold comes and goes",
            before: no_row,
            pick: rail_hour,
            change: |data| land(data, json!([row(json!([]))])),
            back: |data| land(data, json!([])),
            operation: hour_operation,
            request: hour_request,
        },
        Drain {
            name: "a row with no hold goes and comes back",
            before: |rt| set_layers(rt, json!([])),
            pick: rail_hour,
            change: |data| land(data, json!([])),
            back: |data| land(data, json!([row(json!([]))])),
            operation: hour_operation,
            request: hour_request,
        },
        Drain {
            name: "Do not disturb's end",
            before: quiet,
            pick: rail_turn_off,
            change: |data| land(data, json!([row(quiet_until(ON_UNTIL + 60_000))])),
            back: |data| land(data, json!([row(quiet_until(ON_UNTIL))])),
            operation: clear_operation,
            request: clear_request,
        },
        Drain {
            name: "a claim on its sleep",
            before: asleep,
            pick: rail_wake,
            change: |data| {
                let claims = json!([{"claim": "person"}, {"claim": "restart"}]);
                land(
                    data,
                    json!([row(json!([{"layer": "move_hold", "held_by": claims}]))]),
                );
            },
            back: |data| land(data, json!([row(person_asleep())])),
            operation: wake_operation,
            request: wake_request,
        },
        Drain {
            name: "a claim's end",
            before: paused,
            pick: rail_wake_restart,
            change: |data| {
                let claims = json!([{"claim": "restart", "until_ms": ON_UNTIL + 60_000}]);
                land(
                    data,
                    json!([row(json!([{"layer": "move_hold", "held_by": claims}]))]),
                );
            },
            back: |data| land(data, json!([row(restart_pause())])),
            operation: wake_operation,
            request: wake_request,
        },
        Drain {
            name: "its binding",
            before: |rt| rt.update(|s, _| bind(&mut s.data, AGENT, true)),
            pick: rail_hour,
            change: |data| bind(data, AGENT, false),
            back: |data| bind(data, AGENT, true),
            operation: hour_operation,
            request: hour_request,
        },
    ] {
        let name = case.name;
        let (mut rt, calls) = checked(None);
        (case.before)(&mut rt);
        settle(&mut rt, 2);
        (case.pick)(&mut rt);
        assert_eq!(asks(&mut rt).len(), 1, "{name}");
        let mut reviewed = facts(&rt);
        one_drain(&mut rt, case.change, case.back);
        let now = facts(&rt);
        if name == "its binding" {
            // The same computer now has a new binding. The app can't start
            // a check while it's still connecting to the computer that holds the Fonso.
            assert_ne!(now.2, reviewed.2);
            reviewed.2 = now.2;
        }
        assert_eq!(now, reviewed, "{name}: the change wasn't put back");
        rt.frame(0.);
        assert!(
            asks(&mut rt)[0].cancelled(),
            "{name}: the check still waits"
        );
        answer(&mut rt, 0, confirmed());
        sent_nothing(&mut rt, &calls, name);
        assert_eq!(spoken(&mut rt), [], "{name}");
        (case.pick)(&mut rt);
        assert_eq!(asks(&mut rt).len(), 2, "{name}");
        assert!(answer(&mut rt, 1, confirmed()), "{name}");
        rt.frame(0.);
        assert_eq!(
            crate::gate::take_authorized(),
            [(case.operation)()],
            "{name}"
        );
        assert_eq!(admitted(&mut rt), [Press::Assistive], "{name}");
        assert_eq!(&*calls.borrow(), &[(case.request)()], "{name}");
    }
}

// What the check didn't review leaves it to finish: the same row landed
// again, another Alfonso's row, name and binding changing, Clio busy
// and idle again, and its other kind of hold changing, which the window's
// model then shows. A command list pick finishes the same way.
#[test]
fn identical_or_unrelated_arrivals_leave_the_check_to_send_once() {
    for case in [
        Drain {
            name: "the same row twice",
            before: quiet,
            pick: rail_turn_off,
            change: |data| land(data, json!([row(quiet_until(ON_UNTIL))])),
            back: |data| land(data, json!([row(quiet_until(ON_UNTIL))])),
            operation: clear_operation,
            request: clear_request,
        },
        Drain {
            name: "another Alfonso",
            before: |rt| {
                no_row(rt);
                rt.update(|s, _| name_in_fleet(&mut s.data, &[(AGENT, "Clio")]));
            },
            pick: rail_hour,
            change: |data| {
                // This reply replaces the whole fleet. Keep the Alfonso
                // whose command is pending when adding an unrelated one.
                name_in_fleet(data, &[(AGENT, "Clio"), ("OTHER", "Other")]);
                let layers = json!([{"layer": "user_agent", "until_ms": ON_UNTIL}]);
                land(
                    data,
                    json!([{"agentId": "OTHER", "activity": "idle", "dnd_layers": layers}]),
                );
                bind(data, "OTHER", false);
            },
            back: |data| {
                rename_in_fleet(data, "OTHER", "Renamed");
                land(
                    data,
                    json!([{"agentId": "OTHER", "activity": "busy", "dnd_layers": person_asleep()}]),
                );
                bind(data, "OTHER", true);
            },
            operation: hour_operation,
            request: hour_request,
        },
        Drain {
            name: "Clio busy and idle again",
            before: quiet,
            pick: rail_turn_off,
            change: |data| {
                let layers = quiet_until(ON_UNTIL);
                land(
                    data,
                    json!([{"agentId": AGENT, "activity": "busy", "dnd_layers": layers}]),
                );
            },
            back: |data| land(data, json!([row(quiet_until(ON_UNTIL))])),
            operation: clear_operation,
            request: clear_request,
        },
        Drain {
            name: "Sleep beside a Do not disturb check",
            before: quiet,
            pick: rail_turn_off,
            change: |data| {
                let layers = json!([
                    {"layer": "user_agent", "until_ms": ON_UNTIL},
                    {"layer": "move_hold", "held_by": [{"claim": "person"}]},
                ]);
                land(data, json!([row(layers)]));
            },
            back: |data| {
                let layers = json!([
                    {"layer": "user_agent", "until_ms": ON_UNTIL},
                    {"layer": "move_hold", "held_by": [{"claim": "person"}, {"claim": "restart"}]},
                ]);
                land(data, json!([row(layers)]));
            },
            operation: clear_operation,
            request: clear_request,
        },
        Drain {
            name: "Do not disturb beside a Wake check",
            before: asleep,
            pick: rail_wake,
            change: |data| {
                let layers = json!([
                    {"layer": "move_hold", "held_by": [{"claim": "person"}]},
                    {"layer": "user_agent", "until_ms": ON_UNTIL},
                ]);
                land(data, json!([row(layers)]));
            },
            back: |data| {
                let layers = json!([
                    {"layer": "move_hold", "held_by": [{"claim": "person"}]},
                    {"layer": "user_fleet"},
                ]);
                land(data, json!([row(layers)]));
            },
            operation: wake_operation,
            request: wake_request,
        },
        Drain {
            name: "a command list pick and another Alfonso",
            before: no_row,
            pick: command_hour,
            change: |data| {
                land(
                    data,
                    json!([{"agentId": "OTHER", "activity": "idle", "dnd_layers": []}]),
                );
            },
            back: |data| {
                land(
                    data,
                    json!([{"agentId": "OTHER", "activity": "busy", "dnd_layers": []}]),
                );
            },
            operation: hour_operation,
            request: hour_request,
        },
    ] {
        let name = case.name;
        let (mut rt, calls) = checked(None);
        (case.before)(&mut rt);
        settle(&mut rt, 2);
        (case.pick)(&mut rt);
        assert_eq!(asks(&mut rt).len(), 1, "{name}");
        one_drain(&mut rt, case.change, case.back);
        rebuild(&mut rt);
        rt.frame(0.);
        assert!(!asks(&mut rt)[0].closed(), "{name} ended the check");
        assert!(answer(&mut rt, 0, confirmed()), "{name}");
        rt.frame(0.);
        assert_eq!(
            crate::gate::take_authorized(),
            [(case.operation)()],
            "{name}"
        );
        assert_eq!(admitted(&mut rt), [Press::Assistive], "{name}");
        assert_eq!(&*calls.borrow(), &[(case.request)()], "{name}");
        wait(&mut rt, 1.);
        assert_eq!(calls.borrow().len(), 1, "{name} sent again");
        assert_eq!(spoken(&mut rt), [], "{name}");
    }
}

/// A check on Clio, a change to the window's picture of it before the
/// answer, and the pick the menu offers after that change.
struct Replaced {
    name: &'static str,
    before: fn(&mut Runtime<App>),
    pick: fn(&mut Runtime<App>),
    change: fn(&mut Runtime<App>),
    again: fn(&mut Runtime<App>),
    request: fn() -> (Op, Value),
}

// The window's own picture of Clio changes before the answer, with no
// arrival the check heard of: its Do not disturb given another end or set
// by someone else, the person's sleep given an end, a restart's pause
// joined by the person's sleep, or the name it shows. The check ends and
// sends nothing; the change on the menu then is a fresh pick, which asks
// again and sends once.
#[test]
fn a_hold_replaced_or_a_name_changed_before_the_answer_ends_the_check() {
    for case in [
        Replaced {
            name: "Do not disturb given another end",
            before: quiet,
            pick: rail_turn_off,
            change: |rt| set_layers(rt, quiet_until(ON_UNTIL + 20 * 60_000)),
            again: |rt| {
                right_click(rt);
                assistive_item(rt, "Turn off Do not disturb, on until 22:00");
            },
            request: clear_request,
        },
        Replaced {
            name: "Do not disturb set while an hour waits",
            before: no_row,
            pick: rail_hour,
            change: |rt| set_layers(rt, quiet_until(DEADLINE)),
            again: rail_hour,
            request: hour_request,
        },
        Replaced {
            name: "the person's sleep given an end",
            before: asleep,
            pick: rail_wake,
            change: |rt| sleep_claims(rt, json!([{"claim": "person", "until_ms": DEADLINE}])),
            again: |rt| {
                right_click(rt);
                assistive_item(rt, "Wake Clio, asleep until 20:42");
            },
            request: wake_request,
        },
        Replaced {
            name: "a restart's pause joined by the person's sleep",
            before: paused,
            pick: rail_wake_restart,
            change: |rt| {
                let claims =
                    json!([{"claim": "restart", "until_ms": ON_UNTIL}, {"claim": "person"}]);
                sleep_claims(rt, claims);
            },
            again: rail_wake,
            request: wake_request,
        },
        Replaced {
            name: "the name it shows",
            before: no_row,
            pick: rail_hour,
            change: |rt| {
                rt.update(|s, _| {
                    let agent = s.model.agents.iter_mut().find(|a| a.id == AGENT).unwrap();
                    agent.name = "Renamed".into();
                });
                settle(rt, 2);
            },
            again: rail_hour,
            request: hour_request,
        },
    ] {
        let name = case.name;
        let (mut rt, calls) = checked(None);
        (case.before)(&mut rt);
        (case.pick)(&mut rt);
        assert_eq!(asks(&mut rt).len(), 1, "{name}");
        (case.change)(&mut rt);
        settle(&mut rt, 2);
        assert!(
            asks(&mut rt)[0].cancelled(),
            "{name}: the check still waits"
        );
        answer(&mut rt, 0, confirmed());
        sent_nothing(&mut rt, &calls, name);
        assert_eq!(spoken(&mut rt), [], "{name}");
        (case.again)(&mut rt);
        assert_eq!(asks(&mut rt).len(), 2, "{name}");
        assert!(answer(&mut rt, 1, confirmed()), "{name}");
        rt.frame(0.);
        assert_eq!(admitted(&mut rt), [Press::Assistive], "{name}");
        assert_eq!(&*calls.borrow(), &[(case.request)()], "{name}");
        wait(&mut rt, 1.);
        assert_eq!(calls.borrow().len(), 1, "{name} sent again");
    }
}

// The rail offers Wake for a restart's pause alone, as the person's clear
// (checked like any other Wake above); the command list offers Wake only
// for the person's own sleep.
#[test]
fn a_restart_pause_alone_offers_wake_on_the_rail_but_not_in_the_command_list() {
    let (mut rt, calls) = checked(None);
    paused(&mut rt);
    right_click(&mut rt);
    entry(&rt, "Wake Clio");
    key(&mut rt, Key::Escape);
    rt.update(|s, _| crate::panes::commands::open(s, FIRST));
    settle(&mut rt, 2);
    key(&mut rt, Key::Text("Wake Clio".into()));
    assert!(option(&rt, "Wake Clio").is_none());
    rt.update(|s, _| s.close_dialog(FIRST));
    settle(&mut rt, 2);
    asleep(&mut rt);
    search(&mut rt, "Wake Clio");
    assert!(option(&rt, "Wake Clio").is_some());
    assert!(asks(&mut rt).is_empty());
    assert!(calls.borrow().is_empty());
}

// "Until 08:00" picked at 07:59 names that morning, from the rail and from
// the command list, which works out its time at the pick. Confirmed once
// 08:00 has passed, it is sent as picked, never as the next morning, and
// Agent Coordination's refusal of a time already past shows on Clio's row.
#[test]
fn a_morning_confirmed_after_it_passed_is_sent_as_picked_and_refused() {
    // 07:59 on the scene's day.
    let before = NOW - (11 * 60 + 43) * 60_000;
    let morning = before + 60_000;
    for entry_point in ["rail", "command list"] {
        let (mut rt, calls) = checked(Some(First::Refused("until_not_in_future")));
        rt.update(move |s, _| s.pin_sample_time(before));
        settle(&mut rt, 2);
        if entry_point == "rail" {
            times(&mut rt, SET);
            assistive_item(&mut rt, "Until 08:00, today");
        } else {
            assistive_command(&mut rt, "Do not disturb Clio until 08:00");
        }
        assert_eq!(summaries(&mut rt), asked(DND_ON), "{entry_point}");
        rt.update(move |s, _| s.model.now = morning + 60_000);
        settle(&mut rt, 2);
        assert!(answer(&mut rt, 0, confirmed()), "{entry_point}");
        rt.frame(0.);
        assert_eq!(
            crate::gate::take_authorized(),
            [operation("dnd.set", morning.to_string())],
            "{entry_point}"
        );
        assert_eq!(
            &*calls.borrow(),
            &[(
                Op::CoreDndSet,
                json!({"scope": scope("agent"), "until_ms": morning})
            )],
            "{entry_point}"
        );
        settle(&mut rt, 4);
        refused_mark(&rt);
        wait(&mut rt, 1.);
        assert_eq!(calls.borrow().len(), 1, "{entry_point}: sent again");
    }
}
