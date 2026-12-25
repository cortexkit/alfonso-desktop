//! What became of each answer of a fleet card a paired computer's list
//! holds, for the whole app and for as long as it runs: its one Decline,
//! and its signed Allow ([`allow`]) with what its reply proves
//! ([`receipt`]) and whether that computer takes this desktop's approval
//! key for it ([`ready`]).
//!
//! An answer is held here before it leaves, so no other window, opening or
//! link sends a second one for the same filing. A filing is that computer,
//! the card and its round; the pairing names it too when the app knows it.
//! A Decline pressed while the pairing isn't known stands for every pairing
//! with that computer, and one pressed under a known pairing stands against
//! one pressed while it wasn't: neither can follow the other. An Allow is
//! held from before this computer's check of the person until its answer
//! is handed to the link; one that never reached the link lets go, but
//! only for a new press, and so does one the transport proved never left.
//! One handed to it holds the filing for good, with one exception: when
//! Approvals refused it as invalid and a later delivery over the same link
//! shows the same filing still waiting, the filing's one Decline may go.
//! Nothing is saved, so a restart starts with none.

mod allow;
mod envelope;
pub mod ready;
mod receipt;
mod signing;

pub(super) use allow::components;
pub use allow::{
    ActivationError, Awaiting, Facts, Issued, Readiness, Review, Served, Signed, awaiting, review,
};
pub use receipt::{Allowed, Sent};
pub use signing::{SignError, Signer, SigningInput, SigningJob};

#[cfg(test)]
mod tests;

/// The app-wide key of one filing on a paired computer's list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttemptKey {
    /// The fingerprint that serves the paired computer's list: the same
    /// computer across reconnects and new links.
    computer: String,
    /// The pairing's id, none while the app doesn't know it.
    pairing: Option<String>,
    card: String,
    /// The round as served, none when the card omits one: an omitted round
    /// is apart from an explicit zero.
    round: Option<u64>,
}

impl AttemptKey {
    pub fn new(computer: &str, pairing: Option<&str>, card: &str, round: Option<u64>) -> Self {
        Self {
            computer: computer.to_owned(),
            pairing: pairing.map(str::to_owned),
            card: card.to_owned(),
            round,
        }
    }

    pub fn card(&self) -> &str {
        &self.card
    }

    /// The fingerprint that serves the paired computer's list.
    pub fn computer(&self) -> &str {
        &self.computer
    }

    /// The round as served: none when the card omits one.
    pub fn round(&self) -> Option<u64> {
        self.round
    }

    /// Whether the two keys may name the same filing: the same computer,
    /// card and round, under the same pairing or one that isn't known. An
    /// omitted round and an explicit zero both stand for the card's first
    /// round here, so neither opens a second attempt beside the other; the
    /// keys themselves keep them apart.
    fn overlaps(&self, other: &Self) -> bool {
        self.computer == other.computer
            && self.card == other.card
            && self.round.unwrap_or(0) == other.round.unwrap_or(0)
            && match (&self.pairing, &other.pairing) {
                (Some(one), Some(other)) => one == other,
                _ => true,
            }
    }
}

/// The answers held for filings on paired computers' lists: the Declines
/// handed on, and the Allows from their press on.
#[derive(Debug, Default)]
pub struct Attempts {
    declined: Vec<AttemptKey>,
    allowing: Vec<Allowing>,
}

/// Whose press holds an Allow: the window, by its number, and the dialog
/// opening in it, by its serial. It never changes while the Allow is held,
/// and nothing another window or opening does can hand that Allow on or
/// let it go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner {
    pub window: u64,
    pub opening: u64,
}

/// One Allow held for a filing: whose press holds it, whether its signed
/// answer was handed to the link, and what became of a refusal of it.
#[derive(Debug)]
struct Allowing {
    key: AttemptKey,
    owner: Owner,
    handed: bool,
    refused: Option<Refused>,
}

/// A handed Allow Approvals refused as invalid, in a reply that said only
/// that.
#[derive(Debug)]
struct Refused {
    sent: Sent,
    /// The refusal's receipt mark ([`crate::wire::consent::Received`]).
    after: u64,
    /// Whether the watch now shows the very filing still waiting, over the
    /// very link the Allow went over, by a delivery received after the
    /// refusal: only then may the filing's one Decline go.
    shown_again: bool,
}

impl Allowing {
    /// Whether this Allow leaves the filing's one Decline free to go.
    fn lets_decline(&self) -> bool {
        self.refused
            .as_ref()
            .is_some_and(|refused| refused.shown_again)
    }
}

impl Attempts {
    /// Whether the one Decline may go for `key`: no Decline went before for
    /// any filing it may name, and no Allow of one is held, but one
    /// Approvals refused as invalid whose filing the watch showed waiting
    /// again since ([`Attempts::observe`]).
    pub fn declines(&self, key: &AttemptKey) -> bool {
        !self.declined.iter().any(|held| held.overlaps(key))
            && !self
                .allowing
                .iter()
                .any(|held| held.key.overlaps(key) && !held.lets_decline())
    }

    /// Whether an Allow may start for `key`: nothing of any filing it may
    /// name was declined, nor is allowing, in any window. An Allow handed
    /// to the link stays held, refused or not, so the same filing never
    /// takes a second.
    pub fn allows(&self, key: &AttemptKey) -> bool {
        !self.declined.iter().any(|held| held.overlaps(key))
            && !self.allowing.iter().any(|held| held.key.overlaps(key))
    }

    /// Holds `key` for an Allow `owner` pressed, if it
    /// [`Attempts::allows`], before this computer's check of the person
    /// starts.
    pub fn reserve(&mut self, key: &AttemptKey, owner: Owner) -> bool {
        if !self.allows(key) {
            return false;
        }
        self.allowing.push(Allowing {
            key: key.clone(),
            owner,
            handed: false,
            refused: None,
        });
        true
    }

    /// Whether `owner` holds `key` for an Allow that wasn't handed to the
    /// link yet.
    pub fn holds(&self, key: &AttemptKey, owner: Owner) -> bool {
        self.allowing
            .iter()
            .any(|held| held.key == *key && held.owner == owner && !held.handed)
    }

    /// The Allow `owner` holds for `key` was handed to the link: from now
    /// on the filing takes nothing more, whatever comes back. False when
    /// `owner` holds no such Allow.
    pub fn hand_on(&mut self, key: &AttemptKey, owner: Owner) -> bool {
        match self
            .allowing
            .iter_mut()
            .find(|held| held.key == *key && held.owner == owner && !held.handed)
        {
            Some(held) => {
                held.handed = true;
                true
            }
            None => false,
        }
    }

    /// Lets go of the Allow `owner` holds for `key`, when it was never
    /// handed to the link: it only permits a new press. An Allow handed on,
    /// or one another window or opening holds, stays held.
    pub fn release(&mut self, key: &AttemptKey, owner: Owner) {
        self.allowing
            .retain(|held| held.key != *key || held.owner != owner || held.handed);
    }

    /// The transport proved the Allow `sent` names never left after it was
    /// handed to the link: nothing was written, so it lets go, but only for
    /// a new press. False when no such handed Allow is held.
    pub fn not_sent(&mut self, sent: &Sent) -> bool {
        let before = self.allowing.len();
        self.allowing.retain(|held| {
            held.key != *sent.key()
                || held.owner != sent.owner()
                || !held.handed
                || held.refused.is_some()
        });
        self.allowing.len() != before
    }

    /// Approvals refused the handed Allow `sent` as invalid, in a reply
    /// received at mark `after` that said only that. The Allow stays spent;
    /// the filing's one Decline waits for the watch to show the filing
    /// again ([`Attempts::observe`]). False when no such handed Allow is
    /// held.
    pub fn refused(&mut self, sent: Sent, after: u64) -> bool {
        let Some(held) = self.allowing.iter_mut().find(|held| {
            held.key == *sent.key()
                && held.owner == sent.owner()
                && held.handed
                && held.refused.is_none()
        }) else {
            return false;
        };
        held.refused = Some(Refused {
            sent,
            after,
            shown_again: false,
        });
        true
    }

    /// The keys of the handed Allows Approvals refused as invalid, each
    /// waiting on the watch of its card ([`Attempts::observe`]).
    pub fn refusals(&self) -> impl Iterator<Item = &AttemptKey> {
        self.allowing
            .iter()
            .filter(|held| held.refused.is_some())
            .map(|held| &held.key)
    }

    /// Takes what the app holds now of card `card`: `shown`, its capture
    /// with the receipt mark of the latest watch delivery that covered it
    /// ([`crate::wire::consent::Approvals::fleet_paired_shown`]), and `live`,
    /// the link its computer's binding holds. The one Decline of a filing
    /// whose Allow Approvals refused as invalid is free while, and only
    /// while, that link is the one the Allow went over and a delivery over
    /// it, received strictly after the refusal, showed the very filing
    /// still waiting. Returns whether that changed for any refusal.
    pub fn observe(
        &mut self,
        card: &str,
        shown: Option<(&Served, u64)>,
        live: Option<&crate::approval_registration::LiveRoute>,
    ) -> bool {
        let mut changed = false;
        for held in self
            .allowing
            .iter_mut()
            .filter(|held| held.key.card == card)
        {
            let Some(refused) = &mut held.refused else {
                continue;
            };
            let now = live.is_some_and(|live| refused.sent.over(live))
                && shown.is_some_and(|(served, mark)| {
                    refused.sent.shown_again(served, mark, refused.after)
                });
            changed |= std::mem::replace(&mut refused.shown_again, now) != now;
        }
        changed
    }

    /// Holds the one Decline under `key`, if it [`Attempts::declines`]:
    /// from then on nothing more goes for the filing, unless the Decline
    /// never reached the transport ([`Attempts::undecline`]).
    pub fn decline(&mut self, key: &AttemptKey) -> bool {
        if !self.declines(key) {
            return false;
        }
        self.declined.push(key.clone());
        true
    }

    /// Lets go of the Decline held under `key` when it was never handed to
    /// the transport: it only permits a new press.
    pub fn undecline(&mut self, key: &AttemptKey) {
        if let Some(at) = self.declined.iter().rposition(|held| held == key) {
            self.declined.remove(at);
        }
    }
}
