//! The sudo passwords of the person's other computers on the Secrets page:
//! one group for each computer, below this computer's own secrets.
//!
//! A password there and one of the same name here are two secrets, so
//! everything here goes by the computer and the name together. Nothing joins
//! them with the permissions of other computers ([`super::fleet`]), which can
//! speak of an earlier secret of that name.

use crate::wire::computer_ids::Ids;
use crate::wire::secrets::Kind;
use crate::wire::secrets::there::Password;

use super::super::search::Query;
use super::{State, words};

mod removal;
pub use removal::{Removal, Review};

/// Whose password it is, as far as this computer knows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Owner {
    /// A computer with a name.
    Named(String),
    /// A paired computer without a name, or any while the paired computers
    /// aren't known yet: nothing may be called removed before that.
    Unnamed,
    /// None of the paired computers.
    Removed,
}

/// Whose passwords the vault lists under the member id `computer`. `paired`
/// is what Connected Devices says of the paired computers, none until it
/// answered, and `label` what a computer is called by the id of its pairing.
/// The vault calls a computer by its machine id once it isn't paired any more.
pub fn owner(
    computer: &str,
    paired: Option<&Ids>,
    label: &dyn Fn(&str) -> Option<String>,
) -> Owner {
    let id = computer.strip_prefix("fed-computer:").unwrap_or(computer);
    if let Some(name) = label(id) {
        return Owner::Named(name);
    }
    let Some(paired) = paired else {
        return Owner::Unnamed;
    };
    match paired
        .rows()
        .find(|row| row.fingerprint == id || row.machine == id)
    {
        Some(row) => label(&row.fingerprint).map_or(Owner::Unnamed, Owner::Named),
        None => Owner::Removed,
    }
}

impl Owner {
    /// The computer inside a sentence.
    fn called(&self) -> &str {
        match self {
            Self::Named(name) => name,
            Self::Unnamed => "another computer",
            Self::Removed => "a computer that was removed",
        }
    }

    /// The heading over the computer's passwords, in the capitals of the
    /// page's other group headings.
    pub fn heading(&self) -> String {
        format!("ON {}", self.called().to_uppercase())
    }

    /// The quiet words beside a password's name.
    pub fn line(&self) -> String {
        format!(
            "{} · works only on {}",
            words::kind(Kind::LocalProgram),
            self.called()
        )
    }

    /// The vault lists this password here, but only its own computer can use it.
    pub fn explanation(&self) -> String {
        let good = match self {
            Self::Removed => format!("only on {}", self.called()),
            _ => format!("on {} alone", self.called()),
        };
        format!("This computer can’t use it. It’s good {good}.")
    }

    /// Named computers go first, in the order of their names.
    fn place(&self) -> (u8, String) {
        match self {
            Self::Named(name) => (0, name.to_lowercase()),
            Self::Unnamed => (1, String::new()),
            Self::Removed => (2, String::new()),
        }
    }
}

/// One computer's passwords, as the page lists them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Group<'a> {
    /// The vault's member id for the computer. Two computers that nothing
    /// names stand under the same words, and only this tells them apart.
    pub computer: &'a str,
    pub owner: Owner,
    pub passwords: Vec<&'a Password>,
}

impl State {
    /// The other computers' passwords that `query` finds, by a password's
    /// name, its computer, or the words on its row.
    pub fn there(&self, query: &str, owner: &dyn Fn(&str) -> Owner) -> Vec<Group<'_>> {
        let query = Query::new(query);
        let mut groups: Vec<Group<'_>> = self
            .there
            .iter()
            .map(|there| {
                let owner = owner(&there.computer);
                let mut passwords: Vec<_> = there
                    .passwords
                    .iter()
                    .filter(|password| {
                        query.finds(&password.name)
                            || query.finds(&owner.line())
                            || super::finds_target(&password.targets, &query)
                    })
                    .collect();
                passwords.sort_by_cached_key(|password| {
                    (password.name.to_lowercase(), password.name.clone())
                });
                Group {
                    computer: &there.computer,
                    owner,
                    passwords,
                }
            })
            .filter(|group| !group.passwords.is_empty())
            .collect();
        groups.sort_by_cached_key(|group| (group.owner.place(), group.computer.to_owned()));
        groups
    }

    /// Whether the list names any password of another computer.
    pub fn lists_there(&self) -> bool {
        !self.there.is_empty()
    }

    /// The password `name` of the computer `computer`, while it is listed.
    pub fn password(&self, computer: &str, name: &str) -> Option<&Password> {
        self.there
            .iter()
            .find(|there| there.computer == computer)?
            .passwords
            .iter()
            .find(|password| password.name == name)
    }
}

#[cfg(test)]
mod tests;
