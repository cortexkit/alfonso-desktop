//! Abilities turned off that aren't confirmed yet, across the reads of
//! their list: what a revoke's answer said is kept for its Alfonso and the
//! computer it was sent to, so it outlives the page, and a list read from
//! there after it can end it; and the list is read again by itself, a while
//! after its last read ended, while a page in sight has a row that waits.
//! What a list or an answer means is core's
//! ([`alfonso_core::panes::persona_config::abilities::Unconfirmed`]).

use alfonso_core::panes::persona_config::abilities::{READ_AGAIN_AFTER, Unconfirmed};
use alfonso_core::wire::ability_access::{Ability, Listing, Switched};

use super::{AccessAt, Answer, Followed, Held, abilities_at, reply};
use crate::shown::Shown;
use crate::source::Data;

/// The Alfonso, and the paired computer its abilities are on; none for this
/// computer. A new link to the same computer is still that computer.
pub(super) type Holder = (String, Option<String>);

fn holder(agent: &str, at: &AccessAt) -> Holder {
    (agent.to_owned(), at.computer().map(str::to_owned))
}

static NONE: Unconfirmed = Unconfirmed::new();

/// When the last read of a list ended, on the clock all windows share. An answer
/// lands without that clock, so the next poll, in the same frame, notes it.
#[derive(Default)]
pub(super) struct Ended {
    just_now: bool,
    at: Option<f64>,
}

impl Ended {
    pub(super) fn now(&mut self) {
        self.just_now = true;
    }
}

impl Held {
    /// What revokes answered of `agent`'s abilities on the computer `at`
    /// names that are off but not confirmed yet.
    pub(crate) fn unconfirmed(&self, agent: &str, at: &AccessAt) -> &Unconfirmed {
        self.unconfirmed.get(&holder(agent, at)).unwrap_or(&NONE)
    }

    /// Takes a revoke's answer, made over the list read at `at`, that
    /// `ability` is off for `agent` but not confirmed yet, with the
    /// service's `words`. The list held from that computer shows it off.
    pub(crate) fn off_unconfirmed(
        &mut self,
        agent: &str,
        at: &AccessAt,
        ability: &str,
        words: Option<String>,
    ) {
        let list = self
            .reads
            .get_mut(agent)
            .filter(|followed| {
                followed
                    .abilities_at
                    .as_ref()
                    .is_some_and(|read| read.computer() == at.computer())
            })
            .and_then(|followed| followed.abilities.as_mut());
        self.unconfirmed
            .entry(holder(agent, at))
            .or_default()
            .answered(ability, words, self.serial, list);
    }

    /// Takes the list read number `number` gave for `agent` at `at`, before
    /// it is held.
    pub(super) fn listed(
        &mut self,
        agent: &str,
        at: &AccessAt,
        number: u64,
        listing: &mut Listing,
    ) {
        let holder = holder(agent, at);
        if let Some(unconfirmed) = self.unconfirmed.get_mut(&holder) {
            unconfirmed.listed(number, &mut listing.abilities);
            if unconfirmed.is_empty() {
                self.unconfirmed.remove(&holder);
            }
        }
    }
}

/// Takes the answer to one call of a Save for the page that opened as
/// `opening`. That an ability is off but not confirmed yet is kept here,
/// even when that page has closed since.
pub(super) fn answered(data: &mut Data, agent: &str, opening: &str, answer: Answer) {
    if let Answer::Ability(at, change, Ok(Switched::Unconfirmed(words))) = &answer {
        Shown::apply(&mut data.configurations, |held| {
            held.off_unconfirmed(agent, at, &change.ability, words.clone());
            true
        });
    }
    data.agent_dialogs.replies.push(reply(opening, answer));
}

/// Makes a read of `agent`'s abilities due, for a press on Check again. One
/// already on its way is that check: two are never made at once.
pub(crate) fn check_again(data: &mut Data, agent: &str) {
    if let Some(followed) = Shown::quiet(&mut data.configurations).reads.get_mut(agent)
        && !followed.abilities_in_flight
    {
        followed.abilities_due = true;
    }
}

pub(crate) fn checking_withdrawal(data: &Data, agent: &str, at: &AccessAt) -> bool {
    Shown::peek(&data.configurations)
        .reads
        .get(agent)
        .is_some_and(|followed| {
            followed.abilities_at.as_ref() == Some(at)
                && (followed.abilities_due || followed.abilities_in_flight)
        })
}

/// Notes at `now`, on the clock all windows share, each read of a list that ended
/// since the last poll. Every window's poll does, whatever it shows, so a
/// page that comes back into sight knows how old its list is.
pub(crate) fn note_ended(data: &mut Data, now: f64) {
    for followed in Shown::quiet(&mut data.configurations).reads.values_mut() {
        let ended = &mut followed.abilities_ended;
        if std::mem::take(&mut ended.just_now) {
            ended.at = Some(now);
        }
    }
}

/// While a row of `agent`'s abilities, in sight at `now` on that same
/// clock, is off but not confirmed yet, makes a read of the list due once
/// [`READ_AGAIN_AFTER`] has passed since the last one ended. Says when to
/// poll next for it; nothing while no row waits, or while a read is due or
/// on its way, whose end wakes the window.
pub(crate) fn read_waiting_again(data: &mut Data, agent: &str, now: f64) -> Option<f64> {
    let at = abilities_at(data, agent)?;
    let followed = Shown::quiet(&mut data.configurations)
        .reads
        .get_mut(agent)
        .filter(|followed| waits(followed, &at))?;
    let due = followed.abilities_ended.at? + READ_AGAIN_AFTER.as_secs_f64();
    if due <= now {
        followed.abilities_due = true;
    }
    Some(due)
}

/// Whether the list read at `at`, where the abilities are now, has a row
/// that waits, with no read of it due or on its way.
fn waits(followed: &Followed, at: &AccessAt) -> bool {
    followed.abilities_at.as_ref() == Some(at)
        && !followed.abilities_due
        && !followed.abilities_in_flight
        && followed
            .abilities
            .iter()
            .flatten()
            .any(Ability::unconfirmed)
}

#[cfg(test)]
tests_in! { source: mod tests; }
