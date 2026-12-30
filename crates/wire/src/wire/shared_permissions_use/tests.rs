use super::*;
use crate::wire::{
    Reach,
    health::{Health, ModuleNames},
    request,
};
use std::{future::ready, time::Duration};
use subc_control::{SupervisorEntry, SupervisorHealthReports, SupervisorHealthStatus};
use subc_protocol::{ErrorBody, RouteTarget};

#[tokio::test]
async fn computers_shared_permissions_replays_every_recorded_answer() {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/shared-permissions-use-v1-pretag/cases.json"
    ))
    .unwrap();
    assert_eq!(vectors["caller"], "direct");
    for row in vectors["cases"].as_array().unwrap() {
        let name = row["name"].as_str().unwrap();
        let expected = match name {
            "yes_before_join" | "yes_after_join" => Ok(Answer::Allowed(vec![])),
            "yes_after_join_devices_to_pair_again" => Ok(Answer::Allowed(vec![
                "Pocket".into(),
                "Unnamed device".into(),
            ])),
            "nothing_to_confirm" => Ok(Answer::NothingToConfirm),
            "person_declined" => Err(Failure::Declined),
            "no_answer" => Err(Failure::Unavailable),
            _ => panic!("no expected outcome for {name}"),
        };
        let mut recorded_request = row["request"].clone();
        let account = recorded_request["params"]
            .as_object_mut()
            .unwrap()
            .remove("account");
        assert_eq!(
            account.is_some(),
            matches!(name, "yes_before_join" | "nothing_to_confirm")
        );
        // The pre-join recordings exercise the same answer decoder; the app
        // must never include a target account because this computer has joined.
        for alternate in [false, true] {
            let result = send_using(|op, params, options| {
                assert_eq!(op.name(), KIND);
                assert_eq!(op.reach(), Reach::ThisComputer);
                assert!(op.far_module().is_none());
                let (target, _, bytes) = request(op, &params);
                assert_eq!(
                    target,
                    RouteTarget::ManagementSurface {
                        module_id: "callosum".into()
                    }
                );
                assert_eq!(
                    serde_json::from_slice::<Value>(&bytes).unwrap(),
                    recorded_request
                );
                assert_eq!(options.timeout, Duration::from_secs(300));
                ready(if let Some(error) = row.get("error") {
                    let mut refusal: ErrorBody = serde_json::from_value(error.clone()).unwrap();
                    if alternate {
                        refusal.message = "A different sentence.".into();
                    }
                    Err(CallError::Module(refusal))
                } else {
                    let reply = &row["reply"];
                    let body = if alternate {
                        json!({"result": reply})
                    } else {
                        reply.clone()
                    };
                    Ok(serde_json::to_vec(&body).unwrap())
                })
            })
            .await;
            assert_eq!(result, expected, "{name}");
        }
    }
    assert_eq!(decode(br#"{"changed":true}"#), Err(Failure::Lost));
    assert_eq!(
        send_using(|_, _, _| ready(Err(CallError::OutcomeUnknown("lost".into())))).await,
        Err(Failure::Lost)
    );
}

#[test]
fn computers_shared_permissions_health_uses_only_the_current_local_cause() {
    let rows = |module: &str, code: &str, probe: u64| {
        let vectors: Value = serde_json::from_str(include_str!(
            "../../../../../fixtures/start-anew-v1-pretag/cases.json"
        ))
        .unwrap();
        let mut report = vectors["cases"][0]["health"].clone();
        // Use the recorded shape until a probe of an actual account move is available.
        report["causes"][0]["code"] = json!(code);
        report["module_id"] = json!(module);
        report["last_probe_ms"] = json!(probe);
        report["consecutive_failures"] = json!(0);
        let reply: SupervisorHealthReports = serde_json::from_value(json!({
            "op":"supervisor.health", "generation":7, "modules":[report]
        }))
        .unwrap();
        Ok(reply.into_modules())
    };
    let mut health = Health::default();
    health.apply_reports(rows("other", "work_not_confirmed", 10));
    assert!(health.callosum_shared_permissions().is_none());
    health.apply_reports(rows("callosum", "work_not_confirmed", 10));
    assert!(
        health
            .callosum_shared_permissions()
            .unwrap()
            .work_not_confirmed
    );
    assert!(!health.apply_reports(rows("callosum", "work_not_confirmed", 12)));
    assert_eq!(
        health.callosum_shared_permissions().unwrap().probed,
        Some(12)
    );
    health.set_roster(Ok(vec![
        SupervisorEntry::new(
            "callosum",
            "running",
            true,
            true,
            SupervisorHealthStatus::Failing,
        )
        .with_last_exit_ms(Some(15)),
    ]));
    assert!(health.callosum_shared_permissions().is_none());
    health.apply_reports(rows("callosum", "work_not_confirmed", 20));
    assert!(
        health
            .callosum_shared_permissions()
            .unwrap()
            .work_not_confirmed
    );
    assert!(health.apply_reports(rows("callosum", "permissions_paused", 30)));
    assert!(
        !health
            .callosum_shared_permissions()
            .unwrap()
            .work_not_confirmed
    );
    health.apply_reports(Err("the read did not answer".into()));
    assert!(health.callosum_shared_permissions().is_none());
}

#[test]
fn computers_shared_permissions_needs_the_local_catalog_offer() {
    let catalog = |module: &str, operations: Value| {
        ModuleNames::from_catalog(&serde_json::from_value(json!({"generation":1,"modules":[{
            "module_id":module, "ready":true, "control_ops":[], "roles":[{"role":"management_surface", "operations":operations, "config_schema":{}, "observability":[], "identity_scope":[]}]
        }]})).unwrap())
    };
    let operation = json!([{"name":"callosum.shared_permissions_use","kind":"mutate"}]);
    assert!(!catalog("callosum", json!([])).shared_permissions_use());
    assert!(!catalog("other", operation.clone()).shared_permissions_use());
    let mut supported = catalog("callosum", operation);
    assert!(supported.shared_permissions_use());
    supported.relist_providers();
    assert!(!supported.shared_permissions_use());
}
