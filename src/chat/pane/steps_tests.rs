//! What a change of the chat costs its pane in a real window, and that the
//! reader's place stays where it is.

use std::collections::HashMap;

use rune::Runtime;

use super::super::items::{Call, Entry, Reasoning, Said, Sign, Trailing, User};
use super::super::levels::Kind;
use super::checked::NAMES_READ;
use super::*;
use crate::screen_tests::kept_rows::List as Counted;
use crate::screen_tests::{rect_of, settle, window_of};
use crate::shown::ShownBy;
use crate::views::Component;

const PANE: u64 = 2;
const VIEW: &str = "chat-2";

fn call(id: &str, done: bool) -> Entry {
    Entry::Call(Call {
        id: id.into(),
        group: Kind::Shell,
        icon: Sign::Terminal,
        title: format!("Command {id}"),
        subtitle: String::new(),
        mono: false,
        cut_middle: false,
        failed: false,
        stamped: false,
        dropped: false,
        not_sent: false,
        trailing: (!done).then_some(Trailing::Running { elapsed: None }),
        body: None,
        preview: None,
        took: String::new(),
        tokens: None,
        at: 1_000,
        end: if done { 9_000 } else { 0 },
        sum: None,
        doing: None,
        resumed: None,
        pinned: None,
    })
}

fn thought(id: &str) -> Entry {
    Entry::Reasoning(Reasoning {
        id: id.into(),
        text: format!("Thinking {id}"),
        dropped: None,
    })
}

fn work(entries: Vec<Entry>) -> Item {
    Item::Work {
        id: format!("w:{}", entries[0].id()),
        entries,
    }
}

fn calls(names: &[&str]) -> Item {
    work(names.iter().map(|name| call(name, true)).collect())
}

fn user(id: &str, text: &str) -> Item {
    Item::User(User {
        id: id.into(),
        text: text.into(),
        quote: None,
        about: None,
        photos: 0,
        files: Vec::new(),
        sending: None,
        time: String::new(),
    })
}

fn reply(id: &str, text: &str) -> Item {
    Item::Reply(Said {
        id: id.into(),
        markdown: text.into(),
        rich: None,
        quote: None,
        about: None,
        time: String::new(),
    })
}

/// `rows` rows at the level that shows everything: a question, a block of
/// four calls and an answer, again and again.
fn conversation(rows: usize) -> Vec<Item> {
    (0..rows.div_ceil(6))
        .flat_map(|n| {
            let names: Vec<String> = (0..4).map(|call| format!("c{n}-{call}")).collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            [
                user(&format!("u{n}"), "Go on."),
                calls(&names),
                reply(&format!("r{n}"), "Done."),
            ]
        })
        .collect()
}

/// A window with one pane that shows a chat.
struct Window {
    rt: Runtime<App>,
    agent: String,
    messages: usize,
}

/// What a change cost, by count and never by time.
#[derive(Debug, PartialEq, Eq)]
struct Cost {
    /// Rows built, and not the ones Rune builds again only to compare.
    built: usize,
    /// Names of rows the list read.
    names: usize,
    /// How often the keyboard's stops were made.
    stops: usize,
}

impl Window {
    fn new(items: Vec<Item>, level: Level, live: bool) -> Self {
        let mut rt = window_of((838., 900.));
        let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
        rt.update(|s, tx| {
            s.windows.get_mut(tx.window_key()).gate.look_only();
            s.show_pane_alone(agent.clone(), Component::Chat);
            let chat = Chat::new(items, live, "1 m".into(), level);
            s.chats.insert(agent.clone(), chat);
        });
        settle(&mut rt, 12);
        Self {
            rt,
            agent,
            messages: 1,
        }
    }

    /// Hands the chat over as the data layer does.
    fn give(&mut self, items: Vec<Item>, live: bool) {
        self.messages += 1;
        let made = Made {
            mark: self.messages as u64,
            messages: self.messages,
            simple_reads: 0,
            says: false,
        };
        let agent = &self.agent;
        self.rt.update(|s, _| {
            ShownBy::apply_key(&mut s.chats, agent, |store| {
                let chat = store.get_mut(agent).unwrap();
                chat.replace(items, live, "1 m".into(), made);
                true
            });
        });
        settle(&mut self.rt, 4);
    }

    fn chat(&self) -> &Chat {
        &self.rt.state.chats[&self.agent]
    }

    fn cost(&mut self, change: impl FnOnce(&mut Self)) -> Cost {
        let now = |window: &Self| Cost {
            built: Counted::Chat.count(),
            names: NAMES_READ.get(),
            stops: window.chat().ring.made(),
        };
        settle(&mut self.rt, 8);
        let before = now(self);
        change(self);
        let after = now(self);
        Cost {
            built: after.built - before.built,
            names: after.names - before.names,
            stops: after.stops - before.stops,
        }
    }

    /// Where the row with this name is, in its viewport.
    fn top(&self, name: &str) -> f32 {
        let [_, view, ..] = rect_of(&self.rt, VIEW).unwrap();
        let [_, top, ..] = rect_of(&self.rt, name).unwrap_or_else(|| panic!("{name} isn't built"));
        top - view
    }
}

#[test]
fn one_more_word_builds_its_row_alone_however_long_the_chat_is() {
    for rows in [100, 10_000] {
        let with = |words: &str| {
            let mut items = conversation(rows);
            items.push(reply("written", words));
            items
        };
        let mut window = Window::new(with("One"), Level::Everything, true);
        let cost = window.cost(|window| window.give(with("One more"), true));
        println!("a word, {rows} rows: {cost:?}");
        let alone = Cost {
            built: 1,
            names: 0,
            stops: 0,
        };
        assert_eq!(cost, alone, "in {rows} rows");
        // The keyboard on the reply costs no more.
        window.rt.update(|s, tx| {
            let agent = window.agent.clone();
            s.pick_chat_ring(tx.window_key(), PANE, &agent, Some("said-written".into()));
        });
        let own = |window: &Window| {
            let state = &window.rt.state;
            let reader = state.chat_reader(crate::state::FIRST, PANE, &window.agent);
            (
                reader.unwrap().ringed().map(str::to_owned),
                reader.unwrap().ring.made(),
            )
        };
        settle(&mut window.rt, 4);
        let before = own(&window);
        assert_eq!(before.0.as_deref(), Some("said-written"));
        let cost = window.cost(|window| window.give(with("One more word"), true));
        println!("a word with the ring on it, {rows} rows: {cost:?}");
        assert_eq!(cost, alone, "in {rows} rows");
        assert_eq!(own(&window), before);
    }
}

#[test]
fn a_new_row_builds_itself_and_the_one_it_joins() {
    for rows in [100, 10_000] {
        let with = |names: &[&str]| {
            let mut items = conversation(rows);
            items.push(user("asks", "And now?"));
            items.push(calls(names));
            items
        };
        let mut window = Window::new(with(&["a", "b"]), Level::Everything, true);
        let cost = window.cost(|window| window.give(with(&["a", "b", "c"]), true));
        println!("a new call, {rows} rows: {cost:?}");
        assert_eq!((cost.built, cost.stops), (2, 0), "in {rows} rows");
        assert_eq!(cost.names, window.chat().list.len(), "each name once");
    }
}

#[test]
fn a_call_that_ends_in_an_open_block_of_400_builds_itself_and_the_line() {
    for rows in [100, 10_000] {
        let with = |ended: bool| {
            let mut items = conversation(rows);
            items.push(user("asks", "Do it all."));
            let entries = (0..400).map(|n| call(&format!("x{n}"), n < 399 || ended));
            items.push(work(entries.collect()));
            items
        };
        let mut window = Window::new(with(false), Level::Work, true);
        // Scroll up, so that the line and the call aren't both in sight:
        // what isn't near sight is built when it comes there.
        let cost = window.cost(|window| window.give(with(true), true));
        println!("a call that ends, {rows} rows: {cost:?}");
        assert!(cost.built <= 2, "in {rows} rows: {cost:?}");
        assert_eq!((cost.names, cost.stops), (0, 0), "in {rows} rows");
        let near: Vec<&str> = window
            .chat()
            .drawn_rows()
            .map(|row| &*row.key)
            .filter(|key| rect_of(&window.rt, key).is_some())
            .collect();
        assert!(near.contains(&"x399"), "{near:?}");
    }
    // Few enough calls that the line is in sight, too.
    let with = |ended: bool| {
        vec![
            user("asks", "Do it."),
            work(
                (0..5)
                    .map(|n| {
                        let mut entry = call(&format!("x{n}"), n < 4 || ended);
                        if let Entry::Call(call) = &mut entry {
                            call.failed = n == 4 && ended;
                        }
                        entry
                    })
                    .collect(),
            ),
        ]
    };
    let mut window = Window::new(with(false), Level::Work, true);
    let cost = window.cost(|window| window.give(with(true), true));
    assert_eq!(cost.built, 2, "the call, and the line that says it failed");
}

#[test]
fn opening_a_piece_of_thinking_builds_its_row_alone() {
    let mut items = conversation(60);
    items.push(work(vec![call("a", true), thought("t"), call("b", true)]));
    let mut window = Window::new(items, Level::Work, false);
    let cost = window.cost(|window| {
        window.rt.update(|s, tx| {
            let agent = window.agent.clone();
            s.chat_toggle_thinking(tx.window_key(), PANE, &agent, "t");
        });
        settle(&mut window.rt, 4);
    });
    assert_eq!((cost.built, cost.names, cost.stops), (1, 0, 0));
}

/// Only the line at the chat's end reads how long the turn has run.
#[test]
fn a_minute_that_passes_builds_the_working_line_alone() {
    let mut window = Window::new(conversation(60), Level::Everything, true);
    let cost = window.cost(|window| {
        let agent = window.agent.clone();
        window.rt.update(|s, _| {
            let chat = ShownBy::quiet(&mut s.chats).get_mut(&agent).unwrap();
            chat.set_elapsed("2 m".into());
        });
        settle(&mut window.rt, 4);
    });
    assert_eq!((cost.built, cost.names, cost.stops), (1, 0, 0));
    let drawn = |text: &str| crate::screen_tests::top_of(&window.rt, text).is_some();
    assert!(drawn("2 m") && !drawn("1 m"));
}

#[test]
fn the_row_the_person_reads_stays_in_its_place() {
    // At this level each stretch is a line, and they are taller than one
    // screen together.
    let old = |extra: &[Item], first: &[&str], last: &str| {
        let mut items = extra.to_vec();
        items.push(calls(first));
        for n in 0..40 {
            items.push(user(&format!("u{n}"), &format!("Question {n}")));
            items.push(calls(&[&format!("c{n}")]));
        }
        items.push(reply("written", last));
        items
    };
    let mut window = Window::new(old(&[], &["m", "n"], "One"), Level::Activity, true);
    for name in ["u20", "run:c20", "run:m"] {
        window
            .rt
            .update(|_, tx| tx.scroll_key_to(format!("rows-{PANE}/{name}"), 0.));
        settle(&mut window.rt, 8);
        let at = window.top(name);
        let words = "One ".repeat(60);
        // The reply grows below; the stretch above gets more calls before
        // its first one, so its key changes; and a page comes before it.
        let page = [user("before", "Earlier"), reply("answer", "An answer")];
        for (what, items) in [
            ("the reply", old(&[], &["m", "n"], &words)),
            ("the stretch", old(&[], &["k", "l", "m", "n"], &words)),
            ("the page", old(&page, &["j", "k", "l", "m", "n"], &words)),
            ("back", old(&[], &["m", "n"], "One")),
        ] {
            window.give(items, true);
            assert_eq!(window.top(name), at, "{name} moved with {what}");
        }
    }
    let line = window.chat().list.row("run:m").unwrap();
    assert_eq!(&*line.name, "run:m");
}

/// The letters a drag selects, from inside a block of calls and across it,
/// are the ones it selected while the block was one row of the list.
#[test]
fn a_selection_over_several_calls_copies_their_words() {
    let items = vec![
        user("asks", "Do it."),
        reply("first", "Before the calls."),
        work(vec![
            call("a", true),
            thought("one"),
            call("b", true),
            thought("two"),
        ]),
        reply("last", "After the calls."),
    ];
    let mut window = Window::new(items, Level::Everything, false);
    let rt = &mut window.rt;
    let words = |rt: &Runtime<App>, text: &str| {
        let elements = rt.elements();
        let found = elements.iter().find(|e| e.text.as_deref() == Some(text));
        found.unwrap_or_else(|| panic!("no {text}")).rect
    };
    for (from, to, selected) in [
        ("Before the calls.", "After the calls.", "Before the calls."),
        ("Thinking one", "Thinking two", "Thinking one"),
        ("Thinking two", "Thinking one", "Thinking two"),
    ] {
        let [x, y, _, h] = words(rt, from);
        let [_, end, ..] = words(rt, to);
        let start = if end > y { x + 1. } else { x + 300. };
        rt.pointer_move(start, y + h / 2.);
        rt.pointer_down(start, y + h / 2.);
        for step in 1..=20 {
            rt.pointer_move(start, y + h / 2. + (end - y) * step as f32 / 20.);
            rt.frame(1. / 60.);
        }
        rt.pointer_up(start, end + h / 2.);
        rt.frame(0.);
        let copied = rt.selected_text().unwrap_or_default();
        println!("selected: {copied:?}");
        assert_eq!(copied, selected, "from {from}");
        rt.update(|_, tx| tx.clear_text_selection());
        rt.frame(1.);
    }
}

// The rows are made of the parts and nothing else, so two panes on one chat
// that take its changes at different times end with the same ones.
#[test]
fn a_pane_that_missed_changes_takes_them_together() {
    let words = |n: usize| {
        let mut items = conversation(30);
        items.push(reply("written", &"word ".repeat(n)));
        items
    };
    let level = Level::Work;
    let detail = ResolvedDetail {
        level,
        ..ResolvedDetail::default()
    };
    let mut chat = Chat::new(words(1), true, String::new(), level);
    let mut pane = PaneChat::new("a".into(), detail, level.view());
    pane.sync(&chat, detail, level.view());
    for missed in [1, 5, 40] {
        let look = pane.look;
        for n in 0..missed {
            let made = Made {
                mark: 1,
                messages: 1,
                simple_reads: 0,
                says: false,
            };
            chat.replace(words(missed * 100 + n), true, String::new(), made);
        }
        // The sync holds the rows to the ones made from the top.
        assert!(pane.sync(&chat, detail, level.view()).pane);
        assert_eq!(pane.look != look, missed > 32, "{missed} missed");
    }
    let nothing = pane.sync(&chat, detail, level.view());
    assert_eq!(nothing, Synced::default());
}

#[test]
fn another_chat_under_the_same_subject_shows_its_own_rows_and_keeps_the_choices() {
    let level = Level::Activity;
    let detail = ResolvedDetail {
        level,
        ..ResolvedDetail::default()
    };
    let items = |words: &str| vec![calls(&["a"]), reply("r", words)];
    let chat = |words: &str| Chat::new(items(words), false, String::new(), level);
    let mut pane = PaneChat::new("a".into(), detail, level.view());
    let choice = FoldChoice {
        message: "m".into(),
        open: Some(true),
    };
    pane.restore_folds(&HashMap::from([("run:a".to_owned(), choice)]));
    // The numbers of the two chats' changes are the same.
    for words in ["One", "Two"] {
        pane.sync(&chat(words), detail, level.view());
        assert_eq!(pane.stretch_open("run:a"), Some(true), "{words}");
    }
}
