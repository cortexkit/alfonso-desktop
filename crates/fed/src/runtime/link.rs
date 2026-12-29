//! The connection to one paired computer, through which a read can be made
//! and a watch opened on that computer.

use std::{
    fmt,
    future::Future,
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};

use futures_util::Stream;

pub use super::dev::link::catalog::{CatalogKind, CatalogOp, CatalogView, CatalogWatch};
pub use super::dev::link::{PresenceReplyRoute, PresenceWatchMode};

/// Why a read, a watch or a change on a paired computer did not give its answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkError {
    /// The computer's module refused, with its own code and message. `detail`
    /// is the JSON text of the refusal's `detail` member, when it had one.
    Refused {
        code: String,
        message: String,
        detail: Option<Vec<u8>>,
    },
    /// The deadline passed before an answer came.
    TimedOut,
    /// The change ran on the other computer, and only its answer is missing:
    /// its body was left out, or the store here doesn't keep it. Never a
    /// reason to send the change again.
    AnswerGone,
    /// The computer can't be reached now, or its answer could not be read.
    CannotBeReached,
    /// The catalog doesn't offer this read, so nothing was sent.
    ReadNotShared,
    /// A checked operation or one of its prerequisites is no longer shared.
    OperationNotShared,
    /// This app and the computer share no version of their protocol, and this
    /// app is the older one. Nothing was sent.
    AppTooOld,
    /// The same, and the computer is the older one.
    ComputerTooOld,
    /// The other computer is restoring this module and confirmed nothing ran.
    NotSentRestoring,
    /// The change was stopped before the module could run it.
    NotSent { timed_out: bool },
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused { code, message, .. } if message.is_empty() => {
                write!(f, "The other computer refused ({code}).")
            }
            Self::Refused { message, .. } => write!(f, "The other computer refused: {message}"),
            Self::TimedOut | Self::NotSent { timed_out: true } => {
                f.write_str("The other computer didn't answer in time.")
            }
            Self::AnswerGone => {
                f.write_str("The change ran on the other computer, but its answer is missing.")
            }
            Self::CannotBeReached | Self::NotSent { timed_out: false } => {
                f.write_str("The other computer can't be reached.")
            }
            Self::NotSentRestoring => f.write_str("The other computer is being restored."),
            Self::AppTooOld => f.write_str("This app is too old to connect to the other computer."),
            Self::ComputerTooOld => {
                f.write_str("The other computer is too old for this app to connect to it.")
            }
            Self::ReadNotShared | Self::OperationNotShared => {
                f.write_str("The other computer doesn’t share this with this app yet.")
            }
        }
    }
}

impl std::error::Error for LinkError {}

/// Which of this app's earlier changes to a computer one waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeOrder {
    /// None. It goes out at once.
    Now,
    /// Every earlier one in turn to the same module, until its outcome is
    /// known. Changes to different modules don't wait for each other.
    InTurn,
}

/// A computer this desktop is paired with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairedComputer {
    /// The computer's device fingerprint, as `FedRuntime::paired` lists it.
    pub fingerprint: String,
    /// The machine id supplied by the computer at pairing, as 32 lowercase hex
    /// characters. It matches a paired computer to the machine hosting an agent.
    pub box_id: Option<String>,
}

/// The connection to one paired computer. There is one per computer for as
/// long as this desktop stays joined: every clone is the same link, and what
/// changes over time is only whether it has a route.
#[derive(Clone)]
pub struct Link {
    pub(super) inner: std::sync::Arc<super::dev::link::Link>,
}

/// How a pairing stopped. A restored local pin can replace a link stopped by
/// the local list, but only a new pairing grant can replace one the peer ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairingLoss {
    LeftLocalList,
    RemovedByComputer,
}

impl Link {
    /// An unrouted link for a test that drives the app's account inbox.
    #[cfg(feature = "test-support")]
    pub fn offline_for_test(
        store: std::sync::Arc<crate::FedStore>,
        peer: super::PublicKey,
    ) -> Self {
        Self {
            inner: super::dev::link::Link::offline_for_test(store, peer),
        }
    }

    /// Deliver the other computer's removal notice to an offline test link.
    #[cfg(feature = "test-support")]
    pub fn removed_by_computer_for_test(&self) {
        self.inner.retire(Some(0));
    }

    /// Observe only the named management operations on the existing link.
    pub fn catalog(&self, operations: Vec<CatalogOp>) -> CatalogWatch {
        CatalogWatch::new(self.inner.clone(), operations)
    }

    /// Whether both values are the one live link to the same computer. A
    /// clone, or the link asked for again while the desktop stays joined, is
    /// the same; a link to another computer, or one made after the desktop
    /// left and joined again, is not, and what was asked on the other will
    /// never be answered on this one.
    pub fn same(&self, other: &Link) -> bool {
        std::sync::Arc::ptr_eq(&self.inner, &other.inner)
    }

    /// Whether the account's device list gives this computer a route now.
    /// Without one, every read and watch answers `CannotBeReached` at once.
    pub fn routed(&self) -> bool {
        self.inner.routed()
    }

    /// Why this link stopped, held even after a new link replaces it.
    pub fn pairing_ended(&self) -> tokio::sync::watch::Receiver<Option<PairingLoss>> {
        self.inner.pairing_ended()
    }

    /// Stop this link when the app has seen its peer leave the local pairing list.
    pub fn no_longer_paired(&self) -> PairingLoss {
        self.inner.retire(None);
        self.inner.pairing_ended().borrow().unwrap()
    }

    /// Make one management read: `body` is the JSON `{method, params}`, and the
    /// answer is the computer's reply bytes. Everything the read waits for
    /// ends by `deadline`.
    pub async fn call(
        &self,
        module: &str,
        body: Vec<u8>,
        deadline: Duration,
    ) -> Result<Vec<u8>, LinkError> {
        self.inner.call(module, body, deadline).await
    }

    /// Make one authorized change. Cancellation applies only before the
    /// client takes the request; after that its dispatch verdict must settle.
    /// The wait that `order` asks for counts against `deadline`: a change
    /// whose time runs out in it was never sent.
    pub async fn change(
        &self,
        module: &str,
        order: ChangeOrder,
        head: Vec<u8>,
        payload: Option<Vec<u8>>,
        deadline: Duration,
        cancel: impl Future<Output = ()> + Send,
    ) -> Result<Vec<u8>, LinkError> {
        self.inner
            .change(module, order, head, payload, deadline, cancel)
            .await
    }

    /// Send only a unary presence answer, on the session that delivered the
    /// review. A stale route is refused rather than following a reconnect.
    pub async fn answer_presence(
        &self,
        route: &PresenceReplyRoute,
        body: Vec<u8>,
        cutoff: std::time::Instant,
        cancel: impl Future<Output = ()> + Send,
    ) -> Result<Vec<u8>, LinkError> {
        self.inner
            .answer_presence(route, body, cutoff.into(), cancel)
            .await
    }

    /// Open a watch of `method` with its JSON `params`. Waiting for a session
    /// and writing the subscription end by `deadline`; the computer's answer,
    /// a refusal included, comes on the returned stream.
    pub async fn watch(
        &self,
        module: &str,
        method: &str,
        params: Vec<u8>,
        deadline: Duration,
    ) -> Result<LinkWatch, LinkError> {
        self.inner
            .watch(module, method, params, deadline)
            .await
            .map(|inner| LinkWatch { inner })
    }

    /// Open the single presence stream. Readiness alone cannot opt in: the
    /// link checks the peer's hello on the session that writes the request.
    pub async fn watch_presence(
        &self,
        ready: bool,
        deadline: Duration,
    ) -> Result<LinkWatch, LinkError> {
        self.inner
            .watch_presence(ready, deadline)
            .await
            .map(|inner| LinkWatch { inner })
    }
}

/// The notices of one watch, then a clean end, or one error and then the end.
/// An accepted stream never reopens by itself. If a peer refuses shared
/// confirmation prompts at opening, the same session can still deliver
/// targeted prompts. Dropping the watch asks the computer to stop.
pub struct LinkWatch {
    pub(super) inner: super::dev::link::Watch,
}

impl LinkWatch {
    /// The next notice, or the error that ends the watch, or `None` once it
    /// has ended. Nothing is taken until an item is ready, so a read given up
    /// on loses nothing. For a caller with no `Stream` reader of its own.
    pub async fn next_event(&mut self) -> Option<Result<Vec<u8>, LinkError>> {
        futures_util::StreamExt::next(self).await
    }

    /// Not set until a presence subscription has delivered a notice.
    pub fn delivered_presence_mode(&self) -> Option<PresenceWatchMode> {
        self.inner.delivered_presence_mode()
    }

    /// The route supplied with the last notice delivered in full-review mode.
    /// It is not available before delivery or after this watch ends.
    pub fn presence_reply_route(&self) -> Option<PresenceReplyRoute> {
        self.inner.presence_reply_route()
    }
}

impl Stream for LinkWatch {
    type Item = Result<Vec<u8>, LinkError>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Pin::new(&mut self.get_mut().inner).poll_next(cx)
    }
}
