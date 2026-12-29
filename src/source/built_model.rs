//! The model the frame draws, built by the shared data layer, and built
//! again only when something it is made from changed.
//!
//! The window's poll asks for a new model whenever anything at all arrived.
//! Most arrivals are words of a reply being written, which the model doesn't
//! hold, so it is asked first whether what the model is made from is still
//! what it was.

use alfonso_core::live::{self, Sources};
use alfonso_core::model::{Model, Source};

use super::Data;
use crate::shown::{Shown, ShownBy};

/// What the last build left for the next.
#[derive(Default)]
pub(crate) struct Built {
    kept: live::Kept,
    from: Option<MadeFrom>,
    /// Every cell the last build read, by Rune's own record of it.
    #[cfg(test)]
    reads: rune::Reads,
}

/// Which state of everything the model reads it was made from. Every cell
/// [`model`] reads is here, and so is what gives the creatures drawn from the
/// model: one left out would leave old rows on screen.
#[derive(PartialEq)]
struct MadeFrom {
    now: i64,
    cells: [(u64, u64); 16],
    links: u64,
}

impl MadeFrom {
    fn of(data: &Data, now: i64) -> Self {
        Self {
            now,
            cells: [
                Shown::stamp(&data.fleet),
                ShownBy::stamp(&data.residences),
                ShownBy::stamp(&data.places),
                Shown::stamp(&data.this_computer),
                Shown::stamp(&data.steps),
                Shown::stamp(&data.stored_steps),
                Shown::stamp(&data.remote_steps),
                ShownBy::stamp(&data.boards),
                Shown::stamp(&data.asks),
                Shown::stamp(&data.approvals),
                Shown::stamp(&data.module_names),
                ShownBy::stamp(&data.details),
                // The names in places and on approval cards.
                data.computer_names_stamp(),
                // Which computer an Alfonso is read from, and its home there.
                ShownBy::stamp(&data.bindings),
                ShownBy::stamp(&data.sessions),
                Shown::stamp(&data.genomes),
            ],
            links: data.links.revision(),
        }
    }
}

impl Built {
    /// The model at `now`, or none when it would be `held`, the one built
    /// last. The design sample the app starts with is always replaced.
    pub(crate) fn again(&mut self, data: &Data, now: i64, held: &Model) -> Option<Model> {
        let from = MadeFrom::of(data, now);
        if self.from.as_ref() == Some(&from) && held.source == Source::Live && held.now == now {
            #[cfg(test)]
            assert!(
                !self.reads.changed(),
                "the model reads a cell that `MadeFrom` leaves out"
            );
            return None;
        }
        self.from = Some(from);
        #[cfg(test)]
        {
            let (model, reads) = rune::tracked_reads(|| built(&mut self.kept, data, now));
            self.reads = reads;
            Some(model)
        }
        #[cfg(not(test))]
        Some(built(&mut self.kept, data, now))
    }
}

/// The model the frame draws, built whole: for a scene, which fills the data
/// itself.
pub(crate) fn model(data: &Data, now: i64) -> Model {
    built(&mut live::Kept::default(), data, now)
}

/// This computer's machine id, from a place it holds itself. The directory of
/// computers names it, too, but changes far more often than the model.
fn this_machine(data: &Data) -> Option<&str> {
    alfonso_core::panes::details_dialog::computer::this_member(data.places.by_agent.values())
}

fn built(kept: &mut live::Kept, data: &Data, now: i64) -> Model {
    // The same name the rest of a paired computer's approval cards show it
    // by, for the fleet cards that say which computer's list holds them.
    let approvals = &data.approvals;
    let paired_names = approvals
        .cards
        .values()
        .filter(|card| card.fleet.is_some())
        .filter_map(|card| approvals.computer_of(&card.id))
        .map(|computer| (computer.to_owned(), data.approval_computer_name(computer)))
        .collect();
    live::build_again(
        kept,
        &Sources {
            fleet: &data.fleet,
            residences: &data.residences,
            places: &data.places,
            steps: &data.steps,
            stored_steps: &data.stored_steps,
            boards: &data.boards,
            asks: &data.asks,
            approvals: &data.approvals,
            module_names: &data.module_names,
            details: &data.details,
            this_computer: data.this_label(),
            paired_names: &paired_names,
            machines: &data.machines_with(this_machine(data)),
            holder: &|place| data.links.holder(Some(place)),
            read_elsewhere: &data.read_elsewhere(),
        },
        now,
    )
}

#[cfg(test)]
tests_in! { source: mod tests; }
