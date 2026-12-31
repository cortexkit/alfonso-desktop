//! Sends the reads of a project's removal review, and nothing else: an
//! operation outside [`allowed`] is refused before anything leaves, so no
//! caller of this module can remove a project.
//!
//! A read about this computer goes over the one connection the review was
//! opened on ([`Here`]); a read about a paired computer goes over that
//! computer's own link ([`read`]). Every failure to ask, a computer that
//! isn't connected or doesn't share the operation included, comes back as
//! an error, never as an empty answer.

use std::sync::Arc;

use subc_client_rs::{CallError, CallOptions, SubcConsumer};

use super::{Op, Request, status};
use crate::wire::{call_options, conn::Conn, full_read_options, no_paired_link, withheld};

/// The answer for a paired computer that has no link now.
pub fn not_connected() -> CallError {
    no_paired_link()
}

/// The answer to a request held back because the connection it belongs to
/// was replaced before it was sent.
pub fn another_connection() -> CallError {
    withheld("the connection the review was opened on is gone")
}

/// Whether `op` is one of the review's reads.
pub fn allowed(op: Op) -> bool {
    matches!(
        op,
        Op::ProjectRemovePreview
            | Op::NodeSelf
            | Op::HubMembers
            | Op::CoreProjectRemovalReview
            | Op::CoreProjectRemovalStatus
            | Op::McProjectRemovalReview
            | Op::McProjectRemovalStatus
            | Op::OccipitalRemovalPreview
            | Op::OccipitalRemovalStatus
    )
}

/// Magic Context's review of what it keeps of this project.
pub fn magic_context_review(project: &str) -> Request {
    Request::new(
        Op::McProjectRemovalReview,
        serde_json::json!({"project_id": project}),
    )
}

/// Follow the same receipt that Magic Context used to delete the reviewed data.
pub fn magic_context_status(removal_id: &str) -> Request {
    Request::new(Op::McProjectRemovalStatus, status::params(removal_id))
}

/// A service goes through everything it holds of the project to review it,
/// which takes longer than reading one fact.
fn options(op: Op) -> CallOptions {
    if matches!(
        op,
        Op::CoreProjectRemovalReview | Op::McProjectRemovalReview | Op::OccipitalRemovalPreview
    ) {
        full_read_options()
    } else {
        call_options()
    }
}

/// Sends one read over `conn`.
pub async fn read(conn: &Conn, request: &Request) -> Result<Vec<u8>, CallError> {
    if !allowed(request.op()) {
        return Err(withheld("not a read of a project’s removal review"));
    }
    conn.call(request.op(), request.params(), options(request.op()))
        .await
}

/// This computer, over the one connection a review was opened on.
#[derive(Clone)]
pub struct Here {
    consumer: Arc<SubcConsumer>,
    epoch: u64,
}

impl Here {
    pub fn new(consumer: Arc<SubcConsumer>, epoch: u64) -> Self {
        Self { consumer, epoch }
    }

    /// Sends one read, and takes its answer, only while this is still the
    /// daemon connection it was made for.
    pub async fn read(&self, request: &Request) -> Result<Vec<u8>, CallError> {
        self.check()?;
        let answer = read(&Conn::Here(self.consumer.clone()), request).await;
        self.check()?;
        answer
    }

    fn check(&self) -> Result<(), CallError> {
        if self.consumer.current_epoch() == self.epoch {
            Ok(())
        } else {
            Err(another_connection())
        }
    }
}

#[cfg(test)]
mod tests;
