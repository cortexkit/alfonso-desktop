use std::collections::HashMap;

use super::Action;
pub use crate::details_calls::{ConflictKey, Pair};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Conflict {
    #[default]
    Clear,
    OtherAttempt,
    /// The exact operation whose progress the control follows owns the key.
    OwnProgress,
    /// An explicit retry of the same unanswered request under its original key.
    SameUnansweredRequest,
}

impl Conflict {
    pub(super) fn allows(self, action: Action) -> bool {
        use Action::*;
        matches!(
            (self, action),
            (Self::Clear, _)
                // Neither a check nor a purpose or persona change is held
                // with the changes in flight, so none blocks it.
                | (_, CheckAgain(_) | ChangePurpose | ChangePersona)
                | (
                    Self::OwnProgress | Self::SameUnansweredRequest,
                    Stop | TryAgain | Cancel
                )
                | (
                    Self::SameUnansweredRequest,
                    ConfirmMove | ConfirmArchive | RetireHold
                )
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockResult {
    /// A success or refusal, including a result established by reconciliation.
    Verdict,
    Unsent,
    Uncertain,
}

impl LockResult {
    pub fn releases(self) -> bool {
        matches!(self, Self::Verdict | Self::Unsent)
    }
}

/// The changes in flight from this app, in every window, by conflict key.
/// A key is held from the moment its change is sent until a verdict or an
/// unsent result; an uncertain result keeps it until a read settles it.
#[derive(Debug, Default)]
pub struct InFlight {
    held: HashMap<ConflictKey, Held>,
    /// The last sending's number. Each sending of an attempt, the first and
    /// every explicit retry, gets the next one.
    sendings: u64,
}

#[derive(Debug)]
struct Held {
    /// The attempt's request key, or a fresh id for a change without one.
    attempt: String,
    /// Distinguishes retrying a lost Stop from stopping a pending Move.
    action: Action,
    /// The attempt's latest sending.
    sending: u64,
    /// That sending hasn't ended yet.
    in_flight: bool,
    /// An earlier sending's answer was lost or couldn't be read, so it may
    /// have made the change; nothing has settled that since.
    unresolved: bool,
}

/// With the same request key, Stop and Try again both repeat `agent.move_abort`.
/// A Cancel can likewise repeat an earlier Cancel, but never an Archive.
fn repeats_stop_or_cancel(held: Action, action: Action) -> bool {
    use Action::*;
    matches!(
        (held, action),
        (Stop | TryAgain, Stop | TryAgain) | (Cancel, Cancel)
    )
}

/// A key taken for one sending of an attempt. Only that sending's outcome
/// settles it, so a dialog that closed or moved on can neither release nor
/// retarget it.
#[derive(Debug)]
#[must_use = "a lock is settled by the attempt's outcome"]
pub struct Lock {
    key: ConflictKey,
    attempt: String,
    sending: u64,
    /// False for Stop, Try again or Cancel of another action's attempt that
    /// holds the key, such as a start: their outcome leaves the key with
    /// that attempt.
    owns: bool,
}

impl InFlight {
    /// What holds `key` for a control that follows the attempt `own`, when
    /// it follows one.
    pub fn conflict(&self, key: &ConflictKey, own: Option<&str>) -> Conflict {
        match self.held.get(key) {
            None => Conflict::Clear,
            Some(held) if Some(held.attempt.as_str()) == own => {
                if held.in_flight {
                    Conflict::OwnProgress
                } else {
                    Conflict::SameUnansweredRequest
                }
            }
            Some(_) => Conflict::OtherAttempt,
        }
    }

    /// An explicit retry takes the key back with a new sending number. A
    /// Stop or Cancel that follows a pending start may proceed, but must
    /// leave the key with that start. Neither can retry while in flight.
    pub fn lock(
        &mut self,
        key: ConflictKey,
        attempt: &str,
        action: Action,
    ) -> Result<Lock, Conflict> {
        let conflict = self.conflict(&key, Some(attempt));
        if !conflict.allows(action) {
            return Err(conflict);
        }
        let resends = self.held.get(&key).is_some_and(|held| {
            held.attempt == attempt && repeats_stop_or_cancel(held.action, action)
        });
        if resends && conflict == Conflict::OwnProgress {
            return Err(conflict);
        }
        let follows = matches!(action, Action::Stop | Action::TryAgain | Action::Cancel)
            && conflict != Conflict::Clear
            && !resends;
        if follows {
            return Ok(Lock {
                key,
                attempt: attempt.to_owned(),
                sending: 0,
                owns: false,
            });
        }
        self.sendings += 1;
        let sending = self.sendings;
        let held = self.held.entry(key.clone()).or_insert_with(|| Held {
            attempt: attempt.to_owned(),
            action,
            sending,
            in_flight: true,
            unresolved: false,
        });
        held.action = action;
        held.sending = sending;
        held.in_flight = true;
        Ok(Lock {
            key,
            attempt: attempt.to_owned(),
            sending,
            owns: true,
        })
    }

    /// The sending that took `lock` ended with `result`. A sending that
    /// never left keeps an earlier unresolved sending's key: it is no proof
    /// that the earlier one didn't land.
    pub fn settle(&mut self, lock: Lock, result: LockResult) {
        if !lock.owns {
            return;
        }
        let Some(held) = self
            .held
            .get_mut(&lock.key)
            .filter(|held| held.attempt == lock.attempt && held.sending == lock.sending)
        else {
            return;
        };
        held.in_flight = false;
        match result {
            LockResult::Verdict => {
                self.held.remove(&lock.key);
            }
            LockResult::Unsent if !held.unresolved => {
                self.held.remove(&lock.key);
            }
            LockResult::Unsent => {}
            LockResult::Uncertain => held.unresolved = true,
        }
    }

    /// The sending of `attempt` a read made now would be about, to give back
    /// to [`InFlight::reconciled`] when its answer lands; none while the
    /// attempt doesn't hold `key`.
    pub fn sending(&self, key: &ConflictKey, attempt: &str) -> Option<u64> {
        self.held
            .get(key)
            .filter(|held| held.attempt == attempt)
            .map(|held| held.sending)
    }

    /// Each key whose attempt's last sending has ended with its answer
    /// lost or unreadable, with that attempt: it may have made its change,
    /// and only a read can settle it.
    pub fn unresolved(&self) -> impl Iterator<Item = (&ConflictKey, &str)> {
        self.held
            .iter()
            .filter(|(_, held)| held.unresolved && !held.in_flight)
            .map(|(key, held)| (key, held.attempt.as_str()))
    }

    /// A read made during `sending` established how `attempt` ended. It
    /// releases the key only while that sending is still the attempt's
    /// latest and has ended: a read from before a retry says nothing of the
    /// retry, and another attempt's key stays held.
    pub fn reconciled(&mut self, key: &ConflictKey, attempt: &str, sending: u64) {
        if self.settles(key, attempt, sending) {
            self.held.remove(key);
        }
    }

    /// Whether a read made during `sending` would settle `attempt` now, as
    /// [`InFlight::reconciled`] would: that sending is still the attempt's
    /// latest, and has ended.
    pub fn settles(&self, key: &ConflictKey, attempt: &str, sending: u64) -> bool {
        self.held.get(key).is_some_and(|held| {
            held.attempt == attempt && held.sending == sending && !held.in_flight
        })
    }
}

impl Lock {
    pub fn key(&self) -> &ConflictKey {
        &self.key
    }

    /// The sending this lock was taken for.
    pub fn sending(&self) -> u64 {
        self.sending
    }
}
