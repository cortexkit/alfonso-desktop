//! A sign-in's move to another computer, from the press to what the vault's
//! list says of it. The list decides: after every answer, and after one that
//! was lost, it is read, and only what it says ends the wait. Nothing is sent
//! a second time.

use std::collections::HashMap;

use super::actions::{Change, Target};
use super::{Effect, Input, RowKey, State};
use crate::sign_ins::moving::rereads;
use crate::sign_ins::words;
use crate::wire::connectors::moving::{Refusal, Reply, State as Standing};
use crate::wire::out_of_reach;

/// A call about a move that was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// The other computer, by its member id.
    pub to: String,
    /// It stops the move rather than making it.
    pub stops: bool,
}

/// What the page says of a sign-in's last move, until its row is closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// Another computer keeps it since, by its member id.
    Moved { home: String },
    /// The vault changed nothing.
    Refused { to: String, refusal: Refusal },
    /// The person pressed Stop, and the other computer hasn't answered.
    NotStopped,
    /// No answer came, and the list says that nothing changed.
    Unanswered(String),
}

/// A call that was answered, or whose answer was lost, until the list read
/// after it says how the sign-in stands.
struct Answered {
    step: Step,
    /// Why the answer says nothing, or none came, in words.
    lost: Option<String>,
    /// The list read before that was asked for says nothing about it.
    after: u64,
}

#[derive(Default)]
pub(super) struct Moves {
    answered: HashMap<String, Answered>,
    said: HashMap<String, Said>,
    /// The sign-ins on their way by the newest list, with the computer each
    /// goes to: one that is kept there by the next list has moved, also when
    /// another program made the move.
    on_their_way: HashMap<String, String>,
}

impl Moves {
    pub(super) fn is_passive(&self) -> bool {
        self.answered.is_empty()
    }

    /// Whether the list still has to say what became of the row's move.
    pub(super) fn waits(&self, id: &str) -> bool {
        self.answered.contains_key(id)
    }

    /// The row was closed: what was said of it was said once.
    pub(super) fn row_closed(&mut self, id: &str) {
        self.said.remove(id);
    }

    pub(super) fn forget_said(&mut self) {
        self.said.clear();
    }
}

impl State {
    /// A press that moves the sign-in `key` to the computer `to`, a member id.
    /// It sends one call, while the list still shows the row as it was drawn
    /// and no other change to it waits for its answer. That the computer is
    /// still the one that was drawn is the window's to check.
    pub fn press_move(&mut self, key: &RowKey, to: &str, input: Input<'_>) -> Option<Effect> {
        self.send(Target::new(key, Change::Move(to.to_owned())), input)
    }

    /// A press on Stop of the sign-in `key`, which was drawn on its way.
    pub fn press_stop_move(&mut self, key: &RowKey, input: Input<'_>) -> Option<Effect> {
        self.send(Target::new(key, Change::StopMove), input)
    }

    /// The call about the move of the row `id` that has no answer yet, or
    /// whose answer the list hasn't borne out yet.
    pub fn move_under_way(&self, id: &str) -> Option<&Step> {
        self.actions.step_of(id).or_else(|| {
            let answered = self.moves.answered.get(id)?;
            Some(&answered.step)
        })
    }

    pub fn move_said(&self, id: &str) -> Option<&Said> {
        self.moves.said.get(id)
    }

    /// Lets go of what the last try to move the row `id` came to, once the
    /// person has read it or starts another.
    pub fn forget_move_refusal(&mut self, id: &str) {
        if matches!(
            self.moves.said.get(id),
            Some(Said::Refused { .. } | Said::Unanswered(_))
        ) {
            self.moves.said.remove(id);
        }
    }

    /// The vault's answer to `step` for the row `id`. Whatever it says, the
    /// list is read again, but for a refusal that says that nothing is out of
    /// date.
    pub(super) fn move_reply(
        &mut self,
        id: String,
        step: Step,
        body: super::Reply<'_>,
    ) -> Option<Effect> {
        let mut lost = None;
        match body.map(crate::wire::connectors::moving::decode_reply) {
            Ok(Reply::Refused(refusal)) => {
                crate::log_line!("vault move refused: {}", refusal.code);
                let again = rereads(&refusal.code);
                let to = step.to;
                self.moves.said.insert(id, Said::Refused { to, refusal });
                return again.then(|| self.reread_list());
            }
            Ok(Reply::Stands {
                credential_id,
                state,
                ..
            }) if credential_id == id => {
                // The list may know more than this answer does.
                if state == Standing::Unknown {
                    lost = Some(words::UNKNOWN_STATE.to_owned());
                }
            }
            Ok(Reply::Stands { .. } | Reply::Unreadable) => {
                lost = Some(words::UNREACHABLE.to_owned());
            }
            Err(error) => lost = Some(out_of_reach("The vault", error)),
        }
        let effect = self.reread_list();
        self.wait_for_list(id, step, lost, self.reads.list_issued());
        Some(effect)
    }

    /// The connection went with calls about moves unanswered. The first list
    /// read on the next one says what became of them.
    pub(super) fn lose_moves(&mut self) {
        let after = self.reads.list_issued() + 1;
        for (id, step) in self.actions.take_steps() {
            self.wait_for_list(id, step, Some(words::UNREACHABLE.to_owned()), after);
        }
    }

    fn wait_for_list(&mut self, id: String, step: Step, lost: Option<String>, after: u64) {
        self.moves
            .answered
            .insert(id, Answered { step, lost, after });
    }

    /// Takes the vault's list, just read as number `sequence`, as the word on
    /// every move that waits for it.
    pub(super) fn settle_moves(&mut self, sequence: u64) {
        let mut moves = std::mem::take(&mut self.moves);
        let rows = self.rows().unwrap_or_default();
        let row = |id: &str| rows.iter().find(|row| row.id == id);
        for (id, to) in std::mem::take(&mut moves.on_their_way) {
            let home = row(&id).and_then(|row| row.home_computer.as_ref());
            if home == Some(&to) {
                moves.said.insert(id, Said::Moved { home: to });
            }
        }
        let (due, waiting) = std::mem::take(&mut moves.answered)
            .into_iter()
            .partition(|(_, answered)| answered.after <= sequence);
        moves.answered = waiting;
        let due: HashMap<String, Answered> = due;
        for (id, Answered { step, lost, .. }) in due {
            let Some(row) = row(&id) else {
                continue;
            };
            let said = match (&row.home_computer, &row.moving) {
                (Some(home), _) => Some(Said::Moved { home: home.clone() }),
                (None, Some(_)) if step.stops => {
                    Some(lost.map_or(Said::NotStopped, Said::Unanswered))
                }
                // On its way, which the row says.
                (None, Some(_)) => None,
                // Stopped, which is what was asked for.
                (None, None) if step.stops => None,
                (None, None) => lost.map(Said::Unanswered),
            };
            match said {
                Some(said) => moves.said.insert(id, said),
                None => moves.said.remove(&id),
            };
        }
        moves.said.retain(|id, said| {
            row(id).is_some_and(|row| match said {
                Said::Moved { home } => row.home_computer.as_ref() == Some(home),
                Said::NotStopped => row.moving.is_some(),
                Said::Refused { .. } | Said::Unanswered(_) => true,
            })
        });
        moves.on_their_way = rows
            .iter()
            .filter_map(|row| Some((row.id.clone(), row.moving.as_ref()?.to.clone())))
            .collect();
        self.moves = moves;
    }

    /// Shows what the vault's recorded answer `body` to a move of the row
    /// `id` to the computer `to` says, as the answer to a press would. For a
    /// picture: it sends nothing, passes no gate and reads nothing again.
    pub fn picture_move_answer(&mut self, id: &str, to: &str, body: &[u8]) -> bool {
        let Reply::Refused(refusal) = crate::wire::connectors::moving::decode_reply(body) else {
            return false;
        };
        let to = to.to_owned();
        self.moves
            .said
            .insert(id.into(), Said::Refused { to, refusal });
        true
    }

    /// Shows the row `id` as while its move to the computer `to` is sent and
    /// not answered. For a picture, as above.
    pub fn picture_move_sent(&mut self, id: &str, to: &str) {
        let step = Step {
            to: to.to_owned(),
            stops: false,
        };
        self.wait_for_list(id.to_owned(), step, None, u64::MAX);
    }

    /// Shows the row `id`, which another computer keeps, as just moved
    /// there. For a picture, as above.
    pub fn picture_moved(&mut self, id: &str) {
        if let Some(home) = self.row(id).and_then(|row| row.home_computer.clone()) {
            self.moves.said.insert(id.into(), Said::Moved { home });
        }
    }
}
