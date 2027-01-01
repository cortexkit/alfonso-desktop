//! Entorhinal's review of adding or updating a catalog package for the
//! fleet, or approving a selected version on this computer
//! (`catalog.review_*`, using the `v2` review format).
//!
//! A review is prepared without changing anything: every package the change
//! brings, with its status and publisher, each module's facts about the
//! packages it uses, and the scripts they run, which are read only in
//! ranges and only when the person opens one. An update review also names
//! the two archives of each package it moves, which can be compared file by
//! file. Applying names the review and the digest of exactly what it showed,
//! under the request key of one press; it is the only write here, and the
//! only request that waits on the computer's own check. When an apply's
//! answer is lost, its status is read by that same key.
//!
//! The service's names for a review, a script and a digest are kept as
//! given: [`ReviewId`], [`SourceRef`] and [`ReviewDigest`] bound their length
//! and nothing else. Every reply is read in full or refused with a
//! [`Failure`]: nothing malformed is dropped quietly, a member the
//! service's recorded replies don't show makes a reply malformed (a module's
//! fact of an unrecorded kind is the one part kept whole instead), and the
//! replies that carry bulk (a script's range, a comparison) are checked
//! against the app's own size limits before anything is kept from them.

use subc_client_rs::CallError;

use super::Op;

pub mod body;
mod choices;
mod compare;
mod connector;
pub mod handle;
mod incomplete;
mod outcome;
pub mod readiness;
mod refusal;
pub mod request;
mod source;

pub use body::{
    Archive, BundledSkill, Fact, FactBody, Flow, FlowSource, FlowUpdate, Growth, Package,
    PackageRef, PackageStatus, Publisher, RequestedBy, Review, ReviewUse, ReviewUser,
    ReviewedChange, Section, SectionBody, Source, Subject, Unrecorded, Update, UpdateRow,
};
pub use choices::{Need, Pick, PickOption, Picks};
pub use compare::{COMPARE_REPLY_MAX, Comparison, DiffChange, FileDiff};
pub use connector::{
    AccessChange, AccessRow, ActionAccess, ActionChange, ActionRisk, ActionTarget, Connector,
    ConnectorFact, ConnectorUpdate, FactNeed, PreviousConnector, Scope, Tools,
};
pub use handle::{ConnectRef, MAX_HANDLE_BYTES, ReviewDigest, ReviewId, SourceRef};
pub use incomplete::{Incomplete, IncompleteCode};
pub use outcome::{Applied, Status};
pub use readiness::{Here, InstalledList, InstalledRow, PendingError, readiness};
pub use refusal::{Code, Named, Refusal};
pub use request::{
    Change, SOURCE_LENGTH, accepting_changelog, accepting_growth_text, accepting_shared_lists,
    accepting_signed_picks, accepting_template_text, apply, compare, get, picked_grants, prepare,
    shared_lists_served, signed_picks_served, source, status, with_grants,
};
pub use source::{CHUNK_MAX, Chunk, ENCODED_CHUNK_MAX, SOURCE_REPLY_MAX};

/// Why a reply the service did send can't be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Larger than the app reads. Nothing past the size check was read or
    /// kept.
    TooLarge,
    /// Not the shape the service's recordings show; the text says what was
    /// wrong, for the log only.
    Malformed(String),
}

impl Failure {
    fn malformed(error: impl std::fmt::Display) -> Self {
        Self::Malformed(error.to_string())
    }
}

/// How one review request ended.
#[derive(Debug)]
pub enum Reply<T> {
    /// The service's answer, read in full.
    Read(T),
    /// The service answered with a refusal.
    Refused(Refusal),
    /// The service answered, but the answer can't be used.
    Unreadable(Failure),
    /// No answer came: the call never left, failed on its way, or its answer
    /// was lost. The error is kept whole, because whether an apply may have
    /// arrived depends on which.
    NoAnswer(CallError),
}

/// Reads one request's result: an answer with `read`, a module's refusal by
/// its code, and anything else as no answer.
pub fn reply<T>(
    op: Op,
    result: Result<Vec<u8>, CallError>,
    read: impl FnOnce(&[u8]) -> Result<T, Failure>,
) -> Reply<T> {
    match result {
        Ok(bytes) => match read(&bytes) {
            Ok(answer) => Reply::Read(answer),
            Err(failure) => {
                log_line!("catalog: {} reply: {failure:?}", op.name());
                Reply::Unreadable(failure)
            }
        },
        Err(CallError::Module(refused)) => {
            super::super::log_write_refusal("entorhinal", op.name(), &refused);
            Reply::Refused(Refusal::read(&refused))
        }
        Err(error) => {
            log_line!("catalog: {}: {error}", op.name());
            Reply::NoAnswer(error)
        }
    }
}

/// How `catalog.review_prepare` or `catalog.review_get` (named by `op`)
/// ended: the review, read in full.
pub fn review_reply(op: Op, result: Result<Vec<u8>, CallError>) -> Reply<Review> {
    reply(op, result, body::review)
}

/// How the preparing of a review of several updates (or the read of one by
/// its id, `op`) ended, with the packages its refusal is about.
pub fn updates_reply(op: Op, result: Result<Vec<u8>, CallError>) -> (Reply<Review>, Named) {
    let named = result.as_ref().err().map(Named::of).unwrap_or_default();
    (review_reply(op, result), named)
}

/// How a `catalog.review_source` read ended: one range of the script,
/// within the app's size limits.
pub fn source_reply(result: Result<Vec<u8>, CallError>) -> Reply<Chunk> {
    reply(Op::CatalogReviewSource, result, source::chunk)
}

/// How a `catalog.review_compare` ended: the files the update changes,
/// within the app's size limit.
pub fn compare_reply(result: Result<Vec<u8>, CallError>) -> Reply<Comparison> {
    reply(Op::CatalogReviewCompare, result, compare::comparison)
}

/// How a `catalog.review_apply` ended.
pub fn apply_reply(result: Result<Vec<u8>, CallError>) -> Reply<Applied> {
    reply(Op::CatalogReviewApply, result, outcome::applied)
}

/// How a `catalog.review_status` read ended. An answer always reads as a
/// [`Status`]; one that isn't any recorded status is [`Status::Malformed`].
pub fn status_reply(result: Result<Vec<u8>, CallError>) -> Reply<Status> {
    reply(Op::CatalogReviewStatus, result, |bytes| {
        Ok(outcome::status(bytes))
    })
}

#[cfg(test)]
mod tests;
