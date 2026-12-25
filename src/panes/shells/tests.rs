//! Window tests of the Shells pane: its two tabs, the keyboard opening a
//! row's call, its empty look, and the lines it says in place of rows.

use alfonso_core::panes::shells::{CALL_GONE, ELSEWHERE, READING, Tab};
use alfonso_core::wire::shells::{self, WatchFrame};
use alfonso_core::wire::transcript::{Message, Readable, State as Reading, Transcript};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use crate::dialog::Dialog;
use crate::holder::pane_key;
use crate::screen_tests::{click, labelled, rect_of, settle, top_of, window_of};
use crate::shown::Shown;
use crate::state::App;
use crate::views::Component;

const WATCH: &str = include_str!("../../../fixtures/shells-v1-samples-3/watch.json");
/// The pane `show_pane_alone` gives the one pane it shows.
const PANE: u64 = 2;
/// The pinned samples' commands run in this session of the Alfonso's own.
const SESSION: &str = "session-alf";
const OWN_RUNNING: &str = "Run focused tests";
const OWN_QUEUED: &str = "Build the Linux release";
const WORKERS: &str = "Check the API package";

fn agent(rt: &Runtime<App>) -> String {
    crate::rail::order(&rt.state.model, None)[0].id.clone()
}

/// A window showing the first Alfonso's Shells pane alone, with the watch
/// its pane opens recorded rather than sent.
fn window() -> (Runtime<App>, String) {
    let mut rt = window_of((620., 640.));
    let agent = agent(&rt);
    let shown = agent.clone();
    rt.update(move |s, _| {
        Shown::quiet(&mut s.data.shells).recorded = Some(Vec::new());
        s.show_pane_alone(shown, Component::Shells);
    });
    settle(&mut rt, 3);
    (rt, agent)
}

fn watches(rt: &Runtime<App>) -> &[(String, UnboundedSender<WatchFrame>)] {
    Shown::peek(&rt.state.data.shells)
        .recorded
        .as_deref()
        .unwrap_or_default()
}

/// The watch the pane opened for `agent`.
fn watch(rt: &Runtime<App>, agent: &str) -> UnboundedSender<WatchFrame> {
    let watches = watches(rt);
    assert_eq!(watches.len(), 1, "one watch for the Fonso");
    assert_eq!(watches[0].0, agent);
    watches[0].1.clone()
}

/// The pinned watch's frame `at`.
fn frame(at: usize) -> WatchFrame {
    let sample: Value = serde_json::from_str(WATCH).unwrap();
    shells::watch_frame(&serde_json::to_vec(&sample["reply"][at]).unwrap()).unwrap()
}

/// Sends `frames` down the pane's watch, and waits until `drawn` is.
#[track_caller]
fn send(rt: &mut Runtime<App>, agent: &str, frames: Vec<WatchFrame>, drawn: &str) {
    let watch = watch(rt, agent);
    for frame in frames {
        watch.send(frame).unwrap();
    }
    reached(rt, |rt| top_of(rt, drawn).is_some(), drawn);
}

#[track_caller]
fn reached(rt: &mut Runtime<App>, expected: impl Fn(&Runtime<App>) -> bool, what: &str) {
    for _ in 0..60 {
        if expected(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    panic!("{what} never came");
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

fn tab(rt: &Runtime<App>) -> Tab {
    rt.state.windows.first().panes.shells.selection(PANE).tab
}

#[test]
fn the_pane_reads_until_its_watch_answers_in_full() {
    let (mut rt, agent) = window();
    assert!(top_of(&rt, READING).is_some());
    assert!(top_of(&rt, "No commands in the last hour").is_none());
    // Half a resync lists nothing yet.
    watch(&rt, &agent).send(frame(0)).unwrap();
    settle(&mut rt, 3);
    assert!(top_of(&rt, READING).is_some());
    assert!(top_of(&rt, OWN_RUNNING).is_none());
    send(&mut rt, &agent, vec![frame(1)], OWN_RUNNING);
    assert!(top_of(&rt, READING).is_none());
}

#[test]
fn shells_show_the_previous_list_before_the_returning_watch_answers() {
    let (mut rt, agent) = window();
    send(&mut rt, &agent, vec![frame(0), frame(1)], OWN_RUNNING);
    rt.update(|s, _| s.show_view_keyed("Flows"));
    reached(
        &mut rt,
        |rt| watches(rt)[0].1.is_closed(),
        "old watch to close",
    );
    rt.update(|s, _| s.show_pane_alone(agent.clone(), Component::Shells));
    reached(
        &mut rt,
        |rt| watches(rt).len() == 2,
        "returning watch to open",
    );
    assert!(
        top_of(&rt, OWN_RUNNING).is_some(),
        "Shells lost its list on return"
    );
    watches(&rt)[1]
        .1
        .send(WatchFrame::Resync {
            part: 0,
            final_part: true,
            rows: Vec::new(),
            cursor: None,
        })
        .unwrap();
    reached(
        &mut rt,
        |rt| top_of(rt, "No commands in the last hour").is_some(),
        "the fresh empty list",
    );
}

#[test]
fn each_tab_lists_its_own_commands_and_the_switch_keeps_its_pick() {
    let (mut rt, agent) = window();
    send(&mut rt, &agent, vec![frame(0), frame(1)], OWN_RUNNING);
    assert!(top_of(&rt, OWN_QUEUED).is_some());
    assert!(top_of(&rt, WORKERS).is_none());
    assert!(
        top_of(&rt, "2 running").is_some(),
        "the head counts the tab's"
    );

    // The switch's letter, with the pane holding the keyboard.
    rt.update(|_, tx| crate::ui::focus(tx, pane_key(PANE)));
    settle(&mut rt, 2);
    press(&mut rt, Key::Text("w".into()));
    assert_eq!(tab(&rt), Tab::Workers);
    assert!(top_of(&rt, WORKERS).is_some());
    assert!(top_of(&rt, "Inspect terminal progress").is_some());
    assert!(top_of(&rt, OWN_RUNNING).is_none());

    // A new worker command arrives while the tab shows: the pick stays.
    send(&mut rt, &agent, vec![frame(2)], "3 running");
    assert_eq!(tab(&rt), Tab::Workers);

    // And the pointer picks the other tab.
    let own = labelled(&rt, Tab::Own.words()).expect("the switch shows its own tab");
    click(&mut rt, own);
    settle(&mut rt, 2);
    assert_eq!(tab(&rt), Tab::Own);
    assert!(top_of(&rt, OWN_RUNNING).is_some());
    assert!(top_of(&rt, WORKERS).is_none());
}

#[test]
fn an_empty_tab_says_no_commands_in_the_last_hour() {
    let (mut rt, agent) = window();
    // The pinned watch's last resync lists only one command of the
    // Alfonso's own.
    send(
        &mut rt,
        &agent,
        vec![frame(0), frame(1), frame(7)],
        OWN_RUNNING,
    );
    rt.update(|s, _| s.windows.first_mut().panes.shells.show(PANE, Tab::Workers));
    reached(
        &mut rt,
        |rt| top_of(rt, "No commands in the last hour").is_some(),
        "the empty look",
    );
    assert!(top_of(&rt, Tab::Workers.empty().line.as_str()).is_some());
    assert!(top_of(&rt, READING).is_none());
}

#[test]
fn a_watch_that_cannot_reach_aft_says_so_in_place_of_its_rows() {
    let (mut rt, agent) = window();
    send(&mut rt, &agent, vec![frame(0), frame(1)], OWN_RUNNING);
    let reason = "Agent Foundational Toolkit can\u{2019}t be reached right now.";
    send(
        &mut rt,
        &agent,
        vec![WatchFrame::Unreachable {
            reason: reason.into(),
        }],
        reason,
    );
    assert!(
        top_of(&rt, OWN_RUNNING).is_none(),
        "no rows that may be stale"
    );
    // Reached again, the pane lists what the watch lists.
    send(&mut rt, &agent, vec![frame(7)], OWN_RUNNING);
    assert!(top_of(&rt, reason).is_none());
}

#[test]
fn an_alfonso_on_another_computer_gets_no_watch() {
    const WORKSHOP: &str = "workshop-fingerprint";
    const WORKSHOP_BOX: &str = "0123456789abcdef0123456789abcdef";
    let (mut rt, agent) = window();
    assert_eq!(watches(&rt).len(), 1);
    let away = agent.clone();
    rt.update(move |s, _| {
        s.data
            .links
            .stand_in(&[(WORKSHOP, WORKSHOP_BOX)], [(WORKSHOP.to_owned(), None)]);
        let place = crate::source::reach::tests::elsewhere(&away, WORKSHOP_BOX, "Workshop");
        s.data.places.by_agent.insert(away.clone(), place);
        s.data.decide_for_test(&away);
    });
    settle(&mut rt, 3);
    assert!(rt.state.data.elsewhere(&agent), "the Fonso moved");
    assert!(top_of(&rt, ELSEWHERE).is_some());
    assert!(
        watches(&rt).iter().all(|(_, send)| send.is_closed()),
        "AFT's shells are listed only on its own computer"
    );
}

/// The Alfonso's own chat, holding `messages`, with `state` and `older`.
fn chat(rt: &mut Runtime<App>, agent: &str, messages: Vec<Message>, state: Reading) {
    let agent = agent.to_owned();
    rt.update(move |s, _| {
        let home: alfonso_core::wire::residence::Residence = serde_json::from_value(json!({
            "agentId": agent, "activity": "idle", "pendingAskCount": 0,
            "residence": {"harness": "opencode2", "session": SESSION, "state": "active"}
        }))
        .unwrap();
        s.data.residences.rows.insert(agent.clone(), home);
        let mut transcript = Transcript::default();
        transcript.messages = messages;
        transcript.readable = Readable::Ready;
        transcript.state = state;
        let key = s.data.chat_of(&agent).unwrap();
        s.data.transcripts.hold_for_test(key, transcript);
    });
    settle(rt, 2);
}

/// The message that ran the pinned sample's first command.
fn ran() -> Message {
    serde_json::from_value(json!({"messageId": "msg-shell", "ordinal": 3, "role": "assistant", "parts": [
        {"type": "tool", "tool": "read", "status": "completed", "callId": "read-1", "arguments": {"path": "README.md"}},
        {"type": "tool", "tool": "mcp__aft__bash", "status": "running", "callId": "call-bash-0123456789abcdef",
         "arguments": {"command": "cargo test", "description": OWN_RUNNING}}
    ]}))
    .unwrap()
}

fn open_call(rt: &Runtime<App>) -> Option<&crate::dialog::call::Opened> {
    match Shown::peek(&rt.state.windows.first().dialog) {
        Some(Dialog::Call(opened)) => Some(opened),
        _ => None,
    }
}

#[test]
fn the_arrows_and_return_open_the_call_that_ran_a_command() {
    let (mut rt, agent) = window();
    chat(&mut rt, &agent, vec![ran()], Reading::Live);
    send(&mut rt, &agent, vec![frame(0), frame(1)], OWN_RUNNING);
    rt.update(|_, tx| crate::ui::focus(tx, pane_key(PANE)));
    settle(&mut rt, 2);
    press(&mut rt, Key::Down);
    assert_eq!(
        rt.state.windows.first().panes.shells.selection(PANE).cursor,
        Some(0)
    );
    press(&mut rt, Key::Enter);
    let opened = open_call(&rt).expect("Return opens the row's call");
    assert_eq!(opened.id.message, "msg-shell");
    assert_eq!(opened.id.part, 1);
    assert_eq!(opened.agent.as_deref(), Some(agent.as_str()));
}

#[test]
fn a_call_not_yet_read_opens_reading_its_chat_and_says_when_it_is_gone() {
    let (mut rt, agent) = window();
    // The chat is still being read.
    chat(&mut rt, &agent, Vec::new(), Reading::Loading);
    send(&mut rt, &agent, vec![frame(0), frame(1)], OWN_RUNNING);
    rt.update(|_, tx| crate::ui::focus(tx, pane_key(PANE)));
    settle(&mut rt, 2);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert!(open_call(&rt).is_some(), "the dialog opens at once");
    reached(
        &mut rt,
        |rt| top_of(rt, "Reading the chat\u{2026}").is_some(),
        "the reading line",
    );
    // The chat's newest page holds the call: it shows as any call.
    chat(&mut rt, &agent, vec![ran()], Reading::Live);
    reached(
        &mut rt,
        |rt| open_call(rt).is_some_and(|opened| opened.by_call_key.is_none()),
        "the call found",
    );
    assert_eq!(open_call(&rt).unwrap().id.message, "msg-shell");

    // Another command whose call the chat, with nothing older, doesn't hold.
    press(&mut rt, Key::Escape);
    rt.update(|_, tx| crate::ui::focus(tx, pane_key(PANE)));
    settle(&mut rt, 2);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    reached(
        &mut rt,
        |rt| top_of(rt, CALL_GONE).is_some(),
        "the gone line",
    );
}

#[test]
fn a_command_whose_chat_cannot_be_named_opens_nothing() {
    let (mut rt, agent) = window();
    // No chat of the Alfonso's own is known, so its commands' calls can't
    // be found.
    send(&mut rt, &agent, vec![frame(0), frame(1)], OWN_RUNNING);
    let row = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("shell-card-2-bash-0123456789abcdef"))
        .expect("the row is drawn");
    assert_eq!(row.role, "label");
    assert!(!row.focusable);
    rt.update(|_, tx| crate::ui::focus(tx, pane_key(PANE)));
    settle(&mut rt, 2);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert!(open_call(&rt).is_none());
    assert!(rect_of(&rt, "shell-2-bash-0123456789abcdef").is_some());
}

mod stop;
