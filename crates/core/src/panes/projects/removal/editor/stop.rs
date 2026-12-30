//! Why a review of a project removal ended before anything was sent, and
//! whether it can be replaced by a fresh review or a registration-only one.

use crate::wire::projects::removal::{Failure, roster};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The computers the review was made for are not a verified, complete
    /// set of the project's members, or the connection or the list of
    /// members changed while the review was open.
    Roster,
    /// A computer the review would name has no readable name.
    Names,
    /// A review the selection was made from is past its expiry.
    Expired,
    /// The registration changed, or the review was opened for something
    /// other than a project's registration.
    Changed,
    /// The review as a whole can't be completed, for example when it is too large.
    Incomplete,
    /// Computers that didn't answer at least one read, in review order.
    Unanswered(Vec<String>),
    /// Computers with a refused or unreadable reply, in review order.
    ServiceRefused(Vec<String>),
    /// A Fonso, one of the person's long-lived agents, still works on the
    /// project. The id is present only when the refusal names exactly one;
    /// a name for it may still be unavailable.
    Blocked {
        name: Option<String>,
        id: Option<String>,
    },
    /// The registry refused to preview the removal, with this code.
    Refused(String),
}

impl Stop {
    /// Only read failures can be left behind without addressing the reason
    /// for the stop. Any new review must start from the current registration.
    pub fn offers_new_review(&self) -> bool {
        matches!(
            self,
            Self::Roster
                | Self::Names
                | Self::Incomplete
                | Self::Unanswered(_)
                | Self::ServiceRefused(_)
        )
    }

    /// The registration's own preview, read before the review opens,
    /// failed on the computer that serves it, named by `computer` if known.
    /// `fonso` is the verified name of the one Fonso that still works on
    /// the project, when the refusal names exactly one and its name is
    /// known.
    pub fn unopened(failure: Failure, computer: Option<&str>, fonso: Option<String>) -> Self {
        match failure {
            Failure::NoAnswer => {
                computer.map_or(Self::Roster, |name| Self::Unanswered(vec![name.into()]))
            }
            Failure::Unreadable => {
                computer.map_or(Self::Roster, |name| Self::ServiceRefused(vec![name.into()]))
            }
            Failure::InUse(ids) => Self::Blocked {
                name: fonso,
                id: match ids.as_slice() {
                    [id] => Some(id.clone()),
                    _ => None,
                },
            },
            Failure::CannotAsk => Self::Refused(crate::wire::projects::PRESENCE_UNAVAILABLE.into()),
            Failure::Refused(code) => Self::Refused(code),
        }
    }

    /// The computers to review couldn't be worked out from what this
    /// computer said of itself and of the project's members.
    pub fn unlisted(problem: roster::Problem) -> Self {
        match problem {
            roster::Problem::NotProject => Self::Changed,
            // More computers than one review can cover is no change of the
            // list; the review of all of them can't be complete.
            roster::Problem::TooMany => Self::Incomplete,
            _ => Self::Roster,
        }
    }

    pub fn text(&self) -> String {
        const KEPT: &str =
            "You can still take the project off your lists. Its records stay on every computer.";
        match self {
            Self::Roster | Self::Names | Self::Incomplete => format!(
                "The computers with records of this project can't be listed right now. {KEPT}"
            ),
            Self::Expired => {
                "This review expired. Close it and review the project again. Nothing was removed."
                    .into()
            }
            Self::Changed => {
                "The project changed. Close this review and check the list again. Nothing was removed."
                    .into()
            }
            Self::Unanswered(computers) => {
                let whose = if computers.len() == 1 { "its" } else { "their" };
                format!("{} didn't answer, so {whose} records of this project can't be reviewed. {KEPT}", names(computers))
            }
            Self::ServiceRefused(computers) => format!(
                "The records on {} can't be reviewed right now. {KEPT}", names(computers)
            ),
            Self::Blocked { name: Some(name), .. } => format!(
                "{name} still works on this project. Move or retire {name} before removing the project. Nothing was removed."
            ),
            // Without one name to give, the registry's own refusal wording
            // stands, which speaks of "a Fonso" without naming it.
            Self::Blocked { name: None, .. } => super::super::problem(&Failure::InUse(Vec::new()), false).into(),
            // Nothing was sent, so the registry's wording for a refusal
            // before sending applies.
            Self::Refused(code) => {
                super::super::problem(&Failure::Refused(code.clone()), false).into()
            }
        }
    }
}

fn names(computers: &[String]) -> String {
    match computers {
        [one] => one.clone(),
        [one, two] => format!("{one} and {two}"),
        [one, two, rest @ ..] => {
            let others = match rest.len() {
                1 => "one other computer".into(),
                count => format!("{count} other computers"),
            };
            format!("{one}, {two} and {others}")
        }
        [] => unreachable!("a named stop has at least one computer"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_service_or_list_stop_offers_a_new_review() {
        let close_only = [
            Stop::unopened(
                Failure::InUse(vec!["one".into()]),
                Some("Desk"),
                Some("Mira".into()),
            ),
            Stop::unopened(Failure::Refused("unexpected".into()), Some("Desk"), None),
            Stop::unlisted(roster::Problem::NotProject),
            Stop::Expired,
        ];
        assert!(close_only.iter().all(|stop| !stop.offers_new_review()));
        let onward = [
            Stop::unopened(Failure::NoAnswer, Some("Desk"), None),
            Stop::unopened(Failure::Unreadable, Some("Desk"), None),
            Stop::unopened(Failure::Unreadable, None, None),
            Stop::unlisted(roster::Problem::NoThisComputer),
            Stop::unlisted(roster::Problem::Stale),
            Stop::unlisted(roster::Problem::NotAMember),
            Stop::unlisted(roster::Problem::UnknownFolderComputer),
            Stop::unlisted(roster::Problem::TooMany),
        ];
        assert!(onward.iter().all(Stop::offers_new_review));
        assert_eq!(
            Stop::unopened(Failure::NoAnswer, Some("Desk"), None),
            Stop::Unanswered(vec!["Desk".into()])
        );
        assert_eq!(
            Stop::unopened(Failure::Unreadable, Some("Desk"), None),
            Stop::ServiceRefused(vec!["Desk".into()])
        );
    }

    #[test]
    fn removal_refusal_keeps_only_a_single_blocking_identity() {
        assert_eq!(
            Stop::unopened(
                Failure::InUse(vec!["first".into()]),
                None,
                Some("Mira".into())
            ),
            Stop::Blocked {
                name: Some("Mira".into()),
                id: Some("first".into())
            },
        );
        assert_eq!(
            Stop::unopened(
                Failure::InUse(vec!["first".into(), "second".into()]),
                None,
                None
            ),
            Stop::Blocked {
                name: None,
                id: None
            },
        );
    }

    #[test]
    fn names_for_longer_lists_keep_the_first_two_and_count_the_rest() {
        let computers = ["vm-scratch", "Studio", "Laptop", "Office"].map(str::to_owned);
        assert_eq!(
            names(&computers[..3]),
            "vm-scratch, Studio and one other computer"
        );
        assert_eq!(
            names(&computers),
            "vm-scratch, Studio and 2 other computers"
        );
    }
}
