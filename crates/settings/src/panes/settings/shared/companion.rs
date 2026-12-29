//! A second setting that one press saves together with the first, such as the
//! time zone in which a new limit for all computers counts its day.
//!
//! Both are compared, planned and signed together. The second one leaves right
//! behind the first, unless the first one's answer says that it wasn't saved.
//! It has an answer of its own: another computer can have set it in between,
//! and what that computer set stands.

use std::sync::Arc;

use subc_client_rs::CallError;

use crate::{
    panes::settings::shared::admission::FrozenPair,
    wire::{
        Request,
        setting_status::{PublishCause, PublishDisposition, StatusEvidence, decode_publish_reply},
        settings::Edit,
    },
};

use super::{Cause, Outcome, PairReply, PublishHandoff, Review, ReviewDraft, ReviewId};

/// The second setting's change, and the values it was compared with.
#[derive(Clone, PartialEq)]
pub(super) struct Companion {
    edit: Edit,
    reference: Arc<FrozenPair>,
}

impl Companion {
    /// None inside when `draft` changes one setting. Refused when its values
    /// don't describe the second one.
    pub(super) fn of(draft: &ReviewDraft<'_>) -> Result<Option<Self>, Cause> {
        let Some(edit) = draft.also else {
            return Ok(None);
        };
        let reference =
            FrozenPair::new(draft.schema, edit, draft.reference).ok_or(Cause::CheckFailed)?;
        Ok(Some(Self {
            edit: edit.clone(),
            reference: Arc::new(reference),
        }))
    }

    pub(super) fn edit(&self) -> &Edit {
        &self.edit
    }

    pub(super) fn matches(&self, reply: &PairReply<'_>) -> bool {
        self.reference.matches(reply.schema, &self.edit, reply.pair)
    }

    pub(super) fn described(&self, reply: &PairReply<'_>) -> bool {
        FrozenPair::new(reply.schema, &self.edit, reply.pair).is_some()
    }
}

/// What the service held for each setting before its plan.
pub(super) struct Held {
    pub(super) first: StatusEvidence,
    pub(super) also: Option<StatusEvidence>,
}

/// What became of the second setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompanionState {
    /// Its call left, or is about to.
    Out,
    Saved,
    /// Another computer set it in between, and that value stands.
    SetElsewhere,
    /// It wasn't saved, or nothing says that it was.
    NotSaved,
}

pub(super) struct SentCompanion {
    /// The id of its record, which its answer names.
    id: String,
    request: Request,
    state: CompanionState,
}

impl SentCompanion {
    pub(super) fn new(id: &str, request: Request) -> Self {
        Self {
            id: id.to_owned(),
            request,
            state: CompanionState::Out,
        }
    }
}

/// The second setting's one call, for right after the first one's.
#[must_use]
pub struct CompanionCall {
    review: ReviewId,
    /// The first setting's record and its own.
    after: String,
    id: String,
    request: Request,
}

impl CompanionCall {
    /// The request to send now that the first setting's call has its answer;
    /// none when that says the first setting wasn't saved. An answer that got
    /// lost doesn't say so: the person confirmed both, and this one means the
    /// same with and without the other.
    pub fn after(&self, first: Result<&[u8], &CallError>) -> Option<Request> {
        let refused = matches!(
            decode_publish_reply(&self.after, first).disposition(),
            PublishDisposition::NotApprovable { .. }
        );
        (!refused).then(|| self.request.clone())
    }
}

impl<Owner: Copy + Eq> Review<Owner> {
    /// What became of the second setting; none while nothing was sent, and
    /// for a change of one setting.
    pub fn companion(&self) -> Option<CompanionState> {
        self.companion.as_ref().map(|sent| sent.state)
    }

    /// The second setting's call was answered; none for one that never left.
    pub fn companion_finished(
        &mut self,
        call: &CompanionCall,
        reply: Option<Result<&[u8], &CallError>>,
    ) {
        let review = self.id();
        let Some(sent) = self
            .companion
            .as_mut()
            .filter(|sent| call.review == review && call.id == sent.id)
        else {
            return;
        };
        let state = match reply.map(|reply| decode_publish_reply(&sent.id, reply).disposition()) {
            Some(PublishDisposition::Published) => CompanionState::Saved,
            Some(PublishDisposition::NotApprovable {
                cause: PublishCause::Stale,
            }) => CompanionState::SetElsewhere,
            Some(PublishDisposition::NotApprovable { .. } | PublishDisposition::Unknown) | None => {
                CompanionState::NotSaved
            }
        };
        // A late answer to an earlier try can't take back what a later one
        // settled.
        if matches!(sent.state, CompanionState::Out | CompanionState::NotSaved) {
            sent.state = state;
        }
    }

    /// `handoff` with the second setting's call, unless that one is settled.
    pub(super) fn accompanied(&mut self, mut handoff: PublishHandoff) -> PublishHandoff {
        let review = self.id();
        let Outcome::Dispatched(dispatched) = &self.outcome else {
            return handoff;
        };
        let after = dispatched.record_id().to_owned();
        if let Some(sent) = self.companion.as_mut().filter(|sent| {
            !matches!(
                sent.state,
                CompanionState::Saved | CompanionState::SetElsewhere
            )
        }) {
            sent.state = CompanionState::Out;
            handoff.companion = Some(CompanionCall {
                review,
                after,
                id: sent.id.clone(),
                request: sent.request.clone(),
            });
        }
        handoff
    }
}
