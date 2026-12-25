//! When an opened call's page reads its provider's data again. One
//! [`Opening`] is kept for each time a window opens a pinned call, from the
//! first reads its page needs to every later one a watch notice asks for.
//!
//! The rules, all decided here and nowhere else:
//!
//! - At most one read of each kind (views, template, records, detail) is on
//!   its way. A notice that arrives before a read of its kind is sent is
//!   answered by that read; one that arrives while the read is on its way
//!   asks for exactly one more read of that kind once the reply lands.
//! - A `callKeys` notice naming the call, or naming none (the frame a watch
//!   opens with, and its catch-up), asks for the records and for a detail
//!   that is not final. Each such notice counts, even when its bytes are
//!   those of an earlier one: a watch names a call again because the call
//!   gained something.
//! - Records are not read again once the record and its completion are both
//!   held, unless the view of the call's pin grew: then they are read once
//!   more under the new view, after any read sent under the old one has
//!   landed. The detail is not read again once a final one is held.
//! - A `{callKey, liveSeq}` notice asks only for the detail, and only when
//!   its seq is above the highest one already asked for or held.
//! - A `pins` notice naming the call's pin asks for its view again.
//! - Records that newly say a detail can be read ask for the detail. A
//!   detail read already on its way answers them, unless it comes back
//!   holding no detail; one that fails asks for nothing more.
//! - A selection that comes back to its page ([`Opening::reentered`]), and
//!   a link that is replaced ([`Opening::relinked`]), ask again.
//! - A call with no page has none of its records or detail read, but for
//!   one kind: a resumed web search whose view words its stored query
//!   ([`super::reads_stored_query`]). Opening it asks once for its records,
//!   as a refresh, so the page never waits for them and their failure
//!   only leaves the query unnamed. Notices ask for them again, as for a
//!   page, until its record is settled under the view held. Its detail is
//!   never read.
//! - Nothing else asks for a read: not a failure, an absent detail, a reply
//!   behind what was asked for, nor a watch that ends or is refused. So a
//!   watch that ends cleanly and opens again costs exactly the one catch-up
//!   its opening frame asks for.
//!
//! Whether a window still listens to a watch for the call is
//! [`Opening::listening`]; which chats get a watch is
//! [`crate::wire::tool_display::live_watch_plan`].

use std::collections::HashSet;

use serde_json::Value;

use crate::wire::tool_display::{Call, LiveFrame, Notice, PinView, Read, Sent, ToolDisplay};
use crate::wire::transcript::Key;

/// A read [`Opening::due`] hands out, to be sent now.
#[derive(Clone, Debug, PartialEq)]
pub struct Dispatch {
    pub read: Read,
    /// Given back to [`Opening::landed`] with the reply. A reply lands only
    /// with the token of the read of its kind still on its way.
    pub token: Sent,
    /// The read refreshes what the opening has already read once, or reads
    /// what the page does not draw: a resumed search's stored query. Its
    /// failure is kept apart ([`Opening::errors`]) and should not replace
    /// content the page already draws.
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
    Records,
    Detail,
}

impl Kind {
    fn of(read: &Read) -> Self {
        match read {
            Read::Views(..) => Self::Views,
            Read::Template(..) => Self::Template,
            Read::Records(..) => Self::Records,
            Read::Detail(..) => Self::Detail,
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
    /// It reads the records again because the view of the pin grew.
    grown: bool,
}

/// The reads of one kind.
#[derive(Default)]
struct Flight {
    sending: Option<OnItsWay>,
    /// A notice asked for a read of this kind that no read sent since
    /// answers.
    asked: bool,
    /// The records said a detail can be read while this kind's read was
    /// on its way. That read answers it, unless it comes back holding no
    /// detail: it was then served before the detail was stored.
    announced: bool,
    /// The last failure of this kind, until a read of the kind succeeds.
    error: Option<String>,
}

/// One window's opening of a pinned call, with the reads its page makes.
pub struct Opening {
    chat: Key,
    call: Call,
    flights: [Flight; 4],
    /// The first reads handed out, so a failed or absent one is not asked
    /// for again in this opening.
    attempted: HashSet<Read>,
    /// The highest live seq a notice asked the detail for.
    asked_seq: Option<u64>,
    /// The view of the call's pin grew, and no records read was sent since.
    grown: bool,
    /// The next views read must not be answered from a cache.
    uncached: bool,
    /// The page's template, missing after its first read failed, is asked
    /// for once more ([`Self::reentered`]).
    retry_template: bool,
    /// The records of a call that reads its stored query were asked for
    /// once, as it opened ([`super::reads_stored_query`]).
    query_asked: bool,
}

impl Opening {
    pub fn new(chat: Key, call: Call) -> Self {
        Self {
            chat,
            call,
            flights: Default::default(),
            attempted: HashSet::new(),
            asked_seq: None,
            grown: false,
            uncached: false,
            retry_template: false,
            query_asked: false,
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
    /// one is not asked for twice, as one this opening made is not.
    pub fn read_before(&mut self, read: Read) {
        self.attempted.insert(read);
    }

    /// The reads to send now: the first reads the page still lacks
    /// ([`super::reads`]), each once, then those notices asked for, and the
    /// records of a call that reads its stored query, once as it opens. Each
    /// is numbered by `display`, so a late reply can't replace a newer one.
    pub fn due(&mut self, display: &mut ToolDisplay) -> Vec<Dispatch> {
        let mut due = Vec::new();
        for read in super::reads(display, &self.chat, &self.call) {
            let kind = Kind::of(&read);
            if self.attempted.contains(&read) || self.flight(kind).sending.is_some() {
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
        if self.flight(Kind::Views).asked && self.flight(Kind::Views).sending.is_none() {
            let held = match display.pin(&self.call.pin) {
                Some(PinView::View(view)) => {
                    [(self.call.pin.clone(), view.template_revision)].into()
                }
                _ => Default::default(),
            };
            let read = Read::Views(vec![self.call.pin.clone()], held);
            due.push(self.send(display, read, true));
        }
        let page = has_page(display, &self.call);
        let query = !page && super::reads_stored_query(display, &self.call);
        if query && !std::mem::replace(&mut self.query_asked, true) {
            self.flight(Kind::Records).asked = true;
        }
        if page || query {
            let records = self.flight(Kind::Records);
            if records.asked && records.sending.is_none() {
                records.asked = false;
                let held = if page {
                    final_records(display, &self.chat, &self.call.key)
                } else {
                    display.record_settled(&self.chat, &self.call.key)
                };
                if self.grown || !held {
                    let read = Read::Records(self.chat.clone(), vec![self.call.key.clone()]);
                    due.push(self.send(display, read, true));
                }
            }
        }
        if page {
            let detail = self.flight(Kind::Detail);
            if detail.asked && detail.sending.is_none() {
                detail.asked = false;
                if !final_detail(display, &self.chat, &self.call.key) {
                    let read = Read::Detail(self.chat.clone(), self.call.key.clone());
                    due.push(self.send(display, read, true));
                }
            }
        }
        due.sort_by_key(|dispatch| Kind::of(&dispatch.read) as usize);
        due
    }

    fn send(&mut self, display: &mut ToolDisplay, read: Read, refresh: bool) -> Dispatch {
        let kind = Kind::of(&read);
        let token = display.sending();
        let uncached = kind == Kind::Views && std::mem::take(&mut self.uncached);
        let grown = kind == Kind::Records && std::mem::take(&mut self.grown);
        let flight = self.flight(kind);
        flight.sending = Some(OnItsWay {
            read: read.clone(),
            token,
            refresh,
            uncached,
            grown,
        });
        // A notice that came before this read is answered by it.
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
        let kind = Kind::of(read);
        let flight = self.flight(kind);
        if !flight
            .sending
            .as_ref()
            .is_some_and(|sent| sent.read == *read && sent.token == token)
        {
            return Vec::new();
        }
        flight.sending = None;
        let held_revision = revision(display, &self.call.pin);
        let announced = has_detail(display, &self.chat, &self.call.key);
        let failed = result.is_err();
        let failure = result.as_ref().err().cloned();
        let errors = display.land_sent(read, token, result);
        let readable = !failed && errors.is_empty();
        self.flight(kind).error = failure.or_else(|| errors.first().cloned());
        match kind {
            Kind::Views
                if held_revision.is_some_and(|before| {
                    revision(display, &self.call.pin).is_some_and(|after| after > before)
                }) =>
            {
                // The grown view may declare a member the held record was
                // served without, so the records are read once more. A read
                // already on its way was asked under the older view: its
                // reply lands as it is, and the new read follows it.
                display.reread(&self.chat, &self.call.key);
                self.grown = true;
                self.flight(Kind::Records).asked = true;
            }
            Kind::Records
                if !announced
                    && has_detail(display, &self.chat, &self.call.key)
                    && !final_detail(display, &self.chat, &self.call.key) =>
            {
                // The records now say a detail can be read. A detail read
                // already on its way may answer that: the detail is asked
                // for again only if that read comes back holding none, as
                // it was served before the detail was stored. If it fails,
                // nothing more is asked for, as after any failed read.
                let detail = self.flight(Kind::Detail);
                if detail.sending.is_some() {
                    detail.announced = true;
                } else {
                    detail.asked = true;
                }
            }
            Kind::Detail => {
                let behind = readable && !final_detail(display, &self.chat, &self.call.key);
                let detail = self.flight(Kind::Detail);
                if std::mem::take(&mut detail.announced) && behind {
                    detail.asked = true;
                }
            }
            _ => {}
        }
        errors
    }

    /// Takes one frame of the chat's live watch.
    pub fn notice(&mut self, display: &ToolDisplay, frame: &LiveFrame) {
        match frame {
            LiveFrame::Notice(Notice::Calls(calls))
                if calls.is_empty() || calls.contains(&self.call.key) =>
            {
                self.flight(Kind::Records).asked = true;
                self.flight(Kind::Detail).asked = true;
            }
            LiveFrame::Notice(Notice::Pins(pins)) if pins.contains(&self.call.pin) => {
                self.flight(Kind::Views).asked = true;
            }
            LiveFrame::Live { call, seq } if *call == self.call.key => {
                if final_detail(display, &self.chat, &self.call.key) {
                    return;
                }
                let held = display
                    .kept_live(&self.chat, &self.call.key)
                    .and_then(|live| live.get("seq"))
                    .and_then(Value::as_u64);
                if self.asked_seq.max(held).is_none_or(|mark| *seq > mark) {
                    self.asked_seq = Some(*seq);
                    self.flight(Kind::Detail).asked = true;
                }
            }
            _ => {}
        }
    }

    /// The selection came back to its page after a gap while what it showed
    /// was not final: its view is read again past any cached answer, and its
    /// records and detail as a notice would ask for them. A page template
    /// whose first read failed, and is not on its way, is asked for once
    /// more; one held, or written for a catalog this build does not draw, is
    /// not. An ordinary open of a call is a new [`Opening`] and asks for
    /// none of this.
    pub fn reentered(&mut self) {
        self.uncached = true;
        for kind in [Kind::Views, Kind::Records, Kind::Detail] {
            self.flight(kind).asked = true;
        }
        if self.flight(Kind::Template).sending.is_none() {
            self.retry_template = true;
        }
    }

    /// The link the reads went over was replaced. Their replies will never
    /// land, and one that still does carries a token no read on its way
    /// has, so it finishes nothing. Each is asked for again on the new link
    /// with all it was sent to do: a first read as a first read, a check of
    /// the view past the cache as such a check, and the records read a
    /// grown view asked for even when the records are final.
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
            }
            // A first read also answered any notice that came before it.
            flight.asked |= !template || std::mem::take(&mut flight.announced);
            self.uncached |= lost.uncached;
            self.grown |= lost.grown;
        }
    }

    /// Whether the page's first reads are still to be sent or on their way:
    /// what the page waits for before it draws. A refresh never counts.
    pub fn reading(&self, display: &ToolDisplay) -> bool {
        self.flights
            .iter()
            .any(|flight| flight.sending.as_ref().is_some_and(|sent| !sent.refresh))
            || super::reads(display, &self.chat, &self.call)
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

    /// Whether the call's page still wants to hear what changes: its view
    /// has a page whose template is held, and what the page reads is not
    /// all final yet. That is the record and a final detail, and, while the
    /// record's outcome is `held`, its completion too. How long ago the call
    /// finished changes nothing here: a late detail or completion is still
    /// taken. A call that reads its stored query
    /// ([`super::reads_stored_query`]) listens until its record is settled.
    pub fn listening(&self, display: &ToolDisplay) -> bool {
        let Some(PinView::View(view)) = display.pin(&self.call.pin) else {
            return false;
        };
        // A resumed search wants to hear of its record until one is settled
        // under the view held; it has no detail to wait for.
        if super::reads_stored_query(display, &self.call) {
            return !display.record_settled(&self.chat, &self.call.key);
        }
        let page = view
            .page
            .as_ref()
            .and_then(|digest| display.kept_template(digest));
        if !page
            .is_some_and(|template| matches!(template.profile, occipital_lang::Profile::ToolPage))
        {
            return false;
        }
        let record = display.record(&self.chat, &self.call.key);
        let done = record.is_some_and(|record| {
            record.record.as_ref().is_some_and(|value| {
                value.get("outcome").and_then(Value::as_str) != Some("held")
                    || record.completion.is_some()
            })
        });
        !(done && final_detail(display, &self.chat, &self.call.key))
    }
}

/// Whether the call's view has a page: only then is its detail read for it,
/// and its records too, but for a call that reads its stored query.
fn has_page(display: &ToolDisplay, call: &Call) -> bool {
    matches!(display.pin(&call.pin), Some(PinView::View(view)) if view.page.is_some())
}

fn revision(display: &ToolDisplay, pin: &str) -> Option<u64> {
    match display.pin(pin) {
        Some(PinView::View(view)) => Some(view.template_revision),
        _ => None,
    }
}

fn final_records(display: &ToolDisplay, chat: &Key, call: &str) -> bool {
    display
        .record(chat, call)
        .is_some_and(|record| record.record.is_some() && record.completion.is_some())
}

fn final_detail(display: &ToolDisplay, chat: &Key, call: &str) -> bool {
    display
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
