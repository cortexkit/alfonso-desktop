//! A paired computer can roll back to a build that only delivers prompts
//! addressed to this device. Both builds advertise the same operation.

use super::*;
use cortexkit_fed_client::{Watch, WatchError};
use fed_core::profile::DEFAULT_MAX_BODY_BYTES;

pub(super) const MODULE: &str = "callosum";
pub(super) const METHOD: &str = "callosum.presence_watch";
pub(super) const SHARED: &[u8] = br#"{"any_device":true}"#;

/// Parameters used by the subscription that delivered a presence notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresenceWatchMode {
    Targeted,
    Shared,
    Reviews,
}

impl PresenceWatchMode {
    fn requested(ready: bool, peer_announces_reviews: bool, receive_budget: usize) -> Self {
        if ready && peer_announces_reviews && receive_budget >= 131_072 {
            Self::Reviews
        } else {
            Self::Shared
        }
    }

    fn params(self) -> &'static [u8] {
        match self {
            Self::Targeted => b"{}",
            Self::Shared => SHARED,
            Self::Reviews => br#"{"any_device":true,"reviews":true}"#,
        }
    }

    fn fallback(self) -> Option<Self> {
        match self {
            Self::Reviews => Some(Self::Shared),
            Self::Shared => Some(Self::Targeted),
            Self::Targeted => None,
        }
    }
}

pub(super) struct Opened {
    pub(super) watch: Watch,
    pub(super) session: Arc<OriginSession>,
    pub(super) mode: PresenceWatchMode,
    pub(super) retry: Option<Retry>,
}

pub(super) type Retry = Pin<Box<dyn Future<Output = Result<Opened, LinkError>> + Send>>;

#[derive(Clone)]
struct Refused {
    session: Arc<OriginSession>,
    fallback: PresenceWatchMode,
}

/// A route can outlast many sessions. Use the session that actually refused
/// the opt-in, never the next session the holder happens to return.
#[derive(Clone, Default)]
pub(super) struct Subscriptions {
    refused: Arc<Mutex<Option<Refused>>>,
    serial: Arc<tokio::sync::Mutex<()>>,
}

impl Subscriptions {
    pub(super) fn for_request(
        route: &Route,
        module: &str,
        method: &str,
        params: &[u8],
    ) -> Option<Self> {
        let Route::Routed { presence, .. } = route else {
            return None;
        };
        (module == MODULE && method == METHOD && params == SHARED).then(|| presence.clone())
    }

    fn refused(&self) -> std::sync::MutexGuard<'_, Option<Refused>> {
        self.refused
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(super) async fn claim(
        &self,
        cutoff: Instant,
    ) -> Result<tokio::sync::OwnedMutexGuard<()>, LinkError> {
        timeout_at(cutoff, self.serial.clone().lock_owned())
            .await
            .map_err(|_| LinkError::TimedOut)
    }

    /// Only polled if the original opening is explicitly refused. A closed
    /// session ends this attempt rather than carrying it over a reconnect.
    fn on_refusal(
        self,
        peer: PublicKey,
        session: Arc<OriginSession>,
        fallback: PresenceWatchMode,
        cutoff: Instant,
        private: bool,
    ) -> Retry {
        Box::pin(async move {
            *self.refused() = Some(Refused {
                session: session.clone(),
                fallback,
            });
            let watch = open(&session, fallback, cutoff)
                .await
                .map_err(|error| end_error(peer, error, private))?;
            Ok(self.opened(watch, peer, session, fallback, cutoff, private))
        })
    }

    pub(super) async fn reopen(
        &self,
        peer: PublicKey,
        cutoff: Instant,
        private: bool,
    ) -> Result<Option<Opened>, LinkError> {
        let Some(Refused { session, fallback }) = self.refused().clone() else {
            return Ok(None);
        };
        match open(&session, fallback, cutoff).await {
            Ok(watch) => Ok(Some(
                self.opened(watch, peer, session, fallback, cutoff, private),
            )),
            Err(WatchError::SessionClosed) => {
                // Nothing was written. A new session gets its own hello decision.
                let mut held = self.refused();
                if held
                    .as_ref()
                    .is_some_and(|old| Arc::ptr_eq(&old.session, &session))
                {
                    *held = None;
                }
                Ok(None)
            }
            Err(error) => Err(end_error(peer, error, private)),
        }
    }

    pub(super) async fn on_session(
        &self,
        peer: PublicKey,
        session: OriginSession,
        ready: bool,
        cutoff: Instant,
        private: bool,
    ) -> Result<Opened, WatchError> {
        // The client advertises this fixed local receive limit in its hello.
        // The peer's one-sided announcement belongs to this exact session.
        let mode = PresenceWatchMode::requested(
            ready,
            session.peer_announces_presence_review(),
            DEFAULT_MAX_BODY_BYTES as usize,
        );
        let watch = open(&session, mode, cutoff).await?;
        Ok(self.opened(watch, peer, Arc::new(session), mode, cutoff, private))
    }

    fn opened(
        &self,
        watch: Watch,
        peer: PublicKey,
        session: Arc<OriginSession>,
        mode: PresenceWatchMode,
        cutoff: Instant,
        private: bool,
    ) -> Opened {
        let retry = mode.fallback().map(|fallback| {
            self.clone()
                .on_refusal(peer, session.clone(), fallback, cutoff, private)
        });
        Opened {
            watch,
            session,
            mode,
            retry,
        }
    }
}

/// Cancellation removes the consumer immediately, but the SDK's drop only
/// schedules unsubscribe. Keep the claim until the exact subscription ends
/// so another opening cannot overtake the unsubscribe or the peer's reply.
pub(super) fn drain(
    session: Arc<OriginSession>,
    watch: Watch,
    claim: tokio::sync::OwnedMutexGuard<()>,
) {
    let drain = Drain {
        session: Some(session),
        watch,
        _claim: claim,
    };
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
        runtime.spawn(drain.run());
    }
}

struct Drain {
    session: Option<Arc<OriginSession>>,
    watch: Watch,
    _claim: tokio::sync::OwnedMutexGuard<()>,
}

impl Drain {
    async fn run(mut self) {
        self.watch.unsubscribe().await;
        while let Some(Ok(_)) = futures_util::StreamExt::next(&mut self.watch).await {}
        drop(self.session.take());
    }
}

impl Drop for Drain {
    fn drop(&mut self) {
        if let Some(session) = &self.session {
            // If shutdown prevents cleanup, this session must not be used
            // to open another watch after the claim is released.
            session.close();
        }
    }
}

async fn open(
    session: &OriginSession,
    mode: PresenceWatchMode,
    cutoff: Instant,
) -> Result<Watch, WatchError> {
    timeout_at(
        cutoff,
        session.open_watch(MODULE, METHOD, mode.params().to_vec()),
    )
    .await
    .unwrap_or(Err(WatchError::WriteTimedOut))
}

pub(super) fn end_error(peer: PublicKey, error: WatchError, private: bool) -> LinkError {
    if private && matches!(error, WatchError::Ended { .. } | WatchError::Refused { .. }) {
        // A peer can put review contents in a terminal frame just as easily as
        // in a notice. Nothing from that frame belongs in a diagnostic.
        LinkError::CannotBeReached
    } else {
        watch_error(peer, error)
    }
}

#[cfg(test)]
#[test]
fn paired_presence_transport_requires_the_local_receive_budget_and_both_offers() {
    use PresenceWatchMode::{Reviews, Shared};
    assert_eq!(PresenceWatchMode::requested(true, true, 131_071), Shared);
    assert_eq!(PresenceWatchMode::requested(false, true, 131_072), Shared);
    assert_eq!(PresenceWatchMode::requested(true, false, 131_072), Shared);
    assert_eq!(PresenceWatchMode::requested(true, true, 131_072), Reviews);
}
