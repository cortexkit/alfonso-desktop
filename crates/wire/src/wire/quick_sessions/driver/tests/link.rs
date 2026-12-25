//! A recording stand-in for a paired computer's link. Calls and
//! subscriptions go through the real `Conn::Paired` path, so the module,
//! body and deadline recorded here are exactly what a real link would carry.
//! A test scripts how each subscription behaves: it never opens, fails to
//! open, or opens and yields the frames, clean close or refusal the test
//! sends. Anything the driver must never do (a write, a method outside the
//! quick-session reads, or a call or subscription nobody scripted) is
//! recorded as a fault rather than only panicking, so a test sees it even
//! when it came from a task nobody awaits.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};

use tokio::sync::{mpsc, oneshot};

use crate::wire::conn::{
    CancelWrite, Conn, PairedError, PairedFailure, PairedFuture, PairedLink, PairedStream,
};

/// The only methods the driver may send.
const ALLOWED: [&str; 3] = ["session.watch", "session.list", "session.personas"];

type Reply = Result<Vec<u8>, PairedError>;

/// One step of an open subscription: a frame, a clean close (`Ok(None)`),
/// or a refusal.
type Frame = Result<Option<Vec<u8>>, PairedError>;

/// How the link answers the next subscription.
enum Opening {
    /// The subscription never opens. The receiver is dropped, closing the
    /// test's sender, when the driver gives the attempt up.
    Stall(oneshot::Receiver<()>),
    /// Opening the subscription fails.
    Fail(PairedError),
    /// The subscription opens and yields what the test sends.
    Open(mpsc::UnboundedReceiver<Frame>),
}

/// The test's end of one open subscription.
pub(super) struct Stream(mpsc::UnboundedSender<Frame>);

impl Stream {
    /// Send a notice as the service would encode it.
    pub(super) fn notice(&self, notice: &serde_json::Value) {
        self.raw(&serde_json::to_vec(notice).unwrap());
    }

    /// Send a frame of exactly these bytes.
    pub(super) fn raw(&self, bytes: &[u8]) {
        self.0.send(Ok(Some(bytes.to_vec()))).unwrap();
    }

    pub(super) fn close(&self) {
        self.0.send(Ok(None)).unwrap();
    }

    pub(super) fn refuse(&self) {
        self.0
            .send(Err(PairedError::Refused {
                code: "unavailable".into(),
                message: "provider prose that is never read".into(),
                detail: None,
            }))
            .unwrap();
    }

    /// Whether the driver dropped the subscription.
    pub(super) fn is_dropped(&self) -> bool {
        self.0.is_closed()
    }
}

struct Frames(mpsc::UnboundedReceiver<Frame>);

impl PairedStream for Frames {
    fn next(&mut self) -> PairedFuture<'_, Frame> {
        Box::pin(async move {
            match self.0.recv().await {
                Some(frame) => frame,
                // The test let go of the stream without ending it.
                None => std::future::pending().await,
            }
        })
    }
}

/// How the link answers the next call.
pub(super) enum Answer {
    Now(Reply),
    /// Wait for the test to release the answer, or for the call's deadline.
    Held(oneshot::Receiver<Reply>),
}

#[derive(Default)]
pub(super) struct Link {
    sent: Mutex<Vec<String>>,
    answers: Mutex<VecDeque<Answer>>,
    openings: Mutex<VecDeque<Opening>>,
    faults: Mutex<Vec<String>>,
}

impl Link {
    pub(super) fn new() -> Arc<Self> {
        Arc::default()
    }

    /// A connection over this link under the given pairing fingerprint.
    pub(super) fn conn(self: &Arc<Self>, fingerprint: &str) -> Conn {
        Conn::Paired {
            fingerprint: fingerprint.into(),
            link: self.clone(),
            name: None,
        }
    }

    pub(super) fn answer(&self, answer: Answer) {
        self.answers.lock().unwrap().push_back(answer);
    }

    /// Hold the next call's answer until the returned sender releases it.
    pub(super) fn hold(&self) -> oneshot::Sender<Reply> {
        let (release, held) = oneshot::channel();
        self.answer(Answer::Held(held));
        release
    }

    /// Open the next subscription; the returned stream feeds it.
    pub(super) fn open_watch(&self) -> Stream {
        let (frames, received) = mpsc::unbounded_channel();
        self.openings
            .lock()
            .unwrap()
            .push_back(Opening::Open(received));
        Stream(frames)
    }

    /// Never open the next subscription. The returned sender closes when
    /// the driver stops waiting for it.
    pub(super) fn stall_watch(&self) -> oneshot::Sender<()> {
        let (stall, held) = oneshot::channel();
        self.openings
            .lock()
            .unwrap()
            .push_back(Opening::Stall(held));
        stall
    }

    /// Fail to open the next subscription.
    pub(super) fn fail_watch(&self) {
        self.openings
            .lock()
            .unwrap()
            .push_back(Opening::Fail(PairedError::Failed(
                PairedFailure::CannotBeReached,
            )));
    }

    /// Every call and watch sent so far, as `module body deadline`.
    pub(super) fn sent(&self) -> Vec<String> {
        self.sent.lock().unwrap().clone()
    }

    pub(super) fn faults(&self) -> Vec<String> {
        self.faults.lock().unwrap().clone()
    }

    fn fault(&self, fault: String) {
        self.faults.lock().unwrap().push(fault);
    }
}

impl PairedLink for Link {
    fn call(
        &self,
        module: &'static str,
        body: Vec<u8>,
        deadline: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        let text = String::from_utf8(body).expect("a request is text");
        let method =
            serde_json::from_str::<serde_json::Value>(&text).expect("a request is JSON")["method"]
                .as_str()
                .map(str::to_owned);
        if !method
            .as_deref()
            .is_some_and(|method| ALLOWED.contains(&method))
        {
            self.fault(format!("call outside the allowed reads: {method:?}"));
        }
        self.sent
            .lock()
            .unwrap()
            .push(format!("{module} {text} {deadline:?}"));
        let answer = self.answers.lock().unwrap().pop_front();
        if answer.is_none() {
            self.fault("a call with no scripted answer".into());
        }
        Box::pin(async move {
            match answer {
                Some(Answer::Now(reply)) => reply,
                Some(Answer::Held(held)) => match tokio::time::timeout(deadline, held).await {
                    Ok(Ok(reply)) => reply,
                    Ok(Err(_)) => Err(PairedError::Failed(PairedFailure::CannotBeReached)),
                    Err(_) => Err(PairedError::Failed(PairedFailure::TimedOut)),
                },
                None => Err(PairedError::NotSent(PairedFailure::CannotBeReached)),
            }
        })
    }

    fn change<'a>(
        &'a self,
        module: &'static str,
        _order: crate::wire::ChangeOrder,
        _head: Vec<u8>,
        _payload: Option<Vec<u8>>,
        _deadline: Duration,
        _cancel: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        self.fault(format!("a write was attempted on {module}"));
        Box::pin(async { Err(PairedError::NotSent(PairedFailure::CannotBeReached)) })
    }

    fn watch(
        &self,
        module: &'static str,
        method: &'static str,
        params: Vec<u8>,
        deadline: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        if !ALLOWED.contains(&method) {
            self.fault(format!("watch outside the allowed reads: {method}"));
        }
        let params = String::from_utf8_lossy(&params);
        self.sent
            .lock()
            .unwrap()
            .push(format!("{module} watch {method} {params} {deadline:?}"));
        let opening = self.openings.lock().unwrap().pop_front();
        if opening.is_none() {
            self.fault("a watch with no scripted answer".into());
        }
        Box::pin(async move {
            match opening {
                Some(Opening::Open(frames)) => {
                    Ok(Box::new(Frames(frames)) as Box<dyn PairedStream>)
                }
                Some(Opening::Fail(error)) => Err(error),
                Some(Opening::Stall(held)) => {
                    let _ = held.await;
                    std::future::pending().await
                }
                None => std::future::pending().await,
            }
        })
    }
}
