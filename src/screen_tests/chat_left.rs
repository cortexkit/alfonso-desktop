//! Leaving a chat and coming back changes nothing in it. The chat is read
//! through a recorder standing in for the daemon on this computer, which
//! counts every page read and every watch the app asks for.

use alfonso_core::wire::transcript::Key as ChatKey;
use rune::Runtime;
use serde_json::{Value, json};

use super::chat_area;
use super::paired_reads::{Paired, window_with_recorder};
use crate::chat::levels::Level;
use crate::state::App;
use crate::views::Component;

const PAGE: &str = "session.transcript_page";
const WATCH: &str = "session.chat_watch";
const READ: &str = "session.chat_read";

const ASKED: &str = "Is the test machine ready?";
const FIRST: &str = "I will look at the machine first.";
const SECOND: &str = "It answers, so I read its log now.";
const MEANWHILE: &str = "The log ends with a clean start.";

/// A step of one passage, which is being written. A word shows once something
/// follows it, so a space does.
fn step(message: &str, words: &str) -> Value {
    json!({"messageId": message, "role": "assistant", "replyMethod": "text",
        "parts": [{"type": "text", "text": format!("{words} ")}]})
}

/// The design sample's focused Alfonso alone in a chat pane, read from the
/// recorder.
fn window() -> (Paired, ChatKey) {
    let mut w = window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), Component::Chat);
        s.chats.remove(agent);
        s.chat_pick(crate::state::FIRST, agent, Level::Everything);
        let page = json!({"result": {"version": "history:1", "activity": "busy", "messages": [
            {"messageId": "m1", "ordinal": 1, "role": "user",
                "parts": [{"type": "text", "text": ASKED}]},
        ]}});
        here.reply(PAGE, page.to_string());
    });
    let key = w.rt.state.data.chat_of(&w.agent).unwrap();
    let here = w.here.clone();
    w.until("the chat and its watch", |rt| {
        words(rt) == [ASKED] && here.watching_method(WATCH)
    });
    (w, key)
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

/// How often the chat's watch was opened and more of the chat was read.
fn reads(w: &Paired, key: &ChatKey) -> [usize; 2] {
    let asked = w.here.asked();
    [WATCH, READ].map(|method| {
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
    come_back_at(w, Level::Everything);
}

fn come_back_at(w: &mut Paired, level: Level) {
    let agent = w.agent.clone();
    w.rt.update(|s, _| {
        s.show_pane_alone(agent.clone(), Component::Chat);
        // This makes a new pane, which would fold the unfinished steps away. A
        // page that the person comes back to still has its pane's level.
        s.chat_pick(crate::state::FIRST, &agent, level);
    });
    // Two frames build the pane and place its rows. Nothing here waits for
    // an answer: what the chat held has to be there without one.
    w.rt.frame(0.);
    w.rt.frame(0.);
}

/// A step that has ended is stored a little later. A chat the person goes away
/// from and comes back to shows it all the same, however often they do it, and
/// isn't read again for that.
#[test]
fn a_step_not_stored_yet_is_there_after_every_visit_elsewhere() {
    let (mut w, key) = window();
    for (message, words) in [("m2", FIRST), ("m3", SECOND)] {
        w.here
            .chat_goes_on(&key.1, |chat| chat.writes(&step(message, words)));
    }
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
    let (mut w, key) = window();
    let says = |w: &Paired, message: &str, words: &str| {
        w.here
            .chat_goes_on(&key.1, |chat| chat.writes(&step(message, words)));
    };
    says(&w, "m2", FIRST);
    w.until("the first step", |rt| words(rt) == [ASKED, FIRST]);
    let before = reads(&w, &key);
    leave(&mut w);
    says(&w, "m3", MEANWHILE);
    w.until("the words taken out of sight", |rt| {
        let chat = rt.state.data.held_chat_list(&key).unwrap();
        chat.held().entry("m3#k0").is_some()
    });
    come_back(&mut w);
    assert_eq!(words(&w.rt), [ASKED, FIRST, MEANWHILE]);
    assert_eq!(reads(&w, &key), before);
}

/// The words of one message of the long chat below, by its number.
fn message(number: usize) -> Value {
    let role = if number % 2 == 1 { "user" } else { "assistant" };
    let text = format!("Message {number}, which says a little about the day.");
    json!({"messageId": format!("m{number}"), "ordinal": number, "role": role,
        "replyMethod": "text", "parts": [{"type": "text", "text": text}]})
}

fn messages(numbers: std::ops::RangeInclusive<usize>) -> Vec<Value> {
    numbers.map(message).collect()
}

/// How many messages the long chat has at first.
const LONG: usize = 90;

/// A chat longer than what Chat Views sends at once. `renamed`: its replies were
/// written under other names than they are stored under, and have those here.
fn long_window(renamed: bool) -> (Paired, ChatKey) {
    let mut w = window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), Component::Chat);
        s.chats.remove(agent);
        s.chat_pick(crate::state::FIRST, agent, Level::Everything);
        let names = (1..=LONG).filter(|number| renamed && number % 2 == 0);
        let names = names.map(
            |number| json!({"messageID": format!("m{number}"), "liveID": format!("live-{number}")}),
        );
        let page = json!({"result": {"version": "history:1", "activity": "idle",
            "messages": messages(1..=LONG), "liveIDs": names.collect::<Vec<_>>()}});
        here.reply(PAGE, page.to_string());
    });
    let key = w.rt.state.data.chat_of(&w.agent).unwrap();
    let here = w.here.clone();
    w.until("the chat and its watch", |rt| {
        !in_sight(rt).is_empty() && here.watching_method(WATCH)
    });
    w.idle();
    (w, key)
}

/// The words in sight, and where they stand.
fn in_sight(rt: &Runtime<App>) -> Vec<(String, [i32; 4])> {
    let Some([_, top, _, height]) = super::rect_of(rt, &chat_area(&rt.state, 2)) else {
        return Vec::new();
    };
    let elements = rt.elements().into_iter();
    let elements = elements.filter(|one| !one.exiting && one.path.contains("/rows-2/"));
    let seen = elements.filter_map(|element| {
        let [_, y, _, h] = element.rect;
        let text = element.text.filter(|_| y + h > top && y < top + height)?;
        text.starts_with("Message ")
            .then(|| (text, element.rect.map(|at| at.round() as i32)))
    });
    seen.collect()
}

/// Scrolls the chat by `points`, and lets it read what that asks for.
fn scrolls(w: &mut Paired, points: f32) {
    w.rt.update(|s, tx| tx.scroll_by(chat_area(s, 2), 0., points));
    w.rt.frame(0.);
    w.idle();
    w.rt.frame(0.);
}

/// Whether the entry `name` of the chat is held.
fn has(rt: &Runtime<App>, key: &ChatKey, name: &str) -> bool {
    let list = rt.state.data.held_chat_list(key).unwrap();
    list.held().entry(name).is_some()
}

/// Every message of the chat is drawn once while the person reads on to its end.
fn reads_on_to(w: &mut Paired, last: usize) {
    let end = format!("Message {last},");
    let mut seen: Vec<usize> = Vec::new();
    for _ in 0..200 {
        for (text, _) in in_sight(&w.rt) {
            let number = text["Message ".len()..].split(',').next().unwrap();
            seen.push(number.parse().unwrap());
        }
        if in_sight(&w.rt)
            .iter()
            .any(|(text, _)| text.starts_with(&end))
        {
            seen.sort_unstable();
            seen.dedup();
            let all: Vec<usize> = (seen[0]..=last).collect();
            assert_eq!(seen, all, "some were passed over");
            return;
        }
        scrolls(w, 200.);
    }
    panic!("the chat's end never came: {seen:?}");
}

/// Reads further up, leaves, and has the watch open anew with what `happens`.
fn left_further_up(
    w: &mut Paired,
    key: &ChatKey,
    happens: impl FnOnce(&mut alfonso_chat::list::sample::Sample),
) -> Vec<(String, [i32; 4])> {
    scrolls(w, -1_500.);
    assert_eq!(
        w.rt.scroll_at_bottom(&chat_area(&w.rt.state, 2)),
        Some(false)
    );
    let stood = in_sight(&w.rt);
    assert!(stood.len() > 2, "{stood:?}");
    leave(w);
    w.here.chat_watch_drops(&key.1, |chat| {
        happens(chat);
        chat.opening()
    });
    stood
}

/// So much was said while nobody looked, and Chat Views told only the last of it.
/// Below the place that was left, messages are missing then. It is still where the
/// person comes back to, and the missing ones come in as they read on.
#[test]
fn a_place_further_up_is_there_after_more_came_than_was_told() {
    let (mut w, key) = long_window(false);
    let last = LONG + 100;
    let stood = left_further_up(&mut w, &key, |chat| {
        let _ = chat.stores(&messages(LONG + 1..=last));
    });
    let newest = format!("m{last}#k0");
    w.until("the newest messages", |rt| has(rt, &key, &newest));
    let missing = format!("m{}#k0", LONG + 10);
    assert!(!has(&w.rt, &key, &missing));
    come_back(&mut w);
    assert_eq!(in_sight(&w.rt), stood, "in the first frames");
    w.idle();
    w.rt.frame(0.);
    assert_eq!(in_sight(&w.rt), stood, "once everything was read");
    reads_on_to(&mut w, last);
}

/// The Fonso moves while nobody looks at its chat. The other computer has other
/// names for its replies, and only the newest messages are read of it. Gives what
/// was in sight when the person left.
fn moved_meanwhile(w: &mut Paired, key: &ChatKey, last: usize) -> Vec<(String, [i32; 4])> {
    let stood = left_further_up(w, key, |chat| {
        let page = json!({"activity": "idle", "messages": messages(1..=last)});
        *chat = alfonso_chat::list::sample::Sample::of_page(&page);
    });
    let newest = format!("m{last}#k0");
    w.until("the other computer's chat", |rt| has(rt, key, &newest));
    assert!(!has(&w.rt, key, "live-60#k0"));
    stood
}

fn finds_its_place(w: &mut Paired) {
    let waits = |rt: &Runtime<App>| rt.state.chat_waits_for_its_place(crate::state::FIRST);
    w.until("the place", |rt| !waits(rt));
}

#[test]
fn a_place_further_up_is_found_after_the_fonso_moved() {
    let (mut w, key) = long_window(true);
    let last = LONG + 100;
    let stood = moved_meanwhile(&mut w, &key, last);
    come_back(&mut w);
    assert_eq!(in_sight(&w.rt), stood, "in the first frames");
    finds_its_place(&mut w);
    assert_eq!(in_sight(&w.rt), stood, "when it was found");
    w.idle();
    w.rt.frame(0.);
    assert_eq!(in_sight(&w.rt), stood, "once everything was read");
    reads_on_to(&mut w, last);
}

/// The pane's level is another one by then. It keeps the rows it left with, as they
/// were, until its place is read.
#[test]
fn a_place_is_found_at_another_level_after_the_fonso_moved() {
    let (mut w, key) = long_window(true);
    let stood = moved_meanwhile(&mut w, &key, LONG + 100);
    w.here.hold_replies(READ);
    come_back_at(&mut w, Level::Conversation);
    w.idle();
    assert_eq!(in_sight(&w.rt), stood, "while the place is read");
    w.here.release_replies(READ);
    finds_its_place(&mut w);
    w.rt.frame(0.);
    let now = in_sight(&w.rt);
    let top = |seen: &[(String, [i32; 4])]| (seen[0].0.clone(), seen[0].1[1]);
    assert_eq!(top(&now), top(&stood));
    assert_ne!(now, stood, "the level looks otherwise");
}

/// Lets so much time pass that what nobody looks at is let go of: the rows, and
/// all of the chat but its end and what lies around the place that was left.
fn nobody_looks_for_a_while(w: &mut Paired) {
    let time = std::time::Duration::from_secs(6 * 60);
    w.idle();
    w.rt.update(|s, _| {
        s.test_reveal_at = Some(std::time::Instant::now() + time);
        s.data.let_chat_lists_time_pass(time);
    });
    w.idle();
}

fn has_rows(w: &Paired) -> bool {
    let reader = w.rt.state.chat_reader(crate::state::FIRST, 2, &w.agent);
    reader.is_some_and(crate::chat::pane::PaneChat::has_rows)
}

#[test]
fn a_place_further_up_is_there_after_what_nobody_looked_at_was_let_go() {
    let (mut w, key) = long_window(false);
    let last = LONG + 100;
    scrolls(&mut w, -1_500.);
    let more = messages(LONG + 1..=last);
    w.here.chat_goes_on(&key.1, |chat| chat.stores(&more));
    let missing = format!("m{}#k0", LONG + 10);
    w.until("all messages", |rt| has(rt, &key, &format!("m{last}#k0")));
    assert!(has(&w.rt, &key, &missing));
    w.rt.frame(0.);
    let stood = in_sight(&w.rt);
    leave(&mut w);
    nobody_looks_for_a_while(&mut w);
    assert!(!has_rows(&w), "its rows were let go");
    assert!(!has(&w.rt, &key, &missing), "and so were the entries");
    come_back(&mut w);
    assert_eq!(in_sight(&w.rt), stood, "in the first frames");
    w.idle();
    w.rt.frame(0.);
    assert_eq!(in_sight(&w.rt), stood, "once everything was read");
    reads_on_to(&mut w, last);
}

/// So many other chats were looked at that all of this one was let go of. What stood
/// at its top is older than what is read when a chat opens. Until it is read, the
/// pane says that the chat is being read, and shows no other place.
#[test]
fn a_place_further_up_is_read_again_once_nothing_of_the_chat_is_held() {
    let (mut w, key) = long_window(false);
    scrolls(&mut w, -1_500.);
    scrolls(&mut w, -1_500.);
    let stood = in_sight(&w.rt);
    assert!(stood.len() > 2, "{stood:?}");
    leave(&mut w);
    w.rt.update(|s, _| s.data.forget_chat_list(&key));
    w.idle();
    assert!(w.rt.state.data.held_chat_list(&key).is_none());
    assert!(!has_rows(&w), "nothing of it stays but the place");
    let reads_it = |rt: &Runtime<App>| {
        let mut elements = rt.elements().into_iter();
        elements.any(|one| !one.exiting && one.text.as_deref() == Some("Reading the chat…"))
    };

    w.here.hold_replies(READ);
    come_back(&mut w);
    let newest = format!("m{LONG}#k0");
    w.until("the chat's end", |rt| {
        let list = rt.state.data.held_chat_list(&key);
        list.is_some_and(|list| list.held().entry(&newest).is_some())
    });
    w.idle();
    assert!(w.rt.state.chat_waits_for_its_place(crate::state::FIRST));
    assert!(in_sight(&w.rt).is_empty(), "it doesn't show another place");
    assert!(reads_it(&w.rt));

    w.here.release_replies(READ);
    finds_its_place(&mut w);
    w.rt.frame(0.);
    assert_eq!(in_sight(&w.rt), stood, "when it was read");
    w.idle();
    w.rt.frame(0.);
    assert_eq!(in_sight(&w.rt), stood, "once everything was read");
    assert!(!reads_it(&w.rt));
    reads_on_to(&mut w, LONG);
}

/// The same, and what stood there isn't in the chat any more.
#[test]
fn a_place_that_is_gone_from_a_chat_let_go_of_leads_to_its_end() {
    let (mut w, key) = long_window(false);
    let last = LONG + 100;
    left_further_up(&mut w, &key, |chat| {
        let page = json!({"activity": "idle", "messages": messages(LONG + 1..=last)});
        *chat = alfonso_chat::list::sample::Sample::of_page(&page);
    });
    w.idle();
    w.rt.update(|s, _| s.data.forget_chat_list(&key));
    come_back(&mut w);
    let start = format!("Message {last},");
    w.until("the chat's end", |rt| {
        in_sight(rt)
            .iter()
            .any(|(text, _)| text.starts_with(&start))
    });
    let area = chat_area(&w.rt.state, 2);
    assert_eq!(w.rt.scroll_at_bottom(&area), Some(true));
}

/// The pane has no rows left, and its place would have to be asked for on another
/// computer that can't be reached. It shows the chat's end, and doesn't stay empty.
#[test]
fn a_pane_without_rows_waits_for_its_place_only_while_somebody_can_answer() {
    use subc_client_rs::ConnectionState;

    let (mut w, key) = long_window(true);
    let last = LONG + 100;
    moved_meanwhile(&mut w, &key, last);
    nobody_looks_for_a_while(&mut w);
    assert!(!has_rows(&w), "its rows were let go");
    w.here.hold_replies(READ);
    come_back(&mut w);
    w.idle();
    assert!(w.rt.state.chat_waits_for_its_place(crate::state::FIRST));
    assert!(in_sight(&w.rt).is_empty(), "it doesn't show another place");
    w.rt.update(|s, _| {
        crate::source::connection::connection_changed(&mut s.data, ConnectionState::Dropped);
    });
    let start = format!("Message {last},");
    w.until("the chat's end", |rt| {
        in_sight(rt)
            .iter()
            .any(|(text, _)| text.starts_with(&start))
    });
    assert_eq!(
        w.rt.scroll_at_bottom(&chat_area(&w.rt.state, 2)),
        Some(true)
    );
}

/// The message that stood at the pane's top is in the chat no longer, nor is
/// anything near it. The pane goes to the chat's end, as when it opens, and goes
/// along when more comes. The new list can come before the person does, or after.
#[test]
fn a_place_that_is_gone_leads_to_the_chats_end() {
    for comes_first in [true, false] {
        let (mut w, key) = long_window(true);
        let last = LONG + 100;
        left_further_up(&mut w, &key, |chat| {
            let page = json!({"activity": "idle", "messages": messages(LONG + 1..=last)});
            *chat = alfonso_chat::list::sample::Sample::of_page(&page);
        });
        if comes_first {
            let newest = format!("m{last}#k0");
            w.until("the other list", |rt| has(rt, &key, &newest));
        }
        let start = format!("Message {last},");
        let stands = |rt: &Runtime<App>| {
            let mut seen = in_sight(rt).into_iter();
            seen.rfind(|(text, _)| text.starts_with(&start))
        };
        come_back(&mut w);
        w.until("the chat's end", |rt| stands(rt).is_some());
        let mut frames = Vec::new();
        for _ in 0..40 {
            let ends = [
                w.rt.scroll_at_bottom(&chat_area(&w.rt.state, 2)),
                w.rt.scroll_pinned(&chat_area(&w.rt.state, 2)),
            ];
            frames.push((stands(&w.rt), ends));
            std::thread::sleep(std::time::Duration::from_millis(5));
            w.rt.frame(0.);
        }
        let rests = (frames[0].0.clone(), [Some(true); 2]);
        assert!(
            frames.iter().all(|now| *now == rests),
            "the new list comes first: {comes_first}, {frames:?}"
        );
    }
}
