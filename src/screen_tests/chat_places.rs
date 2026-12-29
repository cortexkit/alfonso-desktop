//! Whoever leaves a chat while they read further back finds it there again, and
//! whoever leaves it at its end finds its end, whatever stood in front of it
//! meanwhile: each chat has a place of its own. Everything here is pressed as a
//! person presses it, for chats that are read from a computer and for those of the
//! design's sample.
//!
//! A quick session over the page is tested in `sessions_rail/isolation/retention.rs`,
//! and what isn't held any more in `chat_left.rs`.

use alfonso_core::gate::Gate;
use rune::{Key, Runtime};
use serde_json::{Value, json};

use super::{chat_area, click, physical_return, press_key, press_text, rect_of, settle, window_of};
use crate::chat::served::{Served, page};
use crate::state::{App, FIRST};
use crate::views::{Component, NodeView as _};

const MESSAGES: usize = 160;

fn messages(numbers: std::ops::RangeInclusive<usize>) -> Vec<Value> {
    let message = |at: usize| {
        let role = if at % 2 == 1 { "user" } else { "assistant" };
        let text = format!("Message {at}, which says a little about the day.");
        json!({"messageId": format!("m{at}"), "ordinal": at, "role": role,
            "replyMethod": "text", "parts": [{"type": "text", "text": text}]})
    };
    numbers.map(message).collect()
}

/// The page Focus, with the chats of two Fonsos.
struct Desk {
    rt: Runtime<App>,
    pane: u64,
    one: String,
    other: String,
    /// What the chats are read from. The sample's own have nothing of the kind.
    served: Vec<Served>,
}

impl Desk {
    fn new(served: bool) -> Self {
        let mut rt = window_of((1280., 820.));
        let one = rt.state.windows.first().focus.clone();
        let order = crate::rail::order(&rt.state.model, None);
        let other = order.iter().find(|agent| agent.id != one).unwrap();
        let other = other.id.clone();
        let shown = rt.state.shown_panes(FIRST);
        let pane = shown.iter().find(|(_, shows)| *shows == Component::Chat);
        let pane = pane.expect("Focus shows a chat").0;
        let mut chats = Vec::new();
        if served {
            rt.update(|s, _| {
                for agent in [&one, &other] {
                    let chat = ("broca".to_owned(), format!("chat-of-{agent}"));
                    s.chats.remove(agent);
                    let page = page(&messages(1..=MESSAGES));
                    chats.push(Served::new(s, agent, &chat, &page));
                }
            });
        }
        settle(&mut rt, 8);
        let mut desk = Self {
            rt,
            pane,
            one,
            other,
            served: chats,
        };
        desk.presses_fonso(false);
        assert_eq!(desk.is_at_end(), Some(true), "a chat opens at its end");
        desk
    }

    fn presses(&mut self, key: &str) {
        let at = rect_of(&self.rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
        click(&mut self.rt, at);
        settle(&mut self.rt, 8);
    }

    fn presses_fonso(&mut self, other: bool) {
        let agent = if other { &self.other } else { &self.one };
        let row = format!("rail-{agent}");
        self.presses(&row);
        let shown = self.rt.state.view_of(FIRST).root.pane_subject(self.pane);
        let shown = shown.map(|(_, agent)| agent.to_owned());
        let agent = if other { &self.other } else { &self.one };
        assert_eq!(shown.as_ref(), Some(agent));
    }

    fn area(&self) -> String {
        chat_area(&self.rt.state, self.pane)
    }

    fn is_at_end(&self) -> Option<bool> {
        self.rt.scroll_at_bottom(&self.area())
    }

    /// Turns the wheel over the chat until something else is at its top.
    fn reads_back(&mut self) -> Vec<(String, [i32; 4])> {
        let [x, y, w, h] = rect_of(&self.rt, &self.area()).unwrap();
        for _ in 0..3 {
            self.rt.wheel(x + w / 2., y + h / 2., 137.);
            settle(&mut self.rt, 4);
        }
        assert_eq!(self.is_at_end(), Some(false), "it was read back");
        self.in_sight()
    }

    /// The rows in sight, with where they stand.
    fn in_sight(&self) -> Vec<(String, [i32; 4])> {
        let [_, top, _, height] = rect_of(&self.rt, &self.area()).expect("the chat is drawn");
        let list = format!("/rows-{}/", self.pane);
        let rows = self.rt.elements().into_iter().filter(|element| {
            let row = element.path.split_once(&list);
            let is_row = row.is_some_and(|(_, row)| !row.contains('/'));
            let [_, y, _, h] = element.rect;
            is_row && !element.exiting && y + h > top && y < top + height
        });
        let place = |at: [f32; 4]| at.map(|at| at.round() as i32);
        rows.map(|row| (row.key.unwrap_or_default(), place(row.rect)))
            .collect()
    }

    fn says(&self, words: &str) -> bool {
        let mut elements = self.rt.elements().into_iter();
        elements.any(|one| !one.exiting && one.text.is_some_and(|text| text.contains(words)))
    }
}

/// How somebody goes away from the chat, and comes back.
type Way = (&'static str, fn(&mut Desk), fn(&mut Desk));

const WAYS: [Way; 4] = [
    (
        "another page",
        |desk| desk.presses("place-Rooms"),
        |desk| {
            let focus = desk.rt.state.pages.views();
            let focus = focus.iter().find(|page| page.title() == "Focus");
            let tab = format!("view-{}", focus.expect("the page Focus").id);
            desk.presses(&tab);
        },
    ),
    (
        "another tab",
        |desk| {
            let tab = format!("tab-{}-artifacts", desk.pane);
            desk.presses(&tab);
        },
        |desk| {
            let tab = format!("tab-{}-chat", desk.pane);
            desk.presses(&tab);
        },
    ),
    (
        "another Fonso",
        |desk| desk.presses_fonso(true),
        |desk| desk.presses_fonso(false),
    ),
    (
        "another Fonso, read back in as well",
        |desk| {
            desk.presses_fonso(true);
            desk.reads_back();
        },
        |desk| desk.presses_fonso(false),
    ),
];

#[test]
fn a_chat_read_further_back_stands_there_again() {
    for served in [true, false] {
        for (what, leave, come_back) in WAYS {
            let mut desk = Desk::new(served);
            let stood = desk.reads_back();
            assert!(stood.len() > 1, "{stood:?}");
            for visit in 1..=2 {
                leave(&mut desk);
                come_back(&mut desk);
                let now = desk.in_sight();
                assert_eq!(now, stood, "{what}, visit {visit}, read: {served}");
                assert_eq!(desk.is_at_end(), Some(false));
            }
        }
    }
}

/// Two chats in one pane never share a place.
#[test]
fn a_chat_left_at_its_end_stands_there_after_another_was_read_from_its_start() {
    for served in [true, false] {
        let mut desk = Desk::new(served);
        desk.presses_fonso(true);
        super::focus_message_box(&mut desk.rt);
        press_key(&mut desk.rt, Key::Escape);
        press_key(&mut desk.rt, Key::Home);
        settle(&mut desk.rt, 8);
        let start = desk.in_sight();
        assert_eq!(desk.is_at_end(), Some(false));
        desk.presses_fonso(false);
        assert_eq!(desk.is_at_end(), Some(true), "read: {served}");
        desk.presses_fonso(true);
        assert_eq!(desk.in_sight(), start, "the other one is at its start");
    }
}

#[test]
fn a_chat_left_at_its_end_shows_what_came_meanwhile() {
    for (what, leave, come_back) in WAYS {
        let mut desk = Desk::new(true);
        leave(&mut desk);
        let more = messages(MESSAGES + 1..=MESSAGES + 30);
        let served = &mut desk.served[0];
        desk.rt.update(|s, _| served.stores(s, &more));
        settle(&mut desk.rt, 4);
        come_back(&mut desk);
        assert_eq!(desk.is_at_end(), Some(true), "{what}");
        let last = format!("Message {},", MESSAGES + 30);
        assert!(desk.says(&last), "{what}: the newest message is in sight");
    }
}

/// A chat that is read further back goes to its end for the person's own message.
#[test]
fn ones_own_message_takes_a_chat_that_came_back_to_its_end() {
    let mut desk = Desk::new(true);
    desk.reads_back();
    desk.presses("place-Rooms");
    WAYS[0].2(&mut desk);
    assert_eq!(desk.is_at_end(), Some(false));
    desk.rt.update(|s, _| {
        s.chat_sends = Some(Vec::new());
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    super::focus_message_box(&mut desk.rt);
    press_text(&mut desk.rt, "Good morning");
    physical_return(&mut desk.rt);
    let sent = desk.rt.state.chat_sends.as_ref().map(Vec::len);
    assert_eq!(sent, Some(1), "the message goes");
    settle(&mut desk.rt, 8);
    assert!(desk.says("Good morning"), "it stands in the chat");
    assert_eq!(desk.is_at_end(), Some(true));
}
