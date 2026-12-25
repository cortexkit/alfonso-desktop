//! Whether a paired computer takes this desktop's approval key for one of
//! the fleet cards its list serves, from what Connected Devices there said
//! to a status read (`callosum.consent_key_status`).
//!
//! The app numbers its status reads in the order it sends them. When a
//! card that is otherwise ready for a signed Allow is first shown, the app
//! notes the number of the last read sent before ([`Demand`]). Only a read
//! numbered above that, sent over the very link that served the card,
//! answers for it, whatever order the answers arrive in: a read already
//! out when the card was listed, or one that answered before, never does.
//!
//! What such a read said is judged registration first ([`state`]): only a
//! registration naming this desktop's pairing, device and approval key is
//! asked whether it counts, and since when. Nothing here reads or sends
//! anything, and nothing here makes a fleet card's Allow possible while the
//! app answers no fleet card: [`super::awaiting`] refuses every card
//! then, so no card is ever shown waiting for readiness.

use crate::approval_registration::{
    ApprovalKey, ConnectionIdentity, LiveRoute, PairingIdentity, Slot,
};
use crate::wire::paired_approval::PairingFacts;
use crate::wire::paired_approval::registration::{Eligibility, StatusObservation, StatusReply};

use super::{Readiness, Served};

/// One status read of a paired computer, as it was sent: its number in the
/// order the app sends status reads, and the link it went over.
#[derive(Clone, PartialEq)]
pub struct Read {
    number: u64,
    route: ConnectionIdentity,
}

impl Read {
    /// The read numbered `number`, sent over `live`.
    pub fn sent(number: u64, live: &LiveRoute) -> Self {
        Self {
            number,
            route: live.identity(),
        }
    }

    pub fn number(&self) -> u64 {
        self.number
    }

    /// Whether this read went over the link allocation that served
    /// `served`: a read over another link, even under the same binding
    /// number, says nothing about the card.
    pub fn over(&self, served: &Served) -> bool {
        self.route == *served.route()
    }
}

/// What a status read answered.
#[derive(Clone, PartialEq)]
pub struct Status {
    read: Read,
    /// What the reply said, read by `decode_status_observation`; none when
    /// the read failed, was refused or its reply couldn't be read.
    observation: Option<StatusObservation>,
}

impl Status {
    pub fn answered(read: Read, observation: Option<StatusObservation>) -> Self {
        Self { read, observation }
    }

    pub fn read(&self) -> &Read {
        &self.read
    }

    /// Whether `other` says what this says, over the same link, whichever
    /// read each answered.
    pub fn says_the_same(&self, other: &Self) -> bool {
        self.read.route == other.read.route && self.observation == other.observation
    }
}

/// A served card shown waiting for readiness, with the number of the last
/// status read the app sent before it was first shown.
#[derive(Clone, PartialEq)]
pub struct Demand {
    served: Served,
    after: u64,
}

impl Demand {
    /// `served`, first shown when the last status read sent was numbered
    /// `after` (zero when none was).
    pub fn new(served: Served, after: u64) -> Self {
        Self { served, after }
    }

    pub fn served(&self) -> &Served {
        &self.served
    }

    /// Whether `read` answers for the card: sent after it was shown, over
    /// the link that served it.
    pub fn answered_by(&self, read: &Read) -> bool {
        read.number > self.after && read.over(&self.served)
    }
}

/// Where this desktop stands with the paired computer for one served card.
#[derive(Clone, PartialEq)]
pub enum State {
    /// No status read sent after the card was shown has answered over its
    /// link yet.
    Unread,
    /// Connected Devices there holds no approval key for this desktop on
    /// the current pairing: the card offers the Set up approvals step.
    SetUp,
    /// This desktop's key is registered there for the current pairing, but
    /// the computer that vouched for it lost the right to confirm desktops.
    Lost,
    /// This desktop's key counts there, but only since after the card was
    /// filed: only Decline, with a line saying so.
    Early,
    /// This desktop's key counts there for the card: Allow may be offered.
    Ready(Box<Readiness>),
    /// Nothing this desktop can act on or name: a registration for another
    /// pairing, device or key, a key this computer can't read, a reply that
    /// proves nothing either way, or a read that failed.
    Unknown,
}

/// What `status` says of `demand`'s card, filed at `created_at_ms`, which
/// the review has already found to be a nonnegative safe integer no later
/// than now. `pairing` is this desktop's pairing with the card's computer
/// as the registration rules hold it now, and `key` what the key store
/// held when last looked at (none before it was). The registration is
/// judged first: only one naming this pairing's device, its other
/// computer, its id and this desktop's approval key is asked whether it
/// counts, and since when.
pub fn state(
    demand: &Demand,
    status: Option<&Status>,
    pairing: Option<&PairingIdentity>,
    key: Option<&Slot<ApprovalKey>>,
    created_at_ms: i64,
) -> State {
    let Some(status) = status.filter(|status| demand.answered_by(&status.read)) else {
        return State::Unread;
    };
    let (Some(observation), Some(pairing)) = (&status.observation, pairing) else {
        return State::Unknown;
    };
    let this_pairing = |facts: &PairingFacts| {
        facts.computer == pairing.remote_static_key()
            && facts.pairing_id == pairing.pairing_id()
            && facts.device_fingerprint == pairing.device_fingerprint()
    };
    let registered = match &observation.reply {
        StatusReply::None(facts) if this_pairing(facts) => return State::SetUp,
        StatusReply::None(_) => return State::Unknown,
        StatusReply::Registered(registered) => registered,
    };
    let Some(Slot::Found(key)) = key else {
        // No key here, one half made, or a store that can't be read: the
        // key there can't be matched with this desktop's.
        return State::Unknown;
    };
    if !this_pairing(&registered.pairing)
        || registered.approval_key_fingerprint != hex::encode(key.fingerprint())
    {
        return State::Unknown;
    }
    match observation.eligibility {
        Eligibility::Unverified => State::Unknown,
        Eligibility::Lost => State::Lost,
        Eligibility::Eligible { since_ms } => match u64::try_from(created_at_ms) {
            Ok(filed) if filed >= since_ms => State::Ready(Box::new(Readiness::observed(
                &demand.served,
                pairing.clone(),
                key.clone(),
                registered.clone(),
                since_ms,
            ))),
            Ok(_) => State::Early,
            Err(_) => State::Unknown,
        },
    }
}
