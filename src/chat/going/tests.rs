//! A pane going to a place in its chat, in a whole window: from where the
//! chat stands, back through pages not read yet, and the ways a search ends.
//! That each control leads here is tested beside that control: a notice's in
//! `notices_panel/tests/chat_reveal.rs`, the context map's in
//! `screen_tests/chat_keys.rs`, a quick session's in
//! `screen_tests/sessions_rail/chat/layout.rs` and the doctor's Back in
//! `screen_tests/doctor_offers.rs`.

use alfonso_chat::list::follow::Failure;
use alfonso_core::model::Source;
use alfonso_core::views::{Component, Extent::Fr, Node, row};
use alfonso_core::wire::transcript::Key;
use rune::{KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::*;
use crate::chat::levels::Level;
use crate::chat::scenes::reply;
use crate::chat::served::{self, Served};
use crate::holder::pane_key;
use crate::screen_tests::{chat_area, rect_of, settle, window_of};
use crate::state::FIRST;

const PANE: u64 = 2;
const OTHER: u64 = 3;
const CALL: &str = "ck_said";
const SAID: &str = "The said words.";
const UNREAD: &str = "Couldn’t read this chat to find the message.";

/// How many messages the window holds before anything is read: `m300` to `m400`.
const HELD: usize = 101;

/// The last message of a chat longer than what the app holds of one.
const LONG: u64 = 4_000;

/// Replies `m{from}` to `m400`, a second apart.
fn messages(from: u64) -> Vec<Value> {
    replies(from, 400)
}

fn replies(from: u64, to: u64) -> Vec<Value> {
    let reply = |at: u64| {
        json!({
            "messageId": format!("m{at}"), "ordinal": at, "role": "assistant",
            "createdAtMs": at * 1000, "replyMethod": "text",
            "parts": [{"type": "text", "text": format!("Message {at}"), "partIndex": 0}],
        })
    };
    (from..=to).map(reply).collect()
}

/// Puts the message the call [`CALL`] sent in the place of `m{at}`.
fn say(messages: &mut [Value], at: u64) {
    let recorded = reply(include_bytes!(
        "../../../fixtures/phone-reader-simple-v5/01-newest-page.json"
    ));
    let mut recorded = recorded["messages"].as_array().unwrap().iter();
    let mut said = recorded
        .find(|message| message["messageId"] == "m1707")
        .unwrap()
        .clone();
    let parts = said["parts"].as_array_mut().unwrap();
    parts.retain(|part| part["type"] == "message");
    let words = &mut parts[0];
    words["callKey"] = CALL.into();
    words["callId"] = CALL.into();
    words["text"] = SAID.into();
    let id = format!("m{at}");
    let place = messages
        .iter()
        .position(|message| message["messageId"] == *id);
    said["messageId"] = id.into();
    said["ordinal"] = at.into();
    said["createdAtMs"] = (at * 1000).into();
    messages[place.unwrap()] = said;
}

struct Rig {
    rt: Runtime<App>,
    agent: String,
    key: Key,
    served: Served,
    /// The message that [`CALL`] sent.
    said: Option<String>,
}

impl Rig {
    /// A window with the chat of one Alfonso in each of `panes`, resting at
    /// its end, holding `m300` to `m400`. The chat begins with `m{from}`.
    fn new(panes: &[u64], from: u64) -> Self {
        Self::with(panes, messages(from), None)
    }

    /// The same where the message `m{said}` was sent by the call [`CALL`].
    fn saying(panes: &[u64], from: u64, said: u64) -> Self {
        let mut messages = messages(from);
        say(&mut messages, said);
        Self::with(panes, messages, Some(format!("m{said}")))
    }

    fn with(panes: &[u64], messages: Vec<Value>, said: Option<String>) -> Self {
        let mut rt = window_of((1200., 900.));
        let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
        let key: Key = ("broca".into(), "going".into());
        let page = served::page(&messages);
        let mut chat = None;
        rt.update(|s, _| {
            s.show_alone(agent.clone());
            s.model.source = Source::Live;
            let shown = panes
                .iter()
                .map(|pane| (Node::pane(*pane, Component::Chat), Fr(1.)));
            s.set_shown_root(Node::Group {
                id: 1,
                agent: agent.clone(),
                root: Box::new(row(shown.collect())),
            });
            for pane in panes {
                s.set_chat_level(FIRST, *pane, Some(Level::Everything));
            }
            chat = Some(Served::ending(s, &agent, &key, &page, HELD));
        });
        let served = chat.unwrap();
        let mut rig = Self {
            rt,
            agent,
            key,
            served,
            said,
        };
        for pane in panes {
            rig.until("the chat at its end", |rig| rig.at_end(*pane));
        }
        settle(&mut rig.rt, 3);
        rig
    }

    fn until(&mut self, expected: &str, seen: impl Fn(&Rig) -> bool) {
        for _ in 0..60 {
            if seen(self) {
                return;
            }
            self.rt.frame(1. / 60.);
        }
        assert!(seen(self), "did not reach {expected}");
    }

    fn at_end(&self, pane: u64) -> bool {
        self.rt.scroll_at_bottom(&chat_area(&self.rt.state, pane)) == Some(true)
    }

    /// The key of the row that shows message `id`, by what the chat has.
    fn row_of(&self, id: &str) -> String {
        match self.said.as_deref() == Some(id) {
            true => served::say(id, CALL),
            false => served::text(id, 0),
        }
    }

    /// Whether `pane` has a row for message `id`, in sight or not.
    fn has(&self, pane: u64, id: &str) -> bool {
        let reader = self.rt.state.chat_reader(FIRST, pane, &self.agent);
        reader.unwrap().row_keys().contains(&self.row_of(id))
    }

    /// How far message `id` stands below the top of pane `pane`'s chat,
    /// while it is drawn there.
    fn below_top(&self, pane: u64, id: &str) -> Option<f32> {
        let row = self.row_of(id);
        let list = format!("rows-{pane}");
        let drawn = self.rt.elements().into_iter().find(|element| {
            !element.exiting
                && element.key.as_deref() == Some(&*row)
                && element.path.contains(&list)
        })?;
        let view = rect_of(&self.rt, &chat_area(&self.rt.state, pane))?;
        Some(drawn.rect[1] - view[1])
    }

    fn at_top(&self, pane: u64, id: &str) -> bool {
        self.below_top(pane, id)
            .is_some_and(|below| below.abs() < 1.)
    }

    fn request(&self, pane: u64, target: Target) -> Request {
        Request {
            window: self.rt.state.windows.first_id(),
            pane,
            subject: Subject::Alfonso(self.agent.clone()),
            target,
            stand: Stand::Top,
            ring: Ring::Stays,
        }
    }

    /// Has `pane` go to `target` as a press does.
    fn go(&mut self, pane: u64, target: Target) -> bool {
        let request = self.request(pane, target);
        let mut there = false;
        self.rt.update(|s, tx| there = go(s, request, tx));
        self.rt.frame(0.);
        there
    }

    /// Has `pane` go to the message sent as `m{at}`, as a notice does.
    fn ask(&mut self, pane: u64, at: i64) {
        let call = Target::Call(chat_notice::Target {
            session: self.key.clone(),
            call_key: CALL.into(),
            notice_ms: at * 1000,
        });
        let request = self.request(pane, call);
        self.rt.update(|s, _| ask(s, request));
        self.rt.frame(0.);
    }

    /// Shows the chat of the one pane at `level`.
    fn show_at(&mut self, level: Level) {
        self.rt
            .update(|s, _| s.set_chat_level(FIRST, PANE, Some(level)));
        settle(&mut self.rt, 3);
    }

    /// Scrolls `pane` to message `id` without anybody's search.
    fn stand_at(&mut self, pane: u64, id: &str) {
        let row = format!("rows-{pane}/{}", self.row_of(id));
        self.rt.update(|_, tx| tx.scroll_key_to(row, 0.));
        self.until("the row to scroll to", |rig| rig.at_top(pane, id));
        settle(&mut self.rt, 3);
    }

    /// Whether a read of the chat waits for its answer.
    fn reads(&self) -> bool {
        !self.rt.state.data.chat_list_asks(&self.key).is_empty()
    }

    /// The chat can't answer the read that is out, for this reason.
    fn fail(&mut self, why: Failure) {
        self.until("a request", Rig::reads);
        let key = self.key.clone();
        self.rt.update(|s, _| s.data.fail_chat_list(&key, why));
        self.rt.frame(1. / 60.);
    }

    /// Answers the read that is out.
    fn answer(&mut self) {
        self.until("a request", Rig::reads);
        let served = &self.served;
        self.rt.update(|s, _| assert!(served.answers(s)));
        self.rt.frame(1. / 60.);
    }

    fn searching(&self) -> bool {
        !self.rt.state.windows.first().going.is_empty()
    }

    fn note(&self) -> Option<String> {
        let note = "chat-notice-note";
        self.rt
            .elements()
            .into_iter()
            .find(|element| !element.exiting && element.key.as_deref() == Some(note))
            .and_then(|element| element.text)
    }

    fn wheel(&mut self, pane: u64, by: f32) {
        let [x, y, w, h] = rect_of(&self.rt, &chat_area(&self.rt.state, pane)).unwrap();
        let turn = rune::WheelEvent::new(0., by).at(x + w / 2., y + h / 2.);
        self.rt.wheel_event(turn);
        self.rt.frame(0.);
    }
}

fn message(id: &str) -> Target {
    Target::Message(id.into())
}

#[test]
fn a_held_message_is_at_the_top_in_the_frame_of_the_press_wherever_the_chat_stood() {
    for from in [None, Some("m301"), Some("m380")] {
        let mut rig = Rig::new(&[PANE], 100);
        if let Some(from) = from {
            rig.stand_at(PANE, from);
        }
        assert!(rig.go(PANE, message("m350")), "from {from:?}");
        assert!(rig.at_top(PANE, "m350"), "from {from:?}");
        assert!(!rig.searching());
        settle(&mut rig.rt, 6);
        assert!(rig.at_top(PANE, "m350"), "it moved on, from {from:?}");
    }
}

#[test]
fn a_target_wanted_in_sight_moves_the_chat_no_further_than_that() {
    let mut rig = Rig::new(&[PANE], 100);
    rig.stand_at(PANE, "m350");
    let mut request = rig.request(PANE, message("m349"));
    request.stand = Stand::InSight;
    rig.rt.update(|s, tx| assert!(go(s, request, tx)));
    settle(&mut rig.rt, 6);
    let below = rig.below_top(PANE, "m349").expect("the message is drawn");
    assert!(below >= -1., "its top is out of sight: {below}");
    let before = rig.below_top(PANE, "m350").expect("the row it stood at");
    assert!(before < 200., "the chat moved further than it had to");
}

/// The rows on screen stand still until the message is there, both where the
/// chat rests at its end and where the person had scrolled up.
#[test]
fn a_message_ten_pages_back_is_reached_by_one_read_and_nothing_moves_until_then() {
    for from in [None, Some("m350")] {
        let mut rig = Rig::saying(&[PANE], 100, 105);
        if let Some(from) = from {
            rig.stand_at(PANE, from);
        }
        let seen = from.unwrap_or("m400");
        let stood = rig.below_top(PANE, seen).unwrap();
        rig.ask(PANE, 105);
        settle(&mut rig.rt, 6);
        let now = rig.below_top(PANE, seen).expect("the row on screen");
        assert!((now - stood).abs() < 1., "{stood} then {now}");
        rig.answer();
        rig.until("the message ten pages back", |rig| rig.at_top(PANE, "m105"));
        assert!(!rig.searching());
        assert_eq!(rig.note(), None);
    }
}

/// The app holds the newest part of a long chat, so one that reads on until the
/// message comes never gets there: what it read goes again. At Conversation the
/// pane shows less than what is held here, which must not be waited for either.
#[test]
fn a_notices_message_before_all_that_is_held_is_found_by_one_read() {
    for level in [Level::Everything, Level::Conversation] {
        let mut all = replies(1, LONG);
        say(&mut all, 1);
        let mut rig = Rig::with(&[PANE], all, Some("m1".into()));
        rig.show_at(level);
        rig.ask(PANE, 1);
        assert!(!rig.has(PANE, "m1"), "{level:?}");
        rig.answer();
        rig.until("the first message", |rig| {
            numbers(rig, PANE).first() == Some(&1)
        });
        assert!(!rig.searching(), "{level:?}");
        assert_eq!(rig.note(), None, "{level:?}");
    }
}

#[test]
fn a_notices_message_that_a_long_chat_doesnt_have_is_said_to_be_gone_after_one_read() {
    for level in [Level::Everything, Level::Conversation] {
        let mut rig = Rig::with(&[PANE], replies(1, LONG), None);
        rig.show_at(level);
        rig.ask(PANE, 1);
        rig.answer();
        rig.until("the note", |rig| rig.note().is_some());
        let gone = "Couldn’t find this message in the chat.";
        assert_eq!(rig.note().as_deref(), Some(gone), "{level:?}");
        settle(&mut rig.rt, 6);
        assert!(!rig.reads(), "{level:?}: it asks on");
        assert!(rig.at_end(PANE), "{level:?}");
    }
}

/// Some runners can't look for a call by its key. The search doesn't read the
/// chat through instead, and says that it couldn't.
#[test]
fn a_chat_that_cant_look_for_a_call_ends_the_search_with_a_note() {
    let mut rig = Rig::with(&[PANE], replies(1, LONG), None);
    rig.ask(PANE, 1);
    rig.fail(Failure::Refused {
        code: "unsupported".into(),
        message: "no call can be looked for here".into(),
        detail: None,
    });
    rig.until("the note", |rig| rig.note().is_some());
    assert_eq!(rig.note().as_deref(), Some(UNREAD));
    settle(&mut rig.rt, 6);
    assert!(!rig.reads(), "it asks on");
    assert!(rig.at_end(PANE));
}

/// Chat Views is asked for a message that isn't held, once, and says that there
/// is none.
#[test]
fn a_message_the_chat_doesnt_have_moves_nothing_and_is_asked_for_once() {
    let mut rig = Rig::new(&[PANE], 300);
    rig.stand_at(PANE, "m350");
    assert!(!rig.go(PANE, message("nowhere")));
    settle(&mut rig.rt, 6);
    assert!(rig.at_top(PANE, "m350"));
    rig.answer();
    settle(&mut rig.rt, 6);
    assert!(rig.at_top(PANE, "m350"));
    assert!(!rig.searching());
    assert_eq!(rig.note(), None);
    assert!(!rig.reads());
}

/// A notice's message can be missing because it isn't saved yet. As long as the
/// chat has nothing later than the notice, the search waits at the end.
#[test]
fn a_notices_message_that_isnt_there_is_waited_for_without_more_reads() {
    let mut rig = Rig::new(&[PANE], 100);
    rig.ask(PANE, 401);
    settle(&mut rig.rt, 6);
    assert!(rig.searching());
    assert!(rig.at_end(PANE));
    assert_eq!(rig.note(), None);
    assert!(!rig.reads());
}

/// Once the chat has something later than the notice, its message isn't on the
/// way any more. Chat Views is asked for it once, and the pane says that it isn't
/// there.
#[test]
fn a_notices_message_that_later_ones_overtook_is_said_to_be_gone() {
    let mut rig = Rig::new(&[PANE], 100);
    rig.ask(PANE, 295);
    rig.answer();
    rig.until("the note", |rig| rig.note().is_some());
    let gone = "Couldn’t find this message in the chat.";
    assert_eq!(rig.note().as_deref(), Some(gone));
    assert!(rig.at_end(PANE));
    assert!(!rig.reads());
}

#[test]
fn a_place_that_cant_be_read_ends_the_search_with_a_note_that_stays_until_dismissed() {
    let mut rig = Rig::new(&[PANE], 100);
    rig.ask(PANE, 105);
    // The first failure can be a moment's, so it is asked for once more.
    for again in [false, true] {
        if again {
            assert_eq!(rig.note(), None, "after one failure");
        }
        rig.fail(Failure::Other("no connection".into()));
    }
    rig.until("the note", |rig| rig.note().is_some());
    let note = rig.note();
    assert_eq!(note.as_deref(), Some(UNREAD));
    rig.wheel(PANE, 120.);
    settle(&mut rig.rt, 6);
    assert_eq!(rig.note(), note);
    rig.rt.update(|s, tx| dismiss(s, tx, "an earlier call"));
    settle(&mut rig.rt, 3);
    assert_eq!(rig.note(), note);
    rig.rt.update(|s, tx| dismiss(s, tx, CALL));
    settle(&mut rig.rt, 3);
    assert_eq!(rig.note(), None);
    assert!(!rig.searching());
}

#[test]
fn a_second_request_takes_the_place_of_the_one_still_looking() {
    let mut rig = Rig::saying(&[PANE], 100, 285);
    rig.ask(PANE, 285);
    rig.until("the read of the first", Rig::reads);
    assert!(rig.go(PANE, message("m350")));
    rig.answer();
    settle(&mut rig.rt, 6);
    assert!(rig.has(PANE, "m285"), "the late page arrived");
    assert!(rig.at_top(PANE, "m350"), "the first request moved the chat");
    assert!(!rig.searching());

    // And one still looking is followed by another that looks.
    assert!(!rig.go(PANE, message("nowhere")));
    assert!(!rig.go(PANE, message("nor there")));
    let going = &rig.rt.state.windows.first().going;
    assert_eq!(going.message(PANE), Some("nor there"));
}

#[test]
fn scrolling_by_hand_or_end_ends_the_search() {
    for by_key in [false, true] {
        let mut rig = Rig::new(&[PANE], 100);
        rig.stand_at(PANE, "m350");
        assert!(!rig.go(PANE, message("nowhere")));
        assert!(rig.searching());
        if by_key {
            rig.rt.update(|_, tx| tx.focus(pane_key(PANE), false));
            rig.rt.key(KeyEvent {
                key: rune::Key::End,
                mods: Mods::default(),
            });
            rig.rt.frame(0.);
        } else {
            rig.wheel(PANE, 120.);
        }
        assert!(!rig.searching(), "by key {by_key}");
    }
}

#[test]
fn a_chat_that_leaves_its_pane_ends_the_search() {
    let mut rig = Rig::new(&[PANE], 100);
    assert!(!rig.go(PANE, message("nowhere")));
    settle(&mut rig.rt, 3);
    assert!(rig.searching());
    rig.rt.update(|s, _| s.show_page("Fleet"));
    settle(&mut rig.rt, 3);
    assert!(!rig.searching());
}

#[test]
fn of_two_panes_on_one_chat_only_the_one_asked_moves() {
    let mut rig = Rig::saying(&[PANE, OTHER], 100, 285);
    rig.stand_at(PANE, "m380");
    assert!(rig.go(OTHER, message("m350")));
    settle(&mut rig.rt, 6);
    assert!(rig.at_top(OTHER, "m350"));
    assert!(rig.at_top(PANE, "m380"), "the other pane moved");

    // Turning the wheel over one pane leaves the other's search alone.
    rig.ask(OTHER, 285);
    rig.until("the read before the messages held", Rig::reads);
    rig.wheel(PANE, 60.);
    settle(&mut rig.rt, 3);
    let stood = rig.below_top(PANE, "m380").unwrap();
    rig.answer();
    rig.until("the message in the pane asked", |rig| {
        rig.at_top(OTHER, "m285")
    });
    let now = rig.below_top(PANE, "m380").unwrap();
    assert!((now - stood).abs() < 1., "the other pane moved");
}

/// The numbers of the messages in sight of `pane`, from the top down.
fn numbers(rig: &Rig, pane: u64) -> Vec<u32> {
    let [_, top, _, height] = rect_of(&rig.rt, &chat_area(&rig.rt.state, pane)).unwrap();
    let list = format!("/rows-{pane}/");
    let mut seen: Vec<(f32, u32)> = rig
        .rt
        .elements()
        .into_iter()
        .filter(|element| !element.exiting && element.path.contains(&list))
        .filter_map(|element| {
            let [_, y, _, h] = element.rect;
            let words = element.text.as_deref()?;
            let number = match words == SAID {
                true => rig.said.as_deref()?.strip_prefix('m')?,
                false => words.strip_prefix("Message ")?,
            };
            (y + h > top && y < top + height).then(|| (y, number.parse().unwrap()))
        })
        .collect();
    seen.sort_by(|one, other| one.0.total_cmp(&other.0));
    seen.dedup_by_key(|(_, number)| *number);
    seen.into_iter().map(|(_, number)| number).collect()
}

/// From a message far back the person reads down to the chat's end, over
/// everything that wasn't read yet, and no message is left out on the way. Only
/// what stands around the message was read to get there.
#[test]
fn from_a_message_far_back_the_chat_reads_on_down_to_its_end() {
    let mut rig = Rig::saying(&[PANE], 100, 105);
    rig.ask(PANE, 105);
    while !rig.at_top(PANE, "m105") {
        if rig.reads() {
            rig.answer();
        } else {
            rig.rt.frame(1. / 60.);
        }
    }
    let mut far = *numbers(&rig, PANE).last().unwrap();
    for _ in 0..600 {
        if rig.at_end(PANE) && far == 400 {
            break;
        }
        rig.wheel(PANE, -400.);
        // The answers come while the person goes on scrolling.
        if rig.reads() {
            rig.answer();
        }
        rig.rt.frame(1. / 60.);
        let seen = numbers(&rig, PANE);
        let follow = |pair: &[u32]| pair[0] + 1 == pair[1];
        assert!(
            seen.windows(2).all(follow),
            "a message is left out: {seen:?}"
        );
        let (first, last) = (seen[0], *seen.last().unwrap());
        assert!(first <= far + 1, "from {far} it went to {first}");
        far = last;
    }
    assert_eq!(far, 400, "the end wasn't reached");
    assert!(rig.at_end(PANE));
}

/// Somebody who sends a message from far back is at the chat's end with it. The
/// pane went there by the message's name, so what lies between isn't read, and
/// the pane's lowest row isn't the chat's.
#[test]
fn a_message_sent_from_far_back_is_seen_at_the_end() {
    let mut rig = Rig::new(&[PANE], 100);
    assert!(!rig.go(PANE, message("m105")));
    rig.answer();
    rig.until("the old message", |rig| rig.at_top(PANE, "m105"));
    assert!(
        !rig.has(PANE, "m400"),
        "it stands at the chat's end already"
    );
    rig.rt.update(|s, _| {
        s.chat_sends = Some(Vec::new());
        let now = crate::gate::now(s);
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(now);
    });
    crate::screen_tests::focus_message_box(&mut rig.rt);
    crate::screen_tests::press_text(&mut rig.rt, "Sent from far back.");
    crate::screen_tests::physical_return(&mut rig.rt);
    settle(&mut rig.rt, 3);
    assert_eq!(rig.rt.state.chat_sends.as_ref().unwrap().len(), 1);
    assert!(rig.at_end(PANE));
    let own = crate::screen_tests::top_of(&rig.rt, "Sent from far back.");
    assert!(own.is_some(), "the message isn't in sight");
    assert_eq!(numbers(&rig, PANE).last(), Some(&400));
}

/// Two panes at two levels read the same chat in two places. What one of them
/// asks for takes nothing from the other.
#[test]
fn two_panes_scrolled_up_at_two_levels_lose_no_row_to_each_other() {
    let mut rig = Rig::new(&[PANE], 100);
    rig.stand_at(PANE, "m350");
    let rows = |rig: &Rig, pane: u64| {
        let reader = rig.rt.state.chat_reader(FIRST, pane, &rig.agent);
        reader.map(|reader| reader.row_keys()).unwrap_or_default()
    };
    let stood = rig.below_top(PANE, "m350").unwrap();
    let first = rows(&rig, PANE);
    let agent = rig.agent.clone();
    rig.rt.update(|s, _| {
        let panes = [PANE, OTHER].map(|pane| (Node::pane(pane, Component::Chat), Fr(1.)));
        s.set_shown_root(Node::Group {
            id: 1,
            agent,
            root: Box::new(row(panes.to_vec())),
        });
        s.set_chat_level(FIRST, OTHER, Some(Level::Conversation));
    });
    rig.until("the second pane at the chat's end", |rig| rig.at_end(OTHER));
    let mut second: Vec<String> = Vec::new();
    for by in [60., 600., 2400., 9600.] {
        rig.wheel(OTHER, by);
        for _ in 0..4 {
            if rig.reads() {
                rig.answer();
            }
            rig.rt.frame(1. / 60.);
            let now = rows(&rig, PANE);
            assert!(
                first.iter().all(|key| now.contains(key)),
                "the first pane lost a row"
            );
            let own = rows(&rig, OTHER);
            assert!(
                second.iter().all(|key| own.contains(key)),
                "the second pane lost a row"
            );
            second = own;
            let stands = rig
                .below_top(PANE, "m350")
                .expect("the row the first pane is at");
            assert!((stands - stood).abs() < 1., "the first pane moved");
            for pane in [PANE, OTHER] {
                let seen = numbers(&rig, pane);
                assert!(!seen.is_empty(), "pane {pane} is empty");
                let follow = |pair: &[u32]| pair[0] + 1 == pair[1];
                assert!(
                    seen.windows(2).all(follow),
                    "pane {pane} has a hole: {seen:?}"
                );
            }
        }
    }
    assert!(second.len() > first.len(), "the second pane read nothing");
}
