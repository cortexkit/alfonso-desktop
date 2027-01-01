//! Messages the person sends to an Alfonso through Occipital.
//!
//! The host takes a message into the session's inbox and answers at once;
//! the Alfonso reads it when its harness next delivers, and the message then
//! appears in the transcript like any other. Until it does, the transcript
//! shows it from here, with how far it got. Each message carries a
//! `clientMessageId` kept for every attempt, which the host uses to take a
//! repeat once, so trying again after an unclear outcome never sends it
//! twice. An Occipital move hold defers the authorized send; other failures
//! leave the decision to try again to the person.
//!
//! How a send ends decides what the message says: the host refusing it means
//! it was not taken; the request never leaving this computer means it was
//! not sent; a request that left but got no answer may or may not have
//! arrived, and the message says so rather than claim either.
//!

use crate::clock::Zone;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;
use service_answers::cost_was_declined;
use subc_client_rs::CallError;

use super::conn::{Conn, Write};
use super::transcript::{
    FOLDER_GONE, Key, MODEL_LIST_WITHDRAWN, ModelGone, ModelList, NOT_BACKED_UP, QueuedSend,
    RUN_PAUSED, Readable, Restoring, VAULT_UNAVAILABLE, computer_label, folder_gone,
    not_backed_up_words, paused_words,
};
use super::upload::{self, Started, Uploaded};
use super::{Op, call_options};
use crate::attachments::Staged;

mod replacement;
mod standing;
pub use replacement::Replacement;
pub mod withdrawal;
pub use standing::{
    Behind, Choice, Computers, Standing, Tone, offers_doctor, offers_send_now, standing,
    standing_behind,
};
pub mod refusal;
pub mod size;
pub use refusal::Refusal;
mod moving;
pub use moving::{MoveDestination, MoveReaders, MovingSends};
#[cfg(test)]
mod cost_declined_tests;
#[cfg(test)]
mod folder_gone_tests;
#[cfg(test)]
mod give_up_tests;
#[cfg(test)]
mod model_gone_tests;
#[cfg(test)]
mod model_list_tests;
#[cfg(test)]
mod needs_program_tests;
mod waiting;
pub use waiting::{CHAT_CHANGED_SINCE, ForNow, GIVE_UP_AFTER, MOVED_SINCE, Retries};
mod kept;
pub use kept::{SavedFile, SavedMessage, is_sha256};
mod placing;
pub use placing::Resume;
mod list;
use list::Listed;
pub use list::{Arrived, Home, QuotaRetry, Settled};

/// A message sent from this app, until the transcript holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct Sent {
    /// Its `clientMessageId`, the same on every attempt.
    pub id: String,
    pub agent: String,
    /// The session it went to, by harness and id.
    pub harness: String,
    pub session: String,
    /// The pairing fingerprint of the last attempt, or none for this computer.
    pub computer: Option<String>,
    /// Binding that authorized the next dispatch; reconnecting the same
    /// pairing does not change the message's computer or id. A message that
    /// waits takes the number of its computer's present link before the app
    /// sends it again ([`Outbox::resend_over`]).
    pub binding: Option<u64>,
    /// The runner held for that session when this app sent the message.
    runner: Option<String>,
    /// The model's display name at send time, for when the host refuses the
    /// message because its files are too large together.
    attachment_model: Option<String>,
    pub readable: Readable,
    pub text: String,
    /// The files it carries, in the order the person added them.
    pub files: Vec<Staged>,
    /// Those of [`Self::files`] whose bytes the drafts file no longer had
    /// when the app started, each by its place and its bytes' SHA-256.
    missing: Vec<(usize, String)>,
    /// How far each file's upload got, kept across tries so an uploaded file
    /// is not sent again.
    uploads: Vec<Upload>,
    /// Whether it goes into the turn running when it was sent, at the
    /// turn's next step, rather than waiting for the turn to end. Kept for
    /// every attempt: Occipital refuses a retry under the same id with
    /// another mode.
    pub steer: bool,
    /// It was steered into a turn that was running when it was sent, so it
    /// joins that turn rather than starting one: false for a steer sent to
    /// an idle Alfonso, which starts its own.
    pub into_turn: bool,
    /// When the person sent it.
    pub at: i64,
    /// When they last pressed Send again on it, which asks for it to go as
    /// much as writing it did. `at` stays the time it shows.
    pressed: Option<i64>,
    pub state: SendState,
    /// The wire details of a final refusal, for the doctor rather than the chat.
    refusal: Option<Box<Refusal>>,
    /// An account reset or causes that explain a refusal without changing it.
    evidence: Option<refusal::Evidence>,
    /// When Try again may send it again, in milliseconds since the epoch,
    /// after a temporary refusal from the runner.
    /// The app never sends it again by itself: the person does, from then.
    pub not_before: Option<i64>,
    /// Its host took it, and the runner then turned it away when its turn
    /// came ([`Outbox::apply_queue_entry`]). That send is over for good, and a
    /// repeat under its id would be answered with the same ending, so Try
    /// again sends the words as a new message under a new id.
    renew: bool,
    /// How far "Send now" got, which moves the message, still waiting for
    /// the running turn to end, into that turn.
    pub promote: Promote,
    /// The press (and its optional wake) is ready to go, in outbox order.
    ready: bool,
    /// The readers when the last try began, for changes while it was on the wire.
    attempted: Option<MoveReaders>,
    movement: Option<moving::Wait>,
    /// Set while Occipital couldn't take it for now, through every try the
    /// app makes by itself under its first id, until one settles it.
    waiting: Option<waiting::Waiting>,
    /// The last try, or the send its host took, ended because the list of AI
    /// models couldn't be used, and what was wrong with the list.
    model_list: Option<ModelList>,
    /// An earlier try may have arrived. A later try that fails can't prove
    /// it didn't, so the message still reads as one that may have arrived.
    uncertain: bool,
    /// The chat did not recognise an unanswered send. Even then a repeat
    /// needs the original ID to still be within the service's memory.
    repeat_after_lost: bool,
    /// Set while a press on Send again makes again a placement Occipital
    /// refused because the computer couldn't write in the chat's project
    /// folder ([`Outbox::resume_placement`]): the words the message showed
    /// before the press, shown again if the attempt never leaves. Never
    /// saved: a message on its way when the app closed comes back as one
    /// that may have arrived.
    resuming: Option<String>,
    /// What was learned of it from the chat's list.
    listed: Listed,
    /// A retry on a chosen model can never become an ordinary enqueue.
    replacement: Option<Box<Replacement>>,
    /// The ids it went under before, from when the model couldn't take its files
    /// and the app sent it again with them named by their paths ([`deliver`]).
    earlier_ids: Vec<String>,
}

/// How far "Send now" got for a message waiting behind the running turn.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Promote {
    /// Not pressed, or pressed and answered in a way that leaves the message
    /// waiting and offers the press again.
    #[default]
    Not,
    /// On its way to the runner under the press's `clientRequestId`.
    Moving(String),
    /// The runner answered; nothing more to press.
    Done(Promoted),
    /// It failed. A press that may have reached the runner keeps its id, so
    /// the next press sends the same request and gets the runner's first
    /// answer; `again` says whether another press is offered at all.
    Failed {
        reason: String,
        request: Option<String>,
        again: bool,
    },
}

/// What the runner did with "Send now", as Occipital passes it on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Promoted {
    /// Still waiting with a turn running: it joins that turn at its next
    /// step, or runs as the next turn if this one ends first.
    Promoted,
    /// The turn ended first: the message already started or joined a turn.
    Delivered,
    /// No turn is running to join; it runs when the next one starts.
    NoActiveRun,
    /// The runner has no such message waiting.
    NotQueued,
}

impl Sent {
    /// Whether this message goes, or went, under `id`.
    fn went_as(&self, id: &str) -> bool {
        self.id == id || self.earlier_ids.iter().any(|earlier| earlier == id)
    }

    /// It goes on as `new`, a new message to Occipital.
    fn renamed(&mut self, new: String) {
        log_line!(
            "message {} goes again as {new}, naming its files by path",
            self.id
        );
        self.earlier_ids.push(std::mem::replace(&mut self.id, new));
        self.listed = Listed::default();
        self.repeat_after_lost = false;
        self.evidence = None;
    }

    fn late_repeat(&self, now: i64) -> bool {
        // The shared outbox leaves an hour for clock differences in the
        // service's 48-hour ID retention. The original send time is a lower
        // bound on when the computer could first have seen this ID.
        const REPEAT_FOR_MS: i64 = 47 * 60 * 60 * 1_000;
        (self.uncertain || self.repeat_after_lost) && now >= self.at.saturating_add(REPEAT_FOR_MS)
    }

    pub fn to_computer(mut self, computer: Option<&str>, binding: Option<u64>) -> Self {
        self.computer = computer.map(str::to_owned);
        self.binding = binding;
        self
    }

    /// Whether sending it again makes a new message of it, under an id of its
    /// own, because the first one is over for good.
    pub fn goes_as_new(&self) -> bool {
        // Occipital checks the move hold before storing any receipt. Keep the
        // id across the hold so an earlier unanswered try cannot arrive twice.
        !matches!(self.state, SendState::Moving | SendState::DeferredByMove)
            && (self.renew
                || matches!(
                    self.state,
                    SendState::RunnerUnavailable
                        | SendState::NeedsProgram(_)
                        | SendState::ModelGone(_)
                        | SendState::CostDeclined
                ))
    }

    pub fn can_retry_at(&self, computer: Option<&str>, key: &Key) -> bool {
        (self.replacement.is_none()
            && matches!(self.state, SendState::NotSent(_) | SendState::Moving))
            || (self.computer.as_deref() == computer
                && (&self.harness, &self.session) == (&key.0, &key.1))
    }

    pub fn runner(&self) -> Option<&str> {
        self.runner.as_deref()
    }

    /// Keeps the already known host, without changing what is sent.
    pub fn with_runner(mut self, runner: Option<&str>) -> Self {
        self.runner = runner.map(str::to_owned);
        self
    }

    pub fn with_attachment_model(mut self, name: Option<String>) -> Self {
        self.attachment_model = name;
        self
    }

    /// The SHA-256 of the file at `at` when its bytes are gone. A message
    /// that carries such a file never goes out: its words would arrive
    /// without it.
    pub fn missing(&self, at: usize) -> Option<&str> {
        let mut missing = self.missing.iter();
        missing.find_map(|(place, sha256)| (*place == at).then_some(sha256.as_str()))
    }

    pub fn refusal(&self) -> Option<&Refusal> {
        self.refusal.as_deref()
    }

    fn cached_account(&self) -> Option<&str> {
        self.evidence.as_ref()?.cached_account.as_deref()
    }

    /// What can be ruled out even before any upload names are known.
    pub fn text_too_long(&self, max: u64) -> Option<size::TooLong> {
        size::preview(
            (&self.harness, &self.session),
            &self.id,
            self.steer,
            self.text.len() as u64,
            max,
            || size::escaped_bytes(&self.text),
        )
    }

    /// Whether Try again must still wait for the model's accounts to free
    /// up ([`Sent::not_before`]).
    pub fn waiting(&self, clock: impl FnOnce() -> i64) -> bool {
        self.not_before.is_some_and(|at| clock() < at)
    }

    pub fn quota_refused(&self) -> bool {
        self.listed.quota_refused()
    }
}

#[cfg(any(test, feature = "test-support"))]
impl Sent {
    /// Where each file's upload will resume if the person tries this send again.
    pub fn uploads_for_test(&self) -> &[Upload] {
        &self.uploads
    }

    /// The same message, its files' uploads standing as `uploads`.
    pub fn with_uploads_for_test(mut self, uploads: Vec<Upload>) -> Self {
        self.uploads = uploads;
        self
    }

    /// Plays a recorded reply through the decoder for the operation that went out.
    pub fn recorded_delivery(&self, result: Result<Vec<u8>, CallError>) -> Delivery {
        if self.replacement.is_some() {
            return Replacement::delivery(self, Replacement::answer(self, result));
        }
        if let Err(CallError::Module(error)) = &result {
            let (_, params) = params(self, &self.id, &self.uploads);
            if let Some(over) = size::TooLong::refused(error, size::body(&params).len() as u64) {
                return too_long(over, self.uploads.clone(), self.id.clone());
            }
        }
        delivered(result, self, self.at, self.uploads.clone(), self.id.clone())
    }

    /// A test message with `text` and `state`, to a made-up agent and
    /// session.
    pub fn for_test(text: &str, state: SendState) -> Self {
        let id = "client-1".to_string();
        Self {
            binding: None,
            computer: None,
            id,
            agent: "a".into(),
            harness: "opencode".into(),
            session: "ses_a".into(),
            runner: None,
            attachment_model: None,
            readable: Readable::Ready,
            text: text.into(),
            files: Vec::new(),
            uploads: Vec::new(),
            steer: false,
            into_turn: false,
            at: 0,
            state,
            refusal: None,
            evidence: None,
            not_before: None,
            renew: false,
            promote: Promote::Not,
            ready: false,
            attempted: None,
            movement: None,
            waiting: None,
            model_list: None,
            uncertain: false,
            repeat_after_lost: false,
            missing: Vec::new(),
            resuming: None,
            listed: Listed::default(),
            replacement: None,
            earlier_ids: Vec::new(),
            pressed: None,
        }
    }
}

/// How far a file's upload to the session's host got.
#[derive(Clone, Debug, PartialEq, Eq, Default, Deserialize, serde::Serialize)]
pub enum Upload {
    /// Not begun, or begun and not finished: the begun upload, if any, is
    /// resumed on the next try.
    #[default]
    NotDone,
    Begun(Started),
    /// Uploaded: an ask's attachment id, or a chat file's project path.
    Done(String),
    /// Held by Occipital for the model's prompt: the message names
    /// `attachment` in a `file` part; `upload` is what places it in the
    /// project instead; `media_only` says whether the session's runner takes
    /// a message of files with no text, when known. `checks_folder_until`
    /// and `refused` as in [`Started`].
    Held {
        attachment: String,
        upload: String,
        media_only: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        checks_folder_until: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        refused: Option<upload::Refused>,
    },
}

impl Upload {
    /// The placement of this upload Occipital refused for good, if any.
    pub fn refused(&self) -> Option<&upload::Refused> {
        match self {
            Self::Begun(started) => started.refused.as_ref(),
            Self::Held { refused, .. } => refused.as_ref(),
            Self::NotDone | Self::Done(_) => None,
        }
    }

    fn refused_mut(&mut self) -> Option<&mut Option<upload::Refused>> {
        match self {
            Self::Begun(started) => Some(&mut started.refused),
            Self::Held { refused, .. } => Some(refused),
            Self::NotDone | Self::Done(_) => None,
        }
    }

    /// When Occipital lets this upload go, for one whose later placements
    /// check the folder again; none for any other.
    fn checks_folder_until(&self) -> Option<i64> {
        match self {
            Self::Begun(started) => started.checks_folder_until,
            Self::Held {
                checks_folder_until,
                ..
            } => *checks_folder_until,
            Self::NotDone | Self::Done(_) => None,
        }
    }
}

/// How a send ended: what the message says, how far each file's upload got,
/// and the `clientMessageId` it last went under. That is a new one when the
/// host refused the message for a file the model can't take and the app sent
/// it again naming that file by its path; nothing of the refused attempt was
/// written, so the new id can't make it arrive twice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    pub state: SendState,
    pub refusal: Option<Box<Refusal>>,
    pub uploads: Vec<Upload>,
    pub id: String,
    /// How long Try again waits after a temporary refusal ([`account_wait`]).
    pub wait: Option<Duration>,
    /// The host refused it for good under this id (`terminal`): the runner
    /// proved it never reached the agent's host, and a repeat under the same
    /// id would be refused the same way, so Try again sends a new message.
    pub renew: bool,
    /// Occipital named another computer as the holder of this chat.
    pub holder_changed: bool,
    /// For a message Occipital couldn't take for now
    /// ([`SendState::TryLater`]): Occipital or this computer couldn't be
    /// reached, rather than being busy, starting or restarting.
    pub unreachable: bool,
    /// Occipital, or the runner through it, refused the message for a
    /// reason that can pass by itself. None for any other ending, and when
    /// the message never reached Occipital.
    pub for_now: Option<ForNow>,
}

/// How far a message got. The drafts file keeps it, by these names, for a
/// message Occipital hasn't taken ([`SavedMessage`]).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendState {
    Sending,
    /// Occipital keeps a message a restarting runner couldn't take, and
    /// sends it itself. The app must not send it again while it waits.
    Held,
    /// The host took it into the session's inbox.
    Taken,
    /// Occipital gave up before the runner took it.
    RunnerUnavailable,
    /// A direct final refusal proves that the required check failed before
    /// acceptance. Only the person may retry, under the same id.
    CheckFailed,
    /// The runner refused it because the program the chat runs in isn't
    /// installed there, or doesn't work ([`NeedsProgram`]). It can go once
    /// the program is ready, as a new message, and only the person sends it.
    NeedsProgram(NeedsProgram),
    /// The runner refused it, or ended it when its turn came, because the
    /// Fonso's model can't answer any more. It can go once another model is
    /// chosen or a key is back, as a new message, and only the person sends it.
    ModelGone(ModelGone),
    /// The host refused it, or it never left this computer, and why.
    NotSent(String),
    /// The person declined the cost of this request. A new press makes a new
    /// message, so accepting its cost requires a new answer.
    CostDeclined,
    /// The runner or Occipital refused the message for a reason that can
    /// pass on its own, or it never left because Occipital couldn't be
    /// reached for now. Unless the send is over for good under its id, the
    /// app sends it again by itself under that id, for [`GIVE_UP_AFTER`]
    /// when it was refused; after that only the person sends it again.
    TryLater(String),
    /// Nothing was sent: the attachments exceeded a count or size limit.
    /// The composer restores the draft so the person can edit it before sending.
    TooManyFiles(String),
    /// The request body did not fit. Only editing can make it sendable.
    TooLong(size::TooLong),
    /// It left, but the app cannot tell whether the host took it, and why: no
    /// answer came back, or one this app could not read. It may have arrived.
    Unknown(String),
    /// The agent's host refused it for good, with the reason in the phone's
    /// words when the runner named a cause it knows; or this computer
    /// refused it with a code the app doesn't know ([`unknown_refusal`]).
    /// Sending the same words and files again is taken to be refused the
    /// same way, so it offers no Try again: the person edits it in the
    /// message box, or deletes it.
    HostRefused(Option<String>),
    /// The chat is moving, but no earlier press has a send waiting to go.
    /// Sending again requires another press.
    Moving,
    /// Occipital refused the send while the chat was moving, or the person
    /// pressed Send while an earlier message was waiting. That press lets
    /// the app carry out the send when the chat can take it.
    DeferredByMove,
    /// Nothing was sent: the Alfonso now lives on another computer, and this
    /// computer's Occipital or runner let its chat go. The same message can
    /// never be taken here, so it offers no Try again; its words stay on
    /// the bubble until the person puts it away.
    Elsewhere,
    /// The chat is archived. Keep the person's unsent words, with no retry.
    Archived,
    /// Nothing was sent: the chat's owner released it, so it takes no new
    /// message and is deleted, at this time in Unix milliseconds when the
    /// runner names one. The same message can never be taken, and one sent
    /// after the deletion would start an empty chat under the old name, so
    /// it offers no Try again; the person edits it or deletes it.
    Released(Option<i64>),
    /// The host took it and its runner handed it on, but can't confirm it
    /// ran (the reader lists it `unknown`). Nothing sends it again, not even
    /// Try again: the agent may already have it, so a repeat could run it
    /// twice.
    Unconfirmed,
}

/// What is wrong with the program a refused message's chat runs in.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, Deserialize)]
pub struct NeedsProgram {
    /// Older drafts only knew whether a copy was installed or broken.
    #[serde(default)]
    pub switched_off: bool,
    /// It is there and doesn't work, rather than not being installed.
    pub broken: bool,
    /// The runner's own sentence about it, if it gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl NeedsProgram {
    fn queued(entry: &QueuedSend) -> Option<Self> {
        if entry.program_switched_off() {
            return Some(Self {
                switched_off: true,
                broken: true,
                reason: None,
            });
        }
        Self::of(entry.runner_code.as_deref(), entry.cause.as_deref(), None)
    }

    /// What a refusal under the runner's `code` says about the program, or
    /// none for a refusal about anything else.
    fn of(code: Option<&str>, cause: Option<&str>, reason: Option<&str>) -> Option<Self> {
        let broken = match code? {
            "harness_not_installed" => false,
            "harness_broken" => true,
            _ => return None,
        };
        let reason = reason
            .map(str::trim)
            .filter(|reason| !reason.is_empty())
            .map(str::to_owned);
        let switched_off = broken && cause == Some("switched_off");
        Some(Self {
            broken,
            switched_off,
            reason,
        })
    }
}

/// The messages sent from this app that the transcript does not hold yet.
#[derive(Default)]
pub struct Outbox {
    pub sent: Vec<Sent>,
    /// Messages the person took back to edit: no longer shown as sent,
    /// waiting for the Alfonso's message box to take their words and files.
    pub editing: Vec<Sent>,
}

impl Outbox {
    /// The messages sent to `agent`, oldest first.
    pub fn for_agent<'a>(&'a self, agent: &'a str) -> impl Iterator<Item = &'a Sent> + 'a {
        self.sent.iter().filter(move |sent| sent.agent == agent)
    }

    /// Stops showing the messages `ids` names.
    pub fn drop_ids(&mut self, ids: &[String]) {
        self.sent.retain(|sent| !ids.contains(&sent.id));
    }

    /// The message that went out under `id`, whatever id it goes under now.
    /// Whoever keeps a message's id while its answer is awaited asks here:
    /// one send can go out a second time under another id.
    pub fn sent_as(&self, id: &str) -> Option<&Sent> {
        self.sent.iter().find(|sent| sent.went_as(id))
    }

    /// Message `id`, as it stands.
    pub fn get(&self, id: &str) -> Option<Sent> {
        self.sent.iter().find(|sent| sent.id == id).cloned()
    }

    /// Marks message `id` to be sent again, with the same `clientMessageId`,
    /// so its host takes it at most once. Returns the id it goes under, when
    /// it was marked: only a message that went to a session and was not
    /// taken is. Sending again is the person's new try, so it may be sent on
    /// as many times as the first.
    ///
    /// A message that ended undelivered after its host took it
    /// ([`Outbox::apply_queue_entry`]) goes as a new message instead: under a new
    /// id, with its files uploaded again, since the ended send can't take
    /// it. Nothing of that send reached the chat, so this can't repeat it.
    pub fn retry(&mut self, id: &str) -> Option<String> {
        let sent = self
            .sent
            .iter_mut()
            .find(|sent| sent.id == id && !sent.session.is_empty())?;
        let retried = sent.cached_account().is_none()
            && !sent.is_listed_retry()
            && !(sent.replacement.is_some() && sent.goes_as_new())
            && !sent.waiting(now_ms)
            && sent.missing.is_empty()
            && matches!(
                sent.state,
                SendState::NotSent(_)
                    | SendState::CostDeclined
                    | SendState::TryLater(_)
                    | SendState::Unknown(_)
                    | SendState::Moving
                    | SendState::DeferredByMove
                    | SendState::RunnerUnavailable
                    | SendState::CheckFailed
                    | SendState::NeedsProgram(_)
                    | SendState::ModelGone(_)
            );
        if !retried {
            return None;
        }
        sent.not_before = None;
        // A try other than the press that picks up a refused placement
        // starts that placement afresh, so the refusal no longer stands.
        sent.forget_refused_placement();
        let renew = sent.goes_as_new();
        sent.state = SendState::Sending;
        if renew {
            sent.renew = false;
            sent.id = new_id();
            sent.earlier_ids.clear();
            sent.listed = Listed::default();
            sent.repeat_after_lost = false;
            sent.evidence = None;
            sent.at = now_ms();
            sent.uploads = vec![Upload::NotDone; sent.files.len()];
            log_line!("message {id} goes again as {}, a new message", sent.id);
        }
        Some(sent.id.clone())
    }

    pub fn retry_at(
        &mut self,
        id: &str,
        computer: Option<&str>,
        binding: Option<u64>,
        key: &Key,
        runner: Option<&str>,
    ) -> Option<String> {
        if !self
            .sent
            .iter()
            .find(|sent| sent.id == id)?
            .can_retry_at(computer, key)
        {
            return None;
        }
        let retry = self.retry(id)?;
        let sent = self.sent.iter_mut().find(|sent| sent.id == retry)?;
        if sent.computer.as_deref() != computer
            || (&sent.harness, &sent.session) != (&key.0, &key.1)
        {
            (sent.harness, sent.session) = key.clone();
            sent.computer = computer.map(str::to_owned);
            sent.runner = runner.map(str::to_owned);
            sent.uploads.fill(Upload::NotDone);
        }
        sent.binding = binding;
        sent.pressed = Some(now_ms());
        Some(retry)
    }

    /// Applies evidence from the reader about a send. Returns a delay until
    /// Try again becomes available, if the runner ended it with a wait. After a
    /// wait on the model's accounts that is the end of the wait the runner named,
    /// counted from when the send ended, and never sooner than
    /// [`ACCOUNT_WAIT_FLOOR`] after it.
    pub fn apply_queue_entry(
        &mut self,
        id: &str,
        entry: &QueuedSend,
        now: i64,
    ) -> Option<Duration> {
        let sent = self.sent.iter_mut().find(|sent| sent.id == id)?;
        if entry.client_message_id != id || !queue_entry_changes(&sent.state, entry) {
            return None;
        }
        if entry.held() {
            sent.state = SendState::Held;
        } else if entry.runner_queued() {
            sent.state = SendState::Taken;
        } else {
            return end_queued(sent, entry, now);
        }
        None
    }

    /// Starts "Send now" on message `id`, returning the `clientRequestId`
    /// it goes under: the one a press kept after its answer was lost, so the
    /// runner gives its first answer again, or a new one. `None` when it is
    /// already on its way, the message is gone, or the runner hasn't taken it.
    pub fn begin_promote(&mut self, id: &str) -> Option<String> {
        let sent = self.sent.iter_mut().find(|sent| sent.id == id)?;
        if sent.state == SendState::Held || sent.replacement.is_some() {
            return None;
        }
        let request = match &sent.promote {
            Promote::Moving(_) | Promote::Done(_) => return None,
            Promote::Failed { again: false, .. } => return None,
            Promote::Failed {
                request: Some(kept),
                ..
            } => kept.clone(),
            Promote::Not | Promote::Failed { .. } => new_id(),
        };
        sent.promote = Promote::Moving(request.clone());
        Some(request)
    }

    /// Records how "Send now" on message `id` ended.
    pub fn promoted(&mut self, id: &str, result: Result<Promoted, PromoteFailed>) {
        let Some(sent) = self.sent.iter_mut().find(|sent| sent.id == id) else {
            return;
        };
        let Promote::Moving(request) = &sent.promote else {
            return;
        };
        sent.promote = match result {
            Ok(done) => Promote::Done(done),
            Err(failed) => Promote::Failed {
                reason: failed.reason,
                request: failed.maybe_sent.then(|| request.clone()),
                again: failed.again,
            },
        };
    }

    /// Stops showing message `id`.
    pub fn discard(&mut self, id: &str) {
        self.stop_replacements(id);
        self.sent.retain(|sent| sent.id != id);
    }

    /// Takes message `id` back to edit: it stops showing as sent and waits
    /// in [`Outbox::editing`] for its Alfonso's message box. Sends nothing.
    pub fn edit(&mut self, id: &str) {
        self.stop_replacements(id);
        if let Some(at) = self.sent.iter().position(|sent| sent.id == id) {
            let mut sent = self.sent.remove(at);
            sent.refusal = None;
            self.editing.push(sent);
        }
    }

    /// The messages taken back to edit for `agent`, oldest first, which
    /// [`Outbox::editing`] then no longer holds.
    pub fn take_editing(&mut self, agent: &str) -> Vec<Sent> {
        let (taken, kept) = std::mem::take(&mut self.editing)
            .into_iter()
            .partition(|sent| sent.agent == agent);
        self.editing = kept;
        taken
    }

    /// Sets how far message `id` got.
    pub fn set_state(&mut self, id: &str, state: SendState) {
        if let Some(index) = self.sent.iter().position(|sent| sent.id == id) {
            let sent = &mut self.sent[index];
            sent.refusal = None;
            sent.state = state;
            sent.attempted = None;
            sent.ready = false;
            sent.movement = None;
            sent.waiting = None;
            sent.resuming = None;
            sent.forget_refused_placement();
        }
    }

    /// Message `id` couldn't leave because there is no link to Occipital
    /// now, for `reason`: it waits for the link and goes again by itself
    /// under its id. A send a move deferred keeps its own rules and ends
    /// as not sent, and a press on Send again that picks up a refused
    /// placement is taken back: nothing places that file by itself.
    pub fn unreached(&mut self, id: &str, reason: String) {
        if self.abort_resume(id) {
            return;
        }
        let Some(sent) = self.sent.iter().find(|sent| sent.id == id) else {
            return;
        };
        if sent.replacement.is_some() {
            self.set_state(id, SendState::Unknown(reason));
            return;
        }
        if sent.movement.is_some() {
            self.set_state(id, SendState::NotSent(reason));
            return;
        }
        let delivery = Delivery {
            state: SendState::TryLater(reason),
            refusal: None,
            uploads: sent.uploads.clone(),
            id: id.to_string(),
            wait: None,
            renew: sent.renew,
            holder_changed: false,
            unreachable: true,
            for_now: None,
        };
        self.apply_delivery(id, delivery);
    }

    /// Message `id` leaves again as a new message, `new`, because its model
    /// couldn't take its files, which `uploads` now name by their paths.
    pub fn goes_again_as(&mut self, id: &str, new: String, uploads: Vec<Upload>) {
        if let Some(sent) = self.sent.iter_mut().find(|sent| sent.went_as(id)) {
            sent.renamed(new);
            sent.uploads = uploads;
        }
    }

    /// Applies how a send ended, including the upload progress a retry resumes.
    pub fn apply_delivery(&mut self, id: &str, delivery: Delivery) {
        self.apply_delivery_at(id, delivery, now_ms());
    }

    /// [`Self::apply_delivery`] for an answer that came at `now`, in Unix
    /// milliseconds.
    pub fn apply_delivery_at(&mut self, id: &str, delivery: Delivery, now: i64) {
        let Delivery {
            state,
            refusal,
            uploads,
            id: went_as,
            wait,
            renew,
            holder_changed,
            unreachable,
            for_now,
        } = delivery;
        if let SendState::NotSent(reason)
        | SendState::TryLater(reason)
        | SendState::Unknown(reason)
        | SendState::TooManyFiles(reason) = &state
        {
            log_line!("message {went_as}: {reason}");
        }
        if let SendState::HostRefused(_) = &state {
            log_line!("message {went_as}: the Fonso's host refused it for good");
        }
        let Some(index) = self.sent.iter().position(|sent| sent.went_as(id)) else {
            return;
        };
        let sent = &mut self.sent[index];
        if uploads.len() == sent.files.len() {
            sent.uploads = uploads;
        }
        if sent.replacement.is_some() && !sent.is_listed_retry() && state == SendState::Unconfirmed
        {
            // No retry is offered after a conflicting claim or a receipt
            // the service cannot prove, including after an app restart.
            sent.replacement = None;
        }
        if !sent.went_as(&went_as) {
            sent.renamed(went_as);
        }
        sent.state = if (sent.uncertain || sent.repeat_after_lost || sent.listed.had_entry())
            && state == SendState::CheckFailed
        {
            // This reply accounts for one attempt, not the lost one.
            SendState::Unconfirmed
        } else {
            state
        };
        sent.resuming = None;
        sent.listed.went_again();
        // A try that failed after one that may have arrived can't prove the
        // earlier one didn't, so the message still may have arrived.
        if sent.uncertain
            && let SendState::NotSent(reason) | SendState::TryLater(reason) = &sent.state
        {
            sent.state = SendState::Unknown(reason.clone());
        }
        sent.uncertain |= matches!(sent.state, SendState::Unknown(_));
        sent.evidence = refusal
            .as_deref()
            .and_then(|refusal| refusal.evidence.clone());
        sent.refusal = refusal.filter(|refusal| refusal.diagnostic());
        // A replay of an old refusal supplies no new time to send again.
        if sent.cached_account().is_none() {
            sent.not_before = wait.map(|wait| now + wait.as_millis() as i64);
        }
        sent.renew = renew;
        sent.model_list = for_now.as_ref().and_then(|refused| refused.model_list);
        self.finish_attempt(index, holder_changed);
        self.sent[index].wait_on(unreachable, wait, for_now, now);
        if self.sent[index].replacement.is_none()
            && !matches!(self.sent[index].state, SendState::Unconfirmed)
        {
            return;
        }
        match self.sent[index].state {
            SendState::Taken | SendState::Held => {
                self.accepted_replacement(id);
            }
            SendState::Unknown(_) => {}
            _ => self.stop_replacements(id),
        }
    }
}

fn queue_entry_changes(state: &SendState, entry: &QueuedSend) -> bool {
    match state {
        SendState::Held => entry.runner_queued() || entry.unsent() || entry.unconfirmed(),
        SendState::Taken => entry.held() || entry.unsent() || entry.unconfirmed(),
        // The reply may have been lost, but the reader proves the host took it.
        SendState::Unknown(_) => entry.held(),
        _ => false,
    }
}

fn end_queued(sent: &mut Sent, entry: &QueuedSend, now: i64) -> Option<Duration> {
    // This is a terminal observation of the replacement itself. A future
    // retry must name this message, never its predecessor.
    sent.replacement = None;
    sent.evidence = refusal::Evidence::queued(entry, sent);
    let id = &sent.id;
    if entry.unsent()
        && cost_was_declined(
            [entry.reason.as_deref(), entry.runner_code.as_deref()],
            entry.detail.as_ref(),
        )
    {
        sent.state = SendState::CostDeclined;
        sent.not_before = None;
        return None;
    }
    if [entry.runner_code.as_deref(), entry.reason.as_deref()].contains(&Some(CHECK_UNAVAILABLE)) {
        // A refused list entry can also come from a turn that started.
        sent.state = SendState::Unconfirmed;
        return None;
    }
    if entry.unconfirmed() {
        log_line!("message {id}: the runner handed it on but can't confirm it ran");
        sent.state = SendState::Unconfirmed;
        return None;
    }
    log_line!(
        "message {id}: the queued send ended without delivery: {} {} {}",
        entry.reason.as_deref().unwrap_or("-"),
        entry.runner_code.as_deref().unwrap_or("-"),
        entry.cause.as_deref().unwrap_or("-")
    );
    // The list names a cause by a word of its own, not in a sentence.
    if let Some(needs) = NeedsProgram::queued(entry) {
        sent.state = SendState::NeedsProgram(needs);
        sent.not_before = None;
        return None;
    }
    if let Some(gone) = entry.model_gone() {
        sent.state = SendState::ModelGone(gone);
        sent.not_before = None;
        return None;
    }
    match entry.reason.as_deref() {
        Some("runner_unavailable") => {
            sent.state = SendState::RunnerUnavailable;
            // The hold is over; its deadline doesn't delay a new message.
            sent.not_before = None;
            return None;
        }
        Some("host_refused") => {
            sent.state = SendState::HostRefused(host_refused_words(entry.cause.as_deref()));
            sent.refusal = Refusal::queued(entry, sent, now).map(Box::new);
            return None;
        }
        _ => {}
    }
    sent.renew = true;
    sent.model_list = entry.model_list();
    let waits = entry.model_list_withdrawn()
        || entry
            .runner_code
            .as_deref()
            .is_some_and(|code| ACCOUNT_WAITS.contains(&code));
    if !waits {
        sent.state = SendState::NotSent(unsent_words(entry));
        return None;
    }
    sent.state = SendState::TryLater(unsent_words(entry));
    let floor = ACCOUNT_WAIT_FLOOR.as_millis() as u64;
    let wait = entry.retry_after_ms.unwrap_or(floor).max(floor);
    let at = entry.ended_at_ms.unwrap_or(now) + wait as i64;
    sent.not_before = Some(at);
    (at > now).then(|| Duration::from_millis((at - now) as u64))
}

/// The sends that a recorded reply lists, bare or wrapped.
#[cfg(test)]
fn listed(raw: impl AsRef<[u8]>) -> Vec<QueuedSend> {
    let mut body: Value = serde_json::from_slice(raw.as_ref()).unwrap();
    if let Some(result) = body.get_mut("result") {
        body = result.take();
    }
    serde_json::from_value(body["queuedSends"].take()).expect("a list of sends")
}

/// A new id for a request a repeat must not repeat: a message's
/// `clientMessageId`, or a stop's `clientRequestId`. ASCII letters, digits and
/// hyphens, well within Prefrontal's limit of 1 to 64 letters, digits, hyphens
/// or underscores.
pub fn new_id() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    format!(
        "desktop-{:08x}-{:016x}-{:016x}",
        std::process::id(),
        nanos,
        COUNT.fetch_add(1, Ordering::Relaxed)
    )
}

/// A JSON-safe stand-in of the exact length of [`new_id`], so the box can
/// count the request without spending a message ID on each edit.
pub const ID_FOR_SIZE: &str = "desktop-00000000-0000000000000000-0000000000000000";

/// What the outbox has to know of the chat a message goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stands {
    pub readable: Readable,
    /// This app may put a message into the chat's turn.
    pub takes_steer: bool,
    pub in_turn: bool,
}

/// A message of `text` with `files` to `agent`'s session `key`, as the
/// person sends it at `now`, into a chat that stands like `chat`. None for one
/// that isn't known. With `steer` it goes into the turn running now, when the
/// session's host takes a steer ([`Stands::takes_steer`]); otherwise it waits for
/// the turn to end, as a queue does. Whether a turn runs is not checked here: the
/// app's view of that can lag, a steer starts a turn when none runs, and a send
/// made as a queue while a turn did run would wait for that turn to end.
pub fn new_sent(
    agent: &str,
    key: &Key,
    text: String,
    files: Vec<Staged>,
    now: i64,
    steer: bool,
    chat: Option<Stands>,
) -> Sent {
    let readable = chat.map_or(Readable::Unrecorded, |chat| chat.readable);
    let steer = steer && chat.is_some_and(|chat| chat.takes_steer);
    let into_turn = steer && chat.is_some_and(|chat| chat.in_turn);
    Sent {
        id: new_id(),
        agent: agent.to_string(),
        harness: key.0.clone(),
        session: key.1.clone(),
        computer: None,
        binding: None,
        runner: None,
        attachment_model: None,
        readable,
        text,
        uploads: vec![Upload::NotDone; files.len()],
        files,
        steer,
        into_turn,
        at: now,
        state: SendState::Sending,
        refusal: None,
        evidence: None,
        not_before: None,
        renew: false,
        promote: Promote::Not,
        ready: false,
        attempted: None,
        movement: None,
        waiting: None,
        model_list: None,
        uncertain: false,
        repeat_after_lost: false,
        missing: Vec::new(),
        resuming: None,
        listed: Listed::default(),
        replacement: None,
        earlier_ids: Vec::new(),
        pressed: None,
    }
}

/// `text` with `files`, shown as not sent, and why, for an Alfonso the app
/// cannot send to.
pub fn refused(agent: &str, text: String, files: Vec<Staged>, reason: &str, now: i64) -> Sent {
    Sent {
        id: new_id(),
        agent: agent.to_string(),
        harness: String::new(),
        session: String::new(),
        computer: None,
        binding: None,
        runner: None,
        attachment_model: None,
        readable: Readable::Unrecorded,
        text,
        uploads: vec![Upload::NotDone; files.len()],
        files,
        steer: false,
        into_turn: false,
        at: now,
        state: SendState::NotSent(reason.to_string()),
        refusal: None,
        evidence: None,
        not_before: None,
        renew: false,
        promote: Promote::Not,
        ready: false,
        attempted: None,
        movement: None,
        waiting: None,
        model_list: None,
        uncertain: false,
        repeat_after_lost: false,
        missing: Vec::new(),
        resuming: None,
        listed: Listed::default(),
        replacement: None,
        earlier_ids: Vec::new(),
        pressed: None,
    }
}

/// A `file` part naming `file` by the id its host holds it under.
fn file_part(file: &Staged, id: &str) -> Value {
    serde_json::json!({
        "type": "file",
        "mime": file.mime,
        "filename": file.name,
        "attachment_id": id,
    })
}

/// One send under `id`. A file held for the prompt is named in `parts`;
/// one placed in the project is named by its path in the text.
fn params(sent: &Sent, id: &str, uploads: &[Upload]) -> (Op, Value) {
    let files = || sent.files.iter().zip(uploads);
    let paths: Vec<String> = files()
        .filter_map(|(_, upload)| match upload {
            Upload::Done(path) => Some(path.clone()),
            _ => None,
        })
        .collect();
    // Without a mode Occipital queues the message for after the
    // turn, which is also how it starts a turn when none runs.
    let mut params = size::params(
        &sent.harness,
        &sent.session,
        id,
        &upload::text_naming(&sent.text, &paths),
        sent.steer,
    );
    let parts: Vec<Value> = files()
        .filter_map(|(file, upload)| match upload {
            Upload::Held { attachment, .. } => Some(file_part(file, attachment)),
            _ => None,
        })
        .collect();
    if !parts.is_empty() {
        params["parts"] = parts.into();
    }
    (Op::OccipitalSendMessage, params)
}

/// How long ago, in milliseconds, the person asked for a message that couldn't
/// go right away. A Fonso they put to sleep after that isn't woken by it. One
/// that goes at once says nothing, and neither does one that would become too
/// long by it.
fn name_the_wait(params: &mut Value, sent: &Sent, now: i64, max: u64) {
    let waited = now - sent.pressed.unwrap_or(sent.at);
    if waited < AT_ONCE_MS {
        return;
    }
    params["ageMs"] = waited.into();
    if size::body(params).len() as u64 > max {
        params
            .as_object_mut()
            .expect("a send's fields")
            .remove("ageMs");
    }
}

/// A message on its way for less than this went right away.
const AT_ONCE_MS: i64 = 2_000;

#[derive(Deserialize)]
struct Receipt {
    ok: bool,
    /// Older accepted receipts omit this: the runner already took the send.
    #[serde(default)]
    held: bool,
    /// Why a send the host answered without taking was refused, such as
    /// `not_delivered`. A receipt that took the send has none.
    #[serde(default)]
    code: Option<String>,
    /// Older receipts and ordinary successes omit the runner's code.
    #[serde(default, rename = "runnerCode")]
    runner_code: Option<String>,
    /// The runner's reason under `code`, an open set: `handover_failed`
    /// and `withdrawn` are named. Only some refusals carry one.
    #[serde(default)]
    reason: Option<String>,
    /// Facts about why a repeated request ended, such as a declined cost.
    detail: Option<Value>,
    /// The same id can never succeed, so a retry must be a new message.
    /// Absent on every other receipt, which means it may.
    #[serde(default)]
    terminal: bool,
    /// A receipt usually gives no time; in that case use when it arrived.
    #[serde(default, rename = "endedAtMs")]
    ended_at_ms: Option<i64>,
}

/// Whether `result` is a receipt refusing the send for good under its id
/// ([`Delivery::renew`]).
fn final_refusal(result: &Result<Vec<u8>, CallError>) -> bool {
    matches!(result, Ok(bytes) if super::decode::<Receipt>(bytes)
        .is_ok_and(|receipt| !receipt.ok && receipt.terminal))
}

/// What a send's outcome means for the message.
#[cfg(any(test, feature = "test-support"))]
pub fn outcome(result: Result<Vec<u8>, CallError>) -> SendState {
    send_outcome(result, None, |_| ())
}

fn send_outcome(
    result: Result<Vec<u8>, CallError>,
    attachment_model: Option<&str>,
    record: impl FnOnce(refusal::Reply<'_>),
) -> SendState {
    let who = Op::OccipitalSendMessage.module();
    match result {
        Ok(bytes) => match super::decode::<Receipt>(&bytes) {
            Ok(Receipt {
                ok: true,
                held: true,
                ..
            }) => SendState::Held,
            Ok(Receipt { ok: true, .. }) => SendState::Taken,
            Ok(receipt)
                if receipt.code.as_deref() == Some("not_delivered")
                    && cost_was_declined(
                        [receipt.reason.as_deref(), receipt.runner_code.as_deref()],
                        receipt.detail.as_ref(),
                    ) =>
            {
                SendState::CostDeclined
            }
            // A turn that failed after it started can also be reported as
            // not_delivered. Terminal ends the id, not the uncertainty.
            Ok(receipt)
                if [receipt.runner_code.as_deref(), receipt.reason.as_deref()]
                    .contains(&Some(CHECK_UNAVAILABLE)) =>
            {
                SendState::Unconfirmed
            }
            // The runner proved it never reached the agent's host: nothing
            // of it ran.
            Ok(Receipt {
                code: Some(code),
                reason: Some(reason),
                terminal,
                ended_at_ms,
                ..
            }) if code == "not_delivered" && reason == "host_refused" => {
                record(refusal::Reply {
                    host: true,
                    code: &code,
                    class: terminal.then_some("terminal"),
                    message: Some(&reason),
                    ended_at_ms,
                });
                SendState::HostRefused(None)
            }
            Ok(Receipt {
                code: Some(code),
                reason,
                ..
            }) if code == "not_delivered" => {
                SendState::NotSent(undelivered_words(reason.as_deref()).into())
            }
            // It couldn't look for the chat just now, and took nothing.
            Ok(Receipt {
                code: Some(code),
                terminal: false,
                ..
            }) if code == NOT_SENT_NOW => SendState::TryLater(BUSY_SERVICE.into()),
            Ok(Receipt {
                code: Some(code),
                reason,
                terminal,
                ended_at_ms,
                ..
            }) => {
                super::log_write_refusal_parts(
                    who,
                    Op::OccipitalSendMessage.name(),
                    &code,
                    "",
                    None,
                );
                record(refusal::Reply {
                    host: false,
                    code: &code,
                    class: terminal.then_some("terminal"),
                    message: reason.as_deref(),
                    ended_at_ms,
                });
                unknown_refusal()
            }
            // An answer this app cannot read still came from the host after
            // it handled the send, so whether it was taken is unknown.
            Ok(_) => SendState::Unknown(format!(
                "{} answered without taking or refusing it",
                crate::module_names::OCCIPITAL
            )),
            Err(error) => {
                log_line!(
                    "{who} {}: unreadable answer: {error}",
                    Op::OccipitalSendMessage.name()
                );
                SendState::Unknown("the answer could not be read".into())
            }
        },
        Err(error) if super::copy_refused::carrier_wait(&error) => {
            SendState::TryLater(super::out_of_reach(who, &error))
        }
        Err(CallError::Module(refusal)) => {
            super::log_write_refusal(who, Op::OccipitalSendMessage.name(), &refusal);
            let state = message_refusal(&refusal, attachment_model);
            if matches!(state, SendState::HostRefused(_)) {
                record(refusal::Reply {
                    host: false,
                    code: &refusal.code,
                    class: super::refusal_class(refusal.detail.as_ref()),
                    message: Some(&refusal.message),
                    ended_at_ms: None,
                });
            }
            state
        }
        // The client's wording of the failure goes to the log, not under the
        // message.
        Err(error) if super::maybe_sent(&error) => {
            log_line!("outbox: {who}: no answer came back: {error}");
            SendState::Unknown("no answer came back".into())
        }
        // Every other failure happened before the request left. Occipital
        // or this computer couldn't be reached, or Occipital was starting:
        // the message waits for it.
        Err(error) if super::waiting_helps(&error) => {
            SendState::TryLater(super::out_of_reach(who, &error))
        }
        Err(error) => SendState::NotSent(super::out_of_reach(who, &error)),
    }
}

fn attachment_refusal_text(detail: Option<&Value>) -> String {
    let count = |name: &str| {
        detail
            .and_then(|detail| detail.get(name))
            .and_then(Value::as_u64)
    };
    match (
        count("maxImages"),
        count("maxFiles"),
        count("images"),
        count("files"),
    ) {
        (Some(max_images), Some(max_files), Some(images), Some(files)) => format!(
            "This message has {images} {} and {files} {}. A message carries up to {max_images} {} and {max_files} {}. Remove some files and send it again.",
            if images == 1 { "image" } else { "images" },
            if files == 1 {
                "other file"
            } else {
                "other files"
            },
            if max_images == 1 { "image" } else { "images" },
            if max_files == 1 {
                "other file"
            } else {
                "other files"
            },
        ),
        _ => "This message has too many files. Remove some files and send it again.".into(),
    }
}

#[cfg(test)]
mod attachment_limit_tests {
    use super::*;

    #[test]
    fn a_message_that_waited_says_for_how_long_since_the_person_last_asked_for_it() {
        let mut sent = Sent::for_test("hi", SendState::TryLater("no network".into()));
        sent.at = 10_000;
        let named = |sent: &Sent, now: i64, max: u64| {
            let (_, mut params) = params(sent, &sent.id, &[]);
            name_the_wait(&mut params, sent, now, max);
            params.get("ageMs").and_then(Value::as_i64)
        };
        assert_eq!(named(&sent, 10_300, 10_000), None, "it goes right away");
        assert_eq!(named(&sent, 3_610_000, 10_000), Some(3_600_000));
        // A clock that was set back proves nothing.
        assert_eq!(named(&sent, 5_000, 10_000), None);
        // The wait never makes a message too long that was not.
        let bytes = size::body(&params(&sent, &sent.id, &[]).1).len() as u64;
        assert_eq!(named(&sent, 3_610_000, bytes), None);

        // Pressing Send again asks for it anew.
        let mut outbox = Outbox::default();
        outbox.sent.push(sent);
        let key = ("opencode".to_string(), "ses_a".to_string());
        outbox.retry_at("client-1", None, None, &key, None).unwrap();
        let again = &outbox.sent[0];
        assert_eq!(again.at, 10_000, "it keeps the time it shows");
        assert_eq!(named(again, now_ms(), 10_000), None);
    }

    #[test]
    fn attachment_limits_refusals_need_editing_and_never_reroute_or_retry() {
        for (body, expected) in [
            (
                fixture!("phone-attachments-v2/refusal-too_many_files-files.json"),
                "This message has 0 images and 5 other files. A message carries up to 600 images and 4 other files. Remove some files and send it again.",
            ),
            (
                fixture!("phone-attachments-v2/refusal-too_many_files-images.json"),
                "This message has 5 images and 0 other files. A message carries up to 4 images and 4 other files. Remove some files and send it again.",
            ),
        ] {
            let refused = || Err(CallError::Module(serde_json::from_str(body).unwrap()));
            assert_eq!(outcome(refused()), SendState::TooManyFiles(expected.into()));
            assert!(
                !turned_away(&refused()),
                "a count refusal must not send again by path"
            );
            let mut outbox = Outbox::default();
            let sent = Sent::for_test("keep this", outcome(refused()));
            let id = sent.id.clone();
            outbox.sent.push(sent);
            assert!(
                outbox.retry(&id).is_none(),
                "the message needs editing, not a retry"
            );
            assert!(matches!(
                outbox.get(&id).unwrap().state,
                SendState::TooManyFiles(_)
            ));
        }
    }
}

const CHECK_UNAVAILABLE: &str = "pre_user_unavailable";

/// A refusal of a message may leave it retryable or require editing it first.
fn message_refusal(
    refusal: &subc_protocol::ErrorBody,
    attachment_model: Option<&str>,
) -> SendState {
    let detail = refusal.detail.as_ref();
    let reason = match refusal.code.as_str() {
        "too_many_files" => return SendState::TooManyFiles(attachment_refusal_text(detail)),
        "files_too_large" => {
            let Some(limit) = detail.and_then(|detail| detail.get("filesBytes")?.as_u64()) else {
                return unknown_refusal();
            };
            return SendState::TooManyFiles(crate::attachments::document_budget_note(
                limit,
                attachment_model.unwrap_or("this model"),
            ));
        }
        "session_moving" => return SendState::Moving,
        _ if super::transcript::archived_chat_id(refusal).is_some() => return SendState::Archived,
        "session_held_elsewhere" => return SendState::Elsewhere,
        "session_released" => {
            return SendState::Released(detail.and_then(|d| d.get("deleteAfterMs")?.as_i64()));
        }
        // The service that knows where the chat is, or its runner, can't answer
        // properly just now.
        "provider_unavailable" => return SendState::TryLater(BUSY_SERVICE.into()),
        // The runner took it, and only the note of that couldn't be written, as
        // on a full disk.
        "store_error" => {
            return SendState::Unknown(
                "the Fonso\u{2019}s computer couldn\u{2019}t note that it took it".into(),
            );
        }
        // Nothing was taken, and the next try uploads the files again.
        "upload_expired" => {
            return SendState::TryLater(
                "a file waited too long to be sent; Send again uploads it again".into(),
            );
        }
        "not_found" => "this Fonso's session is not running",
        "task_paused" => "this Fonso is paused",
        // The runner's own refusal, passed on by Occipital: final, in the
        // sentence both apps use for a runner that refuses for good.
        "enqueue_not_authorized" => {
            return SendState::HostRefused(Some("This Fonso’s runner refused the message.".into()));
        }
        "invalid_request" => {
            return SendState::HostRefused(Some(
                "This computer couldn’t accept this message’s words or attachments.".into(),
            ));
        }
        "runner_refused" => {
            // A temporary refusal would normally allow an automatic retry.
            // Saying no to the cost ends this request regardless of its class.
            if cost_was_declined([runner_code(refusal)], detail) {
                return SendState::CostDeclined;
            }
            // The chat was replaced. This ends the attempt without saying
            // whether the runner already acted, even with no row in the chat.
            if runner_code(refusal) == Some("outcome_unknown") {
                return SendState::Unconfirmed;
            }
            if runner_code(refusal) == Some(CHECK_UNAVAILABLE) {
                return if super::refusal_class(detail) == Some("final") {
                    SendState::CheckFailed
                } else {
                    SendState::Unconfirmed
                };
            }
            let cause = detail.and_then(|d| d.get("cause")).and_then(Value::as_str);
            if let Some(needs) =
                NeedsProgram::of(runner_code(refusal), cause, Some(&refusal.message))
            {
                return SendState::NeedsProgram(needs);
            }
            if let Some(words) = folder_gone_words(refusal) {
                return SendState::NotSent(words);
            }
            if let Some(gone) = ModelGone::of(runner_code(refusal), detail) {
                return SendState::ModelGone(gone);
            }
            // It waits for the chat to come back, unless the runner says that
            // it never will by itself.
            let unkept = (runner_code(refusal) == Some(NOT_BACKED_UP))
                .then(|| not_backed_up_words(sentences::Language::English));
            if let Some(words) = unkept.or_else(|| {
                Restoring::from_refusal(refusal).map(|it| it.words(sentences::Language::English))
            }) {
                return if super::transient_refusal(detail) {
                    SendState::TryLater(words)
                } else {
                    SendState::NotSent(after_not_sent(&words))
                };
            }
            let reason = match runner_code(refusal) {
                // This may be an older path or a filesystem error. The
                // refusal doesn't prove the registered folder is missing.
                Some("invalid_project_root") if super::refusal_class(detail) == Some("final") => {
                    return SendState::HostRefused(Some(
                        "This chat couldn’t use its project folder.".into(),
                    ));
                }
                Some("account_limit_exhausted") => "this Fonso’s model accounts are at their limit",
                Some("account_selection_refused") => {
                    "no model account could be chosen for this Fonso just now"
                }
                Some("concurrency_full") => "this Fonso’s model account is busy with other replies",
                // A chat whose last reply is paused takes no other message.
                Some(RUN_PAUSED) if super::transient_refusal(detail) => {
                    return SendState::TryLater(paused_words(
                        detail.and_then(|detail| detail.get("cause")?.as_str()),
                        sentences::Language::English,
                    ));
                }
                // The chat words this itself, naming the computer
                // ([`Sent::model_list`]); these words are for the log.
                Some(MODEL_LIST_WITHDRAWN) if super::transient_refusal(detail) => {
                    return SendState::TryLater(
                        ModelList::of_refusal(detail)
                            .map(|list| {
                                list.given_back(
                                    &computer_label(None, false, sentences::Language::English),
                                    sentences::Language::English,
                                )
                            })
                            .unwrap_or_else(|| BUSY_SERVICE.into()),
                    );
                }
                Some("account_selection_final") => {
                    return SendState::NotSent(final_account_words(cause));
                }
                _ if super::transient_refusal(detail) => BUSY_SERVICE,
                _ if super::refusal_class(detail).is_some() => {
                    return SendState::HostRefused(Some(
                        "This Fonso’s runner refused the message.".into(),
                    ));
                }
                _ => return unknown_refusal(),
            };
            return SendState::TryLater(reason.into());
        }
        // The same id with other words can never be taken; editing sends
        // the words as a new message under a new id.
        "client_message_id_conflict" => {
            return SendState::HostRefused(Some(
                "This computer refused this message because it matches an earlier one with \
                 different words or attachments. Edit it to send it as a new message."
                    .into(),
            ));
        }
        // A refusal with a code this app doesn't know is final, whatever
        // its class, as on the phone: the app can't tell whether the same
        // message would pass later.
        _ => return unknown_refusal(),
    };
    SendState::NotSent(reason.into())
}

/// A receipt's code for a message that wasn't taken now and may be taken
/// later, when the receipt isn't final.
const NOT_SENT_NOW: &str = "not_sent";

/// Whether a receipt says that the message wasn't taken for now.
fn is_for_now(result: &Result<Vec<u8>, CallError>) -> bool {
    matches!(result, Ok(bytes) if super::decode::<Receipt>(bytes).is_ok_and(|receipt| {
        !receipt.ok && !receipt.terminal && receipt.code.as_deref() == Some(NOT_SENT_NOW)
    }))
}

/// Why a message wasn't taken when the refusal passes by itself and says
/// nothing more exact.
const BUSY_SERVICE: &str = "a service on this computer is starting or busy";

/// What a refusal with a code this app doesn't know reads as under
/// "Couldn't be sent". The phone names the computer here; on the desktop
/// the computer that refuses is always this one.
pub const UNKNOWN_REFUSAL: &str = "This computer refused this message.";

/// A refusal the app can't place is treated as final, as on the phone: the
/// app can't tell whether the same message would pass later, so it offers
/// Call the doctor, Edit and Delete and no Try again.
fn unknown_refusal() -> SendState {
    SendState::HostRefused(Some(UNKNOWN_REFUSAL.into()))
}

/// Why a send the host took ended without reaching the chat, in words for
/// the person, from what Occipital lists ([`QueuedSend`]). The reasons are
/// an open set, so one this app doesn't know reads as plainly not sent.
fn unsent_words(entry: &QueuedSend) -> String {
    if entry.cause.as_deref() == Some(FOLDER_GONE) {
        return after_not_sent(&folder_gone(
            entry.path.as_deref(),
            sentences::Language::English,
        ));
    }
    if let Some(restoring) = Restoring::from_end(entry) {
        return after_not_sent(&restoring.words(sentences::Language::English));
    }
    // The chat words this itself, naming the computer ([`Sent::model_list`]).
    if let Some(words) = entry.model_list().map(|list| {
        list.given_back(
            &computer_label(None, false, sentences::Language::English),
            sentences::Language::English,
        )
    }) {
        return words;
    }
    match entry.runner_code.as_deref() {
        Some("account_limit_exhausted") => {
            return "this Fonso\u{2019}s model accounts were at their limit when its turn came"
                .into();
        }
        Some("account_selection_refused") => {
            return "no model account could be chosen for this Fonso when its turn came".into();
        }
        Some("concurrency_full") => {
            return "this Fonso\u{2019}s model account was busy with other replies when its \
                    turn came"
                .into();
        }
        Some("account_selection_final") => return final_account_words(entry.cause.as_deref()),
        _ => {}
    }
    // The chat's one list gives the runner's code as the reason itself.
    if [&entry.runner_code, &entry.reason]
        .into_iter()
        .any(|code| code.as_deref() == Some(VAULT_UNAVAILABLE))
    {
        return "the Credential Vault on the Fonso\u{2019}s computer couldn\u{2019}t be reached"
            .into();
    }
    // `error` names no cause the person can act on: the runner gives it both
    // when the turn the message waited behind failed and when the
    // message's own turn was refused at its start. Like the phone, it reads
    // as plainly undelivered rather than blaming either turn.
    match entry.reason.as_deref() {
        reason @ (Some("handover_failed") | Some("withdrawn")) => undelivered_words(reason),
        Some("session_moving") => "this Fonso was still moving or changing its program",
        Some("superseded") => "another message took its place",
        Some("expired") | Some("hold_expired") => "it waited too long to be delivered",
        Some("steer_expired") => "the turn it was meant for ended first",
        Some("session_ended") => "the chat ended before it was delivered",
        Some("template_part_gone") => "a file it carried is gone",
        _ => "it was never delivered",
    }
    .into()
}

/// What a message sent to a released chat says under "Couldn't be sent"
/// ([`SendState::Released`]), in the phone's words: the chat is ending, and
/// when it is deleted if the runner named a time, `delete_after` in Unix
/// milliseconds. That time reads as a time of day when it falls on the day
/// of `now`, and with its day otherwise, such as "6 Nov 14:00".
pub fn released_words(delete_after: Option<i64>, now: i64, zone: Zone) -> String {
    let day = |ms| crate::model::day(ms, zone);
    let clock = |ms| crate::model::clock(ms, zone);
    match delete_after {
        Some(at) if day(at) == day(now) => format!(
            "This chat is ending. It takes no new messages and is deleted at {}.",
            clock(at)
        ),
        Some(at) => format!(
            "This chat is ending. It takes no new messages and is deleted at {} {}.",
            day(at),
            clock(at)
        ),
        None => "This chat is ending. It takes no new messages.".to_string(),
    }
}

/// Why the runner's `not_delivered` says a message never reached the
/// agent's host, by its reason, an open set.
fn undelivered_words(reason: Option<&str>) -> &'static str {
    match reason {
        Some("handover_failed") => "this Fonso\u{2019}s host didn\u{2019}t come back in time",
        Some("withdrawn") => "it was withdrawn before it reached this Fonso",
        _ => "it never reached this Fonso",
    }
}

/// Why the agent's host refused a message for good, in the phone's words,
/// by the runner contract's four named causes. Any other cause, or none,
/// has no reason line: "Couldn't be sent" stands alone.
fn host_refused_words(cause: Option<&str>) -> Option<String> {
    let words = match cause? {
        "attachment_unreadable" => {
            "The Fonso\u{2019}s host can\u{2019}t read a file in this message."
        }
        "host_configuration_invalid" => "The Fonso\u{2019}s host isn\u{2019}t set up correctly.",
        "host_version_unsupported" => {
            "The Fonso\u{2019}s host runs a version that isn\u{2019}t supported."
        }
        "host_policy_refused" => {
            "A policy on the Fonso\u{2019}s host doesn\u{2019}t allow this message."
        }
        _ => return None,
    };
    Some(words.into())
}

/// Why the runner refused a message whose chat's folder is gone, and nothing
/// for a refusal about anything else.
fn folder_gone_words(refusal: &subc_protocol::ErrorBody) -> Option<String> {
    let said = |member: &str| refusal.detail.as_ref()?.get(member)?.as_str();
    (refusal.code == "runner_refused" && said("cause") == Some(FOLDER_GONE))
        .then(|| after_not_sent(&folder_gone(said("path"), sentences::Language::English)))
}

fn final_account_words(cause: Option<&str>) -> String {
    match cause {
        Some(alfonso_chat::spend_pause::PLACEMENT_CHANGED) => after_not_sent(
            &alfonso_chat::spend_pause::different_cost(sentences::Language::English),
        ),
        _ => "there is no model account this Fonso may use".into(),
    }
}

/// A sentence as it goes on after "Not sent:".
pub(super) fn after_not_sent(words: &str) -> String {
    let mut letters = words.chars();
    letters
        .next()
        .map(|first| first.to_lowercase().chain(letters).collect())
        .unwrap_or_default()
}

/// The code of the runner's own refusal that Occipital passes on as
/// `runner_refused`.
fn runner_code(refusal: &subc_protocol::ErrorBody) -> Option<&str> {
    refusal.detail.as_ref()?.get("runnerCode")?.as_str()
}

/// The runner's refusals that mean the message can go once the model's
/// accounts free up, never at once: an account at its limit, none that could
/// be chosen just now, and one that already runs as many replies as it may
/// (llm-runner 0.8.39, and 0.9.0 for the last).
const ACCOUNT_WAITS: [&str; 3] = [
    "account_limit_exhausted",
    "account_selection_refused",
    "concurrency_full",
];

/// The shortest wait before Try again, also when the runner names a shorter
/// one or none: the contract forbids sending again at once, and Alfonso's
/// iPhone app waits the same 30 s.
const ACCOUNT_WAIT_FLOOR: Duration = Duration::from_secs(30);

/// How long Try again waits: the time Occipital names (`retryAfterMs`). A
/// refusal for a busy or exhausted model account (`ACCOUNT_WAITS`), or for
/// a list of AI models that can't be used ([`ModelList`]), waits at
/// least [`ACCOUNT_WAIT_FLOOR`] even when no time is named; any other
/// refusal that passes by itself waits only when a time is named.
pub(super) fn account_wait(result: &Result<Vec<u8>, CallError>) -> Option<Duration> {
    let Err(CallError::Module(refusal)) = result else {
        return None;
    };
    let detail = refusal.detail.as_ref()?;
    if refusal.code != "runner_refused" || !super::transient_refusal(Some(detail)) {
        return None;
    }
    let named = detail
        .get("retryAfterMs")
        .and_then(Value::as_u64)
        .map(Duration::from_millis);
    match runner_code(refusal) {
        Some(code) if ACCOUNT_WAITS.contains(&code) || code == MODEL_LIST_WITHDRAWN => {
            Some(named.unwrap_or(ACCOUNT_WAIT_FLOOR).max(ACCOUNT_WAIT_FLOOR))
        }
        Some("account_selection_final") => None,
        _ => named,
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as i64)
}

/// A definite refusal of the attachments, including a runner that needs
/// text with them. A general invalid request is not evidence of this.
pub fn turned_away(result: &Result<Vec<u8>, CallError>) -> bool {
    matches!(result, Err(CallError::Module(refusal))
        if matches!(refusal.code.as_str(), "media_unsupported" | "media_too_large" | "files_need_text"))
}

/// Whether a message of `text` must name its files held for the prompt by
/// their paths before it is sent: it has no text, and the session's runner
/// takes no message of files alone, so Occipital would refuse it.
fn needs_paths(text: &str, uploads: &[Upload]) -> bool {
    text.trim().is_empty()
        && uploads.iter().any(|upload| {
            matches!(
                upload,
                Upload::Held {
                    media_only: Some(false),
                    ..
                }
            )
        })
}

/// Places every file `uploads` holds for the prompt in the session's
/// project instead, so the message names it by its path. A placement
/// Occipital refuses for good stays with its upload, followed by `then`.
async fn place_all(
    write: &Write,
    files: &[Staged],
    uploads: &mut [Upload],
    then: upload::Then,
) -> Result<(), upload::Failed> {
    for (file, upload) in files.iter().zip(uploads.iter_mut()) {
        if let Upload::Held {
            upload: id,
            refused,
            ..
        } = upload
        {
            match upload::place_held(write, id, &file.name).await {
                Ok(path) => *upload = Upload::Done(path),
                Err(failed) => {
                    *refused = failed.refused(then);
                    return Err(failed);
                }
            }
        }
    }
    Ok(())
}

/// Why a message wasn't sent when Occipital refused to place one of its
/// files because the chat's project moved to another folder during the
/// upload. No later placement of that upload can reach the new folder.
pub const FOLDER_CHANGED: &str = "This chat's project folder changed during the upload. Edit the message and send it again to use the new folder.";

fn upload_failure_words(failed: upload::Failed, paired: Option<(&str, Option<&str>)>) -> String {
    match failed.refusal {
        Some((upload::Refusal::DestinationNotPermitted, _)) => {}
        Some((upload::Refusal::FolderChanged, _)) => return FOLDER_CHANGED.into(),
        None => return failed.reason,
    }
    let computer = match paired {
        None => "This computer",
        Some((fingerprint, name)) => name
            .map(str::trim)
            .filter(|name| !name.is_empty() && *name != fingerprint.trim())
            .unwrap_or("That computer"),
    };
    format!(
        "{computer} can't write to this project's folder. Check the folder permissions and privacy settings on that computer, then send again."
    )
}

/// Sends `sent`: each file is uploaded to the session's host first, and one
/// already uploaded on an earlier try is named again rather than sent again.
///
/// Occipital decides where each file goes. A file it holds for the model's
/// prompt rides in the message; it is placed in the project and named by its
/// path instead when the message has no text and the session's runner takes
/// no message of files alone, or when the host refuses the message because
/// the model can't take the file. That second send goes under a new id.
///
/// After a press on Send again that picks up a refused placement
/// ([`Outbox::resume_placement`]), the first request is that same placement
/// with the same upload; the message carries on from there only once it
/// went through, and ends at once, sending nothing more, if it didn't.
///
/// `goes_again` is given the new id and how far the uploads got before the
/// second send leaves, and is waited for: it has to keep them where a restart
/// finds them ([`Outbox::goes_again_as`]). Otherwise a computer that closes
/// before the answer would know only the first id, and Send again would bring
/// the message twice.
pub async fn deliver<Kept: Future<Output = ()>>(
    write: Write,
    sent: Sent,
    goes_again: impl FnOnce(String, Vec<Upload>) -> Kept,
) -> Delivery {
    deliver_with_limit(write, sent, &size::Limit::default(), now_ms, goes_again).await
}

pub async fn deliver_with_limit<Kept: Future<Output = ()>>(
    write: Write,
    sent: Sent,
    limit: &size::Limit,
    now: impl Fn() -> i64,
    goes_again: impl FnOnce(String, Vec<Upload>) -> Kept,
) -> Delivery {
    if let Some(replacement) = &sent.replacement {
        return replacement.deliver(&sent, &write, limit, now).await;
    }
    let mut uploads = sent.uploads.clone();
    if let Some(over) = sent.text_too_long(limit.bytes(now())) {
        return too_long(over, uploads, sent.id.clone());
    }
    // Nothing left: the message waits when waiting could let it through
    // (`waits`, whether Occipital or this computer couldn't be reached),
    // and is not sent otherwise.
    let stopped = |reason: String, waits: Option<bool>, uploads: Vec<Upload>| Delivery {
        state: if waits.is_some() {
            SendState::TryLater(reason)
        } else {
            SendState::NotSent(reason)
        },
        refusal: None,
        uploads,
        id: sent.id.clone(),
        wait: None,
        renew: false,
        holder_changed: false,
        unreachable: waits == Some(true),
        for_now: None,
    };
    let failure_words = |failed: upload::Failed| {
        // The chat may have moved while the upload was in flight. Name
        // the computer that took the upload, not the current holder.
        let paired = match write.conn() {
            Conn::Here(_) => None,
            Conn::Paired {
                fingerprint, name, ..
            } => Some((fingerprint.as_str(), name.as_deref())),
        };
        upload_failure_words(failed, paired)
    };
    let upload_stopped = |failed: upload::Failed, uploads| {
        let waits = failed.waits;
        let for_now = failed.for_now.clone();
        Delivery {
            wait: for_now.as_ref().and_then(|refused| refused.named),
            for_now,
            ..stopped(failure_words(failed), waits, uploads)
        }
    };
    // A press on Send again picks up the placement it was offered for. Any
    // other try places every file afresh, so no earlier refusal stands.
    let resume = match &sent.resuming {
        Some(words) => match sent.resumable() {
            Some(resume) => Some((resume, words)),
            // Not as the press found it: nothing goes, and it reads as before.
            None => return stopped(words.clone(), None, uploads),
        },
        None => {
            for upload in &mut uploads {
                if let Some(refused) = upload.refused_mut() {
                    *refused = None;
                }
            }
            None
        }
    };
    if let Some(reason) = sent.readable.waiting(sentences::Language::English) {
        if let Some((_, words)) = &resume {
            return stopped((*words).clone(), None, uploads);
        }
        // Until Occipital names the chat's runner, it may yet serve it.
        let waits = (sent.readable == Readable::Unrecorded).then_some(false);
        return stopped(reason, waits, uploads);
    }
    let mut then = upload::Then::Uploads;
    if let Some((resume, words)) = resume {
        let name = &sent.files[resume.file].name;
        let placed = match resume.call {
            upload::Placing::Finish => upload::finish_placing(&write, &resume.upload, name).await,
            upload::Placing::Place => upload::place_held(&write, &resume.upload, name).await,
        };
        match placed {
            Ok(path) => {
                uploads[resume.file] = Upload::Done(path);
                then = resume.then;
            }
            // Whatever stopped it, nothing makes this placement again by
            // itself. Only the same refusal offers Send again once more,
            // with the words the message showed before.
            Err(failed) => {
                let refusal = failed.refusal;
                let refused = uploads[resume.file].refused_mut();
                let words = match refusal {
                    Some((upload::Refusal::DestinationNotPermitted, _)) => words.clone(),
                    Some((upload::Refusal::FolderChanged, _)) => {
                        if let Some(Some(refused)) = refused {
                            refused.refusal = upload::Refusal::FolderChanged;
                        }
                        FOLDER_CHANGED.into()
                    }
                    None => {
                        if let Some(refused) = refused {
                            *refused = None;
                        }
                        failure_words(failed)
                    }
                };
                return stopped(words, None, uploads);
            }
        }
    }
    for (file, upload) in sent.files.iter().zip(uploads.iter_mut()) {
        let earlier = match upload {
            Upload::Done(_) | Upload::Held { .. } => continue,
            Upload::Begun(started) => Some(started.clone()),
            Upload::NotDone => None,
        };
        let uploaded = upload::upload_to_occipital(
            &write,
            sent.harness.clone(),
            sent.session.clone(),
            file.name.clone(),
            file.mime.clone(),
            file.bytes.clone(),
            earlier,
        )
        .await
        .map(|uploaded| match uploaded {
            Uploaded::Path(path) => Upload::Done(path),
            Uploaded::Held {
                attachment,
                upload,
                media_only,
                checks_folder_until,
            } => Upload::Held {
                attachment,
                upload,
                media_only,
                checks_folder_until,
                refused: None,
            },
        });
        match uploaded {
            Ok(done) => *upload = done,
            Err((failed, started)) => {
                *upload = started.map_or(Upload::NotDone, Upload::Begun);
                if let Some(refused) = upload.refused_mut() {
                    *refused = failed.refused(upload::Then::Uploads);
                }
                // No message left, so it was not sent.
                return upload_stopped(failed, uploads);
            }
        }
    }
    let (write, now) = (&write, &now);
    let send = |id: &str, uploads: &[Upload]| {
        let (_, mut params) = params(&sent, id, uploads);
        name_the_wait(&mut params, &sent, now(), limit.bytes(now()));
        async move { size::send(write, &params, limit, now).await }
    };
    // After the runner turned the message away for its files, Send again
    // on a refused placement goes on placing them, and never sends the
    // message under its first id again.
    if then != upload::Then::NewMessage {
        if (then == upload::Then::Paths || needs_paths(&sent.text, &uploads))
            && let Err(failed) =
                place_all(write, &sent.files, &mut uploads, upload::Then::Paths).await
        {
            return upload_stopped(failed, uploads);
        }
        if sent.late_repeat(now()) {
            return Delivery {
                state: SendState::Unconfirmed,
                refusal: None,
                uploads,
                id: sent.id.clone(),
                wait: None,
                renew: false,
                holder_changed: false,
                unreachable: false,
                for_now: None,
            };
        }
        let result = match send(&sent.id, &uploads).await {
            Ok(result) => result,
            Err(over) => return too_long(over, uploads, sent.id.clone()),
        };
        let refused_for_files = sent.movement.is_none()
            && turned_away(&result)
            && uploads.iter().any(|u| matches!(u, Upload::Held { .. }));
        if !refused_for_files {
            if matches!(&result, Err(CallError::Module(refusal)) if refusal.code == "upload_expired")
            {
                // Occipital let go of the files; the next try uploads them again,
                // under the same id, which Occipital matches by the files' bytes.
                for upload in uploads.iter_mut() {
                    if matches!(upload, Upload::Held { .. }) {
                        *upload = Upload::NotDone;
                    }
                }
            }
            return delivered(result, &sent, now_ms(), uploads, sent.id.clone());
        }
    }
    if let Err(failed) = place_all(write, &sent.files, &mut uploads, upload::Then::NewMessage).await
    {
        return upload_stopped(failed, uploads);
    }
    let id = new_id();
    goes_again(id.clone(), uploads.clone()).await;
    match send(&id, &uploads).await {
        Ok(result) => delivered(result, &sent, now_ms(), uploads, id),
        Err(over) => too_long(over, uploads, id),
    }
}

fn too_long(over: size::TooLong, uploads: Vec<Upload>, id: String) -> Delivery {
    Delivery {
        state: SendState::TooLong(over),
        refusal: None,
        uploads,
        id,
        wait: None,
        renew: false,
        holder_changed: false,
        unreachable: false,
        for_now: None,
    }
}

fn delivered(
    result: Result<Vec<u8>, CallError>,
    sent: &Sent,
    now: i64,
    uploads: Vec<Upload>,
    id: String,
) -> Delivery {
    if let Err(error) = &result
        && super::copy_refused::carrier_wait(error)
    {
        // A caller refusal doesn't start the message refusal's retry delay
        // or deadline. The link can wake this message as soon as it is usable.
        return Delivery {
            state: SendState::TryLater(super::out_of_reach(
                Op::OccipitalSendMessage.module(),
                error,
            )),
            refusal: None,
            uploads,
            id,
            wait: None,
            renew: false,
            holder_changed: false,
            unreachable: true,
            for_now: None,
        };
    }
    // The receipt ends the id that actually went out, even when a model
    // refused the files and this send named them by path instead.
    let renew = final_refusal(&result)
        || matches!(&result, Err(CallError::Module(refusal))
            if folder_gone_words(refusal).is_some());
    let wait = account_wait(&result);
    let for_now = ForNow::of(&result).or_else(|| is_for_now(&result).then(ForNow::default));
    // Only a failure before the request reached Occipital can be one that
    // couldn't reach it; the daemon refusing a route to a module that is
    // starting or restarting is one to wait for.
    let unreachable = matches!(&result, Err(error)
        if !matches!(error, CallError::Module(_)) && error.route_open_refusal().is_none());
    let holder_changed = matches!(&result, Err(CallError::Module(body))
        if body.code == "session_held_elsewhere"
            && body.detail.as_ref().and_then(|d| d.get("holder")?.as_str()).is_some_and(|id| !id.is_empty()));
    let evidence = match &result {
        Ok(bytes) => super::decode::<Value>(bytes)
            .ok()
            .filter(|receipt| receipt["ok"] == false)
            .and_then(|receipt| refusal::Evidence::receipt(&receipt, sent)),
        Err(CallError::Module(refusal)) => refusal
            .detail
            .as_ref()
            .and_then(|detail| refusal::Evidence::from_refusal(detail, sent)),
        _ => None,
    };
    let cached = evidence
        .as_ref()
        .is_some_and(|evidence| evidence.cached_account.is_some());
    let mut refusal = None;
    let state = send_outcome(result, sent.attachment_model.as_deref(), |reply| {
        refusal = Refusal::received(reply, sent, now).map(Box::new);
    });
    if let Some(evidence) = evidence {
        let refusal = refusal.get_or_insert_with(|| Box::new(Refusal::status(sent, now)));
        refusal.evidence = Some(evidence);
    }
    Delivery {
        for_now: for_now.filter(|_| matches!(state, SendState::TryLater(_))),
        wait: wait.filter(|_| state != SendState::CostDeclined),
        state,
        refusal,
        uploads,
        id,
        renew: renew && !cached,
        holder_changed,
        unreachable,
    }
}

/// Why "Send now" didn't move the message, in words; whether the request
/// may have reached the runner anyway, so the next press sends it again
/// under the same id; and whether another press is offered at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromoteFailed {
    pub reason: String,
    pub maybe_sent: bool,
    pub again: bool,
}

#[derive(Deserialize)]
struct PromoteReply {
    outcome: String,
    // Absent unless the outcome is `not_promoted`.
    #[serde(default)]
    reason: Option<String>,
}

/// The params of "Send now" on message `message` in `key`'s chat, under the
/// press's id `press`.
fn promote_params(key: &Key, message: &str, press: &str) -> Value {
    serde_json::json!({
        "clientMessageId": message,
        "clientRequestId": press,
        "harness": key.0,
        "session": key.1,
    })
}

/// Reads Occipital's answer to "Send now". An outcome or reason this app
/// doesn't know never counts as moved: it keeps the press on offer, under
/// the same id.
pub fn promote_outcome(result: Result<Vec<u8>, CallError>) -> Result<Promoted, PromoteFailed> {
    let failed = |reason: String, maybe_sent: bool, again: bool| {
        Err(PromoteFailed {
            reason,
            maybe_sent,
            again,
        })
    };
    match result {
        Ok(bytes) => match super::decode::<PromoteReply>(&bytes) {
            Ok(reply) => match (reply.outcome.as_str(), reply.reason.as_deref()) {
                ("promoted", _) => Ok(Promoted::Promoted),
                ("delivered", _) => Ok(Promoted::Delivered),
                ("not_promoted", Some("no_active_run")) => Ok(Promoted::NoActiveRun),
                ("not_queued", _) => Ok(Promoted::NotQueued),
                (outcome, reason) => {
                    log_line!(
                        "occipital {}: unknown outcome={outcome:?} reason={reason:?}",
                        Op::OccipitalPromoteSend.name()
                    );
                    failed("the answer could not be read".into(), true, true)
                }
            },
            Err(error) => {
                log_line!(
                    "occipital {}: unreadable answer: {error}",
                    Op::OccipitalPromoteSend.name()
                );
                failed("the answer could not be read".into(), true, true)
            }
        },
        Err(CallError::Module(refusal)) => {
            super::log_write_refusal("occipital", Op::OccipitalPromoteSend.name(), &refusal);
            match refusal.code.as_str() {
                "unsupported" => failed(
                    "this Fonso\u{2019}s runner can\u{2019}t move a waiting message into its turn"
                        .into(),
                    false,
                    false,
                ),
                "enqueue_not_authorized" => failed(
                    "this chat doesn\u{2019}t let the app add to a running turn".into(),
                    false,
                    false,
                ),
                "not_found" => failed(
                    concat!(
                        crate::module_name!(OCCIPITAL),
                        " no longer knows this message"
                    )
                    .into(),
                    false,
                    false,
                ),
                // The press's id named another message: a new press takes a
                // new id.
                "client_request_id_conflict" => failed(
                    "the press clashed with an earlier one; press again".into(),
                    false,
                    true,
                ),
                _ => failed("this computer refused".into(), false, true),
            }
        }
        Err(error) if super::maybe_sent(&error) => {
            log_line!("send now: no answer came back: {error}");
            failed("no answer came back".into(), true, true)
        }
        // Every other failure happened before the request left.
        Err(error) => failed(super::out_of_reach("occipital", &error), false, true),
    }
}

/// Asks Occipital to move message `message`, waiting behind `key`'s running
/// turn, into that turn ("Send now"), under the press's id `press`. The
/// runner decides it in one step with its queue, so the message never runs
/// twice, and a repeat of `press` gets the first answer.
pub async fn send_promote(
    write: &Write,
    key: &Key,
    message: &str,
    press: &str,
) -> Result<Promoted, PromoteFailed> {
    let result = promote_outcome(
        write
            .call(
                Op::OccipitalPromoteSend,
                &promote_params(key, message, press),
                call_options(),
            )
            .await,
    );
    log_line!(
        "send now {}: message {message}, request {press}: {result:?}",
        key.1
    );
    result
}

#[cfg(test)]
mod held_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn carrier_refusal_is_a_link_wait_not_a_message_refusal() {
        let sent = Sent::for_test("keep this", SendState::Sending);
        let classified = |code| {
            sent.recorded_delivery(Err(CallError::Module(subc_protocol::ErrorBody::new(
                code,
                "the caller isn’t admitted",
            ))))
        };
        let admission = classified(subc_protocol::error_codes::OPERATOR_CARRIER_REQUIRED);
        if super::super::recognition::Platform::here() == super::super::recognition::Platform::MacOs
        {
            assert!(matches!(admission.state, SendState::HostRefused(_)));
        } else {
            assert!(matches!(admission.state, SendState::TryLater(_)));
            assert!(admission.unreachable);
            assert!(admission.refusal.is_none());
            assert!(admission.for_now.is_none());
            assert!(admission.wait.is_none());
            assert!(!admission.renew);
            assert_eq!(admission.id, sent.id);
        }
        assert!(matches!(
            classified("enqueue_not_authorized").state,
            SendState::HostRefused(_)
        ));
    }

    #[test]
    fn upload_placement_refusal_words_require_the_exact_module_refusal() {
        let body: subc_protocol::ErrorBody = serde_json::from_slice(fixture_bytes!(
            "phone-uploads-not-permitted-v1/02-finish-not-permitted.json"
        ))
        .unwrap();
        let finish = Op::OccipitalUploadFinish;
        let place = Op::OccipitalUploadPlace;
        let said = |op, error| {
            let failed = upload::described(op, "recording.mov", &error);
            let waits = failed.waits;
            (upload_failure_words(failed, None), waits)
        };
        let not_permitted = "This computer can't write to this project's folder. Check the folder permissions and privacy settings on that computer, then send again.";
        let mut transient_permission = body.clone();
        transient_permission.detail =
            Some(serde_json::json!({"cause": "not_permitted", "class": "transient"}));
        let mut changed = body.clone();
        changed.detail = Some(serde_json::json!({"cause": "project_folder_changed"}));
        let mut transient_changed = changed.clone();
        transient_changed.detail =
            Some(serde_json::json!({"cause": "project_folder_changed", "class": "transient"}));
        // Both calls that place a file name the computer the same way, and
        // neither refusal waits, whatever class it gives.
        for (op, call) in [
            (finish, upload::Placing::Finish),
            (place, upload::Placing::Place),
        ] {
            for (refusal, words, cause) in [
                (
                    &body,
                    not_permitted,
                    upload::Refusal::DestinationNotPermitted,
                ),
                (
                    &transient_permission,
                    not_permitted,
                    upload::Refusal::DestinationNotPermitted,
                ),
                (&changed, FOLDER_CHANGED, upload::Refusal::FolderChanged),
                (
                    &transient_changed,
                    FOLDER_CHANGED,
                    upload::Refusal::FolderChanged,
                ),
            ] {
                let error = CallError::Module(refusal.clone());
                let failed = upload::described(op, "recording.mov", &error);
                assert_eq!(failed.refusal, Some((cause, call)), "{}", op.name());
                assert_eq!(
                    said(op, error),
                    (words.into(), None),
                    "{}: {:?}",
                    op.name(),
                    refusal.detail
                );
            }
        }
        assert_eq!(
            FOLDER_CHANGED,
            "This chat's project folder changed during the upload. Edit the message and send it again to use the new folder."
        );
        let words_on = |paired| {
            let failed =
                upload::described(place, "recording.mov", &CallError::Module(body.clone()));
            upload_failure_words(failed, Some(paired))
        };
        assert_eq!(
            words_on(("workshop-fingerprint", Some("workshop-fingerprint"))),
            "That computer can't write to this project's folder. Check the folder permissions and privacy settings on that computer, then send again.",
        );
        // A computer named in lower case keeps its name as it is.
        assert_eq!(
            words_on(("workshop-fingerprint", Some("workshop"))),
            "workshop can't write to this project's folder. Check the folder permissions and privacy settings on that computer, then send again.",
        );

        let mut no_detail = body.clone();
        no_detail.detail = None;
        let mut other_cause = body.clone();
        other_cause.detail = Some(serde_json::json!({"cause": "symlink"}));
        let mut malformed_cause = body.clone();
        malformed_cause.detail = Some(serde_json::json!({"cause": ["not_permitted"]}));
        let mut other_code = body.clone();
        other_code.code = "provider_unavailable".into();
        let mut transient = other_code.clone();
        transient.detail = Some(serde_json::json!({"class": "transient"}));
        let mut cause_elsewhere = other_code.clone();
        cause_elsewhere.detail = Some(serde_json::json!({"cause": "not_permitted"}));
        let mut near_misses = vec![
            (finish, no_detail, None),
            (place, other_cause, None),
            (finish, malformed_cause, None),
            (finish, other_code, None),
            (place, cause_elsewhere, None),
            (finish, transient, Some(false)),
        ];
        // Only the calls that place a file can be refused for the folder.
        for op in [
            Op::OccipitalUploadBegin,
            Op::OccipitalUploadStatus,
            Op::OccipitalUploadChunk,
        ] {
            near_misses.push((op, body.clone(), None));
            near_misses.push((op, changed.clone(), None));
        }
        for (op, refusal, waits) in near_misses {
            let error = CallError::Module(refusal);
            assert_eq!(
                upload::described(op, "recording.mov", &error).refusal,
                None,
                "{}",
                op.name()
            );
            assert_eq!(
                said(op, error),
                ("this computer refused the file recording.mov".into(), waits),
                "{}",
                op.name(),
            );
        }
    }

    #[test]
    fn audit_recovery_finished_without_delivery_is_a_terminal_refusal() {
        let body = fixture_bytes!("phone-reader-recovery-v2/01-finished-without-delivery.json");
        let result = Ok(body.to_vec());
        assert!(final_refusal(&result));
        assert_eq!(
            outcome(result),
            SendState::NotSent("it never reached this Fonso".into())
        );
    }

    #[test]
    fn a_send_waits_when_the_runner_cannot_describe_the_prompt_yet() {
        let body =
            fixture_bytes!("phone-reader-recovery-v2/03-prompt-description-unavailable.json");
        let result = Ok(body.to_vec());
        assert!(!final_refusal(&result));
        assert_eq!(outcome(result), SendState::Held);
    }

    /// What Chat Views says for now goes again by itself under the same id, and
    /// what it took without being able to note it may have arrived.
    #[test]
    fn an_answer_for_now_waits_and_one_that_took_it_may_have_arrived() {
        let sent = Sent::for_test("Ship it", SendState::Sending);
        let receipt = |terminal: bool| {
            serde_json::to_vec(
                &serde_json::json!({"result": {"ok": false, "code": "not_sent", "terminal": terminal}}),
            )
            .unwrap()
        };
        let now = sent.recorded_delivery(Ok(receipt(false)));
        assert_eq!(now.state, SendState::TryLater(BUSY_SERVICE.into()));
        assert!(
            now.for_now.is_some() && !now.renew,
            "it counts as a refusal for now"
        );
        assert!(matches!(
            sent.recorded_delivery(Ok(receipt(true))).state,
            SendState::HostRefused(_)
        ));
        let refused = |code: &str| {
            let body = subc_protocol::ErrorBody::new(code, "refused");
            sent.recorded_delivery(Err(CallError::Module(body))).state
        };
        assert_eq!(
            refused("provider_unavailable"),
            SendState::TryLater(BUSY_SERVICE.into())
        );
        assert!(matches!(refused("store_error"), SendState::Unknown(_)));
    }

    #[test]
    fn a_provider_refusal_or_missing_send_key_is_not_a_terminal_receipt() {
        for (body, code) in [
            (
                // The media read still returns the provider refusal. A send
                // that receives that refusal must also keep its id.
                fixture_bytes!("phone-reader-recovery-v2/04-media-description-unavailable.json")
                    .as_slice(),
                "provider_unavailable",
            ),
            (
                fixture_bytes!("phone-reader-recovery-v2/07-send-without-key.json").as_slice(),
                "invalid_request",
            ),
        ] {
            let refusal: subc_protocol::ErrorBody = serde_json::from_slice(body).unwrap();
            assert_eq!(refusal.code, code);
            let result = Err(CallError::Module(refusal));
            assert!(
                !final_refusal(&result),
                "no terminal receipt under this send's id"
            );
            let state = outcome(result);
            if code == "provider_unavailable" {
                assert_eq!(state, SendState::TryLater(BUSY_SERVICE.into()));
                continue;
            }
            let words =
                "This computer couldn\u{2019}t accept this message\u{2019}s words or attachments.";
            assert_eq!(state, SendState::HostRefused(Some(words.into())), "{code}");
        }
    }

    fn vector(name: &str) -> Value {
        let text = match name {
            "first-enqueue" => {
                fixture!("phone-message-idempotency-v1/first-enqueue.json")
            }
            "repeat" => fixture!("phone-message-idempotency-v1/repeat.json"),
            "conflict" => fixture!("phone-message-idempotency-v1/conflict.json"),
            "attachment-first-enqueue" => {
                fixture!("phone-message-idempotency-v1/attachment-first-enqueue.json")
            }
            _ => fixture!("phone-message-idempotency-v1/transcript-page.json"),
        };
        serde_json::from_str(text).unwrap()
    }

    fn sent(id: &str, text: &str) -> Sent {
        Sent {
            computer: None,
            binding: None,
            id: id.into(),
            agent: "alf".into(),
            harness: "opencode".into(),
            session: "phone-target".into(),
            runner: None,
            attachment_model: None,
            readable: Readable::Ready,
            text: text.into(),
            files: Vec::new(),
            uploads: Vec::new(),
            steer: false,
            into_turn: false,
            at: 0,
            state: SendState::Sending,
            refusal: None,
            evidence: None,
            not_before: None,
            renew: false,
            promote: Promote::Not,
            ready: false,
            attempted: None,
            movement: None,
            waiting: None,
            model_list: None,
            uncertain: false,
            repeat_after_lost: false,
            missing: Vec::new(),
            resuming: None,
            listed: Listed::default(),
            replacement: None,
            earlier_ids: Vec::new(),
            pressed: None,
        }
    }

    /// Enter sends Occipital's `mode: "steer"` whenever the reader lets the
    /// app steer, whether or not the app has seen a turn running: a steer
    /// starts a turn when none runs, and the app's view of the turn can lag.
    /// A send after the turn names no mode, and a retry keeps the mode.
    /// "Send now" goes as Occipital's tagged request shows: the waiting
    /// message's own id and the press's id, for the chat's session.
    #[test]
    fn send_now_sends_the_tagged_request() {
        let sample: Value =
            serde_json::from_str(fixture!("phone-reader-promote-v1/01-promoted.request.json"))
                .unwrap();
        assert_eq!(sample["method"], Op::OccipitalPromoteSend.name());
        assert_eq!(Op::OccipitalPromoteSend.module(), "occipital");
        let key = ("opencode2".to_string(), "head-session".to_string());
        let mut sent = promote_params(&key, "msg-0b7c", "press-5e21a9c4-01");
        // The sample leaves out the optional harness; the app names it.
        assert_eq!(sent["harness"], "opencode2");
        sent.as_object_mut().unwrap().remove("harness");
        assert_eq!(sent, sample["params"]);
    }

    /// Each runner outcome in Occipital's samples reads as what it means,
    /// and each refusal says whether another press is offered.
    #[test]
    fn send_now_reads_every_tagged_outcome_and_refusal() {
        let replies: [(&str, &[u8]); 10] = [
            (
                "01-promoted",
                fixture_bytes!("phone-reader-promote-v1/01-promoted.json").as_slice(),
            ),
            (
                "02-repeat",
                fixture_bytes!("phone-reader-promote-v1/02-repeat.json").as_slice(),
            ),
            (
                "03-delivered",
                fixture_bytes!("phone-reader-promote-v1/03-delivered.json").as_slice(),
            ),
            (
                "04-no-active-run",
                fixture_bytes!("phone-reader-promote-v1/04-no-active-run.json").as_slice(),
            ),
            (
                "05-not-queued",
                fixture_bytes!("phone-reader-promote-v1/05-not-queued.json").as_slice(),
            ),
            (
                "06-unknown-message",
                fixture_bytes!("phone-reader-promote-v1/06-unknown-message.json").as_slice(),
            ),
            (
                "07-unsupported",
                fixture_bytes!("phone-reader-promote-v1/07-unsupported.json").as_slice(),
            ),
            (
                "08-harness-unsupported",
                fixture_bytes!("phone-reader-promote-v1/08-harness-unsupported.json").as_slice(),
            ),
            (
                "09-press-id-reused",
                fixture_bytes!("phone-reader-promote-v1/09-press-id-reused.json").as_slice(),
            ),
            (
                "10-not-authorized",
                fixture_bytes!("phone-reader-promote-v1/10-not-authorized.json").as_slice(),
            ),
        ];
        let reply = |name: &str| -> Vec<u8> {
            replies.iter().find(|(n, _)| *n == name).unwrap().1.to_vec()
        };
        for (name, outcome) in [
            ("01-promoted", Promoted::Promoted),
            ("02-repeat", Promoted::Promoted),
            ("03-delivered", Promoted::Delivered),
            ("04-no-active-run", Promoted::NoActiveRun),
            ("05-not-queued", Promoted::NotQueued),
        ] {
            assert_eq!(promote_outcome(Ok(reply(name))), Ok(outcome), "{name}");
        }
        for (name, again) in [
            ("06-unknown-message", false),
            ("07-unsupported", false),
            ("08-harness-unsupported", false),
            ("09-press-id-reused", true),
            ("10-not-authorized", false),
        ] {
            let refusal = CallError::Module(serde_json::from_slice(&reply(name)).unwrap());
            let failed = promote_outcome(Err(refusal)).unwrap_err();
            assert!(!failed.maybe_sent, "{name}: a refusal changed nothing");
            assert_eq!(failed.again, again, "{name}");
        }
        // An outcome this app doesn't know never counts as moved, and the
        // next press asks again under the same id.
        let unknown = promote_outcome(Ok(br#"{"result":{"outcome":"parked"}}"#.to_vec()));
        let failed = unknown.unwrap_err();
        assert!(failed.maybe_sent && failed.again, "{failed:?}");
    }

    /// `sender.promote` reads as Occipital's tagged replies show it: true
    /// on the newest page and the session's details where the runner offers
    /// "Send now" and the grant takes a steer, false (absent) otherwise.
    #[test]
    fn sender_promote_reads_from_the_tagged_session_replies() {
        use super::super::transcript::Sender;
        let details = |body: &str| -> Sender {
            let reply: Value = serde_json::from_str(body).unwrap();
            serde_json::from_value(reply["sender"].clone()).unwrap()
        };
        let page = details(fixture!(
            "phone-session-send-now-v1/newest-page-offered.json"
        ));
        assert!(page.promote, "the newest page offers it");
        let offered = details(fixture!("phone-session-send-now-v1/details-offered.json"));
        assert!(offered.promote && offered.steers());
        for body in [
            fixture!("phone-session-send-now-v1/details-runner-without-send-now.json"),
            fixture!("phone-session-send-now-v1/details-grant-without-steer.json"),
        ] {
            assert!(!details(body).promote, "{body}");
        }
    }

    /// A press whose answer was lost keeps its id for the next press; a new
    /// press after a refusal that changed nothing takes a new id; an answer
    /// ends the offer.
    #[test]
    fn send_now_keeps_a_lost_press_id_and_ends_on_an_answer() {
        let mut outbox = Outbox::default();
        outbox
            .sent
            .push(Sent::for_test("Look at the doc", SendState::Taken));
        let id = "client-1";
        let first = outbox.begin_promote(id).unwrap();
        assert_eq!(outbox.begin_promote(id), None, "a press on its way");
        let lost = PromoteFailed {
            reason: "no answer came back".into(),
            maybe_sent: true,
            again: true,
        };
        outbox.promoted(id, Err(lost));
        let second = outbox.begin_promote(id).unwrap();
        assert_eq!(
            second, first,
            "a lost press must be asked again under its id"
        );
        let clash = PromoteFailed {
            reason: "clash".into(),
            maybe_sent: false,
            again: true,
        };
        outbox.promoted(id, Err(clash));
        let third = outbox.begin_promote(id).unwrap();
        assert_ne!(third, first, "a refused press id is not used again");
        outbox.promoted(id, Ok(Promoted::Promoted));
        assert_eq!(
            outbox.get(id).unwrap().promote,
            Promote::Done(Promoted::Promoted)
        );
        assert_eq!(outbox.begin_promote(id), None, "nothing more to press");
        let mut other = Outbox::default();
        other.sent.push(Sent::for_test("x", SendState::Taken));
        other.begin_promote(id).unwrap();
        other.promoted(
            id,
            Err(PromoteFailed {
                reason: "unsupported".into(),
                maybe_sent: false,
                again: false,
            }),
        );
        assert_eq!(
            other.begin_promote(id),
            None,
            "a runner without it isn't asked again"
        );
    }

    #[test]
    fn a_message_steers_whenever_the_reader_allows_it() {
        let key: Key = ("opencode2".into(), "ses_busy".into());
        let send = |steer: bool, takes_steer: bool, in_turn: bool| {
            let chat = Stands {
                readable: Readable::Ready,
                takes_steer,
                in_turn,
            };
            new_sent("a", &key, "hi".into(), Vec::new(), 0, steer, Some(chat))
        };
        let idle = send(true, true, false);
        assert!(idle.steer, "no turn seen running still steers");
        assert!(
            !idle.into_turn,
            "a steer to an idle Fonso starts its own turn"
        );
        assert_eq!(params(&idle, "c1", &[]).1["mode"], "steer");
        let steered = send(true, true, true);
        assert!(steered.steer);
        assert!(steered.into_turn, "a steer while a run is active joins it");
        let (op, sent) = params(&steered, "c2", &[]);
        assert_eq!(op, Op::OccipitalSendMessage);
        assert_eq!(sent["mode"], "steer");
        // The same send again, as a retry, keeps the mode.
        assert_eq!(params(&steered, "c2", &[]).1["mode"], "steer");
        let queued = send(false, true, true);
        assert!(params(&queued, "c3", &[]).1.get("mode").is_none());
        // A reader that doesn't name steer gets no mode either.
        let refused = send(true, false, true);
        assert!(params(&refused, "c4", &[]).1.get("mode").is_none());
    }

    /// A steer and a queue send carry exactly what Occipital recorded for
    /// them, apart from the session's harness, which the app always names.
    #[test]
    fn steer_and_queue_sends_carry_what_occipital_recorded() {
        let recorded = |name: &str| -> Value {
            let text = match name {
                "01-steer" => fixture!("phone-reader-send-modes-v1/01-steer.request.json"),
                _ => fixture!("phone-reader-send-modes-v1/04-queue.request.json"),
            };
            serde_json::from_str::<Value>(text).unwrap()["params"].clone()
        };
        let key: Key = ("opencode2".into(), "head-session".into());
        let busy = Stands {
            readable: Readable::Ready,
            takes_steer: true,
            in_turn: true,
        };
        for (name, steer) in [("01-steer", true), ("04-queue", false)] {
            let want = recorded(name);
            let id = want["clientMessageId"].as_str().unwrap();
            let text = want["text"].as_str().unwrap().to_string();
            let sent = new_sent("a", &key, text, Vec::new(), 0, steer, Some(busy));
            let (op, mut got) = params(&sent, id, &[]);
            assert_eq!(op, Op::OccipitalSendMessage);
            assert_eq!(got["harness"], "opencode2");
            got.as_object_mut().unwrap().remove("harness");
            assert_eq!(got, want, "{name}");
        }
    }

    #[test]
    fn a_message_to_an_occipital_session_names_its_upload_by_path_as_recorded() {
        let request: Value = serde_json::from_str(fixture!(
            "phone-reader-upload-reference-v1/13-head-send.request.json"
        ))
        .unwrap();
        let placed: Value = serde_json::from_str(fixture!(
            "phone-reader-upload-reference-v1/12-head-upload-finish.json"
        ))
        .unwrap();
        let text = |key: &str| request[key].as_str().unwrap().to_string();
        let (typed, _) = text("text")
            .split_once("\n\nUploaded file: ")
            .map(|(typed, path)| (typed.to_string(), path.to_string()))
            .unwrap();
        let mut sent = sent(&text("clientMessageId"), &typed);
        sent.harness = text("harness");
        sent.session = text("session");
        sent.readable = Readable::Ready;
        sent.files =
            vec![crate::attachments::stage("probe-image.png", b"not an image".to_vec()).unwrap()];
        let path = placed["result"]["path"].as_str().unwrap().to_string();
        let (op, params) = params(&sent, &sent.id, &[Upload::Done(path)]);
        assert_eq!(op, Op::OccipitalSendMessage);
        assert_eq!(
            params, request,
            "Occipital takes no parts, only the path in the text"
        );
    }

    #[test]
    fn a_send_to_a_session_a_runner_hosts_goes_to_occipital_as_recorded() {
        let request: Value =
            serde_json::from_str(fixture!("phone-reader-stop-v1/51-stop-send.request.json"))
                .unwrap();
        let text = |key: &str| request[key].as_str().unwrap().to_string();
        let mut sent = sent(&text("clientMessageId"), &text("text"));
        sent.harness = text("harness");
        sent.session = text("session");
        sent.readable = Readable::Ready;
        let (op, params) = params(&sent, &sent.id, &[]);
        assert_eq!(
            (op.module(), op.name()),
            ("occipital", "session.enqueue_user_message")
        );
        assert_eq!(params, request);
        let reply: Value =
            serde_json::from_str(fixture!("phone-reader-stop-v1/51-stop-send.json")).unwrap();
        assert_eq!(
            outcome(Ok(serde_json::to_vec(&reply).unwrap())),
            SendState::Taken
        );
    }

    /// A send that never left this computer waits for Occipital, to go
    /// again under its id.
    #[test]
    fn a_refusal_is_final_a_lost_answer_unknown_and_one_that_never_left_waits() {
        let refusal = &vector("conflict")["refusal"];
        let body = subc_protocol::ErrorBody::new(
            refusal["code"].as_str().unwrap(),
            refusal["message"].as_str().unwrap(),
        );
        assert!(
            matches!(outcome(Err(CallError::Module(body))), SendState::HostRefused(Some(reason)) if reason.contains("matches an earlier one"))
        );
        // Occipital's `enqueue_not_authorized` is the runner's refusal, so the
        // sentence names the runner, and it is final.
        let runner = subc_protocol::ErrorBody::new(
            "enqueue_not_authorized",
            "the runner answered scope_owner_mismatch",
        );
        assert!(matches!(
            outcome(Err(CallError::Module(runner))),
            SendState::HostRefused(Some(reason)) if reason == "This Fonso\u{2019}s runner refused the message."
        ));
        let lost = CallError::OutcomeUnknown("connection reset".into());
        assert!(matches!(outcome(Err(lost)), SendState::Unknown(_)));
        let never = subc_protocol::FrameBuildError::BodyExceedsMax {
            body_len: 2,
            max: 1,
        }
        .into();
        assert!(matches!(outcome(Err(never)), SendState::TryLater(_)));
    }

    #[test]
    fn chat_route_dead_may_have_left() {
        assert!(
            matches!(
                outcome(Err(super::super::route_dead_for_test())),
                SendState::Unknown(_)
            ),
            "a dead route does not prove that the chat message never left"
        );
    }

    #[test]
    fn ids_are_unique_and_within_cores_limits() {
        let (a, b) = (new_id(), new_id());
        assert_ne!(a, b);
        assert!(
            a.len() <= 64
                && a.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
            "{a}"
        );
    }

    fn prompt_sample(name: &str) -> Value {
        let text = match name {
            "send" => fixture!("phone-uploads-prompt-v3/04-send.request.json"),
            "alone" => fixture!("phone-uploads-prompt-v3/11-send-photo-alone.request.json"),
            _ => unreachable!(),
        };
        let request: Value = serde_json::from_str(text).unwrap();
        request["params"].clone()
    }

    /// A message to Occipital as `recorded` names it, with one file held for
    /// the prompt.
    fn to_occipital(recorded: &Value, media_only: bool) -> (Sent, Vec<Upload>) {
        let part = &recorded["parts"][0];
        let mut sent = sent(
            recorded["clientMessageId"].as_str().unwrap(),
            recorded["text"].as_str().unwrap(),
        );
        sent.readable = Readable::Ready;
        sent.harness = "opencode2".into();
        sent.session = recorded["session"].as_str().unwrap().into();
        sent.files = vec![Staged {
            name: part["filename"].as_str().unwrap().into(),
            mime: part["mime"].as_str().unwrap().into(),
            bytes: Arc::from(&b"png"[..]),
        }];
        let held = Upload::Held {
            attachment: part["attachment_id"].as_str().unwrap().into(),
            upload: part["attachment_id"].as_str().unwrap().into(),
            media_only: Some(media_only),
            checks_folder_until: None,
            refused: None,
        };
        (sent, vec![held])
    }

    #[test]
    fn held_uploads_wait_for_the_runner_and_only_the_failed_message_can_be_retried() {
        let first = fixture_bytes!("phone-uploads-held-v1/04-send-held.json");
        let mixed = fixture_bytes!("phone-uploads-held-v1/08-send-mixed-held.json");
        let held = listed(fixture_bytes!("phone-uploads-held-v1/05-details-held.json"));
        assert_eq!(held.len(), 1);
        assert!(held[0].held());
        let mut outbox = Outbox::default();
        for bytes in [first.as_slice(), mixed.as_slice()] {
            let body: Value = super::super::decode(bytes).unwrap();
            let id = body["clientMessageId"].as_str().unwrap();
            let mut message = sent(id, "");
            message.state = outcome(Ok(bytes.to_vec()));
            assert_eq!(message.state, SendState::Held);
            outbox.sent.push(message);
            assert_eq!(outbox.retry(id), None);
        }
        let rows = listed(fixture_bytes!(
            "phone-uploads-held-v1/09-details-unsent.json"
        ));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].client_message_id, held[0].client_message_id);
        assert_eq!(rows[1].reason.as_deref(), Some("media_unsupported"));
        for row in &rows {
            assert_eq!(
                outbox.apply_queue_entry(&row.client_message_id, row, 0),
                None
            );
        }
        let first = &rows[0].client_message_id;
        let mixed = &rows[1].client_message_id;
        let duplicate = fixture_bytes!("phone-uploads-held-v1/06-send-repeat.json");
        assert_eq!(outcome(Ok(duplicate.to_vec())), SendState::Taken);
        assert_eq!(outbox.get(first).unwrap().state, SendState::Taken);
        assert!(outbox.retry(first).is_none());
        let failed = outbox.get(mixed).unwrap();
        assert!(matches!(failed.state, SendState::NotSent(_)));
        assert!(!failed.resends());
        let retry = outbox.retry(mixed).unwrap();
        assert_ne!(&retry, mixed);
        assert!(outbox.retry(mixed).is_none());
        let immediate = fixture_bytes!("phone-uploads-held-v1/13-send-refused-at-once.json");
        assert!(turned_away(&Err(CallError::Module(
            serde_json::from_slice(immediate).unwrap()
        ))));
    }

    #[test]
    fn a_file_held_for_the_prompt_rides_in_the_message_as_occipital_recorded() {
        for (name, media_only) in [("send", false), ("alone", true)] {
            let recorded = prompt_sample(name);
            let (sent, uploads) = to_occipital(&recorded, media_only);
            let (op, mut params) = params(&sent, &sent.id, &uploads);
            assert_eq!(op, Op::OccipitalSendMessage);
            // The phone's route names no harness; the app names its session's.
            assert_eq!(params["harness"], "opencode2");
            params.as_object_mut().unwrap().remove("harness");
            assert_eq!(params, recorded, "{name}");
        }
    }

    #[test]
    fn a_message_of_files_alone_uses_paths_only_when_the_runner_requires_text() {
        let (sent, uploads) = to_occipital(&prompt_sample("alone"), false);
        assert!(
            needs_paths(&sent.text, &uploads),
            "Occipital would refuse it"
        );
        let (_, uploads) = to_occipital(&prompt_sample("alone"), true);
        assert!(!needs_paths("", &uploads));
        let (_, uploads) = to_occipital(&prompt_sample("send"), false);
        assert!(!needs_paths("What's wrong in this screenshot?", &uploads));
        // A file named by its path needs nothing more.
        assert!(!needs_paths("", &[Upload::Done("/a".into())]));
    }

    #[test]
    fn unknown_support_for_files_alone_survives_saving_the_upload() {
        let (sent, mut uploads) = to_occipital(&prompt_sample("alone"), false);
        let Upload::Held { media_only, .. } = &mut uploads[0] else {
            panic!("the photo is held for the prompt")
        };
        *media_only = None;
        let saved = serde_json::to_vec(&uploads).unwrap();
        let restored: Vec<Upload> = serde_json::from_slice(&saved).unwrap();
        assert!(
            !needs_paths(&sent.text, &restored),
            "unknown is not a refusal"
        );
        let (_, body) = params(&sent, &sent.id, &restored);
        assert_eq!(body["parts"], prompt_sample("alone")["parts"]);
        assert_eq!(body["text"], "");
    }

    #[test]
    fn a_file_the_model_turns_away_is_sent_again_by_path() {
        let refusal = |bytes: &[u8]| -> Result<Vec<u8>, CallError> {
            Err(CallError::Module(serde_json::from_slice(bytes).unwrap()))
        };
        assert!(turned_away(&refusal(fixture_bytes!(
            "phone-uploads-prompt-v3/06-send-media_unsupported.json"
        ))));
        assert!(turned_away(&refusal(fixture_bytes!(
            "phone-uploads-prompt-v3/09-send-media_too_large.json"
        ))));
        assert!(turned_away(&refusal(fixture_bytes!(
            "phone-uploads-prompt-v3/refusal-files_need_text-files-alone.json"
        ))));
        // A malformed part tells us nothing about the model's capabilities.
        assert!(!turned_away(&refusal(fixture_bytes!(
            "phone-uploads-files-need-text-v1/05-send-malformed-control.json"
        ))));
        // The second send names the placed file by its path, with no parts.
        let (sent, mut uploads) = to_occipital(&prompt_sample("send"), false);
        let placed: Value =
            serde_json::from_str(fixture!("phone-uploads-prompt-v3/07-place.json")).unwrap();
        let path = placed["result"]["path"].as_str().unwrap().to_string();
        uploads[0] = Upload::Done(path.clone());
        let (_, params) = params(&sent, "again", &uploads);
        assert_eq!(params["clientMessageId"], "again");
        assert!(params.get("parts").is_none());
        let text = params["text"].as_str().unwrap();
        assert!(text.ends_with(&format!("Uploaded file: {path}")), "{text}");
    }

    #[test]
    fn a_delivery_under_a_new_id_moves_the_message_to_it() {
        let mut outbox = Outbox::default();
        outbox.sent.push(sent("first", "hi"));
        outbox.apply_delivery(
            "first",
            Delivery {
                state: SendState::Taken,
                refusal: None,
                uploads: Vec::new(),
                id: "again".into(),
                wait: None,
                renew: false,
                holder_changed: false,
                unreachable: false,
                for_now: None,
            },
        );
        assert!(outbox.get("first").is_none());
        assert_eq!(outbox.get("again").unwrap().state, SendState::Taken);
        for id in ["first", "again"] {
            assert_eq!(outbox.sent_as(id).unwrap().id, "again");
        }
        assert!(outbox.sent_as("another").is_none());
    }

    /// Occipital's recorded refusal of a send while the model's accounts are busy.
    fn account_wait_sample(name: &str) -> CallError {
        let raw = match name {
            "01" => fixture!("phone-reader-account-wait-v1/01-limit-retry-and-reset.json"),
            "02" => fixture!("phone-reader-account-wait-v1/02-limit-reset-only.json"),
            "busy" => fixture!("phone-reader-capacity-wait-v1/05-send-refused.json"),
            _ => fixture!("phone-reader-account-wait-v1/03-selection-retry.json"),
        };
        let reply: Value = serde_json::from_str(raw).unwrap();
        let mut body = subc_protocol::ErrorBody::new(
            reply["code"].as_str().unwrap(),
            reply["message"].as_str().unwrap(),
        );
        body.detail = Some(reply["detail"].clone());
        CallError::Module(body)
    }

    #[test]
    fn an_account_wait_says_so_and_holds_try_again_for_the_time_named() {
        let words = |name: &str| match outcome(Err(account_wait_sample(name))) {
            SendState::TryLater(reason) => reason,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            words("01"),
            "this Fonso\u{2019}s model accounts are at their limit"
        );
        assert_eq!(
            words("03"),
            "no model account could be chosen for this Fonso just now"
        );
        assert_eq!(
            words("busy"),
            "this Fonso\u{2019}s model account is busy with other replies"
        );
        let wait = |name: &str| account_wait(&Err(account_wait_sample(name)));
        assert_eq!(wait("01"), Some(Duration::from_secs(120)));
        assert_eq!(wait("02"), Some(Duration::from_secs(90)));
        assert_eq!(wait("03"), Some(Duration::from_secs(30)));
        assert_eq!(wait("busy"), Some(Duration::from_secs(30)));
        // Any other refusal leaves Try again as it was.
        let other = CallError::Module(subc_protocol::ErrorBody::new("not_found", "gone"));
        assert_eq!(account_wait(&Err(other)), None);

        let mut outbox = Outbox::default();
        outbox.sent.push(Sent::for_test("hi", SendState::Sending));
        let id = outbox.sent[0].id.clone();
        outbox.apply_delivery(
            &id,
            Delivery {
                state: outcome(Err(account_wait_sample("01"))),
                refusal: None,
                uploads: Vec::new(),
                id: id.clone(),
                wait: wait("01"),
                renew: false,
                holder_changed: false,
                unreachable: false,
                for_now: None,
            },
        );
        let held = outbox
            .get(&id)
            .unwrap()
            .not_before
            .expect("Try again waits");
        assert!(held > now_ms() + 110_000, "{held}");
        assert!(
            outbox.retry(&id).is_none(),
            "Try again sent it before the accounts freed"
        );
        outbox.sent[0].not_before = Some(now_ms() - 1);
        assert!(outbox.retry(&id).is_some());
        assert_eq!(outbox.get(&id).unwrap().not_before, None);
    }

    /// A refusal waiting won't help, even one whose text names a wait, says
    /// so and holds nothing (`phone-reader-account-wait-v2`, files 04 and 08).
    #[test]
    fn a_final_account_refusal_holds_no_wait() {
        for raw in [
            fixture!("phone-reader-account-wait-v2/04-selection-final.json"),
            fixture!("phone-reader-account-wait-v2/08-unknown-routing-code-final.json"),
        ] {
            let reply: Value = serde_json::from_str(raw).unwrap();
            let mut body = subc_protocol::ErrorBody::new(
                reply["code"].as_str().unwrap(),
                reply["message"].as_str().unwrap(),
            );
            body.detail = Some(reply["detail"].clone());
            let refused = Err(CallError::Module(body));
            assert_eq!(account_wait(&refused), None);
            assert_eq!(
                outcome(refused),
                SendState::NotSent("there is no model account this Fonso may use".into())
            );
        }
    }

    #[test]
    fn the_recorded_spending_change_stops_both_a_send_and_a_queued_message() {
        let direct: Value =
            serde_json::from_str(fixture!("chat-list-spending-placement-v1/direct.json")).unwrap();
        let mut body = subc_protocol::ErrorBody::new(
            direct["code"].as_str().unwrap(),
            direct["message"].as_str().unwrap(),
        );
        body.detail = Some(direct["detail"].clone());
        let refused = Err(CallError::Module(body));
        assert_eq!(account_wait(&refused), None);
        let words = after_not_sent(&alfonso_chat::spend_pause::different_cost(
            sentences::Language::English,
        ));
        assert_eq!(outcome(refused), SendState::NotSent(words.clone()));

        let row =
            serde_json::from_str(fixture!("chat-list-spending-placement-v1/queued.json")).unwrap();
        let queued = QueuedSend::of_entry(&row).unwrap();
        let mut message = Sent::for_test("hello", SendState::Taken);
        assert_eq!(
            end_queued(&mut message, &queued, queued.ended_at_ms.unwrap()),
            None
        );
        assert_eq!(message.state, SendState::NotSent(words));
        assert_eq!(message.not_before, None);
    }

    #[test]
    fn a_changed_spending_check_never_sets_a_retry_deadline() {
        let mut body = subc_protocol::ErrorBody::new("runner_refused", "");
        body.detail = Some(
            serde_json::json!({"class":"final", "runnerCode":"account_selection_final", "cause":"spending_placement_changed"}),
        );
        let refused = Err(CallError::Module(body));
        assert_eq!(account_wait(&refused), None);
        let words = after_not_sent(&alfonso_chat::spend_pause::different_cost(
            sentences::Language::English,
        ));
        assert_eq!(outcome(refused), SendState::NotSent(words.clone()));
        let mut entry = listed(fixture!(
            "phone-reader-account-wait-v2/05-queued-limit.json"
        ))
        .remove(0);
        entry.runner_code = Some("account_selection_final".into());
        entry.cause = Some("spending_placement_changed".into());
        let mut message = Sent::for_test("hi", SendState::Taken);
        let ended = entry.ended_at_ms.unwrap();
        assert_eq!(end_queued(&mut message, &entry, ended), None);
        assert_eq!(message.state, SendState::NotSent(words));
        assert_eq!(message.not_before, None);
    }

    /// A message Occipital took and held for the next turn, which the runner
    /// then turned away when the turn came (`phone-reader-account-wait-v2`,
    /// files 05 to 07), never reaches the chat. It shows as not sent once the
    /// reader lists it so; after a wait on the model's accounts Try again
    /// comes back at the time named, counted from when the send ended. Try
    /// again sends the words as a new message under a new id: the ended send
    /// would answer a repeat under its own id with the same ending.
    #[test]
    fn a_held_message_turned_away_at_its_turn_goes_again_as_a_new_message() {
        for (raw, wait) in [
            (
                fixture!("phone-reader-account-wait-v2/05-queued-limit.json"),
                Some(120_000),
            ),
            (
                fixture!("phone-reader-account-wait-v2/06-queued-selection.json"),
                Some(30_000),
            ),
            // The account was busy with other replies when the turn came.
            (
                fixture!("phone-reader-capacity-wait-v1/04-queued-unsent.json"),
                Some(60_000),
            ),
            (
                fixture!("phone-reader-account-wait-v2/07-queued-final.json"),
                None,
            ),
        ] {
            let entry = listed(raw)[0].clone();
            let mut outbox = Outbox::default();
            let mut sent = Sent::for_test("hi", SendState::Taken);
            sent.id = entry.client_message_id.clone();
            outbox.sent.push(sent);
            // A second past its end, Try again waits out the rest.
            let ended = entry.ended_at_ms.unwrap();
            let held = outbox.apply_queue_entry(&entry.client_message_id, &entry, ended + 1_000);
            assert_eq!(held, wait.map(|ms| Duration::from_millis(ms - 1_000)));
            let shown = outbox.get(&entry.client_message_id).unwrap();
            match &shown.state {
                SendState::TryLater(words) if wait.is_some() => {
                    assert!(words.contains("model account"))
                }
                SendState::NotSent(words) if wait.is_none() => {
                    assert!(words.contains("model account"))
                }
                state => panic!("unexpected queued account refusal: {state:?}"),
            }
            assert_eq!(shown.not_before, wait.map(|ms| ended + ms as i64));
            if wait.is_some() {
                // The sample ended long ago; as if it had just ended, Try
                // again holds until the wait is over.
                outbox.sent[0].not_before = Some(now_ms() + 60_000);
                assert!(
                    outbox.retry(&entry.client_message_id).is_none(),
                    "sent before the wait"
                );
                outbox.sent[0].not_before = Some(now_ms() - 1);
            }
            let goes_as = outbox.retry(&entry.client_message_id).expect("Try again");
            assert_ne!(
                goes_as, entry.client_message_id,
                "a repeat under the ended send's id"
            );
            assert_eq!(outbox.sent[0].id, goes_as);
            assert_eq!(outbox.sent[0].state, SendState::Sending);
            // The new message is no longer the listed one.
            outbox.sent[0].state = SendState::Taken;
            outbox.apply_queue_entry(&entry.client_message_id, &entry, ended);
            assert_eq!(outbox.sent[0].state, SendState::Taken);
        }
    }

    /// A send the runner proved never reached the agent's host
    /// (`phone-reader-send-not-delivered-v1`) shows as not sent in plain
    /// words, whether Occipital refused it at once or listed it after
    /// holding it. Refused at once for good (`terminal`), Try again sends
    /// the words as a new message, since the old id would be refused the
    /// same way; any other refusal is tried again under its own id.
    #[test]
    fn a_send_proved_never_delivered_goes_again_as_a_new_message() {
        let refused = || {
            Ok(fixture_bytes!("phone-reader-send-not-delivered-v1/01-send-refused.json").to_vec())
        };
        let words = "this Fonso\u{2019}s host didn\u{2019}t come back in time";
        assert_eq!(outcome(refused()), SendState::NotSent(words.into()));
        assert!(final_refusal(&refused()));
        let taken = || Ok(br#"{"result":{"ok":true}}"#.to_vec());
        assert!(!final_refusal(&taken()), "a send taken isn't refused");
        for (renew, new_id) in [(final_refusal(&refused()), true), (false, false)] {
            let mut outbox = Outbox::default();
            outbox.sent.push(Sent::for_test("hi", SendState::Sending));
            outbox.apply_delivery(
                "client-1",
                Delivery {
                    state: outcome(refused()),
                    refusal: None,
                    uploads: Vec::new(),
                    id: "client-1".into(),
                    wait: None,
                    renew,
                    holder_changed: false,
                    unreachable: false,
                    for_now: None,
                },
            );
            let goes_as = outbox.retry("client-1").expect("Try again");
            assert_eq!(goes_as != "client-1", new_id, "renew {renew}");
        }
        let queued = listed(fixture_bytes!(
            "phone-reader-send-not-delivered-v1/02-newest-page.json"
        ));
        let entry = &queued[0];
        assert_eq!(entry.state, "unsent");
        assert_eq!(unsent_words(entry), words);
    }

    /// A message that waited behind a run its runner stopped
    /// (`phone-reader-run-stopped-v1`, `phone-reader-media-limit-v1`) is
    /// listed unsent with the run's code and no wait. The run's own ending
    /// names the cause, so the message reads as plainly undelivered.
    #[test]
    fn a_message_behind_a_run_its_runner_stopped_reads_by_its_reason() {
        for (sample, code) in [
            (
                fixture_bytes!("phone-reader-media-limit-v1/03-unsent-media-limit.json").as_slice(),
                "media_limit_exceeded",
            ),
            (
                fixture_bytes!("phone-reader-run-stopped-v1/03-unsent-output-limit.json")
                    .as_slice(),
                "output_limit",
            ),
            (
                fixture_bytes!("phone-reader-run-stopped-v1/04-unsent-tool-loop.json").as_slice(),
                "tool_loop",
            ),
        ] {
            let body: serde_json::Value = serde_json::from_slice(sample).unwrap();
            let entry: QueuedSend = serde_json::from_value(body["queuedSends"][0].clone()).unwrap();
            assert!(entry.unsent(), "{code}");
            assert_eq!(entry.runner_code.as_deref(), Some(code));
            assert_eq!(entry.retry_after_ms, None, "{code}");
            assert_eq!(unsent_words(&entry), "it was never delivered", "{code}");
        }
    }

    /// A message whose turn never began, because the Credential Vault of the
    /// Fonso's computer stayed away, names it. A page of the chat gives the
    /// code beside the reason, the chat's one list in its place.
    #[test]
    fn a_message_that_waited_for_the_vault_names_it() {
        let mut entry: serde_json::Value = serde_json::from_slice::<serde_json::Value>(
            fixture_bytes!("phone-reader-run-stopped-v1/04-unsent-tool-loop.json"),
        )
        .unwrap()["queuedSends"][0]
            .take();
        for (runner_code, reason) in [
            (Some(VAULT_UNAVAILABLE), "error"),
            (None, VAULT_UNAVAILABLE),
        ] {
            entry["runnerCode"] = runner_code.into();
            entry["reason"] = reason.into();
            let entry: QueuedSend = serde_json::from_value(entry.clone()).unwrap();
            assert_eq!(
                unsent_words(&entry),
                "the Credential Vault on the Fonso\u{2019}s computer couldn\u{2019}t be reached"
            );
        }
    }

    /// A message the agent's host refused for good
    /// (`phone-reader-send-host-refused-v1`) shows as couldn't be sent, with
    /// the phone's reason line when the runner named a cause it knows, and
    /// is never sent again as it is: refused at once or listed later, it
    /// offers no Try again. Edit takes it back to the message box, out of
    /// the sent messages.
    #[test]
    fn a_message_the_host_refused_for_good_is_never_sent_again_as_it_is() {
        let refused = || {
            Ok(fixture_bytes!("phone-reader-send-host-refused-v1/01-send-refused.json").to_vec())
        };
        assert_eq!(outcome(refused()), SendState::HostRefused(None));
        let mut outbox = Outbox::default();
        outbox.sent.push(Sent::for_test("hi", outcome(refused())));
        assert_eq!(outbox.retry("client-1"), None, "Try again can't succeed");

        let queued = listed(fixture_bytes!(
            "phone-reader-send-host-refused-v1/02-newest-page.json"
        ));
        let entry = &queued[0];
        assert_eq!(entry.cause.as_deref(), Some("attachment_unreadable"));
        let mut outbox = Outbox::default();
        let mut sent = Sent::for_test("read this", SendState::Taken);
        sent.id = entry.client_message_id.clone();
        outbox.sent.push(sent);
        assert_eq!(outbox.apply_queue_entry("c-unsent", entry, 0), None);
        assert_eq!(
            outbox.sent[0].state,
            SendState::HostRefused(Some(
                "The Fonso\u{2019}s host can\u{2019}t read a file in this message.".into()
            ))
        );
        assert_eq!(outbox.retry("c-unsent"), None, "Try again can't succeed");
        let unnamed = QueuedSend {
            cause: Some("a_cause_this_app_does_not_know".into()),
            ..entry.clone()
        };
        assert_eq!(host_refused_words(unnamed.cause.as_deref()), None);

        outbox.edit("c-unsent");
        assert!(
            outbox.sent.is_empty(),
            "an edited message still shows as sent"
        );
        assert!(outbox.take_editing("someone else").is_empty());
        let taken = outbox.take_editing("a");
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].text, "read this");
        assert!(outbox.editing.is_empty());
    }

    /// A send to a chat its owner released (`phone-reader-send-released-v1`)
    /// couldn't be sent, with or without the time the chat is deleted, and
    /// nothing sends it again: the chat takes no message until it is
    /// deleted, and one sent afterwards would start an empty chat under the
    /// old name. Its line says the chat is ending, and when it is deleted.
    #[test]
    fn a_send_to_a_released_chat_is_never_sent_again() {
        let refused = |body: &[u8]| -> Result<Vec<u8>, CallError> {
            Err(CallError::Module(serde_json::from_slice(body).unwrap()))
        };
        let timed = || {
            refused(fixture_bytes!(
                "phone-reader-send-released-v1/01-send-released.json"
            ))
        };
        let untimed = || {
            refused(fixture_bytes!(
                "phone-reader-send-released-v1/02-send-released-no-time.json"
            ))
        };
        let at = 1_795_394_242_735;
        assert_eq!(outcome(timed()), SendState::Released(Some(at)));
        assert_eq!(outcome(untimed()), SendState::Released(None));
        for state in [outcome(timed()), outcome(untimed())] {
            let mut outbox = Outbox::default();
            outbox
                .sent
                .push(Sent::for_test("Is the release ready?", state));
            assert_eq!(outbox.retry("client-1"), None, "it can never be taken");
        }
        let (day, clock) = (crate::model::day, crate::model::clock);
        assert_eq!(
            released_words(Some(at), at - 60_000, crate::clock::Zone::Local),
            format!(
                "This chat is ending. It takes no new messages and is deleted at {}.",
                clock(at, crate::clock::Zone::Local)
            )
        );
        let days_before = at - 3 * 24 * 3_600_000;
        assert_eq!(
            released_words(Some(at), days_before, crate::clock::Zone::Local),
            format!(
                "This chat is ending. It takes no new messages and is deleted at {} {}.",
                day(at, crate::clock::Zone::Local),
                clock(at, crate::clock::Zone::Local)
            )
        );
        assert_eq!(
            released_words(None, at, crate::clock::Zone::Local),
            "This chat is ending. It takes no new messages."
        );
    }

    /// A send refused because the Alfonso is moving to another computer
    /// (`phone-reader-send-moved-v2`) keeps its id until the move ends:
    /// Occipital took none of it. One refused because the Alfonso now lives on another computer,
    /// whether Occipital or the runner says so, with or without the new
    /// computer's id, can never be taken here: it offers no Try again.
    #[test]
    fn a_moving_send_keeps_its_id_but_a_moved_send_cannot_retry_here() {
        let refused = |body: &[u8]| -> Result<Vec<u8>, CallError> {
            Err(CallError::Module(serde_json::from_slice(body).unwrap()))
        };
        let moving = || {
            refused(fixture_bytes!(
                "phone-reader-send-moved-v2/01-send-moving.json"
            ))
        };
        assert_eq!(outcome(moving()), SendState::Moving);
        let mut outbox = Outbox::default();
        outbox
            .sent
            .push(Sent::for_test("Is the release ready?", outcome(moving())));
        let goes_as = outbox
            .retry("client-1")
            .expect("the authorized send can go again");
        assert_eq!(
            goes_as, "client-1",
            "a moving send must keep its original client message id"
        );
        assert_eq!(outbox.sent[0].state, SendState::Sending);
        for body in [
            &fixture_bytes!("phone-reader-send-moved-v2/02-send-moved-here.json")[..],
            &fixture_bytes!("phone-reader-send-moved-v2/03-send-runner-moved.json")[..],
            &fixture_bytes!("phone-reader-send-moved-v2/04-send-runner-moved-no-holder.json")[..],
        ] {
            assert_eq!(outcome(refused(body)), SendState::Elsewhere);
            let mut outbox = Outbox::default();
            outbox.sent.push(Sent::for_test(
                "Is the release ready?",
                outcome(refused(body)),
            ));
            assert_eq!(
                outbox.retry("client-1"),
                None,
                "Try again here can't succeed"
            );
        }
    }

    #[test]
    fn archived_chat_send_keeps_the_words_for_edit_or_delete() {
        let body = fixture_bytes!("phone-reader-archived-v1/03-send-archived.json");
        let state = outcome(Err(CallError::Module(
            serde_json::from_slice(body).unwrap(),
        )));
        assert_eq!(
            state,
            SendState::Archived,
            "detail.archive must not be treated as a moved chat"
        );
        let mut outbox = Outbox::default();
        outbox
            .sent
            .push(Sent::for_test("Is the release ready?", state));
        let sent = &outbox.sent[0];
        let standing = standing(
            sent,
            None,
            || Some("Casey"),
            || None,
            |_| String::new(),
            (0, || 0),
            Default::default(),
        );
        assert_eq!(standing.reason.as_deref(), Some("Casey is archived."));
        assert_eq!(
            standing.choices().collect::<Vec<_>>(),
            [Choice::Edit, Choice::Delete]
        );
        assert_eq!(outbox.retry("client-1"), None);
        outbox.edit("client-1");
        assert_eq!(outbox.editing[0].text, "Is the release ready?");
    }

    /// Each state Occipital lists a person's send in, from one real page
    /// (`phone-reader-send-unknown-v1`). One the runner couldn't hand
    /// to a host shows as not sent, in words, and Try again sends it as a new
    /// message. One handed on but not confirmed shows as possibly not
    /// arrived, and nothing sends it again. One still held stays sent.
    #[test]
    fn a_send_listed_unknown_is_never_sent_again() {
        let rows = listed(fixture!("phone-reader-send-unknown-v1/01-newest-page.json"));
        let mut outbox = Outbox::default();
        for id in ["c-unsent", "c-unknown", "c-queued"] {
            let mut sent = Sent::for_test("hi", SendState::Taken);
            sent.id = id.into();
            outbox.sent.push(sent);
        }
        for entry in &rows {
            let wait = outbox.apply_queue_entry(&entry.client_message_id, entry, now_ms());
            assert_eq!(wait, None);
        }
        let state = |outbox: &Outbox, id: &str| outbox.get(id).unwrap().state;
        assert_eq!(
            state(&outbox, "c-unsent"),
            SendState::NotSent("this Fonso\u{2019}s host didn\u{2019}t come back in time".into())
        );
        assert_eq!(state(&outbox, "c-unknown"), SendState::Unconfirmed);
        assert_eq!(state(&outbox, "c-queued"), SendState::Taken);
        assert_eq!(
            outbox.retry("c-unknown"),
            None,
            "an unconfirmed send went again"
        );
        assert_eq!(state(&outbox, "c-unknown"), SendState::Unconfirmed);
        let again = outbox
            .retry("c-unsent")
            .expect("Try again on a send never handed over");
        assert_ne!(again, "c-unsent", "a repeat under the ended send's id");
    }

    /// A send still held for the next turn, or one already delivered and
    /// gone from the list, shows as sent; the reader's other reasons for
    /// ending a send read in plain words (`phone-reader-queued-sends-v1`).
    #[test]
    fn only_a_send_listed_as_ended_shows_as_not_sent() {
        let queued = listed(fixture!(
            "phone-reader-queued-sends-v1/10-unsent-entries.synthetic.json"
        ));
        let mut outbox = Outbox::default();
        for entry in &queued {
            let mut sent = Sent::for_test("hi", SendState::Taken);
            sent.id = entry.client_message_id.clone();
            outbox.sent.push(sent);
        }
        for entry in &queued {
            let wait = outbox.apply_queue_entry(&entry.client_message_id, entry, now_ms());
            assert_eq!(wait, None);
        }
        let words: Vec<String> = outbox
            .sent
            .iter()
            .filter_map(|sent| match &sent.state {
                SendState::NotSent(words) => Some(words.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            words,
            [
                "it waited too long to be delivered",
                "it was never delivered"
            ]
        );
    }
}
