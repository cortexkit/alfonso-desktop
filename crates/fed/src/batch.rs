//! This app's own side of a batch that pairs it with several computers in
//! one step, when the computer it runs on confirms the batch: the offer it
//! receives, accepting it, and reporting each exchange, over the app's local
//! route to that computer's Callosum. fed-client's batch runner drives the
//! side; this module carries its three operations and reads their replies
//! into fed-core's reply types, which refuse any field they don't define.

use std::{future::Future, pin::Pin, sync::Arc};

use cortexkit_fed_client::remote_pairing::{BatchChannel, BatchChannelError, BatchWatch};
use fed_core::remote_pair_batch::{
    EmptyReply, OfferAcceptParams, OfferReportParams, OfferWatchParams, OfferWatchReply,
};
use futures_util::{StreamExt, future::BoxFuture};
use serde::Serialize;
use serde_json::Value;

pub use cortexkit_fed_client::remote_pairing::{
    BatchConsentTarget, BatchEnd, BatchProgress, BatchTarget, BatchTargetState,
};
pub use fed_core::remote_pair_batch::{
    BatchOutcome, ExclusionReason, LowerHex, TargetCode, TargetState as ConfirmerState,
};

/// A fresh one-use id for the press that opens a batch, 32 lowercase hex
/// characters. The open reply must echo it before this app's side starts.
pub fn request_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// The two operations this app sends to its own computer's Callosum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// `callosum.remote_pairing_offer_accept`
    Accept,
    /// `callosum.remote_pairing_offer_report`
    Report,
}

/// How a call on the local route failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteError {
    /// Callosum answered with a refusal.
    Refused,
    /// The route closed, or the answer was lost.
    Closed,
}

/// Each notice of a watch as it arrives; the watch is over when the sender
/// is dropped.
pub type Notices = tokio::sync::mpsc::UnboundedReceiver<Result<Vec<u8>, RouteError>>;

/// The app's local route to this computer's Callosum, which the app's
/// connection to its daemon provides.
pub trait LocalRoute: Send + Sync {
    /// Sends one call and gives back the reply's bytes.
    fn call(
        &self,
        method: Method,
        params: Value,
    ) -> BoxFuture<'static, Result<Vec<u8>, RouteError>>;

    /// Opens `callosum.remote_pairing_offer_watch` and gives each notice's bytes.
    fn watch(&self, params: Value) -> BoxFuture<'static, Result<Notices, RouteError>>;
}

/// The reply inside a `{"result": …}` success body, or the bare reply. No
/// batch payload has a `result` field of its own.
fn unwrapped(bytes: &[u8]) -> Option<Value> {
    match serde_json::from_slice(bytes).ok()? {
        Value::Object(mut fields) if fields.len() == 1 && fields.contains_key("result") => {
            fields.remove("result")
        }
        other => Some(other),
    }
}

/// Reads one notice of the offer watch into fed-core's reply type.
pub fn offer_notice(bytes: &[u8]) -> Result<OfferWatchReply, BatchChannelError> {
    unwrapped(bytes)
        .and_then(|value| serde_json::from_value(value).ok())
        .ok_or(BatchChannelError::Protocol)
}

/// Reads the empty object that answers an accept or a report.
pub fn acknowledged(bytes: &[u8]) -> Result<(), BatchChannelError> {
    unwrapped(bytes)
        .and_then(|value| serde_json::from_value::<EmptyReply>(value).ok())
        .map(|_| ())
        .ok_or(BatchChannelError::Protocol)
}

/// The request payload of `params`, as fed-core writes it.
pub fn payload(params: &impl Serialize) -> Result<Value, BatchChannelError> {
    serde_json::to_value(params).map_err(|_| BatchChannelError::Protocol)
}

fn channel_error(error: RouteError) -> BatchChannelError {
    match error {
        RouteError::Refused => BatchChannelError::Refused,
        RouteError::Closed => BatchChannelError::Closed,
    }
}

/// fed-client's channel over the app's local route. Every local operation
/// carries the capability from the open reply, which the runner supplies.
pub(crate) struct LocalChannel(pub(crate) Arc<dyn LocalRoute>);

impl LocalChannel {
    fn mutate(
        &self,
        method: Method,
        params: Result<Value, BatchChannelError>,
    ) -> impl Future<Output = Result<(), BatchChannelError>> + Send + 'static {
        let call = params.map(|params| self.0.call(method, params));
        async move {
            let bytes = call?.await.map_err(channel_error)?;
            acknowledged(&bytes)
        }
    }
}

type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

// fed-client declares its traits with `async_trait`, whose methods take
// these boxed futures; they are written out here.
impl BatchChannel for LocalChannel {
    fn watch<'life0, 'async_trait>(
        &'life0 self,
        params: OfferWatchParams,
    ) -> Boxed<'async_trait, Result<BatchWatch, BatchChannelError>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        let opened = local(&params, params.capability.is_some()).map(|params| self.0.watch(params));
        Box::pin(async move {
            let notices = opened?.await.map_err(channel_error)?;
            let stream = futures_util::stream::unfold(notices, |mut notices| async move {
                notices.recv().await.map(|item| (item, notices))
            });
            let notices: BatchWatch = Box::pin(stream.map(|item| match item {
                Ok(bytes) => offer_notice(&bytes),
                Err(error) => Err(channel_error(error)),
            }));
            Ok(notices)
        })
    }

    fn accept<'life0, 'async_trait>(
        &'life0 self,
        params: OfferAcceptParams,
    ) -> Boxed<'async_trait, Result<(), BatchChannelError>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(self.mutate(Method::Accept, local(&params, params.capability.is_some())))
    }

    fn report<'life0, 'async_trait>(
        &'life0 self,
        params: OfferReportParams,
    ) -> Boxed<'async_trait, Result<(), BatchChannelError>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(self.mutate(Method::Report, local(&params, params.capability.is_some())))
    }
}

/// A local operation without the capability is a fault in the runner, never
/// a request to send.
fn local(params: &impl Serialize, capability: bool) -> Result<Value, BatchChannelError> {
    if capability {
        payload(params)
    } else {
        Err(BatchChannelError::Protocol)
    }
}

#[cfg(test)]
mod tests;
