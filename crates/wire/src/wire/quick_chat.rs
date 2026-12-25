//! Reading a quick session's chat over the connection. Which chat that is,
//! and the store it is held in, are the chat crate's
//! ([`alfonso_chat::quick_chat`]), passed on here.

pub use alfonso_chat::quick_chat::*;
use tokio::sync::mpsc;

use super::conn::Conn;
use super::quick_sessions::Row;
use super::transcript::{Held, Update};

#[cfg(test)]
mod tests;

impl ChatRow for Row {
    fn computer(&self) -> &str {
        &self.computer.id
    }

    fn runner(&self) -> &str {
        &self.runner
    }

    fn harness(&self) -> &str {
        &self.harness
    }

    fn session(&self) -> &str {
        &self.session
    }
}

/// Follows `key`'s chat over `conn`, the link proven for the computer that
/// owns it, sending its transcript and display stream to `tx` as
/// [`super::transcript::follow_session`] does for any chat.
///
/// An ordinary chat learns its runner from Entorhinal's record. A quick
/// session has none there, and its runner is already known: the one its
/// row named. So the follow is told that runner and never asks Entorhinal;
/// a failed or empty lookup can never stand in for it.
pub async fn follow_quick_session(
    conn: Conn,
    key: QuickChatKey,
    resume: Option<Held>,
    shown: tokio::sync::watch::Receiver<bool>,
    tx: mpsc::UnboundedSender<Update>,
) {
    let (keep, state) = tokio::sync::watch::channel(super::sessions::State::naming(
        key.harness(),
        key.session(),
        key.runner(),
    ));
    let (_, bindings) = super::transcript::bindings(Some(state));
    super::transcript::follow_session(conn, key.pair(), resume, shown, bindings, tx).await;
    // The runner it was told of must stay known for as long as it reads: a
    // closed channel would send it back to Entorhinal for one.
    drop(keep);
}
