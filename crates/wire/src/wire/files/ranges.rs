use std::sync::{Arc, Mutex, Weak};

use serde_json::{Value, json};
use subc_client_rs::{CallError, SubcConsumer};

use super::{Failure, failure};
use crate::wire::{Op, call_options, call_with_reply, not_offered, request};

const PIECE: usize = 1024 * 1024;

pub(super) enum Reply {
    Bytes(Vec<u8>),
    Unframed,
    Unavailable,
}

pub(super) enum Rest {
    Complete,
    Changed,
    Unavailable,
}

fn params(path: &str, offset: usize, length: usize, sha256: &str) -> Value {
    json!({ "path": path, "offset": offset, "length": length, "sha256": sha256 })
}

pub(super) async fn rest<F>(
    path: &str,
    size: u64,
    sha256: &str,
    bytes: &mut Vec<u8>,
    call: &impl Fn(Value) -> F,
) -> Result<Rest, Failure>
where
    F: Future<Output = Result<Reply, CallError>>,
{
    let size = size as usize;
    // Keep requests in flight without letting a later reply take the place
    // of an earlier one. The final digest also covers the first JSON page.
    let mut offsets = (bytes.len()..size).step_by(PIECE).peekable();
    while offsets.peek().is_some() {
        let mut next = || {
            let offset = offsets.next();
            async move {
                let offset = offset?;
                let length = PIECE.min(size - offset);
                Some((length, call(params(path, offset, length, sha256)).await))
            }
        };
        let (one, two, three, four) = tokio::join!(next(), next(), next(), next());
        for (length, reply) in [one, two, three, four].into_iter().flatten() {
            match reply {
                Ok(Reply::Bytes(piece)) if piece.len() == length => bytes.extend_from_slice(&piece),
                Ok(Reply::Bytes(_) | Reply::Unframed) => return Ok(Rest::Changed),
                Ok(Reply::Unavailable) => return Ok(Rest::Unavailable),
                Err(CallError::Module(refusal)) if refusal.code == "file_changed" => {
                    return Ok(Rest::Changed);
                }
                Err(error) => return Err(failure(&error)),
            }
        }
    }
    Ok(Rest::Complete)
}

#[derive(Clone, Copy)]
enum Offer {
    Unknown,
    Supported,
    Unavailable,
}

struct Support(tokio::sync::Mutex<Offer>);

impl Support {
    fn new() -> Self {
        Self(tokio::sync::Mutex::new(Offer::Unknown))
    }

    // Only one caller probes, even if several previews open at once. After a
    // binary reply the remaining calls needn't wait for each other.
    async fn ask(
        &self,
        send: impl Future<Output = Result<Reply, CallError>>,
    ) -> Result<Reply, CallError> {
        let mut offer = self.0.lock().await;
        let send_on_own = match *offer {
            Offer::Unavailable => return Ok(Reply::Unavailable),
            Offer::Supported => true,
            Offer::Unknown => false,
        };
        let reply = if send_on_own {
            drop(offer);
            let reply = send.await;
            if !unavailable(&reply) {
                return reply;
            }
            offer = self.0.lock().await;
            reply
        } else {
            send.await
        };
        if unavailable(&reply) {
            *offer = Offer::Unavailable;
            Ok(Reply::Unavailable)
        } else {
            if matches!(reply, Ok(Reply::Bytes(_))) {
                *offer = Offer::Supported;
            }
            reply
        }
    }
}

fn unavailable(reply: &Result<Reply, CallError>) -> bool {
    matches!(reply, Err(CallError::Module(refusal)) if not_offered(&refusal.code))
}

struct Connection {
    consumer: Weak<SubcConsumer>,
    epoch: u64,
    support: Arc<Support>,
}

fn support(consumer: &Arc<SubcConsumer>) -> Arc<Support> {
    static CONNECTIONS: Mutex<Vec<Connection>> = Mutex::new(Vec::new());
    let epoch = consumer.current_epoch();
    let consumer = Arc::downgrade(consumer);
    let mut connections = CONNECTIONS.lock().unwrap_or_else(|e| e.into_inner());
    // Reconnecting may reach a newer service. Don't retain a refusal from
    // an earlier transport epoch, or keep a closed consumer alive.
    connections.retain(|entry| {
        entry.consumer.strong_count() > 0
            && (!entry.consumer.ptr_eq(&consumer) || entry.epoch == epoch)
    });
    if let Some(entry) = connections.iter().find(|it| it.consumer.ptr_eq(&consumer)) {
        return entry.support.clone();
    }
    let support = Arc::new(Support::new());
    connections.push(Connection {
        consumer,
        epoch,
        support: support.clone(),
    });
    support
}

pub(super) async fn call(consumer: &Arc<SubcConsumer>, params: Value) -> Result<Reply, CallError> {
    support(consumer)
        .ask(async {
            let (target, identity, body) = request(Op::CoreFileReadRange, &params);
            let reply = call_with_reply(consumer, target, identity, body, call_options()).await?;
            Ok(if reply.is_binary() {
                Reply::Bytes(reply.into_body())
            } else {
                Reply::Unframed
            })
        })
        .await
}

#[cfg(test)]
mod tests;
