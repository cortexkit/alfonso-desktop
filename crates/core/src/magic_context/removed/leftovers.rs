//! The part of Magic Context’s removal review that the Memories page can delete.

use crate::wire::{
    commands::{AppPreviewRequest, Commands, Failure, RunReply},
    projects::removal::{
        review::{GroupId, Owner, Review},
        status::{Outcome, Scope, Status},
    },
};

use super::counted;

pub const SHARED_STAYS: &str = "What this project shares with your other computers stays.";
pub const PROJECT_EXISTS: &str = "This project is back, so nothing was deleted.";
pub const DELETING: &str = "Deleting…";

const SHOWN_GROUPS: [GroupId; 2] = [GroupId::MemoriesLocal, GroupId::Notes];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalReview {
    review: Review,
    groups: Vec<GroupId>,
}

impl LocalReview {
    pub fn from_review(review: Review) -> Option<Self> {
        if review.owner() != Owner::MagicContext {
            return None;
        }
        // Answers, chat summaries and records can be local but don’t appear
        // on this page. Shared memories aren’t part of this computer’s press.
        let groups = review
            .groups()
            .iter()
            .filter(|g| g.scope == Scope::Local && SHOWN_GROUPS.contains(&g.id))
            .map(|g| g.id)
            .collect();
        Some(Self { review, groups })
    }

    pub fn shares(&self) -> bool {
        self.review
            .groups()
            .iter()
            .any(|g| g.scope == Scope::Shared)
    }

    pub fn request(&self, project: &str) -> Option<AppPreviewRequest> {
        (!self.groups.is_empty()).then(|| {
            let groups: Vec<_> = self.groups.iter().map(|g| g.as_str()).collect();
            Commands::project_leftovers_delete(
                project,
                self.review.review_digest(),
                &groups.join(","),
            )
        })
    }

    pub fn computer(&self) -> &str {
        self.review.computer()
    }

    /// Answers about unselected groups can’t complete this deletion. A known
    /// receipt may arrive before the last selected group has an outcome.
    pub fn status(&self, status: Status) -> Progress {
        let Status::Known(groups) = status else {
            return Progress::Waiting;
        };
        let mut kept = 0u64;
        let mut refused = false;
        for id in &self.groups {
            let group = groups
                .iter()
                .find(|g| g.scope == Scope::Local && g.group == id.as_str());
            match group.map(|g| &g.outcome) {
                Some(Outcome::Done { kept_changed, .. }) => {
                    kept = kept.saturating_add(*kept_changed)
                }
                Some(Outcome::Expired | Outcome::Mismatch | Outcome::NotReviewed) => refused = true,
                _ => return Progress::Waiting,
            }
        }
        Progress::Finished { kept, refused }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Waiting,
    Finished { kept: u64, refused: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Applied,
    Follow,
    Declined,
    Exists,
    Expired,
    Refused,
}

pub fn answer(result: Result<&RunReply, &Failure>) -> Answer {
    let code = match result {
        Ok(reply) => Some(reply.outcome.as_str()),
        Err(failure) if failure.outcome_unknown() || matches!(failure, Failure::Invalid(_)) => {
            return Answer::Follow;
        }
        Err(failure) => failure.code(),
    };
    match code {
        Some("applied") => Answer::Applied,
        Some("started") => Answer::Follow,
        Some("approval_declined") => Answer::Declined,
        Some("project_exists") => Answer::Exists,
        Some("review_expired" | "preview_stale") => Answer::Expired,
        _ => Answer::Refused,
    }
}

pub fn kept_words(kept: u64) -> String {
    let count = counted(kept, "item", "items");
    if kept == 1 {
        format!("{count} was kept because it changed after you looked.")
    } else {
        format!("{count} were kept because they changed after you looked.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::projects::removal::{review, status::Group};

    fn sample() -> LocalReview {
        LocalReview::from_review(
            review::decode(
                Owner::MagicContext,
                include_bytes!(
                    "../../../../../fixtures/mc-project-removal-v2/review-sharing-on.json"
                ),
                "0123456789abcdef0123456789abcdef",
            )
            .unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn leftovers_selects_only_local_groups_that_the_page_shows() {
        let review = sample();
        assert!(review.shares());
        let command = review.request("left").unwrap();
        assert_eq!(command.args["groups"], "memories_local,notes");
        assert_eq!(
            command.args["review_digest"],
            "ffb22b32f3953988bed4f31a368c8f4a09741f25c63ac2f8100e43a0932a8bd8"
        );
    }

    #[test]
    fn leftovers_waits_for_every_selected_local_group_and_counts_what_was_kept() {
        let review = sample();
        let done = |group: &str, scope, kept_changed| Group {
            group: group.into(),
            scope,
            outcome: Outcome::Done {
                deleted: 2,
                kept_changed,
                not_sent: None,
                tombstones_sent: None,
            },
        };
        assert_eq!(review.status(Status::NoReceipt), Progress::Waiting);
        let mut groups = vec![
            done("memories_local", Scope::Local, 2),
            done("notes", Scope::Shared, 99),
        ];
        assert_eq!(
            review.status(Status::Known(groups.clone())),
            Progress::Waiting
        );
        groups.push(done("notes", Scope::Local, 1));
        assert_eq!(
            review.status(Status::Known(groups)),
            Progress::Finished {
                kept: 3,
                refused: false
            }
        );
        assert_eq!(
            kept_words(3),
            "3 items were kept because they changed after you looked."
        );
    }
}
