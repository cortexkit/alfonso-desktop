//! The rules that look at more than one entry, on made-up content.

use super::*;

fn stood_in(id: &str, at: u32, text: &str) -> Entry {
    let mut said = reply(id, at, text);
    let models = json!({"requested": "a/first", "answered": "b/second"});
    let step = json!({"modelFallback": models});
    said.content.insert("step".into(), step);
    said
}

fn keys(bench: &Bench) -> Vec<String> {
    let parts = bench.making.parts().iter();
    parts.map(|part| part.key.to_string()).collect()
}

#[test]
fn that_another_model_answered_stands_once_under_the_last_words_of_a_step() {
    let mut bench = Bench::of(vec![person("p", 1, "Why?"), stood_in("m#0", 2, "So.")]);
    assert_eq!(
        keys(&bench),
        ["p:person", "m#0:passage", "m#0:passage:fallback"]
    );

    let looks = call("m#1", 3, "read", json!({"filePath": "/a.rs"}));
    bench.notice(vec![looks, stood_in("m#2", 4, "And so.")]);
    let after = [
        "p:person",
        "m#0:passage",
        "m#1:call",
        "m#2:passage",
        "m#2:passage:fallback",
    ];
    assert_eq!(keys(&bench), after);
    let Item::Line(line) = bench.item("m#2:passage:fallback") else {
        panic!("the note is a line");
    };
    assert_eq!(line.tone, LineTone::Model);
    assert!(line.text.contains("b/second"), "{}", line.text);

    // Another stored message has a note of its own.
    bench.notice(vec![stood_in("n#0", 5, "More.")]);
    let after = [
        "m#2:passage:fallback",
        "n#0:passage",
        "n#0:passage:fallback",
    ];
    assert_eq!(keys(&bench)[4..], after);

    // The last words are taken back, and the note stands under the first.
    bench.takes_back("m#2");
    let after = [
        "p:person",
        "m#0:passage",
        "m#0:passage:fallback",
        "m#1:call",
    ];
    assert_eq!(keys(&bench)[..4], after);
}

#[test]
fn a_waiting_message_stands_last_and_gets_its_place_once() {
    let mut bench = Bench::of(vec![person("p", 1, "Hello"), waiting("w", "And this")]);
    bench.notice(vec![reply("r", 2, "Hello!")]);
    assert_eq!(keys(&bench), ["p:person", "r:passage", "w:person"]);
    let Item::User(user) = bench.item("w:person") else {
        panic!("the person's words");
    };
    let sending = user.sending.expect("it waits");
    assert_eq!(sending.text, "Queued: sends when Alma finishes this turn");

    bench.notice(vec![person("w", 3, "And this"), reply("s", 4, "Yes.")]);
    let after = ["p:person", "r:passage", "w:person", "s:passage"];
    assert_eq!(keys(&bench), after);
    assert!(matches!(bench.item("w:person"), Item::User(user) if user.sending.is_none()));
}

/// A second attempt at a reply has other things under the same ids.
#[test]
fn another_kind_under_an_id_is_another_row() {
    let mut bench = Bench::of(vec![person("p", 1, "Go"), reply("m#0", 2, "First.")]);
    bench.notice(vec![call("m#0", 2, "read", json!({"filePath": "/a"}))]);
    assert_eq!(keys(&bench), ["p:person", "m#0:call"]);
}

/// What a run was told, or a step that only closed its turn.
fn quiet(at: u32) -> Entry {
    let id = format!("q{at}");
    match at % 4 {
        1 => entry(&id, Kind::Instructions, at, json!({"text": "Be brief."})),
        _ => entry(
            &id,
            Kind::Closing,
            at,
            json!({"step": {"completedAtMs": NOON}}),
        ),
    }
}

/// No row, no gap, and no fold that ends at it: at every level the rows are
/// those of the chat without it, wherever it stands and whenever it comes.
#[test]
fn what_a_chat_draws_nothing_for_changes_no_row() {
    let read = |id: &str, at| call(id, at, "read", json!({"filePath": "/a.rs"}));
    let chat = || {
        vec![
            person("p", 2, "Look"),
            entry("t", Kind::Thinking, 4, json!({"text": "Hm."})),
            read("a", 6),
            read("b", 8),
            entry("c", Kind::Passage, 10, json!({"text": "Between calls."})),
            read("d", 12),
            say("s", 14, "Here.", Some(("p", "Look"))),
            read("e", 16),
            stood_in("m#0", 18, "Done."),
            person("o", 20, "Thanks"),
        ]
    };
    let without = Bench::of(chat());
    let quiet = || (1..=21).step_by(2).map(quiet);
    // All at once, and into a chat that is already drawn, from either end.
    let whole = Bench::of(chat().into_iter().chain(quiet()).collect());
    let mut down = Bench::of(chat());
    for one in quiet() {
        assert_eq!(down.notice(vec![one]).parts(), 0);
    }
    let mut up = Bench::of(chat());
    for one in quiet().collect::<Vec<_>>().into_iter().rev() {
        assert_eq!(up.notice(vec![one]).parts(), 0);
    }
    for bench in [&whole, &down, &up] {
        same("parts", &parts(&bench.making), &parts(&without.making));
        for (at, level) in Level::ALL.into_iter().enumerate() {
            same(level.name(), &bench.lists[at], &without.lists[at]);
        }
    }
    // A step is attempted again, and this time it only closes its turn.
    down.notice(vec![entry("e", Kind::Closing, 16, json!({}))]);
    let fewer = chat().into_iter().filter(|entry| entry.id != "e");
    let fewer = Bench::of(fewer.collect());
    same("parts", &parts(&down.making), &parts(&fewer.making));
}

/// Which cards of an ask stand in full, by their entry.
fn cards(bench: &Bench) -> Vec<(String, bool)> {
    let things = bench.things().into_iter();
    let cards = things.filter_map(|thing| match thing {
        Thing::Item(item) => match &*item {
            Item::Ask(card) => Some((card.id.clone(), !card.stub)),
            _ => None,
        },
        Thing::Entry(_) => None,
    });
    cards.collect()
}

#[test]
fn an_asks_card_stands_in_full_once_where_the_newest_of_it_happened() {
    let asks = || call("c", 1, "ask", json!({"question": "Ship it?"}));
    let more = json!({"action": "append", "id": "ask_1", "text": "It is green."});
    let mut bench = Bench::of(vec![asks(), call("d", 2, "ask", more)]);
    let earlier = |bench: &Bench| match bench.item("d:call") {
        Item::AskReply(added) => added.earlier.map(|(_, opens)| opens.ask),
        item => panic!("{item:?}"),
    };
    assert_eq!(cards(&bench), [("c:call".into(), true)]);
    assert_eq!(earlier(&bench), None, "the ask of the call isn't known yet");

    bench.app.asks.insert("ask_1".into(), Standing::Open);
    let filed = json!({"action": "create", "askId": "ask_1"});
    bench.notice(vec![with_record(asks(), filed)]);
    assert_eq!(
        cards(&bench),
        [("c:call".into(), true)],
        "adding to it moves no card"
    );
    assert_eq!(earlier(&bench).as_deref(), Some("ask_1"));

    bench.notice(vec![answered("a", 3, "ask_1", "Yes")]);
    let after = [("c:call".into(), false), ("a:askAnswer".into(), true)];
    assert_eq!(cards(&bench), after);
    let Item::Ask(asked) = bench.item("c:call") else {
        panic!("a card");
    };
    assert_eq!((asked.open, asked.answers.len()), (Some(false), 0));

    // A later answer takes the full card, and gives it back.
    bench.notice(vec![answered("b", 4, "ask_1", "And no")]);
    let full: Vec<bool> = cards(&bench).into_iter().map(|(_, full)| full).collect();
    assert_eq!(full, [false, false, true]);
    bench.takes_back("b");
    assert_eq!(cards(&bench), after);
    // Another ask has a card of its own.
    bench.notice(vec![answered("e", 5, "ask_2", "Fine")]);
    assert_eq!(cards(&bench).last(), Some(&("e:askAnswer".into(), true)));
}

/// The message that brings the answers to several questions only counts
/// them. The ask itself has them.
#[test]
fn the_answers_the_ask_itself_has_go_to_the_card_in_full() {
    use crate::ask_calls::{Closing, Ended};
    let asks = json!({"title": "Two things", "questions": [1, 2]});
    let filed = json!({"action": "create", "askId": "ask_1"});
    let asks = with_record(call("c", 1, "ask", asks), filed);
    let mut answer = answered("a", 2, "ask_1", "");
    let refs = &mut answer.content["wake"]["items"][0]["refs"];
    refs["answer"] = json!({"form": {"answered": 2, "total": 2}});
    let mut bench = Bench::of(vec![asks, answer]);
    let said = |bench: &Bench| match bench.item("a:askAnswer") {
        Item::Ask(card) => (card.answers, card.count),
        item => panic!("{item:?}"),
    };
    let counted = vec![(None, "Answered 2 of 2 questions".to_owned())];
    let count = Some("2 questions".to_owned());
    assert_eq!(said(&bench), (counted, count), "as the card above says");
    let ended = Standing::Ended(Ended::Closed {
        closing: Closing::Answered {
            at: NOON,
            delivered: true,
        },
        answer: Some("- One? [one]: Yes (answered)".into()),
        options: Vec::new(),
        form: true,
    });
    bench.app.asks.insert("ask_1".into(), ended);
    bench.heard(About::Standing, &["ask_1"]);
    let whole = vec![(Some("One?".to_owned()), "Yes".to_owned())];
    assert_eq!(said(&bench), (whole, Some("2 questions".into())));
}

#[test]
fn a_quote_shows_only_where_it_says_something() {
    let quote = |bench: &Bench, id: &str| match bench.item(&format!("{id}:say")) {
        Item::Said(said) => said.quote,
        item => panic!("{item:?}"),
    };
    let first = say("r", 2, "Yes.", Some(("p", "Is it?")));
    let mut bench = Bench::of(vec![person("p", 1, "Is it? And is that?"), first]);
    assert_eq!(quote(&bench, "r"), None, "the one answer right under it");

    // A second answer to the same message: both say what they answer.
    bench.notice(vec![say("s", 4, "No.", Some(("p", "is that?")))]);
    assert_eq!(quote(&bench, "r").as_deref(), Some("Is it?"));
    assert_eq!(quote(&bench, "s").as_deref(), Some("is that?"));
    bench.takes_back("s");
    assert_eq!(quote(&bench, "r"), None);

    // Other words of the person's come between.
    bench.notice(vec![say("t", 5, "Yes.", Some(("p", "Is it?")))]);
    bench.takes_back("r");
    assert_eq!(quote(&bench, "t"), None);
    bench.notice(vec![person("q", 3, "Hello?")]);
    assert_eq!(quote(&bench, "t").as_deref(), Some("Is it?"));
    bench.takes_back("q");
    assert_eq!(quote(&bench, "t"), None);
}

/// What the row of a call says beside its title.
fn beside(bench: &Bench, id: &str) -> (String, String) {
    let part = bench.making.parts().get(&key(id, Kind::Call));
    match part.map(|part| &part.what) {
        Some(Thing::Entry(entry)) => match &**entry {
            items::Entry::Call(call) => (call.title.clone(), call.subtitle.clone()),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_call_about_a_command_in_the_background_is_named_after_it() {
    let about = |id: &str, at, tool: &str| call(id, at, tool, json!({"taskId": "bash-2f9"}));
    let wait = in_state(about("wait", 3, "bash_watch"), State::Running);
    let mut bench = Bench::of(vec![person("p", 1, "Test it"), wait]);
    let title = "Wait for a background command";
    let says = |name: &str| (title.to_owned(), name.to_owned());
    assert_eq!(
        beside(&bench, "wait"),
        says("bash-2f9"),
        "nobody named it yet"
    );

    // The call that began it comes with an older part of the chat. The row
    // changes where it stands.
    let before = keys(&bench);
    let begun = in_background("begun", 2, "bash-2f9", "Running the eleven tests");
    let touched = bench.notice(vec![begun]);
    assert_eq!(beside(&bench, "wait"), says("Running the eleven tests"));
    assert_eq!(touched.messages, 1, "the wait isn't made again for it");
    let after = keys(&bench);
    assert_eq!([&before[..1], &before[1..]], [&after[..1], &after[2..]]);

    // Every tool that takes the task's id is named so, and stays so after its end.
    let others = [
        "bash_status",
        "bash_kill",
        "bash_write",
        "mcp__aft__bash_watch",
    ];
    for (at, tool) in (4..).zip(others) {
        bench.notice(vec![about(tool, at, tool)]);
        assert_eq!(beside(&bench, tool).1, "Running the eleven tests", "{tool}");
    }
    bench.notice(vec![about("wait", 3, "bash_watch")]);
    assert_eq!(beside(&bench, "wait"), says("Running the eleven tests"));

    // Another command's task keeps its id, and so does one without a name.
    let other = call("other", 9, "bash_watch", json!({"taskId": "bash-7c1"}));
    let unnamed = in_background("unnamed", 8, "bash-7c1", "");
    bench.notice(vec![unnamed, other]);
    assert_eq!(beside(&bench, "other"), says("bash-7c1"));

    // Without the call that began it, the id is all there is.
    bench.takes_back("begun");
    assert_eq!(beside(&bench, "wait"), says("bash-2f9"));

    bench.notice(vec![in_background(
        "begun",
        2,
        "bash-2f9",
        "Running the tests",
    )]);
    assert_eq!(beside(&bench, "wait"), says("Running the tests"));
    bench.setting.names_commands = false;
    bench.set();
    assert_eq!(
        beside(&bench, "wait"),
        says("bash-2f9"),
        "the app doesn't say it yet"
    );
}
