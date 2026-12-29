//! Each set of figures carries its own list of computers. Another chart,
//! or even the same chart for the period before, can have a different list.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};

use crate::computer_labels::Machines;
use crate::phrases::and_list;
use crate::wire::analytics::{
    computers::{Coverage, Reason, Status},
    credit_history::Warning,
};

use super::range::{month_name, month_words};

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

pub fn credit_line<D>(coverage: &Coverage<D>) -> Option<Line> {
    credit_warning(coverage.credit_warnings()?)
}

fn credit_warning(warnings: &[Warning]) -> Option<Line> {
    let keys = warnings.iter().map(|warning| warning.keys.get()).max()?;
    let months = if warnings.len() > 3 {
        format!("{} months", warnings.len())
    } else {
        let mut dates = warnings
            .iter()
            .map(|w| NaiveDate::parse_from_str(&format!("{}-01", w.month), "%Y-%m-%d").ok())
            .collect::<Option<Vec<_>>>()?;
        dates.sort_unstable();
        let same_year = dates.first()?.year() == dates.last()?.year();
        and_list(
            &dates
                .iter()
                .enumerate()
                .map(|(i, &date)| {
                    if same_year && i + 1 < dates.len() {
                        month_name(date).to_string()
                    } else {
                        month_words(date)
                    }
                })
                .collect::<Vec<_>>(),
        )
    };
    let noun = if keys == 1 { "key" } else { "keys" };
    Some(Line {
        words: format!(
            "The monthly credit for {months} isn’t taken off, because your computers have different settings for {keys} {noun}."
        ),
        warning: true,
    })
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
    fn shared_credit_words_use_calendar_months_and_the_largest_key_count() {
        fn check(rows: &[(&str, u64)], expected: &str) {
            let warnings: Vec<_> = rows
                .iter()
                .map(|&(month, keys)| Warning {
                    month: month.into(),
                    keys: keys.try_into().unwrap(),
                })
                .collect();
            assert_eq!(
                credit_warning(&warnings),
                Some(Line {
                    words: format!("The monthly credit for {expected}."),
                    warning: true,
                })
            );
        }

        check(
            &[("2025-01", 1)],
            "January 2025 isn’t taken off, because your computers have different settings for 1 key",
        );
        check(
            &[("2025-01", 2)],
            "January 2025 isn’t taken off, because your computers have different settings for 2 keys",
        );
        check(
            &[("2025-02", 2), ("2025-01", 1)],
            "January and February 2025 isn’t taken off, because your computers have different settings for 2 keys",
        );
        check(
            &[("2025-01", 2), ("2024-12", 1)],
            "December 2024 and January 2025 isn’t taken off, because your computers have different settings for 2 keys",
        );
        check(
            &[("2025-01", 1), ("2025-02", 1), ("2025-03", 1)],
            &format!(
                "{} isn’t taken off, because your computers have different settings for 1 key",
                and_list(&["January", "February", "March 2025"])
            ),
        );
        check(
            &[
                ("2025-01", 2),
                ("2025-02", 4),
                ("2025-03", 3),
                ("2025-04", 2),
                ("2025-05", 1),
            ],
            "5 months isn’t taken off, because your computers have different settings for 4 keys",
        );
        assert_eq!(credit_warning(&[]), None);
        assert_eq!(credit_line(&read(json!([included(HERE, None)]))), None);
    }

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
