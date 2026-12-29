//! What the drafts file keeps of a question about an ask that Agent
//! Coordination hasn't taken, so that a restart changes nothing for it: one
//! that waited waits again and goes by itself as the operation the person's
//! press passed the input gate with, and one that may have arrived, or was
//! refused, goes only on a press.
//!
//! It stands beside the words of the ask's question box, in the same entry
//! ([`crate::drafts::Saved::Quoting`]). A version of Alfonso that doesn't know
//! this member reads that entry as a draft with the same words.

use std::ops::Not;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Unsent, Why};
use crate::drafts::Draft;
use crate::panes::ask_dialog::composer::restore_question;
use crate::wire::Op;
use crate::wire::asks::PhotoSend;
use crate::wire::outbox::{SavedFile, Upload};
use crate::wire::rooms::SavedState;
use crate::wire::unsent::Wait;

/// One question as the drafts file keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedQuestion {
    /// The request's params: the ask, the words and the time of the first
    /// press, which every later try sends as they are.
    params: Value,
    /// The paired computer it is for, by fingerprint; none for this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    computer: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    files: Vec<SavedFile>,
    /// How far each photo's upload got.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    uploads: Vec<Upload>,
    /// The words and quotes as they stood in the box, for Edit.
    draft: Draft,
    /// What the person wrote in the box since.
    #[serde(default, skip_serializing_if = "Draft::is_empty")]
    later: Draft,
    /// How many entries the thread held when it was first sent.
    length: usize,
    state: SavedState,
    /// Why it waits, or why it was refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    /// What it waits for couldn't be reached.
    #[serde(default, skip_serializing_if = "Not::not")]
    unreachable: bool,
    /// How long, in milliseconds, it was asked to wait.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retry_after: Option<u64>,
}

/// A question as it comes back at the app's start.
#[derive(Clone, Debug, PartialEq)]
pub struct Restored {
    pub draft: Draft,
    pub later: Draft,
    pub length: usize,
    pub send: PhotoSend,
    pub state: Unsent,
}

impl SavedQuestion {
    /// `send` as it stands now, with the box's words it was made from and
    /// what the box holds `later`. A try on its way is kept as one: should
    /// the app end before its answer, nobody knows whether it arrived.
    pub fn of(
        draft: &Draft,
        later: &Draft,
        length: usize,
        send: &PhotoSend,
        state: &Unsent,
    ) -> Self {
        let why = state.why.as_ref().filter(|_| !state.trying());
        let (stands, reason, wait) = match why {
            None => (SavedState::Sending, None, None),
            Some(Why::Waits(wait)) => (SavedState::Waiting, Some(&wait.reason), Some(wait)),
            Some(Why::Refused(reason)) => (SavedState::Refused, Some(reason), None),
            Some(Why::MayHaveArrived) => (SavedState::Unknown, None, None),
        };
        Self {
            params: send.params.clone(),
            computer: send.computer.clone(),
            files: send.files.iter().map(SavedFile::of).collect(),
            uploads: send.uploads.clone(),
            draft: draft.clone(),
            later: later.clone(),
            length,
            state: stands,
            reason: reason.cloned(),
            unreachable: wait.is_some_and(|wait| wait.unreachable),
            retry_after: wait
                .and_then(|wait| wait.retry_after)
                .map(|after| u64::try_from(after.as_millis()).unwrap_or(u64::MAX)),
        }
    }

    /// All the person's words, as the box would hold them had they taken the
    /// question back.
    pub fn words(&self) -> Draft {
        restore_question(self.draft.clone(), self.later.clone())
    }

    /// Whether `other` is this question, standing as it does, whatever was
    /// written in the box since.
    pub fn stands_as(&self, other: &Self) -> bool {
        let same_but_later = Self {
            later: self.later.clone(),
            ..other.clone()
        };
        *self == same_but_later
    }

    pub fn files_mut(&mut self) -> &mut [SavedFile] {
        &mut self.files
    }

    /// The question after a restart. None when a photo's bytes are gone: it
    /// can't go as the person sent it then, so only its words come back.
    pub fn restored(&self) -> Option<Restored> {
        if self.files.iter().any(SavedFile::is_missing) {
            return None;
        }
        let files: Vec<_> = self.files.iter().map(SavedFile::staged).collect();
        let mut send = PhotoSend::new(Op::CoreAskClarify, self.params.clone(), files);
        if self.uploads.len() == send.uploads.len() {
            send.uploads.clone_from(&self.uploads);
        }
        send.computer.clone_from(&self.computer);
        let reason = self.reason.clone().unwrap_or_default();
        let why = match self.state {
            SavedState::Waiting => Why::Waits(Wait {
                reason,
                unreachable: self.unreachable,
                retry_after: self.retry_after.map(Duration::from_millis),
            }),
            SavedState::Refused => Why::Refused(reason),
            SavedState::Sending | SavedState::Unknown => Why::MayHaveArrived,
        };
        Some(Restored {
            draft: self.draft.clone(),
            later: self.later.clone(),
            length: self.length,
            send,
            state: Unsent {
                why: Some(why),
                trying: None,
                retry_at: None,
            },
        })
    }
}

#[cfg(test)]
mod tests;
