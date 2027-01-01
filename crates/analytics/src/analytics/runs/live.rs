//! What the Runs tab reads, for every window that shows it at once.
//!
//! Each window keeps its own Runs: the filters and the unmanaged choice it
//! applied, its list with the selection and the rows it drew, and which
//! groups of calls outside any execution it opened. Two windows never share
//! a list or a read, even with the same query; only the Spending Tracker's
//! watch is shared, one for the connection while any window reads.
//!
//! A window reads while it shows the Runs tab with dates the reads take. It
//! stops when it hides the tab or the pane, closes, or its dates grow past
//! [`MAX_SPAN_MS`]: then every reply still on its way is ignored. Another
//! range, filter or unmanaged choice starts a new list, so no reply for the
//! old query is ever taken for the new one. An entry from Explore that
//! carries a choice Runs can't filter by reads nothing until the person
//! clears or applies filters.
//!
//! Nothing here talks to the daemon: [`Live::reads`] and [`Live::detail_reads`]
//! say what to send. Each answer comes back with the window it was sent for.

use std::collections::HashMap;
use std::hash::Hash;
use std::ops::Range as Rows;
use std::time::{Duration, Instant};

use chrono::{DateTime, TimeZone};

use super::super::{Analytics, Span, coverage, range::midnight};
use super::filters::Seen;
use super::transfer::{self, Blocked, Origin, Transfer};
use crate::computer_labels::Machines;
use crate::wire::analytics::computers::Computers;
use crate::wire::runs::v2::{
    Applied, Detail, DetailPages, DetailRequest, DetailTicket, Execution, ExecutionKey, Failure,
    Filter, ListPage, Listing, MAX_SPAN_MS, Query, Range, Read, RowsReply, Scope, ScopedDetail,
    ScopedDetailRequest, ScopedFailure, ScopedListPage, ScopedRead, Subject, Ticket,
};

const REFRESH_INTERVAL: Duration = Duration::from_secs(5 * 60);
const UNANSWERED_INTERVAL: Duration = Duration::from_secs(30);

/// Said in place of the list when the dates are longer than the reads take.
pub const TOO_LONG: &str = "Runs can show up to 744 hours at a time. Choose a shorter period.";

/// Said in place of the list until its first read answers.
pub const READING: &str = "Reading runs\u{2026}";

/// Said in place of the list in a window with no daemon to read from.
pub const UNLINKED: &str = "Runs appear once the app reaches CortexKit.";

/// Said in place of the list when its first read failed.
pub const READ_FAILED: &str = "Couldn\u{2019}t read runs.";

/// Said over a list whose refresh failed: the rows shown are the last read.
pub const UPDATE_FAILED: &str = "Couldn\u{2019}t update these runs.";

/// The control that reads again after a failure.
pub const TRY_AGAIN: &str = "Try again";

/// A date the clock cannot represent is not necessarily a long period.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeError {
    Unavailable,
    TooLong,
}

/// The span's whole days in `now`'s time zone, from the first day's
/// midnight to the midnight after the last, as the Runs reads take them.
/// A span ending today still ends at tonight's midnight, so the query stays
/// the same as the clock moves through the day. Longer than 31 days of 24
/// hours, as a month that crosses a clock change can be, it is refused
/// here and never sent. So is a span whose first midnight or the day after
/// its last can't be named, at the far ends of the calendar: no other time
/// stands in for either end.
pub fn range<Tz: TimeZone>(span: Span, now: DateTime<Tz>) -> Result<Range, RangeError> {
    let dates = span.dates(now.date_naive());
    let zone = now.timezone();
    let from_ms = midnight(&zone, dates.first).ok_or(RangeError::Unavailable)?;
    let to_ms = dates
        .last
        .succ_opt()
        .and_then(|day| midnight(&zone, day))
        .ok_or(RangeError::Unavailable)?;
    match to_ms.checked_sub(from_ms) {
        Some(1..=MAX_SPAN_MS) => Ok(Range { from_ms, to_ms }),
        Some(span) if span > MAX_SPAN_MS => Err(RangeError::TooLong),
        _ => Err(RangeError::Unavailable),
    }
}

/// What a window shows of Runs now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sight {
    /// Not the Runs tab, or not in sight at all.
    Hidden,
    /// The Runs tab, over these dates, or dates the reads don't take.
    Shown(Result<Range, RangeError>),
}

/// A consumer's identity and the epoch of its current daemon attachment.
/// A new epoch on the same consumer is not a new listing scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Link {
    pub connection: u64,
    pub epoch: u64,
}

/// A visit belongs to the consumer. Only an attached consumer can read.
enum Consumer {
    Attached(Link),
    Disconnected(u64),
}

/// What a queued reply must still match, checked against the window and
/// connection at apply time, not what the last poll saw.
pub struct Receipt<'a> {
    pub analytics: &'a Analytics,
    pub sight: Sight,
    pub link: Option<Link>,
    pub sent: Link,
}

/// A group of calls outside any execution, which opens and closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// Earlier calls without run data.
    Earlier,
    /// Unmanaged usage.
    Unmanaged,
}

/// The Explore figure a Show runs opened Runs on, with the dates Runs read
/// then. Once the dates change, Runs no longer compares with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Compared {
    pub origin: Origin,
    pub range: Option<Range>,
}

/// What a window's history keeps of its Runs, which Back and Forward put
/// back: the filters applied, the unmanaged choice, and what the last entry
/// from Explore left.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    pub filter: Filter,
    pub include_unmanaged: bool,
    /// The Explore choice an entry couldn't carry, which stops every read.
    pub blocked: Option<Blocked>,
    pub compared: Option<Compared>,
}

/// One window's Runs.
#[derive(Clone, Debug, Default)]
pub struct Window {
    /// The filters applied. Only applying a filter, an entry from Explore
    /// or a step back or forward changes them.
    filter: Filter,
    /// Whether usage no runner held is listed by app. Off until the person
    /// turns it on, or a Show runs that covers it.
    include_unmanaged: bool,
    blocked: Option<Blocked>,
    compared: Option<Compared>,
    /// What the rows read over `seen_range` named, under any filter.
    seen: Seen,
    seen_range: Option<Range>,
    /// The list, kept while the window hides so it can show again at once.
    listing: Option<Listing>,
    /// The previous list, used only for drawing while its replacement is read.
    drawn: Option<(Listing, Kept, bool)>,
    wait: crate::analytics::display::Wait,
    scope_visit: Option<ListVisit>,
    /// All computers are chosen, but they couldn't be listed, so the list is
    /// of this one's runs. All are asked for again at the next visit or
    /// connection, not while the person reads this list.
    alone: bool,
    link: Option<Link>,
    /// Only a visible All listing gets a deadline between walks from the top.
    refresh_at: Option<Instant>,
    /// Calls belong to one opening, not to the underlying session or the
    /// row the cursor happens to be on when the reply arrives.
    detail: Option<DetailPages>,
    /// The window shows Runs over readable dates. A brief disconnect
    /// suspends its reads without ending the visit or closing its detail.
    visiting: bool,
    earlier_open: bool,
    unmanaged_open: bool,
}

impl Window {
    fn reading(&self) -> bool {
        self.visiting && self.link.is_some()
    }

    pub fn filter(&self) -> &Filter {
        &self.filter
    }

    pub fn include_unmanaged(&self) -> bool {
        self.include_unmanaged
    }

    /// The Explore choice the last entry couldn't carry, while it stands.
    pub fn blocked(&self) -> Option<Blocked> {
        self.blocked
    }

    /// What the rows read over the dates shown named, under any filter.
    pub fn seen(&self) -> &Seen {
        &self.seen
    }

    /// The note below the table, while the totals can't be shown to be the
    /// Explore figure a Show runs opened them from.
    pub fn note(&self) -> Option<&'static str> {
        let listing = self.listing();
        transfer::note(
            self.compared.map(|compared| compared.origin),
            &self.filter,
            self.include_unmanaged,
            listing.and_then(Listing::totals),
            usize::from(listing.is_some_and(Listing::incomplete)),
        )
    }

    pub fn drawn_note(&self) -> Option<&'static str> {
        let Some((listing, kept, _)) = &self.drawn else {
            return self.note();
        };
        transfer::note(
            kept.compared.map(|compared| compared.origin),
            &kept.filter,
            kept.include_unmanaged,
            listing.totals(),
            usize::from(listing.incomplete()),
        )
    }

    pub fn kept(&self) -> Kept {
        Kept {
            filter: self.filter.clone(),
            include_unmanaged: self.include_unmanaged,
            blocked: self.blocked,
            compared: self.compared,
        }
    }

    /// Puts back what a window's history kept. A list being read starts
    /// over under the new query at once, so no reply for the old one is
    /// taken; a blocked entry stops reading. Returns whether anything
    /// changed.
    pub fn restore(&mut self, kept: Kept) -> bool {
        let (changed, query) = self.set(kept);
        if query {
            self.requery();
        }
        changed
    }

    /// Takes `kept` as the window's own. Returns whether anything changed,
    /// and whether the query did.
    fn set(&mut self, kept: Kept) -> (bool, bool) {
        if self.kept() == kept {
            return (false, false);
        }
        let query = self.filter != kept.filter
            || self.include_unmanaged != kept.include_unmanaged
            || self.blocked != kept.blocked;
        if query && kept.blocked.is_none() {
            self.keep_drawn();
        }
        self.filter = kept.filter;
        self.include_unmanaged = kept.include_unmanaged;
        self.blocked = kept.blocked;
        self.compared = kept.compared;
        (true, query)
    }

    /// Applies the filters the person chose. From then on Runs is ordinary
    /// browsing: no comparison with Explore, and nothing blocked. Applying
    /// begins a new visit even with the same filters, so no reply asked
    /// before it is taken.
    pub fn apply(&mut self, filter: Filter) -> bool {
        self.set(Kept {
            filter,
            include_unmanaged: self.include_unmanaged,
            blocked: None,
            compared: None,
        });
        self.requery();
        true
    }

    /// Drops every filter, opening the whole range, as Clear filters does.
    pub fn clear_filters(&mut self) -> bool {
        self.apply(Filter::default())
    }

    /// Enters Runs from Explore: the filters `entry` carries replace the
    /// window's own, never merging with them. An Explore choice Runs can't
    /// filter by blocks every read instead, with nothing filtered and no
    /// unmanaged usage. `compared` names the figure a Show runs came from.
    /// Like Apply, entering begins a new visit even with the same filters.
    pub fn enter(&mut self, entry: Result<Transfer, Blocked>, compared: Option<Compared>) -> bool {
        self.set(match entry {
            Ok(transfer) => Kept {
                filter: transfer.filter,
                include_unmanaged: transfer.include_unmanaged,
                blocked: None,
                compared,
            },
            Err(blocked) => Kept {
                filter: Filter::default(),
                include_unmanaged: false,
                blocked: Some(blocked),
                compared: None,
            },
        });
        self.requery();
        true
    }

    /// Begins a new visit of the list being read under the window's query
    /// at once; a blocked entry stops reading it.
    fn requery(&mut self) {
        self.refresh_at = None;
        self.close_detail();
        let visiting = self.visiting;
        let Some(listing) = self.listing.as_mut().filter(|_| visiting) else {
            return;
        };
        if self.blocked.is_some() {
            self.drawn = None;
            listing.leave();
            self.visiting = false;
            return;
        }
        let mut scope = listing.scope().clone();
        scope.query.filter = self.filter.clone();
        scope.query.include_unmanaged = self.include_unmanaged;
        listing.visit_scoped(scope, listing.computers());
    }

    /// The list, once the window has shown Runs over dates the reads take.
    pub fn listing(&self) -> Option<&Listing> {
        self.listing.as_ref()
    }

    pub fn drawn_listing(&self) -> Option<&Listing> {
        self.drawn
            .as_ref()
            .map(|(list, _, _)| list)
            .or(self.listing.as_ref())
    }

    pub fn holding_previous(&self) -> bool {
        self.drawn.is_some()
    }

    fn keep_drawn(&mut self) {
        if self.drawn.is_none()
            && let Some(listing) = &self.listing
            && listing.totals().is_some()
        {
            self.drawn = Some((listing.clone(), self.kept(), self.alone));
        }
    }

    pub fn waiting(&self) -> crate::analytics::Waiting {
        use crate::analytics::Waiting;
        if self.drawn.is_some() && self.wait.phase == Waiting::Ready {
            Waiting::Pending
        } else {
            self.wait.phase
        }
    }

    fn advance_display(&mut self, clock: Instant) -> bool {
        let settled = self
            .listing
            .as_ref()
            .is_some_and(|list| list.totals().is_some() || list.failure().is_some());
        let replaced = if settled || self.blocked.is_some() {
            self.drawn.take().is_some()
        } else {
            false
        };
        let refreshing = self.reading()
            && self
                .listing
                .as_ref()
                .is_some_and(|list| list.totals().is_some() && list.rechecking());
        self.wait.update(
            self.reading() && (self.drawn.is_some() || refreshing),
            clock,
        ) || replaced
    }

    pub fn detail(&self) -> Option<&DetailPages> {
        self.detail.as_ref()
    }

    /// The computers whose runs this window reads under the shared choice.
    fn computers(&self, chosen: Computers) -> Computers {
        if self.alone { Computers::This } else { chosen }
    }

    /// Which computers the list covers, where that needs saying.
    pub fn computers_line(&self, computers: &Machines<'_>) -> Option<coverage::Line> {
        if self
            .drawn
            .as_ref()
            .map_or(self.alone, |(_, _, alone)| *alone)
        {
            return Some(coverage::only_this());
        }
        coverage::line(self.drawn_listing()?.coverage()?, computers)
    }

    /// Windows share the computer selection. Another window can change it
    /// before the next poll replaces this list.
    pub fn shows_computers(&self, analytics: &Analytics) -> bool {
        self.scope_visit == Some(ListVisit::from(analytics))
            && self
                .listing()
                .is_some_and(|list| list.computers() == self.computers(analytics.computers()))
    }

    /// Only This computer can open a local transcript. A run listed under
    /// All computers can share its ID with a run on this computer.
    pub fn allows_local_transcript(&self) -> bool {
        self.reading()
            && self
                .listing()
                .is_some_and(|listing| listing.computers() == Computers::This)
            && self
                .detail()
                .is_none_or(|pages| pages.computers() == Computers::This)
    }

    /// The connection that can open the current detail's transcript. A
    /// redraw before the list catches up to another window's selection
    /// must not give an old detail a new action.
    pub fn local_transcript_link(&self, analytics: &Analytics) -> Option<Link> {
        if !self.shows_computers(analytics)
            || self.computers(analytics.computers()) != Computers::This
            || self.detail.is_none()
            || !self.allows_local_transcript()
        {
            return None;
        }
        self.link
    }

    /// Open only an execution the current visit still lists. Selecting it
    /// also gives the list a position to return to if the execution leaves.
    pub fn open_detail(&mut self, key: ExecutionKey) -> bool {
        if self.waiting().pending() {
            return false;
        }
        let Some(listing) = self.listing.as_mut().filter(|_| self.visiting) else {
            return false;
        };
        if !listing.open(Some(key.clone())) {
            return false;
        }
        listing.select(Some(key.clone()));
        self.detail = Some(DetailPages::new(listing, key));
        true
    }

    pub fn close_detail(&mut self) -> bool {
        if self.detail.take().is_none() {
            return false;
        }
        if let Some(listing) = &mut self.listing {
            listing.open(None);
        }
        true
    }

    pub fn expand_calls(&mut self, expanded: bool) -> bool {
        self.detail.as_mut().is_some_and(|pages| {
            if !expanded {
                pages.set_end_in_sight(false);
            }
            pages.set_expanded(expanded)
        })
    }

    pub fn calls_end_in_sight(&mut self, visible: bool) -> bool {
        self.detail
            .as_mut()
            .is_some_and(|pages| pages.expanded() && pages.set_end_in_sight(visible))
    }

    pub fn try_detail_again(&mut self) -> bool {
        self.detail.as_mut().is_some_and(DetailPages::try_again)
    }

    pub fn is_open(&self, group: Group) -> bool {
        match group {
            Group::Earlier => self.earlier_open,
            Group::Unmanaged => self.unmanaged_open,
        }
    }

    /// Opens or closes a group's lines.
    pub fn toggle(&mut self, group: Group) {
        if self.waiting().pending() {
            return;
        }
        let open = match group {
            Group::Earlier => &mut self.earlier_open,
            Group::Unmanaged => &mut self.unmanaged_open,
        };
        *open = !*open;
    }

    /// Lists unmanaged usage by app, or stops. A list being read starts
    /// over with the new choice: its rows and cursors belong to the old
    /// query. Like a filter, the choice ends any comparison with Explore.
    /// Returns whether anything changed.
    pub fn set_include_unmanaged(&mut self, include: bool) -> bool {
        if self.include_unmanaged == include {
            return false;
        }
        self.restore(Kept {
            include_unmanaged: include,
            compared: None,
            ..self.kept()
        })
    }

    /// Reads the list again after a failure, keeping the rows shown.
    pub fn try_again(&mut self) -> bool {
        let retrying = self.visiting && self.listing.as_mut().is_some_and(Listing::try_again);
        if retrying {
            self.refresh_at = None;
        }
        retrying
    }

    /// Selects the execution `by` rows after the selected one, or the first
    /// or last when none is selected. Only executions are selected: the
    /// lines for calls outside any execution are not rows of the list.
    pub fn step(&mut self, by: isize) -> bool {
        if self.waiting().pending() {
            return false;
        }
        let Some(listing) = self.listing.as_mut() else {
            return false;
        };
        let count = listing.len();
        if count == 0 {
            return false;
        }
        let at = listing
            .selected()
            .and_then(|key| listing.rows().position(|row| row.key == *key));
        let next = match at {
            Some(at) => at.saturating_add_signed(by).min(count - 1),
            None if by < 0 => count - 1,
            None => 0,
        };
        let key = listing.rows().nth(next).map(|row| row.key.clone());
        listing.select(key)
    }

    /// Selects one execution, as a press on its row does.
    pub fn select(&mut self, key: ExecutionKey) -> bool {
        if self.waiting().pending() {
            return false;
        }
        self.listing
            .as_mut()
            .is_some_and(|listing| listing.select(Some(key)))
    }

    /// Records the rows the window drew. Returns whether a read may now be
    /// due.
    pub fn in_sight(&mut self, rows: Rows<usize>) -> bool {
        if self.drawn.is_some() {
            return false;
        }
        self.listing
            .as_mut()
            .is_some_and(|listing| listing.in_sight(rows))
    }

    /// Forget the view when the scope or credit choice no longer matches
    /// the first page, even if an intervening scope switch was never drawn.
    fn sync_scope_visit(&mut self, visit: ListVisit) -> bool {
        if self
            .scope_visit
            .replace(visit)
            .is_none_or(|old| old == visit)
        {
            return false;
        }
        self.keep_drawn();
        self.listing = None;
        self.alone = false;
        self.detail = None;
        self.visiting = false;
        self.refresh_at = None;
        self.compared = None;
        self.seen = Seen::default();
        self.seen_range = None;
        true
    }

    /// Begins reading `scope`, or stops reading when there is none.
    fn sync(
        &mut self,
        scope: Option<Scope>,
        computers: Computers,
        shared_credit_history: bool,
    ) -> bool {
        let Some(scope) = scope else {
            if !self.visiting {
                return false;
            }
            self.close_detail();
            self.visiting = false;
            self.refresh_at = None;
            if let Some(listing) = &mut self.listing {
                listing.leave();
            }
            return true;
        };
        let current = self
            .listing
            .as_ref()
            .is_some_and(|listing| *listing.scope() == scope && listing.computers() == computers);
        if self.visiting && current {
            return false;
        }
        if !current {
            self.keep_drawn();
        }
        self.close_detail();
        self.refresh_at = None;
        match &mut self.listing {
            Some(listing) => {
                listing.visit_with_credit_history(scope, computers, shared_credit_history)
            }
            None => {
                self.listing = Some(Listing::new_with_credit_history(
                    scope,
                    computers,
                    shared_credit_history,
                ))
            }
        }
        self.visiting = true;
        true
    }

    fn attached(&mut self, changed_epoch: bool) {
        if self.reading()
            && let Some(listing) = &mut self.listing
        {
            self.refresh_at = None;
            if changed_epoch {
                listing.retire_local_link();
                if let Some(pages) = self.detail.as_mut().filter(|pages| pages.reading()) {
                    pages.refresh();
                }
            }
            listing.reconnected();
        }
    }

    fn notice(&mut self) {
        if self.reading()
            && let Some(listing) = &mut self.listing
        {
            self.refresh_at = None;
            listing.notice();
        }
    }

    fn matches_receipt(&self, receipt: &Receipt<'_>) -> bool {
        self.visiting
            && self.link == receipt.link
            && receipt.link == Some(receipt.sent)
            && self.shows_computers(receipt.analytics)
    }

    fn shows_receipt_range(&self, receipt: &Receipt<'_>) -> bool {
        self.listing()
            .is_some_and(|listing| receipt.sight == Sight::Shown(Ok(listing.scope().query.range)))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ListVisit {
    scope: u64,
    credit: u64,
    shared_credit_history: bool,
}

impl From<&Analytics> for ListVisit {
    fn from(analytics: &Analytics) -> Self {
        Self {
            scope: analytics.scope_visit(),
            credit: analytics.shared_credit_visit,
            shared_credit_history: analytics.shared_credit_history(),
        }
    }
}

/// Every window's Runs, by the caller's window ids.
#[derive(Clone, Debug)]
pub struct Live<W> {
    windows: HashMap<W, Window>,
}

impl<W> Default for Live<W> {
    fn default() -> Self {
        Live {
            windows: HashMap::new(),
        }
    }
}

impl<W: Clone + Eq + Hash> Live<W> {
    pub fn window(&self, id: &W) -> Option<&Window> {
        self.windows.get(id)
    }

    /// A window's Runs, for a press in it. Made the first time it is asked
    /// for, so a choice made before the first read is kept.
    pub fn window_mut(&mut self, id: W) -> &mut Window {
        self.windows.entry(id).or_default()
    }

    /// The local compatibility path for consumers not using the shared computer choice.
    pub fn sync(&mut self, sights: Vec<(W, Sight)>, connection: Option<u64>) -> Vec<W> {
        self.sync_windows(
            sights,
            connection.map(|connection| {
                Consumer::Attached(Link {
                    connection,
                    epoch: 0,
                })
            }),
            Computers::This,
            ListVisit::default(),
        )
    }

    /// Brings every window's reading up to what it shows. `sights` names
    /// every open window: one left out has closed, and its Runs go with it,
    /// so a reply still on its way for it finds nothing to change.
    /// Returns the windows whose Runs changed, including cleared views.
    pub fn sync_scoped(
        &mut self,
        sights: Vec<(W, Sight)>,
        link: Option<Link>,
        analytics: &Analytics,
    ) -> Vec<W> {
        self.sync_windows(
            sights,
            link.map(Consumer::Attached),
            analytics.computers(),
            analytics.into(),
        )
    }

    /// The consumer still exists but its daemon link is down. Keep the
    /// same visible visit, not an old attachment that could take replies.
    /// If there is no consumer, use `sync_scoped` with `None` instead.
    pub fn sync_disconnected(
        &mut self,
        sights: Vec<(W, Sight)>,
        connection: u64,
        analytics: &Analytics,
    ) -> Vec<W> {
        self.sync_windows(
            sights,
            Some(Consumer::Disconnected(connection)),
            analytics.computers(),
            analytics.into(),
        )
    }

    fn sync_windows(
        &mut self,
        sights: Vec<(W, Sight)>,
        consumer: Option<Consumer>,
        computers: Computers,
        scope_visit: ListVisit,
    ) -> Vec<W> {
        let (connection, link) = match consumer {
            Some(Consumer::Attached(link)) => (Some(link.connection), Some(link)),
            Some(Consumer::Disconnected(id)) => (Some(id), None),
            None => (None, None),
        };
        self.windows
            .retain(|id, _| sights.iter().any(|(open, _)| open == id));
        let mut changed = Vec::new();
        for (id, sight) in sights {
            let shown = match sight {
                Sight::Shown(range) => Some(range.ok()),
                Sight::Hidden => None,
            };
            let range = shown.flatten();
            if range.is_none() && !self.windows.contains_key(&id) {
                continue;
            }
            let window = self.windows.entry(id.clone()).or_default();
            let scope_moved = window.sync_scope_visit(scope_visit);
            let old_link = std::mem::replace(&mut window.link, link);
            if !window.visiting || (link.is_some() && link != old_link) {
                window.alone = false;
            }
            // Other dates end the comparison with the Explore figure.
            let compared = window.compared;
            let dates_moved =
                shown.is_some_and(|shown| compared.is_some_and(|compared| compared.range != shown));
            if dates_moved {
                window.compared = None;
            }
            if range.is_some() && window.seen_range != range {
                window.seen = Seen::default();
                window.seen_range = range;
            }
            // A blocked entry reads nothing at all.
            let range = range.filter(|_| window.blocked.is_none());
            let scope = range.zip(connection).map(|(range, connection)| Scope {
                connection,
                query: Query {
                    range,
                    filter: window.filter.clone(),
                    include_unmanaged: window.include_unmanaged,
                },
            });
            let visit_moved = window.sync(
                scope,
                window.computers(computers),
                scope_visit.shared_credit_history,
            );
            if link.is_none() {
                window.refresh_at = None;
            } else if !visit_moved && link != old_link {
                // Resume the same visit whether or not a poll saw the
                // disconnect. A different consumer already started a new
                // visit through the scope above.
                window.attached(true);
            }
            let detail_link_changed =
                window.detail.is_some() && old_link.is_some() != link.is_some();
            if visit_moved || scope_moved || dates_moved || detail_link_changed {
                changed.push(id);
            }
        }
        changed
    }

    /// Whether the watch is wanted: some window reads its list.
    pub fn watch_wanted(&self) -> bool {
        self.watch_connection().is_some()
    }

    /// The connection the watch is wanted on: the one every window that
    /// reads its list reads over, or none when no window reads.
    pub fn watch_connection(&self) -> Option<u64> {
        self.windows
            .values()
            .filter(|window| window.reading())
            .find_map(|window| window.listing.as_ref())
            .map(|listing| listing.scope().connection)
    }

    /// Every read due now, each with the window it is for.
    pub fn reads(&mut self) -> Vec<(W, Read)> {
        self.list_reads(Listing::next_read)
    }

    /// Every read due in its window's computer scope. Rows reads are local.
    /// An expired deadline acts once, like a change notice from the watch.
    pub fn scoped_reads(&mut self, clock: Instant) -> Vec<(W, ScopedRead)> {
        for window in self.windows.values_mut() {
            if window.refresh_at.is_some_and(|at| at <= clock) {
                window.notice();
            }
        }
        self.list_reads(Listing::next_scoped_read)
    }

    /// The next timed poll, after synchronising windows and taking due reads.
    /// Replies wake the poll separately; there is no timer waiting for a reply.
    pub fn read_wait(&self, clock: Instant) -> Option<Duration> {
        self.windows
            .values()
            .filter_map(|window| window.refresh_at)
            .min()
            .map(|at| at.saturating_duration_since(clock))
    }

    pub fn advance_display(&mut self, clock: Instant) -> (Vec<W>, Option<Duration>) {
        let mut keys = Vec::new();
        let mut deadline = None;
        for (id, window) in &mut self.windows {
            if window.advance_display(clock) {
                keys.push(id.clone());
            }
            deadline = deadline.into_iter().chain(window.wait.wake(clock)).min();
        }
        (keys, deadline)
    }

    fn list_reads<R>(&mut self, next: impl Fn(&mut Listing) -> Option<R>) -> Vec<(W, R)> {
        let mut reads = Vec::new();
        for (id, window) in &mut self.windows {
            if !window.reading() {
                continue;
            }
            let Some(listing) = window.listing.as_mut() else {
                continue;
            };
            while let Some(read) = next(listing) {
                reads.push((id.clone(), read));
            }
            if listing.stopped() {
                window.refresh_at = None;
            }
        }
        reads
    }

    /// Only open details ask for calls. The list and the detail have
    /// independent cursors and can each be waiting for an answer.
    pub fn detail_reads(&mut self) -> Vec<(W, DetailTicket, DetailRequest)> {
        self.calls_reads(DetailPages::next_read)
    }

    pub fn scoped_detail_reads(&mut self) -> Vec<(W, DetailTicket, ScopedDetailRequest)> {
        self.calls_reads(DetailPages::next_scoped_read)
    }

    fn calls_reads<R>(
        &mut self,
        next: impl Fn(&mut DetailPages) -> Option<(DetailTicket, R)>,
    ) -> Vec<(W, DetailTicket, R)> {
        self.windows
            .iter_mut()
            .filter(|(_, window)| window.reading())
            .filter_map(|(id, window)| {
                let (ticket, request) = next(window.detail.as_mut()?)?;
                Some((id.clone(), ticket, request))
            })
            .collect()
    }

    pub fn apply_detail(
        &mut self,
        window: &W,
        ticket: DetailTicket,
        reply: Result<Detail, Failure>,
    ) -> bool {
        self.windows
            .get_mut(window)
            .is_some_and(|window| window.took_detail(|pages| pages.apply(ticket, reply)))
    }

    pub fn apply_scoped_detail(
        &mut self,
        window: &W,
        receipt: &Receipt<'_>,
        ticket: DetailTicket,
        reply: Result<ScopedDetail, Failure>,
    ) -> bool {
        let Some(window) = self.receiving(window, receipt) else {
            return false;
        };
        if !window.shows_receipt_range(receipt) {
            if let Some(pages) = window
                .detail
                .as_mut()
                .filter(|pages| pages.awaiting(&ticket))
            {
                pages.refresh();
            }
            return false;
        }
        window.took_detail(|pages| pages.apply_scoped(ticket, reply))
    }

    /// The watch sent a notice: every list being read checks again.
    pub fn notice(&mut self) {
        for window in self.windows.values_mut() {
            window.notice();
        }
    }

    /// The watch attached, at first or after it was down: every row held
    /// may be stale, so every list being read checks again.
    pub fn attached(&mut self) {
        for window in self.windows.values_mut() {
            window.attached(false);
        }
    }

    /// Applies a page read for `window`. Returns whether what the window
    /// shows changed; a reply for a window that closed changes nothing.
    pub fn apply_page(
        &mut self,
        window: &W,
        ticket: Ticket,
        reply: Result<ListPage, Failure>,
    ) -> bool {
        self.windows.get_mut(window).is_some_and(|window| {
            window.took(|listing, note| listing.apply_page_with(ticket, reply, note))
        })
    }

    /// Apply only after checking the actual sight, scope and link of the
    /// window. The ticket identifies the particular page the list is waiting for.
    pub fn apply_scoped_page(
        &mut self,
        window: &W,
        receipt: &Receipt<'_>,
        ticket: Ticket,
        reply: Result<ScopedListPage, ScopedFailure>,
        clock: Instant,
    ) -> bool {
        let Some(window) = self.receiving_list(window, receipt, &ticket) else {
            return false;
        };
        if window.stands_alone(&reply) {
            // The next sync visits this computer's list in place of that one.
            window.alone = true;
            return false;
        }
        let mut refresh_at = window.refresh_at;
        let changed = window.took(|listing, note| {
            let (applied, completion) = listing.apply_scoped_page_observed(ticket, reply, note);
            if listing.computers() == Computers::All {
                if listing.stopped() || listing.rechecking() {
                    // A queued or restarted walk sets its own deadline.
                    refresh_at = None;
                } else if let Some(completion) = completion {
                    let delay = if completion.unanswered() {
                        UNANSWERED_INTERVAL
                    } else {
                        REFRESH_INTERVAL
                    };
                    let at = clock + delay;
                    refresh_at = if completion.is_head() {
                        Some(at)
                    } else {
                        refresh_at.map(|due| due.min(at))
                    };
                }
            }
            applied
        });
        window.refresh_at = refresh_at;
        changed
    }

    /// Applies a rows read for `window`, as [`Self::apply_page`] does.
    pub fn apply_rows(
        &mut self,
        window: &W,
        ticket: Ticket,
        reply: Result<RowsReply, Failure>,
    ) -> bool {
        self.windows.get_mut(window).is_some_and(|window| {
            window.took(|listing, note| listing.apply_rows_with(ticket, reply, note))
        })
    }

    pub fn apply_scoped_rows(
        &mut self,
        window: &W,
        receipt: &Receipt<'_>,
        ticket: Ticket,
        reply: Result<RowsReply, Failure>,
    ) -> bool {
        self.receiving_list(window, receipt, &ticket)
            .is_some_and(|window| {
                window.took(|listing, note| listing.apply_scoped_rows(ticket, reply, note))
            })
    }

    fn receiving_list(
        &mut self,
        id: &W,
        receipt: &Receipt<'_>,
        ticket: &Ticket,
    ) -> Option<&mut Window> {
        let window = self.receiving(id, receipt)?;
        if !window.shows_receipt_range(receipt) {
            if let Some(listing) = &mut window.listing {
                listing.discard(ticket);
            }
            return None;
        }
        Some(window)
    }

    fn receiving(&mut self, id: &W, receipt: &Receipt<'_>) -> Option<&mut Window> {
        self.windows
            .get_mut(id)
            .filter(|window| window.matches_receipt(receipt))
    }
}

impl Window {
    /// Whether this computer's runs are the best there is after `reply`: the
    /// others couldn't be listed, and nothing of them has been read before.
    fn stands_alone(&self, reply: &Result<ScopedListPage, ScopedFailure>) -> bool {
        matches!(reply, Err(ScopedFailure::Failure(reason)) if coverage::runs_unlisted(reason))
            && self.listing().is_some_and(|listing| {
                listing.computers() == Computers::All && listing.totals().is_none()
            })
    }

    fn took_detail(&mut self, apply: impl FnOnce(&mut DetailPages) -> bool) -> bool {
        let Some(pages) = self.detail.as_mut().filter(|_| self.visiting) else {
            return false;
        };
        if !apply(pages) {
            return false;
        }
        if pages.lost() {
            if let Some(listing) = &mut self.listing {
                listing.detail_missing();
            }
            self.close_detail();
        } else {
            // A longer list may push its end off screen. Let the next draw
            // of these calls say whether another page is in sight.
            pages.set_end_in_sight(false);
        }
        true
    }

    /// A notice can refresh a single row after many pages have loaded.
    /// Collect its choices at the point the list accepts it, not by walking
    /// those pages again or by trusting a reply the list can still reject.
    fn took(
        &mut self,
        apply: impl FnOnce(&mut Listing, &mut dyn FnMut(&Execution)) -> Applied,
    ) -> bool {
        let Some(listing) = self.listing.as_mut() else {
            return false;
        };
        let current = self.seen_range == Some(listing.scope().query.range);
        let applied = apply(listing, &mut |row| {
            if current {
                self.seen.add([row]);
            }
        });
        // Only the list's merge can distinguish a replacement from the
        // cursor moving to the next surviving row.
        if let (Some(pages), Some(subject)) = (&mut self.detail, applied.open) {
            match subject {
                Subject::Changed => {
                    pages.refresh();
                }
                Subject::Replaced(key) => pages.follow(key),
                Subject::Lost => self.detail = None,
            }
            return true;
        }
        if applied.changed && (listing.totals().is_some() || listing.failure().is_some()) {
            self.drawn = None;
        }
        applied.changed
    }
}

#[cfg(test)]
mod scoped_tests {
    use super::*;
    use crate::analytics::spend::Metric;
    use crate::wire::runs::v2::{ExecutionId, Refusal, RunHandle, ScopedListRequest};
    use serde_json::{Value, json};

    const WALK: &str = "runs-interleaved-two-page-walk-with-tie";
    const DROPOUT: &str = "runs-peer-fails-second-page";
    const FLEET: &str = include_str!("../../../../../fixtures/analytics-fleet-v1/cases.json");
    const FLEET_NEXT: &str =
        include_str!("../../../../../fixtures/analytics-fleet-v1.1/cases.json");
    const LOCAL_FIRST: &[u8] =
        include_bytes!("../../../../../fixtures/usage-runs-v2/list-first-page.json");
    const LOCAL_TAIL: &[u8] =
        include_bytes!("../../../../../fixtures/usage-runs-v2/list-next-page-retired.json");
    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const RANGE: Range = Range {
        from_ms: 0,
        to_ms: 3_600_000,
    };
    const SHOWN: Sight = Sight::Shown(Ok(RANGE));
    const LINK: Link = Link {
        connection: 7,
        epoch: 40,
    };
    const NEW_LINK: Link = Link { epoch: 41, ..LINK };

    fn fleet() -> Analytics {
        let mut analytics = Analytics::this_computer();
        analytics.set_computers(Computers::All);
        analytics
    }

    fn exchange(pack: &str, name: &str) -> Vec<Value> {
        let pack: Value = serde_json::from_str(pack).unwrap();
        pack["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["name"] == name)
            .unwrap()["exchanges"]
            .as_array()
            .unwrap()
            .clone()
    }

    fn body(frame: &Value) -> Vec<u8> {
        serde_json::to_vec(&frame["reply"]).unwrap()
    }

    fn current(analytics: &Analytics) -> Receipt<'_> {
        Receipt {
            analytics,
            sight: SHOWN,
            link: Some(LINK),
            sent: LINK,
        }
    }

    fn showing(analytics: &Analytics) -> Live<u8> {
        let mut live = Live::default();
        assert_eq!(
            live.sync_scoped(vec![(1, SHOWN)], Some(LINK), analytics),
            [1]
        );
        live
    }

    fn listing(live: &Live<u8>) -> &Listing {
        live.window(&1).unwrap().listing().unwrap()
    }

    fn page(read: ScopedRead) -> (Ticket, ScopedListRequest) {
        let ScopedRead::Page(ticket, request) = read else {
            panic!("expected a page")
        };
        (ticket, request)
    }

    fn clock() -> Instant {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        *START.get_or_init(Instant::now)
    }

    fn one(live: &mut Live<u8>) -> (Ticket, ScopedListRequest) {
        one_at(live, clock())
    }

    fn one_at(live: &mut Live<u8>, at: Instant) -> (Ticket, ScopedListRequest) {
        let [(1, read)]: [_; 1] = live.scoped_reads(at).try_into().unwrap() else {
            panic!("expected a read for the first window")
        };
        page(read)
    }

    fn answer(
        live: &mut Live<u8>,
        id: u8,
        receipt: &Receipt<'_>,
        (ticket, request): (Ticket, ScopedListRequest),
        bytes: &[u8],
    ) -> bool {
        answer_at(live, id, receipt, (ticket, request), bytes, clock())
    }

    fn answer_at(
        live: &mut Live<u8>,
        id: u8,
        receipt: &Receipt<'_>,
        (ticket, request): (Ticket, ScopedListRequest),
        bytes: &[u8],
        at: Instant,
    ) -> bool {
        live.apply_scoped_page(
            &id,
            receipt,
            ticket,
            ScopedListPage::decode(bytes, &request),
            at,
        )
    }

    fn key(computer: &str, run_id: &str) -> ExecutionKey {
        ExecutionKey {
            computer: computer.into(),
            id: ExecutionId::Run(RunHandle::Broca {
                run_id: run_id.into(),
            }),
        }
    }

    fn seconds(value: u64) -> Duration {
        Duration::from_secs(value)
    }

    fn due_top(live: &mut Live<u8>, due: Instant) -> (Ticket, ScopedListRequest) {
        let tick = Duration::from_nanos(1);
        assert_eq!(live.read_wait(due - tick), Some(tick));
        assert!(live.scoped_reads(due - tick).is_empty());
        assert_eq!(live.read_wait(due), Some(Duration::ZERO));
        let read = one_at(live, due);
        assert!(read.1.params().unwrap().get("after").is_none());
        assert_eq!(live.read_wait(due), None);
        assert!(live.scoped_reads(due).is_empty());
        read
    }

    fn transport() -> ScopedFailure {
        ScopedFailure::Failure(Failure::Transport("no answer".into()))
    }

    #[test]
    fn all_refresh_waits_for_the_bounded_head_and_accepts_partial_coverage() {
        let analytics = fleet();
        let receipt = current(&analytics);
        let mut live = showing(&analytics);
        let full = exchange(FLEET, WALK);
        let dropout = exchange(FLEET_NEXT, DROPOUT);
        let first = one(&mut live);
        let landed = clock() + seconds(10);
        assert_eq!(live.read_wait(landed), None);
        assert!(answer_at(
            &mut live,
            1,
            &receipt,
            first,
            &body(&full[0]),
            landed
        ));
        assert_eq!(live.read_wait(landed), Some(seconds(300)));

        live.window_mut(1).in_sight(0..2);
        assert!(live.scoped_reads(landed).is_empty());
        live.window_mut(1).in_sight(0..3);
        let tail = one_at(&mut live, landed + seconds(10));
        assert!(tail.1.params().unwrap().get("after").is_some());
        let later = landed + seconds(60);
        assert!(answer_at(
            &mut live,
            1,
            &receipt,
            tail,
            &body(&full[1]),
            later
        ));
        assert_eq!(listing(&live).len(), 6);
        assert_eq!(live.read_wait(later), Some(seconds(240)));

        let due = landed + seconds(300);
        let head = due_top(&mut live, due);
        let first_landed = due + seconds(10);
        answer_at(
            &mut live,
            1,
            &receipt,
            head,
            &body(&dropout[0]),
            first_landed,
        );
        assert_eq!(live.read_wait(first_landed), None);
        let next = one_at(&mut live, first_landed);
        assert!(next.1.params().unwrap().get("after").is_some());
        let last_landed = first_landed + seconds(301);
        assert_eq!(live.read_wait(last_landed), None);
        assert!(live.scoped_reads(last_landed).is_empty());
        assert!(answer_at(
            &mut live,
            1,
            &receipt,
            next,
            &body(&dropout[1]),
            last_landed
        ));
        assert_eq!(listing(&live).totals().unwrap().executions, 2);
        assert!(listing(&live).coverage().unwrap().partial());
        assert_eq!(live.read_wait(last_landed), Some(seconds(300)));
        due_top(&mut live, last_landed + seconds(300));
    }

    #[test]
    fn all_deadline_retires_an_outstanding_tail_once() {
        let analytics = fleet();
        let receipt = current(&analytics);
        let mut live = showing(&analytics);
        let full = exchange(FLEET, WALK);
        let first = one(&mut live);
        assert!(answer(&mut live, 1, &receipt, first, &body(&full[0])));
        live.window_mut(1).in_sight(0..3);
        let tail = one_at(&mut live, clock() + seconds(299));
        assert!(tail.1.params().unwrap().get("after").is_some());

        let due = clock() + seconds(300);
        let head = due_top(&mut live, due);
        let landed = due + seconds(10);
        answer_at(&mut live, 1, &receipt, head, &body(&full[0]), landed);
        assert!(!answer_at(
            &mut live,
            1,
            &receipt,
            tail.clone(),
            &body(&full[1]),
            landed
        ));
        assert!(!live.apply_scoped_page(&1, &receipt, tail.0, Err(transport()), landed));
        assert_eq!(
            listing(&live).len(),
            3,
            "the retired tail cannot append rows"
        );
        assert_eq!(listing(&live).totals().unwrap().cost[0].nanos, 144);
        assert!(listing(&live).failure().is_none());
        assert_eq!(live.read_wait(landed), Some(seconds(300)));
    }

    #[test]
    fn all_tail_transport_failure_shortens_but_cannot_extend_the_deadline() {
        for (elapsed, due_after) in [(100, 30), (280, 20)] {
            let analytics = fleet();
            let receipt = current(&analytics);
            let mut live = showing(&analytics);
            let first = one(&mut live);
            let full = exchange(FLEET, WALK);
            assert!(answer(&mut live, 1, &receipt, first, &body(&full[0])));
            live.window_mut(1).in_sight(0..3);
            let (tail, request) = one_at(&mut live, clock() + seconds(5));
            assert!(request.params().unwrap().get("after").is_some());
            let failed = clock() + seconds(elapsed);
            assert!(live.apply_scoped_page(&1, &receipt, tail, Err(transport()), failed));
            assert!(!listing(&live).stopped());
            assert_eq!(listing(&live).len(), 3);
            assert_eq!(live.read_wait(failed), Some(seconds(due_after)));
            due_top(&mut live, failed + seconds(due_after));
        }
    }

    #[test]
    fn all_transport_retry_is_measured_from_each_failure_even_if_the_error_is_unchanged() {
        let analytics = fleet();
        let receipt = current(&analytics);
        let mut live = showing(&analytics);
        let (head, _) = one(&mut live);
        let failed = clock() + seconds(10);
        assert!(live.apply_scoped_page(&1, &receipt, head, Err(transport()), failed));
        assert_eq!(live.read_wait(failed), Some(seconds(30)));
        let (retry, _) = due_top(&mut live, failed + seconds(30));
        let failed_again = failed + seconds(50);
        assert!(!live.apply_scoped_page(&1, &receipt, retry, Err(transport()), failed_again));
        assert_eq!(live.read_wait(failed_again), Some(seconds(30)));
        due_top(&mut live, failed_again + seconds(30));
    }

    #[test]
    fn all_notices_while_a_head_is_in_flight_coalesce_after_success_or_failure() {
        for failed in [false, true] {
            let analytics = fleet();
            let receipt = current(&analytics);
            let mut live = showing(&analytics);
            let full = exchange(FLEET, WALK);
            let first = one(&mut live);
            assert!(answer(&mut live, 1, &receipt, first, &body(&full[0])));
            live.notice();
            assert_eq!(live.read_wait(clock()), None);
            let head = one_at(&mut live, clock() + seconds(5));
            for elapsed in [10, 299, 300, 330] {
                live.notice();
                let at = clock() + seconds(elapsed);
                assert_eq!(live.read_wait(at), None);
                assert!(live.scoped_reads(at).is_empty());
            }
            let landed = clock() + seconds(400);
            if failed {
                assert!(live.apply_scoped_page(&1, &receipt, head.0, Err(transport()), landed));
            } else {
                answer_at(&mut live, 1, &receipt, head, &body(&full[0]), landed);
            }
            assert_eq!(live.read_wait(landed), None);
            let queued = one_at(&mut live, landed);
            assert!(queued.1.params().unwrap().get("after").is_none());
            assert!(live.scoped_reads(landed).is_empty());
            let later = landed + seconds(31);
            answer_at(&mut live, 1, &receipt, queued, &body(&full[0]), later);
            assert!(listing(&live).failure().is_none());
            assert_eq!(live.read_wait(later), Some(seconds(300)));
            assert!(live.scoped_reads(later).is_empty());
        }
    }

    #[test]
    fn all_detail_does_not_move_the_list_deadline() {
        let analytics = fleet();
        let receipt = current(&analytics);
        let mut live = showing(&analytics);
        let full = exchange(FLEET, WALK);
        let first = one(&mut live);
        assert!(answer(&mut live, 1, &receipt, first, &body(&full[0])));
        live.window_mut(1).in_sight(0..3);
        let tail = one(&mut live);
        assert!(answer(&mut live, 1, &receipt, tail, &body(&full[1])));
        assert!(live.window_mut(1).open_detail(key(B, "same-start")));
        let [(1, ticket, request)]: [_; 1] = live.scoped_detail_reads().try_into().unwrap() else {
            panic!("expected a scoped detail");
        };
        let reply = body(&exchange(FLEET, "runs-forwarded-detail")[0]);
        assert!(live.apply_scoped_detail(
            &1,
            &receipt,
            ticket,
            ScopedDetail::decode(&reply, &request)
        ));
        assert!(
            live.window(&1)
                .unwrap()
                .detail()
                .unwrap()
                .detail()
                .is_some()
        );
        due_top(&mut live, clock() + seconds(300));
    }

    #[test]
    fn all_stopped_tail_disarms_the_deadline_until_try_again() {
        let analytics = fleet();
        let receipt = current(&analytics);
        let mut live = showing(&analytics);
        let first = one(&mut live);
        assert!(answer(
            &mut live,
            1,
            &receipt,
            first,
            &body(&exchange(FLEET, WALK)[0])
        ));
        live.window_mut(1).in_sight(0..3);
        let tail = one(&mut live);
        assert!(tail.1.params().unwrap().get("after").is_some());
        let failure = Failure::Refused {
            code: Refusal::NotPermitted,
            message: "stopped".into(),
        };
        assert!(live.apply_scoped_page(
            &1,
            &receipt,
            tail.0,
            Err(ScopedFailure::Failure(failure.clone())),
            clock() + seconds(10),
        ));
        assert_eq!(listing(&live).failure(), Some(&failure));
        assert!(listing(&live).stopped());
        live.notice();
        live.attached();
        assert_eq!(live.read_wait(clock() + seconds(10)), None);
        assert!(live.scoped_reads(clock() + seconds(301)).is_empty());
        assert!(live.window_mut(1).try_again());
        assert!(
            one_at(&mut live, clock() + seconds(301))
                .1
                .params()
                .unwrap()
                .get("after")
                .is_none()
        );
    }

    #[test]
    fn all_deadlines_belong_to_visible_connected_windows() {
        let analytics = fleet();
        let receipt = current(&analytics);
        let mut live = Live::default();
        live.sync_scoped(vec![(1, SHOWN), (2, SHOWN)], Some(LINK), &analytics);
        let full = body(&exchange(FLEET, WALK)[0]);
        let reads = live.scoped_reads(clock());
        assert_eq!(reads.len(), 2);
        for (id, read) in reads {
            let landed = clock() + seconds(u64::from(id) * 10);
            assert!(answer_at(
                &mut live,
                id,
                &receipt,
                page(read),
                &full,
                landed
            ));
        }
        let now = clock() + seconds(20);
        assert_eq!(live.read_wait(now), Some(seconds(290)));
        live.sync_scoped(vec![(1, Sight::Hidden), (2, SHOWN)], Some(LINK), &analytics);
        assert_eq!(live.read_wait(now), Some(seconds(300)));
        assert!(live.scoped_reads(clock() + seconds(310)).is_empty());

        live.sync_scoped(vec![(1, Sight::Hidden)], Some(LINK), &analytics);
        assert!(live.window(&2).is_none());
        assert_eq!(live.read_wait(now), None);
        live.notice();
        assert!(live.scoped_reads(clock() + seconds(320)).is_empty());

        live.sync_scoped(vec![(1, SHOWN)], Some(LINK), &analytics);
        let returned = one_at(&mut live, clock() + seconds(320));
        assert!(returned.1.params().unwrap().get("after").is_none());
        let again = clock() + seconds(330);
        answer_at(&mut live, 1, &receipt, returned, &full, again);
        assert_eq!(live.read_wait(again), Some(seconds(300)));
        live.sync_scoped(vec![(1, SHOWN)], None, &analytics);
        assert_eq!(live.read_wait(again), None);
        live.attached();
        assert!(live.scoped_reads(again + seconds(300)).is_empty());
    }

    #[test]
    fn all_reattachment_rechecks_in_the_same_visit_and_retires_the_wake() {
        let analytics = fleet();
        let receipt = current(&analytics);
        let mut live = showing(&analytics);
        let full = exchange(FLEET, WALK);
        let first = one(&mut live);
        assert!(answer(&mut live, 1, &receipt, first, &body(&full[0])));
        let visit = listing(&live).visit_number();
        let picked = key(A, "same-start");
        assert!(live.window_mut(1).open_detail(picked.clone()));
        live.window_mut(1).in_sight(0..3);
        let tail = one(&mut live);
        assert!(tail.1.params().unwrap().get("after").is_some());

        live.sync_scoped(vec![(1, SHOWN)], Some(NEW_LINK), &analytics);
        assert_eq!(listing(&live).visit_number(), visit);
        assert_eq!(listing(&live).selected(), Some(&picked));
        assert_eq!(live.window(&1).unwrap().detail().unwrap().key(), &picked);
        assert_eq!(live.read_wait(clock()), None);
        let head = one(&mut live);
        assert!(head.1.params().unwrap().get("after").is_none());
        let fresh = Receipt {
            link: Some(NEW_LINK),
            sent: NEW_LINK,
            ..receipt
        };
        assert!(!answer(
            &mut live,
            1,
            &Receipt {
                sent: LINK,
                ..fresh
            },
            tail,
            &body(&full[1])
        ));
        answer(&mut live, 1, &fresh, head, &body(&full[0]));
        assert_eq!(live.read_wait(clock()), Some(seconds(300)));
    }

    #[test]
    fn a_refused_cursor_restarts_once_without_a_timer_and_stays_stopped_if_repeated() {
        let analytics = fleet();
        let receipt = current(&analytics);
        let mut live = showing(&analytics);
        let first = one(&mut live);
        let bytes = body(&exchange(FLEET, WALK)[0]);
        assert!(answer(&mut live, 1, &receipt, first, &bytes));
        live.window_mut(1).in_sight(0..3);
        let (ticket, request) = one(&mut live);
        assert!(request.params().unwrap().get("after").is_some());
        let failed = clock() + seconds(299);
        let refusal = Failure::Refused {
            code: Refusal::InvalidRequest,
            message: "expired cursor".into(),
        };
        live.apply_scoped_page(
            &1,
            &receipt,
            ticket,
            Err(ScopedFailure::Failure(refusal.clone())),
            failed,
        );
        assert_eq!(live.read_wait(failed), None);
        let restart = one_at(&mut live, failed);
        assert!(restart.1.params().unwrap().get("after").is_none());
        let landed = failed + seconds(100);
        assert!(live.scoped_reads(landed).is_empty());
        answer_at(&mut live, 1, &receipt, restart, &bytes, landed);
        assert_eq!(listing(&live).failure(), Some(&refusal));
        assert!(listing(&live).stopped());
        assert_eq!(live.read_wait(landed), None);
        assert!(live.scoped_reads(landed + seconds(301)).is_empty());
        assert!(live.window_mut(1).try_again());
        let retry = one_at(&mut live, landed + seconds(301));
        assert!(retry.1.params().unwrap().get("after").is_none());
    }

    #[test]
    fn a_stale_failure_cannot_reschedule_the_replacement_after_a_hidden_reply() {
        let analytics = fleet();
        let receipt = current(&analytics);
        let mut live = showing(&analytics);
        let bytes = body(&exchange(FLEET, WALK)[0]);
        let first = one(&mut live);
        assert!(answer(&mut live, 1, &receipt, first, &bytes));
        let due = clock() + seconds(300);
        let old = due_top(&mut live, due);
        let hidden = Receipt {
            sight: Sight::Hidden,
            ..receipt
        };
        assert!(!answer_at(&mut live, 1, &hidden, old.clone(), &bytes, due));
        assert_eq!(live.read_wait(due), None);
        let fresh = one_at(&mut live, due);
        let landed = due + seconds(10);
        answer_at(&mut live, 1, &receipt, fresh, &bytes, landed);
        assert_eq!(live.read_wait(landed), Some(seconds(300)));
        assert!(!live.apply_scoped_page(
            &1,
            &receipt,
            old.0,
            Err(transport()),
            landed + seconds(1)
        ));
        assert!(listing(&live).failure().is_none());
        due_top(&mut live, landed + seconds(300));
    }

    fn unlisted() -> ScopedFailure {
        Failure::Refused {
            code: crate::wire::runs::v2::Refusal::Other("fleet_unavailable".into()),
            message: "no roster".into(),
        }
        .into()
    }

    /// All computers are what the place opens on. Where they can't be listed,
    /// this computer's runs are read in their place, once a visit.
    #[test]
    fn this_computers_runs_stand_in_while_the_others_cannot_be_listed() {
        let analytics = fleet();
        let receipt = current(&analytics);
        let mut live = showing(&analytics);
        let (ticket, request) = one(&mut live);
        assert_eq!(request.params().unwrap()["computers"], "fleet");
        assert!(!live.apply_scoped_page(&1, &receipt, ticket, Err(unlisted()), clock()));
        let shown = || vec![(1, SHOWN)];
        assert_eq!(live.sync_scoped(shown(), Some(LINK), &analytics), [1]);
        let local = one(&mut live);
        assert!(local.1.params().unwrap().get("computers").is_none());
        assert!(answer(&mut live, 1, &receipt, local, LOCAL_FIRST));
        let window = live.window(&1).unwrap();
        assert!(window.shows_computers(&analytics));
        assert!(!listing(&live).is_empty());
        assert_eq!(
            window.computers_line(&Machines::default()),
            Some(coverage::only_this())
        );
        assert!(live.sync_scoped(shown(), Some(LINK), &analytics).is_empty());

        // Coming back to Runs asks for all of them again.
        live.sync_scoped(vec![(1, Sight::Hidden)], Some(LINK), &analytics);
        live.sync_scoped(shown(), Some(LINK), &analytics);
        let (_, request) = one(&mut live);
        assert_eq!(request.params().unwrap()["computers"], "fleet");
        assert_eq!(
            live.window(&1)
                .unwrap()
                .computers_line(&Machines::default()),
            None
        );
    }

    #[test]
    fn this_keeps_notice_driven_reads_without_a_deadline() {
        let analytics = Analytics::this_computer();
        let receipt = current(&analytics);
        let mut live = showing(&analytics);
        let first = one(&mut live);
        assert!(answer(&mut live, 1, &receipt, first, LOCAL_FIRST));
        let later = clock() + seconds(600);
        assert_eq!(live.read_wait(later), None);
        assert!(live.scoped_reads(later).is_empty());
        live.notice();
        let (head, request) = one_at(&mut live, later);
        assert!(request.params().unwrap().get("after").is_none());
        assert!(live.apply_scoped_page(&1, &receipt, head, Err(transport()), later));
        assert_eq!(live.read_wait(later + seconds(30)), None);
        assert!(live.scoped_reads(later + seconds(30)).is_empty());
    }

    #[test]
    fn tied_fleet_rows_follow_sight_and_forwarded_detail_keeps_its_own_scope() {
        let analytics = fleet();
        let receipt = current(&analytics);
        let mut live = showing(&analytics);
        let exchanges = exchange(FLEET, WALK);
        let first = one(&mut live);
        assert_eq!(first.1.params().unwrap()["computers"], "fleet");
        assert!(answer(&mut live, 1, &receipt, first, &body(&exchanges[0])));
        assert!(live.scoped_reads(clock()).is_empty());
        assert!(live.window_mut(1).in_sight(0..2));
        assert!(
            live.scoped_reads(clock()).is_empty(),
            "the tail is out of sight"
        );
        assert!(live.window_mut(1).in_sight(1..3));
        let tail = one(&mut live);
        assert_eq!(
            tail.1.params().unwrap()["after"],
            exchanges[0]["reply"]["result"]["next"]
        );
        assert!(
            live.scoped_reads(clock()).is_empty(),
            "only one tail is in flight"
        );
        assert!(answer(&mut live, 1, &receipt, tail, &body(&exchanges[1])));
        assert_eq!(
            listing(&live)
                .rows()
                .map(|r| r.key.clone())
                .collect::<Vec<_>>(),
            [
                key(A, "local-first"),
                key(B, "peer-first"),
                key(A, "same-start"),
                key(B, "same-start"),
                key(A, "local-last"),
                key(B, "peer-last"),
            ]
        );
        assert_eq!(listing(&live).totals().unwrap().cost[0].nanos, 144);
        assert!(!listing(&live).coverage().unwrap().partial());
        let local = key(A, "same-start");
        let remote = key(B, "same-start");
        assert!(live.window_mut(1).open_detail(local));
        assert!(
            !live.window(&1).unwrap().allows_local_transcript(),
            "even the responder is from All"
        );
        let [(_, old, _)]: [_; 1] = live.scoped_detail_reads().try_into().unwrap();
        assert!(live.window_mut(1).open_detail(remote.clone()));
        assert!(
            live.detail_reads().is_empty(),
            "no legacy detail read for All"
        );
        let [(1, ticket, request)]: [_; 1] = live.scoped_detail_reads().try_into().unwrap() else {
            panic!("expected a scoped detail")
        };
        assert_eq!(request.params().unwrap()["computers"], "fleet");
        assert_eq!(request.params().unwrap()["from_ms"], RANGE.from_ms);
        assert_eq!(request.params().unwrap()["to_ms"], RANGE.to_ms);
        let forwarded = body(&exchange(FLEET, "runs-forwarded-detail")[0]);
        let detail = ScopedDetail::decode(&forwarded, &request).unwrap();
        assert!(!live.apply_scoped_detail(&1, &receipt, old, Ok(detail.clone())));
        assert!(live.apply_scoped_detail(&1, &receipt, ticket, Ok(detail.clone())));
        let pages = live.window(&1).unwrap().detail().unwrap();
        assert_eq!(pages.key(), &remote);
        assert_eq!(pages.detail().unwrap().items.len(), 1);
        assert_eq!(pages.coverage(), detail.coverage());
        assert!(pages.coverage().unwrap().includes(B));
        assert!(!live.window(&1).unwrap().allows_local_transcript());
        assert!(live.scoped_reads(clock()).is_empty());
    }

    #[test]
    fn a_delayed_tail_cannot_replace_the_current_walks_totals_or_coverage() {
        let analytics = fleet();
        let receipt = current(&analytics);
        let mut live = showing(&analytics);
        let full = exchange(FLEET, WALK);
        let dropout = exchange(FLEET_NEXT, DROPOUT);
        let first = one(&mut live);
        assert!(answer(&mut live, 1, &receipt, first, &body(&full[0])));
        live.window_mut(1).in_sight(0..3);
        let old_tail = one(&mut live);
        live.notice();
        assert!(!answer(
            &mut live,
            1,
            &receipt,
            old_tail.clone(),
            &body(&full[1])
        ));
        assert_eq!(listing(&live).totals().unwrap().executions, 6);
        assert!(!listing(&live).coverage().unwrap().partial());

        let head = one(&mut live);
        assert!(head.1.params().unwrap().get("after").is_none());
        assert!(answer(&mut live, 1, &receipt, head, &body(&dropout[0])));
        let next = one(&mut live);
        assert_eq!(
            next.1.params().unwrap()["after"],
            dropout[0]["reply"]["result"]["next"]
        );
        assert!(answer(&mut live, 1, &receipt, next, &body(&dropout[1])));
        assert!(!answer(&mut live, 1, &receipt, old_tail, &body(&full[1])));
        let list = listing(&live);
        assert_eq!(
            (
                list.totals().unwrap().executions,
                list.totals().unwrap().cost[0].nanos
            ),
            (2, 38)
        );
        assert!(list.coverage().unwrap().partial());
        assert!(!list.coverage().unwrap().includes(B));
        assert!(list.rows().all(|row| row.key.computer == A));
        assert!(live.scoped_reads(clock()).is_empty());
    }

    #[test]
    fn a_hidden_window_only_restores_a_listing_from_the_same_scope_visit() {
        let mut analytics = fleet();
        let mut live = showing(&analytics);
        let first = one(&mut live);
        let input = body(&exchange(FLEET, WALK)[0]);
        assert!(answer(&mut live, 1, &current(&analytics), first, &input));
        let picked = key(A, "same-start");
        let visit = listing(&live).visit_number();
        let window = live.window_mut(1);
        assert!(window.open_detail(picked.clone()));
        assert!(window.restore(Kept {
            compared: Some(Compared {
                origin: Origin {
                    metric: Metric::Deduced,
                    same_bounds: true
                },
                range: Some(RANGE),
            }),
            ..window.kept()
        }));
        assert!(window.seen().inspected > 0);
        assert_eq!(
            live.sync_scoped(vec![(1, Sight::Hidden)], Some(LINK), &analytics),
            [1]
        );
        assert!(!live.watch_wanted());
        assert!(live.scoped_reads(clock()).is_empty());
        assert_eq!(
            live.sync_scoped(vec![(1, SHOWN)], Some(LINK), &analytics),
            [1]
        );
        assert_ne!(listing(&live).visit_number(), visit);
        let restored = one(&mut live);
        assert!(restored.1.params().unwrap().get("after").is_none());
        assert_eq!(listing(&live).len(), 3);
        assert_eq!(listing(&live).selected(), Some(&picked));
        assert_eq!(listing(&live).totals().unwrap().executions, 6);
        assert!(listing(&live).coverage().is_some());
        assert!(live.window(&1).unwrap().kept().compared.is_some());

        assert_eq!(
            live.sync_scoped(vec![(1, Sight::Hidden)], Some(LINK), &analytics),
            [1]
        );
        assert!(analytics.set_computers(Computers::This));
        assert!(analytics.set_computers(Computers::All));
        assert_eq!(
            live.sync_scoped(vec![(1, SHOWN)], Some(LINK), &analytics),
            [1]
        );
        let assert_cleared = |live: &Live<u8>| {
            let list = listing(live);
            assert!(list.is_empty());
            assert!(list.totals().is_none());
            assert!(list.coverage().is_none());
            assert!(list.selected().is_none());
            let window = live.window(&1).unwrap();
            assert!(window.detail().is_none());
            assert!(window.kept().compared.is_none());
            assert_eq!(window.seen(), &Seen::default());
        };
        assert_cleared(&live);
        let receipt = current(&analytics);
        assert!(!answer(&mut live, 1, &receipt, restored, &input));
        let (ticket, request) = one(&mut live);
        assert!(request.params().unwrap().get("after").is_none());
        let failure = Failure::Transport("no answer on the new visit".into());
        assert!(live.apply_scoped_page(
            &1,
            &receipt,
            ticket,
            Err(ScopedFailure::Failure(failure.clone())),
            clock(),
        ));
        assert_cleared(&live);
        assert_eq!(listing(&live).failure(), Some(&failure));
        assert!(live.scoped_reads(clock()).is_empty());
    }

    #[test]
    fn window_queries_are_independent_and_receipts_use_the_current_window_state() {
        let mut analytics = fleet();
        let mut live = Live::default();
        live.window_mut(2).set_include_unmanaged(true);
        let both = || vec![(1, SHOWN), (2, SHOWN)];
        assert_eq!(live.sync_scoped(both(), Some(LINK), &analytics), [1, 2]);
        assert_eq!(live.watch_connection(), Some(LINK.connection));
        let mut reads = live.scoped_reads(clock());
        reads.sort_by_key(|(id, _)| *id);
        let [(1, first), (2, second)]: [_; 2] = reads.try_into().unwrap() else {
            panic!("one read per window")
        };
        let first = page(first);
        let second = page(second);
        assert_eq!(
            first.1.params().unwrap()["include_unmanaged"].as_bool(),
            Some(false)
        );
        assert_eq!(
            second.1.params().unwrap()["include_unmanaged"].as_bool(),
            Some(true)
        );
        let input = body(&exchange(FLEET, WALK)[0]);
        let next_day = Sight::Shown(Ok(Range {
            from_ms: 86_400_000,
            to_ms: 90_000_000,
        }));
        assert!(!answer(
            &mut live,
            1,
            &Receipt {
                sight: next_day,
                ..current(&analytics)
            },
            first.clone(),
            &input
        ));
        assert!(listing(&live).totals().is_none());

        let filter = Filter {
            project_id: vec![Some("only in this window".into())],
            ..Filter::default()
        };
        assert!(live.window_mut(1).apply(filter.clone()));
        assert!(!answer(&mut live, 1, &current(&analytics), first, &input));
        assert!(answer(&mut live, 2, &current(&analytics), second, &input));
        let fresh = one(&mut live);
        assert_eq!(fresh.1.params().unwrap()["where"], json!(filter));
        let second_visit = live.window(&2).unwrap().listing().unwrap().visit_number();
        assert_eq!(
            live.sync_scoped(vec![(1, next_day), (2, SHOWN)], Some(LINK), &analytics),
            [1]
        );
        assert!(!answer(
            &mut live,
            1,
            &Receipt {
                sight: next_day,
                ..current(&analytics)
            },
            fresh,
            &input
        ));
        let pending = one(&mut live);
        let params = pending.1.params().unwrap();
        assert_eq!(params["from_ms"], 86_400_000);
        assert_eq!(params["to_ms"], 90_000_000);
        assert_eq!(params["where"], json!(filter));
        let second = live.window(&2).unwrap().listing().unwrap();
        assert_eq!(second.visit_number(), second_visit);
        assert_eq!(second.len(), 3);

        assert!(analytics.set_computers(Computers::This));
        assert!(analytics.set_computers(Computers::All));
        let receipt = Receipt {
            sight: next_day,
            ..current(&analytics)
        };
        assert!(!answer(&mut live, 1, &receipt, pending, &input));
        assert!(listing(&live).failure().is_none());
        assert_eq!(
            live.sync_scoped(vec![(1, next_day), (2, SHOWN)], Some(LINK), &analytics),
            [1, 2]
        );
        assert!(live.window(&2).unwrap().listing().unwrap().is_empty());

        let (_, pending) = live
            .scoped_reads(clock())
            .into_iter()
            .find(|(id, _)| *id == 1)
            .unwrap();
        let pending = page(pending);
        let closed = Receipt {
            sight: Sight::Hidden,
            ..receipt
        };
        assert!(!answer(&mut live, 1, &closed, pending.clone(), &input));
        live.sync_scoped(vec![(2, SHOWN)], Some(LINK), &analytics);
        assert!(!answer(&mut live, 1, &closed, pending, &input));
        assert!(live.window(&1).is_none());
        assert_eq!(live.watch_connection(), Some(LINK.connection));
    }

    #[test]
    fn discarded_runs_page_is_due_after_a_calendar_round_trip_before_sync() {
        for analytics in [Analytics::this_computer(), fleet()] {
            let mut live = showing(&analytics);
            let first = one(&mut live);
            let input = match analytics.computers() {
                Computers::This => LOCAL_FIRST.to_vec(),
                Computers::All => body(&exchange(FLEET, WALK)[0]),
            };
            let tomorrow = Receipt {
                sight: Sight::Shown(Ok(Range {
                    from_ms: 86_400_000,
                    to_ms: 90_000_000,
                })),
                ..current(&analytics)
            };
            assert!(!answer(&mut live, 1, &tomorrow, first.clone(), &input));
            assert!(listing(&live).totals().is_none());
            live.sync_scoped(vec![(1, SHOWN)], Some(LINK), &analytics);
            let replacement = one(&mut live);
            assert!(replacement.1.params().unwrap().get("after").is_none());
            assert!(!answer(&mut live, 1, &current(&analytics), first, &input));
            assert!(live.scoped_reads(clock()).is_empty());
            assert!(answer(
                &mut live,
                1,
                &current(&analytics),
                replacement,
                &input
            ));
            assert!(listing(&live).totals().is_some());
        }
    }

    #[test]
    fn discarded_runs_detail_does_not_wait_forever_after_a_hidden_reply() {
        let analytics = fleet();
        let mut live = showing(&analytics);
        let first = one(&mut live);
        assert!(answer(
            &mut live,
            1,
            &current(&analytics),
            first,
            &body(&exchange(FLEET, WALK)[0])
        ));
        let picked = key(A, "same-start");
        assert!(live.window_mut(1).open_detail(picked.clone()));
        let [(_, old, _)]: [_; 1] = live.scoped_detail_reads().try_into().unwrap();
        let stale = Receipt {
            sight: Sight::Hidden,
            ..current(&analytics)
        };
        let failed = || Failure::Transport("old answer".into());
        assert!(!live.apply_scoped_detail(&1, &stale, old.clone(), Err(failed())));
        assert!(
            live.window(&1)
                .unwrap()
                .detail()
                .unwrap()
                .failure()
                .is_none()
        );
        live.sync_scoped(vec![(1, SHOWN)], Some(LINK), &analytics);
        let [(_, fresh, request)]: [_; 1] = live.scoped_detail_reads().try_into().unwrap();
        assert_eq!(request.params().unwrap()["key"], json!(picked));
        assert!(!live.apply_scoped_detail(&1, &current(&analytics), old, Err(failed())));
        assert!(live.scoped_detail_reads().is_empty());
        assert!(live.apply_scoped_detail(&1, &current(&analytics), fresh, Err(failed())));
        assert!(!live.window(&1).unwrap().detail().unwrap().reading());
    }

    #[test]
    fn a_discarded_tail_waits_for_sight_and_an_old_discard_cannot_release_its_replacement() {
        for analytics in [Analytics::this_computer(), fleet()] {
            let mut live = showing(&analytics);
            let receipt = current(&analytics);
            let hidden = Receipt {
                sight: Sight::Hidden,
                ..receipt
            };
            let (first, last) = match analytics.computers() {
                Computers::This => (LOCAL_FIRST.to_vec(), LOCAL_TAIL.to_vec()),
                Computers::All => {
                    let pages = exchange(FLEET, WALK);
                    (body(&pages[0]), body(&pages[1]))
                }
            };
            let head = one(&mut live);
            assert!(answer(&mut live, 1, &receipt, head, &first));
            let count = listing(&live).len();
            let totals = listing(&live).totals().cloned();
            let coverage = listing(&live).coverage().cloned();
            live.window_mut(1).in_sight(0..count);
            let old = one(&mut live);
            let after = old.1.params().unwrap()["after"].clone();
            assert!(!after.is_null());
            assert!(!answer(&mut live, 1, &hidden, old.clone(), &last));
            assert_eq!(listing(&live).len(), count);
            assert_eq!(listing(&live).totals(), totals.as_ref());
            assert_eq!(listing(&live).coverage(), coverage.as_ref());
            assert!(listing(&live).failure().is_none());

            live.sync_scoped(vec![(1, SHOWN)], Some(LINK), &analytics);
            live.window_mut(1).in_sight(0..count - 1);
            assert!(live.scoped_reads(clock()).is_empty());
            live.window_mut(1).in_sight(0..count);
            let new = one(&mut live);
            assert_eq!(new.1.params().unwrap()["after"], after);
            assert!(!answer(&mut live, 1, &hidden, old.clone(), &last));
            assert!(!answer(&mut live, 1, &receipt, old, &last));
            assert!(
                live.scoped_reads(clock()).is_empty(),
                "the replacement is still pending"
            );
            assert!(answer(&mut live, 1, &receipt, new, &last));
        }
    }

    #[test]
    fn discarded_local_rows_release_their_sight_and_replacement_demands() {
        let analytics = Analytics::this_computer();
        let mut live = showing(&analytics);
        let receipt = current(&analytics);
        let hidden = Receipt {
            sight: Sight::Hidden,
            ..receipt
        };
        let first = one(&mut live);
        assert!(answer(&mut live, 1, &receipt, first, LOCAL_FIRST));
        let picked = listing(&live).rows().next().unwrap().key.clone();
        live.window_mut(1).open_detail(picked.clone());
        live.window_mut(1).in_sight(0..2);
        let tail = one(&mut live);
        let mut retired: Value = serde_json::from_slice(LOCAL_TAIL).unwrap();
        let replacement: ExecutionKey =
            serde_json::from_value(retired["result"]["retired"][0]["replaced_by"].clone()).unwrap();
        let mut rows = retired.clone();
        rows["result"]["left"] = json!([]);
        let replacement_reply = || RowsReply::decode(&serde_json::to_vec(&rows).unwrap());
        retired["result"]["rows"] = json!([]);
        answer(
            &mut live,
            1,
            &receipt,
            tail,
            &serde_json::to_vec(&retired).unwrap(),
        );
        assert_eq!(listing(&live).selected(), Some(&picked));
        live.notice();
        let [(_, ScopedRead::Page(..)), (_, ScopedRead::Rows(old, asked))]: [_; 2] =
            live.scoped_reads(clock()).try_into().unwrap()
        else {
            panic!("expected a head and a rows read")
        };
        assert_eq!(asked.keys.len(), 3);
        assert!(asked.keys.contains(&replacement));
        assert!(asked.keys.contains(&picked));
        let totals = listing(&live).totals().cloned();
        assert!(!live.apply_scoped_rows(&1, &hidden, old.clone(), replacement_reply()));
        assert_eq!(listing(&live).totals(), totals.as_ref());
        assert_eq!(listing(&live).selected(), Some(&picked));
        assert!(listing(&live).failure().is_none());

        live.sync_scoped(vec![(1, SHOWN)], Some(LINK), &analytics);
        live.window_mut(1).in_sight(0..0);
        let [(_, ScopedRead::Rows(new, asked))]: [_; 1] =
            live.scoped_reads(clock()).try_into().unwrap()
        else {
            panic!("expected only the pointer demand")
        };
        assert_eq!(asked.keys.as_slice(), std::slice::from_ref(&replacement));
        assert!(!live.apply_scoped_rows(&1, &hidden, old.clone(), replacement_reply()));
        assert!(!live.apply_scoped_rows(&1, &receipt, old, replacement_reply()));
        assert!(live.scoped_reads(clock()).is_empty());
        live.window_mut(1).in_sight(0..2);
        let [(_, ScopedRead::Rows(_, visible))]: [_; 1] =
            live.scoped_reads(clock()).try_into().unwrap()
        else {
            panic!("expected the visible rows to need a refresh again")
        };
        assert!(visible.keys.contains(&picked));
        assert!(!visible.keys.contains(&replacement));
        assert!(live.apply_scoped_rows(&1, &receipt, new, replacement_reply()));
        assert_eq!(listing(&live).selected(), Some(&replacement));
        assert_eq!(
            live.window(&1).unwrap().detail().unwrap().key(),
            &replacement
        );
    }

    #[test]
    fn a_discard_cannot_release_a_newer_refresh_for_a_row_that_left_and_returned() {
        let analytics = Analytics::this_computer();
        let mut live = showing(&analytics);
        let receipt = current(&analytics);
        let first = one(&mut live);
        assert!(answer(&mut live, 1, &receipt, first, LOCAL_FIRST));
        let key = listing(&live).rows().last().unwrap().key.clone();
        live.window_mut(1).in_sight(1..2);
        live.notice();
        let [(_, head), (_, tail), (_, ScopedRead::Rows(..))]: [_; 3] =
            live.scoped_reads(clock()).try_into().unwrap()
        else {
            panic!("expected a head, tail and rows read")
        };
        live.notice();
        let [(_, ScopedRead::Rows(old, asked))]: [_; 1] =
            live.scoped_reads(clock()).try_into().unwrap()
        else {
            panic!("expected the visible row to be stale after the notice")
        };
        assert_eq!(asked.keys.as_slice(), std::slice::from_ref(&key));

        // The two pages were issued before the second notice. Their replies
        // retire and then restore the row without making its refresh current.
        let mut restored: Value = serde_json::from_slice(LOCAL_FIRST).unwrap();
        restored["result"]["next"] = Value::Null;
        let mut retired = restored.clone();
        retired["result"]["rows"] = json!([]);
        retired["result"]["retired"] = json!([{ "key": key, "replaced_by": null }]);
        assert!(answer(
            &mut live,
            1,
            &receipt,
            page(head),
            &serde_json::to_vec(&retired).unwrap()
        ));
        assert!(listing(&live).row(&key).is_none());
        assert!(answer(
            &mut live,
            1,
            &receipt,
            page(tail),
            &serde_json::to_vec(&restored).unwrap()
        ));
        assert!(listing(&live).row(&key).is_some());
        let [(_, ScopedRead::Page(..)), (_, ScopedRead::Rows(new, asked))]: [_; 2] =
            live.scoped_reads(clock()).try_into().unwrap()
        else {
            panic!("expected a new head and refresh")
        };
        assert_eq!(asked.keys.as_slice(), std::slice::from_ref(&key));

        let hidden = Receipt {
            sight: Sight::Hidden,
            ..receipt
        };
        let failure = || Failure::Transport("no rows answer".into());
        assert!(!live.apply_scoped_rows(&1, &hidden, old, Err(failure())));
        assert!(
            live.scoped_reads(clock()).is_empty(),
            "the newer refresh is still pending"
        );
        assert!(live.apply_scoped_rows(&1, &receipt, new, Err(failure())));
    }

    #[test]
    fn a_discard_for_an_old_detail_opening_leaves_the_new_opening_pending() {
        for analytics in [Analytics::this_computer(), fleet()] {
            let mut live = showing(&analytics);
            let first = one(&mut live);
            let input = match analytics.computers() {
                Computers::This => LOCAL_FIRST.to_vec(),
                Computers::All => body(&exchange(FLEET, WALK)[0]),
            };
            let receipt = current(&analytics);
            assert!(answer(&mut live, 1, &receipt, first, &input));
            let picked = listing(&live).rows().next().unwrap().key.clone();
            assert!(live.window_mut(1).open_detail(picked.clone()));
            let [(_, old, _)]: [_; 1] = live.scoped_detail_reads().try_into().unwrap();
            let hidden = Receipt {
                sight: Sight::Hidden,
                ..receipt
            };
            let failed = || Failure::Transport("no answer".into());
            assert!(!live.apply_scoped_detail(&1, &hidden, old.clone(), Err(failed())));
            assert!(!live.window(&1).unwrap().detail().unwrap().reading());

            live.window_mut(1).close_detail();
            assert!(live.window_mut(1).open_detail(picked));
            let [(_, new, _)]: [_; 1] = live.scoped_detail_reads().try_into().unwrap();
            assert!(!live.apply_scoped_detail(&1, &hidden, old, Err(failed())));
            assert!(live.scoped_detail_reads().is_empty());
            assert!(live.apply_scoped_detail(&1, &receipt, new, Err(failed())));
        }
    }

    #[test]
    fn discarding_replies_cannot_restart_a_stopped_listing() {
        let analytics = Analytics::this_computer();
        let mut live = showing(&analytics);
        let receipt = current(&analytics);
        let first = one(&mut live);
        assert!(answer(&mut live, 1, &receipt, first, LOCAL_FIRST));
        live.window_mut(1).in_sight(0..2);
        live.notice();
        let [(_, head), (_, tail), (_, ScopedRead::Rows(rows, _))]: [_; 3] =
            live.scoped_reads(clock()).try_into().unwrap()
        else {
            panic!("expected a head, tail and rows read")
        };
        let failure = Failure::Refused {
            code: Refusal::NotPermitted,
            message: "stopped".into(),
        };
        assert!(live.apply_scoped_page(
            &1,
            &receipt,
            page(head).0,
            Err(ScopedFailure::Failure(failure.clone())),
            clock(),
        ));
        let hidden = Receipt {
            sight: Sight::Hidden,
            ..receipt
        };
        assert!(!answer(&mut live, 1, &hidden, page(tail), LOCAL_TAIL));
        assert!(!live.apply_scoped_rows(
            &1,
            &hidden,
            rows,
            Err(Failure::Transport("discarded".into()))
        ));
        live.sync_scoped(vec![(1, SHOWN)], Some(LINK), &analytics);
        assert_eq!(listing(&live).failure(), Some(&failure));
        assert!(listing(&live).stopped());
        assert!(live.scoped_reads(clock()).is_empty());
        assert!(live.window_mut(1).try_again());
        assert!(
            live.scoped_reads(clock())
                .into_iter()
                .any(|(_, read)| matches!(read, ScopedRead::Page(..)))
        );
    }

    #[test]
    fn this_reattachment_reissues_pending_head_tail_rows_and_calls_without_a_new_visit() {
        let analytics = Analytics::this_computer();
        let mut live = showing(&analytics);
        let first = one(&mut live);
        assert!(first.1.params().unwrap().get("computers").is_none());
        assert!(answer(
            &mut live,
            1,
            &current(&analytics),
            first,
            LOCAL_FIRST
        ));
        let picked = listing(&live).rows().next().unwrap().key.clone();
        let visit = listing(&live).visit_number();
        assert!(live.window_mut(1).open_detail(picked.clone()));
        assert!(live.window(&1).unwrap().allows_local_transcript());
        let [(_, old_calls, _)]: [_; 1] = live.scoped_detail_reads().try_into().unwrap();
        live.window_mut(1).in_sight(0..2);
        live.notice();
        let [(_, head), (_, tail), (_, rows)]: [_; 3] =
            live.scoped_reads(clock()).try_into().unwrap();
        let ScopedRead::Rows(old_rows, rows) = rows else {
            panic!("expected a local rows refresh")
        };
        let old_tail = page(tail);
        let head = page(head);
        assert!(head.1.params().unwrap().get("after").is_none());
        assert!(old_tail.1.params().unwrap().get("after").is_some());
        assert_eq!(rows.keys.len(), 2);
        let mut short: Value = serde_json::from_slice(LOCAL_FIRST).unwrap();
        short["result"]["rows"].as_array_mut().unwrap().truncate(1);
        let short = serde_json::to_vec(&short).unwrap();
        answer(&mut live, 1, &current(&analytics), head, &short);
        let old_head = one(&mut live);
        assert!(
            old_head.1.params().unwrap().get("after").is_some(),
            "the old head is waiting on a continuation"
        );
        live.notice();

        let stale = Receipt {
            link: Some(NEW_LINK),
            ..current(&analytics)
        };
        assert!(!answer(&mut live, 1, &stale, old_head.clone(), LOCAL_TAIL));
        assert!(
            live.sync_scoped(vec![(1, SHOWN)], Some(NEW_LINK), &analytics)
                .is_empty()
        );
        assert_eq!(listing(&live).visit_number(), visit);
        assert_eq!(listing(&live).scope().connection, LINK.connection);
        assert_eq!(listing(&live).selected(), Some(&picked));
        assert_eq!(listing(&live).opened(), Some(&picked));
        assert_eq!(listing(&live).len(), 2);

        let [(_, head), (_, tail), (_, rows)]: [_; 3] =
            live.scoped_reads(clock()).try_into().unwrap();
        let head = page(head);
        let tail = page(tail);
        assert!(head.1.params().unwrap().get("after").is_none());
        assert_eq!(
            tail.1.params().unwrap()["after"],
            old_tail.1.params().unwrap()["after"]
        );
        assert!(matches!(rows, ScopedRead::Rows(_, request) if request.keys.len() == 2));
        let [(_, retry_calls, calls)]: [_; 1] = live.scoped_detail_reads().try_into().unwrap();
        assert_eq!(calls.params().unwrap()["key"], json!(picked));
        assert!(calls.params().unwrap().get("after").is_none());
        assert!(
            live.sync_scoped(vec![(1, SHOWN)], Some(NEW_LINK), &analytics)
                .is_empty()
        );
        assert!(
            live.scoped_reads(clock()).is_empty(),
            "reobserving the link cannot start another head"
        );
        assert!(live.scoped_detail_reads().is_empty());

        let refused = Failure::Refused {
            code: Refusal::NotPermitted,
            message: "old link".into(),
        };
        assert!(!answer(&mut live, 1, &stale, old_tail, LOCAL_TAIL));
        assert!(!live.apply_scoped_page(
            &1,
            &stale,
            old_head.0,
            Err(ScopedFailure::Failure(refused.clone())),
            clock(),
        ));
        assert!(!live.apply_scoped_rows(&1, &stale, old_rows, Err(refused)));
        let gone = Failure::Refused {
            code: Refusal::NotFound,
            message: "not found".into(),
        };
        assert!(!live.apply_scoped_detail(&1, &stale, old_calls, Err(gone.clone())));
        assert!(listing(&live).failure().is_none());
        assert!(live.window(&1).unwrap().detail().unwrap().reading());

        let current = Receipt {
            sent: NEW_LINK,
            ..stale
        };
        answer(&mut live, 1, &current, head, LOCAL_FIRST);
        assert!(answer(&mut live, 1, &current, tail, LOCAL_TAIL));
        let pages = live.window(&1).unwrap().detail().unwrap();
        assert_ne!(
            pages.key(),
            &picked,
            "an accepted replacement still takes over the detail"
        );
        assert_eq!(listing(&live).selected(), Some(pages.key()));
        let replacement = pages.key().clone();
        assert!(!live.apply_scoped_detail(&1, &current, retry_calls, Err(gone)));
        let [(_, _, calls)]: [_; 1] = live.scoped_detail_reads().try_into().unwrap();
        assert_eq!(calls.params().unwrap()["key"], json!(replacement));
        for (_, read) in live.scoped_reads(clock()) {
            assert!(
                matches!(read, ScopedRead::Rows(..)),
                "the old queued notice was retired with its head"
            );
        }
    }

    #[test]
    fn seeing_the_drop_preserves_the_open_visit_but_allows_no_reads_until_reattachment() {
        for analytics in [Analytics::this_computer(), fleet()] {
            let mut live = showing(&analytics);
            let page = match analytics.computers() {
                Computers::This => LOCAL_FIRST.to_vec(),
                Computers::All => body(&exchange(FLEET, WALK)[0]),
            };
            let first = one(&mut live);
            let receipt = current(&analytics);
            assert!(answer(&mut live, 1, &receipt, first, &page));
            let visit = listing(&live).visit_number();
            let picked = listing(&live).rows().next().unwrap().key.clone();
            assert!(live.window_mut(1).open_detail(picked.clone()));
            let [(_, old_detail, _)]: [_; 1] = live.scoped_detail_reads().try_into().unwrap();
            let later = clock() + seconds(600);
            for _ in 0..2 {
                live.sync_disconnected(vec![(1, SHOWN)], LINK.connection, &analytics);
                assert_eq!(listing(&live).opened(), Some(&picked));
                assert_eq!(listing(&live).selected(), Some(&picked));
                assert_eq!(listing(&live).visit_number(), visit);
                assert_eq!(live.window(&1).unwrap().detail().unwrap().key(), &picked);
                assert_eq!(
                    live.window(&1).unwrap().local_transcript_link(&analytics),
                    None
                );
                assert!(!live.watch_wanted());
                live.attached();
                live.notice();
                assert!(live.scoped_reads(later).is_empty());
                assert!(live.scoped_detail_reads().is_empty());
                assert_eq!(live.read_wait(later), None);
            }
            assert!(!live.apply_scoped_detail(
                &1,
                &receipt,
                old_detail,
                Err(Failure::Transport("old link".into()))
            ));
            live.sync_scoped(vec![(1, SHOWN)], Some(NEW_LINK), &analytics);
            assert_eq!(listing(&live).visit_number(), visit);
            assert_eq!(listing(&live).opened(), Some(&picked));
            assert_eq!(live.watch_connection(), Some(LINK.connection));
            let fresh = one_at(&mut live, later);
            assert!(fresh.1.params().unwrap().get("after").is_none());
            let [(_, _, calls)]: [_; 1] = live.scoped_detail_reads().try_into().unwrap();
            assert_eq!(calls.params().unwrap()["key"], json!(picked));
            live.sync_scoped(vec![(1, SHOWN)], Some(NEW_LINK), &analytics);
            assert!(live.scoped_reads(later).is_empty());
            assert!(live.scoped_detail_reads().is_empty());
        }
    }

    #[test]
    fn a_disconnected_visit_cannot_follow_the_window_to_a_different_query_or_consumer() {
        for change in [
            "other dates",
            "new consumer",
            "scope round trip",
            "hidden",
            "closed",
        ] {
            let mut analytics = fleet();
            let mut live = showing(&analytics);
            let first = one(&mut live);
            let page = body(&exchange(FLEET, WALK)[0]);
            assert!(answer(&mut live, 1, &current(&analytics), first, &page));
            let visit = listing(&live).visit_number();
            assert!(live.window_mut(1).open_detail(key(A, "same-start")));
            live.sync_disconnected(vec![(1, SHOWN)], LINK.connection, &analytics);
            let mut views = vec![(1, SHOWN)];
            let mut consumer = LINK.connection;
            match change {
                "other dates" => {
                    views[0].1 = Sight::Shown(Ok(Range {
                        from_ms: 86_400_000,
                        to_ms: 90_000_000,
                    }))
                }
                "new consumer" => consumer += 1,
                "scope round trip" => {
                    assert!(analytics.set_computers(Computers::This));
                    assert!(analytics.set_computers(Computers::All));
                }
                "hidden" => views[0].1 = Sight::Hidden,
                "closed" => views.clear(),
                _ => unreachable!(),
            }
            live.sync_disconnected(views, consumer, &analytics);
            assert!(
                live.window(&1).and_then(Window::detail).is_none(),
                "{change}"
            );
            assert!(!live.watch_wanted());
            assert!(live.scoped_reads(clock()).is_empty());
            assert!(live.scoped_detail_reads().is_empty());
            live.sync_scoped(vec![(1, SHOWN)], Some(NEW_LINK), &analytics);
            assert_ne!(listing(&live).visit_number(), visit, "{change}");
            assert!(live.window(&1).unwrap().detail().is_none());
            assert!(one(&mut live).1.params().unwrap().get("after").is_none());
        }
    }

    #[test]
    fn all_reattachment_rechecks_from_the_top_without_retiring_the_opening() {
        let analytics = fleet();
        let mut live = showing(&analytics);
        let recorded = exchange(FLEET, WALK);
        let first = one(&mut live);
        assert!(answer(
            &mut live,
            1,
            &current(&analytics),
            first,
            &body(&recorded[0])
        ));
        let picked = key(A, "same-start");
        let visit = listing(&live).visit_number();
        live.window_mut(1).in_sight(0..3);
        assert!(live.window_mut(1).open_detail(picked.clone()));
        assert!(live.window_mut(1).expand_calls(true));
        let old_tail = one(&mut live);
        let [(_, old_detail, _)]: [_; 1] = live.scoped_detail_reads().try_into().unwrap();

        assert!(
            live.sync_scoped(vec![(1, SHOWN)], Some(NEW_LINK), &analytics)
                .is_empty()
        );
        let stale = Receipt {
            link: Some(NEW_LINK),
            ..current(&analytics)
        };
        let current = Receipt {
            sent: NEW_LINK,
            ..stale
        };
        let head = one(&mut live);
        assert!(head.1.params().unwrap().get("after").is_none());
        assert!(!answer(&mut live, 1, &stale, old_tail, &body(&recorded[1])));
        assert_eq!(listing(&live).visit_number(), visit);
        assert_eq!(listing(&live).len(), 3);
        assert_eq!(listing(&live).selected(), Some(&picked));
        assert_eq!(listing(&live).opened(), Some(&picked));
        assert!(live.window(&1).unwrap().detail().unwrap().expanded());
        assert!(!live.apply_scoped_detail(
            &1,
            &stale,
            old_detail,
            Err(Failure::Transport("old link".into()))
        ));
        let [(_, detail, request)]: [_; 1] = live.scoped_detail_reads().try_into().unwrap();
        assert_eq!(request.params().unwrap()["key"], json!(picked));
        assert_eq!(request.params().unwrap()["computers"], "fleet");
        assert!(live.apply_scoped_detail(
            &1,
            &current,
            detail,
            Err(Failure::Transport("new link".into()))
        ));
        assert!(!live.window(&1).unwrap().detail().unwrap().reading());
        answer(&mut live, 1, &current, head, &body(&recorded[0]));
        assert!(
            !live
                .scoped_reads(clock())
                .iter()
                .any(|(_, read)| matches!(read, ScopedRead::Rows(..)))
        );
        assert!(!live.window(&1).unwrap().allows_local_transcript());
    }
}
