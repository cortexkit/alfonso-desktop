use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use super::{Error, call, operation};
use crate::{
    gate::Operation,
    wire::{Op, conn::Conn},
};

pub const CHUNK_BYTES: usize = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protection {
    AccountKeys,
    Password,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LockReason {
    Password,
    Account,
    Damaged,
    ProtectionUnavailable,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Label {
    pub agent_id: String,
    pub name: String,
    pub computer_name: String,
    pub avatar_fingerprint: Option<String>,
    pub participants: Vec<Participant>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Participant {
    pub module: String,
    pub format: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct File {
    pub archive_id: String,
    pub created_at: i64,
    pub size: u64,
    pub protection: Protection,
    pub locked: bool,
    pub reason: Option<LockReason>,
    pub label: Option<Label>,
    pub spent: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Listing {
    pub protection: Protection,
    pub archives: Vec<File>,
}

pub fn list_params() -> Value {
    json!({})
}

pub async fn list(conn: &Conn) -> Result<Listing, Error> {
    call(conn, Op::ArchiveList, &list_params()).await
}

/// A password is transient input, not a serializable draft or a field that
/// can be printed. Only the ticket request can access its contents.
pub struct Password(Zeroizing<String>);

impl Password {
    pub fn typed(text: String) -> Self {
        Self(Zeroizing::new(text))
    }

    pub fn matches(&self, again: &Self) -> bool {
        self.is_entered() && *self.0 == *again.0
    }

    pub fn is_entered(&self) -> bool {
        !self.0.is_empty()
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password([redacted])")
    }
}

/// The bearer ticket may be held in memory across presses, but not saved.
#[derive(Deserialize)]
#[serde(from = "String")]
pub struct Ticket(Zeroizing<String>);

impl From<String> for Ticket {
    fn from(text: String) -> Self {
        Self(Zeroizing::new(text))
    }
}

impl Ticket {
    pub(super) fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl fmt::Debug for Ticket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Ticket([redacted])")
    }
}

#[derive(Serialize)]
#[serde(tag = "purpose", rename_all = "snake_case")]
enum TicketFields<'a> {
    Archive {
        password: &'a str,
    },
    Restore {
        #[serde(rename = "archiveId")]
        archive_id: &'a str,
        password: &'a str,
    },
}

/// Parameters that can be sent only through the archive ticket call helpers.
pub fn archive_ticket_params(password: &Password) -> impl Serialize + '_ {
    TicketFields::Archive {
        password: password.0.as_str(),
    }
}

pub fn restore_ticket_params<'a>(archive: &'a str, password: &'a Password) -> impl Serialize + 'a {
    TicketFields::Restore {
        archive_id: archive,
        password: password.0.as_str(),
    }
}

#[derive(Debug, Deserialize)]
pub struct ArchiveTicket {
    pub ticket: Ticket,
}

#[derive(Debug, Deserialize)]
pub struct RestoreTicket {
    pub ticket: Ticket,
    pub label: Label,
}

/// Used by an already-gated Archive press, before sending its start.
pub async fn archive_ticket(conn: &Conn, password: Password) -> Result<ArchiveTicket, Error> {
    call(conn, Op::ArchiveTicket, &archive_ticket_params(&password)).await
}

#[cfg(feature = "test-support")]
pub fn recorded_archive_ticket(
    password: Password,
    send: impl FnOnce(Op, Value) -> Result<Vec<u8>, subc_client_rs::CallError>,
) -> Result<ArchiveTicket, Error> {
    super::reply(send(
        Op::ArchiveTicket,
        serde_json::to_value(archive_ticket_params(&password))
            .expect("ticket parameters serialize"),
    ))
}

pub fn open_file_operation(archive: &str) -> Operation {
    operation(Op::ArchiveTicket, archive, "restore")
}

/// The already-gated Open the file press checks the password without
/// starting a restore. Keep only the ticket and label, not the password.
pub async fn restore_ticket(
    conn: &Conn,
    archive: &str,
    password: Password,
) -> Result<RestoreTicket, Error> {
    call(
        conn,
        Op::ArchiveTicket,
        &restore_ticket_params(archive, &password),
    )
    .await
}

#[cfg(feature = "test-support")]
pub fn recorded_restore_ticket(
    archive: &str,
    password: Password,
    send: impl FnOnce(Op, Value) -> Result<Vec<u8>, subc_client_rs::CallError>,
) -> Result<RestoreTicket, Error> {
    super::reply(send(
        Op::ArchiveTicket,
        serde_json::to_value(restore_ticket_params(archive, &password))
            .expect("ticket parameters serialize"),
    ))
}

pub fn file_params(archive: &str) -> Value {
    json!({"archiveId": archive})
}

pub fn delete_operation(archive: &str) -> Operation {
    operation(Op::ArchiveDelete, archive, "")
}

#[derive(Debug, Deserialize)]
pub struct Deleted {}

pub async fn delete(conn: &Conn, archive: &str) -> Result<Deleted, Error> {
    call(conn, Op::ArchiveDelete, &file_params(archive)).await
}
