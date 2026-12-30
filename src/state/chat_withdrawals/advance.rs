//! Each request has its own reply channel. Once a watch settles the request,
//! dropping the receiver also discards a late answer to the same press.

use super::*;
use alfonso_core::wire::outbox::withdrawal::NotRun;

impl App {
    pub(crate) fn poll_withdrawals(&mut self, tx: &mut Tx) -> bool {
        if self.windows.get(tx.window_key()).gate.looks_only() {
            return false;
        }
        self.withdrawals.notes.retain(|chat, notes| {
            let Some(list) = self.data.held_chat_list(chat) else {
                return false;
            };
            notes.retain(|id, _| {
                list.held()
                    .entry(id)
                    .is_some_and(|entry| entry.state == State::Waiting)
            });
            !notes.is_empty()
        });
        if self.withdrawals.pending.is_empty() {
            return false;
        }
        let now = time(self, tx);
        let mut changed = false;
        let mut pending = std::mem::take(&mut self.withdrawals.pending);
        pending.retain_mut(|p| {
            let before = p.line();
            match p.poll(self, now, tx) {
                Some(line) => {
                    self.withdrawals
                        .notes
                        .entry(p.chat.clone())
                        .or_default()
                        .insert(p.sent.id.clone(), line);
                    changed = true;
                    false
                }
                None => {
                    changed |= before != p.line() || matches!(p.phase, Phase::Store(_));
                    true
                }
            }
        });
        self.withdrawals.pending = pending;
        if changed {
            self.keep_chat_sent();
            Shown::quiet(&mut self.drafts).flush_pending(false);
            // The snapshot includes every pending edit, even when two
            // watches answered in this frame. Only its receipt allows the
            // next step, not the fact that a write was requested.
            for pending in &mut self.withdrawals.pending {
                if let Phase::Store(write) = pending.phase {
                    pending.phase = Phase::Saving(write, self.drafts.queued());
                    tx.wake_at(tx.clock() + 0.05);
                }
            }
            self.show_sent();
        }
        changed
    }
}

impl Pending {
    pub(super) fn line(&self) -> Line {
        match self.phase {
            Phase::Store(_) | Phase::Saving(..) | Phase::Await(..) => Line::Asking,
            Phase::Return => Line::Removed,
            _ => Line::Checking,
        }
    }

    fn same_chat(&self, data: &Data) -> bool {
        if listed_computer(&self.chat).is_some() {
            let chats = &data.quick_sessions.chats;
            chats.listed(&self.chat).is_some_and(|key| {
                crate::chat::subject::Subject::quick(key).key() == self.sent.agent
                    && chats.way_to(key).is_some()
            })
        } else {
            data.chat_of(&self.sent.agent).as_ref() == Some(&self.chat)
                && !data.waiting_to_write(&self.sent.agent)
                && data.sent_computer(&self.sent)
                && self.sent.runner().is_none_or(|runner| {
                    data.chat_runner(&self.sent.agent, &self.chat).as_deref() == Some(runner)
                })
        }
    }

    fn observed(&self, data: &Data) -> Option<Shows> {
        if !self.same_chat(data) {
            return None;
        }
        let held = data.held_chat_list(&self.chat)?.held();
        if held.is_withdrawn(&self.sent.id) {
            return Some(Shows::TakenBack);
        }
        let entry = held
            .entry(&self.sent.id)
            .filter(|e| e.kind == Kind::Person)?;
        match entry.state {
            State::Settled => Some(Shows::Arrived),
            State::Refused => Some(Shows::read("refused", &entry.content)),
            State::Unknown => Some(Shows::Unknown),
            _ => None,
        }
    }

    fn poll(&mut self, s: &mut App, now: Now, tx: &mut Tx) -> Option<Line> {
        let mut steps = Vec::new();
        if let Phase::Restore(bytes) = &mut self.phase {
            let Some((task, actions)) =
                Withdrawal::resume(&self.sent, self.edit, std::mem::take(bytes), now)
            else {
                // An older version may have left a record we cannot interpret.
                // Nothing can be sent from it; a later chat update still counts.
                self.phase = Phase::Unconfirmed;
                return None;
            };
            self.task = Some(task);
            self.phase = Phase::Check;
            steps = actions;
        }
        if let Phase::Saving(write, queued) = &self.phase {
            let saved = match queued {
                Some(queued) => queued.saved(),
                None => Some(false),
            };
            let Some(saved) = saved else {
                tx.wake_at(tx.clock() + 0.05);
                return None;
            };
            let task = self.task.as_mut()?;
            steps = task.saved(*write, saved, now);
            self.phase = Phase::Check;
        }
        // Prefer a definite delivery to a reply still on its way. The row
        // must come from the computer that took the message. An entry
        // with the same id on another computer proves nothing.
        if !matches!(self.phase, Phase::Return)
            && let Some(shows) = self.observed(&s.data)
            && let Some(task) = &mut self.task
        {
            let observed = task.observed(shows, now);
            if !observed.is_empty() {
                steps = observed;
                self.phase = Phase::Check;
            }
        }
        if let Phase::Await(number, answer) = &self.phase {
            let result = match answer.try_recv() {
                Ok(outcome) => Some(outcome),
                Err(mpsc::TryRecvError::Disconnected) => Some(Outcome::Unknown),
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                steps = self.task.as_mut()?.answered(*number, result, now);
                self.phase = Phase::Check;
            }
        }
        if steps.is_empty()
            && matches!(self.phase, Phase::Check | Phase::Await(..))
            && let Some(task) = &mut self.task
            && task.wake_at().is_some_and(|at| at <= now.steady)
        {
            steps = task.tick(now);
        }
        for step in steps {
            match step {
                Step::Ask(request) => self.phase = Phase::Ask(request),
                Step::ReturnToDraft => self.phase = Phase::Return,
                Step::Removed => {
                    self.remove(s);
                    return Some(Line::Removed);
                }
                Step::Delivered => return Some(Line::Delivered),
                Step::StillWaiting => return Some(Line::Unavailable),
                Step::Unsupported => return Some(Line::Unsupported),
                Step::NotSaved => return Some(Line::NotSaved),
                Step::Unconfirmed => self.phase = Phase::Unconfirmed,
                Step::Save(number, record) => {
                    self.saved = SavedMessage::withdrawing(&self.sent, self.edit, &record)?;
                    self.phase = Phase::Store(number);
                }
            }
        }
        match &self.phase {
            Phase::Ask(request) => {
                if !self.same_chat(&s.data) || !waiting(&s.data, &self.chat, &self.sent.id) {
                    return None;
                }
                let live = Shown::peek(&s.live).as_ref()?;
                let (send, receive) = mpsc::channel();
                if !self.task.as_ref()?.may_dispatch(request, time(s, tx)) {
                    let _ = send.send(Outcome::DidNotRun(NotRun::NoConnection));
                    tx.wake_at(tx.clock() + 0.05);
                } else if !live.withdraw_waiting(
                    &mut s.data,
                    &self.sent.agent,
                    &self.chat,
                    &self.sent.id,
                    move |outcome| {
                        let _ = send.send(outcome);
                    },
                ) {
                    return Some(Line::Unavailable);
                }
                self.phase = Phase::Await(request.number, receive);
            }
            Phase::Return if self.hand_back(s) => {
                self.remove(s);
                return Some(Line::Removed);
            }
            _ => {}
        }
        if matches!(self.phase, Phase::Check | Phase::Await(..))
            && let Some(at) = self.task.as_ref().and_then(Withdrawal::wake_at)
        {
            tx.wake_at(tx.clock() + (at - now.steady).max(1) as f64 / 1000.);
        }
        None
    }

    fn remove(&self, s: &mut App) {
        let outbox = if listed_computer(&self.chat).is_some() {
            &mut s.data.quick_sessions.chats.sent
        } else {
            &mut s.data.outbox
        };
        outbox.discard(&self.sent.id);
    }

    fn hand_back(&self, s: &mut App) -> bool {
        let agent = &self.sent.agent;
        if listed_computer(&self.chat).is_some() {
            let session = s.data.quick_sessions.chats.listed(&self.chat).cloned();
            let Some(session) = session else {
                return false;
            };
            let window = self
                .window
                .filter(|w| s.windows.find(*w).is_some())
                .or_else(|| {
                    s.windows
                        .ids()
                        .into_iter()
                        .find(|w| s.quick_chat_of(*w, agent).as_ref() == Some(&session))
                });
            let Some(window) = window else {
                return false;
            };
            let draft = s
                .data
                .quick_sessions
                .chats
                .draft_mut(s.windows.number(window), &session);
            let mut words = draft.words.saved();
            draft.files.restore_waiting(&mut words, &self.sent);
            draft.words.follow(&words, &s.model);
            chats::keep(s, window, &session);
        } else {
            let Some(chat) = ShownBy::quiet(&mut s.chat_composers).get_mut(agent) else {
                return false;
            };
            let mut draft = chat.draft.draft().clone();
            chat.files_mut().restore_waiting(&mut draft, &self.sent);
            ShownBy::apply_key(&mut s.chat_composers, agent, |_| true);
            s.set_chat_draft(agent, draft);
            s.save_chat_draft(agent);
        }
        true
    }
}
