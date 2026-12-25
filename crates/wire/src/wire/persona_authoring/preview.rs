//! `persona.preview`: what a persona's instructions come to for one agent,
//! rendered by the service from a draft or a kept version, with the
//! template vocabulary and the context keys it rendered against.
//!
//! A preview changes nothing. Its request is built in [`request`]: a flat
//! draft as a new persona would be saved, or one kept version with some of
//! its members replaced, rendered against the service's default setup, an
//! explicit sample, or the live context of one named head Fonso.
//! Its reply is read in [`reply`]: instructions, or the problems that kept
//! the template from rendering, and never one taken for the other, with the
//! compiled persona's options when the service lists them ([`options`]).
//! Nothing here renders a template itself, and the prompt, the sample
//! context and the instructions are never written to the log.

mod options;
mod reply;
mod request;

#[cfg(test)]
mod replay_tests;
#[cfg(test)]
mod tagged_replay_tests;
#[cfg(test)]
mod tests;

pub use options::*;
pub use reply::*;
pub use request::*;

use serde::{Deserialize, Deserializer, de};

/// The kind of agent a preview renders for. The service takes a head
/// Fonso when the request names no target, so only a quick session is
/// ever named.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Head,
    QuickSession,
}

impl Target {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Head => "head",
            Self::QuickSession => "quick_session",
        }
    }
}

impl<'de> Deserialize<'de> for Target {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match String::deserialize(deserializer)?.as_str() {
            "head" => Ok(Self::Head),
            "quick_session" => Ok(Self::QuickSession),
            _ => Err(de::Error::custom("not a preview target")),
        }
    }
}
