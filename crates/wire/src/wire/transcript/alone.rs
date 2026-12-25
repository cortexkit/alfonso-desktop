//! One of the three parts of a follow on its own, over the same driver the
//! app runs: a test then sees that part's requests and nothing between them.

use super::{Bindings, Conn, Duration, Held, Op, Update, bindings, follow_session, mpsc};
use crate::wire::conn::{PairedError, PairedFuture, PairedLink, PairedStream};
use std::{future::Future, pin::pin, sync::Arc};
use tokio::sync::{Notify, watch};

/// A link that carries only `watch`, and page reads, which only the stored
/// messages send. Any other watch waits forever to be opened.
struct Only {
    link: Arc<dyn PairedLink>,
    watch: Op,
}

impl PairedLink for Only {
    fn call(
        &self,
        module: &'static str,
        body: Vec<u8>,
        timeout: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        if self.watch == Op::OccipitalTranscriptWatch {
            self.link.call(module, body, timeout)
        } else {
            Box::pin(std::future::pending())
        }
    }

    fn watch(
        &self,
        module: &'static str,
        method: &'static str,
        params: Vec<u8>,
        timeout: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        if method == self.watch.name() {
            self.link.watch(module, method, params, timeout)
        } else {
            Box::pin(std::future::pending())
        }
    }
}

/// Follows with `watch` alone. The chat being readable, and its live watches
/// closing, isn't one part's to say, so `tx` doesn't hear it.
async fn alone(
    conn: Conn,
    key: super::Key,
    resume: Option<Held>,
    shown: watch::Receiver<bool>,
    tx: mpsc::UnboundedSender<Update>,
    watch: Op,
) {
    let Conn::Paired {
        fingerprint,
        name,
        link,
    } = conn
    else {
        panic!("these tests answer over a paired link");
    };
    let conn = Conn::Paired {
        fingerprint,
        name,
        link: Arc::new(Only { link, watch }),
    };
    let (_, sessions): (_, Bindings) = bindings(None);
    let (inner, mut updates) = mpsc::unbounded_channel();
    let mut follow = pin!(follow_session(conn, key, resume, shown, sessions, inner));
    let mut over = false;
    std::future::poll_fn(|cx| {
        if !over {
            over = follow.as_mut().poll(cx).is_ready();
        }
        while let std::task::Poll::Ready(Some(update)) = updates.poll_recv(cx) {
            if !matches!(update, Update::Readable(_) | Update::Unwatched) {
                let _ = tx.send(update);
            }
        }
        if over {
            std::task::Poll::Ready(())
        } else {
            std::task::Poll::Pending
        }
    })
    .await;
}

pub(super) async fn read_and_watch(
    conn: Conn,
    harness: String,
    session: String,
    tx: mpsc::UnboundedSender<Update>,
    _reply_ended: Arc<Notify>,
    shown: &watch::Receiver<bool>,
    resume: Option<Held>,
) {
    let op = Op::OccipitalTranscriptWatch;
    alone(conn, (harness, session), resume, shown.clone(), tx, op).await;
}

pub(super) async fn watch_display(
    conn: Conn,
    harness: String,
    session: String,
    tx: mpsc::UnboundedSender<Update>,
    _reply_ended: Arc<Notify>,
) {
    let (_shown, visible) = watch::channel(true);
    let op = Op::OccipitalDisplayWatch;
    alone(conn, (harness, session), None, visible, tx, op).await;
}

pub(super) async fn watch_notices(conn: Conn, key: super::Key, tx: mpsc::UnboundedSender<Update>) {
    let (_shown, visible) = watch::channel(true);
    alone(conn, key, None, visible, tx, Op::OccipitalNoticesWatch).await;
}
