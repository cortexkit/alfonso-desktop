//! Core rules for sharing a setting with all computers.

mod admission;
mod coverage;
pub use crate::approval_registration::evidence;
mod review;

pub use admission::{admit_edit, admit_with_pair};
pub use evidence::{CheckedRegistration, RegistrationIdentity, RegistrationObservation};
pub use review::{
    Cause, CompanionCall, CompanionState, DispatchTicket, Opening, PairPhase, PairReply,
    PairTicket, PendingReview, PlanRequest, PlanTicket, Preparation, PublishHandoff, PublishPress,
    RequestId, Resend, RetryProgress, RetryReply, Review, ReviewDraft, ReviewId, ReviewState,
    ReviewedChange, SigningJob, SigningResult, StatusPhase, StatusTicket,
};
