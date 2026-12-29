//! What a page says while a chat can't be read yet.

use crate::clock::Zone;
use crate::panes::work_side::{Opening, Worker, opening};
use crate::wire::conn::{Conn, PairedError, PairedFuture, PairedLink, PairedStream};
use crate::wire::transcript::{Key, ReadError};
use crate::wire::*;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use subc_protocol::ErrorBody;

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
        let names = Default::default();
        let [_, tokens, ..] = details(&worker, held.of(&key), None, &names, 0, Zone::Local);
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
