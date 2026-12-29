use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};

use super::AttemptKey;
use super::envelope::{Envelope, lower_hex};
use super::receipt::Sent;
use super::signing::SigningJob;
use crate::approval_registration::{
    ApprovalKey, ConnectionIdentity, LiveRoute, PairingIdentity, RouteGeneration, Rules,
};
use crate::fleet_secret_card::{
    Action, Filing, MOST_SAFE, Refusal, Route, allow_eligibility, allow_enabled,
};
use crate::gate::Operation;
use crate::wire::Op;
use crate::wire::consent::{Card, HOUR_FEATURE};
use crate::wire::paired_approval::registration::RegisteredFacts;
use crate::wire::vault_approval::Duration;
use crate::wire::vault_cards::{SecretUse, Statement};

/// A pending filing and the paired link allocation its watch delivered it
/// over. The watch owner must retire it on loss, replacement or a conflicting
/// observation, even if an unchanged row remains visible.
#[derive(Clone, PartialEq)]
pub struct Served {
    filing: Arc<Filing>,
    route: ConnectionIdentity,
    observation: u64,
}

impl Served {
    /// Capture at watch delivery, not when a button is pressed. `observation`
    /// distinguishes a fresh filing after loss from one that has been retired.
    pub fn from_watch(card: &Card, route: &LiveRoute, observation: u64) -> Option<Self> {
        if card.state != "pending" || !matches!(route.generation(), RouteGeneration::Paired(_)) {
            return None;
        }
        Some(Self {
            filing: card.fleet.clone()?,
            route: route.identity(),
            observation,
        })
    }

    /// Whether this is what a watch delivery of pending `card` over `route`
    /// would capture now, observation aside: the same filing over the same
    /// link allocation.
    pub(crate) fn serves(&self, card: &Card, route: &LiveRoute) -> bool {
        card.state == "pending"
            && card.fleet.as_ref() == Some(&self.filing)
            && self.route == route.identity()
    }

    /// The count that tells this delivery from every earlier capture.
    pub fn observation(&self) -> u64 {
        self.observation
    }

    pub(super) fn filing(&self) -> &Arc<Filing> {
        &self.filing
    }

    pub(super) fn route(&self) -> &ConnectionIdentity {
        &self.route
    }

    /// The fingerprint that serves the paired computer's list the card was
    /// delivered on.
    pub fn computer(&self) -> &str {
        self.route.computer()
    }

    /// Whether the card was delivered over the very link allocation `live`
    /// holds, under its binding number.
    pub fn came_over(&self, live: &LiveRoute) -> bool {
        self.route == live.identity()
    }

    /// Whether this capture is of `filing`, exactly as served, over the
    /// very link allocation `route` names.
    pub(super) fn is(&self, filing: &Filing, route: &ConnectionIdentity) -> bool {
        *self.filing == *filing && self.route == *route
    }
}

/// The approval key and the matching eligible observation for this serving
/// and pairing: what a status read of the paired computer, sent after the
/// card was listed over the link that served it, said ([`super::ready`]).
#[derive(Clone, PartialEq, Eq)]
pub struct Readiness {
    route: ConnectionIdentity,
    observation: u64,
    pairing: PairingIdentity,
    key: ApprovalKey,
    registration: RegisteredFacts,
    since_ms: u64,
}

impl Readiness {
    /// Whether this readiness was observed for the watch delivery that
    /// captured `served`: the same link allocation and observation.
    pub fn serves(&self, served: &Served) -> bool {
        self.route == served.route && self.observation == served.observation
    }

    /// The readiness a status read found for `served`: the pairing it
    /// answered for, this desktop's approval key it named and the
    /// registration it reported, counting since `since_ms`.
    pub(super) fn observed(
        served: &Served,
        pairing: PairingIdentity,
        key: ApprovalKey,
        registration: RegisteredFacts,
        since_ms: u64,
    ) -> Self {
        Self {
            route: served.route.clone(),
            observation: served.observation,
            pairing,
            key,
            registration,
            since_ms,
        }
    }

    /// Supplies a synthetic positive status without opening a key store or
    /// sending a status read. The review still checks every binding and the
    /// reported fingerprint against the key it will verify with.
    #[cfg(any(test, feature = "test-support"))]
    pub fn for_tests(
        served: &Served,
        pairing: PairingIdentity,
        key: ApprovalKey,
        registration: RegisteredFacts,
        since_ms: u64,
    ) -> Self {
        Self::observed(served, pairing, key, registration, since_ms)
    }
}

/// Current inputs from the route, watch, registration and dialog owners.
pub struct Facts<'a> {
    pub served: &'a Served,
    pub live: &'a LiveRoute,
    /// The full paired inventory as (fingerprint, box id), without deduping.
    pub paired: &'a [(&'a str, Option<&'a str>)],
    pub local_machine: Option<&'a str>,
    pub registrations: &'a Rules,
    pub readiness: Option<&'a Readiness>,
    pub duration: Duration,
    /// The window that owns the review and whose gate must spend the press.
    pub window: u64,
    /// The dialog opening that drew the review: a review drawn in one
    /// opening never stands in another, even in the same window.
    pub opening: u64,
    /// The dialog owner advances this when an opening loses any review input,
    /// including selection or readiness, even if the earlier value returns.
    pub review_revision: u64,
}

/// The immutable paired Allow that a window drew. It is not a permission to
/// sign; a real activation must spend its own operation first.
#[derive(Clone, PartialEq)]
pub struct Review {
    served: Served,
    id: String,
    round: Option<u64>,
    machine: String,
    statement: Statement,
    duration: Duration,
    created_at_ms: i64,
    expires_at_ms: i64,
    ready: Readiness,
    window: u64,
    opening: u64,
    review_revision: u64,
}

/// What a paired Allow's review checks of a card before this desktop's
/// readiness there: the card itself, the link that served it, the
/// computer it names, its round, its filing time and deadline on the
/// clock, and the duration picked. Only a card that passes all of them
/// has its readiness asked about and shown ([`super::ready`]).
#[derive(Clone, PartialEq)]
pub struct Awaiting {
    machine: String,
    round: Option<u64>,
    statement: Statement,
    duration: Duration,
    created_at_ms: i64,
    expires_at_ms: i64,
}

impl Awaiting {
    /// When the card was filed, as served: a nonnegative safe integer no
    /// later than the clock the checks were made on.
    pub fn created_at_ms(&self) -> i64 {
        self.created_at_ms
    }
}

/// The checks [`review`] makes before readiness, at `now_ms` on the clock
/// of the paired computer that filed the card. The transport
/// fingerprint names the serving member; the box id and local description
/// are independent evidence about machines, not member ids. Readiness and
/// the registrations in `facts` are not read.
pub fn awaiting(card: &Card, facts: &Facts<'_>, now_ms: i64) -> Result<Awaiting, Refusal> {
    let fleet = allow_eligibility(card, Route::Paired)?;
    let served = facts.served;
    let filing = card.fleet.as_ref().ok_or(Refusal::Unreadable)?;
    if *filing != served.filing || served.route != facts.live.identity() {
        return Err(Refusal::Unserved);
    }
    let computer = served.route.computer();
    let mut entries = facts.paired.iter().filter(|(f, _)| *f == computer);
    let machine = entries
        .next()
        .and_then(|(_, machine)| *machine)
        .filter(|machine| lower_hex(machine, 32))
        .ok_or(Refusal::Machine)?;
    if entries.next().is_some()
        || facts
            .paired
            .iter()
            .filter(|(_, m)| *m == Some(machine))
            .count()
            != 1
        || facts.local_machine == Some(machine)
        || (!fleet.offers_records() && fleet.computer.machine_id.as_deref() != Some(machine))
        || !lower_hex(computer, 32)
        || fleet.item.decoded.member_id.strip_prefix("fed-computer:") != Some(computer)
    {
        return Err(Refusal::Machine);
    }
    let round = filing
        .round()
        .map(|round| safe(round).and_then(|round| u64::try_from(round).ok()))
        .map(|round| round.ok_or(Refusal::Unreadable))
        .transpose()?;
    // The filing time counts only when served as a nonnegative safe
    // integer no later than now, decided before readiness compares it.
    let created_at_ms = filing
        .created_at_ms()
        .and_then(safe)
        .ok_or(Refusal::Deadline)?;
    let expires_at_ms = filing.deadline().ok_or(Refusal::Deadline)?;
    if expires_at_ms != fleet.item.decoded.request_expires_at_ms
        || !open_at(now_ms, created_at_ms, expires_at_ms)
    {
        return Err(Refusal::Deadline);
    }
    let duration = facts.duration;
    if !fleet.item.decoded.durations.contains(&duration)
        || !matches!(
            duration,
            Duration::Once | Duration::Hour | Duration::Session
        )
        || matches!(fleet.item.decoded.use_, SecretUse::Local(_)) && duration != Duration::Once
    {
        return Err(Refusal::Duration);
    }
    Ok(Awaiting {
        machine: machine.to_owned(),
        round,
        statement: fleet.item.clone(),
        duration,
        created_at_ms,
        expires_at_ms,
    })
}

/// Pure validation against the filing route and its current registration:
/// [`awaiting`]'s checks, then the readiness in `facts` for this very
/// delivery and pairing, naming this desktop's approval key, counting
/// since no later than the card was filed.
pub fn review(card: &Card, facts: &Facts<'_>, now_ms: i64) -> Result<Review, Refusal> {
    let Awaiting {
        machine,
        round,
        statement,
        duration,
        created_at_ms,
        expires_at_ms,
    } = awaiting(card, facts, now_ms)?;
    let served = facts.served;
    let pairing = facts
        .registrations
        .pairing_identity(served.route.computer())
        .ok_or(Refusal::Readiness)?;
    let ready = facts.readiness.ok_or(Refusal::Readiness)?;
    let registered = &ready.registration;
    if ready.route != served.route
        || ready.observation != served.observation
        || ready.pairing != pairing
        || registered.pairing.computer != pairing.remote_static_key()
        || registered.pairing.pairing_id != pairing.pairing_id()
        || registered.pairing.device_fingerprint != pairing.device_fingerprint()
        || registered.approval_key_fingerprint != hex::encode(ready.key.fingerprint())
        || ready.key.public().len() != 65
        || u64::try_from(created_at_ms).map_or(true, |filed| filed < ready.since_ms)
    {
        return Err(Refusal::Readiness);
    }
    Ok(Review {
        served: served.clone(),
        id: card.id.clone(),
        round,
        machine,
        statement,
        duration,
        created_at_ms,
        expires_at_ms,
        ready: ready.clone(),
        window: facts.window,
        opening: facts.opening,
        review_revision: facts.review_revision,
    })
}

fn safe(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .filter(|value| (0..=MOST_SAFE).contains(value))
}

fn open_at(now_ms: i64, created_at_ms: i64, expires_at_ms: i64) -> bool {
    (0..=MOST_SAFE).contains(&now_ms) && created_at_ms <= now_ms && now_ms < expires_at_ms
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivationError {
    Review(Refusal),
    Stale,
    Held,
    Gate,
    Signature,
}

impl Review {
    /// The app-wide exclusion key does not change with links or a redraw.
    pub fn key(&self) -> AttemptKey {
        AttemptKey::new(
            self.served.route.computer(),
            Some(self.ready.pairing.pairing_id()),
            &self.id,
            self.round,
        )
    }

    /// The card's id.
    pub fn card(&self) -> &str {
        &self.id
    }

    /// The window that drew the review, whose gate a press must spend.
    pub fn window(&self) -> u64 {
        self.window
    }

    /// The dialog opening that drew the review.
    pub fn opening(&self) -> u64 {
        self.opening
    }

    /// The window and the dialog opening that drew the review: the only
    /// ones whose press may hold its filing, hand its answer on or let it
    /// go.
    pub fn owner(&self) -> super::Owner {
        super::Owner {
            window: self.window,
            opening: self.opening,
        }
    }

    /// Whether `now_ms` is a safe clock within the filing's own times:
    /// at or after its filing, strictly before its deadline.
    pub fn open_at(&self, now_ms: i64) -> bool {
        open_at(now_ms, self.created_at_ms, self.expires_at_ms)
    }

    fn check(&self, current: Option<&Self>, now_ms: i64) -> Result<(), ActivationError> {
        if !allow_enabled() {
            return Err(ActivationError::Review(Refusal::Off));
        }
        if !open_at(now_ms, self.created_at_ms, self.expires_at_ms) {
            return Err(ActivationError::Review(Refusal::Deadline));
        }
        if current != Some(self) {
            return Err(ActivationError::Stale);
        }
        Ok(())
    }

    fn operation(&self, envelope: Option<&Envelope>) -> Operation {
        let round = self.round.unwrap_or(0).to_string();
        let mut choice = vec![
            round.as_str(),
            self.choice_id(),
            self.ready.pairing.pairing_id(),
            &self.ready.registration.approval_key_fingerprint,
        ];
        // One card then offers several ways to answer, so the press also
        // names what it lets whom use.
        if self.served.filing.offers_choice() {
            choice.extend(self.statement.names());
        }
        Operation {
            kind: "fleet_secret_card.allow",
            target: components([self.served.route.computer(), &self.id]),
            choice: components(envelope.map(Envelope::digest).into_iter().chain(choice)),
        }
    }

    /// The option of the card this Allow answers with.
    fn choice_id(&self) -> &'static str {
        self.served.filing.choice_id(Action::Allow, self.duration)
    }

    /// The per-window gate callback consumes this real activation even if
    /// it cannot issue an envelope. The caller checks app-wide exclusion at
    /// the press and must hold the key before starting the computer check.
    /// A readying press or a repeated key is not an activation.
    ///
    /// `vault_now_ms` checks the filing's deadline and dates the envelope:
    /// both are on the clock of the vault that will take the envelope.
    pub fn activate(
        self,
        current: Option<&Self>,
        attempt_free: bool,
        vault_now_ms: i64,
        spend: impl FnOnce(&Operation) -> bool,
    ) -> Result<Issued, ActivationError> {
        let envelope = self.check(current, vault_now_ms).and_then(|()| {
            if !attempt_free {
                return Err(ActivationError::Held);
            }
            Envelope::issue(
                &[(&self.statement.request_id, &self.statement.statement_b64url)],
                self.duration,
                &self.ready.registration.approval_key_fingerprint,
                vault_now_ms,
            )
            .map_err(ActivationError::Review)
        });
        if !spend(&self.operation(envelope.as_ref().ok())) {
            return Err(ActivationError::Gate);
        }
        Ok(Issued {
            envelope: envelope?,
            review: self,
            job_taken: false,
        })
    }
}

/// `parts` as one text that no other parts give, each with its length.
pub(in crate::fleet_secret_card) fn components<'a>(
    parts: impl IntoIterator<Item = &'a str>,
) -> String {
    parts
        .into_iter()
        .map(|part| format!("{}:{part}", part.len()))
        .collect()
}

/// One envelope, frozen at activation. It cannot be cloned or reissued
/// after the computer check.
pub struct Issued {
    envelope: Envelope,
    review: Review,
    /// Whether its one signing job was taken: the bytes go to this
    /// computer's check once.
    job_taken: bool,
}

impl Issued {
    pub fn bytes_to_sign(&self) -> &[u8] {
        self.envelope.bytes()
    }

    /// The review the envelope was issued from.
    pub fn review(&self) -> &Review {
        &self.review
    }

    /// The envelope's bytes for this computer's check, once: a second call
    /// gives none, so one press asks the person once.
    pub fn signing_job(&mut self) -> Option<SigningJob> {
        if std::mem::replace(&mut self.job_taken, true) {
            return None;
        }
        Some(SigningJob {
            bytes: self.envelope.bytes().to_vec(),
        })
    }

    /// Verify the result of the computer check against the same drawn
    /// review, using the original bytes and the registered approval key.
    pub fn verify(
        self,
        current: Option<&Review>,
        signature: &[u8],
        now_ms: i64,
    ) -> Result<Signed, ActivationError> {
        self.review.check(current, now_ms)?;
        if signature.len() > 72
            || !self
                .review
                .ready
                .key
                .verify(self.envelope.bytes(), signature)
        {
            return Err(ActivationError::Signature);
        }
        Ok(Signed {
            issued: self,
            signature: URL_SAFE_NO_PAD.encode(signature),
        })
    }
}

/// A checked signature, not yet handed to the paired transport.
pub struct Signed {
    issued: Issued,
    signature: String,
}

impl Signed {
    /// The review the signed envelope was issued from.
    pub fn review(&self) -> &Review {
        &self.issued.review
    }

    /// The answering device (not the serving member or signing key) used
    /// for matching a later receipt on the original pairing.
    pub fn answering_device(&self) -> &str {
        self.issued.review.ready.pairing.device_fingerprint()
    }

    /// Consume the one signed answer only for the current review and the
    /// original live link. The transport owner must still check the window
    /// and reservation and use a send that cannot retry or change route.
    /// Besides what goes over the link, it gives what a record of this
    /// answer must carry ([`Sent`]), with the device this desktop answers as
    /// on the review's pairing, which the check against the current review
    /// has just found unchanged.
    pub fn handoff(
        self,
        current: Option<&Review>,
        live: &LiveRoute,
        now_ms: i64,
    ) -> Result<(Op, Value, Sent), ActivationError> {
        let review = self.issued.review;
        review.check(current, now_ms)?;
        if live.identity() != review.served.route {
            return Err(ActivationError::Stale);
        }
        let choice = review.choice_id();
        let (params, answer) = answer_params(&review, &self.issued.envelope, &self.signature);
        let sent = Sent::new(
            review.key(),
            review.owner(),
            &review.served,
            review.ready.pairing.device_fingerprint(),
            answer,
            choice,
        );
        Ok((Op::ConsentAnswer, params, sent))
    }
}

/// A permission card also repeats what the envelope says, without the
/// envelope or its signature, which stand beside it.
pub(super) fn answer_params(
    review: &Review,
    envelope: &Envelope,
    signature: &str,
) -> (Value, Value) {
    let envelope_b64url = URL_SAFE_NO_PAD.encode(envelope.bytes());
    let answer = json!({
        "decision": "allow",
        "duration": review.duration.as_str(),
        "envelope_b64url": envelope_b64url,
        "envelope_sha256": envelope.digest(),
        "items": [{
            "decision": "allow",
            "request_id": review.statement.request_id,
        }],
        "signature_b64url": signature,
    });
    let filing = &review.served.filing;
    let features = filing.answer_features();
    let hour = features.contains(&HOUR_FEATURE);
    let mut params = json!({
        "choiceId": review.choice_id(),
        "clientFeatures": features,
        "elicitationId": review.id,
        "envelope_b64url": envelope_b64url,
    });
    if !hour {
        params["signature_b64url"] = json!(signature);
    }
    if filing.offers_choice() {
        let mut repeated = answer.clone();
        if let Some(fields) = repeated.as_object_mut() {
            // Match the recorded field order for a card with the new hour,
            // without reordering bytes that older cards already send.
            if hour {
                fields.retain(|name, _| {
                    !matches!(name.as_str(), "envelope_b64url" | "signature_b64url")
                });
            } else {
                fields.remove("envelope_b64url");
                fields.remove("signature_b64url");
            }
        }
        params["secretUseAnswer"] = repeated;
    }
    if hour {
        params["signature_b64url"] = json!(signature);
    }
    (params, answer)
}
