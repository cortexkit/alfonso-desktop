//! Everything that can be pressed in a quick session's Chat opens what it
//! opens in a Fonso's: one made-up chat, with a row of every kind, is shown
//! first as the session's and then as the page's Fonso's, at each level of
//! detail, and everything drawn as a control is pressed in both.
//!
//! What can't work in a session, which has no Fonso, is named in
//! [`ONLY_A_FONSOS`] and nowhere else. It must not be a control in the
//! session's chat, or must open what is said there.

use alfonso_chat::list::sample::Sample;
use alfonso_core::chat_levels::{Level, Width};
use alfonso_core::history::{Document, Shown as Reading};
use alfonso_core::model::{Closing, Work};
use alfonso_core::wire::quick_chat::listed_session;
use rune::ElementInfo;

use super::parity::{CHAT, Show, both};
use super::*;
use crate::chat::scenes::cards::{self, Card};
use crate::dialog::Dialog;
use crate::screen_tests::menus;
use crate::source::quick_sessions::area;
use crate::state::FIRST;
use crate::views::NodeView as _;

/// What a session's chat can't open, and why: by its spoken label, or by what
/// that begins with before the words it is about. Each is a control in the
/// Fonso's chat, or this list is out of date.
const ONLY_A_FONSOS: [(&str, &str); 2] = [
    (
        "Which shelf comes first?",
        "an ask is one of a Fonso's asks, which are listed and answered by the Fonso it is of",
    ),
    (
        "Open the ask",
        "so is the answer to one: the session's chat opens the words that came",
    ),
];

/// Deliveries of every kind that opens a page of its own or the words that
/// came.
const CARDS: [Card; 11] = [
    Card::Peer,
    Card::Room,
    Card::Work,
    Card::Question,
    Card::Ask,
    Card::Flow,
    Card::Module,
    Card::Command,
    Card::Watch,
    Card::ClosedApproval,
    Card::Unknown,
];

/// The digest that names a file's bytes, of a file made up for these tests.
fn digest(of: char) -> String {
    of.to_string().repeat(64)
}

/// The messages of the chat before its deliveries, as a page serves them.
fn sample(now: i64) -> Value {
    let at = now - 10 * 60_000;
    let tool = |at: usize, tool: &str, arguments: Value| {
        json!({"type": "tool", "tool": tool, "partIndex": at, "partKey": at.to_string(),
            "order": at, "callId": format!("call-{at}"), "callKey": format!("key-{at}"),
            "status": "completed", "arguments": arguments.to_string(), "input": arguments,
            "argumentsTruncated": false, "outputBytes": 100})
    };
    let file = |at: usize, name: &str, mime: &str, sha: String| {
        json!({"type": "file", "partIndex": at, "partKey": at.to_string(), "filename": name,
            "mime": mime, "byteCount": 64, "sha256": sha, "width": 640, "height": 480})
    };
    let with_record = |mut call: Value, record: Value| {
        call["record"] = record;
        call
    };
    let commit = "b".repeat(40);
    json!({"result": {
    "historyVersion": 1, "activityToken": "1", "reachedStart": true, "version": "1",
    "diagnostics": {}, "activity": "idle",
    "messages": [
        {"messageId": "asked", "ordinal": 1, "role": "user", "createdAtMs": at,
            "parts": [
                {"type": "text", "partIndex": 0, "partKey": "0",
                    "text": "Compare the shelf plan with the photo."},
                file(1, "shelf.png", "image/png", digest('1')),
                file(2, "plan.md", "text/markdown", digest('2'))]},
        {"messageId": "worked", "ordinal": 2, "role": "assistant",
            "createdAtMs": at + 1000, "replyMethod": "text",
            "parts": [
                {"type": "reasoning", "partIndex": 0, "partKey": "0", "order": 0,
                    "text": "First the plan.\n\nThen the photo.\n\nThen the two.\n\nLast."},
                tool(1, "read", json!({"filePath": "notes/plan.md"})),
                tool(2, "bash", json!({"command": "ls shelves",
                    "description": "List the shelves"})),
                with_record(tool(3, "ask", json!({"question": "Which shelf comes first?",
                    "options": ["The left one", "The right one"]})),
                    json!({"action": "create", "askId": "ask_shelf"})),
                {"type": "text", "partIndex": 4, "partKey": "4", "order": 4,
                    "text": "The photo matches. See [the plan](/work/notes/plan.md:3) \
                        and [the site](https://example.com/shelves)."}]},
        {"messageId": "sent", "ordinal": 3, "role": "assistant",
            "createdAtMs": at + 2000, "replyMethod": "say",
            "parts": [{"type": "message", "partIndex": 0, "partKey": "0",
                "callId": "call-say", "callKey": "key-say", "level": "chat",
                "text": "Here is all of it.",
                "media": [
                    {"kind": "image", "artifact": "art_shelf", "mime": "image/png",
                        "width": 640, "height": 480, "byteCount": 64},
                    {"kind": "file", "artifact": "art_plan", "name": "plan.md",
                        "mime": "text/markdown", "byteCount": 64},
                    {"kind": "link", "title": "Shelf notes",
                        "url": "https://example.com/notes"},
                    {"kind": "diff", "artifact": "art_diff", "commit": commit,
                        "added": 2, "removed": 1,
                        "files": [{"path": "plan.md", "added": 2, "removed": 1}],
                        "repo": {"host": "github.com", "owner": "example",
                            "name": "shelves"}}]}]},
    ]}})
}

/// The whole chat as its page, with what is recorded beside the page.
fn page_of(now: i64) -> Value {
    let mut page = sample(now);
    let messages = page["result"]["messages"].as_array_mut().unwrap();
    let first = messages.len() + 1;
    let mut delivered = cards::deliveries(&CARDS, now - 5 * 60_000, first);
    for message in &mut delivered {
        // A module's record counts only on a message of that module's.
        let sender = message["noticeRecord"]["sender"].clone();
        if !sender.is_null() {
            message["notice"]["sender"] = sender;
        }
        // The two kinds of rows put the parts of one message together with a
        // different number of empty lines, which isn't compared here.
        let parts = message["parts"].as_array_mut().unwrap();
        parts.truncate(1);
    }
    messages.extend(delivered);
    page
}

/// Puts the chat where the pane that shows it reads it from.
fn hold(rig: &mut Rig) {
    rig.rt.update(|s, _| {
        // The recorded watch sends no further notices during the comparison.
        // Keep its warning from appearing between pointer-down and pointer-up
        // and moving the rows while the test tries to press them.
        s.data.pause_chat_list_clock();
        let page = page_of(s.model.now);
        let list = Sample::of_page(&page);
        let agent = s.view_of(FIRST).root.pane_subject(CHAT).unwrap().1;
        let agent = agent.to_owned();
        let key = if let Some(chat) = area::visit(s, FIRST).map(|visit| visit.shown.chat.clone()) {
            chat.listed()
        } else {
            s.data.chat_of(&agent).expect("its chat")
        };
        s.data.hold_chat_list(&key, &list);
        end_the_ask(s, &agent);
        s.work_row_reads = Some(Default::default());
        s.documents.outside = Some(Vec::new());
    });
}

/// Has the ask that the chat's `ask` call filed be one of `agent`'s, which the
/// person dismissed.
fn end_the_ask(s: &mut App, agent: &str) {
    // The window is connected and holds none of the sample's asks.
    let sample = crate::screen_tests::window_of((400., 400.));
    let mut ask = sample.state.model.asks.first().expect("one").clone();
    ask.id = "ask_shelf".into();
    ask.agent = agent.to_owned();
    let closing = Closing::Dismissed {
        at: s.model.now,
        note: None,
    };
    let now = std::time::Instant::now();
    let asks = &mut s.data.ask_calls;
    asks.apply_ending("ask_shelf", Ok(Some((ask, closing))), now);
    *s.data.asks_read += 1;
}

/// What the rows of the chat in pane `pane` draw.
fn in_rows(rig: &Rig, pane: u64) -> Vec<ElementInfo> {
    let all = rig.rt.elements();
    let list = format!("rows-{pane}");
    let path = all
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(&list))
        .expect("the chat's rows")
        .path
        .clone();
    all.into_iter()
        .filter(|e| !e.exiting && !e.virtual_extent && e.path.starts_with(&path))
        .collect()
}

/// The controls among the chat's rows, each once, in the order drawn.
fn controls(rig: &Rig, pane: u64) -> Vec<ElementInfo> {
    in_rows(rig, pane)
        .into_iter()
        .filter(|e| ["button", "link"].contains(&e.role) && !e.disabled && !e.inert)
        .collect()
}

fn named(e: &ElementInfo) -> (String, String) {
    let key = e.key.clone().unwrap_or_default();
    (key, e.label.clone().unwrap_or_default())
}

fn words(rig: &Rig, pane: u64) -> Vec<String> {
    in_rows(rig, pane)
        .into_iter()
        .filter_map(|e| e.text)
        .collect()
}

/// What stands open over the chat, or was handed to another app.
fn opened(rig: &mut Rig) -> Option<String> {
    let mut outside = Vec::new();
    rig.rt.update(|s, _| {
        outside = s.documents.outside.replace(Vec::new()).unwrap_or_default();
    });
    if !outside.is_empty() {
        return Some(format!("outside {outside:?}"));
    }
    let window = rig.rt.state.windows.first();
    let dialog = window.dialog.as_ref()?;
    Some(match dialog {
        // A session's call is in no page's history, so it says itself what
        // it is.
        Dialog::Call(call) => format!("call {:?}", call.id),
        Dialog::Ask(ask) => format!("ask {}", ask.id),
        _ => match dialog.reading() {
            // The key of the card it goes back to names the pane.
            // Whose words they are is another's in the two, too.
            Some(Reading::Words { page, .. }) => {
                let mut page = (*page).clone();
                let quick = area::visit(&rig.rt.state, FIRST).is_some();
                let chat = page.origin.chat.take().expect("the words' chat");
                assert_eq!(quick, listed_session(&chat) != chat.1, "words of whose");
                page.origin = Default::default();
                format!("words {page:?}")
            }
            Some(Reading::Document(Document::ChatFile { chat, sha256, .. })) => {
                let quick = area::visit(&rig.rt.state, FIRST).is_some();
                assert_eq!(quick, listed_session(&chat) != chat.1, "read as whose");
                format!("the chat's file {sha256}")
            }
            // The session is on another computer, whose files the app can't
            // open, and the Fonso is on this one.
            Some(Reading::Document(Document::File { path, .. })) => {
                assert!(area::visit(&rig.rt.state, FIRST).is_none(), "read here");
                format!("file {path}")
            }
            Some(Reading::Document(Document::Elsewhere { path, .. })) => {
                assert!(area::visit(&rig.rt.state, FIRST).is_some(), "not read");
                format!("file {path}")
            }
            Some(reading) => format!("{reading:?}"),
            None => panic!("a dialog that says nothing of itself"),
        },
    })
}

fn close(rig: &mut Rig) {
    while rig.rt.state.windows.first().dialog.is_some() {
        rig.rt.update(crate::dialog::close);
        rig.frames(2);
    }
}

/// One control, at a level of detail, with what pressing it did.
#[derive(Clone, Debug, PartialEq)]
struct Press {
    level: Level,
    label: String,
    did: String,
}

/// Lists the work that the deliveries name. The connected window's own list of
/// Fonsos, which has none, can come at any moment and take it away again.
fn list_the_work(rig: &mut Rig) {
    rig.rt.update(|s, _| {
        let agent = s.view_of(FIRST).root.pane_subject(CHAT).unwrap().1;
        let agent = agent.to_owned();
        let work: Work = serde_json::from_value(json!({
            "id": "wi_field_notes", "type": "Mason", "title": "Field notes",
            "state": "finished", "run": null,
            "session": {"runner": "broca", "harness": "broca", "session": "session-notes"},
            "executions": [{"session": "session-notes", "raw_session": "session-notes",
                "runner": "broca", "harness": "broca", "run_ids": []}],
        }))
        .unwrap();
        s.model.work.insert(agent, vec![work]);
    });
}

/// Presses the control called `name`, says what that did, and puts the chat
/// back as it was.
fn press(rig: &mut Rig, pane: u64, name: &(String, String)) -> String {
    let find = |rig: &Rig| controls(rig, pane).into_iter().find(|e| named(e) == *name);
    list_the_work(rig);
    let before = words(rig, pane);
    let one = find(rig).unwrap_or_else(|| panic!("{name:?} went"));
    crate::screen_tests::click(&mut rig.rt, one.rect);
    if let Some(now) = opened(rig) {
        close(rig);
        return now;
    }
    rig.frames(3);
    let after = words(rig, pane);
    // A control that shows more in the chat hides it again.
    let now = controls(rig, pane)
        .into_iter()
        .find(|e| e.key.as_deref() == Some(&name.0));
    if after != before
        && let Some(now) = now
    {
        crate::screen_tests::click(&mut rig.rt, now.rect);
        rig.frames(3);
        assert_eq!(words(rig, pane), before, "{name:?} doesn't undo itself");
    }
    let shown: Vec<_> = after.iter().filter(|now| !before.contains(now)).collect();
    format!("in the chat: {shown:?}")
}

/// Opens the stretches of rows that stand folded in the chat, so that their
/// rows are pressed too. Which stretches are open after the level of detail
/// changed can differ between the two chats, and isn't compared here.
fn unfold(rig: &mut Rig, pane: u64) {
    let folded = |rig: &Rig| -> Vec<_> {
        let all = controls(rig, pane).into_iter().map(|e| named(&e));
        all.filter(|(key, _)| key.starts_with("run:")).collect()
    };
    for (key, _) in folded(rig) {
        for _ in 0..2 {
            let before = words(rig, pane).len();
            crate::screen_tests::sessions_rail::click_key(&mut rig.rt, &key);
            rig.frames(3);
            if words(rig, pane).len() > before {
                break;
            }
        }
    }
}

/// What a right click on a message offers.
fn menu(rig: &mut Rig, one: &ElementInfo) -> String {
    menus::secondary(&mut rig.rt, one.rect);
    let offered = menus::labels(&rig.rt);
    if !offered.is_empty() {
        menus::dismiss(&mut rig.rt, true);
    }
    format!("menu {offered:?}")
}

/// Everything pressed in the chat in pane `pane`, at each level.
fn pressed(rig: &mut Rig, pane: u64, _: String, show: Show) -> Vec<Press> {
    hold(rig);
    let mut presses = Vec::new();
    for level in [
        Level::Conversation,
        Level::Activity,
        Level::Work,
        Level::Everything,
    ] {
        show(rig, level, Width::Comfortable);
        rig.frames(3);
        unfold(rig, pane);
        let bottom = rig.rt.state.windows.first().layout.room[1];
        let all = controls(rig, pane);
        for one in &all {
            let [_, y, _, h] = one.rect;
            assert!(y >= 0. && y + h <= bottom + 40., "out of sight: {one:?}");
        }
        for name in all.iter().map(named) {
            let did = press(rig, pane, &name);
            presses.push(Press {
                level,
                label: name.1,
                did,
            });
        }
        let messages: Vec<_> = in_rows(rig, pane)
            .into_iter()
            .filter(|e| {
                let key = e.key.as_deref().unwrap_or_default();
                let delivery = key.starts_with("message-") && e.role == "button";
                delivery || key.starts_with("user-") || key.starts_with("said-")
            })
            .collect();
        for one in messages {
            presses.push(Press {
                level,
                label: "a right click on a message".into(),
                did: menu(rig, &one),
            });
        }
    }
    presses
}

/// The one list of what is pressed in the two, at every level, but for what
/// is named in [`ONLY_A_FONSOS`]: the same controls in the same order, and
/// each opens the same.
#[test]
fn every_press_in_a_sessions_chat_opens_what_it_opens_in_a_fonsos() {
    // High enough that every row is drawn and in sight at once.
    both(
        (1300, 5200),
        false,
        &["idle_start"],
        pressed,
        |rig, agent, session, fonso| {
            let name = &rig.rt.state.model.agent(agent).unwrap().name;
            let excepted = |press: &Press| {
                ONLY_A_FONSOS.iter().position(|(label, _)| {
                    let after = press.label.strip_prefix(label);
                    after.is_some_and(|after| after.is_empty() || after.starts_with(": "))
                })
            };
            let mut wrong = Vec::new();
            for (at, (label, why)) in ONLY_A_FONSOS.iter().enumerate() {
                if !fonso.iter().any(|press| excepted(press) == Some(at)) {
                    wrong.push(format!("nothing is called {label}, though {why}"));
                }
            }
            for press in session.iter().filter(|press| excepted(press).is_some()) {
                if !press.did.starts_with("words ") {
                    wrong.push(format!("looks as though it worked: {press:?}"));
                }
            }
            // Each kind of thing the chat has was pressed.
            for opens in [
                "call ",
                "the chat's file 1",
                "the chat's file 2",
                "art_shelf",
                "art_plan",
                "art_diff",
                "https://example.com/notes",
                "file /work/notes/plan.md",
                "in the chat: ",
                "Conversation(",
                "Room(",
                "Work(",
                "words ",
            ] {
                if !session.iter().any(|press| press.did.contains(opens)) {
                    wrong.push(format!("nothing opened {opens:?}"));
                }
            }
            let rest = |all: Vec<Press>| -> Vec<String> {
                all.into_iter()
                    .filter(|press| excepted(press).is_none())
                    .map(|press| format!("{press:?}").replace(name.as_str(), "NAME"))
                    .map(|press| press.replace(crate::chat::subject::QUICK_SPEAKER, "NAME"))
                    .collect()
            };
            let (session, fonso) = (rest(session), rest(fonso));
            for (whose, these, others) in [
                ("a Fonso's", &fonso, &session),
                ("a session's", &session, &fonso),
            ] {
                let only = these.iter().filter(|press| !others.contains(press));
                wrong.extend(only.map(|press| format!("only in {whose}: {press}")));
            }
            assert!(wrong.is_empty(), "{}", wrong.join("\n"));
            assert_eq!(session, fonso, "in another order");
        },
    );
}
