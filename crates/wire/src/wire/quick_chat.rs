//! Which chat a quick session's row names ([`alfonso_chat::quick_chat`]).

pub use alfonso_chat::quick_chat::*;

use super::quick_sessions::Row;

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
