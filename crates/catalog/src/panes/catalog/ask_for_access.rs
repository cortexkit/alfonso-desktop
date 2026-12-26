//! The Catalog's preference and open request for more access to a plugin.

use std::collections::BTreeMap;

use crate::gate::Operation;
use crate::panes::connections::tools::shared::Stamp;
use crate::wire::Op;
use crate::wire::connections::ask_for_access::{Need, SetError};
use crate::wire::connections::{Connection, Overview};

pub const LABEL: &str = "Ask me when a Fonso needs more access";
pub const OFF: &str = "Fonsos see only the tools that this sign-in allows.";
pub const OPEN: &str = "Open the card";

pub fn waits(need: &Need) -> String {
    format!("Waits for your answer: {}", need.scopes.join(", "))
}

/// A choice in the Catalog is for the sign-in that was shown, not a
/// replacement that now uses the same connection id.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SignIn {
    pub connection_id: String,
    credential: Option<String>,
    plugin: Option<String>,
    url: Option<String>,
}

impl SignIn {
    pub fn of(row: &Connection) -> Self {
        Self {
            connection_id: row.connection_id.clone(),
            credential: row.credential.clone(),
            plugin: row.plugin.clone(),
            url: row.url.clone(),
        }
    }

    pub fn operation(&self, on: bool) -> Operation {
        Operation {
            kind: Op::ConnectionsAskForAccessSet.name(),
            target: self.connection_id.clone(),
            choice: on.to_string(),
        }
    }
}

#[derive(Default)]
pub struct Changes(BTreeMap<SignIn, Change>);

pub enum Change {
    Sending,
    /// An overview already out when the write answered may still show the
    /// old setting. Keep the answer until a newer overview comes back.
    Reading {
        old: Option<Stamp>,
        confirmed: Option<bool>,
    },
    Refused(String),
}

impl Changes {
    pub fn get(&self, sign_in: &SignIn) -> Option<&Change> {
        self.0.get(sign_in)
    }

    pub fn sending(&mut self, sign_in: SignIn) {
        self.0.insert(sign_in, Change::Sending);
    }

    pub fn settled(
        &mut self,
        sign_in: &SignIn,
        answer: Result<bool, SetError>,
        old: Option<Stamp>,
    ) -> bool {
        let Some(change @ Change::Sending) = self.0.get_mut(sign_in) else {
            return false;
        };
        *change = match answer {
            Ok(on) => Change::Reading {
                old,
                confirmed: Some(on),
            },
            Err(SetError::Unconfirmed) => Change::Reading {
                old,
                confirmed: None,
            },
            Err(SetError::Unreached) => Change::Refused(super::CONNECTIONS_OFFLINE.into()),
            Err(SetError::Refused { message, .. }) if !message.trim().is_empty() => {
                Change::Refused(message)
            }
            Err(SetError::Refused { .. }) => {
                Change::Refused("Service Connections refused to change the setting.".into())
            }
        };
        true
    }

    pub fn overview(&mut self, sent: Stamp, overview: &Overview) -> bool {
        let before = self.0.len();
        self.0.retain(|sign_in, change| match change {
            Change::Sending => true,
            Change::Reading { old, .. } => *old == Some(sent),
            Change::Refused(_) => overview
                .connections
                .iter()
                .any(|row| row.ask_for_access.is_some() && SignIn::of(row) == *sign_in),
        });
        self.0.len() != before
    }
}

impl Change {
    pub fn shown(&self, reported: bool) -> bool {
        match self {
            Self::Reading {
                confirmed: Some(on),
                ..
            } => *on,
            _ => reported,
        }
    }

    pub fn pending(&self) -> bool {
        matches!(self, Self::Sending | Self::Reading { .. })
    }
}

#[cfg(test)]
mod tests;
