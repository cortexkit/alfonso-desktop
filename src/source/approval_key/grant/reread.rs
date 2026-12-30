//! Reading a card with several things to sign once more. Whether its computer
//! takes one signature for all of them can change without a word: a service
//! there is updated while the card is open. So its review reads the card when
//! it opens, when its window becomes the active one again, and right before
//! this computer's check of the person. If the card says no by then, the
//! person is asked nothing and the review says why.

use alfonso_core::clock::Zone;
use alfonso_core::grant_approval::{SigningJob, StatusContext};

use super::recover::Of;
use super::{Attempt, Driver, Held, Live, Note, Stage};
use crate::source::approval_key::store;

/// A read that is out, by its number, and the press that waits for it.
pub(super) struct Reading {
    pub(super) number: u64,
    pub(super) then: Option<Press>,
}

/// A press whose check waits until the card was read. Dropping it gives the
/// card's answer slot back unsigned.
pub(super) struct Press {
    pub(super) job: SigningJob,
    pub(super) signer: store::Signer,
}

impl Held {
    /// Lets go of a press that waits for the card to be read, if one does.
    pub(super) fn drop_waiting_press(&mut self) {
        if self.attempt.is_some_and(|one| one.stage == Stage::Reading) {
            self.attempt = None;
            if let Some(reading) = &mut self.reading {
                reading.then = None;
            }
        }
    }
}

/// Applies each read that came back, and goes on with the press that waited
/// for it or ends it. Whether the cards the app shows changed.
pub(super) fn settle(
    driver: &mut Driver,
    live: &Live,
    owners: &mut StatusContext<'_, Zone>,
    now: i64,
) -> bool {
    let mut changed = false;
    let (mine, others) = std::mem::take(&mut driver.reads)
        .into_iter()
        .partition(|staged| matches!(staged.of, Of::Review));
    driver.reads = others;
    let mine: Vec<super::recover::StagedRead> = mine;
    for staged in mine {
        let Some(held) = driver.held.values_mut().find(|held| {
            held.reading
                .as_ref()
                .is_some_and(|reading| reading.number == staged.read)
        }) else {
            continue;
        };
        let press = held.reading.take().and_then(|reading| reading.then);
        // A read that got no reply says nothing new of the card, so what is
        // shown stays; a press can't rest on it.
        let answered = staged.result.filter(|result| result.answered());
        let read = answered.is_some();
        if let Some(result) = answered {
            changed |= driver.rules.status_finished(owners, now, result) == Some(true);
        }
        let (Some(press), Some(attempt)) = (press, held.attempt) else {
            continue;
        };
        if read && press.job.is_reserved() {
            live.sign_grant_answer(press.job, press.signer, attempt.id);
            held.attempt = Some(Attempt {
                stage: Stage::Signing,
                ..attempt
            });
            continue;
        }
        drop(press);
        held.attempt = None;
        held.note = Some(if read {
            held.lost_note(&driver.rules)
        } else {
            Note::NotSent
        });
    }
    changed
}

/// Starts the read each review that was just opened, or whose window became
/// active again, still has to make.
pub(super) fn begin(
    driver: &mut Driver,
    live: &Live,
    owners: &mut StatusContext<'_, Zone>,
    now: i64,
    declarations: alfonso_core::wire::consent::Features,
) {
    for held in driver.held.values_mut() {
        if !held.reread_due || held.reading.is_some() || held.attempt.is_some() {
            continue;
        }
        let Some(opening) = held.opening.as_ref() else {
            continue;
        };
        held.reread_due = false;
        if held.signs_list()
            && let Some(read) = driver.rules.begin_reread(owners, now, opening)
        {
            held.reading = Some(Reading {
                number: live.read_grant_card(read, Of::Review, declarations),
                then: None,
            });
        }
    }
}
