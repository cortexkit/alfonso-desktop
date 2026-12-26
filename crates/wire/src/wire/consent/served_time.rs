//! The clocks of paired computers, told apart from this computer's own.
//!
//! A card ends at a time on the clock of the computer that filed it, and
//! two computers' clocks can be minutes apart. An app that declares
//! [`FEATURE`] gets that computer's clock with every card it reads: what it
//! said when the reply or the watch item was built (`servedAtMs`). From it
//! this module keeps, for each paired computer, how far this computer's
//! clock is ahead of that one's ([`Clock`]).
//!
//! The cards keep every time exactly as it was served, since reviews and
//! statements are compared with them. A time is converted only where it
//! meets this computer's clock, in one of two directions:
//! [`Clock::their_time`] where one card is judged, and [`Clock::our_time`]
//! where cards of several computers stand in one list.
//!
//! The filing computer still decides by its own clock when an answer
//! arrives. Contract: Approvals'
//! [consent-phone-v2.md](https://github.com/cortexkit/cingulate),
//! "The computer's time", pinned by its `served-time-v1` samples.

use std::time::Instant;

use super::{Approvals, RawFields};

/// What a read that carries cards declares to be told the computer's time.
pub const FEATURE: &str = "served-time";

/// The card's member that tells it. It says when a card was read, not what
/// the card is, so nothing that compares two reads of a card may keep it.
pub(super) const MEMBER: &str = "servedAtMs";

/// The held difference gives way to one smaller by at least this much. Less
/// is the ordinary scatter of the way through the network, and taking it
/// would build every page that shows a card again for each reply.
const NEARER_MS: i64 = 1_000;

/// The held difference gives way to one larger by at least this much: no
/// ordinary delay explains it, so somebody has set one of the two clocks.
const CLOCK_SET_MS: i64 = 60_000;

/// The computer's time as a card tells it; none when the card has none, or
/// one that isn't a whole number.
pub(super) fn served_at(card: &RawFields<'_>) -> Option<i64> {
    card.read::<i64>(MEMBER)
        .ok()
        .flatten()
        .filter(|at| (0..=crate::fleet_secret_card::MOST_SAFE).contains(at))
}

/// What another computer's clock said once, and the moment here it is
/// counted from: when the request it answered was sent, so that the way
/// through the network never adds time that isn't there, or when a watch
/// item arrived.
#[derive(Clone, Copy, Debug)]
pub struct Reading {
    served_at_ms: i64,
    since: Instant,
}

impl Reading {
    pub(super) fn new(served_at_ms: Option<i64>, since: Instant) -> Option<Self> {
        served_at_ms.map(|served_at_ms| Self {
            served_at_ms,
            since,
        })
    }

    /// That clock saying `served_at_ms` at `since` here, for a test that
    /// reads no reply.
    #[cfg(any(test, feature = "test-support"))]
    pub fn for_tests(served_at_ms: i64, since: Instant) -> Self {
        Self {
            served_at_ms,
            since,
        }
    }

    /// What the bare or wrapped `consent.get` reply `body` told, to a
    /// request made at `sent`.
    pub(crate) fn of_card(body: &[u8], sent: Instant) -> Option<Self> {
        let outer: RawFields<'_> = serde_json::from_slice(body).ok()?;
        let told = match outer.get("result").ok()? {
            Some(card) => served_at(&serde_json::from_str(card.get()).ok()?),
            None => served_at(&outer),
        };
        Self::new(told, sent)
    }

    /// What that computer's clock says at `at`, counted on from the reading
    /// by a clock that nobody can set.
    pub(super) fn their_time(self, at: Instant) -> i64 {
        let since = at.saturating_duration_since(self.since).as_millis();
        self.served_at_ms
            .saturating_add(i64::try_from(since).unwrap_or(i64::MAX))
    }

    /// The better of two readings of one clock: the one that puts it
    /// further on, and so makes the difference to this computer's smaller.
    pub(super) fn nearer(one: Option<Self>, other: Option<Self>) -> Option<Self> {
        match (one, other) {
            (Some(one), Some(other)) => {
                let at = one.since.max(other.since);
                Some(if other.their_time(at) > one.their_time(at) {
                    other
                } else {
                    one
                })
            }
            (one, other) => one.or(other),
        }
    }
}

/// How far this computer's clock is ahead of the clock of the computer
/// whose list holds a card. It is zero for this computer's own cards, and
/// for a paired computer that hasn't told its time over the present link.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clock {
    /// In milliseconds; none until a reading was taken.
    ahead_ms: Option<i64>,
}

impl Clock {
    /// What that computer's clock says when this computer's says `ours`:
    /// the time to judge one of its cards by.
    pub fn their_time(self, ours: i64) -> i64 {
        ours.saturating_sub(self.ahead_ms.unwrap_or(0))
    }

    /// What this computer's clock says when that computer's says `theirs`:
    /// when one of its cards ends, among cards of other computers.
    pub fn our_time(self, theirs: i64) -> i64 {
        theirs.saturating_add(self.ahead_ms.unwrap_or(0))
    }

    /// Issue an envelope on its destination vault's clock. The vault takes
    /// only times within two minutes of its clock, so any duration starts at
    /// this same time. Records shared across computers keep the issuing
    /// computer's own time so they can be ordered together.
    ///
    /// This computer's vault never signs a paired envelope. If it does in the
    /// future, its refusal of an envelope more than two minutes ahead of its
    /// own clock would need to be accounted for before offering Allow.
    pub fn vault_issued_at(self, local_now_ms: i64) -> i64 {
        self.their_time(local_now_ms)
    }

    /// Takes one estimate of the difference, unless the held one is as
    /// good. Returns whether any time now reads differently.
    fn learn(&mut self, ahead_ms: i64) -> bool {
        let replaces = self.ahead_ms.is_none_or(|held| {
            held.saturating_sub(ahead_ms) >= NEARER_MS
                || ahead_ms.saturating_sub(held) >= CLOCK_SET_MS
        });
        replaces && self.ahead_ms.replace(ahead_ms).unwrap_or(0) != ahead_ms
    }
}

impl Approvals {
    /// The clock of paired computer `computer`, or this computer's own for
    /// none. The computer stays known here after one of its cards is gone.
    pub fn clock_on(&self, computer: Option<&str>) -> Clock {
        computer
            .and_then(|computer| self.clocks.get(computer))
            .copied()
            .unwrap_or_default()
    }

    /// The clock of the computer whose list holds card `id`.
    pub fn clock_of(&self, id: &str) -> Clock {
        self.clock_on(self.computer_of(id))
    }

    /// Takes what a reply or a watch item of paired computer `computer`
    /// told of its clock, while this computer's says `now_ms`. This
    /// computer's own cards (`computer` none) are on its own clock, so what
    /// they tell is passed over. Returns whether any time now reads
    /// differently, which every view that shows one must be told.
    pub fn learn_clock(
        &mut self,
        computer: Option<&str>,
        reading: Option<Reading>,
        now_ms: i64,
    ) -> bool {
        self.learn_clock_at(computer, reading, now_ms, Instant::now())
    }

    pub(super) fn learn_clock_at(
        &mut self,
        computer: Option<&str>,
        reading: Option<Reading>,
        now_ms: i64,
        at: Instant,
    ) -> bool {
        let (Some(computer), Some(reading)) = (computer, reading) else {
            return false;
        };
        self.clocks
            .entry(computer.to_owned())
            .or_default()
            .learn(now_ms.saturating_sub(reading.their_time(at)))
    }

    /// Whether a held card was filed after `before` and by `now`, both as this
    /// computer's clock says. A page that still shows the time `before` must
    /// not judge such a card by it: a request that lies in the future can't be
    /// allowed.
    pub fn filed_between(&self, before: i64, now: i64) -> bool {
        self.cards.values().any(|card| {
            let filed = self.clock_of(&card.id).our_time(card.created_at);
            before < filed && filed <= now
        })
    }

    /// Paired computer `computer` is read over a new link, whose own replies
    /// must tell its clock: until the first one its times count as this
    /// computer's. Returns whether any time now reads differently.
    pub fn link_opened(&mut self, computer: &str) -> bool {
        self.clocks
            .remove(computer)
            .is_some_and(|clock| clock.our_time(0) != 0)
    }
}

#[cfg(test)]
mod tests;
