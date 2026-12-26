//! When an opened call's page reads its provider's data. One [`Opening`] is
//! kept for each time a window opens a pinned call, from the first reads its
//! page needs to every later one.
//!
//! What the call's maker recorded of it isn't read: it is on the call's entry in
//! the chat's list, and the window hands it to its display
//! ([`ToolDisplay::land_entry`]) before it asks here what is due.
//!
//! The rules, all decided here and nowhere else:
//!
//! - At most one read of each kind (views, template, detail) is on its way.
//! - **The detail** is read once when the record says that there is one, and once
//!   more when the call has ended since that read was sent: what was read
//!   while it ran can have been replaced. A detail read after the end is final.
//! - **The view** of the call's pin is asked for again with each change of the
//!   entry for as long as none is held ([`Opening::entry_changed`]): a tool can
//!   publish it only after its first call began. A newer revision of a view that is
//!   held is asked for when the call is opened again.
//! - A selection that comes back to its page ([`Opening::reentered`]), and
//!   a link that is replaced ([`Opening::relinked`]), ask again.
//! - A call with no page has no detail read.
//! - Nothing else asks for a read, neither a failure nor an answer that holds
//!   nothing. A failed detail read is made again with the next change of the entry.

use std::collections::HashSet;

use crate::wire::tool_display::{Call, PinView, Read, Sent, ToolDisplay};
use crate::wire::transcript::Key;

/// A read [`Opening::due`] hands out, to be sent now.
#[derive(Clone, Debug, PartialEq)]
pub struct Dispatch {
    pub read: Read,
    /// Given back to [`Opening::landed`] with the reply. A reply lands only
    /// with the token of the read of its kind still on its way.
    pub token: Sent,
    /// The page already draws without it. Its failure is kept apart
    /// ([`Opening::errors`]) and should not replace what is drawn.
    pub refresh: bool,
    /// The read checks a selection that returned to its page again
    /// ([`Opening::reentered`]), so it goes to Chat Views even when an
    /// answer to the same read is cached.
    pub uncached: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Views,
    Template,
    Detail,
}

impl Kind {
    /// None for a read that no page makes.
    fn of(read: &Read) -> Option<Self> {
        match read {
            Read::Views(..) => Some(Self::Views),
            Read::Template(..) => Some(Self::Template),
            Read::Detail(..) => Some(Self::Detail),
            Read::Records(..) => None,
        }
    }
}

/// A read on its way, with the work it was sent to do, so that a link that
/// drops it can hand all of that work to the read sent in its place.
struct OnItsWay {
    read: Read,
    token: Sent,
    /// It refreshes; otherwise it is one of the opening's first reads.
    refresh: bool,
    /// It checks the view past any cached answer.
    uncached: bool,
}

/// The reads of one kind.
#[derive(Default)]
struct Flight {
    sending: Option<OnItsWay>,
    /// To be asked for although it was before.
    asked: bool,
    /// The last failure of this kind, until a read of the kind succeeds.
    error: Option<String>,
}

/// One window's opening of a pinned call, with the reads its page makes.
pub struct Opening {
    chat: Key,
    call: Call,
    flights: [Flight; 3],
    /// The first reads handed out, so a failed or absent one is not asked
    /// for again in this opening.
    attempted: HashSet<Read>,
    /// Whether a detail was read, and if so, whether the call's record was
    /// settled when the last read of it was sent.
    detail_read: Option<bool>,
    /// The record didn't say that there is a detail when the page's first reads
    /// were worked out. The page draws without it until it comes.
    detail_is_late: bool,
    looked: bool,
    /// The call changed, and no views read was sent since. It counts only while
    /// no view is held.
    changed: bool,
    /// The next views read must not be answered from a cache.
    uncached: bool,
    /// The page's template, missing after its first read failed, is asked
    /// for once more ([`Self::reentered`]).
    retry_template: bool,
}

impl Opening {
    pub fn new(chat: Key, call: Call) -> Self {
        Self {
            chat,
            call,
            flights: Default::default(),
            attempted: HashSet::new(),
            detail_read: None,
            detail_is_late: false,
            looked: false,
            changed: false,
            uncached: false,
            retry_template: false,
        }
    }

    pub fn chat(&self) -> &Key {
        &self.chat
    }

    pub fn call(&self) -> &Call {
        &self.call
    }

    fn flight(&mut self, kind: Kind) -> &mut Flight {
        &mut self.flights[kind as usize]
    }

    /// Notes a first read the window already made for this call before the
    /// opening took its reads over, from the call cache or while the call
    /// was read ahead, so it is not handed out again: a failed or absent
    /// one is not asked for twice, as one this opening made is not. A detail that
    /// was read before the call ended is read once more.
    pub fn read_before(&mut self, display: &ToolDisplay, read: Read) {
        if matches!(read, Read::Detail(..)) {
            let (chat, call) = (&self.chat, &self.call.key);
            let is_held = display.kept_detail(chat, call).is_some();
            let is_newest = !is_held || display.detail_settled(chat, call);
            self.detail_read = Some(display.record_settled(chat, call) && is_newest);
        }
        self.attempted.insert(read);
    }

    /// What the page needs before it draws, as far as it is known.
    fn first_reads(&self, display: &ToolDisplay) -> Vec<Read> {
        let mut reads = super::reads(display, &self.chat, &self.call);
        reads.retain(|read| !(self.detail_is_late && matches!(read, Read::Detail(..))));
        reads
    }

    /// The reads to send now: the first reads the page still lacks, each once,
    /// then those that became due since. Each
    /// is numbered by `display`, so a late reply can't replace a newer one.
    pub fn due(&mut self, display: &mut ToolDisplay) -> Vec<Dispatch> {
        let page = has_page(display, &self.call);
        if page && !std::mem::replace(&mut self.looked, true) {
            self.detail_is_late = !has_detail(display, &self.chat, &self.call.key);
        }
        let mut due = Vec::new();
        for read in self.first_reads(display) {
            let is_on_its_way =
                Kind::of(&read).is_none_or(|kind| self.flight(kind).sending.is_some());
            if self.attempted.contains(&read) || is_on_its_way {
                continue;
            }
            self.attempted.insert(read.clone());
            due.push(self.send(display, read, false));
        }
        if std::mem::take(&mut self.retry_template)
            && self.flight(Kind::Template).sending.is_none()
            && let Some(read) = super::reads(display, &self.chat, &self.call)
                .into_iter()
                .find(|read| matches!(read, Read::Template(_)))
        {
            // Still missing: neither held nor known to be written for a
            // catalog this build does not draw.
            due.push(self.send(display, read, true));
        }
        let has_view = matches!(display.pin(&self.call.pin), Some(PinView::View(_)));
        let wants_view = self.changed && !has_view || self.flight(Kind::Views).asked;
        if wants_view && self.flight(Kind::Views).sending.is_none() {
            let held = match display.pin(&self.call.pin) {
                Some(PinView::View(view)) => {
                    [(self.call.pin.clone(), view.template_revision)].into()
                }
                _ => Default::default(),
            };
            let read = Read::Views(vec![self.call.pin.clone()], held);
            due.push(self.send(display, read, true));
        }
        if page && self.wants_detail(display) {
            let read = Read::Detail(self.chat.clone(), self.call.key.clone());
            due.push(self.send(display, read, true));
        }
        due.sort_by_key(|dispatch| Kind::of(&dispatch.read).map(|kind| kind as usize));
        due
    }

    fn wants_detail(&mut self, display: &ToolDisplay) -> bool {
        let settled = display.record_settled(&self.chat, &self.call.key);
        let is_due = match self.detail_read {
            None => true,
            Some(was_settled) => settled && !was_settled,
        };
        let flight = self.flight(Kind::Detail);
        flight.sending.is_none()
            && (is_due || flight.asked)
            && has_detail(display, &self.chat, &self.call.key)
            && !final_detail(display, &self.chat, &self.call.key)
    }

    fn send(&mut self, display: &mut ToolDisplay, read: Read, refresh: bool) -> Dispatch {
        let kind = Kind::of(&read).expect("only a page's reads are sent");
        let token = display.sending();
        let uncached = kind == Kind::Views && std::mem::take(&mut self.uncached);
        self.changed &= kind != Kind::Views;
        if kind == Kind::Detail {
            let settled = display.record_settled(&self.chat, &self.call.key);
            self.detail_read = Some(settled);
        }
        let flight = self.flight(kind);
        flight.sending = Some(OnItsWay {
            read: read.clone(),
            token,
            refresh,
            uncached,
        });
        flight.asked = false;
        Dispatch {
            read,
            token,
            refresh,
            uncached,
        }
    }

    /// Lands the reply to a read [`Self::due`] handed out, through
    /// [`ToolDisplay::land_sent`], and returns what that reports. Only the
    /// reply carrying the token of the read of its kind on its way lands and
    /// finishes that read. Any other, such as one from a link since replaced
    /// ([`Self::relinked`]) or one landed already, changes nothing.
    pub fn landed(
        &mut self,
        display: &mut ToolDisplay,
        read: &Read,
        token: Sent,
        result: Result<&[u8], String>,
    ) -> Vec<String> {
        let Some(kind) = Kind::of(read) else {
            return Vec::new();
        };
        let flight = self.flight(kind);
        if !flight
            .sending
            .as_ref()
            .is_some_and(|sent| sent.read == *read && sent.token == token)
        {
            return Vec::new();
        }
        flight.sending = None;
        let failure = result.as_ref().err().cloned();
        let errors = display.land_sent(read, token, result);
        self.flight(kind).error = failure.or_else(|| errors.first().cloned());
        errors
    }

    /// The call's entry in the chat's list is different, and the display holds
    /// what it says now. A page that still has no view asks for it again, and so does
    /// a detail whose read failed.
    pub fn entry_changed(&mut self) {
        self.changed = true;
        let detail = self.flight(Kind::Detail);
        detail.asked |= detail.error.is_some();
    }

    /// The selection came back to its page after a gap while what it showed
    /// was not final: its view is read again past any cached answer, and its
    /// detail unless a final one is held. A page template
    /// whose first read failed, and is not on its way, is asked for once
    /// more; one held, or written for a catalog this build does not draw, is
    /// not. An ordinary open of a call is a new [`Opening`] and asks for
    /// none of this.
    pub fn reentered(&mut self) {
        self.uncached = true;
        for kind in [Kind::Views, Kind::Detail] {
            self.flight(kind).asked = true;
        }
        if self.flight(Kind::Template).sending.is_none() {
            self.retry_template = true;
        }
    }

    /// The link the reads went over was replaced. Their replies will never
    /// land, and one that still does carries a token no read on its way
    /// has, so it finishes nothing. Each is asked for again on the new link
    /// with all it was sent to do: a first read as a first read, and a check of
    /// the view past the cache as such a check.
    pub fn relinked(&mut self) {
        for flight in &mut self.flights {
            let Some(lost) = flight.sending.take() else {
                continue;
            };
            let template = matches!(lost.read, Read::Template(_));
            if !lost.refresh {
                self.attempted.remove(&lost.read);
            } else if template {
                self.retry_template = true;
            } else {
                flight.asked = true;
            }
            if matches!(lost.read, Read::Detail(..)) {
                self.detail_read = None;
            }
            self.uncached |= lost.uncached;
        }
    }

    /// Whether the page's first reads are still to be sent or on their way:
    /// what the page waits for before it draws. A refresh never counts.
    pub fn reading(&self, display: &ToolDisplay) -> bool {
        self.flights
            .iter()
            .any(|flight| flight.sending.as_ref().is_some_and(|sent| !sent.refresh))
            || self
                .first_reads(display)
                .iter()
                .any(|read| !self.attempted.contains(read))
    }

    /// The last failure of each kind of read, until a later read of that
    /// kind succeeds.
    pub fn errors(&self) -> impl Iterator<Item = &str> {
        self.flights
            .iter()
            .filter_map(|flight| flight.error.as_deref())
    }

    /// Whether what the call's page shows can still change: its view
    /// has a page whose template is held, and the call's record and detail are
    /// not both settled. Of a call that names its stored query
    /// ([`super::reads_stored_query`]) only the record counts.
    pub fn can_change(&self, display: &ToolDisplay) -> bool {
        let Some(PinView::View(view)) = display.pin(&self.call.pin) else {
            return false;
        };
        if super::reads_stored_query(display, &self.call) {
            return !display.record_settled(&self.chat, &self.call.key);
        }
        let page = view
            .page
            .as_ref()
            .and_then(|digest| display.kept_template(digest));
        page.is_some_and(|template| matches!(template.profile, occipital_lang::Profile::ToolPage))
            && !(display.record_settled(&self.chat, &self.call.key)
                && display.detail_settled(&self.chat, &self.call.key))
    }
}

/// Whether the call's view has a page: only then is its detail read for it.
fn has_page(display: &ToolDisplay, call: &Call) -> bool {
    matches!(display.pin(&call.pin), Some(PinView::View(view)) if view.page.is_some())
}

fn final_detail(display: &ToolDisplay, chat: &Key, call: &str) -> bool {
    display.detail_settled(chat, call)
        && display
            .kept_detail(chat, call)
            .is_some_and(|detail| !detail.is_null())
}

fn has_detail(display: &ToolDisplay, chat: &Key, call: &str) -> bool {
    display
        .record(chat, call)
        .is_some_and(|record| record.detail)
}

#[cfg(test)]
mod tests;
