//! What a review the service couldn't check in full draws: under "Some
//! packages couldn't be checked.", one line for each package the service
//! names, in its order, both over a review and in place of an approval the
//! service refused for it. A complete review draws none of it.

use alfonso_core::panes::catalog::review::NOT_CHECKED;
use alfonso_core::wire::Op;

use super::*;
use crate::panes::catalog::review::INSTALL;
use crate::panes::catalog::review_scenes::{self as scenes, INCOMPLETE, Look};

const STATES: &str = include_str!("../../../fixtures/catalog-review-v2/states.json");

/// Whether the dialog draws the warning that some packages couldn't be
/// checked with exactly `named` under it, one to a line.
fn names_unchecked(rt: &Runtime<App>, named: &[&str]) -> bool {
    in_dialog(rt, NOT_CHECKED) && in_dialog(rt, &named.join("\n"))
}

#[test]
fn each_recorded_incomplete_review_draws_what_couldnt_be_checked() {
    let cases: [(&str, &str, &[&str]); 4] = [
        (
            INCOMPLETE,
            "prepare-capability-missing",
            &[
                "Automations on this computer is too old to check @example/flow-cron 1.0.0. \
               Update Automations, then review again.",
            ],
        ),
        (
            INCOMPLETE,
            "prepare-consumer-unavailable",
            &[
                "Automations didn\u{2019}t answer about @example/flow-board-tidy 1.0.0. \
               Review again in a moment.",
            ],
        ),
        (
            INCOMPLETE,
            "prepare-catalog-unavailable",
            &[
                "@example/flow-board-tidy 1.0.0 couldn\u{2019}t be checked on this computer.",
                "@example/flow-remind-at 1.0.0 couldn\u{2019}t be checked on this computer.",
                "@example/persona-cto 1.0.0 couldn\u{2019}t be checked on this computer.",
            ],
        ),
        (
            STATES,
            "prepare-without-flow-consumer",
            &["No module on this computer can run @example/flow-board-tidy 1.0.0."],
        ),
    ];
    for size in WIDTHS {
        for (file, case, named) in cases {
            let rt = showing(size, move |s| scenes::reading(s, file, case));
            assert!(!ready(&rt), "{size:?}: {case} can be approved");
            assert!(
                names_unchecked(&rt, named),
                "{size:?}: {case}: {:?}",
                lines(&rt)
            );
        }
        // A complete review has no such warning.
        let rt = showing(size, |s| scenes::recorded(s, Look::Skill));
        assert!(!dialog_says(&rt, NOT_CHECKED), "{size:?}: {:?}", lines(&rt));
    }
}

#[test]
fn an_approval_refused_as_incomplete_draws_what_couldnt_be_checked() {
    for size in WIDTHS {
        let mut rt = showing(size, |s| scenes::recorded(s, Look::Skill));
        assert!(ready(&rt), "{size:?}: the recorded skill is held");
        let service = Service::default();
        service.queue(Op::CatalogReviewApply, recorded(STATES, "apply-incomplete"));
        service.install(&mut rt);
        press(&mut rt, INSTALL);
        until(&mut rt, "the refusal names the package", |rt| {
            names_unchecked(
                rt,
                &["No module on this computer can run @example/flow-board-tidy 1.0.0."],
            )
        });
        assert_eq!(service.applies(), 1, "{size:?}");
        assert!(
            control(&rt, crate::panes::catalog::review::ACT).is_some(),
            "{size:?}: Review again isn't drawn: {:?}",
            lines(&rt)
        );
    }
}
