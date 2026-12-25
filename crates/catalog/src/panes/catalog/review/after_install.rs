//! What the review dialog asks once an installation is saved: the permissions
//! of the installed plugin, for a service whose saved sign-in isn't known to
//! have them. A row per service carries the part that adds them
//! ([`crate::sign_ins::add_permission`]) for exactly what the approved review
//! named, with the saved accounts to pick from where there are several.

use super::rescope::{self, MOST_SCOPES};
use super::{FleetChange, Opened, Operation, PluginCard, Reviewed, present};
use crate::connect::{Need, review_needs};
use crate::sign_ins::add_permission::{self, Ask, At, Phase};
use crate::sign_ins::state::State as Vault;
use crate::wire::projects::review::Scope;

/// The words that leave the step for later.
pub const NOT_NOW: &str = "Not now";

/// What the step says for one service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// Which plugins need the permissions.
    pub line: String,
    pub ask: Ask,
    pub phase: Phase,
}

/// The sign-ins the step after `dialog`'s installation may have something to
/// say about, from the moment the installation was approved in it. None in a
/// dialog that only shows an approval made in another one.
pub fn needs(dialog: &Opened) -> Vec<Need> {
    let Some(approved) = installed(dialog) else {
        return Vec::new();
    };
    review_needs(&approved.assessment().connections)
        .into_iter()
        .filter(|need| !asked(approved, need).is_empty())
        .collect()
}

/// The review whose installation `dialog` sent.
fn installed(dialog: &Opened) -> Option<&Reviewed> {
    dialog.approved().filter(|approved| {
        add_permission::offered() && approved.opening().operation == Operation::Add
    })
}

/// The plugins the review installs that sign in under `need`.
fn plugins<'a>(approved: &'a Reviewed, need: &'a Need) -> impl Iterator<Item = &'a PluginCard> {
    approved
        .assessment()
        .plugins()
        .filter(|card| card.change == Some(FleetChange::Added))
        .filter(|card| review_needs(&card.needs).contains(need))
}

/// Every permission the review named for those plugins, each once and in its
/// order. Empty for a service whose sign-in can't be made again with more,
/// and for more permissions than one sign-in asks for.
fn asked(approved: &Reviewed, need: &Need) -> Vec<Scope> {
    let mut scopes: Vec<Scope> = Vec::new();
    if At::of_provider(&need.provider).is_none() || need.resource.is_some() {
        return scopes;
    }
    for scope in plugins(approved, need)
        .filter_map(|card| card.connector.as_ref()?.scopes.as_ref())
        .flatten()
    {
        if !scopes.iter().any(|kept| kept.scope == scope.scope) {
            scopes.push(scope.clone());
        }
    }
    if scopes.len() > MOST_SCOPES {
        scopes.clear();
    }
    scopes
}

/// The step's row for `need` after `dialog`'s installation. None where there
/// is nothing to say: the service has no saved sign-in, the vault's list
/// isn't read, or every saved sign-in is known to have what the plugin needs.
pub fn step(dialog: &Opened, need: &Need, vault: &Vault) -> Option<Step> {
    step_after(installed(dialog)?, need, vault)
}

/// [`step`], after the installation `approved`.
fn step_after(approved: &Reviewed, need: &Need, vault: &Vault) -> Option<Step> {
    let at = At::of_provider(&need.provider)?;
    let scopes = asked(approved, need);
    if scopes.is_empty() {
        return None;
    }
    let mut accounts = rescope::accounts(vault, &need.provider)?;
    let picks = accounts.len() > 1;
    // A sign-in made from the review itself asked for the same permissions
    // already, and the vault keeps one only when all were allowed.
    let made_here = vault.granted(need).filter(|granted| !granted.again);
    accounts.retain(|account| {
        !add_permission::has_all(vault, &account.id, &scopes)
            && made_here.is_none_or(|made| made.account != account.id)
    });
    let none_left = accounts.is_empty();
    let ask = Ask {
        need: need.clone(),
        at,
        scopes,
        accounts,
        picks,
        missing: false,
    };
    let phase = add_permission::phase(&ask, vault);
    (!none_left || phase.is_done()).then(|| Step {
        line: line(approved, need, picks),
        ask,
        phase,
    })
}

/// "Gmail needs permissions this sign-in may not have yet."
fn line(approved: &Reviewed, need: &Need, several: bool) -> String {
    let root = &approved.opening().package;
    let mut names: Vec<&str> = Vec::new();
    for card in plugins(approved, need) {
        // The package the person chose goes by the title over the row.
        let title = (card.package == *root)
            .then(|| present::release_title(approved))
            .flatten();
        let service = card.connector.as_ref().map(|service| service.name.as_str());
        let name = title.or(service).unwrap_or(&card.package);
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let who = match names.as_slice() {
        [] => "The plugin needs".to_owned(),
        [one] => format!("{one} needs"),
        [rest @ .., last] => format!("{} and {last} need", rest.join(", ")),
    };
    let sign_in = if several {
        "these sign-ins"
    } else {
        "this sign-in"
    };
    format!("{who} permissions {sign_in} may not have yet.")
}

#[cfg(test)]
mod tests;
