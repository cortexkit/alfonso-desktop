//! Allowing a vault card: a secret-use or flow-install approval, or vault access.
//!
//! Two modules take part, in a fixed order. The vault (Claustrum) makes the
//! grant from an envelope that names each statement the person allowed; then
//! Cingulate is told the card's answer. The answer only records the choice:
//! it names the card, the option and the card's feature, never the envelope
//! (Cingulate refuses one). The requester wakes on that answer and uses the
//! grant at once, so the grant must exist first. A decline is Cingulate's
//! alone and goes through the ordinary answer
//! ([`super::consent::AnswerRequest`]).
//!
//! Both requests are built once, when the person presses Allow, and kept. A
//! failure stops at the step it reached, and only the person's next press sends
//! again, with the same bytes from that step. The vault can return the stored
//! result for an exact resend, and Cingulate takes a repeated answer as already given. A new
//! envelope is built only when nothing was granted.
//!
//! What was sent and not yet finished is also kept in a file
//! ([`crate::approvals_under_way`]), so that a start of the app finds it again
//! ([`VaultAnswer::continued`]).

use serde_json::Value;
use subc_client_rs::{CallError, CallOptions, SubcConsumer};

use super::Op;
use super::consent::{Answered, Card};
use super::vault_approval::{self, Authority, Duration};
use super::vault_cards::{
    ApprovalOutcome, ApprovalReply, ApprovalRequest, ConfirmationRefusal, VaultCard,
};
use crate::approvals_under_way::{self, Entry, Stage, UnderWay};
use crate::fleet_secret_card::{Action, Filing};
use crate::vault_access_view;

/// Where an allowed card has got to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The vault has not confirmed a grant.
    Vault,
    /// The vault holds the grant; the card is not answered yet.
    Answer,
    Done,
}

/// Why allowing stopped, and what the person can do next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stopped {
    /// Nothing was granted. Allowing again builds a new envelope.
    NothingAllowed(String),
    /// The vault declined the access approval; retain only the words for the refusal code.
    AccessRefused(vault_access_view::Words),
    /// The computer's check did not allow anything, so the card can be answered again.
    ConfirmationRefused(ConfirmationRefusal),
    /// The vault was asked but its reply never came: it may hold the grant.
    /// Trying again resends the same envelope.
    Unconfirmed,
    /// The vault holds the grant but the card isn't answered. Sending again
    /// resends the same answer.
    Unanswered(String),
    /// The vault found a request had changed while the computer's check was
    /// up, so it applied nothing. The card is read again before the person
    /// can approve again, so the next press approves what is shown then.
    Stale,
}

impl Stopped {
    pub fn message(&self) -> String {
        match self {
            Self::NothingAllowed(why) => why.clone(),
            Self::AccessRefused(words) => words.to_string(),
            Self::ConfirmationRefused(refusal) => {
                crate::vault_view::confirmation_words(refusal, false, None)
            }
            Self::Unconfirmed => {
                "Couldn\u{2019}t confirm the approval. The vault may already hold \
                 it. Nothing is sent again by itself."
                    .into()
            }
            Self::Unanswered(why) => format!(
                "The vault holds the approval, but the request isn\u{2019}t answered yet. {why}"
            )
            .trim_end()
            .into(),
            Self::Stale => STALE.into(),
        }
    }

    /// While the vault holds a grant or may hold one, declining the card
    /// would say "no access" while the access exists, and allowing it anew
    /// would ask the person for what they already gave. The card then offers
    /// only the button that goes on from here.
    pub fn hides_decline(&self) -> bool {
        matches!(self, Self::Unconfirmed | Self::Unanswered(_))
    }
}

/// What the card's computer says about an approval whose reply was lost.
#[derive(Debug, PartialEq, Eq)]
pub enum StatusOutcome {
    Pending,
    Allowed,
    Closed(String),
    Unknown,
}

/// A get must use the same features and identify the same filing as the
/// answer, even when it goes over a later connection to this computer.
#[derive(Clone, Debug)]
pub struct StatusTarget {
    id: String,
    round: u64,
    kind: Option<String>,
    choice: String,
    features: &'static [&'static str],
    fleet: Option<Box<Filing>>,
}

impl StatusTarget {
    fn ordinary(card: &Card, choice: &str) -> Self {
        Self {
            id: card.id.clone(),
            round: card.round,
            kind: Some(card.kind.clone()),
            choice: choice.to_owned(),
            features: super::consent::vault_features(card).unwrap_or_default(),
            fleet: None,
        }
    }

    pub(crate) fn fleet(id: &str, round: Option<u64>, filing: &Filing, duration: Duration) -> Self {
        Self {
            id: id.into(),
            round: round.unwrap_or_default(),
            kind: None,
            choice: filing.choice_id(Action::Allow, duration).into(),
            features: filing.answer_features(),
            fleet: Some(Box::new(filing.clone())),
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn round(&self) -> u64 {
        self.round
    }

    pub fn is_fleet(&self) -> bool {
        self.fleet.is_some()
    }

    pub fn matches(&self, card: &Card) -> bool {
        card.id == self.id
            && card.round == self.round
            && self.kind.as_ref().is_none_or(|kind| *kind == card.kind)
            && card.fleet.as_deref() == self.fleet.as_deref()
    }

    pub(crate) fn same_filing(&self, other: &Self) -> bool {
        self.id == other.id && self.round == other.round && self.fleet == other.fleet
    }

    pub fn matches_fleet(&self, target: &crate::fleet_secret_card::readback::Target) -> bool {
        target.card() == self.id
            && self
                .fleet
                .as_deref()
                .is_some_and(|filing| target.is(filing))
    }

    pub fn params(&self) -> Value {
        serde_json::json!({"elicitationId": self.id, "clientFeatures": self.features})
    }

    pub fn outcome(&self, body: &[u8]) -> StatusOutcome {
        super::consent::get_answer(body, &self.id, &self.choice, |card| self.matches(card))
            .unwrap_or(StatusOutcome::Unknown)
    }
}

/// The one status read of an uncertain answer, and at most one more if its
/// connection was missing. A new press starts with a new status, so no old
/// reply can settle it, even for the same card and round.
#[derive(Debug)]
pub struct Status {
    target: StatusTarget,
    attempt: StatusAttempt,
}

#[derive(Debug)]
enum StatusAttempt {
    Due,
    Offline(Option<u64>),
    Reading {
        serial: u64,
        epoch: u64,
        retry: bool,
    },
    Done(StatusOutcome),
}

impl Status {
    pub fn new(target: StatusTarget) -> Self {
        Self {
            target,
            attempt: StatusAttempt::Due,
        }
    }

    pub fn target(&self) -> &StatusTarget {
        &self.target
    }

    pub fn due(&self, epoch: Option<u64>) -> bool {
        match self.attempt {
            StatusAttempt::Due => true,
            StatusAttempt::Offline(previous) => epoch.is_some() && epoch != previous,
            StatusAttempt::Reading { .. } | StatusAttempt::Done(_) => false,
        }
    }

    pub fn begin(&mut self, serial: u64, epoch: Option<u64>) -> bool {
        if !self.due(epoch) {
            return false;
        }
        let retry = matches!(self.attempt, StatusAttempt::Offline(_));
        self.attempt = match epoch {
            Some(epoch) => StatusAttempt::Reading {
                serial,
                epoch,
                retry,
            },
            None => StatusAttempt::Offline(None),
        };
        epoch.is_some()
    }

    pub fn reading(&self, token: u64) -> bool {
        matches!(self.attempt, StatusAttempt::Reading { serial, .. } if serial == token)
    }

    pub fn finish(&mut self, serial: u64, epoch: Option<u64>, body: Option<&[u8]>) {
        let StatusAttempt::Reading {
            serial: held,
            epoch: sent,
            retry,
        } = self.attempt
        else {
            return;
        };
        if held != serial {
            return;
        }
        self.attempt = if epoch == Some(sent) {
            StatusAttempt::Done(
                body.map_or(StatusOutcome::Unknown, |body| self.target.outcome(body)),
            )
        } else if retry {
            StatusAttempt::Done(StatusOutcome::Unknown)
        } else {
            StatusAttempt::Offline(Some(sent))
        };
    }

    pub fn outcome(&self) -> Option<&StatusOutcome> {
        match &self.attempt {
            StatusAttempt::Done(outcome) => Some(outcome),
            StatusAttempt::Offline(_) | StatusAttempt::Reading { retry: true, .. } => {
                Some(&StatusOutcome::Unknown)
            }
            StatusAttempt::Due | StatusAttempt::Reading { .. } => None,
        }
    }
}

/// One press of Allow, frozen.
#[derive(Clone, Debug)]
pub struct VaultAnswer {
    card: String,
    round: u64,
    choice: String,
    /// A flow installs only when every one of its secrets is granted.
    all_or_nothing: bool,
    vault: ApprovalRequest,
    vault_body: Vec<u8>,
    answer: Vec<u8>,
    status_target: StatusTarget,
    step: Step,
    /// The vault may have had this request before, so nothing short of its
    /// own reply to it proves that it granted nothing.
    again: bool,
    /// What the file keeps of this press, with the entries it stands among.
    entry: Entry,
    under_way: UnderWay,
}

impl VaultAnswer {
    /// Builds both requests for allowing `card` with its option `choice`.
    /// `included` names the requests of a secret-use card the person left
    /// switched on, and `duration` the one they picked; a flow ignores both
    /// (it is all its secrets, until its next version). `now_ms` is when the envelope is issued, and `authority` is
    /// what the vault said about approvals from this computer: unless it asks
    /// the person here to confirm, nothing is built.
    pub fn new(
        card: &Card,
        choice: &str,
        included: &[String],
        duration: Option<Duration>,
        now_ms: i64,
        authority: &Authority,
    ) -> Result<Self, String> {
        // A fleet card's Allow goes only through its own checked route,
        // whatever this computer's authority, readable or not.
        if card.fleet.is_some() {
            return Err(FLEET.into());
        }
        let option = card
            .options
            .iter()
            .find(|option| option.id == choice)
            .ok_or("That choice is no longer on the card.")?;
        if option.effect != "grant" {
            return Err("Only allowing goes through the vault.".into());
        }
        let vault = match &card.vault {
            Some(Ok(vault)) => vault,
            Some(Err(why)) => return Err(why.clone()),
            None => return Err("This approval doesn\u{2019}t ask the vault for anything.".into()),
        };
        let now_ms = now_ms.max(0);
        let (vault_request, all_or_nothing) = match vault {
            VaultCard::SecretUse { items } => {
                let chosen: Vec<_> = items
                    .iter()
                    .filter(|item| included.contains(&item.request_id))
                    .collect();
                if chosen.is_empty() {
                    return Err("Switch on at least one request to allow it.".into());
                }
                let duration = duration.ok_or("Pick how long to allow it for.")?;
                if !chosen
                    .iter()
                    .all(|item| item.decoded.durations.contains(&duration))
                {
                    return Err(NO_SHARED_DURATION.into());
                }
                let statements: Vec<_> = chosen
                    .iter()
                    .map(|item| vault_approval::Statement {
                        request_id: item.request_id.clone(),
                        statement_b64url: item.statement_b64url.clone(),
                    })
                    .collect();
                let envelope = envelope(&statements, duration, now_ms, authority)?;
                let request = super::vault_cards::secret_approve_request(&envelope, &card.id)?;
                (request, false)
            }
            VaultCard::FlowSecrets { items, .. } => {
                // Each statement goes in its own envelope, and the envelopes
                // go to the vault as one batch: it asks the computer's check
                // once for them all, as the person's one check for the
                // install, and grants all of them or none.
                let envelopes = items
                    .iter()
                    .map(|item| {
                        envelope(
                            &[vault_approval::Statement {
                                request_id: item.request_id.clone(),
                                statement_b64url: item.statement_b64url.clone(),
                            }],
                            Duration::Version,
                            now_ms,
                            authority,
                        )
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let request = super::vault_cards::secret_batch_request(&envelopes, &card.id)?;
                (request, true)
            }
            VaultCard::Access(access) => {
                if choice != "allow" || card.state != "pending" || now_ms >= access.expires_at_ms {
                    return Err(vault_access_view::EXPIRED.into());
                }
                let envelope = vault_approval::access_envelope(
                    &access.request_id,
                    &access.statement_b64url,
                    now_ms,
                    authority,
                )?;
                let request = super::vault_cards::access_approve_request(access, &envelope);
                (request, false)
            }
            VaultCard::FleetSecretUse(_) => return Err(FLEET.into()),
        };
        let params = if vault_request.op == Op::VaultAccessApprove {
            super::consent::access_answer_params(card, choice)
        } else {
            super::consent::vault_answer_params(card, choice)
                .ok_or("This approval doesn\u{2019}t ask the vault for anything.")?
        };
        let (_, _, answer) = super::request(Op::ConsentAnswer, &params);
        let (_, _, vault_body) = super::request(vault_request.op, &vault_request.params);
        let entry = Entry {
            answer: approvals_under_way::Answer::Vault {
                choice: choice.to_owned(),
                duration: duration.map(|duration| duration.as_str().to_owned()),
            },
            computer: None,
            card: card.id.clone(),
            round: Some(card.round),
            digest: digest(card, vault),
            stage: Stage::Asked,
            operation: approvals_under_way::Operation::of(vault_request.op)
                .expect("a vault card's own operation"),
            request: String::from_utf8(vault_body.clone()).expect("a request is JSON"),
            until: approvals_under_way::until(deadline(card, vault).unwrap_or(now_ms)),
        };
        Ok(Self {
            card: card.id.clone(),
            round: card.round,
            choice: choice.to_string(),
            all_or_nothing,
            vault: vault_request,
            vault_body,
            answer,
            status_target: StatusTarget::ordinary(card, choice),
            step: Step::Vault,
            again: false,
            entry,
            under_way: UnderWay::default(),
        })
    }

    /// The press `kept` before the app started, taken up where it stopped. It
    /// is built from `card` as it is served now, exactly as the press built
    /// it, and none when that doesn't give the kept request byte for byte:
    /// the card changed, or the entry was never this app's.
    pub fn continued(card: &Card, kept: &Entry) -> Option<Self> {
        let Some(Ok(vault)) = &card.vault else {
            return None;
        };
        let approvals_under_way::Answer::Vault { choice, duration } = &kept.answer else {
            return None;
        };
        if kept.computer.is_some()
            || kept.card != card.id
            || kept.round != Some(card.round)
            || kept.digest != digest(card, vault)
        {
            return None;
        }
        let duration = match duration {
            Some(duration) => Some(Duration::parse(duration)?),
            None => None,
        };
        let envelopes = kept.envelopes()?;
        let included: Vec<String> = envelopes
            .iter()
            .filter_map(|envelope| envelope["items"].as_array())
            .flatten()
            .filter_map(|item| Some(item["request_id"].as_str()?.to_owned()))
            .collect();
        let first = envelopes.first()?;
        let authority = Authority::Confirm(first["device_fingerprint"].as_str()?.to_owned());
        let issued_at_ms = first["issued_at_ms"].as_i64()?;
        let mut answer =
            Self::new(card, choice, &included, duration, issued_at_ms, &authority).ok()?;
        if answer.entry.request != kept.request || answer.entry.operation != kept.operation {
            return None;
        }
        answer.again = true;
        answer.step = match kept.stage {
            Stage::Asked => Step::Vault,
            Stage::Granted => Step::Answer,
        };
        answer.entry = kept.clone();
        Some(answer)
    }

    /// Keeps this press in `under_way` from here on.
    pub fn kept_in(mut self, under_way: &UnderWay) -> Self {
        self.under_way = under_way.clone();
        self
    }

    /// The task that sent this ended without a word: its request may have
    /// arrived.
    pub fn may_have_gone(&mut self) {
        self.again = true;
    }

    pub fn card(&self) -> &str {
        &self.card
    }

    pub fn round(&self) -> u64 {
        self.round
    }

    pub fn choice(&self) -> &str {
        &self.choice
    }

    pub fn status(&self) -> Status {
        Status::new(self.status_target.clone())
    }

    pub fn step(&self) -> Step {
        self.step
    }

    /// Whether the next step is the vault's, which answers only once the
    /// person has confirmed on this computer.
    pub fn waits_for_confirmation(&self) -> bool {
        self.step == Step::Vault
    }

    /// The vault's request, for its call: which op and with what params.
    pub fn vault_request(&self) -> &ApprovalRequest {
        &self.vault
    }

    /// Cingulate's answer as it is sent, for tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn answer_body(&self) -> &[u8] {
        &self.answer
    }

    /// Runs the grant over a connection, from the vault request or card
    /// answer it last reached, without rebuilding either request.
    /// The list and watch tell Approvals which recovery cards the app can
    /// handle, so adding those features would only change the retained answer.
    pub async fn send_to(&mut self, consumer: &SubcConsumer) -> Result<Answered, Stopped> {
        self.send_wire(|op, body| async move {
            let (target, identity, _) = super::request(op, &Value::Null);
            super::call(consumer, target, identity, body, options(op)).await
        })
        .await
    }

    /// Runs the same grant with the encoded bytes each module receives, so
    /// a window test can stand in for the connection at the call boundary.
    pub async fn send_wire<F, Fut>(&mut self, call: F) -> Result<Answered, Stopped>
    where
        F: Fn(Op, Vec<u8>) -> Fut,
        Fut: std::future::Future<Output = Result<Vec<u8>, CallError>>,
    {
        let body = self.vault_body.clone();
        self.send(|op, _| call(op, body), |body| call(Op::ConsentAnswer, body))
            .await
    }

    /// Takes the next step from where the last press stopped. `vault` sends
    /// the vault's request and `answer` Cingulate's, each returning the reply
    /// body; they are the caller's so tests can stand in for both modules.
    pub async fn send<V, VF, A, AF>(&mut self, vault: V, answer: A) -> Result<Answered, Stopped>
    where
        V: FnOnce(Op, Value) -> VF,
        VF: std::future::Future<Output = Result<Vec<u8>, CallError>>,
        A: FnOnce(Vec<u8>) -> AF,
        AF: std::future::Future<Output = Result<Vec<u8>, CallError>>,
    {
        if self.step == Step::Vault {
            // On disk before it leaves, so that a start of the app knows of it.
            self.under_way.asked(self.entry.clone());
            self.under_way.written().await;
            let reply = vault(self.vault.op, self.vault.params.clone()).await;
            match self.granted(reply) {
                Ok(step) => self.step = step,
                Err(stopped) => {
                    if stopped == Stopped::Unconfirmed {
                        self.again = true;
                    } else {
                        self.under_way.over(&self.entry.key());
                    }
                    return Err(stopped);
                }
            }
            self.under_way.granted(&self.entry.key());
            self.under_way.written().await;
        }
        if self.step == Step::Answer {
            let reply = answer(self.answer.clone()).await;
            let outcome = if self.vault.op == Op::VaultAccessApprove {
                self.access_answered(reply)?
            } else {
                match reply {
                    Ok(body) => super::consent::answered(&body)
                        .map(|(outcome, _)| outcome)
                        .map_err(Stopped::Unanswered)?,
                    Err(error) => return Err(Stopped::Unanswered(answer_refusal(&error))),
                }
            };
            self.step = Step::Done;
            self.under_way.over(&self.entry.key());
            return Ok(outcome);
        }
        Err(Stopped::NothingAllowed(
            "This approval was already sent.".into(),
        ))
    }

    fn access_answered(&self, reply: Result<Vec<u8>, CallError>) -> Result<Answered, Stopped> {
        let body = match reply {
            Ok(body) => body,
            Err(CallError::Module(refusal)) if refusal.code == "elicitation_expired" => {
                return Ok(Answered::Closed(vault_access_view::EXPIRED.into()));
            }
            Err(CallError::Module(refusal))
                if refusal.code == "elicitation_vault_access_approval_required" =>
            {
                return Err(Stopped::Unanswered(vault_access_view::NOT_ACCEPTED.into()));
            }
            Err(error) => return Err(Stopped::Unanswered(answer_refusal(&error))),
        };
        let unreadable = || Stopped::Unanswered("The answer could not be confirmed.".into());
        let value: Value = serde_json::from_slice(&body).map_err(|_| unreadable())?;
        let reply = value.get("result").unwrap_or(&value);
        let card = &reply["elicitation"];
        if reply["ok"] == true
            && card["elicitationId"] == self.card
            && card["state"] == "answered"
            && card["answeredChoiceId"] == self.choice
        {
            return Ok(Answered::Taken);
        }
        if reply["code"] == "conflict" && card["elicitationId"] == self.card {
            return Ok(Answered::Closed(if card["state"] == "expired" {
                vault_access_view::EXPIRED.into()
            } else {
                "This request was already answered.".into()
            }));
        }
        if reply["code"] == "not_found" {
            return Ok(Answered::Closed("This approval is gone.".into()));
        }
        Err(unreadable())
    }

    /// What the vault's reply means for the next step.
    fn granted(&self, reply: Result<Vec<u8>, CallError>) -> Result<Step, Stopped> {
        let body = match reply {
            Ok(body) => body,
            Err(error) if super::maybe_sent(&error) => return Err(Stopped::Unconfirmed),
            // Busy, or a retry that never left: neither says anything of the
            // time before.
            Err(CallError::Module(refusal))
                if self.again && super::transient_refusal(refusal.detail.as_ref()) =>
            {
                return Err(Stopped::Unconfirmed);
            }
            Err(CallError::Module(refusal)) if self.again && refusal.code == TOO_LATE => {
                return Err(Stopped::NothingAllowed(ALLOW_AGAIN.into()));
            }
            Err(CallError::Module(refusal)) => {
                if self.vault.op == Op::VaultSecretApproveBatch {
                    if super::transient_refusal(refusal.detail.as_ref()) {
                        return Err(Stopped::NothingAllowed(vault_refusal(
                            self.vault.op,
                            &refusal,
                        )));
                    }
                    super::log_write_refusal(
                        self.vault.op.module(),
                        self.vault.op.name(),
                        &refusal,
                    );
                    let error =
                        super::vault_cards::ApprovalError::from_call(&CallError::Module(refusal));
                    return Err(self.batch_refusal(error));
                }
                let error =
                    super::vault_cards::ApprovalError::from_call(&CallError::Module(refusal));
                return Err(self.confirmed_refusal(error));
            }
            // Proven never to have left: nothing can have been granted.
            Err(_) if self.again => return Err(Stopped::Unconfirmed),
            Err(_) => {
                if let Some(stopped) = self.access_refusal("") {
                    return Err(stopped);
                }
                return Err(Stopped::NothingAllowed(NEVER_REACHED.into()));
            }
        };
        match self.vault.reply(&body) {
            Ok(ApprovalReply::Access | ApprovalReply::Batch) => Ok(Step::Answer),
            Ok(ApprovalReply::Secrets(results)) if self.again && too_late(&results) => {
                Err(Stopped::NothingAllowed(ALLOW_AGAIN.into()))
            }
            Ok(ApprovalReply::Secrets(results)) => {
                let granted = results
                    .iter()
                    .filter(|result| result.outcome == ApprovalOutcome::Granted)
                    .count();
                if self.all_or_nothing && granted != results.len() {
                    Err(Stopped::NothingAllowed(
                        "The vault didn\u{2019}t allow every secret, so the automation wasn\u{2019}t \
                         installed. You can decline the install."
                            .into(),
                    ))
                } else if granted == 0 {
                    Err(Stopped::NothingAllowed(NONE_ALLOWED.into()))
                } else {
                    Ok(Step::Answer)
                }
            }
            Err(_) if self.again && super::vault_cards::says_transient(&body) => {
                Err(Stopped::Unconfirmed)
            }
            Err(error) if self.again && error.code.as_deref() == Some(TOO_LATE) => {
                Err(Stopped::NothingAllowed(ALLOW_AGAIN.into()))
            }
            Err(error) if self.vault.op == Op::VaultSecretApproveBatch => {
                Err(self.batch_refusal(error))
            }
            Err(error) => Err(self.confirmed_refusal(error)),
        }
    }

    /// What a refused batch means. The vault applies a batch whole or not at
    /// all, so every refusal it words leaves nothing granted; only a reply
    /// this app can't read leaves the grant unknown.
    fn batch_refusal(&self, error: super::vault_cards::ApprovalError) -> Stopped {
        if let Some(refusal) = error.confirmation {
            refusal.log(self.vault.op);
            return Stopped::ConfirmationRefused(refusal);
        }
        match error.code.as_deref() {
            Some("approval_stale") => Stopped::Stale,
            Some("already_decided") => Stopped::NothingAllowed(ALREADY_DECIDED.into()),
            Some(code @ "not_found") => Stopped::NothingAllowed(nothing_allowed(code)),
            Some(_) => Stopped::NothingAllowed(BATCH_REFUSED.into()),
            None => Stopped::Unconfirmed,
        }
    }

    /// What a refusal of anything but a batch means. A reply this app can't
    /// read may hide a grant, so it leaves the outcome unconfirmed.
    fn confirmed_refusal(&self, error: super::vault_cards::ApprovalError) -> Stopped {
        if let Some(refusal) = error.confirmation {
            refusal.log(self.vault.op);
            Stopped::ConfirmationRefused(refusal)
        } else if let Some(code) = error.code {
            self.access_refusal(&code)
                .unwrap_or_else(|| Stopped::NothingAllowed(nothing_allowed(&code)))
        } else {
            Stopped::Unconfirmed
        }
    }

    fn access_refusal(&self, code: &str) -> Option<Stopped> {
        self.vault
            .access_kind()
            .map(|kind| Stopped::AccessRefused(vault_access_view::refusal(code, kind)))
    }
}

/// The facts of a vault card that tell it from a changed one: its round, its
/// answers and the statements its request is made of.
fn digest(card: &Card, vault: &VaultCard) -> String {
    let secrets = |items: &[super::vault_cards::Statement]| -> Vec<Value> {
        items
            .iter()
            .map(|item| serde_json::json!([item.request_id, item.statement_b64url]))
            .collect()
    };
    let (kind, statements) = match vault {
        VaultCard::SecretUse { items } => ("secret_use", secrets(items)),
        VaultCard::FlowSecrets { items, .. } => ("flow", secrets(items)),
        VaultCard::Access(access) => (
            "access",
            vec![serde_json::json!([
                access.request_id,
                access.statement_b64url
            ])],
        ),
        VaultCard::FleetSecretUse(fleet) => ("fleet", secrets(std::slice::from_ref(&fleet.item))),
    };
    let options: Vec<_> = card
        .options
        .iter()
        .map(|option| (&option.id, &option.effect))
        .collect();
    approvals_under_way::digest(&serde_json::json!([
        card.id, card.round, kind, options, statements
    ]))
}

/// When the card ends, or else the last of what it asks for.
fn deadline(card: &Card, vault: &VaultCard) -> Option<i64> {
    let last = |items: &[super::vault_cards::Statement]| {
        let ends = items.iter().map(|item| item.decoded.request_expires_at_ms);
        ends.max()
    };
    card.expires_at.or_else(|| match vault {
        VaultCard::SecretUse { items } | VaultCard::FlowSecrets { items, .. } => last(items),
        VaultCard::Access(access) => Some(access.expires_at_ms),
        VaultCard::FleetSecretUse(fleet) => last(std::slice::from_ref(&fleet.item)),
    })
}

/// How the vault refuses a request it is given more than two minutes after
/// `issued_at_ms`. It looks for its earlier reply to the same bytes first, and
/// keeps that for a day after the request's end. So on a request sent again
/// this proves that nothing was granted the first time.
pub(crate) const TOO_LATE: &str = "approval_invalid";

/// Whether the vault refused every request of a resend as [`TOO_LATE`].
pub(crate) fn too_late(results: &[super::vault_cards::ApprovalResult]) -> bool {
    !results.is_empty()
        && results.iter().all(|result| {
            matches!(&result.outcome, ApprovalOutcome::Refused { code } if code == TOO_LATE)
        })
}

/// The vault request that allows a fleet card filed on this computer: one
/// unsigned envelope naming the card's one statement, for `duration`,
/// issued at `issued_at_ms` under the vault member fingerprint that the
/// local review matched to this computer's current vault authority,
/// and the `secret.approve` that carries it with the card's id as its
/// `card_ref`. Building it contacts nothing and checks none of the card's
/// rules: [`crate::fleet_secret_card::local`] has checked the card, this
/// computer's authority and the times before it asks for this. Unlike
/// [`VaultAnswer`], it builds no answer to the card: a fleet card's one
/// choice is sent only after the vault's grant is known.
pub fn fleet_local_commit(
    statement: &super::vault_cards::Statement,
    duration: Duration,
    issued_at_ms: i64,
    card_ref: &str,
) -> Result<(String, ApprovalRequest), String> {
    let fingerprint = statement
        .decoded
        .member_id
        .strip_prefix("fed-computer:")
        .ok_or("Missing vault member fingerprint")?;
    let envelope = envelope(
        &[vault_approval::Statement {
            request_id: statement.request_id.clone(),
            statement_b64url: statement.statement_b64url.clone(),
        }],
        duration,
        issued_at_ms,
        &Authority::Confirm(fingerprint.to_owned()),
    )?;
    let request = super::vault_cards::secret_approve_request(&envelope, card_ref)?;
    Ok((envelope, request))
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static ENVELOPES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Builds the envelope an Allow commits to the vault. Every envelope this
/// file builds goes through here, so a test can tell that a press built
/// none ([`envelopes_built`]).
fn envelope(
    statements: &[vault_approval::Statement],
    duration: Duration,
    issued_at_ms: i64,
    authority: &Authority,
) -> Result<String, String> {
    #[cfg(any(test, feature = "test-support"))]
    ENVELOPES.with(|built| built.set(built.get() + 1));
    vault_approval::use_envelope(statements, duration, issued_at_ms, authority)
}

/// How many envelopes this thread has built so far, for tests that check
/// a press built none.
#[cfg(any(test, feature = "test-support"))]
pub fn envelopes_built() -> usize {
    ENVELOPES.with(std::cell::Cell::get)
}

/// How long the step `op` of an allowed card waits. The vault answers only
/// once the person has confirmed on this computer; recording the card's answer
/// after it asks nobody.
fn options(op: Op) -> CallOptions {
    super::operation_options(op, super::call_options(), Some(false))
}

pub fn vault_refusal(op: Op, refusal: &subc_protocol::ErrorBody) -> String {
    super::log_write_refusal(op.module(), op.name(), refusal);
    if super::transient_refusal(refusal.detail.as_ref()) {
        super::BUSY_WRITE.into()
    } else {
        nothing_allowed(&refusal.code)
    }
}

/// Why Allow is blocked when the switched-on requests offer no duration in
/// common.
pub const NO_SHARED_DURATION: &str = "The requests switched on don\u{2019}t share a duration. \
     Switch one off to allow the rest.";

/// A flow's batch found a request changed during the computer's check.
pub const STALE: &str = "Something changed while you were checking, so nothing was approved. \
     You can approve again.";
/// A flow's batch named requests the vault had already decided.
pub const ALREADY_DECIDED: &str = "This was already answered.";
/// Why a fleet card can't be allowed through the vault answer: its Allow
/// has a checked route of its own ([`crate::fleet_secret_card`]).
const FLEET: &str = super::consent::NO_CHOICE;
/// A flow's batch refused for any other reason.
pub const BATCH_REFUSED: &str = "Nothing was approved. The vault refused it.";
/// The vault's request was proven never to have left this computer.
pub const NEVER_REACHED: &str =
    "The approval never reached the vault, so nothing was allowed. You can allow again.";
/// The first request turned out to have granted nothing, and the same one can
/// no longer be granted. A new Allow makes a new one.
pub const ALLOW_AGAIN: &str = "Nothing was allowed. Allow it again.";
/// The vault refused every request the person allowed.
pub const NONE_ALLOWED: &str = "The vault didn\u{2019}t allow any of them, so the request \
     wasn\u{2019}t answered. You can decline it.";

/// The vault refused the whole envelope, so nothing was granted.
fn nothing_allowed(code: &str) -> String {
    let why = match code {
        "superseded" => "A newer request has replaced this one.",
        "expired" => "This request has expired.",
        // How the vault answers once approving here was switched off.
        "not_found" => crate::vault_view::APPROVING_OFF,
        other => {
            return format!(
                "Nothing was allowed. {}",
                super::vault_cards::ApprovalError::from_code(other).message
            );
        }
    };
    format!("Nothing was allowed. {why}")
}

/// Why Cingulate didn't take the answer after the vault granted.
pub fn answer_refusal(error: &CallError) -> String {
    match error {
        CallError::Module(refusal) => {
            super::log_write_refusal("cingulate", Op::ConsentAnswer.name(), refusal);
            match refusal.code.as_str() {
                "invalid_params" => {
                    "The computer didn\u{2019}t accept the answer. This version of \
                 Alfonso may not match the computer\u{2019}s."
                        .into()
                }
                "elicitation_expired" => {
                    "This request has expired. The Fonso has to ask again.".into()
                }
                _ => super::refusal_words(
                    refusal.detail.as_ref(),
                    "This computer refused the answer.",
                )
                .into(),
            }
        }
        other => super::out_of_reach("cingulate", other),
    }
}

#[cfg(test)]
mod batch_tests;
#[cfg(test)]
mod continued_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::consent::card;
    use crate::wire::vault_approval::{CONFIRMING, naming};
    use serde_json::json;

    fn sample(name: &str) -> Value {
        let bytes: &[u8] = match name {
            "secret-use-list" => &fixture_bytes!("desktop-dev-cards-v1/secret-use-list.json")[..],
            "secret-use-allow" => &fixture_bytes!("desktop-dev-cards-v1/secret-use-allow.json")[..],
            "flow-install-list" => {
                &fixture_bytes!("desktop-dev-cards-v1/flow-install-list.json")[..]
            }
            "flow-install-allow" => {
                &fixture_bytes!("desktop-dev-cards-v1/flow-install-allow.json")[..]
            }
            "secret-use-decline" => {
                &fixture_bytes!("desktop-dev-cards-v1/secret-use-decline.json")[..]
            }
            "flow-install-decline" => {
                &fixture_bytes!("desktop-dev-cards-v1/flow-install-decline.json")[..]
            }
            _ => unreachable!("{name}"),
        };
        serde_json::from_slice(bytes).unwrap()
    }

    fn listed(name: &str) -> Card {
        card(&sample(name)["reply"]["result"]["records"][0]).unwrap()
    }

    #[test]
    fn vault_status_reads_recorded_operator_outcomes() {
        let answered = fixture_bytes!("sealed-text-v1.1/desktop-read-back-reply.json");
        let withdrawn: Value =
            serde_json::from_str(fixture!("consent-sign-in-v1/closed-without-reason.json"))
                .unwrap();
        let expired: Value =
            serde_json::from_str(fixture!("phone-ordinary-cards-v1.4/consent.json")).unwrap();
        let expired = expired["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|step| {
                step["route"] == "phone"
                    && step["request"]["method"] == "consent.get"
                    && step["reply"]["result"]["state"] == "expired"
            })
            .unwrap();
        let matches = |body: &[u8], choice| {
            let card = super::super::consent::card_from_bytes(body).unwrap();
            StatusTarget::ordinary(&card, choice).outcome(body)
        };
        assert_eq!(matches(answered, "allow_once"), StatusOutcome::Allowed);
        assert_eq!(
            matches(answered, "another-allow"),
            StatusOutcome::Closed("This approval was already answered with “Allow once”.".into())
        );
        assert_eq!(
            matches(
                &serde_json::to_vec(&withdrawn["apps_get"]["local_desktop"]["reply"]).unwrap(),
                "allow_once"
            ),
            StatusOutcome::Closed("The Fonso withdrew this approval.".into())
        );
        assert_eq!(
            matches(
                &serde_json::to_vec(&expired["reply"]).unwrap(),
                "allow_once"
            ),
            StatusOutcome::Closed("This approval expired before the answer.".into())
        );
        let original = super::super::consent::card_from_bytes(answered).unwrap();
        let mut later = original.clone();
        later.round += 1;
        assert_eq!(
            StatusTarget::ordinary(&later, "allow_once").outcome(answered),
            StatusOutcome::Unknown
        );
    }

    #[test]
    fn vault_status_needs_a_new_connection_after_a_read_found_none() {
        let mut status = Status::new(StatusTarget::ordinary(&listed("secret-use-list"), "allow"));
        assert!(status.begin(1, Some(4)));
        assert!(!status.begin(2, Some(4)));
        status.finish(1, None, None);
        assert_eq!(status.outcome(), Some(&StatusOutcome::Unknown));
        assert!(!status.due(None));
        assert!(!status.due(Some(4)));
        assert!(status.begin(2, Some(5)));
        status.finish(1, Some(5), None);
        assert!(
            status.reading(2),
            "late completion does not spend the new read"
        );
        status.finish(2, None, None);
        assert_eq!(status.outcome(), Some(&StatusOutcome::Unknown));
        assert!(!status.due(Some(6)), "only one read after reconnecting");

        let mut status = Status::new(StatusTarget::ordinary(&listed("secret-use-list"), "allow"));
        assert!(status.begin(3, Some(4)));
        status.finish(3, Some(4), None);
        assert!(
            !status.due(Some(5)),
            "an ordinary read failure doesn't get another read"
        );
    }

    /// The issue time Cingulate's sample answer used, read back from its
    /// envelope, so the bytes this builds can be compared with it.
    fn issued(allow: &Value) -> i64 {
        let envelope = allow["params"]["envelope_b64url"].as_str().unwrap();
        let bytes =
            base64::Engine::decode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, envelope)
                .unwrap();
        serde_json::from_slice::<Value>(&bytes).unwrap()["issued_at_ms"]
            .as_i64()
            .unwrap()
    }

    /// What a vault that asks the person here to confirm says.
    fn confirm() -> Authority {
        Authority::Confirm(CONFIRMING.into())
    }

    fn reply(value: Value) -> Result<Vec<u8>, CallError> {
        Ok(serde_json::to_vec(&value).unwrap())
    }

    /// The vault may hold its answer for 290 seconds while it asks the
    /// person. Giving up sooner says "couldn't confirm" beside a question
    /// that is still open.
    #[test]
    fn every_vault_step_waits_for_the_person_and_the_cards_answer_does_not() {
        for op in [
            Op::VaultSecretApprove,
            Op::VaultSecretApproveBatch,
            Op::VaultAccessApprove,
        ] {
            assert_eq!(options(op).timeout.as_secs(), 300, "{op:?}");
        }
        assert_eq!(options(Op::ConsentAnswer).timeout.as_secs(), 20);
    }

    /// Allowing each kind sends the vault the envelope Cingulate's earlier
    /// samples recorded, but for its fingerprint ([`naming`]), and Cingulate
    /// only the choice: the card, the option and the card's feature. Cingulate's development route once took the
    /// envelope in the answer too; since 0.32 it refuses any member but
    /// these (`desktop-vault-cards-v1/extra-member-refusal.json`).
    #[test]
    fn each_kind_answers_cingulate_with_the_choice_alone() {
        for (list, allow, choice, duration, feature) in [
            (
                "secret-use-list",
                "secret-use-allow",
                "allow",
                Some(Duration::Once),
                "secret-use-approval",
            ),
            (
                "flow-install-list",
                "flow-install-allow",
                "install",
                None,
                "secret-use-approval",
            ),
        ] {
            let card = listed(list);
            let allow = sample(allow);
            let included: Vec<String> = match card.vault.as_ref().unwrap().as_ref().unwrap() {
                VaultCard::SecretUse { items } => {
                    items.iter().map(|item| item.request_id.clone()).collect()
                }
                _ => Vec::new(),
            };
            let answer = VaultAnswer::new(
                &card,
                choice,
                &included,
                duration,
                issued(&allow),
                &confirm(),
            )
            .unwrap_or_else(|why| panic!("{list}: {why}"));
            let sent: Value = serde_json::from_slice(answer.answer_body()).unwrap();
            assert_eq!(
                sent,
                json!({"method": "consent.answer", "params": {
                    "choiceId": choice,
                    "clientFeatures": [feature],
                    "elicitationId": card.id,
                }}),
                "{list}: Cingulate's answer"
            );
            // A flow's statements now go to the vault one envelope each, in
            // one batch (`batch_tests`); the recorded single envelope was the
            // older `secret.approve` for both.
            if answer.vault_request().op == Op::VaultSecretApproveBatch {
                continue;
            }
            let ours = &answer.vault_request().params["envelope_b64url"];
            assert_eq!(
                naming(ours.as_str().unwrap(), "00000000000000000000000000000000"),
                allow["params"]["envelope_b64url"],
                "{list}: the vault gets the recorded envelope"
            );
        }
    }

    #[test]
    fn vault_access_desktop_allow_matches_cingulate_request_bytes() {
        let served: Value = serde_json::from_slice(fixture_bytes!(
            "vault-access-cards-served-v1/enroll-four-grants-get-reply.json"
        ))
        .unwrap();
        let card = card(&served).unwrap();
        let answer =
            VaultAnswer::new(&card, "allow", &[], None, card.created_at, &confirm()).unwrap();
        assert_eq!(
            std::str::from_utf8(answer.answer_body()).unwrap(),
            std::str::from_utf8(fixture_bytes!(
                "vault-access-cards-served-v1/answer-desktop-allow-request.json"
            ))
            .unwrap()
        );
    }

    #[test]
    fn an_allow_request_of_any_kind_is_built_only_for_a_vault_that_confirms() {
        use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
        let access: Value = serde_json::from_slice(fixture_bytes!(
            "vault-access-cards-served-v1/grant-with-computer-get-reply.json"
        ))
        .unwrap();
        for (card, ids, duration, op, fields) in [
            (
                listed("secret-use-list"),
                vec!["01HF7YAT000000000000000001".into()],
                Some(Duration::Once),
                Op::VaultSecretApprove,
                2,
            ),
            (
                card(&access).unwrap(),
                vec![],
                None,
                Op::VaultAccessApprove,
                1,
            ),
        ] {
            let request = |authority: &Authority| {
                VaultAnswer::new(&card, "allow", &ids, duration, card.created_at, authority)
            };
            let answer = request(&confirm()).unwrap();
            assert!(answer.waits_for_confirmation());
            let sent = answer.vault_request();
            assert_eq!(sent.op, op);
            assert_eq!(sent.params.as_object().unwrap().len(), fields);
            let envelope = sent.params["envelope_b64url"].as_str().unwrap();
            let decoded: Value =
                serde_json::from_slice(&URL_SAFE_NO_PAD.decode(envelope).unwrap()).unwrap();
            assert_eq!(decoded["device_fingerprint"], CONFIRMING);
            for authority in [
                Authority::Off,
                Authority::Unreadable,
                Authority::Unknown,
                Authority::Confirm("not a fingerprint".into()),
            ] {
                assert_eq!(
                    request(&authority).unwrap_err(),
                    "This computer\u{2019}s vault isn\u{2019}t set up to confirm approvals.",
                    "{authority:?}"
                );
            }
        }
    }

    /// Declining goes to Cingulate alone, with no envelope, declaring the
    /// card's feature and nothing else, as its samples record.
    #[test]
    fn declining_a_vault_card_declares_its_feature_and_carries_no_envelope() {
        for (list, decline) in [
            ("secret-use-list", "secret-use-decline"),
            ("flow-install-list", "flow-install-decline"),
        ] {
            let card = listed(list);
            let recorded = sample(decline)["params"].clone();
            let request =
                crate::wire::consent::AnswerRequest::new(&card, "decline", Vec::new()).unwrap();
            let sent: Value = serde_json::from_slice(request.body()).unwrap();
            assert_eq!(sent["params"], recorded, "{list}: the recorded decline");
        }
    }

    /// Allowing a vault card through the ordinary answer would answer it
    /// with no grant behind it, so the ordinary answer refuses to.
    #[test]
    fn allowing_a_vault_card_never_goes_through_the_ordinary_answer() {
        let card = listed("secret-use-list");
        assert!(crate::wire::consent::AnswerRequest::new(&card, "allow", Vec::new()).is_err());
    }

    fn run(
        answer: &mut VaultAnswer,
        vault: Result<Vec<u8>, CallError>,
        cingulate: Result<Vec<u8>, CallError>,
    ) -> (Result<Answered, Stopped>, usize, usize) {
        let vault_calls = std::cell::Cell::new(0);
        let answer_calls = std::cell::Cell::new(0);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let outcome = runtime.block_on(answer.send(
            |_, _| {
                vault_calls.set(vault_calls.get() + 1);
                async { vault }
            },
            |_| {
                answer_calls.set(answer_calls.get() + 1);
                async { cingulate }
            },
        ));
        (outcome, vault_calls.get(), answer_calls.get())
    }

    fn secret_answer() -> VaultAnswer {
        let card = listed("secret-use-list");
        VaultAnswer::new(
            &card,
            "allow",
            &["01HF7YAT000000000000000001".to_string()],
            Some(Duration::Once),
            1_700_000_000_000,
            &confirm(),
        )
        .unwrap()
    }

    fn granted() -> Result<Vec<u8>, CallError> {
        reply(
            json!({"results": [{"request_id": "01HF7YAT000000000000000001", "outcome": "granted"}]}),
        )
    }

    fn taken() -> Result<Vec<u8>, CallError> {
        reply(sample("secret-use-allow")["reply"].clone())
    }

    #[test]
    fn the_vault_grants_before_the_card_is_answered() {
        let mut answer = secret_answer();
        let (outcome, vault, cingulate) = run(&mut answer, granted(), taken());
        assert_eq!(outcome, Ok(Answered::Taken));
        assert_eq!((vault, cingulate), (1, 1));
        assert_eq!(answer.step(), Step::Done);
    }

    /// A refused envelope grants nothing, so Cingulate is never told.
    #[test]
    fn a_refused_envelope_never_answers_the_card() {
        let mut answer = secret_answer();
        let refused = reply(
            json!({"results": [{"request_id": "01HF7YAT000000000000000001", "outcome": "refused", "code": "approval_invalid"}]}),
        );
        let (outcome, _, cingulate) = run(&mut answer, refused, taken());
        assert!(
            matches!(outcome, Err(Stopped::NothingAllowed(_))),
            "{outcome:?}"
        );
        assert_eq!(cingulate, 0);
    }

    /// A lost vault reply may hide a grant: nothing goes to Cingulate, and
    /// the next press resends the same vault request before answering.
    #[test]
    fn a_lost_vault_reply_resends_the_same_envelope_on_the_next_press() {
        let mut answer = secret_answer();
        let first = answer.vault_request().params.clone();
        let (outcome, _, cingulate) = run(
            &mut answer,
            Err(CallError::OutcomeUnknown("lost reply".into())),
            taken(),
        );
        assert_eq!(outcome, Err(Stopped::Unconfirmed));
        assert!(outcome.as_ref().unwrap_err().hides_decline());
        assert_eq!(cingulate, 0);
        assert_eq!(answer.step(), Step::Vault);
        assert_eq!(answer.vault_request().params, first, "the same bytes again");
        let (outcome, vault, cingulate) = run(&mut answer, granted(), taken());
        assert_eq!(outcome, Ok(Answered::Taken));
        assert_eq!((vault, cingulate), (1, 1));
    }

    /// Once the vault holds the grant, a failed answer is sent again alone:
    /// the vault is not asked a second time.
    #[test]
    fn a_failed_answer_is_resent_without_asking_the_vault_again() {
        let mut answer = secret_answer();
        let (outcome, _, _) = run(
            &mut answer,
            granted(),
            Err(CallError::OutcomeUnknown("lost reply".into())),
        );
        assert!(
            matches!(outcome, Err(Stopped::Unanswered(_))),
            "{outcome:?}"
        );
        assert_eq!(answer.step(), Step::Answer);
        let (outcome, vault, cingulate) = run(&mut answer, granted(), taken());
        assert_eq!(outcome, Ok(Answered::Taken));
        assert_eq!((vault, cingulate), (0, 1));
    }

    /// A flow installs only with every secret: a reply that doesn't say the
    /// vault applied the whole batch, such as one refusing a single secret,
    /// never answers the card.
    #[test]
    fn a_flow_needs_every_secret_granted() {
        let card = listed("flow-install-list");
        let mut answer =
            VaultAnswer::new(&card, "install", &[], None, 1_700_000_000_000, &confirm()).unwrap();
        let partly = reply(json!({"results": [
            {"request_id": "01HF7YAT000000000000000001", "outcome": "granted"},
            {"request_id": "01HF7YAT000000000000000002", "outcome": "refused", "code": "approval_invalid"},
        ]}));
        let (outcome, _, cingulate) = run(&mut answer, partly, taken());
        assert!(outcome.is_err(), "{outcome:?}");
        assert_eq!(cingulate, 0);
    }

    /// The envelope names only the requests left switched on, for a duration
    /// every one of them offers.
    #[test]
    fn a_secret_use_envelope_holds_the_switched_on_requests_and_a_shared_duration() {
        let card = listed("secret-use-list");
        let new = |choice: &str, included: &[String], duration| {
            VaultAnswer::new(&card, choice, included, duration, 0, &confirm())
        };
        let one = ["01HF7YAT000000000000000001".to_string()];
        assert!(new("allow", &one, Some(Duration::Once)).is_ok());
        assert!(new("allow", &[], Some(Duration::Once)).is_err());
        assert!(
            new("allow", &one, Some(Duration::Version)).is_err(),
            "a flow-only duration is never offered to a Fonso"
        );
        assert!(new("decline", &[], None).is_err());
    }
}
