//! The Folders row of an Alfonso held on a paired computer: which of that
//! computer's listed folders the Alfonso's chat depends on, so that none of
//! them is ever offered for removal.
//!
//! Three answers from the holding computer decide it: its list of the
//! project's folders (`enumerate`), the Alfonso's starting path
//! (`agent.details`) and Entorhinal's resolution of that path there
//! (`resolve`). Entorhinal removes a folder from a project without checking
//! what runs in it, so a folder is offered for removal only once all three
//! show that the start doesn't depend on it. Paths are the holding
//! computer's own text, compared byte for byte: this computer never reads,
//! parses or normalizes them, whatever system either computer runs.

use crate::wire::projects::{Failure, Resolution, ResolveVia};

use super::super::remote_actions::Refusal;
use super::super::shown_source::ComputerLink;
use super::{Folder, Folders, Reading, Start};

/// The Add button of a paired holder's folders, which opens the picker of
/// that computer's folders.
pub const ADD: &str = "Add folder…";

/// What the holder's starting folder is, when its answers don't establish it.
pub const UNVERIFIED: &str = "Couldn’t check where it starts.";

/// Whether `path` is absolute by its spelling alone: an ordinary Unix path
/// from the root, or a Windows path from a drive letter. A relative path,
/// one from a home folder, a network share or a device namespace is not, so
/// the holder is never asked to resolve it against a folder of its own.
pub fn absolute(path: &str) -> bool {
    match path.as_bytes() {
        // A second slash starts a network path on some systems.
        [b'/', rest @ ..] => rest.first() != Some(&b'/'),
        [drive, b':', b'\\' | b'/', ..] => drive.is_ascii_alphabetic(),
        _ => false,
    }
}

/// What a resolution was asked for. Its answer counts only while the dialog
/// still shows the same agent binding, project, starting path and list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    /// The agent binding the holder was read through.
    pub binding: u64,
    pub project: String,
    /// The starting path, exactly as the holder's details gave it.
    pub working: String,
    /// The project's folders, exactly as the holder listed them.
    pub roots: Vec<String>,
}

impl Asked {
    pub fn question(&self) -> Question<'_> {
        Question {
            binding: self.binding,
            project: &self.project,
            working: &self.working,
            roots: &self.roots,
        }
    }
}

/// The same, borrowed from what the dialog shows now, so a draw compares
/// it with what was asked without copying the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Question<'a> {
    pub binding: u64,
    pub project: &'a str,
    pub working: &'a str,
    pub roots: &'a [String],
}

impl Question<'_> {
    fn is(&self, asked: &Asked) -> bool {
        *self == asked.question()
    }

    pub fn to_asked(&self) -> Asked {
        Asked {
            binding: self.binding,
            project: self.project.to_owned(),
            working: self.working.to_owned(),
            roots: self.roots.to_vec(),
        }
    }
}

/// A resolution asked of the holder: what it was asked for, the number the
/// request was sent as, and its answer. Only the answer to that request
/// lands here; one to any earlier request is dropped, even an earlier
/// request for the same question.
#[derive(Debug)]
pub(super) struct Resolving {
    asked: Asked,
    request: u64,
    reading: Reading<Resolution>,
}

/// The Alfonso's starting path, as the holder's details read gave it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Working<'a> {
    /// No read of the details has answered through this binding yet.
    Unread,
    /// The last read of the details failed.
    Failed,
    /// The details named this project and starting path, either possibly
    /// absent.
    Read {
        project: Option<&'a str>,
        path: Option<&'a str>,
    },
}

impl<'a> Working<'a> {
    /// The starting path the holder may be asked to resolve for `project`:
    /// an absolute one, in the details of that same project.
    pub fn path(self, project: &str) -> Option<&'a str> {
        match self {
            Self::Read {
                project: Some(read),
                path: Some(path),
            } if read == project && absolute(path) => Some(path),
            _ => None,
        }
    }
}

/// What the dialog knows of the listed folders the start depends on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartCheck {
    /// A read it needs hasn't answered yet.
    Pending,
    /// The reads answered, but they don't establish which listed folders
    /// the start depends on.
    Unverified,
    /// The listed folders the start depends on, from a trustworthy answer.
    Verified(Protection),
}

/// The listed folders a trustworthy resolution protects, by their place in
/// the list, and the one the start is shown in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Protection {
    start: Option<(usize, Start)>,
    protected: Vec<usize>,
}

impl StartCheck {
    /// What `roots`, the holder's folders of `project`, show while the
    /// starting path reads `working` and the resolution asked for it is
    /// `resolution`; none when it wasn't asked for what the dialog shows now.
    pub fn of(
        roots: &[String],
        project: &str,
        working: Working<'_>,
        resolution: Option<&Reading<Resolution>>,
    ) -> Self {
        match working {
            Working::Unread => return Self::Pending,
            Working::Failed => return Self::Unverified,
            Working::Read { .. } => {}
        }
        let Some(path) = working.path(project) else {
            return Self::Unverified;
        };
        match resolution {
            None | Some(Reading::Queued | Reading::InFlight) => Self::Pending,
            Some(Reading::Failed) => Self::Unverified,
            Some(Reading::Read(resolution)) => protection(roots, project, path, resolution)
                .map_or(Self::Unverified, Self::Verified),
        }
    }

    /// The rows of `roots`. Until the start is verified, no row is marked
    /// and every row is protected.
    pub fn rows<'a>(&'a self, roots: &'a [String]) -> impl Iterator<Item = Folder<'a>> + 'a {
        (0..roots.len()).map(move |index| self.row(roots, index))
    }

    pub fn row<'a>(&self, roots: &'a [String], index: usize) -> Folder<'a> {
        let (start, protected) = match self {
            Self::Verified(protection) => (
                protection
                    .start
                    .filter(|(start, _)| *start == index)
                    .map(|(_, start)| start),
                protection.protected.contains(&index),
            ),
            Self::Pending | Self::Unverified => (None, true),
        };
        Folder {
            path: &roots[index],
            start,
            protected,
        }
    }

    /// Whether `root` is a listed entry of `roots` that the start doesn't
    /// depend on, by a verified answer.
    pub fn removable(&self, roots: &[String], root: &str) -> bool {
        (0..roots.len()).any(|index| {
            let folder = self.row(roots, index);
            folder.path == root && folder.can_remove()
        })
    }
}

/// The listed folders `resolution` protects: every one equal to its matched
/// folder, its source checkout or the checkout of its worktree. Only a live
/// answer for `project`, reached by one of the registered ways, that names
/// at least one listed folder is trustworthy. The start is shown in the
/// matched folder alone; a worktree's checkout is protected without being
/// marked as the start.
fn protection(
    roots: &[String],
    project: &str,
    working: &str,
    resolution: &Resolution,
) -> Option<Protection> {
    let live = resolution.project_id.as_deref() == Some(project)
        && resolution.gone == Some(false)
        && resolution
            .canonical_root
            .as_deref()
            .is_some_and(|root| !root.is_empty())
        && matches!(
            resolution.via,
            Some(
                ResolveVia::Root
                    | ResolveVia::Walk
                    | ResolveVia::Containment
                    | ResolveVia::Worktree
            )
        );
    if !live {
        return None;
    }
    let matched = resolution
        .matched_root
        .as_deref()
        .filter(|root| !root.is_empty());
    let evidence: Vec<&str> = [
        matched,
        resolution.source_root.as_deref(),
        resolution.worktree_of.as_deref(),
    ]
    .into_iter()
    .flatten()
    .filter(|root| !root.is_empty())
    .collect();
    let protected: Vec<usize> = roots
        .iter()
        .enumerate()
        .filter(|(_, root)| evidence.contains(&root.as_str()))
        .map(|(index, _)| index)
        .collect();
    if protected.is_empty() {
        return None;
    }
    let start = matched.and_then(|matched| {
        let index = roots.iter().position(|root| root == matched)?;
        Some((
            index,
            if working == matched {
                Start::Exact
            } else {
                Start::Inside
            },
        ))
    });
    Some(Protection { start, protected })
}

/// How a module's refusal of a removal reads, as the folder refusals say.
fn failure(refusal: &Refusal) -> Failure {
    Failure::Refusal(refusal.code.clone())
}

/// A read of the folder list again, after a removal, at the computer the
/// removal went to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refresh {
    pub at: ComputerLink,
    /// The read is on its way.
    pub reading: bool,
    /// The removal's answer was lost, so it may or may not have been made.
    pub lost: bool,
}

/// A removal on its way to the paired holder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removal {
    /// The holder's exact listed folder.
    pub root: String,
    /// The holder, with its computer link generation when it was pressed:
    /// where the list is read again once the removal comes back.
    pub at: ComputerLink,
    /// The id the change was sent as.
    pub attempt: String,
}

/// An addition on its way to the paired holder, from its folder picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Addition {
    /// The holder's canonical path of the folder, as its picker listed it.
    pub root: String,
    /// The holder, with its computer link generation when it was pressed:
    /// where the list is read again once the addition comes back.
    pub at: ComputerLink,
    /// The id the change was sent as.
    pub attempt: String,
}

impl Folders {
    /// Whether the list belongs to the paired computer that holds the
    /// Alfonso, rather than to this computer.
    pub fn listed_there(&self) -> bool {
        self.there
    }

    /// The holder's list is on its way.
    pub fn start_reading_there(&mut self) -> bool {
        if self.there && !matches!(self.listing, Reading::Queued) {
            return false;
        }
        self.there = true;
        self.listing = Reading::InFlight;
        true
    }

    /// Check again under a list that couldn't be read, or that left the
    /// project out.
    pub fn read_again(&mut self) -> bool {
        if matches!(self.listing, Reading::Queued | Reading::InFlight) {
            return false;
        }
        self.listing = Reading::Queued;
        true
    }

    /// The resolution asked for `question`, while that is what the dialog
    /// shows; none when it was asked for anything else, or not at all.
    pub fn resolution(&self, question: &Question<'_>) -> Option<&Reading<Resolution>> {
        self.resolve
            .as_ref()
            .filter(|held| question.is(&held.asked))
            .map(|held| &held.reading)
    }

    /// The resolution of `asked` is on its way, in place of any other: the
    /// number of its request, which its answer must bring back; none when
    /// `asked` was already asked.
    pub fn start_resolving(&mut self, asked: Asked) -> Option<u64> {
        if self.resolution(&asked.question()).is_some() {
            return None;
        }
        self.resolves += 1;
        self.resolve = Some(Resolving {
            asked,
            request: self.resolves,
            reading: Reading::InFlight,
        });
        Some(self.resolves)
    }

    /// The request number to use when replaying a delayed reply in a test.
    #[cfg(any(test, feature = "test-support"))]
    pub fn resolve_request(&self) -> Option<u64> {
        self.resolve.as_ref().map(|held| held.request)
    }

    /// The answer to the resolution request numbered `request`, a failure
    /// included. It lands only while that request is the one on its way.
    /// Returns whether it landed.
    pub fn finish_resolving(&mut self, request: u64, result: Result<Resolution, ()>) -> bool {
        match &mut self.resolve {
            Some(held) if held.request == request && held.reading == Reading::InFlight => {
                held.reading.finish(result);
                true
            }
            _ => false,
        }
    }

    /// Check again under a start that couldn't be verified: the resolution
    /// is asked again once the reads it needs have answered.
    pub fn resolve_again(&mut self) -> bool {
        self.resolve.take().is_some()
    }

    /// Whether a removal may be offered on the holder's list: nothing is on
    /// its way, and nothing waits to be read again since the last removal.
    pub fn available_there(&self) -> bool {
        self.there
            && matches!(self.listing, Reading::Read(_))
            && self.sending.is_none()
            && self.refresh.is_none()
    }

    /// A removal on its way to the holder.
    pub fn start_removal(&mut self, removal: Removal) {
        self.sending = Some(false);
        self.removing = Some(removal);
        self.failure = None;
    }

    /// The removal on its way to the holder.
    pub fn removing(&self) -> Option<&Removal> {
        self.removing.as_ref()
    }

    /// Takes the removal sent as `attempt`, when it is the one on its way.
    fn answered(&mut self, attempt: &str) -> Option<Removal> {
        self.removing.take_if(|removal| removal.attempt == attempt)
    }

    /// The holder removed the folder (`lost` false), or the answer to the
    /// removal sent as `attempt` was lost (`lost` true): either way the
    /// list is read again at the computer it went to before anything else
    /// may be removed. Returns whether that was the removal on its way.
    pub fn removal_answered(&mut self, attempt: &str, lost: bool) -> bool {
        let Some(removal) = self.answered(attempt) else {
            return false;
        };
        self.refresh = Some(Refresh {
            at: removal.at,
            reading: false,
            lost,
        });
        true
    }

    /// An addition from the folder picker on its way to the holder. Nothing
    /// else may change the project's folders until it comes back.
    pub fn start_addition(&mut self, addition: Addition) {
        self.sending = Some(true);
        self.adding = Some(addition);
        self.failure = None;
    }

    /// The addition on its way to the holder.
    pub fn adding(&self) -> Option<&Addition> {
        self.adding.as_ref()
    }

    /// The holder added the folder (`lost` false), or the answer to the
    /// addition sent as `attempt` was lost (`lost` true): either way the
    /// list is read again at the computer it went to, as after a removal,
    /// and nothing is sent again by itself. Returns whether that was the
    /// addition on its way.
    pub fn addition_answered(&mut self, attempt: &str, lost: bool) -> bool {
        let Some(addition) = self.adding.take_if(|adding| adding.attempt == attempt) else {
            return false;
        };
        self.refresh = Some(Refresh {
            at: addition.at,
            reading: false,
            lost,
        });
        true
    }

    /// The addition sent as `attempt` ended without a change: refused as
    /// `failure`, which the row keeps when `keep` (the picker that sent it
    /// has closed), or never sent for none. Returns whether it was the
    /// addition on its way.
    pub fn addition_ended(&mut self, attempt: &str, failure: Option<Failure>, keep: bool) -> bool {
        if self
            .adding
            .take_if(|adding| adding.attempt == attempt)
            .is_none()
        {
            return false;
        }
        self.sending = None;
        if keep {
            self.failure = failure;
        }
        true
    }

    /// The holder refused the removal sent as `attempt`.
    pub fn removal_refused(&mut self, attempt: &str, refusal: &Refusal) -> bool {
        if self.answered(attempt).is_none() {
            return false;
        }
        self.sending = None;
        self.failure = Some(failure(refusal));
        true
    }

    /// The removal sent as `attempt` never left this computer: nothing
    /// changed.
    pub fn removal_unsent(&mut self, attempt: &str) -> bool {
        if self.answered(attempt).is_none() {
            return false;
        }
        self.sending = None;
        true
    }

    /// The read of the list again after a removal, when one is due.
    pub fn refresh(&self) -> Option<&Refresh> {
        self.refresh.as_ref()
    }

    /// Where the list must be read again after a removal, when that read
    /// failed and waits for Check again.
    pub fn refresh_unread(&self) -> Option<&ComputerLink> {
        self.refresh
            .as_ref()
            .filter(|_| self.refresh_failed)
            .map(|refresh| &refresh.at)
    }

    /// The read of the list again is on its way.
    pub fn start_refresh(&mut self) -> bool {
        match &mut self.refresh {
            Some(refresh) if !refresh.reading && !self.refresh_failed => {
                refresh.reading = true;
                true
            }
            _ => false,
        }
    }

    /// The list read again after a removal. A list that can't be read keeps
    /// every removal off until Check again reads it.
    pub fn finish_refresh(&mut self, result: Result<crate::wire::projects::Listing, ()>) {
        let Some(refresh) = &mut self.refresh else {
            return;
        };
        if !refresh.reading {
            return;
        }
        refresh.reading = false;
        self.sending = None;
        match result {
            Ok(list) => {
                let lost = refresh.lost;
                self.refresh = None;
                self.refresh_failed = false;
                self.listing = Reading::Read(list);
                self.failure = lost.then_some(Failure::Unanswered);
            }
            Err(()) => self.refresh_failed = true,
        }
    }

    /// Check again under a list that couldn't be read again after a
    /// removal.
    pub fn refresh_again(&mut self) -> bool {
        if self.refresh.is_none() || !self.refresh_failed {
            return false;
        }
        self.refresh_failed = false;
        true
    }

    /// The Alfonso is read through another connection: nothing the holder
    /// listed, resolved or was asked to remove before still applies.
    pub fn forget_there(&mut self) {
        if self.there {
            self.there = false;
            self.listing = Reading::Queued;
            self.failure = None;
            self.refresh_failed = false;
        }
        self.resolve = None;
        let removing = self.removing.take().is_some();
        let adding = self.adding.take().is_some();
        let refreshing = self.refresh.take().is_some();
        if removing || adding || refreshing {
            self.sending = None;
            self.refresh_failed = false;
        }
    }
}

#[cfg(test)]
mod tests;
