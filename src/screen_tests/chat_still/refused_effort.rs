use super::{
    listed::Plays,
    refused_reset::{nothing_sent, opened, picture, retry_actions, show_at, words},
    *,
};
use alfonso_core::wire::model_names::ModelName;

const CONFIRMED: &str = "OpenCode 2 could not use xhigh with Claude Opus 5.6 on Anthropic Platform. Choose another effort.";
const MISSING: &str = "The reply stopped because of an error.";

fn chat(rev: u64, run: &Value) -> Value {
    json!({"id":"chat", "kind":"chat", "rev":rev, "content":{
        "harness":"broca", "incarnation":"effort-chat", "activity":{"state":"idle"},
        "model":{"provider":"sample", "model":"green", "variant":"low"},
        "lastRun":run,
    }})
}

#[test]
fn refused_effort_says_only_what_the_finished_turn_confirmed() {
    for (raw, expected) in [
        (
            include_str!("../../../fixtures/chat-effort-refusal-1229/confirmed.json"),
            CONFIRMED,
        ),
        (
            include_str!("../../../fixtures/chat-effort-refusal-1229/missing.json"),
            MISSING,
        ),
    ] {
        let recorded: Value = serde_json::from_str(raw).unwrap();
        for at in ["live", "reopened"] {
            let run = &recorded[at]["lastRun"];
            let latest = chat(3, run);
            let row = if at == "live" {
                chat(2, &json!({"runId":run["runId"],"state":"active"}))
            } else {
                latest.clone()
            };
            let mut played = opened(&json!({"log":"effort-chat","asOf":row["rev"],
                "view":"full","stretches":[{}],"entries":[row]}));
            played.rt.update(|s, _| {
                s.data.model_names.insert(
                    "anthropic-platform/claude-opus-5-6".into(),
                    Some(ModelName {
                        name: "Claude Opus 5.6".into(),
                        provider: Some("Anthropic Platform".into()),
                        variant: None,
                    }),
                );
            });
            if at == "live" {
                played.hears(
                    &serde_json::from_value(json!({
                        "log":"effort-chat", "after":2, "asOf":3, "view":"full", "entries":[latest],
                    }))
                    .unwrap(),
                );
            }
            show_at(&mut played, 1_000_000);
            let shown = words(&played);
            assert!(shown.contains(expected), "{at}: {shown}");
            assert!(!shown.contains("Next account reset"));
            if expected == MISSING {
                assert!(!shown.contains("Choose another effort"));
            }
            assert!(retry_actions(&played).is_empty());
            nothing_sent(&played);
            if at == "reopened" {
                let name = if expected == CONFIRMED {
                    "effort-confirmed.png"
                } else {
                    "effort-unspecified.png"
                };
                picture(&mut played, name, &mut None);
            }
        }
    }
}
