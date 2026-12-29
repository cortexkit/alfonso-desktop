use std::collections::BTreeMap;

use super::super::{Generation, OwnerKey, RowKey, Sessions};
use crate::wire::head_model::Selection;
use crate::wire::quick_sessions::{self as wire, ModelFailure, RefusalCode, Request};
use subc_client_rs::CallError;

/// The attribution of a change to its row, the link it went over and the
/// press it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelTicket {
    row: RowKey,
    generation: Generation,
    number: u64,
}

impl ModelTicket {
    /// Names this change among all others, for whoever pressed for it.
    pub fn number(&self) -> u64 {
        self.number
    }
}

/// Why no change of a model can be sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelBlock {
    /// The owner's link cannot carry a write now.
    LinkUnavailable,
    /// The exact owner and ID do not name a known, unretired row.
    RowUnavailable,
    /// The last change of this row has no end yet.
    Pending,
}

/// How a change stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelState {
    /// The request is out.
    Sending,
    /// Nobody could tell from the answer whether the model changed, so the
    /// row is being read once more. Nothing is sent again.
    Reading,
    /// The row has the model asked for.
    Changed,
    /// The service refused, with its sentence for the person if it gave one.
    Refused(Option<String>),
    /// The computer itself doesn't know yet whether the change arrived. It
    /// goes on asking for a while, so a later read of the row can still end
    /// this as [`Self::Changed`]. Until then its sentence stands.
    Unconfirmed(Option<String>),
    /// The request never left.
    NotSent,
    /// The row, read once more, has another model than the one asked for.
    StillOld,
    /// The row couldn't be read once more.
    Unread,
}

impl ModelState {
    /// Whether another change of the same row has to wait.
    pub fn is_pending(&self) -> bool {
        matches!(self, Self::Sending | Self::Reading)
    }
}

#[derive(Debug)]
struct Change {
    number: u64,
    to: Selection,
    state: ModelState,
    /// After an unclear or unconfirmed answer, when it came. Only what the
    /// service says to a request made after that tells how the change ended.
    unclear: u64,
}

/// The last change of each row's model, by any window.
#[derive(Debug, Default)]
pub(super) struct Models(BTreeMap<RowKey, Change>);

impl Models {
    /// The link of `owner` went, and with it every answer still awaited.
    pub(super) fn withdraw(&mut self, owner: &OwnerKey) {
        for (row, change) in &mut self.0 {
            if &row.owner == owner && change.state.is_pending() {
                change.state = ModelState::Unread;
            }
        }
    }

    /// The watch of `owner` ended, and with it the read of its rows.
    pub(super) fn reads_ended(&mut self, owner: &OwnerKey) {
        for (row, change) in &mut self.0 {
            if &row.owner == owner && change.state == ModelState::Reading {
                change.state = ModelState::Unread;
            }
        }
    }

    pub(super) fn retire(&mut self, key: &RowKey) {
        self.0.remove(key);
    }
}

impl Sessions {
    /// How the last change of this row's model stands, and its number.
    pub fn model_change(&self, row: &RowKey) -> Option<(u64, &ModelState)> {
        let change = self.writes.models.0.get(row)?;
        Some((change.number, &change.state))
    }

    /// Change the model of this row's session to `to`, from its next message
    /// on. One change of a row is out at a time.
    pub fn press_model(
        &mut self,
        row: &RowKey,
        to: &Selection,
    ) -> Result<(ModelTicket, Request), ModelBlock> {
        self.press_model_at(row, to, &crate::wire::model_change::Moment::Unspecified)
    }

    pub fn press_model_at(
        &mut self,
        row: &RowKey,
        to: &Selection,
        moment: &crate::wire::model_change::Moment,
    ) -> Result<(ModelTicket, Request), ModelBlock> {
        let generation = self
            .usable_generation(&row.owner)
            .ok_or(ModelBlock::LinkUnavailable)?;
        self.row(row).ok_or(ModelBlock::RowUnavailable)?;
        if self
            .model_change(row)
            .is_some_and(|(_, state)| state.is_pending())
        {
            return Err(ModelBlock::Pending);
        }
        let number = self.issue();
        self.writes.models.0.insert(
            row.clone(),
            Change {
                number,
                to: to.clone(),
                state: ModelState::Sending,
                unclear: 0,
            },
        );
        Ok((
            ModelTicket {
                row: row.clone(),
                generation,
                number,
            },
            wire::set_model_at(&row.id, to, moment),
        ))
    }

    /// Deliver a change's answer on its ticket. A success gives the row its
    /// new model at once. After an answer that tells nothing the row is asked
    /// for once more, on the next list page. Whether the answer settled
    /// anything.
    pub fn model_reply(&mut self, ticket: &ModelTicket, call: Result<&[u8], &CallError>) -> bool {
        let ModelTicket {
            row,
            generation,
            number,
        } = ticket;
        let awaited = self.model_change(row) == Some((*number, &ModelState::Sending));
        if !awaited || self.usable_generation(&row.owner) != Some(*generation) {
            return false;
        }
        let state = match wire::set_model_outcome(call, row.owner.as_str(), &row.id) {
            Ok(session) => {
                if self.observe_model(&row.owner, session) {
                    ModelState::Changed
                } else {
                    self.read_once_more(row)
                }
            }
            Err(ModelFailure::Refused {
                code: RefusalCode::ChangeUnconfirmed,
                said,
            }) => {
                self.note_unclear(row);
                ModelState::Unconfirmed(said)
            }
            Err(ModelFailure::Refused { said, .. }) => ModelState::Refused(said),
            Err(ModelFailure::NotSent) => ModelState::NotSent,
            Err(ModelFailure::Unclear) => self.read_once_more(row),
        };
        if let Some(change) = self.writes.models.0.get_mut(row) {
            change.state = state;
        }
        true
    }

    fn note_unclear(&mut self, row: &RowKey) {
        let now = self.issue();
        if let Some(change) = self.writes.models.0.get_mut(row) {
            change.unclear = now;
        }
    }

    fn read_once_more(&mut self, row: &RowKey) -> ModelState {
        self.note_unclear(row);
        if self.refresh_rows(&row.owner) {
            ModelState::Reading
        } else {
            ModelState::Unread
        }
    }

    /// After a page of `owner`'s list: ends each change whose row was to be
    /// read once more, by what the row says now, or once no more pages come.
    /// A change the computer couldn't confirm ends only by the model arriving:
    /// a row that still has the old one tells nothing yet.
    pub(in super::super) fn settle_models(&mut self, owner: &OwnerKey) {
        let reading: Vec<RowKey> = self
            .writes
            .models
            .0
            .iter()
            .filter(|(row, change)| {
                &row.owner == owner
                    && matches!(
                        change.state,
                        ModelState::Reading | ModelState::Unconfirmed(_)
                    )
            })
            .map(|(row, _)| row.clone())
            .collect();
        for row in reading {
            let Some(change) = self.writes.models.0.get(&row) else {
                continue;
            };
            let state = if self.row_shown_since(&row, change.unclear) {
                let has = self
                    .row(&row)
                    .is_some_and(|now| now.model.same_as(&change.to));
                if has {
                    ModelState::Changed
                } else if change.state == ModelState::Reading {
                    ModelState::StillOld
                } else {
                    continue;
                }
            } else if change.state != ModelState::Reading || self.reads_rows(owner) {
                continue;
            } else {
                ModelState::Unread
            };
            if let Some(change) = self.writes.models.0.get_mut(&row) {
                change.state = state;
            }
        }
    }
}
