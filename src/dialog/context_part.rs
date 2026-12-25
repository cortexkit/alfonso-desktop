//! The reader for one part of a session's context, as the model saw it: its
//! system prompt, tool definitions, memories and the like. It opens over the
//! Context breakdown pane or the details beside a delegated transcript.
//!
//! A quick session's part is read from the very computer, runner and session
//! its row names, while the reader is open and the row still proves them: a
//! read of several calls stops before its next once either is over.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use alfonso_core::{
    context_parts::{Body, Entry, Part, Row},
    history::{ContextReading, Shown},
    panes::work_side::Worker,
    wire::{context::SessionRef, context_head, plan_view, quick_chat::QuickChatKey},
};
use rune::{Key, KeyEvent, Mods, Tx};

use super::Dialog;
use crate::source::quick_sessions::area::visit::At;
use crate::source::quick_sessions::chats::Standing;
use crate::source::quick_sessions::look::UNAVAILABLE;
use crate::source::quick_sessions::readers::session_of;
use crate::state::{App, Which};

mod draw;
pub(super) use draw::draw;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Request {
    pub(crate) session: SessionRef,
    pub(crate) row: Row,
}

type Answer = Result<Part, String>;

#[cfg(test)]
pub(crate) struct Recorded {
    pub(crate) request: Request,
    pub(crate) answer: std::sync::mpsc::Sender<Answer>,
}

enum State {
    Queued,
    Reading(Receiver<Answer>, Option<Wanted>),
    Shown(Part),
    Failed(String),
}

/// What lets a quick session's part go on being read.
struct Wanted {
    /// Held while the reader waits for this read. Closing the reader or
    /// asking again drops it, and the read then makes no further call.
    _open: Arc<()>,
    /// Whether the session is still the one the read went out for.
    standing: Standing,
}

pub struct Opened {
    request: Request,
    name: String,
    state: State,
    selected: usize,
    schema_open: bool,
    /// The entry to pick once the part is read, by its name: the one the
    /// person had picked when going back or forward reopened the reader.
    pick: Option<String>,
    /// The quick session the part is of, and the visit whose pane opened it.
    quick: Option<(QuickChatKey, At)>,
}

impl Opened {
    pub(crate) fn session(&self) -> &SessionRef {
        &self.request.session
    }

    /// The quick session's visit that opened it, if one did.
    pub(crate) fn at(&self) -> Option<At> {
        self.quick.as_ref().map(|(_, at)| *at)
    }

    fn new(name: String, session: SessionRef, row: Row, state: State) -> Self {
        Self {
            request: Request { session, row },
            name,
            state,
            selected: 0,
            schema_open: false,
            pick: None,
            quick: None,
        }
    }

    /// How history shows the reader again: the part it reads, and the entry
    /// picked in it, or the one still to pick while the part is read. A
    /// quick session's part is in no page's history.
    pub(super) fn reading(&self) -> Option<Shown> {
        let reading = Shown::ContextPart(ContextReading {
            session: self.request.session.clone(),
            row: self.request.row,
            name: self.name.clone(),
            pick: self
                .entries()
                .get(self.selected)
                .map(|entry| entry.name.clone())
                .or_else(|| self.pick.clone()),
        });
        self.quick.is_none().then_some(reading)
    }

    fn entries(&self) -> &[Entry] {
        match &self.state {
            State::Shown(Part {
                body: Body::Entries(entries),
                ..
            }) => entries,
            _ => &[],
        }
    }
}

pub(crate) fn open_worker(s: &mut App, worker: &Worker, row: Row, tx: &mut Tx) {
    open(s, worker.name.clone(), worker.context_session(), row, tx);
}

pub(crate) fn open(s: &mut App, name: String, session: SessionRef, row: Row, tx: &mut Tx) {
    open_view(s, Opened::new(name, session, row, State::Queued), tx);
}

/// Opens `row` of quick session `chat`, from a pane of the visit drawn at
/// `at`.
pub(crate) fn open_quick(
    s: &mut App,
    name: String,
    (chat, at): (&QuickChatKey, At),
    row: Row,
    tx: &mut Tx,
) {
    let mut view = Opened::new(name, session_of(chat), row, State::Queued);
    view.quick = Some((chat.clone(), at));
    open_view(s, view, tx);
}

fn open_view(s: &mut App, view: Opened, tx: &mut Tx) {
    let focus = tx.focused().map(str::to_owned);
    cover(s, tx.window_key(), view, focus);
    crate::ui::focus(tx, super::SURFACE);
    s.wake_for_poll();
}

/// Opens the reader again as going back or forward reaches it. The part is
/// read again, never taken from before, and the entry the person had picked
/// is picked again once it is read.
pub(crate) fn reopen(s: &mut App, reading: &ContextReading, tx: &mut Tx) {
    let ContextReading {
        session,
        row,
        name,
        pick,
    } = reading.clone();
    open(s, name, session, row, tx);
    if let Some(view) = active(s, tx.window_key()) {
        view.pick = pick;
    }
}

fn cover(s: &mut App, which: impl Which, view: Opened, focus: Option<String>) {
    s.cover_with_reader(which, Dialog::ContextPart(Box::new(view)), focus);
}

/// Shows an already recorded answer without asking the daemon.
pub(crate) fn stage(
    s: &mut App,
    which: impl Which,
    name: String,
    session: SessionRef,
    part: Part,
    pane: u64,
) {
    cover(
        s,
        which,
        Opened::new(name, session, part.row, State::Shown(part)),
        Some(crate::holder::pane_key(pane)),
    );
}

fn active(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match &mut *s.windows.get_mut(which).dialog {
        Some(Dialog::ContextPart(view)) => Some(view),
        _ => None,
    }
}

/// Starts the one read a press asked for (opening a part, or Try again after
/// a failure) and takes its answer when it is in. A reader that was closed
/// drops its receiver, so a late answer cannot fill the next reader.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let which = tx.window_key();
    // A shared look first: a mutable borrow of the dialog's cell is a write.
    if !matches!(&*s.windows.get(which).dialog, Some(Dialog::ContextPart(_))) {
        return false;
    }
    let Some(Dialog::ContextPart(view)) = &mut *s.windows.get_mut(which).dialog else {
        return false;
    };
    if matches!(view.state, State::Queued)
        && let Some((chat, _)) = &view.quick
    {
        let reads = s.data.quick_sessions.chats.reads_over(chat);
        let Some((live, (route, standing))) = s.live.as_ref().zip(reads) else {
            view.state = State::Failed(UNAVAILABLE.into());
            return true;
        };
        let open = Arc::new(());
        let (Request { session, row }, still_open) = (view.request.clone(), Arc::downgrade(&open));
        let stands = standing.clone();
        let read = live.document_task(async move {
            if row.from_runner() {
                return plan_view::fetch(&route.conn, &session.harness, &session.session, row)
                    .await;
            }
            context_head::fetch_exact(&route.conn, &session, row, move || {
                still_open.strong_count() > 0 && stands.stands()
            })
            .await
        });
        let wanted = Wanted {
            _open: open,
            standing,
        };
        view.state = State::Reading(read, Some(wanted));
    }
    if matches!(view.state, State::Queued) {
        let request = view.request.clone();
        #[cfg(test)]
        if let Some(calls) = &mut s.data.context_part_calls {
            let (answer, receive) = std::sync::mpsc::channel();
            calls.push(Recorded { request, answer });
            view.state = State::Reading(receive, None);
            return false;
        }
        // The part is read from the computer the session's Alfonso is read
        // from.
        let key = (
            request.session.harness.clone(),
            request.session.session.clone(),
        );
        let Some((live, conn)) = s
            .live
            .as_ref()
            .and_then(|live| Some((live, live.reach_chat(&mut s.data, &key)?.conn)))
        else {
            view.state = State::Failed(alfonso_core::wire::reconnect::THERE_IS_NO_LINK.into());
            return true;
        };
        let moves = (!request.row.from_runner()).then(|| s.data.context_moves.on(&conn));
        let read = live.document_task(async move {
            let Request { session, row } = request;
            if let Some(moves) = moves {
                context_head::fetch(&conn, &moves, &session, row).await
            } else {
                plan_view::fetch(&conn, &session.harness, &session.session, row).await
            }
        });
        view.state = State::Reading(read, None);
    }
    let State::Reading(receive, wanted) = &view.state else {
        return false;
    };
    let over = wanted
        .as_ref()
        .is_some_and(|wanted| !wanted.standing.stands());
    view.state = match receive.try_recv() {
        // The session's row stopped proving it since the read went out, so
        // whatever came back may not be this session's.
        _ if over => State::Failed(UNAVAILABLE.into()),
        Ok(Ok(part)) => State::Shown(part),
        Ok(Err(reason)) => State::Failed(reason),
        Err(TryRecvError::Disconnected) => State::Failed("The read stopped.".into()),
        Err(TryRecvError::Empty) => return false,
    };
    if matches!(view.state, State::Shown(_))
        && let Some(name) = view.pick.take()
        && let Some(at) = view.entries().iter().position(|entry| entry.name == name)
    {
        view.selected = at;
        tx.scroll_into_view_in(draw::LIST, draw::entry_key(at));
    }
    if let State::Shown(part) = &view.state
        && view.request.row == Row::ToolDefinitions
        // What a call's dialog takes from here is told apart by harness and
        // session alone, which a quick session may share with another chat.
        && view.quick.is_none()
    {
        let session = &view.request.session;
        *s.data.call_context = Some((
            (session.harness.clone(), session.session.clone()),
            std::sync::Arc::new(part.clone()),
        ));
    }
    true
}

fn retry(s: &mut App, which: impl Which) {
    if let Some(view) = active(s, which)
        && matches!(view.state, State::Failed(_))
    {
        view.state = State::Queued;
        s.wake_for_poll();
    }
}

fn select(s: &mut App, at: usize, tx: &mut Tx) {
    if let Some(view) = active(s, tx.window_key())
        && at < view.entries().len()
        && at != view.selected
    {
        view.selected = at;
        view.schema_open = false;
        tx.scroll_into_view_in(draw::LIST, draw::entry_key(at));
        tx.scroll_to_y(draw::DETAIL, 0.);
    }
}

pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let Some(view) = active(s, tx.window_key()) else {
        return false;
    };
    if matches!(&ev.key, Key::Text(key) if key == "r") && matches!(view.state, State::Failed(_)) {
        retry(s, tx.window_key());
        return true;
    }
    let Some(last) = view.entries().len().checked_sub(1) else {
        return false;
    };
    let at = match ev.key {
        Key::Up => view.selected.saturating_sub(1),
        Key::Down => (view.selected + 1).min(last),
        Key::Home => 0,
        Key::End => last,
        _ => return false,
    };
    select(s, at, tx);
    true
}
