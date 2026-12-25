//! Entorhinal's record of what uses an installed catalog package across the
//! fleet (`catalog.used_by`), and the words for the refusals of the
//! package-wide change the Catalog makes from it: removal from everything
//! that uses it (`catalog_remove`).
//!
//! A use names its user (an Alfonso, a project, a computer, or a kind of
//! project whose default memory pack the package is), the module that
//! reported it, and whether removing the package from everything may end
//! the use itself (`auto`) or not (`refuse`).

use serde::Deserialize;
use serde_json::json;
use subc_client_rs::CallError;

use super::{Failure, Op, Request, decode};

/// Asks what uses `package`.
pub fn used_by(package: &str) -> Request {
    Request::new(Op::CatalogUsedBy, json!({ "package": package }))
}

/// What kind of thing uses a package.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UserKind {
    Agent,
    Project,
    Computer,
    /// A kind of project whose default memory pack the package is; its id
    /// is the kind's domain package, such as `@cortexkit/domain-software`.
    Kind,
    /// A user newer than this app, which it has no words for.
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct User {
    pub kind: UserKind,
    pub id: String,
}

/// Whether removing the package from everything may end a use itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Detach {
    /// The module that reported the use ends it, as when Prefrontal moves
    /// an Alfonso off a persona.
    Auto,
    /// The use blocks removal until the person ends it elsewhere, as a kind
    /// of project whose default the pack is.
    Refuse,
    #[serde(other)]
    Other,
}

/// One use of a package.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Use {
    pub user: User,
    /// The module that reported the use, such as `prefrontal`.
    pub owner: String,
    pub detach: Detach,
    /// The package used. An update's and a removal's rows carry it, since a
    /// row there can be a dependency's; `catalog.used_by`'s rows are all the
    /// package asked about, and leave it out.
    #[serde(default)]
    pub package: Option<String>,
}

/// What `catalog.used_by` answered.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct UsedBy {
    pub package: String,
    /// Sorted by user kind, user id and owner: one user reported by two
    /// modules has two rows.
    pub users: Vec<Use>,
}

pub fn used_by_reply(bytes: &[u8]) -> serde_json::Result<UsedBy> {
    decode(bytes)
}

/// Entorhinal's words for a refusal of a package-wide change, or of the
/// read before one: the busy sentence for a refusal it marks as transient,
/// the words for a code this file knows, the project writes' words
/// otherwise, and for a call that wasn't answered, that the change may not
/// have been made.
pub(super) fn refusal(op: Op, error: CallError) -> &'static str {
    match error {
        CallError::Module(refusal) => {
            super::super::log_write_refusal("entorhinal", op.name(), &refusal);
            if super::super::transient_refusal(refusal.detail.as_ref()) {
                super::super::BUSY_WRITE
            } else {
                words(&refusal.code)
            }
        }
        error => {
            log_line!("catalog: {}: {error}", op.name());
            Failure::Unanswered.words()
        }
    }
}

/// The words for refusal `code`.
pub fn words(code: &str) -> &'static str {
    if super::super::not_offered(code) {
        return NOT_OFFERED;
    }
    match code {
        "peer_build_too_old" => {
            "One of your computers runs an older CortexKit that can\u{2019}t do this yet, so nothing was changed. Update CortexKit there, then try again."
        }
        "not_a_root" => {
            "Only a package installed on all your computers can be updated here, so nothing was changed."
        }
        "diff_too_large" => "The changes are too large to show here.",
        "package_not_installed" => "This package isn\u{2019}t installed any more.",
        "kind_not_allowed" => "This kind of package can\u{2019}t be changed from here.",
        // Entorhinal retired the per-Alfonso package operations; the app no
        // longer sends them, so this reads only if an older path reaches one.
        "operation_retired" => RETIRED,
        code => Failure::Refusal(code.to_owned()).words(),
    }
}

/// The words for a request Entorhinal on this computer no longer takes.
pub const RETIRED: &str = "This computer\u{2019}s CortexKit no longer takes this request, so nothing was changed. Update this app, then try again.";

/// The words for a change Entorhinal on this computer doesn't offer yet.
pub const NOT_OFFERED: &str =
    "This computer can\u{2019}t do this yet. It comes with the next CortexKit update.";

#[cfg(test)]
pub(super) mod tests;
