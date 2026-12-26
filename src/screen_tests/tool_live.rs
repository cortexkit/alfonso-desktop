//! A command's page, opened from its chat, with the records and the detail that
//! Chat Views recorded while the command ran and once it had ended
//! (`fixtures/phone-reader-tool-live-v1`, with its
//! published page in `phone-reader-tool-live-v2`): how many reads the page costs as
//! the command's entry in the chat's list changes.
//!
//! Every read the dialog sends is recorded and answered by the test from
//! the recorded replies: nothing is sent.

use std::path::Path;
use std::time::{Duration, Instant};

use alfonso_core::panes::call_dialog::CallId;
use alfonso_core::wire::tool_display::Read;
use alfonso_core::wire::transcript::{self, ExactMessage, Key as ChatKey, Message, Part};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::ConnectionState;

use crate::dialog::Dialog;
use crate::screen_tests::settle;
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::shown::Shown;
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
    let first = transcript::page_messages(&v1("01-page"))
        .into_iter()
        .find(|message| {
            message
                .parts
                .iter()
                .any(|part| matches!(part, Part::Tool { call_key: Some(key), .. } if key == CALL))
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

/// Gives the sample's first Alfonso the recorded chat with the command running,
/// recording every read the windows ask for. Returns the chat's key.
fn hold_chat(s: &mut App) -> ChatKey {
    let key = hold_messages(s, messages());
    for call in [CALL, NEXT] {
        s.data.record_call(&key, call, running());
    }
    key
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
    let id = agent.id.clone();
    s.show_alone(id.clone());
    let home: alfonso_core::wire::residence::Residence = serde_json::from_value(json!({
        "agentId": id, "activity": "idle", "pendingAskCount": 0,
        "residence": {"harness": "broca", "session": "alfonso:head", "state": "active"},
    }))
    .unwrap();
    s.data.residences.rows.insert(home.agent_id.clone(), home);
    let key = s.data.chat_of(&id).unwrap();
    s.data.hold_messages(&key, &messages);
    s.data.call_dialog_calls = Some(Vec::new());
    Shown::quiet(&mut s.data.shells).recorded = Some(Vec::new());
    key
}

/// What Chat Views says of the command in the reply `name`.
fn recorded(name: &str) -> Value {
    json_of(&v1(name))["result"]["calls"][CALL].clone()
}

/// While the command runs: its start record, and no detail.
fn running() -> Value {
    recorded("05-records-running")
}

/// The command ended: its record, and that its detail can be read.
fn ended() -> Value {
    let mut ended = recorded("09-records-ended");
    ended["detail"] = true.into();
    ended["start"] = Value::Null;
    ended
}

/// Puts these members on the entry of `call`.
#[track_caller]
fn change(rt: &mut Runtime<App>, key: &ChatKey, call: &str, members: Value) {
    let (key, call) = (key.clone(), call.to_owned());
    rt.update(move |s, _| {
        s.data.record_call(&key, &call, members);
        s.wake_for_poll();
    });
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

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

/// One window with the recorded command's page open and its first reads
/// answered, as the command runs: its start record is on its entry, and there is no
/// detail to read.
fn opened() -> (Runtime<App>, ChatKey) {
    let mut rt = crate::screen_tests::window_of((1180., 800.));
    let mut key = None;
    rt.update(|s, _| key = Some(hold_chat(s)));
    let key = key.unwrap();
    assert_eq!(key, ("broca".to_owned(), "alfonso:head".to_owned()));
    settle(&mut rt, 2);
    open_again(&mut rt, &key);
    reached(&mut rt, "the view asked for", |rt| asked_views(rt) == 1);
    answer_whole(&rt);
    answer(&rt, &views(), &v1("02-views"));
    reached(&mut rt, "the page's template asked for", |rt| {
        asked_of(rt, &page()) == 1
    });
    answer(&rt, &page(), &v2("13-template-page"));
    reached(&mut rt, "the page read", |rt| {
        !opened_reads(rt).reading_page()
    });
    settle(&mut rt, 4);
    assert_eq!(details(&rt, &key), 0, "a running command has no detail");
    (rt, key)
}

/// How many reads of the recorded command's detail were asked.
fn details(rt: &Runtime<App>, key: &ChatKey) -> usize {
    asked_of(rt, &detail(key, CALL))
}

/// Everything of the page the windows asked for, but for the view and the template.
fn asked_beside(rt: &Runtime<App>) -> usize {
    asked(rt, |read| {
        !matches!(read, Read::Views(..) | Read::Template(_))
    })
}

#[test]
fn a_call_that_ends_has_its_detail_read_once_and_nothing_else() {
    let (mut rt, key) = opened();
    // A change while it runs brings what it brings by itself.
    let started = json!({"description": "Run the module tests again"});
    change(&mut rt, &key, CALL, json!({"start": started}));
    settle(&mut rt, 6);
    assert_eq!(asked_beside(&rt), 0);

    // The record comes before the detail is stored.
    let mut record = ended();
    record["detail"] = false.into();
    change(&mut rt, &key, CALL, record);
    settle(&mut rt, 6);
    assert_eq!(asked_beside(&rt), 0);
    change(&mut rt, &key, CALL, ended());
    reached(&mut rt, "the detail asked for", |rt| details(rt, &key) == 1);
    // Whatever else changes while it is on its way is answered by it.
    change(&mut rt, &key, CALL, json!({"completion": {"exitCode": 0}}));
    settle(&mut rt, 6);
    answer(&rt, &detail(&key, CALL), &v1("11-detail"));
    settle(&mut rt, 6);
    change(&mut rt, &key, CALL, json!({"completion": {"exitCode": 1}}));
    settle(&mut rt, 6);
    assert_eq!((asked_beside(&rt), details(&rt, &key)), (1, 1));
    assert_eq!((asked_views(&rt), asked_of(&rt, &page())), (1, 1));
}

#[test]
fn a_detail_read_that_fails_is_made_again_with_the_next_change_and_shows_no_error() {
    let (mut rt, key) = opened();
    change(&mut rt, &key, CALL, ended());
    for round in 1..=3 {
        reached(&mut rt, "the detail asked for", |rt| {
            details(rt, &key) == round
        });
        fail(&rt, &detail(&key, CALL));
        settle(&mut rt, 8);
        assert_eq!(details(&rt, &key), round, "asked again by itself");
        assert!(
            opened_reads(&rt).errors.is_empty(),
            "a later read's failure stood over the page"
        );
        change(&mut rt, &key, CALL, json!({"completion": {"round": round}}));
    }
}

#[test]
fn a_page_without_a_view_asks_for_it_again_when_its_call_changes() {
    let mut rt = crate::screen_tests::window_of((1180., 800.));
    let mut key = None;
    rt.update(|s, _| key = Some(hold_chat(s)));
    let key = key.unwrap();
    settle(&mut rt, 2);
    open_again(&mut rt, &key);
    reached(&mut rt, "the view asked for", |rt| asked_views(rt) == 1);
    answer_whole(&rt);
    // The tool publishes its view only after its first call began.
    let none = json!({"result": {"views": {pin(): "unavailable"}}});
    answer(&rt, &views(), &serde_json::to_vec(&none).unwrap());
    settle(&mut rt, 8);
    // The call after it is read ahead, and its view is the same.
    assert_eq!(asked_views(&rt), 2);
    settle(&mut rt, 8);
    assert_eq!(asked_views(&rt), 2, "asked again by itself");
    change(&mut rt, &key, CALL, ended());
    reached(&mut rt, "the view asked for again", |rt| {
        asked_views(rt) == 3
    });
    answer(&rt, &views(), &v1("02-views"));
    reached(&mut rt, "the page's reads", |rt| {
        asked_of(rt, &page()) == 1 && details(rt, &key) == 1
    });
    change(&mut rt, &key, CALL, json!({"completion": {"exitCode": 0}}));
    settle(&mut rt, 6);
    assert_eq!(asked_views(&rt), 3, "a view that is held is not read again");
}

#[test]
fn a_return_to_view_checks_the_view_again() {
    let (mut rt, key) = opened();
    for tab in ["2", "3"] {
        press(&mut rt, Key::Text(tab.into()));
        settle(&mut rt, 6);
    }
    assert_eq!((asked_views(&rt), asked_beside(&rt)), (1, 0));
    press(&mut rt, Key::Text("1".into()));
    reached(&mut rt, "the view's check past the cache", |rt| {
        asked_of(rt, &checked_views(1)) == 1
    });
    settle(&mut rt, 6);
    // The template it holds is not read again, and there is no detail to read.
    assert_eq!((asked_views(&rt), asked_of(&rt, &page())), (2, 1));
    assert_eq!(details(&rt, &key), 0);
}

#[test]
fn a_call_whose_view_has_no_page_reads_no_detail() {
    let mut rt = crate::screen_tests::window_of((1180., 800.));
    let mut key = None;
    rt.update(|s, _| key = Some(hold_chat(s)));
    let key = key.unwrap();
    open_again(&mut rt, &key);
    reached(&mut rt, "the view asked for", |rt| asked_views(rt) == 1);
    answer_whole(&rt);
    let mut reply = json_of(&v1("02-views"));
    reply["result"]["views"][pin()]
        .as_object_mut()
        .unwrap()
        .remove("page");
    answer(&rt, &views(), &serde_json::to_vec(&reply).unwrap());
    reached(&mut rt, "the view held", |rt| {
        opened_reads(rt).display.pin(&pin()).is_some()
    });
    for tab in ["1", "2", "1"] {
        press(&mut rt, Key::Text(tab.into()));
    }
    change(&mut rt, &key, CALL, ended());
    settle(&mut rt, 6);
    assert_eq!(asked_beside(&rt), 0);
}

#[test]
fn a_dropped_link_hands_a_read_on_its_way_to_the_next_and_the_old_reply_lands_nowhere() {
    let (mut rt, key) = opened();
    change(&mut rt, &key, CALL, ended());
    reached(&mut rt, "the detail asked for", |rt| details(rt, &key) == 1);
    relink(&mut rt);
    reached(&mut rt, "the detail asked for on the new link", |rt| {
        details(rt, &key) == 2
    });
    let first = answer_nth(&rt, &detail(&key, CALL), Some(0), &v1("11-detail"));
    assert!(!first, "someone waits for the old link's reply");
    settle(&mut rt, 4);
    answer(&rt, &detail(&key, CALL), &v1("11-detail"));
    reached(&mut rt, "the final detail", |rt| {
        opened_reads(rt).display.kept_detail(&key, CALL).is_some()
    });
    relink(&mut rt);
    settle(&mut rt, 6);
    assert_eq!(details(&rt, &key), 2, "nothing was on its way to ask again");
    assert_eq!(asked_views(&rt), 1);
}

/// This computer's connection drops and comes back.
fn relink(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        crate::source::connection::connection_changed(&mut s.data, ConnectionState::Dropped);
        crate::source::connection::connection_changed(
            &mut s.data,
            ConnectionState::Restored { epoch: 2 },
        );
    });
}

#[test]
fn a_read_on_its_way_for_a_call_stepped_away_from_lands_nowhere() {
    let (mut rt, key) = opened();
    change(&mut rt, &key, CALL, ended());
    reached(&mut rt, "the detail asked for", |rt| details(rt, &key) == 1);
    press(&mut rt, Key::Right);
    // The next call shows once its whole message is answered.
    let [_, next] = messages();
    reached(&mut rt, "the next call shown", |rt| {
        answer_whole_with(rt, next.clone());
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Call(opened))
            if opened.pending_step.is_none() && opened.id.message == next.message_id)
    });
    let late = answer_nth(&rt, &detail(&key, CALL), Some(0), &v1("11-detail"));
    assert!(!late, "someone waits for the reply to the other call");
    settle(&mut rt, 6);
    // What ends now is read only for itself.
    let before = details(&rt, &key);
    change(&mut rt, &key, NEXT, ended());
    reached(&mut rt, "the shown call's detail", |rt| {
        asked_of(rt, &detail(&key, NEXT)) == 1
    });
    settle(&mut rt, 6);
    assert_eq!(details(&rt, &key), before);
}

#[test]
fn a_call_that_ends_in_two_windows_has_its_detail_read_once_for_each() {
    let (mut rt, b) = two_windows();
    let mut key = None;
    rt.update(|s, _| key = Some(hold_chat(s)));
    let key = key.unwrap();
    settle(&mut rt, 2);
    open_again(&mut rt, &key);
    let (chat, id) = (key.clone(), the_call());
    in_window(&mut rt, &b, move |s, tx| {
        assert!(crate::dialog::call::reopen_stored(s, &chat, &id, tx));
    });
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
    until(&mut rt, "both pages' templates", &|rt| {
        asked_of(rt, &page()) == 2
    });
    answer_all(&rt, &page(), &v2("13-template-page"));
    for _ in 0..4 {
        both(&mut rt, &b);
    }
    assert_eq!(asked_beside(&rt), 0);

    change(&mut rt, &key, CALL, ended());
    until(&mut rt, "each window's detail", &|rt| {
        details(rt, &key) == 2
    });
    answer_all(&rt, &detail(&key, CALL), &v1("11-detail"));
    for _ in 0..6 {
        both(&mut rt, &b);
    }
    change(&mut rt, &key, CALL, json!({"completion": {"exitCode": 0}}));
    for _ in 0..6 {
        both(&mut rt, &b);
    }
    assert_eq!((details(&rt, &key), asked_beside(&rt)), (2, 2));
    for window in [None, Some(&*b)] {
        let Some(Dialog::Call(opened)) = &*rt.state.windows.get(window).dialog else {
            panic!("the call is open in both windows");
        };
        let held = opened.reads.display.kept_detail(&key, CALL).unwrap();
        assert_eq!(*held, json_of(&v1("11-detail"))["result"]["detail"]);
    }
}

/// A page of the recorded command's view that draws what comes for it: the start
/// record and then the record, and the final detail. Until that is there it asks for
/// `view.live`, as published pages do. Nothing is ever there. The published page draws only the output, as plain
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
    rt.update(move |s, tx| assert!(crate::dialog::call::reopen_stored(s, &chat, &id, tx)));
}

fn opened_reads(rt: &Runtime<App>) -> &crate::source::call_dialog::Reads {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Call(opened)) => &opened.reads,
        _ => panic!("the call is open"),
    }
}

#[test]
fn a_page_that_names_live_draws_without_it_and_takes_the_record_and_the_detail_in_place() {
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

    let (template, views_reply, template_reply) = watched_page();
    answer(&rt, &views(), &views_reply);
    reached(&mut rt, "the page's template asked for", |rt| {
        asked_of(rt, &template) == 1
    });
    answer(&rt, &template, &template_reply);
    reached(&mut rt, "the start drawn", |rt| {
        shows(rt, "Started as") && shows(rt, "No output yet.")
    });

    // The record takes the start's place, and its detail is read behind the page.
    change(&mut rt, &key, CALL, ended());
    page_stays_until(&mut rt, "the record", |rt| {
        shows(rt, "Recorded as") && !shows(rt, "Started as")
    });
    page_stays_until(&mut rt, "the detail asked for", |rt| details(rt, &key) == 1);
    // A read that fails leaves the page as it was, with no error.
    fail(&rt, &detail(&key, CALL));
    page_stays_until(&mut rt, "the failed read", |rt| {
        !opened_reads(rt).reading_page()
    });
    settle(&mut rt, 4);
    assert!(page_drawn(&rt) && shows(&rt, "No output yet.") && shows(&rt, "Recorded as"));
    assert!(opened_reads(&rt).errors.is_empty());
    assert!(!shows(&rt, "The link to the computer dropped."));

    change(&mut rt, &key, CALL, json!({"completion": {"exitCode": 0}}));
    page_stays_until(&mut rt, "the detail asked for again", |rt| {
        details(rt, &key) == 2
    });
    answer(&rt, &detail(&key, CALL), &v1("11-detail"));
    page_stays_until(&mut rt, "the final detail", |rt| shows(rt, "12 passed"));
    let copied = copy(&mut rt, &clipboard);
    assert_eq!(copied.matches("running 12 tests").count(), 1);
    assert!(copied.contains("test result: ok. 12 passed"));

    press(&mut rt, Key::Text("2".into()));
    assert_eq!(copy(&mut rt, &clipboard), raw, "Raw changed with the page");
    assert_eq!(details(&rt, &key), 2);
}

#[test]
fn a_settled_call_opens_again_from_the_cache_and_reads_nothing() {
    let mut rt = crate::screen_tests::window_of((1180., 800.));
    let mut key = None;
    rt.update(|s, _| {
        let held = hold_messages(s, ended_messages());
        s.data.record_call(&held, CALL, ended());
        key = Some(held);
    });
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
    answer(&rt, &detail(&key, CALL), &v1("11-detail"));
    reached(&mut rt, "the page read", |rt| {
        !opened_reads(rt).reading_page()
    });
    settle(&mut rt, 6);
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
            details(rt, &key),
        )
    };
    let before = sent(&rt);
    assert_eq!(before, (1, 1, 1, 1));

    close(&mut rt);
    open_again(&mut rt, &key);
    reached(&mut rt, "the page drawn from the cache", |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Call(opened))
            if opened.pending_step.is_none() && !opened.reads.reading_page())
    });
    settle(&mut rt, 10);
    assert_eq!(sent(&rt), before, "a settled call was read again");
}

#[test]
fn a_running_call_opened_again_checks_its_view_once_past_the_cache() {
    let (mut rt, key) = opened();
    close(&mut rt);
    change(&mut rt, &key, CALL, ended());

    // Opened again, it reads the detail that is there now, and checks its view
    // once past the cache, naming the revision held. Its template is held.
    open_again(&mut rt, &key);
    reached(&mut rt, "the reads of the return", |rt| {
        details(rt, &key) == 1 && asked_of(rt, &checked_views(1)) == 1
    });
    let [whole, _] = ended_messages();
    answer_whole_with(&rt, whole);
    answer(&rt, &checked_views(1), &grown_views());
    answer(&rt, &detail(&key, CALL), &v1("11-detail"));
    settle(&mut rt, 6);
    assert_eq!(details(&rt, &key), 1);
    assert_eq!(
        (asked_of(&rt, &views()), asked_of(&rt, &page())),
        (1, 1),
        "only the check went past the cache"
    );
    assert_eq!(asked_views(&rt), 2);

    // All of it is settled now, so the next open reads nothing.
    close(&mut rt);
    open_again(&mut rt, &key);
    settle(&mut rt, 10);
    assert_eq!(details(&rt, &key), 1);
    assert_eq!((asked_views(&rt), asked_of(&rt, &page())), (2, 1));
}

#[test]
fn a_call_read_ahead_while_it_ran_is_checked_again_once_it_is_shown() {
    let (mut rt, key) = opened();
    let [_, next] = messages();
    // The call after it is read ahead: its view and page come from the
    // cache, and it has no detail yet.
    let whole_asked = |rt: &Runtime<App>| {
        let calls = rt.state.data.call_dialog_calls.as_deref().unwrap();
        calls.iter().any(|one| {
            matches!(one, Recorded::Exact(Request::Exact(_, _, id), _) if *id == next.message_id)
        })
    };
    reached(&mut rt, "the next call read ahead", whole_asked);
    answer_whole_with(&rt, next.clone());
    settle(&mut rt, 6);
    assert_eq!(asked_of(&rt, &checked_views(1)), 0);
    change(&mut rt, &key, NEXT, ended());
    settle(&mut rt, 4);

    // Shown, it checks its view past the cache once and has its own detail: what
    // was read ahead of time does not hold it.
    press(&mut rt, Key::Right);
    reached(&mut rt, "the next call's reads", |rt| {
        asked_of(rt, &checked_views(1)) == 1 && asked_of(rt, &detail(&key, NEXT)) == 1
    });
    answer(&rt, &checked_views(1), &v1("02-views"));
    answer(&rt, &detail(&key, NEXT), &v1("11-detail"));
    settle(&mut rt, 8);
    assert_eq!(asked_of(&rt, &checked_views(1)), 1);
    assert_eq!(asked_of(&rt, &detail(&key, NEXT)), 1);
    assert_eq!(asked_of(&rt, &page()), 1, "the held page is not read again");
}

#[test]
fn a_call_closed_with_a_read_on_its_way_is_read_again_when_opened() {
    let (mut rt, key) = opened();
    change(&mut rt, &key, CALL, ended());
    reached(&mut rt, "the detail asked for", |rt| details(rt, &key) == 1);
    close(&mut rt);
    open_again(&mut rt, &key);
    reached(&mut rt, "the detail asked for again", |rt| {
        details(rt, &key) == 2
    });
    // The read the closed window sent lands nowhere.
    let late = answer_nth(&rt, &detail(&key, CALL), Some(0), &v1("11-detail"));
    assert!(!late);
    settle(&mut rt, 6);
    assert_eq!((details(&rt, &key), asked_of(&rt, &page())), (2, 1));
}

mod named_reads;
mod search_titles;
