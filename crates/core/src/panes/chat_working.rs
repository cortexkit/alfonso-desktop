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

use crate::model::AgentState;
use crate::wire::outbox::{Outbox, SendState};
use crate::wire::transcript::{Key, Role, Transcript};

/// When the turn the chat of session `key` runs now began, in epoch
/// milliseconds, or `None` when nothing the chat holds says. `state` and
/// `since` are the Fonso's fleet row: what it does and since when.
/// Only asked while the chat is in a turn.
pub fn working_since(
    transcript: &Transcript,
    state: AgentState,
    since: i64,
    outbox: &Outbox,
    key: &Key,
) -> Option<i64> {
    let ended = last_turn_end(transcript, state, since);
    let boundary = ended.max(transcript.idle_observed_at);
    if state == AgentState::Working && since > 0 && boundary.is_none_or(|end| since >= end) {
        return Some(since);
    }
    let waiting = outbox
        .sent
        .iter()
        .filter(|sent| (&sent.harness, &sent.session) == (&key.0, &key.1))
        .filter(|sent| !sent.into_turn && waits_for_its_turn(&sent.state))
        .map(|sent| sent.at);
    // A message sent while the turn before still ran waited for that turn
    // to end, so its own turn can't have begun before that end.
    waiting
        .chain(messages_since_turn_end(transcript, boundary))
        .min()
        .map(|at| ended.map_or(at, |end| at.max(end)))
}

/// When the last turn the chat knows of ended. The fleet row says so when
/// it names the Fonso idle or waiting, since then. The chat's history says
/// so by the message its reader marked as ending a turn, by when that
/// message was written: the turn ended no earlier.
fn last_turn_end(transcript: &Transcript, state: AgentState, since: i64) -> Option<i64> {
    let fleet = matches!(state, AgentState::Idle | AgentState::Waiting)
        .then_some(since)
        .filter(|since| *since > 0);
    fleet.max(transcript.latest_turn_end_ms())
}

/// Without a known boundary, a user row in the held history could belong
/// to any earlier turn. Don't count from the oldest user row on the page.
fn messages_since_turn_end(
    transcript: &Transcript,
    boundary: Option<i64>,
) -> impl Iterator<Item = i64> + '_ {
    transcript
        .messages
        .iter()
        .rev()
        .take_while(move |message| boundary.is_some_and(|end| message.created_at_ms > Some(end)))
        .filter(|message| message.role == Role::User)
        .filter_map(|message| message.created_at_ms)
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
