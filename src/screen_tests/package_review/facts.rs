//! What a review says of its packages, from the recorded replies drawn by
//! the production dialog: an outside publisher's dependency is named with
//! its scope, exact package and version, with the warning drawn for it,
//! and can still be approved; every package the change brings is shown and
//! counted truly; and a review with a fact missing, a section for a package
//! it doesn't list, a script it doesn't declare, or access changes no
//! recording shows can't be approved, and says why.

use alfonso_core::panes::catalog::review::{ACCESS_UNCHECKED, MISMATCH, NOT_CHECKED, NOT_OURS};
use alfonso_core::wire::Op;
use serde_json::{Value, json};

use super::*;
use crate::panes::catalog::review::INSTALL;
use crate::panes::catalog::review_scenes::{self as scenes, Look};

const OUTSIDE: &str = include_str!("../../../fixtures/catalog-review-v2/outside-publisher.json");
const STATES: &str = include_str!("../../../fixtures/catalog-review-v2/states.json");

/// A CortexKit skill that depends on a skill published by `@example`: the
/// dependency is named with its publisher's scope and its exact version,
/// beside the warning that CortexKit didn't publish it, and the review can
/// be approved, once.
#[test]
fn an_outside_publishers_dependency_is_named_warned_of_and_approvable() {
    for size in WIDTHS {
        let mut rt = showing(size, |s| scenes::reading(s, OUTSIDE, "prepare"));
        assert!(in_dialog(&rt, NOT_OURS), "{size:?}: {:?}", lines(&rt));
        assert!(dialog_says(&rt, "@example/hello-skill"), "{size:?}");
        assert!(dialog_says(&rt, "1.0.0"), "{size:?}");
        assert!(
            dialog_says(&rt, "@example/hello-skill 1.0.0 is published by @example."),
            "{size:?}: the warning doesn't name the package and its scope: {:?}",
            lines(&rt)
        );
        assert!(
            ready(&rt),
            "{size:?}: a dependency fully accounted for is held"
        );
        let service = Service::default();
        service.queue(
            Op::CatalogReviewApply,
            recorded(scenes::SKILL, "phone-apply"),
        );
        service.install(&mut rt);
        press(&mut rt, INSTALL);
        until(&mut rt, "the approval went out", |_| service.applies() == 1);
        assert_eq!(
            service.sent(Op::CatalogReviewApply)[0]["review_id"],
            "<review-1>",
            "{size:?}"
        );
    }
}

/// Every package a change brings is drawn: the persona's two flows, counted
/// in the caption over them; the skill alone, with what the change does to
/// it; and an update's users, with the true total where the list is cut
/// short.
#[test]
fn every_package_a_change_brings_is_shown_and_counted_truly() {
    for size in WIDTHS {
        let rt = showing(size, |s| scenes::recorded(s, Look::Persona));
        let words = lines(&rt);
        assert!(
            words
                .iter()
                .any(|line| line.eq_ignore_ascii_case("2 automations from this persona")),
            "{size:?}: {words:?}"
        );
        for flow in ["Flow board-tidy", "Flow remind-at"] {
            assert!(in_dialog(&rt, flow), "{size:?}: {flow} isn't shown");
        }
        let rt = showing(size, |s| scenes::recorded(s, Look::Skill));
        assert!(in_dialog(&rt, "This skill only"), "{size:?}");
        assert!(in_dialog(&rt, "Will install"), "{size:?}");
        let rt = showing(size, |s| scenes::recorded(s, Look::UpdateClipped));
        assert!(
            lines(&rt).iter().any(|line| line == "1 more"),
            "{size:?}: the cut list hides its total: {:?}",
            lines(&rt)
        );
    }
}

/// The recorded persona review, changed by `edit`.
fn edited(size: (f32, f32), edit: fn(&mut Value)) -> Runtime<App> {
    showing(size, move |s| {
        scenes::reading_edited(s, scenes::CTO, "prepare-cto", edit)
    })
}

/// The persona review's section of flows.
fn flows(review: &mut Value) -> &mut Vec<Value> {
    review["result"]["sections"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|section| section["module_id"] == "basal")
        .unwrap()["facts"]
        .as_array_mut()
        .unwrap()
}

/// The persona review without the facts of its flow `flow-remind-at`.
fn without_a_flows_facts(review: &mut Value) {
    flows(review).retain(|fact| fact["package"] != "@example/flow-remind-at");
}

/// The persona review with a flow's section given for a package it doesn't
/// list.
fn with_an_unlisted_package(review: &mut Value) {
    let mut extra = flows(review)[0].clone();
    extra["package"] = json!("@example/flow-unlisted");
    flows(review).push(extra);
}

/// The persona review without the declaration of its second script.
fn without_a_script(review: &mut Value) {
    review["result"]["sources"]
        .as_array_mut()
        .unwrap()
        .retain(|source| source["source_ref"] != "<source-2>");
}

/// A review that can't account for every package is never approvable, and
/// says why: an incomplete review, a flow's facts removed, a section for a
/// package the review doesn't list, a script the review doesn't declare,
/// and an update whose access changes take a shape no recording shows.
#[test]
fn a_review_missing_a_fact_is_held_and_says_why() {
    type Edit = fn(&mut Value);
    let cases: [(&str, Edit, &str); 3] = [
        ("a flow's facts removed", without_a_flows_facts, NOT_CHECKED),
        (
            "a section for an unlisted package",
            with_an_unlisted_package,
            NOT_CHECKED,
        ),
        ("an undeclared script", without_a_script, MISMATCH),
    ];
    for size in WIDTHS {
        let rt = showing(size, |s| scenes::recorded(s, Look::Persona));
        assert!(ready(&rt), "{size:?}: the review as recorded is held");
        for (case, edit, says) in cases {
            let rt = edited(size, edit);
            assert!(!ready(&rt), "{size:?}: {case} can be approved");
            assert!(
                dialog_says(&rt, says),
                "{size:?}: {case} doesn't say {says:?}: {:?}",
                lines(&rt)
            );
        }
        let rt = showing(size, |s| {
            scenes::reading(s, STATES, "prepare-without-flow-consumer")
        });
        assert!(
            !ready(&rt),
            "{size:?}: an incomplete review can be approved"
        );
        assert!(dialog_says(&rt, NOT_CHECKED), "{size:?}: {:?}", lines(&rt));
        let rt = showing(size, |s| {
            scenes::reading_edited(s, scenes::IN_USE, "app-prepare-two-users", |review| {
                let fact = &mut review["result"]["sections"][0]["facts"][0]["flow"]["update"];
                fact["access"] = json!({"wider":false,"growth":[],"clears_values":false});
                fact["rows"] = json!([{"can_change": {"before": [], "after": ["Releases room"]}}]);
            })
        });
        assert!(
            !ready(&rt),
            "{size:?}: unchecked access changes can be approved"
        );
        assert!(
            dialog_says(&rt, ACCESS_UNCHECKED),
            "{size:?}: {:?}",
            lines(&rt)
        );
        assert!(
            !lines(&rt)
                .iter()
                .any(|line| line.to_lowercase().contains("unchanged")),
            "{size:?}: unchecked access is called unchanged"
        );
    }
}

/// The new access of a flow is named over the review with an empty box. Update
/// works with its tick alone, and stops when the tick is taken back.
#[test]
fn new_access_is_allowed_by_its_tick_alone() {
    let allow = crate::panes::catalog::review::allow_key(scenes::MORE_ACCESS_FLOW);
    for size in WIDTHS {
        let mut rt = showing(size, |s| scenes::more_access(s, false));
        assert!(!ready(&rt), "{size:?}");
        assert!(
            dialog_says(
                &rt,
                "Can use a new operation of Service Connections: github read"
            ),
            "{size:?}: {:?}",
            lines(&rt)
        );
        assert_eq!(control(&rt, &allow).unwrap().role, "checkbox");
        press(&mut rt, &allow);
        assert!(ready(&rt), "{size:?}");
        press(&mut rt, &allow);
        assert!(!ready(&rt), "{size:?}");
    }
}

#[test]
fn flow_updates_require_a_complete_permission_and_saved_data_check() {
    for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        for state in ["missing", "verified", "wider", "reset"] {
            let rt = showing(size, move |s| {
                scenes::reading_edited(s, scenes::IN_USE, "app-prepare-two-users", |reply| {
                    let update = &mut reply["result"]["sections"][0]["facts"][0]["flow"]["update"];
                    if state == "missing" {
                        update.as_object_mut().unwrap().remove("access");
                    } else {
                        let wider = state == "wider";
                        let growth = if wider {
                            json!([{"kind":"future_kind","item":"example"}])
                        } else {
                            json!([])
                        };
                        update["access"] =
                            json!({"wider":wider,"growth":growth,"clears_values":state=="reset"});
                    }
                });
            });
            assert_eq!(ready(&rt), state == "verified", "{size:?} {state}");
            let message = match state {
                "missing" => ACCESS_UNCHECKED,
                "verified" => "No additional access.",
                "wider" => {
                    "Update is unavailable because an automation needs access that Alfonso can\u{2019}t describe."
                }
                "reset" => "Update is unavailable because an automation would erase saved data.",
                _ => unreachable!(),
            };
            assert!(
                dialog_says(&rt, message),
                "{size:?} {state}: {:?}",
                lines(&rt)
            );
            assert_eq!(
                dialog_says(&rt, "No additional access."),
                matches!(state, "verified" | "reset")
            );
        }
    }
}
