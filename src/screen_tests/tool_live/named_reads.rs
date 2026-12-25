//! The named reads of a provider page (`session.view_read`), on the
//! dialog's own path: the recorded chat of Chat Views'
//! `phone-reader-view-read-v2` set, whose view declares the read `output`,
//! drawn with the page template of `occipital-template-rows-v29` that words
//! what that read answered: waiting, the lines it holds, or that it can't
//! be read.
//!
//! The calls are put under a tool with no view of the app's own, so the
//! View draws the provider's page rather than a built-in view in front of
//! it. Every read the windows ask for is recorded and answered here, named
//! reads with replies typed as the connection gives them: nothing is sent.

use std::sync::mpsc::Sender;

use alfonso_core::wire::Op;
use alfonso_core::wire::tool_display::template_digest;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use subc_client_rs::CallError;

use super::*;
use crate::source::call_dialog::named_reads;

mod magic_context;

/// The call whose page is read, in message `m2`.
const TESTS: &str = "ck_tests";
/// The chat's other call, in message `m4`.
const BUILD: &str = "ck_build";
/// What the page says while its read has not answered.
const PENDING: &str = "Reading the output.";
/// What it says once the read failed.
const FAILED: &str = "The output can't be read now.";
/// A line of what the read answered.
const OUTPUT: &str = "test a ... ok";
/// A notice naming the call.
const NAMED: &[u8] = br#"{"callKeys":["ck_tests"]}"#;

fn set(name: &str) -> Vec<u8> {
    fixture("phone-reader-view-read-v2", name)
}

fn refusal(name: &str) -> CallError {
    CallError::Module(serde_json::from_slice(&set(name)).unwrap())
}

fn ready() -> Result<Vec<u8>, CallError> {
    Ok(set("02-read-record-ids"))
}

/// The chat's two calls, `m2` and `m4`, under a tool with no view of the
/// app's own.
fn view_read_messages() -> [Message; 2] {
    let page = transcript::page(&set("01-page")).unwrap();
    let mut calls = page
        .messages
        .into_iter()
        .filter(|message| ["m2", "m4"].contains(&message.message_id.as_str()))
        .map(|mut message| {
            for part in &mut message.parts {
                if let Part::Tool { tool, .. } = part {
                    *tool = "deploy".into();
                }
            }
            message
        });
    [calls.next().unwrap(), calls.next().unwrap()]
}

fn call_id(message: &str) -> CallId {
    CallId {
        message: message.into(),
        part: 0,
    }
}

fn read_pin() -> String {
    json_of(&set("10-views"))["result"]["views"]
        .as_object()
        .unwrap()
        .keys()
        .next()
        .unwrap()
        .clone()
}

/// The page template that words the read `output`, the views reply naming
/// it with `output` as the view's one named read, and the template reply.
fn read_page() -> (Read, Vec<u8>, Vec<u8>) {
    let vector = json_of(&fixture(
        "occipital-template-rows-v29",
        "template-page-read-pending",
    ));
    let source = STANDARD
        .decode(vector["request"]["src"].as_str().unwrap())
        .unwrap();
    let mut document = json_of(&set("12-template-page"))["result"]["template"].clone();
    document["source"] = json!(String::from_utf8(source).unwrap());
    let digest = template_digest(&document);
    let mut views = json_of(&set("10-views"));
    let view = &mut views["result"]["views"][read_pin()];
    view["page"] = json!(digest);
    view["reads"]
        .as_array_mut()
        .unwrap()
        .retain(|read| read["name"] == "output");
    (
        Read::Template(digest),
        serde_json::to_vec(&views).unwrap(),
        serde_json::to_vec(&json!({"result": {"template": document}})).unwrap(),
    )
}

/// A settled record of `call`, naming its task.
fn records_of(call: &str) -> Vec<u8> {
    serde_json::to_vec(
        &json!({"result": {"calls": {call: {"detail": false, "record": {
        "durationMs": 1000, "exitCode": 0, "outcome": "success", "taskId": "bg_7f3a",
    }}}, "loadingWindowMs": 5000}}),
    )
    .unwrap()
}

/// A final detail.
const DETAIL: &[u8] = br#"{"result":{"detail":{"output":"done"}}}"#;

/// Answers every read of `call` in `message`, and of their shared view and
/// page, the windows asked for so far.
fn serve_call(rt: &Runtime<App>, key: &ChatKey, message: &Message, call: &str) {
    let (template, views, page) = read_page();
    for one in rt.state.data.call_dialog_calls.as_deref().unwrap() {
        match one {
            Recorded::Exact(Request::Exact(_, _, id), sender) if *id == message.message_id => {
                let _ = sender.send(Ok(ExactMessage {
                    message: message.clone(),
                    unavailable: None,
                }));
            }
            Recorded::Page(Request::Page(read), sender) => {
                let reply = match read {
                    Read::Views(..) => views.clone(),
                    Read::Template(_) if *read == template => page.clone(),
                    Read::Records(chat, calls) if chat == key && *calls == [call] => {
                        records_of(call)
                    }
                    Read::Detail(chat, asked) if chat == key && asked == call => DETAIL.to_vec(),
                    _ => continue,
                };
                let _ = sender.send(Ok(reply));
            }
            _ => {}
        }
    }
}

/// [`serve_call`] for `m2`'s call alone: `m4`'s reads stay unanswered.
fn serve(rt: &Runtime<App>, key: &ChatKey) {
    let [tests, _] = view_read_messages();
    serve_call(rt, key, &tests, TESTS);
}

type Reply = Sender<Result<Vec<u8>, CallError>>;

/// The named reads the windows asked for, in order: what each asked, and
/// what answers it.
fn named(rt: &Runtime<App>) -> Vec<(&Value, &Reply)> {
    rt.state
        .data
        .call_dialog_calls
        .as_deref()
        .unwrap()
        .iter()
        .filter_map(|one| match one {
            Recorded::Named(Request::Named(op, params), sender) => {
                assert_eq!(*op, Op::OccipitalViewRead);
                Some((params, sender))
            }
            _ => None,
        })
        .collect()
}

fn named_count(rt: &Runtime<App>) -> usize {
    named(rt).len()
}

/// Answers the newest named read. False when nothing waits for it.
fn reply(rt: &Runtime<App>, answer: Result<Vec<u8>, CallError>) -> bool {
    named(rt)
        .last()
        .expect("a named read")
        .1
        .send(answer)
        .is_ok()
}

/// Draws `frames` frames, answering every read of `m2`'s call meanwhile.
fn quiet(rt: &mut Runtime<App>, key: &ChatKey, frames: usize) {
    for _ in 0..frames {
        serve(rt, key);
        settle(rt, 1);
    }
}

/// Draws frames, answering every read of `m2`'s call, until the windows
/// asked `count` named reads in all, and no more.
#[track_caller]
fn asked_until(rt: &mut Runtime<App>, key: &ChatKey, count: usize) {
    reached(rt, &format!("named read {count}"), |rt| {
        serve(rt, key);
        named_count(rt) >= count
    });
    assert_eq!(named_count(rt), count);
}

fn open(rt: &mut Runtime<App>, key: &ChatKey, message: &str) {
    let (chat, id) = (key.clone(), call_id(message));
    rt.update(move |s, tx| assert!(crate::dialog::call::reopen(s, &chat, &id, tx)));
}

fn held(rt: &mut Runtime<App>) -> ChatKey {
    let mut key = None;
    rt.update(|s, _| key = Some(hold_messages(s, view_read_messages())));
    let key = key.unwrap();
    settle(rt, 2);
    key
}

/// One window with `m2`'s call open on its View: its page drawn, waiting
/// on its named read, which is asked and not answered, and the chat's
/// watch open for it.
fn opened_page() -> (Runtime<App>, ChatKey) {
    let mut rt = crate::screen_tests::window_of((1180., 800.));
    let key = held(&mut rt);
    open(&mut rt, &key, "m2");
    asked_until(&mut rt, &key, 1);
    assert!(shows(&rt, PENDING));
    reached(&mut rt, "the chat's watch", |rt| watching(rt, &key));
    (rt, key)
}

#[test]
fn a_page_asks_its_named_read_once_and_draws_each_answer_in_place() {
    let (mut rt, key) = opened_page();
    assert_eq!(
        *named(&rt)[0].0,
        json_of(&set("02-read-record-ids.request"))["params"]
    );
    quiet(&mut rt, &key, 6);
    assert_eq!(named_count(&rt), 1, "a read waited on is not asked again");
    assert!(reply(&rt, ready()));
    reached(&mut rt, "the output drawn", |rt| {
        shows(rt, OUTPUT) && !shows(rt, PENDING)
    });
    quiet(&mut rt, &key, 6);
    assert_eq!(named_count(&rt), 1);
    // The record and the final detail are held: the read alone keeps the
    // watch, and only a notice naming the call asks it again. A catch-up,
    // another call's notice and live output ask nothing.
    assert!(watching(&rt, &key));
    for frame in [
        &br#"{"callKeys":[]}"#[..],
        br#"{"callKeys":["ck_build"]}"#,
        br#"{"callKey":"ck_tests","liveSeq":3}"#,
    ] {
        hear(&mut rt, &key, None, frame);
    }
    quiet(&mut rt, &key, 6);
    assert_eq!(named_count(&rt), 1);
    hear(&mut rt, &key, None, NAMED);
    asked_until(&mut rt, &key, 2);
    assert!(shows(&rt, OUTPUT), "the page keeps its answer meanwhile");
    // Two more while it is on its way ask for one read after it.
    hear(&mut rt, &key, None, NAMED);
    hear(&mut rt, &key, None, NAMED);
    quiet(&mut rt, &key, 6);
    assert_eq!(named_count(&rt), 2);
    // A provider that answered null is ready with nothing, not waiting.
    assert!(reply(&rt, Ok(br#"{"result":null}"#.to_vec())));
    asked_until(&mut rt, &key, 3);
    reached(&mut rt, "ready with nothing", |rt| {
        !shows(rt, OUTPUT) && !shows(rt, PENDING) && !shows(rt, FAILED)
    });
    assert!(reply(&rt, ready()));
    reached(&mut rt, "the output again", |rt| shows(rt, OUTPUT));
    quiet(&mut rt, &key, 6);
    assert_eq!(named_count(&rt), 3);
    // Every read named the call the View shows, in the message storing it.
    for (params, _) in named(&rt) {
        assert_eq!(
            (&params["callKey"], &params["messageId"]),
            (&json!(TESTS), &json!("m2"))
        );
    }
}

#[test]
fn missing_ids_wait_for_a_notice_and_a_read_not_ready_is_asked_again_when_due() {
    let (mut rt, key) = opened_page();
    assert!(reply(&rt, Err(refusal("05-ids-absent"))));
    reached(&mut rt, "the read failed", |rt| shows(rt, FAILED));
    named_reads::pass(Duration::from_secs(60));
    quiet(&mut rt, &key, 6);
    assert_eq!(named_count(&rt), 1, "with no ids only a notice asks again");
    assert!(watching(&rt, &key));
    hear(&mut rt, &key, None, NAMED);
    asked_until(&mut rt, &key, 2);
    assert!(reply(&rt, Err(refusal("07-provider-unavailable"))));
    reached(&mut rt, "the read waiting again", |rt| {
        shows(rt, PENDING) && !shows(rt, FAILED)
    });
    quiet(&mut rt, &key, 6);
    assert_eq!(named_count(&rt), 2, "asked again before its wait was over");
    named_reads::pass(Duration::from_secs(2));
    asked_until(&mut rt, &key, 3);
    assert!(reply(&rt, ready()));
    reached(&mut rt, "the output", |rt| shows(rt, OUTPUT));
    // A refusal after an answer is final: the page says so, nothing asks
    // again, and the watch goes.
    hear(&mut rt, &key, None, NAMED);
    asked_until(&mut rt, &key, 4);
    assert!(reply(&rt, Err(refusal("08-provider-refused"))));
    reached(&mut rt, "the refusal", |rt| {
        shows(rt, FAILED) && !shows(rt, OUTPUT) && !watching(rt, &key)
    });
    named_reads::pass(Duration::from_secs(60));
    quiet(&mut rt, &key, 6);
    assert_eq!(named_count(&rt), 4);
}

#[test]
fn a_refusal_of_the_first_read_is_final_and_lets_the_watch_go() {
    let (mut rt, key) = opened_page();
    assert!(reply(&rt, Err(refusal("08-provider-refused"))));
    reached(&mut rt, "the refusal", |rt| {
        shows(rt, FAILED) && !watching(rt, &key)
    });
    named_reads::pass(Duration::from_secs(60));
    quiet(&mut rt, &key, 6);
    assert_eq!(named_count(&rt), 1);
}

#[test]
fn leaving_the_view_ends_its_visit_and_a_reply_sent_for_it_lands_nowhere() {
    let (mut rt, key) = opened_page();
    // Raw and Tool read nothing; back on View the page reads afresh.
    press(&mut rt, Key::Text("2".into()));
    assert!(!reply(&rt, ready()), "a read for the View landed on Raw");
    press(&mut rt, Key::Text("3".into()));
    quiet(&mut rt, &key, 6);
    assert_eq!(named_count(&rt), 1);
    press(&mut rt, Key::Text("1".into()));
    asked_until(&mut rt, &key, 2);
    assert!(shows(&rt, PENDING));
    assert!(reply(&rt, ready()));
    reached(&mut rt, "the output", |rt| shows(rt, OUTPUT));

    // A dialog over the call ends the visit, with the read on its way.
    reached(&mut rt, "the chat's watch", |rt| watching(rt, &key));
    hear(&mut rt, &key, None, NAMED);
    asked_until(&mut rt, &key, 3);
    rt.update(|s, tx| {
        let question = crate::dialog::Confirmation {
            title: "A question over the call".into(),
            detail: "It covers the call.".into(),
            cancel: "Keep",
            confirm: "Go on",
            action: Box::new(|_, _| {}),
        };
        s.cover_with_reader(tx.window_key(), Dialog::Confirm(question), None);
    });
    settle(&mut rt, 2);
    assert!(!reply(&rt, ready()), "a read landed under another dialog");
    quiet(&mut rt, &key, 6);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::Confirm(_))
    ));
    assert_eq!(named_count(&rt), 3);
    // Back on top, nothing of the last visit is kept: the page waits on a
    // read of its own.
    rt.update(|s, tx| s.close_dialog(tx.window_key()));
    asked_until(&mut rt, &key, 4);
    assert!(shows(&rt, PENDING) && !shows(&rt, OUTPUT));
    assert!(reply(&rt, ready()));
    reached(&mut rt, "the output", |rt| shows(rt, OUTPUT));

    // Closed with a read on its way, and opened again.
    reached(&mut rt, "the chat's watch", |rt| watching(rt, &key));
    hear(&mut rt, &key, None, NAMED);
    asked_until(&mut rt, &key, 5);
    close(&mut rt);
    assert!(!reply(&rt, ready()), "a read landed after the call closed");
    quiet(&mut rt, &key, 6);
    assert_eq!(named_count(&rt), 5);
    open(&mut rt, &key, "m2");
    asked_until(&mut rt, &key, 6);
    assert!(
        shows(&rt, PENDING),
        "an answer of the last opening was kept"
    );
}

#[test]
fn a_step_reads_nothing_until_the_call_it_steps_to_is_shown() {
    let (mut rt, key) = opened_page();
    press(&mut rt, Key::Right);
    assert!(
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Call(opened)) if opened.pending_step.is_some()),
        "the step waits on its call's reads"
    );
    assert!(!reply(&rt, ready()), "the step left the read's page");
    quiet(&mut rt, &key, 6);
    assert_eq!(named_count(&rt), 1, "a pending step or a call read ahead");
    // Once shown, the call stepped to reads for itself.
    let [_, build] = view_read_messages();
    reached(&mut rt, "the step's own read", |rt| {
        serve_call(rt, &key, &build, BUILD);
        named_count(rt) == 2
    });
    let (params, _) = named(&rt)[1];
    assert_eq!(
        (&params["callKey"], &params["messageId"]),
        (&json!(BUILD), &json!("m4"))
    );
    press(&mut rt, Key::Left);
    asked_until(&mut rt, &key, 3);
    assert_eq!(named(&rt)[2].0["callKey"], json!(TESTS));
}

#[test]
fn a_new_link_ends_the_visit_and_the_page_reads_again_over_it() {
    let (mut rt, key) = opened_page();
    rt.update(|s, _| {
        crate::source::connection::connection_changed(&mut s.data, ConnectionState::Dropped);
        crate::source::connection::connection_changed(
            &mut s.data,
            ConnectionState::Restored { epoch: 2 },
        );
    });
    asked_until(&mut rt, &key, 2);
    assert!(
        named(&rt)[0].1.send(ready()).is_err(),
        "the old link's reply landed"
    );
    assert!(shows(&rt, PENDING));
    assert!(reply(&rt, ready()));
    reached(&mut rt, "the output", |rt| shows(rt, OUTPUT));
}

#[test]
fn two_windows_read_for_their_own_page_and_a_hidden_one_reads_nothing() {
    let (mut rt, b) = two_windows();
    let key = held(&mut rt);
    let both = |rt: &mut Runtime<App>| {
        serve(rt, &key);
        settle(rt, 1);
        rt.with_window(&b, |window| settle(window, 1));
    };
    let until = |rt: &mut Runtime<App>, what: &str, done: &dyn Fn(&Runtime<App>) -> bool| {
        let end = Instant::now() + Duration::from_secs(2);
        while !done(rt) {
            assert!(Instant::now() < end, "never reached {what}");
            both(rt);
            std::thread::sleep(Duration::from_millis(3));
        }
    };
    let in_b = |rt: &mut Runtime<App>, text: &str| rt.with_window(&b, |w| shows(w, text)).unwrap();
    // The second window opens the call first, so its read is asked first.
    let (chat, id) = (key.clone(), call_id("m2"));
    in_window(&mut rt, &b, move |s, tx| {
        assert!(crate::dialog::call::reopen(s, &chat, &id, tx));
    });
    until(&mut rt, "the second window's read", &|rt| {
        named_count(rt) == 1
    });
    open(&mut rt, &key, "m2");
    until(&mut rt, "the first window's read", &|rt| {
        named_count(rt) == 2
    });
    // Each answer reaches its own window alone.
    assert!(reply(&rt, ready()));
    until(&mut rt, "the first window's output", &|rt| {
        shows(rt, OUTPUT)
    });
    for _ in 0..4 {
        both(&mut rt);
    }
    assert!(in_b(&mut rt, PENDING) && !in_b(&mut rt, OUTPUT));
    assert!(
        named(&rt)[0]
            .1
            .send(Err(refusal("08-provider-refused")))
            .is_ok()
    );
    for _ in 0..6 {
        both(&mut rt);
    }
    assert!(in_b(&mut rt, FAILED) && shows(&rt, OUTPUT) && !shows(&rt, FAILED));

    // One notice: the first window reads again, and the second, whose
    // read was refused, does not.
    until(&mut rt, "the chat's watch", &|rt| watching(rt, &key));
    hear(&mut rt, &key, None, NAMED);
    until(&mut rt, "the first window's read again", &|rt| {
        named_count(rt) == 3
    });
    for _ in 0..4 {
        both(&mut rt);
    }
    assert_eq!(named_count(&rt), 3);

    // The second window opens the call again, and is then hidden: its
    // visit ends at the next poll of either window, so the reply to its
    // read lands nowhere, and it reads again once it shows.
    let (chat, id) = (key.clone(), call_id("m2"));
    in_window(&mut rt, &b, move |s, tx| {
        s.close_dialog(tx.window_key());
        assert!(crate::dialog::call::reopen(s, &chat, &id, tx));
    });
    until(&mut rt, "the second window's new read", &|rt| {
        named_count(rt) == 4
    });
    let hidden = b.clone();
    rt.update(move |s, _| {
        let id = s.windows.id(Some(&hidden)).unwrap();
        s.windows.get_mut(id).on_screen = false;
    });
    for _ in 0..4 {
        serve(&rt, &key);
        settle(&mut rt, 1);
    }
    assert!(!reply(&rt, ready()), "a hidden window's read landed");
    assert_eq!(named_count(&rt), 4);
    until(&mut rt, "the second window's read once shown", &|rt| {
        named_count(rt) == 5
    });
    assert!(in_b(&mut rt, PENDING));
}

#[test]
fn a_page_whose_view_names_no_read_asks_none() {
    let (mut rt, key) = super::opened();
    hear(&mut rt, &key, None, &v1("04-watch-start"));
    settle(&mut rt, 6);
    assert_eq!(named_count(&rt), 0);
}
