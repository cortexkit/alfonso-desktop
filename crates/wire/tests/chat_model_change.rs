//! Each snapshot stands alone. The selected model can differ from the one
//! answering, even if only its effort or service tier changes.

use alfonso_chat::list::{
    now::Now,
    shared::{Answer, Held, Taken, View},
};
use serde_json::json;

fn read(name: &str) -> (Held, Now) {
    let path = format!(
        "{}/../../fixtures/chat-list-model-change-v1/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let page: Answer = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let mut held = Held::new();
    assert_eq!(held.opened(&page), Taken::Done);
    let mut now = Now::new();
    now.take(&held, &held.runs(View::Full), None);
    assert!(now.in_turn());
    let selected = now.model.as_ref().unwrap();
    assert_eq!(selected.provider, "sample");
    assert_eq!(selected.model, "green");
    assert_eq!(
        selected.variant.as_deref(),
        (name == "effort").then_some("high")
    );
    assert!(selected.service_tier.is_none());
    (held, now)
}

#[test]
fn a_pending_change_does_not_transfer_the_running_tier_to_the_selection() {
    let (held, _) = read("waiting");
    let change = &held.chat().unwrap().content["modelChange"];
    assert_eq!(change["from"], "next_step");
    assert_eq!(change["sinceMs"], 1_798_420_000_123_i64);
    assert_eq!(
        change["running"],
        json!({"provider":"sample","model":"blue","serviceTier":"fast"})
    );
    assert!(change.get("failed").is_none());
}

#[test]
fn a_failed_change_keeps_its_cause_and_the_choice_for_next_turn() {
    let (held, _) = read("failed");
    let change = &held.chat().unwrap().content["modelChange"];
    assert_eq!(change["running"]["model"], "blue");
    assert_eq!(change["running"]["serviceTier"], "fast");
    assert_eq!(change["from"], "next_run");
    assert_eq!(change["failed"]["atMs"], 1_798_420_000_456_i64);
    assert_eq!(
        change["failed"]["causes"],
        json!([{"group":"account","code":"sign_in_required","module":"sample"}])
    );
}

#[test]
fn an_effort_only_change_has_two_different_variants_of_one_model() {
    let (held, now) = read("effort");
    let change = &held.chat().unwrap().content["modelChange"];
    assert_eq!(
        change["running"]["model"],
        now.model.as_ref().unwrap().model
    );
    assert_eq!(change["running"]["variant"], "low");
    assert_eq!(change["from"], "next_run");
    assert!(change.get("failed").is_none());
}

#[test]
fn no_change_is_a_valid_snapshot_during_a_turn() {
    let (held, _) = read("none");
    assert!(!held.chat().unwrap().content.contains_key("modelChange"));
}

#[test]
fn the_typed_status_never_substitutes_the_selected_model_for_the_running_one() {
    for (name, running, effort, tier, timing) in [
        ("waiting", "blue", None, Some("fast"), "NextStep"),
        ("failed", "blue", None, Some("fast"), "NextRun"),
        ("effort", "green", Some("low"), None, "NextRun"),
    ] {
        let (_, now) = read(name);
        let change = now.model_change.as_ref().unwrap();
        assert_eq!(change.running.model, running);
        assert_eq!(change.running.variant.as_deref(), effort);
        assert_eq!(change.running.service_tier.as_deref(), tier);
        assert_eq!(format!("{:?}", change.from), timing);
        assert_eq!(change.failed.is_some(), name == "failed");
        if let Some(failure) = &change.failed {
            assert_eq!(failure.at_ms, 1_798_420_000_456);
            assert_eq!(failure.causes.len(), 1);
        }
    }
    assert!(read("none").1.model_change.is_none());
}
