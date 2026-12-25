//! Leaving a chat and coming back changes nothing in it. The chat is read
//! through a recorder standing in for the daemon on this computer, which
//! counts every page read and every watch the app asks for.

use alfonso_core::wire::transcript::Key as ChatKey;
use rune::Runtime;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use super::chat_steps::notice;
use super::paired_reads::{Paired, window_with_recorder};
use crate::chat::levels::Level;
use crate::state::App;
use crate::views::Component;

const PAGE: &str = "session.transcript_page";
const WATCH: &str = "session.transcript_watch";
const DISPLAY: &str = "session.display_watch";

const ASKED: &str = "Is the test machine ready?";
const FIRST: &str = "I will look at the machine first.";
const SECOND: &str = "It answers, so I read its log now.";
const MEANWHILE: &str = "The log ends with a clean start.";

/// One passage of a step, as its display stream sends it. A word shows once
/// something follows it, so a space does.
fn passage(message: &str, words: &str) -> [Value; 2] {
    [
        json!({"kind": "block", "messageID": message, "order": 0, "blockKind": "text",
            "sessionID": "sample"}),
        json!({"kind": "display", "messageID": message, "order": 0, "partType": "text",
            "sessionID": "sample", "chunk": format!("{words} ")}),
    ]
}

/// The design sample's focused Alfonso alone in a chat pane, read from the
/// recorder, with the sender of what its display stream says.
fn window() -> (Paired, ChatKey, UnboundedSender<Vec<u8>>) {
    let mut display = None;
    let mut w = window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), Component::Chat);
        s.chats.remove(agent);
        s.chat_pick(crate::state::FIRST, agent, Level::Everything);
        let page = json!({"result": {"version": "history:1", "activity": "busy", "messages": [
            {"messageId": "m1", "ordinal": 1, "role": "user",
                "parts": [{"type": "text", "text": ASKED}]},
        ]}});
        here.reply(PAGE, page.to_string())
            .events(WATCH, Vec::new())
            .events("session.notices_watch", Vec::new());
        display = Some(here.live_events(DISPLAY));
    });
    let key = w.rt.state.data.chat_of(&w.agent).unwrap();
    let display = display.unwrap();
    let here = w.here.clone();
    w.until("the chat's page and its display stream", |rt| {
        words(rt) == [ASKED] && here.watching_method(DISPLAY)
    });
    let open = json!({"seq": 1, "ring": "r", "mode": "ordered", "frame": {"kind": "display_gap"}});
    display.send(open.to_string().into_bytes()).unwrap();
    (w, key, display)
}

/// Which of the chat's passages are drawn, from the top down.
fn words(rt: &Runtime<App>) -> Vec<&'static str> {
    let mut seen: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|element| !element.exiting && element.path.contains("rows-2"))
        .filter_map(|element| {
            let text = element.text?;
            let which = [ASKED, FIRST, SECOND, MEANWHILE]
                .into_iter()
                .find(|which| text.trim_end() == *which)?;
            Some((element.rect[1], which))
        })
        .collect();
    seen.sort_by(|one, other| one.0.total_cmp(&other.0));
    seen.dedup();
    seen.into_iter().map(|(_, which)| which).collect()
}

/// How often the chat's page was read and its two watches opened.
fn reads(w: &Paired, key: &ChatKey) -> [usize; 3] {
    let asked = w.here.asked();
    [PAGE, WATCH, DISPLAY].map(|method| {
        asked
            .iter()
            .filter(|one| one.method == method && one.names(&key.1))
            .count()
    })
}

fn leave(w: &mut Paired) {
    let agent = w.agent.clone();
    w.rt.update(|s, _| s.show_pane_alone(agent, Component::Board));
    w.until("the chat out of sight", |rt| words(rt).is_empty());
    w.idle();
}

fn come_back(w: &mut Paired) {
    let agent = w.agent.clone();
    w.rt.update(|s, _| {
        s.show_pane_alone(agent.clone(), Component::Chat);
        // This makes a new pane, which would fold the unfinished steps away. A
        // page that the person comes back to still has its pane's level.
        s.chat_pick(crate::state::FIRST, &agent, Level::Everything);
    });
    // Two frames build the pane and place its rows. Nothing here waits for
    // an answer: what the chat held has to be there without one.
    w.rt.frame(0.);
    w.rt.frame(0.);
}

/// A step that has ended is stored a little later, and until then only this
/// window knows it: a display stream that opens names the running reply
/// alone. So a chat the person goes away from and comes back to has to go on
/// being followed, however often they do it.
#[test]
fn a_step_not_stored_yet_is_there_after_every_visit_elsewhere() {
    let (mut w, key, display) = window();
    let mut frames = passage("m2", FIRST).to_vec();
    frames.extend(passage("m3", SECOND));
    display.send(notice(2, &frames)).unwrap();
    let all = [ASKED, FIRST, SECOND];
    w.until("both steps", |rt| words(rt) == all);
    let before = reads(&w, &key);
    for visit in 1..=10 {
        leave(&mut w);
        come_back(&mut w);
        assert_eq!(words(&w.rt), all, "after visit {visit}");
    }
    w.idle();
    assert_eq!(reads(&w, &key), before, "the chat was read again");
}

/// What was said while nobody looked stands in the chat at once.
#[test]
fn what_came_while_the_person_was_away_is_there_at_once() {
    let (mut w, key, display) = window();
    display.send(notice(2, &passage("m2", FIRST))).unwrap();
    w.until("the first step", |rt| words(rt) == [ASKED, FIRST]);
    let before = reads(&w, &key);
    leave(&mut w);
    display.send(notice(4, &passage("m3", MEANWHILE))).unwrap();
    w.until("the words taken out of sight", |rt| {
        rt.state
            .data
            .transcripts
            .of(&key)
            .and_then(|chat| chat.live.as_ref())
            .is_some_and(|live| live.message_id == "m3")
    });
    come_back(&mut w);
    assert_eq!(words(&w.rt), [ASKED, FIRST, MEANWHILE]);
    assert_eq!(reads(&w, &key), before);
}
