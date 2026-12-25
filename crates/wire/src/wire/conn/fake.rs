//! A paired link that answers from a list and writes down what was sent, for
//! the tests of this crate and of those above it.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::json;

use super::*;

#[derive(Debug, PartialEq, Eq)]
pub enum Sent {
    Call {
        module: &'static str,
        body: Vec<u8>,
        deadline: Duration,
        at: Instant,
    },
    Watch {
        module: &'static str,
        method: &'static str,
        params: Vec<u8>,
        deadline: Duration,
    },
}

#[derive(Default)]
pub struct Fake {
    pub sent: Mutex<Vec<Sent>>,
    pub(super) replies: Mutex<VecDeque<Result<Vec<u8>, PairedError>>>,
    pub(super) stream: Mutex<FakeStream>,
}

#[derive(Default)]
pub struct FakeStream {
    pub(super) items: VecDeque<Result<Vec<u8>, PairedError>>,
    pub(super) dropped: Option<Arc<AtomicBool>>,
}

impl Drop for FakeStream {
    fn drop(&mut self) {
        if let Some(dropped) = &self.dropped {
            dropped.store(true, Ordering::SeqCst);
        }
    }
}

impl PairedStream for FakeStream {
    fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
        Box::pin(async { self.items.pop_front().transpose() })
    }
}

impl PairedLink for Fake {
    fn call(
        &self,
        module: &'static str,
        body: Vec<u8>,
        deadline: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        Box::pin(async move {
            self.sent.lock().unwrap().push(Sent::Call {
                module,
                body,
                deadline,
                at: Instant::now(),
            });
            self.replies
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Ok(Vec::new()))
        })
    }

    fn watch(
        &self,
        module: &'static str,
        method: &'static str,
        params: Vec<u8>,
        deadline: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        Box::pin(async move {
            self.sent.lock().unwrap().push(Sent::Watch {
                module,
                method,
                params,
                deadline,
            });
            Ok(Box::new(std::mem::take(&mut *self.stream.lock().unwrap()))
                as Box<dyn PairedStream>)
        })
    }
}

pub fn paired(fake: Fake) -> (Conn, Arc<Fake>) {
    let fake = Arc::new(fake);
    (
        Conn::Paired {
            fingerprint: "paired-a".into(),
            name: None,
            link: fake.clone(),
        },
        fake,
    )
}

/// A paired link whose watch sends `items` and then ends with the refusal
/// `code`.
pub fn refused_after(
    items: impl IntoIterator<Item = Result<Vec<u8>, PairedError>>,
    code: &str,
) -> (Conn, Arc<Fake>) {
    let items = items
        .into_iter()
        .chain([Err(refused(code, "", None))])
        .collect();
    paired(Fake {
        stream: Mutex::new(FakeStream {
            items,
            dropped: None,
        }),
        ..Default::default()
    })
}

pub fn answers(
    replies: impl IntoIterator<Item = Result<Vec<u8>, PairedError>>,
) -> (Conn, Arc<Fake>) {
    paired(Fake {
        replies: Mutex::new(replies.into_iter().collect()),
        ..Default::default()
    })
}

pub fn refused(code: &str, message: &str, detail: Option<Value>) -> PairedError {
    PairedError::Refused {
        code: code.into(),
        message: message.into(),
        detail,
    }
}

pub fn busy(ms: u64) -> PairedError {
    refused(
        "store_busy",
        "Store is busy",
        Some(json!({"retry_after_ms": ms})),
    )
}
