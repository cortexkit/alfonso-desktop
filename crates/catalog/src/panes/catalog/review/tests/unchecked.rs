//! What a review the service couldn't check in full says under "Some
//! packages couldn't be checked.": one line for each package it names, in
//! its order, in the recorded reviews of `incomplete.json` and `states.json`
//! and in copies of them with the list changed.

use super::*;
use crate::wire::projects::review::apply_reply;

/// The lines under the warning that some packages couldn't be checked, as
/// the dialog shows them; none when the warning has no lines or isn't shown.
fn unchecked_lines(reviewed: &Reviewed) -> Option<Vec<String>> {
    let noun = Noun::of_review(&reviewed.review().subject.kind);
    present::blocks(reviewed, reviewed.opening().operation, noun)
        .into_iter()
        .find_map(|block| match block {
            present::Block::Callout(callout) if callout.label == NOT_CHECKED => Some(callout.body),
            _ => None,
        })
        .map(|body| {
            body.map(|body| body.split('\n').map(str::to_owned).collect())
                .unwrap_or_default()
        })
}

#[test]
fn each_recorded_incomplete_review_names_what_couldnt_be_checked() {
    let cases: [(&str, &str, &[&str]); 4] = [
        (
            "incomplete.json",
            "prepare-capability-missing",
            &[
                "Automations on this computer is too old to check @example/flow-cron 1.0.0. \
               Update Automations, then review again.",
            ],
        ),
        (
            "incomplete.json",
            "prepare-consumer-unavailable",
            &[
                "Automations didn\u{2019}t answer about @example/flow-board-tidy 1.0.0. \
               Review again in a moment.",
            ],
        ),
        // The daemon's list of modules couldn't be read: no module is to
        // blame, and the lines keep the service's order.
        (
            "incomplete.json",
            "prepare-catalog-unavailable",
            &[
                "@example/flow-board-tidy 1.0.0 couldn\u{2019}t be checked on this computer.",
                "@example/flow-remind-at 1.0.0 couldn\u{2019}t be checked on this computer.",
                "@example/persona-cto 1.0.0 couldn\u{2019}t be checked on this computer.",
            ],
        ),
        (
            "states.json",
            "prepare-without-flow-consumer",
            &["No module on this computer can run @example/flow-board-tidy 1.0.0."],
        ),
    ];
    for (name, case, lines) in cases {
        let reviewed = reviewed(name, case);
        assert!(blocked(&reviewed, &Blocker::Incomplete), "{case}");
        assert_eq!(applies(&reviewed), 0, "{case}");
        assert_eq!(
            unchecked_lines(&reviewed),
            Some(lines.iter().map(|line| (*line).to_owned()).collect()),
            "{case}"
        );
    }
}

#[test]
fn every_code_has_its_line_and_an_unknown_one_a_general_line() {
    let entry = |code: &str, module: Option<&str>| {
        let mut entry = json!({"code": code, "package": "@example/flow-cron", "version": "1.0.0"});
        if let Some(module) = module {
            entry["module_id"] = json!(module);
        }
        entry
    };
    let reviewed = changed("incomplete.json", "prepare-capability-missing", |review| {
        review["incomplete"] = json!([
            entry("module_off", Some("basal")),
            entry("dependent_skipped", Some("basal")),
            entry("role_not_provided", None),
            entry("something_new", Some("basal")),
            entry("module_off", None),
        ]);
    });
    assert_eq!(
        unchecked_lines(&reviewed).unwrap(),
        [
            "Automations is turned off on this computer, so @example/flow-cron 1.0.0 \
             couldn\u{2019}t be checked.",
            "@example/flow-cron 1.0.0 wasn\u{2019}t checked because a package it needs \
             couldn\u{2019}t be.",
            "No module on this computer provides what @example/flow-cron 1.0.0 needs.",
            "@example/flow-cron 1.0.0 couldn\u{2019}t be checked.",
            "@example/flow-cron 1.0.0 couldn\u{2019}t be checked on this computer.",
        ]
    );
}

#[test]
fn more_than_five_are_counted_and_a_titled_release_goes_by_its_title() {
    let reviewed = changed("incomplete.json", "prepare-capability-missing", |review| {
        review["incomplete"] = json!((0..7)
            .map(|at| json!({"code": "no_consumer", "package": "@example/flow-cron", "version": format!("1.0.{at}")}))
            .collect::<Vec<_>>());
    });
    assert_eq!(
        unchecked_lines(&reviewed).unwrap(),
        [
            "No module on this computer can run @example/flow-cron 1.0.0.",
            "No module on this computer can run @example/flow-cron 1.0.1.",
            "No module on this computer can run @example/flow-cron 1.0.2.",
            "No module on this computer can run @example/flow-cron 1.0.3.",
            "No module on this computer can run @example/flow-cron 1.0.4.",
            "and 2 more",
        ]
    );
    // The title belongs to the reviewed release only: the version the
    // subject is, not another version of the same package, nor its flow.
    let titled = changed("incomplete.json", "prepare-capability-missing", |review| {
        review["subject"]["title"] = json!("Cron Persona");
        review["incomplete"] = json!([
            {"code": "no_consumer", "package": "@example/flow-cron", "version": "1.0.0"},
            {"code": "no_consumer", "package": "@example/persona-cron", "version": "1.0.0"},
            {"code": "no_consumer", "package": "@example/persona-cron", "version": "0.9.0"},
        ]);
    });
    assert_eq!(
        unchecked_lines(&titled).unwrap(),
        [
            "No module on this computer can run @example/flow-cron 1.0.0.",
            "No module on this computer can run Cron Persona 1.0.0.",
            "No module on this computer can run @example/persona-cron 0.9.0.",
        ]
    );
}

#[test]
fn a_complete_review_or_one_naming_nothing_shows_no_lines() {
    // A complete review has no warning at all.
    assert_eq!(
        unchecked_lines(&reviewed("plain-skill.json", "phone-prepare-skill")),
        None
    );
    // An incomplete review from a service that names nothing keeps the
    // warning alone.
    let bare = changed(
        "incomplete.json",
        "prepare-consumer-unavailable",
        |review| {
            review.as_object_mut().unwrap().remove("incomplete");
        },
    );
    assert_eq!(unchecked_lines(&bare), Some(vec![]));
}

#[test]
fn the_refusal_of_an_incomplete_approval_names_the_same_lines() {
    let reviewed = reviewed("incomplete.json", "prepare-capability-missing");
    let refusal = match apply_reply(result("incomplete.json", "apply-capability-missing")) {
        Reply::Refused(refusal) => refusal,
        other => panic!("not a refusal: {other:?}"),
    };
    let wire::Refusal::ReviewIncomplete(entries) = refusal else {
        panic!("not an incomplete refusal: {refusal:?}");
    };
    assert_eq!(
        words::unchecked(&entries, Some(&reviewed.review().subject)),
        unchecked_lines(&reviewed).unwrap()
    );
}
