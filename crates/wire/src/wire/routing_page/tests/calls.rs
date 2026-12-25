use std::future::ready;

use subc_client_rs::CallError;
use subc_protocol::RouteTarget;

use super::*;
use crate::wire::{Request, ladder_choices};

/// Checks that a request goes to AI Model Routing's own module by its id,
/// and gives back what it asks.
fn asked((target, _, body): Request) -> Value {
    assert_eq!(
        target,
        RouteTarget::ManagementSurface {
            module_id: "striatum".into(),
        }
    );
    serde_json::from_slice(&body).unwrap()
}

fn live(reply: &str) -> Result<Vec<u8>, CallError> {
    Ok(format!("{{\"result\": {reply}}}").into_bytes())
}

/// The module's own refusal, as the client hands it over.
fn refusal(body: &str) -> CallError {
    CallError::Module(serde_json::from_str(body).unwrap())
}

#[tokio::test]
async fn each_read_asks_this_computers_module_once_and_reads_its_live_reply() {
    let saved = read_page_by(&PageQuery::Saved {}, |request| {
        assert_eq!(asked(request)["method"], "route.settings_page");
        ready(live(PAGE))
    })
    .await
    .unwrap();
    assert_eq!(Ok(saved.clone()), page(&sample(PAGE)));

    let query = SimulationQuery {
        draft: saved.draft(),
        task: "prefrontal.mason".into(),
        iq: number(70),
        eq: number(20),
        out_of_quota: vec![],
    };
    let answer = read_simulation_by(&query, |request| {
        assert_eq!(asked(request)["method"], "route.settings_simulate");
        ready(live(SIMULATE))
    })
    .await;
    assert_eq!(answer, simulation(&sample(SIMULATE)));

    let query = ladder_choices::Query {
        consumer: "magic-context.summary".into(),
    };
    let models = r#"{"models": [{"provider": "openai", "model": "gpt-6.2-sol",
        "choices": [{"value": "openai/gpt-6.2-sol:high", "variant": "high"}]}]}"#;
    let choices = read_choices_by(&query, |request| {
        assert_eq!(
            asked(request),
            json!({
                "method": "route.ladder_choices",
                "params": {"consumer": "magic-context.summary"},
            })
        );
        ready(live(models))
    })
    .await
    .unwrap();
    assert!(choices.find("openai/gpt-6.2-sol:high").is_some());
}

/// The reads above are the only ones, and each hands its request to the one
/// function that sends it. That function must use the call that goes where
/// the request says: the other one looks up whichever module provides
/// routing, so it could answer with settings that aren't the page's.
#[test]
fn nothing_here_follows_the_routing_provider() {
    let source = include_str!("../calls.rs");
    assert_eq!(source.matches("wire::call(").count(), 1);
    assert!(!source.contains("call_routing"));
}

#[tokio::test]
async fn a_request_that_fails_says_how() {
    let page = async |error: CallError| {
        read_page_by(&PageQuery::Saved {}, |_| ready(Err(error)))
            .await
            .unwrap_err()
    };
    assert_eq!(
        page(refusal(fixture!("route-settings-draft-3/stale.error.json"))).await,
        Failure::SettingsChanged(Some(Base {
            generation: 18,
            digest: Some(format!("sha256:{}", "2".repeat(64))),
        }))
    );
    assert_eq!(
        page(refusal(fixture!(
            "route-settings-draft-3/invalid-change.error.json"
        )))
        .await,
        Failure::InvalidChange(Some(InvalidReason::ModelNotAvailableForTask))
    );
    // The code alone decides, whatever became of its detail.
    for (body, failure) in [
        (
            r#"{"code": "settings_changed", "message": ""}"#,
            Failure::SettingsChanged(None),
        ),
        (
            r#"{"code": "settings_changed", "message": "", "detail": {"base": {}}}"#,
            Failure::SettingsChanged(None),
        ),
        (
            r#"{"code": "invalid_change", "message": "", "detail": {}}"#,
            Failure::InvalidChange(None),
        ),
        (
            r#"{"code": "invalid_change", "message": "", "detail": {"reason": "later_reason"}}"#,
            Failure::InvalidChange(Some(InvalidReason::Unknown("later_reason".into()))),
        ),
        (
            r#"{"code": "busy", "message": "Try again"}"#,
            Failure::Refused("busy".into()),
        ),
    ] {
        assert_eq!(page(refusal(body)).await, failure, "{body}");
    }
    for lost in [
        CallError::NotSent("no link".into()),
        CallError::OutcomeUnknown("no answer".into()),
    ] {
        assert_eq!(page(lost).await, Failure::Unreachable);
    }

    let query = ladder_choices::Query {
        consumer: "magic-context.summary".into(),
    };
    for (answer, failure) in [
        (
            Err(refusal(r#"{"code": "busy", "message": ""}"#)),
            ladder_choices::Failure::Refused("busy".into()),
        ),
        (
            Err(CallError::NotSent("no link".into())),
            ladder_choices::Failure::Unreachable,
        ),
        // This list is only ever served wrapped.
        (
            Ok(br#"{"models": []}"#.to_vec()),
            ladder_choices::Failure::Malformed,
        ),
    ] {
        let read = read_choices_by(&query, |_| ready(answer)).await;
        assert_eq!(read, Err(failure));
    }
}

/// The words are for the log, which holds no account, setting or reply.
#[test]
fn a_failure_quotes_nothing_from_the_reply() {
    let mut reply = sample(PAGE);
    reply["plans"][0]["accounts"][0]["used_percent"] = json!("Personal");
    let failure = page(&reply).unwrap_err();
    assert_eq!(
        failure.to_string(),
        "a reply this app cannot read: Shape(Data)"
    );
}
