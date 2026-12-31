//! The computers a project removal is reviewed on. The caller supplies the
//! project's complete current membership, with each computer's verified
//! name, as read over the connection the review is served on. The folder
//! list of the registration-only preview is not the membership: a member
//! with no folders can still hold the project's chats and records. Nothing
//! here reads the membership or guesses it, and a computer is never found
//! by its name.

use std::{collections::BTreeSet, fmt};

use crate::{
    computer_labels::Names,
    panes::projects::placement::this_computer_label,
    wire::projects::{computers::is_machine_id, removal::Plan},
};

/// The connection a review is served over: the computer that answers it and
/// the epoch of the app's connection to that computer. A new connection to
/// the same computer has a new epoch.
#[derive(Clone, PartialEq, Eq)]
pub struct Link {
    pub computer: String,
    pub epoch: u64,
}

/// One current member of the project, by machine id. `name` is the name the
/// caller verified for it; `None` when it has none.
#[derive(Clone, PartialEq, Eq)]
pub struct Member {
    pub id: String,
    pub name: Option<String>,
}

/// Every member of the project that has not been removed from it, as read
/// over `link`. A project that isn't shared has this computer alone.
#[derive(Clone, PartialEq, Eq)]
pub struct Roster {
    pub link: Link,
    pub members: Vec<Member>,
}

/// One member as the review names it.
#[derive(Clone, PartialEq, Eq)]
pub struct Computer {
    pub id: String,
    /// The name used in sentences, without the serving computer's marker.
    pub name: String,
    /// What it is called, as the Projects page labels computers. The serving computer's
    /// label says it is this computer.
    pub label: String,
    pub this_computer: bool,
}

// A machine id identifies a person's computer, so debug output leaves it out.
impl fmt::Debug for Computer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Computer")
            .field("label", &self.label)
            .field("this_computer", &self.this_computer)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Invalid {
    /// Not the complete, verified membership for this plan and link.
    Membership,
    /// A member has no name a person could read.
    Names,
}

impl Roster {
    /// The members in the order the review shows them: the serving computer
    /// first, then the others by label.
    pub(super) fn check(&self, plan: &Plan, link: &Link) -> Result<Vec<Computer>, Invalid> {
        let mut ids = BTreeSet::new();
        let complete = !self.members.is_empty()
            && self.link == *link
            && is_machine_id(&link.computer)
            && self
                .members
                .iter()
                .all(|m| is_machine_id(&m.id) && ids.insert(m.id.as_str()))
            && ids.contains(link.computer.as_str())
            && (plan.shared || self.members.len() == 1)
            && plan
                .computers
                .iter()
                .all(|pc| ids.contains(pc.machine_id.as_str()));
        if !complete {
            return Err(Invalid::Membership);
        }
        let named = self.members.iter().map(|member| {
            let name = member.name.as_deref().map(str::trim);
            Some((
                member.id.as_str(),
                Some(name.filter(|name| readable(name))?),
            ))
        });
        let named = named.collect::<Option<Vec<_>>>().ok_or(Invalid::Names)?;
        // The names are what every page calls the computers. Two alike are
        // of computers that only this project knows.
        let mut labels = Names::default().list(named);
        let serving = labels.remove(&link.computer).ok_or(Invalid::Membership)?;
        let mut rest: Vec<_> = labels
            .into_iter()
            .map(|(id, called)| Computer {
                id,
                name: called.label().into(),
                label: called.into_label(),
                this_computer: false,
            })
            .collect();
        // A person reads "studio" and "Studio" as neighbours.
        rest.sort_by_cached_key(|c| (c.label.to_lowercase(), c.label.clone(), c.id.clone()));
        let mut computers = vec![Computer {
            id: link.computer.clone(),
            name: serving.label().into(),
            label: this_computer_label(Some(serving.label())),
            this_computer: true,
        }];
        computers.extend(rest);
        Ok(computers)
    }

    /// The same members with the same names over the same link, in any
    /// order.
    pub(super) fn same(&self, other: &Self) -> bool {
        fn sorted(r: &Roster) -> Vec<(&str, Option<&str>)> {
            let mut members: Vec<_> = r
                .members
                .iter()
                .map(|m| (m.id.as_str(), m.name.as_deref()))
                .collect();
            members.sort_unstable();
            members
        }
        self.link == other.link && sorted(self) == sorted(other)
    }
}

/// A name shown inside a sentence must not change its line breaks or reading
/// order, the same rule the services' own names and confirmation words are
/// held to when read.
fn readable(name: &str) -> bool {
    !name.is_empty()
        && !name.chars().any(|ch| {
            ch.is_control()
                || matches!(
                    ch,
                    '\u{061c}'
                        | '\u{200e}'
                        | '\u{200f}'
                        | '\u{2028}'..='\u{202e}'
                        | '\u{2066}'..='\u{2069}'
                )
        })
}
