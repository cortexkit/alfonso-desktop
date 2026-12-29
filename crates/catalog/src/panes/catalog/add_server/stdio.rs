//! Install MCP server · stdio: a program on this computer that speaks MCP
//! over its standard input and output, put in the settings of the adapter
//! that runs such programs ([`crate::wire::mcp_adapter`]).
//!
//! - [`form`] is what the person fills in, what stops Continue, and which
//!   names are taken.
//! - [`advanced`] is the time and size limits few people change.
//! - [`choices`] is the sandbox the program runs in: which ones this
//!   computer offers, as the adapter reports them, the one picked, its
//!   folders, and the words for all of it.
//! - [`container`] reads what a Docker or Podman command gives its server of
//!   the computer.
//! - [`entry`] turns the form into the one settings entry that is written,
//!   and holds the rules for its slug, program and paths.
//! - [`variables`] is the program's environment variables, secret ones
//!   among them.
//! - [`save`] is Save program: one press that keeps the new keys and writes
//!   the entry, and what became of it.
//! - [`install`] waits for the adapter to load the saved program and then
//!   installs it for the Alfonsos picked to use it.
//! - [`side`] is what the Catalog shows of an installed program's sandbox,
//!   and changing that sandbox.
//!
//! Core holds every rule and sentence here. The window sends the reads and
//! writes, hands their answers over, and draws.

use std::sync::atomic::{AtomicU64, Ordering};

pub mod advanced;
pub mod choices;
pub mod container;
pub mod entry;
pub mod form;
pub mod install;
pub mod save;
pub mod side;
pub mod variables;

/// Where one of the reads the pages need stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reading {
    /// Not answered yet.
    #[default]
    Waiting,
    /// The read failed, or its answer can't be used: Try again reads once
    /// more.
    Failed,
    /// Answered.
    Read,
}

/// One read sent. No other read in this run of the app equals it, so an
/// answer that comes late, or belongs to another opening of the dialog,
/// counts for nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asked(u64);

/// What the newest of a series of reads answered. Only the read sent last
/// counts: an answer to an older one is passed over, whether it comes before
/// or after the newer one's.
#[derive(Debug)]
pub struct Latest<T> {
    asked: Option<Asked>,
    reading: Reading,
    value: Option<T>,
}

impl<T> Default for Latest<T> {
    fn default() -> Self {
        Self {
            asked: None,
            reading: Reading::Waiting,
            value: None,
        }
    }
}

impl<T: PartialEq> Latest<T> {
    /// A read is being sent. What was read before stays until it answers; a
    /// failure is forgotten, since the read may mend it.
    pub fn ask(&mut self) -> Asked {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let asked = Asked(NEXT.fetch_add(1, Ordering::Relaxed));
        self.asked = Some(asked);
        if self.reading == Reading::Failed {
            self.reading = Reading::Waiting;
        }
        asked
    }

    /// The read `asked` answered with `value`, or failed (none). True when
    /// what is held changed.
    pub fn answer(&mut self, asked: Asked, value: Option<T>) -> bool {
        if self.asked != Some(asked) {
            return false;
        }
        self.asked = None;
        let reading = if value.is_some() {
            Reading::Read
        } else {
            Reading::Failed
        };
        let changed = (self.reading, &self.value) != (reading, &value);
        self.reading = reading;
        self.value = value;
        changed
    }

    /// The daemon link changed: nothing read before counts any more, nor
    /// does an answer still to come.
    pub fn retire(&mut self) {
        *self = Self::default();
    }

    pub fn reading(&self) -> Reading {
        self.reading
    }

    /// What the newest read answered, when it could be read.
    pub fn value(&self) -> Option<&T> {
        self.value.as_ref()
    }
}

#[cfg(test)]
mod tests;
