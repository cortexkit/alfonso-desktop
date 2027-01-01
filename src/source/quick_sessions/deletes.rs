//! Deleting a quick session, from the sheet that asks to what each window
//! does once the session is gone.
//!
//! A sheet opened from the chat belongs to that visit and its panes. A sheet
//! opened from the list instead belongs to the listed row on the computer's
//! current connection. When either attachment is lost, the sheet closes and
//! its button deletes nothing ([`Asked`]).
//!
//! A delete is reviewed when its sheet shows ([`standing`]): core names the
//! very row on the very link it would go over, and the sheet's button acts
//! for that review alone. The person's press on it ([`press`]) passes the
//! input gate once and hands off one `session.delete`. It is offered, and a
//! press taken, only while the session's row is proved ([`super::proof`]). A
//! review whose link was replaced, whose row's proof went even for a moment,
//! or whose delete has moved on since, authorises nothing: the sheet takes a
//! new one and waits for a new press. Nothing is sent again on its own.
//!
//! One delete of a row stands for every window: two sheets open on one row
//! show the same review and the same outcome. How it ended is core's to say
//! ([`Sessions::delete_reply`]):
//!
//! - a positive receipt retires the row, once, whatever else was sent;
//! - one that was not sent, or that nobody can tell the end of, keeps the
//!   row, and Try again sends the same request under the same key;
//! - one the computer finishes by itself keeps the row until its watch says
//!   that the session is gone, and offers nothing to press;
//! - a refused one keeps the row and spends its key: the next Delete
//!   session… is a new request.
//!
//! A row also retires when its computer says the session is gone, by its
//! watch or by a full list without it. Either way the rail drops the row and
//! the app its stored copy of the chat. Then each window acts for itself, in
//! its own frame ([`follow`]): the window whose press deleted the session
//! goes Back, once, if it still shows it; an open sheet on it closes; and
//! any other window showing it keeps its page, with a notice.
//!
//! [`Sessions::delete_reply`]: alfonso_core::panes::quick_sessions::Sessions::delete_reply

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use alfonso_core::gate::Operation;
use alfonso_core::log_line;
use alfonso_core::panes::quick_sessions::{
    DeleteOutcome, DeletePress, DeleteState, DeleteTicket, OwnerKey, Retired, RetirementCause,
    RowKey,
};
use alfonso_core::wire::call_options;
use alfonso_core::wire::conn::Write;
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::transcript::NotReadable;
use rune::Tx;
use subc_client_rs::CallError;

use super::area::{self, visit::At};
use super::chats::{Outcome, ShownChat};
use super::{App, Host, Shown, Which, proof};
use crate::dialog::Dialog;
use crate::rail::{quick_delete, sessions};
use crate::source::reach::{QuickReached, reach_quick_chat};
use crate::state::WindowId;

/// The input gate's name for the sheet's deleting button, and its key.
pub(crate) const CONFIRM: &str = "quick-delete-confirm";

/// The session a delete sheet is about, and where the person asked for it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Asked {
    pub(crate) shown: ShownChat,
    from: From,
}

#[derive(Clone)]
enum From {
    Visit(At),
    List(QuickReached),
}

impl std::fmt::Debug for From {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Visit(at) => f.debug_tuple("Visit").field(at).finish(),
            Self::List(route) => f.debug_tuple("List").field(&route.model_scope()).finish(),
        }
    }
}

impl PartialEq for From {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Visit(a), Self::Visit(b)) => a == b,
            (Self::List(a), Self::List(b)) => a.same_route(b),
            _ => false,
        }
    }
}

impl Asked {
    pub(crate) fn visit(shown: ShownChat, at: At) -> Self {
        Self {
            shown,
            from: From::Visit(at),
        }
    }

    pub(crate) fn visit_at(&self) -> Option<At> {
        match self.from {
            From::Visit(at) => Some(at),
            From::List(_) => None,
        }
    }

    /// Where this row can be deleted, remember its current route so a sheet
    /// can't move to a new connection while it is open.
    pub(crate) fn listed(s: &App, row: &RowKey) -> Option<Self> {
        let shown = shown(s, row)?;
        let route = proof::route(s, &shown)?;
        Some(Self {
            shown,
            from: From::List(route),
        })
    }

    /// Whether the sheet still belongs to the place it was opened from.
    pub(crate) fn stands(&self, s: &App, which: impl Which) -> bool {
        match &self.from {
            From::Visit(at) => area::visit(s, which)
                .is_some_and(|visit| visit.shown == self.shown && visit.at().same_source(*at)),
            From::List(route) => {
                proof::named(&s.data.quick_sessions.engine, &self.shown)
                    && reach_quick_chat(s, &self.shown.chat)
                        .is_some_and(|now| now.same_route(route))
            }
        }
    }

    pub(crate) fn is_list_request(&self) -> bool {
        matches!(&self.from, From::List(_))
    }
}

/// Where the delete of a session stands, as its sheet shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Nothing was sent: the sheet asks.
    Asking,
    /// Sent, and not answered yet.
    Deleting,
    /// The request never reached the computer.
    NotSent,
    /// The request may have reached the computer, and nothing says how it
    /// ended.
    Ambiguous,
    /// The computer has it, and finishes it as soon as it can.
    Continues,
    /// The computer refused, and the request is over.
    Refused,
}

/// A delete core reviewed: the row, on the link it would go over.
struct Review {
    /// Names this review to the button drawn for it, so a press on a button
    /// drawn for an earlier one does nothing.
    number: u64,
    press: DeletePress,
    /// Whether it sends an earlier request again, under its key.
    again: bool,
    route: QuickReached,
    /// How often presses in the chat had been called off by then
    /// ([`super::chats::Chats::called_off_times`]).
    writes: u64,
}

/// How a window's box over a chat stands: its edits so far and what it says
/// of its last message.
pub(super) type BoxState = (u64, Option<Outcome>);

/// The press whose delete of a row is not settled yet.
struct Pressed {
    window: u64,
    chat: QuickChatKey,
    from_list: bool,
    /// The window's box over the chat when it pressed. The person saw those
    /// words as they deleted the session, so they go with it; words written
    /// since are kept.
    seen: BoxState,
    /// The computer finishes the delete by itself, so its watch and not a
    /// receipt says that this press succeeded.
    continues: bool,
}

struct Answer {
    ticket: DeleteTicket,
    result: Result<Vec<u8>, CallError>,
}

/// The session `row` that the window which pressed deleted, for that window
/// to leave in its own frame.
struct Leaving {
    row: RowKey,
    pressed: Pressed,
}

/// The deletes of every window, by row.
#[derive(Default)]
pub(crate) struct Deletes {
    reviews: HashMap<RowKey, Review>,
    last_review: u64,
    pressed: HashMap<RowKey, Pressed>,
    /// Answers waiting for the pass, which first hands core the links as
    /// they stand now.
    answers: Vec<Answer>,
    leaving: Vec<Leaving>,
    /// Windows whose menu or panel over a chat closed as its session went,
    /// to give the keyboard to that chat in their own frame.
    closed: BTreeSet<u64>,
    /// Windows whose sheet changed, to draw again in their own frame.
    redraw: BTreeSet<u64>,
    /// Where the keyboard can go when a list sheet's row is removed.
    rail_focus: HashMap<u64, (RowKey, Option<RowKey>)>,
    /// The keys a test's requests go out under, in order, in place of fresh
    /// ones, so what goes out can be compared with a recording.
    #[cfg(test)]
    pub(crate) next_keys: std::collections::VecDeque<String>,
}

impl Deletes {
    /// A fresh key for a new request.
    fn new_key(&mut self) -> String {
        #[cfg(test)]
        if let Some(key) = self.next_keys.pop_front() {
            return key;
        }
        alfonso_core::wire::outbox::new_id()
    }

    /// Window `window` closed: nothing is left for it to do.
    pub(super) fn window_closed(&mut self, window: u64) {
        self.leaving
            .retain(|leaving| leaving.pressed.window != window);
        self.redraw.remove(&window);
        self.closed.remove(&window);
        self.rail_focus.remove(&window);
    }
}

/// What a press on the deleting button authorises: the delete of exactly
/// this row of exactly this computer.
pub(crate) fn operation(row: &RowKey) -> Operation {
    Operation {
        kind: "session.delete",
        target: format!("quick-row:{:?}", (row.owner.as_str(), &row.id)),
        choice: "delete".to_owned(),
    }
}

/// Whether window `which` may ask to delete the session `shown` names: the
/// window shows that very chat, its row is proved, and its computer can be
/// reached for quick-session interactions.
pub(crate) fn offered(s: &App, which: impl Which, shown: &ShownChat) -> bool {
    area::visit(s, which).is_some_and(|visit| &visit.shown == shown) && proof::proved(s, shown)
}

fn shown(s: &App, key: &RowKey) -> Option<ShownChat> {
    let row = s.data.quick_sessions.engine.row(key)?;
    Some(ShownChat {
        row: key.clone(),
        chat: QuickChatKey::of_row(row),
    })
}

pub(crate) fn last_used(s: &App, key: &RowKey) -> Option<String> {
    let row = s.data.quick_sessions.engine.row(key)?;
    let at =
        i64::try_from(row.last_activity_at_ms.unwrap_or(row.created_at_ms)).unwrap_or(i64::MAX);
    Some(alfonso_core::model::written_at(at, s.model.now, s.zone()))
}

/// Why the list can show Delete but can't open its confirmation now.
pub(crate) fn blocked(s: &App, row: &RowKey) -> Option<&'static str> {
    let Some(shown) = shown(s, row) else {
        return Some("Alfonso can’t confirm this session right now.");
    };
    if reach_quick_chat(s, &shown.chat).is_none() {
        Some("This session’s computer can’t be reached.")
    } else if matches!(
        s.data.quick_sessions.engine.delete_state(row),
        Some(DeleteState::Sending | DeleteState::Continues)
    ) {
        Some("This session is already being deleted.")
    } else if !proof::listed(&s.data.quick_sessions.engine, &shown) {
        Some("Alfonso can’t confirm this session right now.")
    } else {
        None
    }
}

/// Where the delete of the session `shown` names stands, with the review a
/// press on the sheet's button would use. There is no review while a request
/// is out, while the session's row isn't proved, or while its computer can't
/// be reached.
pub(crate) fn standing(s: &mut App, shown: &ShownChat) -> (Stage, Option<u64>) {
    let row = &shown.row;
    let route = proof::route(s, shown);
    let host = &mut s.data.quick_sessions;
    let writes = host.chats.called_off_times(&shown.chat);
    let state = host.engine.delete_state(row);
    let stage = match state {
        None => Stage::Asking,
        Some(DeleteState::Sending) => Stage::Deleting,
        Some(DeleteState::NotSent) => Stage::NotSent,
        Some(DeleteState::Ambiguous) => Stage::Ambiguous,
        Some(DeleteState::Continues) => Stage::Continues,
    };
    let is_open = !matches!(stage, Stage::Deleting | Stage::Continues);
    let Some(route) = route.filter(|_| is_open) else {
        host.deletes.reviews.remove(row);
        return (stage, None);
    };
    let again = state.is_some();
    if let Some(review) = host.deletes.reviews.get(row)
        && review.again == again
        && review.writes == writes
        && review.route.same_route(&route)
    {
        return (stage, Some(review.number));
    }
    let reviewed = if again {
        host.engine.review_delete_retry(row)
    } else {
        host.engine.review_delete(row)
    };
    let Ok(press) = reviewed else {
        host.deletes.reviews.remove(row);
        return (stage, None);
    };
    host.deletes.last_review += 1;
    let number = host.deletes.last_review;
    host.deletes.reviews.insert(
        row.clone(),
        Review {
            number,
            press,
            again,
            route,
            writes,
        },
    );
    (stage, Some(number))
}

/// A press on the deleting button of the sheet open in the window `tx` runs
/// in, opened for `asked` and drawn for review `review`. Taken only while the
/// sheet still belongs to that visit or row, and the list has confirmed the
/// row's chat without interruption since the review. The press hands off one `session.delete`,
/// over the very link that was reviewed. Returns whether it went.
pub(crate) fn press(s: &mut App, asked: &Asked, review: u64, tx: &mut Tx) -> bool {
    if asked.is_list_request()
        && !Shown::peek(&s.windows.get(tx.window_key()).dialog)
            .as_ref()
            .and_then(crate::rail::quick_delete::opened)
            .is_some_and(|opened| &opened.asked == asked && opened.review == Some(review))
    {
        return false;
    }
    let shown = &asked.shown;
    let row = &shown.row;
    let now = asked
        .stands(s, tx.window_key())
        .then(|| proof::route(s, shown))
        .flatten();
    let host = &s.data.quick_sessions;
    let writes = host.chats.called_off_times(&shown.chat);
    let stands = host.deletes.reviews.get(row).is_some_and(|held| {
        held.number == review
            && held.writes == writes
            && now.is_some_and(|now| now.same_route(&held.route))
    });
    if !stands || s.live.is_none() || !s.allows(CONFIRM, &operation(row), tx) {
        return false;
    }
    let window = s.windows.number(tx.window_key());
    let host = &mut s.data.quick_sessions;
    let seen = host.chats.box_state(window, &shown.chat);
    let Some(reviewed) = host.deletes.reviews.remove(row) else {
        return false;
    };
    let pressed = if reviewed.again {
        host.engine.press_delete_retry(&reviewed.press)
    } else {
        let key = host.deletes.new_key();
        host.engine.press_delete(&reviewed.press, &key)
    };
    let Ok((ticket, request)) = pressed else {
        // Core no longer holds that review, so nothing went. The sheet takes
        // a new review on the next poll and needs a new press.
        s.wake_for_poll();
        return false;
    };
    host.deletes.pressed.insert(
        row.clone(),
        Pressed {
            window,
            chat: shown.chat.clone(),
            from_list: asked.is_list_request(),
            seen,
            continues: false,
        },
    );
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let write = Write::new(reviewed.route.conn.clone(), Arc::default());
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let result = write
            .call(request.op(), request.params(), call_options())
            .await;
        out.change(move |data| {
            data.quick_sessions
                .deletes
                .answers
                .push(Answer { ticket, result });
        });
    });
    sync(s);
    tx.instant();
    true
}

impl Host {
    /// Hands core each delete's answer, in the order they came. Returns
    /// whether any settled something, and the rows whose delete was refused.
    pub(super) fn answer_deletes(&mut self) -> (bool, Vec<RowKey>) {
        let (mut changed, mut refused) = (false, Vec::new());
        for Answer { ticket, result } in std::mem::take(&mut self.deletes.answers) {
            let outcome = self
                .engine
                .delete_reply(&ticket, result.as_ref().map(Vec::as_slice));
            changed |= outcome.is_some();
            if outcome == Some(DeleteOutcome::Continues)
                && let Some(pressed) = self.deletes.pressed.get_mut(ticket.row())
            {
                pressed.continues = true;
            }
            if let Some(DeleteOutcome::Refused(refusal)) = &outcome {
                log_line!(
                    "quick session {}: the delete was refused: {refusal:?}",
                    ticket.row().id
                );
                self.deletes.pressed.remove(ticket.row());
                self.deletes.reviews.remove(ticket.row());
                refused.push(ticket.row().clone());
            }
        }
        (changed, refused)
    }
}

/// The refused deletes of `rows` show so in every sheet open on them.
pub(super) fn refused(s: &mut App, rows: &[RowKey]) {
    for (number, window) in sheets(s) {
        let Some(opened) = Shown::peek(&s.windows.get(window).dialog)
            .as_ref()
            .and_then(crate::rail::quick_delete::opened)
        else {
            continue;
        };
        if rows.contains(&opened.asked.shown.row) {
            show(s, number, window, Stage::Refused, None);
        }
    }
}

/// Every window with a delete sheet open.
fn sheets(s: &App) -> Vec<(u64, WindowId)> {
    s.windows
        .ids()
        .into_iter()
        .filter(|&window| {
            matches!(
                Shown::peek(&s.windows.get(window).dialog),
                Some(Dialog::QuickDelete(_))
            )
        })
        .map(|window| (s.windows.number(window), window))
        .collect()
}

pub(super) fn listed_sheets(s: &App) -> impl Iterator<Item = (u64, &Asked)> {
    s.windows.numbered().flat_map(|(number, window)| {
        Shown::peek(&window.dialog)
            .iter()
            .chain(
                Shown::peek(&window.covered_dialogs)
                    .iter()
                    .map(|(dialog, _)| dialog),
            )
            .filter_map(quick_delete::opened)
            .filter(|opened| opened.asked.is_list_request())
            .map(move |opened| (number, &opened.asked))
    })
}

/// Find the neighbor in the order the window had before the row goes, not
/// after the remaining rows have moved into their new places.
pub(super) fn before_rail_removes(s: &mut App, retired: &[Retired]) {
    let gone = |row: &RowKey| retired.iter().any(|retired| &retired.key == row);
    let mut focus = Vec::new();
    if retired.is_empty() {
        return;
    }
    for window in s.windows.ids() {
        let number = s.windows.number(window);
        let own = s.windows.get(window);
        let asked = Shown::peek(&own.dialog)
            .as_ref()
            .and_then(quick_delete::opened)
            .filter(|opened| opened.asked.is_list_request())
            .map(|opened| &opened.asked.shown.row);
        let row = asked.filter(|row| gone(row)).or_else(|| {
            retired.iter().map(|retired| &retired.key).find(|row| {
                s.data
                    .quick_sessions
                    .deletes
                    .pressed
                    .get(*row)
                    .is_some_and(|press| press.from_list && press.window == number)
            })
        });
        if let Some(row) = row {
            let rows = sessions::rows_in_order(s, window);
            if let Some(at) = rows.iter().position(|key| key == row) {
                let next = rows[at + 1..]
                    .iter()
                    .chain(rows[..at].iter().rev())
                    .find(|row| !gone(row))
                    .cloned();
                focus.push((number, (row.clone(), next)));
            }
        }
    }
    s.data.quick_sessions.deletes.rail_focus.extend(focus);
}

/// Puts `stage` and `review` in window `window`'s sheet, where they differ
/// from what it shows. Returns whether they did.
fn show(s: &mut App, number: u64, window: WindowId, stage: Stage, review: Option<u64>) -> bool {
    let mut changed = false;
    Shown::apply(&mut s.windows.get_mut(window).dialog, |dialog| {
        if let Some(Dialog::QuickDelete(opened)) = dialog
            && (opened.stage, opened.review) != (stage, review)
        {
            (opened.stage, opened.review) = (stage, review);
            changed = true;
        }
        changed
    });
    if changed {
        s.data.quick_sessions.deletes.redraw.insert(number);
    }
    changed
}

/// Brings every open sheet to where its delete stands now, taking a new
/// review where the link was replaced, the row was proved again or the
/// delete moved on. A sheet whose visit is gone gets none: it closes in its
/// window's own frame ([`follow`]). A refused delete is over, so its sheet
/// stays as it is until it closes. Returns whether a sheet changed.
pub(super) fn sync(s: &mut App) -> bool {
    let mut changed = false;
    for (number, window) in sheets(s) {
        let Some(asked) = Shown::peek(&s.windows.get(window).dialog)
            .as_ref()
            .and_then(crate::rail::quick_delete::opened)
            .filter(|opened| opened.stage != Stage::Refused)
            .map(|opened| opened.asked.clone())
        else {
            continue;
        };
        if asked.is_list_request() && !asked.stands(s, window) {
            continue;
        }
        let (stage, review) = standing(s, &asked.shown);
        let review = review.filter(|_| asked.stands(s, window));
        changed |= show(s, number, window, stage, review);
    }
    changed
}

/// The rows of `retired` are gone. The window whose press deleted one is
/// left to go Back, and a window whose Back steps held one of their chats
/// keeps that step only for words it wrote there. What a window has open
/// over a chat whose session just went, its actions or its detail panel,
/// closes with nothing picked. Called once the chats themselves are retired,
/// and before the windows' looks say so.
pub(super) fn retired(s: &mut App, retired: &[Retired]) {
    let mut gone_chats = Vec::new();
    for gone in retired {
        let deletes = &mut s.data.quick_sessions.deletes;
        deletes.reviews.remove(&gone.key);
        let pressed = deletes.pressed.remove(&gone.key);
        // Only the receipt of this app's own delete is its success, or the
        // end of one the computer finished by itself. A watch or a list that
        // says so first is the session going away.
        let is_own =
            |pressed: &Pressed| gone.cause == RetirementCause::DeleteReceipt || pressed.continues;
        if let Some(pressed) = pressed.filter(is_own)
            && s.windows
                .numbered()
                .any(|(number, _)| number == pressed.window)
        {
            s.data.quick_sessions.deletes.leaving.push(Leaving {
                row: gone.key.clone(),
                pressed,
            });
        }
        area::forget(s, &gone.key);
    }
    // What was read of a deleted session's calls and steps goes, and a page
    // open on one says that the chat can't be shown.
    let windows = s.windows.ids();
    for chat in windows.iter().filter_map(|window| area::visit(s, *window)) {
        let chat = chat.shown.chat.clone();
        if !s.data.quick_sessions.chats.sendable(&chat) {
            gone_chats.push(chat.listed());
        }
    }
    for chat in gone_chats {
        let refusal = NotReadable {
            op: "session.list",
            message: "the session was deleted".into(),
            archive: None,
        };
        s.data.refuse_chat_read(&chat, refusal);
    }
    if retired.is_empty() {
        return;
    }
    for window in s.windows.ids() {
        let chats = &s.data.quick_sessions.chats;
        let known = Shown::peek(&s.windows.get(window).quick_look)
            .as_ref()
            .is_some_and(|look| look.gone);
        let newly_gone = !known
            && area::visit(s, window).is_some_and(|visit| !chats.sendable(&visit.shown.chat));
        if newly_gone && area::close_controls(s, window) {
            let number = s.windows.number(window);
            s.data.quick_sessions.deletes.closed.insert(number);
        }
    }
    // Each window showing one leaves or says so in its own frame.
    s.wake_for_poll();
}

/// What the window `tx` runs in does of the deletes the pass settled: its
/// sheet closes once its session or the visit it was opened in is gone, and,
/// where its own press deleted the session it still shows, it goes Back.
/// Words written since that press keep the page, with the notice that the
/// session is gone. Returns whether the window should draw again.
pub(super) fn follow(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let number = s.windows.number(window);
    let mut changed = s.data.quick_sessions.deletes.redraw.remove(&number);
    let closed = s.data.quick_sessions.deletes.closed.remove(&number);
    let rail_focus = s.data.quick_sessions.deletes.rail_focus.remove(&number);
    let covered = Shown::peek(&s.windows.get(window).covered_dialogs)
        .iter()
        .filter_map(|(dialog, _)| quick_delete::opened(dialog))
        .filter(|opened| opened.asked.is_list_request() && !opened.asked.stands(s, window))
        .map(|opened| opened.asked.clone())
        .collect::<Vec<_>>();
    for asked in covered {
        s.close_dialog_that(window, |dialog| {
            quick_delete::opened(dialog).is_some_and(|opened| opened.asked == asked)
        });
        changed = true;
    }
    let sheet_over = Shown::peek(&s.windows.get(window).dialog)
        .as_ref()
        .and_then(quick_delete::opened)
        .filter(|opened| {
            let chat_gone = !opened.asked.is_list_request()
                && !s
                    .data
                    .quick_sessions
                    .chats
                    .sendable(&opened.asked.shown.chat);
            chat_gone || !opened.asked.stands(s, window)
        })
        .map(|opened| opened.asked.is_list_request());
    let focus_rail = rail_focus.as_ref().is_some_and(|(row, _)| {
        sheet_over == Some(true)
            || tx
                .focused()
                .is_some_and(|key| key == sessions::row_key(row))
    });
    if sheet_over.is_some() {
        crate::dialog::close(s, tx);
        changed = true;
    }
    // The button that opened the menu or the sheet acts on nothing any more,
    // so the chat's rows take the keyboard, where the window still shows one.
    if (closed || sheet_over == Some(false))
        && let Some(visit) = area::visit(s, window)
    {
        crate::ui::focus(tx, crate::holder::pane_key(visit.chat_pane()));
        changed = true;
    }
    let deletes = &mut s.data.quick_sessions.deletes;
    let (mine, others) = std::mem::take(&mut deletes.leaving)
        .into_iter()
        .partition(|leaving| leaving.pressed.window == number);
    deletes.leaving = others;
    let mine: Vec<Leaving> = mine;
    for leaving in mine {
        changed |= leave(s, window, leaving, tx);
    }
    if focus_rail && let Some((_, next)) = rail_focus {
        sessions::focus_after_delete(s, window, next.as_ref(), tx);
        changed = true;
    }
    changed
}

/// Window `window` deleted a session. Its words for the chat go with it
/// unless its box changed since the press, which saw it as it stood then;
/// and the window goes Back if it still shows that chat with nothing to
/// keep. Returns whether it went.
fn leave(
    s: &mut App,
    window: WindowId,
    Leaving {
        row,
        pressed: Pressed { chat, seen, .. },
    }: Leaving,
    tx: &mut Tx,
) -> bool {
    let number = s.windows.number(window);
    let chats = &mut s.data.quick_sessions.chats;
    if chats.holds_message(number, &chat) && chats.box_state(number, &chat) != seen {
        return false;
    }
    chats.drop_box(number, &chat);
    super::chats::forget_draft(s, number, &chat);
    area::forget(s, &row);
    if area::visit(s, window).is_none_or(|visit| visit.shown.row != row) {
        return false;
    }
    area::back(s, window);
    // A dialog opened since keeps the keyboard; it is not this page's.
    let back = Shown::peek(&s.windows.get(window).dialog).is_none();
    s.uncover(back, tx);
    tx.instant();
    true
}

/// The name a sentence calls the computer `owner` by: "This computer" for
/// the one the app runs on, else `name`, as its sessions' rows give it.
pub(crate) fn owner_name(s: &App, owner: &OwnerKey, name: &str) -> String {
    let here = Shown::peek(&s.data.project_computers).this_computer();
    if here == Some(owner.as_str()) {
        "This computer".to_owned()
    } else {
        name.to_owned()
    }
}
