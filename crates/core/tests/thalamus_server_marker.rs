//! A reply another model answered in place of the one asked for, as
//! Third-Party Harnesses (Thalamus) records it on OpenCode 2 and Pi
//! (`fixtures/thalamus-server-marker-display-v1`), and as Chat Views serves
//! the same reply to this app (`fixtures/phone-reader-server-fallback-v1`).
//!
//! The app never reads Thalamus's `session.read` or `session.history`
//! itself: it reads a chat's pages from Chat Views
//! (`session.transcript_page`). So both model names reach the app only if
//! Chat Views passes the runner's `model_fallback` on as `modelFallback`.
//! The host's two empty reasoning blocks (parts "0" and "3") are the host's
//! bookkeeping, not the model's words; Chat Views leaves them out of the
//! page, and the app keeps only the model's thinking and its reply.

use alfonso_core::wire::model_names::{Names, fallback_note};
use alfonso_core::wire::transcript::{Message, Part, page};
use serde_json::Value;

/// One host's recorded pair from Thalamus, Chat Views' page of the same
/// reply, and how that host writes model ids.
struct Profile {
    name: &'static str,
    read: &'static [u8],
    display: &'static [u8],
    served: &'static [u8],
    requested: &'static str,
    answered: &'static str,
}

const PROFILES: [Profile; 2] = [
    Profile {
        name: "opencode-v2",
        read: include_bytes!(
            "../../../fixtures/thalamus-server-marker-display-v1/opencode-v2-read.json"
        ),
        display: include_bytes!(
            "../../../fixtures/thalamus-server-marker-display-v1/opencode-v2-display.json"
        ),
        served: include_bytes!(
            "../../../fixtures/phone-reader-server-fallback-v1/01-opencode2-page.json"
        ),
        requested: "anthropic/claude-fable-5-2",
        answered: "anthropic/claude-opus-4-8",
    },
    Profile {
        name: "pi",
        read: include_bytes!("../../../fixtures/thalamus-server-marker-display-v1/pi-read.json"),
        display: include_bytes!(
            "../../../fixtures/thalamus-server-marker-display-v1/pi-display.json"
        ),
        served: include_bytes!("../../../fixtures/phone-reader-server-fallback-v1/02-pi-page.json"),
        requested: "claude-fable-5-2",
        answered: "claude-opus-4-8",
    },
];

fn json(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}

/// The runner's own record names both models, the same in the read entry
/// and the display row, with no reason; and it marks exactly parts "0" and
/// "3" as the host's.
#[test]
fn thalamus_records_both_models_and_marks_the_two_host_blocks() {
    for profile in &PROFILES {
        let name = profile.name;
        let read = json(profile.read);
        let display = json(profile.display);
        let recorded = serde_json::json!({
            "requested": profile.requested,
            "answered": profile.answered,
        });
        assert_eq!(read["model_fallback"], recorded, "{name}: read");
        assert_eq!(display["model_fallback"], recorded, "{name}: display row");

        let marked: Vec<&str> = read["host_parts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|part| {
                assert_eq!(part["host_code"], "server_fallback", "{name}");
                part["part"].as_str().unwrap()
            })
            .collect();
        assert_eq!(marked, ["0", "3"], "{name}: read host_parts");
        let shown_as_host: Vec<&str> = display["parts"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|part| part["host"] == true)
            .map(|part| part["part"].as_str().unwrap())
            .collect();
        assert_eq!(shown_as_host, ["0", "3"], "{name}: display host parts");
        assert_eq!(display["text"], "Synthetic reply.", "{name}");
    }
}

/// What the app reads of the reply, Chat Views' page, carries both model
/// names exactly as the runner recorded them, and the note under the reply
/// names both: by their ids while the catalog has named neither.
#[test]
fn the_page_the_app_reads_names_both_models_as_thalamus_recorded_them() {
    for profile in &PROFILES {
        let name = profile.name;
        let read = json(profile.read);
        let served = page(profile.served).unwrap();
        assert!(
            served.unreadable.is_empty(),
            "{name}: {:?}",
            served.unreadable
        );
        let [message] = &served.messages[..] else {
            panic!("{name}: one message, read {:?}", served.messages);
        };
        assert_eq!(message.message_id, read["mid"].as_str().unwrap(), "{name}");
        assert_eq!(message.ordinal, read["ordinal"].as_u64(), "{name}");
        let models = message
            .model_fallback
            .as_ref()
            .unwrap_or_else(|| panic!("{name}: the page names no fallback"));
        assert_eq!(
            models.requested, read["model_fallback"]["requested"],
            "{name}"
        );
        assert_eq!(
            models.answered, read["model_fallback"]["answered"],
            "{name}"
        );
        assert_eq!(models.requested, profile.requested, "{name}");
        assert_eq!(models.answered, profile.answered, "{name}");
        assert!(models.reason.is_none(), "{name}: no reason was recorded");
        assert_eq!(
            fallback_note(models, &Names::default()),
            format!(
                "Answered by {} instead of {}.",
                profile.answered, profile.requested
            ),
            "{name}"
        );
    }
}

/// The page holds the runner's unmarked parts, "1" and "2", and neither
/// host block: the reply is the model's words alone, with none of the host
/// blocks' invisible characters joined to it.
#[test]
fn the_page_keeps_the_thinking_and_the_reply_and_leaves_out_the_host_blocks() {
    for profile in &PROFILES {
        let name = profile.name;
        let display = json(profile.display);
        let unmarked: Vec<&Value> = display["parts"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|part| part["host"] != true)
            .collect();
        let served = page(profile.served).unwrap();
        let message = &served.messages[0];
        assert_eq!(
            message.parts,
            [
                Part::Reasoning {
                    text: unmarked[0]["text"].as_str().unwrap().into(),
                    part_key: Some(unmarked[0]["part"].as_str().unwrap().into()),
                },
                Part::Text(unmarked[1]["text"].as_str().unwrap().into()),
            ],
            "{name}"
        );
        assert_eq!(
            message.parts[1],
            Part::Text("Synthetic reply.".into()),
            "{name}"
        );
        assert!(
            message.host_frames.is_empty(),
            "{name}: no host frame points at a part"
        );
        let raw = json(profile.served);
        for part in raw["result"]["messages"][0]["parts"].as_array().unwrap() {
            let key = part["partKey"].as_str().unwrap();
            assert!(!matches!(key, "0" | "3"), "{name}: host part {key} served");
        }
    }
}

/// Thalamus's shapes are not what the app's message reader takes: neither
/// the read entry nor the display row is a message to it. Only Chat Views'
/// page brings the two names to the app.
#[test]
fn the_app_cannot_read_thalamus_shapes_directly() {
    for profile in &PROFILES {
        for (shape, bytes) in [("read", profile.read), ("display", profile.display)] {
            assert!(
                serde_json::from_slice::<Message>(bytes).is_err(),
                "{}: the {shape} entry read as a message",
                profile.name
            );
        }
    }
}
