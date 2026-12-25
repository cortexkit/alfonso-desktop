//! A test connection: records the bytes and lets a window test land a reply
//! later, after checking the UI while the request is still on its way.

use std::collections::VecDeque;

use alfonso_core::wire::{Op, request};
use rune::Runtime;
use subc_client_rs::CallError;

use crate::state::App;

pub(crate) type Reply = Result<Vec<u8>, CallError>;
type Land = Box<dyn FnOnce(&mut App, Reply)>;

#[derive(Default)]
pub(crate) struct Calls {
    /// Requests, including completed ones, in the order they went out.
    pub(crate) sent: Vec<(Op, Vec<u8>)>,
    pending: VecDeque<(Op, Land)>,
}

impl Calls {
    /// Records the bytes that would go to the module, without a real connection.
    pub(crate) fn call(
        &mut self,
        op: Op,
        params: serde_json::Value,
        land: impl FnOnce(&mut App, Reply) + 'static,
    ) {
        self.sent.push((op, request(op, &params).2));
        self.pending.push_back((op, Box::new(land)));
    }
}

/// Completes the oldest pending request and draws the frame with its outcome.
pub(crate) fn land(rt: &mut Runtime<App>, reply: Reply) {
    rt.update(|s, _| {
        let (_, land) = s
            .computer_calls
            .as_mut()
            .unwrap()
            .pending
            .pop_front()
            .expect("a pending request");
        land(s, reply);
    });
    rt.frame(0.);
}

/// Completes the oldest pending request for `op`, leaving other modules'
/// reads that a page with several panes also sends. Only the account window
/// tests use it, and they need the account library.
pub(crate) fn land_op(rt: &mut Runtime<App>, op: Op, reply: Reply) {
    rt.update(|s, _| {
        let pending = &mut s.computer_calls.as_mut().unwrap().pending;
        let at = pending
            .iter()
            .position(|(sent, _)| *sent == op)
            .unwrap_or_else(|| panic!("a pending {op:?} request"));
        let (_, land) = pending.remove(at).unwrap();
        land(s, reply);
    });
    rt.frame(0.);
}

/// The request body as JSON, for assertions on what the connection sends.
pub(crate) fn requests(rt: &Runtime<App>) -> Vec<(Op, serde_json::Value)> {
    rt.state
        .computer_calls
        .as_ref()
        .unwrap()
        .sent
        .iter()
        .map(|(op, bytes)| {
            (
                *op,
                serde_json::from_slice(bytes).expect("the wire body is JSON"),
            )
        })
        .collect()
}
