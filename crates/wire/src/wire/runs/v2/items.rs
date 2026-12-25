//! An open detail, with the execution's calls a page at a time. The first
//! page comes with the detail; a further page is read only while the calls
//! are shown and the last one loaded is in sight. Nothing here talks to the
//! daemon: [`DetailPages::next_scoped_read`] says what to send, the caller
//! sends it with [`super::read_detail_scoped`] and hands the answer back
//! with its ticket.
//!
//! Every request names the execution's exact key and the list's range. One
//! read is on its way at a time, only its answer is used, and no cursor is
//! sent twice. A retired execution answers `not_found`, never another
//! execution's detail: only the list and its refreshes say what replaced
//! it, and the caller then moves the detail on with
//! [`DetailPages::follow`].

use std::collections::HashSet;

use super::listing::next_number;
use super::{
    Detail, DetailCursor, DetailRequest, ExecutionKey, Failure, Listing, PAGE, Range, Refusal,
    ScopedDetail, ScopedDetailRequest, reason,
};
use crate::wire::analytics::computers::{Computers, Coverage};

/// What a detail reply answers, carried from [`DetailPages::next_scoped_read`]
/// to [`DetailPages::apply_scoped`]. The request keeps the key (including its
/// computer), range, scope and cursor together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetailTicket {
    connection: u64,
    visit: u64,
    opening: u64,
    generation: u64,
    request: ScopedDetailRequest,
}

/// What Try again sends after a failure.
#[derive(Clone, Debug)]
enum Retry {
    /// The continuation that went unanswered, once more.
    Resend,
    /// The first page, keeping the calls loaded until it answers.
    PageOne,
}

/// One execution's detail and its calls, for one visit of its list.
#[derive(Clone, Debug)]
pub struct DetailPages {
    connection: u64,
    visit: u64,
    opening: u64,
    computers: Computers,
    key: ExecutionKey,
    range: Range,
    /// Only the read on its way can change the detail.
    asking: Option<DetailTicket>,
    detail: Option<ScopedDetail>,
    expanded: bool,
    end_in_sight: bool,
    /// The first page is due.
    page_one: bool,
    /// The continuation Try again sends once more.
    resend: bool,
    /// Cursors sent since the first page was read.
    sent: HashSet<String>,
    /// A cursor the service refused, never sent again, with the refusal.
    refused: Option<(String, Failure)>,
    failure: Option<(Failure, Retry)>,
    /// The service has no such execution, so the detail lost its subject.
    lost: bool,
    /// The number of the first-page read whose answer the calls held start
    /// from, while that answer is still the latest word on them. Cleared
    /// the moment the first page is due again, and also by a refresh that
    /// reads nothing because an earlier read was refused: the calls held
    /// then are from before the list's row changed. A further page
    /// appended after it leaves it as it is.
    current_page_one: Option<u64>,
}

impl DetailPages {
    /// Opens the detail of a row of `listing`, over the list's range, with
    /// its first page due.
    pub fn new(listing: &Listing, key: ExecutionKey) -> Self {
        let scope = listing.scope();
        DetailPages {
            connection: scope.connection,
            visit: listing.visit_number(),
            opening: next_number(),
            computers: listing.computers(),
            key,
            range: scope.query.range,
            asking: None,
            detail: None,
            expanded: false,
            end_in_sight: false,
            page_one: true,
            resend: false,
            sent: HashSet::new(),
            refused: None,
            failure: None,
            lost: false,
            current_page_one: None,
        }
    }

    pub fn key(&self) -> &ExecutionKey {
        &self.key
    }

    pub fn computers(&self) -> Computers {
        self.computers
    }

    /// The detail as read: its row from the latest answer, and every call
    /// loaded since the first page, in the service's order.
    pub fn detail(&self) -> Option<&Detail> {
        self.detail.as_ref().map(|page| &page.detail)
    }

    /// Coverage that came with the held detail's row, not with the listing.
    pub fn coverage(&self) -> Option<&Coverage<()>> {
        self.detail.as_ref()?.coverage()
    }

    /// Whether the calls are shown.
    pub fn expanded(&self) -> bool {
        self.expanded
    }

    /// Shows or hides the calls. Returns whether that changed.
    pub fn set_expanded(&mut self, expanded: bool) -> bool {
        std::mem::replace(&mut self.expanded, expanded) != expanded
    }

    /// Records whether the last call loaded, or the end of an empty list of
    /// calls, is in sight. Returns whether that changed.
    pub fn set_end_in_sight(&mut self, in_sight: bool) -> bool {
        std::mem::replace(&mut self.end_in_sight, in_sight) != in_sight
    }

    pub fn reading(&self) -> bool {
        self.asking.is_some()
    }

    /// A discarded reply can release its own read, never a later request
    /// for the same page or another opening of this detail.
    pub fn awaiting(&self, ticket: &DetailTicket) -> bool {
        self.asking.as_ref() == Some(ticket)
    }

    /// The last read's failure, kept until a read succeeds or Try again.
    pub fn failure(&self) -> Option<&Failure> {
        self.failure.as_ref().map(|(failure, _)| failure)
    }

    /// Whether the service said it has no such execution.
    pub fn lost(&self) -> bool {
        self.lost
    }

    /// The detail, while its calls are the execution's calls as the
    /// service last gave them: the latest read of the first page answered,
    /// no newer read of it is due or on its way, no refresh went unread
    /// since, and the service still has the execution. Pages read after
    /// that first page count with it. With the detail comes the number of
    /// the first-page answer the calls start from, which differs each time
    /// the first page is read again, so a caller can tell the calls changed
    /// by that number and how many calls there are.
    pub fn current(&self) -> Option<(u64, &Detail)> {
        if self.lost {
            return None;
        }
        Some((self.current_page_one?, self.detail()?))
    }

    /// The row changed in the list: the first page is read again before any
    /// further one, the old cursor is dropped and the read on its way is
    /// ignored. The calls stay shown, and loaded, until it answers. After a
    /// refusal nothing is read until Try again. Returns whether a read is
    /// due.
    pub fn refresh(&mut self) -> bool {
        if self.lost {
            return false;
        }
        self.current_page_one = None;
        self.asking = None;
        self.resend = false;
        if let Some(page) = &mut self.detail
            && page.detail.next.take().is_some()
        {
            page.detail.cursor_discarded = true;
        }
        if matches!(&self.failure, Some((failure, _)) if !matches!(failure, Failure::Transport(_)))
        {
            return false;
        }
        self.failure = None;
        self.page_one = true;
        true
    }

    /// A confirmed replacement took the row's place: the detail moves to it
    /// with its calls hidden, and reads its first page. Nothing read for the
    /// old key is used any more.
    pub fn follow(&mut self, key: ExecutionKey) {
        self.opening = next_number();
        self.key = key;
        self.asking = None;
        self.detail = None;
        self.expanded = false;
        self.end_in_sight = false;
        self.page_one = true;
        self.resend = false;
        self.sent.clear();
        self.refused = None;
        self.failure = None;
        self.lost = false;
        self.current_page_one = None;
    }

    /// The person pressed Try again. After a continuation went unanswered,
    /// that continuation is sent once more; after any other failure, the
    /// first page is read again. Returns whether a read is due.
    pub fn try_again(&mut self) -> bool {
        let Some((_, retry)) = self.failure.take() else {
            return false;
        };
        match retry {
            Retry::Resend => self.resend = true,
            Retry::PageOne => {
                self.page_one = true;
                self.current_page_one = None;
            }
        }
        true
    }

    /// The next local read to send, if one is due. An All detail cannot
    /// be read with the local helper.
    pub fn next_read(&mut self) -> Option<(DetailTicket, DetailRequest)> {
        if self.computers != Computers::This {
            return None;
        }
        let (ticket, request) = self.next_scoped_read()?;
        Some((
            ticket,
            DetailRequest {
                key: request.key,
                range: request.range,
                limit: request.limit,
                after: request.after.map(|after| after.cursor),
            },
        ))
    }

    /// The next read to send in this detail's computer scope, if one is due.
    pub fn next_scoped_read(&mut self) -> Option<(DetailTicket, ScopedDetailRequest)> {
        if self.lost || self.asking.is_some() {
            return None;
        }
        let request = if std::mem::take(&mut self.resend) {
            self.detail.as_ref()?.next_request(PAGE)?
        } else if self.page_one {
            self.page_one = false;
            ScopedDetailRequest::new(self.key.clone(), Some(self.range), PAGE, self.computers)
        } else {
            self.continuation()?
        };
        if let Err(error) = request.params() {
            let failure = Failure::NotSent(error);
            log_line!("runs: a detail read was not sent: {}", reason(&failure));
            self.failure = Some((failure, Retry::PageOne));
            return None;
        }
        if let Some(cursor) = &request.after {
            self.sent.insert(cursor.cursor.token.clone());
        }
        let ticket = DetailTicket {
            connection: self.connection,
            visit: self.visit,
            opening: self.opening,
            generation: next_number(),
            request: request.clone(),
        };
        self.asking = Some(ticket.clone());
        Some((ticket, request))
    }

    /// The next page, while the calls are shown and their end is
    /// in sight, unless it was sent or refused before.
    fn continuation(&self) -> Option<ScopedDetailRequest> {
        if self.failure.is_some() || !self.expanded || !self.end_in_sight {
            return None;
        }
        let page = self.detail.as_ref()?;
        let cursor = page.detail.next.as_ref()?;
        let refused = self
            .refused
            .as_ref()
            .is_some_and(|(token, _)| *token == cursor.token);
        if refused || self.sent.contains(&cursor.token) {
            return None;
        }
        page.next_request(PAGE)
    }

    /// Applies the answer to a local read. An All detail only accepts
    /// answers from the scoped reader.
    pub fn apply(&mut self, ticket: DetailTicket, reply: Result<Detail, Failure>) -> bool {
        if self.computers != Computers::This {
            return false;
        }
        let reply = reply.map(|detail| ScopedDetail {
            detail,
            request: ticket.request.clone(),
            coverage: None,
        });
        self.apply_scoped(ticket, reply)
    }

    /// Applies the answer to the read on its way. An answer to any other
    /// read, for another subject, or after a refresh changes nothing.
    /// Returns whether the detail changed.
    pub fn apply_scoped(
        &mut self,
        ticket: DetailTicket,
        reply: Result<ScopedDetail, Failure>,
    ) -> bool {
        if !self.awaiting(&ticket)
            || reply
                .as_ref()
                .is_ok_and(|page| page.request != ticket.request || page.detail.row.key != self.key)
        {
            return false;
        }
        self.asking = None;
        match (reply, ticket.request.after.map(|after| after.cursor)) {
            (Ok(page), None) => {
                self.current_page_one = Some(ticket.generation);
                self.page_one_arrived(page)
            }
            (Ok(page), Some(_)) => self.continued(page),
            (
                Err(Failure::Refused {
                    code: Refusal::NotFound,
                    ..
                }),
                _,
            ) => {
                self.lost = true;
                true
            }
            (Err(failure), after) => self.failed(failure, after),
        }
    }

    fn page_one_arrived(&mut self, page: ScopedDetail) -> bool {
        self.sent.clear();
        let refused_again = match (&self.refused, &page.detail.next) {
            (Some((token, _)), Some(next)) => *token == next.token,
            _ => false,
        };
        let changed = self.detail.as_ref() != Some(&page);
        self.detail = Some(page);
        if refused_again {
            // The first page gives the cursor the service refused: it is
            // not sent, and the error stays.
            self.failure = self
                .refused
                .as_ref()
                .map(|(_, failure)| (failure.clone(), Retry::PageOne));
            return true;
        }
        self.refused = None;
        self.failure.take().is_some() || changed
    }

    fn continued(&mut self, page: ScopedDetail) -> bool {
        let Some(held) = &mut self.detail else {
            return false;
        };
        held.coverage = page.coverage;
        let held = &mut held.detail;
        let page = page.detail;
        held.row = page.row;
        held.items.extend(page.items);
        held.skipped += page.skipped;
        held.next = match page.next {
            Some(next) if self.sent.contains(&next.token) => {
                held.cursor_discarded = true;
                log_line!(
                    "runs: a detail was given a cursor it had followed already; its calls end"
                );
                None
            }
            next => next,
        };
        self.failure = None;
        true
    }

    fn failed(&mut self, failure: Failure, after: Option<DetailCursor>) -> bool {
        log_line!("runs: a detail read failed: {}", reason(&failure));
        let retry = match (&failure, after) {
            (Failure::Transport(_), Some(_)) => Retry::Resend,
            (Failure::Refused { .. }, Some(cursor)) => {
                self.refused = Some((cursor.token.clone(), failure.clone()));
                Retry::PageOne
            }
            _ => Retry::PageOne,
        };
        self.failure = Some((failure, retry));
        true
    }
}
