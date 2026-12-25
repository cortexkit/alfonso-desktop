use super::alone::read_and_watch;
use super::*;
use crate::wire::conn::{PairedError, PairedFuture, PairedLink, PairedStream};
use crate::wire::session_facts;
use std::sync::{Arc, Mutex};
use subc_protocol::ErrorBody;
const DETAILS_ERROR: &[u8] = fixture_bytes!("phone-reader-chat-not-readable-v1/02-details.json");
const TRANSCRIPT_ERROR: &[u8] =
    fixture_bytes!("phone-reader-chat-not-readable-v1/04-transcript-watch.json");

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

fn apply<T, F>(chats: &mut Transcripts, key: &Key, answer: Result<T, ReadError<F>>) {
    if let Err(ReadError::NotReadable(refusal)) = answer {
        chats.refuse_read(key, refusal);
    }
}

async fn follow(chats: &mut Transcripts, key: &Key, conn: Conn, shown: bool) {
    let (send, mut updates) = mpsc::unbounded_channel();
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
    let generation = chats.begin_follow(key, Reading::new(task.abort_handle(), show, owner));
    tokio::time::timeout(Duration::from_secs(1), task)
        .await
        .expect("the refused follow must end without a retry timer")
        .unwrap();
    while let Some(update) = updates.recv().await {
        chats.apply_update(key, generation, update);
    }
}

#[tokio::test]
async fn chat_not_readable_watch_refusal_releases_its_slots() {
    let mut chats = Transcripts::default();
    let refused = ("broca".into(), "refused".into());
    let mut tasks = Vec::new();
    for id in 0..(WATCHES / WATCHES_SHOWN) {
        let key = if id == 0 {
            refused.clone()
        } else {
            ("broca".into(), id.to_string())
        };
        assert!(chats.acquire(&key, true).is_some());
        let (shown, _) = tokio::sync::watch::channel(true);
        let task = tokio::spawn(std::future::pending::<()>());
        chats.begin_follow(&key, Reading::new(task.abort_handle(), shown, None));
        tasks.push(task);
    }
    assert_eq!(chats.held_watches(None), WATCHES);
    tasks[0].abort();
    follow(
        &mut chats,
        &refused,
        conn(None, Some((Op::OccipitalTranscriptWatch, TRANSCRIPT_ERROR))),
        true,
    )
    .await;
    assert_eq!(chats.held_watches(None), WATCHES - WATCHES_SHOWN);
    let another = ("broca".into(), "another".into());
    assert_eq!(chats.held_watches(Some(&another)), WATCHES);
    assert!(chats.acquire(&another, true).is_some());
    let (shown, _) = tokio::sync::watch::channel(true);
    let task = tokio::spawn(std::future::pending::<()>());
    chats.begin_follow(&another, Reading::new(task.abort_handle(), shown, None));
    assert_eq!(chats.held_watches(None), WATCHES);
}

#[tokio::test]
async fn chat_not_readable_details_stop_the_next_page_read() {
    let key = ("broca".into(), "refused".into());
    let mut chats = Transcripts::default();
    let answer = session_facts::read(&conn(Some(DETAILS_ERROR), None), &key).await;
    apply(&mut chats, &key, answer);
    assert!(
        chats.acquire(&key, true).is_none(),
        "a page read is due after the details refusal"
    );
}

const KEY_PAGE: &[u8] = fixture_bytes!("phone-reader-read-cause-v1/01-page-key-unavailable.json");
const KEY_DETAILS: &[u8] =
    fixture_bytes!("phone-reader-read-cause-v1/02-details-key-unavailable.json");
const NO_CAUSE: &[u8] = fixture_bytes!("phone-reader-read-cause-v1/04-page-no-cause.json");

#[tokio::test]
async fn chat_unlocking_decodes_the_pinned_refusals() {
    for (sample, expected) in [
        (KEY_PAGE, Some(Unlocking::KeyUnavailable)),
        (
            fixture_bytes!("phone-reader-read-cause-v1/03-page-credentials-unavailable.json")
                .as_slice(),
            Some(Unlocking::CredentialsUnavailable),
        ),
        (NO_CAUSE, None),
        (
            fixture_bytes!("phone-reader-read-cause-v1/05-page-cause-not-a-code.json").as_slice(),
            None,
        ),
    ] {
        let error = CallError::from(refusal(sample));
        let update = read_failure(&error, "chat", "newest page failed");
        let actual = match &update {
            Update::Unlocking { cause, diagnostic } => {
                let body: ErrorBody = serde_json::from_slice(sample).unwrap();
                assert!(diagnostic.contains(&body.message));
                Some(*cause)
            }
            Update::Failed(_) => None,
            _ => panic!("expected a failed read"),
        };
        assert_eq!(
            actual, expected,
            "newest page did not keep its typed refusal cause"
        );
        if let Update::Failed(reason) = update {
            assert_eq!(reason, "Chat Views is busy right now. The app tries again.");
        }
    }

    let key = ("broca".into(), "chat".into());
    let details = session_facts::read(&conn(Some(KEY_DETAILS), None), &key).await;
    assert!(
        matches!(
            details,
            Err(ReadError::Failed(session_facts::Failure::Unlocking {
                cause: Unlocking::KeyUnavailable,
                ..
            }))
        ),
        "session details did not keep its typed refusal cause: {details:?}"
    );
}

#[tokio::test]
async fn chat_unlocking_from_an_empty_transcript_watch_ending() {
    // Occipital's samples don't have a watch case. Send the same error body
    // as the terminal refusal after the reader accepted an empty claim.
    let conn = conn(None, Some((Op::OccipitalTranscriptWatch, KEY_PAGE)));
    let (send, mut updates) = mpsc::unbounded_channel();
    let (_show, visible) = tokio::sync::watch::channel(true);
    let task = tokio::spawn(async move {
        read_and_watch(
            conn,
            "broca".into(),
            "chat".into(),
            send,
            Arc::default(),
            &visible,
            None,
        )
        .await;
    });
    let [page, claim, failure] = tokio::time::timeout(Duration::from_secs(1), async {
        [
            updates.recv().await,
            updates.recv().await,
            updates.recv().await,
        ]
    })
    .await
    .expect("the watch did not deliver its refusal");
    task.abort();
    assert!(matches!(page, Some(Update::Page(page)) if page.messages.is_empty()));
    assert!(matches!(claim, Some(Update::Held(None))));
    assert!(
        matches!(
            failure,
            Some(Update::Unlocking {
                cause: Unlocking::KeyUnavailable,
                ..
            })
        ),
        "the refused watch did not keep its typed cause"
    );
}

const GONE_CHAT: &[u8] = br#"{
    "code":"unknown_session",
    "message":"broca: module error unknown_session: session does not exist (session_unknown)"
}"#;

#[tokio::test]
async fn chat_read_refusal_says_a_missing_session_is_no_longer_kept() {
    let error = CallError::from(refusal(GONE_CHAT));
    let Update::Failed(words) = read_failure(&error, "chat", "newest page failed") else {
        panic!("expected a failed read");
    };
    assert_eq!(words, "This chat is no longer kept.");

    let key = ("broca".into(), "chat".into());
    let refusal = session_facts::read(&conn(Some(GONE_CHAT), None), &key).await;
    assert!(matches!(refusal,
        Err(ReadError::Failed(session_facts::Failure::Other(words)))
            if words == "This chat is no longer kept."
    ));
}
