//! An open call dialog reads the list of the chat its call is in, so calls the
//! Alfonso makes while it is open join the dialog's count and its steps,
//! whether or not a pane shows that chat. The chat is read through a
//! recorder standing in for the daemon on this computer, so a chat nothing
//! follows gets no new messages, as in the app.

use alfonso_chat::list::sample::Sample;
use alfonso_chat::list::shared::{Answer, View};
use alfonso_core::panes::call_dialog::{CallId, CallRef};
use alfonso_core::wire::transcript::Key as ChatKey;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::paired_reads::{Paired, drawn, window_with_recorder};
use super::{click, rect_of};
use crate::chat::{levels::Level, subject::Subject};
use crate::dialog::Dialog;
use crate::state::App;
use crate::views::Component;

const PAGE: &str = "session.transcript_page";
const READ: &str = "session.chat_read";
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

/// The design sample's focused Alfonso alone in a chat pane, its chat read
/// from the recorder, which has `page` of it.
fn window_on(page: &Value, words: &str) -> (Paired, ChatKey) {
    let mut w = window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), Component::Chat);
        s.chats.remove(agent);
        s.chat_pick(crate::state::FIRST, agent, Level::Everything);
        here.reply(PAGE, bytes(page));
    });
    let key = w.rt.state.data.chat_of(&w.agent).unwrap();
    w.until("the chat drawn", |rt| drawn(rt, words));
    (w, key)
}

fn window() -> (Paired, ChatKey) {
    window_on(&page(), ASKED)
}

/// The Alfonso makes a third call.
fn has_a_third_call(w: &Paired, key: &ChatKey) {
    let row = json!({"messageId": "m3", "ordinal": 3, "role": "assistant",
        "parts": [call("ck_east", "east.csv")]});
    w.here.chat_goes_on(&key.1, |chat| chat.stores(&[row]));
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
fn the_new_call_joins(w: &mut Paired, key: &ChatKey) {
    w.until("the dialog on the first of two calls", |rt| {
        drawn(rt, "1 of 2")
    });
    has_a_third_call(w, key);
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
    let (mut w, key) = window();
    w.until("the first call's row", |rt| {
        rect_of(rt, "row-m2#k0:call").is_some()
    });
    let row = rect_of(&w.rt, "row-m2#k0:call").unwrap();
    click(&mut w.rt, row);
    w.until("the call dialog", |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Call(_)))
    });
    assert_eq!(opened(&w.rt).chat.as_ref(), Some(&key));
    the_new_call_joins(&mut w, &key);
}

#[test]
fn calls_stored_while_a_call_from_a_chat_out_of_sight_is_open_join_its_steps() {
    let (mut w, key) = window();
    let agent = w.agent.clone();
    // The chat leaves sight, so it is let go and nothing reads it. A call in
    // it opened again from here, as Back or Forward opens one, is all that
    // shows it.
    w.rt.update(|s, _| s.show_pane_alone(agent.clone(), Component::Board));
    w.until("the chat let go", |rt| !shown_as_alfonsos(rt, &agent, &key));
    w.idle();
    let first = CallRef::Key {
        key: "ck_north".into(),
        message: Some("m2".into()),
    };
    w.rt.update(|s, tx| assert!(crate::dialog::call::reopen(s, &key, &first, tx)));
    w.until("the call dialog", |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Call(_)))
    });
    the_new_call_joins(&mut w, &key);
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

/// The beginning of the chat, right above what its newest page has.
fn older_page() -> Value {
    let mut call = call("run:7", "west.csv");
    call["callId"] = json!("bare");
    json!({"messages": [{"messageId": "m1", "ordinal": 1, "createdAtMs": 500, "role": "assistant",
        "parts": [call]}]})
}

/// The chat without its beginning, and long enough that nothing above is read
/// before somebody needs it.
fn newest_page() -> Value {
    let words = (2..150).map(|at| {
        json!({"messageId": format!("m{at}"), "ordinal": at, "createdAtMs": 9_000,
            "role": "assistant", "parts": [{"type": "text", "text": "Still reading."}]})
    });
    let mut messages: Vec<Value> = words.collect();
    messages.push(
        json!({"messageId": "m150", "ordinal": 150, "createdAtMs": 9_000,
        "role": "assistant", "parts": [call("ck_north", "north.csv")]}),
    );
    json!({"nextBeforeOrdinal": 2, "messages": messages})
}

/// The answer that `sample`'s chat never had what was asked for.
fn never_seen(sample: &Sample, name: &str) -> Vec<u8> {
    let Answer { log, as_of, .. } = sample.opening();
    let mut answer = Answer::told(&log, View::Full, as_of, as_of);
    answer.after = None;
    answer.never_seen = vec![name.into()];
    serde_json::to_vec(&answer).unwrap()
}

/// A call that stands further up than what is held opens at once, saying that
/// the chat is read. It shows as soon as that part of the chat has arrived. The
/// dialog finds it by its key. The key can also be the bare id of the call, which
/// the chat doesn't know as one: then by its message, or, where no message is
/// named, by reading on above.
#[test]
fn a_call_further_up_in_its_chat_is_read_for() {
    let ways = [
        ("run:7", None, "aroundCall"),
        ("bare", Some("m1"), "around"),
        ("bare", None, "before"),
    ];
    for (name, message, how) in ways {
        let (mut w, key) = window_on(&newest_page(), "Still reading.");
        let nowhere = never_seen(&w.here.chat_sample(&key.1), "bare");
        w.here
            .reply_when(READ, json!({"aroundCall": "bare"}), nowhere);
        w.here.chat_has_above(&key.1, &older_page());
        w.rt.update(|s, tx| {
            let call = CallRef::Key {
                key: name.into(),
                message: message.map(str::to_owned),
            };
            assert!(crate::dialog::call::reopen(s, &key, &call, tx));
        });
        w.rt.frame(0.);
        assert!(drawn(&w.rt, "Reading the chat\u{2026}"), "{how}");
        w.until("the call further up", |rt| opened(rt).entry().is_some());
        assert_eq!(opened(&w.rt).id.message, "m1", "{how}");
        let asked = w.here.asked();
        let ways: Vec<&str> = asked
            .iter()
            .filter(|asked| asked.method == READ)
            .flat_map(|asked| {
                let ways = ["aroundCall", "around", "before"].into_iter();
                ways.filter(|way| !asked.params[*way].is_null())
            })
            .collect();
        let first = ways.iter().position(|way| *way == how);
        let first = first.unwrap_or_else(|| panic!("{how}: {ways:?}"));
        assert!(!ways[..first].contains(&"before"), "{ways:?}");
    }
}

/// The whole chat is held and the call isn't in it.
#[test]
fn a_call_its_chat_doesnt_have_says_so() {
    let (mut w, key) = window();
    let sample = w.here.chat_sample(&key.1);
    w.here.reply(READ, never_seen(&sample, "gone"));
    w.rt.update(|s, tx| {
        let call = CallRef::Key {
            key: "gone".into(),
            message: None,
        };
        assert!(crate::dialog::call::reopen(s, &key, &call, tx));
    });
    w.until("the line that says it", |rt| {
        drawn(rt, "This call isn\u{2019}t in its chat any more.")
    });
}
