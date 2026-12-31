//! Approving a `config_plan` card with the key registered on the computer
//! that filed it. The rules turn one press on the card
//! as it stands into one signed answer, or into nothing. They make no call:
//! the caller runs the signing and sends the answer.
//!
//! A local statement names a key fingerprint. A paired statement names the
//! answering device and pairing instead. Neither can stand in for the other.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::json;
use sha2::{Digest as _, Sha256};

use crate::{
    approval_registration::{LocalBinding, LocalState, Rules as Registration},
    gate::{self, Gate, Operation},
    wire::{
        consent::{AnswerRequest, Card},
        paired_approval::canonical,
    },
};

mod first_allow;
mod paired;
mod plan;
pub use phone_approval::NoDoes;
mod returned;
mod signing;
mod words;
pub use first_allow::{Reviewed, reviewed};
pub use paired::Paired;
pub(crate) use plan::FILER;
pub use plan::{
    File, FileOperation, FileScope, Hidden, KIND, Level, LevelChange, Names, OwnChange, Parts,
    Plan, Replaced, Unreadable, hidden_sides,
};
pub use returned::Accepted;
use returned::Proposed;
pub use signing::{SignError, Signer, SigningInput, SigningJob, SigningResult};
pub(crate) use words::read as read_words;
pub use words::{Said, Words};

#[cfg(test)]
mod tests;

/// What Approvals says it provides once it takes a settings answer signed
/// on this computer itself.
pub const CAPABILITY: &str = "config-plan-local/v1";
/// The feature a reader of settings cards, and every answer to one, declares.
pub const FEATURE: &str = "config-plan";
/// The feature that also asks for a plan's parts beside its changes (see
/// [`Parts`]), declared together with [`FEATURE`]. Without it Approvals leaves
/// out the settings files, the safety level and the unreadable settings, and
/// says that it did, so the card offers only Decline.
pub const FILES_FEATURE: &str = "config-plan-files";
/// Whether this app declares [`FILES_FEATURE`]: the one place that turns it
/// on or off. Off, a card with those parts is declined here and approved on
/// the phone. Read it only through [`features`].
const ASKS_FOR_FILES: bool = true;

/// The features every read that asks for settings cards declares, and every
/// answer to one: Approvals shows and takes a card by the same list.
pub fn features() -> &'static [&'static str] {
    if asks_for_files() {
        &[FEATURE, FILES_FEATURE]
    } else {
        &[FEATURE]
    }
}

fn asks_for_files() -> bool {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(on) = SWITCHED.get() {
        return on;
    }
    ASKS_FOR_FILES
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// What a test set on this thread in place of [`ASKS_FOR_FILES`].
    static SWITCHED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Makes [`features`] name [`FILES_FEATURE`] or not, on this thread, while
/// `during` runs.
#[cfg(any(test, feature = "test-support"))]
pub fn with_files_feature<T>(on: bool, during: impl FnOnce() -> T) -> T {
    /// Puts the switch back even when a failed check unwinds past it.
    struct Back(Option<bool>);
    impl Drop for Back {
        fn drop(&mut self) {
            SWITCHED.set(self.0);
        }
    }
    let _back = Back(SWITCHED.replace(Some(on)));
    during()
}

/// The card's choice that approves the change.
pub const APPROVE: &str = "approve";

const VERSION: &str = "ck-config-consent-local/v1";

/// A paired card without a current check of its link and registered key
/// must never fall back to this computer’s local approval.
#[derive(Clone, Copy)]
pub enum Origin<'a> {
    Here,
    There(Option<&'a Paired>),
}

/// Everything an approval rests on, as the app holds it at one moment.
#[derive(Clone, Copy)]
pub struct Current<'a> {
    /// The card, while a list still holds it.
    pub card: Option<&'a Card>,
    pub origin: Origin<'a>,
    /// The epoch of this computer's own connection; none while there is none.
    pub epoch: Option<u64>,
    /// Whether Approvals on this computer provides [`CAPABILITY`]; none while
    /// that isn't known for the running service.
    pub advertised: Option<bool>,
    pub registration: &'a Registration,
    /// A project's name, for the ids the card's plan names.
    pub project_name: &'a dyn Fn(&str) -> Option<String>,
    /// A workspace's name, the same way.
    pub workspace_name: &'a dyn Fn(&str) -> Option<String>,
    /// These names are still being read, so one that is missing may
    /// yet come.
    pub naming: bool,
    pub now_ms: i64,
}

/// Why a card can't be approved here, or a press came to nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Not a settings card on this computer's own list.
    NotHere,
    /// Approvals on this computer doesn't take such an answer.
    NotOffered,
    Unreadable(Unreadable),
    NotPending,
    /// No registration of this desktop's key that names this computer.
    NotReady,
    /// An answer for this round is under way, or already went.
    RoundSpent,
    Gate(gate::Refusal),
    /// Something the press was made on is different now.
    Changed,
    Unsigned(SignError),
    SignatureDoesNotVerify,
}

/// Where a settings card stands on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Only the phone can approve it.
    Phone(Refusal),
    /// It could be approved here but for what [`LocalState`] says of this
    /// desktop's key: not set up, being set up, or not read yet.
    Registration(LocalState),
    /// Approve is offered, unless its round is spent.
    Ready,
}

/// Where `current`'s card stands, apart from any answer already made.
pub fn standing(current: &Current<'_>) -> Standing {
    match readable(current) {
        Ok(_) => {}
        Err(Refusal::NotOffered) if current.advertised.is_none() => {
            return Standing::Registration(LocalState::Reading);
        }
        Err(Refusal::Unreadable(Unreadable::Project)) if current.naming => {
            return Standing::Registration(LocalState::Reading);
        }
        Err(refusal) => return Standing::Phone(refusal),
    }
    if matches!(current.origin, Origin::There(Some(_))) {
        return Standing::Ready;
    }
    let registration = current.registration;
    // The vault signs no change of settings.
    if registration.vault_keeps_key() {
        return Standing::Phone(Refusal::NotReady);
    }
    match registration.local_state() {
        Some(LocalState::On) if bound(current).is_some() => Standing::Ready,
        // Setting up is no use while nothing says how a statement would have
        // to name this computer.
        Some(LocalState::Off) if !registration.local_computer_named() => {
            Standing::Phone(Refusal::NotReady)
        }
        Some(
            state @ (LocalState::Off
            | LocalState::Reading
            | LocalState::SettingUp
            | LocalState::TurningOff
            | LocalState::Confirming),
        ) => Standing::Registration(state),
        _ => Standing::Phone(Refusal::NotReady),
    }
}

/// Whether `card` is a settings card that stays open until somebody answers
/// it. Nothing happens to it by itself, so no page may name an answer that
/// comes from not answering.
pub fn waits_for_an_answer(card: &Card) -> bool {
    card.kind == KIND && card.expires_at.is_none()
}

/// What a card without an end says once it ended although nobody answered it.
/// The changes stand in the settings files, and the service asks for them
/// again with a new card. A card with an end can belong to a change that is
/// dropped with it, so it never says this.
pub const ENDED_UNANSWERED: &str = "This request ended without an answer. The changes still wait, and a new request comes for them.";

/// The card and the names on it, when this computer could approve it
/// given a registration.
fn readable<'a>(current: &Current<'a>) -> Result<(&'a Card, Names), Refusal> {
    let card = current.card.ok_or(Refusal::NotPending)?;
    let plan = card.plan.as_ref().ok_or(Refusal::NotHere)?;
    if card.kind != KIND {
        return Err(Refusal::NotHere);
    }
    match current.origin {
        Origin::Here if current.advertised != Some(true) => return Err(Refusal::NotOffered),
        Origin::There(Some(there)) if there.holds(card) => {}
        Origin::There(_) => return Err(Refusal::NotHere),
        Origin::Here => {}
    }
    let names = plan
        .shown_in_full(current.project_name, current.workspace_name)
        .map_err(Refusal::Unreadable)?;
    // A card without an end waits until somebody answers it.
    if card.state != "pending" || card.expires_at.is_some_and(|end| current.now_ms >= end) {
        return Err(Refusal::NotPending);
    }
    Ok((card, names))
}

/// The registration, read over the connection that is current now.
fn bound(current: &Current<'_>) -> Option<LocalBinding> {
    current
        .registration
        .local_binding()
        .filter(|binding| current.epoch == Some(binding.target().epoch))
}

#[derive(Clone, PartialEq)]
enum Binding {
    Here(Box<LocalBinding>),
    There(Box<Paired>),
}

impl Binding {
    fn approval_key(&self) -> &crate::approval_registration::ApprovalKey {
        match self {
            Self::Here(binding) => binding.approval_key(),
            Self::There(there) => &there.binding.approval_key,
        }
    }
}

/// A card as it can be approved now. Two are equal only while the card, the
/// names it was shown with and the registration are all the same.
#[derive(Clone, PartialEq)]
pub struct Review {
    card: Box<Card>,
    names: Names,
    binding: Binding,
}

impl Review {
    fn of(current: &Current<'_>) -> Result<Self, Refusal> {
        let (card, names) = readable(current)?;
        Ok(Self {
            card: Box::new(card.clone()),
            names,
            binding: match current.origin {
                Origin::Here => Binding::Here(Box::new(bound(current).ok_or(Refusal::NotReady)?)),
                Origin::There(Some(there)) => Binding::There(Box::new(there.clone())),
                Origin::There(None) => return Err(Refusal::NotHere),
            },
        })
    }

    pub fn card(&self) -> &Card {
        &self.card
    }

    pub fn paired(&self) -> Option<&Paired> {
        match &self.binding {
            Binding::Here(_) => None,
            Binding::There(there) => Some(there),
        }
    }

    pub fn computer_name(&self) -> Option<&str> {
        self.paired().map(|there| there.name.as_str())
    }

    fn round(&self) -> Round {
        Round {
            computer: self.paired().map(|there| there.computer().to_owned()),
            card: self.card.id.clone(),
            round: self.card.round,
            created_at: self.card.created_at,
        }
    }

    /// The approval of exactly this card, its statement issued at `now_ms`.
    pub fn prepare(self, now_ms: i64) -> Result<Prepared, Refusal> {
        let plan = self.card.plan.as_ref().ok_or(Refusal::NotHere)?;
        let signable = plan.signable().map_err(Refusal::Unreadable)?;
        let digest = signable.digest.clone();
        let statement = match &self.binding {
            Binding::There(there) => {
                paired::statement(&self.card, &there.binding.facts.pairing, now_ms)?
            }
            Binding::Here(binding) => canonical::encode(&json!({
                "v": VERSION,
                "computer": binding.computer(),
                "elicitation_id": self.card.id,
                "round": self.card.round.to_string(),
                "plan_digest": signable.digest,
                "base_revision": signable.base_revision,
                "decision": "approved",
                "issued_at_ms": now_ms.to_string(),
                "local_key_fingerprint": binding.key_fingerprint(),
            }))
            .expect("a statement of strings encodes"),
        };
        Ok(Prepared {
            review: self,
            digest,
            statement,
        })
    }
}

/// One approval, its statement fixed, with nothing signed or reserved yet.
pub struct Prepared {
    review: Review,
    digest: String,
    statement: String,
}

impl Prepared {
    pub fn operation(&self) -> Operation {
        let card = &self.review.card;
        Operation {
            kind: "settings_card.approve",
            target: card.id.clone(),
            choice: [
                APPROVE,
                &self.digest,
                &card.round.to_string(),
                &hex::encode(Sha256::digest(self.statement.as_bytes())),
            ]
            .map(|part| format!("{}:{part}", part.len()))
            .concat(),
        }
    }
}

/// One card at one round, apart from a later card that reuses its id.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Round {
    computer: Option<String>,
    card: String,
    round: u64,
    created_at: i64,
}

enum Phase {
    Checking(Arc<()>),
    Sent {
        attempt: Arc<()>,
        change: Option<Box<Proposed>>,
    },
    Spent,
}

/// What became of the approval of a card's round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoundState {
    /// The person is being asked to confirm it.
    Checking,
    /// The signed answer is on its way.
    Sent,
    /// An answer went. This app never makes another for the round.
    Spent,
}

/// The rounds approved here since the app started. A card that was answered
/// before then is no longer listed as waiting.
#[derive(Default)]
pub struct Rules {
    rounds: HashMap<Round, Phase>,
    accepted: Vec<Accepted>,
}

impl Rules {
    /// What a press on the card would approve now; an error while none can.
    pub fn review(&self, current: &Current<'_>) -> Result<Review, Refusal> {
        let review = Review::of(current)?;
        if self.under_way(&review.card.id).is_some() || self.rounds.contains_key(&review.round()) {
            return Err(Refusal::RoundSpent);
        }
        Ok(review)
    }

    /// Spends the press for exactly `prepared`, even when it comes to
    /// nothing, and reserves the round while the person is asked.
    pub fn start(
        &mut self,
        current: &Current<'_>,
        prepared: Prepared,
        gate: &mut Gate,
        monotonic: Instant,
    ) -> Result<SigningJob, Refusal> {
        let now = self.review(current);
        gate.consume(&prepared.operation(), monotonic)
            .map_err(Refusal::Gate)?;
        if now? != prepared.review {
            return Err(Refusal::Changed);
        }
        Ok(self.begin(prepared))
    }

    /// Reserves the round of an approval whose press was used and whose card
    /// was found unchanged.
    fn begin(&mut self, prepared: Prepared) -> SigningJob {
        let attempt = Arc::new(());
        self.rounds
            .insert(prepared.review.round(), Phase::Checking(attempt.clone()));
        SigningJob { prepared, attempt }
    }

    /// The one answer to send, once the person confirmed: only while the
    /// card, its plan, its names and the registration are all still what the
    /// press was made on, and the signature is by that very key over that
    /// very statement. Anything else gives the round back and sends nothing.
    pub fn signed(
        &mut self,
        current: &Current<'_>,
        signed: SigningResult,
    ) -> Result<AnswerRequest, Refusal> {
        let SigningResult {
            prepared,
            attempt,
            signature,
        } = signed;
        let round = prepared.review.round();
        if !matches!(self.rounds.get(&round), Some(Phase::Checking(held)) if Arc::ptr_eq(held, &attempt))
        {
            return Err(Refusal::Changed);
        }
        self.rounds.remove(&round);
        let signature = signature.map_err(Refusal::Unsigned)?;
        if Review::of(current).ok().as_ref() != Some(&prepared.review) {
            return Err(Refusal::Changed);
        }
        if !prepared
            .review
            .binding
            .approval_key()
            .verify(prepared.statement.as_bytes(), &signature)
        {
            return Err(Refusal::SignatureDoesNotVerify);
        }
        let change = Proposed::filed(&prepared.review.card, round.computer.is_none()).map(Box::new);
        self.rounds.insert(
            round,
            Phase::Sent {
                attempt: attempt.clone(),
                change,
            },
        );
        Ok(AnswerRequest::signed_settings(
            &prepared.review.card,
            &URL_SAFE_NO_PAD.encode(prepared.statement.as_bytes()),
            &URL_SAFE_NO_PAD.encode(signature),
            attempt,
        ))
    }

    /// The answer was never handed to the connection, so its round is free
    /// for a new press. Only for that case: an answer that may have left
    /// goes to [`Self::answered`].
    pub fn never_left(&mut self, request: &AnswerRequest) {
        if let Some(round) = self.sent(request) {
            self.rounds.remove(&round);
        }
    }

    /// The answer went, whatever came back. Its round stays spent, but only
    /// a reply confirming acceptance can explain a later request.
    pub fn answered(&mut self, request: &AnswerRequest, at: i64, taken: bool) {
        if let Some(round) = self.sent(request)
            && let Some(phase) = self.rounds.get_mut(&round)
            && let Phase::Sent {
                change: Some(change),
                ..
            } = std::mem::replace(phase, Phase::Spent)
            && taken
        {
            self.remember(round, *change, at);
        }
    }

    fn sent(&self, request: &AnswerRequest) -> Option<Round> {
        let attempt = request.settings_attempt()?;
        self.rounds
            .iter()
            .find(|(_, phase)| matches!(phase, Phase::Sent { attempt: held, .. } if Arc::ptr_eq(held, attempt)))
            .map(|(round, _)| round.clone())
    }

    /// Where an approval of card `id` that hasn't ended stands, even one of
    /// an earlier version of the card: the person is asked one thing at a
    /// time about it.
    pub fn under_way(&self, id: &str) -> Option<RoundState> {
        self.rounds
            .iter()
            .filter(|(round, _)| round.card == id)
            .find_map(|(_, phase)| match phase {
                Phase::Checking(_) => Some(RoundState::Checking),
                Phase::Sent { .. } => Some(RoundState::Sent),
                Phase::Spent => None,
            })
    }

    /// What became of an approval of `card`'s round; none while it is free.
    pub fn round(&self, card: &Card) -> Option<RoundState> {
        self.round_on(card, None)
    }

    pub fn round_on(&self, card: &Card, computer: Option<&str>) -> Option<RoundState> {
        let round = Round {
            computer: computer.map(str::to_owned),
            card: card.id.clone(),
            round: card.round,
            created_at: card.created_at,
        };
        Some(match self.rounds.get(&round)? {
            Phase::Checking(_) => RoundState::Checking,
            Phase::Sent { .. } => RoundState::Sent,
            Phase::Spent => RoundState::Spent,
        })
    }
}
