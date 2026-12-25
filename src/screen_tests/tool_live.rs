//! A command's page, opened from its chat, as Chat Views recorded it while
//! the command ran (`fixtures/phone-reader-tool-live-v1`, with its
//! published page in `phone-reader-tool-live-v2`): which windows ask for
//! the chat's live watch, and how many reads each of its frames costs.
//!
//! Every read the dialog sends is recorded and answered by the test from
//! the recorded replies, and every live watch opened or closed is recorded,
//! with the frames played into it by its number: nothing is sent.

use std::path::Path;
use std::time::{Duration, Instant};

use alfonso_core::panes::call_dialog::CallId;
use alfonso_core::wire::tool_display::Read;
use alfonso_core::wire::transcript::{
    self, ExactMessage, Key as ChatKey, Message, Part, Readable, Transcript,
};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::ConnectionState;

use crate::chat::{levels::Level, pane::Chat};
use crate::dialog::Dialog;
use crate::screen_tests::settle;
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::shown::Shown;
use crate::source::call_dialog::live::Recorded as Watch;
use crate::source::call_dialog::{Recorded, Request};
use crate::state::App;

const CALL: &str = "ck_test";
const NEXT: &str = "ck_next";

fn fixture(set: &str, name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(set)
        .join(format!("{name}.json"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn v1(name: &str) -> Vec<u8> {
    fixture("phone-reader-tool-live-v1", name)
}

fn v2(name: &str) -> Vec<u8> {
    fixture("phone-reader-tool-live-v2", name)
}

/// The recorded command's message, and the same command again as the
/// chat's next message, called `NEXT`.
fn messages() -> [Message; 2] {
    let page = transcript::page(&v1("01-page")).unwrap();
    let first =
        page.messages
            .into_iter()
            .find(|message| {
                message.parts.iter().any(
                    |part| matches!(part, Part::Tool { call_key: Some(key), .. } if key == CALL),
                )
            })
            .expect("the recorded command");
    let mut next = first.clone();
    next.message_id = "m-next".into();
    next.ordinal = first.ordinal.map(|ordinal| ordinal + 1);
    for part in &mut next.parts {
        if let Part::Tool {
            call_key, call_id, ..
        } = part
        {
            *call_key = Some(NEXT.into());
            *call_id = Some("call_next".into());
        }
    }
    [first, next]
}

fn pin() -> String {
    json_of(&v1("02-views"))["result"]["views"]
        .as_object()
        .unwrap()
        .keys()
        .next()
        .unwrap()
        .clone()
}

fn json_of(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}

/// Gives the sample's first Alfonso the recorded chat, recording every
/// read and live watch the windows ask for. Returns the chat's key.
fn hold_chat(s: &mut App) -> ChatKey {
    hold_messages(s, messages())
}

/// The recorded command's message, and `NEXT`'s, as the runner stores them
/// once the commands ended.
fn ended_messages() -> [Message; 2] {
    messages().map(|mut message| {
        for part in &mut message.parts {
            if let Part::Tool {
                status,
                finished_at_ms,
                ..
            } = part
            {
                *status = Some("completed".into());
                *finished_at_ms = Some(1_793_500_062_200);
            }
        }
        message
    })
}

fn hold_messages(s: &mut App, messages: [Message; 2]) -> ChatKey {
    let agent = crate::rail::order(&s.model, None)[0];
    let (id, name) = (agent.id.clone(), agent.name.clone());
    s.show_alone(id.clone());
    let home: alfonso_core::wire::residence::Residence = serde_json::from_value(json!({
        "agentId": id, "activity": "idle", "pendingAskCount": 0,
        "residence": {"harness": "broca", "session": "alfonso:head", "state": "active"},
    }))
    .unwrap();
    s.data.residences.rows.insert(home.agent_id.clone(), home);
    let chat = Chat::from_messages(&messages, &name, Level::Everything, s.zone());
    s.chats.insert(id.clone(), chat);
    let mut transcript = Transcript::default();
    transcript.messages.extend(messages);
    transcript.readable = Readable::Ready;
    let key = s.data.chat_of(&id).unwrap();
    s.data.transcripts.hold_for_test(key.clone(), transcript);
    s.data.call_dialog_calls = Some(Vec::new());
    Shown::quiet(&mut s.data.shells).recorded = Some(Vec::new());
    s.data.call_live.recorded = Some(Vec::new());
    key
}

fn the_call() -> CallId {
    let [first, _] = messages();
    let part = first
        .parts
        .iter()
        .position(|part| matches!(part, Part::Tool { call_key: Some(key), .. } if key == CALL))
        .unwrap();
    CallId {
        message: first.message_id,
        part,
    }
}

fn views() -> Read {
    Read::Views(vec![pin()], Default::default())
}

fn page() -> Read {
    let digest = json_of(&v1("02-views"))["result"]["views"][pin()]["page"]
        .as_str()
        .unwrap()
        .to_owned();
    Read::Template(digest)
}

fn records(key: &ChatKey, call: &str) -> Read {
    Read::Records(key.clone(), vec![call.into()])
}

fn detail(key: &ChatKey, call: &str) -> Read {
    Read::Detail(key.clone(), call.into())
}

/// The page reads the window asked for so far that `kind` picks.
fn asked(rt: &Runtime<App>, kind: impl Fn(&Read) -> bool) -> usize {
    rt.state
        .data
        .call_dialog_calls
        .as_deref()
        .unwrap()
        .iter()
        .filter(|one| matches!(one, Recorded::Page(Request::Page(read), _) if kind(read)))
        .count()
}

fn asked_views(rt: &Runtime<App>) -> usize {
    asked(rt, |read| matches!(read, Read::Views(..)))
}

fn asked_of(rt: &Runtime<App>, wanted: &Read) -> usize {
    asked(rt, |read| read == wanted)
}

/// Answers the `nth` request of `read` (0 for the first, or the newest
/// when `None`). False when nothing waits for that answer any more.
fn answer_nth(rt: &Runtime<App>, read: &Read, nth: Option<usize>, reply: &[u8]) -> bool {
    let senders: Vec<_> = rt
        .state
        .data
        .call_dialog_calls
        .as_deref()
        .unwrap()
        .iter()
        .filter_map(|one| match one {
            Recorded::Page(Request::Page(asked), sender) if asked == read => Some(sender),
            _ => None,
        })
        .collect();
    let sender = match nth {
        Some(nth) => senders[nth],
        None => *senders
            .last()
            .unwrap_or_else(|| panic!("{read:?} was never asked")),
    };
    sender.send(Ok(reply.to_vec())).is_ok()
}

fn answer(rt: &Runtime<App>, read: &Read, reply: &[u8]) {
    assert!(answer_nth(rt, read, None, reply), "{read:?} waits no more");
}

/// Fails the newest request of `read`.
fn fail(rt: &Runtime<App>, read: &Read) {
    let sender = rt
        .state
        .data
        .call_dialog_calls
        .as_deref()
        .unwrap()
        .iter()
        .rev()
        .find_map(|one| match one {
            Recorded::Page(Request::Page(asked), sender) if asked == read => Some(sender),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{read:?} was never asked"));
    assert!(
        sender
            .send(Err("The link to the computer dropped.".into()))
            .is_ok()
    );
}

/// Answers every request of `read`, in every window.
fn answer_all(rt: &Runtime<App>, read: &Read, reply: &[u8]) {
    for one in rt.state.data.call_dialog_calls.as_deref().unwrap() {
        if let Recorded::Page(Request::Page(asked), sender) = one
            && asked == read
        {
            let _ = sender.send(Ok(reply.to_vec()));
        }
    }
}

/// Answers the open call's whole-message read.
fn answer_whole(rt: &Runtime<App>) {
    let [first, _] = messages();
    answer_whole_with(rt, first);
}

fn answer_whole_with(rt: &Runtime<App>, message: Message) {
    for one in rt.state.data.call_dialog_calls.as_deref().unwrap() {
        if let Recorded::Exact(Request::Exact(_, _, id), sender) = one
            && *id == message.message_id
        {
            let _ = sender.send(Ok(ExactMessage {
                message: message.clone(),
                unavailable: None,
            }));
        }
    }
}

/// Draws frames until `expected` holds, for at most two seconds.
#[track_caller]
fn reached(rt: &mut Runtime<App>, what: &str, expected: impl Fn(&Runtime<App>) -> bool) {
    let end = Instant::now() + Duration::from_secs(2);
    while !expected(rt) {
        assert!(Instant::now() < end, "never reached {what}");
        settle(rt, 1);
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn watching(rt: &Runtime<App>, key: &ChatKey) -> bool {
    rt.state.data.call_live.watching(key)
}

/// The live watches opened and closed since the last look.
fn watch_changes(rt: &mut Runtime<App>) -> Vec<&'static str> {
    let recorded = rt.state.data.call_live.recorded.as_mut().unwrap();
    std::mem::take(recorded)
        .into_iter()
        .map(|change| match change {
            Watch::Opened(..) => "open",
            Watch::Closed(..) => "close",
        })
        .collect()
}

/// Plays `frame` into the chat's open live watch, or into the watch
/// numbered `number` when given.
fn hear(rt: &mut Runtime<App>, key: &ChatKey, number: Option<u64>, frame: &[u8]) {
    let (key, frame) = (key.clone(), frame.to_vec());
    rt.update(move |s, _| {
        let number = number.unwrap_or_else(|| s.data.call_live.number(&key).unwrap());
        s.data.call_live.heard(&key, number, &frame);
    });
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

/// One window with the recorded command's page open and its first reads
/// answered, as the command runs: the start record, and live output at
/// seq 2. Its View watches the chat.
fn opened() -> (Runtime<App>, ChatKey) {
    let mut rt = crate::screen_tests::window_of((1180., 800.));
    let mut key = None;
    rt.update(|s, _| key = Some(hold_chat(s)));
    let key = key.unwrap();
    assert_eq!(key, ("broca".to_owned(), "alfonso:head".to_owned()));
    settle(&mut rt, 2);
    let (chat, id) = (key.clone(), the_call());
    rt.update(move |s, tx| assert!(crate::dialog::call::reopen(s, &chat, &id, tx)));
    reached(&mut rt, "the view asked for", |rt| asked_views(rt) == 1);
    answer_whole(&rt);
    answer(&rt, &views(), &v1("02-views"));
    reached(&mut rt, "the page's first reads asked for", |rt| {
        asked_of(rt, &detail(&key, CALL)) == 1
    });
    assert!(!watching(&rt, &key), "no template is held yet");
    answer(&rt, &page(), &v2("13-template-page"));
    answer(&rt, &records(&key, CALL), &v1("05-records-running"));
    answer(&rt, &detail(&key, CALL), &v1("07-detail-live"));
    reached(&mut rt, "the chat's live watch", |rt| watching(rt, &key));
    assert_eq!(watch_changes(&mut rt), ["open"]);
    (rt, key)
}

/// How many records and detail reads of the recorded command were asked.
fn counts(rt: &Runtime<App>, key: &ChatKey) -> (usize, usize) {
    (
        asked_of(rt, &records(key, CALL)),
        asked_of(rt, &detail(key, CALL)),
    )
}

#[test]
fn a_view_reads_once_for_each_notice_until_its_page_is_final_then_lets_the_watch_go() {
    let (mut rt, key) = opened();
    assert_eq!(counts(&rt, &key), (1, 1));
    assert_eq!((asked_views(&rt), asked_of(&rt, &page())), (1, 1));

    // The watch's opening frame is its catch-up.
    hear(&mut rt, &key, None, &v1("03-watch-open"));
    reached(&mut rt, "the catch-up's reads", |rt| {
        counts(rt, &key) == (2, 2)
    });
    // The same notice again, while those reads are on their way, asks for
    // exactly one more of each once they land: the bytes of 04, 08 and 10
    // are the same.
    for frame in ["04-watch-start", "08-watch-record", "10-watch-detail"] {
        hear(&mut rt, &key, None, &v1(frame));
    }
    settle(&mut rt, 4);
    assert_eq!(counts(&rt, &key), (2, 2), "one read of each kind at a time");
    answer(&rt, &records(&key, CALL), &v1("05-records-running"));
    answer(&rt, &detail(&key, CALL), &v1("07-detail-live"));
    reached(&mut rt, "one more of each", |rt| counts(rt, &key) == (3, 3));
    answer(&rt, &records(&key, CALL), &v1("05-records-running"));
    answer(&rt, &detail(&key, CALL), &v1("07-detail-live"));
    settle(&mut rt, 6);
    assert_eq!(counts(&rt, &key), (3, 3), "and no more");

    // Live output the page already holds asks for nothing; newer output
    // asks for the detail alone.
    hear(&mut rt, &key, None, &v1("06-watch-live"));
    settle(&mut rt, 4);
    assert_eq!(counts(&rt, &key), (3, 3));
    hear(&mut rt, &key, None, br#"{"callKey":"ck_test","liveSeq":3}"#);
    reached(&mut rt, "the newer output read", |rt| {
        counts(rt, &key) == (3, 4)
    });
    answer(&rt, &detail(&key, CALL), &v1("07-detail-live"));

    // The command ends: its record and final detail end the listening, and
    // the watch closes.
    hear(&mut rt, &key, None, &v1("10-watch-detail"));
    reached(&mut rt, "the final reads", |rt| counts(rt, &key) == (4, 5));
    let number = rt.state.data.call_live.number(&key);
    answer(&rt, &records(&key, CALL), &v1("09-records-ended"));
    answer(&rt, &detail(&key, CALL), &v1("11-detail"));
    reached(&mut rt, "the watch let go", |rt| !watching(rt, &key));
    assert_eq!(watch_changes(&mut rt), ["close"]);
    // What the closed watch still says reaches nothing, and a quiet window
    // asks for nothing more.
    hear(&mut rt, &key, number, &v1("03-watch-open"));
    settle(&mut rt, 10);
    assert_eq!(counts(&rt, &key), (4, 5));
    assert_eq!((asked_views(&rt), asked_of(&rt, &page())), (1, 1));
    assert_eq!(watch_changes(&mut rt), Vec::<&str>::new());
}

#[test]
fn a_refresh_that_keeps_failing_reads_once_for_each_notice_and_shows_no_error() {
    let (mut rt, key) = opened();
    for round in 1..=3 {
        hear(&mut rt, &key, None, &v1("04-watch-start"));
        reached(&mut rt, "the notice's reads", |rt| {
            counts(rt, &key) == (1 + round, 1 + round)
        });
        fail(&rt, &records(&key, CALL));
        fail(&rt, &detail(&key, CALL));
        settle(&mut rt, 8);
        assert_eq!(
            counts(&rt, &key),
            (1 + round, 1 + round),
            "a failed refresh asked again by itself"
        );
    }
    let Some(Dialog::Call(opened)) = &*rt.state.windows.first().dialog else {
        panic!("the call is open");
    };
    assert!(
        opened.reads.errors.is_empty(),
        "a refresh's failure stood over the page"
    );
    assert!(watching(&rt, &key), "the page still listens");
}

#[test]
fn raw_and_tool_never_watch_and_a_return_to_view_checks_the_page_again() {
    let (mut rt, key) = opened();
    let number = rt.state.data.call_live.number(&key);
    press(&mut rt, Key::Text("2".into()));
    reached(&mut rt, "Raw letting the watch go", |rt| {
        !watching(rt, &key)
    });
    assert_eq!(watch_changes(&mut rt), ["close"]);
    hear(&mut rt, &key, number, &v1("04-watch-start"));
    press(&mut rt, Key::Text("3".into()));
    settle(&mut rt, 6);
    assert!(!watching(&rt, &key), "Tool watches nothing");
    assert_eq!(counts(&rt, &key), (1, 1), "nothing heard while away");
    assert_eq!(watch_changes(&mut rt), Vec::<&str>::new());

    // Back on View the watch opens again, and the page checks what it
    // holds once more: the view past the cache, the records and the
    // detail. The template it holds is not read again.
    press(&mut rt, Key::Text("1".into()));
    reached(&mut rt, "the watch again", |rt| watching(rt, &key));
    assert_eq!(watch_changes(&mut rt), ["open"]);
    reached(&mut rt, "the return's reads", |rt| {
        counts(rt, &key) == (2, 2) && asked_views(rt) == 2
    });
    assert_eq!(asked_of(&rt, &page()), 1);
    assert_eq!(
        asked_of(&rt, &views()),
        1,
        "the second views read names the revision held, past the cache"
    );
    // The new watch's catch-up, while those reads are on their way, asks
    // for one more of each after they land.
    hear(&mut rt, &key, None, &v1("03-watch-open"));
    settle(&mut rt, 3);
    answer(&rt, &records(&key, CALL), &v1("05-records-running"));
    answer(&rt, &detail(&key, CALL), &v1("07-detail-live"));
    reached(&mut rt, "one catch-up of each", |rt| {
        counts(rt, &key) == (3, 3)
    });
    answer(&rt, &records(&key, CALL), &v1("05-records-running"));
    answer(&rt, &detail(&key, CALL), &v1("07-detail-live"));
    settle(&mut rt, 6);
    assert_eq!(counts(&rt, &key), (3, 3));
}

#[test]
fn a_page_with_no_template_of_its_own_never_watches() {
    let mut rt = crate::screen_tests::window_of((1180., 800.));
    let mut key = None;
    rt.update(|s, _| key = Some(hold_chat(s)));
    let key = key.unwrap();
    let (chat, id) = (key.clone(), the_call());
    rt.update(move |s, tx| assert!(crate::dialog::call::reopen(s, &chat, &id, tx)));
    reached(&mut rt, "the view asked for", |rt| asked_views(rt) == 1);
    answer_whole(&rt);
    let mut reply = json_of(&v1("02-views"));
    reply["result"]["views"][pin()]
        .as_object_mut()
        .unwrap()
        .remove("page");
    answer(&rt, &views(), &serde_json::to_vec(&reply).unwrap());
    reached(&mut rt, "the view held", |rt| {
        let Some(Dialog::Call(opened)) = &*rt.state.windows.first().dialog else {
            return false;
        };
        opened.reads.display.pin(&pin()).is_some()
    });
    for tab in ["1", "2", "1"] {
        press(&mut rt, Key::Text(tab.into()));
    }
    settle(&mut rt, 6);
    assert!(!watching(&rt, &key));
    assert_eq!(watch_changes(&mut rt), Vec::<&str>::new());
    assert_eq!(counts(&rt, &key), (0, 0));
}

#[test]
fn a_dropped_link_hands_each_read_on_its_way_to_the_next_and_the_old_reply_lands_nowhere() {
    let (mut rt, key) = opened();
    hear(&mut rt, &key, None, &v1("03-watch-open"));
    reached(&mut rt, "the catch-up's reads", |rt| {
        counts(rt, &key) == (2, 2)
    });
    let old = rt.state.data.call_live.number(&key);
    rt.update(|s, _| {
        crate::source::connection::connection_changed(&mut s.data, ConnectionState::Dropped);
        crate::source::connection::connection_changed(
            &mut s.data,
            ConnectionState::Restored { epoch: 2 },
        );
    });
    // Each read on its way is asked for once more on the new link, and
    // the watch opens again there.
    reached(&mut rt, "the reads asked again", |rt| {
        counts(rt, &key) == (3, 3)
    });
    reached(&mut rt, "the watch again", |rt| {
        rt.state.data.call_live.number(&key) != old && watching(rt, &key)
    });
    assert_eq!(watch_changes(&mut rt), ["close", "open"]);
    // The old link's replies land nowhere: no one waits for them.
    assert!(!answer_nth(
        &rt,
        &records(&key, CALL),
        Some(1),
        &v1("09-records-ended")
    ));
    assert!(!answer_nth(
        &rt,
        &detail(&key, CALL),
        Some(1),
        &v1("11-detail")
    ));
    hear(&mut rt, &key, old, &v1("04-watch-start"));
    // Nor did they finish the new reads: a notice now waits for those,
    // and asks for exactly one more of each once they land.
    hear(&mut rt, &key, None, &v1("04-watch-start"));
    settle(&mut rt, 4);
    assert_eq!(counts(&rt, &key), (3, 3));
    answer(&rt, &records(&key, CALL), &v1("05-records-running"));
    answer(&rt, &detail(&key, CALL), &v1("07-detail-live"));
    reached(&mut rt, "one more of each", |rt| counts(rt, &key) == (4, 4));
    answer(&rt, &records(&key, CALL), &v1("05-records-running"));
    answer(&rt, &detail(&key, CALL), &v1("07-detail-live"));
    settle(&mut rt, 6);
    assert_eq!(counts(&rt, &key), (4, 4));
}

#[test]
fn a_read_on_its_way_for_a_call_stepped_away_from_lands_nowhere() {
    let (mut rt, key) = opened();
    hear(&mut rt, &key, None, &v1("03-watch-open"));
    reached(&mut rt, "the catch-up's reads", |rt| {
        counts(rt, &key) == (2, 2)
    });
    press(&mut rt, Key::Right);
    // The next call shows once its whole message and its page's first
    // reads are answered, whether read ahead or after the step.
    let [_, next] = messages();
    reached(&mut rt, "the next call shown", |rt| {
        for one in rt.state.data.call_dialog_calls.as_deref().unwrap() {
            match one {
                Recorded::Exact(Request::Exact(_, _, id), sender) if *id == next.message_id => {
                    let _ = sender.send(Ok(ExactMessage {
                        message: next.clone(),
                        unavailable: None,
                    }));
                }
                Recorded::Page(Request::Page(read), sender) if *read == records(&key, NEXT) => {
                    let _ = sender.send(Ok(v1("05-records-running")));
                }
                Recorded::Page(Request::Page(read), sender) if *read == detail(&key, NEXT) => {
                    let _ = sender.send(Ok(v1("07-detail-live")));
                }
                _ => {}
            }
        }
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Call(opened))
            if opened.pending_step.is_none() && opened.id.message == next.message_id)
    });
    assert!(!answer_nth(
        &rt,
        &records(&key, CALL),
        Some(1),
        &v1("09-records-ended")
    ));
    assert!(!answer_nth(
        &rt,
        &detail(&key, CALL),
        Some(1),
        &v1("11-detail")
    ));
    // The call stepped from is now read ahead as a neighbour, with reads
    // of its own. What the watch says now is heard only for the call
    // shown: none of it reads the one stepped from.
    settle(&mut rt, 6);
    let before = counts(&rt, &key);
    reached(&mut rt, "the chat's watch, for the call shown", |rt| {
        watching(rt, &key)
    });
    let next_before = asked_of(&rt, &records(&key, NEXT));
    hear(&mut rt, &key, None, &v1("03-watch-open"));
    reached(&mut rt, "the shown call's catch-up", |rt| {
        answer_all(rt, &records(&key, NEXT), &v1("05-records-running"));
        answer_all(rt, &detail(&key, NEXT), &v1("07-detail-live"));
        asked_of(rt, &records(&key, NEXT)) > next_before
    });
    settle(&mut rt, 6);
    assert_eq!(counts(&rt, &key), before);
}

#[test]
fn two_windows_on_one_chat_share_its_watch_until_the_last_one_closes() {
    let (mut rt, b) = two_windows();
    let mut key = None;
    rt.update(|s, _| key = Some(hold_chat(s)));
    let key = key.unwrap();
    settle(&mut rt, 2);
    for window in [None, Some(b.clone())] {
        let (chat, id) = (key.clone(), the_call());
        let open = move |s: &mut App, tx: &mut rune::Tx| {
            assert!(crate::dialog::call::reopen(s, &chat, &id, tx));
        };
        match window {
            None => rt.update(open),
            Some(b) => in_window(&mut rt, &b, open),
        }
    }
    let both = |rt: &mut Runtime<App>, b: &str| {
        settle(rt, 1);
        rt.with_window(b, |window| settle(window, 1));
    };
    let until = |rt: &mut Runtime<App>, what: &str, done: &dyn Fn(&Runtime<App>) -> bool| {
        let end = Instant::now() + Duration::from_secs(2);
        while !done(rt) {
            assert!(Instant::now() < end, "never reached {what}");
            both(rt, &b);
            std::thread::sleep(Duration::from_millis(3));
        }
    };
    until(&mut rt, "both views asked for", &|rt| asked_views(rt) == 2);
    answer_whole(&rt);
    answer_all(&rt, &views(), &v1("02-views"));
    until(&mut rt, "both pages' first reads", &|rt| {
        asked_of(rt, &detail(&key, CALL)) == 2
    });
    answer_all(&rt, &page(), &v2("13-template-page"));
    answer_all(&rt, &records(&key, CALL), &v1("05-records-running"));
    answer_all(&rt, &detail(&key, CALL), &v1("07-detail-live"));
    until(&mut rt, "one watch for both", &|rt| watching(rt, &key));
    for _ in 0..4 {
        both(&mut rt, &b);
    }
    assert_eq!(watch_changes(&mut rt), ["open"]);

    // One frame: each window's page reads once.
    hear(&mut rt, &key, None, &v1("04-watch-start"));
    until(&mut rt, "each window's reads", &|rt| {
        counts(rt, &key) == (4, 4)
    });

    // One window leaves its View: the other keeps the watch.
    in_window(&mut rt, &b, |s, tx| s.close_dialog(tx.window_key()));
    for _ in 0..4 {
        both(&mut rt, &b);
    }
    assert!(watching(&rt, &key));
    assert_eq!(watch_changes(&mut rt), Vec::<&str>::new());
    // The last one closes, and so does the watch.
    rt.update(|s, tx| s.close_dialog(tx.window_key()));
    until(&mut rt, "the watch let go", &|rt| !watching(rt, &key));
    assert_eq!(watch_changes(&mut rt), ["close"]);
}

/// A page of the recorded command's view that draws what each of its reads
/// brings: the start record and then the record, the live output and then
/// the final detail. The published page draws only the output, as plain
/// text, which the command's built-in view stands in front of; this page is
/// written in this build's catalog and served by its digest as the
/// published one is.
const WATCHED: &str = "<Facts>\n\
    <Fact label=\"Started as\" value={view.start.description} />\n\
    <Fact label=\"Recorded as\" value={view.record.description} />\n\
    </Facts>\n\
    <Fold text={view.detail.output ?? view.live.output ?? \"No output yet.\"} />\n";

/// The template read of [`WATCHED`], the views reply naming it, and the
/// template reply.
fn watched_page() -> (Read, Vec<u8>, Vec<u8>) {
    let mut document = json_of(&v2("13-template-page"))["result"]["template"].clone();
    document["source"] = json!(WATCHED);
    let digest = alfonso_core::wire::tool_display::template_digest(&document);
    let mut views = json_of(&v1("02-views"));
    views["result"]["views"][pin()]["page"] = json!(digest);
    (
        Read::Template(digest),
        serde_json::to_vec(&views).unwrap(),
        serde_json::to_vec(&json!({"result": {"template": document}})).unwrap(),
    )
}

/// The recorded view at a later revision, naming the same page.
fn grown_views() -> Vec<u8> {
    let mut views = json_of(&v1("02-views"));
    views["result"]["views"][pin()]["templateRevision"] = json!(2);
    serde_json::to_vec(&views).unwrap()
}

/// The views read that checks the call's view past every cache, naming
/// the revision held.
fn checked_views(revision: u64) -> Read {
    Read::Views(vec![pin()], [(pin(), revision)].into())
}

fn shows(rt: &Runtime<App>, text: &str) -> bool {
    rt.elements()
        .iter()
        .any(|el| !el.exiting && el.text.as_deref().is_some_and(|words| words.contains(text)))
}

fn page_drawn(rt: &Runtime<App>) -> bool {
    rt.elements().iter().any(|el| {
        !el.exiting
            && el
                .key
                .as_deref()
                .is_some_and(|key| key.starts_with("call-page-"))
    })
}

/// Draws frames until `done` holds, for at most two seconds; at every
/// frame the provider page stays drawn, with no read over it.
#[track_caller]
fn page_stays_until(rt: &mut Runtime<App>, what: &str, done: impl Fn(&Runtime<App>) -> bool) {
    let end = Instant::now() + Duration::from_secs(2);
    loop {
        assert!(page_drawn(rt), "the page went away before {what}");
        assert!(
            !shows(rt, "Reading the view…"),
            "a read stood over the page before {what}"
        );
        if done(rt) {
            return;
        }
        assert!(Instant::now() < end, "never reached {what}");
        settle(rt, 1);
        std::thread::sleep(Duration::from_millis(3));
    }
}

/// What the window's Copy takes now.
fn copy(rt: &mut Runtime<App>, clipboard: &rune::clipboard::MemoryClipboard) -> String {
    clipboard.set_text("nothing copied");
    press(rt, Key::Text("c".into()));
    clipboard.content().unwrap().text().to_owned()
}

fn close(rt: &mut Runtime<App>) {
    rt.update(|s, tx| s.close_dialog(tx.window_key()));
    settle(rt, 4);
}

fn open_again(rt: &mut Runtime<App>, key: &ChatKey) {
    let (chat, id) = (key.clone(), the_call());
    rt.update(move |s, tx| assert!(crate::dialog::call::reopen(s, &chat, &id, tx)));
}

fn opened_reads(rt: &Runtime<App>) -> &crate::source::call_dialog::Reads {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Call(opened)) => &opened.reads,
        _ => panic!("the call is open"),
    }
}

#[test]
fn the_view_takes_the_start_the_live_output_the_record_and_the_detail_in_place() {
    let mut rt = crate::screen_tests::window_of((1180., 800.));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let mut key = None;
    rt.update(|s, _| key = Some(hold_chat(s)));
    let key = key.unwrap();
    settle(&mut rt, 2);
    open_again(&mut rt, &key);
    reached(&mut rt, "the view asked for", |rt| asked_views(rt) == 1);
    answer_whole(&rt);
    settle(&mut rt, 2);
    // Raw shows the call as the chat holds it, before any page read.
    press(&mut rt, Key::Text("2".into()));
    let raw = copy(&mut rt, &clipboard);
    press(&mut rt, Key::Text("1".into()));

    // The first reads: the start record, and no output yet.
    let (template, views_reply, template_reply) = watched_page();
    answer(&rt, &views(), &views_reply);
    reached(&mut rt, "the page's first reads asked for", |rt| {
        asked_of(rt, &detail(&key, CALL)) == 1
    });
    answer(&rt, &template, &template_reply);
    answer(&rt, &records(&key, CALL), &v1("05-records-running"));
    answer(&rt, &detail(&key, CALL), br#"{"result":{}}"#);
    reached(&mut rt, "the start drawn", |rt| {
        shows(rt, "Started as") && shows(rt, "No output yet.") && watching(rt, &key)
    });

    // Live output: the page keeps what it shows until the reply lands.
    hear(&mut rt, &key, None, &v1("06-watch-live"));
    page_stays_until(&mut rt, "the live output read", |rt| {
        counts(rt, &key) == (1, 2)
    });
    answer(&rt, &detail(&key, CALL), &v1("07-detail-live"));
    page_stays_until(&mut rt, "the live output", |rt| shows(rt, "test a ... ok"));
    assert!(!shows(&rt, "No output yet."));
    assert_eq!(
        copy(&mut rt, &clipboard)
            .matches("running 12 tests")
            .count(),
        1
    );

    // The record takes the start's place.
    hear(&mut rt, &key, None, &v1("08-watch-record"));
    page_stays_until(&mut rt, "the record's reads", |rt| {
        counts(rt, &key) == (2, 3)
    });
    answer(&rt, &records(&key, CALL), &v1("09-records-ended"));
    answer(&rt, &detail(&key, CALL), &v1("07-detail-live"));
    page_stays_until(&mut rt, "the record", |rt| {
        shows(rt, "Recorded as") && !shows(rt, "Started as")
    });

    // A refresh that fails leaves the page as it was, with no error.
    hear(&mut rt, &key, None, &v1("08-watch-record"));
    page_stays_until(&mut rt, "the refresh", |rt| counts(rt, &key) == (3, 4));
    fail(&rt, &records(&key, CALL));
    fail(&rt, &detail(&key, CALL));
    page_stays_until(&mut rt, "the failed refresh", |rt| {
        !opened_reads(rt).reading_page()
    });
    settle(&mut rt, 4);
    assert!(page_drawn(&rt) && shows(&rt, "test a ... ok") && shows(&rt, "Recorded as"));
    assert!(opened_reads(&rt).errors.is_empty());
    assert!(!shows(&rt, "The link to the computer dropped."));

    // The final detail replaces the live output, and the watch lets go.
    hear(&mut rt, &key, None, &v1("10-watch-detail"));
    page_stays_until(&mut rt, "the detail's reads", |rt| {
        counts(rt, &key) == (4, 5)
    });
    answer(&rt, &records(&key, CALL), &v1("09-records-ended"));
    answer(&rt, &detail(&key, CALL), &v1("11-detail"));
    page_stays_until(&mut rt, "the final detail", |rt| {
        shows(rt, "12 passed") && !watching(rt, &key)
    });
    let copied = copy(&mut rt, &clipboard);
    assert_eq!(copied.matches("running 12 tests").count(), 1);
    assert!(copied.contains("test result: ok. 12 passed"));

    press(&mut rt, Key::Text("2".into()));
    assert_eq!(copy(&mut rt, &clipboard), raw, "Raw changed with the page");
    assert_eq!(counts(&rt, &key), (4, 5));
}

#[test]
fn a_settled_call_opens_again_from_the_cache_and_reads_nothing() {
    let mut rt = crate::screen_tests::window_of((1180., 800.));
    let mut key = None;
    rt.update(|s, _| key = Some(hold_messages(s, ended_messages())));
    let key = key.unwrap();
    settle(&mut rt, 2);
    open_again(&mut rt, &key);
    reached(&mut rt, "the view asked for", |rt| asked_views(rt) == 1);
    let [first, _] = ended_messages();
    answer_whole_with(&rt, first);
    answer(&rt, &views(), &v1("02-views"));
    reached(&mut rt, "the page's first reads asked for", |rt| {
        asked_of(rt, &detail(&key, CALL)) == 1
    });
    answer(&rt, &page(), &v2("13-template-page"));
    answer(&rt, &records(&key, CALL), &v1("09-records-ended"));
    answer(&rt, &detail(&key, CALL), &v1("11-detail"));
    reached(&mut rt, "the page read", |rt| {
        !opened_reads(rt).reading_page()
    });
    settle(&mut rt, 6);
    assert!(!watching(&rt, &key), "a settled page has nothing to hear");
    let sent = |rt: &Runtime<App>| {
        let whole = rt
            .state
            .data
            .call_dialog_calls
            .as_deref()
            .unwrap()
            .iter()
            .filter(|one| {
                matches!(one, Recorded::Exact(Request::Exact(_, _, id), _) if *id == the_call().message)
            })
            .count();
        (
            whole,
            asked_views(rt),
            asked_of(rt, &page()),
            counts(rt, &key),
        )
    };
    let before = sent(&rt);
    assert_eq!(before, (1, 1, 1, (1, 1)));

    close(&mut rt);
    open_again(&mut rt, &key);
    reached(&mut rt, "the page drawn from the cache", |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Call(opened))
            if opened.pending_step.is_none() && !opened.reads.reading_page())
    });
    settle(&mut rt, 10);
    assert_eq!(sent(&rt), before, "a settled call was read again");
    assert!(!watching(&rt, &key));
    assert_eq!(watch_changes(&mut rt), Vec::<&str>::new());
}

#[test]
fn a_running_call_opened_again_checks_its_view_once_past_the_cache() {
    let (mut rt, key) = opened();
    close(&mut rt);
    reached(&mut rt, "the watch let go", |rt| !watching(rt, &key));

    // Opened again, it reads its records and detail, and checks its view
    // once past the cache, naming the revision held. Its template is held.
    open_again(&mut rt, &key);
    reached(&mut rt, "the reads of the return", |rt| {
        counts(rt, &key) == (2, 2) && asked_of(rt, &checked_views(1)) == 1
    });
    answer_whole(&rt);
    answer(&rt, &checked_views(1), &grown_views());
    answer(&rt, &records(&key, CALL), &v1("05-records-running"));
    answer(&rt, &detail(&key, CALL), &v1("07-detail-live"));
    // The view grew: the records are read once more under it.
    reached(&mut rt, "the records under the grown view", |rt| {
        counts(rt, &key) == (3, 2)
    });
    answer(&rt, &records(&key, CALL), &v1("05-records-running"));
    reached(&mut rt, "the watch again", |rt| watching(rt, &key));
    settle(&mut rt, 6);
    assert_eq!(counts(&rt, &key), (3, 2));
    assert_eq!(
        (asked_of(&rt, &views()), asked_of(&rt, &page())),
        (1, 1),
        "only the check went past the cache"
    );
    assert_eq!(asked_views(&rt), 2);

    // The grown view is what the next open starts from.
    close(&mut rt);
    open_again(&mut rt, &key);
    reached(&mut rt, "the next return's reads", |rt| {
        counts(rt, &key) == (4, 3) && asked_of(rt, &checked_views(2)) == 1
    });
    settle(&mut rt, 6);
    assert_eq!(asked_views(&rt), 3);
    assert_eq!(asked_of(&rt, &page()), 1);
}

#[test]
fn a_call_read_ahead_while_it_ran_is_checked_again_once_it_is_shown() {
    let (mut rt, key) = opened();
    let [_, next] = messages();
    // The call after it is read ahead: its view and page come from the
    // cache, its records serve a start, and it has no detail yet.
    let records_next = String::from_utf8(v1("05-records-running"))
        .unwrap()
        .replace(CALL, NEXT);
    reached(&mut rt, "the next call read ahead", |rt| {
        for one in rt.state.data.call_dialog_calls.as_deref().unwrap() {
            match one {
                Recorded::Exact(Request::Exact(_, _, id), sender) if *id == next.message_id => {
                    let _ = sender.send(Ok(ExactMessage {
                        message: next.clone(),
                        unavailable: None,
                    }));
                }
                Recorded::Page(Request::Page(read), sender) if *read == records(&key, NEXT) => {
                    let _ = sender.send(Ok(records_next.clone().into_bytes()));
                }
                Recorded::Page(Request::Page(read), sender) if *read == detail(&key, NEXT) => {
                    let _ = sender.send(Ok(br#"{"result":{}}"#.to_vec()));
                }
                _ => {}
            }
        }
        asked_of(rt, &detail(&key, NEXT)) == 1
    });
    settle(&mut rt, 6);
    assert_eq!(
        (
            asked_of(&rt, &records(&key, NEXT)),
            asked_of(&rt, &checked_views(1))
        ),
        (1, 0)
    );

    // Shown, it checks its view past the cache once and reads its records
    // and detail again: what was read ahead of time does not hold it.
    press(&mut rt, Key::Right);
    reached(&mut rt, "the next call's check", |rt| {
        asked_of(rt, &checked_views(1)) == 1
            && asked_of(rt, &records(&key, NEXT)) == 2
            && asked_of(rt, &detail(&key, NEXT)) == 2
    });
    answer(&rt, &checked_views(1), &v1("02-views"));
    answer(&rt, &records(&key, NEXT), records_next.as_bytes());
    answer(&rt, &detail(&key, NEXT), &v1("07-detail-live"));
    settle(&mut rt, 8);
    assert_eq!(asked_of(&rt, &checked_views(1)), 1);
    assert_eq!(asked_of(&rt, &records(&key, NEXT)), 2);
    assert_eq!(asked_of(&rt, &detail(&key, NEXT)), 2);
    assert_eq!(asked_of(&rt, &page()), 1, "the held page is not read again");
}

#[test]
fn a_link_replaced_with_nothing_on_its_way_reads_only_for_the_new_watch() {
    let (mut rt, key) = opened();
    let old = rt.state.data.call_live.number(&key);
    rt.update(|s, _| {
        crate::source::connection::connection_changed(&mut s.data, ConnectionState::Dropped);
        crate::source::connection::connection_changed(
            &mut s.data,
            ConnectionState::Restored { epoch: 2 },
        );
    });
    reached(&mut rt, "the watch on the new link", |rt| {
        rt.state.data.call_live.number(&key) != old && watching(rt, &key)
    });
    assert_eq!(watch_changes(&mut rt), ["close", "open"]);
    settle(&mut rt, 6);
    assert_eq!(
        counts(&rt, &key),
        (1, 1),
        "nothing was on its way to ask again"
    );
    assert_eq!(asked_views(&rt), 1);

    // The old watch's frame reaches nothing; the new one's catch-up reads
    // once, and its replies land over the new link and settle the page.
    hear(&mut rt, &key, old, &v1("03-watch-open"));
    settle(&mut rt, 4);
    assert_eq!(counts(&rt, &key), (1, 1));
    hear(&mut rt, &key, None, &v1("03-watch-open"));
    reached(&mut rt, "the catch-up's reads", |rt| {
        counts(rt, &key) == (2, 2)
    });
    answer(&rt, &records(&key, CALL), &v1("09-records-ended"));
    answer(&rt, &detail(&key, CALL), &v1("11-detail"));
    reached(&mut rt, "the page settled", |rt| !watching(rt, &key));
    settle(&mut rt, 6);
    assert_eq!(counts(&rt, &key), (2, 2));
}

#[test]
fn a_call_closed_with_a_read_on_its_way_is_checked_again_when_opened() {
    let mut rt = crate::screen_tests::window_of((1180., 800.));
    let mut key = None;
    rt.update(|s, _| key = Some(hold_chat(s)));
    let key = key.unwrap();
    settle(&mut rt, 2);
    open_again(&mut rt, &key);
    reached(&mut rt, "the view asked for", |rt| asked_views(rt) == 1);
    answer_whole(&rt);
    answer(&rt, &views(), &v1("02-views"));
    reached(&mut rt, "the page's first reads asked for", |rt| {
        asked_of(rt, &detail(&key, CALL)) == 1
    });
    answer(&rt, &page(), &v2("13-template-page"));
    answer(&rt, &records(&key, CALL), &v1("05-records-running"));
    settle(&mut rt, 4);
    close(&mut rt);

    open_again(&mut rt, &key);
    reached(&mut rt, "the reads of the return", |rt| {
        counts(rt, &key) == (2, 2) && asked_of(rt, &checked_views(1)) == 1
    });
    // The detail read the closed window sent lands nowhere.
    assert!(!answer_nth(
        &rt,
        &detail(&key, CALL),
        Some(0),
        &v1("07-detail-live")
    ));
    settle(&mut rt, 6);
    assert_eq!(counts(&rt, &key), (2, 2));
    assert_eq!((asked_views(&rt), asked_of(&rt, &page())), (2, 1));
}

mod named_reads;
mod search_titles;
