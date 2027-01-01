//! Made-up replies with the versions and publisher notes of the dialog mock.

use super::{Package, Said, Value, json, package};

pub(super) const FAILURES: &str = "@cortexkit/flow-github-ci-failures";
const ACTIVITY: &str = "@cortexkit/flow-github-activity";
const FEEDBACK: &str = "@cortexkit/flow-pr-review-feedback";
const BOARD: &str = "@example/flow-board-tidy";
pub(super) const WEEKLY: &str = "@example/flow-weekly-review";

pub(crate) fn packages() -> Vec<Package> {
    vec![
        package(
            "GitHub CI failures",
            FAILURES,
            "3.0.2",
            "3.1.0",
            Said::Wider,
        ),
        package("GitHub activity", ACTIVITY, "5.2.1", "5.3.0", Said::Wider),
        package(
            "Pull request review feedback",
            FEEDBACK,
            "2.0.3",
            "2.1.0",
            Said::Wider,
        ),
        package(
            "Issue tracker",
            "@cortexkit/plugin-issue-tracker",
            "1.6.0",
            "1.7.0",
            Said::PluginActions,
        ),
        package("Board tidy", BOARD, "9.0.2", "9.0.3", Said::Same),
        package("Weekly review", WEEKLY, "1.0.4", "1.0.5", Said::Same),
    ]
}

pub(crate) fn scrolls() -> Vec<Package> {
    let mut list = packages();
    list.extend(super::long());
    list.extend([
        package(
            "Support board reminders",
            "@example/flow-support-reminders",
            "3.0.0",
            "3.1.0",
            Said::Wider,
        ),
        package(
            "Alerts for every active workspace",
            "@example/flow-workspace-alerts",
            "2.9.0",
            "3.0.0",
            Said::Wider,
        ),
        package(
            "Workspace calendar",
            "@example/flow-calendar",
            "1.6.0",
            "1.7.0",
            Said::Wider,
        ),
        package(
            "Milestone review for projects with upcoming releases",
            "@example/flow-milestone-review",
            "7.0.0",
            "7.1.0",
            Said::Wider,
        ),
        package(
            "Third-party issue triage across connected trackers",
            "@example/flow-triage",
            "4.0.0",
            "4.1.0",
            Said::Wider,
        ),
    ]);
    list
}

pub(super) fn add_notes(review: &mut Value) {
    let result = &mut review["result"];
    for package in result["packages"].as_array_mut().into_iter().flatten() {
        let notes: &[&str] = match (package["name"].as_str(), package["version"].as_str()) {
            (Some(FAILURES), Some("3.1.0")) => &[
                "You can now watch for failed GitHub checks without setting an end date.",
                "Existing watches keep their end dates.",
            ],
            (Some(ACTIVITY), Some("5.3.0")) => &[
                "New watches can run until you stop them.",
                "Existing watches keep their end dates.",
            ],
            (Some(FEEDBACK), Some("2.1.0")) => &[
                "New watches can keep sending pull request feedback until you stop them.",
                "Existing watches keep their end dates.",
            ],
            (Some(BOARD), Some("9.0.3")) => &["Finished items leave the board after a day."],
            (Some(WEEKLY), Some("1.0.5")) => &["The summary comes on Monday morning."],
            _ => continue,
        };
        package["changelog"] = json!({"source": "publisher", "earlier_missing": false,
            "entries": [{"version": package["version"], "changes": notes}]});
    }
    for section in result["sections"].as_array_mut().into_iter().flatten() {
        for fact in section["facts"].as_array_mut().into_iter().flatten() {
            let title = match fact["package"].as_str() {
                Some(FAILURES) => "GitHub CI failures",
                Some(ACTIVITY) => "GitHub activity",
                Some(FEEDBACK) => "Pull request review feedback",
                _ => continue,
            };
            fact["flow"]["title"] = json!(title);
            fact["flow"]["update"]["access"]["growth"] =
                json!([{"kind": "template_changed", "item": "template"}]);
        }
    }
}
