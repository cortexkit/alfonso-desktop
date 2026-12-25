//! The GitHub accounts this computer's vault (Claustrum) is connected to,
//! and the repositories one of them can see, for choosing a repository to
//! clone into a new project folder. Both are read from this computer's own
//! vault over the app's connection to it, whichever computer the folder is
//! made on; neither ever goes over a pairing. A repository in a list proves
//! only its name and whether it is private: it doesn't say a clone of it
//! will be allowed.
//!
//! A reply is read whole or not at all. An account type, error code or
//! error class this app doesn't know, or a reply that isn't exactly the
//! recorded shape, is [`Read::Unreadable`], and none of its rows are kept.

use std::{collections::HashSet, time::Duration};

use serde::Deserialize;
use serde_json::json;
use subc_client_rs::{CallError, SubcConsumer};

use super::{Request, omitted_or};
use crate::wire::{Op, decode};

/// The GitHub accounts the vault is connected to.
pub fn installations() -> Request {
    Request::new(Op::GithubInstallations, json!({}))
}

/// One page of the repositories that the account connected as
/// `installation_id` can see: the first page without a cursor, each later
/// one with the cursor the page before it returned.
pub fn installation_repositories(installation_id: u64, cursor: Option<&str>) -> Request {
    let mut params = json!({"installation_id": installation_id});
    if let Some(cursor) = cursor {
        params["cursor"] = cursor.into();
    }
    Request::new(Op::GithubInstallationRepositories, params)
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Installation {
    pub installation_id: u64,
    pub account_login: String,
    pub account_type: AccountType,
    /// Whether the account lets the vault read its repositories' files,
    /// which a clone needs. An account without it is still listed.
    pub contents_read: bool,
}

/// Whose account an installation is. There is no other kind: a reply
/// naming one is unreadable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum AccountType {
    User,
    Organization,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Repository {
    /// `owner/name`.
    pub full_name: String,
    pub default_branch: String,
    pub private: bool,
}

/// One page of repositories.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub repositories: Vec<Repository>,
    /// What asks for the next page: present exactly when this page
    /// returned one, so its absence means this was the last page.
    pub cursor: Option<String>,
}

/// The vault's own answer that it can't list them now, `result.error` of
/// a reply that came back. Not the same as a call that failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Declined {
    /// `account_sign_in_required`: the person isn't signed in to the
    /// account the vault reads GitHub through.
    SignInRequired,
    /// `github_unavailable`: GitHub access isn't available now.
    Unavailable,
    /// `rate_limited`: GitHub asked for no more reads until `retry_after`
    /// has passed.
    RateLimited { retry_after: Duration },
}

/// What one GitHub read came back with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Read<T> {
    /// What was asked for, read whole.
    Listed(T),
    /// The vault's reply said it can't list them ([`Declined`]).
    Declined(Declined),
    /// The vault replied with something this app doesn't read: an unknown
    /// account type, error code or error class, or a reply of another
    /// shape. Nothing in it is used.
    Unreadable,
    /// No reply came back ([`Transport`]).
    Transport(Transport),
}

impl<T> Read<T> {
    /// Whether the read failed, so that nothing it brought is shown and the
    /// person may ask for it again.
    pub fn failed(&self) -> bool {
        matches!(self, Self::Unreadable | Self::Transport(Transport::Failed))
    }
}

/// How a GitHub read failed before any reply came back. These are the
/// call's own errors, never a reply's `result.error`, even where a code is
/// spelled the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    /// The daemon turned the call away because this app isn't on a route
    /// it trusts to act for the person (`operator_carrier_required`).
    NotTrusted,
    /// Any other failure: the call may be asked again.
    Failed,
}

/// Reads the accounts from this computer's vault, with one call.
pub async fn read_installations(consumer: &SubcConsumer) -> Read<Vec<Installation>> {
    installations_answer(installations().call(consumer).await)
}

/// Reads one page of repositories from this computer's vault, with one
/// call (see [`installation_repositories`]).
pub async fn read_repositories(
    consumer: &SubcConsumer,
    installation_id: u64,
    cursor: Option<&str>,
) -> Read<Page> {
    repositories_answer(
        installation_repositories(installation_id, cursor)
            .call(consumer)
            .await,
    )
}

/// What `github.installations` came back with.
fn installations_answer(result: Result<Vec<u8>, CallError>) -> Read<Vec<Installation>> {
    answer(Op::GithubInstallations, result, installations_reply)
}

/// What `github.installation_repositories` came back with.
fn repositories_answer(result: Result<Vec<u8>, CallError>) -> Read<Page> {
    answer(
        Op::GithubInstallationRepositories,
        result,
        repositories_reply,
    )
}

fn answer<T>(op: Op, result: Result<Vec<u8>, CallError>, reply: fn(&[u8]) -> Read<T>) -> Read<T> {
    match result {
        Ok(body) => {
            let read = reply(&body);
            if matches!(read, Read::Unreadable) {
                log_line!("{}: a reply this app doesn't read", op.name());
            }
            read
        }
        Err(CallError::Module(refusal)) if refusal.code == "operator_carrier_required" => {
            log_line!("{}: {}", op.name(), refusal.code);
            Read::Transport(Transport::NotTrusted)
        }
        Err(error) => {
            log_line!("{}: {error}", op.name());
            Read::Transport(Transport::Failed)
        }
    }
}

/// A success body's `result`: the rows, or `error`, never both.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Installations {
    #[serde(default, deserialize_with = "omitted_or")]
    installations: Option<Vec<Installation>>,
    #[serde(default, deserialize_with = "omitted_or")]
    error: Option<VaultError>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Repositories {
    #[serde(default, deserialize_with = "omitted_or")]
    repositories: Option<Vec<Repository>>,
    #[serde(default, deserialize_with = "omitted_or")]
    cursor: Option<String>,
    #[serde(default, deserialize_with = "omitted_or")]
    error: Option<VaultError>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VaultError {
    class: String,
    code: String,
    // The vault's own words, which the app never shows, matches or logs.
    #[serde(rename = "message", default, deserialize_with = "omitted_or")]
    _message: Option<String>,
    #[serde(default, deserialize_with = "omitted_or")]
    retry_after_ms: Option<u64>,
}

impl VaultError {
    /// Each code with the class the vault sends it with. A rate limit
    /// always says how long to wait.
    fn declined(&self) -> Option<Declined> {
        Some(
            match (self.class.as_str(), self.code.as_str(), self.retry_after_ms) {
                ("auth_required", "account_sign_in_required", None) => Declined::SignInRequired,
                ("transient", "github_unavailable", None) => Declined::Unavailable,
                ("transient", "rate_limited", Some(wait)) => Declined::RateLimited {
                    retry_after: Duration::from_millis(wait),
                },
                _ => return None,
            },
        )
    }
}

/// `github.installations`'s success body, `{"result": …}`.
fn installations_reply(body: &[u8]) -> Read<Vec<Installation>> {
    let Ok(result) = decode::<Installations>(body) else {
        return Read::Unreadable;
    };
    match (result.installations, result.error) {
        (Some(rows), None) if distinct(rows.iter().map(|row| row.installation_id)) => {
            Read::Listed(rows)
        }
        (None, Some(error)) => declined(&error),
        _ => Read::Unreadable,
    }
}

/// `github.installation_repositories`'s success body, `{"result": …}`.
fn repositories_reply(body: &[u8]) -> Read<Page> {
    let Ok(result) = decode::<Repositories>(body) else {
        return Read::Unreadable;
    };
    match (result.repositories, result.cursor, result.error) {
        (Some(repositories), cursor, None)
            if repositories
                .iter()
                .all(|row| owner_and_name(&row.full_name))
                && distinct(repositories.iter().map(|row| row.full_name.as_str())) =>
        {
            Read::Listed(Page {
                repositories,
                cursor,
            })
        }
        (None, None, Some(error)) => declined(&error),
        _ => Read::Unreadable,
    }
}

fn declined<T>(error: &VaultError) -> Read<T> {
    error.declined().map_or(Read::Unreadable, Read::Declined)
}

/// A reply that lists the same account or repository twice contradicts
/// itself.
fn distinct<T: Eq + std::hash::Hash>(ids: impl Iterator<Item = T>) -> bool {
    let mut seen = HashSet::new();
    ids.into_iter().all(|id| seen.insert(id))
}

/// `owner/name`, as a clone request names a repository.
fn owner_and_name(full_name: &str) -> bool {
    matches!(full_name.split_once('/'), Some((owner, name))
        if !owner.is_empty() && !name.is_empty() && !name.contains('/'))
}

#[cfg(test)]
mod tests;
