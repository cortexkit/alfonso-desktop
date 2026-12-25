//! The calls a chosen computer's senders are followed with, over the one
//! connection that reaches it: this computer's own, or a paired computer's
//! link through the email operations its catalog shares.

use std::sync::Arc;

#[cfg(test)]
use alfonso_core::wire::Op;
use alfonso_core::wire::conn::Watch;
#[cfg(test)]
use alfonso_core::wire::conn::{Conn, PairedLink, PairedStream};
use alfonso_core::wire::connections::{self as wire, email_senders};
use alfonso_core::wire::{call, call_options};
use subc_client_rs::{CallError, SubcConsumer, SubscribeOptions};
use tokio::sync::oneshot;

use super::{Event, Route, Way};
use crate::source::Live;

/// The connection a computer's calls go over.
pub(super) enum Transport {
    /// This computer, through the app's own connection to its daemon.
    Here(Arc<SubcConsumer>),
    /// A recorder a test stands in for this computer's daemon
    /// (`Live::stand_in_here`). Only tests build it.
    #[cfg(test)]
    StandIn(Arc<dyn PairedLink>),
    /// A paired computer, through the email operations its catalog shares.
    Paired { route: Route, machine: String },
}

impl Transport {
    /// The connection `way` names for `machine`, while there is one.
    pub(super) fn of(live: &Live, way: &Way, machine: &str) -> Option<Self> {
        match way {
            Way::Here { .. } => {
                #[cfg(test)]
                if let Some(Conn::Paired { link, .. }) = live.here_for_test.get() {
                    return Some(Self::StandIn(link.clone()));
                }
                live.consumer.get().cloned().map(Self::Here)
            }
            Way::Paired(route) => Some(Self::Paired {
                route: route.clone(),
                machine: machine.to_owned(),
            }),
        }
    }

    /// Every enabled sender on the computer: the request names no
    /// connection.
    pub(super) async fn senders(&self) -> Result<Vec<u8>, CallError> {
        match self {
            Self::Here(consumer) => {
                let (target, identity, body) = email_senders::request();
                call(consumer, target, identity, body, call_options()).await
            }
            #[cfg(test)]
            Self::StandIn(link) => {
                let (_, _, body) = email_senders::request();
                let module = Op::ConnectionsEmailSenders.module();
                Ok(link.call(module, body, call_options().timeout).await?)
            }
            Self::Paired { route, machine } => route.email(machine)?.senders().await,
        }
    }

    /// The connections overview, which can only name a connection or
    /// contradict its credential.
    pub(super) async fn overview(&self) -> Result<Vec<u8>, CallError> {
        match self {
            Self::Here(consumer) => {
                let (target, identity, body) = wire::overview();
                call(consumer, target, identity, body, call_options()).await
            }
            #[cfg(test)]
            Self::StandIn(link) => {
                let (_, _, body) = wire::overview();
                let module = Op::ConnectionsOverview.module();
                Ok(link.call(module, body, call_options().timeout).await?)
            }
            Self::Paired { route, machine } => route.email(machine)?.overview().await,
        }
    }

    /// Opens `connections.watch` naming no digest, so the first frame comes
    /// at once.
    async fn watch(&self) -> Result<Stream, CallError> {
        match self {
            Self::Here(consumer) => {
                let (target, identity, body) = wire::watch("");
                let options = SubscribeOptions {
                    event_buffer: 8,
                    ..Default::default()
                };
                let subscription = consumer.subscribe(target, identity, body, options).await?;
                Ok(Stream::Watch(Watch::Here(subscription)))
            }
            #[cfg(test)]
            Self::StandIn(link) => {
                let op = Op::ConnectionsWatch;
                let params = serde_json::json!({ "digest": "" }).to_string().into_bytes();
                let timeout = SubscribeOptions::default().route_open_timeout;
                let stream = link.watch(op.module(), op.name(), params, timeout).await?;
                Ok(Stream::StandIn(stream, None))
            }
            Self::Paired { route, machine } => {
                Ok(Stream::Watch(route.email(machine)?.watch("").await?))
            }
        }
    }
}

/// An open watch's frames.
enum Stream {
    Watch(Watch),
    /// A test's recorder's stream, and how it ended once it has: cleanly
    /// or not.
    #[cfg(test)]
    StandIn(Box<dyn PairedStream>, Option<bool>),
}

impl Stream {
    /// The next frame; none once the watch ended.
    async fn next(&mut self) -> Option<Vec<u8>> {
        match self {
            Self::Watch(watch) => watch.next().await,
            #[cfg(test)]
            Self::StandIn(stream, end) => {
                if end.is_some() {
                    return None;
                }
                match stream.next().await {
                    Ok(Some(frame)) => Some(frame),
                    Ok(None) => {
                        *end = Some(true);
                        None
                    }
                    Err(_) => {
                        *end = Some(false);
                        None
                    }
                }
            }
        }
    }

    /// Whether the watch ended cleanly. Asked once [`Self::next`] gave
    /// none: a refusal comes only as how the stream ended.
    async fn clean(&mut self) -> bool {
        match self {
            Self::Watch(watch) => watch.ended().await.is_ok(),
            #[cfg(test)]
            Self::StandIn(_, end) => end.unwrap_or(false),
        }
    }
}

/// Follows one watch over `transport` until it ends or `stopped` does,
/// handing each frame that names a digest, and the end, to `deliver`.
/// Subscribing proves nothing on its own: only the first frame says the
/// watch works.
pub(super) async fn follow(
    transport: Transport,
    mut stopped: oneshot::Receiver<()>,
    deliver: impl Fn(Event) + Send,
) {
    let opened = tokio::select! {
        _ = &mut stopped => return,
        opened = transport.watch() => opened,
    };
    let clean = match opened {
        Err(_) => false,
        Ok(mut stream) => loop {
            tokio::select! {
                _ = &mut stopped => return,
                frame = stream.next() => match frame {
                    Some(bytes) => match wire::frame_digest(&bytes) {
                        // A frame naming no digest says nothing yet.
                        Ok(named) if named.is_empty() => {}
                        Ok(_) => deliver(Event::Frame),
                        Err(_) => break false,
                    },
                    None => {
                        let clean = tokio::select! {
                            _ = &mut stopped => return,
                            clean = stream.clean() => clean,
                        };
                        break clean;
                    }
                },
            }
        },
    };
    deliver(Event::Ended { clean });
}
