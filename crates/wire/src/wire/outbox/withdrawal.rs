//! A chat entry which is already waiting can only be withdrawn, never sent
//! again. The shared outbox handles a chat update that arrives before the
//! reply to the request. The desktop keeps the original files.

use super::Sent;
use crate::wire::Op;
use crate::wire::quick_chat::{listed_computer, listed_session};
use chat_outbox::{
    Action, Address, Answer, Brought, Change, ChatShows, ComputerId, Door, Event, FileId, Found,
    Kept, MessageId, Mode, Outbox, Record, Standing, State, To, Was, Why, bring,
};
pub use chat_outbox::{NotRun, Now, Outcome, Request, RequestId, Shows, TookBack, WriteId};
use serde_json::Value;

/// A separate instance owns just the message the person selected. Unsent
/// messages keep their place in the desktop's send queue. In particular
/// introducing a message here cannot cause another send.
pub struct Withdrawal {
    inner: Outbox,
    id: MessageId,
    address: Address,
    edit: bool,
}

#[derive(Debug)]
pub enum Step {
    Save(WriteId, Vec<u8>),
    Ask(Request),
    ReturnToDraft,
    Removed,
    Delivered,
    StillWaiting,
    Unsupported,
    NotSaved,
    Unconfirmed,
}

fn address(sent: &Sent) -> Address {
    let key = (sent.harness.clone(), sent.session.clone());
    let computer = listed_computer(&key).or(sent.computer.as_deref());
    Address {
        computer: ComputerId::new(computer.unwrap_or("here")),
        harness: sent.harness.clone(),
        session: listed_session(&key).to_owned(),
    }
}

impl Withdrawal {
    /// Begin only after the caller has checked the press and the chat’s
    /// current offer to release the selected waiting entry.
    /// No computer is connected while the existing message is introduced:
    /// the first fact about it is the entry, not a send with a lost answer.
    pub fn begin(sent: &Sent, edit: bool, now: Now) -> Option<(Self, Vec<Step>)> {
        let id = MessageId::new(&sent.id);
        let chat = address(sent);
        let message = Brought {
            id: id.clone(),
            first_id: None,
            to: To::Chat {
                chat: chat.clone(),
                mode: Some(Mode::Queue),
            },
            text: sent.text.as_str().into(),
            files: (0..sent.files.len())
                .map(|i| FileId::new(i.to_string()))
                .collect(),
            written: sent.at,
            was: Was::MayHaveLeft {
                door: Door::Chat(chat.clone()),
                first_at: sent.at,
                given: Vec::new(),
            },
        };
        let kept = bring(&[], vec![message], now);
        let (mut inner, initial) = Outbox::start(
            Found {
                kept,
                follow: false,
            },
            now,
        );
        let entry = Event::ChatShows(ChatShows {
            chat: chat.clone(),
            messages: vec![(id.clone(), Shows::Waits { awaits: None })],
        });
        // The desktop already holds the message. Save it and the request to
        // edit or delete it together in the first durable snapshot below.
        let mut actions = initial;
        actions.extend(inner.handle(entry, now));
        while let Some(action) = actions.pop() {
            match action {
                Action::Write(write) => {
                    actions.extend(inner.handle(Event::Stored(write.number), now))
                }
                Action::Changed(_) => (),
                _ => return None,
            }
        }
        if !matches!(inner.message(&id)?.state, State::Taken { .. }) {
            return None;
        }
        inner.handle(
            Event::ChatTakesBack {
                chat: chat.clone(),
                is_offered: true,
            },
            now,
        );
        inner.handle(Event::Computer(chat.computer.clone(), Standing::Here), now);
        let command = if edit {
            Event::Edit(id.clone())
        } else {
            Event::Delete(id.clone())
        };
        // The shared outbox does not show the request until this write succeeds.
        // The outbox can also invalidate the old buttons with Changed.
        // Nothing except a single write for this message may leave here.
        let actions = inner.handle(command, now);
        let mut effects = actions
            .iter()
            .filter(|action| !matches!(action, Action::Changed(named) if *named == id));
        let (Some(Action::Write(write)), None) = (effects.next(), effects.next()) else {
            return None;
        };
        let [Change::Keep { id: named, record }] = &write.changes[..] else {
            return None;
        };
        if *named != id {
            return None;
        }
        let save = Step::Save(write.number, record.bytes().to_vec());
        Some((
            Self {
                inner,
                id,
                address: chat,
                edit,
            },
            vec![save],
        ))
    }

    /// A recovered request must still be a withdrawal for this exact chat.
    /// A send, an unreadable record or a change of destination cannot inherit it.
    pub fn resume(sent: &Sent, edit: bool, bytes: Vec<u8>, now: Now) -> Option<(Self, Vec<Step>)> {
        let id = MessageId::new(&sent.id);
        let address = address(sent);
        let kept = vec![Kept {
            id: id.clone(),
            record: Record::new(bytes),
        }];
        let (inner, initial) = Outbox::start(
            Found {
                kept,
                follow: false,
            },
            now,
        );
        let message = inner.message(&id)?;
        let returning = edit && taken_back(&message.state);
        if !matches!(&message.to, To::Chat { chat, .. } if chat == &address)
            || message.text.as_ref() != sent.text
            || message.files.len() != sent.files.len()
            || (!returning
                && message.taking_back
                    != Some(if edit {
                        chat_outbox::TakingBack::Edit
                    } else {
                        chat_outbox::TakingBack::Delete
                    }))
        {
            return None;
        }
        let mut this = Self {
            inner,
            id,
            address,
            edit,
        };
        // The app may have closed after saving the confirmation but before
        // replacing it with the draft. No connection is needed to finish.
        if returning {
            let steps = this.return_words(now);
            return Some((this, steps));
        }
        let mut steps = this.steps(initial);
        steps.extend(this.advance(
            Event::Computer(this.address.computer.clone(), Standing::Here),
            now,
        ));
        Some((this, steps))
    }

    pub fn saved(&mut self, write: WriteId, ok: bool, now: Now) -> Vec<Step> {
        let steps = self.advance(
            if ok {
                Event::Stored(write)
            } else {
                Event::NotStored(write)
            },
            now,
        );
        if ok && steps.is_empty() && self.confirmed_edit() {
            self.return_words(now)
        } else {
            steps
        }
    }

    pub fn may_dispatch(&self, request: &Request, now: Now) -> bool {
        self.inner.may_dispatch(request, now)
    }

    pub fn answered(&mut self, request: RequestId, outcome: Outcome, now: Now) -> Vec<Step> {
        let answer = TookBack::read(&outcome, &self.id);
        let mut steps = self.advance(Event::Ended(request, outcome), now);
        if matches!(answer, TookBack::CannotBe | TookBack::HasArrived) {
            for step in &mut steps {
                if matches!(step, Step::StillWaiting) {
                    *step = if answer == TookBack::CannotBe {
                        Step::Unsupported
                    } else {
                        Step::Delivered
                    };
                }
            }
        }
        steps
    }

    pub fn observed(&mut self, shows: Shows, now: Now) -> Vec<Step> {
        self.advance(
            Event::ChatShows(ChatShows {
                chat: self.address.clone(),
                messages: vec![(self.id.clone(), shows)],
            }),
            now,
        )
    }

    pub fn wake_at(&self) -> Option<i64> {
        self.inner.wake_at()
    }

    pub fn tick(&mut self, now: Now) -> Vec<Step> {
        self.advance(Event::Tick, now)
    }

    fn advance(&mut self, event: Event, now: Now) -> Vec<Step> {
        let actions = self.inner.handle(event, now);
        self.steps(actions)
    }

    fn confirmed_edit(&self) -> bool {
        self.edit
            && self
                .inner
                .message(&self.id)
                .is_some_and(|msg| taken_back(&msg.state))
    }

    /// Edit is two separate operations. The first stops the message. Only
    /// the second, local operation can transfer its words to the draft.
    fn return_words(&mut self, now: Now) -> Vec<Step> {
        let actions = self.inner.handle(Event::Edit(self.id.clone()), now);
        let mut writes = actions
            .iter()
            .filter(|a| !matches!(a, Action::Changed(id) if *id == self.id));
        if let (Some(Action::Write(write)), None) = (writes.next(), writes.next())
            && let [
                Change::HandBack {
                    id,
                    to: To::Chat { chat, .. },
                    ..
                },
            ] = &write.changes[..]
            && id == &self.id
            && chat == &self.address
        {
            // This outbox owns only the withdrawal. The desktop replaces
            // its record and files with the draft in a single snapshot.
            return vec![Step::ReturnToDraft];
        }
        vec![Step::Unconfirmed]
    }

    fn steps(&self, actions: Vec<Action>) -> Vec<Step> {
        let mut steps = Vec::new();
        for action in actions {
            match action {
                Action::Write(write) => match &write.changes[..] {
                    [Change::Keep { id, record }] if *id == self.id => {
                        let step = match self.inner.message(id) {
                            Some(msg) if self.confirmed_edit() || msg.taking_back.is_some() => {
                                Step::Save(write.number, record.bytes().to_vec())
                            }
                            Some(msg) if matches!(msg.state, State::Taken { .. }) => {
                                Step::StillWaiting
                            }
                            _ => Step::Unconfirmed,
                        };
                        steps.push(step);
                    }
                    [Change::Bare { id, .. }] if *id == self.id => {
                        steps.push(if self.edit {
                            Step::Delivered
                        } else {
                            Step::Removed
                        });
                    }
                    _ => return vec![Step::Unconfirmed],
                },
                Action::Send(call) => {
                    let op = Op::OccipitalChatTakeBack;
                    let params = serde_json::json!({"harness": self.address.harness, "session": self.address.session, "ids": [self.id.as_str()]});
                    if call.operation != op.name()
                        || call.service != "occipital"
                        || call.door != Door::Chat(self.address.clone())
                        || call.computer != self.address.computer
                        || serde_json::from_str::<Value>(&call.params).ok().as_ref()
                            != Some(&params)
                    {
                        return vec![Step::Unconfirmed];
                    }
                    steps.push(Step::Ask(call));
                }
                Action::Reply {
                    answer: Answer::HasArrived,
                    ..
                } => return vec![Step::Delivered],
                Action::Reply {
                    answer: Answer::NotStored,
                    ..
                } => return vec![Step::NotSaved],
                Action::Reply {
                    answer: Answer::NotNow | Answer::NotTakenBack,
                    ..
                } if steps.is_empty() => steps.push(Step::StillWaiting),
                Action::Changed(_) | Action::Reply { .. } => (),
                _ => return vec![Step::Unconfirmed],
            }
        }
        steps
    }
}

fn taken_back(state: &State) -> bool {
    matches!(
        state,
        State::Stopped {
            why: Why::TakenBack,
            ..
        }
    )
}

#[cfg(test)]
mod tests;
