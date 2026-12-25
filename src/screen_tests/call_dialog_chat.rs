//! An open call dialog keeps reading the chat its call is in, so calls the
//! Alfonso makes while it is open join the dialog's count and its steps,
//! whether or not a pane shows that chat. The chat is read through a
//! recorder standing in for the daemon on this computer, so a chat nothing
//! follows gets no new messages, as in the app.

use alfonso_core::panes::call_dialog::CallId;
use alfonso_core::wire::transcript::Key as ChatKey;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use super::paired_reads::{Paired, drawn, window_with_recorder};
use super::{click, rect_of};
use crate::chat::{levels::Level, subject::Subject};
use crate::dialog::Dialog;
use crate::state::App;
use crate::views::Component;

const PAGE: &str = "session.transcript_page";
const WATCH: &str = "session.transcript_watch";
const ASKED: &str = "Read the station files.";

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn call(key: &str, path: &str) -> Value {
    json!({
        "type": "tool", "tool": "read", "status": "completed", "callKey": key,
        "input": {"path": path}, "startedAtMs": 1_000, "finishedAtMs": 1_026,
    })
}

/// The chat's newest page: the person's message and a reply with two calls.
fn page() -> Value {
    json!({"result": {"version": "history:1", "messages": [
        {"messageId": "m1", "ordinal": 1, "role": "user",
            "parts": [{"type": "text", "text": ASKED}]},
        {"messageId": "m2", "ordinal": 2, "role": "assistant",
            "parts": [call("ck_north", "north.csv"), call("ck_south", "south.csv")]},
    ]}})
}

/// The answer to a read that claims the page above: nothing is newer.
fn nothing_newer() -> Value {
    json!({"result": {"claim": "matched", "vouchedFromMessageId": "m1", "newTurns": [],
        "version": "history:1"}})
}

/// What the transcript's watch sends when the Alfonso stores a third call.
fn third_call() -> Vec<u8> {
    bytes(
        &json!({"claim": "matched", "vouchedFromMessageId": "m1", "newTurns": [
        {"messageId": "m3", "ordinal": 3, "role": "assistant",
            "parts": [call("ck_east", "east.csv")]},
    ], "version": "history:2"}),
    )
}

/// The design sample's focused Alfonso alone in a chat pane, its chat read
/// from the recorder, and the sender of what the chat's first watch is
/// sent next.
fn window() -> (Paired, ChatKey, UnboundedSender<Vec<u8>>) {
    let mut watch = None;
    let mut w = window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), Component::Chat);
        s.chats.remove(agent);
        s.chat_pick(crate::state::FIRST, agent, Level::Everything);
        here.reply_when(
            PAGE,
            json!({"claim": {"sinceMessageId": "m2"}}),
            bytes(&nothing_newer()),
        )
        .reply(PAGE, bytes(&page()))
        .events("session.display_watch", Vec::new())
        .events("session.notices_watch", Vec::new());
        watch = Some(here.live_events(WATCH));
    });
    let key = w.rt.state.data.chat_of(&w.agent).unwrap();
    let here = w.here.clone();
    w.until("the chat's page drawn and its watch open", |rt| {
        drawn(rt, ASKED) && here.watching_method(WATCH)
    });
    (w, key, watch.unwrap())
}

fn opened(rt: &Runtime<App>) -> &crate::dialog::call::Opened {
    let Some(Dialog::Call(opened)) = &*rt.state.windows.first().dialog else {
        panic!("a call dialog is open")
    };
    opened
}

fn press(w: &mut Paired, key: Key) {
    w.rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    w.rt.frame(0.);
}

/// Whether the window counts the chat `key` as shown, under the Alfonso's
/// own chat.
fn shown_as_alfonsos(rt: &Runtime<App>, agent: &str, key: &ChatKey) -> bool {
    rt.state
        .shown_chats(crate::state::FIRST)
        .iter()
        .any(|(subject, shown)| {
            shown == key && matches!(subject, Subject::Alfonso(id) if id == agent)
        })
}

/// A third call arrives in the open dialog's chat: the count grows, and the
/// call after the second is the new one.
fn the_new_call_joins(w: &mut Paired, watch: &UnboundedSender<Vec<u8>>) {
    assert!(
        drawn(&w.rt, "1 of 2"),
        "the dialog opened on the first of two calls"
    );
    watch.send(third_call()).unwrap();
    w.until(
        "the call stored while the dialog is open in its count",
        |rt| drawn(rt, "1 of 3"),
    );
    press(w, Key::Right);
    press(w, Key::Right);
    let third = CallId {
        message: "m3".into(),
        part: 0,
    };
    w.until("the new call reached by stepping", |rt| {
        opened(rt).id == third && drawn(rt, "3 of 3")
    });
}

#[test]
fn calls_stored_while_a_call_from_a_chat_pane_is_open_join_its_steps() {
    let (mut w, key, watch) = window();
    w.until("the first call's row", |rt| {
        rect_of(rt, "row-m2:0").is_some()
    });
    let row = rect_of(&w.rt, "row-m2:0").unwrap();
    click(&mut w.rt, row);
    w.until("the call dialog", |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Call(_)))
    });
    assert_eq!(opened(&w.rt).chat.as_ref(), Some(&key));
    the_new_call_joins(&mut w, &watch);
}

#[test]
fn calls_stored_while_a_call_from_a_chat_out_of_sight_is_open_join_its_steps() {
    let (mut w, key, _) = window();
    let agent = w.agent.clone();
    // The chat leaves sight, so it is let go and nothing reads it. A call in
    // it opened again from here, as Back or Forward opens one, is all that
    // shows it.
    w.rt.update(|s, _| s.show_pane_alone(agent.clone(), Component::Board));
    w.until("the chat let go", |rt| !shown_as_alfonsos(rt, &agent, &key));
    w.idle();
    let watch = w.here.live_events(WATCH);
    let first = CallId {
        message: "m2".into(),
        part: 0,
    };
    w.rt.update(|s, tx| assert!(crate::dialog::call::reopen(s, &key, &first, tx)));
    w.until("the call dialog", |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Call(_)))
    });
    the_new_call_joins(&mut w, &watch);
    assert!(
        shown_as_alfonsos(&w.rt, &agent, &key),
        "the open call's chat is not shown as its Fonso's chat"
    );
    press(&mut w, Key::Escape);
    w.until("the call dialog closed", |rt| {
        rt.state.windows.first().dialog.is_none()
    });
    assert!(
        !shown_as_alfonsos(&w.rt, &agent, &key),
        "the closed call's chat still counts as shown"
    );
}
