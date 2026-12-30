//! What became of each checked group after the registry confirmed a project
//! removal, arranged as the results show it: the shared records first, then
//! this computer, then the other computers by label. Each section holds one
//! entry per checked group, in the order the removal's reading lists them,
//! and each entry carries exactly one mark and every computer's own facts.
//!
//! Everything here is read from the removal's reading ([`Progress`]): a
//! count is shown for a computer only when that computer reported it for
//! that group. A shared group is removed by one computer, the issuer, which
//! sends deletion records to the others; each receiver's counts stay its
//! own and are never added to the issuer's. Nothing is inferred from the
//! registry, the serving connection or another computer's report.
//!
//! The words of each status line and of the results heading are built in
//! [`words`] from these values; only the section headings and the marks'
//! own words are settled here.

pub mod words;

use std::collections::HashSet;

use super::editor::Computer;
use crate::wire::projects::removal::{
    review::{Counts, GroupId, Owner},
    selection::{
        Selection,
        progress::{Phase, Progress, RecordTotals, Report, Role, Row},
    },
    status::{Outcome, Scope},
};

/// Reads the caller following the status reads knows to have gone wrong.
/// They only ever cast doubt on parts that have not settled; a settled part
/// keeps its verdict.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Doubts {
    /// Service and computer pairs whose latest status read failed or was
    /// refused. The caller removes a pair once a later reply from it is
    /// accepted.
    pub failed: HashSet<(Owner, String)>,
    /// The app's connection to the serving computer was replaced (a new
    /// connection, even to the same computer, gets a new epoch number), or
    /// the membership changed, while reads were still needed, so no further
    /// reads go out for this removal.
    pub abandoned: bool,
}

/// The results, section by section. Empty when no group was checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcomes {
    pub sections: Vec<Section>,
}

/// One heading and the checked groups under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// "Shared records", "Shared records · {participating labels}" when
    /// fewer than all members share, or one computer's label.
    pub heading: String,
    pub shared: bool,
    pub entries: Vec<Entry>,
}

/// One checked group: its name, its one mark and each computer's part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub group: GroupId,
    pub owner: Owner,
    pub scope: Scope,
    pub name: Name,
    /// How many items the person reviewed in this group, in the unit of
    /// `name`, as the reviewing service counted them. `None` when the
    /// review holds no single count in that unit; a count is never made up
    /// from a compound group's parts.
    pub reviewed: Option<u64>,
    /// The section shows other groups too, so a status line for this entry
    /// that doesn't name its group must begin with `name.label`.
    pub labelled: bool,
    pub mark: Mark,
    /// The issuer first, then any receivers in the order the computers are
    /// listed (this computer first, then by label).
    pub parts: Vec<Part>,
}

/// The words for one group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Name {
    pub one: &'static str,
    pub many: &'static str,
    /// The group's name at the start of a line, such as "Worker chats".
    pub label: &'static str,
    /// A group made of several kinds of rows reports records, so its
    /// counts are records rather than items of the named kind.
    pub records: bool,
}

/// One computer's part of one group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub label: String,
    /// The computer serving the results. Only its own result may be said to
    /// have happened "here"; any other is "on {label}".
    pub this_computer: bool,
    pub role: Role,
    pub state: State,
    /// The latest read of this part failed, or reads stopped before it
    /// settled. `state` still holds what was accepted before.
    pub unconfirmed: bool,
}

/// What a computer has reported for a group, as far as it has been read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// No reply has been accepted yet.
    NotRead,
    /// The service has no receipt for the removal yet.
    NoReceipt,
    /// The service has the removal and hasn't reported counts yet. This is
    /// no sign of what it will keep or delete.
    Pending,
    /// The review expired before the service received the removal.
    Expired,
    /// The service says this computer never reviewed the group.
    NotReviewed,
    /// The service's review no longer matches the one the removal named.
    Mismatch,
    /// Counts this computer reported for itself. `settled` is false while
    /// an issuer is still sending deletion records, or while a receiver has
    /// applied fewer than the issuer finally sent.
    Counted { counts: Counted, settled: bool },
    /// The issuer sent no deletion records, so this receiver had nothing to
    /// apply. It adds no counts and says nothing was deleted.
    NothingToReceive,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Counted {
    /// Magic Context and Agent Coordination: items deleted, and items kept
    /// because they changed after the review. `not_sent` is a shared
    /// group's issuer's count of deletion records it gave up sending.
    Items {
        deleted: u64,
        kept_changed: u64,
        not_sent: Option<u64>,
    },
    /// Chat Views' records for the chats removed.
    Records(RecordTotals),
}

/// The one mark beside a group, chosen by the first rule that applies, in
/// the order of the variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// The issuer gave up sending this many deletion records.
    NotSent(u64),
    /// A read failed, reads stopped early, or the service could not match
    /// the removal to its review.
    NotConfirmed,
    InProgress,
    /// Nobody has reported anything beyond not having the removal yet.
    Waiting,
    /// Nothing was removed: the review expired, or Chat Views kept the
    /// records because their chats stayed. Also a shared group whose
    /// receivers alone kept items.
    Kept,
    /// The issuer kept this many items.
    KeptSome(u64),
    Deleted,
    /// Every reviewed item was reported as already gone.
    AlreadyGone,
    /// Settled with nothing deleted, nothing kept and nothing reported
    /// gone. The mark has no words; the status line says that no deletions
    /// were confirmed.
    NoDeletions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Warning,
    Clock,
    /// Neutral: nothing went wrong, and nothing was deleted.
    Minus,
    Check,
}

impl Mark {
    pub fn icon(self) -> Icon {
        match self {
            Self::NotSent(_) | Self::NotConfirmed | Self::KeptSome(_) => Icon::Warning,
            Self::InProgress | Self::Waiting => Icon::Clock,
            Self::Kept | Self::AlreadyGone | Self::NoDeletions => Icon::Minus,
            Self::Deleted => Icon::Check,
        }
    }

    pub fn text(self) -> Option<String> {
        Some(match self {
            Self::NotSent(n) => format!("{n} not sent"),
            Self::NotConfirmed => "Not confirmed".into(),
            Self::InProgress => "In progress".into(),
            Self::Waiting => "Waiting".into(),
            Self::Kept => "Kept".into(),
            Self::KeptSome(n) => format!("{n} kept"),
            Self::Deleted => "Deleted".into(),
            Self::AlreadyGone => "Already gone".into(),
            Self::NoDeletions => return None,
        })
    }
}

/// A computer the reading names is not among `computers`, so the results
/// could not say whose part it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unnamed;

/// Arranges the reading of one confirmed removal. `selection` is the
/// reviewed choice the removal was made from, for the reviewed counts;
/// `computers` is the review's list, this computer first and then the
/// others by label.
pub fn outcomes(
    progress: &Progress,
    selection: &Selection,
    computers: &[Computer],
    doubts: &Doubts,
) -> Result<Outcomes, Unnamed> {
    let mut shared = Vec::new();
    let mut local: Vec<Vec<Entry>> = vec![Vec::new(); computers.len()];
    for row in progress.rows() {
        let entry = entry(row, selection, computers, doubts)?;
        match row.scope() {
            Scope::Shared => shared.push(entry),
            Scope::Local => {
                let at = place(computers, row.issuer())?;
                local[at].push(entry);
            }
        }
    }
    let mut sections = Vec::new();
    let sharing = progress.rows().iter().find(|r| r.scope() == Scope::Shared);
    if let Some(row) = sharing {
        // Every shared group names the same computers: the members whose
        // Magic Context shares this project.
        let labels: Vec<&str> = computers
            .iter()
            .filter(|c| row.parts().iter().any(|p| p.computer() == c.id))
            .map(|c| c.label.as_str())
            .collect();
        let heading = if labels.len() == computers.len() {
            "Shared records".to_owned()
        } else {
            format!("Shared records · {}", labels.join(", "))
        };
        sections.push(section(heading, true, shared));
    }
    for (computer, entries) in computers.iter().zip(local) {
        if !entries.is_empty() {
            sections.push(section(computer.label.clone(), false, entries));
        }
    }
    Ok(Outcomes { sections })
}

fn section(heading: String, shared: bool, mut entries: Vec<Entry>) -> Section {
    let labelled = entries.len() > 1;
    for entry in &mut entries {
        entry.labelled = labelled;
    }
    Section {
        heading,
        shared,
        entries,
    }
}

fn place(computers: &[Computer], id: &str) -> Result<usize, Unnamed> {
    computers.iter().position(|c| c.id == id).ok_or(Unnamed)
}

fn entry(
    row: &Row,
    selection: &Selection,
    computers: &[Computer],
    doubts: &Doubts,
) -> Result<Entry, Unnamed> {
    let mut parts = Vec::with_capacity(row.parts().len());
    for part in row.parts() {
        let at = place(computers, part.computer())?;
        let unsettled = !matches!(part.phase(), Phase::Terminal | Phase::NothingToReceive);
        let unconfirmed = unsettled
            && (doubts.abandoned
                || doubts
                    .failed
                    .contains(&(row.owner(), part.computer().to_owned())));
        parts.push((
            at,
            Part {
                label: computers[at].label.clone(),
                this_computer: computers[at].this_computer,
                role: part.role(),
                state: state(part.report(), part.phase()),
                unconfirmed,
            },
        ));
    }
    // The issuer stays first; receivers follow the list of computers.
    parts[1..].sort_by_key(|(at, _)| *at);
    let parts: Vec<Part> = parts.into_iter().map(|(_, part)| part).collect();
    Ok(Entry {
        group: row.group(),
        owner: row.owner(),
        scope: row.scope(),
        name: name(row.group()),
        reviewed: reviewed(selection, row),
        labelled: false,
        mark: mark(&parts, row.settled()),
        parts,
    })
}

fn state(report: &Report, phase: Phase) -> State {
    let settled = phase == Phase::Terminal;
    let items = |deleted: u64, kept_changed: u64, not_sent: Option<u64>| State::Counted {
        counts: Counted::Items {
            deleted,
            kept_changed,
            not_sent,
        },
        settled,
    };
    if phase == Phase::NothingToReceive {
        return State::NothingToReceive;
    }
    match report {
        Report::NotRead => State::NotRead,
        Report::NoReceipt => State::NoReceipt,
        Report::Outcome(Outcome::Pending) => State::Pending,
        Report::Outcome(Outcome::Expired) => State::Expired,
        Report::Outcome(Outcome::NotReviewed) => State::NotReviewed,
        Report::Outcome(Outcome::Mismatch) => State::Mismatch,
        Report::Outcome(Outcome::Sending {
            deleted,
            kept_changed,
            not_sent,
            ..
        }) => items(*deleted, *kept_changed, Some(*not_sent)),
        Report::Outcome(Outcome::Done {
            deleted,
            kept_changed,
            not_sent,
            ..
        }) => items(*deleted, *kept_changed, *not_sent),
        Report::Outcome(Outcome::Received {
            deleted,
            kept_changed,
        }) => items(*deleted, *kept_changed, None),
        Report::Records(totals) => State::Counted {
            counts: Counted::Records(totals.clone()),
            settled,
        },
    }
}

/// The first rule that applies, from the most urgent down.
fn mark(parts: &[Part], settled: bool) -> Mark {
    let issuer = &parts[0];
    if let State::Counted {
        counts: Counted::Items {
            not_sent: Some(n), ..
        },
        ..
    } = issuer.state
        && n > 0
    {
        return Mark::NotSent(n);
    }
    if parts.iter().any(|p| p.unconfirmed)
        || matches!(issuer.state, State::NotReviewed | State::Mismatch)
    {
        return Mark::NotConfirmed;
    }
    if !settled {
        let untouched = parts
            .iter()
            .all(|p| matches!(p.state, State::NotRead | State::NoReceipt));
        return if untouched {
            Mark::Waiting
        } else {
            Mark::InProgress
        };
    }
    match &issuer.state {
        State::Expired
        | State::Counted {
            counts:
                Counted::Records(RecordTotals {
                    none_removed: true, ..
                }),
            ..
        } => return Mark::Kept,
        State::Counted {
            counts: Counted::Items { kept_changed, .. },
            ..
        } if *kept_changed > 0 => return Mark::KeptSome(*kept_changed),
        State::Counted {
            counts: Counted::Records(totals),
            ..
        } if totals.changed > 0 || totals.kept > 0 => {
            return Mark::KeptSome(totals.changed.saturating_add(totals.kept));
        }
        _ => {}
    }
    let receivers = &parts[1..];
    if receivers.iter().any(|p| {
        matches!(
            p.state,
            State::Counted {
                counts: Counted::Items { kept_changed, .. },
                ..
            } if kept_changed > 0
        )
    }) {
        return Mark::Kept;
    }
    let deleted = parts.iter().any(|p| match &p.state {
        State::Counted {
            counts: Counted::Items { deleted, .. },
            ..
        } => *deleted > 0,
        State::Counted {
            counts: Counted::Records(totals),
            ..
        } => totals.deleted > 0,
        _ => false,
    });
    if deleted {
        return Mark::Deleted;
    }
    match &issuer.state {
        // Nothing was deleted, changed or kept by now, so the records
        // reported gone are the whole group.
        State::Counted {
            counts: Counted::Records(totals),
            ..
        } if totals.already_gone > 0 => Mark::AlreadyGone,
        _ => Mark::NoDeletions,
    }
}

fn name(group: GroupId) -> Name {
    let (one, many, label, records) = match group {
        GroupId::QuickSessions => ("quick session", "quick sessions", "Quick sessions", false),
        GroupId::WorkerChats => ("worker chat", "worker chats", "Worker chats", false),
        GroupId::MemoriesShared | GroupId::MemoriesLocal => {
            ("memory", "memories", "Memories", false)
        }
        GroupId::AnswersShared | GroupId::AnswersLocal => {
            ("saved answer", "saved answers", "Saved answers", false)
        }
        GroupId::Chats => ("chat summary", "chat summaries", "Chat summaries", true),
        GroupId::Notes => ("note", "notes", "Notes", false),
        GroupId::Records => ("project record", "project records", "Project records", true),
        GroupId::Display => ("tool record", "tool records", "Tool records", true),
        GroupId::SendRecords => (
            "delivery record",
            "delivery records",
            "Delivery records",
            false,
        ),
    };
    Name {
        one,
        many,
        label,
        records,
    }
}

/// The reviewed count in the unit `name` gives: chats, memories, saved
/// answers and notes as the service counted them, and Chat Views' own
/// record totals. Magic Context's summaries and project records are
/// reviewed only as several kinds of rows, which are never summed here.
fn reviewed(selection: &Selection, row: &Row) -> Option<u64> {
    if row.owner() == Owner::ChatViews {
        return selection
            .record_review(row.issuer())
            .and_then(|review| review.count(row.group()));
    }
    let group = selection
        .reviews()
        .iter()
        .find(|r| r.computer() == row.issuer() && r.owner() == row.owner())?
        .groups()
        .iter()
        .find(|g| g.id == row.group())?;
    match group.counts {
        Counts::Chats { chats } => Some(chats),
        // A group may hold only rows that no count covers. Observations alone
        // are not memories.
        Counts::Memories { memories, .. } => (memories != 0).then_some(memories),
        Counts::Answers { answers, .. } => (answers != 0).then_some(answers),
        Counts::Notes { notes } => (notes != 0).then_some(notes),
        Counts::ChatSummaries { .. } | Counts::Records { .. } => None,
    }
}

#[cfg(test)]
mod tests;
