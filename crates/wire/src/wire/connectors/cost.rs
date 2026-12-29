//! Cost metadata and the unsent operator request for a saved API key.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::{Connector, Kind};
use crate::wire::sync::Item;
use crate::wire::{Op, Request, request, result_or_bare, vault_approval};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    MeteredApi,
    SubscriptionIncluded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Method,
    Plan,
    Override,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Usd,
    Token,
    Second,
    Character,
    Image,
    Request,
    Result,
    Video,
    Utf8Byte,
    Utf16Unit,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Allowance {
    amount: String,
    unit: Unit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidAmount;

impl Allowance {
    /// Keep the exact decimal the person entered: neither floating point nor
    /// rounding is involved in validating or sending an allowance.
    pub fn new(amount: &str, unit: Unit) -> Result<Self, InvalidAmount> {
        let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        let valid = match amount.split_once('.') {
            None => digits(amount),
            Some((whole, fraction)) => {
                unit == Unit::Usd && digits(whole) && digits(fraction) && fraction.len() <= 2
            }
        };
        if !valid || !amount.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
            return Err(InvalidAmount);
        }
        Ok(Self {
            amount: amount.into(),
            unit,
        })
    }

    pub fn amount(&self) -> &str {
        &self.amount
    }

    pub fn unit(&self) -> Unit {
        self.unit
    }

    pub(in crate::wire) fn decode(value: &Value) -> Option<Self> {
        let amount = value.get("amount")?.as_str()?;
        let unit = Unit::deserialize(value.get("unit")?).ok()?;
        Self::new(amount, unit).ok()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Metadata {
    /// Neither basis field was sent. It does not imply subscription coverage.
    Unknown,
    Known {
        basis: Basis,
        source: Source,
        allowance: Option<Allowance>,
    },
    Unreadable,
}

pub(super) fn decode_metadata<'de, D: Deserializer<'de>>(d: D) -> Result<Metadata, D::Error> {
    let fields = Value::deserialize(d)?;
    let basis = fields.get("charge_basis");
    let source = fields.get("charge_basis_source");
    let allowance = fields.get("charge_allowance");
    if basis.is_none() && source.is_none() && allowance.is_none() {
        return Ok(Metadata::Unknown);
    }
    let read = || {
        let basis = Basis::deserialize(basis?).ok()?;
        let source = Source::deserialize(source?).ok()?;
        Some(Metadata::Known {
            basis,
            source,
            allowance: read_allowance(Some(basis), allowance)?,
        })
    };
    Ok(read().unwrap_or(Metadata::Unreadable))
}

fn read_allowance(basis: Option<Basis>, field: Option<&Value>) -> Option<Option<Allowance>> {
    match field {
        None => Some(None),
        Some(value) if basis == Some(Basis::MeteredApi) => Some(Some(Allowance::decode(value)?)),
        Some(_) => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvalidEdit {
    Changed,
    Conflict,
    NotApiKey,
    RemoteCopy,
    InvalidIdentity,
    UnreadableMetadata,
    AllowanceRequiresMeteredApi,
}

/// Builds the request without sending it. `shown` is the row the editor was
/// opened for; `inventory` is the latest list, where that exact saving of the
/// key must still be unique.
///
/// A synced key can change on another computer without being recreated on
/// this one, so its local incarnation doesn't say what the person saw. The
/// request then names every version the row listed instead, and the vault
/// changes nothing once one of them is no longer current. The vault's answer
/// to a synced key without that set is always a refusal, so a synced row that
/// lists no version can't be edited.
pub fn edit_request(
    shown: &Connector,
    inventory: &[Connector],
    charge_basis: Option<Basis>,
    allowance: Option<&Allowance>,
) -> Result<Request, InvalidEdit> {
    let mut matching = inventory.iter().filter(|row| row.id == shown.id);
    let current = matching.next().ok_or(InvalidEdit::Changed)?;
    if matching.next().is_some() {
        return Err(InvalidEdit::Conflict);
    }
    if current.incarnation != shown.incarnation {
        return Err(InvalidEdit::Changed);
    }
    for row in [shown, current] {
        if row.kind != Kind::ApiKey {
            return Err(InvalidEdit::NotApiKey);
        }
        if row.home_computer.is_some() {
            return Err(InvalidEdit::RemoteCopy);
        }
        if row.sync_conflict.is_some() || (row.sync.is_some() && synced_items(row).is_none()) {
            return Err(InvalidEdit::Conflict);
        }
        if row.cost == Metadata::Unreadable {
            return Err(InvalidEdit::UnreadableMetadata);
        }
    }
    let items = synced_items(shown);
    if items != synced_items(current)
        || current.cost != shown.cost
        || current.plan != shown.plan
        || current.fusiform_provider_id != shown.fusiform_provider_id
    {
        return Err(InvalidEdit::Changed);
    }
    if shown.id.trim().is_empty()
        || (items.is_none() && !vault_approval::is_fingerprint(&shown.incarnation))
    {
        return Err(InvalidEdit::InvalidIdentity);
    }
    if allowance.is_some() && charge_basis != Some(Basis::MeteredApi) {
        return Err(InvalidEdit::AllowanceRequiresMeteredApi);
    }

    #[derive(Serialize)]
    struct Params<'a> {
        op: &'static str,
        v: u8,
        credential_id: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        incarnation: Option<&'a str>,
        charge_basis: Option<Basis>,
        #[serde(skip_serializing_if = "Option::is_none")]
        allowance: Option<&'a Allowance>,
        #[serde(skip_serializing_if = "Option::is_none")]
        items: Option<Vec<Item>>,
    }

    Ok(request(
        Op::VaultOperator,
        &Params {
            op: "admin.set_charge_basis",
            v: 3,
            credential_id: &shown.id,
            incarnation: items.is_none().then_some(&shown.incarnation),
            charge_basis,
            allowance,
            items,
        },
    ))
}

/// Every version of a synced key, sorted by its id, as the vault reviews a
/// change to it. None for a key that isn't synced, or whose row lists none.
fn synced_items(row: &Connector) -> Option<Vec<Item>> {
    let mut items = row.sync.as_ref()?.set()?;
    items.sort();
    Some(items)
}

/// The override the vault kept, not the effective basis after a clear. The
/// next inventory read reports any method or plan basis that now applies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    pub basis: Option<Basis>,
    pub allowance: Option<Allowance>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Refused(Refusal),
    Unreadable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    NotFound,
    StatementOutdated,
    /// The key has different values on two computers, and nobody has chosen
    /// which one to keep.
    SyncConflictUnresolved,
    /// One of the person's computers is too old for the change. The vault's
    /// own sentence says what to do ([`refusal_sentence`]).
    SyncUpdateNeeded,
    InvalidParams,
    Conflict,
    CredentialIdIsRemote,
    ChargeBasisOverrideNotAllowed,
    OperatorOpNotAllowed,
    OpVersionUnsupported,
    #[serde(alias = "operator_declined")]
    ApprovalDeclined,
    ApprovalUnavailable,
    #[serde(other)]
    Unknown,
}

/// Decode the operator reply body. Route failures are not reply bodies.
pub fn decode_edit_reply(body: &[u8]) -> Result<Setting, Failure> {
    let reply = result_or_bare(body).map_err(|_| Failure::Unreadable)?;
    if let Some(error) = reply.get("error") {
        let code = error.get("code").ok_or(Failure::Unreadable)?;
        let refusal = Refusal::deserialize(code).map_err(|_| Failure::Unreadable)?;
        return Err(Failure::Refused(refusal));
    }
    // Missing is not a clear; a clear explicitly returns a null basis.
    let field = reply.get("charge_basis").ok_or(Failure::Unreadable)?;
    let basis = Option::<Basis>::deserialize(field).map_err(|_| Failure::Unreadable)?;
    let allowance = read_allowance(basis, reply.get("allowance")).ok_or(Failure::Unreadable)?;
    Ok(Setting { basis, allowance })
}

/// The longest sentence of the vault that the dialog has room for.
const SENTENCE_LIMIT: usize = 400;

/// The sentence a refusal brings for the person, if it is one line of a
/// length that can be shown.
pub fn refusal_sentence(body: &[u8]) -> Option<String> {
    let reply = result_or_bare(body).ok()?;
    let sentence = reply.get("error")?.get("message")?.as_str()?.trim();
    (!sentence.is_empty()
        && sentence.chars().count() <= SENTENCE_LIMIT
        && !sentence.chars().any(char::is_control))
    .then(|| sentence.to_owned())
}

#[cfg(test)]
mod tests;
