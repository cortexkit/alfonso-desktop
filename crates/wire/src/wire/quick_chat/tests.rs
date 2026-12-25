//! A quick session's chat stays apart from every other chat: in memory, on
//! disk and across a reopen, while an ordinary chat's file keeps its name.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::*;
use crate::wire::conn::{PairedError, PairedFuture, PairedLink, PairedStream};
use crate::wire::quick_sessions::{decode_list, decode_open};
use crate::wire::transcript::{Part, Readable, Transcript, Transcripts, cache, page};
use crate::wire::{Op, transcript};

fn recording(archive: &str, name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(archive)
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// The recorded open receipt's row, moved to computer `owner` as row `id`,
/// with nothing else changed.
fn row(owner: &str, id: &str) -> Row {
    let mut reply = recording("quick-sessions-v1.3", "open-chat.json")["reply"].clone();
    let session = &mut reply["result"]["session"];
    session["computer"]["id"] = json!(owner);
    session["computer"]["name"] = json!(format!("{owner} by name"));
    session["id"] = json!(id);
    decode_open(&serde_json::to_vec(&reply).unwrap()).unwrap()
}

/// The recorded newest page of a quick session, its reply saying `words`.
fn page_saying(words: &str) -> transcript::Page {
    let mut frame = recording("phone-reader-quick-session-v1", "model-runner-01-page.json");
    let reply = &mut frame["result"]["messages"][1];
    assert_eq!(reply["role"], "assistant");
    reply["text"] = json!(words);
    reply["parts"][0]["text"] = json!(words);
    page(&serde_json::to_vec(&frame).unwrap()).unwrap()
}

/// What `transcript`'s replies say.
fn said(transcript: Option<&Transcript>) -> Vec<String> {
    transcript
        .into_iter()
        .flat_map(|held| &held.messages)
        .filter(|message| message.role == transcript::Role::Assistant)
        .flat_map(|message| &message.parts)
        .filter_map(|part| match part {
            Part::Text(words) => Some(words.clone()),
            _ => None,
        })
        .collect()
}

/// A cache folder of the test's own, emptied first.
fn cache_dir(name: &str) -> PathBuf {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
        "../../target/scratch/quick-chat-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_key_takes_the_rows_computer_runner_harness_and_session_exactly() {
    let row = row("computer-one", "qs_one");
    let key = QuickChatKey::of_row(&row);
    assert_eq!(
        (key.computer(), key.runner(), key.harness(), key.session()),
        ("computer-one", "broca", "broca", "quick-session-chat")
    );
    assert_eq!(key.pair(), ("broca".into(), "quick-session-chat".into()));
    // A list row names its chat the same way as an open receipt.
    let mut list = recording("quick-sessions-v1.3", "list.json")["reply"].clone();
    list["result"]["sessions"][0]["computer"]["id"] = json!("computer-two");
    let listed = decode_list(&serde_json::to_vec(&list).unwrap()).unwrap();
    let key = QuickChatKey::of_row(&listed.sessions[0]);
    assert_eq!(
        (key.computer(), key.runner(), key.harness(), key.session()),
        (
            "computer-two",
            "thalamus-harness",
            "opencode2",
            "quick-session-code_web"
        )
    );
}

/// Two computers each hold a quick session with the same harness and
/// session id, and the ordinary store reads a chat by that same pair. Each
/// keeps its own messages, its own file, and its own store after the files
/// are read back, and deleting one leaves the others as they were.
#[test]
fn quick_chats_of_two_computers_with_one_pair_stay_apart_after_a_reopen() {
    let one = QuickChatKey::of_row(&row("computer-one", "qs_one"));
    let two = QuickChatKey::of_row(&row("computer-two", "qs_two"));
    assert_eq!(one.pair(), two.pair());
    assert_ne!(one, two);

    let mut quick = QuickTranscripts::default();
    // Each computer's chat is held, as its window's follow would hold it.
    assert_eq!(quick.acquire(&one, false), None);
    assert_eq!(quick.acquire(&two, false), None);
    quick.update(&one, |store, pair| {
        store.apply_test(pair, Update::Page(page_saying("from computer one")))
    });
    quick.update(&two, |store, pair| {
        store.apply_test(pair, Update::Page(page_saying("from computer two")))
    });
    let mut ordinary = Transcripts::default();
    ordinary.apply_test(&one.pair(), Update::Page(page_saying("ordinary chat")));
    assert_eq!(said(quick.of(&one)), ["from computer one"]);
    assert_eq!(said(quick.of(&two)), ["from computer two"]);
    assert_eq!(said(ordinary.of(&one.pair())), ["ordinary chat"]);

    let dir = cache_dir("apart");
    let quick_dir = cache::quick_dir(&dir);
    let quick_writes = cache::take_changed_quick(&mut quick);
    let names: Vec<&String> = quick_writes.iter().map(|(name, _)| name).collect();
    assert_eq!(names.len(), 2, "each computer's chat has its own file");
    assert_ne!(names[0], names[1], "two computers' chats share a file");
    let ordinary_writes = cache::take_changed(&mut ordinary);
    assert_eq!(ordinary_writes.len(), 1);
    assert!(!names.contains(&&ordinary_writes[0].0));
    cache::write_all(&quick_dir, quick_writes);
    cache::write_all(&dir, ordinary_writes);
    assert!(cache::take_changed_quick(&mut quick).is_empty());

    // The app starts again and reads both folders back.
    let mut quick = QuickTranscripts::default();
    cache::restore_quick(&mut quick, cache::read_saved(&quick_dir));
    let mut ordinary = Transcripts::default();
    cache::restore(&mut ordinary, cache::read_saved(&dir));
    assert_eq!(said(quick.of(&one)), ["from computer one"]);
    assert_eq!(said(quick.of(&two)), ["from computer two"]);
    assert_eq!(said(ordinary.of(&one.pair())), ["ordinary chat"]);
    assert_eq!(quick.keys().count(), 2);
    assert!(quick.held().is_empty(), "a chat read back is only kept");

    // A quick chat's file never lands in the ordinary store, nor an
    // ordinary chat's in a quick one.
    let mut stray = Transcripts::default();
    cache::restore(&mut stray, cache::read_saved(&quick_dir));
    assert!(stray.of(&one.pair()).is_none());
    let mut stray = QuickTranscripts::default();
    cache::restore_quick(&mut stray, cache::read_saved(&dir));
    assert_eq!(stray.keys().count(), 0);

    // Deleting computer one's session removes its file only.
    quick.retire(&one);
    cache::remove_quick(&quick_dir, &one);
    assert!(quick.of(&one).is_none());
    let mut reopened = QuickTranscripts::default();
    cache::restore_quick(&mut reopened, cache::read_saved(&quick_dir));
    assert!(reopened.of(&one).is_none());
    assert_eq!(said(reopened.of(&two)), ["from computer two"]);
    let mut ordinary = Transcripts::default();
    cache::restore(&mut ordinary, cache::read_saved(&dir));
    assert_eq!(said(ordinary.of(&one.pair())), ["ordinary chat"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// An ordinary chat's file is named by a digest of its harness and session
/// alone, as before quick sessions, so a chat saved by an earlier build is
/// still found; its contents name no computer or runner.
#[test]
fn an_ordinary_chats_file_name_is_unchanged() {
    let mut ordinary = Transcripts::default();
    let pair = ("broca".to_owned(), "quick-session-chat".to_owned());
    ordinary.apply_test(&pair, Update::Page(page_saying("ordinary chat")));
    let [(name, bytes)]: [_; 1] = cache::take_changed(&mut ordinary).try_into().unwrap();
    assert_eq!(name, "ff6bffd06fd90885211937e4b43702fa.json");
    let saved: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(saved.get("quick").is_none(), "{saved}");
    // The same pair as a quick session's chat is saved under another name.
    let quick = QuickChatKey::of_row(&row("computer-one", "qs_one"));
    assert_eq!(quick.pair(), pair);
    assert_ne!(cache::quick_file_name(&quick), name);
}

#[test]
fn a_quick_chats_file_name_changes_with_each_part_of_its_key() {
    let base = QuickChatKey::of_row(&row("computer-one", "qs_one"));
    let names: std::collections::HashSet<String> = [
        base.clone(),
        QuickChatKey::restored(
            "computer-two".into(),
            "broca".into(),
            "broca".into(),
            "quick-session-chat".into(),
        ),
        QuickChatKey::restored(
            "computer-one".into(),
            "other".into(),
            "broca".into(),
            "quick-session-chat".into(),
        ),
        QuickChatKey::restored(
            "computer-one".into(),
            "broca".into(),
            "other".into(),
            "quick-session-chat".into(),
        ),
        QuickChatKey::restored(
            "computer-one".into(),
            "broca".into(),
            "broca".into(),
            "other".into(),
        ),
    ]
    .iter()
    .map(cache::quick_file_name)
    .collect();
    assert_eq!(names.len(), 5);
}

/// A retired chat stays readable to the window still showing it, but is
/// never followed or saved again, and its late updates are dropped.
#[test]
fn a_retired_chat_is_never_read_or_saved_again() {
    let one = QuickChatKey::of_row(&row("computer-one", "qs_one"));
    let mut quick = QuickTranscripts::default();
    assert_eq!(quick.acquire(&one, true), Some(None));
    quick.update(&one, |store, pair| {
        store.apply_test(pair, Update::Page(page_saying("last copy")))
    });
    quick.retire(&one);
    assert_eq!(said(quick.of(&one)), ["last copy"], "the shown copy stays");
    assert!(
        quick.update(&one, |_, _| ()).is_none(),
        "a late update lands"
    );
    assert!(cache::take_changed_quick(&mut quick).is_empty());
    assert_eq!(
        quick.acquire(&one, true),
        None,
        "a retired chat is read again"
    );
    assert!(!quick.release(&one), "the first window still holds it");
    assert!(quick.release(&one));
    assert!(quick.of(&one).is_none());
}

/// A recording link: the methods it was asked for, and the recorded page
/// for a page read. Every watch stays open and silent.
#[derive(Default)]
struct Link {
    asked: Mutex<Vec<(String, Value)>>,
}

struct Silent;

impl PairedStream for Silent {
    fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
        Box::pin(std::future::pending())
    }
}

impl PairedLink for Link {
    fn call(
        &self,
        _: &'static str,
        body: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        let body: Value = serde_json::from_slice(&body).unwrap();
        let method = body["method"].as_str().unwrap_or_default().to_owned();
        self.asked
            .lock()
            .unwrap()
            .push((method.clone(), body["params"].clone()));
        Box::pin(async move {
            if method == "session.transcript_page" {
                let frame = recording("phone-reader-quick-session-v1", "opencode2-01-page.json");
                Ok(serde_json::to_vec(&frame).unwrap())
            } else {
                Err(PairedError::Refused {
                    code: "not_found".into(),
                    message: "not recorded".into(),
                    detail: None,
                })
            }
        })
    }

    fn watch(
        &self,
        _: &'static str,
        method: &'static str,
        body: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        let params = serde_json::from_slice(&body).unwrap_or(Value::Null);
        self.asked.lock().unwrap().push((method.to_owned(), params));
        Box::pin(async { Ok(Box::new(Silent) as Box<dyn PairedStream>) })
    }
}

/// A quick session's chat is read on the runner its row named, over the
/// owner's own link, by its harness and session. Entorhinal, which keeps
/// no record of it, is never asked.
#[tokio::test]
async fn a_quick_chat_is_read_on_its_rows_runner_without_asking_entorhinal() {
    let mut list = recording("quick-sessions-v1.3", "list.json")["reply"].clone();
    list["result"]["sessions"][0]["computer"]["id"] = json!("computer-two");
    let listed = decode_list(&serde_json::to_vec(&list).unwrap()).unwrap();
    let key = QuickChatKey::of_row(&listed.sessions[0]);
    assert_eq!(
        key.harness(),
        "opencode2",
        "a harness Entorhinal would be asked about"
    );
    let link = Arc::new(Link::default());
    let conn = Conn::Paired {
        fingerprint: "computer-two-pairing".into(),
        name: None,
        link: link.clone(),
    };
    let (tx, mut updates) = mpsc::unbounded_channel();
    let (_shown, visible) = tokio::sync::watch::channel(true);
    let task = tokio::spawn(follow_quick_session(conn, key.clone(), None, visible, tx));
    let mut readable = None;
    let page = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match updates.recv().await.expect("the follow ended") {
                Update::Readable(now) => readable = Some(now),
                Update::Page(page) => break page,
                _ => {}
            }
        }
    })
    .await
    .expect("no page was read");
    task.abort();
    assert_eq!(readable, Some(Readable::Ready));
    assert!(!page.messages.is_empty());
    let asked = link.asked.lock().unwrap().clone();
    assert!(
        !asked
            .iter()
            .any(|(method, _)| method == Op::AgentSessionForHarness.name()),
        "{asked:?}"
    );
    let (_, params) = asked
        .iter()
        .find(|(method, _)| method == "session.transcript_page")
        .expect("the page was read");
    assert_eq!(params["harness"], "opencode2");
    assert_eq!(params["session"], "quick-session-code_web");
}

/// A chat's notices, as a read of call `ck_one` answers them, saying `words`.
fn notices_saying(
    words: &str,
) -> Result<std::collections::HashMap<String, Vec<crate::wire::notices::Notice>>, String> {
    Ok(std::collections::HashMap::from([(
        "ck_one".to_owned(),
        vec![crate::wire::notices::Notice {
            wake: None,
            notice_record: None,
            sender: "prefrontal".into(),
            text: words.into(),
            delivered_as: None,
            speaks_for: None,
        }],
    )]))
}

/// What the notices held for call `ck_one` say.
fn notices_held(quick: &QuickTranscripts, chat: &QuickChatKey) -> Vec<String> {
    quick
        .of(chat)
        .and_then(|held| held.notices.get("ck_one"))
        .into_iter()
        .flatten()
        .map(|notice| notice.text.clone())
        .collect()
}

/// Starts a follow of `chat` that reads nothing, as the app's would, and
/// gives its generation.
fn begin_follow(quick: &mut QuickTranscripts, chat: &QuickChatKey) -> u64 {
    let task = tokio::spawn(std::future::pending::<()>()).abort_handle();
    let (shown, _) = tokio::sync::watch::channel(true);
    quick
        .update(chat, |store, pair| {
            store.begin_follow(pair, transcript::Reading::new(task, shown, None))
        })
        .unwrap()
}

/// A quick chat's follow is replaced while a read of its notices is out:
/// its owner's link changed and came back, even as the same link. The new
/// follow reads the notices again, and the earlier read's late answer
/// neither ends that read nor lands over what it brought.
#[tokio::test]
async fn a_notices_read_from_an_earlier_follow_never_lands_over_the_current_one() {
    let one = QuickChatKey::of_row(&row("computer-one", "qs_one"));
    let pair = one.pair();
    let mut quick = QuickTranscripts::default();
    assert_eq!(quick.acquire(&one, true), Some(None));
    let earlier = begin_follow(&mut quick, &one);
    let page = page(
        br#"{"result":{"messages":[{"messageId":"m1","ordinal":1,"role":"assistant",
            "parts":[{"type":"tool","tool":"bash","callId":"id","callKey":"ck_one"}]}]}}"#,
    )
    .unwrap();
    quick.update(&one, |store, pair| {
        store.apply_update(pair, earlier, Update::Readable(Readable::Ready));
        store.apply_update(pair, earlier, Update::Page(page));
        store.apply_update(pair, earlier, Update::NoticesListening);
    });
    let old = quick
        .update(&one, |store, pair| store.begin_follow_notices(pair))
        .unwrap()
        .expect("the call's notices are due");
    assert_eq!(old.calls, ["ck_one"]);

    // The link goes and comes back: the follow is replaced while the read
    // is out.
    assert!(quick.release(&one));
    assert!(quick.acquire(&one, true).is_some());
    let current = begin_follow(&mut quick, &one);
    assert_ne!(current, earlier);
    quick.update(&one, |store, pair| {
        store.apply_update(pair, current, Update::NoticesListening)
    });
    let fresh = quick
        .update(&one, |store, pair| store.begin_follow_notices(pair))
        .unwrap()
        .expect("the earlier follow's read held back the current one's");
    assert_eq!(fresh.calls, ["ck_one"]);

    let late = |quick: &mut QuickTranscripts| {
        quick
            .update(&one, |store, pair| {
                store.apply_follow_notices(pair, &old, notices_saying("earlier"))
            })
            .unwrap()
    };
    assert!(!late(&mut quick), "an earlier follow's answer landed");
    assert!(
        quick.store(&one).unwrap().notices_request(&pair).is_none(),
        "an earlier follow's answer ended the current read"
    );
    assert!(
        quick
            .update(&one, |store, pair| {
                store.apply_follow_notices(pair, &fresh, notices_saying("current"))
            })
            .unwrap()
    );
    assert!(!late(&mut quick), "an earlier follow's answer landed");
    assert_eq!(notices_held(&quick, &one), ["current"]);
}

#[tokio::test]
async fn eviction_must_not_let_an_old_read_win_on_the_same_transport() {
    let one = QuickChatKey::of_row(&row("computer-one", "qs_one"));
    let mut quick = QuickTranscripts::default();
    let listen = |quick: &mut QuickTranscripts| {
        assert_eq!(quick.acquire(&one, true), Some(None));
        let generation = begin_follow(quick, &one);
        let data = page(br#"{"result":{"messages":[{"messageId":"m1","ordinal":1,"role":"assistant","parts":[{"type":"tool","tool":"bash","callId":"id","callKey":"ck_one"}]}]}}"#).unwrap();
        let asked = quick
            .update(&one, |store, pair| {
                store.apply_update(pair, generation, Update::Readable(Readable::Ready));
                store.apply_update(pair, generation, Update::Page(data));
                store.apply_update(pair, generation, Update::NoticesListening);
                store.begin_follow_notices(pair).unwrap()
            })
            .unwrap();
        assert_eq!(asked.calls, ["ck_one"]);
        (generation, asked)
    };
    let (before, old) = listen(&mut quick);
    assert!(quick.release(&one));
    for i in 0..KEPT {
        let other = QuickChatKey::of_row(&row(&format!("other-{i}"), "qs_other"));
        quick.acquire(&other, false);
        assert!(quick.release(&other));
    }
    assert!(quick.store(&one).is_none());
    let (after, new) = listen(&mut quick);
    let apply = |quick: &mut QuickTranscripts, ticket: &_, words| {
        quick
            .update(&one, |store, pair| {
                store.apply_follow_notices(pair, ticket, notices_saying(words))
            })
            .unwrap()
    };
    let stale = apply(&mut quick, &old, "old");
    let current = apply(&mut quick, &new, "new");
    assert_eq!(
        (stale, current, notices_held(&quick, &one)),
        (false, true, vec!["new".to_string()]),
        "generations {before} and {after}"
    );
}

/// A chat forgotten while its follow's answers are still on their way: a
/// late update, wake-record answer or notices answer finds no store and
/// makes none. Read back from disk and followed again, the chat's new
/// follow has a generation no earlier answer carries.
#[tokio::test]
async fn a_late_answer_never_makes_a_forgotten_chat_again() {
    let one = QuickChatKey::of_row(&row("computer-one", "qs_one"));
    let mut quick = QuickTranscripts::default();
    assert_eq!(quick.acquire(&one, true), Some(None));
    let earlier = begin_follow(&mut quick, &one);
    let calls = page(
        br#"{"result":{"messages":[{"messageId":"m1","ordinal":1,"role":"assistant",
            "parts":[{"type":"tool","tool":"bash","callId":"id","callKey":"ck_one"}]}]}}"#,
    )
    .unwrap();
    let (notices, wakes) = quick
        .update(&one, |store, pair| {
            store.apply_update(pair, earlier, Update::Readable(Readable::Ready));
            store.apply_update(pair, earlier, Update::Page(calls));
            store.apply_update(pair, earlier, Update::NoticesListening);
            let notices = store.begin_follow_notices(pair).expect("notices are due");
            // The person's message waits for its wake record before it shows.
            store.apply_update(pair, earlier, Update::Page(page_saying("waiting")));
            let wakes = store
                .begin_wakes(pair, std::time::Instant::now())
                .expect("wake records are due");
            (notices, wakes)
        })
        .unwrap();

    quick.forget(&one);
    assert!(
        quick
            .update(&one, |store, pair| {
                store.apply_update(pair, earlier, Update::Page(page_saying("late")))
            })
            .is_none()
    );
    assert!(
        quick
            .update(&one, |store, pair| {
                store.apply_wakes(
                    pair,
                    &wakes,
                    Ok(Default::default()),
                    std::time::Instant::now(),
                )
            })
            .is_none()
    );
    assert!(
        quick
            .update(&one, |store, pair| {
                store.apply_follow_notices(pair, &notices, notices_saying("late"))
            })
            .is_none()
    );
    assert!(
        quick.store(&one).is_none(),
        "a late answer made the chat again"
    );

    // Read back from disk and followed again.
    quick.restore_with(one.clone(), |store| {
        store.apply_test(&one.pair(), Update::Page(page_saying("saved")));
    });
    assert!(quick.acquire(&one, true).is_some());
    let later = begin_follow(&mut quick, &one);
    assert!(later > earlier, "generations {earlier} and {later}");
    assert_eq!(
        quick.update(&one, |store, pair| {
            store.apply_follow_notices(pair, &notices, notices_saying("late"))
        }),
        Some(false)
    );
    assert!(notices_held(&quick, &one).is_empty());
}
