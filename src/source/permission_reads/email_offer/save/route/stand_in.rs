//! A test's stand-in for this computer's rules module, behind exactly the
//! two calls a save makes on this computer: opening the pinned route and
//! its one request. It records each pin a route was opened to, every
//! request call, and which of them reached the module, and a test can hold
//! the open, the save before its last checks, or the answer.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use serde_json::Value;
use subc_client_rs::{CallError, RouteHandle, RouteTargetPin};
use tokio::sync::oneshot;

use super::{Delivery, Key, classify};
use crate::source::module_catalog::PinRefusal;

/// What one request call comes to.
pub(crate) enum Answer {
    /// The module answered with these bytes.
    Reply(Vec<u8>),
    /// The module answered with this error frame.
    Refused(Value),
    /// The handle went stale with its connection, so nothing reached the
    /// module.
    Stale,
    /// The client proved the request never left, as a refusal marked
    /// with a not-sent cause does.
    NotSent,
    /// The request reached the module and its answer was lost.
    Lost,
}

#[derive(Clone, Default)]
pub(crate) struct StandIn(Arc<Mutex<Script>>);

#[derive(Default)]
struct Script {
    opens: Vec<RouteTargetPin>,
    refuse_open: Option<PinRefusal>,
    hold_open: Option<oneshot::Receiver<()>>,
    hold_handoff: Option<oneshot::Receiver<()>>,
    hold_reply: Option<oneshot::Receiver<()>>,
    answers: VecDeque<Answer>,
    /// Every request call's body, in order.
    requests: Vec<Value>,
    /// The bodies that reached the module.
    forwards: Vec<Value>,
    handles: u16,
}

impl StandIn {
    fn script(&self) -> std::sync::MutexGuard<'_, Script> {
        self.0.lock().unwrap()
    }

    /// The next request call comes to `answer`.
    pub(crate) fn answer(&self, answer: Answer) -> &Self {
        self.script().answers.push_back(answer);
        self
    }

    /// The next route open is refused for its pin.
    pub(in crate::source) fn refuse_open(&self, refusal: PinRefusal) {
        self.script().refuse_open = Some(refusal);
    }

    /// Holds the next route open until the sender is used or dropped.
    pub(crate) fn hold_open(&self) -> oneshot::Sender<()> {
        let (release, wait) = oneshot::channel();
        self.script().hold_open = Some(wait);
        release
    }

    /// Holds the next save before its last checks.
    pub(crate) fn hold_handoff(&self) -> oneshot::Sender<()> {
        let (release, wait) = oneshot::channel();
        self.script().hold_handoff = Some(wait);
        release
    }

    /// Holds the next request's answer, after the module got it.
    pub(crate) fn hold_reply(&self) -> oneshot::Sender<()> {
        let (release, wait) = oneshot::channel();
        self.script().hold_reply = Some(wait);
        release
    }

    /// The pins routes were opened to, in order.
    pub(crate) fn opens(&self) -> Vec<RouteTargetPin> {
        self.script().opens.clone()
    }

    /// Every request call's body, in order.
    pub(crate) fn requests(&self) -> Vec<Value> {
        self.script().requests.clone()
    }

    /// The request bodies that reached the module, in order.
    pub(crate) fn forwards(&self) -> Vec<Value> {
        self.script().forwards.clone()
    }

    pub(super) async fn open(&self, key: &Key) -> Result<RouteHandle, Option<PinRefusal>> {
        let (hold, refused, channel) = {
            let mut script = self.script();
            script.opens.push(key.pin.target.clone());
            script.handles += 1;
            let channel = script.handles;
            (script.hold_open.take(), script.refuse_open.take(), channel)
        };
        if let Some(hold) = hold {
            let _ = hold.await;
        }
        match refused {
            Some(refusal) => Err(Some(refusal)),
            None => Ok(RouteHandle::detached(channel, key.pin.epoch as u32)),
        }
    }

    pub(super) async fn before_handoff(&self) {
        let hold = self.script().hold_handoff.take();
        if let Some(hold) = hold {
            let _ = hold.await;
        }
    }

    pub(super) async fn send(&self, handle: RouteHandle, body: Vec<u8>) -> Delivery {
        let body: Value = serde_json::from_slice(&body).unwrap_or_default();
        let (answer, hold) = {
            let mut script = self.script();
            script.requests.push(body.clone());
            let answer = script.answers.pop_front().unwrap_or(Answer::Lost);
            if matches!(answer, Answer::Reply(_) | Answer::Refused(_) | Answer::Lost) {
                script.forwards.push(body);
            }
            (answer, script.hold_reply.take())
        };
        if let Some(hold) = hold {
            let _ = hold.await;
        }
        match answer {
            Answer::Reply(bytes) => Delivery::Answer(Ok(bytes)),
            Answer::Refused(frame) => Delivery::Answer(Err(CallError::Module(
                serde_json::from_value(frame).expect("an error frame"),
            ))),
            Answer::Stale => classify(Err(CallError::StaleRouteHandle(handle))),
            Answer::NotSent => Delivery::NotSent,
            Answer::Lost => Delivery::Answer(Err(CallError::OutcomeUnknown(
                "the connection dropped".into(),
            ))),
        }
    }
}
