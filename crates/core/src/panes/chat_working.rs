//! When the "Working" line at the end of a Fonso's chat starts counting.
//!
//! The line counts from when the turn running now began. Prefrontal's fleet
//! row says when the Fonso's session last changed between busy and idle,
//! but that row arrives on its own schedule, and the chat's own reader can
//! say a turn runs before it. Until the fleet row catches up it still holds
//! the time from the turn before: when that turn started, if the row never
//! saw it end, or when it ended. Neither is the running turn's start. So a
//! start from the fleet row counts only when the row says the Fonso works
//! and the start is no older than the last turn end the chat knows.
//! Otherwise the turn is taken to have begun with the message that started
//! it: one the person sent from this app that waits for its turn, by when
//! it was sent, or a message the chat already holds after the last turn
//! end, by when it was written.

use alfonso_chat::list::now::Now;
use alfonso_chat::list::shared::{Entry, Held, Kind, State, View};
use serde_json::Value;

use crate::model::AgentState;
use crate::wire::outbox::{Outbox, SendState};
use crate::wire::transcript::Key;

/// When the turn the chat of session `key` runs now began, in epoch
/// milliseconds, or `None` when nothing the chat holds says, from its list and how
/// the chat stands. `state` and `since` are the Fonso's fleet row: what it does and
/// since when. Only asked while the chat is in a turn.
pub fn working_since(
    (held, now): (&Held, &Now),
    state: AgentState,
    since: i64,
    outbox: &Outbox,
    key: &Key,
) -> Option<i64> {
    let mut runs = held.runs(View::Full);
    if runs.is_empty() {
        runs = held.runs(View::Simple);
    }
    let end = runs.last().filter(|run| run.stretch.before.is_none());
    let entries: &[&Entry] = end.map_or(&[], |run| &run.entries);
    let chat = Chat {
        ended: ended_in(entries, now.idle_observed_at()),
        idle_observed_at: now.idle_observed_at(),
    };
    let boundary = chat.boundary(state, since);
    let written = entries
        .iter()
        .rev()
        .take_while(|entry| boundary.is_some_and(|end| entry.at_ms > Some(end)))
        .filter(|entry| {
            matches!(
                entry.kind,
                Kind::Person | Kind::HandOff | Kind::AskAnswer | Kind::Arrival
            )
        })
        .filter_map(|entry| entry.at_ms);
    chat.since(state, since, waiting(outbox, key), written)
}

/// When the last turn in a chat's list ended, by when its last entry was
/// written. The newest turn has ended when the last thing it did was to say
/// its final words, or when the chat was heard to be idle since: a Fonso that talks
/// with its `say` tool has no final words. Otherwise it runs, and the one before it
/// is the last that ended.
fn ended_in(entries: &[&Entry], idle: Option<i64>) -> Option<i64> {
    let last = entries.iter().rev().find(|entry| entry.turn.is_some())?;
    let is_final = last.content.get("final").and_then(Value::as_bool) == Some(true);
    let was_idle_since = idle.is_some() && idle >= last.at_ms;
    if (is_final || was_idle_since) && last.state == State::Settled {
        return last.at_ms;
    }
    let before = entries.iter().rev();
    let mut before = before.filter(|entry| entry.turn.is_some() && entry.turn != last.turn);
    before.next()?.at_ms
}

/// What a chat says of its last turn's end.
struct Chat {
    ended: Option<i64>,
    /// When the app last heard that the chat is idle.
    idle_observed_at: Option<i64>,
}

impl Chat {
    fn since(
        &self,
        state: AgentState,
        since: i64,
        waiting: impl Iterator<Item = i64>,
        written: impl Iterator<Item = i64>,
    ) -> Option<i64> {
        let boundary = self.boundary(state, since);
        if state == AgentState::Working && since > 0 && boundary.is_none_or(|end| since >= end) {
            return Some(since);
        }
        // A message sent while the turn before still ran waited for that turn
        // to end, so its own turn can't have begun before that end.
        let ended = self.last_end(state, since);
        waiting
            .chain(written)
            .min()
            .map(|at| ended.map_or(at, |end| at.max(end)))
    }

    fn boundary(&self, state: AgentState, since: i64) -> Option<i64> {
        self.last_end(state, since).max(self.idle_observed_at)
    }

    /// When the last turn the chat knows of ended. The fleet row says so when
    /// it names the Fonso idle or waiting, since then. The chat's history says
    /// so by when the message that ended a turn was written: the turn ended no
    /// earlier.
    fn last_end(&self, state: AgentState, since: i64) -> Option<i64> {
        let fleet = matches!(state, AgentState::Idle | AgentState::Waiting)
            .then_some(since)
            .filter(|since| *since > 0);
        fleet.max(self.ended)
    }
}

/// When the person's messages were sent that wait in this chat for their turn.
fn waiting<'a>(outbox: &'a Outbox, key: &'a Key) -> impl Iterator<Item = i64> + 'a {
    outbox
        .sent
        .iter()
        .filter(|sent| (&sent.harness, &sent.session) == (&key.0, &key.1))
        .filter(|sent| !sent.into_turn && waits_for_its_turn(&sent.state))
        .map(|sent| sent.at)
}

/// Only current sends can start the timer. A bubble whose delivery is
/// unknown can remain in the outbox for many turns.
fn waits_for_its_turn(state: &SendState) -> bool {
    matches!(
        state,
        SendState::Sending | SendState::Held | SendState::Taken
    )
}

#[cfg(test)]
mod tests;
