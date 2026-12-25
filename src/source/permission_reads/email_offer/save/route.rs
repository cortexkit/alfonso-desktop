//! This computer's one way for an email rule's `rules.add`: a route opened,
//! before Allow sending can be pressed, to the module that saves standing
//! rules, pinned to the daemon incarnation and module spawn the module
//! catalog verified for it on the current daemon connection
//! (`module_catalog`, the rules module's pin). The add then goes once
//! through that route's handle, which the client never sends again on its
//! own: a reconnect makes the handle stale rather than moving the request
//! to another connection.

use std::sync::Arc;

use alfonso_core::wire::{Request, call_options};
use subc_client_rs::{CallError, CallOptions, RetryBackoff, RouteHandle, SubcConsumer};

use crate::source::Data;
use crate::source::Live;
use crate::source::module_catalog::{ApprovalPin, ApprovalPinState, PinRefusal};

/// What a handle is opened over: the rules module's pin, with the daemon
/// connection it was published on, and the app's count of its connections
/// to this computer when the handle was asked for. A handle opened over a
/// key that is no longer the current one is never used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Key {
    pin: ApprovalPin,
    link: u64,
}

/// The key a handle would be opened over now: none while the connection is
/// down, or the catalog gives the rules module no verified pin on it.
pub(super) fn key_now(data: &Data) -> Option<Key> {
    let reads = &data.permission_reads;
    if reads.down() {
        return None;
    }
    match reads.rules_pin.state() {
        ApprovalPinState::Ready(pin) => Some(Key {
            pin,
            link: reads.link(),
        }),
        _ => None,
    }
}

impl Key {
    /// The connection count the key names, which the senders of the
    /// reviewed rule must have been read over too.
    pub(super) fn link(&self) -> u64 {
        self.link
    }

    /// The pin itself is refused: the catalog's pin is replaced or the
    /// daemon can't pin a route, so no handle opens over it again.
    pub(super) fn refused(&self, data: &mut Data, refusal: PinRefusal) {
        data.permission_reads
            .rules_pin
            .route_refused(&self.pin, refusal);
    }
}

/// How the request went, as far as this app can tell.
pub(super) enum Delivery {
    /// It was never handed to the request call: something it stood on
    /// changed first.
    Withheld,
    /// The request call proved it never reached the module: a stale handle,
    /// or a refusal the client marks as not sent.
    NotSent,
    /// The module's answer, or a failure that leaves the outcome unknown.
    Answer(Result<Vec<u8>, CallError>),
}

/// The calls a handle's open and its one request go through: the app's
/// connection, or a test's stand-in, which replaces exactly those two
/// calls.
#[derive(Clone)]
pub(super) enum Line {
    Live(Arc<SubcConsumer>),
    #[cfg(test)]
    StandIn(StandIn),
}

impl Line {
    pub(super) fn of(live: &Live, data: &Data) -> Option<Self> {
        #[cfg(test)]
        if let Some(stand_in) = &data.permission_reads.offers.saves.stand_in {
            return Some(Self::StandIn(stand_in.clone()));
        }
        let _ = data;
        live.consumer.get().cloned().map(Self::Live)
    }

    /// Opens the route `request` goes to, pinned to `key`, trying once.
    /// Refused, with the pin's refusal if that was why, unless the daemon
    /// connection is the one `key` was published on both before and after
    /// it opens.
    pub(super) async fn open(
        &self,
        key: &Key,
        request: Request,
    ) -> Result<RouteHandle, Option<PinRefusal>> {
        let (target, identity, _) = request;
        match self {
            Self::Live(consumer) => {
                if consumer.current_epoch() != key.pin.epoch {
                    return Err(None);
                }
                let mut options = call_options();
                options.route_retry = RetryBackoff {
                    max_attempts: 1,
                    ..options.route_retry
                };
                let opened = consumer
                    .open_route_with_target_pin(target, identity, key.pin.target.clone(), options)
                    .await;
                match opened {
                    Ok(handle) if consumer.current_epoch() == key.pin.epoch => Ok(handle),
                    Ok(_) => Err(None),
                    Err(error) => {
                        alfonso_core::log_line!(
                            "email rule save: the rules module's route didn't open ({})",
                            error.code().unwrap_or("no code")
                        );
                        Err(PinRefusal::from_error(&error))
                    }
                }
            }
            #[cfg(test)]
            Self::StandIn(stand_in) => stand_in.open(key).await,
        }
    }

    /// Waits, in a test, where the test holds a save before its last
    /// checks; at once otherwise.
    pub(super) async fn before_handoff(&self) {
        #[cfg(test)]
        if let Self::StandIn(stand_in) = self {
            stand_in.before_handoff().await;
        }
    }

    /// Sends `body` once on `handle`. The client neither reopens the route
    /// nor sends the request again, even after a busy refusal.
    pub(super) async fn send(&self, handle: RouteHandle, body: Vec<u8>) -> Delivery {
        match self {
            Self::Live(consumer) => {
                let (_, reply) =
                    consumer.request_cancellable_with_reply(&handle, body, false, add_options());
                classify(reply.await.map(|reply| reply.into_body()))
            }
            #[cfg(test)]
            Self::StandIn(stand_in) => stand_in.send(handle, body).await,
        }
    }
}

/// The save's request waits as long as Service Connections may wait for
/// this computer's own check, 290 seconds: a shorter wait could call an
/// answer lost while the check was still open.
fn add_options() -> CallOptions {
    CallOptions {
        timeout: std::time::Duration::from_secs(300),
        ..call_options()
    }
}

/// What a reply from the request call says: a stale handle, or a failure
/// the client marks with a not-sent cause, proves the module never got the
/// request. With one call on an open handle there is no earlier attempt
/// that could have.
pub(super) fn classify(reply: Result<Vec<u8>, CallError>) -> Delivery {
    match reply {
        Err(error)
            if matches!(error, CallError::StaleRouteHandle(_))
                || error.not_sent_cause().is_some() =>
        {
            alfonso_core::log_line!("email rule save: the request never reached the module");
            Delivery::NotSent
        }
        reply => Delivery::Answer(reply),
    }
}

#[cfg(test)]
pub(crate) use stand_in::{Answer, StandIn};

#[cfg(test)]
mod stand_in;
