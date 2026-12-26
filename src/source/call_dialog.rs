//! Reads for the selected call and its nearby calls, owned by the open reader.

use rune::Tx;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, mpsc};
use std::time::Instant;

use alfonso_chat::list::messages::Messages;
use alfonso_chat::list::shared::{Entry, State as EntryState};
use alfonso_core::{
    context_parts::{Part, Row},
    panes::{
        call_dialog::{
            self as rules, CallId,
            cache::{Cache, CallAnswer, CallKey, ReadAhead},
            page::{self, refresh::Opening},
        },
        call_view::{self, Body, aft},
    },
    step_log::ExactRead,
    wire::{
        Op,
        conn::Conn,
        plan_view,
        tool_display::{self, Read, ToolDisplay},
        transcript::{self, ExactMessage, Key, ReadError},
    },
};

use super::{Live, reach::Reached};
use crate::shown::ShownBy;
use crate::state::Which;
use crate::{
    chat::subject::Subject,
    dialog::{Dialog, call},
    state::App,
};

mod driver;
pub(crate) mod named_reads;
mod opened_page;
pub(crate) mod running;
#[cfg(all(test, tests_in = "source"))]
mod running_tests;
mod search_titles;
#[cfg(all(test, tests_in = "source"))]
mod search_titles_tests;
pub(crate) use search_titles::{Searches, Stamp as SearchStamp, dialog_heads, list_titles};
pub(crate) mod shell;
use driver::{Driver, Input};
pub(crate) use opened_page::CallLink;
pub(crate) use opened_page::Over;
use opened_page::{Flight, Following, Route};
#[cfg(all(test, tests_in = "source"))]
mod cache_tests;
mod selected;

type Answer<T, E = String> = Result<T, E>;
type TimedAnswer<T, E, Timing> = (Answer<(T, usize), E>, Timing);

mod timing;
pub(crate) use timing::Visit;
use timing::{Cost, Measurements};

pub(crate) struct Job<T, E> {
    live: Option<mpsc::Receiver<TimedAnswer<T, E, f64>>>,
    task: Option<tokio::task::JoinHandle<()>>,
    permit: Option<tokio::sync::OwnedSemaphorePermit>,
    #[cfg(test)]
    recorded: Option<(mpsc::Receiver<Answer<T, E>>, f64)>,
}

impl<T, E> Drop for Job<T, E> {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

impl<T, E: From<&'static str>> Job<T, E> {
    fn take(&self, _now: f64) -> Option<TimedAnswer<T, E, Cost>> {
        #[cfg(test)]
        if let Some((rx, start)) = &self.recorded {
            return receive(rx).map(|answer| {
                (
                    answer.and_then(|answer| answer.map(|data| (data, 0))),
                    Cost::Read(_now - start),
                )
            });
        }
        receive(self.live.as_ref().expect("live receiver")).map(|answer| match answer {
            Ok((answer, elapsed)) => (answer, Cost::Read(elapsed)),
            Err(error) => (Err(error), Cost::Read(0.)),
        })
    }
}

fn receive<T, E: From<&'static str>>(rx: &mpsc::Receiver<T>) -> Option<Result<T, E>> {
    match rx.try_recv() {
        Ok(answer) => Some(Ok(answer)),
        Err(mpsc::TryRecvError::Empty) => None,
        Err(mpsc::TryRecvError::Disconnected) => Some(Err("The read stopped.".into())),
    }
}

#[derive(Default)]
pub(crate) enum Pending<T, E = String> {
    #[default]
    Queued,
    Reading(Job<T, E>),
    Answer(Answer<T, E>),
}

impl<T, E: From<&'static str>> Pending<T, E> {
    fn take(&mut self, now: f64) -> Option<(usize, Cost)> {
        let Self::Reading(job) = self else {
            return None;
        };
        let (answer, cost) = job.take(now)?;
        let bytes = answer.as_ref().map_or(0, |(_, bytes)| *bytes);
        *self = Self::Answer(answer.map(|(data, _)| data));
        Some((bytes, cost))
    }

    fn promote(&mut self) {
        if let Self::Reading(job) = self {
            job.permit = None;
        }
    }
}

/// The requests that can leave the reader. No operation here can change a call.
#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Request {
    Context(Key),
    Exact(Key, u64, String),
    Page(Read),
    /// A named read of the page the View shows, as it would be sent.
    Named(Op, serde_json::Value),
}

#[cfg(test)]
pub(crate) enum Recorded {
    Context(Request, mpsc::Sender<Answer<Arc<Part>>>),
    Exact(Request, mpsc::Sender<Answer<ExactMessage, ReadError>>),
    Page(Request, mpsc::Sender<Answer<Vec<u8>>>),
    /// Answered with what the module would return, refusals typed as the
    /// connection gives them.
    Named(
        Request,
        mpsc::Sender<Result<Vec<u8>, subc_client_rs::CallError>>,
    ),
    ShellOutput(
        String,
        alfonso_core::wire::shells::Offsets,
        tokio::sync::mpsc::UnboundedSender<alfonso_core::wire::shells::OutputFrame>,
    ),
}

#[derive(Default)]
pub(crate) struct Reads {
    pub context: Pending<Arc<Part>>,
    pub display: ToolDisplay,
    pub exact: Option<ExactRead>,
    exact_size: Option<usize>,
    exact_job: Option<Pending<ExactMessage, ReadError>>,
    /// The call's message as the chat held it when its whole read was last
    /// asked for, and whether another message followed it.
    asked_when: Option<(transcript::Message, bool)>,
    attempted: HashSet<Read>,
    pages: HashMap<Read, Pending<Vec<u8>>>,
    kept_pages: Vec<(Read, Arc<[u8]>)>,
    measurements: Measurements,
    context_cost: Option<Cost>,
    published: bool,
    pub(crate) shell: Option<shell::Following>,
    pub errors: Vec<String>,
    /// Recorded scenes and saved transcripts do not start live requests.
    pub offline: bool,
    /// The call's message isn't stored: its reply is still being written.
    /// The whole message can't be read until then, so the dialog draws what
    /// the chat's list has instead of waiting for it.
    pub(crate) unstored: bool,
    /// The page reads of the call the window shows, or is about to show,
    /// from its first reads to each one that a change of the call asks for, as
    /// this one opening of the call decides them. A call read ahead makes
    /// its first page reads without one, through `attempted` and `pages`.
    pub(crate) opening: Option<Opening>,
    /// The named reads of the page the window's View shows, for as long as
    /// it shows that page of this stored call ([`named_reads`]).
    pub(crate) named: Option<named_reads::NamedReads>,
    /// The reads the opening handed out that have not landed.
    flights: Vec<Flight>,
    /// The link those reads went over.
    route: Option<Route>,
    /// The version and the state of the call's entry in the chat's list when what
    /// is recorded of the call was last taken from it.
    entry: Option<(u64, EntryState)>,
    /// Whether the call's page was in sight, and went out of it since while it could
    /// still change.
    following: Following,
    /// The call was last seen while its page could still change
    /// ([`CallAnswer::provisional`]): the first opening of these reads
    /// checks what it holds again ([`Opening::reentered`]).
    reenter: bool,
}

impl Reads {
    pub(crate) fn promote(&mut self) {
        if let Some(job) = &mut self.exact_job {
            job.promote();
        }
        for job in self.pages.values_mut() {
            job.promote();
        }
    }

    pub(crate) fn keep_context_from(&mut self, other: &mut Self) {
        self.context = std::mem::take(&mut other.context);
        self.context_cost = other.context_cost.take();
    }

    /// Reads made while the call was read ahead, which the window now steps
    /// to. When what they found could still change
    /// ([`CallAnswer::provisional`]), the call is checked again once it
    /// opens, as a call opened again after a gap is: a read made ahead of
    /// time must not hold the page to what it found then.
    pub(crate) fn recheck_if_provisional(
        &mut self,
        cache: &mut Cache,
        chat: &Key,
        id: &CallId,
        part: &transcript::Part,
    ) {
        self.reenter |= cache
            .call(chat, &CallKey::of(id, part))
            .is_some_and(|answer| answer.provisional);
    }

    pub(crate) fn share_message_from(
        &mut self,
        other: &mut Self,
        id: &CallId,
        part: &transcript::Part,
    ) {
        if self.exact.is_some() {
            return;
        }
        if let Some(exact) = other.exact_message()
            && exact.unavailable.is_none()
            && id
                .in_whole(part, &exact.message)
                .is_some_and(rules::has_ended)
        {
            self.exact = other.exact.clone();
            self.exact_size = other.exact_size;
            self.measurements
                .set(Op::OccipitalTranscriptPage, Cost::Cache);
        } else if other.exact_job.is_some() {
            self.exact_job = other.exact_job.take();
            self.exact = Some(ExactRead::Reading);
        }
    }

    pub(crate) fn live_shell(&self) -> Option<aft::LiveShell<'_>> {
        self.shell.as_ref()?.view()
    }

    /// What the dialog knows of the shell row the open call follows: the
    /// row, or that it is awaited; `None` when the call follows none, or
    /// the command list answered without it.
    pub(crate) fn shell_row(&self) -> Option<aft::ShellRow<'_>> {
        self.shell
            .as_ref()
            .filter(|shell| shell.page_target().is_none())?
            .row()
    }

    #[cfg(test)]
    pub(crate) fn page_shell_row(&self) -> Option<aft::ShellRow<'_>> {
        self.shell.as_ref()?.row()
    }

    /// Starts following the shell row the call follows, if it follows one,
    /// so that its first draw already awaits that row instead of showing
    /// what the runner says of the call.
    pub(crate) fn follow_row(&mut self, chat: &Key, id: &CallId, part: &transcript::Part) {
        if self.shell.is_some() || self.offline {
            return;
        }
        if let Some(launch) = shell::plan(chat, id, part, self) {
            let launch = launch.map(str::to_owned);
            self.shell = shell::begin(chat, id, part, self.exact.as_ref(), launch.as_deref());
        }
    }

    pub(crate) fn pause_shell(&mut self) {
        if let Some(shell) = &mut self.shell {
            shell.pause();
        }
    }

    /// Whether a first read of the page is on its way. A later one
    /// is not: what the page holds already draws meanwhile.
    pub fn reading_page(&self) -> bool {
        !self.pages.is_empty() || self.flights.iter().any(Flight::first)
    }

    /// Whether reads of the open call's provider page are still due: on
    /// their way, or not yet started by the next poll. A read that has
    /// answered or failed is not due again for this call.
    pub(crate) fn page_due(&self, chat: &Key, call: &tool_display::Call) -> bool {
        if self.reading_page() {
            return true;
        }
        match &self.opening {
            Some(opening) if opened_page::same_call(opening.call(), call) => {
                opening.reading(&self.display)
            }
            _ => page::reads(&self.display, chat, call)
                .iter()
                .any(|read| !self.attempted.contains(read)),
        }
    }

    pub(crate) fn wait_in_scene(&mut self) {
        self.offline = true;
        self.pages
            .insert(Read::Template(String::new()), Pending::Queued);
    }

    pub fn exact_message(&self) -> Option<&ExactMessage> {
        match &self.exact {
            Some(ExactRead::Answer(Ok(exact))) => Some(exact),
            _ => None,
        }
    }

    /// Whether to ask for the call's whole message again: the last answer
    /// said its output wasn't stored yet, and since that was asked the
    /// chat's copy of the message changed or another message followed it.
    /// An output that is never stored is asked for only at such a change.
    fn output_may_be_stored(&mut self, message: &transcript::Message, followed: bool) -> bool {
        let waits = self
            .exact_message()
            .is_some_and(|exact| exact.unavailable.is_some());
        if self.exact_job.is_some() || self.exact.is_some() && !waits {
            return false;
        }
        let same = self
            .asked_when
            .as_ref()
            .is_some_and(|(asked, had)| *had == followed && asked == message);
        if same {
            return false;
        }
        self.asked_when = Some((message.clone(), followed));
        waits
    }

    /// Whether the open call's whole message is still being read, or is
    /// about to be. A view built before it lands could be replaced by the
    /// one built after. A call not yet stored has no whole read coming, so
    /// nothing is waited for.
    pub(crate) fn reading_whole(&self) -> bool {
        matches!(self.exact, Some(ExactRead::Reading))
            || !self.offline && !self.unstored && self.exact.is_none()
    }

    /// Whether the call's result may still come with a read of its message that
    /// is on its way.
    pub(crate) fn reads_the_result(&self) -> bool {
        self.reading_whole() || self.exact_job.is_some()
    }

    /// A complete transcript adapter can draw before optional reads finish,
    /// but a provisional view must wait for the data that replaces it.
    pub(crate) fn ready_to_draw(
        &self,
        chat: &Key,
        (id, part, runs): (&CallId, &transcript::Part, bool),
        now: u64,
        zone: alfonso_core::clock::Zone,
    ) -> bool {
        if self.ready(chat, part) {
            return true;
        }
        let Some(raw) = rules::raw(id, part, self.exact.as_ref()) else {
            return false;
        };
        let pictured = self
            .exact_message()
            .and_then(|exact| id.in_whole(part, &exact.message))
            .unwrap_or(part);
        let key = match pictured {
            transcript::Part::Tool { call_key, .. } => call_key.as_deref(),
            _ => None,
        };
        let pinned = tool_display::Call::of(part);
        let body = call_view::choose_with_shell(
            &call_view::Call {
                part: pictured,
                author: None,
                raw: &raw,
                record: key.and_then(|key| self.display.record(chat, key)),
                detail: key.and_then(|key| self.display.kept_detail(chat, key)),
                runs,
                now,
                zone,
                reading_whole: self.reading_whole(),
                // The dialog waits only for how the page looks, not for its times.
                counted: false,
                page_reading: pinned
                    .as_ref()
                    .is_some_and(|call| self.page_due(chat, call)),
                name_of: &|_| None,
            },
            self.shell_row(),
            || {
                page::evaluated(
                    &self.display,
                    chat,
                    pinned.as_ref()?,
                    self.exact_message(),
                    now,
                    &alfonso_core::analytics::spend::zone(),
                )
            },
        );
        body != Body::Reading
    }

    pub(crate) fn ready(&self, chat: &Key, part: &transcript::Part) -> bool {
        self.offline
            || matches!(self.exact, Some(ExactRead::Answer(_)))
                && self.exact_job.is_none()
                && tool_display::Call::of(part).is_none_or(|call| !self.page_due(chat, &call))
    }

    /// Seed a foreground or background read without sending anything. Keep
    /// a complete running snapshot separate from the work refreshing it.
    pub(crate) fn prepare(
        s: &mut App,
        chat: &Key,
        entry: &str,
        (id, part): (&CallId, &transcript::Part),
    ) -> (Self, Option<Self>) {
        let held = s.data.exact_steps.of(chat, &id.message).cloned();
        if s.data.chat_refused(chat) {
            return (Self::default(), None);
        }
        let list = ShownBy::peek(&s.data.chat_lists).held(chat);
        let entry = list.and_then(|list| list.entry(entry));
        Self::prepare_cached(&mut s.data.call_cache, held, chat, (id, part, entry))
    }

    fn prepare_cached(
        cache: &mut Cache,
        held: Option<ExactRead>,
        chat: &Key,
        (id, part, entry): (&CallId, &transcript::Part, Option<&Entry>),
    ) -> (Self, Option<Self>) {
        // Whether a detail is read depends on what is recorded of the call.
        let fresh = || {
            let mut reads = Self::default();
            if let Some(entry) = entry {
                reads.take_entry(chat, entry);
            }
            reads
        };
        let mut reads = fresh();
        let mut answer = cache.call(chat, &CallKey::of(id, part)).unwrap_or_default();
        if answer.exact.is_none() {
            answer.exact = cache.exact(chat, &id.message);
        }
        // A call last seen while it could still change is checked again
        // past this cache, however it is opened now.
        let reenter = answer.provisional;
        reads.seed_pages(cache, chat, part, &answer.pages);
        let needs_refresh = answer.needs_refresh(id, part);
        if let Some((exact, bytes)) = answer.exact
            && id.in_whole(part, &exact.message).is_some()
        {
            reads.exact = Some(ExactRead::Answer(Ok(exact)));
            reads.exact_size = Some(bytes);
            reads
                .measurements
                .set(Op::OccipitalTranscriptPage, Cost::Cache);
        }
        if needs_refresh {
            if answer.complete && reads.ready(chat, part) {
                let mut refresh = fresh();
                refresh.seed_pages(cache, chat, part, &[]);
                refresh.reenter = reenter;
                return (reads, Some(refresh));
            }
            reads.exact = None;
            reads.exact_size = None;
            // What the page read while the call ran does not become final just
            // because the next exact read says the call has ended.
            reads = fresh();
            reads.seed_pages(cache, chat, part, &[]);
        }
        if reads.exact.is_none()
            && let Some(ExactRead::Answer(Ok(exact))) = held
            && exact.unavailable.is_none()
            && id
                .in_whole(part, &exact.message)
                .is_some_and(rules::has_ended)
        {
            reads.exact = Some(ExactRead::Answer(Ok(exact)));
            reads
                .measurements
                .set(Op::OccipitalTranscriptPage, Cost::Cache);
        }
        reads.published = needs_refresh && reads.ready(chat, part);
        reads.reenter = reenter;
        (reads, None)
    }

    fn seed_pages(
        &mut self,
        cache: &mut Cache,
        chat: &Key,
        part: &transcript::Part,
        pages: &[(Read, Arc<[u8]>)],
    ) {
        let Some(call) = tool_display::Call::of(part) else {
            return;
        };
        // The views reply can reveal the template and the detail.
        for _ in 0..2 {
            for read in page::reads(&self.display, chat, &call) {
                if let Some(bytes) = cache.page(chat, &read).or_else(|| {
                    pages
                        .iter()
                        .find(|(key, _)| *key == read)
                        .map(|(_, bytes)| bytes.clone())
                }) {
                    let errors = self.display.land_bytes(&read, Ok(&bytes));
                    if !errors.is_empty() {
                        // A kept answer that no longer lands counts as
                        // none: the read is made again.
                        continue;
                    }
                    self.after_landing(cache, chat, &read, Ok(bytes), errors, true);
                    self.attempted.insert(read.clone());
                    self.measurements.page(&read, Cost::Cache);
                }
            }
        }
    }

    /// Takes what the call's entry says is recorded of the call, when the entry is
    /// another version than the last time, and tells the page's reads. True when it
    /// says something else.
    fn take_entry(&mut self, chat: &Key, entry: &Entry) -> bool {
        let version = Some((entry.rev, entry.state));
        let was = std::mem::replace(&mut self.entry, version);
        if was == version {
            return false;
        }
        let key = entry.content.get("callKey").and_then(|key| key.as_str());
        let records = tool_display::entry_records(&entry.content);
        let mut changed = false;
        if let (Some(key), Some(records)) = (key, records) {
            changed = self.display.land_entry(chat, key, records);
            // The next window that opens this call begins with it.
            let read = Read::Records(chat.clone(), vec![key.to_owned()]);
            if changed && let Some(accepted) = self.display.accepted(&read) {
                self.keep_answer(&read, accepted.into());
            }
        }
        if let Some(opening) = &mut self.opening {
            opening.entry_changed();
        }
        let ended = was.is_some_and(|(_, was)| was != entry.state);
        if (changed || ended)
            && let Some(named) = &mut self.named
        {
            named.call_changed();
        }
        self.published &= !changed;
        changed
    }

    fn seed_whole(&mut self, cache: &mut Cache, chat: &Key, id: &CallId, part: &transcript::Part) {
        if let Some((exact, size)) = cache.exact(chat, &id.message)
            && id
                .in_whole(part, &exact.message)
                .is_some_and(rules::has_ended)
        {
            self.exact = Some(ExactRead::Answer(Ok(exact)));
            self.exact_size = Some(size);
            self.measurements
                .set(Op::OccipitalTranscriptPage, Cost::Cache);
        }
    }

    fn land_page(&mut self, cache: &mut Cache, chat: &Key, read: &Read, answer: Answer<Arc<[u8]>>) {
        let errors = match &answer {
            Ok(bytes) => self.display.land_bytes(read, Ok(bytes)),
            Err(_) => Vec::new(),
        };
        self.after_landing(cache, chat, read, answer, errors, true);
    }

    /// What a page read leaves once its reply landed in the display, which
    /// reported `errors` of it. `first` is whether it was one of the page's
    /// first reads, whose failure the dialog shows. A refresh's failure is
    /// kept by the opening alone, so what the page already draws stays.
    fn after_landing(
        &mut self,
        cache: &mut Cache,
        chat: &Key,
        read: &Read,
        answer: Answer<Arc<[u8]>>,
        errors: Vec<String>,
        first: bool,
    ) {
        self.published = false;
        for error in &errors {
            alfonso_core::log_line!("call view: {error}");
        }
        match answer {
            Ok(_) if !errors.is_empty() => {
                if first {
                    self.errors.push(
                        concat!(
                            alfonso_core::module_name!(OCCIPITAL),
                            " returned a view this app cannot read."
                        )
                        .into(),
                    );
                }
            }
            Ok(bytes) => self.keep(cache, chat, read, bytes),
            Err(error) => {
                if first {
                    self.errors.push(error);
                }
            }
        }
    }

    /// Keeps what a reply settled for the call's next open: what the
    /// display accepted of it ([`ToolDisplay::accepted`]), never the body
    /// itself. A detail read while the call ran and a late body that says no detail
    /// is kept are left out; an open that can't rebuild the page from what is kept reads it
    /// again.
    fn keep(&mut self, cache: &mut Cache, chat: &Key, read: &Read, bytes: Arc<[u8]>) {
        match read {
            Read::Template(digest) => {
                if self.display.kept_template(digest).is_some() {
                    cache.keep_page(chat, read, bytes);
                }
            }
            Read::Views(..) => {
                if let Some(accepted) = self.display.accepted(read) {
                    cache.keep_page(chat, read, accepted.into());
                }
            }
            Read::Detail(..) => {
                if let Some(accepted) = self.display.accepted(read) {
                    self.keep_answer(read, accepted.into());
                }
            }
            // No page reads them.
            Read::Records(..) => {}
        }
    }

    /// A newer reply to the same read takes the older one's place.
    fn keep_answer(&mut self, read: &Read, bytes: Arc<[u8]>) {
        self.kept_pages.retain(|(kept, _)| kept != read);
        self.kept_pages.push((read.clone(), bytes));
    }

    fn publish(
        &mut self,
        cache: &mut Cache,
        chat: &Key,
        (id, part, runs): (&CallId, &transcript::Part, bool),
    ) {
        if self.published {
            return;
        }
        self.published = true;
        let exact = match &self.exact {
            Some(ExactRead::Answer(Ok(exact))) if exact.unavailable.is_none() => {
                self.exact_size.map(|size| (exact.clone(), size))
            }
            _ => None,
        };
        let complete = self.ready(chat, part)
            && exact.is_some()
            && self.errors.is_empty()
            // A refresh that failed leaves what it was to read unread.
            && self
                .opening
                .as_ref()
                .is_none_or(|opening| opening.errors().next().is_none())
            && tool_display::Call::of(part)
                .is_none_or(|call| page::reads(&self.display, chat, &call).is_empty());
        let ended = !runs
            || exact
                .as_ref()
                .and_then(|(exact, _)| id.in_whole(part, &exact.message))
                .is_some_and(rules::has_ended);
        let key = CallKey::of(id, part);
        if exact.is_none()
            && cache
                .call(chat, &key)
                .is_some_and(|held| held.exact.is_some())
        {
            // A failed refresh must not replace a usable running snapshot.
            return;
        }
        let pinned = tool_display::Call::of(part);
        let provisional = pinned
            .as_ref()
            .is_some_and(|call| self.provisional(chat, call, ended));
        let revision = pinned
            .as_ref()
            .and_then(|call| match self.display.pin(&call.pin) {
                Some(tool_display::PinView::View(view)) => Some(view.template_revision),
                _ => None,
            });
        // A record the view grew past since it landed is read again under
        // the newer view; until then it is not what this window settled on
        // under `revision`, and the cache keeps what it held.
        let pages = self
            .kept_pages
            .iter()
            .filter(|(read, _)| match read {
                Read::Records(key, calls) => calls
                    .iter()
                    .all(|call| self.display.record_settled(key, call)),
                Read::Detail(key, call) => self.display.detail_settled(key, call),
                _ => true,
            })
            .cloned()
            .collect();
        cache.keep_call(
            chat,
            key,
            CallAnswer {
                exact,
                pages,
                complete,
                ended,
                provisional,
                pin: pinned.filter(|_| provisional).map(|call| call.pin),
                revision,
            },
        );
    }

    /// Whether what the call's page shows could still change: the call has
    /// a page whose record and detail are not both settled (what a cache
    /// keeps of them, [`ToolDisplay::record_settled`] and
    /// [`ToolDisplay::detail_settled`]), and the call still runs or its page
    /// holds a start record, which stands in only until the
    /// call settles. A finished call whose provider writes no detail is not
    /// provisional: nothing more is coming for it.
    fn provisional(&self, chat: &Key, call: &tool_display::Call, ended: bool) -> bool {
        let page = matches!(
            self.display.pin(&call.pin),
            Some(tool_display::PinView::View(view)) if view.page.is_some()
        );
        let settled = self.display.record_settled(chat, &call.key)
            && self.display.detail_settled(chat, &call.key);
        page && !settled && (!ended || self.display.kept_start(chat, &call.key).is_some())
    }
}

/// The connection the open dialog's chat is read through.
type Reaching<'a> = Option<(&'a Live, Conn)>;

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let which = tx.window_key();
    let now = tx.clock();
    let view_clock = (s.model.now.max(0) as u64, s.zone());
    named_reads::release_out_of_sight(s);
    let Some(Dialog::Call(opened)) = &*s.windows.get(which).dialog else {
        return false;
    };
    if opened.reads.offline {
        return false;
    }
    let Some(chat) = opened.chat.clone() else {
        return false;
    };
    // Finds the call in its chat again, or looks for one that isn't there yet.
    let mut changed = call::follow(s, which);
    if changed {
        crate::shown::Shown::apply(&mut s.windows.get_mut(which).dialog, |_| true);
        s.wake_for_poll();
    }
    let Some(Dialog::Call(opened)) = &*s.windows.get(which).dialog else {
        return changed;
    };
    if s.data.chat_refused(&chat) || call::closed_to_apps(&s.data, &chat) {
        if !opened.holds_read_content() {
            return changed;
        }
        if let Some(opened) = call::active_mut(s, which) {
            opened.forget_read_content();
        }
        return true;
    }
    if opened.entry().is_none() {
        return changed;
    }
    let in_sight = opened_page::page_in_sight(s, which);
    // The chat is read from the computer its Alfonso is read from, a quick
    // session's from its own.
    let quick = matches!(opened.subject, Some(Subject::Quick(_)));
    let reached = s
        .live
        .as_ref()
        .and_then(|live| live.reach_chat(&mut s.data, &chat));
    let route = Route::now(&s.data, reached.as_ref());
    let start_over = quick && opened.over.replaced(&s.data, &route);
    // Whether the page this window's View shows may have its named reads
    // now, worked out before anything is landed or sent.
    let named = named_reads::plan(s, which, reached.as_ref());
    // Reads sent over a link since replaced land nowhere; each is asked
    // for again on the chat's link now.
    let old_links = (
        opened.reads.on_old_link(&s.data),
        opened
            .pending_step
            .as_ref()
            .is_some_and(|step| step.reads.on_old_link(&s.data)),
    );
    let around = opened.around().map(str::to_owned);
    // The messages alone are borrowed: what the reads bring is written beside
    // them below.
    let held = ShownBy::peek(&s.data.chat_messages).of(&chat, around.as_deref());
    let list = ShownBy::peek(&s.data.chat_lists).held(&chat);
    let found = held.and_then(|held| opened.held(held));
    let unstored = found
        .as_ref()
        .is_none_or(|found| found.message.ordinal.is_none());
    let agent = opened
        .worker_agent()
        .or(opened.agent.as_deref())
        .or_else(|| s.data.chat_agent(&chat));
    // A quick session has no Fonso to tell its computer, but its link does.
    let paired = |reached: &Reached| reached.conn.paired_fingerprint().is_some();
    let local = !s.data.chat_elsewhere(&chat)
        && !agent.is_some_and(|agent| s.data.elsewhere(agent))
        && !reached.as_ref().is_some_and(paired);
    let agent = agent.map(str::to_owned);
    let known_context = s
        .data
        .call_context
        .as_ref()
        .filter(|(key, _)| *key == chat)
        .map(|(_, context)| context.clone());
    let Some(Dialog::Call(opened)) =
        crate::shown::Shown::quiet(&mut s.windows.get_mut(which).dialog).as_mut()
    else {
        return changed;
    };
    let cache = &mut s.data.call_cache;
    let ahead = &s.data.call_ahead;
    if quick {
        opened.over = Over::now(&route);
    }
    if start_over {
        opened.reads.start_over();
        if let Some(step) = &mut opened.pending_step {
            step.reads.start_over();
        }
        opened.ahead.clear();
    }
    if old_links.0 {
        opened.reads.relink();
    }
    if old_links.1
        && let Some(step) = &mut opened.pending_step
    {
        step.reads.relink();
    }
    let mut driver = Driver {
        now,
        live: s.live.as_ref(),
        reached: reached.as_ref(),
        quick,
        shells: crate::shown::Shown::peek(&s.data.shells),
        route,
        in_sight,
        #[cfg(test)]
        calls: s.data.call_dialog_calls.as_mut(),
    };
    changed |= driver.context(cache, &chat, &mut opened.reads, known_context);
    if opened.reads.unstored != unstored {
        opened.reads.unstored = unstored;
        changed = true;
    }
    let result = selected::Poll {
        driver: &mut driver,
        cache,
        ahead,
        exact_steps: &s.data.exact_steps,
        chat: &chat,
        held,
        list,
        local,
        agent: agent.as_deref(),
        view_clock,
        named,
    }
    .opened(opened, found, tx);
    match result {
        Ok(drew) => changed |= drew,
        Err(refusal) => {
            opened.forget_read_content();
            s.data.refuse_chat_read(&chat, refusal);
            changed = true;
        }
    }
    if changed {
        crate::shown::Shown::apply(&mut s.windows.get_mut(tx.window_key()).dialog, |_| true);
        s.wake_for_poll();
    }
    changed
}

fn log_shell_note(read: &ExactMessage) {
    if let Some(note) = &read.unavailable {
        alfonso_core::log_line!("call result: {note}");
    }
}

pub(crate) fn retry_context(s: &mut App, which: impl Which) {
    if let Some(opened) = call::active_mut(s, which)
        && matches!(opened.reads.context, Pending::Answer(Err(_)))
    {
        opened.reads.context = Pending::Queued;
        s.wake_for_poll();
    }
}
