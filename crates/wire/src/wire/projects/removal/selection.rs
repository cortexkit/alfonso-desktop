//! Collect the initial reviews before offering any selection. Chat Views
//! reviews only the chats subsequently picked on each computer. The
//! registration's folder list isn't the roster: a computer without a folder
//! can still hold chats. The caller supplies the complete project roster.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use serde_json::{Value, json};

use super::{
    Op, Request,
    review::{self, Counts, Facts, GroupId, Owner, Review, Sharing},
    status::Scope,
};
use crate::wire::projects::computers::is_machine_id;

mod chats;
pub mod confirmation;
pub mod progress;
pub mod records;
pub use chats::SelectedChats;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Problem {
    InvalidRoster,
    DifferentOpening,
    Incomplete,
    Unreadable(review::Error),
    Expired,
    UnknownGroup,
    NoItems,
    DifferentSharedItems,
    TooLarge,
    /// A removal needs a nonblank request key, which lets a repeated send be
    /// recognised as the same removal.
    NoKey,
}

/// A reply does not repeat the project id. Bind it to the particular
/// review that requested it, even if the same project is reviewed again.
pub struct Query {
    project: Arc<str>,
    computer: String,
    owner: Owner,
    op: Op,
}

impl Query {
    pub fn computer(&self) -> &str {
        &self.computer
    }

    pub fn request(&self) -> Request {
        Request::new(self.op, json!({"project_id": &*self.project}))
    }
}

pub struct Reading {
    project: Arc<str>,
    expected: usize,
    replies: Vec<Review>,
}

impl Reading {
    pub fn start(project: &str, computers: &[String]) -> Result<(Self, Vec<Query>), Problem> {
        let roster: BTreeSet<_> = computers.iter().collect();
        if project.trim().is_empty()
            || roster.is_empty()
            || roster.len() != computers.len()
            || roster.iter().any(|id| !is_machine_id(id))
        {
            return Err(Problem::InvalidRoster);
        }
        // Every computer has two local entries, even if nothing is checked.
        if roster.len() > MAX_ENTRIES / 2 {
            return Err(Problem::TooLarge);
        }
        let project: Arc<str> = Arc::from(project);
        let mut queries = Vec::new();
        for computer in roster {
            for (owner, op) in [
                (Owner::MagicContext, Op::McProjectRemovalReview),
                (Owner::AgentCoordination, Op::CoreProjectRemovalReview),
            ] {
                queries.push(Query {
                    project: project.clone(),
                    computer: computer.clone(),
                    owner,
                    op,
                });
            }
        }
        Ok((
            Self {
                project,
                expected: queries.len(),
                replies: Vec::new(),
            },
            queries,
        ))
    }

    /// Taking the query by value prevents a repeated answer from filling a
    /// missing slot. A refusal or an invalid reply leaves the set incomplete.
    pub fn accept(&mut self, query: Query, bytes: &[u8]) -> Result<(), Problem> {
        if !Arc::ptr_eq(&self.project, &query.project) {
            return Err(Problem::DifferentOpening);
        }
        let review = review::decode(query.owner, bytes, query.computer()).map_err(|error| {
            crate::log_line!("projects: {} answered: {error}", module(query.owner));
            Problem::Unreadable(error)
        })?;
        self.replies.push(review);
        Ok(())
    }

    pub fn finish(mut self, now_ms: u64) -> Result<Selection, Problem> {
        if self.replies.len() != self.expected {
            return Err(Problem::Incomplete);
        }
        self.replies.sort_by(|a, b| {
            (a.computer(), module(a.owner())).cmp(&(b.computer(), module(b.owner())))
        });
        let shared_with: Vec<_> = self
            .replies
            .iter()
            .filter(|review| {
                matches!(
                    review.facts(),
                    Facts::MagicContext {
                        sharing: Sharing::On
                    }
                )
            })
            .map(|review| review.computer().to_owned())
            .collect();
        if self.expected == MAX_ENTRIES && !shared_with.is_empty() {
            return Err(Problem::TooLarge);
        }
        let selection = Selection {
            project: self.project,
            reviews: self.replies,
            shared_with,
            selected: BTreeSet::new(),
            chat_picks: BTreeMap::new(),
            records: BTreeMap::new(),
        };
        selection.check_time(now_ms)?;
        Ok(selection)
    }
}

pub(super) const MAX_ENTRIES: usize = 32;

fn module(owner: Owner) -> &'static str {
    match owner {
        Owner::MagicContext => "magic-context",
        Owner::AgentCoordination => "prefrontal",
        Owner::ChatViews => "occipital",
    }
}

fn scope_name(scope: Scope) -> &'static str {
    match scope {
        Scope::Local => "this_computer",
        Scope::Shared => "all_computers",
    }
}

/// Picks belong to the immutable reviews that supplied them. Reading again
/// creates a new selection, never an update to an already checked list.
pub struct Selection {
    project: Arc<str>,
    reviews: Vec<Review>,
    shared_with: Vec<String>,
    selected: BTreeSet<(String, GroupId)>,
    chat_picks: BTreeMap<String, Arc<()>>,
    records: BTreeMap<String, Arc<records::Review>>,
}

impl Selection {
    pub fn reviews(&self) -> &[Review] {
        &self.reviews
    }

    pub fn shared_with(&self) -> &[String] {
        &self.shared_with
    }

    fn check_time(&self, now_ms: u64) -> Result<(), Problem> {
        if self.reviews.iter().any(|r| r.expires_at_ms() <= now_ms)
            || self.records.values().any(|r| r.expires_at_ms <= now_ms)
        {
            return Err(Problem::Expired);
        }
        Ok(())
    }

    pub fn selectable(&self, issuer: &str, id: GroupId) -> Result<(), Problem> {
        let group = self
            .reviews
            .iter()
            .find(|r| r.computer() == issuer && r.owner() == id.owner())
            .and_then(|r| r.groups().iter().find(|g| g.id == id))
            .ok_or(Problem::UnknownGroup)?;
        if let Some(view) = &group.shared_view {
            if self.shared_with.first().map(String::as_str) != Some(issuer) {
                return Err(Problem::UnknownGroup);
            }
            // The digest covers both identity and content. Stream positions
            // are local to each computer and need not agree.
            for other in self
                .reviews
                .iter()
                .flat_map(Review::groups)
                .filter(|g| g.id == id)
            {
                if !other
                    .shared_view
                    .as_ref()
                    .is_some_and(|v| v.count == view.count && v.ids_digest == view.ids_digest)
                {
                    return Err(Problem::DifferentSharedItems);
                }
            }
        }
        // Zero-item shared groups and warnings about unsynced items are
        // useful to show, but are not themselves a deletion choice.
        match group.counts {
            Counts::Answers { answers: 0, .. }
            | Counts::Memories {
                memories: 0,
                observations: 0,
                ..
            } => Err(Problem::NoItems),
            _ => Ok(()),
        }
    }

    pub fn set(&mut self, issuer: &str, id: GroupId, checked: bool) -> Result<(), Problem> {
        self.selectable(issuer, id)?;
        let key = (issuer.to_owned(), id);
        let changed = if checked {
            self.selected.insert(key)
        } else {
            self.selected.remove(&key)
        };
        if changed && id.owner() == Owner::AgentCoordination {
            self.clear_records(issuer);
            self.chat_picks.insert(issuer.to_owned(), Arc::new(()));
        }
        Ok(())
    }

    pub fn checked(&self, issuer: &str, id: GroupId) -> bool {
        self.selected
            .iter()
            .any(|(computer, group)| computer == issuer && *group == id)
    }

    /// The groups checked in one review entry, in the review's own order.
    fn selected(&self, review: &Review, scope: Scope) -> Vec<GroupId> {
        review
            .groups()
            .iter()
            .filter(|g| g.scope == scope && self.checked(review.computer(), g.id))
            .map(|g| g.id)
            .collect()
    }

    /// The preview, confirmation and result reader use the same ordering.
    /// On each computer `occipital` sorts directly before `prefrontal`.
    fn entries(&self) -> impl Iterator<Item = Entry<'_>> {
        self.reviews.iter().flat_map(move |review| {
            let computer = review.computer();
            let entry = |scope| Entry {
                owner: review.owner(),
                computer,
                scope,
                digest: review.review_digest(),
                selected: self.selected(review, scope),
            };
            let shared = review.owner() == Owner::MagicContext
                && self
                    .shared_with
                    .first()
                    .is_some_and(|id| id == review.computer());
            let extra = if shared {
                Some(entry(Scope::Shared))
            } else if review.owner() == Owner::AgentCoordination {
                self.records.get(computer).map(|records| Entry {
                    owner: Owner::ChatViews,
                    computer,
                    scope: Scope::Local,
                    digest: &records.digest,
                    selected: records::GROUPS
                        .into_iter()
                        .filter(|&id| self.checked(computer, id))
                        .collect(),
                })
            } else {
                None
            };
            extra.into_iter().chain([entry(Scope::Local)])
        })
    }

    fn entry(&self, entry: Entry<'_>) -> Value {
        let scope = entry.scope;
        let selected = entry
            .selected
            .into_iter()
            .map(GroupId::as_str)
            .collect::<Vec<_>>();
        let mut entry = json!({
            "computer": entry.computer,
            "module": module(entry.owner),
            "review_digest": entry.digest,
            "scope": scope_name(scope),
            "selected": selected,
        });
        if scope == Scope::Shared {
            entry["shared_with"] = json!(self.shared_with);
        }
        entry
    }

    /// A preview is a read. Never fall back to registration alone, not
    /// even when all of the groups were left unchecked.
    pub fn preview(&self, now_ms: u64) -> Result<Request, Problem> {
        self.check_time(now_ms)?;
        if self.selected.iter().any(|(computer, id)| {
            id.owner() == Owner::AgentCoordination && !self.records.contains_key(computer)
        }) {
            return Err(Problem::Incomplete);
        }
        let owners: Vec<_> = self.entries().map(|entry| self.entry(entry)).collect();
        // Owner and group names come only from the closed enums. Machine
        // ids and digests are fixed-width hex, so no escaping changes size.
        if owners.len() > MAX_ENTRIES
            || serde_json::to_vec(&owners)
                .expect("JSON owner entries")
                .len()
                > 65_536
        {
            return Err(Problem::TooLarge);
        }
        Ok(Request::new(
            Op::ProjectRemovePreview,
            json!({
                "project_id": &*self.project,
                "owners": owners,
            }),
        ))
    }
}

struct Entry<'a> {
    owner: Owner,
    computer: &'a str,
    scope: Scope,
    digest: &'a str,
    selected: Vec<GroupId>,
}

#[cfg(test)]
mod tests;
