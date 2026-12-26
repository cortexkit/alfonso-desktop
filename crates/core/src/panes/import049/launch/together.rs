//! The new projects of an import registered in one request, after one
//! "Verify it's you", where this computer's registry takes several at once.
//!
//! The request names the new workspaces that new projects are the first to
//! pick, too. An existing project that is moved is no part of it and keeps its
//! own request, which asks for nothing: a move that makes a workspace goes
//! before the new projects, which may go into that workspace, and every other
//! move goes after them, since it may go into one of theirs.

use subc_client_rs::CatalogList;

use super::{Refusal, makes};
use crate::gate::Operation;
use crate::panes::projects::folders;
use crate::panes::projects::removal::served::serves;
use crate::wire::Op;
use crate::wire::projects::register_many::{Batch, MOST, Made, Project, Workspace};
use crate::wire::projects::{CheckedCall, CheckedStop, Failure, Listing, NewProject, Pending};

/// Whether the registry in `catalog` registers several projects at once.
pub fn served(catalog: &CatalogList) -> bool {
    serves(catalog, Op::ProjectRegisterMany)
}

/// Whether one request has room for `projects` new ones.
pub fn fits(projects: usize) -> bool {
    projects <= MOST
}

/// A new project of the request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub id: String,
    pub name: String,
    pub folder: String,
    pub workspace: String,
}

/// The request, and what it asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Together {
    batch: Batch,
    key: String,
    entries: Vec<Entry>,
    /// The new workspaces' ids and names.
    spaces: Vec<(String, String)>,
    /// It was sent and no answer came, so it may have gone through. Sent again
    /// as it was, it gets its first answer without another check.
    lost: bool,
}

/// What an answered request made.
#[derive(Debug, Default)]
pub(super) struct Added {
    /// Each project that was registered, as a change that went through.
    pub projects: Vec<Pending>,
    pub spaces: Vec<(String, String)>,
    /// The projects that weren't, by id, with why.
    pub refused: Vec<(String, Refused)>,
}

/// Why one project of the request wasn't registered.
#[derive(Debug)]
pub(super) struct Refused {
    pub failure: Failure,
    /// The new workspace it was to go into, when that is what was refused.
    pub space: Option<String>,
}

impl Together {
    /// None when there is nothing to register, or more than one request takes.
    pub fn new(
        entries: Vec<Entry>,
        spaces: Vec<(String, String)>,
        key: impl FnOnce() -> String,
    ) -> Option<Self> {
        if entries.is_empty() {
            return None;
        }
        let key = key();
        let workspaces: Vec<_> = spaces
            .iter()
            .map(|(id, name)| Workspace { id, name })
            .collect();
        let projects: Vec<_> = entries
            .iter()
            .map(|one| Project {
                id: &one.id,
                name: &one.name,
                folder: Some(&one.folder),
                workspace: Some(&one.workspace),
            })
            .collect();
        Some(Self {
            batch: Batch::new(&workspaces, &projects, &key)?,
            key,
            entries,
            spaces,
            lost: false,
        })
    }

    pub fn operation(&self) -> Operation {
        self.batch.operation()
    }

    pub fn lost(&self) -> bool {
        self.lost
    }

    /// Goes on with `earlier` when it asked for the same, under its key.
    pub fn resume(&mut self, earlier: Option<&Self>) {
        if let Some(earlier) = earlier.filter(|one| one.batch.same_entries(&self.batch)) {
            self.clone_from(earlier);
        }
    }

    /// Sends it through `call`.
    pub async fn send<F, Fut>(&mut self, call: F) -> Result<Added, CheckedStop>
    where
        F: Fn(crate::wire::projects::Request) -> Fut,
        Fut: Future<Output = Result<Vec<u8>, CheckedCall>>,
    {
        let reply = call(self.batch.request().clone()).await;
        let made = self.batch.accept_checked(reply);
        self.lost = matches!(&made, Err(stop) if stop.failure == Failure::Unanswered);
        Ok(self.added(made?))
    }

    fn added(&self, made: Made) -> Added {
        let mut added = Added::default();
        let mut not_made = Vec::new();
        for (space, answer) in self.spaces.iter().zip(made.workspaces) {
            match answer {
                Ok(()) => added.spaces.push(space.clone()),
                Err(failure) => not_made.push((space, failure)),
            }
        }
        for (entry, answer) in self.entries.iter().zip(made.projects) {
            match answer {
                Ok(reply) => added.projects.push(Pending::registered_in_batch(
                    NewProject {
                        id: &entry.id,
                        name: &entry.name,
                        folder: Some(&entry.folder),
                        key: &self.key,
                    },
                    &entry.workspace,
                    reply,
                )),
                Err(failure) => {
                    // The workspace's own refusal says more than that the
                    // project's workspace wasn't made.
                    let space = not_made
                        .iter()
                        .find(|((id, _), _)| *id == entry.workspace)
                        .filter(|_| {
                            failure == Failure::Refusal("workspace_not_created".to_owned())
                        });
                    let refused = match space {
                        Some(((_, name), why)) => Refused {
                            failure: why.clone(),
                            space: Some(name.clone()),
                        },
                        None => Refused {
                            failure,
                            space: None,
                        },
                    };
                    added.refused.push((entry.id.clone(), refused));
                }
            }
        }
        added
    }

    /// The project that `listing` has for `folder` now, where an answer that
    /// never came leaves open whether this request made it.
    pub fn listed<'a>(&'a self, listing: &Listing, folder: &str) -> Option<&'a str> {
        let entry = self
            .entries
            .iter()
            .find(|entry| self.lost && entry.folder == folder)?;
        let project = listing.project(&entry.id)?;
        folders(project)
            .iter()
            .any(|root| root.path == folder)
            .then_some(entry.id.as_str())
    }

    /// The new workspaces, once it is open whether they were made.
    pub fn may_have_made(&self) -> &[(String, String)] {
        if self.lost { &self.spaces } else { &[] }
    }

    /// How many projects it registers.
    pub fn count(&self) -> usize {
        self.entries.len()
    }
}

/// Puts the moves that make a workspace first and returns how many there are:
/// the new projects go after those.
pub(super) fn makers_first(writes: &mut Vec<Pending>) -> usize {
    let (mut makers, others): (Vec<_>, Vec<_>) = std::mem::take(writes)
        .into_iter()
        .partition(|write| makes(write).is_some());
    let first = makers.len();
    makers.extend(others);
    *writes = makers;
    first
}

impl Refusal {
    /// The whole request stopped, so none of its `projects` were added.
    pub(super) fn of_all(stop: &CheckedStop, projects: usize) -> Self {
        let (which, was) = if projects == 1 {
            ("project", "wasn\u{2019}t")
        } else {
            ("projects", "weren\u{2019}t")
        };
        let said = super::said(
            stop,
            "",
            || format!("The {which} {was} added."),
            || format!("No answer came about adding the {which}."),
        );
        Self {
            over: Some(said.full),
            cannot_ask: stop.failure.cannot_ask(),
            write: true,
            ..Self::saying(said.short)
        }
    }

    /// Some projects were refused, each for its own reason.
    pub(super) fn of_some(
        refused: Vec<(String, Refused)>,
        projects: &std::collections::BTreeMap<String, String>,
    ) -> Self {
        let mut refusal = Self {
            write: true,
            ..Self::saying(String::new())
        };
        for (id, why) in refused {
            let name = projects.get(&id).map_or(id.as_str(), String::as_str);
            let what = match &why.space {
                Some(space) => super::not_made(space, name),
                None => super::not_added(name),
            };
            let stop = CheckedStop::from(why.failure);
            refusal.cannot_ask |= stop.failure.cannot_ask();
            refusal.cards.push(super::Stopped::of(
                &stop,
                id.clone(),
                name,
                || what,
                String::new,
            ));
        }
        refusal.count_cards();
        refusal
    }
}
