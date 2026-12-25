//! Immutable facts for a full operator review, without authority to answer it.
//! The driver keeps the SDK handle or the paired watch and registration separately.

use std::fmt;

use subc_client_rs::VerifiedOperatorReview;
use subc_protocol::operator_review::{
    OperatorReviewHeader, VerifyOperatorReviewError, verify_canonical_review,
};

use crate::visible_text::confirmation;

mod deadline;
pub use deadline::{ReceiptClock, ReviewDeadline, ReviewDeadlines};
pub mod local;

#[cfg(test)]
mod tests;

/// A paired origin is the authenticated transport fingerprint, not a string
/// carried in the notice. It remains the same across watches on that peer.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum ReviewOrigin {
    Local,
    Paired(String),
}

/// Identity for deadline floors and suppression, not for correlating answers.
/// Neither a watch generation nor a relative expiry belongs in this key.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ReviewIdentity {
    origin: ReviewOrigin,
    request_id: String,
    digest: String,
}

impl ReviewIdentity {
    pub fn origin(&self) -> &ReviewOrigin {
        &self.origin
    }

    pub fn request_id(&self) -> &str {
        &self.request_id
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }
}

/// Local reviews use the shared presentation, and paired reviews use the
/// audience established by their notice on the authenticated watch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewScope {
    Shared,
    DeviceOnly,
}

/// Fields from a full paired notice, still unverified. The driver validates
/// audience, request reference and pairing against the current watch separately.
pub struct PairedReview<'a> {
    pub encoded: &'a str,
    pub review_digest: &'a str,
    pub request_id: &'a str,
    pub expires_at_ms: u64,
    pub summary: &'a str,
    pub asked_by: &'a str,
    pub opened_by: &'a str,
    pub computer_name: &'a str,
    pub scope: ReviewScope,
    pub remaining_ms: u64,
}

#[derive(Clone)]
pub struct ReviewFacts {
    identity: ReviewIdentity,
    presentation: ReviewPresentation,
    verified_computer_name: String,
    remaining_ms: Option<u64>,
}

impl ReviewFacts {
    pub fn from_local(open: &VerifiedOperatorReview) -> Self {
        Self::project(
            open.header(),
            open.digest(),
            open.check_code(),
            ReviewOrigin::Local,
            ReviewScope::Shared,
            None,
        )
    }

    pub fn verify_paired(
        authenticated_peer: &str,
        notice: PairedReview<'_>,
    ) -> Result<Self, VerifyOperatorReviewError> {
        let header = verify_canonical_review(
            notice.encoded,
            notice.review_digest,
            notice.request_id,
            notice.expires_at_ms,
            notice.summary,
        )?;
        if header.asked_by != notice.asked_by
            || header.opened_by != notice.opened_by
            || header.computer_name != notice.computer_name
        {
            return Err(VerifyOperatorReviewError::FrameMismatch);
        }
        // The verifier returns the checked header, not a digest or check code.
        // Derive both from that header with the SDK rather than using notice text.
        let canonical = header
            .freeze()
            .map_err(|_| VerifyOperatorReviewError::CanonicalBody)?;
        Ok(Self::project(
            &header,
            canonical.digest(),
            canonical.check_code(),
            ReviewOrigin::Paired(authenticated_peer.into()),
            notice.scope,
            Some(notice.remaining_ms),
        ))
    }

    pub fn identity(&self) -> &ReviewIdentity {
        &self.identity
    }

    pub fn presentation(&self) -> &ReviewPresentation {
        &self.presentation
    }

    /// The original verified name for binding a paired check, never a label
    /// from a computer directory or a string supplied by the view.
    pub fn verified_computer_name(&self) -> &str {
        &self.verified_computer_name
    }

    fn project(
        header: &OperatorReviewHeader,
        digest: &str,
        check_code: String,
        origin: ReviewOrigin,
        scope: ReviewScope,
        remaining_ms: Option<u64>,
    ) -> Self {
        Self {
            identity: ReviewIdentity {
                origin,
                request_id: header.request_id.clone(),
                digest: digest.into(),
            },
            presentation: ReviewPresentation {
                scope,
                asked_by: confirmation(&header.asked_by),
                opened_by: confirmation(&header.opened_by),
                computer_name: confirmation(&header.computer_name),
                request_id: confirmation(&header.request_id),
                title: confirmation(&header.review.title),
                expires_at_ms: header.expires_at_ms,
                check_code,
                sections: header
                    .review
                    .sections
                    .iter()
                    .map(|section| ReviewSection {
                        heading: confirmation(&section.heading),
                        entries: section
                            .entries
                            .iter()
                            .map(|entry| ReviewEntry {
                                label: confirmation(&entry.label),
                                detail: entry.detail.as_deref().map(confirmation),
                            })
                            .collect(),
                    })
                    .collect(),
            },
            verified_computer_name: header.computer_name.clone(),
            remaining_ms,
        }
    }
}

/// A display-only copy. Original identifiers stay in `ReviewIdentity` and
/// answer material never comes from rendered strings.
#[derive(Clone, PartialEq, Eq)]
pub struct ReviewPresentation {
    scope: ReviewScope,
    asked_by: String,
    opened_by: String,
    computer_name: String,
    request_id: String,
    title: String,
    expires_at_ms: u64,
    check_code: String,
    sections: Vec<ReviewSection>,
}

impl ReviewPresentation {
    pub fn scope(&self) -> ReviewScope {
        self.scope
    }

    pub fn asked_by(&self) -> &str {
        &self.asked_by
    }

    pub fn opened_by(&self) -> &str {
        &self.opened_by
    }

    pub fn computer_name(&self) -> &str {
        &self.computer_name
    }

    pub fn request_id(&self) -> &str {
        &self.request_id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn expires_at_ms(&self) -> u64 {
        self.expires_at_ms
    }

    pub fn check_code(&self) -> &str {
        &self.check_code
    }

    pub fn sections(&self) -> &[ReviewSection] {
        &self.sections
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ReviewSection {
    heading: String,
    entries: Vec<ReviewEntry>,
}

impl ReviewSection {
    pub fn heading(&self) -> &str {
        &self.heading
    }

    /// Keep empty sections in order so the view can show "None" in their place.
    pub fn entries(&self) -> Option<&[ReviewEntry]> {
        (!self.entries.is_empty()).then_some(self.entries.as_slice())
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ReviewEntry {
    label: String,
    detail: Option<String>,
}

impl ReviewEntry {
    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn detail(&self) -> Option<&str> {
        self.detail.as_deref()
    }
}

// Even individual sections and entries are private when included in diagnostics.
macro_rules! redact_debug {
    ($($name:ident $(<$lt:lifetime>)?),+ $(,)?) => {$(
        impl fmt::Debug for $name $(<$lt>)? {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_struct(stringify!($name)).finish_non_exhaustive()
            }
        }
    )+};
}

redact_debug!(
    PairedReview<'_>,
    ReviewFacts,
    ReviewIdentity,
    ReviewOrigin,
    ReviewPresentation,
    ReviewSection,
    ReviewEntry,
);
