//! Allowing a plugin update's new permissions on a saved sign-in. When an
//! update of a plugin that signs in to Google Workspace or Slack asks for
//! permissions it didn't have, and the review's row for that sign-in says
//! it is connected, the row lists the saved accounts of that service from
//! the Sign-ins & keys list (`connectors.list`) with none picked. Catalog
//! never knows which saved account a plugin uses, so the person picks one,
//! and the line under the list says that allowing the permissions doesn't
//! move the plugin to that account. Continue signs in to the picked account
//! again, asking only for the new permissions; nothing starts before that
//! press.
//!
//! A pick holds only while the list still shows the same account the same
//! way: an account that left the list, or whose name changed, is no longer
//! the one the person picked, so the pick is dropped and Continue waits
//! for a new one.

use std::borrow::Cow;

use crate::connect::{Need, review_needs};
use crate::gate::Operation;
use crate::panes::catalog::review::Assessment;
use crate::sign_ins::key_name;
use crate::sign_ins::state::State as Vault;
use crate::wire::login::Failure;
use crate::wire::projects::review::Scope;

/// The services whose saved accounts are offered: the ones whose sign-in
/// the vault can make again with more permissions.
pub const PROVIDERS: [&str; 2] = ["google-workspace", "slack"];
/// The line over the accounts.
pub const LEAD: &str = "Choose the account that gets the new permissions:";
/// The line under the accounts.
pub const NOTE: &str =
    "Adding these permissions doesn\u{2019}t change which account the plugin uses.";
/// What a screen reader calls the list of accounts.
pub const ACCOUNTS: &str = "Account to add the new permissions to";
/// The most permissions one sign-in asks for, as the vault takes them.
pub const MOST_SCOPES: usize = 64;

/// One saved account of the service, as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// The vault's id of the saved sign-in, which the sign-in names.
    pub id: String,
    /// Whom it is signed in as, or its label or name when the vault doesn't
    /// say.
    pub title: String,
    /// Its label, under the account it is signed in as, when it has one.
    pub subtitle: Option<String>,
}

/// What a connected row offers: the new permissions, each once, and the
/// saved accounts to add them to, in the vault's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub scopes: Vec<Scope>,
    pub accounts: Vec<Account>,
}

impl Offer {
    /// The account `pick` names, while the list still shows it exactly as
    /// it was when it was picked; None otherwise.
    pub fn picked(&self, pick: Option<&Account>) -> Option<&Account> {
        let pick = pick?;
        self.accounts.iter().find(|account| *account == pick)
    }

    /// The new permissions by their scope strings, as the sign-in sends
    /// them.
    pub fn scope_names(&self) -> Vec<&str> {
        self.scopes
            .iter()
            .map(|scope| scope.scope.as_str())
            .collect()
    }
}

/// The permissions the review's plugin updates newly ask for under `need`,
/// each scope once, in the order the review lists them.
pub fn added_scopes(assessment: &Assessment, need: &Need) -> Vec<Scope> {
    let mut scopes: Vec<Scope> = Vec::new();
    for added in assessment
        .plugins()
        .filter(|card| card.connector.is_some())
        .filter(|card| review_needs(&card.needs).contains(need))
        .filter_map(|card| card.update.as_ref()?.added_scopes.as_ref())
    {
        for scope in added {
            if !scopes.iter().any(|kept| kept.scope == scope.scope) {
                scopes.push(scope.clone());
            }
        }
    }
    scopes
}

/// The saved accounts of `provider` in the Sign-ins & keys list, in its
/// order. A row names its provider, or, where the vault leaves that out, is
/// kept under the id of one of the provider's entries in the vault's
/// catalog (`login.providers`), alone or with a label after a colon. None
/// while the list isn't read, or while a row without a provider can't be
/// placed because the catalog isn't read: an empty or partial list is never
/// shown for one that hasn't answered.
pub fn accounts(vault: &Vault, provider: &str) -> Option<Vec<Account>> {
    let rows = vault.rows()?;
    let entries: Option<Vec<&str>> = vault.providers().map(|entries| {
        entries
            .iter()
            .filter(|entry| entry.provider == provider)
            .map(|entry| entry.id.as_str())
            .collect()
    });
    let mut accounts = Vec::new();
    for row in rows {
        let of_provider = match row.provider.as_deref() {
            Some(named) => named == provider,
            None => entries
                .as_ref()?
                .iter()
                .any(|entry| key_name::under_entry(entry, &row.id)),
        };
        if !of_provider {
            continue;
        }
        let text = |value: Option<&str>| {
            value
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        };
        let identity = text(row.identity.as_deref());
        let label = text(row.label.as_deref());
        accounts.push(match identity {
            Some(identity) => Account {
                id: row.id.clone(),
                title: identity,
                subtitle: label,
            },
            None => Account {
                id: row.id.clone(),
                title: label.unwrap_or_else(|| crate::sign_ins::row_name(row).to_owned()),
                subtitle: None,
            },
        });
    }
    Some(accounts)
}

/// What `need`'s connected row offers in place of saying the account may
/// still need to allow the new permissions: only for Google Workspace and
/// Slack, only while plugin updates under it add permissions, no more than
/// one sign-in can ask for, and only once the list is read and holds an
/// account of that service. The caller checks that the row is connected.
pub fn offer(assessment: &Assessment, need: &Need, vault: &Vault) -> Option<Offer> {
    if !PROVIDERS.contains(&need.provider.as_str()) || need.resource.is_some() {
        return None;
    }
    let scopes = added_scopes(assessment, need);
    if scopes.is_empty() || scopes.len() > MOST_SCOPES {
        return None;
    }
    let accounts = accounts(vault, &need.provider)?;
    (!accounts.is_empty()).then_some(Offer { scopes, accounts })
}

/// The press of Continue: signing in again to the saved account
/// `account_id` to allow exactly `scopes`. The target names both, each
/// part prefixed with its length so two different accounts or sets of
/// permissions never name the same target, whatever characters a scope
/// holds.
pub fn operation(account_id: &str, scopes: &[&str]) -> Operation {
    let mut target = format!("{}:{account_id}", account_id.len());
    for scope in scopes {
        target.push_str(&format!("{}:{scope}", scope.len()));
    }
    Operation {
        kind: "login.start",
        target,
        choice: crate::sign_ins::words::CONTINUE.into(),
    }
}

/// The line a sign-in that adds permissions shows when the vault no longer
/// holds the saved account it names.
pub const GONE: &str = "That account is no longer in the vault, so nothing was changed.";

/// The line a sign-in that allows new permissions ends with when it ends
/// with `reason`, where its own words say more than an ordinary sign-in's:
/// the permissions the account didn't allow, by the review's labels
/// (`asked` are the ones the sign-in asked for), or that the person signed
/// in to another account than the one picked. None for any other reason.
pub fn failure(reason: Failure, missing: &[String], asked: &[Scope]) -> Option<Cow<'static, str>> {
    match reason {
        Failure::ScopeNotGranted if !missing.is_empty() => {
            let names: Vec<&str> = missing
                .iter()
                .map(|missing| {
                    asked
                        .iter()
                        .find(|scope| scope.scope == *missing)
                        .map_or(missing.as_str(), scope_words)
                })
                .collect();
            Some(
                format!(
                    "These permissions weren\u{2019}t allowed, so nothing was changed: {}.",
                    names.join("; ")
                )
                .into(),
            )
        }
        Failure::AccountChanged => Some(
            "You signed in to a different account than the one you picked, so nothing was \
             changed."
                .into(),
        ),
        _ => None,
    }
}

/// The review's words for a permission, or its exact name where it has none.
pub fn scope_words(scope: &Scope) -> &str {
    scope
        .label
        .as_deref()
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .unwrap_or(&scope.scope)
}

/// The line a connected row shows once the new permissions were added to
/// the account `title`.
pub fn added(title: &str) -> String {
    format!("The new permissions were added to {title}.")
}

#[cfg(test)]
pub(crate) mod tests;
