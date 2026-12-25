//! A stand-in for the connection in tests of the flow reads. It records
//! every request in the order made, and answers each one at once or holds
//! it until the test releases it, so a test can let replies land in any
//! order, or never.

use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};

use alfonso_core::wire::Op;
use serde_json::Value;
use tokio::sync::oneshot;

type Reply = Result<Vec<u8>, String>;
type Answer = Box<dyn Fn(Op, &Value) -> Option<Reply> + Send + Sync>;

pub(crate) struct Replay {
    /// The reply to send at once, or none to hold the request.
    answer: Answer,
    calls: Mutex<Calls>,
    epoch: AtomicU64,
}

#[derive(Default)]
struct Calls {
    asked: Vec<(Op, Value)>,
    held: Vec<(Op, Value, oneshot::Sender<Reply>)>,
}

impl Replay {
    /// A stand-in whose `answer` gives the reply to send at once for each
    /// request, or none to hold it until [`Self::release`].
    pub(crate) fn new(
        answer: impl Fn(Op, &Value) -> Option<Reply> + Send + Sync + 'static,
    ) -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            answer: Box::new(answer),
            calls: Mutex::default(),
            epoch: AtomicU64::new(1),
        })
    }

    /// The number of the connection this stands in for, 1 for the first.
    pub(super) fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Relaxed)
    }

    /// Has the connection made again, which the app is yet to hear.
    pub(crate) fn connect_again(&self) -> u64 {
        self.epoch.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Every request made so far, in the order made.
    pub(crate) fn asked(&self) -> Vec<(Op, Value)> {
        self.calls.lock().expect("replay calls").asked.clone()
    }

    /// The requests still waiting for a reply, in the order made.
    pub(crate) fn held(&self) -> Vec<(Op, Value)> {
        let calls = self.calls.lock().expect("replay calls");
        calls
            .held
            .iter()
            .map(|(op, params, _)| (*op, params.clone()))
            .collect()
    }

    /// Answers the earliest held request for `op` with `params`.
    pub(crate) fn release(&self, op: Op, params: &Value, reply: Reply) {
        self.release_at(op, params, reply, false);
    }

    /// Answers the latest held request for `op` with `params`, so a later
    /// request can be answered before an earlier one just like it.
    pub(crate) fn release_latest(&self, op: Op, params: &Value, reply: Reply) {
        self.release_at(op, params, reply, true);
    }

    fn release_at(&self, op: Op, params: &Value, reply: Reply, latest: bool) {
        let mut calls = self.calls.lock().expect("replay calls");
        let matches = |(held, asked, _): &(Op, Value, _)| *held == op && asked == params;
        let at = if latest {
            calls.held.iter().rposition(matches)
        } else {
            calls.held.iter().position(matches)
        }
        .unwrap_or_else(|| panic!("no {op:?} {params} is held"));
        let (_, _, waiting) = calls.held.remove(at);
        // The read's task may have been let go meanwhile; nothing then waits.
        let _ = waiting.send(reply);
    }

    pub(super) async fn call(&self, op: Op, params: Value) -> Reply {
        // The answer is asked for outside the lock, so a test's answer that
        // panics leaves the record readable.
        let reply = (self.answer)(op, &params);
        let waiting = {
            let mut calls = self.calls.lock().expect("replay calls");
            calls.asked.push((op, params.clone()));
            if let Some(reply) = reply {
                return reply;
            }
            let (tx, rx) = oneshot::channel();
            calls.held.push((op, params, tx));
            rx
        };
        waiting
            .await
            .unwrap_or_else(|_| Err("the test let the request go unanswered".into()))
    }
}
