//! Edit and Delete on a message its chat still lists as waiting. The entry
//! and the draft are separate: touching the draft before the chat releases
//! the message would give the person a second copy of a delivered message.

use super::{App, WindowId, chat_writes};
use crate::shown::{Shown, ShownBy};
use crate::source::Data;
use crate::source::quick_sessions::chats;
use crate::source::reach::{ChatAt, ChatDestination, QuickReached};
use crate::source::screen_reader::{self, Target};
use alfonso_chat::list::shared::{Kind, State};
use alfonso_chat::list::thing::{SentHere, Withdrawal as Line};
use alfonso_core::panes::chat_files::take_back_operation;
use alfonso_core::wire::outbox::withdrawal::{
    Now, Outcome, Request, RequestId, Shows, Step, Withdrawal, WriteId,
};
use alfonso_core::wire::outbox::{self, Promote, SavedMessage, SendState, Sent};
use alfonso_core::wire::quick_chat::{QuickChatKey, listed_computer};
use alfonso_core::wire::transcript::Key;
use rune::Tx;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::mpsc;

mod advance;

#[derive(Default)]
pub(super) struct Withdrawals {
    pending: Vec<Pending>,
    notes: HashMap<Key, HashMap<String, Line>>,
}

struct Pending {
    chat: Key,
    sent: Sent,
    edit: bool,
    window: Option<WindowId>,
    saved: SavedMessage,
    task: Option<Withdrawal>,
    phase: Phase,
}

enum Phase {
    Restore(Vec<u8>),
    Store(WriteId),
    Saving(WriteId, Option<crate::snapshot_writer::Queued>),
    Ask(Request),
    Await(RequestId, mpsc::Receiver<Outcome>),
    Check,
    Return,
    Unconfirmed,
}

fn eligible(sent: &Sent) -> bool {
    matches!(sent.state, SendState::Taken | SendState::Held)
        && matches!(sent.promote, Promote::Not | Promote::Failed { .. })
}

impl Withdrawals {
    #[cfg(test)]
    pub(super) fn answer_for_test(&mut self, id: &str, delivered: bool) -> bool {
        let Some(p) = self.pending.iter_mut().find(|p| p.sent.id == id) else {
            return false;
        };
        let Phase::Ask(request) = &p.phase else {
            return false;
        };
        let (send, receive) = mpsc::channel();
        let body = if delivered {
            serde_json::json!({"gone": [], "stays": {(id): "delivered"}})
        } else {
            serde_json::json!({"gone": [id], "stays": {}})
        };
        send.send(Outcome::Answered(
            serde_json::json!({"result":body}).to_string(),
        ))
        .unwrap();
        p.phase = Phase::Await(request.number, receive);
        true
    }

    pub(super) fn restore(drafts: &crate::drafts::DraftsFile) -> Self {
        let mut this = Self::default();
        for (agent, messages) in drafts.sent() {
            for saved in messages {
                if let Some((sent, edit, record)) = saved.withdrawal(agent) {
                    this.pending.push(Pending {
                        chat: (sent.harness.clone(), sent.session.clone()),
                        sent,
                        edit,
                        window: None,
                        saved: saved.clone(),
                        task: None,
                        phase: Phase::Restore(record),
                    });
                }
            }
        }
        this
    }

    /// Also covers a chat update that removed the row before the answer
    /// arrived. The draft and the file references change in one snapshot.
    pub(super) fn keep(&self, kept: &mut BTreeMap<String, Vec<SavedMessage>>) {
        for pending in &self.pending {
            let rows = kept.entry(pending.sent.agent.clone()).or_default();
            if let Some(row) = rows
                .iter_mut()
                .find(|row| row.message_id() == pending.sent.id)
            {
                *row = pending.saved.clone();
            } else {
                rows.push(pending.saved.clone());
            }
        }
    }

    pub(super) fn busy(&self, agent: &str, id: &str) -> bool {
        self.pending
            .iter()
            .any(|p| p.sent.agent == agent && p.sent.id == id)
    }

    pub(super) fn standings(&self, chat: &Key, rows: &mut HashMap<String, SentHere>) {
        if let Some(notes) = self.notes.get(chat) {
            for (id, line) in notes {
                rows.entry(id.clone()).or_default().withdrawal = Some(*line);
            }
        }
        for p in self.pending.iter().filter(|p| &p.chat == chat) {
            rows.entry(p.sent.id.clone()).or_default().withdrawal = Some(p.line());
        }
    }

    pub(super) fn standing(&self, chat: &Key, sent: &Sent) -> Option<Line> {
        if let Some(p) = self
            .pending
            .iter()
            .find(|p| p.sent.id == sent.id && &p.chat == chat)
        {
            return Some(p.line());
        }
        if (&sent.harness, &sent.session) != (&chat.0, &chat.1) || !eligible(sent) {
            return Some(Line::Ineligible);
        }
        self.notes.get(chat)?.get(&sent.id).copied()
    }
}

enum Place {
    Fonso(ChatDestination),
    Session(QuickChatKey, QuickReached, u64),
}

struct Press {
    place: Place,
    pane: u64,
    chat: Key,
    agent: String,
    id: String,
    original: Option<Sent>,
}

fn original(data: &Data, chat: &Key, id: &str) -> Option<Sent> {
    let outbox = if listed_computer(chat).is_some() {
        &data.quick_sessions.chats.sent
    } else {
        &data.outbox
    };
    outbox.get(id)
}

fn waiting(data: &Data, chat: &Key, id: &str) -> bool {
    let Some(list) = data
        .held_chat_list(chat)
        .filter(|list| list.refused().is_none())
    else {
        return false;
    };
    let held = list.held();
    let Some(entry) = held.entry(id) else {
        return false;
    };
    data.chat_now(chat)
        .is_some_and(|now| now.can_take_back(entry))
        && held.chat().is_some_and(|row| {
            row.content
                .get("sender")
                .and_then(|s| s.get("takeBack"))
                .and_then(serde_json::Value::as_bool)
                == Some(true)
        })
}

impl Press {
    fn current(&self, data: &Data) -> bool {
        let here = match &self.place {
            Place::Fonso(place) => {
                !data.waiting_to_write(&self.agent)
                    && *place == ChatDestination::of(data, &self.agent)
            }
            Place::Session(chat, route, claim) => {
                route.current(data) && data.quick_sessions.chats.claims(chat, *claim)
            }
        };
        here && waiting(data, &self.chat, &self.id)
            && self.original == original(data, &self.chat, &self.id)
    }

    fn offered(&self, s: &App, window: WindowId) -> bool {
        let shown = match &self.place {
            Place::Fonso(_) => chat_writes::shows(s, window, self.pane, &self.agent),
            Place::Session(chat, _, _) => {
                chats::writes_in(s, window, chat)
                    && crate::source::quick_sessions::area::visit(s, window)
                        .is_some_and(|v| v.chat_shown() == Some(self.pane))
            }
        };
        shown
            && !s.withdrawals.busy(&self.agent, &self.id)
            && self.current(&s.data)
            && !matches!(
                s.withdrawals
                    .notes
                    .get(&self.chat)
                    .and_then(|rows| rows.get(&self.id)),
                Some(Line::Delivered | Line::Unsupported | Line::Removed)
            )
    }
}

fn time(s: &App, tx: &Tx) -> Now {
    Now {
        real: s.app_clock_ms(),
        steady: (crate::shared_clock::now(s, tx).seconds() * 1000.) as i64,
    }
}

impl App {
    pub(super) fn withdraw_waiting(
        &mut self,
        pane: u64,
        agent: &str,
        id: &str,
        (edit, shown): (bool, &ChatAt),
        control: &str,
        tx: &mut Tx,
    ) {
        let window = self.windows.id_of(tx.window_key());
        let (place, chat, operation) = if let Some(chat) = self.quick_chat_of(window, agent) {
            let sessions = &self.data.quick_sessions.chats;
            let Some(route) = sessions.held_route(&chat) else {
                return;
            };
            let mut op = take_back_operation(chat.session(), id);
            op.target = chats::send::target(&chat);
            (
                Place::Session(chat.clone(), route, sessions.claim(&chat)),
                chat.listed(),
                op,
            )
        } else {
            let Some(chat) = shown.key.as_ref() else {
                return;
            };
            let place = ChatDestination::of(&self.data, agent);
            if place.at != *shown {
                return;
            }
            (
                Place::Fonso(place),
                chat.clone(),
                shown.operation(take_back_operation(&chat.1, id)),
            )
        };
        let local = original(&self.data, &chat, id);
        if edit && local.is_none() {
            return;
        }
        if let Some(sent) = &local
            && (!eligible(sent)
                || sent.agent != agent
                || (&sent.harness, &sent.session) != (&chat.0, &chat.1)
                || (listed_computer(&chat).is_none() && !self.data.sent_computer(sent)))
        {
            return;
        }
        let checked = Rc::new(Press {
            place,
            pane,
            chat,
            agent: agent.into(),
            id: id.into(),
            original: local,
        });
        let (current, arrived) = (checked.clone(), checked.clone());
        let summary = if edit {
            "Take the waiting message back to edit it"
        } else {
            "Delete the waiting message"
        };
        let press = self.press_kind(control, tx);
        screen_reader::perform(
            self,
            tx,
            "chat-take-back",
            summary.into(),
            press,
            Target::new(
                move |s, w| current.offered(s, w).then(|| operation.clone()),
                move |data, _| arrived.current(data),
            ),
            move |s, tx| {
                let now = time(s, tx);
                let chat = checked.chat.clone();
                let sent = checked.original.clone().unwrap_or_else(|| {
                    // A delete from a different device has no local contents.
                    let mut remote = outbox::new_sent(
                        &checked.agent,
                        &chat,
                        String::new(),
                        vec![],
                        now.real,
                        false,
                        None,
                    );
                    remote.id.clone_from(&checked.id);
                    remote.computer = s
                        .data
                        .write_place(&checked.agent)
                        .fingerprint()
                        .map(str::to_owned);
                    remote.state = SendState::Taken;
                    remote
                });
                let Some((task, steps)) = Withdrawal::begin(&sent, edit, now) else {
                    return;
                };
                let [Step::Save(write, bytes)] = &steps[..] else {
                    return;
                };
                let Some(saved) = SavedMessage::withdrawing(&sent, edit, bytes) else {
                    return;
                };
                let pending = Pending {
                    chat,
                    sent,
                    edit,
                    window: Some(window),
                    saved,
                    task: Some(task),
                    phase: Phase::Saving(*write, None),
                };
                s.withdrawals.pending.push(pending);
                s.keep_chat_sent();
                Shown::quiet(&mut s.drafts).flush_pending(false);
                let saved = s.drafts.queued();
                s.withdrawals.pending.last_mut().unwrap().phase = Phase::Saving(*write, saved);
                tx.instant();
                s.show_sent();
            },
        );
    }
}
