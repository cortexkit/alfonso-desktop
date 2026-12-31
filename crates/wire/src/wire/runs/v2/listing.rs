//! One window's list of executions for one visit, and the reads that keep
//! it current. Nothing here talks to the daemon: [`Listing::next_read`]
//! and [`Listing::next_scoped_read`] tell the caller what to send. The
//! caller hands back the answer with its [`Ticket`].
//!
//! The list keeps the service's order, and nothing in it is sorted by what
//! is shown. Pages come from walks: a walk starts at the first page and
//! follows the service's opaque cursors. The first walk of a visit goes on
//! at the list's end (its tail) only when the last row comes into sight,
//! one page at a time. A notice, a reconnect or Try again starts a new
//! freshness epoch and a recheck: a new walk from the first page that goes
//! on until it has passed the last row held, because a row that arrived
//! late can sort between held ones. Its rows update held ones in place, and
//! a new one goes where the service's fixed order puts it (see
//! [`order`]). Rows in sight that the epoch hasn't read yet are refreshed
//! with rows reads beside the recheck, once per epoch, on one computer
//! only. A fleet listing uses one walk at a time: a new head retires the
//! previous walk's tail.
//!
//! A reply is used only for the scope and visit it was asked in. Requests
//! are numbered in the order they are issued, and a row, a removal and the
//! totals are each replaced only by a reply to a later request than the
//! one that set them. The service's revision is not used for this: it can
//! repeat after the service restarts.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::ops::Range as Span;
use std::sync::atomic::{AtomicU64, Ordering};

use super::{
    Execution, ExecutionId, ExecutionKey, Failure, JobKind, ListCursor, ListPage, ListRequest,
    MAX_BATCH, PAGE, Query, Refusal, Retirement, RowsReply, RowsRequest, RunHandle, ScopedFailure,
    ScopedListPage, ScopedListRequest, Totals, reason, request::ScopedCursor,
};
use crate::wire::analytics::computers::{Computers, Coverage};

/// Numbers requests, walks and visits across every window, in the order
/// they begin, so no reply can be taken for another window's, visit's or
/// walk's, and a later request always has the larger number.
pub(super) fn next_number() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// A row's place in the service's fixed order, which lists the largest
/// first: its `sort_start_ms`, then its key's tag (the runner of a run,
/// the kind of a job) and its name (the run id, turn id or job id), the
/// strings compared byte by byte. The computer breaks ties in ascending
/// ID order. A key's order never changes, so a new row's position and a
/// recheck's progress come from it, never from anything shown.
pub(super) fn order(row: &Execution) -> (i64, &str, &str, Reverse<&str>) {
    order_at(row.sort_start_ms, &row.key)
}

fn order_at(sort_start_ms: i64, key: &ExecutionKey) -> (i64, &str, &str, Reverse<&str>) {
    let (tag, name) = match &key.id {
        ExecutionId::Job { job_kind, id } => {
            let tag = match job_kind {
                JobKind::Worker => "worker",
                JobKind::Seat => "seat",
                JobKind::Sidekick => "sidekick",
            };
            (tag, id.as_str())
        }
        ExecutionId::Run(RunHandle::Broca { run_id }) => ("broca", run_id.as_str()),
        ExecutionId::Run(RunHandle::Thalamus { turn_id }) => ("thalamus", turn_id.as_str()),
    };
    (sort_start_ms, tag, name, Reverse(key.computer.as_str()))
}

/// What a reply must still be about to be used: the daemon connection it
/// went over and the query it asked. A connection keeps its number when it
/// reconnects; another daemon has another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub connection: u64,
    pub query: Query,
}

/// What a reply answers, carried from the read to the call that applies it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticket {
    scope: Scope,
    computers: Computers,
    visit: u64,
    generation: u64,
    /// The freshness epoch the request was issued in.
    epoch: u64,
    asked: Asked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Asked {
    /// A page of the walk with this number, after this cursor.
    Page {
        walk: u64,
        after: Option<String>,
    },
    Rows(Vec<ExecutionKey>),
}

/// A read to send now, with the ticket its reply comes back with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Read {
    Page(Ticket, ListRequest),
    Rows(Ticket, RowsRequest),
}

/// A read in the listing's computer scope. Rows reads are local only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScopedRead {
    Page(Ticket, ScopedListRequest),
    Rows(Ticket, RowsRequest),
}

/// What happened to the row whose detail is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subject {
    /// Its row changed, so the detail reads its first page of calls again.
    Changed,
    /// A confirmed replacement took its place, and the detail follows it.
    Replaced(ExecutionKey),
    /// It left the list, so the detail closes to the selection.
    Lost,
}

/// What a reply changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    /// Whether anything the window shows changed.
    pub changed: bool,
    /// What happened to the open detail's row, if anything did.
    pub open: Option<Subject>,
}

/// A current page finished the walk from the top, or went unanswered.
/// Neither necessarily changes the rows or the error already shown.
#[derive(Clone, Copy)]
pub enum PageCompletion {
    HeadReadable,
    HeadUnanswered,
    TailUnanswered,
}

impl PageCompletion {
    pub fn is_head(self) -> bool {
        !matches!(self, Self::TailUnanswered)
    }

    pub fn unanswered(self) -> bool {
        !matches!(self, Self::HeadReadable)
    }
}

/// Where a walk goes next.
#[derive(Clone, Debug)]
enum Step {
    First,
    After(ScopedCursor<ListCursor>),
    Ended,
}

/// Where a fleet page starts in the service's order. A gap or a disorderly
/// page leaves no reliable boundary for inferring absences in this walk.
#[derive(Clone, Debug)]
enum Boundary {
    Top,
    After(i64, ExecutionKey),
    Lost,
}

impl Boundary {
    fn precedes(&self, row: &Execution) -> bool {
        match self {
            Self::Top => true,
            Self::After(start, key) => order_at(*start, key) > order(row),
            Self::Lost => false,
        }
    }

    fn advance(&mut self, page: &ScopedListPage) -> Option<Self> {
        if matches!(self, Self::Lost)
            || page.skipped > 0
            || (page.rows.is_empty() && page.next.is_some())
            || page.rows.first().is_some_and(|row| !self.precedes(row))
            || page
                .rows
                .windows(2)
                .any(|pair| order(&pair[0]) <= order(&pair[1]))
        {
            *self = Self::Lost;
            return None;
        }
        // A terminal page covers to the end even if it returns no rows.
        let next = page.rows.last().map_or(Self::Lost, |row| {
            Self::After(row.sort_start_ms, row.key.clone())
        });
        Some(std::mem::replace(self, next))
    }
}

/// A walk through the pages, from the first page on. A refused cursor or
/// inconsistent fleet roster may restart it once from the first page.
#[derive(Clone, Debug)]
struct Walk {
    id: u64,
    step: Step,
    /// A page of it is on its way.
    asking: Option<u64>,
    /// Its continuation went unanswered, so it waits for Try again or a
    /// reconnect rather than send it again by itself.
    paused: bool,
    /// The cursors it was given: one given twice ends it.
    seen: HashSet<String>,
    /// The fleet's first page, which supplies the names for dropped peers.
    first_coverage: Option<Coverage<()>>,
    boundary: Boundary,
    /// Whether a rejected continuation may still restart this line of walks from
    /// a fresh first page. Spent once, and not renewed by the restart.
    may_restart: bool,
    /// The cursor refused earlier in this line of walks, and the refusal:
    /// a fresh walk that is given it again sends nothing more.
    refused: Option<(String, Failure)>,
}

impl Walk {
    fn first(may_restart: bool, refused: Option<(String, Failure)>) -> Self {
        Walk {
            id: next_number(),
            step: Step::First,
            asking: None,
            paused: false,
            seen: HashSet::new(),
            first_coverage: None,
            boundary: Boundary::Top,
            may_restart,
            refused,
        }
    }

    /// Whether it still has pages to read.
    fn live(&self) -> bool {
        !matches!(self.step, Step::Ended)
    }

    fn awaiting(&self, after: Option<&str>, generation: u64) -> bool {
        self.asking == Some(generation)
            && match &self.step {
                Step::First => after.is_none(),
                Step::After(cursor) => after == Some(cursor.cursor.token.as_str()),
                Step::Ended => false,
            }
    }

    fn accept_coverage(
        &mut self,
        next: &mut Coverage<()>,
        previous: Option<&Coverage<()>>,
    ) -> bool {
        let Some(first) = &self.first_coverage else {
            self.first_coverage = Some(next.clone());
            return true;
        };
        // The last accepted page already has the first page's ordered IDs.
        // Compare against it so even a peer that dropped mid-walk cannot rejoin.
        let consistent = previous.is_some_and(|previous| {
            let previous = previous.entries();
            previous.len() == next.entries().len()
                && previous.iter().zip(next.entries()).all(|(old, new)| {
                    old.computer == new.computer && (old.included() || !new.included())
                })
        });
        if consistent {
            next.keep_excluded_names_from(first);
        }
        consistent
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Which {
    Head,
    Tail,
}

/// A row as held, with the reads behind it.
#[derive(Clone, Debug)]
struct Held {
    row: Execution,
    /// The request whose reply last set it.
    set_by: u64,
    /// The epoch of the request that last delivered it.
    read_in: u64,
    /// The epoch a rows read last named it in.
    asked_in: u64,
}

/// A held row the service retired into a replacement not held yet. The row
/// stays until its replacement is held or ruled out. A local rows read can
/// rule it out; a fleet walk that reaches its last page can too. A pointer
/// alone never adds a row. The retirement counts as the row's latest state,
/// so an earlier reply can't undo it.
#[derive(Clone, Debug)]
struct Pointer {
    from: ExecutionKey,
    to: ExecutionKey,
    set_by: u64,
    /// A rows read has named the replacement since the last reconnect or
    /// Try again.
    asked: bool,
}

#[derive(Clone, Debug)]
struct RowDemand {
    /// The rows in sight whose refresh this request satisfied.
    shown: HashSet<ExecutionKey>,
    /// The replacement pointers this request asked for, by source and
    /// the generation that set each pointer.
    pointers: HashMap<ExecutionKey, u64>,
}

/// The rows the window last drew.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Sight {
    /// Model names are needed for the current rows in this part of the list.
    /// Refreshes instead follow the keys the window actually drew, even
    /// if a page has moved those rows since the draw.
    range: Span<usize>,
    keys: HashSet<ExecutionKey>,
    /// The drawn rows reached the end of the list, for an empty list.
    end: bool,
}

/// One reply to merge, from a page or a rows read.
struct Answer {
    generation: u64,
    epoch: u64,
    rows: Vec<Execution>,
    retired: Vec<Retirement>,
    left: Vec<ExecutionKey>,
    /// A page adds every new row it has; a rows read adds only a
    /// replacement it confirms.
    page: bool,
    /// Only a fleet page with no continuation can close unanswered pointers.
    terminal_fleet_page: bool,
    /// For a rows read: the keys it named.
    asked: Vec<ExecutionKey>,
    totals: Totals,
    coverage: Option<Coverage<()>>,
}

/// One window's list for one visit: its rows in the service's order, the
/// totals, the selection, and the reads still to make.
#[derive(Clone, Debug)]
pub struct Listing {
    scope: Scope,
    computers: Computers,
    shared_credit_history: bool,
    visit: u64,
    /// Whether the window is reading at all: not after it is left.
    active: bool,
    /// Moved by every notice, reconnect and Try again. A row delivered by a
    /// request of an earlier epoch is stale.
    epoch: u64,
    rows: Vec<Held>,
    /// Keys removed, with the request whose reply removed them, so an older
    /// reply can't bring one back.
    gone: HashMap<ExecutionKey, u64>,
    pointers: Vec<Pointer>,
    /// Which row and replacement reads are still in flight, by generation.
    pending_rows: HashMap<u64, RowDemand>,
    /// The current refresh for a row in sight. A row can leave and return
    /// in the same freshness epoch while an earlier request is still in flight.
    pending_shown: HashMap<ExecutionKey, u64>,
    /// The walk that goes on at the list's end.
    tail: Option<Walk>,
    /// A recheck from the first page.
    head: Option<Walk>,
    /// Another recheck is due once the current one ends.
    recheck: bool,
    totals: Option<Totals>,
    coverage: Option<Coverage<()>>,
    totals_set_by: u64,
    /// Rows and retirements left out because this app couldn't read them.
    skipped: usize,
    sight: Option<Sight>,
    selected: Option<ExecutionKey>,
    /// A number taken when the person last changed the selection: a reply
    /// to a request issued before it doesn't take the selected row away.
    selected_at: u64,
    anchor: Option<ExecutionKey>,
    open: Option<ExecutionKey>,
    failure: Option<Failure>,
    /// A number taken when the failure was shown: only a reply to a
    /// request issued after it clears the failure.
    failed_at: u64,
    /// Numbers taken at the last reconnect and the last Try again. A
    /// request issued before the reconnect that went unanswered failed on
    /// the old link, and any failure of a rows read issued before Try
    /// again is over: neither is shown, and neither stops anything.
    relinked_at: u64,
    retried_at: u64,
    /// A refusal stopped every read until Try again or a new visit.
    stopped: bool,
}

impl Listing {
    /// Begins a visit: nothing held yet, and its first page due.
    pub fn new(scope: Scope) -> Self {
        Self::new_scoped(scope, Computers::This)
    }

    /// Begins a visit in an explicit computer scope, with its first page due.
    pub fn new_scoped(scope: Scope, computers: Computers) -> Self {
        Self::new_with_credit_history(scope, computers, false)
    }

    pub fn new_with_credit_history(scope: Scope, computers: Computers, supported: bool) -> Self {
        Listing {
            scope,
            computers,
            shared_credit_history: computers == Computers::All && supported,
            visit: next_number(),
            active: true,
            epoch: 1,
            rows: Vec::new(),
            gone: HashMap::new(),
            pointers: Vec::new(),
            pending_rows: HashMap::new(),
            pending_shown: HashMap::new(),
            tail: None,
            head: Some(Walk::first(true, None)),
            recheck: false,
            totals: None,
            coverage: None,
            totals_set_by: 0,
            skipped: 0,
            sight: None,
            selected: None,
            selected_at: 0,
            anchor: None,
            open: None,
            failure: None,
            failed_at: 0,
            relinked_at: 0,
            retried_at: 0,
            stopped: false,
        }
    }

    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    pub fn computers(&self) -> Computers {
        self.computers
    }

    /// The current visit's number, which a detail's reads carry too.
    pub fn visit_number(&self) -> u64 {
        self.visit
    }

    /// Begins another visit. Every reply to the last one is ignored from
    /// now on. In the same scope the rows stay in view and are read again
    /// from the first page; in another scope everything is forgotten.
    pub fn visit(&mut self, scope: Scope) {
        self.visit_scoped(scope, Computers::This);
    }

    /// Begins another visit, forgetting the view if the query, connection
    /// or computer scope changed.
    pub fn visit_scoped(&mut self, scope: Scope, computers: Computers) {
        self.visit_with_credit_history(scope, computers, self.shared_credit_history);
    }

    /// The credit choice belongs to the whole walk. Changing it retires the
    /// old cursor and totals together, even if the scope has not changed.
    pub fn visit_with_credit_history(
        &mut self,
        scope: Scope,
        computers: Computers,
        supported: bool,
    ) {
        let shared_credit_history = computers == Computers::All && supported;
        if scope != self.scope
            || computers != self.computers
            || shared_credit_history != self.shared_credit_history
        {
            *self = Self::new_with_credit_history(scope, computers, shared_credit_history);
            return;
        }
        self.visit = next_number();
        self.active = true;
        self.epoch += 1;
        self.head = Some(Walk::first(true, None));
        self.tail = None;
        self.pending_rows.clear();
        self.pending_shown.clear();
        self.recheck = false;
        self.stopped = false;
        self.failure = None;
        for pointer in &mut self.pointers {
            pointer.asked = false;
        }
    }

    /// Ends the visit, when the window hides or closes: nothing more is
    /// read and every reply still on its way is ignored. The rows stay.
    pub fn leave(&mut self) {
        self.visit = next_number();
        self.active = false;
        self.head = None;
        self.tail = None;
        self.pending_rows.clear();
        self.pending_shown.clear();
        self.recheck = false;
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The rows, in the service's order.
    pub fn rows(&self) -> impl ExactSizeIterator<Item = &Execution> {
        self.rows.iter().map(|held| &held.row)
    }

    /// Only the visible slice, without walking the earlier pages on every poll.
    pub fn visible_rows(&self) -> impl Iterator<Item = &Execution> {
        let range = self.sight.as_ref().map_or(0..0, |s| s.range.clone());
        let end = range.end.min(self.rows.len());
        self.rows[range.start.min(end)..end]
            .iter()
            .map(|held| &held.row)
    }

    pub fn row(&self, key: &ExecutionKey) -> Option<&Execution> {
        self.index(key).map(|index| &self.rows[index].row)
    }

    /// The service's totals for the whole query, from the latest-issued
    /// request answered, as given. `None` until a read has answered.
    pub fn totals(&self) -> Option<&Totals> {
        self.totals.as_ref()
    }

    /// The coverage that came with the current totals. `None` for a
    /// single-computer listing or until the first fleet page answers.
    pub fn coverage(&self) -> Option<&Coverage<()>> {
        self.coverage.as_ref()
    }

    /// Whether entries were left out because they could not be read, or
    /// an unreadable fleet page stopped the walk.
    pub fn incomplete(&self) -> bool {
        self.skipped > 0
            || (self.computers == Computers::All
                && self.stopped
                && matches!(self.failure, Some(Failure::Unreadable(_))))
            || self
                .totals
                .as_ref()
                .is_some_and(|totals| totals.skipped > 0)
    }

    /// An empty page alone says nothing about the next page. Wait for a
    /// complete answer before saying that a filter matched nothing.
    pub fn confirmed_empty(&self) -> bool {
        self.is_empty()
            && self.totals.as_ref().is_some_and(|t| t.executions == 0)
            && self.failure.is_none()
            && !self.incomplete()
            && !self.coverage().is_some_and(Coverage::partial)
            && !self.head.as_ref().is_some_and(Walk::live)
            && !self.tail.as_ref().is_some_and(Walk::live)
    }

    /// Whether a page is on its way.
    pub fn reading(&self) -> bool {
        [&self.head, &self.tail]
            .into_iter()
            .flatten()
            .any(|walk| walk.asking.is_some())
    }

    /// Whether a walk from the top still has pages to read.
    pub fn rechecking(&self) -> bool {
        self.head.is_some()
    }

    /// The last read's failure, shown until a read succeeds or Try again.
    pub fn failure(&self) -> Option<&Failure> {
        self.failure.as_ref()
    }

    /// Whether a refusal stopped every read until Try again.
    pub fn stopped(&self) -> bool {
        self.stopped
    }

    pub fn selected(&self) -> Option<&ExecutionKey> {
        self.selected.as_ref()
    }

    /// Selects a held row, or none. Returns whether the selection changed.
    pub fn select(&mut self, key: Option<ExecutionKey>) -> bool {
        let changed = Self::set_held(&self.rows, &mut self.selected, key);
        if changed {
            self.selected_at = next_number();
        }
        changed
    }

    /// The row the window keeps in place as it scrolls.
    pub fn anchor(&self) -> Option<&ExecutionKey> {
        self.anchor.as_ref()
    }

    pub fn set_anchor(&mut self, key: Option<ExecutionKey>) -> bool {
        Self::set_held(&self.rows, &mut self.anchor, key)
    }

    /// The row whose detail is open.
    pub fn opened(&self) -> Option<&ExecutionKey> {
        self.open.as_ref()
    }

    pub fn open(&mut self, key: Option<ExecutionKey>) -> bool {
        Self::set_held(&self.rows, &mut self.open, key)
    }

    /// A current detail read answered `not_found`. Drop just its execution
    /// in this list. The service supplies totals only with list and rows
    /// replies, so the detail cannot change those figures.
    pub fn detail_missing(&mut self) {
        if self.computers == Computers::All {
            return;
        }
        let Some(key) = self.open.take() else { return };
        let Some(at) = self.index(&key) else { return };
        self.rows.remove(at);
        let neighbour = self
            .rows
            .get(at)
            .or_else(|| self.rows.last())
            .map(|held| held.row.key.clone());
        if self.selected.as_ref() == Some(&key) {
            self.selected = neighbour.clone();
        }
        if self.anchor.as_ref() == Some(&key) {
            self.anchor = neighbour;
        }
        self.pointers.retain(|pointer| pointer.from != key);
        self.gone.insert(key, next_number());
    }

    fn set_held(rows: &[Held], slot: &mut Option<ExecutionKey>, key: Option<ExecutionKey>) -> bool {
        let held = |key: &ExecutionKey| rows.iter().any(|held| held.row.key == *key);
        if *slot == key || key.as_ref().is_some_and(|key| !held(key)) {
            return false;
        }
        *slot = key;
        true
    }

    /// Records the rows the window drew. Returns whether that changed,
    /// so the caller knows a read may have become due.
    pub fn in_sight(&mut self, rows: Span<usize>) -> bool {
        let end = rows.end.min(self.rows.len());
        let start = rows.start.min(end);
        let sight = Sight {
            range: start..end,
            keys: self.rows[start..end]
                .iter()
                .map(|held| held.row.key.clone())
                .collect(),
            end: rows.end >= self.rows.len(),
        };
        if self.sight.as_ref() == Some(&sight) {
            return false;
        }
        self.sight = Some(sight);
        true
    }

    /// Whether the last row held, or the end of an empty list, is in sight.
    fn end_in_sight(&self) -> bool {
        let Some(sight) = &self.sight else {
            return false;
        };
        match self.rows.last() {
            Some(last) => sight.keys.contains(&last.row.key),
            None => sight.end,
        }
    }

    /// The watch sent a notice: something may have changed, even if its
    /// cursor or revision repeats one seen before. Returns whether a read
    /// may now be due.
    pub fn notice(&mut self) -> bool {
        self.new_epoch(false)
    }

    /// The connection came back, or the watch attached: every row held is
    /// stale. Returns whether a read may now be due.
    pub fn reconnected(&mut self) -> bool {
        self.new_epoch(true)
    }

    /// An actual daemon reattachment retires the old replies. Do not leave
    /// a local head waiting to finish before its recheck can start, or a
    /// tail waiting for an answer that can no longer release its cursor.
    pub fn retire_local_link(&mut self) {
        if self.computers != Computers::This {
            return;
        }
        self.pending_rows.clear();
        self.pending_shown.clear();
        if self.stopped {
            return;
        }
        if let Some(head) = &mut self.head {
            *head = Walk::first(head.may_restart, head.refused.take());
        }
        self.recheck = false;
        if let Some(tail) = self.tail.as_mut().filter(|tail| tail.asking.is_some()) {
            tail.asking = None;
            tail.id = next_number();
        }
    }

    fn new_epoch(&mut self, reconnected: bool) -> bool {
        if !self.active {
            return false;
        }
        // A watch that comes back can report repaired data. Keep the
        // refusal visible until a fresh first page answers.
        if self.stopped && matches!(self.failure, Some(Failure::Damaged(_))) {
            self.stopped = false;
            self.epoch += 1;
            self.restart_at_top();
            return true;
        }
        if self.computers == Computers::All {
            if self.stopped {
                return false;
            }
            self.epoch += 1;
            if reconnected {
                self.restart_at_top();
            } else {
                self.recheck_from_the_top();
            }
            return true;
        }
        self.epoch += 1;
        if reconnected {
            self.relinked_at = next_number();
            // What went unanswered on the old link may be asked again; a
            // refusal is never asked again, since it stopped every read.
            for pointer in &mut self.pointers {
                pointer.asked = false;
            }
            if let Some(tail) = &mut self.tail {
                tail.paused = false;
            }
        }
        if self.stopped {
            return false;
        }
        self.recheck_from_the_top();
        true
    }

    /// Starts a recheck, or queues one after the recheck under way.
    fn recheck_from_the_top(&mut self) {
        match &self.head {
            Some(head) if head.asking.is_some() || !matches!(head.step, Step::First) => {
                self.recheck = true;
            }
            Some(_) => {}
            None => {
                if self.computers == Computers::All {
                    self.tail = None;
                }
                self.head = Some(Walk::first(true, None));
            }
        }
    }

    /// The person pressed Try again: the stop and the failure clear, and
    /// the list is read again from the first page in a new epoch, without
    /// clearing what is shown. That recheck also takes over the list's end
    /// once it has passed the last row, so no cursor read before is sent
    /// again. Since the person asked, it may again restart once from a
    /// fresh first page if the service refuses one of its cursors.
    pub fn try_again(&mut self) -> bool {
        if !self.active {
            return false;
        }
        self.retried_at = next_number();
        self.stopped = false;
        self.failure = None;
        self.epoch += 1;
        for pointer in &mut self.pointers {
            pointer.asked = false;
        }
        self.restart_at_top();
        true
    }

    fn restart_at_top(&mut self) {
        self.tail = None;
        self.head = Some(Walk::first(true, None));
        self.recheck = false;
    }

    /// The next read to send, if one is due: the recheck's next page, the
    /// tail's next page while the last row is in sight, then a rows read of
    /// at most [`MAX_BATCH`] keys, which doesn't wait for the recheck. Call
    /// it until it gives `None`; a stable window gets `None`.
    pub fn next_read(&mut self) -> Option<Read> {
        if self.computers != Computers::This {
            return None;
        }
        self.next_scoped_read().map(|read| match read {
            ScopedRead::Page(ticket, request) => Read::Page(
                ticket,
                ListRequest {
                    query: request.query,
                    limit: request.limit,
                    after: request.after.map(|after| after.cursor),
                },
            ),
            ScopedRead::Rows(ticket, request) => Read::Rows(ticket, request),
        })
    }

    /// The next page in the current computer scope, or a local rows read
    /// when the listing is on This. Call until no read is due.
    pub fn next_scoped_read(&mut self) -> Option<ScopedRead> {
        if !self.active || self.stopped {
            return None;
        }
        if matches!(self.failure, Some(Failure::Damaged(_))) {
            return self.head_page();
        }
        self.head_page().or_else(|| self.tail_page()).or_else(|| {
            if self.computers == Computers::This {
                self.rows_read()
            } else {
                None
            }
        })
    }

    fn head_page(&mut self) -> Option<ScopedRead> {
        let walk = self.head.as_ref().filter(|walk| walk.asking.is_none())?;
        let after = match &walk.step {
            Step::First => None,
            Step::After(cursor) => Some(cursor.clone()),
            Step::Ended => return None,
        };
        self.page(Which::Head, after)
    }

    fn tail_page(&mut self) -> Option<ScopedRead> {
        let in_sight = self.end_in_sight();
        let walk = self
            .tail
            .as_ref()
            .filter(|walk| in_sight && walk.asking.is_none() && !walk.paused)?;
        let Step::After(cursor) = &walk.step else {
            return None;
        };
        self.page(Which::Tail, Some(cursor.clone()))
    }

    fn page(
        &mut self,
        which: Which,
        after: Option<ScopedCursor<ListCursor>>,
    ) -> Option<ScopedRead> {
        let request = ScopedListRequest {
            query: self.scope.query.clone(),
            limit: PAGE,
            computers: self.computers,
            shared_credit_history: self.shared_credit_history,
            after,
        };
        if let Err(error) = request.params() {
            self.stop(Failure::NotSent(error));
            return None;
        }
        let walk = self.walk_mut(which)?.id;
        let ticket = self.ticket(Asked::Page {
            walk,
            after: request
                .after
                .as_ref()
                .map(|after| after.cursor.token.clone()),
        });
        self.walk_mut(which)?.asking = Some(ticket.generation);
        Some(ScopedRead::Page(ticket, request))
    }

    /// Replacements to confirm, then stale rows in sight once no recheck is
    /// under way: a recheck reads every held row again, so a row it brings
    /// needs no rows read.
    fn rows_read(&mut self) -> Option<ScopedRead> {
        let mut keys: Vec<ExecutionKey> = Vec::new();
        let mut pointers = HashMap::new();
        for pointer in self.pointers.iter_mut().filter(|pointer| !pointer.asked) {
            if !keys.contains(&pointer.to) {
                if keys.len() == MAX_BATCH {
                    continue;
                }
                keys.push(pointer.to.clone());
            }
            pointer.asked = true;
            pointers.insert(pointer.from.clone(), pointer.set_by);
        }
        // Rows in sight that this epoch hasn't read yet, each once: they
        // don't wait for a recheck, which more notices can keep going.
        let mut shown = HashSet::new();
        if let Some(sight) = &self.sight {
            let epoch = self.epoch;
            for held in &mut self.rows {
                if keys.len() == MAX_BATCH {
                    break;
                }
                let stale = held.read_in < epoch && held.asked_in < epoch;
                if stale && sight.keys.contains(&held.row.key) && !keys.contains(&held.row.key) {
                    held.asked_in = epoch;
                    keys.push(held.row.key.clone());
                    shown.insert(held.row.key.clone());
                }
            }
        }
        if keys.is_empty() {
            return None;
        }
        let request = RowsRequest {
            query: self.scope.query.clone(),
            keys,
        };
        if let Err(error) = request.params() {
            self.stop(Failure::NotSent(error));
            return None;
        }
        let ticket = self.ticket(Asked::Rows(request.keys.clone()));
        self.pending_shown
            .extend(shown.iter().cloned().map(|key| (key, ticket.generation)));
        self.pending_rows
            .insert(ticket.generation, RowDemand { shown, pointers });
        Some(ScopedRead::Rows(ticket, request))
    }

    fn ticket(&self, asked: Asked) -> Ticket {
        Ticket {
            scope: self.scope.clone(),
            computers: self.computers,
            visit: self.visit,
            generation: next_number(),
            epoch: self.epoch,
            asked,
        }
    }

    /// Whether a reply is for this visit and scope.
    fn answers(&self, ticket: &Ticket) -> bool {
        self.active
            && ticket.visit == self.visit
            && ticket.scope == self.scope
            && ticket.computers == self.computers
    }

    fn walk_mut(&mut self, which: Which) -> Option<&mut Walk> {
        match which {
            Which::Head => self.head.as_mut(),
            Which::Tail => self.tail.as_mut(),
        }
    }

    /// Releases an answer that can't be used under the dates or visibility
    /// now shown. Keep the page's cursor and the rows already held. A tail
    /// can ask again only when the last row is in sight.
    pub fn discard(&mut self, ticket: &Ticket) {
        if !self.answers(ticket) {
            return;
        }
        match &ticket.asked {
            Asked::Page { walk, after } => {
                for pending in [&mut self.head, &mut self.tail].into_iter().flatten() {
                    if pending.id == *walk && pending.awaiting(after.as_deref(), ticket.generation)
                    {
                        pending.asking = None;
                    }
                }
            }
            Asked::Rows(_) => {
                let Some(RowDemand { shown, pointers }) = self.finish_rows(ticket.generation)
                else {
                    return;
                };
                for held in &mut self.rows {
                    if held.asked_in == ticket.epoch && shown.contains(&held.row.key) {
                        held.asked_in = 0;
                    }
                }
                // A reconnect or manual retry can have asked the same pointer
                // again, even if its source and target haven't changed.
                if ticket.generation >= self.relinked_at && ticket.generation >= self.retried_at {
                    for pointer in &mut self.pointers {
                        if pointers.get(&pointer.from) == Some(&pointer.set_by) {
                            pointer.asked = false;
                        }
                    }
                }
            }
        }
    }

    /// Finishes one request. The returned set of visible rows omits any
    /// whose refresh now belongs to a later request.
    fn finish_rows(&mut self, generation: u64) -> Option<RowDemand> {
        let mut demand = self.pending_rows.remove(&generation)?;
        demand.shown.retain(|key| {
            if self.pending_shown.get(key) != Some(&generation) {
                return false;
            }
            self.pending_shown.remove(key);
            true
        });
        Some(demand)
    }

    #[cfg(test)]
    pub fn apply_page(&mut self, ticket: Ticket, reply: Result<ListPage, Failure>) -> Applied {
        self.apply_page_with(ticket, reply, &mut |_| {})
    }

    /// Only a new or changed execution accepted by this visit contributes
    /// to the window's filter choices. A stale page contributes nothing.
    pub fn apply_page_with(
        &mut self,
        ticket: Ticket,
        reply: Result<ListPage, Failure>,
        note: &mut dyn FnMut(&Execution),
    ) -> Applied {
        if self.computers != Computers::This {
            return Applied::default();
        }
        let reply = reply
            .map(|page| ScopedListPage {
                revision: page.revision,
                rows: page.rows,
                retired: page.retired,
                next: page.next.map(|cursor| ScopedCursor {
                    cursor,
                    computers: Computers::This,
                }),
                totals: page.totals,
                skipped: page.skipped,
                computers: Computers::This,
                coverage: None,
            })
            .map_err(ScopedFailure::Failure);
        self.apply_page_reply(ticket, reply, note, false).0
    }

    /// Applies a scoped page. Only rows accepted by this visit can
    /// contribute to the window's filter choices.
    pub fn apply_scoped_page(
        &mut self,
        ticket: Ticket,
        reply: Result<ScopedListPage, ScopedFailure>,
        note: &mut dyn FnMut(&Execution),
    ) -> Applied {
        self.apply_scoped_page_observed(ticket, reply, note).0
    }

    pub fn apply_scoped_page_observed(
        &mut self,
        ticket: Ticket,
        reply: Result<ScopedListPage, ScopedFailure>,
        note: &mut dyn FnMut(&Execution),
    ) -> (Applied, Option<PageCompletion>) {
        if reply
            .as_ref()
            .is_ok_and(|page| page.computers != self.computers)
        {
            return (Applied::default(), None);
        }
        self.apply_page_reply(ticket, reply, note, true)
    }

    fn apply_page_reply(
        &mut self,
        ticket: Ticket,
        reply: Result<ScopedListPage, ScopedFailure>,
        note: &mut dyn FnMut(&Execution),
        require_pending: bool,
    ) -> (Applied, Option<PageCompletion>) {
        let Asked::Page { walk, after } = &ticket.asked else {
            return (Applied::default(), None);
        };
        if !self.answers(&ticket) {
            return (Applied::default(), None);
        }
        let (which, walk) = if let Some(head) = self.head.as_mut().filter(|head| head.id == *walk) {
            (Which::Head, head)
        } else if let Some(tail) = self.tail.as_mut().filter(|tail| tail.id == *walk) {
            (Which::Tail, tail)
        } else {
            return (Applied::default(), None);
        };
        let all = self.computers == Computers::All;
        if (all && self.stopped)
            || (require_pending && !walk.awaiting(after.as_deref(), ticket.generation))
        {
            return (Applied::default(), None);
        }
        walk.asking = None;
        match reply {
            Ok(mut page) => {
                if let Some(coverage) = &mut page.coverage
                    && !walk.accept_coverage(coverage, self.coverage.as_ref())
                {
                    return (self.page_inconsistent(which), None);
                }
                let span_start = if all {
                    walk.boundary.advance(&page)
                } else {
                    None
                };
                self.page_arrived(which, &ticket, page, span_start, note)
            }
            Err(ScopedFailure::Failure(failure))
                if self.lost_on_the_old_link(&ticket, &failure) =>
            {
                // Nothing to show: the reconnect already started a recheck,
                // and the tail may ask again on the new link.
                if which == Which::Head {
                    self.head = None;
                    if std::mem::take(&mut self.recheck) {
                        self.head = Some(Walk::first(true, None));
                    }
                }
                (Applied::default(), None)
            }
            Err(ScopedFailure::Failure(failure)) => self.page_failed(which, after.clone(), failure),
            Err(ScopedFailure::Inconsistent) => (self.page_inconsistent(which), None),
        }
    }

    /// Whether a request went unanswered because the link it went over
    /// closed before the last reconnect.
    fn lost_on_the_old_link(&self, ticket: &Ticket, failure: &Failure) -> bool {
        matches!(failure, Failure::Transport(_)) && ticket.generation < self.relinked_at
    }

    fn page_arrived(
        &mut self,
        which: Which,
        ticket: &Ticket,
        page: ScopedListPage,
        span_start: Option<Boundary>,
        note: &mut dyn FnMut(&Execution),
    ) -> (Applied, Option<PageCompletion>) {
        self.skipped += page.skipped;
        // The recheck goes on until it has passed the last row held when
        // its page arrives: a row at or after that row in the service's
        // order.
        let passed = match self.rows.last() {
            None => true,
            Some(last) => {
                let boundary = order(&last.row);
                page.rows.iter().any(|row| order(row) <= boundary)
            }
        };
        let terminal_fleet_page = self.computers == Computers::All && page.next.is_none();
        let left = span_start.map_or_else(Vec::new, |start| {
            self.departures(start, &page, ticket.generation)
        });
        let mut applied = self.merge(
            Answer {
                generation: ticket.generation,
                epoch: ticket.epoch,
                rows: page.rows,
                retired: page.retired,
                left,
                page: true,
                terminal_fleet_page,
                asked: Vec::new(),
                totals: page.totals,
                coverage: page.coverage,
            },
            note,
        );
        let Some(walk) = self.walk_mut(which) else {
            return (applied, None);
        };
        let next = match page.next {
            Some(next)
                if walk
                    .refused
                    .as_ref()
                    .is_some_and(|(token, _)| *token == next.cursor.token) =>
            {
                // A fresh walk was given the cursor the service refused:
                // it is not sent, and the refusal stands.
                let refusal = walk.refused.take().map(|(_, failure)| failure);
                if which == Which::Tail {
                    self.tail = None;
                } else {
                    self.head = None;
                }
                if let Some(refusal) = refusal {
                    applied.changed |= self.stop(refusal).changed;
                }
                return (applied, None);
            }
            Some(next) => {
                if walk.seen.insert(next.cursor.token.clone()) {
                    Some(next)
                } else {
                    log_line!(
                        "runs: a list walk was given a cursor it had followed already; it ends"
                    );
                    None
                }
            }
            None => None,
        };
        let ended = next.is_none();
        walk.step = next.map_or(Step::Ended, Step::After);
        if which == Which::Head && (passed || ended) {
            self.recheck_done();
            return (applied, Some(PageCompletion::HeadReadable));
        }
        (applied, None)
    }

    fn departures(
        &self,
        start: Boundary,
        page: &ScopedListPage,
        generation: u64,
    ) -> Vec<ExecutionKey> {
        // A nonterminal page covers through its last row, inclusive.
        let end = if page.next.is_some() {
            page.rows.last().map(order)
        } else {
            None
        };
        // Remember pointer sources before the merge can clear pointers for
        // excluded computers. Clearing the wait doesn't imply departure.
        let protected: HashSet<_> = page
            .rows
            .iter()
            .map(|row| &row.key)
            .chain(page.retired.iter().map(|retirement| &retirement.key))
            .chain(self.pointers.iter().map(|pointer| &pointer.from))
            .collect();
        self.rows
            .iter()
            .filter(|held| {
                held.set_by < generation
                    && start.precedes(&held.row)
                    && end.is_none_or(|end| order(&held.row) >= end)
                    && !protected.contains(&held.row.key)
            })
            .map(|held| held.row.key.clone())
            .collect()
    }

    /// The recheck has passed the last row held. If the tail has no more
    /// pages, or none to give, the recheck's cursor carries on at the end;
    /// otherwise the tail keeps its own. A recheck queued meanwhile starts.
    fn recheck_done(&mut self) {
        let Some(head) = self.head.take() else {
            return;
        };
        if !self.tail.as_ref().is_some_and(Walk::live) {
            self.tail = Some(head);
        }
        if std::mem::take(&mut self.recheck) {
            self.recheck_from_the_top();
        }
    }

    fn page_inconsistent(&mut self, which: Which) -> Applied {
        if self.computers == Computers::All && self.walk_mut(which).is_some_and(|w| w.may_restart) {
            // A fresh walk may get the same token with consistent coverage.
            self.tail = None;
            self.head = Some(Walk::first(false, None));
            return Applied::default();
        }
        self.stop(Failure::Unreadable("inconsistent computer coverage".into()))
    }

    fn page_failed(
        &mut self,
        which: Which,
        after: Option<String>,
        failure: Failure,
    ) -> (Applied, Option<PageCompletion>) {
        let may_restart = self.walk_mut(which).is_some_and(|walk| walk.may_restart);
        let invalid = matches!(
            &failure,
            Failure::Refused {
                code: Refusal::InvalidRequest,
                ..
            }
        );
        if let (true, true, Some(token)) = (invalid, may_restart, after.clone()) {
            // A cursor the service no longer takes. The contract gives a
            // stale cursor no code of its own, so this continuation, sent
            // verbatim with its walk's own query and page size, may be one:
            // reading starts again from a fresh first page, once for this
            // line of walks, keeping every row shown. A recheck already
            // under way serves as that fresh walk.
            log_line!("runs: a list cursor was refused; reading from the first page again");
            let refused = Some((token, failure));
            match which {
                Which::Tail => self.tail = None,
                Which::Head => self.head = None,
            }
            match &mut self.head {
                Some(head) => {
                    head.may_restart = false;
                    head.refused = refused;
                }
                None => self.head = Some(Walk::first(false, refused)),
            }
            return (Applied::default(), None);
        }
        if let Failure::Transport(_) = failure {
            log_line!("runs: a list page went unanswered: {}", reason(&failure));
            match which {
                // The next notice, reconnect or Try again reads from the top.
                Which::Head => {
                    self.head = None;
                    if std::mem::take(&mut self.recheck) {
                        self.head = Some(Walk::first(true, None));
                    }
                }
                Which::Tail => {
                    if let Some(tail) = &mut self.tail {
                        tail.paused = true;
                    }
                }
            }
            let completion = match which {
                Which::Head => PageCompletion::HeadUnanswered,
                Which::Tail => PageCompletion::TailUnanswered,
            };
            return (self.fail(failure), Some(completion));
        }
        if which == Which::Tail {
            self.tail = None;
        }
        (self.stop(failure), None)
    }

    /// Applies a rows read. A reply for another visit or scope changes
    /// nothing, and neither does a failure that is over: one on the link
    /// before the last reconnect, one of a read asked before the last Try
    /// again, or an unanswered read whose every row a later read has
    /// answered since.
    #[cfg(test)]
    pub fn apply_rows(&mut self, ticket: Ticket, reply: Result<RowsReply, Failure>) -> Applied {
        self.apply_rows_with(ticket, reply, &mut |_| {})
    }

    /// A visible-row refresh reports changes to the same observer as a page.
    pub fn apply_rows_with(
        &mut self,
        ticket: Ticket,
        reply: Result<RowsReply, Failure>,
        note: &mut dyn FnMut(&Execution),
    ) -> Applied {
        if self.computers != Computers::This {
            return Applied::default();
        }
        let Asked::Rows(asked) = &ticket.asked else {
            return Applied::default();
        };
        if !self.answers(&ticket) {
            return Applied::default();
        }
        let generation = ticket.generation;
        self.finish_rows(generation);
        match reply {
            Ok(reply) => {
                self.skipped += reply.skipped;
                self.merge(
                    Answer {
                        generation,
                        epoch: ticket.epoch,
                        rows: reply.rows,
                        retired: reply.retired,
                        left: reply.left,
                        page: false,
                        terminal_fleet_page: false,
                        asked: asked.clone(),
                        totals: reply.totals,
                        coverage: None,
                    },
                    note,
                )
            }
            Err(failure)
                if generation < self.retried_at || self.lost_on_the_old_link(&ticket, &failure) =>
            {
                Applied::default()
            }
            Err(failure @ Failure::Transport(_)) => {
                if asked.iter().all(|key| self.answered_since(key, generation)) {
                    return Applied::default();
                }
                log_line!("runs: a refresh went unanswered: {}", reason(&failure));
                self.fail(failure)
            }
            Err(failure) => self.stop(failure),
        }
    }

    /// Applies a local visible-row refresh. All listings refresh by page.
    pub fn apply_scoped_rows(
        &mut self,
        ticket: Ticket,
        reply: Result<RowsReply, Failure>,
        note: &mut dyn FnMut(&Execution),
    ) -> Applied {
        if !self.pending_rows.contains_key(&ticket.generation) {
            return Applied::default();
        }
        self.apply_rows_with(ticket, reply, note)
    }

    /// Whether a reply to a request later than `generation` has set or
    /// removed `key`, or nothing waits for it any more.
    fn answered_since(&self, key: &ExecutionKey, generation: u64) -> bool {
        match self.index(key) {
            Some(index) => self.rows[index].set_by > generation,
            None => {
                self.gone.get(key).is_some_and(|gone| *gone > generation)
                    || !self.pointers.iter().any(|pointer| pointer.to == *key)
            }
        }
    }

    /// Shows a failure, keeping every row.
    fn fail(&mut self, failure: Failure) -> Applied {
        let changed = self.failure.as_ref() != Some(&failure);
        self.failure = Some(failure);
        self.failed_now();
        Applied {
            changed,
            open: None,
        }
    }

    /// Stops every read until Try again or a new visit, keeping every row.
    fn stop(&mut self, failure: Failure) -> Applied {
        if !self.stopped {
            log_line!("runs: reads stopped: {}", reason(&failure));
        }
        self.stopped = true;
        self.head = None;
        if self.computers == Computers::All {
            self.tail = None;
        }
        self.recheck = false;
        self.fail(failure)
    }

    fn index(&self, key: &ExecutionKey) -> Option<usize> {
        self.rows.iter().position(|held| held.row.key == *key)
    }

    /// Whether a reply to request `generation` may change `key`: only when
    /// no reply to a later request set or removed it.
    fn newer(&self, key: &ExecutionKey, generation: u64) -> bool {
        match self.index(key) {
            Some(index) => self.rows[index].set_by < generation,
            None => self.gone.get(key).is_none_or(|gone| *gone < generation),
        }
    }

    /// Where a new row goes in the service's fixed order: before the first
    /// held row that comes after it. The rows held are always in that
    /// order, since each was placed by it and a key's place never changes.
    fn position(&self, row: &Execution) -> usize {
        let place = order(row);
        self.rows
            .iter()
            .position(|held| order(&held.row) < place)
            .unwrap_or(self.rows.len())
    }
}

mod merge;

#[cfg(test)]
mod departure_tests {
    use super::*;
    use crate::wire::runs::v2::{Filter, Range, Status};
    use serde_json::{Value, json};

    const LOCAL: &str = "00000000000000000000000000000001";
    const PEER: &str = "00000000000000000000000000000002";
    const SAMPLE: &[u8] = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/usage-runs-v2/list-first-page.json"
    ));

    fn key(computer: &str, run_id: &str) -> ExecutionKey {
        ExecutionKey {
            computer: computer.into(),
            id: ExecutionId::Run(RunHandle::Broca {
                run_id: run_id.into(),
            }),
        }
    }

    fn row(key: &ExecutionKey, start: i64) -> Value {
        let frame: Value = serde_json::from_slice(SAMPLE).unwrap();
        let mut row = frame["result"]["rows"][1].clone();
        row["key"] = json!(key);
        row["sort_start_ms"] = json!(start);
        row
    }

    // Synthetic fleet page using the recorded shape of a local Runs reply.
    fn page(rows: &[Value], retired: &[Value], next: Option<&str>) -> Value {
        let mut frame: Value = serde_json::from_slice(SAMPLE).unwrap();
        let result = &mut frame["result"];
        result["rows"] = json!(rows);
        result["retired"] = json!(retired);
        result["next"] = json!(next);
        result["computers"] = json!([
            {"computer": LOCAL, "name": null, "included": true, "revision": 9},
            {"computer": PEER, "name": null, "included": true, "revision": 8},
        ]);
        frame
    }

    fn issue(listing: &mut Listing) -> (Ticket, ScopedListRequest) {
        match listing.next_scoped_read() {
            Some(ScopedRead::Page(ticket, request)) => (ticket, request),
            other => panic!("expected a fleet page, not {other:?}"),
        }
    }

    fn answer(listing: &mut Listing, read: (Ticket, ScopedListRequest), frame: Value) -> Applied {
        let reply = ScopedListPage::decode(&serde_json::to_vec(&frame).unwrap(), &read.1).unwrap();
        listing.apply_scoped_page(read.0, Ok(reply), &mut |_| {})
    }

    fn give(listing: &mut Listing, frame: Value) -> Applied {
        let read = issue(listing);
        answer(listing, read, frame)
    }

    fn holding(rows: &[Value]) -> Listing {
        let scope = Scope {
            connection: 1,
            query: Query {
                range: Range {
                    from_ms: 0,
                    to_ms: 250,
                },
                filter: Filter {
                    status: vec![Status::Succeeded],
                    ..Filter::default()
                },
                include_unmanaged: false,
            },
        };
        let mut listing = Listing::new_scoped(scope, Computers::All);
        give(&mut listing, page(rows, &[], None));
        assert_eq!(listing.len(), rows.len());
        listing
    }

    #[test]
    fn scoped_all_infers_departures_only_inside_the_accepted_span() {
        let top = key(LOCAL, "synthetic-top");
        let omitted = key(PEER, "synthetic-omitted");
        let neighbour = key(LOCAL, "synthetic-neighbour");
        let later = key(PEER, "synthetic-later");
        let top_row = row(&top, 120);
        let neighbour_row = row(&neighbour, 100);
        let mut listing = holding(&[
            top_row.clone(),
            row(&omitted, 110),
            neighbour_row.clone(),
            row(&later, 90),
        ]);
        assert!(listing.select(Some(omitted.clone())));
        assert!(listing.set_anchor(Some(omitted.clone())));
        assert!(listing.open(Some(omitted.clone())));
        assert!(listing.notice());
        give(&mut listing, page(&[top_row], &[], Some("synthetic-top")));
        assert!(listing.row(&omitted).is_some());

        let read = issue(&mut listing);
        let generation = read.0.generation;
        let applied = answer(
            &mut listing,
            read,
            page(&[neighbour_row], &[], Some("synthetic-middle")),
        );
        assert_eq!(
            applied,
            Applied {
                changed: true,
                open: Some(Subject::Lost)
            }
        );
        assert_eq!(listing.gone.get(&omitted), Some(&generation));
        assert!(listing.row(&omitted).is_none());
        assert!(listing.row(&top).is_some(), "before the span");
        assert!(listing.row(&later).is_some(), "after the span");
        assert_eq!(listing.selected(), Some(&neighbour));
        assert_eq!(listing.anchor(), Some(&neighbour));
        assert_eq!(listing.opened(), None);

        give(&mut listing, page(&[], &[], None));
        assert!(
            listing.row(&later).is_none(),
            "a terminal page covers to the end"
        );
        assert!(
            listing.row(&neighbour).is_some(),
            "the previous boundary is exclusive"
        );
    }

    #[test]
    fn scoped_all_omission_cannot_remove_a_row_set_at_or_after_issuance() {
        let equal = key(LOCAL, "synthetic-equal");
        let newer = key(PEER, "synthetic-newer");
        let mut listing = holding(&[row(&equal, 100), row(&newer, 90)]);
        assert!(listing.notice());
        let read = issue(&mut listing);
        listing.rows[0].set_by = read.0.generation;
        listing.rows[1].set_by = read.0.generation + 1;

        answer(&mut listing, read, page(&[], &[], None));
        assert!(listing.row(&equal).is_some());
        assert!(listing.row(&newer).is_some());
        assert!(listing.gone.is_empty());
    }

    #[test]
    fn scoped_all_selection_after_issuance_delays_removal_until_a_later_omission() {
        let omitted = key(PEER, "synthetic-selected");
        let mut listing = holding(&[row(&omitted, 100)]);
        assert!(listing.notice());
        let read = issue(&mut listing);
        assert!(listing.select(Some(omitted.clone())));
        assert!(listing.open(Some(omitted.clone())));
        let applied = answer(&mut listing, read, page(&[], &[], None));
        assert_eq!(applied.open, None);
        assert!(listing.row(&omitted).is_some());
        assert_eq!(listing.selected(), Some(&omitted));
        assert!(!listing.gone.contains_key(&omitted));

        assert!(listing.notice());
        let read = issue(&mut listing);
        let generation = read.0.generation;
        let applied = answer(&mut listing, read, page(&[], &[], None));
        assert_eq!(applied.open, Some(Subject::Lost));
        assert!(listing.row(&omitted).is_none());
        assert_eq!(listing.selected(), None);
        assert_eq!(listing.gone.get(&omitted), Some(&generation));
    }

    #[test]
    fn scoped_all_omission_does_not_remove_pending_or_new_retirement_sources() {
        let pending = key(LOCAL, "synthetic-pending");
        let retiring = key(LOCAL, "synthetic-retiring");
        let target = key(PEER, "synthetic-target");
        let other_target = key(PEER, "synthetic-other-target");
        let mut listing = holding(&[row(&pending, 120), row(&retiring, 110)]);
        assert!(listing.notice());
        give(
            &mut listing,
            page(
                &[row(&key(LOCAL, "synthetic-high-boundary"), 130)],
                &[json!({"key": pending, "replaced_by": target})],
                Some("synthetic-high"),
            ),
        );
        give(
            &mut listing,
            page(
                &[row(&key(LOCAL, "synthetic-low-boundary"), 100)],
                &[json!({"key": retiring, "replaced_by": other_target})],
                Some("synthetic-low"),
            ),
        );
        assert!(listing.row(&pending).is_some());
        assert!(listing.row(&retiring).is_some());
        assert!(listing.gone.is_empty());
        assert_eq!(listing.pointers.len(), 2);

        listing.in_sight(0..listing.len());
        let read = issue(&mut listing);
        let generation = read.0.generation;
        answer(&mut listing, read, page(&[], &[], None));
        assert!(listing.pointers.is_empty());
        assert_eq!(listing.gone.get(&pending), Some(&generation));
        assert_eq!(listing.gone.get(&retiring), Some(&generation));
    }

    #[test]
    fn scoped_all_omission_spares_a_pointer_source_when_its_target_drops_out() {
        let source = key(LOCAL, "synthetic-source");
        let target = key(PEER, "synthetic-target");
        let boundary = row(&key(LOCAL, "synthetic-boundary"), 100);
        let mut listing = holding(&[row(&source, 110)]);
        assert!(listing.open(Some(source.clone())));
        assert!(listing.notice());
        give(
            &mut listing,
            page(
                std::slice::from_ref(&boundary),
                &[json!({"key": source, "replaced_by": target})],
                Some("synthetic-waiting"),
            ),
        );
        assert_eq!(listing.pointers.len(), 1);

        // A fresh head covers the source's position while clearing its pointer.
        assert!(listing.notice());
        let mut dropped = page(&[boundary], &[], None);
        dropped["result"]["computers"][1] = json!({
            "computer": PEER, "name": null, "included": false, "reason": "busy",
        });
        let applied = give(&mut listing, dropped);
        assert_eq!(applied.open, None);
        assert!(listing.pointers.is_empty());
        assert!(listing.row(&source).is_some());
        assert_eq!(listing.opened(), Some(&source));
        assert!(listing.gone.is_empty());
    }

    #[test]
    fn scoped_all_skipped_entries_block_departures_until_a_clean_recheck() {
        for skipped_retirement in [false, true] {
            let high = key(LOCAL, "synthetic-high");
            let low = key(PEER, "synthetic-low");
            let mut listing = holding(&[row(&high, 120), row(&low, 90)]);
            assert!(listing.open(Some(high.clone())));
            assert!(listing.notice());
            let mut rows = vec![row(&key(LOCAL, "synthetic-boundary"), 110)];
            let mut retirements = Vec::new();
            if skipped_retirement {
                retirements.push(Value::Null);
            } else {
                rows.push(Value::Null);
            }
            let applied = give(
                &mut listing,
                page(&rows, &retirements, Some("synthetic-skipped")),
            );
            assert_eq!(applied.open, None);
            assert!(listing.row(&high).is_some());
            assert!(listing.row(&low).is_some());
            assert_eq!(listing.skipped, 1);
            assert!(listing.incomplete());

            let applied = give(&mut listing, page(&[], &[], None));
            assert_eq!(applied.open, None);
            assert!(listing.row(&high).is_some());
            assert!(listing.row(&low).is_some());
            assert!(listing.gone.is_empty());

            assert!(listing.notice());
            let read = issue(&mut listing);
            let generation = read.0.generation;
            let applied = answer(&mut listing, read, page(&[], &[], None));
            assert_eq!(applied.open, Some(Subject::Lost));
            assert!(listing.is_empty());
            assert_eq!(listing.gone.get(&high), Some(&generation));
            assert_eq!(listing.gone.get(&low), Some(&generation));
            assert!(
                listing.incomplete(),
                "the earlier skipped entry is still counted"
            );
        }
    }

    #[test]
    fn scoped_all_ambiguous_boundaries_suppress_departures_even_after_the_handoff() {
        for invalid in ["empty", "within-page", "across-pages", "repeated-boundary"] {
            let held = key(PEER, "synthetic-held");
            let mut listing = holding(&[row(&held, 100)]);
            assert!(listing.open(Some(held.clone())));
            assert!(listing.notice());
            let before = row(&key(LOCAL, "synthetic-before"), 120);
            let middle = row(&key(LOCAL, "synthetic-middle"), 110);
            let later = row(&key(LOCAL, "synthetic-later"), 90);
            let invalid_rows = match invalid {
                "empty" => vec![],
                "within-page" => vec![middle.clone(), before],
                "across-pages" | "repeated-boundary" => {
                    give(
                        &mut listing,
                        page(
                            std::slice::from_ref(&middle),
                            &[],
                            Some("synthetic-previous"),
                        ),
                    );
                    vec![if invalid == "across-pages" {
                        before
                    } else {
                        middle
                    }]
                }
                _ => unreachable!(),
            };
            let applied = give(
                &mut listing,
                page(&invalid_rows, &[], Some("synthetic-ambiguous")),
            );
            assert_eq!(applied.open, None, "{invalid}");
            assert!(listing.row(&held).is_some(), "{invalid}");

            let applied = give(&mut listing, page(&[later], &[], Some("synthetic-handoff")));
            assert_eq!(applied.open, None, "{invalid}");
            assert!(listing.head.is_none(), "{invalid}: head handed off");
            assert!(matches!(
                listing.tail.as_ref().unwrap().boundary,
                Boundary::Lost
            ));

            listing.in_sight(0..listing.len());
            let applied = give(&mut listing, page(&[], &[], None));
            assert_eq!(applied.open, None, "{invalid}");
            assert!(listing.row(&held).is_some(), "{invalid}");
            assert!(listing.gone.is_empty(), "{invalid}");
            assert!(!listing.incomplete(), "{invalid}");

            assert!(listing.notice());
            let applied = give(&mut listing, page(&[], &[], None));
            assert_eq!(applied.open, Some(Subject::Lost), "{invalid}");
            assert!(listing.row(&held).is_none(), "{invalid}");
        }
    }
}

#[cfg(test)]
mod membership_tests {
    use super::*;
    use crate::wire::runs::v2::{Filter, Range};
    use serde_json::{Value, json};

    #[test]
    fn scoped_all_records_membership_eviction_at_the_page_generation() {
        const LOCAL: &str = "00000000000000000000000000000001";
        const PEER: &str = "00000000000000000000000000000002";
        let scope = Scope {
            connection: 1,
            query: Query {
                range: Range {
                    from_ms: 0,
                    to_ms: 250,
                },
                filter: Filter::default(),
                include_unmanaged: false,
            },
        };
        let mut listing = Listing::new_scoped(scope, Computers::All);
        // Use the recorded row shape to build a synthetic fleet page.
        let sample = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/usage-runs-v2/list-first-page.json"
        ));
        let mut frame: Value = serde_json::from_slice(sample).unwrap();
        frame["result"]["rows"][1]["key"]["computer"] = json!(PEER);
        frame["result"]["computers"] = json!([
            {"computer": LOCAL, "name": null, "included": true, "revision": 9},
            {"computer": PEER, "name": null, "included": true, "revision": 8},
        ]);
        frame["result"]["retired"] = json!([]);
        frame["result"]["next"] = json!("synthetic-dropout");
        let Some(ScopedRead::Page(ticket, request)) = listing.next_scoped_read() else {
            panic!("expected a fleet page");
        };
        let reply = ScopedListPage::decode(&serde_json::to_vec(&frame).unwrap(), &request);
        assert!(
            listing
                .apply_scoped_page(ticket, reply, &mut |_| {})
                .changed
        );
        let local = listing
            .rows()
            .find(|row| row.key.computer == LOCAL)
            .unwrap()
            .key
            .clone();
        let peer = listing
            .rows()
            .find(|row| row.key.computer == PEER)
            .unwrap()
            .key
            .clone();
        listing.in_sight(0..listing.len());

        // Even a salvaged page with no reliable row boundary knows which
        // computers it includes. Its membership is enough to evict the peer.
        frame["result"]["rows"] = json!([null]);
        frame["result"]["next"] = Value::Null;
        frame["result"]["computers"][1] = json!({
            "computer": PEER, "name": null, "included": false, "reason": "busy",
        });
        let Some(ScopedRead::Page(ticket, request)) = listing.next_scoped_read() else {
            panic!("expected the fleet continuation");
        };
        let generation = ticket.generation;
        let reply = ScopedListPage::decode(&serde_json::to_vec(&frame).unwrap(), &request);
        assert!(
            listing
                .apply_scoped_page(ticket, reply, &mut |_| {})
                .changed
        );
        assert!(listing.incomplete());
        assert_eq!(listing.gone.get(&peer), Some(&generation));
        assert!(!listing.gone.contains_key(&local));
        assert!(listing.row(&local).is_some());
        assert!(listing.row(&peer).is_none());
    }
}
