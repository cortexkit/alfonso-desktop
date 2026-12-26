//! One list of the Artifacts place, joined from the lists behind it: each
//! scope its [`Plan`] reads, on this computer and on each paired computer.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::plan::{Facts, Keep, Placement, Plan};
use crate::wire::artifacts::{Artifacts, Listing, Row, Subject, join_rows, kind_of};

#[cfg(test)]
mod tests;

/// A list as it shows: its rows, and how far they are known.
pub struct Joined<'a> {
    pub rows: Cow<'a, [Arc<Row>]>,
    /// Some list behind it has answered, so its rows can show.
    pub read: bool,
    /// Why the first list behind it whose latest read failed did: this
    /// computer's first, then each paired computer's by fingerprint.
    pub failed: Option<String>,
    /// A read behind it failed, a list's or the Projects registry's: what
    /// shows may lack rows, and the list says so.
    pub partial: bool,
    /// A list behind it has not answered yet, or the registry has not yet
    /// said which projects have no workspace.
    pub pending: bool,
    /// A list behind it has a page not read yet.
    pub continues: bool,
    /// Everything behind it has answered in full, so an empty list is known
    /// to be empty.
    pub whole: bool,
}

impl<'a> Joined<'a> {
    /// One list as one computer holds it. A read that failed after one that
    /// answered keeps the rows that read brought, and they still count as
    /// the whole list.
    pub fn one(listing: &'a Listing) -> Self {
        Self {
            rows: Cow::Borrowed(&listing.rows),
            read: listing.read,
            failed: listing.failed.clone(),
            partial: listing.failed.is_some(),
            pending: false,
            continues: listing.continues(),
            whole: listing.read,
        }
    }
}

/// The place's list that `plan` names, from this computer's lists, `here`,
/// and each paired computer's, `there`, in fingerprint order.
///
/// A row id that two lists hold shows once, as the first of them holds it:
/// this computer's before a paired computer's, and within one computer the
/// list whose key sorts first, never the one that answered first. A review
/// of an artifact stands in for the artifact's own row even when another
/// list or another computer holds that row. A list this computer has not
/// answered is waited on. A paired computer's list counts once that
/// computer has begun to read it, so a computer out of reach never keeps
/// the list from being known whole.
pub fn join<'a>(
    plan: &Plan,
    here: &'a Artifacts,
    there: &[&'a Artifacts],
    facts: &Facts,
) -> Joined<'a> {
    let mut joined = Joined {
        rows: Cow::Borrowed(&[]),
        read: false,
        failed: None,
        partial: plan.placement == Placement::Failed,
        pending: plan.placement == Placement::Pending,
        continues: false,
        whole: false,
    };
    let mut lists = Vec::new();
    let sources = std::iter::once(here).chain(there.iter().copied());
    for (at, source) in sources.enumerate() {
        for member in &plan.members {
            let Some(listing) = source.by_agent.get(&member.key()) else {
                joined.pending |= at == 0;
                continue;
            };
            joined.read |= listing.read;
            joined.pending |= !listing.read && listing.failed.is_none();
            joined.continues |= listing.continues();
            if listing.failed.is_some() {
                joined.partial = true;
                if joined.failed.is_none() {
                    joined.failed.clone_from(&listing.failed);
                }
            }
            lists.push((member, listing));
        }
    }
    joined.rows = match lists.as_slice() {
        [(member, listing)] if member.keep == Keep::Every => Cow::Borrowed(&listing.rows),
        _ => Cow::Owned(reviews_in_place(join_rows(lists.iter().map(
            |(member, listing)| {
                listing
                    .rows
                    .iter()
                    .filter(move |row| member.admits(row, facts))
            },
        )))),
    };
    // A plan that reads nothing has nothing to wait for: it is known empty,
    // or waits on the registry, or says the registry's read failed.
    joined.read |= plan.members.is_empty();
    joined.whole = joined.read && !joined.pending && !joined.partial && !joined.continues;
    joined
}

/// `rows` with each review of an artifact in place of that artifact's own
/// row, as one list's rows already are: the artifact's row leaves, and the
/// review takes its record when it came without one.
fn reviews_in_place(mut rows: Vec<Arc<Row>>) -> Vec<Arc<Row>> {
    let reviewed: HashSet<String> = rows
        .iter()
        .filter_map(|row| match &row.review.as_ref()?.subject {
            Subject::Artifact { artifact, .. } => Some(artifact.clone()),
            _ => None,
        })
        .collect();
    if reviewed.is_empty() {
        return rows;
    }
    let mut records = HashMap::new();
    rows.retain(|row| {
        let own = row.review.is_none() && reviewed.contains(&row.id);
        if own && let Some(record) = &row.artifact {
            records.insert(row.id.clone(), record.clone());
        }
        !own
    });
    for row in &mut rows {
        let Some(Subject::Artifact { artifact, .. }) = row.review.as_ref().map(|r| &r.subject)
        else {
            continue;
        };
        if row.artifact.is_none()
            && let Some(record) = records.remove(artifact)
        {
            let row = Arc::make_mut(row);
            row.kind = kind_of(&record);
            row.artifact = Some(record);
        }
    }
    rows
}
