use std::collections::BTreeSet;

use super::{
    RetirementCause, ScopeStatus, Sessions, WatchId, covers,
    rows::{Rows, Source},
    tick,
};
use crate::quick_sessions::OpenDraftId;
use crate::wire::quick_sessions::{self as wire, Cursor, DroppedRow, Failure, Page, Request, Row};
use subc_client_rs::CallError;

/// A pending first page or continuation. Inspecting it does not start a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListDemand {
    watch: WatchId,
    project: Option<String>,
    purpose: ListPurpose,
    offered: u64,
}

impl ListDemand {
    /// Attribution for the owner, link and epoch that issued the demand.
    pub fn watch(&self) -> &WatchId {
        &self.watch
    }

    /// The exact project filter, or no filter for the whole owner.
    pub fn project_id(&self) -> Option<&str> {
        self.project.as_deref()
    }

    /// The rail scope or explicit Check again that asked for this page.
    pub fn purpose(&self) -> ListPurpose {
        self.purpose
    }
}

/// A single-use attribution for one call in one enumeration. Taking a
/// continuation issues a new ticket, not a new enumeration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageTicket {
    watch: WatchId,
    project: Option<String>,
    purpose: ListPurpose,
    sequence: u64,
    issued: u64,
}

impl PageTicket {
    /// Attribution for the owner, link and epoch that took this page.
    pub fn watch(&self) -> &WatchId {
        &self.watch
    }

    /// Whether this page is for the sidebar's list of all sessions on the
    /// computer, not a narrower list or a check for one draft.
    pub(crate) fn is_whole_rail(&self) -> bool {
        self.purpose == ListPurpose::Rail && self.project.is_none()
    }
}

/// Faults from an accepted page. Valid sibling rows can still be applied.
#[derive(Debug, Default)]
pub struct PageReport {
    /// Undecodable rows, by position in the provider's page.
    pub dropped: Vec<DroppedRow>,
    /// Decodable rows that were not applied to the store.
    pub rejected: Vec<RejectedRow>,
    /// A call or cursor fault that ends the sequence without proving absence.
    pub fault: Option<ListFault>,
}

/// Why an enumeration could not continue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListFault {
    /// A refusal, lost reply, or malformed list result.
    Call(Failure),
    /// A cursor was supplied but was not a nonblank string.
    MalformedCursor,
    /// The cursor has already been used in this enumeration.
    RepeatedCursor,
}

/// A row that decoded but had no authority to alter rows or bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RejectedRow {
    /// The ID on the rejected row.
    pub id: String,
    /// Why the row was rejected.
    pub reason: RowRejection,
}

/// Why a decodable row cannot be applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowRejection {
    /// The row named a different computer than the one queried.
    WrongOwner,
    /// The same ID was already seen in the enumeration.
    DuplicateId,
    /// The row contradicted the query's project filter.
    OutsideProject,
    /// At least one immutable field contradicted known evidence.
    ChangedEvidence,
}

/// Why an enumeration is running. Only rail enumerations can confirm absence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListPurpose {
    /// Refresh the held rail scope.
    Rail,
    /// Look for the frozen attempt of this draft, independently of the rail.
    CheckAgain(OpenDraftId),
}

#[derive(Debug, Default)]
pub(super) struct Scope {
    pub(super) consumers: usize,
    pages: Pages,
    follow_up: bool,
    finished: Option<(u64, ScopeStatus)>,
    /// IDs in the last clean whole list. A row can leave the live projection
    /// before the list confirms its absence, for example on a deletion notice.
    whole_list_ids: BTreeSet<String>,
}

#[derive(Debug, Default)]
struct Pages {
    // A queued page is available until taken or until the scope/epoch ends.
    offered: Option<u64>,
    sequence: Option<Sequence>,
}

#[derive(Debug)]
pub(super) struct Check {
    project: Option<String>,
    key: String,
    pages: Pages,
    matches: Vec<Row>,
}

impl Check {
    pub(super) fn new(project: Option<String>, key: String) -> Self {
        Self {
            project,
            key,
            pages: Pages::default(),
            matches: Vec::new(),
        }
    }

    pub(super) fn offer(&mut self, now: u64) {
        self.pages.offered.get_or_insert(now);
    }

    pub(super) fn has_started(&self) -> bool {
        self.pages.sequence.is_some()
    }
}

#[derive(Debug)]
struct Sequence {
    number: u64,
    in_flight: Option<u64>,
    next_cursor: Option<String>,
    cursors: BTreeSet<String>,
    seen: BTreeSet<String>,
    dirty: bool,
    incomplete: bool,
}

impl Sessions {
    /// Inspect all ready page requests. An owner with no current baseline
    /// cannot offer a page, even if it still has stale rows.
    pub fn list_demand(&self) -> impl Iterator<Item = ListDemand> + '_ {
        self.owners.values().flat_map(|owner| {
            let watch = owner.watch.as_ref().filter(|watch| watch.last.is_some());
            let rail = owner.scopes.iter().filter_map(move |(project, scope)| {
                Some(ListDemand {
                    watch: watch?.id.clone(),
                    project: project.clone(),
                    purpose: ListPurpose::Rail,
                    offered: scope.pages.offered?,
                })
            });
            let checks = owner.checks.iter().filter_map(move |(&draft, check)| {
                Some(ListDemand {
                    watch: watch?.id.clone(),
                    project: check.project.clone(),
                    purpose: ListPurpose::CheckAgain(draft),
                    offered: check.pages.offered?,
                })
            });
            rail.chain(checks)
        })
    }

    /// Issue the requested page if the offer is still current. Re-taking a
    /// used offer or an offer from a released scope has no effect.
    pub fn take_list(&mut self, demand: &ListDemand) -> Option<(PageTicket, Request)> {
        let owner = self.owners.get_mut(demand.watch.owner())?;
        let watch = owner.watch.as_ref()?;
        if watch.id != demand.watch || watch.last.is_none() {
            return None;
        }
        let pages = match demand.purpose {
            ListPurpose::Rail => &mut owner.scopes.get_mut(&demand.project)?.pages,
            ListPurpose::CheckAgain(draft) => &mut owner.checks.get_mut(&draft)?.pages,
        };
        if pages.offered != Some(demand.offered) {
            return None;
        }
        pages.offered = None;
        let issued = tick(&mut self.serial);
        let sequence = pages.sequence.get_or_insert_with(|| Sequence::new(issued));
        let ticket = PageTicket {
            watch: demand.watch.clone(),
            project: demand.project.clone(),
            purpose: demand.purpose,
            sequence: sequence.number,
            issued,
        };
        let request = wire::list(
            self.limit,
            demand.project_id(),
            sequence.next_cursor.as_deref(),
        );
        sequence.in_flight = Some(issued);
        Some((ticket, request))
    }

    /// Deliver the call on its ticket. A stale or replayed result is ignored
    /// without decoding and returns `None`; an accepted ticket is consumed
    /// even if the body is malformed or the service refused the request.
    pub fn list_reply(
        &mut self,
        ticket: &PageTicket,
        call: Result<&[u8], &CallError>,
    ) -> Option<PageReport> {
        let owner = self.owners.get_mut(ticket.watch.owner())?;
        if owner.watch.as_ref()?.id != ticket.watch {
            return None;
        }
        let (pages, match_rows) = match ticket.purpose {
            ListPurpose::Rail => (&mut owner.scopes.get_mut(&ticket.project)?.pages, None),
            ListPurpose::CheckAgain(draft) => {
                let check = owner.checks.get_mut(&draft)?;
                (
                    &mut check.pages,
                    Some((check.key.as_str(), &mut check.matches)),
                )
            }
        };
        let sequence = pages.sequence.as_mut()?;
        if sequence.number != ticket.sequence || sequence.in_flight != Some(ticket.issued) {
            return None;
        }
        sequence.in_flight = None;
        let now = tick(&mut self.serial);
        let project = ticket.project.as_deref();
        let mut report = PageReport::default();
        match wire::list_outcome(call) {
            Ok(page) => {
                sequence.rows(&mut owner.rows, ticket, page, now, &mut report, match_rows);
            }
            Err(error) => report.fault = Some(ListFault::Call(error)),
        }
        let clean = !sequence.dirty && !sequence.incomplete && report.fault.is_none();
        // A dirty rail sequence still reads its remaining pages, but a check
        // cannot decide once any page is incomplete.
        if report.fault.is_none()
            && sequence.next_cursor.is_some()
            && (clean || ticket.purpose == ListPurpose::Rail)
        {
            pages.offered = Some(now);
            self.settle_models(ticket.watch.owner());
            self.settle_renames(ticket.watch.owner());
            return Some(report);
        }
        let key = ticket.watch.owner();
        match ticket.purpose {
            ListPurpose::Rail => {
                let absent = if clean {
                    owner.rows.absent(project, &sequence.seen, sequence.number)
                } else {
                    Vec::new()
                };
                let whole_list_ids = if clean && project.is_none() {
                    std::mem::take(&mut sequence.seen)
                } else {
                    BTreeSet::new()
                };
                let scope = owner.scopes.get_mut(&ticket.project)?;
                scope.whole_list_ids = whole_list_ids;
                scope.finish(ticket.watch.epoch(), clean, now);
                self.retire(key, absent, RetirementCause::ConfirmedAbsence);
                self.settle_models(key);
                self.settle_renames(key);
            }
            ListPurpose::CheckAgain(draft) => {
                let check = owner.checks.remove(&draft)?;
                owner.release_unused_watch();
                if clean && !check.matches.is_empty() {
                    self.writes.settle(draft, check.matches);
                }
            }
        }
        Some(report)
    }
}

impl Scope {
    pub(super) fn refresh(&mut self, now: u64) {
        if self.pages.sequence.is_some() {
            self.follow_up = true;
        } else {
            self.pages.offered.get_or_insert(now);
        }
    }

    /// Whether a page is still to be asked for or answered.
    pub(super) fn reads(&self) -> bool {
        self.pages.offered.is_some() || self.pages.sequence.is_some()
    }

    pub(super) fn dirty(&mut self) {
        if let Some(sequence) = &mut self.pages.sequence {
            sequence.dirty = true;
        }
    }

    pub(super) fn outdate(&mut self) {
        self.pages = Pages::default();
        self.follow_up = false;
    }

    pub(super) fn status(&self, baseline: Option<u64>) -> ScopeStatus {
        match self.finished {
            None => ScopeStatus::NotYetRead,
            Some((epoch, status)) if baseline == Some(epoch) => status,
            Some(_) => ScopeStatus::Stale,
        }
    }

    pub(super) fn whole_list_omits(&self, baseline: Option<u64>, id: &str) -> bool {
        self.status(baseline) == ScopeStatus::Complete && !self.whole_list_ids.contains(id)
    }

    fn finish(&mut self, epoch: u64, clean: bool, now: u64) {
        self.finished = Some((
            epoch,
            if clean {
                ScopeStatus::Complete
            } else {
                ScopeStatus::IncompleteOrFailed
            },
        ));
        self.pages.sequence = None;
        self.pages.offered = std::mem::take(&mut self.follow_up).then_some(now);
    }
}

impl Sequence {
    fn new(number: u64) -> Self {
        Self {
            number,
            in_flight: None,
            next_cursor: None,
            cursors: BTreeSet::new(),
            seen: BTreeSet::new(),
            dirty: false,
            incomplete: false,
        }
    }

    fn rows(
        &mut self,
        rows: &mut Rows,
        ticket: &PageTicket,
        page: Page,
        now: u64,
        report: &mut PageReport,
        mut match_rows: Option<(&str, &mut Vec<Row>)>,
    ) {
        report.dropped = page.dropped;
        for row in page.sessions {
            let id = row.id.clone();
            let result = if row.computer.id != ticket.watch.owner().as_str() {
                Err(RowRejection::WrongOwner)
            } else if !self.seen.insert(id.clone()) {
                Err(RowRejection::DuplicateId)
            } else if !covers(ticket.project.as_deref(), &row) {
                Err(RowRejection::OutsideProject)
            } else {
                let matched = match_rows
                    .as_ref()
                    .is_some_and(|(key, _)| row.open_request_key == *key)
                    .then(|| row.clone());
                let source = Source::Page {
                    epoch: ticket.watch.epoch(),
                };
                rows.observe(row, source, ticket.issued, now).map(|()| {
                    if let Some((_, matches)) = &mut match_rows
                        && let Some(row) = matched
                    {
                        matches.push(row);
                    }
                })
            };
            if let Err(reason) = result {
                report.rejected.push(RejectedRow { id, reason });
            }
        }
        self.incomplete |= !report.rejected.is_empty() || !report.dropped.is_empty();
        self.next_cursor = match page.next_cursor {
            Cursor::End => None,
            Cursor::Malformed => {
                report.fault = Some(ListFault::MalformedCursor);
                None
            }
            Cursor::Next(cursor) => {
                if self.cursors.insert(cursor.clone()) {
                    Some(cursor)
                } else {
                    report.fault = Some(ListFault::RepeatedCursor);
                    None
                }
            }
        };
    }
}
