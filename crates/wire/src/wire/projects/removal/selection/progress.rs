//! Reads back what each service did with a confirmed project removal, one
//! row for each group the person checked. A row can only be made from a
//! removal reply that matched its reviewed preview, and each service's
//! status reply must describe exactly the checked groups it was asked
//! about. Nothing here sends a request or schedules one: the caller asks
//! for the reads `Progress::queries` lists and hands each reply back.
//!
//! A shared group is removed by one computer, the issuer, which then sends
//! deletion records (tombstones) to the other computers that share the
//! project. Its counts are the issuer's alone; a receiving computer only
//! says how many records it applied, which is never added to a total.

use std::{collections::BTreeMap, fmt, sync::Arc};

use subc_client_rs::CallError;

use super::{Selection, confirmation::Reviewed, records};
mod record_status;
use crate::wire::{
    Op,
    projects::{
        Request,
        removal::{
            self,
            review::{Counts, GroupId, Owner},
            status::{self, Outcome, Scope, Status},
        },
    },
};
pub use record_status::RecordTotals;

impl Reviewed {
    /// Reads the removal's reply and, only if it names this removal, starts
    /// following each checked group's outcome under the receipt it returned.
    pub fn progress(
        &self,
        result: Result<Vec<u8>, CallError>,
    ) -> Result<Progress, removal::Failure> {
        let receipt = self.receipt(result)?;
        Ok(Progress::new(
            self.selection(),
            receipt.generation(),
            receipt.removal_id(),
        ))
    }
}

/// Why a status reply was refused. A refused reply changes nothing that
/// was already read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// The query was made for another removal, or another reading of it.
    DifferentRemoval,
    /// Not a status reply of the expected shape, or one for another
    /// computer or another removal.
    Unreadable,
    /// The groups listed are not exactly the checked groups this service
    /// was asked about on this computer.
    DifferentGroups,
    /// An outcome this computer cannot report for the group: only the
    /// issuer reports a verdict, only a receiver reports applied records.
    WrongRole,
    /// An outcome that goes back on one already read: an earlier stage, a
    /// changed final verdict, a receiver count that went down, or a sending
    /// issuer whose own counts changed or whose sent or unsent records went
    /// down.
    Regressed,
    /// A receiver applied more records than the issuer sent, Agent
    /// Coordination finished a chat group with other than the reviewed
    /// number of chats, or counts too large to add.
    DifferentTotals,
}

/// How a computer takes part in a group's removal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    /// The computer whose review the group was checked in. It reports the
    /// group's outcome and, for a shared group, the records it sent.
    Issuer,
    /// Another computer sharing the project, which applies the deletion
    /// records a shared group's issuer sends.
    Receiver,
}

/// The latest status a computer reported for a group, as it was sent.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Report {
    /// No reply has been accepted for this computer yet.
    NotRead,
    /// The service has no receipt for the removal yet. This is waiting,
    /// never a sign that anything was deleted.
    NoReceipt,
    Outcome(Outcome),
    Records(RecordTotals),
}

/// Where a computer's part of a group stands, read together with the
/// issuer's report.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    NotRead,
    NoReceipt,
    Pending,
    /// An issuer still sending deletion records, or a receiver that has
    /// applied some records but not yet all the issuer finally sent.
    Partial,
    /// An issuer's final verdict, which may be a refusal such as an expired
    /// review, or may leave records unsent; or a receiver that applied
    /// exactly as many records as the issuer finally sent.
    Terminal,
    /// The issuer finished without sending any deletion records, so this
    /// receiver has nothing to apply whatever it reports.
    NothingToReceive,
}

impl Phase {
    fn settled(self) -> bool {
        matches!(self, Self::Terminal | Self::NothingToReceive)
    }
}

/// One computer's part of one group.
#[derive(Clone, Eq, PartialEq)]
pub struct Part {
    computer: String,
    role: Role,
    report: Report,
    phase: Phase,
}

impl Part {
    pub fn computer(&self) -> &str {
        &self.computer
    }

    pub fn role(&self) -> Role {
        self.role
    }

    pub fn report(&self) -> &Report {
        &self.report
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }
}

// Computer ids identify a person's machines, so debug output leaves them out.
impl fmt::Debug for Part {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Part")
            .field("role", &self.role)
            .field("report", &self.report)
            .field("phase", &self.phase)
            .finish_non_exhaustive()
    }
}

/// One checked group and every computer that reports on it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Row {
    group: GroupId,
    owner: Owner,
    scope: Scope,
    /// The issuer first; a shared group's receivers follow in the
    /// selection's order.
    parts: Vec<Part>,
    /// The chat owner accounts for every reviewed chat. The memory
    /// service's counts are no bound on its outcome: rows it keeps can be
    /// new since the review, and some groups also hold rows it never lists.
    reviewed_chats: Option<u64>,
}

impl Row {
    pub fn group(&self) -> GroupId {
        self.group
    }

    pub fn owner(&self) -> Owner {
        self.owner
    }

    pub fn scope(&self) -> Scope {
        self.scope
    }

    pub fn issuer(&self) -> &str {
        &self.parts[0].computer
    }

    /// The issuer first, then any receivers.
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    pub fn settled(&self) -> bool {
        self.parts.iter().all(|part| part.phase.settled())
    }
}

/// The outcome of one confirmed removal, as far as it has been read.
pub struct Progress {
    /// Also the identity its queries are bound to: two readings of the same
    /// removal hold different allocations.
    removal_id: Arc<str>,
    generation: u64,
    rows: Vec<Row>,
    // Chat Views reports the unchecked group too. Keep its count for
    // validation, but don't add an outcome row for it.
    record_reviews: BTreeMap<String, Arc<records::Review>>,
}

impl Progress {
    fn new(selection: &Selection, generation: u64, removal_id: &str) -> Self {
        let mut rows = Vec::new();
        for entry in selection.entries() {
            let issuer = entry.computer;
            let scope = entry.scope;
            let receivers: &[String] = match scope {
                Scope::Shared => &selection.shared_with,
                Scope::Local => &[],
            };
            let part = |computer: &str, role| Part {
                computer: computer.to_owned(),
                role,
                report: Report::NotRead,
                phase: Phase::NotRead,
            };
            for group in entry.selected {
                let reviewed_chats = match entry.owner {
                    Owner::ChatViews | Owner::MagicContext => None,
                    Owner::AgentCoordination => selection
                        .reviews
                        .iter()
                        .find(|r| r.computer() == issuer && r.owner() == entry.owner)
                        .and_then(|r| r.groups().iter().find(|g| g.id == group))
                        .and_then(|g| match g.counts {
                            Counts::Chats { chats } => Some(chats),
                            _ => None,
                        }),
                };
                let parts = std::iter::once(part(issuer, Role::Issuer))
                    .chain(
                        receivers
                            .iter()
                            .filter(|id| *id != issuer)
                            .map(|id| part(id, Role::Receiver)),
                    )
                    .collect();
                rows.push(Row {
                    group,
                    owner: entry.owner,
                    scope,
                    parts,
                    reviewed_chats,
                });
            }
        }
        Self {
            removal_id: Arc::from(removal_id),
            generation,
            rows,
            record_reviews: selection.records.clone(),
        }
    }

    /// The serving computer's journal position the removal reply returned.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// One row for each checked group, in the order the preview sent them.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Every computer's part of every checked group has settled. True when
    /// nothing was checked.
    pub fn settled(&self) -> bool {
        self.rows.iter().all(Row::settled)
    }

    /// One read for each service on each computer that still has a part
    /// left to settle, in the order of the rows. The caller sends at most
    /// one of these at a time for each service and computer.
    pub fn queries(&self) -> Vec<Query> {
        let mut pairs: Vec<(Owner, &str)> = Vec::new();
        for row in &self.rows {
            for part in row.parts.iter().filter(|p| !p.phase.settled()) {
                let pair = (row.owner, part.computer.as_str());
                if !pairs.contains(&pair) {
                    pairs.push(pair);
                }
            }
        }
        pairs
            .into_iter()
            .map(|(owner, computer)| Query {
                removal_id: self.removal_id.clone(),
                computer: computer.to_owned(),
                owner,
            })
            .collect()
    }

    /// Reads one service's status on one computer. The reply must list
    /// exactly the checked groups that service reports there, settled ones
    /// included. Either every listed outcome is taken or, on any refusal,
    /// none is.
    pub fn accept(&mut self, query: Query, bytes: &[u8]) -> Result<(), Error> {
        if !Arc::ptr_eq(&self.removal_id, &query.removal_id) {
            return Err(Error::DifferentRemoval);
        }
        let mut rows = self.rows.clone();
        // Each row lists a computer at most once.
        let targets: Vec<(usize, usize)> = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.owner == query.owner)
            .filter_map(|(i, row)| {
                let j = row
                    .parts
                    .iter()
                    .position(|p| p.computer == query.computer)?;
                Some((i, j))
            })
            .collect();
        if targets.is_empty() {
            return Err(Error::DifferentGroups);
        }
        let reports = if query.owner == Owner::ChatViews {
            let selected: Vec<_> = targets.iter().map(|&(i, _)| &rows[i]).collect();
            let review = self
                .record_reviews
                .get(&query.computer)
                .ok_or(Error::DifferentGroups)?;
            record_status::decode(bytes, &query.removal_id, &selected, review)?
        } else {
            let status = status::decode(bytes, &query.computer, &self.removal_id)
                .map_err(|_| Error::Unreadable)?;
            match status {
                Status::NoReceipt => vec![Report::NoReceipt; targets.len()],
                Status::Known(groups) => {
                    if groups.len() != targets.len() {
                        return Err(Error::DifferentGroups);
                    }
                    let mut reports = vec![None; targets.len()];
                    for group in groups {
                        let k = targets
                            .iter()
                            .position(|&(i, _)| {
                                rows[i].group.as_str() == group.group
                                    && rows[i].scope == group.scope
                            })
                            .ok_or(Error::DifferentGroups)?;
                        reports[k] = Some(Report::Outcome(group.outcome));
                    }
                    reports
                        .into_iter()
                        .collect::<Option<Vec<_>>>()
                        .ok_or(Error::DifferentGroups)?
                }
            }
        };
        for (&(i, j), next) in targets.iter().zip(reports) {
            let row = &mut rows[i];
            let scope = row.scope;
            let part = &mut row.parts[j];
            part.report = advance(scope, part.role, &part.report, next)?;
        }
        for &(i, _) in &targets {
            settle(&mut rows[i])?;
        }
        self.rows = rows;
        Ok(())
    }
}

// The receipt id is private, so debug output leaves it out.
impl fmt::Debug for Progress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Progress")
            .field("generation", &self.generation)
            .field("rows", &self.rows)
            .finish_non_exhaustive()
    }
}

/// Checks that `next` is an outcome this part may report and that it does
/// not go back on what the part already reported.
fn advance(scope: Scope, role: Role, held: &Report, next: Report) -> Result<Report, Error> {
    let allowed = match (&next, role) {
        (Report::NotRead, _) => false,
        (Report::Records(_), Role::Issuer) => scope == Scope::Local,
        (Report::NoReceipt | Report::Outcome(Outcome::Pending), _) => true,
        (Report::Outcome(Outcome::Sending { .. }), Role::Issuer) => scope == Scope::Shared,
        (
            Report::Outcome(
                Outcome::Expired | Outcome::NotReviewed | Outcome::Mismatch | Outcome::Done { .. },
            ),
            Role::Issuer,
        ) => true,
        (Report::Outcome(Outcome::Received { .. }), Role::Receiver) => true,
        _ => false,
    };
    if !allowed {
        return Err(Error::WrongRole);
    }
    if let Report::Outcome(Outcome::Received {
        deleted,
        kept_changed,
    }) = next
    {
        deleted
            .checked_add(kept_changed)
            .ok_or(Error::DifferentTotals)?;
    }
    if final_verdict(held) {
        return if *held == next {
            Ok(next)
        } else {
            Err(Error::Regressed)
        };
    }
    if let Some(holds) = continues_sending(held, &next) {
        return if holds {
            Ok(next)
        } else {
            Err(Error::Regressed)
        };
    }
    if stage(&next) < stage(held) {
        return Err(Error::Regressed);
    }
    if let (
        Report::Outcome(Outcome::Received {
            deleted: was_deleted,
            kept_changed: was_kept,
        }),
        Report::Outcome(Outcome::Received {
            deleted,
            kept_changed,
        }),
    ) = (held, &next)
        && (deleted < was_deleted || kept_changed < was_kept)
    {
        return Err(Error::Regressed);
    }
    Ok(next)
}

/// Whether `next` may follow an issuer that is still sending deletion
/// records, or `None` when `held` is not sending. Its local counts are
/// fixed by then, it can only go on sending or finish as done, and neither
/// the records sent nor those it gave up sending can go down.
fn continues_sending(held: &Report, next: &Report) -> Option<bool> {
    let Report::Outcome(Outcome::Sending {
        deleted,
        kept_changed,
        tombstones_sent,
        not_sent,
    }) = held
    else {
        return None;
    };
    let counts = match next {
        Report::Outcome(Outcome::Sending {
            deleted,
            kept_changed,
            tombstones_sent,
            not_sent,
        }) => Some((deleted, kept_changed, tombstones_sent, not_sent)),
        Report::Outcome(Outcome::Done {
            deleted,
            kept_changed,
            tombstones_sent: Some(tombstones_sent),
            not_sent: Some(not_sent),
        }) => Some((deleted, kept_changed, tombstones_sent, not_sent)),
        _ => None,
    };
    Some(counts.is_some_and(|(d, k, t, n)| {
        d == deleted && k == kept_changed && t >= tombstones_sent && n >= not_sent
    }))
}

fn final_verdict(report: &Report) -> bool {
    matches!(
        report,
        Report::Records(_)
            | Report::Outcome(
                Outcome::Expired | Outcome::NotReviewed | Outcome::Mismatch | Outcome::Done { .. }
            )
    )
}

/// How far a report has come; a part never moves to an earlier stage.
fn stage(report: &Report) -> u8 {
    match report {
        Report::NotRead => 0,
        Report::NoReceipt => 1,
        Report::Outcome(Outcome::Pending) => 2,
        Report::Outcome(Outcome::Sending { .. } | Outcome::Received { .. }) => 3,
        Report::Outcome(_) | Report::Records(_) => 4,
    }
}

/// How many deletion records the issuer finally sent, once it has a final
/// verdict. A verdict that deleted nothing sent nothing.
fn sent(issuer: &Report) -> Option<u64> {
    match issuer {
        Report::Outcome(Outcome::Done {
            tombstones_sent, ..
        }) => Some(tombstones_sent.unwrap_or(0)),
        Report::Outcome(Outcome::Expired | Outcome::NotReviewed | Outcome::Mismatch) => Some(0),
        _ => None,
    }
}

/// Works out every part's phase from the reports, and refuses receivers
/// that applied more records than the issuer finally sent and chat groups
/// that finished with other than the reviewed number of chats.
fn settle(row: &mut Row) -> Result<(), Error> {
    if let (
        Some(chats),
        Report::Outcome(Outcome::Done {
            deleted,
            kept_changed,
            ..
        }),
    ) = (row.reviewed_chats, &row.parts[0].report)
        && deleted.checked_add(*kept_changed) != Some(chats)
    {
        return Err(Error::DifferentTotals);
    }
    let sent = sent(&row.parts[0].report);
    for part in &mut row.parts {
        part.phase = match part.role {
            Role::Issuer => match &part.report {
                Report::NotRead => Phase::NotRead,
                Report::NoReceipt => Phase::NoReceipt,
                Report::Outcome(Outcome::Pending) => Phase::Pending,
                Report::Outcome(Outcome::Sending { .. }) => Phase::Partial,
                Report::Outcome(Outcome::Received { .. }) => return Err(Error::WrongRole),
                Report::Outcome(_) | Report::Records(_) => Phase::Terminal,
            },
            Role::Receiver => receiver_phase(&part.report, sent)?,
        };
    }
    Ok(())
}

fn receiver_phase(report: &Report, sent: Option<u64>) -> Result<Phase, Error> {
    if let Report::Outcome(Outcome::Received {
        deleted,
        kept_changed,
    }) = report
    {
        let applied = deleted
            .checked_add(*kept_changed)
            .ok_or(Error::DifferentTotals)?;
        // Until the issuer's verdict is final, its count can still grow.
        return Ok(match sent {
            None => Phase::Partial,
            Some(sent) if applied > sent => return Err(Error::DifferentTotals),
            Some(0) => Phase::NothingToReceive,
            Some(sent) if applied == sent => Phase::Terminal,
            Some(_) => Phase::Partial,
        });
    }
    if sent == Some(0) {
        return Ok(Phase::NothingToReceive);
    }
    Ok(match report {
        Report::NotRead => Phase::NotRead,
        Report::NoReceipt => Phase::NoReceipt,
        Report::Outcome(Outcome::Pending) => Phase::Pending,
        Report::Outcome(_) | Report::Records(_) => return Err(Error::WrongRole),
    })
}

/// One status read for one service on one computer. It can only come from
/// `Progress::queries`, and only the reading that made it accepts its reply.
pub struct Query {
    removal_id: Arc<str>,
    computer: String,
    owner: Owner,
}

impl Query {
    pub fn computer(&self) -> &str {
        &self.computer
    }

    pub fn owner(&self) -> Owner {
        self.owner
    }

    pub fn request(&self) -> Request {
        let op = match self.owner {
            Owner::ChatViews => {
                return Request::new(
                    Op::OccipitalRemovalStatus,
                    serde_json::json!({"removalId": &*self.removal_id}),
                );
            }
            Owner::MagicContext => Op::McProjectRemovalStatus,
            Owner::AgentCoordination => Op::CoreProjectRemovalStatus,
        };
        Request::new(op, status::params(&self.removal_id))
    }
}

// The computer and receipt ids are left out of debug output.
impl fmt::Debug for Query {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Query")
            .field("owner", &self.owner)
            .finish_non_exhaustive()
    }
}
