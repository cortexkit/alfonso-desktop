//! Gmail's verified From addresses. The sender read alone says which accounts
//! can be offered; a current connections overview can only name a connection
//! or contradict its credential.

use std::collections::{HashMap, HashSet};
use std::fmt;

use serde_json::{Value, json};
use subc_client_rs::CallError;

use crate::wire::email_addresses::{Sender, Senders};
use crate::wire::permissions::EmailAccount;

use super::{Op, Request, read_overview_value, request as wire_request, result_or_bare};

/// Discovers all enabled sender accounts on the computer the call goes to.
pub fn request() -> Request {
    wire_request(Op::ConnectionsEmailSenders, &json!({}))
}

/// Decodes the bare sender reply. An empty list is an answer; a failed or
/// malformed read invalidates the whole offer without exposing its contents.
pub fn reply(reply: Result<Vec<u8>, CallError>) -> Senders {
    reply
        .ok()
        .and_then(|body| read(&body))
        .unwrap_or_else(Senders::invalid)
}

fn read(body: &[u8]) -> Option<Senders> {
    let value: Value = serde_json::from_slice(body).ok()?;
    if value.get("error").is_some() {
        return None;
    }
    let rows = value.as_object()?.get("senders")?.as_array()?;
    let mut ids = HashSet::new();
    let mut senders = Vec::new();
    for row in rows {
        let row = row.as_object()?;
        let service = row.get("service")?.as_str()?;
        let available = row.get("available")?.as_bool()?;
        let connection = row.get("connection_id").and_then(Value::as_str);
        // Even a connection not offered for Gmail must not repeat an ID.
        if connection.is_some_and(|id| !ids.insert(id)) {
            return None;
        }
        if service != "Gmail" || !available {
            continue;
        }
        senders.push(Sender {
            account: EmailAccount::Gmail {
                connection_id: connection?.into(),
                credential_id: row.get("credential_id")?.as_str()?.into(),
                account_id: row.get("account_id")?.as_str()?.into(),
                address: row.get("address")?.as_str()?.into(),
            },
            name: None,
        });
    }
    Some(Senders::read(senders))
}

/// Identifies one overview read on a verified computer. The caller captures
/// the route generation and the read serial when it starts the read, not
/// when the answer comes back.
#[derive(Clone, PartialEq, Eq)]
pub struct OverviewTag {
    machine_id: String,
    generation: u64,
    serial: u64,
}

impl OverviewTag {
    pub fn new(machine_id: String, generation: u64, serial: u64) -> Self {
        Self {
            machine_id,
            generation,
            serial,
        }
    }
}

impl fmt::Debug for OverviewTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OverviewTag")
            .field("generation", &self.generation)
            .field("serial", &self.serial)
            .finish_non_exhaustive()
    }
}

/// The overview evidence an offer can use, including conflicts from rows
/// that did not read as complete connections. Neither the raw body nor any
/// refusal detail is kept.
#[derive(Clone)]
pub struct OverviewRead {
    tag: OverviewTag,
    connections: HashMap<String, Evidence>,
}

#[derive(Clone, Default)]
struct Evidence {
    credentials: HashSet<String>,
    name: Option<String>,
}

impl fmt::Debug for OverviewRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OverviewRead")
            .field("tag", &self.tag)
            .finish_non_exhaustive()
    }
}

impl OverviewRead {
    /// Keeps only the evidence needed to enrich a sender reply. A failed
    /// overview supplies no evidence, but still belongs to the read it answers.
    pub fn reply(tag: OverviewTag, reply: Result<Vec<u8>, CallError>) -> Self {
        let connections = reply
            .ok()
            .and_then(|body| result_or_bare(&body).ok())
            .filter(|value| value.get("error").is_none())
            .map(overview_evidence)
            .unwrap_or_default();
        Self { tag, connections }
    }

    /// Applies current overview evidence to the unlabelled sender offer.
    /// `None` means discard the overview answer altogether, even if it failed.
    /// A current failed answer returns the sender offer without names.
    pub fn enrich(&self, current: &OverviewTag, senders: &Senders) -> Option<Senders> {
        if &self.tag != current {
            return None;
        }
        let Some(list) = senders.list() else {
            return Some(senders.clone());
        };
        let mut named = list.to_vec();
        for sender in &mut named {
            let EmailAccount::Gmail {
                connection_id,
                credential_id,
                ..
            } = &sender.account
            else {
                continue;
            };
            let evidence = self.connections.get(connection_id);
            if evidence.is_some_and(|row| row.credentials.iter().any(|id| id != credential_id)) {
                return Some(Senders::invalid());
            }
            sender.name = evidence.and_then(|row| row.name.clone());
        }
        Some(Senders::read(named))
    }
}

fn overview_evidence(value: Value) -> HashMap<String, Evidence> {
    let mut evidence: HashMap<String, Evidence> = HashMap::new();
    if let Some(rows) = value.get("connections").and_then(Value::as_array) {
        for row in rows {
            // Read the two members independently of the rest of the row:
            // an unreadable name, account or state can't hide a conflict.
            if let (Some(id), Some(credential)) = (
                row.get("connection_id").and_then(Value::as_str),
                row.get("credential").and_then(Value::as_str),
            ) {
                evidence
                    .entry(id.into())
                    .or_default()
                    .credentials
                    .insert(credential.into());
            }
        }
    }
    // The usual decoder reports unreadable rows. The sender reader must not
    // print their errors, which can include private values from the reply.
    if let Ok(overview) = read_overview_value(value, false)
        && overview.connections_complete
    {
        let mut names = HashMap::new();
        for row in overview.connections {
            let name = row
                .name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty() && !name.chars().any(char::is_control))
                .map(str::to_owned);
            names
                .entry(row.connection_id)
                .and_modify(|saved| *saved = None)
                .or_insert(name);
        }
        for (id, name) in names {
            evidence.entry(id).or_default().name = name;
        }
    }
    evidence
}

#[cfg(test)]
mod tests;
