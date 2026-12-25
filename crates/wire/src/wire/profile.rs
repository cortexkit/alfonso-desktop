//! Entorhinal's profile read for the person, independent of the current project.

use std::collections::HashSet;
use std::hash::Hash;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Op, call_options, conn::Conn, decode};
use crate::chat_levels::Level;

#[derive(Serialize)]
pub struct Request<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<&'a str>,
}

#[derive(Deserialize)]
struct Envelope {
    token: String,
    unchanged: bool,
    user: Option<User>, // An unchanged profile is not sent again.
}

#[derive(Deserialize)]
struct User {
    // Entorhinal omits an unset value. An unrecognized value is unknown too.
    #[serde(default)]
    computer_savviness: Option<Value>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Reply {
    Updated {
        token: String,
        level: Level,
        savviness: Option<Savviness>,
    },
    Unchanged {
        token: String,
    },
}

/// The person's technical level as they gave it (`computer_savviness`), when
/// they gave one of its three values. Unlike [`Level`], which falls back to
/// a default, an unset or unknown value stays unknown here, so a part of
/// the app shown only from some level stays hidden until the person said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Savviness {
    /// 1, the first level.
    Starting,
    /// 2, "comfortable".
    Comfortable,
    /// 3, "technical".
    Technical,
}

pub fn reply(bytes: &[u8]) -> Result<Reply, String> {
    let envelope: Envelope = decode(bytes).map_err(|error| error.to_string())?;
    let token = envelope.token;
    if envelope.unchanged {
        return Ok(Reply::Unchanged { token });
    }
    let user = envelope.user.ok_or("user.get omitted its user object")?;
    let savviness = match user.computer_savviness.as_ref().and_then(Value::as_u64) {
        Some(1) => Some(Savviness::Starting),
        Some(2) => Some(Savviness::Comfortable),
        Some(3) => Some(Savviness::Technical),
        _ => None,
    };
    let level = match savviness {
        Some(Savviness::Starting) => Level::Conversation,
        Some(Savviness::Technical) => Level::Everything,
        _ => Level::Activity,
    };
    Ok(Reply::Updated {
        token,
        level,
        savviness,
    })
}

pub async fn read(conn: &Conn, token: Option<&str>) -> Result<Reply, String> {
    let bytes = conn
        .call(Op::UserGet, &Request { token }, call_options())
        .await
        .map_err(|error| error.to_string())?;
    reply(&bytes)
}

#[derive(Default)]
pub struct Profile {
    cached: Option<(String, Level, Option<Savviness>)>,
    current: Option<Level>,
    savviness: Option<Savviness>,
}

impl Profile {
    pub fn token(&self) -> Option<&str> {
        self.cached.as_ref().map(|(token, _, _)| token.as_str())
    }

    pub fn level(&self) -> Level {
        self.current.unwrap_or_default()
    }

    /// The technical level the last answered read gave; none before a read
    /// answers, after one fails, and when the person never said.
    pub fn savviness(&self) -> Option<Savviness> {
        self.savviness
    }

    pub fn was_read(&self) -> bool {
        self.current.is_some()
    }

    /// Applies a read's answer and says whether what a pane draws changed.
    pub fn apply(&mut self, answer: Option<Reply>) -> bool {
        let before = (self.current, self.savviness);
        let read = match answer {
            Some(Reply::Updated {
                token,
                level,
                savviness,
            }) => {
                self.cached = Some((token, level, savviness));
                Some((level, savviness))
            }
            Some(Reply::Unchanged { token }) => self
                .cached
                .as_ref()
                .filter(|(held, _, _)| held == &token)
                .map(|(_, level, savviness)| (*level, *savviness)),
            // A failed read uses the fallback but keeps the token and the
            // matching value, so a later unchanged reply can restore it.
            None => None,
        };
        self.current = Some(read.map_or_else(Level::default, |(level, _)| level));
        self.savviness = read.and_then(|(_, savviness)| savviness);
        (self.current, self.savviness) != before
    }
}

/// Coalesces simultaneous reasons to read without dropping a reason that
/// arrives after a call has already started.
#[derive(Default)]
pub struct Demand<K> {
    connected: bool,
    active: bool,
    shown: HashSet<K>,
    due: bool,
}

impl<K: Eq + Hash> Demand<K> {
    pub fn observe(&mut self, connected: bool, active: bool, shown: HashSet<K>) {
        self.due = connected
            && (self.due
                || !self.connected
                || (active && !self.active)
                || !shown.is_subset(&self.shown));
        self.connected = connected;
        self.active = active;
        self.shown = shown;
    }

    pub fn take(&mut self) -> bool {
        std::mem::take(&mut self.due)
    }
}

#[cfg(test)]
mod tests;
