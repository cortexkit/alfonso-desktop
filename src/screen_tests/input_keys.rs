//! The Input settings' keys in a chat's message box: what Return, ⌘Return
//! and ⌥Return (Enter, Ctrl+Enter and Alt+Enter off macOS) do while a reply
//! runs, as the person set them, and the hold of a key set to Interrupt.

use super::*;

use alfonso_core::input::{KeyChoice, SendKey};
use alfonso_core::panes::chat_files::send_operation;
use alfonso_core::wire::outbox::{Delivery, SendState};
use alfonso_core::wire::stop;

const WORDS: &str = "Look at the failing test first";
/// The run the recorded running chat has.
const RUN: &str = "r1";

fn enter(mods: Mods) -> KeyEvent {
    KeyEvent {
        key: Key::Enter,
        mods,
    }
}

/// ⌥Return, as the system reports it (Alt+Enter off macOS).
fn option_return() -> KeyEvent {
    enter(Mods {
        alt: true,
        ..Mods::default()
    })
}

/// ⌘Return, as the system reports it (Ctrl+Enter off macOS).
pub(super) fn command_return() -> KeyEvent {
    let mac = cfg!(target_os = "macos");
    enter(Mods {
        cmd: true,
        ctrl: !mac,
        logo: mac,
        ..Mods::default()
    })
}

fn shift_return() -> KeyEvent {
    enter(Mods {
        shift: true,
        ..Mods::default()
    })
}

/// The running chat, whose reply this app may stop, with `WORDS` typed in
/// its message box, which holds the keyboard. Sends are kept rather than
/// sent, and the window's gate lets a press through.
fn typed() -> (Runtime<App>, String, alfonso_core::wire::transcript::Key) {
    let (mut rt, agent, key) = running_composer();
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.chat_sends = Some(Vec::new());
    });
    focus_message_box(&mut rt);
    press_text(&mut rt, WORDS);
    assert_eq!(draft(&rt, &agent), WORDS, "typing reached the box");
    let _ = crate::gate::take_authorized();
    (rt, agent, key)
}

fn draft(rt: &Runtime<App>, agent: &str) -> String {
    rt.state.composer(agent).unwrap().draft.text.clone()
}

fn sends(rt: &Runtime<App>) -> Vec<alfonso_core::wire::outbox::Sent> {
    rt.state.chat_sends.clone().unwrap_or_default()
}

/// Holds ⌥Return for `seconds`, then lets it go.
fn hold_option_return(rt: &mut Runtime<App>, seconds: f64) {
    rt.key(option_return());
    rt.frame(0.);
    pass(rt, seconds);
    rt.key_up(option_return());
    rt.frame(0.);
}

/// Takes away this app's right to stop the running reply, as a chat's
/// reader does for a session it doesn't let the app stop.
fn not_interruptible(rt: &mut Runtime<App>, key: &alfonso_core::wire::transcript::Key) {
    let key = key.clone();
    rt.update(move |s, _| {
        let mut page = crate::chat::scenes::running_page();
        page["sender"]["interrupt"] = false.into();
        crate::chat::scenes::hold_page(s, &key, &page);
    });
    settle(rt, 2);
}

fn chat_pane(rt: &Runtime<App>) -> u64 {
    rt.state
        .shown_panes(crate::state::FIRST)
        .into_iter()
        .find(|(_, component)| component.is_chat())
        .expect("the chat is drawn")
        .0
}

#[test]
fn option_return_held_sends_the_message_queued_and_stops_the_turn_once_it_is_taken() {
    let (mut rt, agent, key) = typed();
    rt.key(option_return());
    rt.frame(0.);
    assert_eq!(
        crate::gate::take_authorized(),
        [stop::interrupt_operation(
            RUN,
            send_operation(&key.1, WORDS, &[])
        )],
        "the press authorizes the stop and the message as one"
    );
    assert!(
        rt.state
            .stop_look(crate::state::FIRST, &agent)
            .interrupting
            .is_some(),
        "the hold shows"
    );
    assert!(
        rect_of(&rt, "interrupt").is_some() && rect_of(&rt, "send").is_none(),
        "Stop's look stands in Send's place"
    );
    // The held key repeats; that starts nothing more.
    rt.repeat_key(option_return());
    pass(&mut rt, 1.4);
    assert!(sends(&rt).is_empty(), "sent before a second and a half");
    pass(&mut rt, 0.2);
    rt.key_up(option_return());
    settle(&mut rt, 2);
    let sent = sends(&rt);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].text, WORDS);
    assert!(!sent[0].steer, "the message waits to be the next turn");
    assert_eq!(draft(&rt, &agent), "", "the words left the box");
    assert!(
        rt.state.chat_stop_operations.is_empty(),
        "the stop went before Occipital took the message"
    );
    let id = sent[0].id.clone();
    rt.update(move |s, _| s.data.outbox.set_state(&id, SendState::Taken));
    settle(&mut rt, 3);
    assert_eq!(
        rt.state.chat_stop_operations,
        [stop::operation(&key.1, RUN)]
    );
    pass(&mut rt, 2.);
    assert_eq!(rt.state.chat_stop_operations.len(), 1, "stopped once");
    assert_eq!(sends(&rt).len(), 1, "sent once");
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn an_interrupt_whose_message_was_refused_or_lost_leaves_the_turn_running() {
    for state in [
        SendState::NotSent("the runner refused it".into()),
        SendState::Unknown("no answer came back".into()),
    ] {
        let (mut rt, _, _) = typed();
        hold_option_return(&mut rt, 1.7);
        let sent = sends(&rt);
        assert_eq!(sent.len(), 1, "{state:?}");
        let id = sent[0].id.clone();
        let answer = state.clone();
        rt.update(move |s, _| s.data.outbox.set_state(&id, answer));
        settle(&mut rt, 3);
        pass(&mut rt, 1.);
        assert!(
            rt.state.chat_stop_operations.is_empty(),
            "{state:?}: the turn was stopped"
        );
    }
}

/// A model that can't take a file has the message go out a second time, under
/// another id. It is the same message, and the turn stops once it is taken.
#[test]
fn an_interrupt_whose_message_went_out_a_second_time_stops_the_turn() {
    let (mut rt, _, key) = typed();
    hold_option_return(&mut rt, 1.7);
    let id = sends(&rt)[0].id.clone();
    rt.update(move |s, _| {
        let again = Delivery {
            state: SendState::Taken,
            refusal: None,
            uploads: Vec::new(),
            id: "went-again".into(),
            wait: None,
            renew: false,
            holder_changed: false,
            unreachable: false,
            for_now: None,
        };
        s.data.outbox.apply_delivery(&id, again);
    });
    settle(&mut rt, 3);
    assert_eq!(
        rt.state.chat_stop_operations,
        [stop::operation(&key.1, RUN)]
    );
}

/// Somebody who interrupts while they read an old message is at the chat's end
/// with their own. What lies between the two isn't read.
#[test]
fn an_interrupt_sent_beside_an_old_message_is_seen_at_the_end() {
    use crate::chat::going::{Request, Ring, Stand, Target, go};

    let (mut rt, agent, key) = typed();
    let mut page = crate::chat::scenes::running_page();
    let rows = page["messages"].as_array_mut().unwrap();
    for row in rows.iter_mut() {
        row["ordinal"] = (row["ordinal"].as_u64().unwrap() + 600).into();
    }
    let old = (1..=600).map(|at| {
        serde_json::json!({
            "messageId": format!("old{at}"), "ordinal": at, "role": "assistant",
            "createdAtMs": at, "replyMethod": "text",
            "parts": [{"type": "text", "text": format!("Old reply {at}"), "partIndex": 0}],
        })
    });
    rows.splice(0..0, old);
    let whole = alfonso_chat::list::sample::Sample::of_page(&page).opening();
    rt.update(|s, _| s.data.hold_chat_end(&key, &whole, 40));
    settle(&mut rt, 3);
    // What the pane reads by itself above the chat's end.
    let reads = |rt: &Runtime<App>| rt.state.data.chat_list_asks(&key).len();
    while reads(&rt) > 0 {
        rt.update(|s, _| assert!(s.data.serve_chat_list(&key, &whole)));
        settle(&mut rt, 3);
    }
    let request = Request {
        window: rt.state.windows.first_id(),
        pane: chat_pane(&rt),
        subject: crate::chat::subject::Subject::Alfonso(agent),
        target: Target::Message("old100".into()),
        stand: Stand::Top,
        ring: Ring::Stays,
    };
    rt.update(|s, tx| assert!(!go(s, request, tx)));
    settle(&mut rt, 1);
    assert_eq!(reads(&rt), 1);
    rt.update(|s, _| assert!(s.data.serve_chat_list(&key, &whole)));
    for _ in 0..30 {
        rt.frame(1. / 60.);
    }
    assert!(top_of(&rt, "Old reply 100").is_some(), "it isn't there");

    hold_option_return(&mut rt, 1.7);
    settle(&mut rt, 3);
    assert_eq!(sends(&rt).len(), 1);
    assert!(top_of(&rt, "Old reply 100").is_none());
    assert!(top_of(&rt, WORDS).is_some(), "the message isn't in sight");
}

#[test]
fn letting_go_of_the_interrupt_key_early_sends_nothing_and_says_how_it_is_used() {
    let (mut rt, agent, _) = typed();
    hold_option_return(&mut rt, 0.5);
    let words = SendKey::Option.interrupt_hint(cfg!(target_os = "macos"));
    assert_eq!(
        rt.state.stop_look(crate::state::FIRST, &agent).hint,
        Some(words)
    );
    assert!(top_of(&rt, words).is_some(), "the hint is drawn");
    assert!(rect_of(&rt, "send").is_some(), "Send is back");
    pass(&mut rt, 3.);
    assert!(sends(&rt).is_empty());
    assert!(rt.state.chat_stop_operations.is_empty());
    assert!(!rt.state.windows.first().holds.is_holding());
    assert_eq!(draft(&rt, &agent), WORDS, "the message stays in the box");
    assert_eq!(rt.state.stop_look(crate::state::FIRST, &agent).hint, None);
}

#[test]
fn changing_the_message_during_the_hold_ends_it_without_sending_or_stopping() {
    let (mut rt, agent, _) = typed();
    rt.key(option_return());
    rt.frame(0.);
    pass(&mut rt, 0.5);
    press_text(&mut rt, " too");
    pass(&mut rt, 2.);
    rt.key_up(option_return());
    rt.frame(0.);
    assert!(sends(&rt).is_empty(), "a message the press didn't see went");
    assert!(rt.state.chat_stop_operations.is_empty());
    assert!(!rt.state.windows.first().holds.is_holding());
    assert_eq!(draft(&rt, &agent), format!("{WORDS} too"));
}

#[test]
fn a_script_driven_window_cannot_interrupt_even_with_a_full_hold() {
    let (mut rt, agent, _) = typed();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    hold_option_return(&mut rt, 2.);
    pass(&mut rt, 1.);
    assert!(sends(&rt).is_empty());
    assert!(rt.state.chat_stop_operations.is_empty());
    assert_eq!(draft(&rt, &agent), WORDS);
}

#[test]
fn interrupt_queues_where_the_chat_can_t_be_interrupted_and_the_bar_says_so() {
    let (mut rt, agent, key) = typed();
    not_interruptible(&mut rt, &key);
    let hints = crate::chat::shortcuts::hints(
        &crate::state::InWindow::new(&rt.state, crate::state::FIRST),
        chat_pane(&rt),
        &agent,
    );
    let option = SendKey::Option.label(cfg!(target_os = "macos"));
    assert!(
        hints.contains(&(option, "Queues: this chat can\u{2019}t be interrupted")),
        "{hints:?}"
    );
    queue_physical_key(&mut rt, option_return(), true, false);
    rt.frame(0.);
    assert!(!rt.state.windows.first().holds.is_holding(), "no hold");
    let sent = sends(&rt);
    assert_eq!(sent.len(), 1, "queued at once");
    assert!(!sent[0].steer);
    assert_eq!(
        crate::gate::take_authorized(),
        [send_operation(&key.1, WORDS, &[])],
        "the press authorized the message alone"
    );
    pass(&mut rt, 2.);
    assert!(rt.state.chat_stop_operations.is_empty());
}

#[test]
fn each_key_sends_as_its_setting_says() {
    let (mut rt, agent, _) = typed();
    rt.update(|s, _| {
        s.pick_send_key(SendKey::Return, KeyChoice::Queue);
        s.pick_send_key(SendKey::Command, KeyChoice::Steer);
    });
    settle(&mut rt, 2);
    physical_return(&mut rt);
    press_text(&mut rt, "Then the docs");
    physical_return_with(&mut rt, command_return().mods);
    let sent = sends(&rt);
    assert_eq!(
        sent.iter()
            .map(|sent| (sent.text.as_str(), sent.steer))
            .collect::<Vec<_>>(),
        [(WORDS, false), ("Then the docs", true)]
    );
    assert_eq!(draft(&rt, &agent), "");
}

#[test]
fn return_set_to_new_line_breaks_the_line_and_shift_return_sends_and_steers() {
    let (mut rt, agent, _) = typed();
    rt.update(|s, _| s.pick_send_key(SendKey::Return, KeyChoice::NewLine));
    settle(&mut rt, 2);
    press_key(&mut rt, Key::Enter);
    press_text(&mut rt, "Second line");
    assert!(sends(&rt).is_empty(), "Return sent");
    assert_eq!(draft(&rt, &agent), format!("{WORDS}\nSecond line"));
    physical_return_with(&mut rt, shift_return().mods);
    let sent = sends(&rt);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].text, format!("{WORDS}\nSecond line"));
    assert!(sent[0].steer, "Shift+Return steers while a reply runs");
}

#[test]
fn the_bar_names_each_key_by_its_setting_while_a_reply_runs() {
    let (rt, agent, _) = typed();
    let mac = cfg!(target_os = "macos");
    let hints = crate::chat::shortcuts::hints(
        &crate::state::InWindow::new(&rt.state, crate::state::FIRST),
        chat_pane(&rt),
        &agent,
    );
    assert_eq!(
        hints[..3],
        [
            (SendKey::Return.label(mac), "Steer"),
            (SendKey::Command.label(mac), "Queue"),
            (SendKey::Option.label(mac), "Interrupt"),
        ]
    );
}
