use std::time::Instant;

use alfonso_core::{
    model::Source,
    wire::residence::Activity,
    wire::transcript::{self, Before, Message, Page, Part, Readable, Update},
};

use crate::{chat::levels::Level, state::FIRST};

use super::{Notice, State, focused, hit, hold, letter, open, prepared, reach, rect_of, sent};
use rune::Runtime;
use serde_json::json;

use crate::state::App;

const PANE: u64 = 2;
const VIEWPORT: &str = "chat-2";
const TARGET_MS: i64 = 1_707_000;
const WORDS: &str = "The release notes are ready.";
const NEWEST: &str = "Release update 1839";

fn release_page() -> Page {
    transcript::page(include_bytes!(
        "../../../fixtures/phone-reader-simple-v5/01-newest-page.json"
    ))
    .unwrap()
}

fn target() -> Message {
    let mut row = release_page()
        .messages
        .into_iter()
        .find(|row| row.message_id == "m1707")
        .unwrap();
    row.parts.retain(|part| matches!(part, Part::Message(_)));
    row
}

fn updates(from: u64, to: u64) -> Page {
    let mut page = transcript::page(include_bytes!(
        "../../../fixtures/phone-reader/02-page-older.reply.json"
    ))
    .unwrap();
    let sample = target();
    page.messages = (from..=to)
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
        .collect();
    page.before = Some(Before::Ordinal(from));
    page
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
    crate::chat::pane::Opens::all_at_once();
    let mut rt = prepared();
    let other = rt.state.model.agents[0].id.clone();
    let agent = rt.state.model.agents[1].id.clone();
    let key = ("broca".into(), "release-chat".into());
    rt.update(|s, _| {
        s.show_alone(other);
        s.model.source = Source::Live;
        s.set_chat_level(FIRST, PANE, Some(level));
        s.set_retention_clock(Instant::now());
        let home = serde_json::from_value(json!({
            "agentId": agent, "activity": "idle", "pendingAskCount": 0,
            "residence": {"harness": key.0, "session": key.1, "state": "active"},
        }))
        .unwrap();
        s.data.residences.rows.insert(agent.clone(), home);
        let mut newest = updates(1800, 1839);
        if loaded {
            newest.messages.insert(0, target());
            newest.before = Some(Before::Ordinal(1707));
        }
        s.data.update_transcript(&key, |held| {
            held.apply_test(&key, Update::Readable(Readable::Ready));
            held.apply_test(&key, Update::Page(newest));
        });
        let mut rows = s.data.notices.list();
        let noticed = if earlier {
            (key.0.clone(), "old-release-chat".into())
        } else {
            key.clone()
        };
        rows.push(say_notice(&agent, &noticed));
        hold(s, rows, Vec::new(), None);
    });
    rt.frame(0.);
    open(&mut rt);
    (rt, agent, key)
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

fn answer(rt: &mut Runtime<App>, key: &transcript::Key, page: Page) {
    wait(rt, "Open in chat to request an older page", |rt| {
        rt.state.data.transcripts.of(key).unwrap().reading_older
    });
    rt.update(|s, _| {
        let asked = s.pop_retention_read().expect("the request to read history");
        assert!(
            s.pop_retention_read().is_none(),
            "only one older page at a time"
        );
        s.data
            .update_transcript(key, |held| held.apply_older(key, &asked, Ok(page)));
    });
    rt.frame(1. / 60.);
}

fn target_page() -> Page {
    let mut page = updates(1705, 1709);
    page.messages[2] = target();
    page
}

fn assert_revealed(rt: &mut Runtime<App>) {
    wait(rt, "the notice's message on screen", |rt| {
        visible(rt, WORDS)
    });
    assert!(rt.state.windows.first().said_reveal.is_none());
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

fn show_streamed_copy(rt: &mut Runtime<App>, key: &transcript::Key, shown: bool) {
    rt.update(|s, _| {
        s.data.update_transcript(key, |held| {
            let current = held.of(key).unwrap();
            let mut next = transcript::Transcript::default();
            next.messages = current.messages.clone();
            next.state = current.state.clone();
            next.readable = current.readable;
            next.older = current.older.clone();
            next.live = shown.then(|| {
                transcript::Live::of_blocks(
                    "m1707",
                    vec![transcript::Block::passage(
                        0,
                        transcript::BlockKind::Text,
                        "Words still coming in from the stream.",
                    )],
                    false,
                )
            });
            held.hold_for_test(key.clone(), next);
        });
    });
}

/// The stored say whose stream still holds words for it stands for that
/// stream at once: a host saves a reply once its words are final, and the
/// messages saved after it say the reply is over. Open in chat shows that
/// exact row straight away, once, and it stays the one row shown for the
/// message after the stream goes.
#[test]
fn open_in_chat_shows_the_stored_say_while_its_stream_still_holds_words() {
    let (mut rt, agent, key) = said_chat_window(Level::Conversation, true, false);
    show_streamed_copy(&mut rt, &key, true);
    press_open(&mut rt, &agent);
    assert_revealed(&mut rt);
    let shown_once = |rt: &Runtime<App>| {
        let rows: Vec<String> = rt
            .state
            .chat_reader(FIRST, PANE, &agent)
            .unwrap()
            .row_keys()
            .into_iter()
            .filter(|row| row.starts_with("m1707"))
            .collect();
        let copies = rt
            .elements()
            .iter()
            .filter(|e| e.text.as_deref() == Some(WORDS) && !e.exiting && e.visible[3] > 0.)
            .count();
        assert_eq!(rows, ["m1707:0"]);
        assert_eq!(copies, 1, "the stored say showed more than once");
        assert!(!visible(rt, "Words still coming in from the stream."));
    };
    shown_once(&rt);
    show_streamed_copy(&mut rt, &key, false);
    for _ in 0..3 {
        rt.frame(1. / 60.);
    }
    shown_once(&rt);
    assert!(rt.state.windows.first().said_reveal.is_none());
    assert!(!visible(&rt, NEWEST), "the chat went back to its newest");
}

#[test]
fn open_in_chat_reads_the_older_page_that_holds_the_notice() {
    let (mut rt, agent, key) = said_chat_window(Level::Conversation, false, false);
    press_open(&mut rt, &agent);
    wait(
        &mut rt,
        "the newest messages while the notice is sought",
        |rt| visible(rt, NEWEST),
    );
    assert!(!visible(&rt, WORDS));
    answer(&mut rt, &key, target_page());
    assert_revealed(&mut rt);
}

/// A notice can arrive while a different tool in the same step still runs.
/// Until that tool returns, the newest page ends *before* the notice.
fn before_step() -> (Runtime<App>, String, transcript::Key) {
    let (mut rt, agent, key) = said_chat_window(Level::Everything, false, false);
    rt.update(|s, _| {
        s.data.update_transcript(&key, |held| {
            held.apply_test(&key, Update::Page(updates(1666, 1705)));
            held.apply_test(&key, Update::Activity(Activity::Busy));
        });
    });
    press_open(&mut rt, &agent);
    wait(&mut rt, "the newest available row", |rt| {
        visible(rt, "Release update 1705")
    });
    (rt, agent, key)
}

fn step_arrives(rt: &mut Runtime<App>, key: &transcript::Key) {
    let mut messages = updates(1707, 1839).messages;
    messages[0] = target();
    rt.update(|s, _| {
        s.data.update_transcript(key, |held| {
            held.apply_test(key, Update::Turns(messages));
        })
    });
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
        assert!(
            s.pop_retention_read().is_none(),
            "the message cannot be on an older page"
        );
        s.data.update_transcript(&key, |held| {
            held.apply_test(&key, Update::Activity(Activity::Idle))
        });
    });
    rt.frame(1. / 60.);
    assert!(rt.state.windows.first().said_reveal.is_some());
    assert!(rect_of(&rt, "chat-notice-note").is_none());
    step_arrives(&mut rt, &key);
    assert_revealed(&mut rt);
}

#[test]
fn a_notification_after_an_idle_update_still_finds_its_call_among_later_replies() {
    let (mut rt, agent, key) = said_chat_window(Level::Conversation, false, false);
    rt.update(|s, tx| {
        crate::notices_panel::close(s, tx);
        let mut page = updates(1666, 1705);
        page.messages.extend(updates(1708, 1709).messages);
        s.data.update_transcript(&key, |held| {
            held.apply_test(&key, Update::Page(page));
            held.apply_test(&key, Update::Activity(Activity::Idle));
        });
        s.windows
            .get_mut(tx.window_key())
            .notice_clicks
            .push(alfonso_core::notify::Opens::Notice(4));
    });
    wait(&mut rt, "the latest update while following", |rt| {
        visible(rt, "Release update 1709")
    });
    assert_opened(&rt, &agent);
    assert!(
        rect_of(&rt, "chat-notice-note").is_none(),
        "a later message is not a deletion"
    );
    rt.update(|s, _| {
        assert!(s.pop_retention_read().is_none());
        let mut page = updates(1666, 1839);
        page.messages[1707 - 1666] = target();
        s.data
            .update_transcript(&key, |held| held.apply_test(&key, Update::Page(page)));
    });
    assert_revealed(&mut rt);
}

#[test]
fn leaving_the_page_while_following_drops_the_jump() {
    let (mut rt, _, key) = before_step();
    assert!(rt.state.windows.first().said_reveal.is_some());
    rt.update(|s, _| s.show_page("Fleet"));
    wait(&mut rt, "the reveal to be dropped on leaving", |rt| {
        rt.state.windows.first().said_reveal.is_none()
    });
    step_arrives(&mut rt, &key);
    assert!(rt.state.windows.first().said_reveal.is_none());
    assert!(sent(&rt).is_empty());
}

#[test]
fn scrolling_away_from_a_notice_does_not_jump_when_its_step_lands() {
    let (mut rt, _, key) = before_step();
    let [x, y, w, h] = rect_of(&rt, VIEWPORT).unwrap();
    rt.wheel_event(rune::WheelEvent::new(0., 120.).at(x + w / 2., y + h / 2.));
    wait(&mut rt, "cancel the late jump", |rt| {
        rt.state.windows.first().said_reveal.is_none()
    });
    step_arrives(&mut rt, &key);
    assert!(rt.state.windows.first().said_reveal.is_none());
}

#[test]
fn a_live_message_with_the_notices_call_key_can_be_reached_before_the_page() {
    let (mut rt, agent, key) = before_step();
    let live_message = |order, id: &str, call_key: &str| {
        let mut block = transcript::Block::passage(order, transcript::BlockKind::Message, WORDS);
        block.call_id = Some(id.to_owned());
        block.call_key = Some(call_key.to_owned());
        block
    };
    let mut live = transcript::Live::of_blocks(
        "streaming",
        vec![live_message(0, "first", "a_different_key")],
        false,
    );
    let update = |rt: &mut Runtime<App>, live: transcript::Live| {
        rt.update(|s, _| {
            s.data.update_transcript(&key, |held| {
                let mut chat = transcript::Transcript::default();
                chat.messages = held.of(&key).unwrap().messages.clone();
                chat.state = transcript::State::Live;
                chat.activity = Some(Activity::Busy);
                chat.readable = Readable::Ready;
                chat.live = Some(live);
                held.hold_for_test(key.clone(), chat);
            })
        });
        rt.frame(1. / 60.);
    };
    update(&mut rt, live.clone());
    wait(&mut rt, "the other message", |rt| visible(rt, WORDS));
    assert!(
        rt.state.windows.first().said_reveal.is_some(),
        "same text isn't the same call"
    );
    live.blocks.push(live_message(1, "wanted", "ck_say"));
    update(&mut rt, live);
    wait(&mut rt, "the exact live call", |rt| {
        rt.state.windows.first().said_reveal.is_none()
    });
    assert!(
        rt.state
            .chat_reader(FIRST, PANE, &agent)
            .unwrap()
            .row_index("streaming:o1")
            .is_some()
    );
}

#[test]
fn a_stored_notice_finds_its_block_even_after_a_rename_and_an_omitted_part() {
    let (mut rt, agent, key) = said_chat_window(Level::Everything, false, false);
    let mut page = updates(1800, 1839);
    let mut message = target();
    message.orders = vec![Some(3)];
    page.messages.insert(0, message);
    page.live_ids.push(transcript::LiveId {
        live_id: "streamed".into(),
        message_id: "m1707".into(),
    });
    rt.update(|s, _| {
        s.data
            .update_transcript(&key, |held| held.apply_test(&key, Update::Page(page)))
    });
    press_open(&mut rt, &agent);
    assert_revealed(&mut rt);
    assert!(
        rt.state
            .chat_reader(FIRST, PANE, &agent)
            .unwrap()
            .row_index("streamed:o3")
            .is_some()
    );
}

#[test]
fn a_whole_message_is_reachable_by_its_call_key_on_the_first_watch_and_on_reopen() {
    let start = include_bytes!(
        "../../../fixtures/phone-reader-ordered-v6/say-sent-whole-02-watch-notice.json"
    );
    let update = include_bytes!(
        "../../../fixtures/phone-reader-ordered-v6/say-sent-whole-03-watch-notice.json"
    );
    let reopened: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/phone-reader-ordered-v6/say-sent-whole-baseline.json"
    ))
    .unwrap();
    const CALL_KEY: &str = "thalamus-harness:m8/s1";
    for events in [
        vec![
            transcript::display(start).unwrap(),
            transcript::display(update).unwrap(),
        ],
        vec![transcript::display(reopened["result"].to_string().as_bytes()).unwrap()],
    ] {
        let (mut rt, agent, key) = said_chat_window(Level::Everything, false, false);
        rt.update(|s, _| {
            let mut notice = say_notice(&agent, &key);
            notice.message.as_mut().unwrap().call_key = CALL_KEY.into();
            hold(s, vec![notice], Vec::new(), None);
            s.data.update_transcript(&key, |held| {
                held.apply_test(&key, Update::Page(updates(1666, 1705)));
                held.apply_test(&key, Update::Activity(Activity::Busy));
            });
        });
        rt.frame(0.);
        press_open(&mut rt, &agent);
        assert!(rt.state.windows.first().said_reveal.is_some());
        for event in events {
            rt.update(|s, _| {
                s.data
                    .update_transcript(&key, |held| held.apply_test(&key, Update::Display(event)))
            });
            rt.frame(1. / 60.);
        }
        wait(&mut rt, "message while the next block still runs", |rt| {
            visible(rt, "Starting now.") && rt.state.windows.first().said_reveal.is_none()
        });
        let chat = rt.state.data.transcripts.of(&key).unwrap();
        assert!(
            !chat
                .messages
                .iter()
                .any(|message| message.message_id == "m8")
        );
        let live = chat.live.as_ref().unwrap();
        assert_eq!(live.blocks.len(), 2);
        assert_eq!(live.blocks[0].call_key.as_deref(), Some(CALL_KEY));
        let other = live.blocks[1].call.as_ref().unwrap();
        assert_eq!(other.phase, transcript::Phase::Running);
        assert_eq!(other.call_id, "c1");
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
    let [_, rows, ..] = rect_of(&rt, VIEWPORT).unwrap();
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
fn open_in_chat_reads_several_pages_at_each_chat_level() {
    for level in [
        Level::Conversation,
        Level::Activity,
        Level::Work,
        Level::Everything,
    ] {
        let (mut rt, agent, key) = said_chat_window(level, false, false);
        press_open(&mut rt, &agent);
        assert_eq!(
            rt.state.chat_reader(FIRST, PANE, &agent).unwrap().level,
            level
        );
        answer(&mut rt, &key, updates(1770, 1799));
        assert!(!visible(&rt, WORDS));
        answer(&mut rt, &key, updates(1710, 1769));
        assert!(!visible(&rt, WORDS));
        answer(&mut rt, &key, target_page());
        assert_revealed(&mut rt);
    }
}

#[test]
fn open_in_chat_stops_at_the_notice_time_and_stays_at_the_newest() {
    let (mut rt, agent, key) = said_chat_window(Level::Activity, false, false);
    press_open(&mut rt, &agent);
    answer(&mut rt, &key, updates(1706, 1720));
    wait(&mut rt, "the search to stop reading history", |rt| {
        rt.state
            .windows
            .first()
            .said_reveal
            .as_ref()
            .is_some_and(|reveal| !reveal.searching(&key))
    });
    assert!(rect_of(&rt, "chat-notice-note").is_none());
    assert!(visible(&rt, NEWEST));
    assert!(
        rt.state.data.transcripts.older_request(&key).is_some(),
        "there is more history but the notice is newer"
    );
    rt.update(|s, _| assert!(s.pop_retention_read().is_none()));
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
fn scrolling_drops_the_notice_reveal_before_a_late_page_arrives() {
    let (mut rt, agent, key) = said_chat_window(Level::Conversation, false, false);
    press_open(&mut rt, &agent);
    wait(&mut rt, "the newest messages before scrolling", |rt| {
        visible(rt, NEWEST)
    });
    wait(&mut rt, "the page to be in flight", |rt| {
        rt.state.data.transcripts.of(&key).unwrap().reading_older
    });
    let [x, y, w, h] = rect_of(&rt, VIEWPORT).unwrap();
    rt.wheel_event(rune::WheelEvent::new(0., 120.).at(x + w / 2., y + h / 2.));
    wait(
        &mut rt,
        "the reveal to be dropped on a turn of the wheel",
        |rt| rt.state.windows.first().said_reveal.is_none(),
    );
    answer(&mut rt, &key, target_page());
    wait(&mut rt, "the late page to reach the chat", |rt| {
        rt.state
            .chat_reader(FIRST, PANE, &agent)
            .unwrap()
            .row_index("m1707:0")
            .is_some()
    });
    assert!(
        !visible(&rt, WORDS),
        "the late page pulled the chat to the notice"
    );
}
