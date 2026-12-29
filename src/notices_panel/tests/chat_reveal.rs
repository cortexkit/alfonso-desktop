use alfonso_chat::list::shared::Kind;
use alfonso_core::{
    model::Source,
    wire::transcript::{self, Message, Part},
};

use crate::chat::served::{self, Served, rows::rows};
use crate::{chat::levels::Level, screen_tests::chat_area, state::FIRST};

use super::{
    Notice, State, focused, hit, hold, letter, open, prepared, reach, rect_of, sent, settle,
};
use rune::Runtime;
use serde_json::json;

use crate::state::App;

const PANE: u64 = 2;
const TARGET_MS: i64 = 1_707_000;
const WORDS: &str = "The release notes are ready.";
const NEWEST: &str = "Release update 1839";
/// How many messages the window holds before anything is read.
const HELD: usize = 40;

/// The key of the row of the message `m{id}`, which a call sent.
fn row_of(id: u64) -> String {
    served::say(&format!("m{id}"), "call_say")
}

fn target() -> Message {
    let page = include_bytes!("../../../fixtures/phone-reader-simple-v5/01-newest-page.json");
    let mut row = transcript::page_messages(page)
        .into_iter()
        .find(|row| row.message_id == "m1707")
        .unwrap();
    row.parts.retain(|part| matches!(part, Part::Message(_)));
    row
}

fn updates(from: u64, to: u64) -> Vec<Message> {
    let sample = target();
    (from..=to)
        .map(|id| {
            let mut row = sample.clone();
            row.message_id = format!("m{id}");
            row.ordinal = Some(id);
            row.created_at_ms = Some((id * 1000).try_into().unwrap());
            let Part::Message(say) = &mut row.parts[0] else {
                unreachable!()
            };
            say.call_key = Some(format!("ck_update_{id}"));
            say.text = format!("Release update {id}");
            row
        })
        .collect()
}

/// The window holds `chat` as these messages from now on, with more above them.
fn hold_page(s: &mut App, chat: &transcript::Key, messages: &[Message]) {
    let mut page = served::page(&rows(messages));
    page["nextBeforeOrdinal"] = messages[0].ordinal.into();
    s.data.hold_chat_page(chat, &page);
}

fn say_notice(agent: &str, key: &transcript::Key) -> Notice {
    let recorded: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/say-notice-app-v1/say-notice-app.json"
    ))
    .unwrap();
    let reply = json!({ "result": recorded["list"]["reply"] });
    let mut notice = alfonso_core::wire::user_notices::page(reply.to_string().as_bytes())
        .unwrap()
        .notices
        .remove(0);
    notice.id = 4;
    notice.sender.id = agent.into();
    notice.state = State::Unread;
    notice.created_ms = TARGET_MS - 50_000;
    notice.updated_ms = TARGET_MS;
    let said = notice.message.as_mut().unwrap();
    said.harness = key.0.clone();
    said.session = key.1.clone();
    said.call_key = "ck_say".into();
    notice
}

#[test]
fn a_notice_can_use_its_known_sender_or_the_exact_chat_without_runs() {
    let (rt, agent, key) = said_chat_window(Level::Conversation, true, false);
    let find = |notice: &Notice| crate::notices_panel::said_place(&rt.state, notice).is_some();
    let old = (key.0.clone(), "old-release-chat".to_owned());
    assert!(find(&say_notice(&agent, &old)));
    let mut unlisted = say_notice("not-in-fleet", &key);
    assert!(find(&unlisted));
    let said = unlisted.message.as_mut().unwrap();
    said.runner = key.0.clone();
    said.harness = "different".into();
    assert!(find(&unlisted));
    unlisted.message.as_mut().unwrap().runner = "not-this-chat".into();
    assert!(!find(&unlisted));
    assert!(!find(&say_notice("not-in-fleet", &old)));
}

fn said_chat_window(
    level: Level,
    loaded: bool,
    earlier: bool,
) -> (Runtime<App>, String, transcript::Key) {
    let (rt, agent, key, _) = read_back_window(level, loaded, earlier, true);
    (rt, agent, key)
}

/// A window whose chat has the messages `m1600` to `m1839`. Of them the window
/// holds the newest, or with `loaded` these and the notice's. `has_it`: the chat
/// has the notice's message.
fn read_back_window(
    level: Level,
    loaded: bool,
    earlier: bool,
    has_it: bool,
) -> (Runtime<App>, String, transcript::Key, Served) {
    let mut rt = prepared();
    let other = rt.state.model.agents[0].id.clone();
    let agent = rt.state.model.agents[1].id.clone();
    let key = ("broca".into(), "release-chat".into());
    let mut chat = None;
    rt.update(|s, _| {
        s.show_alone(other);
        s.model.source = Source::Live;
        s.set_chat_level(FIRST, PANE, Some(level));
        let mut messages = updates(1600, 1839);
        if loaded {
            messages.retain(|row| row.ordinal >= Some(1800) || row.message_id == "m1707");
        }
        let own = messages.iter().position(|row| row.message_id == "m1707");
        match has_it {
            true => messages[own.unwrap()] = target(),
            false => _ = messages.remove(own.unwrap()),
        }
        let page = served::page(&rows(&messages));
        chat = Some(match loaded {
            true => Served::new(s, &agent, &key, &page),
            false => Served::ending(s, &agent, &key, &page, HELD),
        });
        let mut listed = s.data.notices.list();
        let noticed = if earlier {
            (key.0.clone(), "old-release-chat".into())
        } else {
            key.clone()
        };
        listed.push(say_notice(&agent, &noticed));
        hold(s, listed, Vec::new(), None);
    });
    rt.frame(0.);
    open(&mut rt);
    (rt, agent, key, chat.unwrap())
}

fn visible(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.text.as_deref() == Some(words) && !e.exiting && e.visible[3] > 0.)
}

fn wait(rt: &mut Runtime<App>, expected: &str, seen: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if seen(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(seen(rt), "did not reach {expected}");
}

fn press_open(rt: &mut Runtime<App>, agent: &str) {
    reach(rt, 4);
    hit(rt, "notice-4-Open in chat");
    assert_opened(rt, agent);
}

fn assert_opened(rt: &Runtime<App>, agent: &str) {
    assert!(!rt.state.windows.first().notices_panel.is_open());
    assert_eq!(*rt.state.windows.first().focus, agent);
    assert!(sent(rt).is_empty());
}

/// Whether a read of the chat waits for its answer.
fn reads(rt: &Runtime<App>, chat: &Served) -> bool {
    !rt.state.data.chat_list_asks(&chat.chat).is_empty()
}

/// Answers what is read for the search, and then what is read around the message
/// it found.
fn answer(rt: &mut Runtime<App>, chat: &Served) {
    wait(rt, "Open in chat to ask for the message", |rt| {
        reads(rt, chat)
    });
    for _ in 0..60 {
        if rt.state.windows.first().going.is_empty() {
            return;
        }
        if reads(rt, chat) {
            rt.update(|s, _| assert!(chat.answers(s)));
        }
        rt.frame(1. / 60.);
    }
}

fn assert_revealed(rt: &mut Runtime<App>) {
    wait(rt, "the notice's message on screen", |rt| {
        visible(rt, WORDS)
    });
    assert!(rt.state.windows.first().going.is_empty());
    assert!(!visible(rt, NEWEST), "the chat stayed at its newest");
}

#[test]
fn open_in_chat_shows_the_said_message_in_its_chat_and_closes_the_panel() {
    let (mut rt, agent, _) = said_chat_window(Level::Conversation, true, false);
    reach(&mut rt, 3);
    assert!(rect_of(&rt, "notice-3-Dismiss").is_some());
    assert!(rect_of(&rt, "notice-3-Open in chat").is_none());
    letter(&mut rt, "c");
    assert!(rt.state.windows.first().notices_panel.is_open());
    reach(&mut rt, 4);
    let [open_x, ..] = rect_of(&rt, "notice-4-Open in chat").expect("the said notice's action");
    let [dismiss_x, ..] = rect_of(&rt, "notice-4-Dismiss").unwrap();
    assert!(open_x < dismiss_x, "Open in chat comes first");
    press_open(&mut rt, &agent);
    assert_revealed(&mut rt);
}

#[test]
fn the_c_key_opens_the_reached_notice_s_chat() {
    let (mut rt, agent, _) = said_chat_window(Level::Conversation, true, false);
    reach(&mut rt, 4);
    assert_eq!(focused(&mut rt).as_deref(), Some(super::SURFACE));
    letter(&mut rt, "c");
    assert_opened(&rt, &agent);
    assert_revealed(&mut rt);
}

#[test]
fn open_in_chat_reads_the_message_that_isnt_held() {
    let (mut rt, agent, _, chat) = read_back_window(Level::Conversation, false, false, true);
    press_open(&mut rt, &agent);
    wait(
        &mut rt,
        "the newest messages while the notice is sought",
        |rt| visible(rt, NEWEST),
    );
    assert!(!visible(&rt, WORDS));
    answer(&mut rt, &chat);
    assert_revealed(&mut rt);
}

/// A notice can arrive while a different tool in the same step still runs.
/// Until that tool returns, the newest page ends *before* the notice.
fn before_step() -> (Runtime<App>, String, transcript::Key) {
    let (mut rt, agent, key) = said_chat_window(Level::Everything, false, false);
    rt.update(|s, _| {
        // More than the chat reads ahead of what is in sight.
        hold_page(s, &key, &updates(1566, 1705));
        s.data.chat_works(&key, true);
    });
    press_open(&mut rt, &agent);
    wait(&mut rt, "the newest available row", |rt| {
        visible(rt, "Release update 1705")
    });
    (rt, agent, key)
}

fn step_arrives(rt: &mut Runtime<App>, key: &transcript::Key) {
    let mut messages = updates(1707, 1839);
    messages[0] = target();
    rt.update(|s, _| s.data.chat_stores(key, &messages));
    rt.frame(1. / 60.);
}

#[test]
fn a_notice_can_precede_the_step_and_an_idle_update_can_precede_the_row() {
    let (mut rt, _, key) = before_step();
    assert!(
        rect_of(&rt, "chat-notice-note").is_none(),
        "a running step is not a missing message"
    );
    rt.update(|s, _| {
        let asks = s.data.chat_list_asks(&key);
        assert!(asks.is_empty(), "the message can't be further up: {asks:?}");
        s.data.chat_works(&key, false);
    });
    rt.frame(1. / 60.);
    assert!(!rt.state.windows.first().going.is_empty());
    assert!(rect_of(&rt, "chat-notice-note").is_none());
    step_arrives(&mut rt, &key);
    assert_revealed(&mut rt);
}

/// Once the chat has a message later than the notice, the notice's own can't be
/// on its way any more, so the person is told that it isn't there.
#[test]
fn a_notice_whose_message_is_missing_among_later_ones_says_so() {
    let (mut rt, agent, key) = said_chat_window(Level::Conversation, false, false);
    rt.update(|s, tx| {
        crate::notices_panel::close(s, tx);
        let mut page = updates(1566, 1705);
        page.extend(updates(1708, 1709));
        hold_page(s, &key, &page);
        s.data.chat_works(&key, false);
        s.windows
            .get_mut(tx.window_key())
            .notice_clicks
            .push(alfonso_core::notify::Opens::Notice(4).into());
    });
    wait(&mut rt, "the latest update while following", |rt| {
        visible(rt, "Release update 1709")
    });
    assert_opened(&rt, &agent);
    wait(&mut rt, "the sentence", |rt| {
        visible(rt, "Couldn’t find this message in the chat.")
    });
    let asks = rt.state.data.chat_list_asks(&key);
    assert!(asks.is_empty(), "it is sought further up: {asks:?}");
}

#[test]
fn leaving_the_page_while_following_drops_the_jump() {
    let (mut rt, _, key) = before_step();
    assert!(!rt.state.windows.first().going.is_empty());
    rt.update(|s, _| s.show_page("Fleet"));
    wait(&mut rt, "the reveal to be dropped on leaving", |rt| {
        rt.state.windows.first().going.is_empty()
    });
    step_arrives(&mut rt, &key);
    assert!(rt.state.windows.first().going.is_empty());
    assert!(sent(&rt).is_empty());
}

#[test]
fn scrolling_away_from_a_notice_does_not_jump_when_its_step_lands() {
    let (mut rt, _, key) = before_step();
    let [x, y, w, h] = rect_of(&rt, &chat_area(&rt.state, 2)).unwrap();
    rt.wheel_event(rune::WheelEvent::new(0., 120.).at(x + w / 2., y + h / 2.));
    wait(&mut rt, "cancel the late jump", |rt| {
        rt.state.windows.first().going.is_empty()
    });
    step_arrives(&mut rt, &key);
    assert!(rt.state.windows.first().going.is_empty());
}

#[test]
fn a_live_message_with_the_notices_call_key_can_be_reached_before_the_page() {
    let (mut rt, agent, key) = before_step();
    let says = |order: u64, id: &str, call_key: &str| {
        json!({"type": "message", "order": order, "callId": id, "callKey": call_key,
            "text": WORDS})
    };
    let writes = |rt: &mut Runtime<App>, parts: &[serde_json::Value]| {
        let row = json!({"messageId": "streaming", "role": "assistant", "parts": parts});
        rt.update(|s, _| s.data.chat_writes(&key, &row));
        rt.frame(1. / 60.);
    };
    let other = says(0, "first", "a_different_key");
    writes(&mut rt, std::slice::from_ref(&other));
    wait(&mut rt, "the other message", |rt| visible(rt, WORDS));
    assert!(
        !rt.state.windows.first().going.is_empty(),
        "same text isn't the same call"
    );
    writes(&mut rt, &[other, says(1, "wanted", "ck_say")]);
    wait(&mut rt, "the exact live call", |rt| {
        rt.state.windows.first().going.is_empty()
    });
    assert!(
        rt.state
            .chat_reader(FIRST, PANE, &agent)
            .unwrap()
            .row_index(&served::numbered("streaming", 1, Kind::Say))
            .is_some()
    );
}

#[test]
fn a_stored_notice_finds_its_block_even_after_a_rename_and_an_omitted_part() {
    let (mut rt, agent, key) = said_chat_window(Level::Everything, false, false);
    let mut page = updates(1800, 1839);
    let mut message = target();
    message.orders = vec![Some(3)];
    page.insert(0, message);
    let mut page = rows(&page);
    page[0]["liveID"] = "streamed".into();
    rt.update(|s, _| s.data.hold_chat_page(&key, &served::page(&page)));
    press_open(&mut rt, &agent);
    assert_revealed(&mut rt);
    assert!(
        rt.state
            .chat_reader(FIRST, PANE, &agent)
            .unwrap()
            .row_index(&served::numbered("streamed", 3, Kind::Say))
            .is_some()
    );
}

#[test]
fn a_whole_message_is_reachable_by_its_call_key_on_the_first_watch_and_on_reopen() {
    const CALL_KEY: &str = "thalamus-harness:m8/s1";
    let said = json!({"type": "message", "order": 0, "callId": "s1", "callKey": CALL_KEY,
        "text": "Starting now."});
    let runs = json!({"type": "tool", "order": 1, "callId": "c1", "tool": "bash",
        "startedAtMs": 1_000});
    let step = |parts: &[&serde_json::Value]| json!({"messageId": "m8", "role": "assistant", "parts": parts});
    for told in [
        vec![step(&[&said]), step(&[&said, &runs])],
        vec![step(&[&said, &runs])],
    ] {
        let (mut rt, agent, key) = said_chat_window(Level::Everything, false, false);
        rt.update(|s, _| {
            let mut notice = say_notice(&agent, &key);
            notice.message.as_mut().unwrap().call_key = CALL_KEY.into();
            hold(s, vec![notice], Vec::new(), None);
            hold_page(s, &key, &updates(1666, 1705));
            s.data.chat_works(&key, true);
        });
        rt.frame(0.);
        press_open(&mut rt, &agent);
        assert!(!rt.state.windows.first().going.is_empty());
        for row in told {
            rt.update(|s, _| s.data.chat_writes(&key, &row));
            rt.frame(1. / 60.);
        }
        wait(&mut rt, "message while the next block still runs", |rt| {
            visible(rt, "Starting now.") && rt.state.windows.first().going.is_empty()
        });
        let list = rt.state.data.held_chat_list(&key).unwrap();
        let call = list.held().entry("m8#1").unwrap();
        assert_eq!(call.state, alfonso_chat::list::shared::State::Running);
        assert!(call.ordinal.is_none(), "the step isn't stored yet");
        assert!(sent(&rt).is_empty());
    }
}

#[test]
fn an_earlier_chat_explanation_is_above_the_rows_and_dismissible() {
    let (mut rt, agent, _) = said_chat_window(Level::Conversation, true, true);
    press_open(&mut rt, &agent);
    wait(&mut rt, "notice explanation", |rt| {
        visible(rt, "That message is in an earlier chat.")
    });
    let [_, top, _, height] = rect_of(&rt, "chat-notice-note").unwrap();
    let [_, rows, ..] = rect_of(&rt, &chat_area(&rt.state, 2)).unwrap();
    assert!(
        top + height <= rows,
        "note ends at {}, list begins at {rows}",
        top + height
    );
    hit(&mut rt, "chat-notice-dismiss-2");
    wait(&mut rt, "dismiss the explanation", |rt| {
        rect_of(rt, "chat-notice-note").is_none()
    });
    assert!(visible(&rt, NEWEST));
    assert!(sent(&rt).is_empty());
}

#[test]
fn open_in_chat_reads_the_message_at_each_chat_level() {
    for level in [
        Level::Conversation,
        Level::Activity,
        Level::Work,
        Level::Everything,
    ] {
        let (mut rt, agent, _, chat) = read_back_window(level, false, false, true);
        press_open(&mut rt, &agent);
        assert_eq!(
            rt.state.chat_reader(FIRST, PANE, &agent).unwrap().level,
            level
        );
        assert!(!visible(&rt, WORDS));
        answer(&mut rt, &chat);
        assert_revealed(&mut rt);
    }
}

/// The chat is asked for the message once. The pane says that it isn't there, and
/// stays at its newest.
#[test]
fn open_in_chat_asks_once_for_a_missing_message_and_stays_at_the_newest() {
    let (mut rt, agent, _, chat) = read_back_window(Level::Activity, false, false, false);
    press_open(&mut rt, &agent);
    answer(&mut rt, &chat);
    wait(&mut rt, "the sentence", |rt| {
        visible(rt, "Couldn’t find this message in the chat.")
    });
    assert!(visible(&rt, NEWEST));
    for _ in 0..10 {
        rt.frame(1. / 60.);
    }
    assert!(!reads(&rt, &chat), "it asks on");
}

#[test]
fn open_in_chat_does_not_match_the_same_call_in_a_different_session() {
    let (mut rt, agent, _) = said_chat_window(Level::Conversation, true, true);
    press_open(&mut rt, &agent);
    wait(&mut rt, "the earlier-chat note", |rt| {
        visible(rt, "That message is in an earlier chat.")
    });
    assert!(visible(&rt, NEWEST));
    assert!(!visible(&rt, WORDS));
}

#[test]
fn scrolling_drops_the_notice_reveal_before_a_late_answer_arrives() {
    let (mut rt, agent, key, chat) = read_back_window(Level::Conversation, false, false, true);
    press_open(&mut rt, &agent);
    wait(&mut rt, "the newest messages before scrolling", |rt| {
        visible(rt, NEWEST)
    });
    wait(&mut rt, "the read to be out", |rt| reads(rt, &chat));
    let [x, y, w, h] = rect_of(&rt, &chat_area(&rt.state, 2)).unwrap();
    rt.wheel_event(rune::WheelEvent::new(0., 120.).at(x + w / 2., y + h / 2.));
    wait(
        &mut rt,
        "the reveal to be dropped on a turn of the wheel",
        |rt| rt.state.windows.first().going.is_empty(),
    );
    // The pane reads the messages above its newest ones, too.
    rt.update(|s, _| while chat.answers(s) {});
    wait(&mut rt, "the late answer to reach the chat", |rt| {
        let list = rt.state.data.held_chat_list(&key).unwrap();
        list.held().entry("m1707#ccall_say").is_some()
    });
    settle(&mut rt, 3);
    assert!(
        !visible(&rt, WORDS),
        "the late answer pulled the chat to the notice"
    );
}

#[test]
fn open_in_chat_moves_a_chat_already_open_at_its_end_or_far_above_the_message() {
    for above in [false, true] {
        let (mut rt, agent, key) = said_chat_window(Level::Conversation, true, false);
        rt.update(|s, _| {
            let mut page = updates(1600, 1839);
            page[1707 - 1600] = target();
            hold_page(s, &key, &page);
            s.show_alone(agent.clone());
        });
        wait(&mut rt, "the chat open at its end", |rt| {
            visible(rt, NEWEST)
        });
        if above {
            rt.update(|_, tx| tx.scroll_key_to(format!("rows-2/{}", row_of(1610)), 0.));
            wait(&mut rt, "the chat far above", |rt| {
                visible(rt, "Release update 1610")
            });
        }
        assert!(!visible(&rt, WORDS));
        press_open(&mut rt, &agent);
        assert_revealed(&mut rt);
        assert!(!visible(&rt, "Release update 1610"), "above {above}");
    }
}
