//! The configuration page's Workers it starts section: which role each
//! kind of worker the Alfonso starts runs (masons, sidekicks, the Athena
//! panel), where that role was picked, and whether it failed its check.
//! It only reads: a role is installed and picked in the Catalog.

use crate::wire::cloud_catalog::browse::short_name;
use crate::wire::worker_roles::{Contract, MASONS, PANELISTS, Role, SIDEKICKS, Source, State};

pub const WORKERS: &str = "Workers it starts";
pub const WORKERS_ABOUT: &str = "The role for each kind of worker comes from the persona, this computer\u{2019}s choice in the Catalog, or the built-in role, in that order.";
/// What a row says while its role isn't known: before the read answers,
/// while Prefrontal hasn't read the picks itself, or for an Alfonso read
/// from another computer, which this computer's Prefrontal can't answer for.
pub const NOT_READ_YET: &str = "Not read yet";
pub const BUILT_IN: &str = "Built in";
pub const FROM_COMPUTER: &str = "Picked for this computer";
pub const FROM_PERSONA: &str = "From its persona";

/// One kind of worker, by the contract its role fulfils.
struct Kind {
    contract: &'static str,
    title: &'static str,
    summary: &'static str,
    /// One worker of the kind, as the line of a role that failed its check
    /// names it.
    one: &'static str,
}

/// The kinds in the order the section lists them, which is Prefrontal's.
const KINDS: [Kind; 3] = [
    Kind {
        contract: MASONS,
        title: "Masons",
        summary: "Editing workers, each in its own checkout of the project.",
        one: "mason",
    },
    Kind {
        contract: SIDEKICKS,
        title: "Sidekicks",
        summary: "Readers that look things up and review comments. They can\u{2019}t change files.",
        one: "sidekick",
    },
    Kind {
        contract: PANELISTS,
        title: "Athena panel",
        summary: "The models that each give a verdict on a consult.",
        one: "Athena panel member",
    },
];

/// One row of the section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerRow {
    /// The contract, which keys the row.
    pub contract: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    /// The role that serves it: "Built in", a catalog role's name and
    /// version, or "Not read yet".
    pub role: String,
    /// Where the role was picked, when it isn't the built-in one.
    pub source: Option<&'static str>,
    /// Why no worker of the kind starts, when its role failed its check.
    pub failed: Option<String>,
}

/// The words for the role that serves a contract: "Built in", or a
/// catalog role's name as the Catalog shows it and its version.
fn role_words(role: Option<&Role>) -> String {
    match role {
        None => NOT_READ_YET.to_owned(),
        Some(Role::Builtin) => BUILT_IN.to_owned(),
        Some(Role::Catalog { package, version }) => format!("{} {version}", short_name(package)),
    }
}

fn source_words(source: Option<Source>) -> Option<&'static str> {
    match source? {
        Source::Computer => Some(FROM_COMPUTER),
        Source::Persona => Some(FROM_PERSONA),
        Source::Builtin | Source::Other => None,
    }
}

/// The line of a row whose role failed its check.
fn failed_words(one: &str) -> String {
    format!("This role failed its check, so no {one} starts. Pick another role in the Catalog.")
}

fn unread(kind: &Kind) -> WorkerRow {
    WorkerRow {
        contract: kind.contract,
        title: kind.title,
        summary: kind.summary,
        role: NOT_READ_YET.to_owned(),
        source: None,
        failed: None,
    }
}

fn row(kind: &Kind, contract: &Contract) -> WorkerRow {
    match contract.state {
        State::Unknown => unread(kind),
        State::Ok | State::Invalid => WorkerRow {
            role: role_words(contract.role.as_ref()),
            source: contract
                .role
                .as_ref()
                .and_then(|_| source_words(contract.source)),
            failed: (contract.state == State::Invalid).then(|| failed_words(kind.one)),
            ..unread(kind)
        },
    }
}

/// The section's rows, masons first. `read` is the last answer of
/// `worker.roles` for the Alfonso, none before one has come. An Alfonso
/// read from another computer (`elsewhere`) starts its workers there, which
/// this computer's answer doesn't tell, so every row says it isn't read.
/// Once an answer has come, a kind it leaves out, as a contract the app
/// couldn't read, is left out too, and a contract this app doesn't know
/// shows nothing.
pub fn worker_rows(read: Option<&[Contract]>, elsewhere: bool) -> Vec<WorkerRow> {
    match read.filter(|_| !elsewhere) {
        None => KINDS.iter().map(unread).collect(),
        Some(contracts) => KINDS
            .iter()
            .filter_map(|kind| {
                let contract = contracts.iter().find(|c| c.contract == kind.contract)?;
                Some(row(kind, contract))
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests;
