//! Renaming this computer. `callosum.rename` changes the name the account's
//! device list holds for it, which the person's phones and other computers
//! show. It takes `{"name": …}`, the name exactly as typed, and answers bare
//! with `{"name": …}`, the name Callosum holds now. Callosum takes it only
//! from a caller connected directly to it, as this app is, and asks the
//! person nothing for this app.
//!
//! A refusal is told by its `error.code`, and a refused name by
//! `error.detail.reason`; the message is an example that goes to the log
//! and is never read. Callosum's samples are pinned in
//! `fixtures/rename-ops-v1/`.

use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer};

use super::{Op, call_options, request};

#[cfg(test)]
mod tests;

/// Why this computer wasn't renamed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// `fed_rename_not_signed_in`: this computer has no sign-in to the
    /// account, or the account service no longer takes it.
    NotSignedIn,
    /// `fed_target_unavailable`: the account service didn't answer or
    /// couldn't take the change, so nothing changed.
    Unavailable,
    /// `fed_rename_refused` because the account service refused the name.
    CloudRefused,
    /// `fed_rename_refused` because the account service can't rename
    /// computers.
    CloudUnsupported,
    /// `fed_rename_refused` because Callosum's own check of the name failed.
    InvalidName,
    /// `fed_not_authorized`, a code this app doesn't know, or a refused name
    /// with no reason or one this app doesn't know.
    Other,
    /// Callosum never answered: the call wasn't sent, or no answer came in
    /// time, so the name may have changed. Holds the words that say which.
    Unanswered(String),
}

/// The params of `callosum.rename`: the name as the person typed it, not
/// trimmed or normalized, as Callosum checks and keeps it.
fn params(name: &str) -> Value {
    serde_json::json!({ "name": name })
}

/// The name Callosum holds now, from the bytes of its bare reply.
fn renamed(bytes: &[u8]) -> Option<String> {
    let reply: Value = serde_json::from_slice(bytes).ok()?;
    reply.get("name")?.as_str().map(str::to_owned)
}

/// Why a rename didn't go through. A refusal's code and message go to the
/// log.
pub fn failure(error: &CallError) -> Refusal {
    match error {
        CallError::Module(refusal) => {
            super::log_write_refusal("callosum", Op::CallosumRename.name(), refusal);
            refusal_of(&refusal.code, refusal.detail.as_ref())
        }
        other => Refusal::Unanswered(super::out_of_reach("callosum", other)),
    }
}

fn refusal_of(code: &str, detail: Option<&Value>) -> Refusal {
    match code {
        "fed_rename_not_signed_in" => Refusal::NotSignedIn,
        "fed_target_unavailable" => Refusal::Unavailable,
        "fed_rename_refused" => {
            match detail
                .and_then(|detail| detail.get("reason"))
                .and_then(Value::as_str)
            {
                Some("cloud_refused") => Refusal::CloudRefused,
                Some("cloud_unsupported") => Refusal::CloudUnsupported,
                Some("invalid_name") => Refusal::InvalidName,
                _ => Refusal::Other,
            }
        }
        _ => Refusal::Other,
    }
}

/// How a rename ended: the name Callosum holds now, or why it refused. A
/// reply that says nothing this app can read still means Callosum renamed
/// the computer, so it is no name rather than a refusal; the devices watch
/// brings the name.
pub type Outcome = Result<Option<String>, Refusal>;

/// Asks Callosum to rename this computer to `name`.
pub async fn send(consumer: &SubcConsumer, name: &str) -> Outcome {
    send_using(name, |op, params| async move {
        let (target, identity, body) = request(op, &params);
        super::call(consumer, target, identity, body, call_options()).await
    })
    .await
}

/// Runs the same request and decoder with a supplied sender.
pub async fn send_using(
    name: &str,
    call: impl AsyncFnOnce(Op, Value) -> Result<Vec<u8>, CallError>,
) -> Outcome {
    let bytes = call(Op::CallosumRename, params(name))
        .await
        .map_err(|error| failure(&error))?;
    let held = renamed(&bytes);
    if held.is_none() {
        crate::log_line!("computers: callosum renamed this computer, in a reply naming no name");
    }
    Ok(held)
}

/// A rename of this computer under way, and how the last one ended.
#[derive(Debug, Default)]
pub struct Rename {
    /// The name sent, while Callosum hasn't answered.
    sending: Option<String>,
    ended: Option<Ended>,
}

/// How the last rename Callosum answered ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ended {
    /// Callosum renamed this computer.
    Renamed,
    /// Callosum didn't rename it to `name`.
    Refused { name: String, refusal: Refusal },
}

impl Rename {
    /// Records `name` as sent, and forgets how the last rename ended. False,
    /// recording nothing, while an earlier rename hasn't been answered: one
    /// goes out at a time.
    pub fn begin(&mut self, name: &str) -> bool {
        if self.sending.is_some() {
            return false;
        }
        self.sending = Some(name.to_owned());
        self.ended = None;
        true
    }

    /// The name on its way to Callosum.
    pub fn sending(&self) -> Option<&str> {
        self.sending.as_deref()
    }

    /// How the last answered rename ended.
    pub fn ended(&self) -> Option<&Ended> {
        self.ended.as_ref()
    }

    /// Forgets how the last rename ended, once the person has moved on from
    /// it: opened the field again or closed the row.
    pub fn put_away(&mut self) {
        self.ended = None;
    }

    fn finish(&mut self, outcome: Outcome) {
        let name = self.sending.take().unwrap_or_default();
        self.ended = Some(match outcome {
            Ok(_) => Ended::Renamed,
            Err(refusal) => Ended::Refused { name, refusal },
        });
    }
}

impl super::computers::Computers {
    /// Applies how renaming this computer went. The name Callosum's reply
    /// holds shows in this computer's row at once; the devices watch then
    /// reports the same name.
    pub fn apply_rename(&mut self, outcome: Outcome) {
        if let Ok(Some(name)) = &outcome
            && let Some(inventory) = &mut self.inventory
            && inventory.name.as_ref() != Some(name)
        {
            inventory.name = Some(name.clone());
        }
        self.rename.finish(outcome);
    }
}
