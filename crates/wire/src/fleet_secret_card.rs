//! Fleet secret-use cards: what the vault of one computer in the fleet
//! files when a Fonso asks to use a secret, read from this computer's list
//! of approvals or from a paired computer's. This module owns the rules for
//! answering one: the original filing kept beside the card's lossy
//! projection, the one Decline a card takes, the words of its two actions,
//! and whether Allow may be offered at all.
//!
//! Allow on such a card needs a route that checks it from end to end: this
//! computer's vault commits first for a card filed here ([`local`]), and a
//! paired computer's card is signed for that computer ([`paired`]), once
//! that computer is known to take this computer's approval key. Above
//! that, one constant ([`ANSWERS`]) decides for the whole app whether it
//! answers these cards at all: with it on, the app asks Approvals to list
//! them and offers an Allow that passes its route's checks; with it off,
//! neither, so no card is ever listed whose Allow the app can't offer.
//! Everything reads it through [`allow_enabled`], which a test can set for
//! its own thread. Decline never waits for it.
//!
//! None of the ordinary answer paths takes a fleet card's Allow: the vault
//! answer, the kept vault grants and the kept or new ordinary answers all
//! refuse a marked card's every choice but its one Decline, which is always
//! built afresh with both fleet features and never kept. That Decline goes
//! on a path of its own ([`decline`]), on either route, never behind that
//! constant.
//!
//! When a Fonso itself asks, the vault files a permission card that offers a
//! choice instead: durations for this computer alone, and prepared records
//! for permissions that count on several computers. It reads as a fleet card
//! ([`crate::wire::vault_cards::FleetUse::records`]) and takes the same two
//! actions. The short durations and the Decline go the ways above; an answer
//! then names the duration in place of `allow` ([`Filing::choice_id`]). A
//! record is signed and answered as any permission
//! ([`crate::grant_approval`]), never by this module.

use std::sync::Arc;

use serde_json::{Map, Value};

use crate::wire::consent::{
    CHOICE_FEATURES, Card, Choice, FLEET_FEATURES, HOUR_FEATURES, PROGRAM_INPUT_FEATURES,
    grants_sign_in, with_sign_in,
};
use crate::wire::vault_approval::Duration;
use crate::wire::vault_cards::{
    FleetUse, VaultCard, names_hour, names_program_input, names_sign_in,
};

pub mod decline;
pub mod local;
pub mod naming;
pub mod paired;
pub mod readback;

#[cfg(test)]
mod decline_tests;
#[cfg(test)]
mod local_tests;
#[cfg(test)]
mod program_input_tests;
#[cfg(test)]
mod readback_tests;
#[cfg(test)]
mod reader_tests;
#[cfg(test)]
mod rules_tests;
#[cfg(any(test, feature = "test-support"))]
pub mod samples;
#[cfg(test)]
mod switch_tests;

/// The words of a fleet card's two actions, shown, spoken and named to the
/// input gate. They come from the option's id and effect, never from the
/// label the card serves, so no label can present a grant as a decline.
pub const ALLOW: &str = "Allow";
pub const DECLINE: &str = crate::permission_words::DECLINE;

/// The vault's principal, the only filer whose fleet card may be allowed,
/// as the filing route's own Approvals feed serves it in `requesterLabel`.
pub const VAULT: &str = "reserved:claustrum";

/// The largest integer a JSON number carries exactly. Every time on a
/// fleet card, and every time an Allow works out from one, stays within it.
pub const MOST_SAFE: i64 = 9_007_199_254_740_991;

/// When a fleet grant issued at `issued_at_ms` for `duration` ends, on
/// either route: ten minutes after for once, an hour for hour, a day for session. None
/// for any other duration, for an issue time outside `0..=MOST_SAFE`, and
/// for an end past [`MOST_SAFE`]: such an Allow is refused, never clamped
/// to the largest safe time or to the card's deadline.
pub fn grant_expires_at_ms(
    issued_at_ms: i64,
    duration: crate::wire::vault_approval::Duration,
) -> Option<i64> {
    use crate::wire::vault_approval::Duration;
    let span = match duration {
        Duration::Once => 600_000,
        Duration::Hour => 3_600_000,
        Duration::Session => 86_400_000,
        _ => return None,
    };
    if !(0..=MOST_SAFE).contains(&issued_at_ms) {
        return None;
    }
    issued_at_ms
        .checked_add(span)
        .filter(|end| *end <= MOST_SAFE)
}

/// Whether this app answers fleet cards: the one place that turns it on or
/// off. On, every read of a list of pending approvals, this computer's or
/// a paired one's, declares `secret-use-envelope`
/// ([`crate::wire::consent::list_features`]), without which Approvals
/// lists no fleet card, and a card's Allow is offered and sent once its
/// route's checks pass. Off, neither happens. Read it only through
/// [`allow_enabled`], so that the two can never disagree.
const ANSWERS: bool = true;

/// Whether this app answers fleet cards ([`ANSWERS`]): asks for them to be
/// listed, and may offer and send their Allow. Checked wherever a list is
/// read, wherever a fleet Allow is offered and wherever one would be sent.
pub fn allow_enabled() -> bool {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(on) = SWITCHED.get() {
        return on;
    }
    ANSWERS
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// What a test set [`allow_enabled`] to on this thread; none for the
    /// app's own [`ANSWERS`].
    static SWITCHED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Sets [`allow_enabled`] to `on` for this thread, and with it what a list
/// read on this thread declares, until the returned scope is dropped, by
/// the end of a test or by a panic unwinding through it; then it is what it
/// was before. A list the app reads on a thread of its own never sees it.
#[cfg(any(test, feature = "test-support"))]
pub fn switched_for_tests(on: bool) -> SwitchScope {
    SwitchScope {
        before: SWITCHED.replace(Some(on)),
        _thread: std::marker::PhantomData,
    }
}

/// [`switched_for_tests`] on, for a test of what an Allow does.
#[cfg(any(test, feature = "test-support"))]
pub fn allow_for_tests() -> SwitchScope {
    switched_for_tests(true)
}

/// See [`switched_for_tests`]. It can't leave its thread, since what it
/// sets is that thread's alone.
#[cfg(any(test, feature = "test-support"))]
#[must_use = "the switch is set only while the scope is held"]
pub struct SwitchScope {
    before: Option<bool>,
    _thread: std::marker::PhantomData<*const ()>,
}

#[cfg(any(test, feature = "test-support"))]
impl Drop for SwitchScope {
    fn drop(&mut self) {
        SWITCHED.set(self.before);
    }
}

/// Which list a fleet card was read from: this computer's, or a paired
/// computer's. Only the list that serves the card decides it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Local,
    Paired,
}

/// The routes whose Allow this build checks from the card to the press:
/// this computer's list ([`local`]) and a paired computer's ([`paired`]).
const CHECKED_ROUTES: [Route; 2] = [Route::Local, Route::Paired];

/// The members of a marked card's original operator object that its rules
/// read, kept by presence and value before the card's projection drops or
/// rewrites any of them. Countdowns and what only an answered card carries
/// are left out, so they never make two readings of one filing differ.
const KEPT: [&str; 26] = [
    "elicitationId",
    "kind",
    "requesterLabel",
    "requesterName",
    "subject",
    "createdAtMs",
    "expiresAtMs",
    "round",
    "options",
    "inputs",
    "cardPicks",
    "picksDigest",
    "appliesTo",
    "requirePresence",
    "noAnswer",
    "scope",
    "default",
    "onExpiry",
    "secretUse",
    // Only on a permission card that offers a choice of records.
    "grant",
    // How a requester spells these controls. The operator card never
    // carries them, so any of them makes the card one no Allow can trust.
    "applies_to",
    "require_presence",
    "no_answer",
    "card_picks",
    "picks_digest",
    "on_expiry",
];

/// The requester's spellings in [`KEPT`].
const REQUESTER_SPELLINGS: [&str; 6] = [
    "applies_to",
    "require_presence",
    "no_answer",
    "card_picks",
    "picks_digest",
    "on_expiry",
];

/// A marked card's filing as Approvals served it: each member in [`KEPT`]
/// that the card carries, unchanged. Two readings of the same filing are
/// equal; a filing whose options, controls, filer, subject, timing, round
/// or items changed is not.
#[derive(Clone, Debug, PartialEq)]
pub struct Filing {
    members: Map<String, Value>,
    /// Its yes also covers signing in with a saved login, as far as that can
    /// be read of a card that may be unreadable.
    signs_in: bool,
    program_input: bool,
    hour: bool,
}

impl Filing {
    /// The filing of a card the reader marks as a fleet one
    /// ([`crate::wire::vault_cards::fleet_marked`]), or of a permission card
    /// that offers a choice of records; none for any other.
    pub(crate) fn read(card: &Value) -> Option<Arc<Self>> {
        let marked = crate::wire::vault_cards::fleet_marked(card) || offers_choice(card);
        marked.then(|| {
            Arc::new(Self {
                signs_in: grants_sign_in(&card["grant"]) || names_sign_in(card),
                program_input: names_program_input(card),
                hour: crate::grant_review::offers_hour(&card["grant"]) || names_hour(card),
                members: KEPT
                    .iter()
                    .filter_map(|name| Some(((*name).to_owned(), card.get(*name)?.clone())))
                    .collect(),
            })
        })
    }

    /// The member as served, or none when the card doesn't carry it.
    pub fn member(&self, name: &str) -> Option<&Value> {
        self.members.get(name)
    }

    /// Whether this is a permission card that offers a choice of records.
    pub fn offers_choice(&self) -> bool {
        self.members.contains_key("grant")
    }

    /// The option an answer names for `action`: its own ID, but for an Allow
    /// on a card that offers a choice the one for the picked duration.
    pub(crate) fn choice_id(&self, action: Action, duration: Duration) -> &'static str {
        match action {
            Action::Allow if self.offers_choice() => duration.as_str(),
            _ => action.id(),
        }
    }

    /// What an answer to this card declares.
    pub(crate) fn answer_features(&self) -> &'static [&'static str] {
        // Once and Session use the vault's statement, but still answer the
        // same card as the hour issued at the press. Decline does too.
        if self
            .member("grant")
            .is_some_and(|grant| grant.get("hour").is_some())
        {
            return crate::wire::consent::issued_hour_features(self.signs_in);
        }
        let features: &'static [&'static str] = if self.hour {
            &HOUR_FEATURES
        } else if self.offers_choice() {
            &CHOICE_FEATURES
        } else if self.program_input && allow_enabled() {
            &PROGRAM_INPUT_FEATURES
        } else {
            &FLEET_FEATURES
        };
        if self.signs_in {
            with_sign_in(features)
        } else {
            features
        }
    }

    /// The word of the option `id`, by what it does and never by its label.
    pub(crate) fn word_for(&self, id: &str) -> Option<&'static str> {
        let options = self.member("options")?.as_array()?.iter();
        options
            .filter(|option| option.get("id").and_then(Value::as_str) == Some(id))
            .find_map(|option| {
                let effect = option.get("effect")?.as_str()?;
                if self.offers_choice() && effect == "grant" {
                    return Some(ALLOW);
                }
                Action::of(id, effect).map(Action::word)
            })
    }

    /// The filer's principal exactly as served, apart from the plain name
    /// the card shows ([`Card::requester`]).
    pub fn requester_label(&self) -> Option<&Value> {
        self.member("requesterLabel")
    }

    /// The subject's own agent, by presence and value, apart from the
    /// Alfonso the card is shown on ([`Card::agent`], which takes the head
    /// first).
    pub fn subject_agent(&self) -> Option<&Value> {
        self.member("subject")?.get("agentId")
    }

    /// When the card was filed, as served; [`Card::created_at`] reads a
    /// missing one as zero.
    pub fn created_at_ms(&self) -> Option<&Value> {
        self.member("createdAtMs")
    }

    /// The card's round, as served: a card filed for the first time omits
    /// it, which is not the same as an explicit zero.
    pub fn round(&self) -> Option<&Value> {
        self.member("round")
    }

    /// The card's own deadline, `expiresAtMs` as served, when it is a
    /// nonnegative integer no larger than [`MOST_SAFE`]; none for a missing,
    /// null, malformed, negative or larger one. A Decline answers the
    /// filing, so only this deadline bounds it, even when the card's
    /// statements can't be read or name another.
    pub fn deadline(&self) -> Option<i64> {
        self.member("expiresAtMs")?
            .as_i64()
            .filter(|deadline| (0..=MOST_SAFE).contains(deadline))
    }

    /// Whether the card offers exactly one usable Decline: one option whose
    /// id is `decline` (counting one with no label, or any other effect),
    /// with the effect `decline` and a label to show.
    pub fn declines(&self) -> bool {
        let Some(options) = self.member("options").and_then(Value::as_array) else {
            return false;
        };
        let mut declines = options
            .iter()
            .filter(|option| option.get("id").and_then(Value::as_str) == Some("decline"));
        match (declines.next(), declines.next()) {
            (Some(decline), None) => usable(decline) == Some(Action::Decline),
            _ => false,
        }
    }
}

fn offers_choice(card: &Value) -> bool {
    card.get("grant")
        .is_some_and(|grant| grant.get(crate::grant_review::ALTERNATIVES).is_some())
}

/// What a fleet card's option does, by its id and effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Allow,
    Decline,
}

impl Action {
    /// The action `id` and `effect` name together; none for any other pair.
    pub fn of(id: &str, effect: &str) -> Option<Self> {
        match (id, effect) {
            ("allow", "grant") => Some(Self::Allow),
            ("decline", "decline") => Some(Self::Decline),
            _ => None,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Allow => ALLOW,
            Self::Decline => DECLINE,
        }
    }

    /// The option id the action answers a card with.
    pub fn id(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Decline => "decline",
        }
    }
}

/// The word an option of a marked card is shown, spoken and named to the
/// gate with: its action's, whatever label the card serves; none for an
/// option that is neither action.
pub fn word(choice: &Choice) -> Option<&'static str> {
    Action::of(&choice.id, &choice.effect).map(Action::word)
}

/// The action a served option stands for, when it is usable as one: an
/// object with only an id, a label to show and an effect.
fn usable(option: &Value) -> Option<Action> {
    let option = option.as_object()?;
    let only_known = option
        .keys()
        .all(|key| matches!(key.as_str(), "id" | "label" | "effect"));
    let label = option.get("label")?.as_str()?;
    if !only_known || label.is_empty() {
        return None;
    }
    Action::of(option.get("id")?.as_str()?, option.get("effect")?.as_str()?)
}

/// Whether `choice` is the one Decline marked `card` takes. A marked card
/// with no usable Decline, or with two, or without a deadline of its own
/// that can be read, takes no answer here at all.
pub fn declines_with(card: &Card, choice: &str) -> bool {
    choice == "decline"
        && card
            .fleet
            .as_deref()
            .is_some_and(|filing| filing.declines() && filing.deadline().is_some())
}

/// Whether marked `card` names no Fonso: a readable fleet statement with
/// `agent_id: null`. Such a card is the vault's own request, shown without
/// a Fonso, whatever head or name the card's subject hints at.
pub fn names_no_fonso(card: &Card) -> bool {
    matches!(
        &card.vault,
        Some(Ok(VaultCard::FleetSecretUse(fleet))) if fleet.item.decoded.agent_id.is_none()
    )
}

/// Why a fleet card's Allow can't be offered or sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// This app doesn't answer fleet cards ([`ANSWERS`]).
    Off,
    /// Not a readable fleet card, or not one waiting for an answer.
    Unreadable,
    /// Filed by anyone but the vault, or with no readable filer.
    Filer,
    /// The statement names no Fonso.
    NoFonso,
    /// Not exactly a usable Allow and a usable Decline.
    Options,
    /// A control the card's Allow can't honour: inputs, picks, a scope over
    /// every computer, another default or expiry rule, a requester's
    /// spelling, or one that can't be read.
    Controls,
    /// A paired computer's card that needs the person's own check there.
    Presence,
    /// This computer's machine id isn't known on the current connection,
    /// isn't canonical, is also a paired computer's, or isn't the computer
    /// the card names.
    Machine,
    /// The vault hasn't said, on the current connection, that it is this
    /// computer's fleet home confirming approvals for this computer.
    Home,
    /// The paired computer has no matching approval key for this review.
    Readiness,
    /// The picked duration isn't one the statement offers here.
    Duration,
    /// The card's filing time or deadline can't be read, the clock is
    /// outside them, or the grant would end past the largest safe time.
    Deadline,
    /// No watch delivery over its list's current connection or link serves
    /// the card: that watch was lost since, it listed the card twice, or
    /// the connection the card was served over is gone. The card is still
    /// shown, and no answer acts on it.
    Unserved,
}

/// The card's fleet request, when its Allow may go on `route` as far as the
/// app's own setting and the card itself say: the app answers fleet cards
/// ([`allow_enabled`]), and the card is a readable, pending one the vault
/// filed for a named Fonso, offering exactly a usable Allow and Decline and
/// no control its Allow can't honour. The route's own checks (which
/// computer, its authority, the deadline on the actual clock) come on top
/// of this.
pub fn allow_eligibility(card: &Card, route: Route) -> Result<&FleetUse, Refusal> {
    if !allow_enabled() {
        return Err(Refusal::Off);
    }
    let (Some(filing), Some(Ok(VaultCard::FleetSecretUse(fleet)))) = (&card.fleet, &card.vault)
    else {
        return Err(Refusal::Unreadable);
    };
    if card.kind != "secret_use" || card.state != "pending" {
        return Err(Refusal::Unreadable);
    }
    if filing.requester_label().and_then(Value::as_str) != Some(VAULT) {
        return Err(Refusal::Filer);
    }
    if fleet.item.decoded.agent_id.is_none() {
        return Err(Refusal::NoFonso);
    }
    // A card that offers a choice of records doesn't name the computer that
    // filed it: each route compares the statement's own member instead.
    if fleet.computer.machine_id.is_none() && !fleet.offers_records() {
        return Err(Refusal::Machine);
    }
    controls_allow(filing, route)?;
    Ok(fleet)
}

/// Whether `card` offers Allow on `route` as far as the card goes: the card
/// allows it and the route is checked. The route's own checks decide the
/// rest ([`local::review`] for this computer's list, [`paired::review`]
/// for a paired computer's).
pub fn offers_allow(card: &Card, route: Route) -> bool {
    allow_eligibility(card, route).is_ok() && CHECKED_ROUTES.contains(&route)
}

/// The operator card's own controls, read from the filing as served.
fn controls_allow(filing: &Filing, route: Route) -> Result<(), Refusal> {
    let options = filing.member("options").and_then(Value::as_array);
    let actions = || {
        options
            .and_then(|options| options.iter().map(usable).collect::<Option<Vec<_>>>())
            .is_some_and(|actions| {
                actions.len() == 2
                    && actions.contains(&Action::Allow)
                    && actions.contains(&Action::Decline)
            })
    };
    // A card that offers a choice is only read as this one once each of its
    // options was found to belong to a record or to the statement.
    if !filing.offers_choice() && !actions() {
        return Err(Refusal::Options);
    }
    // A text to type or a list to pick from is no part of a fleet Allow,
    // even when the member is empty or null.
    let present = |name: &str| filing.member(name).is_some();
    if ["inputs", "cardPicks", "picksDigest"]
        .into_iter()
        .chain(REQUESTER_SPELLINGS)
        .any(present)
    {
        return Err(Refusal::Controls);
    }
    let text = |name: &str| filing.member(name).map(Value::as_str);
    if text("default") != Some(Some("decline")) || text("onExpiry") != Some(Some("deny")) {
        return Err(Refusal::Controls);
    }
    // An unknown scope reads as none, but a scope over every computer is
    // more than this card's one computer asked for.
    if matches!(text("appliesTo"), Some(None | Some("every_computer")))
        || matches!(text("noAnswer"), Some(None))
    {
        return Err(Refusal::Controls);
    }
    match (filing.member("requirePresence").map(Value::as_bool), route) {
        (None | Some(Some(false)), _) | (Some(Some(true)), Route::Local) => Ok(()),
        // A paired computer can't take the person's check from this app.
        (Some(Some(true)), Route::Paired) => Err(Refusal::Presence),
        (Some(None), _) => Err(Refusal::Controls),
    }
}
