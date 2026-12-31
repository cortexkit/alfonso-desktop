use super::*;
use crate::wire::{
    Reach,
    health::{Health, ModuleNames},
    request,
};
use subc_control::{SupervisorEntry, SupervisorHealthStatus};
use subc_protocol::{ErrorBody, RouteTarget};

fn cases() -> Vec<Value> {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/start-anew-v2/cases.json"
    ))
    .unwrap();
    vectors["cases"].as_array().unwrap().clone()
}

fn case<'a>(cases: &'a [Value], id: &str) -> &'a Value {
    cases.iter().find(|row| row["id"] == id).unwrap()
}

#[tokio::test]
async fn start_anew_writes_once_to_the_local_management_surface() {
    let cases = cases();
    let automatic = case(&cases, "starting_anew");
    let reply = automatic["reply"].clone();
    let result = send_using(|op, params, options| {
        assert_eq!(op.name(), "callosum.start_anew");
        assert_eq!(op.reach(), Reach::ThisComputer);
        assert_eq!(op.far_module(), None);
        let (target, _, body) = request(op, &params);
        assert_eq!(
            target,
            RouteTarget::ManagementSurface {
                module_id: "callosum".into()
            }
        );
        assert_eq!(body, serde_json::to_vec(&automatic["request"]).unwrap());
        assert_eq!(options.timeout, std::time::Duration::from_secs(300));
        std::future::ready(Ok(serde_json::to_vec(&reply).unwrap()))
    })
    .await
    .unwrap();
    assert_eq!(
        result.kept_in,
        "/home/ada/.local/share/cortexkit/callosum/before-2027-01-04"
    );
    assert!(!result.restart_needed);
    for id in [
        "starting_anew_restart_by_hand",
        "starting_anew_other_identity",
        "starting_anew_absent_with_old_vault",
    ] {
        let manual = case(&cases, id);
        assert_eq!(manual["request"], automatic["request"]);
        assert!(
            decode(&serde_json::to_vec(&manual["reply"]).unwrap())
                .unwrap()
                .restart_needed
        );
    }
    assert_eq!(
        decode(&serde_json::to_vec(&json!({"result": reply})).unwrap()),
        Ok(result)
    );
    assert_eq!(decode(br#"{"state":"starting_anew"}"#), Err(Failure::Lost));
    assert_eq!(
        decode(br#"{"state":"ready","kept_in":"/home/ada/before"}"#),
        Err(Failure::Lost)
    );
}

#[tokio::test]
async fn start_anew_distinguishes_refusals_and_a_lost_answer() {
    let cases = cases();
    for row in cases.iter().filter(|row| row.get("error").is_some()) {
        let expected = match row["id"].as_str().unwrap() {
            "not_needed" | "identity_came_back" => Failure::NotNeeded,
            "busy" => Failure::Busy,
            "declined" | "operator_declined" => Failure::Declined,
            "could_not_ask" | "operator_could_not_ask" => Failure::ApprovalUnavailable,
            "vault_full" => Failure::VaultFull,
            "vault_unavailable" => Failure::VaultUnavailable,
            "vault_too_old" => Failure::VaultUpgradeRequired,
            "save_failed" => Failure::SaveFailed,
            "identity_changed" | "vault_protected" | "bad_request" | "not_authorized" => {
                Failure::Refused
            }
            id => panic!("a new refusal must have an expected outcome: {id}"),
        };
        assert!(row["error"].get("causes").is_none());
        let refusal: ErrorBody = serde_json::from_value(row["error"].clone()).unwrap();
        let mut reworded = refusal.clone();
        reworded.message = "A different service sentence.".into();
        for refusal in [refusal, reworded] {
            let answer =
                send_using(|_, _, _| std::future::ready(Err(CallError::Module(refusal)))).await;
            assert_eq!(answer, Err(expected.clone()), "{}", row["id"]);
        }
    }
    assert_eq!(
        send_using(|_, _, _| std::future::ready(Err(CallError::OutcomeUnknown("lost".into()))))
            .await,
        Err(Failure::Lost)
    );
}

#[test]
fn health_start_anew_reports_only_local_current_cached_metrics() {
    let cases = cases();
    let rows = |module: &str, metrics: Value, probed: u64| {
        serde_json::from_value(json!([{
        "module_id":module, "status":"failing", "metrics":metrics, "consecutive_failures":0, "last_probe_ms":probed
    }])).unwrap()
    };
    let missing = &case(&cases, "starting_anew")["health"];
    let another = &case(&cases, "starting_anew_other_identity")["health"];
    let mut health = Health::default();
    health.set_entries(Ok(rows("callosum", missing.clone(), 10)));
    assert_eq!(
        health.callosum_identity().unwrap().issue,
        Some(IdentityError::Missing)
    );
    health.set_entries(Ok(rows("callosum", another.clone(), 20)));
    assert_eq!(
        health.callosum_identity().unwrap().issue,
        Some(IdentityError::AnotherComputer)
    );
    health.set_roster(Ok(vec![
        SupervisorEntry::new(
            "callosum",
            "running",
            true,
            true,
            SupervisorHealthStatus::Failing,
        )
        .with_last_exit_ms(Some(25)),
    ]));
    assert!(
        health.callosum_identity().is_none(),
        "cached probe came from before the exit"
    );
    health.set_entries(Ok(rows(
        "callosum",
        json!({"startup_stage": "start_anew", "identity_error": null}),
        30,
    )));
    let fresh = health.callosum_identity().unwrap();
    assert_eq!(fresh.issue, None);
    assert!(fresh.starting_anew);
    assert_eq!(fresh.exited, Some(25));
    health.set_entries(Ok(rows(
        "callosum",
        case(&cases, "not_needed")["health"].clone(),
        40,
    )));
    assert!(!health.callosum_identity().unwrap().starting_anew);
    health.set_entries(Ok(rows("other", missing.clone(), 50)));
    assert!(health.callosum_identity().is_none());
}

#[test]
fn health_start_anew_needs_the_local_catalog_operation_not_a_version() {
    let catalog = |module: &str, operations: Value| {
        ModuleNames::from_catalog(&serde_json::from_value(json!({"generation":1,"modules":[{
            "module_id":module, "ready":true, "control_ops":[], "roles":[{"role":"management_surface", "operations":operations, "config_schema":{}, "observability":[], "identity_scope":[]}]
        }]})).unwrap())
    };
    let operation = json!([{"name":"callosum.start_anew","kind":"mutate"}]);
    assert!(!catalog("callosum", json!([])).start_anew());
    assert!(!catalog("other", operation.clone()).start_anew());
    let mut supported = catalog("callosum", operation);
    assert!(supported.start_anew());
    supported.relist_providers();
    assert!(!supported.start_anew());
}
