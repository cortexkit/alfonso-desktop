//! The connection that reported an untrusted development build, kept so that
//! the person can ask over it, and only it, to have that build trusted.
//!
//! A check that ends in a page closes its connection. This one alone stays
//! open, until the next check starts or its request has been answered. It is
//! no connection of the app: nothing reads or follows it, no message goes out
//! on it, and nothing else in the app can reach it ([`super::Slot::get`]
//! never gives it).
//!
//! The client connects again by itself after a drop. The new connection
//! hasn't reported this build, so the client sends a request only over the one
//! that did ([`trust::ask`]).

use std::sync::{Arc, Mutex};

use alfonso_core::wire::recognition::trust::{self, Answer, Outcome, TrustRequest};
use subc_client_rs::{AppTrustConnection, SubcConsumer};

use super::{Hold, Slot};
use crate::source::Live;

/// The kept connection, if there is one.
#[derive(Default)]
pub(super) struct Line(Mutex<Option<Kept>>);

pub(super) struct Kept {
    pub(super) consumer: SubcConsumer,
    /// The one connection to ask over, with the build it reported.
    pub(super) described: AppTrustConnection,
}

impl Line {
    pub(super) fn keep(&self, kept: Kept) {
        *self.0.lock().unwrap() = Some(kept);
    }

    fn take(&self) -> Option<Kept> {
        self.0.lock().unwrap().take()
    }

    /// Closes the kept connection, as a new check starts.
    pub(super) async fn let_go(&self) {
        let kept = self.take();
        if let Some(kept) = kept {
            kept.consumer.close().await;
        }
    }
}

/// Asks once over the connection `slot` keeps, and keeps it on where the
/// person can ask again at once: after a refusal, unless another build has
/// taken this one's place. After any other end it is of no use.
async fn ask(slot: &Arc<Slot>, request: TrustRequest) -> Outcome {
    let asked = request.cdhash().clone();
    let kept = slot.trust.take();
    let answer = match &kept {
        Some(kept) => trust::ask(&kept.consumer, &kept.described, request).await,
        None => Answer::NotSent("no connection that reported it is open".into()),
    };
    alfonso_core::log_line!("recovery: {}", answer.for_log(&asked));
    let outcome = answer.outcome(&asked);
    if let Some(kept) = kept {
        if matches!(answer, Answer::Refused(_)) && outcome != Outcome::Replaced {
            slot.trust.keep(kept);
        } else {
            kept.consumer.close().await;
        }
    }
    outcome
}

impl Live {
    /// Asks Subconscious once, for the press that made `request`, to trust
    /// this build, and has the window told how that ended. `hold` keeps new
    /// checks from starting meanwhile: each would close the connection, and
    /// Subconscious then withdraws the question the person is answering.
    ///
    /// Nothing is sent a second time, whatever happens. An approval is
    /// followed by a new check, which alone can open the workspace, and so is
    /// a connection that had gone before anything was sent.
    pub(crate) fn ask_to_trust(&self, hold: Hold, request: TrustRequest) {
        let (slot, checks) = (self.consumer.clone(), self.connection.clone());
        self.runtime.spawn(async move {
            let outcome = ask(&slot, request).await;
            hold.end_with(move |data| data.trust_ended(outcome));
            if matches!(outcome, Outcome::Trusted | Outcome::NotSent) {
                checks.start(None);
            }
        });
    }
}
