use alfonso_chat::rows::ending::run_ending_named;
use alfonso_wire::{
    clock::Zone,
    wire::{
        model_names::ModelName,
        transcript::{LastRun, Naming},
    },
};
use serde_json::Value;

#[test]
fn the_reason_is_the_same_in_an_open_and_a_reopened_chat() {
    let names = std::collections::BTreeMap::from([(
        "anthropic-platform/claude-opus-5-6".into(),
        Some(ModelName {
            name: "Claude Opus 5.6".into(),
            provider: Some("Anthropic Platform".into()),
            variant: None,
        }),
    )]);
    for (recording, expected) in [
        (
            include_str!("../../../fixtures/chat-effort-refusal-1229/confirmed.json"),
            "OpenCode 2 could not use xhigh with Claude Opus 5.6 on Anthropic Platform. Choose another effort.",
        ),
        (
            include_str!("../../../fixtures/chat-effort-refusal-1229/missing.json"),
            "The reply stopped because of an error.",
        ),
    ] {
        let json: Value = serde_json::from_str(recording).unwrap();
        for at in ["live", "reopened"] {
            let run: LastRun = serde_json::from_value(json[at]["lastRun"].clone()).unwrap();
            assert!(run.retry_wait().is_none());
            assert!(run.account_limit_reset().is_none());
            let line = run_ending_named(
                &run,
                1_000_000,
                Zone::Utc,
                "this computer",
                Naming {
                    models: Some(&names),
                    ..Naming::default()
                },
                sentences::Language::English,
            )
            .unwrap();
            assert_eq!(line.text, expected, "{at}");
            assert!(!line.countdown);
        }
    }
}
