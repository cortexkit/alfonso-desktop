//! What waits, and Apply now, for an Alfonso a paired computer holds: both
//! go to that computer's Prefrontal over its link, each once, and a flush
//! that never left says so.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::{Pending, flush, flush_using, pending_reply, pending_request};
use super::{AGENT, reply_of, sample, wrapped};
use crate::wire::conn::{
    CancelWrite, Conn, PairedError, PairedFailure, PairedFuture, PairedLink, PairedStream, Write,
};
use crate::wire::plan_change::NotApplied;
use crate::wire::{Op, maybe_sent};

/// What the paired computer was handed: a read or a change, by module, with
/// the request it carried.
#[derive(Debug, PartialEq)]
enum Handed {
    Read(&'static str, Value),
    Change(&'static str, Value),
}

/// A paired computer that answers every read and change with `answer`.
struct Computer {
    handed: Mutex<Vec<Handed>>,
    answer: Result<Vec<u8>, PairedError>,
}

impl Computer {
    fn answering(answer: Result<Vec<u8>, PairedError>) -> Arc<Self> {
        Arc::new(Self {
            handed: Mutex::default(),
            answer,
        })
    }

    fn conn(self: &Arc<Self>) -> Conn {
        Conn::Paired {
            fingerprint: "holder".into(),
            link: self.clone(),
            name: None,
        }
    }

    fn handed(&self) -> Vec<Handed> {
        std::mem::take(&mut *self.handed.lock().unwrap())
    }
}

fn parsed(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap()
}

impl PairedLink for Computer {
    fn call(
        &self,
        module: &'static str,
        body: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        self.handed
            .lock()
            .unwrap()
            .push(Handed::Read(module, parsed(&body)));
        let answer = self.answer.clone();
        Box::pin(async move { answer })
    }

    fn change<'a>(
        &'a self,
        module: &'static str,
        _: crate::wire::ChangeOrder,
        head: Vec<u8>,
        _: Option<Vec<u8>>,
        _: Duration,
        _: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        self.handed
            .lock()
            .unwrap()
            .push(Handed::Change(module, parsed(&head)));
        let answer = self.answer.clone();
        Box::pin(async move { answer })
    }

    fn watch(
        &self,
        _: &'static str,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        panic!("neither call watches")
    }
}

/// Apply now over `write`, guarded by the reviewed generation.
async fn apply_now(write: Write) -> Result<super::super::Flushed, NotApplied> {
    let (request, _) = flush(AGENT, Some(319));
    let options = request.options();
    flush_using(&request, |op, params| async move {
        write.call(op, &params, options).await
    })
    .await
}

#[tokio::test]
async fn what_waits_is_read_from_the_holders_prefrontal() {
    let recorded = reply_of(&sample(fixture!(
        "plan-change-view-v1/pending-next-view.json"
    )));
    let holder = Computer::answering(Ok(wrapped(&recorded)));
    let request = pending_request(AGENT);
    let reply = holder
        .conn()
        .call(request.op(), request.params(), request.options())
        .await;
    let read: Pending = pending_reply(reply).unwrap();
    assert_eq!(read.pending_generation, Some(1));
    assert_eq!(
        holder.handed(),
        [Handed::Read(
            "prefrontal",
            json!({"method": "runner_head.pending_changes", "params": {"agent_id": AGENT}})
        )]
    );
}

#[tokio::test]
async fn apply_now_is_handed_to_the_holders_prefrontal_once_as_a_change() {
    let recorded = reply_of(&sample(fixture!(
        "plan-change-view-v1/flush-next-view.json"
    )));
    for (answer, accepted) in [
        (Ok(wrapped(&recorded)), true),
        // A lost answer may have applied it: it is reported, never resent.
        (Err(PairedError::Failed(PairedFailure::TimedOut)), false),
    ] {
        let holder = Computer::answering(answer);
        let result = apply_now(Write::new(holder.conn(), Arc::default())).await;
        assert_eq!(result.is_ok(), accepted, "{result:?}");
        if !accepted {
            assert!(matches!(result, Err(NotApplied::Unknown(_))), "{result:?}");
        }
        assert_eq!(
            holder.handed(),
            [Handed::Change(
                "prefrontal",
                json!({
                    "method": Op::CoreRunnerHeadFlush.name(),
                    "params": {"agent_id": AGENT, "pending_generation": 319},
                })
            )]
        );
    }
}

/// A flush the link never sent, and one whose write was stopped before it
/// left, both say it wasn't sent, so the person may press again; the second
/// never reaches the link.
#[tokio::test]
async fn apply_now_that_never_left_the_app_says_so() {
    let holder = Computer::answering(Err(PairedError::NotSent(PairedFailure::CannotBeReached)));
    let result = apply_now(Write::new(holder.conn(), Arc::default())).await;
    assert!(
        matches!(result, Err(NotApplied::Unreached(_))),
        "{result:?}"
    );
    assert_eq!(holder.handed().len(), 1);

    let holder = Computer::answering(Ok(Vec::new()));
    let cancel = Arc::new(CancelWrite::default());
    cancel.cancel();
    let result = apply_now(Write::new(holder.conn(), cancel)).await;
    assert!(
        matches!(result, Err(NotApplied::Unreached(_))),
        "{result:?}"
    );
    assert!(holder.handed().is_empty());
}

/// The read that may go to a paired computer is only the read: a refused
/// one reaches the dialog with its words, not as a write that may have run.
#[tokio::test]
async fn a_refused_paired_read_is_not_a_lost_write() {
    let holder = Computer::answering(Err(PairedError::Refused {
        code: "not_found".into(),
        message: "no such agent".into(),
        detail: None,
    }));
    let request = pending_request(AGENT);
    let reply = holder
        .conn()
        .call(request.op(), request.params(), request.options())
        .await;
    let error = reply.as_ref().unwrap_err();
    assert!(matches!(error, CallError::Module(_)) && !maybe_sent(error));
    assert!(pending_reply(reply).is_err());
}
