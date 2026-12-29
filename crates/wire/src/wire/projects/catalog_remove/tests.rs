use super::super::catalog_uses::tests::{Served, body, served};
use super::super::catalog_uses::{Detach, UserKind};
use super::*;

fn samples() -> Vec<Served> {
    let mut all = served(fixture!("catalog-remove-v1/fleet.json"));
    all.extend(
        served(fixture!("catalog-remove-v1/project-resets.json"))
            .into_iter()
            // Installing a memory pack isn't sent from the Catalog's side.
            .filter(|sample| sample.request["method"] != "catalog.install_target_set"),
    );
    all
}

#[test]
fn a_missing_hub_reply_does_not_prove_the_plugin_is_still_installed() {
    let preview = preview_reply(Err(CallError::Module(
        serde_json::from_value(json!({"code":"hub_unavailable", "message":"offline"})).unwrap(),
    )));
    assert_eq!(
        preview,
        PlanAnswer::Refused(
            "The main computer can’t be reached. Check that it’s online, then open Remove again."
        )
    );
    for code in ["hub_unavailable", "hub_write_unsettled"] {
        let answer = remove_reply(Err(CallError::Module(
            serde_json::from_value(json!({
                "code":code, "message":"offline", "detail":{"class":"transient"}
            }))
            .unwrap(),
        )));
        assert_eq!(answer, RemoveAnswer::Unconfirmed);
    }
}

#[test]
fn removal_distinguishes_no_way_to_ask_from_an_unanswered_check() {
    for (reason, cannot_ask) in [
        ("setup_required", true),
        ("timeout", false),
        ("queue_wait", false),
        ("queue_full", false),
        ("declined", false),
        ("person", false),
    ] {
        let answer = remove_reply(Err(CallError::Module(
            serde_json::from_value(json!({
                "code": "operator_presence_unavailable",
                "message": "Verification unavailable",
                "detail": {"reason": reason}
            }))
            .unwrap(),
        )));
        assert_eq!(
            matches!(answer, RemoveAnswer::CannotAsk(_)),
            cannot_ask,
            "{reason}"
        );
    }
}

/// Every removal sample's request is the one the app builds, and its reply
/// reads as the answer its case names.
#[test]
fn every_removal_sample_decodes() {
    let all = samples();
    assert_eq!(all.len(), 11);
    for sample in all {
        let params = &sample.request["params"];
        let package = params["package"].as_str().unwrap();
        let case = sample.case.as_str();
        match sample.request["method"].as_str().unwrap() {
            "catalog.remove_from_all_preview" => {
                let built = preview(package);
                assert_eq!(built.op(), Op::CatalogRemovePreview);
                assert_eq!(body(&built), sample.request, "{case}");
                let answer = preview_reply(sample.result);
                match case {
                    "preview" => {
                        let PlanAnswer::Plan(plan) = answer else {
                            panic!("{case}: {answer:?}");
                        };
                        assert!(plan.uses.is_empty());
                        assert_eq!(plan.leaving[0].name, "@example/fleet-persona");
                    }
                    "preview_detach" => {
                        let PlanAnswer::Plan(plan) = answer else {
                            panic!("{case}: {answer:?}");
                        };
                        assert_eq!(
                            plan.digest,
                            "f5e0aeac263bcc6e61016c7c505956c628b9c3c766763faa4aa490d6672d046b"
                        );
                        assert_eq!(plan.uses.len(), 1);
                        assert_eq!(plan.uses[0].user.kind, UserKind::Agent);
                        assert_eq!(plan.uses[0].detach, Detach::Auto);
                    }
                    "preview_default_reset" => {
                        let PlanAnswer::Plan(plan) = answer else {
                            panic!("{case}: {answer:?}");
                        };
                        let projects: Vec<&str> =
                            plan.uses.iter().map(|one| one.user.id.as_str()).collect();
                        assert_eq!(projects, ["a-project", "served-project"]);
                        assert!(plan.project_resets.iter().all(|reset| {
                            reset.package.as_deref() == Some("@cortexkit/memory-swe")
                                && reset.version.as_deref() == Some("1.0.0")
                        }));
                    }
                    "preview_null_reset" => {
                        let PlanAnswer::Plan(plan) = answer else {
                            panic!("{case}: {answer:?}");
                        };
                        assert_eq!(plan.leaving.len(), 2);
                        assert!(
                            plan.project_resets.iter().all(|reset| {
                                reset.package.is_none() && reset.version.is_none()
                            })
                        );
                    }
                    // A pack a kind of project uses as its default can't be
                    // removed, and the refusal names the kind.
                    "refusing_uses_only" => {
                        let PlanAnswer::Blocked(users) = answer else {
                            panic!("{case}: {answer:?}");
                        };
                        assert_eq!(users.len(), 1);
                        assert_eq!(users[0].user.kind, UserKind::Kind);
                        assert_eq!(users[0].user.id, "@cortexkit/domain-software");
                        assert_eq!(users[0].detach, Detach::Refuse);
                    }
                    other => panic!("a preview case these tests don't know: {other}"),
                }
            }
            "catalog.remove_from_all" => {
                let built = remove(
                    package,
                    params["plan_digest"].as_str().unwrap(),
                    params["request_key"].as_str().unwrap(),
                );
                assert_eq!(built.op(), Op::CatalogRemoveFromAll);
                assert_eq!(body(&built), sample.request, "{case}");
                let answer = remove_reply(sample.result);
                match case {
                    "removed" | "remove_with_default_reset" | "remove_with_null_reset" => {
                        assert_eq!(answer, RemoveAnswer::Removed, "{case}");
                    }
                    "stale_confirmation" | "kind_row_makes_approval_stale" => {
                        assert_eq!(answer, RemoveAnswer::Stale, "{case}");
                    }
                    "step_1_peer" => {
                        let RemoveAnswer::Refused(words) = answer else {
                            panic!("{case}: {answer:?}");
                        };
                        assert!(words.contains("older CortexKit"), "{words}");
                    }
                    other => panic!("a removal case these tests don't know: {other}"),
                }
            }
            other => panic!("{case}: a method these tests don't know: {other}"),
        }
    }
}
