use std::{any::Any, sync::Arc, time::Instant};

use super::{CallError, Conn, PairedError, PairedFailure, PresenceWatchMode, Watch, Write};

/// A paired full-review watch's transport capability. Only the transport
/// that supplied it can interpret it; there is no fallback to another route.
#[derive(Clone)]
pub struct PresenceReplyRoute(Arc<dyn Any + Send + Sync>);

impl PresenceReplyRoute {
    /// Wrap the transport's own session-bound route without exposing it to
    /// the code that handles notices and answers.
    pub fn from_transport(route: impl Any + Send + Sync) -> Self {
        Self(Arc::new(route))
    }

    /// For transport adapters: recover their own capability or refuse it.
    pub fn for_transport<T: Any>(&self) -> Option<&T> {
        self.0.downcast_ref()
    }
}

impl Watch {
    /// Take the capability alongside the event just returned by
    /// [`Self::next_presence`]. Short notices on other streams have none.
    pub fn presence_reply_route(&self) -> Option<PresenceReplyRoute> {
        match self {
            Self::Paired(watch)
                if watch.delivered
                    && watch.end.is_none()
                    && watch.stream.delivered_presence_mode() == PresenceWatchMode::Reviews =>
            {
                watch.stream.presence_reply_route()
            }
            _ => None,
        }
    }
}

impl Write {
    /// Send a unary `Op::CallosumPresenceAnswer` using the capability from the
    /// review's watch. Only the transport can verify that the capability and
    /// this write name the same link and that the exact session still serves it.
    pub async fn answer_presence(
        &self,
        route: &PresenceReplyRoute,
        body: Vec<u8>,
        cutoff: Instant,
    ) -> Result<Vec<u8>, CallError> {
        self.check()?;
        let Conn::Paired { link, .. } = &self.conn else {
            return Err(PairedError::NotSent(PairedFailure::CannotBeReached).into());
        };
        if cutoff <= Instant::now() {
            return Err(PairedError::NotSent(PairedFailure::TimedOut).into());
        }
        Ok(link
            .answer_presence(route, body, cutoff, &self.cancel)
            .await?)
    }
}
