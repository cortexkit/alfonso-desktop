//! Following what each service did with the checked groups once the
//! registry confirmed a project removal, and the results that come of it.
//!
//! The reads are the ones the removal's reading lists ([`Progress::queries`]):
//! one for each service on each computer that still has a part to settle,
//! always for the removal the registry named and the very service and
//! computer the reading says, never another. Each pair has at most one read
//! out at a time. Its first read is due as soon as the removal is confirmed,
//! and each later one [`INTERVAL_MS`] after the previous read's reply or
//! failure, by the times passed in.
//!
//! Reads go out only while the results are shown: the dialog is open,
//! nothing covers it and its window is visible. Covering or hiding it gives
//! up the read out, so its reply changes nothing. A pair stops being read
//! once its parts settle. A new connection or a changed membership stops
//! every read for good; what was read stays, and whatever hadn't settled
//! shows as not confirmed. Nothing here deletes or cleans up anything: it
//! only reads.

use std::{collections::HashSet, sync::Arc};

use subc_client_rs::CallError;

use super::{
    super::outcome::{self, Doubts, Section, words},
    Computer,
};
use crate::wire::projects::removal::{
    review::Owner,
    selection::{
        Selection,
        progress::{Progress, Query},
    },
};

/// How long after one status read's reply or failure the next read of the
/// same service on the same computer may go out.
pub const INTERVAL_MS: u64 = 5000;

/// The registration-only success words, shown when no group was checked
/// and the removal touched the registration alone.
pub const REGISTRATION_ONLY: &str = "Project removed. No files were deleted.";

/// Under the results' title, whatever happened to the checked groups: the
/// removal never touches the project's folders.
pub const FILES_UNCHANGED: &str = "Your files and folders are unchanged.";

/// What the dialog shows once the registry confirmed the removal.
#[derive(Debug, PartialEq, Eq)]
pub struct Results {
    /// "Project removed: {name}", beside the green check. It and `subtitle`
    /// describe the registration, which the registry confirmed; they say
    /// nothing about the checked groups.
    pub title: String,
    pub subtitle: &'static str,
    /// The heading over the groups, and the tip while work goes on.
    pub summary: words::Summary,
    /// [`REGISTRATION_ONLY`] when no group was checked.
    pub registration_only: Option<&'static str>,
    /// The shared records first, then this computer, then the others by
    /// label; one entry for each checked group. Each entry's line is
    /// [`words::status`].
    pub sections: Vec<Section>,
}

/// The status reads of one confirmed removal and what they found.
pub(super) struct Follow {
    progress: Progress,
    pairs: Vec<Pair>,
    doubts: Doubts,
    /// The latest time passed in, from which a read given up by covering or
    /// hiding the results gets its next turn.
    clock: u64,
}

/// One service on one computer that still has a part to settle.
struct Pair {
    owner: Owner,
    computer: String,
    turn: Turn,
}

enum Turn {
    /// The next read may go out at this time or later.
    Due(u64),
    /// Due now: the next [`Follow::hand_out`] hands it out.
    Queued,
    /// Out; only the ticket holding this token is answered.
    Asked(Arc<()>),
}

impl Follow {
    /// Every pair's first read is due at once. `now_ms` is the latest time
    /// passed in before the removal was confirmed.
    pub(super) fn new(progress: Progress, now_ms: u64) -> Self {
        let pairs = progress
            .queries()
            .into_iter()
            .map(|query| Pair {
                owner: query.owner(),
                computer: query.computer().to_owned(),
                turn: Turn::Due(0),
            })
            .collect();
        Self {
            progress,
            pairs,
            doubts: Doubts::default(),
            clock: now_ms,
        }
    }

    pub(super) fn progress(&self) -> &Progress {
        &self.progress
    }

    /// The time is now `now_ms`. While the results are `shown`, every pair
    /// whose turn has come is queued.
    pub(super) fn tick(&mut self, now_ms: u64, shown: bool) {
        self.clock = self.clock.max(now_ms);
        if !shown {
            return;
        }
        for pair in &mut self.pairs {
            if matches!(pair.turn, Turn::Due(at) if at <= self.clock) {
                pair.turn = Turn::Queued;
            }
        }
    }

    /// Queues the pairs whose turn came by the latest time passed in, for
    /// when the results are shown again.
    pub(super) fn resume(&mut self) {
        self.tick(self.clock, true);
    }

    /// The results stopped being shown: nothing queued goes out, and a read
    /// out is given up, so its reply changes nothing. The pair's next read
    /// is due [`INTERVAL_MS`] later, as if that read had failed, so covering
    /// and uncovering never reads faster than the interval.
    pub(super) fn pause(&mut self) {
        for pair in &mut self.pairs {
            pair.turn = match pair.turn {
                Turn::Asked(_) => Turn::Due(self.clock.saturating_add(INTERVAL_MS)),
                Turn::Queued => Turn::Due(0),
                Turn::Due(at) => Turn::Due(at),
            };
        }
    }

    /// The connection or the membership the removal was reviewed under is
    /// gone. While anything is unsettled, no read goes out again and every
    /// unsettled part shows as not confirmed; a settled removal stays as it
    /// is.
    pub(super) fn abandon(&mut self) {
        if !self.progress.settled() {
            self.doubts.abandoned = true;
            self.pairs.clear();
        }
    }

    /// Hands out each queued read once. A pair whose parts all settled
    /// meanwhile is dropped instead.
    pub(super) fn hand_out(&mut self) -> Vec<(Query, Arc<()>)> {
        let mut queries = self.progress.queries();
        let mut out = Vec::new();
        self.pairs.retain_mut(|pair| {
            if !matches!(pair.turn, Turn::Queued) {
                return true;
            }
            let Some(at) = queries
                .iter()
                .position(|q| q.owner() == pair.owner && q.computer() == pair.computer)
            else {
                return false;
            };
            let token = Arc::new(());
            pair.turn = Turn::Asked(token.clone());
            out.push((queries.swap_remove(at), token));
            true
        });
        out
    }

    /// Takes the reply to the read out for `query`'s pair. A reply that
    /// can't be taken, or a read that failed, leaves what was accepted
    /// before and casts doubt on the pair's unsettled parts until a later
    /// reply from it is accepted. Returns false, changing nothing, for any
    /// read but the pair's current one.
    pub(super) fn answer(
        &mut self,
        query: Query,
        token: &Arc<()>,
        result: Result<Vec<u8>, CallError>,
        now_ms: u64,
    ) -> bool {
        let pair = (query.owner(), query.computer().to_owned());
        let Some(at) = self.pairs.iter().position(|p| {
            p.owner == pair.0
                && p.computer == pair.1
                && matches!(&p.turn, Turn::Asked(asked) if Arc::ptr_eq(asked, token))
        }) else {
            return false;
        };
        self.clock = self.clock.max(now_ms);
        let accepted = match result {
            Ok(bytes) => self.progress.accept(query, &bytes).is_ok(),
            Err(_) => false,
        };
        if accepted {
            self.doubts.failed.remove(&pair);
        } else {
            self.doubts.failed.insert(pair);
        }
        // The next turn counts from the latest time passed in, so a reply
        // carrying an earlier time than a tick already seen can't make a
        // read due at once.
        self.pairs[at].turn = Turn::Due(self.clock.saturating_add(INTERVAL_MS));
        // An accepted reply can settle other pairs too: a receiver has
        // nothing left to apply once its issuer sent nothing.
        let open: HashSet<(Owner, String)> = self
            .progress
            .queries()
            .iter()
            .map(|q| (q.owner(), q.computer().to_owned()))
            .collect();
        self.pairs
            .retain(|p| open.contains(&(p.owner, p.computer.clone())));
        true
    }

    /// When the next read falls due, while any is waiting for its turn.
    pub(super) fn next_due(&self) -> Option<u64> {
        self.pairs
            .iter()
            .filter_map(|p| match p.turn {
                Turn::Due(at) => Some(at),
                Turn::Queued | Turn::Asked(_) => None,
            })
            .min()
    }

    /// The results as they stand, with each count and name taken from the
    /// review the removal was made from and the computers listed then.
    pub(super) fn results(
        &self,
        selection: &Selection,
        project: &str,
        computers: &[Computer],
    ) -> Results {
        let (summary, sections) =
            match outcome::outcomes(&self.progress, selection, computers, &self.doubts) {
                Ok(outcomes) => (words::summary(&outcomes, project), outcomes.sections),
                // Every computer the reading names was on the review's list,
                // which never changes after the send; should one ever be
                // missing, the results claim nothing about any group.
                Err(outcome::Unnamed) => (
                    words::Summary {
                        heading: words::Heading::Plain("Not all deletions were confirmed".into()),
                        tip: None,
                    },
                    Vec::new(),
                ),
            };
        Results {
            title: format!("Project removed: {project}"),
            subtitle: FILES_UNCHANGED,
            registration_only: (summary.heading == words::Heading::NothingChosen)
                .then_some(REGISTRATION_ONLY),
            summary,
            sections,
        }
    }
}
