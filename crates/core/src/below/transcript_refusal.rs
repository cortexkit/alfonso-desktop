//! Tests of `crate::wire` that need a page: its words, rows or controls.

use crate::clock::Zone;
use crate::panes::work_side::Opening;
use crate::panes::work_side::Worker;
use crate::panes::work_side::opening;
use crate::panes::work_side::read_plan;
use crate::step_log::ExactReads;
use crate::wire::conn::Conn;
use crate::wire::conn::PairedError;
use crate::wire::conn::PairedFuture;
use crate::wire::conn::PairedLink;
use crate::wire::conn::PairedStream;
use crate::wire::context::SessionRead;
use crate::wire::transcript::Key;
use crate::wire::transcript::ReadError;
use crate::wire::transcript::Readable;
use crate::wire::transcript::State;
use crate::wire::transcript::Transcripts;
use crate::wire::transcript::Update;
use crate::wire::transcript::bindings;
use crate::wire::transcript::fetch_exact;
use crate::wire::transcript::follow_session;
use crate::wire::transcript::page;
use crate::wire::transcript::read_failure;
use crate::wire::*;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

const PAGE_ERROR: &[u8] = fixture_bytes!("phone-reader-chat-not-readable-v1/01-page.json");

const DETAILS_ERROR: &[u8] = fixture_bytes!("phone-reader-chat-not-readable-v1/02-details.json");

const EXACT_ERROR: &[u8] = fixture_bytes!("phone-reader-chat-not-readable-v1/03-exact-read.json");

const TRANSCRIPT_ERROR: &[u8] =
    fixture_bytes!("phone-reader-chat-not-readable-v1/04-transcript-watch.json");

const DISPLAY_ERROR: &[u8] =
    fixture_bytes!("phone-reader-chat-not-readable-v1/05-display-watch.json");

/// The fixture is the terminal body, not an event on the stream.
struct Refused {
    call: Mutex<Option<PairedError>>,
    watch: Mutex<Option<(&'static str, PairedError)>>,
}

struct Terminal(Option<PairedError>);

impl PairedStream for Terminal {
    fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
        let refusal = self.0.take();
        Box::pin(async move { refusal.map_or(Ok(None), Err) })
    }
}

impl PairedLink for Refused {
    fn call(
        &self,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        let refusal = self.call.lock().unwrap().take();
        Box::pin(async move {
            refusal.map_or_else(
                || Ok(br#"{"result":{"version":"v1","messages":[]}}"#.to_vec()),
                Err,
            )
        })
    }

    fn watch(
        &self,
        _: &'static str,
        method: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        let refusal = self
            .watch
            .lock()
            .unwrap()
            .take_if(|(expected, _)| *expected == method);
        Box::pin(async move {
            if let Some((_, refusal)) = refusal {
                Ok(Box::new(Terminal(Some(refusal))) as Box<dyn PairedStream>)
            } else {
                std::future::pending().await
            }
        })
    }
}

fn refusal(frame: &[u8]) -> PairedError {
    let ErrorBody {
        code,
        message,
        detail,
    } = serde_json::from_slice(frame).unwrap();
    PairedError::Refused {
        code,
        message,
        detail,
    }
}

fn conn(call: Option<&[u8]>, watch: Option<(Op, &[u8])>) -> Conn {
    Conn::Paired {
        fingerprint: "workshop".into(),
        name: None,
        link: Arc::new(Refused {
            call: Mutex::new(call.map(refusal)),
            watch: Mutex::new(watch.map(|(op, frame)| (op.name(), refusal(frame)))),
        }),
    }
}

fn seed(chats: &mut Transcripts, key: &Key) {
    chats.apply_test(key, Update::Readable(Readable::Ready));
    let page = page(br#"{"result":{"nextBeforeOrdinal":8,"messages":[{"messageId":"held","ordinal":8,"role":"assistant","timestamp":0,"parts":[{"type":"tool","tool":"read","content":"held words"}]}]}}"#).unwrap();
    assert_eq!(page.messages.len(), 1);
    chats.apply_test(key, Update::Page(page));
}

fn apply<T, F>(chats: &mut Transcripts, key: &Key, answer: Result<T, ReadError<F>>) {
    if let Err(ReadError::NotReadable(refusal)) = answer {
        chats.refuse_read(key, refusal);
    }
}

async fn follow(chats: &mut Transcripts, key: &Key, conn: Conn, shown: bool) {
    let (send, mut updates) = tokio::sync::mpsc::unbounded_channel();
    let (show, visible) = tokio::sync::watch::channel(shown);
    let (owner, bindings) = bindings(None);
    let task = tokio::spawn(follow_session(
        conn,
        key.clone(),
        None,
        visible,
        bindings,
        send,
    ));
    let generation = chats.begin_follow(
        key,
        crate::wire::transcript::Reading::new(task.abort_handle(), show, owner),
    );
    tokio::time::timeout(Duration::from_secs(1), task)
        .await
        .expect("the refused follow must end without a retry timer")
        .unwrap();
    while let Some(update) = updates.recv().await {
        chats.apply_update(key, generation, update);
    }
}

const KEY_PAGE: &[u8] = fixture_bytes!("phone-reader-read-cause-v1/01-page-key-unavailable.json");

const KEY_DETAILS: &[u8] =
    fixture_bytes!("phone-reader-read-cause-v1/02-details-key-unavailable.json");

const NO_CAUSE: &[u8] = fixture_bytes!("phone-reader-read-cause-v1/04-page-no-cause.json");

const UNLOCKING_WORDS: &str =
    "This chat is still unlocking after a restart. It tries again by itself.";

fn worker(key: &Key) -> Worker {
    let row = serde_json::from_value(serde_json::json!({
        "type":"Mason", "title":"Check the report", "state":"running",
        "session":{"harness":key.0, "runner":"broca", "session":key.1}
    }))
    .unwrap();
    let Some(Opening::Transcript(work)) = opening(&row) else {
        panic!("a registered task opens")
    };
    Worker::from_work(&work).unwrap()
}

fn due(chats: &Transcripts, key: &Key, now: Instant) -> Option<Duration> {
    read_plan(
        &worker(key),
        chats,
        &session_facts::SessionFactsReads::default(),
        &SessionRead::default(),
        now,
    )
    .facts_in
}

#[tokio::test]
async fn chat_not_readable_frames_stop_every_read_at_once_and_an_hour_later() {
    let key = ("broca".into(), "refused".into());
    let other = ("broca".into(), "other".into());
    for (index, kind) in [
        "page",
        "details",
        "exact",
        "transcript watch",
        "display watch",
    ]
    .into_iter()
    .enumerate()
    {
        let mut chats = Transcripts::default();
        seed(&mut chats, &key);
        seed(&mut chats, &other);
        let now = Instant::now();
        assert!(chats.older_request(&key).is_some());
        assert!(chats.simple_request(&key).is_some());
        assert_eq!(due(&chats, &key, now), Some(Duration::ZERO));
        match index {
            0 => follow(&mut chats, &key, conn(Some(PAGE_ERROR), None), false).await,
            1 => apply(
                &mut chats,
                &key,
                session_facts::read(&conn(Some(DETAILS_ERROR), None), &key).await,
            ),
            2 => apply(
                &mut chats,
                &key,
                fetch_exact(&conn(Some(EXACT_ERROR), None), &key, 8, "held").await,
            ),
            3 => {
                follow(
                    &mut chats,
                    &key,
                    conn(None, Some((Op::OccipitalTranscriptWatch, TRANSCRIPT_ERROR))),
                    false,
                )
                .await
            }
            4 => {
                follow(
                    &mut chats,
                    &key,
                    conn(None, Some((Op::OccipitalDisplayWatch, DISPLAY_ERROR))),
                    true,
                )
                .await
            }
            _ => unreachable!(),
        }
        assert!(
            chats.acquire(&key, true).is_none(),
            "{kind}: a new follow is due for the refused chat"
        );
        assert!(chats.of(&key).is_none(), "{kind}: the chat is still held");
        assert_eq!(
            chats.readable_of(&key),
            Some(Readable::NotReadable),
            "{kind}"
        );
        assert_eq!(chats.held_watches(Some(&key)), 0);
        let message = chats.of(&other).unwrap().messages[0].clone();
        let exact = ExactReads::default();
        for at in [now, now + Duration::from_secs(3600)] {
            assert!(chats.acquire(&key, true).is_none());
            assert!(chats.older_request(&key).is_none());
            assert!(chats.simple_request(&key).is_none());
            assert!(chats.begin_wakes(&key, at).is_none());
            assert!(chats.notices_request(&key).is_none());
            assert!(
                exact
                    .request(&key, &message, chats.readable_of(&key))
                    .is_none()
            );
            assert_eq!(due(&chats, &key, at), None);
            assert_eq!(due(&chats, &other, at), Some(Duration::ZERO));
            assert!(chats.older_request(&other).is_some());
            assert!(chats.simple_request(&other).is_some());
        }
        chats.new_connection();
        assert!(
            chats.acquire(&key, true).is_some(),
            "{kind}: reconnect did not make the chat due"
        );
        assert_eq!(due(&chats, &key, now), Some(Duration::ZERO));
    }
}

#[tokio::test]
async fn archived_chat_page_or_details_refusal_is_final_until_confirmed_restore() {
    let key = ("broca".into(), "archived".into());
    for (page, refusal) in [
        (
            true,
            &fixture_bytes!("phone-reader-archived-v1/01-page-archived.json")[..],
        ),
        (
            false,
            &fixture_bytes!("phone-reader-archived-v1/02-details-archived.json")[..],
        ),
    ] {
        let mut chats = Transcripts::default();
        seed(&mut chats, &key);
        if page {
            tokio::time::timeout(
                Duration::from_secs(2),
                follow(&mut chats, &key, conn(Some(refusal), None), false),
            )
            .await
            .expect("the archived transcript follower must stop");
        } else {
            apply(
                &mut chats,
                &key,
                session_facts::read(&conn(Some(refusal), None), &key).await,
            );
        }
        assert_eq!(
            chats.refusal_words(&key, "Casey").as_deref(),
            Some("Casey is archived.")
        );
        assert_eq!(
            due(&chats, &key, Instant::now() + Duration::from_secs(3600)),
            None
        );
        assert!(chats.new_connection().is_empty());
        assert!(chats.acquire(&key, true).is_none());
        let archive = chats.archive_of(&key).unwrap().to_owned();
        assert!(!chats.clear_archive(&key, "another archive"));
        assert!(chats.clear_archive(&key, &archive));
        assert!(chats.acquire(&key, true).is_some());
    }
}

#[test]
fn chat_unlocking_transcript_wording_is_only_for_an_empty_chat() {
    use crate::panes::runs::session_notice;
    use crate::step_log::empty_line;

    let key = ("broca".into(), "chat".into());
    let mut chats = Transcripts::default();
    chats.apply_test(&key, Update::Readable(Readable::Ready));
    let error = CallError::from(refusal(KEY_PAGE));
    let refused = || read_failure(&error, &key.1, "newest page failed");
    chats.apply_test(&key, refused());
    let chat = chats.of(&key).unwrap();
    assert_eq!(
        session_notice(Some(chat), "Reading").as_deref(),
        Some(UNLOCKING_WORDS),
        "empty transcript should use the approved unlocking line"
    );
    assert_eq!(empty_line(false, chat).as_deref(), Some(UNLOCKING_WORDS));
    let revision = chat.revision();
    chats.apply_test(&key, refused());
    assert_eq!(
        chats.of(&key).unwrap().revision(),
        revision,
        "the same cause should not change what the pane reads"
    );

    let previous = "Chat Views is busy right now. The app tries again.";
    chats.apply_test(
        &key,
        read_failure(
            &CallError::from(refusal(NO_CAUSE)),
            &key.1,
            "newest page failed",
        ),
    );
    let chat = chats.of(&key).unwrap();
    assert_eq!(
        session_notice(Some(chat), "Reading").as_deref(),
        Some(previous)
    );
    assert_eq!(empty_line(false, chat).as_deref(), Some(previous));

    chats.apply_test(&key, refused());
    seed(&mut chats, &key);
    let chat = chats.of(&key).unwrap();
    assert_eq!(chat.state, State::Live);
    assert_eq!(chat.messages.len(), 1);
    chats.apply_test(&key, refused());
    let chat = chats.of(&key).unwrap();
    assert_eq!(chat.messages[0].message_id, "held");
    assert_ne!(
        session_notice(Some(chat), "Reading").as_deref(),
        Some(UNLOCKING_WORDS)
    );
    assert_eq!(empty_line(true, chat), None);
}

#[tokio::test]
async fn chat_unlocking_details_words_replace_only_the_typed_refusal() {
    use crate::panes::work_side::{SectionBody, details};

    let key = ("broca".into(), "chat".into());
    let worker = worker(&key);
    let now = Instant::now();
    let mut held = session_facts::SessionFactsReads::default();
    for (sample, words) in [
        (KEY_DETAILS, UNLOCKING_WORDS),
        (
            NO_CAUSE,
            "Chat Views is busy right now. The app tries again.",
        ),
    ] {
        held.begin(&key, 0, now);
        let Err(ReadError::Failed(reason)) =
            session_facts::read(&conn(Some(sample), None), &key).await
        else {
            panic!("expected an ordinary session details refusal");
        };
        held.apply(&key, Err(reason));
        let [_, tokens, ..] = details(&worker, held.of(&key), None, 0, Zone::Local);
        let SectionBody::Note(note) = tokens.body else {
            panic!("expected the session details refusal note");
        };
        assert_eq!(
            note, words,
            "session details should not draw the module's message for a known unlocking cause"
        );
    }
    assert_eq!(
        held.due_in(&key, 0, false, now),
        Some(crate::wire::retry_wait(2))
    );

    held.apply(&key, Ok(session_facts::SessionFacts::default()));
    let Err(ReadError::Failed(reason)) =
        session_facts::read(&conn(Some(KEY_DETAILS), None), &key).await
    else {
        panic!("expected a session details refusal");
    };
    held.apply(&key, Err(reason));
    assert!(
        held.of(&key).is_ok(),
        "a refused refresh kept the good facts"
    );
}
