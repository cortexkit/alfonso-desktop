//! Confirming a permission that waits on this computer, and lifting a "no"
//! that holds on several, from the Permissions page.
//!
//! Both are the same steps. Approvals prepares the records to sign for the
//! rows the person pressed ([`prepare`]), the dialog shows what they say, and
//! one press on its button is one operation at the input gate: the rows, the
//! digest of every record and the key that signs. Then this computer checks
//! that it's the person, once, the key signs once, and all signed records go
//! out in one call ([`publish`]). The rules here decide each step and make no
//! call themselves.
//!
//! Turning a plugin on for a Fonso on all of the person's computers is a
//! third use of the same steps: Service Connections prepares it
//! ([`plugins`]), and no row of the list stands for it yet. Where one
//! everyday permission is all there is to sign, this computer's second key can
//! sign that after the press, without a check. A rule that lets a Fonso use
//! one tool without asking is a fourth ([`rules`]).
//!
//! Nothing here outlives its dialog. A prepared record is dropped with it,
//! with the connection it was read over, and as soon as the list says
//! something else about one of its rows.

use std::sync::{Arc, Weak};
use std::time::Instant;

use crate::approval_registration::{ApprovalKey, GrantBinding, Rules as Registration, SigningKey};
use crate::gate::{self, Gate, Operation};
use crate::second_key::{Place, Rules as SecondKey, TapKey};
use crate::wire::permissions::{Effect, Grant, Inventory};

pub mod answer;
mod exactly;
pub mod permission;
pub mod plugins;
pub mod prepare;
pub mod publish;
pub mod review;
pub mod rules;
mod signing;

pub use exactly::Fonso;
pub use prepare::{New, Prepared, Record};
pub use signing::{Second, SignError, Signer, SigningInput, SigningJob, SigningResult};

#[cfg(any(test, feature = "test-support"))]
pub mod samples;
#[cfg(test)]
mod tests;

/// Whether the app shows permissions that count on several computers, and
/// has them confirmed and lifted here. Read it only through [`offered`]. A
/// trial program has it on, and with it the parts on a connection's page and on
/// Permissions.
pub const OFFERED: bool = cfg!(feature = "permissions-preview");

/// [`OFFERED`], or what a test set for its own thread.
pub fn offered() -> bool {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(on) = SWITCHED.get() {
        return on;
    }
    OFFERED
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// What a test set in place of [`OFFERED`].
    static SWITCHED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Has [`offered`] answer `on` on this thread until the returned scope is
/// dropped, by the end of a test or by a panic unwinding through it.
#[cfg(any(test, feature = "test-support"))]
pub fn offer_for_tests(on: bool) -> Offered {
    Offered {
        before: SWITCHED.replace(Some(on)),
        _thread: std::marker::PhantomData,
    }
}

/// See [`offer_for_tests`]. It can't leave its thread, since what it sets is
/// that thread's alone.
#[cfg(any(test, feature = "test-support"))]
#[must_use = "the switch is set only while the scope is held"]
pub struct Offered {
    before: Option<bool>,
    _thread: std::marker::PhantomData<*const ()>,
}

#[cfg(any(test, feature = "test-support"))]
impl Drop for Offered {
    fn drop(&mut self) {
        SWITCHED.set(self.before);
    }
}

/// What a read of the list, and [`prepare`], declare in `clientFeatures`.
/// Without it Approvals lists no permission that waits and no "no" that can
/// be lifted here.
pub const FEATURE: &str = "permissions-sign";

/// The most rows one press covers. One signature may cover 64 records
/// (`cortexkit_fleet_records::MAX_DIGESTS`), but a computer whose Approvals is
/// older than 0.82.0 refuses more than 32, and it doesn't say which it has.
pub const AT_ONCE: usize = 32;

/// The most permissions that one press on a card or in a review gives: those
/// of its ticks, one each, and that of the chosen answer. It is what one
/// signature covers. No older computer files a card or a review with more
/// than it takes itself.
pub const TICKED_AT_ONCE: usize = cortexkit_fleet_records::MAX_DIGESTS;

/// How far a record's issue time may lie ahead of this computer's clock.
const ISSUE_SKEW_MS: i64 = 300_000;
/// The same for a lift, which the Credential Vault signs only within less.
const LIFT_SKEW_MS: i64 = 120_000;

/// What a press asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    /// To let waiting permissions count.
    Confirm,
    /// To lift a "no".
    Lift,
    /// To let a Fonso use the plugins that were switched on for it.
    SwitchOn,
    /// To add a rule that lets a Fonso do one thing without asking.
    AddRule,
}

impl Action {
    fn wire(self) -> &'static str {
        match self {
            Self::Confirm => "confirm",
            Self::Lift => "lift",
            Self::SwitchOn => "switch_on",
            Self::AddRule => "add_rule",
        }
    }

    /// The most rows one press may cover. A lift is signed by itself, so it
    /// is always for one row, and one press adds one rule.
    pub fn most(self) -> usize {
        match self {
            Self::Confirm | Self::SwitchOn => AT_ONCE,
            Self::Lift | Self::AddRule => 1,
        }
    }

    /// What the dialog asks and what this computer's check repeats, for
    /// `count` permissions, or for the "no"s of the one Fonso `lets`.
    pub fn question(self, count: usize, lets: Option<&str>) -> String {
        match (self, lets) {
            (Self::Lift, Some(fonso)) => format!("Let {fonso} ask again?"),
            (Self::Lift, None) => "Let these Fonsos ask again?".to_owned(),
            (_, _) if count == 1 => "Confirm this permission?".to_owned(),
            (_, _) => format!("Confirm {count} permissions?"),
        }
    }
}

/// One pressed row, as the list gave it: what names its record, and the
/// computers the record is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub module: String,
    pub id: String,
    /// The digest of the record the row belongs to.
    pub record_digest: String,
    /// That record's own id.
    record_id: String,
    row_key: String,
    /// Sorted; none for a "no" on every computer.
    computers: Option<Vec<String>>,
}

impl Target {
    /// The row `grant`, when `action` can be asked for it now.
    pub fn of(grant: &Grant, action: Action) -> Option<Self> {
        let asks = match action {
            Action::Confirm => grant.waiting && grant.effect == Effect::Allow,
            Action::Lift => grant.is_shared_no(),
            Action::SwitchOn | Action::AddRule => false,
        };
        if !asks || grant.flagged() || grant.revoke_pending {
            return None;
        }
        let shared = grant.shared.as_ref()?;
        // One whose removal was asked for isn't there to confirm.
        if shared.removal.is_some() {
            return None;
        }
        let mut computers: Vec<String> = shared
            .computers
            .iter()
            .map(|one| one.machine_id.clone())
            .collect();
        computers.sort_unstable();
        Some(Self {
            module: grant.module.clone(),
            id: grant.id.clone(),
            record_digest: shared.record_digest.clone(),
            record_id: shared.grant_id.clone(),
            row_key: shared.row_key.clone(),
            computers: (!shared.every_computer).then_some(computers),
        })
    }

    /// The row of `inventory` with this module and id, while `action` can
    /// still be asked for it and it belongs to the same record.
    fn still_listed(&self, action: Action, inventory: &Inventory) -> bool {
        inventory
            .shown()
            .find(|grant| grant.module == self.module && grant.id == self.id)
            .and_then(|grant| Self::of(grant, action))
            .is_some_and(|now| now == *self)
    }
}

/// Everything a press rests on, as the app holds it at one moment.
#[derive(Clone, Copy)]
pub struct Current<'a> {
    pub inventory: Option<&'a Inventory>,
    pub registration: &'a Registration,
    /// The epoch of this computer's own connection; none while there is none.
    pub epoch: Option<u64>,
    /// Whether the Credential Vault here says it can sign a lift, which counts
    /// only where it keeps the key.
    pub vault_lifts: bool,
    /// What is known of this computer's second key; none where the check is
    /// asked for whatever that key could do.
    pub second_key: Option<&'a SecondKey>,
    pub now_ms: i64,
}

/// Why a press came to nothing. Nothing was sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// No approval key of this desktop is registered on this computer.
    NoKey,
    /// The Credential Vault keeps the key and doesn't know the lifting of a
    /// "no" yet.
    VaultTooOld,
    /// Something the press was made on is different now.
    Changed,
    /// A record can't be sent any more, or this computer's clock is wrong.
    Expired,
    /// The question can't be put to the person whole.
    Unaskable,
    /// These are more records than one signature covers, or than one call
    /// carries.
    TooMany,
    /// The computer that takes them has a service that doesn't know one
    /// signature over several records yet.
    NoList,
    Gate(gate::Refusal),
    Unsigned(SignError),
    SignatureDoesNotVerify,
}

/// The registered key that signs, as the caller checked its registration on
/// the computer that takes the signed records.
#[derive(Clone, PartialEq)]
pub enum Key {
    /// Registered on this computer.
    Here(SigningKey),
    /// Registered on the computer whose card is answered, this one or a
    /// paired one, over the route its list came by.
    There(GrantBinding),
    /// The second key, which asks nobody: only for the one everyday
    /// permission that a press alone gives, on a card ([`answer::Answer::of`])
    /// or for a plugin that is turned on ([`Review::of`]).
    Second(TapKey),
}

impl Key {
    /// The key itself, whichever of this desktop's two it is.
    pub fn approval_key(&self) -> &ApprovalKey {
        match self {
            Self::Here(key) => key.approval_key(),
            Self::There(binding) => binding.approval_key(),
            Self::Second(key) => key.key(),
        }
    }

    /// Whether it signs without asking the person.
    fn asks_nobody(&self) -> bool {
        matches!(self, Self::Second(_))
    }

    /// Whether the Credential Vault keeps the key and has to sign with it.
    pub fn is_the_vaults(&self) -> bool {
        match self {
            Self::Here(key) => key.is_the_vaults(),
            Self::There(binding) => binding.is_the_vaults(),
            Self::Second(_) => true,
        }
    }
}

/// What stands in the dialog and the key that would sign it. Two are equal
/// only while every record's bytes, the rows and the key are the same.
#[derive(Clone, PartialEq)]
pub struct Review {
    prepared: Arc<Prepared>,
    key: Key,
}

impl Review {
    /// What a press on the dialog that shows `prepared` would sign now.
    pub fn of(prepared: &Arc<Prepared>, current: &Current<'_>) -> Result<Self, Refusal> {
        let listed = |target: &Target| {
            current
                .inventory
                .is_some_and(|inventory| target.still_listed(prepared.action, inventory))
        };
        // What is new has no row in the list yet.
        let rows = prepared.targets.is_empty() == prepared.new.is_some();
        if current.epoch != Some(prepared.epoch) || !rows || !prepared.targets.iter().all(listed) {
            return Err(Refusal::Changed);
        }
        if !prepared
            .records
            .iter()
            .all(|record| record.sendable_at(current.now_ms))
        {
            return Err(Refusal::Expired);
        }
        let first = current
            .registration
            .signing_key()
            .filter(|key| Some(key.epoch()) == current.epoch)
            .ok_or(Refusal::NoKey)?;
        // The vault reads a text before it asks anybody about it, and an
        // older one can't read this one.
        if first.is_the_vaults() && prepared.action == Action::Lift && !current.vault_lifts {
            return Err(Refusal::VaultTooOld);
        }
        if prepared.facts().is_none() {
            return Err(Refusal::Unaskable);
        }
        let second = current
            .second_key
            .filter(|_| prepared.press_is_enough())
            .and_then(|second| second.ready(first.approval_key(), &Place::Here, prepared.epoch));
        Ok(Self {
            prepared: prepared.clone(),
            key: second.map_or(Key::Here(first), Key::Second),
        })
    }

    /// Whether the press alone is enough, so that nothing asks the person
    /// after it.
    pub fn by_press(&self) -> bool {
        self.key.asks_nobody()
    }

    /// What a press on an answer or on ticks would sign, `prepared` from their
    /// checked permissions, by `key`, on the clock `now_ms` of the computer
    /// that takes them.
    fn over(prepared: Prepared, key: Key, now_ms: i64) -> Result<Self, Refusal> {
        let sendable = |record: &Record| record.sendable_at(now_ms);
        if !prepared.records.iter().all(sendable) {
            return Err(Refusal::Expired);
        }
        if prepared.facts().is_none() {
            return Err(Refusal::Unaskable);
        }
        Ok(Self {
            prepared: Arc::new(prepared),
            key,
        })
    }

    /// The digest of every record, in the order they stand.
    fn digests(&self) -> impl Iterator<Item = &str> {
        self.prepared
            .records
            .iter()
            .map(|record| record.signed.digest())
    }

    pub fn prepared(&self) -> &Arc<Prepared> {
        &self.prepared
    }

    /// The operation a press names to the input gate.
    pub fn operation(&self) -> Operation {
        let prepared = &self.prepared;
        let rows = prepared
            .targets
            .iter()
            .flat_map(|target| [target.module.as_str(), &target.id]);
        let new = match &prepared.new {
            Some(New::Plugins(fonso)) => Some(fonso.as_str()),
            Some(New::Rule(request)) => Some(request.as_str()),
            None => None,
        };
        let records = prepared.records.iter().map(|record| record.of.as_str());
        let records = new.into_iter().flat_map(|_| records.clone());
        let mut target = new.into_iter().chain(records).chain(rows);
        let digests = self.digests();
        let key = hex::encode(self.key.approval_key().fingerprint());
        Operation {
            kind: match prepared.action {
                Action::Confirm => "permissions.confirm",
                Action::Lift => "permissions.lift",
                Action::SwitchOn => "permissions.switch_on",
                Action::AddRule => "rules.add_for_all",
            },
            target: framed(&mut target),
            choice: framed(&mut digests.chain([key.as_str()])),
        }
    }
}

/// `parts` as one text that no other parts give, each with its length.
fn framed(parts: &mut dyn Iterator<Item = &str>) -> String {
    parts.map(|part| format!("{}:{part}", part.len())).collect()
}

/// Spends the press for exactly `drawn`, what the dialog showed, even when it
/// comes to nothing. `held` is what the dialog holds now: a press on anything
/// else signs nothing. The job stops once `opening`, which the dialog keeps
/// for this one press, is gone.
pub fn start(
    current: &Current<'_>,
    held: &Arc<Prepared>,
    drawn: &Review,
    opening: &Arc<()>,
    gate: &mut Gate,
    at: Instant,
) -> Result<SigningJob, Refusal> {
    let now = Review::of(held, current);
    gate.consume(&drawn.operation(), at)
        .map_err(Refusal::Gate)?;
    if now? != *drawn {
        return Err(Refusal::Changed);
    }
    SigningJob::new(drawn.clone(), opening)
}

/// The one call that carries the signed records, once the person confirmed:
/// only while the dialog still holds what was pressed for, everything it
/// rests on is as it was, and the signature is by that very key over that
/// very text. A check of the person is always enough, also where the second key
/// could sign by now.
pub fn signed(
    current: &Current<'_>,
    held: Option<(&Arc<Prepared>, &Arc<()>)>,
    result: SigningResult,
) -> Result<publish::Publication, Refusal> {
    let SigningResult {
        review,
        unsigned,
        opening,
        signature,
        ..
    } = result;
    let (held, held_opening) = held.ok_or(Refusal::Changed)?;
    if !Weak::ptr_eq(&opening, &Arc::downgrade(held_opening)) {
        return Err(Refusal::Changed);
    }
    let signature = signature.map_err(Refusal::Unsigned)?;
    let current = Current {
        second_key: current.second_key.filter(|_| review.by_press()),
        ..*current
    };
    if Review::of(held, &current)? != review {
        return Err(Refusal::Changed);
    }
    if !review.key.approval_key().verify(&unsigned.text, &signature) {
        return Err(Refusal::SignatureDoesNotVerify);
    }
    publish::Publication::new(&review.prepared, &unsigned, &signature)
        .ok_or(Refusal::SignatureDoesNotVerify)
}
