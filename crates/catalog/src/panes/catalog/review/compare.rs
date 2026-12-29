//! The comparison of the two archives an update moves one package between,
//! as `catalog.review_compare` answers it.
//!
//! It is asked for only through a pair of archives the review itself
//! claims, and its answer is taken only for that pair's read, on the same
//! connection and opening. The answer names no archive, so the app doesn't
//! claim to have checked which archives were compared; it checks that each
//! file's change is one the recordings show, that its sizes and digests
//! are there on exactly the sides its change says, and that every digest is
//! in the form the service writes, and keeps the service's
//! own word on whether it shortened the reply and how many things use the
//! package. File differences never determine which permissions it needs.

use super::assess::is_sha256;
use super::{Disclosure, Invalid, Pair, Ticket};
use crate::wire::projects::review::{Comparison, DiffChange, Failure, FileDiff, Reply};

/// A comparison read and checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compared {
    /// The archives compared, as the review claims them.
    pub pair: Pair,
    pub files: Vec<FileDiff>,
    /// The service shortened the list of uses or left out text diffs.
    pub truncated: bool,
    pub uses_truncated: bool,
    /// How many things use the package, counted in full even when the
    /// list of them is cut short.
    pub used_by_total: u64,
}

/// One comparison's disclosure and its read.
#[derive(Clone, Debug)]
pub(super) struct Comparing {
    pair: Pair,
    pub(super) open: bool,
    state: State,
}

#[derive(Clone, Debug)]
enum State {
    /// Its read is out under the ticket.
    Asking(Ticket),
    /// Its read got no answer.
    Failed,
    Read(Box<Compared>),
}

impl Comparing {
    /// The disclosure of `pair`, opened, with its read out under `ticket`.
    pub(super) fn start(pair: Pair, ticket: Ticket) -> Self {
        Self {
            pair,
            open: true,
            state: State::Asking(ticket),
        }
    }

    /// Whether this disclosure holds approval: open, and not read.
    pub(super) fn holds(&self) -> bool {
        self.open && !self.read()
    }

    pub(super) fn read(&self) -> bool {
        matches!(self.state, State::Read(_))
    }

    pub(super) fn can_retry(&self) -> bool {
        matches!(self.state, State::Failed)
    }

    /// Asks again, under `ticket`, after a read that got no answer.
    pub(super) fn retry(&mut self, ticket: Ticket) {
        if self.can_retry() {
            self.state = State::Asking(ticket);
            self.open = true;
        }
    }

    pub(super) fn waits_for(&self, ticket: Ticket) -> bool {
        matches!(self.state, State::Asking(out) if out == ticket)
    }

    /// Takes the answer to the read that is out. A read with no answer can
    /// be tried again; any other failure ends the review.
    pub(super) fn take(&mut self, reply: Reply<Comparison>) -> Result<(), Invalid> {
        let comparison = match reply {
            Reply::Read(comparison) => comparison,
            Reply::NoAnswer(_) => {
                self.state = State::Failed;
                return Ok(());
            }
            Reply::Refused(refusal) => return Err(Invalid::Refused(refusal.code())),
            Reply::Unreadable(Failure::TooLarge) => return Err(Invalid::TooLarge),
            Reply::Unreadable(Failure::Malformed(_)) => return Err(Invalid::Malformed),
        };
        self.state = State::Read(Box::new(checked(self.pair.clone(), comparison)?));
        Ok(())
    }

    pub(super) fn shown(&self) -> Disclosure<&Compared> {
        if !self.open {
            return Disclosure::Closed;
        }
        match &self.state {
            State::Asking(_) => Disclosure::Loading,
            State::Failed => Disclosure::Retry,
            State::Read(compared) => Disclosure::Shown(compared),
        }
    }
}

/// `comparison` of `pair`, when every file's change is a known one with
/// its sizes and digests on exactly the sides that change has, every digest
/// is in the form the service writes ([`is_sha256`]), and the uses it
/// counts are at least those it lists.
fn checked(pair: Pair, comparison: Comparison) -> Result<Compared, Invalid> {
    let digests = std::iter::once(Some(&comparison.diff_sha256)).chain(
        comparison
            .diff
            .iter()
            .flat_map(|file| [file.old_sha256.as_ref(), file.new_sha256.as_ref()]),
    );
    if !digests.flatten().all(|digest| is_sha256(digest)) {
        return Err(Invalid::Comparison);
    }
    for file in &comparison.diff {
        let old = file.old_size.is_some() && file.old_sha256.is_some();
        let new = file.new_size.is_some() && file.new_sha256.is_some();
        let gone = file.old_size.is_none() && file.old_sha256.is_none();
        let absent = file.new_size.is_none() && file.new_sha256.is_none();
        let fits = match file.change {
            DiffChange::Added => gone && new,
            DiffChange::Removed => old && absent,
            DiffChange::Changed => old && new,
            DiffChange::Unrecognized(_) => false,
        };
        if !fits {
            return Err(Invalid::Comparison);
        }
    }
    let listed = comparison.used_by.len() as u64;
    let uses_truncated = listed < comparison.used_by_total;
    if comparison.used_by_total < listed || (uses_truncated && !comparison.truncated) {
        return Err(Invalid::Comparison);
    }
    Ok(Compared {
        pair,
        files: comparison.diff,
        truncated: comparison.truncated,
        uses_truncated,
        used_by_total: comparison.used_by_total,
    })
}
