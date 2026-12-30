//! What the drafts file keeps of the messages their chats don't have yet, so a
//! restart loses none of their words and sends none of them as a new
//! message. A message is kept from before its first request leaves until its
//! chat has it, or the person deletes it or takes it back to edit.
//! Sends a move deferred keep their own file and rules ([`super::MovingSends`]).

use std::collections::BTreeMap;
use std::ops::Not;

use serde::{Deserialize, Serialize};

use super::list::Listed;
use super::waiting::Waiting;
use super::{Key, Outbox, Promote, Readable, SendState, Sent, Upload};
use crate::wire::files;
use crate::wire::transcript::{ModelList, Until};

mod saved_file;

pub use saved_file::{SavedFile, is_sha256};

/// One message as the drafts file keeps it: its words, files and how far
/// their uploads got, where it went and how, and how far it got.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedMessage {
    /// Its `clientMessageId`, which Occipital tells a second try from a new
    /// message by.
    id: String,
    /// The session it went to, by harness and id.
    chat: Key,
    /// The paired computer it went to, by fingerprint; none for this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    computer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    runner: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attachment_model: Option<String>,
    /// The words, quotes included, as they were sent.
    text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    files: Vec<SavedFile>,
    /// How far each file's upload got, so a file Occipital already holds
    /// is not sent again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    uploads: Vec<Upload>,
    /// It goes into the running turn rather than after it.
    #[serde(default, skip_serializing_if = "Not::not")]
    steer: bool,
    #[serde(default, skip_serializing_if = "Not::not")]
    into_turn: bool,
    at: i64,
    state: SendState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    not_before: Option<i64>,
    /// A try under its id is over for good: Send again sends a new message.
    #[serde(default, skip_serializing_if = "Not::not")]
    renew: bool,
    /// It waits for Occipital, which couldn't take it for now, and whether
    /// Occipital or this computer couldn't be reached.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    waits: Option<bool>,
    /// The last try was refused for now, for the reason `state` gives,
    /// rather than never reaching Occipital.
    #[serde(default, skip_serializing_if = "Not::not")]
    refused: bool,
    /// That refusal was about the model's accounts.
    #[serde(default, skip_serializing_if = "Not::not")]
    account: bool,
    /// What that refusal said it waits for without an end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    until: Option<Until>,
    /// The wait before the next try is the app's own, since the refusal
    /// named no time.
    #[serde(default, skip_serializing_if = "Not::not")]
    own_wait: bool,
    /// When the time the app keeps trying began to count, in Unix
    /// milliseconds, so it goes on counting while the app is closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    counts_from: Option<i64>,
    /// What was wrong with the list of AI models, when that is why it
    /// wasn't taken.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model_list: Option<ModelList>,
    #[serde(default, skip_serializing_if = "Not::not")]
    uncertain: bool,
    #[serde(default, skip_serializing_if = "Not::not")]
    repeat_after_lost: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    evidence: Option<super::refusal::Evidence>,
    /// Chat Views said that it never had it, and the app can't be sure that
    /// it was asked about the right message. Only the person sends it again,
    /// after a restart as well.
    #[serde(default, skip_serializing_if = "Not::not")]
    never_seen: bool,
    /// The chat's list had an entry of it, which somebody may withdraw while
    /// the app is closed.
    #[serde(default, skip_serializing_if = "Not::not")]
    had_entry: bool,
    /// Only present while the person is taking this message back. The
    /// original files stay in the same snapshot as the shared queue record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    withdrawal: Option<Withdrawal>,
    /// Old versions must never interpret an interrupted replacement as a
    /// normal send. They see Unconfirmed and leave the message alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replacement: Option<Box<super::Replacement>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Withdrawal {
    edit: bool,
    record: String,
}

impl SavedMessage {
    /// What the file keeps of `sent`: none for a send a move deferred. A file
    /// refusal stays until the message box takes its words and files back. One
    /// that Occipital took stays until its chat has it, since it can still be
    /// refused after a restart, and its words are here alone.
    fn of(sent: &Sent) -> Option<Self> {
        if sent.movement.is_some() {
            return None;
        }
        Some(Self {
            id: sent.id.clone(),
            chat: (sent.harness.clone(), sent.session.clone()),
            computer: sent.computer.clone(),
            runner: sent.runner.clone(),
            attachment_model: sent.attachment_model.clone(),
            text: sent.text.clone(),
            files: sent
                .files
                .iter()
                .enumerate()
                .map(|(at, file)| match sent.missing(at) {
                    Some(sha256) => SavedFile::missing(file, sha256),
                    None => SavedFile::of(file),
                })
                .collect(),
            uploads: sent.uploads.clone(),
            steer: sent.steer,
            into_turn: sent.into_turn,
            at: sent.at,
            state: if sent.replacement.is_some()
                && matches!(
                    sent.state,
                    SendState::Sending | SendState::Unknown(_) | SendState::TryLater(_)
                ) {
                SendState::Unconfirmed
            } else {
                sent.state.clone()
            },
            replacement: sent.replacement.clone(),
            not_before: sent.not_before,
            renew: sent.renew,
            waits: sent.waiting.as_ref().map(|waiting| waiting.unreachable),
            refused: sent
                .waiting
                .as_ref()
                .is_some_and(|waiting| waiting.refused.is_some()),
            account: sent.waits_for_account(),
            until: sent.waits_until(),
            own_wait: sent
                .waiting
                .as_ref()
                .is_some_and(|waiting| waiting.own_wait),
            counts_from: sent
                .waiting
                .as_ref()
                .and_then(|waiting| waiting.counts_from),
            model_list: sent.model_list,
            uncertain: sent.uncertain,
            repeat_after_lost: sent.repeat_after_lost,
            evidence: sent.evidence.clone(),
            never_seen: sent.listed.never_seen(),
            had_entry: sent.listed.had_entry(),
            withdrawal: None,
        })
    }

    pub fn withdrawing(sent: &Sent, edit: bool, record: &[u8]) -> Option<Self> {
        use base64::Engine;
        let mut saved = Self::of(sent)?;
        saved.withdrawal = Some(Withdrawal {
            edit,
            record: base64::engine::general_purpose::STANDARD.encode(record),
        });
        Some(saved)
    }

    pub fn withdrawal(&self, agent: &str) -> Option<(Sent, bool, Vec<u8>)> {
        use base64::Engine;
        let withdrawal = self.withdrawal.as_ref()?;
        let record = base64::engine::general_purpose::STANDARD
            .decode(&withdrawal.record)
            .ok()?;
        Some((self.restored(agent, ""), withdrawal.edit, record))
    }

    pub fn message_id(&self) -> &str {
        &self.id
    }

    pub fn is_quick_session(&self) -> bool {
        crate::wire::quick_chat::listed_computer(&self.chat).is_some()
    }

    pub fn files(&self) -> &[SavedFile] {
        &self.files
    }

    pub fn files_mut(&mut self) -> &mut [SavedFile] {
        &mut self.files
    }

    /// The message as it comes back for `agent`. One that was on its way
    /// when the app closed may have arrived, so it comes back as one whose
    /// answer was lost, for the reason `closed`, and goes again only on a
    /// press. One that waited waits again. One with a file whose bytes are
    /// gone can't go again as it was written: it stays as one that couldn't
    /// be sent, to edit or delete. Had it arrived all the same, its chat
    /// takes it off when it is read.
    fn restored(&self, agent: &str, closed: &str) -> Sent {
        let behind = self.replacement.as_ref().is_some_and(|r| r.after.is_some());
        let sending = !behind
            && (self.state == SendState::Sending
                || (self.replacement.is_some() && self.state == SendState::Unconfirmed));
        let missing: Vec<_> = self
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| file.is_missing())
            .map(|(at, file)| (at, file.sha256().unwrap_or_default().to_owned()))
            .collect();
        let whole = missing.is_empty();
        let state = if !whole && self.state == SendState::Unconfirmed {
            // Losing our local copy of a file says nothing about delivery.
            // Calling it Not sent would offer to create a second message.
            SendState::Unconfirmed
        } else if !whole {
            SendState::NotSent(files::Failure::Missing.words())
        } else if behind {
            SendState::Sending
        } else if sending {
            SendState::Unknown(closed.to_string())
        } else {
            self.state.clone()
        };
        let mut sent = Sent {
            id: self.id.clone(),
            agent: agent.to_string(),
            harness: self.chat.0.clone(),
            session: self.chat.1.clone(),
            computer: self.computer.clone(),
            binding: None,
            runner: self.runner.clone(),
            attachment_model: self.attachment_model.clone(),
            readable: Readable::default(),
            text: self.text.clone(),
            uploads: if whole && self.uploads.len() == self.files.len() {
                self.uploads.clone()
            } else {
                vec![Upload::NotDone; self.files.len()]
            },
            files: self.files.iter().map(SavedFile::staged).collect(),
            missing,
            steer: self.steer,
            into_turn: self.into_turn,
            at: self.at,
            state,
            refusal: None,
            evidence: self.evidence.clone(),
            not_before: self.not_before.filter(|_| whole),
            renew: whole && self.renew,
            promote: Promote::Not,
            ready: false,
            attempted: None,
            movement: None,
            waiting: None,
            model_list: self.model_list,
            uncertain: self.uncertain || sending,
            repeat_after_lost: self.repeat_after_lost,
            resuming: None,
            listed: Listed::restored(self.never_seen && !sending, self.had_entry),
            replacement: self.replacement.clone(),
            earlier_ids: Vec::new(),
            pressed: None,
        };
        if let Some(unreachable) = self.waits
            && let SendState::TryLater(reason) = &sent.state
            && !sent.renew
            && !sent.session.is_empty()
        {
            sent.waiting = Some(Waiting::restored(
                unreachable,
                self.refused.then(|| reason.clone()),
                self.account,
                self.until,
                self.own_wait,
                self.counts_from,
            ));
        }
        sent
    }
}

impl Outbox {
    /// Every Alfonso's messages that Occipital hasn't taken, by the
    /// Alfonso's id, as the drafts file keeps them; none for an Alfonso
    /// with none.
    pub fn kept(&self) -> BTreeMap<String, Vec<SavedMessage>> {
        let mut kept: BTreeMap<String, Vec<SavedMessage>> = BTreeMap::new();
        for sent in &self.sent {
            if let Some(saved) = SavedMessage::of(sent) {
                kept.entry(sent.agent.clone()).or_default().push(saved);
            }
        }
        kept
    }

    /// Takes back `agent`'s messages from the drafts file at the app's
    /// start, after any that a move deferred, in the order they were sent.
    /// One already held is left as it is.
    pub fn restore_kept(&mut self, agent: &str, saved: &[SavedMessage], closed: &str) {
        for message in saved {
            if self.sent.iter().any(|sent| sent.id == message.id) {
                continue;
            }
            self.sent.push(message.restored(agent, closed));
        }
    }
}
