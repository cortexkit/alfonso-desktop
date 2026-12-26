//! The service's refusals of a review request, by their codes. Detail is
//! read only for a changed review, a replaced review, the packages an
//! incomplete review couldn't check, or to tell whether an approval was
//! refused because it must be made on this computer or ran out of time, and
//! for the packages the refusal of several updates is about.

use serde::Deserialize;
use serde_json::Value;
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::body::{self, PackageRef, Review};
use super::incomplete::{self, Incomplete};
use super::{Failure, ReviewId};

/// A refusal's code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Code {
    /// What the review shows changed after it was prepared.
    ReviewChanged,
    /// A newer review of the same change replaced this one.
    ReviewReplaced,
    /// A replacement must review the same change for the same requester.
    ReplaceMismatch,
    ReviewExpired,
    /// Not every package could be checked for approval.
    ReviewIncomplete,
    /// A module's part of the review was larger than the service accepts.
    ReviewTooLarge,
    /// A module's answer broke the review's rules, such as naming a script
    /// the package's signed manifest doesn't.
    ConsumerContractViolation,
    /// A module the packages need couldn't take part in the review.
    ConsumerUnavailable,
    /// The review names no such script.
    SourceUnknown,
    /// The script no longer matches the review.
    SourceMismatch,
    /// The review doesn't update the package asked about.
    NotInReview,
    /// An apply of this review is still waiting, so it can't be replaced.
    ReviewApplying,
    /// The review belongs to a hiring proposal and is approved there.
    ReviewBoundToProposal,
    /// The request key already belongs to another review, digest or
    /// selection.
    RequestKeyConflict,
    /// Neither the requested release nor its dependencies need approval here.
    ApprovalNotNeeded,
    /// The caller cannot make this request. `local_only` is true only when the
    /// service says the approval must be made on this computer.
    CallerForbidden {
        local_only: bool,
    },
    /// The person did not confirm the approval.
    OperatorDeclined,
    /// The computer could not show the confirmation.
    OperatorPresenceUnavailable,
    /// The refusal gave a reason specific to this approval rather than to
    /// this computer's ability to ask.
    OperatorPresenceBlocked,
    /// The confirmation was shown and nobody answered it in time. The
    /// service says so only in the detail of `operator_presence_unavailable`.
    OperatorTimedOut,
    /// The service did not accept the request's parameters.
    InvalidParams,
    /// The review holds something this app didn't say it can show.
    AppTooOld,
    /// The service on this computer doesn't offer the method: an Entorhinal
    /// from before reviews.
    UnknownMethod,
    /// A code the recordings don't show, kept for the log.
    Unrecognized(String),
}

impl Code {
    pub fn of(word: &str) -> Self {
        match word {
            "review_changed" => Self::ReviewChanged,
            "review_replaced" => Self::ReviewReplaced,
            "replace_mismatch" => Self::ReplaceMismatch,
            "review_expired" => Self::ReviewExpired,
            "review_incomplete" => Self::ReviewIncomplete,
            "review_too_large" => Self::ReviewTooLarge,
            "consumer_contract_violation" => Self::ConsumerContractViolation,
            "consumer_unavailable" => Self::ConsumerUnavailable,
            "source_unknown" => Self::SourceUnknown,
            "source_mismatch" => Self::SourceMismatch,
            "not_in_review" => Self::NotInReview,
            "review_applying" => Self::ReviewApplying,
            "review_bound_to_proposal" => Self::ReviewBoundToProposal,
            "request_key_conflict" => Self::RequestKeyConflict,
            "approval_not_needed" => Self::ApprovalNotNeeded,
            "caller_forbidden" => Self::CallerForbidden { local_only: false },
            "operator_declined" => Self::OperatorDeclined,
            "operator_presence_unavailable" => Self::OperatorPresenceUnavailable,
            "invalid_params" => Self::InvalidParams,
            "review_requires_newer_app" => Self::AppTooOld,
            word if super::super::super::not_offered(word) => Self::UnknownMethod,
            word => Self::Unrecognized(word.to_owned()),
        }
    }
}

/// A refusal of a review request. Nothing it refused was applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The review changed: the current review from the refusal's detail,
    /// when the detail reads as one.
    ReviewChanged(Result<Box<Review>, Failure>),
    /// The review was replaced: the replacement's id from the refusal's
    /// detail, when the detail names one.
    ReviewReplaced(Result<ReviewId, Failure>),
    /// Not every package could be checked: what couldn't, from the
    /// refusal's detail, in the service's order. Empty when the detail
    /// names none, as a service from before the list doesn't.
    ReviewIncomplete(Vec<Incomplete>),
    /// Any other refusal, with only `CallerForbidden` using detail to
    /// distinguish a local-only approval from a general refusal.
    Code(Code),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Replacement {
    review_id: ReviewId,
}

impl Refusal {
    pub fn read(refused: &ErrorBody) -> Self {
        let detail = || {
            refused
                .detail
                .clone()
                .filter(|detail| !detail.is_null())
                .ok_or_else(|| Failure::Malformed(format!("{} without its detail", refused.code)))
        };
        match Code::of(&refused.code) {
            Code::ReviewChanged => {
                Self::ReviewChanged(detail().and_then(body::review_value).map(Box::new))
            }
            Code::ReviewReplaced => Self::ReviewReplaced(detail().and_then(|detail| {
                serde_json::from_value::<Replacement>(detail)
                    .map(|replacement| replacement.review_id)
                    .map_err(Failure::malformed)
            })),
            Code::ReviewIncomplete => Self::ReviewIncomplete(
                refused
                    .detail
                    .as_ref()
                    .and_then(|detail| detail.get("incomplete"))
                    .cloned()
                    .map(incomplete::entries)
                    .unwrap_or_default(),
            ),
            Code::CallerForbidden { .. } => Self::Code(Code::CallerForbidden {
                local_only: refused
                    .detail
                    .as_ref()
                    .and_then(|detail| detail.get("reason").and_then(Value::as_str))
                    == Some("approve_here_local_only"),
            }),
            Code::OperatorPresenceUnavailable
                if refused
                    .detail
                    .as_ref()
                    .is_some_and(|d| d["reason"] == "timeout") =>
            {
                Self::Code(Code::OperatorTimedOut)
            }
            Code::OperatorPresenceUnavailable
                if !super::super::cannot_ask(&refused.code, refused.detail.as_ref()) =>
            {
                Self::Code(Code::OperatorPresenceBlocked)
            }
            code => Self::Code(code),
        }
    }

    /// The refusal's code, without any changed or replacement review.
    pub fn code(&self) -> Code {
        match self {
            Self::ReviewChanged(_) => Code::ReviewChanged,
            Self::ReviewReplaced(_) => Code::ReviewReplaced,
            Self::ReviewIncomplete(_) => Code::ReviewIncomplete,
            Self::Code(code) => code.clone(),
        }
    }
}

/// Which packages the refusal of a review of several updates is about, from
/// its detail. A refusal need not name any.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Named {
    /// The packages it names itself.
    packages: Vec<String>,
    /// The packages that asked for one it names, such as the one whose new
    /// version needs a release another package holds back.
    asked_by: Vec<String>,
    /// The package server failed, which says nothing about any package.
    pub registry: bool,
}

impl Named {
    pub fn of(error: &CallError) -> Self {
        let CallError::Module(refused) = error else {
            return Self::default();
        };
        let mut named = Self {
            registry: refused.code.starts_with("registry_"),
            ..Self::default()
        };
        let Some(detail) = &refused.detail else {
            return named;
        };
        named.packages.extend(name(&detail["package"]));
        for list in ["packages", "refusals", "incomplete"] {
            named.packages.extend(entries(&detail[list]));
        }
        named.asked_by.extend(name(&detail["requested_by"]));
        let ranges = detail["ranges"].as_array().into_iter().flatten();
        named
            .asked_by
            .extend(ranges.filter_map(|range| name(&range["requested_by"])));
        named
    }

    /// The packages of `set` the refusal is about: those it names, else the
    /// first of those that asked for one it names. Empty when it names none
    /// of the set.
    pub fn within<'a>(&self, set: &'a [PackageRef]) -> Vec<&'a str> {
        let held = |name: &String| {
            set.iter()
                .map(|one| one.package.as_str())
                .find(|package| package == name)
        };
        let mut found: Vec<&str> = Vec::new();
        for package in self.packages.iter().filter_map(held) {
            if !found.contains(&package) {
                found.push(package);
            }
        }
        if found.is_empty() {
            found.extend(self.asked_by.iter().find_map(held));
        }
        found
    }
}

/// A package's name, which the service writes alone or as `name@version`.
/// A scoped name starts with an `@` of its own.
fn name(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    let name = match text.rsplit_once('@') {
        Some((name, _)) if !name.is_empty() => name,
        _ => text,
    };
    Some(name.to_owned())
}

fn entries(list: &Value) -> Vec<String> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|one| name(one).or_else(|| name(&one["package"])))
        .collect()
}
