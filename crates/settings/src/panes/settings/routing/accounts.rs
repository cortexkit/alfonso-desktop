//! The names a preferred account order gives the accounts Routing lists in
//! its `route.account_choices` reply, and the names of the saved entries
//! of an order.
//!
//! An account is one position per exact `account_id` the reply lists, on
//! however many of the reply's providers it appears; every sign-in behind
//! it is a seat. Each position has a title and a subtitle built only from
//! what the reply says: the provider, the kind, and the organization and
//! email of the sign-ins. Where the seats disagree on a fact, that fact is
//! left out rather than taken from one seat. No plan is named: no plan
//! naming rule in this app names a plan from the reply alone, and a raw
//! plan code is never shown. Nothing here reads the vault, and an account
//! id is never split or guessed from other text.

use std::collections::HashMap;

use crate::analytics::provider_name;
use crate::panes::settings::search;
use crate::wire::account_choices::{Account, Choices, Kind, SignIn};

/// The status beside an account none of whose sign-ins can be used now.
/// It is shown apart from the account's name, never in its place.
pub const UNAVAILABLE: &str = "Unavailable";

/// The title of a saved entry the latest good reply does not list, or of a
/// saved entry that is empty or only spaces.
pub const NOT_LISTED: &str = "Not listed";

/// The title of an account listed under several providers whose sign-ins
/// share no organization.
pub const SHARED_ACCOUNT: &str = "Shared account";

/// Joins the parts of a subtitle.
const SEPARATOR: &str = " \u{b7} ";

/// One account Routing lists, as a picker or a saved row shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Position {
    /// The id exactly as Routing sent it and an order stores it.
    pub account_id: String,
    /// The providers that list the account, by exact id, in reply order.
    pub providers: Vec<String>,
    pub title: String,
    pub subtitle: String,
    /// Whether at least one sign-in behind the account can be used now.
    pub usable: bool,
}

impl Position {
    /// [`UNAVAILABLE`] while no sign-in behind the account can be used.
    pub fn status(&self) -> Option<&'static str> {
        (!self.usable).then_some(UNAVAILABLE)
    }

    /// Whether `query`, as [`search::query`] made it, finds the account.
    /// Only what the row shows is searched, with the providers' names and
    /// ids and the exact account id: never a plan, a condition, or an
    /// email or organization the row leaves out.
    pub fn matches(&self, query: &str) -> bool {
        let shown = [&self.title, &self.subtitle, &self.account_id];
        shown
            .into_iter()
            .cloned()
            .chain(self.providers.iter().cloned())
            .chain(
                self.providers
                    .iter()
                    .map(|provider| provider_name(provider)),
            )
            .any(|text| text.to_lowercase().contains(query))
    }
}

/// The accounts in `choices`, one per exact account id, in the order the
/// reply first lists each.
///
/// The exact id joins a subtitle when nothing else in the row names an
/// organization or an email, and when two rows would otherwise read the
/// same. That is settled here over the whole reply, so a search that
/// hides one of two such rows leaves the other's id in place.
pub fn positions(choices: &Choices) -> Vec<Position> {
    let mut order: Vec<&str> = Vec::new();
    let mut listings: HashMap<&str, Vec<Listing<'_>>> = HashMap::new();
    for listed in &choices.providers {
        for account in &listed.accounts {
            let id = account.account_id.as_str();
            let entries = listings.entry(id).or_default();
            if entries.is_empty() {
                order.push(id);
            }
            entries.push((listed.provider.as_str(), account));
        }
    }
    let labels: Vec<_> = order
        .into_iter()
        .map(|id| {
            let entries = listings[id].as_slice();
            (id, entries, label(entries))
        })
        .collect();
    let mut seen: HashMap<(&str, String), usize> = HashMap::new();
    for (_, _, label) in &labels {
        *seen
            .entry((label.title.as_str(), label.parts.join(SEPARATOR)))
            .or_default() += 1;
    }
    labels
        .iter()
        .map(|(id, entries, label)| {
            let collides = seen[&(label.title.as_str(), label.parts.join(SEPARATOR))] > 1;
            let mut parts = label.parts.clone();
            if collides || !label.identified {
                parts.push((*id).to_owned());
            }
            Position {
                account_id: (*id).to_owned(),
                providers: entries
                    .iter()
                    .map(|(provider, _)| (*provider).to_owned())
                    .collect(),
                title: label.title.clone(),
                subtitle: parts.join(SEPARATOR),
                usable: seats(entries).any(SignIn::usable),
            }
        })
        .collect()
}

/// The positions `typed` finds, in their order; all of them while nothing
/// is typed but spaces.
pub fn find<'a>(positions: &'a [Position], typed: &str) -> Vec<&'a Position> {
    match search::query(typed) {
        Some(query) => positions
            .iter()
            .filter(|position| position.matches(&query))
            .collect(),
        None => positions.iter().collect(),
    }
}

/// How a saved entry of an order reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedRow {
    pub title: String,
    pub subtitle: Option<String>,
    pub status: Option<&'static str>,
}

/// How the saved entry `stored` reads, given the positions of the latest
/// good reply this visit to the order has had (None before any, or while
/// only failed reads have answered). Without a good reply the entry reads
/// as its exact id, with nothing claimed about it. After one, a listed
/// entry takes its account's name and status, and an entry the reply
/// leaves out reads [`NOT_LISTED`] over its exact id. An empty or
/// whitespace-only entry names no account, so it always reads
/// [`NOT_LISTED`] alone.
pub fn saved_row(stored: &str, named: Option<&[Position]>) -> SavedRow {
    if stored.trim().is_empty() {
        return SavedRow {
            title: NOT_LISTED.into(),
            subtitle: None,
            status: None,
        };
    }
    let Some(positions) = named else {
        return SavedRow {
            title: stored.into(),
            subtitle: None,
            status: None,
        };
    };
    match positions
        .iter()
        .find(|position| position.account_id == stored)
    {
        Some(position) => SavedRow {
            title: position.title.clone(),
            subtitle: Some(position.subtitle.clone()),
            status: position.status(),
        },
        None => SavedRow {
            title: NOT_LISTED.into(),
            subtitle: Some(stored.into()),
            status: None,
        },
    }
}

/// One provider's listing of an account: the provider's exact id and the
/// account as that provider lists it.
type Listing<'a> = (&'a str, &'a Account);

/// A position's title and the parts of its subtitle before the exact id.
struct Label {
    title: String,
    parts: Vec<String>,
    /// Whether the title or a part names an organization or an email.
    identified: bool,
}

/// What the title of a one-provider account is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Named {
    Organization,
    Email,
    /// The provider's name, alone or as "{provider} API key" or
    /// "{provider} gateway".
    Provider,
}

fn label(entries: &[Listing<'_>]) -> Label {
    let organization = common(seats(entries).map(|seat| seat.org_name.as_deref()));
    if let [(provider, account)] = entries {
        return one_provider(provider, account, organization);
    }
    let title = organization
        .clone()
        .unwrap_or_else(|| SHARED_ACCOUNT.to_owned());
    let parts = entries
        .iter()
        .map(|(provider, _)| provider_name(provider))
        .filter(|name| *name != title)
        .collect();
    Label {
        title,
        parts,
        identified: organization.is_some(),
    }
}

fn one_provider(provider: &str, account: &Account, organization: Option<String>) -> Label {
    let name = provider_name(provider);
    let email = match account.sign_ins.as_slice() {
        [only] => only.email.clone(),
        _ => None,
    };
    let (title, named) = match account.kind {
        Kind::SignIn => match (&organization, &email) {
            (Some(organization), _) => (organization.clone(), Named::Organization),
            (None, Some(email)) => (email.clone(), Named::Email),
            (None, None) => (name.clone(), Named::Provider),
        },
        Kind::ApiKey => (format!("{name} API key"), Named::Provider),
        Kind::Gateway => (format!("{name} gateway"), Named::Provider),
    };
    let mut parts = Vec::new();
    if named != Named::Provider && title != name {
        parts.push(name);
    }
    let seats = account.sign_ins.len();
    if account.kind == Kind::SignIn && seats > 1 {
        parts.push(format!("{seats} seats"));
    }
    let secondary = match organization {
        Some(organization) if named != Named::Organization => Some(organization),
        _ => email.filter(|_| named != Named::Email),
    };
    let identified = named != Named::Provider || secondary.is_some();
    parts.extend(secondary);
    Label {
        title,
        parts,
        identified,
    }
}

/// Every sign-in behind an account, under each provider that lists it.
fn seats<'a>(entries: &'a [Listing<'a>]) -> impl Iterator<Item = &'a SignIn> {
    entries.iter().flat_map(|(_, account)| &account.sign_ins)
}

/// The value every seat gives, byte for byte; None when one gives none or
/// two disagree.
fn common<'a>(mut values: impl Iterator<Item = Option<&'a str>>) -> Option<String> {
    let first = values.next()??;
    values
        .all(|value| value == Some(first))
        .then(|| first.to_owned())
}

#[cfg(test)]
mod tests;
