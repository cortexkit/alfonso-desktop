//! Deleting a quick session, from the sheet that asks to what each window
//! does once the session is gone.
//!
//! A sheet belongs to the visit it was opened in ([`Asked`]), as a message
//! and a hold on Stop do. Once the window shows something else, or takes the
//! visit's panes from another part of its page, the sheet closes and its
//! button deletes nothing, though the window come back to the session.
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
use crate::source::reach::QuickReached;
use crate::state::WindowId;

/// The input gate's name for the sheet's deleting button, and its key.
pub(crate) const CONFIRM: &str = "quick-delete-confirm";

/// The session a window's actions menu or delete sheet is about, and the
/// visit and panes it was opened from.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Asked {
    pub(crate) shown: ShownChat,
    pub(crate) at: At,
}

impl Asked {
    /// Whether window `which` still shows the visit this was asked in, with
    /// its panes from the same part of the page.
    pub(crate) fn stands(&self, s: &App, which: impl Which) -> bool {
        area::visit(s, which)
            .is_some_and(|visit| visit.shown == self.shown && visit.at().same_source(self.at))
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
/// window still shows that visit and the row was proved ever since the
/// review. It passes the input gate once and hands off one `session.delete`,
/// over the very link that was reviewed. Returns whether it went.
pub(crate) fn press(s: &mut App, asked: &Asked, review: u64, tx: &mut Tx) -> bool {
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
    let sheet_over = Shown::peek(&s.windows.get(window).dialog)
        .as_ref()
        .and_then(crate::rail::quick_delete::opened)
        .is_some_and(|opened| {
            let gone = !s
                .data
                .quick_sessions
                .chats
                .sendable(&opened.asked.shown.chat);
            gone || !opened.asked.stands(s, window)
        });
    if sheet_over {
        crate::dialog::close(s, tx);
        changed = true;
    }
    // The button that opened the menu or the sheet acts on nothing any more,
    // so the chat's rows take the keyboard, where the window still shows one.
    if (closed || sheet_over)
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
