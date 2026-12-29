//! Confirming the shared settings once more after this computer's approval
//! key was replaced.
//!
//! What the person signed with the earlier key stays on their computers. A
//! computer that is added later refuses it, because that key is gone, and
//! would then work without a spending limit and say nothing. So the person
//! sees each such setting with its value, takes out what they don't
//! recognise, and one press signs the others with the new key.
//!
//! One press is one operation at the input gate: every record to sign and the
//! key. Then this computer checks that it's the person, and signs the settings
//! separately unless every computer can read a list signed as one. Only once
//! all signatures are there does each setting go out,
//! as a shared setting saved in Budgets does. Nothing goes twice. What has no
//! answer is looked for once in what this computer holds, and what isn't
//! found stays to be confirmed by a new press on newly prepared records.
//!
//! The rules here decide each step and make no call themselves.

use std::collections::BTreeSet;
use std::sync::{Arc, Weak};
use std::time::Instant;

use serde_json::Value;
use subc_client_rs::CallError;
use subc_control::config::{ConfigFleetRenewal, ConfigFleetSubject};

use crate::approval_registration::{Rules as Registration, SigningKey};
use crate::gate::{self, Gate, Operation};
use crate::vault_card_approval::SignError;
use crate::wire::Request;
use crate::wire::health::ModuleNames;
use crate::wire::paired_approval::local::LocalStatus;
use crate::wire::setting_status::renewal::Unread;
use crate::wire::setting_status::{
    PlanBinding, PublishDisposition, SettingTexts, Signatures, Signer, StatusEvidence,
    ValidatedPlan, decode_publish_reply,
};

pub mod sample;
#[cfg(test)]
mod tests;

/// The most settings one press confirms.
pub const AT_ONCE: usize = 64;

/// The operation's kind at the input gate.
pub const KIND: &str = "fleet.settings_renew";

/// One shared setting, checked, with the value that would be signed.
pub struct Setting {
    pub module: String,
    pub pointer: String,
    pub value: Value,
    subject: String,
    plan: ValidatedPlan,
}

/// The settings of one reading, and the key they were checked for. What one
/// press signs all comes from one of these.
pub struct Round {
    settings: Vec<Setting>,
    later: usize,
    /// Left out: a record that doesn't agree with itself, or a setting that
    /// can't be put in words. Nobody can say yes to what they can't read.
    unshown: usize,
    /// None for a picture's settings, which nothing can sign.
    key: Option<SigningKey>,
}

impl Round {
    /// `found`, each setting once, as `rules` could have them signed now;
    /// none while no key of this computer's own store is registered. The
    /// Credential Vault signs no shared setting, so a key it keeps doesn't
    /// count. `left_alone` are the settings that the person took out before,
    /// and `says` tells whether the app has words for a setting of a service,
    /// at its place, with its value.
    pub fn new(
        found: Vec<ConfigFleetRenewal>,
        left_alone: &BTreeSet<String>,
        rules: &Registration,
        says: &dyn Fn(&str, &str, &Value) -> bool,
    ) -> Option<Self> {
        let key = signing_key(rules)?;
        let Some(LocalStatus::Registered(registration)) = rules.local_evidence().registration
        else {
            return None;
        };
        let mut round = Self {
            settings: Vec::new(),
            later: 0,
            unshown: 0,
            key: Some(key),
        };
        let found = found
            .into_iter()
            .filter(|row| !left_alone.contains(&row.plan.subject_key));
        round.take(
            found,
            registration.registered_at_ms,
            &registration.fingerprint,
            says,
        );
        Some(round)
    }

    /// Checks each of `found` for the key `fingerprint`, and keeps as many as
    /// one press confirms.
    fn take(
        &mut self,
        found: impl Iterator<Item = ConfigFleetRenewal>,
        registered_at_ms: u64,
        fingerprint: &str,
        says: &dyn Fn(&str, &str, &Value) -> bool,
    ) {
        for row in found {
            let subject = row.plan.subject_key.clone();
            let (module, pointer) = (row.module_id.clone(), row.pointer.clone());
            let binding = PlanBinding {
                registered_at_ms,
                signer_fingerprint: fingerprint,
            };
            match ValidatedPlan::renewed(row, binding) {
                Err(error) => {
                    crate::log_line!("shared settings: {module}{pointer} was left out: {error:?}");
                    self.unshown += 1;
                }
                Ok((_, value)) if !says(&module, &pointer, &value) => {
                    crate::log_line!(
                        "shared settings: {module}{pointer} was left out: it has no words here"
                    );
                    self.unshown += 1;
                }
                Ok(_) if self.settings.len() == AT_ONCE => self.later += 1,
                Ok((plan, value)) => self.settings.push(Setting {
                    module,
                    pointer,
                    value,
                    subject,
                    plan,
                }),
            }
        }
    }

    pub fn settings(&self) -> &[Setting] {
        &self.settings
    }

    /// How many more wait for a round after this one.
    pub fn later(&self) -> usize {
        self.later
    }

    /// How many can't be shown, and so aren't offered.
    pub fn unshown(&self) -> usize {
        self.unshown
    }

    /// How many settings still need the person's confirmation.
    pub fn waiting(&self) -> usize {
        self.settings.len() + self.later
    }

    /// Whether the registered key is still the one these were checked for.
    pub fn holds(&self, rules: &Registration) -> bool {
        self.key.is_some() && signing_key(rules) == self.key
    }
}

/// The registered key, where this app's own key store keeps it.
pub fn signing_key(rules: &Registration) -> Option<SigningKey> {
    rules.signing_key().filter(|key| !key.is_the_vaults())
}

/// Why a press came to nothing. Nothing was sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The settings or the key are different now.
    Changed,
    NothingTicked,
    Gate(gate::Refusal),
    Declined,
    /// The key didn't sign every one of them.
    NotSigned,
}

/// What the dialog says about the last press or reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    NotRead,
    Declined,
    NotSigned,
    Changed,
    /// So many of the ticked settings aren't confirmed as far as is known.
    Left(usize),
}

enum Stage {
    /// The settings have to be read.
    Due,
    Reading(u64),
    /// They couldn't be read. The person can have it tried again.
    Stopped,
    Ready,
    /// The person is asked. What is held here is held nowhere else: the
    /// signatures are wanted while it lasts.
    Signing(Arc<()>),
    /// The settings at these places went out, or are about to.
    Sending(Vec<(usize, Sent)>),
    Over,
}

/// How one setting's call stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sent {
    Out,
    Published,
    /// Refused, or it never left.
    Refused,
    /// Nothing says whether it arrived.
    Unknown,
}

/// What the answer to a call leads to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    Wait,
    /// Read what this computer holds, once, for [`Step::proved`].
    Prove,
    Over(Outcome),
}

/// What one confirmation came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The settings that are confirmed now, by the name their records go by.
    pub confirmed: Vec<String>,
    /// How many of the ticked settings aren't known to be confirmed.
    pub left: usize,
    /// How many more wait for a round of their own.
    pub later: usize,
    /// The settings the person took out, which stay as they are.
    pub left_alone: Vec<String>,
    /// Nothing is left that the earlier key signed and the person wants.
    pub done: bool,
}

/// One setting's call, which goes once.
pub struct Publication {
    pub at: usize,
    pub request: Request,
}

/// One opening of the step, from reading the settings to what became of them.
pub struct Step {
    stage: Stage,
    round: Option<Arc<Round>>,
    unticked: BTreeSet<usize>,
    note: Option<Note>,
}

impl Step {
    /// An opening that reads the settings first.
    pub fn unread() -> Self {
        Self {
            stage: Stage::Due,
            round: None,
            unticked: BTreeSet::new(),
            note: None,
        }
    }

    /// An opening for `round`, which has just been read.
    pub fn of(round: Round) -> Self {
        Self {
            stage: Stage::Ready,
            round: Some(Arc::new(round)),
            ..Self::unread()
        }
    }

    pub fn round(&self) -> Option<&Round> {
        self.round.as_deref()
    }

    pub fn note(&self) -> Option<Note> {
        self.note
    }

    /// Whether the settings have to be read before anything else.
    pub fn due(&self) -> bool {
        matches!(self.stage, Stage::Due)
    }

    /// Whether the settings are being read, or are about to be.
    pub fn reading(&self) -> bool {
        matches!(self.stage, Stage::Due | Stage::Reading(_))
    }

    /// Whether the person can have the settings read again.
    pub fn stopped(&self) -> bool {
        matches!(self.stage, Stage::Stopped)
    }

    pub fn ready(&self) -> bool {
        matches!(self.stage, Stage::Ready)
    }

    pub fn signing(&self) -> bool {
        matches!(self.stage, Stage::Signing(_))
    }

    pub fn sending(&self) -> bool {
        matches!(self.stage, Stage::Sending(_))
    }

    pub fn over(&self) -> bool {
        matches!(self.stage, Stage::Over)
    }

    /// Whether the settings have to be read now, which begins the reading
    /// numbered `serial`.
    pub fn begin_read(&mut self, serial: u64) -> bool {
        let due = matches!(self.stage, Stage::Due);
        if due {
            self.stage = Stage::Reading(serial);
        }
        due
    }

    /// The reading numbered `serial` ended. Any other one is an old one.
    pub fn read_finished(&mut self, serial: u64, answer: Result<Round, Unread>) -> bool {
        if !matches!(self.stage, Stage::Reading(at) if at == serial) {
            return false;
        }
        self.unticked.clear();
        match answer {
            Ok(round) if round.settings.is_empty() && round.unshown == 0 => {
                self.round = None;
                self.stage = Stage::Over;
            }
            Ok(round) if round.settings.is_empty() => {
                self.round = None;
                self.stopped_by(Note::NotRead);
            }
            Ok(round) => {
                self.round = Some(Arc::new(round));
                self.stage = Stage::Ready;
            }
            Err(_) => {
                self.round = None;
                self.stopped_by(Note::NotRead);
            }
        }
        true
    }

    fn stopped_by(&mut self, note: Note) {
        self.stage = Stage::Stopped;
        self.note = Some(note);
    }

    /// The person wants the settings read again.
    pub fn read_again(&mut self) -> bool {
        let stopped = self.stopped();
        if stopped {
            self.stage = Stage::Due;
            self.note = None;
        }
        stopped
    }

    pub fn is_ticked(&self, at: usize) -> bool {
        !self.unticked.contains(&at)
    }

    /// Ticks the setting at `at`, or takes it out.
    pub fn toggle(&mut self, at: usize) -> bool {
        let known = self.round().is_some_and(|round| at < round.settings.len());
        if !self.ready() || !known {
            return false;
        }
        if !self.unticked.remove(&at) {
            self.unticked.insert(at);
        }
        self.note = None;
        true
    }

    fn ticked(&self) -> Vec<usize> {
        let count = self.round().map_or(0, |round| round.settings.len());
        (0..count).filter(|at| self.is_ticked(*at)).collect()
    }

    pub fn ticked_count(&self) -> usize {
        self.ticked().len()
    }

    /// The key went or changed, or the connection the settings were read
    /// over did: nothing of that reading is signed any more.
    pub fn compare(&mut self, rules: &Registration) -> bool {
        let holds = self.round().is_none_or(|round| round.holds(rules));
        if holds || !matches!(self.stage, Stage::Ready | Stage::Signing(_)) {
            return false;
        }
        self.note = self.signing().then_some(Note::Changed);
        self.round = None;
        self.unticked.clear();
        self.stage = Stage::Due;
        true
    }

    /// The dialog is no longer what the person looks at: a check still open
    /// signs nothing.
    pub fn put_aside(&mut self) -> bool {
        let signing = self.signing();
        if signing {
            self.stage = Stage::Ready;
        }
        signing
    }

    /// What a press on the button signs now: every ticked record by its id
    /// and digest, and the key.
    pub fn operation(&self, rules: &Registration) -> Result<Operation, Refusal> {
        let round = self.round().filter(|_| self.ready());
        let round = round.filter(|round| round.holds(rules));
        let round = round.ok_or(Refusal::Changed)?;
        let records: Vec<String> = self
            .ticked()
            .into_iter()
            .map(|at| {
                let record = round.settings[at].plan.record_key();
                format!("{}:{}", record.id(), record.digest())
            })
            .collect();
        if records.is_empty() {
            return Err(Refusal::NothingTicked);
        }
        Ok(Operation {
            kind: KIND,
            target: records.join(","),
            choice: round.fingerprint().ok_or(Refusal::Changed)?,
        })
    }

    /// Spends the press for exactly `drawn`, what stood in the dialog, even
    /// when it comes to nothing.
    pub fn press(
        &mut self,
        drawn: &Operation,
        rules: &Registration,
        gate: &mut Gate,
        at: Instant,
    ) -> Result<SigningJob, Refusal> {
        let now = self.operation(rules);
        gate.consume(drawn, at).map_err(Refusal::Gate)?;
        let round = match (now, &self.round) {
            (Ok(now), Some(round)) if now == *drawn => round.clone(),
            (Err(why), _) => return Err(why),
            _ => return Err(Refusal::Changed),
        };
        let opening = Arc::new(());
        let job = SigningJob {
            round,
            chosen: self.ticked(),
            opening: Arc::downgrade(&opening),
        };
        self.note = None;
        self.stage = Stage::Signing(opening);
        Ok(job)
    }

    /// The calls to make once the person confirmed, one for each setting:
    /// only while this opening still waits for these very signatures, the key
    /// is as it was, and every signature is by it.
    pub fn signed(
        &mut self,
        result: SigningResult,
        rules: &Registration,
    ) -> Result<Vec<Publication>, Refusal> {
        let waits = matches!(&self.stage, Stage::Signing(opening)
            if Weak::ptr_eq(&result.opening, &Arc::downgrade(opening)));
        if !waits {
            return Err(Refusal::Changed);
        }
        let round = result.round;
        if !round.holds(rules) {
            return Err(Refusal::Changed);
        }
        let signatures = result.signatures.map_err(|why| match why {
            SignError::Cancelled => Refusal::Declined,
            SignError::Failed => Refusal::NotSigned,
        })?;
        let (Some(key), Some(signer)) = (&round.key, round.fingerprint()) else {
            return Err(Refusal::Changed);
        };
        let key = key.approval_key();
        let plans: Vec<_> = result.chosen.iter().map(|&at| round.plan(at)).collect();
        let requests = signatures
            .publications(&plans, &signer, |text, signature| {
                key.verify(text, signature)
            })
            .ok_or(Refusal::NotSigned)?;
        let calls = result
            .chosen
            .iter()
            .zip(requests)
            .map(|(&at, request)| Publication { at, request })
            .collect();
        let out = result.chosen.iter().map(|at| (*at, Sent::Out)).collect();
        self.stage = Stage::Sending(out);
        Ok(calls)
    }

    /// Says why the press came to nothing. The settings stay, but for ones
    /// that aren't what the person saw any more.
    pub fn refused(&mut self, why: Refusal) {
        let note = match why {
            Refusal::Changed => Note::Changed,
            Refusal::Declined => Note::Declined,
            Refusal::NotSigned => Note::NotSigned,
            Refusal::NothingTicked | Refusal::Gate(_) => return,
        };
        if matches!(self.stage, Stage::Ready | Stage::Signing(_)) {
            self.note = Some(note);
            self.stage = Stage::Ready;
        }
    }

    /// The call for the setting at `at` was answered, or wasn't.
    pub fn answered(&mut self, at: usize, reply: Result<&[u8], &CallError>) -> Next {
        let (Stage::Sending(out), Some(round)) = (&mut self.stage, &self.round) else {
            return Next::Wait;
        };
        let Some((_, sent)) = out
            .iter_mut()
            .find(|(place, sent)| *place == at && *sent == Sent::Out)
        else {
            return Next::Wait;
        };
        let setting = &round.settings[at];
        let id = setting.plan.record_key().id();
        *sent = match decode_publish_reply(id, reply).disposition() {
            PublishDisposition::Published => Sent::Published,
            PublishDisposition::NotApprovable { cause } => {
                crate::log_line!(
                    "shared settings: {}{} wasn't confirmed: {cause:?}",
                    setting.module,
                    setting.pointer
                );
                Sent::Refused
            }
            PublishDisposition::Unknown => Sent::Unknown,
        };
        if out.iter().any(|(_, sent)| *sent == Sent::Out) {
            Next::Wait
        } else if out.iter().any(|(_, sent)| *sent == Sent::Unknown) {
            Next::Prove
        } else {
            Next::Over(self.finish())
        }
    }

    /// What this computer holds, read after calls without an answer; none
    /// when it couldn't be read. A record of ours among it did arrive.
    pub fn proved(&mut self, rows: Option<&[ConfigFleetSubject]>) -> Next {
        let (Stage::Sending(out), Some(round)) = (&mut self.stage, &self.round) else {
            return Next::Wait;
        };
        for (at, sent) in out.iter_mut().filter(|(_, sent)| *sent == Sent::Unknown) {
            let setting = &round.settings[*at];
            let key = setting.plan.record_key();
            let held = rows.and_then(|rows| {
                let (module, pointer) = (&setting.module, &setting.pointer);
                StatusEvidence::from_status(rows, module, pointer, Some(key.id())).ok()
            });
            let arrived = held
                .as_ref()
                .and_then(StatusEvidence::subject)
                .and_then(|subject| subject.record(key.id()))
                .is_some_and(|record| record.key() == key);
            if arrived {
                *sent = Sent::Published;
            }
        }
        Next::Over(self.finish())
    }

    fn finish(&mut self) -> Outcome {
        let (Stage::Sending(out), Some(round)) = (&self.stage, &self.round) else {
            unreachable!("only what was sent finishes");
        };
        let confirmed: Vec<String> = out
            .iter()
            .filter(|(_, sent)| *sent == Sent::Published)
            .map(|(at, _)| round.settings[*at].subject.clone())
            .collect();
        let left = out.len() - confirmed.len();
        let outcome = Outcome {
            confirmed,
            left,
            later: round.later,
            left_alone: self
                .unticked
                .iter()
                .map(|at| round.settings[*at].subject.clone())
                .collect(),
            done: left == 0 && round.later == 0 && round.unshown == 0,
        };
        let more = round.later > 0;
        self.round = None;
        self.unticked.clear();
        if left > 0 {
            self.stopped_by(Note::Left(left));
        } else if more {
            // The rest is a round of its own, read anew.
            self.stage = Stage::Due;
        } else {
            self.stage = Stage::Over;
        }
        outcome
    }
}

impl Round {
    fn plan(&self, at: usize) -> &ValidatedPlan {
        &self.settings[at].plan
    }

    fn fingerprint(&self) -> Option<String> {
        let key = self.key.as_ref()?;
        Some(hex::encode(key.approval_key().fingerprint()))
    }
}

/// The signatures one press authorised, run apart from the window.
#[must_use]
pub struct SigningJob {
    round: Arc<Round>,
    chosen: Vec<usize>,
    opening: Weak<()>,
}

impl SigningJob {
    pub fn count(&self) -> usize {
        self.chosen.len()
    }

    /// A single setting keeps its own form, so there is no need to ask the
    /// account. A round never has more settings than one list takes
    /// ([`AT_ONCE`]).
    pub fn should_check_readers(&self, names: &ModuleNames) -> bool {
        self.count() > 1 && names.can_check_setting_list_readers()
    }

    /// `all_read_lists` is the answer to the read made for this press.
    pub fn run(self, signer: &impl Signer, all_read_lists: bool) -> SigningResult {
        let wanted = || self.opening.strong_count() > 0;
        let signatures = match self.round.fingerprint() {
            _ if !wanted() => Err(SignError::Cancelled),
            None => Err(SignError::Failed),
            Some(fingerprint) => {
                let plans = self.chosen.iter().map(|&at| self.round.plan(at));
                SettingTexts::new(plans, fingerprint).sign(signer, all_read_lists, &wanted)
            }
        };
        self.finish(signatures)
    }

    /// Gives back a job that never ran.
    pub fn cancel(self) -> SigningResult {
        self.finish(Err(SignError::Failed))
    }

    fn finish(self, signatures: Result<Signatures, SignError>) -> SigningResult {
        SigningResult {
            round: self.round,
            chosen: self.chosen,
            opening: self.opening,
            signatures,
        }
    }
}

/// A signer's reply. It becomes calls only through [`Step::signed`].
#[must_use]
pub struct SigningResult {
    round: Arc<Round>,
    chosen: Vec<usize>,
    opening: Weak<()>,
    signatures: Result<Signatures, SignError>,
}
