//! Each question a message asks, by name: what answers it, whom a new
//! answer reaches, and that it reaches nobody else.

use super::*;
use crate::rows::items::AskReplyCard;
use crate::rows::steps::{Thing, ViewChange, What};

fn ask(call: &str, question: &str) -> Value {
    json!({"type": "tool", "tool": "ask", "input": {"question": question},
        "callId": call, "callKey": format!("key-{call}"), "startedAtMs": 1, "finishedAtMs": 2})
}

fn send(call: &str, input: Value) -> Value {
    json!({"type": "tool", "tool": "peer_send", "input": input,
        "callId": call, "callKey": format!("key-{call}"), "startedAtMs": 1, "finishedAtMs": 2})
}

fn read(call: &str, ended: bool) -> Value {
    let mut call = json!({"type": "tool", "tool": "read", "input": {"path": "a.rs"},
        "callId": call, "callKey": format!("key-{call}"), "schemaPin": "view",
        "partKey": "p1", "startedAtMs": 1});
    if ended {
        call["finishedAtMs"] = json!(2);
    }
    call
}

fn say(text: &str, answers: Option<&str>) -> Value {
    let reply = answers.map(|id| json!({"messageId": id, "quote": "you said", "verified": true}));
    json!({"type": "message", "text": text, "replyTo": reply})
}

/// A chat of these messages.
fn chat(messages: impl IntoIterator<Item = Message>) -> Bench {
    let mut bench = Bench::new(Chat::new());
    bench.turns(messages);
    bench.update().unwrap();
    bench
}

impl Bench {
    /// Another message at the end, with what the record of it says.
    fn wakes(&mut self, id: &str, items: Vec<WakeItem>) -> Touched {
        self.chat.held.wakes.insert(id.into(), Some(wake(items)));
        self.turns([woken(id)]);
        self.update().unwrap()
    }

    fn says(&mut self, id: &str, parts: Value) -> Touched {
        self.turns([own(id, parts)]);
        self.update().unwrap()
    }

    fn card(&self, id: &str) -> AskCard {
        match self.item(id) {
            Item::Ask(card) => card,
            item => panic!("{id} is no card: {item:?}"),
        }
    }

    fn quote(&self, id: &str) -> Option<String> {
        match self.item(id) {
            Item::Said(said) => said.quote,
            item => panic!("{id} is not said: {item:?}"),
        }
    }

    fn holds(&self, id: &str) -> bool {
        self.making.parts().get(id).is_some()
    }

    /// Whom a sent message names.
    fn sent_to(&self, id: &str) -> String {
        match self.item(id) {
            Item::Message(sent) => match sent.to {
                Some(Party::Alfonso { name, .. }) => name,
                to => panic!("sent to {to:?}"),
            },
            item => panic!("{id} was not sent: {item:?}"),
        }
    }

    fn room(&self, id: &str) -> Option<String> {
        match self.item(id) {
            Item::Arrivals(arrivals) => arrivals.rows[0].subject.clone(),
            item => panic!("{id} did not arrive: {item:?}"),
        }
    }
}

#[test]
fn a_name_reaches_the_messages_that_name_the_agent() {
    let mut bench = chat([
        own(
            "a",
            json!([send("one", json!({"message": "Hi", "agent_id": "agent-1"}))]),
        ),
        own(
            "b",
            json!([send("two", json!({"message": "Hi", "agent_id": "agent-2"}))]),
        ),
    ]);
    bench.chat.app.names.insert("agent-1".into(), "Ada".into());
    let touched = bench.heard(Kind::Name, &["agent-1", "agent-3"]).unwrap();
    assert_eq!(touched.messages, 1);
    assert_eq!(bench.sent_to("a:one:c3"), "Ada");
    // The app knows only that some name changed.
    bench.chat.app.names.insert("agent-2".into(), "Ben".into());
    assert_eq!(bench.ask_again(&Kind::ALL).unwrap().messages, 1);
    assert_eq!(bench.sent_to("b:two:c3"), "Ben");
    assert!(bench.ask_again(&Kind::ALL).unwrap().is_empty());
}

#[test]
fn how_an_ask_stands_reaches_its_call() {
    let mut bench = chat([
        own("a", json!([ask("one", "Ship it?")])),
        own("b", json!([ask("two", "Which one?")])),
    ]);
    assert_eq!(bench.card("a:one:c3").open, None);
    let open = (Standing::Open, Some("ask_1".into()));
    bench.chat.app.asks.insert("key-one".into(), open);
    let touched = bench.heard(Kind::Standing, &["key-one"]).unwrap();
    assert_eq!(touched.messages, 1);
    assert_eq!(bench.card("a:one:c3").open, Some(true));
}

#[test]
fn whom_a_reply_went_to_reaches_its_call() {
    let reply = json!({"message": "Hi", "reply_to_pmid": "pm_1"});
    let mut bench = chat([own("a", json!([send("one", reply)]))]);
    assert_eq!(bench.sent_to("a:one:c3"), "Unknown");
    let went = Recipient {
        agent: "agent-1".into(),
        message: None,
    };
    bench.chat.app.recipients.insert("key-one".into(), went);
    // The agent has no name yet, so its record names nobody.
    let touched = bench.heard(Kind::Recipient, &["key-one"]).unwrap();
    assert_eq!(touched.messages, 1);
    assert_eq!(bench.sent_to("a:one:c3"), "Unknown");
    bench.chat.app.names.insert("agent-1".into(), "Ada".into());
    bench.heard(Kind::Name, &["agent-1"]).unwrap();
    assert_eq!(bench.sent_to("a:one:c3"), "Ada");
}

#[test]
fn a_mark_reaches_its_message() {
    let mut bench = chat([
        own("a", json!([read("one", true)])),
        own("b", json!([read("two", true)])),
    ]);
    let chat = &mut bench.chat;
    chat.app.marks(&chat.held, "a", true, 7);
    assert_eq!(bench.heard(Kind::Mark, &["a"]).unwrap().messages, 1);
    let Thing::Entry(entry) = &bench.making.parts().get("a:one:c3").unwrap().what else {
        panic!("a call is an entry");
    };
    assert!(matches!(&**entry, Entry::Call(call) if call.tokens.is_some()));
}

#[test]
fn what_came_with_a_call_reaches_that_call() {
    let mut bench = chat([
        own("a", json!([read("one", true)])),
        own("b", json!([read("two", true)])),
    ]);
    let time = rode("The time is 12:00.", None);
    bench.chat.held.notices.insert("key-one".into(), vec![time]);
    bench.written_into = true;
    assert_eq!(bench.update().unwrap().messages, 1);
    assert!(bench.holds("a:one:c3:rode:0"));
}

// Both calls stand in one block though they are of two messages, and what
// comes between them parts it.
#[test]
fn a_block_goes_on_over_a_messages_end_until_something_stands_between() {
    let mut bench = chat([
        own("a", json!([read("one", true)])),
        own("b", json!([read("two", true)])),
    ]);
    let begins = |bench: &Bench| bench.making.parts().get("b:two:c3").unwrap().begins_work;
    assert!(!begins(&bench));
    let mut messages = bench.chat.held.messages.clone();
    messages.insert(1, person("p", "Wait"));
    let mut page = served(&[]);
    page.messages = messages;
    bench.chat.held.apply_alone(Update::Page(page));
    let touched = bench.update().unwrap();
    assert!(begins(&bench));
    assert_eq!(touched.messages, 1, "the call after it is only laid again");
}

#[test]
fn the_nearest_message_above_names_a_room() {
    let names = |id: &str, name: &str| {
        let text = format!("## Room posts\n##{name} (rm_a)\nBEN: hello");
        let parts = json!([{"type": "injected", "text": text}]);
        let marks = json!({"notice": {"sender": "prefrontal", "deliveredAs": "idle_start"}});
        message(id, "user", parts, marks)
    };
    let mut bench = Bench::new(Chat::new());
    bench.wakes("post", vec![posted("rm_a")]);
    assert_eq!(bench.room("post:wake"), None);
    // An older page names it, and one older still names it otherwise.
    bench.older([names("near", "fleet")]);
    let touched = bench.update().unwrap();
    assert_eq!(touched.messages, 2);
    assert_eq!(bench.room("post:wake").as_deref(), Some("#fleet"));
    bench.older([names("far", "ops")]);
    assert_eq!(bench.update().unwrap().messages, 1);
    assert_eq!(bench.room("post:wake").as_deref(), Some("#fleet"));
    bench.wakes("next", vec![posted("rm_a")]);
    assert_eq!(bench.room("next:wake").as_deref(), Some("#fleet"));
    // The near one goes, so the far one counts.
    let mut page = served(&[]);
    page.messages = bench.chat.held.messages.clone();
    page.messages.remove(1);
    bench.chat.held.apply_alone(Update::Page(page));
    assert_eq!(bench.update().unwrap().messages, 2);
    assert_eq!(bench.room("post:wake").as_deref(), Some("#ops"));
    // What names it below says nothing of the posts above.
    bench.turns([names("below", "help")]);
    assert_eq!(bench.update().unwrap().messages, 1);
    assert_eq!(bench.room("post:wake").as_deref(), Some("#ops"));
}

#[test]
fn an_older_page_tells_who_sent_the_message_a_reply_answers() {
    let reply = json!({"message": "Hi", "reply_to_pmid": "pm_1"});
    let mut bench = chat([
        own("a", json!([send("one", reply)])),
        own("b", json!([read("two", true)])),
    ]);
    let record = wake(vec![from_peer("pm_1", "agent-1", None)]);
    bench.chat.held.wakes.insert("w".into(), Some(record));
    bench.older([woken("w")]);
    assert_eq!(bench.update().unwrap().messages, 2);
    assert_eq!(bench.sent_to("a:one:c3"), "Unknown");
    // The sender's name reaches the arrival, and through it the reply.
    bench.chat.app.names.insert("agent-1".into(), "Ada".into());
    assert_eq!(bench.heard(Kind::Name, &["agent-1"]).unwrap().messages, 2);
    assert_eq!(bench.sent_to("a:one:c3"), "Ada");
}

#[test]
fn a_quote_stands_for_one_of_several_answers_or_after_other_words() {
    let quote = Some("you said".to_owned());
    let mut bench = chat([
        person("p", "Two things"),
        own("a", json!([say("First.", Some("p"))])),
    ]);
    assert_eq!(bench.quote("a:0"), None, "a lone answer right under it");
    // Another one quotes the same message.
    let touched = bench.says("b", json!([say("Second.", Some("p"))]));
    assert_eq!((touched.messages, bench.quote("a:0")), (1, quote.clone()));
    assert_eq!(bench.quote("b:0"), quote);
    // It goes, and something of the person comes between.
    let page = |bench: &mut Bench, messages: Vec<Message>| {
        let mut page = served(&[]);
        page.messages = messages;
        bench.chat.held.apply_alone(Update::Page(page));
        bench.update().unwrap();
    };
    let held = bench.chat.held.messages.clone();
    page(&mut bench, held[..2].to_vec());
    assert_eq!(bench.quote("a:0"), None);
    let between = person("q", "And one more");
    page(&mut bench, vec![held[0].clone(), between, held[1].clone()]);
    assert_eq!(bench.quote("a:0"), quote);
    // Without the message it quotes, it says what it answers.
    page(&mut bench, vec![held[1].clone()]);
    assert_eq!(bench.quote("a:0"), quote);
    bench.older([person("p", "Two things")]);
    assert_eq!(bench.update().unwrap().messages, 1);
    assert_eq!(bench.quote("a:0"), None, "an older page brings it");
}

fn answered(bench: &mut Bench, id: &str, words: &str) -> Touched {
    bench.wakes(id, vec![answer("ask_1", "Ship it?", words)])
}

#[test]
fn an_answer_goes_into_its_card_until_something_is_said() {
    let mut bench = chat([own("a", json!([ask("one", "Ship it?")]))]);
    let touched = answered(&mut bench, "w", "Yes");
    assert_eq!(touched.messages, 1, "the card is only laid again");
    let card = bench.card("a:one:c3");
    assert_eq!((card.stub, card.answers.len()), (false, 1));
    assert!(!bench.holds("w:wake:0:answer"));
    // A message of the person's comes between. The card stands in full where
    // the answer arrived, and takes the answer with it.
    let mut page = served(&[]);
    page.messages = bench.chat.held.messages.clone();
    page.messages.insert(1, person("p", "Wait"));
    let without = bench.chat.held.messages.clone();
    bench.chat.held.apply_alone(Update::Page(page));
    assert_eq!(bench.update().unwrap().messages, 1);
    assert!(bench.card("a:one:c3").stub);
    assert_eq!(bench.card("w:wake:0:answer").answers[0].1, "Yes");
    // And goes again.
    let mut page = served(&[]);
    page.messages = without;
    bench.chat.held.apply_alone(Update::Page(page));
    assert_eq!(bench.update().unwrap().messages, 0);
    assert!(!bench.card("a:one:c3").stub);
}

#[test]
fn a_forms_next_round_finds_the_card_where_the_last_answer_put_it() {
    let mut bench = chat([
        own("a", json!([ask("one", "Ship it?")])),
        person("p", "Wait"),
    ]);
    answered(&mut bench, "w", "Yes");
    // Nothing was said since the card there, so it takes this one, too.
    answered(&mut bench, "x", "No");
    assert!(!bench.holds("x:wake:0:answer"));
    bench.turns([person("q", "And now")]);
    bench.update().unwrap();
    answered(&mut bench, "y", "Maybe");
    assert!(bench.card("w:wake:0:answer").stub);
    assert_eq!(bench.card("y:wake:0:answer").answers[0].1, "Yes");
}

#[test]
fn a_card_is_found_by_its_words_until_its_id_is_known() {
    // The newest with these words takes the answer.
    let mut bench = chat([
        own("a", json!([ask("one", "Ship it?")])),
        own("b", json!([ask("two", "Ship it?")])),
    ]);
    answered(&mut bench, "w", "Yes");
    assert!(bench.card("a:one:c3").answers.is_empty());
    assert_eq!(bench.card("b:two:c3").answers[0].1, "Yes");
    // The record says that it was the first one's. The other card stands
    // between, so the answer has a place of its own.
    let first = (Standing::Checking, Some("ask_1".into()));
    bench.chat.app.asks.insert("key-one".into(), first);
    bench.heard(Kind::Standing, &["key-one"]).unwrap();
    assert!(bench.card("a:one:c3").stub);
    assert!(bench.card("b:two:c3").answers.is_empty());
    assert!(bench.holds("w:wake:0:answer"));
}

#[test]
fn a_card_on_an_older_page_takes_an_answer_that_is_there_already() {
    let mut bench = Bench::new(Chat::new());
    answered(&mut bench, "w", "Yes");
    assert!(bench.holds("w:wake:0:answer"), "no card yet, so its own");
    let first = (Standing::Checking, Some("ask_1".into()));
    bench.chat.app.asks.insert("key-one".into(), first);
    bench.older([own("a", json!([ask("one", "Ship it?")]))]);
    assert_eq!(bench.update().unwrap().messages, 1);
    assert!(!bench.holds("w:wake:0:answer"));
    assert_eq!(bench.card("a:one:c3").answers[0].1, "Yes");
}

// The first answer's card moves to where it arrived, because an older page
// brings words before it. There it stands between the other ask and its
// answer, so that answer needs a place of its own, too.
#[test]
fn one_asks_card_can_part_another_from_its_answer() {
    let mut bench = chat([own("b", json!([ask("two", "Which one?")]))]);
    bench.wakes("w", vec![answer("ask_1", "Ship it?", "Yes")]);
    bench.wakes("x", vec![answer("ask_2", "Which one?", "Both")]);
    assert!(bench.holds("x:wake:0:answer"));
    // With its own card right above, the first answer shows nothing.
    let mut page = served(&[]);
    page.messages = bench.chat.held.messages.clone();
    page.messages[0] = own(
        "b",
        json!([ask("two", "Which one?"), ask("one", "Ship it?")]),
    );
    bench.chat.held.apply_alone(Update::Page(page));
    bench.update().unwrap();
    assert!(!bench.holds("w:wake:0:answer"));
    assert!(
        bench.holds("x:wake:0:answer"),
        "the other card stands between"
    );
}

#[test]
fn an_added_entry_points_to_the_card_above_it() {
    let added = json!({"type": "tool", "tool": "ask", "callId": "two", "callKey": "key-two",
        "input": {"action": "append", "id": "ask_1", "text": "One more thing"},
        "startedAtMs": 1, "finishedAtMs": 2});
    let mut bench = chat([own("b", json!([added]))]);
    let earlier = |bench: &Bench| match bench.item("b:two:c3") {
        Item::AskReply(AskReplyCard { earlier, .. }) => earlier.map(|(question, _)| question),
        item => panic!("no added entry: {item:?}"),
    };
    assert_eq!(earlier(&bench), None);
    let open = (Standing::Open, Some("ask_1".into()));
    bench.chat.app.asks.insert("key-one".into(), open);
    bench.older([own("a", json!([ask("one", "Ship it?")]))]);
    assert_eq!(bench.update().unwrap().messages, 1);
    assert_eq!(earlier(&bench).as_deref(), Some("Ship it?"));
}

#[test]
fn a_call_with_no_end_runs_only_in_the_newest_message() {
    let mut bench = chat([own("a", json!([read("one", false)]))]);
    let runs = |bench: &Bench, id: &str| match &bench.making.parts().get(id).unwrap().what {
        Thing::Entry(entry) => {
            matches!(&**entry, Entry::Call(call) if call.doing.is_some())
        }
        Thing::Item(_) => false,
    };
    assert!(!runs(&bench, "a:one:c3"));
    bench.chat.live = true;
    assert_eq!(bench.update().unwrap().messages, 1);
    assert!(runs(&bench, "a:one:c3"));
    // A newer message takes over. One whose calls all ended isn't asked.
    let touched = bench.says("b", json!([read("two", true)]));
    assert_eq!(touched.messages, 2);
    assert!(!runs(&bench, "a:one:c3"));
    assert_eq!(bench.says("c", json!([read("three", true)])).messages, 1);
}

fn passage(order: u64, words: &str) -> Block {
    let mut block = Block::passage(order, BlockKind::Text, words);
    block.reply_method = ReplyMethod::Text;
    block
}

fn call_block(order: u64, call: &str) -> Block {
    let mut block = Block::passage(order, BlockKind::Tool, "");
    block.call_id = Some(call.into());
    block.tool = Some("read".into());
    block
}

impl Bench {
    fn writes(&mut self, id: &str, blocks: Vec<Block>) -> Touched {
        self.chat.held.live = Some(Live::of_blocks(id, blocks, false));
        self.chat.live = true;
        self.update().unwrap()
    }
}

#[test]
fn the_last_words_may_go_on_while_the_alfonso_works() {
    let mut bench = chat([person("p", "Go")]);
    let goes_on = |bench: &Bench, id: &str| matches!(bench.item(id), Item::Reply(_));
    bench.writes("r", vec![passage(0, "I look")]);
    assert!(goes_on(&bench, "r:o0"));
    // A call comes after them, and then more words.
    let blocks = || vec![passage(0, "I look"), call_block(2, "c")];
    let touched = bench.writes("r", blocks());
    assert_eq!((touched.messages, touched.blocks), (0, 1));
    assert!(!goes_on(&bench, "r:o0"));
    let mut more = blocks();
    more.push(passage(4, "It is"));
    bench.writes("r", more);
    assert!(goes_on(&bench, "r:o4") && !goes_on(&bench, "r:o0"));
    // A message of the person's that waits to be read stands behind them.
    bench.turns([person("q", "Also this")]);
    let mut more = blocks();
    more.push(passage(4, "It is"));
    bench.writes("r", more);
    assert!(goes_on(&bench, "r:o4"), "a reply not stored yet comes last");
    // The turn ends.
    bench.chat.live = false;
    let touched = bench.update().unwrap();
    assert!(!goes_on(&bench, "r:o4"));
    assert_eq!(touched.messages, 0);
}

// The reply is stored whole while its words are still being shown: the parts
// before those words come from the message, and the words from the stream. It
// calls twice under one id, so the calls' rows are named by their place, since
// the id would name two of them.
#[test]
fn a_reply_that_gives_way_in_the_middle_keeps_two_calls_with_one_id_apart() {
    let mut bench = chat([person("p", "Go")]);
    let words = "Then I look once more, to be sure of it";
    let blocks = || {
        vec![
            passage(0, "I look"),
            call_block(2, "c"),
            passage(4, words),
            call_block(6, "c"),
        ]
    };
    let mut reveal = Reveal::new("r");
    let mut now = Instant::now();
    let live = Live::of_blocks("r", blocks()[..3].to_vec(), false);
    while !(1..words.len()).contains(&reveal.shown(&live.blocks[2])) {
        reveal.observe(&live, None, now);
        reveal.step(&live, now);
        now += Duration::from_millis(30);
    }
    bench.chat.reveal = Some(reveal);
    bench.writes("r", blocks()[..3].to_vec());
    assert!(bench.holds("r:c:c1"), "one call has the id alone");

    let call = |order: u64| {
        let mut call = read("c", true);
        call["order"] = json!(order);
        call
    };
    let text = |order: u64, words: &str| json!({"type": "text", "text": words, "order": order});
    let parts = json!([text(0, "I look"), call(2), text(4, words), call(6)]);
    let more = json!({"replyMethod": "text",
        "modelFallback": {"requested": "one", "answered": "other"}});
    bench.turns([message("r", "assistant", parts, more)]);
    bench.update().unwrap();
    let writing = bench.chat.writing();
    let pieces = &writing[0].pieces.list;
    assert!(matches!(
        pieces[..],
        [
            Piece::Stored { .. },
            Piece::Stored { .. },
            Piece::Live { .. }
        ]
    ));
    drop(writing);
    assert!(bench.holds("r:o2") && bench.holds("r:o4") && !bench.holds("r:c:c1"));
    // Another model wrote it. Its note waits for the last words.
    assert!(!bench.holds("r:fallback"));

    // The words have shown, so the message stands alone.
    bench.chat.reveal = None;
    let touched = bench.update().unwrap();
    assert_eq!((touched.messages, touched.blocks), (1, 0));
    let at = |key: &str| bench.making.parts().get(key).unwrap().at;
    assert!(at("r:o2") < at("r:o4") && at("r:o4") < at("r:fallback"));
    assert!(at("r:fallback") < at("r:o6"));
}

// A runner can store a reply under another id than it streamed it under. The rows
// keep their names, so a part in the middle of being read stays that part.
#[test]
fn a_reply_that_takes_its_stored_id_keeps_its_parts() {
    let mut bench = chat([person("p", "Go")]);
    bench.writes("live", vec![passage(0, "I look"), call_block(2, "c")]);
    let places = |bench: &Bench| -> Vec<_> {
        let parts = bench.making.parts().iter();
        parts.map(|part| (part.key.clone(), part.at)).collect()
    };
    let before = places(&bench);
    let id = LiveId {
        live_id: "live".into(),
        message_id: "stored".into(),
    };
    bench.chat.held.apply_alone(Update::LiveIds(vec![id]));
    bench.update().unwrap();
    let parts = json!([{"type": "text", "text": "I look"}, read("c", true)]);
    bench.turns([message(
        "stored",
        "assistant",
        parts,
        json!({"replyMethod": "text"}),
    )]);
    bench.update().unwrap();
    assert_eq!(places(&bench)[0], before[0]);
    assert_eq!(places(&bench)[2], before[2], "the call is where it was");
    let part = bench.making.parts().get("live:c:c1").unwrap();
    assert_eq!(part.origin.as_deref(), Some("stored"));
}

#[test]
fn a_chat_that_is_emptied_or_becomes_another_keeps_no_part() {
    let mut bench = chat([person("p", "Go"), own("a", json!([read("one", true)]))]);
    bench.chat.held.messages.clear();
    let touched = bench.update().unwrap();
    assert_eq!(bench.making.parts().iter().count(), 0);
    assert!(!touched.is_empty());
}

#[test]
fn the_older_conversation_stands_before_the_messages_where_it_shows() {
    let mut bench = chat([person("p", "Go")]);
    let mut page = served(&[]);
    page.messages = vec![person("old", "Hello")];
    bench.chat.held.apply_alone(Update::SimpleOlder(page));
    assert_eq!(bench.update().unwrap().messages, 0);
    bench.chat.conversation = true;
    bench.update().unwrap();
    assert!(bench.holds("old:0"));
    let mut page = served(&[]);
    page.messages = vec![person("older", "Hi")];
    bench.chat.held.apply_alone(Update::SimpleOlder(page));
    assert_eq!(bench.update().unwrap().messages, 1);
    // A full page takes the row over.
    bench.older([person("old", "Hello")]);
    bench.update().unwrap();
    assert!(bench.holds("old:0") && bench.holds("older:0"));
}

// What the person did to a stretch waits while none of its parts is there,
// and counts again when they come back.
#[test]
fn a_choice_waits_for_its_stretch_to_come_back() {
    let mut bench = chat([
        own("a", json!([read("one", true)])),
        own("b", json!([read("two", true)])),
        person("p", "Go"),
    ]);
    let change = ViewChange::Opened {
        key: "run:a:one:c3".into(),
        open: true,
    };
    let view = &mut bench.views[1].view;
    view.set(bench.making.parts(), change);
    let messages = bench.chat.held.messages.clone();
    // First the choice goes along to what is left of the stretch.
    for from in [1, 2, 1] {
        let mut page = served(&[]);
        page.messages = messages[from..].to_vec();
        bench.chat.held.apply_alone(Update::Page(page));
        let making = &mut bench.making;
        let changes = bench.chat.held.take_changes();
        let touched = bench.chat.seen(|seen| making.update(seen, &changes));
        let view = &mut bench.views[1].view;
        view.update(bench.making.parts(), &touched);
        assert_eq!(view.chosen().len(), 1);
    }
    let rows = bench.views[1].view.rows();
    let lines = rows.filter_map(|row| match row.what {
        What::Line { open, .. } => Some((&*row.key, open)),
        _ => None,
    });
    assert_eq!(lines.collect::<Vec<_>>(), [("run:b:two:c3", true)]);
}
