//! Each set of figures carries its own list of computers. Another chart,
//! or even the same chart for the period before, can have a different list.

use std::collections::BTreeMap;

use crate::computer_labels::Machines;
use crate::phrases::and_list;
use crate::wire::analytics::computers::{Coverage, Reason, Status};

pub const LIST_FAILED: &str = "Couldn’t read the list of computers.";
/// Said over this computer's figures when they stand in for everyone's.
const ONLY_THIS: &str = "Only this computer: the list of your computers couldn’t be read.";

/// Whether a read of every computer failed because they couldn't be listed.
/// This computer's own figures can still be read then.
pub(super) fn unlisted(failure: &crate::wire::analytics::Failure) -> bool {
    matches!(
        failure,
        crate::wire::analytics::Failure::Refused { code, .. } if code == "fleet_unavailable"
    )
}

/// The line over this computer's figures when all were asked for.
pub fn only_this() -> Line {
    Line {
        words: ONLY_THIS.into(),
        warning: true,
    }
}

/// [`unlisted`] for the reads of runs, which have refusals of their own.
pub(super) fn runs_unlisted(reason: &crate::wire::runs::v2::Failure) -> bool {
    use crate::wire::runs::v2::{Failure, Refusal};
    matches!(
        reason,
        Failure::Refused { code: Refusal::Other(code), .. } if code == "fleet_unavailable"
    )
}

pub fn runs_failure(
    reason: &crate::wire::runs::v2::Failure,
    fallback: &'static str,
) -> &'static str {
    if runs_unlisted(reason) {
        LIST_FAILED
    } else {
        fallback
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Line {
    pub words: String,
    pub warning: bool,
}

/// What each computer of this reply is called, by its machine id. The name the
/// reply gives counts only for one Connected Devices doesn't know. Never look
/// up a row's owner by the order of the computers.
pub fn names<D>(coverage: &Coverage<D>, computers: &Machines<'_>) -> BTreeMap<String, String> {
    let ids = || coverage.entries().iter().map(|e| e.computer.as_str());
    let sent = coverage.entries().iter().map(|e| e.name.as_deref());
    let called = computers.list(ids().zip(sent));
    let here = coverage.responder().computer.as_str();
    ids()
        .map(|id| {
            let label = match called.get(id) {
                Some(called) => called.label().to_owned(),
                None if id == here => "This computer".into(),
                None => computers.unnamed(id, ids()),
            };
            (id.to_owned(), label)
        })
        .collect()
}

pub fn line<D>(coverage: &Coverage<D>, computers: &Machines<'_>) -> Option<Line> {
    if coverage.entries().len() == 1 {
        return None;
    }
    let names = names(coverage, computers);
    let warning = coverage.partial();
    let words = if warning {
        let reasons = coverage
            .entries()
            .iter()
            .filter_map(|entry| {
                let Status::Excluded { reason, .. } = &entry.status else {
                    return None;
                };
                let name = &names[&entry.computer];
                Some(match reason {
                    Reason::Offline => format!("{name} is offline."),
                    Reason::NotShared => format!("{name} isn’t sharing spending figures."),
                    Reason::Busy => format!("{name} is busy."),
                    Reason::Timeout => format!("{name} didn’t answer in time."),
                    Reason::OlderBuild => format!("{name} needs an update."),
                    Reason::Error | Reason::Other(_) => {
                        format!("{name}’s figures couldn’t be read.")
                    }
                })
            })
            .collect::<Vec<_>>();
        format!("Not included: {}", reasons.join(" "))
    } else {
        let included: Vec<&str> = coverage
            .entries()
            .iter()
            .map(|entry| names[&entry.computer].as_str())
            .collect();
        format!("Includes {}.", and_list(&included))
    };
    Some(Line { words, warning })
}

/// Compare contributors, not labels, timestamps or the reason another
/// computer is missing. The first entry is always the responding computer
/// and all the remaining entries are in machine id order.
pub(super) fn same_contributors<D>(now: &Coverage<D>, before: &Coverage<D>) -> bool {
    fn included<D>(report: &Coverage<D>) -> impl Iterator<Item = &str> {
        report
            .entries()
            .iter()
            .filter(|e| e.included())
            .map(|e| e.computer.as_str())
    }
    included(now).eq(included(before))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::analytics::computers::Computers;
    use serde_json::{Value, json};

    fn included(id: &str, name: Option<&str>) -> Value {
        json!({"computer": id, "name": name, "included": true})
    }

    fn read(entries: Value) -> Coverage<()> {
        Coverage::decode_quota(Computers::All, Some(entries))
            .unwrap()
            .unwrap()
    }

    const HERE: &str = "00000000000000000000000000000001";
    const A: &str = "aaaaaaaa100000000000000000000001";
    const B: &str = "aaaaaaaa200000000000000000000002";

    #[test]
    fn one_computer_needs_no_line_and_two_real_names_are_shown_in_report_order() {
        assert_eq!(
            line(&read(json!([included(HERE, None)])), &Machines::default()),
            None
        );
        let both = read(json!([
            included(B, Some("Studio")),
            included(A, Some("Workshop"))
        ]));
        assert_eq!(
            line(&both, &Machines::default()),
            Some(Line {
                words: "Includes Studio and Workshop.".into(),
                warning: false
            })
        );
        let ambiguous = read(json!([
            included(HERE, Some(" Studio ")),
            included(A, Some("studio")),
            included(B, None)
        ]));
        let labels = names(&ambiguous, &Machines::default());
        assert_eq!(labels[HERE], "Studio · 00000000");
        assert_eq!(labels[A], "studio · aaaaaaaa1");
        assert_eq!(labels[B], "Another computer · aaaaaaaa2");
    }

    #[test]
    fn every_omission_is_explained_and_no_unknown_reason_is_printed() {
        for (reason, words) in [
            ("offline", "Shed is offline."),
            ("not_shared", "Shed isn’t sharing spending figures."),
            ("timeout", "Shed didn’t answer in time."),
            ("older_build", "Shed needs an update."),
            ("error", "Shed’s figures couldn’t be read."),
            ("unknown-code", "Shed’s figures couldn’t be read."),
        ] {
            let report = read(json!([
                included(HERE,None),
                {"computer": A,"name":"Shed","included":false,"reason":reason},
                {"computer": B,"name":"Workshop","included":false,"reason":"busy"}
            ]));
            assert_eq!(names(&report, &Machines::default())[HERE], "This computer");
            assert_eq!(
                line(&report, &Machines::default()),
                Some(Line {
                    words: format!("Not included: {words} Workshop is busy."),
                    warning: true
                })
            );
        }
    }

    #[test]
    fn a_rename_is_not_a_new_contributor_but_a_namesake_is() {
        let pair = |id, name| read(json!([included(HERE, None), included(id, Some(name))]));
        let now = pair(A, "Workshop");
        assert!(same_contributors(&now, &pair(A, "Old name")));
        assert!(!same_contributors(&now, &pair(B, "Workshop")));
        let missing = read(
            json!([included(HERE,None),{"computer": A,"name":"Workshop","included":false,"reason":"offline"}]),
        );
        assert!(!same_contributors(&now, &missing));
        assert!(same_contributors(
            &missing,
            &read(json!([included(HERE, None)]))
        ));
    }
}
