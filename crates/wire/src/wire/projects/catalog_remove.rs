//! Entorhinal's removal of a package from everything that uses it, then
//! from all the person's computers.
//!
//! `catalog.remove_from_all_preview` is a read: what removing the package
//! would detach (its uses, sorted), the packages that leave with it, the
//! projects that go back to their kind's default memory pack, and the
//! plan's digest. A use that can't be detached, such as a kind of project
//! whose default the pack is, refuses the preview as `package_in_use`,
//! naming it.
//!
//! `catalog.remove_from_all` names that digest and is the write. Entorhinal
//! refuses it as `operator_approval_stale` when anything changed since the
//! preview (a use reported in between, say); the person reads the new
//! preview and confirms again, under a new request key since the plan is a
//! new one. A retry of the same plan keeps its key, so Entorhinal answers
//! it with its first reply instead of removing twice.

use serde::Deserialize;
use serde_json::json;
use subc_client_rs::CallError;

use super::catalog_uses::{Use, refusal};
use super::{Failure, Op, Request, decode};

/// Asks what removing `package` from everything would do.
pub fn preview(package: &str) -> Request {
    Request::new(Op::CatalogRemovePreview, json!({ "package": package }))
}

/// Removes `package` as the plan whose digest is `plan_digest` says.
pub fn remove(package: &str, plan_digest: &str, request_key: &str) -> Request {
    Request::new(
        Op::CatalogRemoveFromAll,
        json!({
            "package": package,
            "plan_digest": plan_digest,
            "request_key": request_key,
        }),
    )
}

/// A package that leaves the computers with the removal: the one removed,
/// and the dependencies nothing else needs.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Leaving {
    pub name: String,
    pub version: String,
}

/// A project whose memory pack the removal resets: to its kind's default
/// pack, or to none when its kind names no default (both null).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ProjectReset {
    pub project: String,
    pub package: Option<String>,
    pub version: Option<String>,
}

/// What removing a package would do.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Plan {
    #[serde(rename = "plan_digest")]
    pub digest: String,
    pub leaving: Vec<Leaving>,
    pub uses: Vec<Use>,
    pub project_resets: Vec<ProjectReset>,
}

#[derive(Deserialize)]
struct InUse {
    users: Vec<Use>,
}

/// How the read of a removal's plan ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanAnswer {
    Plan(Box<Plan>),
    /// These uses can't be detached by the removal, so it can't be made.
    Blocked(Vec<Use>),
    /// Any other refusal, or no answer, in Entorhinal's words for it.
    Refused(&'static str),
}

pub fn preview_reply(result: Result<Vec<u8>, CallError>) -> PlanAnswer {
    let op = Op::CatalogRemovePreview;
    match result {
        Ok(bytes) => match decode::<Plan>(&bytes) {
            Ok(plan) => PlanAnswer::Plan(Box::new(plan)),
            Err(error) => {
                log_line!("catalog: {} reply: {error}", op.name());
                PlanAnswer::Refused(Failure::Unanswered.words())
            }
        },
        Err(CallError::Module(refused)) if refused.code == "package_in_use" => match refused
            .detail
            .clone()
            .and_then(|detail| serde_json::from_value::<InUse>(detail).ok())
        {
            Some(in_use) => PlanAnswer::Blocked(in_use.users),
            None => PlanAnswer::Refused(refusal(op, CallError::Module(refused))),
        },
        Err(CallError::Module(refused)) if refused.code == "hub_unavailable" => {
            super::super::log_write_refusal("entorhinal", op.name(), &refused);
            PlanAnswer::Refused(
                "The main computer can’t be reached. Check that it’s online, then open Remove again.",
            )
        }
        Err(error) => PlanAnswer::Refused(refusal(op, error)),
    }
}

/// How a removal ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoveAnswer {
    Removed,
    /// Something changed since the preview the person confirmed. Nothing
    /// was removed.
    Stale,
    CannotAsk(&'static str),
    /// The main computer may have removed it. A new review must not use
    /// the old list of affected Fonsos.
    Unconfirmed,
    /// Any other refusal, or no answer, in Entorhinal's words for it.
    Refused(&'static str),
}

pub fn remove_reply(result: Result<Vec<u8>, CallError>) -> RemoveAnswer {
    let op = Op::CatalogRemoveFromAll;
    match result {
        Ok(bytes) => match decode::<Changed>(&bytes) {
            Ok(changed) => {
                changed.log(op);
                RemoveAnswer::Removed
            }
            Err(error) => {
                log_line!("catalog: {} reply: {error}", op.name());
                RemoveAnswer::Refused(Failure::Unanswered.words())
            }
        },
        // A retry keeps the original removal’s request key. Even if this
        // attempt cannot connect, the first one may already have succeeded.
        Err(CallError::Module(refused))
            if matches!(
                refused.code.as_str(),
                "hub_unavailable" | "hub_write_unsettled"
            ) =>
        {
            super::super::log_write_refusal("entorhinal", op.name(), &refused);
            RemoveAnswer::Unconfirmed
        }
        Err(CallError::Module(refused)) if refused.code == "operator_approval_stale" => {
            log_line!("catalog: {}: the plan changed", op.name());
            RemoveAnswer::Stale
        }
        Err(CallError::Module(refused))
            if super::cannot_ask(&refused.code, refused.detail.as_ref()) =>
        {
            RemoveAnswer::CannotAsk(refusal(op, CallError::Module(refused)))
        }
        Err(error) => RemoveAnswer::Refused(refusal(op, error)),
    }
}

/// What a package-wide change answers once made: the generation of the
/// fleet's install it made, and whether it was already so. Both go to the
/// log only.
#[derive(Deserialize)]
pub(super) struct Changed {
    generation: u64,
    noop: bool,
}

impl Changed {
    pub(super) fn log(&self, op: Op) {
        log_line!(
            "catalog: {}: generation {}{}",
            op.name(),
            self.generation,
            if self.noop { ", already so" } else { "" }
        );
    }
}

#[cfg(test)]
mod tests;
