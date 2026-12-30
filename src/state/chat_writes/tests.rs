//! Send, Try again and Send now in a chat, pressed by each kind of input.
//! The computer check goes to a recorded connection rather than the
//! system, and sends, promotions and wakes go to lists rather than a
//! connection, so a test sees exactly what each press asked and wrote.

use alfonso_core::gate::{DWELL, Gate, Operation, Press};
use alfonso_core::model::{DndLayer, HoldClaim};
use alfonso_core::wire::Link;
use alfonso_core::wire::outbox;
use alfonso_core::wire::transcript::Key as ChatKey;
use rune::accesskit::Action;
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

use crate::screen_tests::{
    click, labelled, physical_return, press_return, rect_of, settle, window,
};
use crate::source::dnd_writes::WakeReply;
use crate::source::screen_reader::Recorder;
use crate::state::App;

mod send;
mod sent;

#[test]
fn chat_listed_retry_uses_the_live_offer_or_the_older_text_path() {
    use serde_json::json;

    let (mut rt, agent) = chat();
    let key = chat_key();
    rt.update(|s, _| {
        let selection =
            serde_json::from_value(json!({"provider":"sample", "model":"green"})).unwrap();
        let details = alfonso_core::wire::details::Details {
            head: Some((HARNESS.into(), selection)),
            ..Default::default()
        };
        s.data.details.apply(agent.clone(), Ok((details, vec![])));

        let list = json!({"log":"listed-retry", "asOf":4,"stretches":[{}],"entries":[
                {"id":"chat","kind":"chat","simple":true,"rev":1,"place":"~",
                    "content":{}},
                {"id":"text","kind":"person","state":"refused","simple":true,"rev":2,
                    "place":"~001797940800000","content":{"state":"unsent","reason":"error",
                        "runnerCode":"account_limit_exhausted","text":"Hello","parts":[]}},
                {"id":"files","kind":"person","state":"refused","simple":true,"rev":3,
                    "place":"~001797940800001","content":{"state":"unsent","reason":"error",
                        "runnerCode":"account_limit_exhausted","text":"Hello",
                        "parts":[{"type":"file","filename":"example.png",
                            "sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"}]}},
                {"id":"older-failure","kind":"person","state":"refused","simple":true,"rev":4,
                    "place":"~001797940800002","content":{"state":"unsent","reason":"error",
                        "text":"Try once more","parts":[]}}
        ]});
        s.data
            .hold_chat_as(&key, &serde_json::from_value(list).unwrap(), s.clock.now());
        for (sender, guarded, text) in [
            (json!({"retryUnsent":true}), true, true),
            (json!({"steer":true}), false, true),
            (json!({"retryUnsent":false}), false, false),
        ] {
            s.data.chat_stands_now(&key, json!({"sender":sender}));
            assert_eq!(super::offers_listed_retry(&s.data, &agent, &key), guarded);
            let offers = |id| super::can_send_listed(&s.data, &agent, &key, id, s.clock.now());
            assert_eq!(offers("text"), text);
            assert_eq!(offers("files"), guarded);
            assert_eq!(offers("older-failure"), text);
        }
        assert!(s.chat_sends.as_ref().unwrap().is_empty());
    });
}

const HARNESS: &str = "broca";
const SESSION: &str = "ses_checked_chat";
const WORDS: &str = "Private words for the chat";

fn chat_key() -> ChatKey {
    (HARNESS.into(), SESSION.into())
}

/// The first Fonso's chat alone in a settled window, reading a ready
/// session, with `WORDS` in its message box. Its computer checks go to a
/// recorded connection on epoch 8.
fn chat() -> (Runtime<App>, String) {
    let mut rt = window();
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let id = agent.clone();
    rt.update(move |s, _| {
        s.show_alone(id.clone());
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let row = serde_json::from_value(serde_json::json!({
            "agentId": id, "activity": "idle",
            "residence": { "harness": HARNESS, "session": SESSION, "state": "active" }
        }))
        .unwrap();
        s.data.residences.rows.insert(id.clone(), row);
        s.data
            .hold_chat_page(&chat_key(), &serde_json::json!({"messages": []}));
        s.chat_sends = Some(Vec::new());
        s.chat_promotions = Some(Vec::new());
        *s.data.link = Link::Connected {
            modules: 2,
            ready: 2,
        };
        s.data.sign_ins_transport_epoch = Some(8);
        s.screen_reader.recorded = Some(Recorder::new(8));
        s.chat_draft(crate::state::FIRST, &id).insert(WORDS);
    });
    settle(&mut rt, 3);
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    (rt, agent)
}

fn checks(rt: &mut Runtime<App>) -> &mut Recorder {
    rt.state.screen_reader.recorded.as_mut().unwrap()
}

/// What each computer check asked, and whether it let an answer stand for
/// a later action.
fn asked(rt: &mut Runtime<App>) -> Vec<(String, bool)> {
    checks(rt)
        .asks
        .iter()
        .map(|ask| (ask.summary.clone(), ask.reuse))
        .collect()
}

fn admitted(rt: &mut Runtime<App>) -> Vec<Press> {
    checks(rt).admitted.clone()
}

/// The messages handed over to be sent.
fn sends(rt: &Runtime<App>) -> &[outbox::Sent] {
    rt.state.chat_sends.as_deref().unwrap()
}

/// The promotions handed over, each with the operation its press passed.
fn promotions(rt: &Runtime<App>) -> &[(Operation, String)] {
    rt.state.chat_promotions.as_deref().unwrap()
}

/// The kinds of press a person or a program makes on a control.
#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    /// The person's pointer.
    Pointer,
    /// A key on the person's keyboard, with its physical code.
    Physical,
    /// A key with no physical code behind it.
    Logical,
    /// A screen reader's press.
    Assistive,
}

/// The person's own presses, which act at once.
const DIRECT: [By; 2] = [By::Pointer, By::Physical];
/// The presses that ask the computer check first.
const CHECKED: [By; 2] = [By::Logical, By::Assistive];

/// Presses the control `key` with a pointer or a screen reader, and draws
/// the frame after it.
fn tap(rt: &mut Runtime<App>, by: By, key: &str) {
    match by {
        By::Pointer => {
            let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is not drawn"));
            click(rt, rect);
        }
        By::Assistive => {
            assert!(
                rt.accessibility_action(key, Action::Click, None),
                "{key} is not drawn"
            );
            rt.frame(0.);
        }
        By::Physical | By::Logical => unreachable!("{by:?} is a key"),
    }
}

/// Return, with its physical code or without, and the frame after it; a
/// physical Return is released again.
fn enter(rt: &mut Runtime<App>, by: By) {
    match by {
        By::Physical => physical_return(rt),
        By::Logical => press_return(rt, false),
        By::Pointer | By::Assistive => unreachable!("{by:?} is not a key"),
    }
}

/// Return held down on the person's keyboard, as the key repeats.
fn repeated_return(rt: &mut Runtime<App>) {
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

/// Answers the newest check as `outcome`, then draws enough frames for the
/// window to take the answer. Whether the window still waited for it.
fn answer(rt: &mut Runtime<App>, outcome: Outcome) -> bool {
    let now = crate::gate::now(&rt.state);
    let waiting = checks(rt).asks.last_mut().unwrap().answer(outcome, now);
    settle(rt, 4);
    waiting
}

fn confirm(rt: &mut Runtime<App>) -> bool {
    answer(rt, Outcome::Confirmed { window_ms: 0 })
}

/// The window polls once, which ends a check whose target changed, and
/// the check was ended before its answer came: an answer now finds no
/// window waiting for it.
fn ended_before_the_answer(rt: &mut Runtime<App>) {
    rt.frame(0.);
    assert!(
        checks(rt).asks.last().unwrap().cancelled(),
        "the check still waits"
    );
    assert!(!confirm(rt), "the check took its answer");
}

fn declined() -> Outcome {
    Outcome::Declined {
        reason: "person".into(),
        retry_after_ms: None,
    }
}

/// The computer check took the keyboard and was answered while the window
/// was away; `meanwhile` runs before the window comes back and waits out
/// the gate's dwell. Whether the window still waited for the answer.
fn confirm_away(rt: &mut Runtime<App>, meanwhile: impl FnOnce(&mut App)) -> bool {
    rt.update(|s, tx| {
        s.windows.first_mut().gate.unsettle();
        crate::gate::focus(s, false, tx);
    });
    let now = crate::gate::now(&rt.state);
    let waiting = checks(rt)
        .asks
        .last_mut()
        .unwrap()
        .answer(Outcome::Confirmed { window_ms: 0 }, now);
    rt.frame(0.);
    rt.update(|s, _| meanwhile(s));
    rt.update(|s, tx| crate::gate::focus(s, true, tx));
    rt.frame(DWELL.as_secs_f64() + 0.1);
    settle(rt, 3);
    waiting
}

/// One change reaching the data layer from the connection, as the live
/// drain hands each one to the waiting check before the model is built
/// again.
fn arrive(s: &mut App, change: impl FnOnce(&mut App)) {
    change(s);
    s.screen_reader.arrived(&s.data, &s.model);
}

/// The message box's field of `agent`'s chat, clicked to take the keyboard.
fn focus_box(rt: &mut Runtime<App>, agent: &str) {
    let label = format!("Message {}", rt.state.agent(agent).unwrap().name);
    let rect = labelled(rt, &label).expect("the message field");
    click(rt, rect);
}

/// Sets the chat's session running a turn that takes a message into it
/// and lets this app move a queued message into it.
fn running(s: &mut App) {
    let key = chat_key();
    s.data.chat_works(&key, true);
    let sender = serde_json::json!({"modes": ["steer"], "interrupt": false, "promote": true});
    s.data
        .chat_says(&key, serde_json::json!({"sender": sender}));
}

/// The person's own sleep claim on a Fonso.
fn sleep() -> DndLayer {
    DndLayer {
        layer: "move_hold".into(),
        until_ms: None,
        held_by: vec![HoldClaim {
            claim: "person".into(),
            until_ms: None,
        }],
    }
}

/// The replies of the wakes sends asked for, kept open so each wake waits
/// for its answer.
type Wakes = std::rc::Rc<std::cell::RefCell<Vec<std::sync::mpsc::Sender<WakeReply>>>>;

/// Puts the Fonso to sleep at the person's word, as both the status row
/// and the model show it, and records the wake a send asks for.
fn asleep(rt: &mut Runtime<App>, agent: &str, wakes: &Wakes) {
    let (id, wakes) = (agent.to_owned(), wakes.clone());
    rt.update(move |s, _| {
        s.data.residences.rows.get_mut(&id).unwrap().dnd_layers = vec![sleep()];
        s.model
            .agents
            .iter_mut()
            .find(|row| row.id == id)
            .unwrap()
            .dnd = vec![sleep()];
        s.data.dnd_wake_calls = Some(Box::new(move |_, _, reply| wakes.borrow_mut().push(reply)));
    });
    settle(rt, 3);
    assert!(rt.state.person_sleeping(agent));
}
