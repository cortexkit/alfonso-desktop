//! The messages that quick sessions' computers took, until the chats' lists
//! have them, and the messages the chat could not deliver.
//!
//! A message leaves the box when its computer has accepted it, and its entry
//! comes with the chat's next notice, a moment later or a long one over a slow
//! network. In between it stands at the end of the chat as one that is on its
//! way, by the same code as a Fonso's. The first message of a session, which is
//! sent before there is a chat, does the same once the chat opens. From row to
//! entry nothing but the message's id decides.
//!
//! They are held in an [`Outbox`], for how a message stands and what its entry
//! changes about that ([`crate::source::chat_outbox`]). Each has its chat's
//! [`listed`](QuickChatKey::listed) name for a session, because two computers can
//! have sessions with the same id. After the initial send ([`super::send`]),
//! only another press can send an outgoing row again.
//!
//! One that waits behind a running turn offers Send now ([`send_now`]), where the
//! chat says that this app may do that.

use std::{collections::BTreeMap, rc::Rc};

use alfonso_chat::list::shared::{Kind, State};
use alfonso_core::attachments::Staged;
use alfonso_core::gate::Operation;
use alfonso_core::wire::conn::Write;
use alfonso_core::wire::head_model::Selection;
use alfonso_core::wire::outbox::{self, Behind, Choice, Promoted, SendState, Sent};
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::transcript::Readable;
use rune::Tx;

use super::send::target;
use super::{Authority, Chats, area, authority, writes_in};
use crate::chat::items::{Does, Sending};
use crate::chat::subject::Subject;
use crate::shown::Shown;
use crate::source::screen_reader::{self, Target};
use crate::source::{Data, reach::QuickReached};
use crate::state::{App, Which, chat_writes};

impl Chats {
    pub(crate) fn forget_retired(&self, kept: &mut BTreeMap<String, Vec<outbox::SavedMessage>>) {
        for chat in &self.retired {
            // A window may keep drawing the deleted session's last rows,
            // but there is no session in which to restore them next time.
            kept.remove(Subject::quick(chat).key());
        }
    }

    /// `chat`'s computer took the message `id`, which the person sent at `at`.
    pub(crate) fn took(
        &mut self,
        chat: &QuickChatKey,
        id: String,
        text: String,
        files: Vec<Staged>,
        at: i64,
    ) {
        let subject = Subject::quick(chat);
        let listed = chat.listed();
        let mut sent = outbox::new_sent(subject.key(), &listed, text, files, at, false, None);
        sent.id = id;
        sent.state = SendState::Taken;
        self.sent.sent.push(sent);
    }

    /// Lets go of the messages of `chat`, which nobody reads any more.
    pub(super) fn let_sent_go(&mut self, chat: &QuickChatKey) {
        let listed = chat.listed();
        let is_its = |sent: &outbox::Sent| (&sent.harness, &sent.session) == (&listed.0, &listed.1);
        Shown::apply(&mut self.sent, |held| {
            let before = held.sent.len();
            held.sent.retain(|sent| !is_its(sent));
            held.sent.len() != before
        });
    }
}

/// Program installation and settings belong to a Fonso, not to the quick
/// session's refusal. Every other action has a handler for this chat.
pub(crate) fn supports(does: Does) -> bool {
    match does {
        Does::InstallProgram | Does::ProgramSettings => false,
        Does::SendNow
        | Does::TryAgain
        | Does::CallDoctor
        | Does::ChooseModel
        | Does::Edit
        | Does::Delete
        | Does::Discard
        | Does::EditWaiting
        | Does::DeleteWaiting => true,
    }
}

pub(crate) fn keep_actions(sending: &mut Sending, keep: impl Fn(Does) -> bool) {
    sending
        .actions
        .retain(|action| action.does.is_none_or(&keep));
    if sending.press.is_some_and(|does| !keep(does)) {
        sending.press = None;
        sending.tip = None;
    }
}

pub(crate) fn local(data: &Data, chat: &QuickChatKey, id: &str) -> Option<Sent> {
    let listed = chat.listed();
    data.quick_sessions
        .chats
        .sent
        .get(id)
        .filter(|sent| (&sent.harness, &sent.session) == (&listed.0, &listed.1))
}

/// Edit restores the original contents in the pressing window, not in
/// another window open to the same session.
fn restore_words(s: &mut App, window: impl Which, chat: &QuickChatKey, sent: &Sent) {
    let number = s.windows.number(window);
    let draft = s.data.quick_sessions.chats.draft_mut(number, chat);
    let mut words = draft.words.saved();
    words.text = draft.files.restore_editing(&words.text, sent);
    draft.words.follow(&words, &s.model);
    let end = draft.words.after.text.len();
    draft.words.after.set_selection(end, end);
    super::keep(s, window, chat);
}

/// Puts away only a local copy. Once Chat Views lists the message, deleting
/// it would change the shared chat instead of just this outbox.
pub(crate) fn put_away_local(
    s: &mut App,
    window: impl Which,
    chat: &QuickChatKey,
    id: &str,
    choice: Choice,
) -> bool {
    if !matches!(choice, Choice::Edit | Choice::Delete | Choice::Discard)
        || !writes_in(s, window, chat)
    {
        return false;
    }
    let listed = chat.listed();
    if s.data.holds_entry(&listed, id) {
        return false;
    }
    let Some(sent) = local(&s.data, chat, id) else {
        return false;
    };
    if !s
        .data
        .quick_sessions
        .chats
        .sent
        .offers_at(id, s.clock.now())
        .contains(&choice)
    {
        return false;
    }
    if choice == Choice::Edit {
        restore_words(s, window, chat, &sent);
    }
    s.data.quick_sessions.chats.sent.discard(id);
    super::keep_drafts(s);
    s.keep_chat_sent();
    Shown::quiet(&mut s.drafts).flush_pending(false);
    true
}

/// A listed refusal needs the guarded retry if Chat Views offers one. A
/// listed unknown delivery, unlike a lost reply held here, cannot be replayed.
pub(crate) fn retry_plan(
    s: &App,
    chat: &QuickChatKey,
    sent: &Sent,
) -> Result<Option<Selection>, ()> {
    let listed = chat.listed();
    if s.data
        .held_chat_list(&listed)
        .and_then(|list| list.held().entry(&sent.id))
        .is_some_and(|entry| entry.state != State::Refused)
        || sent.placement_refusal().is_some()
    {
        return Err(());
    }
    chat_writes::guarded_retry_in(
        &s.data,
        &s.data.quick_sessions.chats.sent,
        &sent.agent,
        &listed,
        &sent.id,
        || {
            crate::dialog::model_moment::running_model(s, &listed).or_else(|| {
                s.windows.ids().into_iter().find_map(|window| {
                    let visit = area::visit(s, window).filter(|visit| visit.shown.chat == *chat)?;
                    Some(visit.known.as_ref()?.model.clone())
                })
            })
        },
    )
}

fn may_retry(s: &App, sent: &Sent) -> bool {
    let outbox = &s.data.quick_sessions.chats.sent;
    outbox
        .offers_at(&sent.id, s.clock.now())
        .iter()
        .any(|choice| matches!(choice, Choice::TryAgain | Choice::TryNow))
}

pub(crate) fn listed_failure(data: &Data, chat: &QuickChatKey, id: &str) -> Option<State> {
    let listed = chat.listed();
    let entry = data.held_chat_list(&listed)?.held().entry(id)?;
    (entry.kind == Kind::Person && matches!(entry.state, State::Refused | State::Unknown))
        .then_some(entry.state)
}

/// The press is for the row and its proven visit, not merely a session id
/// that could also be present on another computer.
struct Seat {
    chat: QuickChatKey,
    pane: u64,
    visit: Authority,
    route: QuickReached,
}

impl Seat {
    fn new(s: &App, window: impl Which, chat: &QuickChatKey, pane: u64) -> Option<Self> {
        if s.windows.get(window).gate.looks_only()
            || area::visit(s, window).is_none_or(|visit| visit.chat_shown() != Some(pane))
        {
            return None;
        }
        let (visit, route) = authority(s, window, chat)?;
        Some(Self {
            chat: chat.clone(),
            pane,
            visit,
            route,
        })
    }

    fn holds(&self, s: &App, window: impl Which) -> bool {
        Self::new(s, window, &self.chat, self.pane)
            .is_some_and(|seat| seat.visit == self.visit && seat.route.same_route(&self.route))
    }
}

pub(crate) fn retry(
    s: &mut App,
    pane: u64,
    chat: &QuickChatKey,
    id: &str,
    control: &str,
    tx: &mut Tx,
) {
    let Some(seat) = Seat::new(s, tx.window_key(), chat, pane) else {
        return;
    };
    let Some(sent) = local(&s.data, chat, id).filter(|sent| may_retry(s, sent)) else {
        return;
    };
    let Ok(plan) = retry_plan(s, chat, &sent) else {
        return;
    };
    let listed = listed_failure(&s.data, chat, id);
    let mut op = super::send::outgoing_operation(chat, &sent.text, &sent.files);
    let old = (plan.is_none() && sent.goes_as_new() && listed == Some(State::Refused))
        .then(|| id.to_owned());
    if let Some(model) = &plan {
        op = chat_writes::retry_operation(op, sent.replacing().unwrap_or(id), model);
    } else if let Some(old) = &old {
        op = alfonso_core::panes::chat_files::send_in_place_operation(op, old);
    }
    let press = s.press_kind(control, tx);
    let current = Rc::new((seat, sent, plan));
    let (arrival, dispatch) = (current.clone(), current.clone());
    screen_reader::perform(
        s,
        tx,
        "chat-retry",
        "Retry the selected chat message".into(),
        press,
        Target::new(
            move |s, w| {
                let (seat, sent, plan) = &*current;
                (seat.holds(s, w)
                    && s.live.is_some()
                    && may_retry(s, sent)
                    && local(&s.data, &seat.chat, &sent.id).as_ref() == Some(sent)
                    && listed_failure(&s.data, &seat.chat, &sent.id) == listed
                    && retry_plan(s, &seat.chat, sent).as_ref() == Ok(plan))
                .then(|| op.clone())
            },
            move |data, _| {
                let (seat, sent, _) = &*arrival;
                seat.route.current(data) && local(data, &seat.chat, &sent.id).as_ref() == Some(sent)
            },
        ),
        move |s, tx| {
            let (seat, sent, plan) = &*dispatch;
            let wall = s.clock.now();
            let outbox = &mut s.data.quick_sessions.chats.sent;
            let retry = match plan.as_ref().filter(|_| sent.replacing().is_none()) {
                Some(model) => outbox.replace_refusal(sent, model, wall),
                None => outbox.retry_at(
                    &sent.id,
                    sent.computer.as_deref(),
                    sent.binding,
                    &seat.chat.listed(),
                    Some(seat.chat.runner()),
                ),
            };
            let Some(mut message) = retry.and_then(|id| outbox.get(&id)) else {
                return;
            };
            s.keep_chat_sent();
            Shown::quiet(&mut s.drafts).flush_pending(false);
            let write = Write::new(seat.route.conn.clone(), Default::default());
            (message.harness, message.session) = seat.chat.pair();
            message.readable = Readable::Ready;
            if let Some(live) = s.live.as_ref() {
                live.dispatch_outgoing(
                    &mut s.data,
                    write,
                    message,
                    s.drafts.queued(),
                    s.clock.clone(),
                    |data| &mut data.quick_sessions.chats.sent,
                );
            }
            if let Some(old) = old {
                s.send_take_back(&seat.chat.listed(), &old);
            }
            tx.instant();
            s.show_sent();
        },
    );
}

pub(crate) fn take_back(
    s: &mut App,
    pane: u64,
    chat: &QuickChatKey,
    id: &str,
    edit: bool,
    control: &str,
    tx: &mut Tx,
) {
    let Some(seat) = Seat::new(s, tx.window_key(), chat, pane) else {
        return;
    };
    let Some(state) = listed_failure(&s.data, chat, id) else {
        return;
    };
    let sent = local(&s.data, chat, id);
    if edit && (state != State::Refused || sent.is_none()) {
        return;
    }
    let mut op = alfonso_core::panes::chat_files::take_back_operation(chat.session(), id);
    op.target = target(chat);
    let press = s.press_kind(control, tx);
    let check = Rc::new((seat, id.to_owned(), sent));
    let (arrive, commit) = (check.clone(), check.clone());
    let still_listed = move |data: &Data, (seat, id, sent): &(Seat, String, Option<Sent>)| {
        seat.route.current(data)
            && listed_failure(data, &seat.chat, id) == Some(state)
            && local(data, &seat.chat, id) == *sent
    };
    screen_reader::perform(
        s,
        tx,
        "chat-take-back",
        "Delete the selected chat message".into(),
        press,
        Target::new(
            move |s, w| {
                (check.0.holds(s, w) && s.live.is_some() && still_listed(&s.data, &check))
                    .then(|| op.clone())
            },
            move |data, _| still_listed(data, &arrive),
        ),
        move |s, tx| {
            let (seat, id, sent) = &*commit;
            if edit && let Some(sent) = sent {
                restore_words(s, tx.window_key(), &seat.chat, sent);
                super::keep_drafts(s);
                s.data.quick_sessions.chats.sent.discard(id);
                s.keep_chat_sent();
                Shown::quiet(&mut s.drafts).flush_pending(false);
            }
            s.send_take_back(&seat.chat.listed(), id);
            s.show_sent();
        },
    );
}

/// What a press on Send now authorises: moving this one message of `chat` into
/// the turn that runs there.
pub(crate) fn operation(chat: &QuickChatKey, message: &str) -> Operation {
    Operation {
        kind: "session.promote_send",
        target: target(chat),
        choice: message.to_owned(),
    }
}

/// Whether message `id` of `chat` can be moved into the turn that runs.
fn offered(s: &App, chat: &QuickChatKey, id: &str) -> bool {
    let Some(sent) = s.data.quick_sessions.chats.sent.get(id) else {
        return false;
    };
    let listed = chat.listed();
    let held = s.data.held_chat_list(&listed).map(|follow| follow.held());
    let entry = held.and_then(|held| held.entry(id));
    let may_move = s
        .data
        .chat_now(&listed)
        .is_some_and(|now| now.in_turn() && now.promotable_ids(entry.into_iter()).next().is_some());
    let behind = Behind {
        name: String::new(),
        send_now: may_move,
    };
    (&sent.harness, &sent.session) == (&listed.0, &listed.1)
        && sent.state == SendState::Taken
        && outbox::offers_send_now(&sent, &behind)
}

/// A press on Send now under message `id`, on `control` in pane `pane` of the
/// window `tx` runs in. It passes the input gate once and sends one request over
/// the session's proven link. An answer that is lost is said as uncertain under
/// the message, and only another press asks again, as the same request.
pub(crate) fn send_now(
    s: &mut App,
    pane: u64,
    chat: &QuickChatKey,
    id: &str,
    control: &str,
    tx: &mut Tx,
) {
    let which = s.windows.id_of(tx.window_key());
    let is_drawn = area::visit(s, which).is_some_and(|visit| visit.chat_shown() == Some(pane));
    let Some((_, route)) = authority(s, which, chat).filter(|_| is_drawn) else {
        return;
    };
    if s.live.is_none() || !offered(s, chat, id) {
        return;
    }
    if !s.allows(control, &operation(chat, id), tx) {
        return;
    }
    let Some(request) = s.data.quick_sessions.chats.sent.begin_promote(id) else {
        return;
    };
    tx.instant();
    let Some(live) = s.live.as_ref() else {
        return;
    };
    let write = Write::new(route.conn.clone(), Default::default());
    let (out, key, id) = (live.out.clone(), chat.pair(), id.to_owned());
    live.runtime.spawn(async move {
        let result: Result<Promoted, _> = outbox::send_promote(&write, &key, &id, &request).await;
        out.change(move |data| data.quick_sessions.chats.sent.promoted(&id, result));
    });
    s.sync_chat_panes(which);
}
