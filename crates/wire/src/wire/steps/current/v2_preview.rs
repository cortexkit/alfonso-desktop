use super::{Interval, Request, Version};
use crate::wire::{
    Op,
    steps::{
        Bar, Shared,
        history::{BarPage, BarsRequest, Refusal, Session},
    },
};
use serde_json::{Value, json};

const SESSION: &str = "ses_synthetic_levels";

fn summary(value: &Value) -> super::Snapshot {
    let request = Request::batches([SESSION.to_string()].into(), 50)
        .pop()
        .unwrap()
        .with_version(Version::V2);
    assert_eq!(json!(request), value["request"]["params"]);
    assert_eq!(Op::UsageStepsSummary.name(), value["request"]["method"]);
    request.read(&bytes(value)).unwrap()
}

fn bytes(exchange: &Value) -> Vec<u8> {
    serde_json::to_vec(&exchange["reply"]).unwrap()
}

fn find<'a>(bars: &'a [Bar], reference: &str) -> &'a Bar {
    bars.iter().find(|bar| bar.step_ref() == reference).unwrap()
}

#[test]
fn summary_and_changes_preserve_turns_tiers_and_causes() {
    let startup = summary(
        &serde_json::from_str(fixture!("usage-steps-summary-v2-preview/summary.json")).unwrap(),
    );
    let case: Value =
        serde_json::from_str(fixture!("usage-steps-summary-v2-preview/changes.json")).unwrap();
    let mut walk =
        Interval::new(serde_json::from_value(json!("c0")).unwrap(), None).with_version(Version::V2);
    assert_eq!(walk.params(None), case["request"]["params"]);
    assert_eq!(Op::UsageStepsRead.name(), case["request"]["method"]);
    let change = walk.read(&bytes(&case)).unwrap().unwrap();
    assert_eq!(startup.through, change.through);
    assert_eq!(change.refresh, [SESSION.to_string()].into());
    let mut shared = Shared::default();
    let mut bars: Vec<_> = change
        .rows
        .into_iter()
        .map(|row| Bar {
            step: shared.current_step(&row.session, row.step),
        })
        .collect();
    bars.sort_by_key(|bar| (bar.at_ms, bar.order));
    let chart = &startup.sessions[0].bars;
    assert_eq!(&bars, chart);
    assert_eq!(chart.len(), 7);

    let replacement = find(chart, "replacement");
    assert_eq!(replacement.turn(), Some("YR7yPoTZ"));
    assert_eq!(replacement.turn(), find(chart, "first").turn());
    assert!(replacement.bust());
    assert_eq!(replacement.changed_view(), Some(7));
    let runner = find(chart, "runner-only");
    assert_eq!(runner.turn(), find(chart, "different").turn());
    assert_ne!(runner.turn(), replacement.turn());
    assert!(runner.prefix_words().contains("cache expired"));
    assert_eq!(runner.changed_view(), None);

    let tier = find(chart, "fast-standard");
    assert_eq!(tier.harness(), "broca");
    assert_eq!(tier.service_tiers().applied.as_deref(), Some("fast"));
    assert_eq!(tier.service_tiers().served.as_deref(), Some("standard"));
    assert_eq!(tier.turn(), find(chart, "standard").turn());
    assert_eq!(find(chart, "standard").service_tiers(), &Default::default());
    assert_eq!(find(chart, "plain").turn(), None);
}

fn older_pages() -> (BarPage, BarPage) {
    let newest: Value =
        serde_json::from_str(fixture!("usage-steps-summary-v2-preview/history.json")).unwrap();
    let older: Value = serde_json::from_str(fixture!(
        "usage-steps-summary-v2-preview/history-older.json"
    ))
    .unwrap();
    let session = Session {
        harness: "pi".into(),
        session: SESSION.into(),
    };
    let request = BarsRequest::new(&session, 2, None);
    assert_eq!(json!(request), newest["request"]["params"]);
    assert_eq!(Op::UsageCacheSteps.name(), newest["request"]["method"]);
    let newest = request.read(&bytes(&newest)).unwrap();
    let request = BarsRequest::new(&session, 2, Some(newest.steps[0].0));
    assert_eq!(json!(request), older["request"]["params"]);
    assert_eq!(Op::UsageCacheSteps.name(), older["request"]["method"]);
    let older = request.read(&bytes(&older)).unwrap();
    (newest, older)
}

#[test]
fn history_uses_cursor_and_keeps_turn_across_pages() {
    let (newest, older) = older_pages();
    assert!(newest.earlier_steps);
    assert!(!older.earlier_steps);
    assert_eq!((newest.undated_steps, older.undated_steps), (0, 0));
    assert_eq!(
        newest.steps.iter().map(|row| row.0).collect::<Vec<_>>(),
        [3, 4]
    );
    assert_eq!(
        older.steps.iter().map(|row| row.0).collect::<Vec<_>>(),
        [1, 2]
    );
    let replacement = &newest.steps[0].1;
    assert_eq!(replacement.step_ref(), "replacement");
    assert_eq!(replacement.turn(), Some("YR7yPoTZ"));
    assert_eq!(replacement.turn(), older.steps[1].1.turn());
    assert_eq!(replacement.changed_view(), Some(7));
    assert_eq!(replacement.service_tiers().applied.as_deref(), Some("fast"));
    assert!(replacement.cached_estimated());
    assert_eq!(older.steps[0].1.turn(), None);
}

#[test]
fn the_same_bar_keeps_its_estimate_across_reads() {
    let startup = summary(
        &serde_json::from_str(fixture!("usage-steps-summary-v2-preview/summary.json")).unwrap(),
    );
    let (newest, _) = older_pages();
    let estimated = newest.steps[0].1.cached_estimated();
    assert_eq!(
        find(&startup.sessions[0].bars, "replacement").cached_estimated(),
        estimated
    );
}

#[test]
fn every_preview_refusal_is_read_as_a_refusal() {
    let cases: Vec<Value> =
        serde_json::from_str(fixture!("usage-steps-summary-v2-preview/refusals.json")).unwrap();
    let refused = [
        (
            "usage.steps.summary",
            "invalid_request",
            "version must be 1 or 2",
        ),
        (
            "usage.steps.summary",
            "invalid_request",
            "version must be 1 or 2",
        ),
        (
            "usage.steps.read",
            "invalid_request",
            "version must be 1 or 2",
        ),
        (
            "usage.steps.read",
            "invalid_request",
            "version must be 1 or 2",
        ),
        ("usage.steps.read", "malformed", "version must be a number"),
        (
            "usage.steps.read",
            "malformed",
            "step changes params: view must be changes",
        ),
        (
            "usage.steps.read",
            "invalid_request",
            "version requires view: changes",
        ),
        (
            "usage.cache.steps",
            "malformed",
            "cache steps params: view must be bars",
        ),
    ];
    assert_eq!(cases.len(), refused.len());
    for (case, (method, code, message)) in cases.iter().zip(refused) {
        assert_eq!(case["request"]["method"], method);
        let body = bytes(case);
        match method {
            "usage.steps.summary" => {
                let request = Request::batches(Default::default(), 50).pop().unwrap();
                assert_eq!(
                    request.read(&body).unwrap_err(),
                    format!("{code}: {message}")
                );
            }
            "usage.steps.read" => {
                let mut walk = Interval::new(serde_json::from_value(json!("c0")).unwrap(), None);
                assert_eq!(walk.read(&body).unwrap_err(), format!("{code}: {message}"));
            }
            "usage.cache.steps" => assert_eq!(
                BarPage::read(&body).unwrap_err(),
                Refusal::Malformed(crate::wire::read_refusal(
                    "astrocyte",
                    "the model steps",
                    code,
                    message,
                    false,
                    None
                )),
            ),
            _ => unreachable!(),
        }
    }
}
