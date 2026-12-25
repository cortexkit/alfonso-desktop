//! Adding permissions to a saved sign-in that a plugin needs more of than it
//! has. A Google Workspace or Slack sign-in covers only what was asked for
//! when it was made, so a plugin installed later may be refused by the
//! service although the sign-in works.
//!
//! One part for every place that offers it: a place says what it asks for
//! ([`Ask`]) and draws what [`phase`] answers, and knows nothing more of the
//! sign-in. The part claims that a permission was added only once the vault
//! lists it for that sign-in. A sign-in that ended well where the vault
//! doesn't list any is only said to have been made again.

use crate::connect::{self, End, Need};
use crate::panes::catalog::review::rescope::{self, Account};
use crate::sign_ins::state::State as Vault;
use crate::wire::projects::review::Scope;

/// Whether the app says that a sign-in lacks a plugin's permissions, and
/// offers to add them. Off until its screens are approved: an installation
/// then ends, and a plugin's page reads, as before it could.
const OFFERED: bool = false;

/// [`OFFERED`], and always in tests.
pub fn offered() -> bool {
    OFFERED || cfg!(any(test, feature = "test-support"))
}

/// The part's button.
pub const ADD_PERMISSION: &str = "Add permission";

/// The service that gives the permissions. Only these sign-ins can be made
/// again with more ([`rescope::PROVIDERS`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum At {
    Google,
    Slack,
}

impl At {
    const ALL: [Self; 2] = [Self::Google, Self::Slack];

    /// The service the vault calls `provider`.
    pub fn of_provider(provider: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|at| at.provider() == provider)
    }

    /// The service of the vault's sign-in `credential`, by the id the vault
    /// keeps it under: the service's own, alone or with a label after a
    /// colon.
    pub fn of_credential(credential: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|at| {
            credential
                .strip_prefix("oauth:")
                .and_then(|id| id.strip_prefix(at.provider()))
                .is_some_and(|label| label.is_empty() || label.starts_with(':'))
        })
    }

    /// The vault's name for the service.
    pub fn provider(self) -> &'static str {
        match self {
            Self::Google => "google-workspace",
            Self::Slack => "slack",
        }
    }

    /// The service's name as its sign-in goes under.
    pub fn name(self) -> &'static str {
        match self {
            Self::Google => "Google Workspace",
            Self::Slack => "Slack",
        }
    }

    fn signed_in_again(self) -> &'static str {
        match self {
            Self::Google => "Signed in to Google again",
            Self::Slack => "Signed in to Slack again",
        }
    }
}

/// What a place asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    /// The service, under a reference that is the place's own: it tells this
    /// sign-in from another place's and is never sent to the vault.
    pub need: Need,
    pub at: At,
    /// Exactly the permissions the sign-in asks for, with the words for each
    /// where the place has them.
    pub scopes: Vec<Scope>,
    /// The saved accounts that may get them.
    pub accounts: Vec<Account>,
    /// The person picks the account. Otherwise it is the one listed.
    pub picks: bool,
    /// Service Connections says now that they are missing, rather than
    /// nobody knowing. The part then goes on offering them until it no longer
    /// says so or the vault lists them.
    pub missing: bool,
}

impl Ask {
    fn names(&self) -> impl Iterator<Item = &str> {
        self.scopes.iter().map(|scope| scope.scope.as_str())
    }
}

/// How the part stands, with the line it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Nothing was pressed: the place's own words say what is asked.
    Asks,
    /// The sign-in runs.
    Running(String),
    /// The person used another account than the saved one and is asked
    /// whether that one may take its place.
    Question,
    /// It ended without changing anything.
    Failed(String),
    /// The vault lists every permission for the account.
    Added(String),
    /// It ended well, and nothing says yet what the account has now.
    SignedIn(&'static str),
    /// It ended well, but these permissions are still missing.
    StillMissing(String),
}

impl Phase {
    pub fn line(&self) -> Option<&str> {
        match self {
            Self::Asks | Self::Question => None,
            Self::Running(line)
            | Self::Failed(line)
            | Self::Added(line)
            | Self::StillMissing(line) => Some(line),
            Self::SignedIn(line) => Some(line),
        }
    }

    /// Whether the part offers its button (or the accounts to pick from) for
    /// `ask`.
    pub fn offers(&self, ask: &Ask) -> bool {
        match self {
            Self::Asks | Self::Failed(_) | Self::StillMissing(_) => true,
            Self::SignedIn(_) => ask.missing,
            Self::Running(_) | Self::Question | Self::Added(_) => false,
        }
    }

    /// Whether the part leaves it to its place to say which permissions are
    /// missing ([`lacking`]): not once it names them itself, or they are
    /// there.
    pub fn leaves_them_unnamed(&self) -> bool {
        !matches!(self, Self::Added(_) | Self::StillMissing(_))
    }

    /// Whether nothing is left for the person to do.
    pub fn is_done(&self) -> bool {
        matches!(self, Self::Added(_) | Self::SignedIn(_))
    }
}

/// What a sign-in that lacks `scopes` keeps the plugin `who` from: the line
/// and, under it, each permission in plain words. One without words isn't
/// listed, and None where none has any.
pub fn lacking<'a>(who: &str, scopes: &'a [Scope]) -> Option<(String, Vec<&'a str>)> {
    let words: Vec<&str> = scopes
        .iter()
        .filter_map(|scope| scope.label.as_deref())
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .collect();
    (!words.is_empty()).then(|| {
        (
            format!("This sign-in doesn\u{2019}t allow {who} to:"),
            words,
        )
    })
}

/// How the part that asks for `ask` stands.
pub fn phase(ask: &Ask, vault: &Vault) -> Phase {
    if let Some((line, end)) = connect::progress(&ask.need, ask.at.name(), vault) {
        let line = line.unwrap_or_default();
        return if end == End::SignIn {
            Phase::Failed(line)
        } else {
            Phase::Running(line)
        };
    }
    if vault
        .panel()
        .is_some_and(|panel| panel.connect() == Some(&ask.need))
    {
        return Phase::Question;
    }
    ended(ask, vault).unwrap_or(Phase::Asks)
}

/// How the part stands after its last sign-in, if that one asked for all
/// that is asked for now.
fn ended(ask: &Ask, vault: &Vault) -> Option<Phase> {
    let granted = vault.granted(&ask.need).filter(|granted| granted.again)?;
    if !ask
        .names()
        .all(|name| granted.scopes.iter().any(|got| got == name))
    {
        return None;
    }
    let lacking: Option<Vec<&Scope>> = listed(vault, &granted.account).map(|had| {
        ask.scopes
            .iter()
            .filter(|scope| !had.contains(&scope.scope))
            .collect()
    });
    Some(match lacking {
        Some(lacking) if lacking.is_empty() => {
            let accounts = rescope::accounts(vault, &ask.need.provider)?;
            let account = accounts.iter().find(|one| one.id == granted.account)?;
            Phase::Added(rescope::added(&account.title))
        }
        Some(lacking) if vault.list_read_since(granted) => still_missing(lacking),
        // Service Connections names fewer than were asked for: it looked
        // again since, and these are left.
        _ if ask.missing && ask.scopes.len() < granted.scopes.len() => still_missing(&ask.scopes),
        _ => Phase::SignedIn(ask.at.signed_in_again()),
    })
}

fn still_missing<'a>(scopes: impl IntoIterator<Item = &'a Scope>) -> Phase {
    let words: Vec<&str> = scopes.into_iter().map(rescope::scope_words).collect();
    Phase::StillMissing(format!("Still missing: {}.", words.join("; ")))
}

/// The permissions the vault lists for the sign-in `account`. None where it
/// doesn't say.
fn listed<'a>(vault: &'a Vault, account: &str) -> Option<&'a [String]> {
    vault
        .rows()?
        .iter()
        .find(|row| row.id == account)?
        .scopes
        .as_deref()
}

/// Whether the vault lists every permission of `scopes` for the sign-in
/// `account`. A vault that doesn't say leaves it unknown.
pub fn has_all(vault: &Vault, account: &str, scopes: &[Scope]) -> bool {
    listed(vault, account).is_some_and(|had| scopes.iter().all(|scope| had.contains(&scope.scope)))
}

#[cfg(test)]
mod tests;
