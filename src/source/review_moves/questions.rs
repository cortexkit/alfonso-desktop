//! A question's old computer cannot say whether it moved or ended. Use the
//! same holder lookup as for reviews, then read the question on that holder.

use std::collections::{HashMap, HashSet};

use alfonso_core::model::{Ask, AskKind};
use alfonso_core::wire::asks::{self, Pending};
use alfonso_core::wire::review_moves::{Unlisted, unlisted};

use super::{Data, Home, Live, Shown, WritePlace};

#[derive(Default)]
pub(super) struct Questions {
    by_id: HashMap<String, Question>,
    writing: HashSet<String>,
}

struct Question {
    asked: WritePlace,
    shown: Ask,
    session: Option<String>,
    revision: Option<u64>,
    known_moved: bool,
    last_home: Option<Home>,
    state: State,
}

enum State {
    Looking,
    Reading(WritePlace),
    Unread(WritePlace),
    Found { at: WritePlace, revised: bool },
    Gone,
}

impl Data {
    pub(crate) fn follow_missing_question(
        &mut self,
        shown: Ask,
        asked: WritePlace,
        known_moved: bool,
    ) -> bool {
        if shown.agent.is_empty() || shown.kind != AskKind::Ask {
            return false;
        }
        let pending = self.asks.listed_on(asked.computer(), &shown.id);
        if pending.is_some_and(|row| row.head_agent.is_some() || row.hire_decision.is_some()) {
            return false;
        }
        let session = pending.and_then(|row| row.asker_session.clone());
        let revision = pending
            .map(|row| row.revision)
            .or_else(|| shown.form.as_ref().map(|form| form.revision));
        self.look_up_home(&shown.agent);
        self.review_moves.questions.by_id.insert(
            shown.id.clone(),
            Question {
                asked,
                shown,
                session,
                revision,
                known_moved,
                last_home: None,
                state: State::Looking,
            },
        );
        true
    }

    pub(crate) fn begin_question_write(&mut self, id: &str) -> bool {
        Shown::quiet(&mut self.review_moves)
            .questions
            .writing
            .insert(id.to_owned())
    }

    pub(crate) fn finish_question_write(&mut self, id: &str) {
        Shown::quiet(&mut self.review_moves)
            .questions
            .writing
            .remove(id);
    }

    /// Blocks a press both during the reads and if a previously verified
    /// link changed before its replacement could show the question.
    pub(crate) fn question_move_pending(&self, id: &str) -> bool {
        self.review_moves
            .questions
            .by_id
            .get(id)
            .is_some_and(|question| match &question.state {
                State::Found { at, .. } => {
                    !at.link_current(self)
                        || self
                            .home(&question.shown.agent)
                            .is_some_and(|home| home.computer() != at.computer())
                        || self
                            .asks
                            .listed_on(at.computer(), id)
                            .is_some_and(|row| !question.matches(row))
                }
                State::Gone => false,
                _ => true,
            })
    }

    pub(crate) fn moved_question(&self, id: &str) -> Option<(&WritePlace, bool)> {
        let question = self.review_moves.questions.by_id.get(id)?;
        match &question.state {
            State::Found { at, revised } if !self.question_move_pending(id) => Some((at, *revised)),
            _ => None,
        }
    }

    pub(crate) fn moved_question_gone(&self, id: &str) -> bool {
        self.asks.over(id)
            && self
                .review_moves
                .questions
                .by_id
                .get(id)
                .is_some_and(|question| matches!(question.state, State::Gone))
    }

    fn question_move_read(
        &mut self,
        id: &str,
        at: WritePlace,
        read: Result<Option<Pending>, String>,
    ) {
        let Some(question) = self.review_moves.questions.by_id.get(id) else {
            return;
        };
        if !matches!(&question.state, State::Reading(asked) if *asked == at) {
            return;
        }
        let home = self.home_looked_up(&question.shown.agent);
        if !at.link_current(self)
            || !matches!(home, Some(super::Home::Computer(computer)) if computer.as_deref() == at.computer())
        {
            self.review_moves.questions.by_id.get_mut(id).unwrap().state = State::Looking;
            return;
        }
        let state = match read {
            Ok(Some(row)) if question.matches(&row) => {
                let revised = question.revision != Some(row.revision)
                    || alfonso_core::model::asks_differently(&question.shown, &row.ask);
                if self.asks.found_after_move(at.computer(), row) {
                    State::Found { at, revised }
                } else {
                    State::Unread(at)
                }
            }
            Ok(None) => {
                self.asks.gone(id.to_owned());
                State::Gone
            }
            _ => State::Unread(at),
        };
        self.review_moves.questions.by_id.get_mut(id).unwrap().state = state;
    }
}

impl Question {
    fn matches(&self, row: &Pending) -> bool {
        row.ask.id == self.shown.id
            && row.ask.kind == self.shown.kind
            && row.ask.at == self.shown.at
            && row.head_agent.is_none()
            && row.hire_decision.is_none()
            && match row.asker_agent.as_deref() {
                Some(agent) => agent == self.shown.agent,
                None => self.session.is_some() && self.session == row.asker_session,
            }
    }
}

impl Live {
    pub(crate) fn follow_moved_questions(&self, data: &mut Data) {
        let next: Vec<_> = data
            .review_moves
            .questions
            .by_id
            .iter()
            .filter_map(|(id, question)| {
                let home = data.home_looked_up(&question.shown.agent);
                let home_changed = home != question.last_home;
                if home_changed
                    && matches!(&question.state, State::Unread(_))
                    && !matches!(home, Some(Home::Computer(_)))
                {
                    return Some((id.clone(), home, Next::Wait));
                }
                let home = home?;
                let found = match &question.state {
                    State::Gone | State::Reading(_) => return None,
                    State::Found { at, .. } => Some(at),
                    _ => None,
                };
                let from = found.unwrap_or(&question.asked);
                let there = if let Some(at) = found {
                    // A new link to the same holder must prove what it holds,
                    // too. The old press was only for the old link.
                    match &home {
                        super::Home::Computer(computer)
                            if at.computer() != computer.as_deref() || !at.link_current(data) =>
                        {
                            Unlisted::Moved(computer.clone())
                        }
                        _ => return None,
                    }
                } else {
                    unlisted(from.computer(), &home)
                };
                match there {
                    Unlisted::Gone if question.known_moved => None,
                    Unlisted::Gone => Some((id.clone(), Some(home), Next::Gone)),
                    Unlisted::MaybeMoved => None,
                    Unlisted::Moved(computer) => {
                        let at = data.listing_place(computer.as_deref());
                        if !home_changed
                            && matches!(&question.state, State::Unread(earlier) if *earlier == at)
                        {
                            return None;
                        }
                        let conn = match at.computer() {
                            None => self.here_conn(),
                            Some(computer) => self.files_conn(data, Some(computer)),
                        }?;
                        Some((id.clone(), Some(home), Next::Read(at, conn)))
                    }
                }
            })
            .collect();
        for (id, home, next) in next {
            let state = match next {
                Next::Read(at, conn) => {
                    let out = self.out.clone();
                    let asked = at.clone();
                    let id = id.clone();
                    self.runtime.spawn(async move {
                        let reply = asks::get_open(&conn, &id).await;
                        out.change(move |data| data.question_move_read(&id, asked, reply));
                    });
                    State::Reading(at)
                }
                Next::Gone => {
                    data.asks.gone(id.clone());
                    State::Gone
                }
                Next::Wait => State::Looking,
            };
            let question = data.review_moves.questions.by_id.get_mut(&id).unwrap();
            question.last_home = home;
            question.state = state;
        }
    }
}

enum Next {
    Read(WritePlace, alfonso_core::wire::conn::Conn),
    Gone,
    Wait,
}
